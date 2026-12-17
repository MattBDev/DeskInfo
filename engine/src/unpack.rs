//! # One file: the window's files packed inside DeskInfo.exe
//!
//! Like `Bginfo.exe`, the released DeskInfo.exe is a single file. The settings window's own files
//! (DeskInfo.dll, the C# code compiled by Native AOT, plus its resource index and compiled XAML)
//! are packed into the exe by `build.rs`, compressed, as read-only data. Read-only data in an exe
//! costs no memory until it's read, so the watcher and the redraws carry it for free.
//!
//! When a window is wanted (no command, `--settings`, `--info`, `/popup`) and those files aren't
//! next to the exe, [`delegate`]:
//!
//! 1. checks that the PC has the Windows App Runtime the window needs (`runtime.rs`);
//! 2. unpacks the files, and a copy of this exe, into `%LOCALAPPDATA%\DeskInfo\ui\<id>\`, where
//!    `<id>` changes with every build of the window, so an update never mixes old and new files;
//! 3. runs that copy with the same command line and waits for it.
//!
//! Why run a copy instead of loading the DLL from there? Windows and WinUI look for the app's
//! resources (`DeskInfo.pri`, the `.xbf` files) next to the *exe* of the process. Running the
//! copy keeps everything exactly as in a folder install, where the files sit next to the exe.
//! The copy is told where the real DeskInfo.exe is (`DESKINFO_EXE`), so "start at logon" and the
//! portable `config.json` still refer to the one you downloaded (`win::Paths::program`).

use crate::runtime;
use crate::ui;
use crate::win::{Paths, log};
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/window_files.rs"));

/// Is the window packed into this exe? (Not in a plain `cargo build`.)
pub fn has_window_files() -> bool {
    !WINDOW_FILES.is_empty()
}

/// Opens the window from the packed files, if this exe has them and they aren't already next to
/// it. Returns the exit code of the process that showed it, or `None` when the caller should
/// carry on itself (and then falls back to Notepad, a message box, or drawing).
pub fn delegate(config: &Path) -> Option<i32> {
    if !has_window_files() || ui::window_files_here() {
        return None;
    }
    runtime::use_installed().ok()?;
    let exe = match unpack() {
        Ok(exe) => exe,
        Err(e) => {
            log(&format!("Couldn't unpack the settings window: {e}"));
            return None;
        }
    };
    let status = std::process::Command::new(&exe)
        .args(std::env::args_os().skip(1))
        // The copy's own folder has no config.json: name the one this exe would use.
        .arg("--config")
        .arg(config)
        .env("DESKINFO_EXE", Paths::program())
        .status();
    match status {
        Ok(status) => Some(status.code().unwrap_or(1)),
        Err(e) => {
            log(&format!("Couldn't start {}: {e}", exe.display()));
            None
        }
    }
}

/// One packed file.
struct Entry<'a> {
    name: &'a str,
    size: usize,
    deflated: &'a [u8],
}

/// Reads the packed list (format: see `build.rs`).
fn entries() -> Result<Vec<Entry<'static>>, String> {
    let mut rest = WINDOW_FILES;
    let mut take = |n: usize| -> Result<&'static [u8], String> {
        if rest.len() < n {
            return Err("the packed window files are damaged".into());
        }
        let (head, tail) = rest.split_at(n);
        rest = tail;
        Ok(head)
    };
    let mut list = Vec::new();
    while let Ok(len) = take(2) {
        let len = u16::from_le_bytes([len[0], len[1]]) as usize;
        let name = std::str::from_utf8(take(len)?).map_err(|e| e.to_string())?;
        let size = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let deflated_len = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let deflated = take(deflated_len)?;
        list.push(Entry {
            name,
            size,
            deflated,
        });
    }
    Ok(list)
}

/// Unpacks the window's files and a copy of this exe; returns the copy's path. Files already
/// there with the right size are kept, so only the first window after an update pays for it.
fn unpack() -> Result<PathBuf, String> {
    let root = Paths::local().join("ui");
    let dir = root.join(WINDOW_FILES_ID);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries()? {
        let target = dir.join(entry.name);
        if std::fs::metadata(&target).is_ok_and(|m| m.len() == entry.size as u64) {
            continue;
        }
        let data = miniz_oxide::inflate::decompress_to_vec_with_limit(entry.deflated, entry.size)
            .map_err(|e| format!("{}: {e:?}", entry.name))?;
        if data.len() != entry.size {
            return Err(format!("{}: unpacked to the wrong size", entry.name));
        }
        write_atomically(&target, |tmp| std::fs::write(tmp, &data))?;
    }

    // The exe itself, so the window runs next to its files. Replaced when this exe changes
    // (`std::fs::copy` keeps the modified time, so size and time tell).
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let copy = dir.join("DeskInfo.exe");
    let same = |a: &Path, b: &Path| {
        let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
            return false;
        };
        a.len() == b.len() && a.modified().ok() == b.modified().ok()
    };
    if !same(&me, &copy)
        && let Err(e) = write_atomically(&copy, |tmp| std::fs::copy(&me, tmp).map(|_| ()))
    {
        // Another window may be running the old copy. It's the same build of the window
        // (same id), so it still works; the next window gets the new one.
        if !copy.is_file() {
            return Err(e);
        }
        log(&format!(
            "Using the existing {} for now: {e}",
            copy.display()
        ));
    }

    remove_old_versions(&root);
    Ok(copy)
}

/// Writes through a temporary file and renames it into place, so two DeskInfo processes
/// unpacking at once never see a half-written file.
fn write_atomically(
    target: &Path,
    write: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let tmp = target.with_extension(format!("{}.tmp", std::process::id()));
    // Files can sit in folders of their own (Assets\AppIcon.ico).
    let result = target
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| write(&tmp))
        .and_then(|()| std::fs::rename(&tmp, target));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("{}: {e}", target.display()))
}

/// Deletes the folders left by earlier versions of the window. One still in use (a window open
/// from an older DeskInfo) can't be deleted; it goes next time.
fn remove_old_versions(root: &Path) {
    let Ok(dirs) = std::fs::read_dir(root) else {
        return;
    };
    for dir in dirs.flatten() {
        if dir.file_name() != WINDOW_FILES_ID {
            let _ = std::fs::remove_dir_all(dir.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::write_atomically;

    /// A packed file in a folder of its own (`Assets\AppIcon.ico`) gets its folder made: the first
    /// window with an icon failed to unpack without this.
    #[test]
    fn writes_into_new_folders() {
        let root =
            std::env::temp_dir().join(format!("deskinfo-unpack-test-{}", std::process::id()));
        let target = root.join("Assets").join("AppIcon.ico");
        write_atomically(&target, |tmp| std::fs::write(tmp, b"icon")).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"icon");
        let _ = std::fs::remove_dir_all(&root);
    }
}
