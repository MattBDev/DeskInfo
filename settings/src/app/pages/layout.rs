//! # The Layout page
//!
//! Where the panel goes, margins, and which monitors show it.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn layout_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        // Which radio button is selected. Unknown text falls back to the default, "TopRight".
        let index_of = |name: &str| {
            POSITIONS
                .iter()
                .position(|p| p.0.eq_ignore_ascii_case(name))
        };
        let default = index_of("TopRight").unwrap_or(0);
        let pos = index_of(&c.position).unwrap_or(default);
        StackPanel::new()
            .spacing(12.0)
            .children(vec![
                heading("Position"),
                card(vec![
                    RadioButtons::new()
                        .max_columns(3)
                        .items_source(POSITIONS.iter().map(|p| p.1))
                        .selected_index(pos)
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = POSITIONS[s.unwrap_or(default)].0.to_string();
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
}
