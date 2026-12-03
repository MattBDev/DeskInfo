//! # Asking DeskInfo.exe to do things
//!
//! The settings app never draws wallpapers or changes system settings itself. It runs
//! `DeskInfo.exe` with the right command-line flags (`--preview`, `--install`, `--fonts`...)
//! and reads its output, like calling another program with Java's `ProcessBuilder`. That way
//! there is exactly one piece of code that does each job, and the settings app stays small.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A process-creation flag: don't open a console window for DeskInfo.exe.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// DeskInfo.exe lives one folder up (zip layout: DeskInfo.exe + Settings\), or next to us in dev builds.
pub fn engine() -> PathBuf {
    let dir = exe_dir();
    for c in [
        dir.parent().map(|p| p.join("DeskInfo.exe")),
        Some(dir.join("DeskInfo.exe")),
    ]
    .into_iter()
    .flatten()
    {
        if c.exists() {
            return c;
        }
    }
    dir.join("..").join("DeskInfo.exe")
}

/// Same rule as the engine: a config.json next to DeskInfo.exe (portable) wins over %APPDATA%.
pub fn default_config() -> PathBuf {
    let portable = engine().with_file_name("config.json");
    if portable.exists() {
        return portable;
    }
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    appdata.join("DeskInfo").join("config.json")
}

pub fn log_file() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    local.join("DeskInfo").join("deskinfo.log")
}

pub fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join("DeskInfo-settings");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Runs DeskInfo.exe and returns its stdout, or an error with whatever it printed.
pub fn run(args: &[&str]) -> Result<String, String> {
    let exe = engine();
    let out = Command::new(&exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Couldn't start {}: {e}", exe.display()))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(text)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { text } else { err })
    }
}

pub fn run_with_config(args: &[&str], config: &Path) -> Result<String, String> {
    let c = config.to_string_lossy().to_string();
    let mut v: Vec<&str> = args.to_vec();
    v.extend(["--config", &c]);
    run(&v)
}

/// Renders the primary monitor with an unsaved config and returns the PNG bytes.
pub fn preview(config_json: &str) -> Result<Vec<u8>, String> {
    let dir = temp_dir();
    let cfg = dir.join("preview.json");
    let png = dir.join("preview.png");
    std::fs::write(&cfg, config_json).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&png);
    let p = png.to_string_lossy().to_string();
    run_with_config(&["--preview", "--monitor", "primary", "--out", &p], &cfg)?;
    std::fs::read(&png).map_err(|e| format!("No preview image: {e}"))
}

pub fn open(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

pub fn open_in_notepad(path: &Path) {
    let _ = Command::new("notepad.exe").arg(path).spawn();
}
