//! # The settings window
//!
//! The settings app is built with *windows-reactor*, which works like React (or Elm):
//!
//! 1. **State**: everything the window shows lives in one struct, [`Settings`].
//! 2. **View**: `view` builds the whole window from the state, as a tree of controls. It never
//!    changes anything; it only describes what should be on screen.
//! 3. **Messages**: when the user does something (types, clicks), the control sends a [`Msg`].
//! 4. **Update**: `update` (in `update.rs`) changes the state for that message. Then the library
//!    calls `view` again and changes only the controls that differ.
//!
//! If you know JavaFX or Swing, the difference is that you never change a control directly
//! (`label.setText(...)`); you change the state and the view follows. That makes it hard for the
//! screen and the data to disagree. `docs/guide/06-settings-app.md` walks through it.
//!
//! The files in this folder:
//!
//! | File              | Has                                                              |
//! |-------------------|------------------------------------------------------------------|
//! | `mod.rs`          | the state, the messages, small helpers, and the window's frame   |
//! | `update.rs`       | what each message does                                           |
//! | `widgets.rs`      | reusable controls: number box, toggle, colour field, font box...  |
//! | `pages/*.rs`      | one file per page, plus the preview pane and the line editor     |
//!
//! Everything is defined in this file and not in a separate `state.rs` because Rust's privacy is
//! per module: private fields of `Settings` declared here can be used by every file in this
//! folder (they're "child" modules), but by nothing outside it.

mod pages;
mod pictures;
mod update;
mod widgets;

use crate::config::{self, Config, Line, LineStyle};
use crate::{cli, native};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows_reactor::*;

/// What the window is opened with (the command line's `--config` file).
#[derive(Clone, PartialEq)]
pub struct Args {
    pub config: PathBuf,
}

/// The pages in the navigation list on the left.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Content,
    Appearance,
    Layout,
    Background,
    Behavior,
}

/// Each page with its tag (an id the navigation control sends back), title and icon.
const PAGES: [(Page, &str, &str, Symbol); 5] = [
    (Page::Content, "content", "Content", Symbol::List),
    (Page::Appearance, "appearance", "Appearance", Symbol::Font),
    (Page::Layout, "layout", "Layout", Symbol::ViewAll),
    (
        Page::Background,
        "background",
        "Background",
        Symbol::Pictures,
    ),
    (Page::Behavior, "behavior", "Behavior", Symbol::Setting),
];

// The choices shown in drop-down lists. The first text is what's saved in the config; for
// POSITIONS the second is what the user sees.
//
// POSITIONS is shown as a 3 x 3 grid of radio buttons that mirrors the screen. WinUI fills that
// grid one *column* at a time (top to bottom, then the next column), so the list goes column by
// column: the left column first, then the middle, then the right.
const POSITIONS: [(&str, &str); 9] = [
    ("TopLeft", "Top left"),
    ("CenterLeft", "Center left"),
    ("BottomLeft", "Bottom left"),
    ("TopCenter", "Top center"),
    ("Center", "Center"),
    ("BottomCenter", "Bottom center"),
    ("TopRight", "Top right"),
    ("CenterRight", "Center right"),
    ("BottomRight", "Bottom right"),
];
const ALIGNS: [&str; 3] = ["Left", "Center", "Right"];
const FITS: [&str; 6] = ["Fill", "Fit", "Stretch", "Center", "Tile", "Span"];
const MONITORS: [&str; 2] = ["All", "Primary"];
const BG_MODES: [&str; 3] = ["Wallpaper", "Color", "Image"];
const LINE_TYPES: [&str; 3] = ["Line", "Separator", "Spacer"];
const TRI: [&str; 3] = ["Default", "On", "Off"];
const IMAGE_FILTER: &[(&str, &str)] = &[
    (
        "Images",
        "*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.jxr",
    ),
    ("All files", "*.*"),
];
const PROFILE_FILTER: &[(&str, &str)] = &[("DeskInfo profile", "*.json"), ("All files", "*.*")];
/// "Open…" also accepts BgInfo files, which are converted (see `engine/src/bgi.rs`).
const OPEN_FILTER: &[(&str, &str)] = &[
    ("DeskInfo or BgInfo profile", "*.json;*.bgi"),
    ("DeskInfo profile", "*.json"),
    ("BgInfo configuration", "*.bgi"),
    ("All files", "*.*"),
];

