//! # The information panel
//!
//! Drawing the panel takes three passes, because we can't know where to put it until we know how
//! big it is:
//!
//! 1. **Lay out** ([`Gfx::lay_out_blocks`]): turn the title and every row into measured pieces
//!    of text, grouped into [`Block`]s.
//! 2. **Measure** ([`measure`]): add up the blocks to get the panel's width and height, then
//!    place it in the corner the user chose (`layout::place_panel`).
//! 3. **Draw** ([`draw_blocks`]): the panel background, then each block from top to bottom.
//!
//! Sizes in the config are in "points" (1/72 inch) for fonts and in "pixels at 100 % scaling"
//! for gaps. Both are converted to real pixels using the monitor's DPI, so the panel looks the
//! same size on a 4K laptop and a 1080p monitor.

use super::pictures::Pictures;
use super::text::Text;
use super::{Gfx, InfoBlock, Rgba, RowKind, Target, to_d2d_color, to_d2d_rect};
use crate::config::{self, Config, HAlign};
use crate::layout::{self, RectF};
use crate::template;
use std::cell::Cell;
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_RANGE, IDWriteTextFormat, IDWriteTextLayout,
};
use windows_core::Result;
use windows_numerics::Vector2;

const WHITE: Rgba = (255, 255, 255, 255);
/// Labels are white at 70 % opacity unless the config says otherwise.
const DEFAULT_LABEL_COLOR: Rgba = (180, 255, 255, 255);
/// The text shadow: black at about 60 % opacity.
const SHADOW_COLOR: Rgba = (150, 0, 0, 0);

/// The panel's spacing, already converted to pixels for this monitor.
struct Spacing {
    /// 1.0 at 100 % scaling, 1.5 at 150 %, and so on.
    scale: f32,
    dpi: u32,
    /// Inside the panel, around the text.
    padding: f32,
    /// Outside the panel, between it and the screen edge.
    margin: f32,
    /// Between the label column and the value column.
    gap: f32,
    /// Between lines of one value.
    line_gap: f32,
    /// The widest the text may be.
    max_width: f32,
}

impl Spacing {
    fn new(cfg: &Config, target: &Target) -> Spacing {
        let scale = target.dpi as f32 / 96.0;
        let padding = cfg.panel_padding * scale;
        let margin = cfg.margin * scale;
        // The work area minus margins and padding, and at most the user's limit.
        let mut max_width = (target.work.w - 2.0 * margin - 2.0 * padding).max(50.0);
        if cfg.text_width_limit > 0.0 {
            max_width = max_width.min(cfg.text_width_limit * scale);
        }
        Spacing {
            scale,
            dpi: target.dpi,
            padding,
            margin,
            gap: 18.0 * scale,
            line_gap: 2.0 * scale,
            max_width,
        }
    }

    /// Font size in points → pixels. A point is 1/72 inch, and the monitor has `dpi` pixels
    /// per inch.
    fn font_pixels(&self, points: f32) -> f32 {
        points * self.dpi as f32 / 72.0
    }
}

/// A measured piece of text and the colour to draw it in.
struct Piece {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
    baseline: f32,
    /// How far below its line's top it's drawn: set by [`line_up`] so a label and its value
    /// share a baseline.
    dy: f32,
    color: Rgba,
    /// Parts in their own colour (from `{style:color=...}`): (start, length, colour).
    colors: Vec<(u32, u32, Rgba)>,
}

impl Piece {
    fn new(text: Text, color: Rgba) -> Piece {
        Piece {
            layout: text.layout,
            width: text.width,
            height: text.height,
            baseline: text.baseline,
            dy: 0.0,
            color,
            colors: text.colors,
        }
    }
}

/// Moves a label or value down so both sit on the same baseline. They differ when a picture
/// makes one of them taller. Returns how much taller the pair now is than the value alone.
fn line_up(label: &mut Option<Piece>, value: &mut Piece) -> f32 {
    let Some(label) = label else {
        return 0.0;
    };
    let difference = value.baseline - label.baseline;
    if difference >= 0.0 {
        label.dy = difference; // the value is taller: the label moves down
        (label.dy + label.height - value.height).max(0.0)
    } else {
        value.dy = -difference; // the label is taller: the value moves down
        value.dy
    }
}

