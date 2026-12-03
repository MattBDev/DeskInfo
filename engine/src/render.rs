//! Renders one monitor's wallpaper with Direct2D + DirectWrite into a WIC bitmap, and saves it as PNG.
//! Everything is CPU-side (WIC render target), so it works without a GPU and in remote sessions.

use crate::config::{self, Config, Fit, HAlign};
use crate::layout::{self, RectF};
use crate::win::to_hstring;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VT_UI2;
use windows_core::{Interface, Result};
use windows_numerics::Vector2;

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    pub wic: IWICImagingFactory,
}

/// A decoded image, already rotated per EXIF and converted to premultiplied BGRA.
pub struct Image {
    src: IWICBitmapSource,
    pub w: u32,
    pub h: u32,
}

pub struct Target {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    /// Work area (monitor minus taskbar) in this monitor's pixel coordinates.
    pub work: RectF,
    /// The whole virtual desktop in this monitor's pixel coordinates (for Span).
    pub span: RectF,
}

pub struct Backdrop<'a> {
    pub image: Option<&'a Image>,
    pub fit: Fit,
    pub color: (u8, u8, u8, u8),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub kind: RowKind,
    pub style: config::LineStyle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowKind {
    Line,
    Separator,
    Spacer,
}

#[derive(Clone, Debug, Default)]
pub struct InfoBlock {
    pub title: String,
    pub rows: Vec<Row>,
}

fn color((a, r, g, b): (u8, u8, u8, u8)) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

