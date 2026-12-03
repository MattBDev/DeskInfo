//! # The preview pane
//!
//! The picture of the primary monitor on the right. It is made by running
//! `DeskInfo.exe --preview` with the current (unsaved) settings; see `cli::preview`.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn preview_pane(&self) -> View {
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
}
