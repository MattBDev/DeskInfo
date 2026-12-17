//! # Fonts and lines of text
//!
//! DirectWrite works in two steps:
//! - A **text format** is a font choice: family, size, bold, italic. Like a Java `Font`.
//! - A **text layout** is one piece of text in a format, measured and ready to draw.

use super::{Gfx, Rgba};
use crate::win::{string_from_utf16, to_hstring};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_LINE_METRICS,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};
use windows_core::Result;

/// Used when the chosen font isn't installed.
const FALLBACK_FONT: &str = "Segoe UI";

/// A line of text laid out and measured.
pub(super) struct Text {
    pub layout: IDWriteTextLayout,
    pub width: f32,
    pub height: f32,
    /// From the top to the baseline (the line letters sit on). A picture in the text can push
    /// it down; the panel uses it to line labels up with their values.
    pub baseline: f32,
    /// Parts drawn in their own colour (`{style:color=...}`), as (start, length, colour) in
    /// UTF-16 units. The rest uses the piece's colour. The panel turns these into brushes when it
    /// draws, because a brush belongs to one canvas.
    pub colors: Vec<(u32, u32, Rgba)>,
}

/// Formatting for part of a piece of text, from a `{style:...}` span, ready for DirectWrite:
/// the range is in UTF-16 units and the size in pixels. `None` keeps the piece's own setting.
#[derive(Clone, Debug, Default)]
pub(super) struct Span {
    pub start: u32,
    pub length: u32,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub font: Option<String>,
    pub pixels: Option<f32>,
    pub color: Option<Rgba>,
}

impl Gfx {
    /// The names of all installed font families, sorted (for `--fonts` and the settings window).
    pub fn font_families(&self) -> Vec<String> {
        let mut names_found = Vec::new();
        // SAFETY: COM calls; each family name is copied out of a buffer sized from
        // `GetStringLength` plus one for the terminating zero.
        unsafe {
            let mut collection = None;
            if self
                .dwrite
                .GetSystemFontCollection(&mut collection, false)
                .is_err()
            {
                return names_found;
            }
            let Some(collection) = collection else {
                return names_found;
            };
            for i in 0..collection.GetFontFamilyCount() {
                let Ok(family) = collection.GetFontFamily(i) else {
                    continue;
                };
                let Ok(names) = family.GetFamilyNames() else {
                    continue;
                };
                // A family has a name per language; prefer English, else take the first.
                let (mut index, mut exists) = (0u32, windows_core::BOOL(0));
                let _ = names.FindLocaleName(&to_hstring("en-us"), &mut index, &mut exists);
                if !exists.as_bool() {
                    index = 0;
                }
                let length = names.GetStringLength(index).unwrap_or(0);
                let mut buffer = vec![0u16; length as usize + 1];
                if names.GetString(index, &mut buffer).is_ok() {
                    names_found.push(string_from_utf16(&buffer));
                }
            }
        }
        names_found.sort_by_key(|s| s.to_lowercase());
        names_found.dedup();
        names_found
    }

    /// A font choice. `pixels` is the size in pixels (not points). Falls back to Segoe UI if
    /// `family` isn't installed. Text never wraps onto a second line.
    pub(super) fn text_format(
        &self,
        family: &str,
        pixels: f32,
        bold: bool,
        italic: bool,
    ) -> Result<IDWriteTextFormat> {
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
        let create = |name: &str| {
            // SAFETY: a COM call with strings that live until it returns.
            unsafe {
                self.dwrite.CreateTextFormat(
                    &to_hstring(name),
                    None,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    pixels.max(1.0),
                    &to_hstring(""),
                )
            }
        };
        let format = create(family).or_else(|_| create(FALLBACK_FONT))?;
        // SAFETY: a COM call on the object we just made.
        unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)? };
        Ok(format)
    }

    /// Lays out one line of text. If it's wider than `max_width`, the end is cut off with "…".
    pub(super) fn text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
        underline: bool,
    ) -> Result<Text> {
        self.text_with_objects(text, format, max_width, underline, &[], &[])
    }

    /// [`Gfx::text`], with pictures put in at the given positions (see `pictures.rs`) and
    /// styled spans applied. Spans are applied in order, so an inner (later) span wins.
    pub(super) fn text_with_objects(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
        underline: bool,
        objects: &[(u32, IDWriteInlineObject)],
        spans: &[Span],
    ) -> Result<Text> {
        // DirectWrite wants UTF-16 (see `docs/guide/03-pointers-strings-structs.md`). No
        // terminating zero here: we pass the length along with the characters.
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: COM calls; `utf16` lives until the layout has copied it. `GetMetrics` fills in
        // the `metrics` struct (an out parameter).
        unsafe {
            let layout =
                self.dwrite
                    .CreateTextLayout(&utf16, format, max_width.max(1.0), 10_000.0)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(format)?;
            layout.SetTrimming(&trimming, &ellipsis)?;
            if underline {
                let everything = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: utf16.len() as u32,
                };
                layout.SetUnderline(true, everything)?;
            }
            let mut colors = Vec::new();
            for span in spans.iter().filter(|s| s.length > 0) {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: span.start,
                    length: span.length,
                };
                if let Some(bold) = span.bold {
                    let weight = if bold {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    };
                    layout.SetFontWeight(weight, range)?;
                }
                if let Some(italic) = span.italic {
                    let style = if italic {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    };
                    layout.SetFontStyle(style, range)?;
                }
                if let Some(on) = span.underline {
                    layout.SetUnderline(on, range)?;
                }
                if let Some(font) = &span.font {
                    // An uninstalled font falls back by itself: DirectWrite substitutes one.
                    layout.SetFontFamilyName(&to_hstring(font), range)?;
                }
                if let Some(pixels) = span.pixels {
                    layout.SetFontSize(pixels.max(1.0), range)?;
                }
                if let Some(color) = span.color {
                    colors.push((span.start, span.length, color));
                }
            }
            for (position, object) in objects {
                let one_character = DWRITE_TEXT_RANGE {
                    startPosition: *position,
                    length: 1,
                };
                layout.SetInlineObject(object, one_character)?;
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            // Our text is always one line, so the first line's baseline is the one.
            let mut lines = [DWRITE_LINE_METRICS::default()];
            let mut count = 0;
            let baseline = match layout.GetLineMetrics(Some(&mut lines), &mut count) {
                Ok(()) => lines[0].baseline,
                Err(_) => metrics.height * 0.8, // more than one line: a rough guess is fine
            };
            Ok(Text {
                layout,
                width: metrics.width.min(max_width),
                height: metrics.height,
                baseline,
                colors,
            })
        }
    }
}
