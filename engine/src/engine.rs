//! The main operation: remember the user's real wallpaper per monitor, render each monitor at its exact
//! native resolution, and apply it with IDesktopWallpaper + "Fill" so Windows never tiles or shrinks it.

use crate::config::{self, Config, Fit};
use crate::layout::RectF;
use crate::render::{Backdrop, Gfx, Image, InfoBlock, Target};
use crate::sysinfo::SysInfo;
use crate::win::{self, Paths, is_under, log, take_com_string};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DESKTOP_WALLPAPER_POSITION, DWPOS_FILL, DesktopWallpaper, IDesktopWallpaper};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows_core::Result;

// ---------------------------------------------------------------------- state (same JSON as v1)

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Original {
    pub monitor_id: Option<String>,
    /// The user's wallpaper file (None for a solid colour).
    pub path: Option<String>,
    /// Our private copy, in case the original moves (Spotlight, theme cache, OneDrive...).
    pub copy: Option<String>,
    pub position: i32,
    /// COLORREF 0x00BBGGRR
    pub background_color: u32,
    pub solid_color: bool,
}

impl Original {
    fn existing(p: &Option<String>) -> Option<String> {
        p.as_ref().filter(|p| !p.is_empty() && Path::new(p).exists()).cloned()
    }
    /// For restoring: the real file if it still exists.
    pub fn restore_path(&self) -> Option<String> {
        Self::existing(&self.path).or_else(|| Self::existing(&self.copy))
    }
    /// For rendering: our copy is preferred because it's known to be decodable.
    pub fn render_path(&self) -> Option<String> {
        Self::existing(&self.copy).or_else(|| Self::existing(&self.path))
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct State {
    pub monitors: Vec<Original>,
    /// Most recently captured wallpaper; used for monitors we've never seen.
    pub default: Option<Original>,
    pub rendered: Vec<String>,
}

impl State {
    pub fn load() -> State {
        std::fs::read_to_string(Paths::state())
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Paths::state();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
    fn known(&self, id: &str) -> Option<&Original> {
        self.monitors
            .iter()
            .find(|m| m.monitor_id.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(id)))
    }
    pub fn for_monitor(&self, id: &str) -> Option<&Original> {
        self.known(id).or(self.default.as_ref())
    }
}

// ---------------------------------------------------------------------- monitors

#[derive(Clone, Debug)]
pub struct Monitor {
    pub id: String,
    pub index: u32,
    pub bounds: RECT,
    pub work: RECT,
    pub primary: bool,
    pub dpi: u32,
}

pub fn wallpaper_api() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

pub fn monitors(dw: &IDesktopWallpaper) -> Vec<Monitor> {
    let mut out = Vec::new();
    let n = unsafe { dw.GetMonitorDevicePathCount() }.unwrap_or(0);
    for i in 0..n {
        unsafe {
            let Ok(p) = dw.GetMonitorDevicePathAt(i) else {
                continue;
            };
            let id = take_com_string(p);
            // Fails for monitors Windows remembers but that aren't attached right now.
            let Ok(r) = dw.GetMonitorRECT(&win::to_hstring(&id)) else {
                continue;
            };
            if r.right - r.left <= 0 || r.bottom - r.top <= 0 {
                continue;
            }
            let hm = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (work, primary) = if GetMonitorInfoW(hm, &mut mi).as_bool() {
                (mi.rcWork, mi.dwFlags & MONITORINFOF_PRIMARY != 0)
            } else {
                (r, r.left == 0 && r.top == 0)
            };
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            out.push(Monitor {
                id,
                index: i,
                bounds: r,
                work,
                primary,
                dpi: dx.max(48),
            });
        }
    }
    out
}

/// A stand-in display for previews when there's no interactive desktop (CI, services).
pub fn synthetic_monitor(w: u32, h: u32, dpi: u32) -> Monitor {
    let taskbar = (48 * dpi / 96) as i32;
    let r = RECT {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    };
    Monitor {
        id: String::new(),
        index: 0,
        bounds: r,
        work: RECT {
            bottom: h as i32 - taskbar,
            ..r
        },
        primary: true,
        dpi,
    }
}

fn is_ours(p: &str) -> bool {
    is_under(p, &Paths::rendered())
}

fn current(dw: &IDesktopWallpaper, id: &str) -> String {
    unsafe { dw.GetWallpaper(&win::to_hstring(id)).map(take_com_string).unwrap_or_default() }
}

/// Did the user (not us) put this wallpaper there?
fn is_foreign(cur: &str, known: Option<&Original>) -> bool {
    let Some(_) = known else { return true }; // never seen: capture whatever is there
    if cur.is_empty() || is_ours(cur) {
        return false;
    }
    // After a dock/undock Windows sometimes reports its transcoded cache of *our* image.
    !is_under(cur, &Paths::themes_cache())
}

pub fn has_foreign_wallpaper() -> bool {
    let Ok(dw) = wallpaper_api() else {
        return false;
    };
    let state = State::load();
    monitors(&dw)
        .iter()
        .any(|m| is_foreign(&current(&dw, &m.id), state.for_monitor(&m.id)))
}

fn capture(gfx: &Gfx, id: &str, cur: &str, pos: i32, bg: u32) -> Original {
    let mut o = Original {
        monitor_id: Some(id.to_string()),
        position: pos,
        background_color: bg,
        ..Default::default()
    };
    if cur.is_empty() || !Path::new(cur).exists() {
        o.solid_color = true;
        return o;
    }
    o.path = Some(cur.to_string());
    // If WIC can't decode it (missing HEIC/WebP codec...), use the JPEG Windows transcoded for the
    // desktop – right now that's still the user's picture.
    let candidate = if gfx.can_decode(cur) {
        Some(PathBuf::from(cur))
    } else {
        let t = Paths::themes_cache().join("TranscodedWallpaper");
        if t.exists() && gfx.can_decode(&t.to_string_lossy()) {
            Some(t)
        } else {
            log(&format!("Cannot decode wallpaper {cur}"));
            None
        }
    };
    if let Some(c) = candidate {
        let meta = std::fs::metadata(&c).ok();
        let stamp = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ext = if c.as_path() == Path::new(cur) {
            Path::new(cur)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default()
        } else {
            ".jpg".into()
        };
        let dir = Paths::originals();
        let _ = std::fs::create_dir_all(&dir);
        let copy = dir.join(format!(
            "{}{ext}",
            win::hash(&format!("{cur}|{}|{stamp}", meta.map(|m| m.len()).unwrap_or(0)))
        ));
        if copy.exists() || std::fs::copy(&c, &copy).is_ok() {
            o.copy = Some(copy.to_string_lossy().into_owned());
        }
    }
    o
}

// ---------------------------------------------------------------------- apply

pub struct Options<'a> {
    /// Write images here instead of changing the desktop.
    pub preview_dir: Option<&'a Path>,
    /// Treat whatever is on screen now as the new original.
    pub recapture: bool,
    /// Only render this monitor (index, or "primary") – used by the settings app preview.
    pub only: Option<&'a str>,
    /// Exact output file for a single-monitor preview.
    pub out_file: Option<&'a Path>,
    /// Preview a made-up display of this size and DPI instead of the real monitors.
    pub synthetic: Option<(u32, u32, u32)>,
}

pub struct Outcome {
    pub files: Vec<PathBuf>,
    pub info: InfoBlock,
}

pub fn apply(cfg: &Config, opt: &Options) -> Result<Outcome> {
    let preview = opt.preview_dir.is_some() || opt.out_file.is_some();
    let gfx = Gfx::new()?;
    let dw = wallpaper_api().ok();
    let mut mons = match opt.synthetic.filter(|_| preview) {
        Some((w, h, dpi)) => vec![synthetic_monitor(w, h, dpi)],
        None => dw.as_ref().map(monitors).unwrap_or_default(),
    };
    if mons.is_empty() {
        if !preview {
            log("No active monitors found.");
            return Ok(Outcome {
                files: vec![],
                info: InfoBlock::default(),
            });
        }
        mons.push(synthetic_monitor(1920, 1080, 96));
    }
    if let Some(only) = opt.only {
        let pick = if only.eq_ignore_ascii_case("primary") {
            mons.iter().position(|m| m.primary).unwrap_or(0)
        } else {
            only.parse::<usize>()
                .ok()
                .and_then(|i| mons.iter().position(|m| m.index as usize == i))
                .unwrap_or(0)
        };
        mons = vec![mons[pick].clone()];
    }

    // 1. Learn the user's real wallpaper per monitor (never learning our own output). Previews only read.
    let mut state = State::load();
    if let Some(dw) = dw.as_ref().filter(|_| !preview) {
        let pos = unsafe { dw.GetPosition() }.map(|p| p.0).unwrap_or(DWPOS_FILL.0);
        let bg = unsafe { dw.GetBackgroundColor() }.map(|c| c.0).unwrap_or(0);
        for m in &mons {
            let cur = current(dw, &m.id);
            let known = state.known(&m.id).cloned();
            let foreign = if opt.recapture {
                !is_ours(&cur)
            } else {
                is_foreign(&cur, known.as_ref().or(state.default.as_ref()))
            };
            if !foreign {
                if known.is_none() {
                    if let Some(d) = state.default.clone() {
                        state.monitors.push(Original {
                            monitor_id: Some(m.id.clone()),
                            ..d
                        });
                    }
                }
                continue;
            }
            let o = capture(&gfx, &m.id, &cur, pos, bg);
            log(&format!(
                "Captured wallpaper for monitor {}: {} ({:?})",
                m.index,
                if o.solid_color { "(solid colour)".to_string() } else { cur.clone() },
                fit_from_pos(o.position)
            ));
            state
                .monitors
                .retain(|x| !x.monitor_id.as_deref().is_some_and(|i| i.eq_ignore_ascii_case(&m.id)));
            state.default = Some(Original {
                monitor_id: None,
                ..o.clone()
            });
            state.monitors.push(o);
        }
    } else if preview && state.default.is_none() {
        // Preview before the first real run: show the current wallpaper if it isn't ours.
        if let Some(dw) = dw.as_ref() {
            for m in &mons {
                let cur = current(dw, &m.id);
                if !cur.is_empty() && !is_ours(&cur) {
                    let pos = unsafe { dw.GetPosition() }.map(|p| p.0).unwrap_or(DWPOS_FILL.0);
                    state.monitors.push(Original {
                        monitor_id: Some(m.id.clone()),
                        path: Some(cur),
                        position: pos,
                        ..Default::default()
                    });
                }
            }
        }
    }

    // 2. Gather the info once.
    let mut si = SysInfo::new(cfg.hide_virtual_adapters);
    let info = crate::render::build_info(cfg, &mut si);
    let primary_only = cfg.monitors.eq_ignore_ascii_case("primary");

    let vl = mons.iter().map(|m| m.bounds.left).min().unwrap_or(0);
    let vt = mons.iter().map(|m| m.bounds.top).min().unwrap_or(0);
    let vr = mons.iter().map(|m| m.bounds.right).max().unwrap_or(0);
    let vb = mons.iter().map(|m| m.bounds.bottom).max().unwrap_or(0);

    // 3. Render each monitor at its native resolution.
    let mode = cfg.background.mode.to_ascii_lowercase();
    let out_dir = opt.preview_dir.map(Path::to_path_buf).unwrap_or_else(Paths::rendered);
    let _ = std::fs::create_dir_all(&out_dir);
    let mut images: HashMap<String, Option<Image>> = HashMap::new();
    let mut results = Vec::new();
    let stamp = {
        let t = win::now_local();
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}{:03}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )
    };
    for m in &mons {
        let orig = state.for_monitor(&m.id);
        let (src, fit, color) = match mode.as_str() {
            "color" | "colour" => (None, Fit::Fill, config::parse_color(&cfg.background.color, (255, 31, 42, 68))),
            "image" => (
                Some(win::expand_env(&cfg.background.image)).filter(|p| Path::new(p).exists()),
                config::parse_fit(&cfg.background.image_position),
                config::parse_color(&cfg.background.color, (255, 31, 42, 68)),
            ),
            _ => match orig {
                Some(o) if o.solid_color => (None, Fit::Fill, colorref(o.background_color)),
                Some(o) => (o.render_path(), fit_from_pos(o.position), colorref(o.background_color)),
                None => (None, Fit::Fill, config::parse_color(&cfg.background.color, (255, 31, 42, 68))),
            },
        };
        let img = src.and_then(|p| {
            images
                .entry(p.clone())
                .or_insert_with(|| gfx.load_image(&p).map_err(|e| log(&format!("Cannot load {p}: {e}"))).ok())
                .as_ref()
        });
        let b = m.bounds;
        let (w, h) = ((b.right - b.left) as u32, (b.bottom - b.top) as u32);
        let t = Target {
            width: w,
            height: h,
            dpi: m.dpi,
            work: RectF::new(
                (m.work.left - b.left) as f32,
                (m.work.top - b.top) as f32,
                (m.work.right - m.work.left) as f32,
                (m.work.bottom - m.work.top) as f32,
            ),
            span: RectF::new((vl - b.left) as f32, (vt - b.top) as f32, (vr - vl) as f32, (vb - vt) as f32),
        };
        let show = !primary_only || m.primary;
        let bmp = gfx.render(cfg, show.then_some(&info), &t, &Backdrop { image: img, fit, color })?;
        // A unique name every time: Windows caches wallpapers by path and may ignore a re-set of the same name.
        let file = match opt.out_file {
            Some(f) => f.to_path_buf(),
            None => out_dir.join(format!("monitor{}_{}x{}_{}.png", m.index, w, h, stamp)),
        };
        gfx.save_png(&bmp, &file.to_string_lossy())?;
        results.push((m.clone(), file));
    }

    if preview {
        return Ok(Outcome {
            files: results.into_iter().map(|r| r.1).collect(),
            info,
        });
    }
    let dw = dw.unwrap();

    // 4. Apply. Fill + an exactly-sized image = pixel-perfect. Even if Windows re-applies the wallpaper
    //    before we re-render (right after docking), Fill degrades gracefully instead of tiling.
    unsafe {
        let _ = dw.SetPosition(DWPOS_FILL);
        for (m, f) in &results {
            if let Err(e) = dw.SetWallpaper(&win::to_hstring(&m.id), &win::to_hstring(&f.to_string_lossy())) {
                log(&format!("SetWallpaper failed for monitor {}: {e}", m.index));
            }
        }
    }

    // 5. Housekeeping.
    let keep: Vec<String> = results.iter().map(|r| r.1.to_string_lossy().to_lowercase()).collect();
    if let Ok(rd) = std::fs::read_dir(Paths::rendered()) {
        for e in rd.flatten() {
            if !keep.contains(&e.path().to_string_lossy().to_lowercase()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    state.rendered = results.iter().map(|r| r.1.to_string_lossy().into_owned()).collect();
    cleanup_copies(&state);
    state.save();
    log(&format!(
        "Rendered {} monitor(s): {}",
        results.len(),
        results
            .iter()
            .map(|(m, _)| format!(
                "#{} {}x{} @{}dpi",
                m.index,
                m.bounds.right - m.bounds.left,
                m.bounds.bottom - m.bounds.top,
                m.dpi
            ))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    Ok(Outcome {
        files: results.into_iter().map(|r| r.1).collect(),
        info,
    })
}

/// Put the user's original wallpaper(s) back.
pub fn restore() -> Result<()> {
    let state = State::load();
    let Some(first) = state.default.clone().or_else(|| state.monitors.first().cloned()) else {
        log("Nothing to restore.");
        return Ok(());
    };
    let dw = wallpaper_api()?;
    unsafe {
        dw.SetPosition(DESKTOP_WALLPAPER_POSITION(first.position))?;
        for m in monitors(&dw) {
            let Some(o) = state.for_monitor(&m.id) else {
                continue;
            };
            if o.solid_color {
                let _ = dw.SetBackgroundColor(COLORREF(o.background_color));
                let _ = dw.SetWallpaper(&win::to_hstring(&m.id), &win::to_hstring(""));
            } else if let Some(p) = o.restore_path() {
                let _ = dw.SetWallpaper(&win::to_hstring(&m.id), &win::to_hstring(&p));
            }
        }
    }
    log("Restored original wallpaper.");
    Ok(())
}

fn cleanup_copies(s: &State) {
    let used: Vec<String> = s
        .monitors
        .iter()
        .chain(s.default.iter())
        .filter_map(|o| o.copy.as_ref().map(|c| c.to_lowercase()))
        .collect();
    if let Ok(rd) = std::fs::read_dir(Paths::originals()) {
        for e in rd.flatten() {
            if !used.contains(&e.path().to_string_lossy().to_lowercase()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn colorref(c: u32) -> (u8, u8, u8, u8) {
    (255, (c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8)
}

fn fit_from_pos(p: i32) -> Fit {
    match p {
        0 => Fit::Center,
        1 => Fit::Tile,
        2 => Fit::Stretch,
        3 => Fit::Fit,
        5 => Fit::Span,
        _ => Fit::Fill,
    }
}
