//! # Values from files and scripts
//!
//! `{file:...}`, `{fileversion:...}`, `{filetime:...}` and `{script:...}`. Each returns "" when
//! the file is missing or unreadable, so a broken path shows as an empty value, not an error.

use crate::win::{self, to_hstring};
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};

/// Files and script output larger than this are ignored or cut off (64 KB).
const MAX_BYTES: usize = 64 * 1024;
/// A script still running after this long is stopped.
const SCRIPT_TIME_LIMIT: Duration = Duration::from_secs(10);
/// Windows counts file times in 100-nanosecond steps since 1 January 1601. This is how many of
/// those steps there are between then and 1 January 1970, where Rust's clock starts.
const FILETIME_AT_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
/// A process-creation flag: run without opening a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The text in a small file, trimmed.
pub fn contents(path: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= MAX_BYTES => decode_text(&bytes).trim().to_string(),
        _ => String::new(),
    }
}

/// Turns file bytes into text. Handles UTF-16 with a "byte order mark" (what PowerShell 5's
/// `Out-File` writes) and UTF-8 with or without one.
fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        // UTF-16 "little endian": every two bytes make one 16-bit unit, low byte first.
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let without_bom = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(without_bom).into_owned()
    }
}

/// A program's version number, like `10.0.26100.1`.
pub fn version(path: &str) -> String {
    let path_w = to_hstring(path);
    // SAFETY: the same two-step as other Windows text functions: ask the size, make a buffer,
    // fill it. `VerQueryValueW` then gives us a pointer *into* that buffer (`found`), to a
    // `VS_FIXEDFILEINFO` struct; we read it while `data` is still alive.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path_w, None);
        if size == 0 {
            return String::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(&path_w, None, size, data.as_mut_ptr() as *mut _).is_err() {
            return String::new();
        }
        let mut found = std::ptr::null_mut();
        let mut length = 0u32;
        let ok = VerQueryValueW(
            data.as_ptr() as *const _,
            &to_hstring("\\"),
            &mut found,
            &mut length,
        );
        if !ok.as_bool() || found.is_null() {
            return String::new();
        }
        let info = &*(found as *const VS_FIXEDFILEINFO);
        // Each 32-bit field holds two 16-bit parts: `>> 16` takes the high one, `& 0xFFFF` the low.
        format!(
            "{}.{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 0xFFFF,
            info.dwFileVersionLS >> 16,
            info.dwFileVersionLS & 0xFFFF
        )
    }
}

/// When the file was last changed, in local time.
pub fn modified_time(path: &str) -> String {
    let since_1970 = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let Some(since_1970) = since_1970 else {
        return String::new();
    };
    let filetime = since_1970.as_nanos() as u64 / 100 + FILETIME_AT_UNIX_EPOCH;
    win::filetime_to_local(win::u64_to_filetime(filetime))
        .map(|time| win::format_local(&time))
        .unwrap_or_default()
}

/// Runs a script without a window and returns what it printed (at most 64 KB, at most 10 s).
pub fn run_script(path: &str) -> String {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    let Some(mut command) = script_command(path) else {
        return String::new();
    };
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let Ok(mut child) = child else {
        return String::new();
    };

    // Read the output on a second thread. If we only read after the script ends, a script that
    // prints a lot could fill the pipe and wait for us forever while we wait for it.
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        let _ = stdout
            .by_ref()
            .take(MAX_BYTES as u64)
            .read_to_end(&mut bytes);
        bytes
    });

    let deadline = Instant::now() + SCRIPT_TIME_LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break, // finished
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                win::log(&format!("Script timed out: {path}"));
                break;
            }
        }
    }
    let bytes = reader.join().unwrap_or_default();
    String::from_utf8_lossy(&bytes)
        .replace("\r\n", "\n")
        .trim()
        .to_string()
}

/// The program that runs this kind of script, with its arguments. `None` for unknown types.
fn script_command(path: &str) -> Option<std::process::Command> {
    use std::process::Command;
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut command;
    match extension.as_str() {
        "ps1" => {
            command = Command::new("powershell.exe");
            command.args(["-NoProfile", "-NonInteractive", "-File", path]);
        }
        "vbs" | "js" => {
            // //B hides error dialogs and prompts; WScript.Echo output still reaches us.
            command = Command::new("cscript.exe");
            command.args(["//NoLogo", "//B", path]);
        }
        "cmd" | "bat" => {
            command = Command::new("cmd.exe");
            command.args(["/d", "/c", path]);
        }
        _ => return None,
    }
    Some(command)
}
