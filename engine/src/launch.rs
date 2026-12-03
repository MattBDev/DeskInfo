//! # Opening the other windows
//!
//! DeskInfo.exe has no windows of its own (it draws on the desktop). For anything the user looks
//! at, it starts another program: the settings app (`Settings\DeskInfoSettings.exe`), its
//! `--info` window, or Notepad when the settings app isn't installed.
//!
//! Starting a program is done with `std::process::Command`, which works much like Java's
//! `ProcessBuilder` or Python's `subprocess.Popen`.

use crate::commands::{ensure_config, info_block, load_config};
use crate::render::RowKind;
use crate::win::{Paths, to_hstring};
use std::path::Path;
use std::process::Command;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};

/// Tries to start the settings app with `extra_args`. Returns `false` if it isn't installed or
/// won't start, so the caller can fall back to something simpler.
fn start_settings_app(extra_args: &[&str], config: &Path) -> bool {
    let app = Paths::settings_app();
    app.exists()
        && Command::new(&app)
            .args(extra_args)
            .arg("--config")
            .arg(config)
            .spawn()
            .is_ok()
}

/// BgInfo's popup with the current values. Uses the settings app's info window when it's there;
/// otherwise a plain Windows message box.
pub fn show_info_window(config: &Path) {
    if start_settings_app(&["--info"], config) {
        return;
    }
    let info = info_block(&load_config(config));
    let mut text = String::new();
    for row in info.rows.iter().filter(|r| r.kind == RowKind::Line) {
        // Values with several lines (like two IP addresses) are indented under their label.
        text.push_str(&format!(
            "{}:\t{}\n",
            row.label,
            row.value.replace('\n', "\n\t")
        ));
    }
    // SAFETY: a standard blocking dialog; both strings live until it returns.
    unsafe {
        MessageBoxW(
            None,
            &to_hstring(&text),
            &to_hstring(&info.title),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// Opens the settings app, or the config file in Notepad when the app isn't installed.
pub fn open_settings(config: &Path) {
    if start_settings_app(&[], config) {
        return;
    }
    open_in_notepad(config);
}

/// Opens the config file in Notepad, creating it with the defaults first if needed.
pub fn open_in_notepad(config: &Path) {
    ensure_config(config);
    let _ = Command::new("notepad.exe").arg(config).spawn();
}