/// One vertical slice of the panel.
///
/// This is an `enum` whose variants carry different data, something Java can only do with a
/// sealed interface and one record per case. `match` then makes us handle every kind.
enum Block {
    Title(Piece),
    /// A left-aligned row: labels line up in one column, values in the next.
    Columns {
        label: Option<Piece>,
        values: Vec<Piece>,
        height: f32,
    },
    /// A centred or right-aligned row: each line is "label value" placed as one unit.
    Aligned {
        lines: Vec<(Option<Piece>, Piece)>,
        align: HAlign,
        height: f32,
    },
    Separator {
        height: f32,
        color: Rgba,
    },
    Spacer {
        height: f32,
    },
}

/// How one row is styled: its row style from the config, with the defaults filled in.
struct RowStyle {
    label_format: IDWriteTextFormat,
    value_format: IDWriteTextFormat,
    underline: bool,
    label_color: Rgba,
    value_color: Rgba,
    align: HAlign,
}

impl Gfx {
    /// Draws the panel with `info` on the canvas.
    ///
    /// # Safety
    /// Must be called between the canvas's `BeginDraw` and `EndDraw`.
    pub(super) unsafe fn draw_panel(
        &self,
        canvas: &ID2D1RenderTarget,
        cfg: &Config,
        info: &InfoBlock,
        target: &Target,
    ) -> Result<()> {
        // SAFETY: see the function's safety note.
        unsafe { canvas.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        let spacing = Spacing::new(cfg, target);

        // Pass 1: lay out.
        let pictures = Pictures {
            canvas,
            base_dir: cfg.base_dir.as_deref(),
            scale: spacing.scale,
            max_width: spacing.max_width,
            points_to_pixels: spacing.dpi as f32 / 72.0,
            hidden: Rc::new(Cell::new(false)),
        };
        let (blocks, label_column) = self.lay_out_blocks(cfg, info, &spacing, &pictures)?;
        if blocks.is_empty() {
            return Ok(());
        }

        // Pass 2: measure and place.
        let (content_width, content_height) = measure(&blocks, label_column, &spacing);
        let content_width = content_width.min(spacing.max_width);
        let (horizontal, vertical) = config::parse_position(&cfg.position);
        let panel = layout::place_panel(
            target.work,
            spacing.margin,
            content_width + 2.0 * spacing.padding,
            content_height + 2.0 * spacing.padding,
            horizontal,
            vertical,
        );

        // Pass 3: draw.
        // SAFETY: see the function's safety note.
        unsafe {
            draw_blocks(
                canvas,
                cfg,
                &blocks,
                label_column,
                panel,
                &spacing,
                &pictures.hidden,
            )
        }
    }

    /// Pass 1. Returns the blocks and the width of the label column (0 if no row has a
    /// left-aligned label).
    fn lay_out_blocks(
        &self,
        cfg: &Config,
        info: &InfoBlock,
        spacing: &Spacing,
        pictures: &Pictures,
    ) -> Result<(Vec<Block>, f32)> {
        let max_width = spacing.max_width;
        let mut blocks = Vec::new();

        // Separators and spacers are 60 % of a normal line's height.
        let base_format =
            self.text_format(&cfg.font, spacing.font_pixels(cfg.font_size), false, false)?;
        let line_height = self.text("Ag", &base_format, 1000.0, false)?.height;
        let small_gap = line_height * 0.6;

        if !info.title.trim().is_empty() {
            let size = spacing.font_pixels(cfg.title_font_size);
            let format = self.text_format(&cfg.font, size, true, false)?;
            let title_color = config::parse_color(&cfg.title_color, WHITE);
            blocks.push(Block::Title(Piece::new(
                self.rich_text(&info.title, &format, max_width, false, pictures)?,
                title_color,
            )));
        }

        let styles = self.row_styles(cfg, info, spacing)?;
        let label_column = self.label_column_width(info, &styles, max_width, pictures)?;
        let value_max = if label_column > 0.0 {
            (max_width - label_column - spacing.gap).max(20.0)
        } else {
            max_width
        };

        // `zip` walks two lists side by side, like Python's `zip`.
        for (row, style) in info.rows.iter().zip(&styles) {
            let (row_label, row_value) = bulleted(row);
            let (row_label, row_value) = (row_label.as_str(), row_value.as_str());
            // A row with no label and only pictures starts at the left edge, like BgInfo's
            // pictures on a line of their own, instead of in the value column.
            let picture_only = row_label.is_empty()
                && template::has_pictures(row_value)
                && template::strip_pictures(row_value).is_empty();
            let block = match row.kind {
                RowKind::Separator => Block::Separator {
                    height: small_gap,
                    color: style.label_color,
                },
                RowKind::Spacer => Block::Spacer { height: small_gap },
                RowKind::Line if style.align == HAlign::Left && !picture_only => {
                    let label = if row_label.is_empty() {
                        None
                    } else {
                        let text = self.rich_text(
                            row_label,
                            &style.label_format,
                            label_column.max(1.0),
                            false,
                            pictures,
                        )?;
                        Some(Piece::new(text, style.label_color))
                    };
                    let mut label = label;
                    let mut values: Vec<Piece> = Vec::new();
                    let mut height = 0.0;
                    for line in row_value.split('\n') {
                        let text = self.rich_text(
                            line,
                            &style.value_format,
                            value_max,
                            style.underline,
                            pictures,
                        )?;
                        height += text.height + spacing.line_gap;
                        values.push(Piece::new(text, style.value_color));
                    }
                    // The label sits on the first value line's baseline; the value lines below
                    // move down with the first one.
                    if let Some(first) = values.first_mut() {
                        height += line_up(&mut label, first);
                        let dy = first.dy;
                        values.iter_mut().for_each(|v| v.dy = dy);
                    }
                    Block::Columns {
                        label,
                        values,
                        height,
                    }
                }
                RowKind::Line => {
                    let mut lines = Vec::new();
                    let mut height = 0.0;
                    for (i, line) in row_value.split('\n').enumerate() {
                        // Only the first line of a value gets the label.
                        let label = if i == 0 && !row_label.is_empty() {
                            let text = self.rich_text(
                                row_label,
                                &style.label_format,
                                max_width * 0.5,
                                false,
                                pictures,
                            )?;
                            Some(Piece::new(text, style.label_color))
                        } else {
                            None
                        };
                        let mut label = label;
                        let label_width = label_width_with_gap(&label, spacing);
                        let text = self.rich_text(
                            line,
                            &style.value_format,
                            (max_width - label_width).max(20.0),
                            style.underline,
                            pictures,
                        )?;
                        let mut value = Piece::new(text, style.value_color);
                        height += value.height + spacing.line_gap + line_up(&mut label, &mut value);
                        lines.push((label, value));
                    }
                    Block::Aligned {
                        lines,
                        align: style.align,
                        height,
                    }
                }
            };
            blocks.push(block);
        }
        Ok((blocks, label_column))
    }

    /// Works out each row's fonts, colours and alignment: the row's own style where it has one,
    /// else the panel-wide settings.
    fn row_styles(
        &self,
        cfg: &Config,
        info: &InfoBlock,
        spacing: &Spacing,
    ) -> Result<Vec<RowStyle>> {
        let label_default = config::parse_color(&cfg.label_color, DEFAULT_LABEL_COLOR);
        let value_default = config::parse_color(&cfg.value_color, WHITE);
        let mut styles = Vec::new();
        for row in &info.rows {
            let s = &row.style;
            // Each style field is an `Option`: `Some(x)` if the row sets it, `None` to use the
            // default. `unwrap_or(d)` means "the value inside, or `d` if there is none".
            let family = s.font.clone().unwrap_or_else(|| cfg.font.clone());
            let size = spacing.font_pixels(s.font_size.unwrap_or(cfg.font_size));
            let italic = s.italic.unwrap_or(false);
            let bold = s.bold.unwrap_or(cfg.value_bold);
            styles.push(RowStyle {
                label_format: self.text_format(&family, size, false, italic)?,
                value_format: self.text_format(&family, size, bold, italic)?,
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
            });
        }
        Ok(styles)
    }

    /// The width of the widest left-aligned label, but at most half the panel.
    fn label_column_width(
        &self,
        info: &InfoBlock,
        styles: &[RowStyle],
        max_width: f32,
        pictures: &Pictures,
    ) -> Result<f32> {
        let mut widest: f32 = 0.0;
        for (row, style) in info.rows.iter().zip(styles) {
            let label = bulleted(row).0;
            if row.kind == RowKind::Line && style.align == HAlign::Left && !label.is_empty() {
                widest = widest.max(
                    self.rich_text(&label, &style.label_format, max_width, false, pictures)?
                        .width,
                );
            }
        }
        Ok(widest.min(max_width * 0.5))
    }
}

/// A row's label and value, with a bullet in front if the row asks for one: before the label,
/// or before the value when there's no label.
fn bulleted(row: &super::Row) -> (String, String) {
    const BULLET: &str = "\u{2022}  ";
    if !row.style.bullet.unwrap_or(false) || row.kind != RowKind::Line {
        (row.label.clone(), row.value.clone())
    } else if row.label.is_empty() {
        (String::new(), format!("{BULLET}{}", row.value))
    } else {
        (format!("{BULLET}{}", row.label), row.value.clone())
    }
}

/// A label's width plus half a gap, or 0 with no label.
fn label_width_with_gap(label: &Option<Piece>, spacing: &Spacing) -> f32 {
    label
        .as_ref()
        .map(|l| l.width + spacing.gap * 0.5)
        .unwrap_or(0.0)
}

/// The title's height plus a little space under it.
fn title_height(title: &Piece, spacing: &Spacing) -> f32 {
    title.height + 6.0 * spacing.scale
}

/// Pass 2: the size of everything inside the panel, as (width, height).
fn measure(blocks: &[Block], label_column: f32, spacing: &Spacing) -> (f32, f32) {
    let mut width: f32 = 0.0;
    let mut height: f32 = 0.0;
    for block in blocks {
        match block {
            Block::Title(title) => {
                width = width.max(title.width);
                height += title_height(title, spacing);
            }
            Block::Columns {
                label,
                values,
                height: h,
            } => {
                let values_width = values.iter().map(|v| v.width).fold(0.0, f32::max);
                let label_width = if label.is_some() || label_column > 0.0 {
                    label_column + spacing.gap
                } else {
                    0.0
                };
                width = width.max(label_width + values_width);
                height += h;
            }
            Block::Aligned {
                lines, height: h, ..
            } => {
                for (label, value) in lines {
                    width = width.max(label_width_with_gap(label, spacing) + value.width);
                }
                height += h;
            }
            Block::Separator { height: h, .. } | Block::Spacer { height: h } => height += h,
        }
    }
    (width, height)
}

/// Pass 3: the panel background, then every block from the top down.
///
/// # Safety
/// Must be called between the canvas's `BeginDraw` and `EndDraw`.
unsafe fn draw_blocks(
    canvas: &ID2D1RenderTarget,
    cfg: &Config,
    blocks: &[Block],
    label_column: f32,
    panel: RectF,
    spacing: &Spacing,
    pictures_hidden: &Cell<bool>,
) -> Result<()> {
    // SAFETY: Direct2D drawing calls between BeginDraw and EndDraw (see the safety note).
    unsafe {
        // The background, if it isn't fully transparent.
        let panel_color = config::parse_color(&cfg.panel_color, (0, 0, 0, 0));
        if panel_color.0 > 0 {
            let brush = canvas.CreateSolidColorBrush(&to_d2d_color(panel_color), None)?;
            let radius = cfg.panel_corner_radius * spacing.scale;
            let rounded = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(panel),
                radiusX: radius,
                radiusY: radius,
            };
            canvas.FillRoundedRectangle(&rounded, &brush);
        }

        // Nothing is drawn outside the panel ("clipping"), until PopAxisAlignedClip.
        canvas.PushAxisAlignedClip(&to_d2d_rect(panel), D2D1_ANTIALIAS_MODE_ALIASED);
        let shadow = cfg
            .text_shadow
            .then(|| canvas.CreateSolidColorBrush(&to_d2d_color(SHADOW_COLOR), None))
            .transpose()?;
        let pen = TextPen {
            canvas,
            shadow: shadow.as_ref(),
            offset: spacing.scale.max(1.0),
            pictures_hidden,
        };

        let left = panel.x + spacing.padding;
        let inner_width = panel.w - 2.0 * spacing.padding;
        let mut y = panel.y + spacing.padding;
        let title_align = config::parse_align(&cfg.title_align);
        for block in blocks {
            match block {
                Block::Title(title) => {
                    pen.draw(
                        title,
                        layout::align_x(left, inner_width, title.width, title_align),
                        y,
                    )?;
                    y += title_height(title, spacing);
                }
                Block::Columns {
                    label,
                    values,
                    height,
                } => {
                    if let Some(label) = label {
                        pen.draw(label, left, y)?;
                    }
                    let values_x = if label_column > 0.0 {
                        left + label_column + spacing.gap
                    } else {
                        left
                    };
                    let mut line_y = y;
                    for value in values {
                        pen.draw(value, values_x, line_y)?;
                        line_y += value.height + spacing.line_gap;
                    }
                    y += height;
                }
                Block::Aligned {
                    lines,
                    align,
                    height,
                } => {
                    let mut line_y = y;
                    for (label, value) in lines {
                        let label_width = label_width_with_gap(label, spacing);
                        let x =
                            layout::align_x(left, inner_width, label_width + value.width, *align);
                        if let Some(label) = label {
                            pen.draw(label, x, line_y)?;
                        }
                        pen.draw(value, x + label_width, line_y)?;
                        // A label moved down to meet the value's baseline can make the pair
                        // taller than the value.
                        let label_bottom = label.as_ref().map_or(0.0, |l| l.dy + l.height);
                        line_y += (value.dy + value.height).max(label_bottom) + spacing.line_gap;
                    }
                    y += height;
                }
                Block::Separator { height, color } => {
                    let brush = canvas.CreateSolidColorBrush(&to_d2d_color(*color), None)?;
                    // `+ 0.5` puts a 1-pixel line exactly on a pixel row instead of between two.
                    let line_y = (y + height / 2.0).round() + 0.5;
                    canvas.DrawLine(
                        Vector2 { X: left, Y: line_y },
                        Vector2 {
                            X: left + inner_width,
                            Y: line_y,
                        },
                        &brush,
                        spacing.scale.max(1.0),
                        None,
                    );
                    y += height;
                }
                Block::Spacer { height } => y += height,
            }
        }
        canvas.PopAxisAlignedClip();
        Ok(())
    }
}

