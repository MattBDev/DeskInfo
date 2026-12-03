//! DeskInfo – system information on your wallpaper, done right for multi-monitor setups.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod export;
mod layout;
mod template;

#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod sysinfo;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod win;

#[cfg(not(windows))]
fn main() {
    eprintln!("DeskInfo runs on Windows only. (On other platforms only the unit tests are useful: cargo test)");
}

#[cfg(windows)]
fn main() {
    std::process::exit(app::run());
}

#[cfg(windows)]
pub use app::{load_config, open_settings, render_and_export, show_info_window};

#[cfg(windows)]
mod app {
    use crate::config::Config;
    use crate::win::{self, Paths, h, log};
    use crate::{engine, export, sysinfo, watch};
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "DeskInfo";

    const HELP: &str = r#"DeskInfo - system information on your wallpaper, done right for multi-monitor.

Usage: DeskInfo.exe [command] [--config <file>]

  (no command)          Render once and exit (like BgInfo).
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
  --settings            Open the settings app.
  --edit                Open the config file in Notepad.
  --info                Show the current values in a window.
  --info-json           Print the current values as JSON.
  --tokens [--json]     List the available {Tokens}.
  --fonts               List installed font families (one per line).
  --config <file>       Use a specific config file. Default: config.json next to the exe if
                        present, otherwise %APPDATA%\DeskInfo\config.json.
  --version

Log: %LOCALAPPDATA%\DeskInfo\deskinfo.log"#;

    struct Args(Vec<String>);
    impl Args {
        fn has(&self, flag: &str) -> bool {
            let alt = format!("/{}", flag.trim_start_matches('-'));
            self.0.iter().any(|a| a.eq_ignore_ascii_case(flag) || a.eq_ignore_ascii_case(&alt))
        }
        fn value(&self, flag: &str) -> Option<String> {
            let i = self.0.iter().position(|a| a.eq_ignore_ascii_case(flag))?;
            self.0.get(i + 1).filter(|v| !v.starts_with("--")).cloned()
        }
    }

