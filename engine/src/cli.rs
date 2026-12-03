//! # Command-line parsing
//!
//! Turns the words typed after `DeskInfo.exe` (for example `--preview --size 1920x1080`) into a
//! [`Command`] value. Nothing here touches Windows, so it is plain, testable Rust: the tests at the
//! bottom run on any computer with `cargo test`.
//!
//! The rest of the program never looks at the raw arguments again. `main.rs` asks this module for a
//! `Command` and then uses a `match` to run it ("parse, then dispatch"). If you know Java, think of
//! `Command` as a small sealed class hierarchy: each variant is one kind of request, and some
//! variants carry extra data (like `Preview`, which carries a [`PreviewArgs`]).
//!
//! See `docs/guide/02-rust-for-java-and-python.md` for how Rust `enum`s and `match` work.

use std::path::PathBuf;

/// Everything the user asked for on the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    /// What to do.
    pub command: Command,
    /// The raw `--config <file>` value, if one was given. `None` means "use the default config".
    pub config: Option<String>,
}

/// One thing DeskInfo can be asked to do. Exactly one is chosen per run.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `--help`: print the usage text.
    Help,
    /// `--version`: print the version number.
    Version,
    /// `--tokens [--json]`: list the `{Fields}` that can be used in a line.
    Tokens { json: bool },
    /// `--fonts`: list installed font families.
    Fonts,
    /// `--stop`: ask a running watcher to exit.
    Stop,
    /// `--restore`: put the user's original wallpaper back.
    Restore,
    /// `--uninstall`: remove from logon, stop the watcher, restore the wallpaper.
    Uninstall,
    /// `--edit`: open the config file in Notepad.
    Edit,
    /// `--settings`: open the settings app.
    Settings,
    /// `--info`: show the current values in a window.
    Info,
    /// `--info-json`: print the current values as JSON (used by the settings app).
    InfoJson,
    /// `--redraw <reasons>`: internal. A redraw the watcher asked for, run in a child process.
    /// The number is a set of "reason" bits (see `watch.rs`).
    Redraw(u32),
    /// `--export`: only write the inventory file.
    Export,
    /// `--preview ...`: render PNG files without changing the desktop.
    Preview(PreviewArgs),
    /// `--install [--watch]`: start at logon. Without `--watch` it also renders right away.
    Install { watch: bool, recapture: bool },
    /// `--watch`: stay running and redraw when something changes.
    Watch,
    /// No command: render once and exit (what BgInfo does). `--recapture` first forgets the
    /// remembered original wallpaper and uses whatever is on screen now.
    Render { recapture: bool },
}

/// The options that go with `--preview`.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewArgs {
    /// Folder for the PNG files.
    pub dir: PathBuf,
    /// `--out file.png`: write exactly one monitor to this file.
    pub out_file: Option<PathBuf>,
    /// `--monitor primary|N`: which monitor to draw (all of them if `None`).
    pub monitor: Option<String>,
    /// `--size WxH [--dpi N]`: draw an imaginary display instead of the real ones.
    /// Stored as (width, height, dpi).
    pub size: Option<(u32, u32, u32)>,
}

impl Command {
    /// Does this command need COM (Windows' component system)? Only the watcher doesn't: it
    /// hands all drawing to child processes, and skipping COM keeps it small.
    pub fn needs_com(&self) -> bool {
        !matches!(self, Command::Watch)
    }
}

/// A list of arguments with two small lookup helpers.
struct Args<'a>(&'a [String]);

impl Args<'_> {
    /// Is `flag` present? `--name` and the Windows style `/name` both count, in any letter case.
    fn has(&self, flag: &str) -> bool {
        let windows_style = format!("/{}", flag.trim_start_matches('-'));
        self.0
            .iter()
            .any(|a| a.eq_ignore_ascii_case(flag) || a.eq_ignore_ascii_case(&windows_style))
    }

    /// The word right after `flag`, unless that word is itself another `--flag`.
    /// `value("--config")` on `["--config", "a.json"]` gives `Some("a.json")`.
    fn value(&self, flag: &str) -> Option<String> {
        let i = self.0.iter().position(|a| a.eq_ignore_ascii_case(flag))?;
        self.0.get(i + 1).filter(|v| !v.starts_with("--")).cloned()
    }
}

