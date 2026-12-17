//! # Starting at logon
//!
//! Windows runs every program listed under the registry key
//! `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` when the user signs in.
//! "Installing" DeskInfo just means writing one value there; "uninstalling" deletes it. No
//! administrator rights are needed because the key belongs to the current user.
//!
//! The registry is Windows' central settings database, a tree of keys (like folders) holding named
//! values (like files). See `docs/guide/04-windows-concepts.md`.

use crate::win::{log, to_hstring};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "DeskInfo";

/// Writes `command_line` as DeskInfo's Run entry. Returns `false` if Windows refused.
pub fn add_run_entry(command_line: &str) -> bool {
    // The registry stores text as UTF-16 (two bytes per character) with a 0 at the end, which is
    // how C marks where a string stops. `encode_utf16` gives the characters; `chain(Some(0))` adds
    // the terminating zero. See `docs/guide/03-pointers-strings-structs.md`.
    let data: Vec<u16> = command_line.encode_utf16().chain(Some(0)).collect();
    let size_in_bytes = (data.len() * 2) as u32;
    // SAFETY: `data` stays alive until the call returns, and we pass its real length in bytes.
    // The function only reads from the pointer; it copies the text into the registry.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &to_hstring(RUN_KEY),
            &to_hstring(RUN_VALUE),
            REG_SZ.0,
            Some(data.as_ptr() as *const _),
            size_in_bytes,
        )
        .is_ok()
    }
}

/// DeskInfo's Run entry, if there is one.
pub fn run_entry() -> Option<String> {
    let (key, value) = (to_hstring(RUN_KEY), to_hstring(RUN_VALUE));
    let mut size = 0u32;
    // SAFETY: the first call only asks for the size in bytes; the second writes at most that many
    // bytes into `buffer`, which is at least that big.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..end]))
    }
}

/// Before DeskInfo 2.0, `DeskInfo.exe` with no command drew and exited, so `--install` wrote a
/// Run entry with no command. Now that opens BgInfo's countdown window, so such an entry gets
/// `/timer:0 /silent` added. Called when the countdown window opens, which is the first time an
/// old entry would show the window at logon.
pub fn upgrade_run_entry() {
    let Some(line) = run_entry() else { return };
    if let Some(upgraded) = upgraded_run_line(&line)
        && add_run_entry(&upgraded)
    {
        log(&format!(
            "Updated the logon entry so it draws without a window: {upgraded}"
        ));
    }
}

/// The new Run line for an old one with no command, or `None` if it already has one.
fn upgraded_run_line(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let has_command = [
        "--watch",
        "timer",
        "--recapture",
        "--settings",
        "--info",
        "popup",
    ]
    .iter()
    .any(|c| lower.contains(c));
    (!has_command).then(|| format!("{line} {BGINFO_RENDER}"))
}

/// What a logon entry adds to draw with no window and no error boxes: BgInfo's own switches.
const BGINFO_RENDER: &str = "/timer:0 /silent";

/// Deletes DeskInfo's Run entry. Missing is fine: the result is the same.
pub fn remove_run_entry() {
    // SAFETY: plain call with two strings that live until it returns.
    unsafe {
        let _ = RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            &to_hstring(RUN_KEY),
            &to_hstring(RUN_VALUE),
        );
    }
}

/// Builds the command line stored in the Run key, for example
/// `"C:\Tools\DeskInfo.exe" --watch --config "D:\cfg.json"`, or without `--watch`
/// `"C:\Tools\DeskInfo.exe" --config "D:\cfg.json" /timer:0 /silent` (BgInfo's switches for "draw,
/// no window, no error boxes"). Paths are quoted so spaces in folder names don't split them.
pub fn run_command_line(
    exe: &std::path::Path,
    watch: bool,
    config: Option<&std::path::Path>,
) -> String {
    let mut cmd = format!("\"{}\"", exe.display());
    if watch {
        cmd.push_str(" --watch");
    }
    if let Some(path) = config {
        cmd.push_str(&format!(" --config \"{}\"", path.display()));
    }
    if !watch {
        cmd.push(' ');
        cmd.push_str(BGINFO_RENDER);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn logon_line_draws_without_a_window() {
        let exe = Path::new(r"C:\Tools\DeskInfo.exe");
        assert_eq!(
            run_command_line(exe, false, None),
            r#""C:\Tools\DeskInfo.exe" /timer:0 /silent"#
        );
        assert_eq!(
            run_command_line(exe, true, Some(Path::new(r"D:\a b.json"))),
            r#""C:\Tools\DeskInfo.exe" --watch --config "D:\a b.json""#
        );
    }

    #[test]
    fn old_logon_lines_are_upgraded_once() {
        let old = r#""C:\Tools\DeskInfo.exe" --config "D:\a.json""#;
        let new = upgraded_run_line(old).expect("an entry with no command is upgraded");
        assert_eq!(new, format!("{old} /timer:0 /silent"));
        assert_eq!(upgraded_run_line(&new), None);
        assert_eq!(upgraded_run_line(r#""C:\DeskInfo.exe" --watch"#), None);
    }
}
