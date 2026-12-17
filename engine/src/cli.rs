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
//!
//! **BgInfo's command line works too**, so scripts and shortcuts made for `Bginfo.exe` keep
//! working: a profile named on its own (`DeskInfo.exe office.bgi`), `/timer:N`, `/popup`,
//! `/silent`, `/log:<file>`, `/nolicprompt` and `/accepteula`. With no command, DeskInfo does
//! what BgInfo does: it opens its window and draws after a 10-second countdown
//! ([`Command::Countdown`]); `/timer:0` draws straight away.

use std::path::PathBuf;

/// Everything the user asked for on the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    /// What to do.
    pub command: Command,
    /// The raw `--config <file>` value (or, BgInfo style, a file named on its own), if one was
    /// given. `None` means "use the default config".
    pub config: Option<String>,
    /// BgInfo's `/silent` (or `/log`): never show an error in a message box.
    pub silent: bool,
    /// BgInfo's `/log:<file>`: also write errors to this file.
    pub log_file: Option<String>,
}

/// BgInfo's countdown when none is given, in seconds.
pub const DEFAULT_TIMER: u32 = 10;

/// From this many seconds on BgInfo turns the countdown off; DeskInfo does the same.
const NO_COUNTDOWN_FROM: u32 = 300;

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
    /// `--settings`: open the settings window.
    Settings,
    /// `--info`: show the current values in a window.
    Info,
    /// `--info-json`: print the current values as JSON (used by the settings window).
    InfoJson,
    /// `--import-bgi <file.bgi>`: convert a BgInfo file and print the result as JSON (used by
    /// the settings window). Its pictures are saved in DeskInfo's pictures folder.
    ImportBgi(String),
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
    /// `/timer:0` (BgInfo's switch) or `--recapture`: draw once and exit, with no window.
    /// `--recapture` first forgets the remembered original wallpaper and uses whatever is on
    /// screen now.
    Render { recapture: bool },
    /// No command, or `/timer:N`: what `Bginfo.exe` does. Open the settings window; if nobody
    /// touches it for `seconds`, draw and exit. `seconds` is 0 for no countdown (BgInfo's
    /// `/timer:300` or more).
    Countdown { seconds: u32 },
    /// A BgInfo switch DeskInfo has no equivalent for (`/taskbar`, `/all`, `/rtf`). It's an
    /// error rather than ignored, so a script doesn't silently do something else.
    Unsupported(String),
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

    /// A BgInfo-style switch with an optional value: `/name`, `/name:value`, `/name value`, and
    /// the same with `--` (and `--name=value`). `None`: not there. `Some(None)`: there, with no
    /// value.
    fn switch(&self, name: &str) -> Option<Option<String>> {
        for (i, arg) in self.0.iter().enumerate() {
            let lower = arg.to_ascii_lowercase();
            let Some(rest) = lower
                .strip_prefix("--")
                .or_else(|| lower.strip_prefix('/'))
                .and_then(|r| r.strip_prefix(name))
            else {
                continue;
            };
            if rest.is_empty() {
                let next = self.0.get(i + 1).filter(|v| !is_flag(v)).cloned();
                return Some(next);
            }
            if rest.starts_with([':', '=']) {
                // Keep the value's own letter case (it may be a path).
                return Some(Some(arg[arg.len() - rest.len() + 1..].to_string()));
            }
        }
        None
    }

    /// BgInfo names its profile on its own: `Bginfo.exe office.bgi /timer:0`. That's the first
    /// word that isn't a flag and isn't the value of one.
    fn positional(&self) -> Option<String> {
        let mut previous: Option<&str> = None;
        for arg in self.0 {
            let is_value = previous.is_some_and(|p| {
                let p = p.to_ascii_lowercase();
                let p = p.trim_start_matches(['-', '/']);
                VALUE_FLAGS.contains(&p)
            });
            if !is_flag(arg) && !is_value {
                return Some(arg.clone());
            }
            previous = Some(arg);
        }
        None
    }

    /// The word right after `flag`, unless that word is itself another `--flag`.
    /// `value("--config")` on `["--config", "a.json"]` gives `Some("a.json")`.
    fn value(&self, flag: &str) -> Option<String> {
        let i = self.0.iter().position(|a| a.eq_ignore_ascii_case(flag))?;
        self.0.get(i + 1).filter(|v| !v.starts_with("--")).cloned()
    }
}

/// The flags whose next word is their value, so it isn't taken for a profile name.
const VALUE_FLAGS: &[&str] = &[
    "config",
    "import-bgi",
    "redraw",
    "preview",
    "out",
    "monitor",
    "size",
    "dpi",
    "timer",
    "log",
    "rtf",
];

