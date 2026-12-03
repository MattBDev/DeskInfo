//! # Starting at logon
//!
//! Windows runs every program listed under the registry key
//! `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` when the user signs in.
//! "Installing" DeskInfo just means writing one value there; "uninstalling" deletes it. No
//! administrator rights are needed because the key belongs to the current user.
//!
//! The registry is Windows' central settings database, a tree of keys (like folders) holding named
//! values (like files). See `docs/guide/04-windows-concepts.md`.

use crate::win::to_hstring;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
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
/// `"C:\Tools\DeskInfo.exe" --watch --config "D:\cfg.json"`.
/// Paths are quoted so spaces in folder names don't split them.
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
    cmd
}