/// A change to the config, as a closure: "given the config, change it like this".
type EditFn = Arc<dyn Fn(&mut Config) + Send + Sync>;
/// A closure that stores a piece of text somewhere in the config.
type SetText = Arc<dyn Fn(&mut Config, String) + Send + Sync>;

/// Everything that can happen in the window. Controls send these; `update.rs` handles them.
///
/// Most edits use the general `Edit` message, which carries the change itself as a closure.
/// That saves writing one message per setting (there are about forty).
#[derive(Clone)]
pub enum Msg {
    /// A page was chosen in the navigation (its tag).
    Nav(Option<String>),
    /// Change the config.
    Edit(EditFn),
    /// A line was selected in the list (or none).
    Select(Option<usize>),
    /// Add a "Line", "Separator" or "Spacer" after the selected line.
    AddLine(&'static str),
    RemoveLine,
    /// Move the selected line up (-1) or down (+1).
    MoveLine(i32),
    /// The lines were dragged into a new order (the old positions, in the new order).
    Reordered(Vec<usize>),
    /// The text in the field search box changed.
    TokenQuery(String),
    /// A field was picked from the search: add it to the selected line's value.
    InsertToken(String),
    /// The font list and token list arrived from DeskInfo.exe.
    Loaded(Vec<String>, Vec<(String, String)>),
    /// Time to render preview number N (if no newer edit came in since).
    RenderPreview(u64),
    /// Preview N finished: the PNG bytes, or an error.
    PreviewReady(u64, Result<Vec<u8>, String>),
    Save,
    SaveAs,
    Open,
    /// Show a file dialog of this kind.
    Browse(Pick),
    /// The file dialog closed: the chosen path, or `None` if cancelled.
    Chosen(Pick, Option<String>),
    /// Save, then redraw the wallpaper now.
    Apply,
    /// Put the original wallpaper back.
    Restore,
    /// Start at logon (`true`) or not; the second flag means "with the watcher".
    SetLogon(bool, bool),
    OpenLog,
    OpenFolder,
    /// A DeskInfo.exe command finished: its output, or its error.
    Done(Result<String, String>),
    /// The status bar was closed.
    DismissStatus,
}

/// Which file dialog to show.
#[derive(Clone, Copy)]
pub enum Pick {
    Open,
    SaveAs,
    Image,
    /// A picture for line `Some(i)`, or for a new picture line (`None`).
    Picture(Option<usize>),
    Export,
}

/// Wraps a config change in a message. Usage: `edit(|c| c.margin = 24.0)`.
///
/// `Send + Sync + 'static` say the closure may be sent to other threads and doesn't borrow
/// anything short-lived; the library needs that to store it.
fn edit(f: impl Fn(&mut Config) + Send + Sync + 'static) -> Msg {
    Msg::Edit(Arc::new(f))
}

/// A change to line `i` (ignored if the line no longer exists).
fn edit_line(i: usize, f: impl Fn(&mut Line) + Send + Sync + 'static) -> Msg {
    edit(move |c| {
        if let Some(l) = c.lines.get_mut(i) {
            f(l)
        }
    })
}

/// A change to line `i`'s style. If the style ends up all defaults, it's removed, so the saved
/// JSON stays clean.
fn edit_style(i: usize, f: impl Fn(&mut LineStyle) + Send + Sync + 'static) -> Msg {
    edit_line(i, move |l| {
        let s = l.style.get_or_insert_with(LineStyle::default);
        f(s);
        if *s == LineStyle::default() {
            l.style = None;
        }
    })
}

/// The position of `value` in `list` (ignoring case), or 0.
fn index_of(list: &[&str], value: &str) -> usize {
    list.iter()
        .position(|v| v.eq_ignore_ascii_case(value))
        .unwrap_or(0)
}

/// Config colour text → a WinUI colour.
fn to_color(s: &str) -> Color {
    let (a, r, g, b) = config::parse_color(s, (255, 255, 255, 255));
    Color::argb(a, r, g, b)
}

/// WinUI colour → `#AARRGGBB`.
fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", c.a, c.r, c.g, c.b)
}

