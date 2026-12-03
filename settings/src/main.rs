//! DeskInfo settings: a WinUI 3 app built with windows-reactor (Rust). See docs/NOTES.md.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod cli;
#[path = "../../engine/src/config.rs"]
#[allow(dead_code)]
mod config;
#[cfg(windows)]
mod info;
#[cfg(windows)]
mod native;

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
