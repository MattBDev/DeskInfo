//! # Drawing the wallpapers and putting them on the desktop
//!
//! This is the heart of DeskInfo. [`apply`] runs these steps, each in its own function:
//!
//! 1. [`choose_monitors`]: which screens to draw (all of them, one of them, or a made-up one).
//! 2. [`remember_originals`]: note the user's own wallpaper on each screen, so we can draw on top
//!    of it and put it back later. It is saved in `state.json`.
//! 3. Collect the system information once (`render::build_info`).
//! 4. For each monitor: [`choose_backdrop`] (the picture or colour behind the text), then draw an
//!    image of exactly the monitor's size and save it as a PNG.
//! 5. [`set_wallpapers`]: tell Windows to show each PNG on its monitor.
//! 6. [`clean_up_old_images`]: delete PNGs from earlier runs, then save `state.json`.
//!
//! **Why this fixes BgInfo's tiling problem:** BgInfo makes one big image for all screens. When a
//! laptop docks or undocks, the screens change size but the image doesn't, so Windows tiles or
//! squashes it. DeskInfo makes one image per monitor at that monitor's real size and uses the
//! "Fill" position, so even when Windows reuses an old image for a moment, it never tiles.
//!
//! Windows' wallpaper settings are reached through `IDesktopWallpaper`, a COM interface (an
//! object Windows gives us; think of a Java interface whose implementation lives inside Windows).
//! See `docs/guide/05-one-redraw-step-by-step.md` for a walk through this file.

use crate::config::{self, Config, Fit};
use crate::layout::RectF;
use crate::render::{Backdrop, Gfx, Image, InfoBlock, Target};
use crate::sysinfo::SysInfo;
use crate::win::{self, Paths, is_under, log, take_com_string, to_hstring};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows_core::Result;

/// Dark blue, used behind the text when there's no picture and no colour was chosen.
/// (alpha, red, green, blue), each 0-255.
const DEFAULT_BACKGROUND: (u8, u8, u8, u8) = (255, 31, 42, 68);

/// Screen DPI when Windows doesn't say: 96 dots per inch means "100 % scaling".
const STANDARD_DPI: u32 = 96;

// ------------------------------------------------------------------------------------------------
// What we remember between runs (`state.json`)
// ------------------------------------------------------------------------------------------------

/// The user's own wallpaper on one monitor, before DeskInfo drew on it.
///
/// `#[derive(Serialize, Deserialize)]` lets the `serde` library turn this struct into JSON and
/// back, like Jackson or Gson in Java. The field names are written in `PascalCase` to stay
/// compatible with `state.json` files from DeskInfo version 1.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Original {
    /// Which monitor this belongs to (Windows' long "device path" for it).
    pub monitor_id: Option<String>,
    /// The user's wallpaper file, or `None` for a plain colour.
    pub path: Option<String>,
    /// Our private copy of that file, in case the original moves or is deleted (Windows Spotlight,
    /// theme caches and OneDrive all do this).
    pub copy: Option<String>,
    /// How Windows placed the picture: fill, fit, tile... (a `DWPOS_*` number).
    pub position: i32,
    /// The desktop colour, packed as `0x00BBGGRR` (see [`unpack_colorref`]).
    pub background_color: u32,
    /// `true` when the user had a plain colour instead of a picture.
    pub solid_color: bool,
}

impl Original {
    /// The text in `path`, but only if it names a file that exists.
    fn existing(path: &Option<String>) -> Option<String> {
        path.as_ref()
            .filter(|p| !p.is_empty() && Path::new(p).exists())
            .cloned()
    }

    /// Which file to put back when restoring: the user's real file if it's still there.
    pub fn restore_path(&self) -> Option<String> {
        Self::existing(&self.path).or_else(|| Self::existing(&self.copy))
    }

    /// Which file to draw on: our copy first, because we already know it can be read.
    pub fn render_path(&self) -> Option<String> {
        Self::existing(&self.copy).or_else(|| Self::existing(&self.path))
    }
}

/// Everything in `state.json`.
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct State {
    /// The original wallpaper of each monitor we've seen.
    pub monitors: Vec<Original>,
    /// The most recently captured wallpaper, used for a monitor we've never seen before.
    pub default: Option<Original>,
    /// The PNG files we set last time.
    pub rendered: Vec<String>,
}

