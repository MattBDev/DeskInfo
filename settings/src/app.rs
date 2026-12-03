//! Main settings window: five pages on the left, live preview of the primary monitor on the right.

use crate::config::{self, Config, Line, LineStyle};
use crate::{cli, native};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows_reactor::*;

#[derive(Clone, PartialEq)]
pub struct Args {
    pub config: PathBuf,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Content,
    Appearance,
    Layout,
    Background,
    Behavior,
}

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

const POSITIONS: [(&str, &str); 9] = [
    ("TopLeft", "Top left"),
    ("TopCenter", "Top center"),
    ("TopRight", "Top right"),
    ("CenterLeft", "Center left"),
    ("Center", "Center"),
    ("CenterRight", "Center right"),
    ("BottomLeft", "Bottom left"),
    ("BottomCenter", "Bottom center"),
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

type EditFn = Arc<dyn Fn(&mut Config) + Send + Sync>;
type SetText = Arc<dyn Fn(&mut Config, String) + Send + Sync>;

#[derive(Clone)]
pub enum Msg {
    Nav(Option<String>),
    Edit(EditFn),
    Select(Option<usize>),
    AddLine(&'static str),
    RemoveLine,
    MoveLine(i32),
    Reordered(Vec<usize>),
    TokenQuery(String),
    InsertToken(String),
    Loaded(Vec<String>, Vec<(String, String)>),
    RenderPreview(u64),
    PreviewReady(u64, Result<Vec<u8>, String>),
    Save,
    SaveAs,
    Open,
    Browse(Pick),
    Chosen(Pick, Option<String>),
    Apply,
    Restore,
    SetLogon(bool, bool),
    OpenLog,
    OpenFolder,
    Done(Result<String, String>),
    DismissStatus,
}

#[derive(Clone, Copy)]
pub enum Pick {
    Open,
    SaveAs,
    Image,
    Export,
}

fn edit(f: impl Fn(&mut Config) + Send + Sync + 'static) -> Msg {
    Msg::Edit(Arc::new(f))
}

fn edit_line(i: usize, f: impl Fn(&mut Line) + Send + Sync + 'static) -> Msg {
    edit(move |c| {
        if let Some(l) = c.lines.get_mut(i) {
            f(l)
        }
    })
}

fn edit_style(i: usize, f: impl Fn(&mut LineStyle) + Send + Sync + 'static) -> Msg {
    edit_line(i, move |l| {
        let s = l.style.get_or_insert_with(LineStyle::default);
        f(s);
        if *s == LineStyle::default() {
            l.style = None;
        }
    })
}

fn index_of(list: &[&str], value: &str) -> usize {
    list.iter()
        .position(|v| v.eq_ignore_ascii_case(value))
        .unwrap_or(0)
}

fn to_color(s: &str) -> Color {
    let (a, r, g, b) = config::parse_color(s, (255, 255, 255, 255));
    Color::argb(a, r, g, b)
}

fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", c.a, c.r, c.g, c.b)
}

fn opt_num(v: Option<f64>) -> Option<f32> {
    v.filter(|x| x.is_finite()).map(|x| x as f32)
}

pub struct Settings {
    path: PathBuf,
    cfg: Config,
    saved: Config,
    page: Page,
    selected: Option<usize>,
    fonts: Vec<String>,
    tokens: Vec<(String, String)>,
    token_query: String,
    preview: Option<EncodedImage>,
    preview_error: Option<String>,
    generation: u64,
    timer: Option<ComponentTimer>,
    status: Option<(String, InfoBarSeverity)>,
    logon: Option<String>,
}

fn load(path: &PathBuf) -> (Config, Option<String>) {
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

impl Settings {
    fn queue_preview(&mut self, context: &ComponentContext<Self>) {
        self.generation += 1;
        self.timer = Some(context.set_timeout(
            Duration::from_millis(350),
            Msg::RenderPreview(self.generation),
        ));
    }

    fn set_status(&mut self, text: impl Into<String>, severity: InfoBarSeverity) {
        self.status = Some((text.into(), severity));
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match std::fs::write(&path, self.cfg.to_json()) {
            Ok(()) => {
                self.path = path;
                self.saved = self.cfg.clone();
                self.set_status(
                    format!("Saved {}", self.path.display()),
                    InfoBarSeverity::Success,
                );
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

    fn pick(&self, context: &ComponentContext<Self>, kind: Pick) {
        let initial = match kind {
            Pick::Open | Pick::SaveAs => self.path.to_string_lossy().to_string(),
            Pick::Image => self.cfg.background.image.clone(),
            Pick::Export => self.cfg.export.path.clone(),
        };
        context.spawn_background(move |_| {
            let r = match kind {
                Pick::Open => native::pick_file(
                    false,
                    "Open DeskInfo profile",
                    PROFILE_FILTER,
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

    fn run(&self, context: &ComponentContext<Self>, args: Vec<String>) {
        let path = self.path.clone();
        context.spawn_background(move |_| {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Msg::Done(cli::run_with_config(&a, &path))
        });
    }
}

impl Component for Settings {
    type Input = Args;
    type Message = Msg;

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
        let mut s = Self {
            path: args.config.clone(),
            saved: cfg.clone(),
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
                    let json = self.cfg.to_json();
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
                    self.saved = cfg;
                    self.path = p;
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

// ------------------------------------------------------------------ page helpers

fn heading(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .font_size(20.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
        .into()
}

fn hint(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .opacity(0.7)
        .text_wrapping(TextWrapping::Wrap)
        .into()
}

fn card(children: Vec<View>) -> View {
    Border::new()
        .padding(16.0)
        .corner_radius(8.0)
        .background(ThemeBrush::CardBackground)
        .content(StackPanel::new().spacing(12.0).children(children))
        .into()
}

fn number(
    header: &str,
    value: f64,
    min: f64,
    max: f64,
    set: impl Fn(&mut Config, f32) + Send + Sync + Clone + 'static,
    ctx: &ViewContext<Settings>,
) -> View {
    NumberBox::new()
        .header(header)
        .minimum(min)
        .maximum(max)
        .value(value)
        .small_change(1.0)
        .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
        .width(220.0)
        .horizontal_alignment(HorizontalAlignment::Left)
        .on_value_changed(ctx.callback(move |v: Option<f64>| {
            let set = set.clone();
            let v = opt_num(v).unwrap_or(0.0);
            edit(move |c| set(c, v))
        }))
        .into()
}

fn toggle(
    header: &str,
    on: bool,
    set: impl Fn(&mut Config, bool) + Send + Sync + Clone + 'static,
    ctx: &ViewContext<Settings>,
) -> View {
    ToggleSwitch::new()
        .header(header)
        .is_on(on)
        .on_toggled(ctx.callback(move |v: bool| {
            let set = set.clone();
            edit(move |c| set(c, v))
        }))
        .into()
}

fn text_box(
    header: &str,
    value: &str,
    placeholder: &str,
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    TextBox::new()
        .header(header)
        .text(value)
        .placeholder_text(placeholder)
        .on_text_changed(ctx.callback(move |v: Rc<str>| {
            let set = set.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

fn combo(
    header: &str,
    items: &'static [&'static str],
    value: &str,
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    ComboBox::new()
        .header(header)
        .items_source(items.iter().copied())
        .selected_index(index_of(items, value))
        .min_width(220.0)
        .on_selection_changed(ctx.callback(move |i: Option<usize>| {
            let set = set.clone();
            let v = items
                .get(i.unwrap_or(0))
                .copied()
                .unwrap_or_default()
                .to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

/// Hex text box + swatch, with a full ColorPicker (alpha included) in an expander.
fn color_field(header: &str, value: &str, set: SetText, ctx: &ViewContext<Settings>) -> View {
    let set2 = set.clone();
    StackPanel::new()
        .spacing(6.0)
        .children((
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    text_box(header, value, "#AARRGGBB, #RRGGBB or a name", set, ctx),
                    Border::new()
                        .width(32.0)
                        .height(32.0)
                        .corner_radius(4.0)
                        .border_thickness(1.0)
                        .border_brush(ThemeBrush::CardStroke)
                        .background(to_color(value))
                        .vertical_alignment(VerticalAlignment::Bottom),
                )),
            Expander::new().header("Pick a color").content(
                ColorPicker::new()
                    .color(to_color(value))
                    .is_alpha_enabled(true)
                    .is_hex_input_visible(false)
                    .on_color_changed(ctx.callback(move |c: Color| {
                        let set = set2.clone();
                        let v = hex(c);
                        edit(move |cfg| set(cfg, v.clone()))
                    })),
            ),
        ))
        .into()
}

fn font_box(
    header: &str,
    value: &str,
    fonts: &[String],
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    // The box filters by what's typed; an exact match shows every font so the list stays browsable.
    let q = value.to_lowercase();
    let q = if fonts.iter().any(|f| f.to_lowercase() == q) {
        String::new()
    } else {
        q
    };
    let matches: Vec<String> = fonts
        .iter()
        .filter(|f| q.is_empty() || f.to_lowercase().contains(&q))
        .take(60)
        .cloned()
        .collect();
    let set2 = set.clone();
    AutoSuggestBox::new()
        .header(header)
        .text(value)
        .placeholder_text("Type to search installed fonts")
        .items_source(matches)
        .min_width(260.0)
        .on_text_changed(ctx.callback(move |v: Rc<str>| {
            let set = set.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .on_suggestion_chosen(ctx.callback(move |v: Rc<str>| {
            let set = set2.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

fn tri(v: Option<bool>) -> &'static str {
    match v {
        None => "Default",
        Some(true) => "On",
        Some(false) => "Off",
    }
}

fn from_tri(s: &str) -> Option<bool> {
    match s {
        "On" => Some(true),
        "Off" => Some(false),
        _ => None,
    }
}

fn none_if_empty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}

// ------------------------------------------------------------------ pages

impl Settings {
    fn preview_pane(&self) -> View {
        let image: View = match &self.preview {
            Some(png) => Image::new()
                .source_data(png.clone())
                .stretch(Stretch::Uniform)
                .into(),
            None => ProgressRing::new()
                .is_active(true)
                .width(48.0)
                .height(48.0)
                .into(),
        };
        let mut children: Vec<View> = vec![
            TextBlock::new()
                .text("Preview")
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
            Border::new()
                .corner_radius(8.0)
                .background(ThemeBrush::CardBackground)
                .padding(8.0)
                .min_height(200.0)
                .content(image)
                .into(),
            hint(
                "Primary monitor at its real resolution, with your unsaved changes. Other monitors are drawn the same way at their own size and DPI.",
            ),
        ];
        if let Some(e) = &self.preview_error {
            children.push(
                InfoBar::new()
                    .is_open(true)
                    .severity(InfoBarSeverity::Warning)
                    .title("Preview failed")
                    .message(e.as_str())
                    .into(),
            );
        }
        StackPanel::new().spacing(8.0).children(children).into()
    }

    fn content_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        let items: Vec<DataItem> = c
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let text = match l.kind.to_ascii_lowercase().as_str() {
                    "separator" => "──────── separator ────────".to_string(),
                    "spacer" => "(blank line)".to_string(),
                    _ => format!("{}    {}", l.label, l.value),
                };
                DataItem::new(i.to_string(), text)
            })
            .collect();
        let has_sel = self.selected.is_some_and(|i| i < c.lines.len());

        let mut children: Vec<View> = vec![
            heading("Title"),
            card(vec![
                text_box(
                    "Title (fields allowed)",
                    &c.title,
                    "{ComputerName}",
                    Arc::new(|c, v| c.title = v),
                    ctx,
                ),
                combo(
                    "Title alignment",
                    &ALIGNS,
                    &c.title_align,
                    Arc::new(|c, v| c.title_align = v),
                    ctx,
                ),
            ]),
            heading("Lines"),
            hint(
                "Drag to reorder, or select a line and use the buttons. Each line is a label and a value; the value can mix text and {fields}.",
            ),
            ListView::new()
                .items(items)
                .selected_index(self.selected)
                .can_reorder_items(true)
                .can_drag_items(true)
                .allow_drop(true)
                .max_height(360.0)
                .on_selection_changed(ctx.callback(Msg::Select))
                .on_reordered(ctx.callback(|keys: Vec<Key>| {
                    Msg::Reordered(
                        keys.iter()
                            .filter_map(|k| k.as_str().and_then(|s| s.parse().ok()))
                            .collect(),
                    )
                }))
                .into(),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    Button::new()
                        .content("Add line")
                        .on_click(ctx.message(Msg::AddLine("Line"))),
                    Button::new()
                        .content("Add separator")
                        .on_click(ctx.message(Msg::AddLine("Separator"))),
                    Button::new()
                        .content("Add blank line")
                        .on_click(ctx.message(Msg::AddLine("Spacer"))),
                    Button::new()
                        .content("Move up")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::MoveLine(-1))),
                    Button::new()
                        .content("Move down")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::MoveLine(1))),
                    Button::new()
                        .content("Remove")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::RemoveLine)),
                ))
                .into(),
        ];

        if let Some(i) = self.selected.filter(|i| *i < c.lines.len()) {
            children.push(heading("Selected line"));
            children.push(self.line_editor(i, ctx));
        }

        children.push(heading("Options"));
        children.push(card(vec![
            toggle(
                "Hide lines whose fields are all empty",
                c.hide_empty_lines,
                |c, v| c.hide_empty_lines = v,
                ctx,
            ),
            toggle(
                "Ignore virtual network adapters (Hyper-V, VPN, WSL…)",
                c.hide_virtual_adapters,
                |c, v| c.hide_virtual_adapters = v,
                ctx,
            ),
        ]));

        let reference: Vec<View> = self
            .tokens
            .iter()
            .map(|(t, d)| {
                Grid::new()
                    .columns([GridLength::Pixel(300.0), GridLength::STAR])
                    .children((
                        TextBlock::new()
                            .text(t.as_str())
                            .font_family("Cascadia Mono, Consolas")
                            .is_text_selection_enabled(true),
                        TextBlock::new()
                            .text(d.as_str())
                            .opacity(0.75)
                            .text_wrapping(TextWrapping::Wrap)
                            .grid_column(1),
                    ))
                    .into()
            })
            .collect();
        children.push(
            Expander::new()
                .header("All fields")
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .content(StackPanel::new().spacing(4.0).children(reference))
                .into(),
        );

        StackPanel::new().spacing(12.0).children(children).into()
    }

    fn line_editor(&self, i: usize, ctx: &mut ViewContext<Self>) -> View {
        let l = &self.cfg.lines[i];
        let style = l.style.clone().unwrap_or_default();
        let kind = if l.kind.is_empty() {
            "Line"
        } else {
            l.kind.as_str()
        };
        let mut items: Vec<View> = vec![
            RadioButtons::new()
                .header("Type")
                .max_columns(3)
                .items_source(LINE_TYPES)
                .selected_index(index_of(&LINE_TYPES, kind))
                .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                    let k = LINE_TYPES[s.unwrap_or(0)].to_string();
                    edit_line(i, move |l| {
                        l.kind = if k == "Line" {
                            String::new()
                        } else {
                            k.clone()
                        }
                    })
                }))
                .into(),
        ];
        if !kind.eq_ignore_ascii_case("line") {
            return card(items);
        }

        let q = self.token_query.to_lowercase();
        let suggestions: Vec<String> = self
            .tokens
            .iter()
            .filter(|(t, d)| {
                q.is_empty() || t.to_lowercase().contains(&q) || d.to_lowercase().contains(&q)
            })
            .map(|(t, d)| format!("{t}  –  {d}"))
            .take(60)
            .collect();

        items.extend([
            TextBox::new()
                .header("Label")
                .text(l.label.as_str())
                .on_text_changed(ctx.callback(move |v: Rc<str>| {
                    let v = v.to_string();
                    edit_line(i, move |l| l.label = v.clone())
                }))
                .into(),
            TextBox::new()
                .header("Value")
                .text(l.value.as_str())
                .placeholder_text("{IPv4}")
                .on_text_changed(ctx.callback(move |v: Rc<str>| {
                    let v = v.to_string();
                    edit_line(i, move |l| l.value = v.clone())
                }))
                .into(),
            AutoSuggestBox::new()
                .header("Insert a field")
                .placeholder_text("Search fields, e.g. IP, disk, serial")
                .text(self.token_query.as_str())
                .items_source(suggestions)
                .query_icon(Icon::symbol(Symbol::Add))
                .on_text_changed(ctx.callback(|v: Rc<str>| Msg::TokenQuery(v.to_string())))
                .on_suggestion_chosen(ctx.callback(|v: Rc<str>| Msg::InsertToken(v.to_string())))
                .into(),
            NumberBox::new()
                .header("Show at most this many values (0 = all)")
                .minimum(0.0)
                .maximum(99.0)
                .value(l.max_values as f64)
                .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
                .width(220.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_value_changed(ctx.callback(move |v: Option<f64>| {
                    let n = v.unwrap_or(0.0).max(0.0) as u32;
                    edit_line(i, move |l| l.max_values = n)
                }))
                .into(),
        ]);

        let style_children: Vec<View> = vec![
            hint("Leave a setting empty or on Default to use the Appearance page."),
            font_box(
                "Font",
                style.font.as_deref().unwrap_or(""),
                &self.fonts,
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        let s = l.style.get_or_insert_with(LineStyle::default);
                        s.font = none_if_empty(v);
                    }
                }),
                ctx,
            ),
            NumberBox::new()
                .header("Size (pt, empty = default)")
                .minimum(4.0)
                .maximum(96.0)
                .value(style.font_size.map(|v| v as f64))
                .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
                .width(220.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_value_changed(ctx.callback(move |v: Option<f64>| {
                    let v = opt_num(v);
                    edit_style(i, move |s| s.font_size = v)
                }))
                .into(),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ComboBox::new()
                        .header("Bold")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.bold)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.bold = v)
                        })),
                    ComboBox::new()
                        .header("Italic")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.italic)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.italic = v)
                        })),
                    ComboBox::new()
                        .header("Underline")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.underline)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.underline = v)
                        })),
                    ComboBox::new()
                        .header("Alignment")
                        .items_source(["Default", "Left", "Center", "Right"])
                        .selected_index(
                            ["Default", "Left", "Center", "Right"]
                                .iter()
                                .position(|a| Some(*a) == style.align.as_deref())
                                .unwrap_or(0),
                        )
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = ["", "Left", "Center", "Right"][s.unwrap_or(0)].to_string();
                            edit_style(i, move |st| st.align = none_if_empty(v.clone()))
                        })),
                ))
                .into(),
            color_field(
                "Value color",
                style.color.as_deref().unwrap_or(""),
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        l.style.get_or_insert_with(LineStyle::default).color = none_if_empty(v);
                    }
                }),
                ctx,
            ),
            color_field(
                "Label color",
                style.label_color.as_deref().unwrap_or(""),
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        l.style.get_or_insert_with(LineStyle::default).label_color =
                            none_if_empty(v);
                    }
                }),
                ctx,
            ),
        ];
        items.push(
            Expander::new()
                .header("Style for this line")
                .is_expanded(l.style.is_some())
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .content(StackPanel::new().spacing(12.0).children(style_children))
                .into(),
        );
        card(items)
    }

    fn appearance_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        StackPanel::new()
            .spacing(12.0)
            .children(vec![
                heading("Text"),
                card(vec![
                    font_box(
                        "Font",
                        &c.font,
                        &self.fonts,
                        Arc::new(|c, v| c.font = v),
                        ctx,
                    ),
                    number(
                        "Text size (pt)",
                        c.font_size as f64,
                        4.0,
                        96.0,
                        |c, v| c.font_size = v.max(4.0),
                        ctx,
                    ),
                    number(
                        "Title size (pt)",
                        c.title_font_size as f64,
                        0.0,
                        144.0,
                        |c, v| c.title_font_size = v,
                        ctx,
                    ),
                    toggle("Bold values", c.value_bold, |c, v| c.value_bold = v, ctx),
                    toggle("Text shadow", c.text_shadow, |c, v| c.text_shadow = v, ctx),
                ]),
                heading("Colors"),
                card(vec![
                    color_field(
                        "Title",
                        &c.title_color,
                        Arc::new(|c, v| c.title_color = v),
                        ctx,
                    ),
                    color_field(
                        "Labels",
                        &c.label_color,
                        Arc::new(|c, v| c.label_color = v),
                        ctx,
                    ),
                    color_field(
                        "Values",
                        &c.value_color,
                        Arc::new(|c, v| c.value_color = v),
                        ctx,
                    ),
                ]),
                heading("Panel"),
                card(vec![
                    hint("The rounded box behind the text. Set its alpha to 0 to turn it off."),
                    color_field(
                        "Panel color",
                        &c.panel_color,
                        Arc::new(|c, v| c.panel_color = v),
                        ctx,
                    ),
                    number(
                        "Padding (px at 100%)",
                        c.panel_padding as f64,
                        0.0,
                        200.0,
                        |c, v| c.panel_padding = v,
                        ctx,
                    ),
                    number(
                        "Corner radius",
                        c.panel_corner_radius as f64,
                        0.0,
                        100.0,
                        |c, v| c.panel_corner_radius = v,
                        ctx,
                    ),
                ]),
            ])
            .into()
    }

    fn layout_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        let pos = POSITIONS
            .iter()
            .position(|p| p.0.eq_ignore_ascii_case(&c.position))
            .unwrap_or(2);
        StackPanel::new()
            .spacing(12.0)
            .children(vec![
                heading("Position"),
                card(vec![
                    RadioButtons::new()
                        .max_columns(3)
                        .items_source(POSITIONS.iter().map(|p| p.1))
                        .selected_index(pos)
                        .on_selection_changed(ctx.callback(|s: Option<usize>| {
                            let v = POSITIONS[s.unwrap_or(2)].0.to_string();
                            edit(move |c| c.position = v.clone())
                        }))
                        .into(),
                    number("Distance from the screen edge (px at 100%)", c.margin as f64, 0.0, 2000.0, |c, v| c.margin = v, ctx),
                    hint("The text stays inside the work area, so it never sits under the taskbar."),
                ]),
                heading("Monitors"),
                card(vec![
                    combo("Draw on", &MONITORS, &c.monitors, Arc::new(|c, v| c.monitors = v), ctx),
                    hint("Every monitor gets its own image at its native resolution, with text scaled for its DPI."),
                ]),
                heading("Size"),
                card(vec![
                    number("Limit the text width (px at 100%, 0 = none)", c.text_width_limit as f64, 0.0, 4000.0, |c, v| c.text_width_limit = v, ctx),
                    hint("Values that don't fit are cut off with an ellipsis."),
                ]),
            ])
            .into()
    }

    fn background_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let b = &self.cfg.background;
        let mode = index_of(&BG_MODES, &b.mode);
        let mut children: Vec<View> = vec![
            heading("Background"),
            card(vec![
                RadioButtons::new()
                    .items_source([
                        "Keep my wallpaper (Windows theme, slideshow or picture)",
                        "Solid color",
                        "A specific image",
                    ])
                    .selected_index(mode)
                    .on_selection_changed(ctx.callback(|s: Option<usize>| {
                        let v = BG_MODES[s.unwrap_or(0)].to_string();
                        edit(move |c| c.background.mode = v.clone())
                    }))
                    .into(),
            ]),
        ];
        children.push(card(vec![
            hint(if mode == 0 {
                "Used when your wallpaper is a solid color, or while the picture can't be read."
            } else {
                "Color behind the image (or the whole background in Solid color mode)."
            }),
            color_field(
                "Background color",
                &b.color,
                Arc::new(|c, v| c.background.color = v),
                ctx,
            ),
        ]));
        if mode == 2 {
            children.push(card(vec![
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        TextBox::new()
                            .header("Image")
                            .text(b.image.as_str())
                            .placeholder_text(r"C:\Pictures\wallpaper.jpg or %PUBLIC%\…")
                            .min_width(380.0)
                            .on_text_changed(ctx.callback(|v: Rc<str>| {
                                let v = v.to_string();
                                edit(move |c| c.background.image = v.clone())
                            })),
                        Button::new()
                            .content("Browse…")
                            .vertical_alignment(VerticalAlignment::Bottom)
                            .on_click(ctx.message(Msg::Browse(Pick::Image))),
                    ))
                    .into(),
                combo(
                    "Fit",
                    &FITS,
                    &b.image_position,
                    Arc::new(|c, v| c.background.image_position = v),
                    ctx,
                ),
            ]));
        }
        StackPanel::new().spacing(12.0).children(children).into()
    }

    fn behavior_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        let logon = self.logon.is_some();
        let watch = self.logon.as_deref().is_some_and(|s| s.contains("--watch"));
        let e = &c.export;
        StackPanel::new()
            .spacing(12.0)
            .children(vec![
                heading("Startup"),
                card(vec![
                    ToggleSwitch::new()
                        .header("Draw the info when I sign in")
                        .is_on(logon)
                        .on_toggled(ctx.callback(move |v: bool| Msg::SetLogon(v, watch || v)))
                        .into(),
                    ToggleSwitch::new()
                        .header("Keep it up to date (redraw on dock/undock, resolution, network and wallpaper changes)")
                        .is_on(watch)
                        .is_enabled(logon)
                        .on_toggled(ctx.callback(|v: bool| Msg::SetLogon(true, v)))
                        .into(),
                    hint("Watching costs about 1.4 MB of memory and no CPU while idle; each redraw runs in a separate short-lived process. It's what fixes the shrunken, tiled wallpaper after docking."),
                    number("Also redraw every N minutes (0 = only on changes)", c.refresh_minutes as f64, 0.0, 1440.0, |c, v| c.refresh_minutes = v.max(0.0) as u32, ctx),
                    toggle("Show a notification-area icon while watching", c.tray_icon, |c, v| c.tray_icon = v, ctx),
                ]),
                heading("Inventory export"),
                card(vec![
                    hint("Like BgInfo's database option: each time the info is drawn, one row with every line is written to a file. A network share works."),
                    toggle("Export", e.enabled, |c, v| c.export.enabled = v, ctx),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            TextBox::new()
                                .header("File")
                                .text(e.path.as_str())
                                .placeholder_text(r"\\server\share\inventory.csv")
                                .min_width(380.0)
                                .on_text_changed(ctx.callback(|v: Rc<str>| {
                                    let v = v.to_string();
                                    edit(move |c| c.export.path = v.clone())
                                })),
                            Button::new().content("Browse…").vertical_alignment(VerticalAlignment::Bottom).on_click(ctx.message(Msg::Browse(Pick::Export))),
                        ))
                        .into(),
                    combo("Format", &["Csv", "Json"], &e.format, Arc::new(|c, v| c.export.format = v), ctx),
                    combo("Mode", &["Append", "Overwrite"], &e.mode, Arc::new(|c, v| c.export.mode = v), ctx),
                ]),
                heading("Troubleshooting"),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        Button::new().content("Open log").on_click(ctx.message(Msg::OpenLog)),
                        Button::new().content("Open settings folder").on_click(ctx.message(Msg::OpenFolder)),
                    ))
                    .into(),
            ])
            .into()
    }
}
