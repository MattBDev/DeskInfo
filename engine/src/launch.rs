//! # Opening the windows
//!
//! `DeskInfo.exe --settings` and `--info` open their windows right here, in this process (see
//! `ui.rs`), and so does `DeskInfo.exe` with no command, which opens the settings window with
//! BgInfo's countdown ([`settings_with_countdown`]). When they can't (an engine-only `cargo build`, or someone copied only the exe and
//! not DeskInfo.dll and the Windows App Runtime files next to it), the settings fall back to the
//! config file in Notepad and the info window to a plain Windows message box.
//!
//! Starting another program (Notepad) is done with `std::process::Command`, which works much like
//! Java's `ProcessBuilder` or Python's `subprocess.Popen`.

use crate::commands::{ensure_config, info_block, load_config};
use crate::render::RowKind;
use crate::ui::{self, Outcome, Window};
use crate::win::{log, to_hstring};
use std::path::Path;
use std::process::Command;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};

/// Opens `window` if it can, with a countdown of `countdown` seconds (0 for none). Returns how it
/// ended, or `None` (after logging why) if it couldn't open, so the caller can fall back to
/// something simpler.
fn try_window(window: Window, config: &Path, countdown: u32) -> Option<Outcome> {
    if !ui::available() {
        // Without the runtime, runtime.rs has already logged what's missing and where to get it.
        if !ui::window_files_here() {
            log("This DeskInfo.exe was built without the settings window (an engine-only build).");
        }
        return None;
    }
    match ui::run(window, config, countdown) {
        Ok(outcome) => Some(outcome),
        Err(e) => {
            log(&format!("Couldn't open the window: {e}"));
            None
        }
    }
}

/// What `Bginfo.exe` does when it's started without `/timer:0`: show the settings window, and if
/// nobody touches it for `seconds`, draw and exit. Returns `true` when the caller should draw now:
/// the countdown ran out, or the window couldn't open (then drawing is what the user came for).
/// Clicking or typing in the window stops the countdown; the user then draws with
/// **Save and apply**, as with BgInfo's **Apply**.
pub fn settings_with_countdown(config: &Path, seconds: u32) -> bool {
    match try_window(Window::Settings, config, seconds) {
        Some(Outcome::Closed) => false,
        Some(Outcome::CountdownRanOut) => {
            log("Nobody touched the settings window before the countdown ran out: drawing.");
            true
        }
        None => true,
    }
}

/// BgInfo's popup with the current values. Uses the info window when it can; otherwise a plain
/// Windows message box.
pub fn show_info_window(config: &Path) {
    if try_window(Window::Info, config, 0).is_some() {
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

/// Opens the settings window, or the config file in Notepad when it can't.
pub fn open_settings(config: &Path) {
    if try_window(Window::Settings, config, 0).is_some() {
        return;
    }
    open_in_notepad(config);
}

/// Opens the config file in Notepad, creating it with the defaults first if needed.
pub fn open_in_notepad(config: &Path) {
    ensure_config(config);
    let _ = Command::new("notepad.exe").arg(config).spawn();
}