/// A number box value (`None` or NaN when empty) → an optional `f32`.
fn opt_num(v: Option<f64>) -> Option<f32> {
    v.filter(|x| x.is_finite()).map(|x| x as f32)
}

/// The window's whole state.
pub struct Settings {
    /// The config file being edited.
    path: PathBuf,
    /// The config as currently edited.
    cfg: Config,
    /// The config as last saved. `cfg != saved` means there are unsaved changes.
    saved: Config,
    page: Page,
    /// The line being edited on the Content page.
    selected: Option<usize>,
    /// Installed fonts, for the font boxes.
    fonts: Vec<String>,
    /// (`{Token}`, description) pairs, for the field search.
    tokens: Vec<(String, String)>,
    token_query: String,
    /// The last preview image (PNG bytes).
    preview: Option<EncodedImage>,
    preview_error: Option<String>,
    /// Counts edits, so a slow preview of an older config is thrown away when it arrives.
    generation: u64,
    /// The pending preview timer. Keeping it here keeps it alive; replacing it cancels the old one.
    timer: Option<ComponentTimer>,
    /// The message in the status bar, and its kind (info, success, warning, error).
    status: Option<(String, InfoBarSeverity)>,
    /// DeskInfo's current "run at logon" command, if it has one.
    logon: Option<String>,
}

/// Reads a config file. A missing file gives the defaults; a broken one gives the defaults and
/// a warning to show. A BgInfo `.bgi` file is converted, and the message says what to check.
fn load(path: &PathBuf) -> (Config, Option<String>) {
    if crate::bgi::is_bgi(path) {
        return import_bgi(path);
    }
    match std::fs::read_to_string(path) {
        Ok(text) => match Config::from_json(&text) {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some(format!(
                    "{} isn't valid JSON ({e}). Showing defaults.",
                    path.display()
                )),
            ),
        },
        Err(_) => (Config::default(), None),
    }
}

/// Converts a BgInfo file. The message lists anything that couldn't be converted.
fn import_bgi(path: &PathBuf) -> (Config, Option<String>) {
    let result = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| crate::bgi::import(&bytes));
    match result {
        Ok(mut import) => {
            // Until the profile is saved, its pictures wait in DeskInfo's pictures folder.
            crate::bgi::save_pictures(&mut import, &pictures::import_dir());
            let mut message = format!(
                "Imported {} from BgInfo. Check it, then save: it's saved as {}, and the .bgi file \
                 isn't changed.",
                path.display(),
                profile_path(path).display()
            );
            for note in import.notes {
                message.push_str("\n• ");
                message.push_str(&note);
            }
            (import.config, Some(message))
        }
        Err(e) => (
            Config::default(),
            Some(format!(
                "Couldn't read {}: {e} Showing defaults.",
                path.display()
            )),
        ),
    }
}

/// Where a config opened from `path` is saved. A `.bgi` file is never overwritten: its
/// conversion is saved next to it as a `.json` file with the same name.
fn profile_path(path: &Path) -> PathBuf {
    if crate::bgi::is_bgi(path) {
        path.with_extension("json")
    } else {
        path.to_path_buf()
    }
}

impl Component for Settings {
    type Input = Args;
    type Message = Msg;

