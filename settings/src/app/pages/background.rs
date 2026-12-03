//! # The Background page
//!
//! What goes behind the panel: your wallpaper, a colour or a picture.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn background_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let b = &self.cfg.background;
        let mode = index_of(&BG_MODES, &b.mode);
        let mut children: Vec<View> = vec![
            heading("Background"),
            card(vec![
                RadioButtons::new()
                    .items_source([
                        "Keep my wallpaper (Windows theme, slideshow or picture)",
                        "Solid color",
                        "A specific image",
                    ])
                    .selected_index(mode)
                    .on_selection_changed(ctx.callback(|s: Option<usize>| {
                        let v = BG_MODES[s.unwrap_or(0)].to_string();
                        edit(move |c| c.background.mode = v.clone())
                    }))
                    .into(),
            ]),
        ];
        children.push(card(vec![
            hint(if mode == 0 {
                "Used when your wallpaper is a solid color, or while the picture can't be read."
            } else {
                "Color behind the image (or the whole background in Solid color mode)."
            }),
            color_field(
                "Background color",
                &b.color,
                Arc::new(|c, v| c.background.color = v),
                ctx,
            ),
        ]));
        if mode == 2 {
            children.push(card(vec![
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        TextBox::new()
                            .header("Image")
                            .text(b.image.as_str())
                            .placeholder_text(r"C:\Pictures\wallpaper.jpg or %PUBLIC%\…")
                            .min_width(380.0)
                            .on_text_changed(ctx.callback(|v: Rc<str>| {
                                let v = v.to_string();
                                edit(move |c| c.background.image = v.clone())
                            })),
                        Button::new()
                            .content("Browse…")
                            .vertical_alignment(VerticalAlignment::Bottom)
                            .on_click(ctx.message(Msg::Browse(Pick::Image))),
                    ))
                    .into(),
                combo(
                    "Fit",
                    &FITS,
                    &b.image_position,
                    Arc::new(|c, v| c.background.image_position = v),
                    ctx,
                ),
            ]));
        }
        StackPanel::new().spacing(12.0).children(children).into()
    }
}
