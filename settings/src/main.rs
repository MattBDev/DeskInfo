//! # DeskInfo Settings
//!
//! The settings app: a WinUI 3 window (the same controls as Windows 11's own Settings app), built
//! in Rust with the *windows-reactor* library. It edits `config.json` and shows a live preview.
//!
//! - `app/`: the main settings window (start reading at `app/mod.rs`)
//! - `info.rs`: the small "current values" window (`--info`)
//! - `cli.rs`: runs DeskInfo.exe for anything that touches the system
//! - `native.rs`: file dialogs, clipboard and registry
//! - `config`: the engine's `config.rs`, shared so both programs agree on the file format
//!
//! See `docs/guide/06-settings-app.md`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
// The BgInfo importer is shared with the engine, like `config.rs` below.
#[path = "../../engine/src/bgi.rs"]
#[allow(dead_code)]
mod bgi;
#[cfg(windows)]
mod cli;
#[path = "../../engine/src/config.rs"]
#[allow(dead_code)]
mod config;
#[cfg(windows)]
mod info;
#[cfg(windows)]
mod native;
// Shared with the engine: turning BgInfo's pictures into PNG files, used by `bgi.rs`.
#[path = "../../engine/src/picture.rs"]
#[allow(dead_code)]
mod picture;
// Shared with the engine: reading and writing `{picture:...}` tokens.
#[path = "../../engine/src/template.rs"]
#[allow(dead_code)]
mod template;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--config"))
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(cli::default_config);
    let result = if args.iter().any(|a| a.eq_ignore_ascii_case("--info")) {
        windows_reactor::App::run_component::<info::InfoWindow>(info::Args { config })
    } else {
        windows_reactor::App::run_component::<app::Settings>(app::Args { config })
    };
    if let Err(e) = result {
        let log = cli::log_file();
        let _ = std::fs::create_dir_all(log.parent().unwrap());
        let _ = std::fs::write(log.with_file_name("settings-error.txt"), format!("{e:?}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("DeskInfo settings only runs on Windows.");
}
