//! # Drawing one wallpaper image
//!
//! [`Gfx::render`] makes the picture for one monitor:
//!
//! 1. Make an empty bitmap exactly the monitor's size.
//! 2. Fill it with the background colour.
//! 3. Draw the user's wallpaper on it ([`images`]).
//! 4. Draw the information panel on top ([`panel`]).
//!
//! It uses three Windows graphics libraries, each reached through a "factory" object that
//! creates everything else:
//! - **WIC** (Windows Imaging Component) reads and writes image files (JPEG, PNG, HEIC...).
//! - **Direct2D** draws shapes and bitmaps.
//! - **DirectWrite** lays out and draws text.
//!
//! Everything is drawn by the CPU into memory (no graphics card needed), so it also works over
//! Remote Desktop and in CI. The files in this folder:
//!
//! | File         | Does                                                       |
//! |--------------|------------------------------------------------------------|
//! | `mod.rs`     | the data types, [`build_info`], and the top-level `render` |
//! | `images.rs`  | load a picture, fit it on the screen, save a PNG           |
//! | `text.rs`    | fonts and single lines of text                             |
//! | `pictures.rs`| pictures inside lines of text (`{picture:...}`)            |
//! | `panel.rs`   | arrange the rows into a panel and draw it                  |

mod images;
mod panel;
mod pictures;
mod text;

pub use images::Image;

use crate::config::{self, Config, Fit};
use crate::layout::RectF;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1CreateFactory,
    ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::Result;

/// A colour as (alpha, red, green, blue), each 0-255. Alpha 255 is solid, 0 is invisible.
pub type Rgba = (u8, u8, u8, u8);

/// The three graphics "factories". Make one `Gfx` and use it for every monitor.
pub struct Gfx {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    /// Panel pictures already loaded and sized, so each is read once per run, not once per
    /// monitor (see `pictures.rs`). `RefCell` allows changing it through `&self`; the
    /// "already borrowed?" check happens while the program runs instead of at compile time.
    pictures: std::cell::RefCell<std::collections::HashMap<String, Option<Image>>>,
}

/// The monitor being drawn, in its own pixels: (0, 0) is its top-left corner.
pub struct Target {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    /// The work area (screen minus taskbar), where the panel may go.
    pub work: RectF,
    /// The whole desktop across all monitors, for the "Span" fit (one picture over all screens).
    pub span: RectF,
}

/// What goes behind the text.
pub struct Backdrop<'a> {
    pub image: Option<&'a Image>,
    pub fit: Fit,
    /// Shown wherever the picture doesn't cover the screen.
    pub color: Rgba,
}

/// One row of the panel, with its tokens already filled in.
#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    /// The value text. It may have several lines (one per IP address, say), split by `\n`.
    pub value: String,
    pub kind: RowKind,
    pub style: config::LineStyle,
}

/// What kind of row it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowKind {
    /// A label and a value.
    Line,
    /// A horizontal line.
    Separator,
    /// An empty gap.
    Spacer,
}

/// Everything the panel shows: a title and rows.
#[derive(Clone, Debug, Default)]
pub struct InfoBlock {
    pub title: String,
    pub rows: Vec<Row>,
}

impl InfoBlock {
    /// The same information with the pictures taken out, for outputs that are only text (the
    /// inventory file and the info window). Lines that held only pictures are dropped.
    pub fn without_pictures(mut self) -> InfoBlock {
        use crate::template::strip_pictures;
        self.title = strip_pictures(&self.title);
        for row in &mut self.rows {
            row.label = strip_pictures(&row.label);
            row.value = strip_pictures(&row.value);
        }
        self.rows
            .retain(|r| r.kind != RowKind::Line || !r.label.is_empty() || !r.value.is_empty());
        self
    }
}

/// Turns the config's lines into rows: fills in the `{Tokens}`, drops empty lines if asked, and
/// limits how many values a line shows.
///
/// `&mut dyn Source` means "any type that implements the `Source` trait". Here that's the real
/// `SysInfo`; in tests it's a small fake. (In Java: a parameter whose type is an interface.)
pub fn build_info(cfg: &Config, source: &mut dyn crate::template::Source) -> InfoBlock {
    use crate::template::{expand, limit_values};
    let mut rows = Vec::new();
    for line in &cfg.lines {
        // A label can hold pictures and styles too: `expand` turns their tokens into marks.
        // Other text in a label stays as typed (a label isn't a template).
        let label = if line.label.contains("{picture:") || line.label.contains("{style:") {
            expand(&line.label, source)
        } else {
            line.label.clone()
        };
        let kind = match line.kind.to_ascii_lowercase().as_str() {
            "separator" => RowKind::Separator,
            "spacer" => RowKind::Spacer,
            _ => RowKind::Line,
        };
        let value = if kind == RowKind::Line {
            limit_values(&expand(&line.value, source), line.max_values)
        } else {
            String::new()
        };
        if kind == RowKind::Line && cfg.hide_empty_lines && value.trim().is_empty() {
            continue;
        }
        rows.push(Row {
            label,
            value,
            kind,
            style: line.style.clone().unwrap_or_default(),
        });
    }
    // Don't leave a separator or spacer dangling at the start or end.
    while rows.first().is_some_and(|r| r.kind != RowKind::Line) {
        rows.remove(0);
    }
    while rows.last().is_some_and(|r| r.kind != RowKind::Line) {
        rows.pop();
    }
    InfoBlock {
        title: expand(&cfg.title, source),
        rows,
    }
}

impl Gfx {
    /// Creates the three factories. COM must already be started on this thread (see `main`).
    pub fn new() -> Result<Self> {
        // SAFETY: each call creates a new object or returns an error.
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                pictures: Default::default(),
            })
        }
    }

    /// Draws one monitor's wallpaper: background colour, picture, then the panel (if `info` is
    /// `Some`; monitors that only get the picture pass `None`).
    pub fn render(
        &self,
        cfg: &Config,
        info: Option<&InfoBlock>,
        target: &Target,
        backdrop: &Backdrop,
    ) -> Result<IWICBitmap> {
        // SAFETY: COM calls on objects we created; the bitmap and drawing target live until the
        // end of this function, and drawing happens between BeginDraw and EndDraw.
        unsafe {
            // 32-bit pixels: blue, green, red, alpha ("premultiplied": colours already multiplied
            // by alpha, which is what Direct2D wants).
            let bitmap = self.wic.CreateBitmap(
                target.width,
                target.height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            // A Direct2D "render target" is the canvas we draw on; this one draws into `bitmap`.
            // 96 DPI here means "1 unit = 1 pixel"; we do our own DPI scaling.
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let canvas = self.d2d.CreateWicBitmapRenderTarget(&bitmap, &properties)?;
            canvas.BeginDraw();

            let (_, r, g, b) = backdrop.color;
            canvas.Clear(Some(&to_d2d_color((255, r, g, b)))); // the background is always solid
            if let Some(image) = backdrop.image
                && let Err(e) = self.draw_image(&canvas, image, backdrop.fit, target)
            {
                crate::win::log(&format!("Drawing wallpaper failed: {e}"));
            }
            if let Some(info) = info {
                self.draw_panel(&canvas, cfg, info, target)?;
            }

            canvas.EndDraw(None, None)?;
            Ok(bitmap)
        }
    }
}

/// Our 0-255 colour as Direct2D's 0.0-1.0 colour.
fn to_d2d_color((a, r, g, b): Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

/// Our (x, y, width, height) rectangle as Direct2D's (left, top, right, bottom).
fn to_d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}