    /// We're a GUI-subsystem exe (no console flashes at logon). If our output isn't redirected,
    /// borrow the parent's console so command-line use still prints.
    fn out(text: &str) {
        unsafe {
            let hnd = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
            if hnd == HANDLE::default() || hnd.is_invalid() {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
        use std::io::Write;
        let mut o = std::io::stdout();
        let _ = writeln!(o, "{text}");
        let _ = o.flush();
    }

    pub fn load_config(path: &Path) -> Config {
        // The file may be mid-save in an editor; retry briefly.
        for _ in 0..5 {
            match std::fs::read_to_string(path) {
                Ok(t) => {
                    return Config::from_json(&t).unwrap_or_else(|e| {
                        log(&format!("Config error in {} (using defaults): {e}", path.display()));
                        Config::default()
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        }
        Config::default()
    }

    fn ensure_config(path: &Path) -> Config {
        if !path.exists() {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(path, Config::default().to_json());
        }
        load_config(path)
    }

    /// Render + apply to the desktop, then write the inventory export if enabled.
    pub fn render_and_export(cfg: &Config, recapture: bool) -> windows_core::Result<()> {
        let o = engine::apply(
            cfg,
            &engine::Options {
                preview_dir: None,
                recapture,
                only: None,
                out_file: None,
                synthetic: None,
            },
        )?;
        write_export(cfg, &o.info);
        Ok(())
    }

    fn write_export(cfg: &Config, info: &crate::render::InfoBlock) {
        if !cfg.export.enabled || cfg.export.path.trim().is_empty() {
            return;
        }
        let fields: Vec<(String, String)> = info
            .rows
            .iter()
            .filter(|r| r.kind == crate::render::RowKind::Line)
            .map(|r| (r.label.clone(), r.value.clone()))
            .collect();
        let ts = win::iso(&win::now_local());
        let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
        let path = PathBuf::from(win::expand_env(&cfg.export.path));
        let rec = export::Record {
            timestamp: &ts,
            computer: &computer,
            fields: &fields,
        };
        if let Err(e) = export::write(&cfg.export, &path, &rec) {
            log(&format!("Export to {} failed: {e}", path.display()));
        }
    }

    fn info_block(cfg: &Config) -> crate::render::InfoBlock {
        let mut si = sysinfo::SysInfo::new(cfg.hide_virtual_adapters);
        crate::render::build_info(cfg, &mut si)
    }

    fn info_json(cfg: &Config) -> String {
        let b = info_block(cfg);
        let rows: Vec<_> = b
            .rows
            .iter()
            .map(|r| {
                let kind = match r.kind {
                    crate::render::RowKind::Line => "Line",
                    crate::render::RowKind::Separator => "Separator",
                    crate::render::RowKind::Spacer => "Spacer",
                };
                serde_json::json!({ "label": r.label, "value": r.value, "type": kind })
            })
            .collect();
        serde_json::json!({ "title": b.title, "rows": rows }).to_string()
    }

    /// BgInfo's popup: the WinUI info window if the settings app is installed alongside, else a message box.
    pub fn show_info_window(cfg_path: &Path) {
        let app = Paths::settings_app();
        if app.exists()
            && std::process::Command::new(&app)
                .arg("--info")
                .arg("--config")
                .arg(cfg_path)
                .spawn()
                .is_ok()
        {
            return;
        }
        let b = info_block(&load_config(cfg_path));
        let mut text = String::new();
        for r in &b.rows {
            if r.kind == crate::render::RowKind::Line {
                text.push_str(&format!("{}:\t{}\n", r.label, r.value.replace('\n', "\n\t")));
            }
        }
        unsafe { MessageBoxW(None, &h(&text), &h(&b.title), MB_OK | MB_ICONINFORMATION) };
    }

    pub fn open_settings(cfg_path: &Path) {
        let app = Paths::settings_app();
        if app.exists() && std::process::Command::new(&app).arg("--config").arg(cfg_path).spawn().is_ok() {
            return;
        }
        ensure_config(cfg_path);
        let _ = std::process::Command::new("notepad.exe").arg(cfg_path).spawn();
    }

    fn set_run_key(cmd: Option<&str>) -> bool {
        unsafe {
            match cmd {
                Some(c) => {
                    let data: Vec<u16> = c.encode_utf16().chain(Some(0)).collect();
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        &h(RUN_KEY),
                        &h(RUN_VALUE),
                        REG_SZ.0,
                        Some(data.as_ptr() as *const _),
                        (data.len() * 2) as u32,
                    )
                    .is_ok()
                }
                None => {
                    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &h(RUN_KEY), &h(RUN_VALUE));
                    true
                }
            }
        }
    }

    pub fn run() -> i32 {
        watch::trace("main");
        let a = Args(std::env::args().skip(1).collect());
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // The resident watcher never uses COM (drawing runs in child processes), so it doesn't
            // load it at all. Everything else needs it for IDesktopWallpaper, WIC and WMI.
            if !a.has("--watch") || a.has("--install") {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
        }

        if a.has("--help") || a.has("-h") || a.has("/?") {
            out(HELP);
            return 0;
        }
        if a.has("--version") {
            out(concat!("DeskInfo ", env!("CARGO_PKG_VERSION")));
            return 0;
        }
        if a.has("--tokens") {
            if a.has("--json") {
                let t: Vec<_> = sysinfo::TOKENS
                    .iter()
                    .map(|(n, d)| serde_json::json!({ "name": n, "description": d }))
                    .collect();
                let c: Vec<_> = sysinfo::CUSTOM
                    .iter()
                    .map(|(n, d)| serde_json::json!({ "syntax": n, "description": d }))
                    .collect();
                out(&serde_json::json!({ "tokens": t, "custom": c }).to_string());
            } else {
                let mut s = String::from("Built-in tokens:\n");
                for (n, d) in sysinfo::TOKENS {
                    s.push_str(&format!("  {{{n}}}{}{d}\n", " ".repeat(16usize.saturating_sub(n.len()))));
                }
                s.push_str("\nCustom tokens:\n");
                for (n, d) in sysinfo::CUSTOM {
                    s.push_str(&format!("  {n}\n      {d}\n"));
                }
                out(&s);
            }
            return 0;
        }

        if a.has("--fonts") {
            match crate::render::Gfx::new() {
                Ok(g) => out(&g.font_families().join("\n")),
                Err(e) => out(&format!("Error: {e}")),
            }
            return 0;
        }

        let cfg_path = a
            .value("--config")
            .map(|p| PathBuf::from(win::expand_env(&p)))
            .unwrap_or_else(Paths::default_config);
        let cfg_path = std::path::absolute(&cfg_path).unwrap_or(cfg_path);

        let result: Result<i32, String> = (|| {
            if a.has("--stop") {
                watch::signal_quit();
                return Ok(0);
            }
            if a.has("--restore") {
                watch::signal_quit();
                engine::restore().map_err(|e| e.to_string())?;
                return Ok(0);
            }
            if a.has("--uninstall") {
                set_run_key(None);
                watch::signal_quit();
                std::thread::sleep(std::time::Duration::from_millis(500));
                engine::restore().map_err(|e| e.to_string())?;
                out("DeskInfo removed from startup and your wallpaper was restored.");
                return Ok(0);
            }
            if a.has("--edit") {
                ensure_config(&cfg_path);
                let _ = std::process::Command::new("notepad.exe").arg(&cfg_path).spawn();
                return Ok(0);
            }
            if a.has("--settings") {
                open_settings(&cfg_path);
                return Ok(0);
            }
            if a.has("--info") {
                show_info_window(&cfg_path);
                return Ok(0);
            }
            if a.has("--info-json") {
                out(&info_json(&load_config(&cfg_path)));
                return Ok(0);
            }

            let cfg = if a.value("--config").is_some() {
                load_config(&cfg_path)
            } else {
                ensure_config(&cfg_path)
            };

            if let Some(reason) = a.value("--redraw") {
                // Internal: a redraw requested by the watcher, run in this short-lived process.
                watch::redraw(&cfg, reason.parse().unwrap_or(0));
                return Ok(0);
            }
            if a.has("--export") {
                write_export(&cfg, &info_block(&cfg));
                return Ok(0);
            }
            if a.has("--preview") {
                let dir = a.value("--preview").map(PathBuf::from);
                let file = a.value("--out").map(PathBuf::from);
                let dir = dir
                    .or_else(|| file.as_ref().and_then(|f| f.parent().map(Path::to_path_buf)))
                    .unwrap_or_else(|| PathBuf::from("."));
                let _ = std::fs::create_dir_all(&dir);
                let synthetic = a.value("--size").and_then(|s| {
                    let (w, h) = s
                        .to_ascii_lowercase()
                        .split_once('x')
                        .map(|(w, h)| (w.trim().parse().ok(), h.trim().parse().ok()))?;
                    Some((w?, h?, a.value("--dpi").and_then(|d| d.parse().ok()).unwrap_or(96u32)))
                });
                let monitor = a.value("--monitor").or_else(|| file.as_ref().map(|_| "primary".to_string()));
                let o = engine::apply(
                    &cfg,
                    &engine::Options {
                        preview_dir: Some(&dir),
                        recapture: false,
                        only: monitor.as_deref(),
                        out_file: file.as_deref(),
                        synthetic,
                    },
                )
                .map_err(|e| e.to_string())?;
                for f in &o.files {
                    out(&f.to_string_lossy());
                }
                return Ok(0);
            }
            if a.has("--install") {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let mut cmd = format!("\"{}\"", exe.display());
                if a.has("--watch") {
                    cmd.push_str(" --watch");
                }
                if a.value("--config").is_some() {
                    cmd.push_str(&format!(" --config \"{}\"", cfg_path.display()));
                }
                if !set_run_key(Some(&cmd)) {
                    return Err("Could not write the Run registry key".into());
                }
                out(&format!("Installed: DeskInfo will run at logon:\n  {cmd}"));
                if a.has("--watch") {
                    // Start the watcher in its own process so this command returns.
                    let mut c = std::process::Command::new(&exe);
                    c.arg("--watch");
                    if a.value("--config").is_some() {
                        c.arg("--config").arg(&cfg_path);
                    }
                    c.spawn().map_err(|e| e.to_string())?;
                    return Ok(0);
                }
            }
            if a.has("--watch") {
                return Ok(watch::run(cfg_path.clone()));
            }
            render_and_export(&cfg, a.has("--recapture")).map_err(|e| e.to_string())?;
            Ok(0)
        })();

        match result {
            Ok(code) => code,
            Err(e) => {
                log(&format!("Error: {e}"));
                out(&format!("Error: {e}\nSee {}", Paths::log().display()));
                1
            }
        }
    }
}