/// Draws text pieces, with a drop shadow when that's turned on.
struct TextPen<'a> {
    canvas: &'a ID2D1RenderTarget,
    shadow: Option<&'a ID2D1SolidColorBrush>,
    /// How far the shadow sits right and down from the text.
    offset: f32,
    /// Turned on while drawing the shadow, so pictures in the text aren't drawn twice.
    pictures_hidden: &'a Cell<bool>,
}

impl TextPen<'_> {
    fn draw(&self, piece: &Piece, x: f32, y: f32) -> Result<()> {
        let y = y + piece.dy;
        // SAFETY: only used from `draw_blocks`, between BeginDraw and EndDraw.
        unsafe {
            if let Some(shadow) = self.shadow {
                let at = Vector2 {
                    X: x + self.offset,
                    Y: y + self.offset,
                };
                // Coloured parts carry their own brush ("drawing effect"), which DrawTextLayout
                // uses instead of the one it's given. The shadow must be one colour, so those
                // parts get the shadow brush for this pass.
                for (start, length, _) in &piece.colors {
                    piece
                        .layout
                        .SetDrawingEffect(shadow, range(*start, *length))?;
                }
                self.pictures_hidden.set(true);
                self.canvas
                    .DrawTextLayout(at, &piece.layout, shadow, D2D1_DRAW_TEXT_OPTIONS_NONE);
                self.pictures_hidden.set(false);
            }
            for (start, length, color) in &piece.colors {
                let brush = self
                    .canvas
                    .CreateSolidColorBrush(&to_d2d_color(*color), None)?;
                piece
                    .layout
                    .SetDrawingEffect(&brush, range(*start, *length))?;
            }
            let brush = self
                .canvas
                .CreateSolidColorBrush(&to_d2d_color(piece.color), None)?;
            self.canvas.DrawTextLayout(
                Vector2 { X: x, Y: y },
                &piece.layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }
}

/// A DirectWrite text range.
fn range(start: u32, length: u32) -> DWRITE_TEXT_RANGE {
    DWRITE_TEXT_RANGE {
        startPosition: start,
        length,
    }
}
