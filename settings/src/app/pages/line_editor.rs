//! # Editing one line
//!
//! Type, label, value, a searchable list of fields to insert, pictures, and, in an
//! expander, this line's own style (font, size, bold, colours...).

use crate::app::widgets::*;
use crate::app::*;
use crate::template::{PictureRef, map_pictures, pictures_in};

impl Settings {
    /// The editor card for line `i`: type, label, value, field search, value limit, and style.
    pub(in crate::app) fn line_editor(&self, i: usize, ctx: &mut ViewContext<Self>) -> View {
        let l = &self.cfg.lines[i];
        let kind = if l.kind.is_empty() {
            "Line"
        } else {
            l.kind.as_str()
        };
        let mut items: Vec<View> = vec![
            RadioButtons::new()
                .header("Type")
                .max_columns(3)
                .items_source(LINE_TYPES)
                .selected_index(index_of(&LINE_TYPES, kind))
                .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                    let k = LINE_TYPES[s.unwrap_or(0)].to_string();
                    edit_line(i, move |l| {
                        l.kind = if k == "Line" {
                            String::new()
                        } else {
                            k.clone()
                        }
                    })
                }))
                .into(),
        ];
        if !kind.eq_ignore_ascii_case("line") {
            return card(items);
        }

        let q = self.token_query.to_lowercase();
        let suggestions: Vec<String> = self
            .tokens
            .iter()
            .filter(|(t, d)| {
                q.is_empty() || t.to_lowercase().contains(&q) || d.to_lowercase().contains(&q)
            })
            .map(|(t, d)| format!("{t}  –  {d}"))
            .take(60)
            .collect();

        items.extend([
            TextBox::new()
                .header("Label")
                .text(l.label.as_str())
                .on_text_changed(ctx.callback(move |v: Rc<str>| {
                    let v = v.to_string();
                    edit_line(i, move |l| l.label = v.clone())
                }))
                .into(),
            TextBox::new()
                .header("Value")
                .text(l.value.as_str())
                .placeholder_text("{IPv4}")
                .on_text_changed(ctx.callback(move |v: Rc<str>| {
                    let v = v.to_string();
                    edit_line(i, move |l| l.value = v.clone())
                }))
                .into(),
            AutoSuggestBox::new()
                .header("Insert a field")
                .placeholder_text("Search fields, e.g. IP, disk, serial")
                .text(self.token_query.as_str())
                .items_source(suggestions)
                .query_icon(Icon::symbol(Symbol::Add))
                .on_text_changed(ctx.callback(|v: Rc<str>| Msg::TokenQuery(v.to_string())))
                .on_suggestion_chosen(ctx.callback(|v: Rc<str>| Msg::InsertToken(v.to_string())))
                .into(),
            NumberBox::new()
                .header("Show at most this many values (0 = all)")
                .minimum(0.0)
                .maximum(99.0)
                .value(l.max_values as f64)
                .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
                .width(220.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_value_changed(ctx.callback(move |v: Option<f64>| {
                    let n = v.unwrap_or(0.0).max(0.0) as u32;
                    edit_line(i, move |l| l.max_values = n)
                }))
                .into(),
        ]);

        items.push(
            Button::new()
                .content("Insert picture…")
                .on_click(ctx.message(Msg::Browse(Pick::Picture(Some(i)))))
                .into(),
        );
        if let Some(picture) = pictures_in(&l.value).into_iter().next() {
            items.extend(picture_options(i, &picture, ctx));
        }
        items.push(self.line_style_editor(i, ctx));
        card(items)
    }

    /// The "Style for this line" expander. Empty or "Default" settings fall back to the
    /// Appearance page, which is why every style field is an `Option`.
    fn line_style_editor(&self, i: usize, ctx: &mut ViewContext<Self>) -> View {
        let line = &self.cfg.lines[i];
        let style = line.style.clone().unwrap_or_default();
        let style_children: Vec<View> = vec![
            hint("Leave a setting empty or on Default to use the Appearance page."),
            font_box(
                "Font",
                style.font.as_deref().unwrap_or(""),
                &self.fonts,
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        let s = l.style.get_or_insert_with(LineStyle::default);
                        s.font = none_if_empty(v);
                    }
                }),
                ctx,
            ),
            NumberBox::new()
                .header("Size (pt, empty = default)")
                .minimum(4.0)
                .maximum(96.0)
                .value(style.font_size.map(|v| v as f64))
                .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
                .width(220.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_value_changed(ctx.callback(move |v: Option<f64>| {
                    let v = opt_num(v);
                    edit_style(i, move |s| s.font_size = v)
                }))
                .into(),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ComboBox::new()
                        .header("Bold")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.bold)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.bold = v)
                        })),
                    ComboBox::new()
                        .header("Italic")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.italic)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.italic = v)
                        })),
                    ComboBox::new()
                        .header("Underline")
                        .items_source(TRI)
                        .selected_index(index_of(&TRI, tri(style.underline)))
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = from_tri(TRI[s.unwrap_or(0)]);
                            edit_style(i, move |st| st.underline = v)
                        })),
                    ComboBox::new()
                        .header("Alignment")
                        .items_source(["Default", "Left", "Center", "Right"])
                        .selected_index(
                            ["Default", "Left", "Center", "Right"]
                                .iter()
                                .position(|a| Some(*a) == style.align.as_deref())
                                .unwrap_or(0),
                        )
                        .on_selection_changed(ctx.callback(move |s: Option<usize>| {
                            let v = ["", "Left", "Center", "Right"][s.unwrap_or(0)].to_string();
                            edit_style(i, move |st| st.align = none_if_empty(v.clone()))
                        })),
                ))
                .into(),
            color_field(
                "Value color",
                style.color.as_deref().unwrap_or(""),
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        l.style.get_or_insert_with(LineStyle::default).color = none_if_empty(v);
                    }
                }),
                ctx,
            ),
            color_field(
                "Label color",
                style.label_color.as_deref().unwrap_or(""),
                Arc::new(move |c, v| {
                    if let Some(l) = c.lines.get_mut(i) {
                        l.style.get_or_insert_with(LineStyle::default).label_color =
                            none_if_empty(v);
                    }
                }),
                ctx,
            ),
        ];
        Expander::new()
            .header("Style for this line")
            .is_expanded(line.style.is_some())
            .horizontal_content_alignment(HorizontalAlignment::Stretch)
            .content(StackPanel::new().spacing(12.0).children(style_children))
            .into()
    }
}