    /// Builds the starting state. Fonts and the token list are fetched in the background (by
    /// running `DeskInfo.exe --fonts` and `--tokens --json`) and arrive later as `Msg::Loaded`.
    fn create(args: &Args, context: &ComponentContext<Self>) -> Self {
        let (cfg, error) = load(&args.config);
        context.spawn_background(|_| {
            let fonts = cli::run(&["--fonts"])
                .map(|t| t.lines().map(str::to_string).collect())
                .unwrap_or_default();
            let mut tokens = Vec::new();
            if let Ok(v) = cli::run(&["--tokens", "--json"]).and_then(|t| {
                serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string())
            }) {
                for t in v["tokens"].as_array().into_iter().flatten() {
                    tokens.push((
                        format!("{{{}}}", t["name"].as_str().unwrap_or("")),
                        t["description"].as_str().unwrap_or("").to_string(),
                    ));
                }
                for t in v["custom"].as_array().into_iter().flatten() {
                    tokens.push((
                        t["syntax"].as_str().unwrap_or("").to_string(),
                        t["description"].as_str().unwrap_or("").to_string(),
                    ));
                }
            }
            Msg::Loaded(fonts, tokens)
        });
        // An imported .bgi file counts as unsaved until it's saved as a DeskInfo profile.
        let imported = crate::bgi::is_bgi(&args.config);
        let mut s = Self {
            path: profile_path(&args.config),
            saved: if imported {
                Config::default()
            } else {
                cfg.clone()
            },
            cfg,
            page: Page::Content,
            selected: None,
            fonts: Vec::new(),
            tokens: Vec::new(),
            token_query: String::new(),
            preview: None,
            preview_error: None,
            generation: 0,
            timer: None,
            status: error.map(|e| (e, InfoBarSeverity::Warning)),
            logon: native::run_key(),
        };
        s.queue_preview(context);
        s
    }

    fn update(&mut self, message: Msg, context: &ComponentContext<Self>) {
        self.handle(message, context);
    }

    /// The window: navigation on the left; toolbar, status bar, the current page and the
    /// preview on the right.
    fn view(&self, _args: &Args, context: &mut ViewContext<Self>) -> View {
        context.window_visuals(WindowVisuals::new().client_size(1180.0, 760.0));
        let page: View = match self.page {
            Page::Content => self.content_page(context),
            Page::Appearance => self.appearance_page(context),
            Page::Layout => self.layout_page(context),
            Page::Background => self.background_page(context),
            Page::Behavior => self.behavior_page(context),
        };
        let dirty = self.cfg != self.saved;
        let title = format!(
            "{}{}",
            self.path
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default(),
            if dirty { " •" } else { "" }
        );

        let toolbar = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                Button::new()
                    .content("Open…")
                    .on_click(context.message(Msg::Open)),
                Button::new()
                    .content("Save as…")
                    .on_click(context.message(Msg::SaveAs)),
                Button::new()
                    .content("Save")
                    .is_enabled(dirty)
                    .on_click(context.message(Msg::Save)),
                Button::new()
                    .content("Save and apply")
                    .on_click(context.message(Msg::Apply)),
                Button::new()
                    .content("Restore wallpaper")
                    .on_click(context.message(Msg::Restore)),
                TextBlock::new()
                    .text(title)
                    .vertical_alignment(VerticalAlignment::Center)
                    .opacity(0.7)
                    .margin(Thickness::new(8.0, 0.0, 0.0, 0.0)),
            ));

        let status: View = match &self.status {
            Some((text, sev)) => InfoBar::new()
                .is_open(true)
                .severity(*sev)
                .message(text.as_str())
                .is_closable(true)
                .on_closed(context.message(Msg::DismissStatus))
                .into(),
            None => StackPanel::new().into(),
        };

        let body = Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .row_spacing(12.0)
            .margin(Thickness::new(24.0, 16.0, 24.0, 16.0))
            .children((
                toolbar,
                Border::new().grid_row(1).content(status),
                Grid::new()
                    .grid_row(2)
                    .columns([GridLength::STAR, GridLength::Pixel(440.0)])
                    .column_spacing(24.0)
                    .children((
                        ScrollViewer::new().content(
                            StackPanel::new()
                                .margin(Thickness::new(0.0, 0.0, 16.0, 24.0))
                                .children((page,)),
                        ),
                        Border::new().grid_column(1).content(self.preview_pane()),
                    )),
            ));

        let items: Vec<View> = PAGES
            .iter()
            .map(|(p, tag, name, icon)| {
                NavigationViewItem::new()
                    .tag(*tag)
                    .content(*name)
                    .icon(Icon::symbol(*icon))
                    .is_selected(self.page == *p)
                    .into()
            })
            .collect();

        context.window_frame(
            "DeskInfo Settings",
            NavigationView::new()
                .is_settings_visible(false)
                .is_back_enabled(false)
                .pane_display_mode(NavigationViewPaneDisplayMode::Left)
                .open_pane_length(200.0)
                .menu_items(items)
                .on_selected_tag_changed(
                    context.callback(|t: Option<Rc<str>>| Msg::Nav(t.map(|s| s.to_string()))),
                )
                .content(body),
        )
    }
}