fn rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Gfx {
    /// COM must already be initialised on this thread.
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    // ------------------------------------------------------------------ images

    /// Decodes any format Windows has a codec for (JPEG, PNG, BMP, GIF, TIFF, HEIC/WebP/JXR with codecs).
    pub fn load_image(&self, path: &str) -> Result<Image> {
        unsafe {
            let dec = self.wic.CreateDecoderFromFilename(
                &to_hstring(path),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = dec.GetFrame(0)?;
            let mut src: IWICBitmapSource = frame.cast()?;

            // EXIF orientation (photos from phones are often stored sideways).
            let orient = frame.GetMetadataQueryReader().ok().and_then(|q| {
                let mut pv = PROPVARIANT::default();
                let r = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"]
                    .iter()
                    .find_map(|name| {
                        if q.GetMetadataByName(&to_hstring(name), &mut pv).is_ok()
                            && pv.Anonymous.Anonymous.vt == VT_UI2
                        {
                            Some(pv.Anonymous.Anonymous.Anonymous.uiVal)
                        } else {
                            None
                        }
                    });
                let _ = PropVariantClear(&mut pv);
                r
            });
            let xf = match orient {
                Some(3) => Some(WICBitmapTransformRotate180),
                Some(6) => Some(WICBitmapTransformRotate90),
                Some(8) => Some(WICBitmapTransformRotate270),
                _ => None,
            };
            if let Some(xf) = xf {
                let rot = self.wic.CreateBitmapFlipRotator()?;
                rot.Initialize(&src, xf)?;
                src = rot.cast()?;
            }

            let conv = self.wic.CreateFormatConverter()?;
            conv.Initialize(
                &src,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
            // Decode once into memory so the file is released and repeated draws are cheap.
            let bmp = self
                .wic
                .CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad)?;
            let (mut w, mut hh) = (0, 0);
            bmp.GetSize(&mut w, &mut hh)?;
            Ok(Image {
                src: bmp.cast()?,
                w,
                h: hh,
            })
        }
    }

    /// Installed font family names (for the settings app's font picker), sorted.
    pub fn font_families(&self) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let mut coll = None;
            if self.dw.GetSystemFontCollection(&mut coll, false).is_err() {
                return out;
            }
            let Some(coll) = coll else { return out };
            for i in 0..coll.GetFontFamilyCount() {
                let Ok(fam) = coll.GetFontFamily(i) else {
                    continue;
                };
                let Ok(names) = fam.GetFamilyNames() else {
                    continue;
                };
                let (mut idx, mut exists) = (0u32, windows_core::BOOL(0));
                let _ = names.FindLocaleName(&to_hstring("en-us"), &mut idx, &mut exists);
                if !exists.as_bool() {
                    idx = 0;
                }
                let len = names.GetStringLength(idx).unwrap_or(0);
                let mut buf = vec![0u16; len as usize + 1];
                if names.GetString(idx, &mut buf).is_ok() {
                    out.push(crate::win::string_from_utf16(&buf));
                }
            }
        }
        out.sort_by_key(|s| s.to_lowercase());
        out.dedup();
        out
    }

    pub fn can_decode(&self, path: &str) -> bool {
        self.load_image(path).is_ok()
    }

    pub fn save_png(&self, bmp: &IWICBitmap, path: &str) -> Result<()> {
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream
                .InitializeFromFilename(&to_hstring(path), 0x4000_0000 /* GENERIC_WRITE */)?;
            let enc = self
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            let (mut w, mut hh) = (0, 0);
            bmp.GetSize(&mut w, &mut hh)?;
            frame.SetSize(w, hh)?;
            // Wallpapers are opaque: 24-bit keeps the PNG smaller. WIC converts if it insists on another format.
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut fmt)?;
            if fmt == GUID_WICPixelFormat24bppBGR {
                let conv = self.wic.CreateFormatConverter()?;
                conv.Initialize(
                    bmp,
                    &fmt,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeMedianCut,
                )?;
                frame.WriteSource(&conv, std::ptr::null())?;
            } else {
                frame.WriteSource(bmp, std::ptr::null())?;
            }
            frame.Commit()?;
            enc.Commit()?;
            Ok(())
        }
    }

    // ------------------------------------------------------------------ render

    pub fn render(
        &self,
        cfg: &Config,
        info: Option<&InfoBlock>,
        t: &Target,
        bg: &Backdrop,
    ) -> Result<IWICBitmap> {
        unsafe {
            let bmp = self.wic.CreateBitmap(
                t.width,
                t.height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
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
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
            rt.BeginDraw();
            let c = bg.color;
            rt.Clear(Some(&color((255, c.1, c.2, c.3))));
            if let Some(img) = bg.image {
                if let Err(e) = self.draw_image(&rt, img, bg.fit, t) {
                    crate::win::log(&format!("Drawing wallpaper failed: {e}"));
                }
            }
            if let Some(info) = info {
                self.draw_info(&rt, cfg, info, t)?;
            }
            rt.EndDraw(None, None)?;
            Ok(bmp)
        }
    }

    unsafe fn draw_image(
        &self,
        rt: &ID2D1RenderTarget,
        img: &Image,
        fit: Fit,
        t: &Target,
    ) -> Result<()> {
        unsafe {
            let screen = RectF::new(0.0, 0.0, t.width as f32, t.height as f32);
            if fit == Fit::Tile {
                let b = rt.CreateBitmapFromWicBitmap(&img.src, None)?;
                let bp = D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_WRAP,
                    extendModeY: D2D1_EXTEND_MODE_WRAP,
                    interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                };
                let brush = rt.CreateBitmapBrush(&b, Some(&bp), None)?;
                rt.FillRectangle(&rect(screen), &brush);
                return Ok(());
            }
            let area = if fit == Fit::Span { t.span } else { screen };
            let dest = layout::fit_image(img.w as f32, img.h as f32, area, fit);

            // Only scale the part that's actually visible: cheaper, and safe for extreme aspect ratios.
            let vx0 = dest.x.max(0.0);
            let vy0 = dest.y.max(0.0);
            let vx1 = dest.right().min(screen.w);
            let vy1 = dest.bottom().min(screen.h);
            if vx1 <= vx0 || vy1 <= vy0 {
                return Ok(());
            }
            let sx = img.w as f32 / dest.w;
            let sy = img.h as f32 / dest.h;
            let src_rect = WICRect {
                X: (((vx0 - dest.x) * sx).floor() as i32).clamp(0, img.w as i32 - 1),
                Y: (((vy0 - dest.y) * sy).floor() as i32).clamp(0, img.h as i32 - 1),
                Width: 0,
                Height: 0,
            };
            let src_rect = WICRect {
                Width: (((vx1 - dest.x) * sx).ceil() as i32).min(img.w as i32) - src_rect.X,
                Height: (((vy1 - dest.y) * sy).ceil() as i32).min(img.h as i32) - src_rect.Y,
                ..src_rect
            };
            if src_rect.Width <= 0 || src_rect.Height <= 0 {
                return Ok(());
            }
            let clip = self.wic.CreateBitmapClipper()?;
            clip.Initialize(&img.src, &src_rect)?;
            let out_w = (vx1 - vx0).round().max(1.0) as u32;
            let out_h = (vy1 - vy0).round().max(1.0) as u32;
            let source: IWICBitmapSource =
                if out_w as i32 == src_rect.Width && out_h as i32 == src_rect.Height {
                    clip.cast()?
                } else {
                    let sc = self.wic.CreateBitmapScaler()?;
                    sc.Initialize(
                        &clip,
                        out_w,
                        out_h,
                        WICBitmapInterpolationModeHighQualityCubic,
                    )?;
                    sc.cast()?
                };
            let b = rt.CreateBitmapFromWicBitmap(&source, None)?;
            let d = RectF::new(vx0.round(), vy0.round(), out_w as f32, out_h as f32);
            rt.DrawBitmap(
                &b,
                Some(&rect(d)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            Ok(())
        }
    }

    // ------------------------------------------------------------------ text

    fn format(&self, family: &str, px: f32, bold: bool, italic: bool) -> Result<IDWriteTextFormat> {
        unsafe {
            let weight = if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            };
            let style = if italic {
                DWRITE_FONT_STYLE_ITALIC
            } else {
                DWRITE_FONT_STYLE_NORMAL
            };
            let f = self
                .dw
                .CreateTextFormat(
                    &to_hstring(family),
                    None,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px.max(1.0),
                    &to_hstring(""),
                )
                .or_else(|_| {
                    self.dw.CreateTextFormat(
                        &to_hstring("Segoe UI"),
                        None,
                        weight,
                        style,
                        DWRITE_FONT_STRETCH_NORMAL,
                        px.max(1.0),
                        &to_hstring(""),
                    )
                })?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        }
    }

    /// A single-line layout trimmed with "…" at `max_w`; returns it with its measured size.
    fn text(
        &self,
        s: &str,
        f: &IDWriteTextFormat,
        max_w: f32,
        underline: bool,
    ) -> Result<(IDWriteTextLayout, f32, f32)> {
        unsafe {
            let w = wide(s);
            let lay = self.dw.CreateTextLayout(&w, f, max_w.max(1.0), 10_000.0)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let sign = self.dw.CreateEllipsisTrimmingSign(f)?;
            lay.SetTrimming(&trim, &sign)?;
            if underline {
                lay.SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: w.len() as u32,
                    },
                )?;
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            lay.GetMetrics(&mut m)?;
            Ok((lay, m.width.min(max_w), m.height))
        }
    }

    unsafe fn draw_info(
        &self,
        rt: &ID2D1RenderTarget,
        cfg: &Config,
        info: &InfoBlock,
        t: &Target,
    ) -> Result<()> {
        unsafe {
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let scale = t.dpi as f32 / 96.0;
            let px = |pt: f32| pt * t.dpi as f32 / 72.0;
            let pad = cfg.panel_padding * scale;
            let margin = cfg.margin * scale;
            let gap = 18.0 * scale;
            let line_gap = 2.0 * scale;

            // Widest the content may get: work area minus margins/padding, and the user's limit.
            let mut max_w = (t.work.w - 2.0 * margin - 2.0 * pad).max(50.0);
            if cfg.text_width_limit > 0.0 {
                max_w = max_w.min(cfg.text_width_limit * scale);
            }

            let white = (255, 255, 255, 255);
            let title_color = config::parse_color(&cfg.title_color, white);
            let label_default = config::parse_color(&cfg.label_color, (180, 255, 255, 255));
            let value_default = config::parse_color(&cfg.value_color, white);

            // ---- build layouts
            struct Item {
                lay: IDWriteTextLayout,
                w: f32,
                color: (u8, u8, u8, u8),
            }
            enum Block {
                Title(Item),
                Cols {
                    label: Option<Item>,
                    values: Vec<Item>,
                    h: f32,
                },
                Aligned {
                    lines: Vec<(Option<Item>, Item)>,
                    align: HAlign,
                    h: f32,
                },
                Separator {
                    h: f32,
                    color: (u8, u8, u8, u8),
                },
                Spacer {
                    h: f32,
                },
            }
            let mut blocks = Vec::new();
            let base_fmt = self.format(&cfg.font, px(cfg.font_size), false, false)?;
            let (_, _, base_h) = self.text("Ag", &base_fmt, 1000.0, false)?;

            if !info.title.trim().is_empty() {
                let f = self.format(&cfg.font, px(cfg.title_font_size), true, false)?;
                let (lay, w, _) = self.text(&info.title, &f, max_w, false)?;
                blocks.push(Block::Title(Item {
                    lay,
                    w,
                    color: title_color,
                }));
            }

            // Label column width across all left-aligned rows.
            let mut label_col: f32 = 0.0;
            struct Prepared {
                label_fmt: IDWriteTextFormat,
                value_fmt: IDWriteTextFormat,
                underline: bool,
                label_color: (u8, u8, u8, u8),
                value_color: (u8, u8, u8, u8),
                align: HAlign,
            }
            let mut prepared = Vec::new();
            for r in &info.rows {
                let s = &r.style;
                let family = s.font.clone().unwrap_or_else(|| cfg.font.clone());
                let size = px(s.font_size.unwrap_or(cfg.font_size));
                let italic = s.italic.unwrap_or(false);
                let p = Prepared {
                    label_fmt: self.format(&family, size, false, italic)?,
                    value_fmt: self.format(
                        &family,
                        size,
                        s.bold.unwrap_or(cfg.value_bold),
                        italic,
                    )?,
                    underline: s.underline.unwrap_or(false),
                    label_color: s
                        .label_color
                        .as_deref()
                        .map(|c| config::parse_color(c, label_default))
                        .unwrap_or(label_default),
                    value_color: s
                        .color
                        .as_deref()
                        .map(|c| config::parse_color(c, value_default))
                        .unwrap_or(value_default),
                    align: s
                        .align
                        .as_deref()
                        .map(config::parse_align)
                        .unwrap_or(HAlign::Left),
                };
                if r.kind == RowKind::Line && p.align == HAlign::Left && !r.label.is_empty() {
                    let (_, w, _) = self.text(&r.label, &p.label_fmt, max_w, false)?;
                    label_col = label_col.max(w);
                }
                prepared.push(p);
            }
            label_col = label_col.min(max_w * 0.5);
            let value_max = if label_col > 0.0 {
                (max_w - label_col - gap).max(20.0)
            } else {
                max_w
            };

            for (r, p) in info.rows.iter().zip(&prepared) {
                match r.kind {
                    RowKind::Separator => blocks.push(Block::Separator {
                        h: base_h * 0.6,
                        color: p.label_color,
                    }),
                    RowKind::Spacer => blocks.push(Block::Spacer { h: base_h * 0.6 }),
                    RowKind::Line if p.align == HAlign::Left => {
                        let label = if r.label.is_empty() {
                            None
                        } else {
                            let (lay, w, _) =
                                self.text(&r.label, &p.label_fmt, label_col.max(1.0), false)?;
                            Some(Item {
                                lay,
                                w,
                                color: p.label_color,
                            })
                        };
                        let mut values = Vec::new();
                        let mut hsum = 0.0;
                        for v in r.value.split('\n') {
                            let (lay, w, hh) =
                                self.text(v, &p.value_fmt, value_max, p.underline)?;
                            hsum += hh + line_gap;
                            values.push(Item {
                                lay,
                                w,
                                color: p.value_color,
                            });
                        }
                        blocks.push(Block::Cols {
                            label,
                            values,
                            h: hsum,
                        });
                    }
                    RowKind::Line => {
                        let mut lines = Vec::new();
                        let mut hsum = 0.0;
                        for (i, v) in r.value.split('\n').enumerate() {
                            let label = if i == 0 && !r.label.is_empty() {
                                let (lay, w, _) =
                                    self.text(&r.label, &p.label_fmt, max_w * 0.5, false)?;
                                Some(Item {
                                    lay,
                                    w,
                                    color: p.label_color,
                                })
                            } else {
                                None
                            };
                            let lw = label.as_ref().map(|l| l.w + gap * 0.5).unwrap_or(0.0);
                            let (lay, w, hh) =
                                self.text(v, &p.value_fmt, (max_w - lw).max(20.0), p.underline)?;
                            hsum += hh + line_gap;
                            lines.push((
                                label,
                                Item {
                                    lay,
                                    w,
                                    color: p.value_color,
                                },
                            ));
                        }
                        blocks.push(Block::Aligned {
                            lines,
                            align: p.align,
                            h: hsum,
                        });
                    }
                }
            }

            // ---- measure
            let title_h = |it: &Item| -> f32 {
                let mut m = DWRITE_TEXT_METRICS::default();
                let _ = it.lay.GetMetrics(&mut m);
                m.height + 6.0 * scale
            };
            let mut content_w: f32 = 0.0;
            let mut content_h: f32 = 0.0;
            for b in &blocks {
                match b {
                    Block::Title(it) => {
                        content_w = content_w.max(it.w);
                        content_h += title_h(it);
                    }
                    Block::Cols { label, values, h } => {
                        let vw = values.iter().map(|v| v.w).fold(0.0, f32::max);
                        let lw = if label.is_some() || label_col > 0.0 {
                            label_col + gap
                        } else {
                            0.0
                        };
                        content_w = content_w.max(lw + vw);
                        content_h += h;
                    }
                    Block::Aligned { lines, h, .. } => {
                        for (l, v) in lines {
                            content_w = content_w
                                .max(l.as_ref().map(|l| l.w + gap * 0.5).unwrap_or(0.0) + v.w);
                        }
                        content_h += h;
                    }
                    Block::Separator { h, .. } | Block::Spacer { h } => content_h += h,
                }
            }
            if blocks.is_empty() {
                return Ok(());
            }
            content_w = content_w.min(max_w);

            let (ha, va) = config::parse_position(&cfg.position);
            let panel = layout::place_panel(
                t.work,
                margin,
                content_w + 2.0 * pad,
                content_h + 2.0 * pad,
                ha,
                va,
            );

            // ---- draw
            let panel_color = config::parse_color(&cfg.panel_color, (0, 0, 0, 0));
            if panel_color.0 > 0 {
                let brush = rt.CreateSolidColorBrush(&color(panel_color), None)?;
                let r = cfg.panel_corner_radius * scale;
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(panel),
                        radiusX: r,
                        radiusY: r,
                    },
                    &brush,
                );
            }
            rt.PushAxisAlignedClip(&rect(panel), D2D1_ANTIALIAS_MODE_ALIASED);
            let shadow = rt.CreateSolidColorBrush(&color((150, 0, 0, 0)), None)?;
            let off = scale.max(1.0);
            let draw = |it: &Item, x: f32, y: f32| -> Result<()> {
                if cfg.text_shadow {
                    rt.DrawTextLayout(
                        Vector2 {
                            X: x + off,
                            Y: y + off,
                        },
                        &it.lay,
                        &shadow,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                }
                let b = rt.CreateSolidColorBrush(&color(it.color), None)?;
                rt.DrawTextLayout(
                    Vector2 { X: x, Y: y },
                    &it.lay,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
                Ok(())
            };
            let cx = panel.x + pad;
            let cw = panel.w - 2.0 * pad;
            let mut y = panel.y + pad;
            let title_align = config::parse_align(&cfg.title_align);
            for b in &blocks {
                match b {
                    Block::Title(it) => {
                        draw(it, layout::align_x(cx, cw, it.w, title_align), y)?;
                        y += title_h(it);
                    }
                    Block::Cols { label, values, h } => {
                        if let Some(l) = label {
                            draw(l, cx, y)?;
                        }
                        let vx = if label_col > 0.0 {
                            cx + label_col + gap
                        } else {
                            cx
                        };
                        let mut yy = y;
                        for v in values {
                            draw(v, vx, yy)?;
                            let mut m = DWRITE_TEXT_METRICS::default();
                            v.lay.GetMetrics(&mut m)?;
                            yy += m.height + line_gap;
                        }
                        y += h;
                    }
                    Block::Aligned { lines, align, h } => {
                        let mut yy = y;
                        for (l, v) in lines {
                            let lw = l.as_ref().map(|l| l.w + gap * 0.5).unwrap_or(0.0);
                            let x = layout::align_x(cx, cw, lw + v.w, *align);
                            if let Some(l) = l {
                                draw(l, x, yy)?;
                            }
                            draw(v, x + lw, yy)?;
                            let mut m = DWRITE_TEXT_METRICS::default();
                            v.lay.GetMetrics(&mut m)?;
                            yy += m.height + line_gap;
                        }
                        y += h;
                    }
                    Block::Separator { h, color: c } => {
                        let brush = rt.CreateSolidColorBrush(&color(*c), None)?;
                        let my = (y + h / 2.0).round() + 0.5;
                        rt.DrawLine(
                            Vector2 { X: cx, Y: my },
                            Vector2 { X: cx + cw, Y: my },
                            &brush,
                            scale.max(1.0),
                            None,
                        );
                        y += h;
                    }
                    Block::Spacer { h } => y += h,
                }
            }
            rt.PopAxisAlignedClip();
            Ok(())
        }
    }
}

/// Turns config lines into display rows (expanding tokens, hiding empty lines, limiting values).
pub fn build_info(cfg: &Config, src: &mut dyn crate::template::Source) -> InfoBlock {
    use crate::template::{expand, limit_values};
    let mut rows = Vec::new();
    for l in &cfg.lines {
        let kind = match l.kind.to_ascii_lowercase().as_str() {
            "separator" => RowKind::Separator,
            "spacer" => RowKind::Spacer,
            _ => RowKind::Line,
        };
        let value = if kind == RowKind::Line {
            limit_values(&expand(&l.value, src), l.max_values)
        } else {
            String::new()
        };
        if kind == RowKind::Line && cfg.hide_empty_lines && value.trim().is_empty() {
            continue;
        }
        rows.push(Row {
            label: l.label.clone(),
            value,
            kind,
            style: l.style.clone().unwrap_or_default(),
        });
    }
    // Don't leave a separator/spacer dangling at the start or end.
    while rows.first().is_some_and(|r| r.kind != RowKind::Line) {
        rows.remove(0);
    }
    while rows.last().is_some_and(|r| r.kind != RowKind::Line) {
        rows.pop();
    }
    InfoBlock {
        title: expand(&cfg.title, src),
        rows,
    }
}