/// Parses `WxH` (like `1920x1080`) into numbers.
fn parse_size(text: &str) -> Option<(u32, u32)> {
    let lower = text.to_ascii_lowercase();
    let (w, h) = lower.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// Turns the program arguments (without the program name) into an [`Invocation`].
///
/// The checks run in a fixed order, and the first match wins. So `--watch --install` means
/// "install with watching", not "watch".
pub fn parse(args: &[String]) -> Invocation {
    let a = Args(args);
    let config = a.value("--config");

    let command = if a.has("--help") || a.has("-h") || a.has("/?") {
        Command::Help
    } else if a.has("--version") {
        Command::Version
    } else if a.has("--tokens") {
        Command::Tokens {
            json: a.has("--json"),
        }
    } else if a.has("--fonts") {
        Command::Fonts
    } else if a.has("--stop") {
        Command::Stop
    } else if a.has("--restore") {
        Command::Restore
    } else if a.has("--uninstall") {
        Command::Uninstall
    } else if a.has("--edit") {
        Command::Edit
    } else if a.has("--settings") {
        Command::Settings
    } else if a.has("--info") {
        Command::Info
    } else if a.has("--info-json") {
        Command::InfoJson
    } else if let Some(reasons) = a.value("--redraw") {
        Command::Redraw(reasons.parse().unwrap_or(0))
    } else if a.has("--export") {
        Command::Export
    } else if a.has("--preview") {
        Command::Preview(parse_preview(&a))
    } else if a.has("--install") {
        Command::Install {
            watch: a.has("--watch"),
            recapture: a.has("--recapture"),
        }
    } else if a.has("--watch") {
        Command::Watch
    } else {
        Command::Render {
            recapture: a.has("--recapture"),
        }
    };

    Invocation { command, config }
}

fn parse_preview(a: &Args) -> PreviewArgs {
    let out_file = a.value("--out").map(PathBuf::from);
    // The folder is: what follows --preview, else the --out file's folder, else the current folder.
    let dir = a
        .value("--preview")
        .map(PathBuf::from)
        .or_else(|| {
            out_file
                .as_ref()
                .and_then(|f| f.parent().map(PathBuf::from))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    // Writing a single file only makes sense for one monitor; default to the primary one.
    let monitor = a
        .value("--monitor")
        .or_else(|| out_file.as_ref().map(|_| "primary".to_string()));
    let size = a
        .value("--size")
        .and_then(|s| parse_size(&s))
        .map(|(w, h)| {
            let dpi = a.value("--dpi").and_then(|d| d.parse().ok()).unwrap_or(96);
            (w, h, dpi)
        });
    PreviewArgs {
        dir,
        out_file,
        monitor,
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Invocation {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        parse(&args)
    }

    #[test]
    fn no_arguments_renders_once() {
        assert_eq!(run("").command, Command::Render { recapture: false });
        assert_eq!(
            run("--recapture").command,
            Command::Render { recapture: true }
        );
    }

    #[test]
    fn flags_are_case_insensitive_and_accept_slash_style() {
        assert_eq!(run("--WATCH").command, Command::Watch);
        assert_eq!(run("/watch").command, Command::Watch);
        assert_eq!(run("/?").command, Command::Help);
    }

    #[test]
    fn install_wins_over_watch() {
        let c = run("--install --watch").command;
        assert_eq!(
            c,
            Command::Install {
                watch: true,
                recapture: false
            }
        );
    }

    #[test]
    fn config_value_is_kept_raw() {
        let i = run("--watch --config %APPDATA%\\x.json");
        assert_eq!(i.config.as_deref(), Some("%APPDATA%\\x.json"));
        assert_eq!(run("--config --watch").config, None); // a flag is not a value
    }

    #[test]
    fn redraw_reasons() {
        assert_eq!(run("--redraw 65").command, Command::Redraw(65));
        assert_eq!(run("--redraw nonsense").command, Command::Redraw(0));
    }

    #[test]
    fn preview_defaults() {
        let Command::Preview(p) = run("--preview --out C:\\tmp\\a.png --size 1920x1080").command
        else {
            panic!("expected a preview");
        };
        assert_eq!(p.out_file, Some(PathBuf::from("C:\\tmp\\a.png")));
        assert_eq!(p.monitor.as_deref(), Some("primary"));
        assert_eq!(p.size, Some((1920, 1080, 96)));

        let Command::Preview(p) =
            run("--preview shots --monitor 1 --size 3840X2160 --dpi 144").command
        else {
            panic!("expected a preview");
        };
        assert_eq!(p.dir, PathBuf::from("shots"));
        assert_eq!(p.monitor.as_deref(), Some("1"));
        assert_eq!(p.size, Some((3840, 2160, 144)));
    }

    #[test]
    fn only_the_watcher_skips_com() {
        assert!(!Command::Watch.needs_com());
        assert!(
            Command::Install {
                watch: true,
                recapture: false
            }
            .needs_com()
        );
        assert!(Command::Render { recapture: false }.needs_com());
    }
}