/// Width and see-through settings for the first picture in line `i`'s value. (A line with more
/// than one picture can have each one's options typed into its `{picture:...}` field.)
fn picture_options(i: usize, picture: &PictureRef, ctx: &mut ViewContext<Settings>) -> Vec<View> {
    // Changes the first picture in the value.
    fn edit_first(i: usize, change: impl Fn(&mut PictureRef) + Send + Sync + 'static) -> Msg {
        edit_line(i, move |l| {
            l.value = map_pictures(&l.value, |n, p| {
                if n == 0 {
                    change(p)
                }
            })
        })
    }
    vec![
        hint("Picture: its size is in pixels at 100 % scaling; it's sharp at every scaling."),
        NumberBox::new()
            .header("Picture width (0 = its own size)")
            .minimum(0.0)
            .maximum(4000.0)
            .value(picture.width as f64)
            .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
            .width(220.0)
            .horizontal_alignment(HorizontalAlignment::Left)
            .on_value_changed(ctx.callback(move |v: Option<f64>| {
                let width = v.unwrap_or(0.0).max(0.0) as f32;
                edit_first(i, move |p| p.width = width)
            }))
            .into(),
        ToggleSwitch::new()
            .header("See-through background (for logos saved without transparency)")
            .is_on(picture.transparent)
            .on_toggled(ctx.callback(move |on: bool| edit_first(i, move |p| p.transparent = on)))
            .into(),
    ]
}
