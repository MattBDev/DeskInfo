//! # Pictures inside text
//!
//! A `{picture:...}` token can sit anywhere in a line, even between words, the way BgInfo's
//! inserted images do. DirectWrite supports this with **inline objects**: a placeholder
//! character in the text (U+FFFC, the "object replacement character") is given an object that
//! says how big it is and draws itself. DirectWrite then treats it like one wide character: it
//! sits on the text's baseline, makes the line taller if it needs to, and the text after it
//! moves along.
//!
//! The object is a COM object we write ourselves. In Java terms, `IDWriteInlineObject` is an
//! interface Windows defines, and `#[implement(...)]` lets a Rust struct implement it so
//! DirectWrite can call our `GetMetrics` and `Draw` methods. Chapter 4 of the guide explains
//! this ("The other direction: Windows calling our object"); chapter 5 shows where it fits in
//! a redraw.

use super::text::Span;
use super::{Gfx, Image};
use crate::template::{PictureRef, Segment, SpanStyle, segments};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, ID2D1Bitmap, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_BREAK_CONDITION, DWRITE_BREAK_CONDITION_NEUTRAL, DWRITE_INLINE_OBJECT_METRICS,
    DWRITE_OVERHANG_METRICS, IDWriteInlineObject, IDWriteInlineObject_Impl, IDWriteTextFormat,
    IDWriteTextRenderer,
};
use windows_core::{BOOL, IUnknown, Ref, Result, implement};

/// The character DirectWrite replaces with a picture.
const OBJECT_CHAR: char = '\u{FFFC}';

/// What putting pictures into text on one canvas needs.
pub(super) struct Pictures<'a> {
    pub canvas: &'a ID2D1RenderTarget,
    /// Where relative picture paths start from: the profile's folder.
    pub base_dir: Option<&'a Path>,
    /// 1.0 at 100 % scaling, 1.5 at 150 %...
    pub scale: f32,
    /// The widest a picture may be: the panel's width.
    pub max_width: f32,
    /// Font points to pixels on this monitor (`dpi / 72`), for `{style:size=...}`.
    pub points_to_pixels: f32,
    /// Set while the drop shadow is drawn, so pictures are drawn once, not shadowed.
    pub hidden: Rc<Cell<bool>>,
}

/// One picture placed in a piece of text.
#[implement(IDWriteInlineObject)]
struct PictureObject {
    canvas: ID2D1RenderTarget,
    bitmap: ID2D1Bitmap,
    width: f32,
    height: f32,
    hidden: Rc<Cell<bool>>,
}

// The methods DirectWrite calls. With windows-rs, the trait is implemented on the generated
// `PictureObject_Impl` type, which wraps our struct with the COM bookkeeping.
impl IDWriteInlineObject_Impl for PictureObject_Impl {
    /// Draws the picture with its top-left corner at (x, y).
    fn Draw(
        &self,
        _context: *const core::ffi::c_void,
        _renderer: Ref<IDWriteTextRenderer>,
        x: f32,
        y: f32,
        _sideways: BOOL,
        _right_to_left: BOOL,
        _effect: Ref<IUnknown>,
    ) -> Result<()> {
        if self.hidden.get() {
            return Ok(());
        }
        // Whole pixels keep the picture sharp: it was already shrunk to exactly this size.
        let (x, y) = (x.round(), y.round());
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + self.width,
            bottom: y + self.height,
        };
        // SAFETY: DirectWrite calls this while our canvas is drawing the text, between its
        // BeginDraw and EndDraw.
        unsafe {
            self.canvas.DrawBitmap(
                &self.bitmap,
                Some(&rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            )
        };
        Ok(())
    }

    /// The picture's size. Its bottom edge sits on the text's baseline, as in a word processor.
    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> {
        Ok(DWRITE_INLINE_OBJECT_METRICS {
            width: self.width,
            height: self.height,
            baseline: self.height,
            supportsSideways: false.into(),
        })
    }

    /// How far it draws outside its box: not at all.
    fn GetOverhangMetrics(&self) -> Result<DWRITE_OVERHANG_METRICS> {
        Ok(DWRITE_OVERHANG_METRICS::default())
    }

