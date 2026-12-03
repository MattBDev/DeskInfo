//! # The Appearance page
//!
//! Fonts, sizes and colours for the whole panel.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn appearance_page(&self, ctx: &mut ViewContext<Self>) -> View {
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
}