impl State {
    /// Reads `state.json`. A missing or broken file gives an empty state.
    pub fn load() -> State {
        std::fs::read_to_string(Paths::state())
            .ok()
            // Some editors put an invisible "byte order mark" at the start of the file; skip it.
            .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    /// Writes `state.json`. It writes a temporary file first and then renames it, so a crash
    /// halfway through can never leave a half-written file behind.
    pub fn save(&self) {
        let path = Paths::state();
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, serde_json::to_string(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }

    /// The saved original for exactly this monitor, if we've seen it before.
    fn known(&self, monitor_id: &str) -> Option<&Original> {
        self.monitors.iter().find(|m| {
            m.monitor_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(monitor_id))
        })
    }

    /// The original to use for this monitor: its own, or else the most recent one.
    pub fn for_monitor(&self, monitor_id: &str) -> Option<&Original> {
        self.known(monitor_id).or(self.default.as_ref())
    }

    /// Forgets what we knew about one monitor.
    fn forget(&mut self, monitor_id: &str) {
        // `retain` keeps the items for which the test is true, like Java's `removeIf` reversed.
        self.monitors.retain(|m| {
            !m.monitor_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(monitor_id))
        });
    }
}

// ------------------------------------------------------------------------------------------------
// Monitors
// ------------------------------------------------------------------------------------------------

/// One screen, as DeskInfo sees it.
#[derive(Clone, Debug)]
pub struct Monitor {
    /// Windows' name for it (a long "device path" string).
    pub id: String,
    /// 0, 1, 2...: the order Windows lists them in. Used in file names and `--monitor N`.
    pub index: u32,
    /// The whole screen, in desktop coordinates. The primary monitor's top-left is (0, 0); a
    /// screen to its left has negative x values.
    pub bounds: RECT,
    /// The "work area": the screen minus the taskbar.
    pub work: RECT,
    /// Is this the main display (the one with the Start button)?
    pub primary: bool,
    /// Dots per inch: 96 at 100 % scaling, 144 at 150 %, and so on.
    pub dpi: u32,
}

impl Monitor {
    fn width(&self) -> u32 {
        (self.bounds.right - self.bounds.left) as u32
    }
    fn height(&self) -> u32 {
        (self.bounds.bottom - self.bounds.top) as u32
    }
}