    /// Whether a line may break before or after it. Our text never wraps, so: no preference.
    fn GetBreakConditions(
        &self,
        before: *mut DWRITE_BREAK_CONDITION,
        after: *mut DWRITE_BREAK_CONDITION,
    ) -> Result<()> {
        // SAFETY: DirectWrite passes two valid places to write the answers.
        unsafe {
            *before = DWRITE_BREAK_CONDITION_NEUTRAL;
            *after = DWRITE_BREAK_CONDITION_NEUTRAL;
        }
        Ok(())
    }
}

/// Finds the file a `{picture:...}` names: `%VARIABLES%` filled in, and a relative path taken
/// from the profile's folder.
fn resolve(path: &str, base_dir: Option<&Path>) -> PathBuf {
    let path = PathBuf::from(crate::win::expand_env(path));
    match base_dir {
        Some(dir) if path.is_relative() => dir.join(path),
        _ => path,
    }
}

impl Gfx {
    /// A picture at the size it's drawn, loaded once per run and size and then shared by every
    /// monitor. A picture that can't be loaded is logged once and left out.
    fn picture(&self, picture: &PictureRef, pictures: &Pictures) -> Option<Image> {
        let path = resolve(&picture.path, pictures.base_dir);
        let path = path.to_string_lossy().to_string();
        // Own width × scaling, or the width asked for × scaling; never wider than the panel.
        let width = |own: u32| {
            let wanted = if picture.width > 0.0 {
                picture.width
            } else {
                own as f32
            };
            (wanted * pictures.scale)
                .min(pictures.max_width)
                .round()
                .max(1.0) as u32
        };
        let key = format!(
            "{path}|{}|{}|{}",
            picture.width, pictures.scale, picture.transparent
        );
        self.pictures
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                self.load_picture(&path, width, picture.transparent)
                    .map_err(|e| crate::win::log(&format!("Cannot load picture {path}: {e}")))
                    .ok()
            })
            .clone()
    }

    /// Lays out text that may hold pictures and `{style:...}` spans (see the module notes and
    /// `template.rs`). Text without either is laid out the usual way.
    pub(super) fn rich_text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
        underline: bool,
        pictures: &Pictures,
    ) -> Result<super::text::Text> {
        let mut plain = String::new();
        // (position in UTF-16 units, the picture), because DirectWrite counts in UTF-16.
        let mut objects: Vec<(u32, IDWriteInlineObject)> = Vec::new();
        // Spans in the order they open (outer before inner), and the ones still open.
        let mut spans: Vec<Span> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let utf16_len = |s: &str| s.encode_utf16().count() as u32;
        for segment in segments(text) {
            match segment {
                Segment::Text(t) => plain.push_str(t),
                Segment::StyleStart(style) => {
                    open.push(spans.len());
                    spans.push(span_for(
                        &style,
                        utf16_len(&plain),
                        pictures.points_to_pixels,
                    ));
                }
                Segment::StyleEnd => {
                    if let Some(i) = open.pop() {
                        spans[i].length = utf16_len(&plain) - spans[i].start;
                    }
                }
                Segment::Picture(picture) => {
                    let Some(image) = self.picture(&picture, pictures) else {
                        continue;
                    };
                    // SAFETY: the canvas is live: we're inside its drawing.
                    let bitmap = unsafe { self.d2d_bitmap(pictures.canvas, &image)? };
                    let object: IDWriteInlineObject = PictureObject {
                        canvas: pictures.canvas.clone(),
                        bitmap,
                        width: image.width as f32,
                        height: image.height as f32,
                        hidden: pictures.hidden.clone(),
                    }
                    .into();
                    objects.push((plain.encode_utf16().count() as u32, object));
                    plain.push(OBJECT_CHAR);
                }
            }
        }
        for i in open {
            spans[i].length = utf16_len(&plain) - spans[i].start;
        }
        self.text_with_objects(&plain, format, max_width, underline, &objects, &spans)
    }
}

/// A `{style:...}` span starting at `start`, with its size in pixels and its colour parsed.
fn span_for(style: &SpanStyle, start: u32, points_to_pixels: f32) -> Span {
    Span {
        start,
        length: 0,
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        font: style.font.clone(),
        pixels: style.size.map(|points| points * points_to_pixels),
        color: style
            .color
            .as_deref()
            .map(|c| crate::config::parse_color(c, (255, 255, 255, 255))),
    }
}
