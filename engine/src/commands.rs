//! # Running a command
//!
//! `main.rs` turns the command line into a [`Command`] (see `cli.rs`) and hands it to [`run`]
//! here. `run` is one big `match`: one arm per command, each a few lines that call into the
//! module that does the real work. Read it as the table of contents of the whole program.
//!
//! This file also holds the small helpers several commands share: loading the config, collecting
//! the information to show, writing the inventory export, and printing to the console.

use crate::cli::{Command, Invocation, PreviewArgs};
use crate::config::Config;
use crate::render::{InfoBlock, RowKind};
use crate::win::{self, Paths, log};
use crate::{engine, export, install, launch, sysinfo, unpack, watch};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleWindow, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};

const HELP: &str = r#"DeskInfo - system information on your wallpaper, done right for multi-monitor.

Usage: DeskInfo.exe [command] [--config <file>]
       DeskInfo.exe [<file>] [/timer:N] [/popup] [/silent] [/log:<file>]   (BgInfo's switches)

  (no command)          Like Bginfo.exe: open the settings window and, if you don't touch it
                        within 10 seconds, draw and exit. Clicking or typing stops the countdown.
  /timer:N              Count down N seconds instead. /timer:0 draws at once with no window
                        (what logon scripts use); 300 or more turns the countdown off.
  <file>                A profile (.json or BgInfo .bgi), the same as --config <file>.
  /popup                Show the current values in a window (same as --info).
  /silent               Never show an error in a message box (it's still logged).
  /log:<file>           Also write errors to this file; implies /silent.
                        (/nolicprompt and /accepteula are accepted; /taskbar, /all and /rtf
                        aren't supported.)
  --watch               Stay resident (one thread, no polling) and redraw when monitors are
                        docked/undocked, resolution/DPI changes, the IP changes, the session is
                        unlocked or resumed, the config is saved, or you pick a new wallpaper.
  --install [--watch]   Start automatically at logon (HKCU Run key), then render now.
  --uninstall           Remove from logon, stop the watcher and restore your wallpaper.
  --restore             Put your original wallpaper back (stays installed).
  --stop                Stop a running --watch instance.
  --recapture           Treat the current wallpaper as the new original, then render.
  --preview <folder>    Write the per-monitor images to a folder; don't change the desktop.
  --out <file.png>      With --preview: write one monitor (--monitor primary|N) to this file.
  --size WxH [--dpi N]  With --preview: render a made-up display instead of the real ones.
  --export              Only write the inventory export (see the "export" section of the config).
  --settings            Open the settings window.
  --edit                Open the config file in Notepad.
  --info                Show the current values in a window.
  --info-json           Print the current values as JSON.
  --import-bgi <file>   Convert a BgInfo .bgi file and print it as JSON ({config, notes}).
  --tokens [--json]     List the available {Tokens}.
  --fonts               List installed font families (one per line).
  --config <file>       Use a specific config file. Default: config.json next to the exe if
                        present, otherwise %APPDATA%\DeskInfo\config.json.
  --version

Log: %LOCALAPPDATA%\DeskInfo\deskinfo.log"#;

/// Runs one command and returns the process exit code (0 = success, like `System.exit(0)`).
pub fn run(invocation: Invocation) -> i32 {
    let Invocation {
        command,
        config,
        silent,
        log_file,
    } = invocation;
    // Errors from the BgInfo-style starts (a double-click, a shortcut, a logon script) may have no
    // console to go to: those show a message box unless /silent, as BgInfo's do.
    let error_box =
        !silent && matches!(command, Command::Countdown { .. } | Command::Render { .. });

    // Commands that don't need a config file.
    match &command {
        Command::Help => {
            print(HELP);
            return 0;
        }
        Command::Version => {
            print(concat!("DeskInfo ", env!("CARGO_PKG_VERSION")));
            return 0;
        }
        Command::Tokens { json } => {
            print(&tokens_text(*json));
            return 0;
        }
        Command::ImportBgi(file) => {
            return match import_bgi_json(Path::new(file)) {
                Ok(json) => {
                    print(&json);
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            };
        }
        Command::Unsupported(switch) => {
            let text = format!(
                "DeskInfo doesn't support BgInfo's {switch} switch. See DeskInfo.exe --help."
            );
            log(&text);
            report_error(&text, !silent, log_file.as_deref());
            return 2;
        }
        Command::Fonts => {
            match crate::render::Gfx::new() {
                Ok(gfx) => print(&gfx.font_families().join("\n")),
                Err(e) => print(&format!("Error: {e}")),
            }
            return 0;
        }
        _ => {}
    }

    // Everything else works with a config file: the one given with --config, or the default.
    let config_given = config.is_some();
    let config_path = config
        .map(|p| PathBuf::from(win::expand_env(&p)))
        .unwrap_or_else(Paths::default_config);
    let config_path = std::path::absolute(&config_path).unwrap_or(config_path);

    // The windows of a single-file DeskInfo.exe run from its unpacked files (unpack.rs).
    if matches!(
        command,
        Command::Settings | Command::Info | Command::Countdown { .. }
    ) && let Some(code) = unpack::delegate(&config_path)
    {
        return code;
    }

    // The `?` operator inside means "if this failed, stop and return the error", much like an
    // exception propagating up in Java. The closure collects all those errors in one place.
    let result: Result<i32, String> = (|| {
        match command {
            Command::Stop => watch::signal_quit(),
            Command::Restore => {
                watch::signal_quit();
                engine::restore().map_err(|e| e.to_string())?;
            }
            Command::Uninstall => {
                install::remove_run_entry();
                watch::signal_quit();
                std::thread::sleep(Duration::from_millis(500)); // let the watcher exit first
                engine::restore().map_err(|e| e.to_string())?;
                print("DeskInfo removed from startup and your wallpaper was restored.");
            }
            Command::Edit => launch::open_in_notepad(&config_path),
            Command::Settings => launch::open_settings(&config_path),
            Command::Info => launch::show_info_window(&config_path),
            Command::InfoJson => print(&info_json(&load_config(&config_path))),
            other => return run_with_config(other, &config_path, config_given),
        }
        Ok(0)
    })();

    match result {
        Ok(code) => code,
        Err(e) => {
            log(&format!("Error: {e}"));
            report_error(
                &format!("Error: {e}\nSee {}", Paths::log().display()),
                error_box,
                log_file.as_deref(),
            );
            1
        }
    }
}

/// Tells the user about an error: on the console if there is one, otherwise in a message box when
/// `boxed`; and in BgInfo's `/log:<file>` when one was given.
fn report_error(text: &str, boxed: bool, log_file: Option<&str>) {
    if let Some(file) = log_file {
        use std::io::Write;
        let path = win::expand_env(file);
        let line = format!(
            "{} DeskInfo: {}\r\n",
            win::iso(&win::now_local()),
            text.replace('\n', " ")
        );
        if let Err(e) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(line.as_bytes()))
        {
            log(&format!("Couldn't write to the /log file {path}: {e}"));
        }
    }
    if !boxed || has_console() {
        print(text);
        return;
    }
    // SAFETY: a standard blocking dialog; both strings live until it returns.
    unsafe {
        MessageBoxW(
            None,
            &win::to_hstring(text),
            windows::core::w!("DeskInfo"),
            MB_OK | MB_ICONWARNING,
        );
    }
}

/// Is there somewhere for [`print`] to write: a file or pipe, or the terminal we were started
/// from? (A double-click or a logon start has neither.)
fn has_console() -> bool {
    // SAFETY: these only query or change which console this process is connected to.
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
        (stdout != HANDLE::default() && !stdout.is_invalid())
            || !GetConsoleWindow().is_invalid()
            || AttachConsole(ATTACH_PARENT_PROCESS).is_ok()
    }
}

/// The commands that render or export. They need the config loaded first; when no `--config` was
/// given, a default `config.json` is created so the user has something to edit.
fn run_with_config(
    command: Command,
    config_path: &Path,
    config_given: bool,
) -> Result<i32, String> {
    let cfg = if config_given {
        load_config(config_path)
    } else {
        ensure_config(config_path)
    };
    match command {
        Command::Redraw(reasons) => watch::redraw(&cfg, reasons),
        Command::Export => write_export(&cfg, &info_block(&cfg)),
        Command::Preview(args) => preview(&cfg, &args)?,
        Command::Install { watch, recapture } => {
            let exe = Paths::program();
            let line = install::run_command_line(&exe, watch, config_given.then_some(config_path));
            if !install::add_run_entry(&line) {
                return Err("Could not write the Run registry key".into());
            }
            print(&format!("Installed: DeskInfo will run at logon:\n  {line}"));
            if watch {
                // Start the watcher as its own process so this command can return.
                let mut child = std::process::Command::new(&exe);
                child.arg("--watch");
                if config_given {
                    child.arg("--config").arg(config_path);
                }
                child.spawn().map_err(|e| e.to_string())?;
            } else {
                render_and_export(&cfg, recapture).map_err(|e| e.to_string())?;
            }
        }
        Command::Watch => return Ok(watch::run(config_path.to_path_buf())),
        Command::Countdown { seconds } => {
            install::upgrade_run_entry();
            if launch::settings_with_countdown(config_path, seconds) {
                // Read it again: the window may have converted or saved it.
                let cfg = load_config(config_path);
                render_and_export(&cfg, false).map_err(|e| e.to_string())?;
            }
        }
        Command::Render { recapture } => {
            render_and_export(&cfg, recapture).map_err(|e| e.to_string())?
        }
        // The other commands were handled in `run` before we got here.
        _ => {}
    }
    Ok(0)
}

/// `--preview`: renders PNG files and prints their paths, without touching the desktop.
fn preview(cfg: &Config, args: &PreviewArgs) -> Result<(), String> {
    let _ = std::fs::create_dir_all(&args.dir);
    let options = engine::Options {
        preview_dir: Some(&args.dir),
        recapture: false,
        only: args.monitor.as_deref(),
        out_file: args.out_file.as_deref(),
        synthetic: args.size,
    };
    let outcome = engine::apply(cfg, &options).map_err(|e| e.to_string())?;
    for file in &outcome.files {
        print(&file.to_string_lossy());
    }
    Ok(())
}

/// The text for `--tokens`: a readable table, or JSON for the settings window.
fn tokens_text(json: bool) -> String {
    if json {
        let tokens: Vec<_> = sysinfo::TOKENS
            .iter()
            .map(|(name, description)| serde_json::json!({ "name": name, "description": description }))
            .collect();
        let custom: Vec<_> = sysinfo::CUSTOM
            .iter()
            .map(|(syntax, description)| serde_json::json!({ "syntax": syntax, "description": description }))
            .collect();
        return serde_json::json!({ "tokens": tokens, "custom": custom }).to_string();
    }
    let mut text = String::from("Built-in tokens:\n");
    for (name, description) in sysinfo::TOKENS {
        let padding = " ".repeat(16usize.saturating_sub(name.len()));
        text.push_str(&format!("  {{{name}}}{padding}{description}\n"));
    }
    text.push_str("\nCustom tokens:\n");
    for (syntax, description) in sysinfo::CUSTOM {
        text.push_str(&format!("  {syntax}\n      {description}\n"));
    }
    text
}

/// Prints a line for the user.
///
/// DeskInfo is built as a "GUI" program so that no black console window flashes up at logon. The
/// catch: GUI programs aren't connected to the terminal they were started from. If our output
/// isn't already going somewhere (a file or a pipe), we attach to the parent's console first, so
/// typing `DeskInfo.exe --help` in a terminal still shows the text.
pub fn print(text: &str) {
    // SAFETY: both calls only query or change which console this process is connected to.
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
        if stdout == HANDLE::default() || stdout.is_invalid() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

/// Reads the config file. A missing file gives the defaults; a broken one gives the defaults and a
/// log entry. If the file is locked (an editor may be saving it right now), it tries again a few
/// times before giving up.
pub fn load_config(path: &Path) -> Config {
    let mut config = read_config(path);
    config.base_dir = path.parent().map(Path::to_path_buf);
    config
}

fn read_config(path: &Path) -> Config {
    if crate::bgi::is_bgi(path) {
        return load_bgi(path);
    }
    for _ in 0..5 {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                return Config::from_json(&text).unwrap_or_else(|e| {
                    log(&format!(
                        "Config error in {} (using defaults): {e}",
                        path.display()
                    ));
                    Config::default()
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    Config::default()
}

/// `--import-bgi`: converts a BgInfo file for the settings window. Prints
/// `{"config": {...}, "notes": ["...", ...]}`; the pictures are written to DeskInfo's pictures
/// folder and the config refers to them by full path until the profile is saved.
fn import_bgi_json(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let mut import = crate::bgi::import(&bytes)?;
    crate::bgi::save_pictures(&mut import, &win::Paths::local().join("pictures"));
    let config: serde_json::Value =
        serde_json::from_str(&import.config.to_json()).map_err(|e| e.to_string())?;
    let out = serde_json::json!({ "config": config, "notes": import.notes });
    serde_json::to_string_pretty(&out).map_err(|e| e.to_string())
}

/// Reads a BgInfo `.bgi` file and converts it (see `bgi.rs`). What couldn't be converted is
/// written to the log. The `.bgi` file itself is never changed.
fn load_bgi(path: &Path) -> Config {
    let result = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| crate::bgi::import(&bytes));
    match result {
        Ok(mut import) => {
            // The pictures go in DeskInfo's own folder: the .bgi's folder may be read-only.
            crate::bgi::save_pictures(&mut import, &win::Paths::local().join("pictures"));
            // Once per run: `--watch` reloads the file on every redraw.
            static TIP_SHOWN: std::sync::Once = std::sync::Once::new();
            TIP_SHOWN.call_once(|| {
                log(&format!(
                    "{}: read as a BgInfo file. Open it in the settings window and save it as \
                     .json: it then loads faster and you can edit it.",
                    path.display()
                ))
            });
            for note in &import.notes {
                log(&format!("{}: {note}", path.display()));
            }
            import.config
        }
        Err(e) => {
            log(&format!(
                "Couldn't read {} (using defaults): {e}",
                path.display()
            ));
            Config::default()
        }
    }
}

/// Like [`load_config`], but first writes a default `config.json` if there isn't one.
pub fn ensure_config(path: &Path) -> Config {
    if !path.exists() {
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
        let _ = std::fs::write(path, Config::default().to_json());
    }
    load_config(path)
}

/// The main job: draw the info on every monitor's wallpaper, then write the inventory export if
/// it's turned on.
pub fn render_and_export(cfg: &Config, recapture: bool) -> windows_core::Result<()> {
    let options = engine::Options {
        preview_dir: None,
        recapture,
        only: None,
        out_file: None,
        synthetic: None,
    };
    let outcome = engine::apply(cfg, &options)?;
    write_export(cfg, &outcome.info);
    Ok(())
}

/// Appends (or overwrites) one row in the inventory file, if exporting is turned on.
fn write_export(cfg: &Config, info: &InfoBlock) {
    if !cfg.export.enabled || cfg.export.path.trim().is_empty() {
        return;
    }
    let info = info.clone().without_pictures();
    let fields: Vec<(String, String)> = info
        .rows
        .iter()
        .filter(|r| r.kind == RowKind::Line)
        .map(|r| (r.label.clone(), r.value.clone()))
        .collect();
    let timestamp = win::iso(&win::now_local());
    let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    let path = PathBuf::from(win::expand_env(&cfg.export.path));
    let record = export::Record {
        timestamp: &timestamp,
        computer: &computer,
        fields: &fields,
    };
    if let Err(e) = export::write(&cfg.export, &path, &record) {
        log(&format!("Export to {} failed: {e}", path.display()));
    }
}

/// Collects the system information and fills in every line of the config, as text (without
/// pictures).
pub fn info_block(cfg: &Config) -> InfoBlock {
    let mut source = sysinfo::SysInfo::new(cfg.hide_virtual_adapters);
    crate::render::build_info(cfg, &mut source).without_pictures()
}

/// The filled-in lines as JSON, for `--info-json` (the settings window reads this).
fn info_json(cfg: &Config) -> String {
    let info = info_block(cfg);
    let rows: Vec<_> = info
        .rows
        .iter()
        .map(|r| {
            let kind = match r.kind {
                RowKind::Line => "Line",
                RowKind::Separator => "Separator",
                RowKind::Spacer => "Spacer",
            };
            serde_json::json!({ "label": r.label, "value": r.value, "type": kind })
        })
        .collect();
    serde_json::json!({ "title": info.title, "rows": rows }).to_string()
}