/// Asks Windows for its wallpaper object (fails when there's no desktop, for example in a service).
pub fn wallpaper_api() -> Result<IDesktopWallpaper> {
    // SAFETY: creating a COM object; COM was started in `main`.
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// Lists the monitors that are connected right now.
pub fn monitors(wallpaper: &IDesktopWallpaper) -> Vec<Monitor> {
    let mut list = Vec::new();
    // SAFETY: plain COM calls on a valid object.
    let count = unsafe { wallpaper.GetMonitorDevicePathCount() }.unwrap_or(0);
    for index in 0..count {
        if let Some(monitor) = read_monitor(wallpaper, index) {
            list.push(monitor);
        }
    }
    list
}

/// Reads one monitor's details. Returns `None` for monitors Windows remembers but that aren't
/// connected right now.
fn read_monitor(wallpaper: &IDesktopWallpaper, index: u32) -> Option<Monitor> {
    // SAFETY: each call below either returns a value or an error; `take_com_string` copies the
    // text Windows returns into a Rust `String` and frees Windows' copy.
    unsafe {
        let id = take_com_string(wallpaper.GetMonitorDevicePathAt(index).ok()?);
        let bounds = wallpaper.GetMonitorRECT(&to_hstring(&id)).ok()?;
        if bounds.right - bounds.left <= 0 || bounds.bottom - bounds.top <= 0 {
            return None;
        }

        // MONITORINFO is a C struct that Windows fills in for us. C functions often check the
        // first field, `cbSize` ("count of bytes"), to know which version of the struct we have,
        // so we set it to the struct's size. `..Default::default()` sets every other field to 0.
        let handle = MonitorFromRect(&bounds, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // `&mut info` passes the struct's address so Windows can write into it (an "out
        // parameter"), like handing a Java method an object for it to fill in.
        let (work, primary) = if GetMonitorInfoW(handle, &mut info).as_bool() {
            (info.rcWork, info.dwFlags & MONITORINFOF_PRIMARY != 0)
        } else {
            (bounds, bounds.left == 0 && bounds.top == 0)
        };

        let (mut dpi_x, mut dpi_y) = (STANDARD_DPI, STANDARD_DPI);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

        Some(Monitor {
            id,
            index,
            bounds,
            work,
            primary,
            dpi: dpi_x.max(48),
        })
    }
}

/// A pretend monitor for previews when there's no real desktop (for example in CI).
/// The work area leaves room at the bottom for a taskbar.
pub fn synthetic_monitor(width: u32, height: u32, dpi: u32) -> Monitor {
    let taskbar_height = (48 * dpi / STANDARD_DPI) as i32;
    let bounds = RECT {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    Monitor {
        id: String::new(),
        index: 0,
        bounds,
        work: RECT {
            bottom: height as i32 - taskbar_height,
            ..bounds
        },
        primary: true,
        dpi,
    }
}

/// Step 1: which monitors to draw. `None` means "there's nothing to draw on".
fn choose_monitors(
    wallpaper: Option<&IDesktopWallpaper>,
    options: &Options,
    preview: bool,
) -> Option<Vec<Monitor>> {
    let mut list = match options.synthetic.filter(|_| preview) {
        Some((width, height, dpi)) => vec![synthetic_monitor(width, height, dpi)],
        None => wallpaper.map(monitors).unwrap_or_default(),
    };
    if list.is_empty() {
        if !preview {
            return None;
        }
        // A preview always draws something, even with no screens attached.
        list.push(synthetic_monitor(1920, 1080, STANDARD_DPI));
    }

    // `--monitor primary` or `--monitor N`: keep just that one (the first one if not found).
    if let Some(only) = options.only {
        let pick = if only.eq_ignore_ascii_case("primary") {
            list.iter().position(|m| m.primary)
        } else {
            let wanted = only.parse::<usize>().ok();
            wanted.and_then(|i| list.iter().position(|m| m.index as usize == i))
        };
        list = vec![list[pick.unwrap_or(0)].clone()];
    }
    Some(list)
}

// ------------------------------------------------------------------------------------------------
// Remembering the user's wallpaper
// ------------------------------------------------------------------------------------------------

/// Is this one of the PNG files DeskInfo made?
fn is_ours(path: &str) -> bool {
    is_under(path, &Paths::rendered())
}

/// The wallpaper file currently on this monitor ("" for a plain colour).
fn current_wallpaper(wallpaper: &IDesktopWallpaper, monitor_id: &str) -> String {
    // SAFETY: a COM call; the returned text is copied and freed by `take_com_string`.
    unsafe {
        wallpaper
            .GetWallpaper(&to_hstring(monitor_id))
            .map(take_com_string)
            .unwrap_or_default()
    }
}

/// Did the user (not DeskInfo) put this wallpaper there? If so, it's the new original.
fn is_foreign(current: &str, known: Option<&Original>) -> bool {
    if known.is_none() {
        return true; // a monitor we've never seen: whatever is there is the user's
    }
    if current.is_empty() || is_ours(current) {
        return false;
    }
    // Right after docking, Windows sometimes reports its own cached copy of *our* image.
    !is_under(current, &Paths::themes_cache())
}

/// Used by the watcher: has the user picked a new wallpaper on any monitor?
pub fn has_foreign_wallpaper() -> bool {
    let Ok(wallpaper) = wallpaper_api() else {
        return false;
    };
    let state = State::load();
    monitors(&wallpaper).iter().any(|m| {
        let current = current_wallpaper(&wallpaper, &m.id);
        is_foreign(&current, state.for_monitor(&m.id))
    })
}

/// Step 2: for each monitor, if the user has a wallpaper there that we haven't seen yet,
/// remember it in `state`. With `recapture`, anything that isn't ours counts as new.
fn remember_originals(
    gfx: &Gfx,
    wallpaper: &IDesktopWallpaper,
    monitors: &[Monitor],
    state: &mut State,
    recapture: bool,
) {
    // SAFETY: plain COM calls that return numbers.
    let position = unsafe { wallpaper.GetPosition() }
        .map(|p| p.0)
        .unwrap_or(DWPOS_FILL.0);
    let color = unsafe { wallpaper.GetBackgroundColor() }
        .map(|c| c.0)
        .unwrap_or(0);

    for monitor in monitors {
        let current = current_wallpaper(wallpaper, &monitor.id);
        let known = state.known(&monitor.id).cloned();
        let is_new = if recapture {
            !is_ours(&current)
        } else {
            is_foreign(&current, known.as_ref().or(state.default.as_ref()))
        };

        if !is_new {
            // Nothing new. If this monitor was never saved, give it a copy of the default entry.
            if known.is_none()
                && let Some(default) = state.default.clone()
            {
                state.monitors.push(Original {
                    monitor_id: Some(monitor.id.clone()),
                    ..default
                });
            }
            continue;
        }

        let original = capture(gfx, &monitor.id, &current, position, color);
        let description = if original.solid_color {
            "(solid colour)".to_string()
        } else {
            current.clone()
        };
        log(&format!(
            "Captured wallpaper for monitor {}: {} ({:?})",
            monitor.index,
            description,
            fit_from_position(original.position)
        ));
        state.forget(&monitor.id);
        state.default = Some(Original {
            monitor_id: None,
            ..original.clone()
        });
        state.monitors.push(original);
    }
}

/// For a preview before DeskInfo has ever run: draw on whatever wallpaper is showing now,
/// without saving anything.
fn peek_at_current_wallpapers(
    wallpaper: &IDesktopWallpaper,
    monitors: &[Monitor],
    state: &mut State,
) {
    for monitor in monitors {
        let current = current_wallpaper(wallpaper, &monitor.id);
        if !current.is_empty() && !is_ours(&current) {
            // SAFETY: a plain COM call that returns a number.
            let position = unsafe { wallpaper.GetPosition() }
                .map(|p| p.0)
                .unwrap_or(DWPOS_FILL.0);
            state.monitors.push(Original {
                monitor_id: Some(monitor.id.clone()),
                path: Some(current),
                position,
                ..Default::default()
            });
        }
    }
}

/// Builds the [`Original`] record for a wallpaper we've just found, and keeps a private copy of
/// the picture.
fn capture(gfx: &Gfx, monitor_id: &str, current: &str, position: i32, color: u32) -> Original {
    let mut original = Original {
        monitor_id: Some(monitor_id.to_string()),
        position,
        background_color: color,
        ..Default::default()
    };
    if current.is_empty() || !Path::new(current).exists() {
        original.solid_color = true;
        return original;
    }
    original.path = Some(current.to_string());
    if let Some(readable) = readable_version(gfx, current) {
        original.copy = make_private_copy(current, &readable);
    }
    original
}

/// A file with the user's picture that we can actually read. Usually the file itself; if Windows
/// can't decode it (for example HEIC or WebP without the codec installed), the JPEG copy Windows
/// made for the desktop, which at this moment is still the user's picture.
fn readable_version(gfx: &Gfx, current: &str) -> Option<PathBuf> {
    if gfx.can_decode(current) {
        return Some(PathBuf::from(current));
    }
    let transcoded = Paths::themes_cache().join("TranscodedWallpaper");
    if transcoded.exists() && gfx.can_decode(&transcoded.to_string_lossy()) {
        return Some(transcoded);
    }
    log(&format!("Cannot decode wallpaper {current}"));
    None
}

/// Copies `readable` into DeskInfo's `originals` folder and returns the copy's path.
/// The name is a hash of the path, size and date, so the same picture is copied only once.
fn make_private_copy(current: &str, readable: &Path) -> Option<String> {
    let metadata = std::fs::metadata(readable).ok();
    let modified_seconds = metadata
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let size = metadata.map(|m| m.len()).unwrap_or(0);
    let extension = if readable == Path::new(current) {
        readable
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default()
    } else {
        ".jpg".into() // Windows' transcoded copy is always a JPEG
    };

    let folder = Paths::originals();
    let _ = std::fs::create_dir_all(&folder);
    let name = win::hash(&format!("{current}|{size}|{modified_seconds}"));
    let copy = folder.join(format!("{name}{extension}"));
    if copy.exists() || std::fs::copy(readable, &copy).is_ok() {
        Some(copy.to_string_lossy().into_owned())
    } else {
        None
    }
}

// ------------------------------------------------------------------------------------------------
// apply: the whole job
// ------------------------------------------------------------------------------------------------

/// Settings for one call to [`apply`].
///
/// The `'a` is a "lifetime": it says the borrowed paths and text in here must stay alive at least
/// as long as this struct. In Java every reference keeps its object alive; Rust checks it at
/// compile time instead. See `docs/guide/02-rust-for-java-and-python.md`.
pub struct Options<'a> {
    /// Write images here instead of changing the desktop.
    pub preview_dir: Option<&'a Path>,
    /// Treat whatever is on screen now as the new original.
    pub recapture: bool,
    /// Only draw this monitor (a number, or "primary"). Used by the settings window preview.
    pub only: Option<&'a str>,
    /// Exact output file for a one-monitor preview.
    pub out_file: Option<&'a Path>,
    /// Preview a made-up display of this (width, height, dpi) instead of the real monitors.
    pub synthetic: Option<(u32, u32, u32)>,
}

/// What [`apply`] produced.
pub struct Outcome {
    /// The PNG files written, one per monitor.
    pub files: Vec<PathBuf>,
    /// The information that was drawn (also used for the inventory export).
    pub info: InfoBlock,
}

/// One monitor's finished image.
struct Rendered {
    monitor: Monitor,
    file: PathBuf,
}

/// Draws the information on every monitor's wallpaper and shows it on the desktop; or, in preview
/// mode, only writes the PNG files. See the top of this file for the steps.
pub fn apply(cfg: &Config, options: &Options) -> Result<Outcome> {
    let preview = options.preview_dir.is_some() || options.out_file.is_some();
    let gfx = Gfx::new()?;
    let wallpaper = wallpaper_api().ok();

    // Step 1.
    let Some(monitors) = choose_monitors(wallpaper.as_ref(), options, preview) else {
        log("No active monitors found.");
        return Ok(Outcome {
            files: vec![],
            info: InfoBlock::default(),
        });
    };

    // Step 2. A preview only reads; it never changes what we remember.
    let mut state = State::load();
    match &wallpaper {
        Some(wallpaper) if !preview => {
            remember_originals(&gfx, wallpaper, &monitors, &mut state, options.recapture)
        }
        Some(wallpaper) if state.default.is_none() => {
            peek_at_current_wallpapers(wallpaper, &monitors, &mut state)
        }
        _ => {}
    }

    // Step 3: collect the information once, for all monitors.
    let mut source = SysInfo::new(cfg.hide_virtual_adapters);
    let info = crate::render::build_info(cfg, &mut source);

    // Step 4: draw each monitor at its exact size.
    let out_dir = options
        .preview_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(Paths::rendered);
    let _ = std::fs::create_dir_all(&out_dir);
    let desktop = desktop_bounds(&monitors);
    let stamp = timestamp();
    let mut image_cache: HashMap<String, Option<Image>> = HashMap::new();
    let mut results = Vec::new();
    for monitor in &monitors {
        let (image_path, fit, color) = choose_backdrop(cfg, state.for_monitor(&monitor.id));
        let image = image_path.and_then(|path| load_image_once(&gfx, &mut image_cache, path));
        let show_text = !cfg.monitors.eq_ignore_ascii_case("primary") || monitor.primary;
        let bitmap = gfx.render(
            cfg,
            show_text.then_some(&info),
            &target_for(monitor, desktop),
            &Backdrop { image, fit, color },
        )?;
        // A new name every time: Windows caches wallpapers by file name and may ignore a file
        // it thinks it has already shown.
        let file = match options.out_file {
            Some(file) => file.to_path_buf(),
            None => out_dir.join(format!(
                "monitor{}_{}x{}_{}.png",
                monitor.index,
                monitor.width(),
                monitor.height(),
                stamp
            )),
        };
        gfx.save_png(&bitmap, &file.to_string_lossy())?;
        results.push(Rendered {
            monitor: monitor.clone(),
            file,
        });
    }

    if preview {
        return Ok(Outcome {
            files: results.into_iter().map(|r| r.file).collect(),
            info,
        });
    }

    // Steps 5 and 6. Not a preview, so `choose_monitors` found real monitors through the
    // wallpaper object: it can't be `None` here.
    set_wallpapers(&wallpaper.unwrap(), &results);
    clean_up_old_images(&results);
    state.rendered = results
        .iter()
        .map(|r| r.file.to_string_lossy().into_owned())
        .collect();
    clean_up_old_copies(&state);
    state.save();
    log(&format!(
        "Rendered {} monitor(s): {}",
        results.len(),
        describe(&results)
    ));

    Ok(Outcome {
        files: results.into_iter().map(|r| r.file).collect(),
        info,
    })
}

/// The smallest rectangle around all monitors (the "virtual desktop").
fn desktop_bounds(monitors: &[Monitor]) -> RECT {
    RECT {
        left: monitors.iter().map(|m| m.bounds.left).min().unwrap_or(0),
        top: monitors.iter().map(|m| m.bounds.top).min().unwrap_or(0),
        right: monitors.iter().map(|m| m.bounds.right).max().unwrap_or(0),
        bottom: monitors.iter().map(|m| m.bounds.bottom).max().unwrap_or(0),
    }
}

/// The current time as digits, like `20261203181120123`, to make file names unique.
fn timestamp() -> String {
    let t = win::now_local();
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

/// Step 4a: what goes behind the text on this monitor. Returns (picture file, how to fit it,
/// colour). The colour shows wherever the picture doesn't cover.
fn choose_backdrop(
    cfg: &Config,
    original: Option<&Original>,
) -> (Option<String>, Fit, (u8, u8, u8, u8)) {
    let chosen_color = config::parse_color(&cfg.background.color, DEFAULT_BACKGROUND);
    match cfg.background.mode.to_ascii_lowercase().as_str() {
        // A plain colour.
        "color" | "colour" => (None, Fit::Fill, chosen_color),
        // A picture chosen in the settings.
        "image" => {
            let path =
                Some(win::expand_env(&cfg.background.image)).filter(|p| Path::new(p).exists());
            (
                path,
                config::parse_fit(&cfg.background.image_position),
                chosen_color,
            )
        }
        // The default: draw on the user's own wallpaper.
        _ => match original {
            Some(o) if o.solid_color => (None, Fit::Fill, unpack_colorref(o.background_color)),
            Some(o) => (
                o.render_path(),
                fit_from_position(o.position),
                unpack_colorref(o.background_color),
            ),
            None => (None, Fit::Fill, chosen_color),
        },
    }
}

/// Loads a picture, or reuses it if another monitor already loaded the same file.
/// A picture that fails to load is logged once and drawn as "no picture".
fn load_image_once<'c>(
    gfx: &Gfx,
    cache: &'c mut HashMap<String, Option<Image>>,
    path: String,
) -> Option<&'c Image> {
    // `entry(..).or_insert_with(..)` is like Java's `map.computeIfAbsent(key, k -> ...)`.
    cache
        .entry(path.clone())
        .or_insert_with(|| {
            gfx.load_image(&path)
                .map_err(|e| log(&format!("Cannot load {path}: {e}")))
                .ok()
        })
        .as_ref()
}

/// Step 4b: the drawing area for one monitor. Everything is moved so that this monitor's top-left
/// corner is (0, 0), because that's where the image starts.
fn target_for(monitor: &Monitor, desktop: RECT) -> Target {
    let (left, top) = (monitor.bounds.left, monitor.bounds.top);
    let work = monitor.work;
    Target {
        width: monitor.width(),
        height: monitor.height(),
        dpi: monitor.dpi,
        work: RectF::new(
            (work.left - left) as f32,
            (work.top - top) as f32,
            (work.right - work.left) as f32,
            (work.bottom - work.top) as f32,
        ),
        span: RectF::new(
            (desktop.left - left) as f32,
            (desktop.top - top) as f32,
            (desktop.right - desktop.left) as f32,
            (desktop.bottom - desktop.top) as f32,
        ),
    }
}

/// Step 5: show each image on its monitor, using "Fill". With an image of exactly the right size,
/// Fill is pixel-perfect. If Windows shows an old image for a moment after docking, Fill still
/// only scales it; it never tiles it.
fn set_wallpapers(wallpaper: &IDesktopWallpaper, results: &[Rendered]) {
    // SAFETY: COM calls with strings that live until each call returns.
    unsafe {
        let _ = wallpaper.SetPosition(DWPOS_FILL);
        for r in results {
            let file = to_hstring(&r.file.to_string_lossy());
            if let Err(e) = wallpaper.SetWallpaper(&to_hstring(&r.monitor.id), &file) {
                log(&format!(
                    "SetWallpaper failed for monitor {}: {e}",
                    r.monitor.index
                ));
            }
        }
    }
}

/// Step 6: delete every file in the `rendered` folder except the ones we just set.
fn clean_up_old_images(results: &[Rendered]) {
    let keep: Vec<String> = results
        .iter()
        .map(|r| r.file.to_string_lossy().to_lowercase())
        .collect();
    delete_files_except(&Paths::rendered(), &keep);
}

/// Deletes private wallpaper copies that no monitor uses any more.
fn clean_up_old_copies(state: &State) {
    let used: Vec<String> = state
        .monitors
        .iter()
        .chain(state.default.iter())
        .filter_map(|o| o.copy.as_ref().map(|c| c.to_lowercase()))
        .collect();
    delete_files_except(&Paths::originals(), &used);
}

/// Deletes each file in `folder` whose lower-case path isn't in `keep`.
/// (Windows file names ignore letter case, so we compare in lower case.)
fn delete_files_except(folder: &Path, keep: &[String]) {
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            if !keep.contains(&entry.path().to_string_lossy().to_lowercase()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// A short description for the log, like `#0 2560x1440 @144dpi, #1 1920x1080 @96dpi`.
fn describe(results: &[Rendered]) -> String {
    results
        .iter()
        .map(|r| {
            let m = &r.monitor;
            format!("#{} {}x{} @{}dpi", m.index, m.width(), m.height(), m.dpi)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// ------------------------------------------------------------------------------------------------
// Restoring
// ------------------------------------------------------------------------------------------------

/// Puts the user's original wallpapers back.
pub fn restore() -> Result<()> {
    let state = State::load();
    let Some(first) = state
        .default
        .clone()
        .or_else(|| state.monitors.first().cloned())
    else {
        log("Nothing to restore.");
        return Ok(());
    };
    let wallpaper = wallpaper_api()?;
    // SAFETY: COM calls with strings that live until each call returns.
    unsafe {
        wallpaper.SetPosition(DESKTOP_WALLPAPER_POSITION(first.position))?;
        for monitor in monitors(&wallpaper) {
            let Some(original) = state.for_monitor(&monitor.id) else {
                continue;
            };
            let id = to_hstring(&monitor.id);
            if original.solid_color {
                let _ = wallpaper.SetBackgroundColor(COLORREF(original.background_color));
                let _ = wallpaper.SetWallpaper(&id, &to_hstring(""));
            } else if let Some(path) = original.restore_path() {
                let _ = wallpaper.SetWallpaper(&id, &to_hstring(&path));
            }
        }
    }
    log("Restored original wallpaper.");
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// Small conversions
// ------------------------------------------------------------------------------------------------

/// Windows stores a colour as one number, `0x00BBGGRR`: blue in the third byte, green in the
/// second, red in the lowest. We shift each byte down and mask it off (`& 0xFF` keeps the lowest
/// 8 bits) to get (alpha, red, green, blue).
fn unpack_colorref(c: u32) -> (u8, u8, u8, u8) {
    (
        255,
        (c & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
    )
}

/// Turns Windows' wallpaper position number into our [`Fit`].
fn fit_from_position(position: i32) -> Fit {
    match DESKTOP_WALLPAPER_POSITION(position) {
        DWPOS_CENTER => Fit::Center,
        DWPOS_TILE => Fit::Tile,
        DWPOS_STRETCH => Fit::Stretch,
        DWPOS_FIT => Fit::Fit,
        DWPOS_SPAN => Fit::Span,
        _ => Fit::Fill,
    }
}
