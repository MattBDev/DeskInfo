//! # Handling messages
//!
//! [`Settings::handle`] is the "update" step: one `match` arm per [`Msg`]. Each arm changes the
//! state; the window then redraws itself from the new state.
//!
//! Slow work (running DeskInfo.exe, file dialogs) is started with `spawn_background`, which runs
//! a closure on another thread and delivers the message it returns back here, on the UI thread.
//! The window stays responsive meanwhile, like a Java `SwingWorker`.

use super::*;

impl Settings {
    /// Asks for a new preview 350 ms from now. Each edit bumps `generation`, so while the user
    /// keeps typing only the last request actually renders.
    pub(super) fn queue_preview(&mut self, context: &ComponentContext<Self>) {
        self.generation += 1;
        self.timer = Some(context.set_timeout(
            Duration::from_millis(350),
            Msg::RenderPreview(self.generation),
        ));
    }

    pub(super) fn set_status(&mut self, text: impl Into<String>, severity: InfoBarSeverity) {
        self.status = Some((text.into(), severity));
    }

    /// Writes the config to `path`. Returns false (and shows the error) if that failed.
    pub(super) fn save_to(&mut self, path: PathBuf) -> bool {
        let path = profile_path(&path); // never write JSON over a BgInfo file
        let mut problems = Vec::new();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
            // Pictures go next to the profile, so the folder can be copied as a whole.
            problems = pictures::keep_with_profile(&mut self.cfg, dir);
        }
        match std::fs::write(&path, self.cfg.to_json()) {
            Ok(()) => {
                self.path = path;
                self.saved = self.cfg.clone();
                if problems.is_empty() {
                    self.set_status(
                        format!("Saved {}", self.path.display()),
                        InfoBarSeverity::Success,
                    );
                } else {
                    self.set_status(
                        format!("Saved {}, but: {}", self.path.display(), problems.join(" ")),
                        InfoBarSeverity::Warning,
                    );
                }
                true
            }
            Err(e) => {
                self.set_status(
                    format!("Couldn't save {}: {e}", path.display()),
                    InfoBarSeverity::Error,
                );
                false
            }
        }
    }

    /// Shows a file dialog in the background; the answer comes back as `Msg::Chosen`.
    pub(super) fn pick(&self, context: &ComponentContext<Self>, kind: Pick) {
        let initial = match kind {
            Pick::Open | Pick::SaveAs => self.path.to_string_lossy().to_string(),
            Pick::Image => self.cfg.background.image.clone(),
            Pick::Picture(_) => self
                .path
                .parent()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default(),
            Pick::Export => self.cfg.export.path.clone(),
        };
        context.spawn_background(move |_| {
            let r = match kind {
                Pick::Open => native::pick_file(
                    false,
                    "Open DeskInfo profile or BgInfo file",
                    OPEN_FILTER,
                    "json",
                    &initial,
                ),
                Pick::SaveAs => native::pick_file(
                    true,
                    "Save DeskInfo profile as",
                    PROFILE_FILTER,
                    "json",
                    &initial,
                ),
                Pick::Image => native::pick_file(
                    false,
                    "Choose a background image",
                    IMAGE_FILTER,
                    "",
                    &initial,
                ),
                Pick::Picture(_) => {
                    native::pick_file(false, "Choose a picture", IMAGE_FILTER, "", &initial)
                }
                Pick::Export => native::pick_file(
                    true,
                    "Export inventory to",
                    &[("CSV", "*.csv"), ("JSON", "*.json"), ("All files", "*.*")],
                    "csv",
                    &initial,
                ),
            };
            Msg::Chosen(kind, r)
        });
    }

    /// Runs `DeskInfo.exe <args> --config <file>` in the background; the result comes back as
    /// `Msg::Done`.
    pub(super) fn run(&self, context: &ComponentContext<Self>, args: Vec<String>) {
        let path = self.path.clone();
        context.spawn_background(move |_| {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Msg::Done(cli::run_with_config(&a, &path))
        });
    }

    /// Changes the state for one message.
    pub(super) fn handle(&mut self, message: Msg, context: &ComponentContext<Self>) {
        match message {
            Msg::Nav(tag) => {
                if let Some(p) = PAGES.iter().find(|p| Some(p.1) == tag.as_deref()) {
                    self.page = p.0;
                }
            }
            Msg::Edit(f) => {
                f(&mut self.cfg);
                self.queue_preview(context);
            }
            Msg::Select(i) => self.selected = i,
            Msg::AddLine(kind) => {
                let line = Line {
                    label: if kind == "Line" {
                        "Label".into()
                    } else {
                        String::new()
                    },
                    value: String::new(),
                    kind: kind.into(),
                    ..Default::default()
                };
                let at = self
                    .selected
                    .map(|i| i + 1)
                    .unwrap_or(self.cfg.lines.len())
                    .min(self.cfg.lines.len());
                self.cfg.lines.insert(at, line);
                self.selected = Some(at);
                self.queue_preview(context);
            }
            Msg::RemoveLine => {
                if let Some(i) = self.selected.filter(|i| *i < self.cfg.lines.len()) {
                    self.cfg.lines.remove(i);
                    self.selected = if self.cfg.lines.is_empty() {
                        None
                    } else {
                        Some(i.min(self.cfg.lines.len() - 1))
                    };
                    self.queue_preview(context);
                }
            }
            Msg::MoveLine(d) => {
                if let Some(i) = self.selected {
                    let j = i as i64 + d as i64;
                    if j >= 0 && (j as usize) < self.cfg.lines.len() {
                        self.cfg.lines.swap(i, j as usize);
                        self.selected = Some(j as usize);
                        self.queue_preview(context);
                    }
                }
            }
            Msg::Reordered(order) => {
                if order.len() == self.cfg.lines.len() {
                    let old = self.cfg.lines.clone();
                    self.cfg.lines = order.iter().filter_map(|i| old.get(*i).cloned()).collect();
                    self.selected = None;
                    self.queue_preview(context);
                }
            }
            Msg::TokenQuery(q) => self.token_query = q,
            Msg::InsertToken(t) => {
                let token = t.split_whitespace().next().unwrap_or("").to_string();
                if let Some(i) = self.selected {
                    self.update(edit_line(i, move |l| l.value.push_str(&token)), context);
                }
                self.token_query.clear();
            }
            Msg::Loaded(fonts, tokens) => {
                self.fonts = fonts;
                self.tokens = tokens;
            }
            Msg::RenderPreview(g) => {
                if g == self.generation {
                    // The preview runs on a copy in a temporary folder: give it full paths.
                    let json = pictures::for_preview(&self.cfg, self.path.parent()).to_json();
                    context.spawn_background(move |_| Msg::PreviewReady(g, cli::preview(&json)));
                }
            }
            Msg::PreviewReady(g, r) => {
                if g == self.generation {
                    match r {
                        Ok(png) => {
                            self.preview = Some(EncodedImage::new(png));
                            self.preview_error = None;
                        }
                        Err(e) => self.preview_error = Some(e),
                    }
                }
            }
            Msg::Save => {
                let p = self.path.clone();
                self.save_to(p);
            }
            Msg::SaveAs => self.pick(context, Pick::SaveAs),
            Msg::Open => self.pick(context, Pick::Open),
            Msg::Browse(kind) => self.pick(context, kind),
            Msg::Chosen(_, None) => {}
            Msg::Chosen(kind, Some(path)) => match kind {
                Pick::Open => {
                    let p = PathBuf::from(&path);
                    let (cfg, error) = load(&p);
                    self.cfg = cfg.clone();
                    // An imported .bgi file counts as unsaved until it's saved as a profile.
                    self.saved = if crate::bgi::is_bgi(&p) {
                        Config::default()
                    } else {
                        cfg
                    };
                    self.path = profile_path(&p);
                    self.selected = None;
                    match error {
                        Some(e) => self.set_status(e, InfoBarSeverity::Warning),
                        None => self
                            .set_status(format!("Opened {path}"), InfoBarSeverity::Informational),
                    }
                    self.queue_preview(context);
                }
                Pick::SaveAs => {
                    self.save_to(PathBuf::from(path));
                }
                Pick::Image => {
                    self.update(edit(move |c| c.background.image = path.clone()), context)
                }
                Pick::Export => self.update(edit(move |c| c.export.path = path.clone()), context),
                Pick::Picture(line) => {
                    let stored = pictures::stored_path(Path::new(&path), self.path.parent());
                    let token = format!("{{picture:{stored}}}");
                    match line {
                        Some(i) => self.update(
                            edit_line(i, move |l| {
                                if !l.value.is_empty() && !l.value.ends_with(' ') {
                                    l.value.push(' ');
                                }
                                l.value.push_str(&token);
                            }),
                            context,
                        ),
                        None => {
                            let at = self
                                .selected
                                .map(|i| i + 1)
                                .unwrap_or(self.cfg.lines.len())
                                .min(self.cfg.lines.len());
                            let line = Line {
                                value: token,
                                ..Default::default()
                            };
                            self.cfg.lines.insert(at, line);
                            self.selected = Some(at);
                            self.queue_preview(context);
                        }
                    }
                    let lower = path.to_ascii_lowercase();
                    if lower.ends_with(".webp") || lower.ends_with(".heic") {
                        self.set_status(
                            "WebP and HEIC pictures need Windows' codec for them. It's built into \
                             Windows 11; on Windows 10 install \"WebP Image Extensions\" or \
                             \"HEIF Image Extensions\" from the Microsoft Store. If the preview \
                             doesn't show the picture, that's why.",
                            InfoBarSeverity::Informational,
                        );
                    } else if !Path::new(&stored).is_relative() {
                        self.set_status(
                            "Tip: keep pictures in the same folder as the profile, so the two can \
                             be copied to another PC together.",
                            InfoBarSeverity::Informational,
                        );
                    }
                }
            },
            Msg::Apply => {
                let p = self.path.clone();
                if self.save_to(p) {
                    self.set_status("Applying…", InfoBarSeverity::Informational);
                    self.run(context, vec![]);
                }
            }
            Msg::Restore => {
                self.set_status("Restoring your wallpaper…", InfoBarSeverity::Informational);
                self.run(context, vec!["--restore".into()]);
            }
            Msg::SetLogon(on, watch) => {
                let p = self.path.clone();
                if on && self.cfg != self.saved && !self.save_to(p) {
                    return;
                }
                let args: Vec<String> = if on {
                    let mut a = vec!["--install".to_string()];
                    if watch {
                        a.push("--watch".into());
                    }
                    a
                } else {
                    vec!["--uninstall".into()]
                };
                self.run(context, args);
            }
            Msg::OpenLog => cli::open_in_notepad(&cli::log_file()),
            Msg::OpenFolder => {
                if let Some(d) = self.path.parent() {
                    let _ = std::fs::create_dir_all(d);
                    cli::open(d);
                }
            }
            Msg::Done(r) => {
                self.logon = native::run_key();
                match r {
                    Ok(t) => self.set_status(
                        if t.is_empty() { "Done.".to_string() } else { t },
                        InfoBarSeverity::Success,
                    ),
                    Err(e) => self.set_status(
                        if e.is_empty() {
                            "DeskInfo reported an error. See the log.".to_string()
                        } else {
                            e
                        },
                        InfoBarSeverity::Error,
                    ),
                }
            }
            Msg::DismissStatus => self.status = None,
        }
    }
}