/// `--name` or `/name`. Windows paths don't start with one `/`, so a path is never a flag; a
/// network path written with forward slashes (`//server/share/x.bgi`) starts with two.
fn is_flag(word: &str) -> bool {
    word.starts_with('-') || (word.starts_with('/') && !word.starts_with("//"))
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
    let config = a.value("--config").or_else(|| a.positional());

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
    } else if let Some(file) = a.value("--import-bgi") {
        Command::ImportBgi(file)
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
    } else if a.has("--recapture") {
        Command::Render { recapture: true }
    } else {
        bgi_style(&a)
    };

    let log_file = a.switch("log").flatten();
    let silent = a.has("--silent") || a.switch("log").is_some();
    Invocation {
        command,
        config,
        silent,
        log_file,
    }
}

/// No DeskInfo command: read BgInfo's switches, like `Bginfo.exe` would.
/// (`/nolicprompt` and `/accepteula` need nothing: DeskInfo has no licence prompt.)
fn bgi_style(a: &Args) -> Command {
    for unsupported in ["taskbar", "all", "rtf"] {
        if a.switch(unsupported).is_some() {
            return Command::Unsupported(format!("/{unsupported}"));
        }
    }
    if a.has("--popup") {
        return Command::Info;
    }
    let seconds = match a.switch("timer") {
        None => DEFAULT_TIMER,
        // A missing or unreadable number counts as the default, as in BgInfo.
        Some(value) => value
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_TIMER),
    };
    match seconds {
        0 => Command::Render { recapture: false },
        s if s >= NO_COUNTDOWN_FROM => Command::Countdown { seconds: 0 },
        s => Command::Countdown { seconds: s },
    }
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
    fn no_arguments_is_bginfo_countdown() {
        assert_eq!(run("").command, Command::Countdown { seconds: 10 });
        assert_eq!(
            run("--recapture").command,
            Command::Render { recapture: true }
        );
    }

    #[test]
    fn bginfo_timer() {
        assert_eq!(
            run("/timer:0").command,
            Command::Render { recapture: false }
        );
        assert_eq!(run("/TIMER:5").command, Command::Countdown { seconds: 5 });
        assert_eq!(run("--timer 7").command, Command::Countdown { seconds: 7 });
        assert_eq!(
            run("--timer=0").command,
            Command::Render { recapture: false }
        );
        assert_eq!(run("/timer:300").command, Command::Countdown { seconds: 0 });
        assert_eq!(
            run("/timer:abc").command,
            Command::Countdown { seconds: 10 }
        );
        // A DeskInfo command wins: /timer only matters when there is none.
        assert_eq!(run("--watch /timer:0").command, Command::Watch);
    }

    #[test]
    fn bginfo_profile_named_on_its_own() {
        let i = run("C:\\cfg\\office.bgi /timer:0 /silent /nolicprompt");
        assert_eq!(i.config.as_deref(), Some("C:\\cfg\\office.bgi"));
        assert_eq!(i.command, Command::Render { recapture: false });
        assert!(i.silent);
        // --config wins, and a flag's value is never taken for the profile.
        assert_eq!(
            run("a.bgi --config b.json").config.as_deref(),
            Some("b.json")
        );
        assert_eq!(run("--preview shots").config, None);
        assert_eq!(run("--timer 5").config, None);
        assert_eq!(run("--log C:\\l.txt").config, None);
        // Network paths, as from a Remote Desktop session's \\tsclient share.
        let unc = r"\\tsclient\C\bginfo\default.bgi";
        assert_eq!(run(&format!("{unc} /timer:0")).config.as_deref(), Some(unc));
        assert_eq!(
            run("//srv/share/a.bgi").config.as_deref(),
            Some("//srv/share/a.bgi")
        );
    }

    #[test]
    fn bginfo_switches() {
        assert_eq!(run("/popup").command, Command::Info);
        assert_eq!(
            run("x.bgi /taskbar").command,
            Command::Unsupported("/taskbar".into())
        );
        assert_eq!(
            run("/rtf:out.rtf").command,
            Command::Unsupported("/rtf".into())
        );
        let i = run("/timer:0 /log:C:\\Logs\\BgInfo.txt");
        assert_eq!(i.log_file.as_deref(), Some("C:\\Logs\\BgInfo.txt"));
        assert!(
            i.silent,
            "/log means errors go to the file, not a message box"
        );
        assert!(!run("/timer:0").silent);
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
        assert!(Command::Countdown { seconds: 10 }.needs_com());
    }
}
