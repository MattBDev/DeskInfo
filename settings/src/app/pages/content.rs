//! # The Content page
//!
//! The title and the list of lines. Selecting a line opens its editor
//! (`line_editor.rs`) below the list.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn content_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        let items: Vec<DataItem> = c
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let text = match l.kind.to_ascii_lowercase().as_str() {
                    "separator" => "──────── separator ────────".to_string(),
                    "spacer" => "(blank line)".to_string(),
                    _ => format!("{}    {}", show_pictures(&l.label), show_pictures(&l.value)),
                };
                DataItem::new(i.to_string(), text)
            })
            .collect();
        let has_sel = self.selected.is_some_and(|i| i < c.lines.len());

        let mut children: Vec<View> = vec![
            heading("Title"),
            card(vec![
                text_box(
                    "Title (fields allowed)",
                    &c.title,
                    "{ComputerName}",
                    Arc::new(|c, v| c.title = v),
                    ctx,
                ),
                combo(
                    "Title alignment",
                    &ALIGNS,
                    &c.title_align,
                    Arc::new(|c, v| c.title_align = v),
                    ctx,
                ),
            ]),
            heading("Lines"),
            hint(
                "Drag to reorder, or select a line and use the buttons. Each line is a label and a value; the value can mix text and {fields}.",
            ),
            ListView::new()
                .items(items)
                .selected_index(self.selected)
                .can_reorder_items(true)
                .can_drag_items(true)
                .allow_drop(true)
                .max_height(360.0)
                .on_selection_changed(ctx.callback(Msg::Select))
                .on_reordered(ctx.callback(|keys: Vec<Key>| {
                    Msg::Reordered(
                        keys.iter()
                            .filter_map(|k| k.as_str().and_then(|s| s.parse().ok()))
                            .collect(),
                    )
                }))
                .into(),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    Button::new()
                        .content("Add line")
                        .on_click(ctx.message(Msg::AddLine("Line"))),
                    Button::new()
                        .content("Add separator")
                        .on_click(ctx.message(Msg::AddLine("Separator"))),
                    Button::new()
                        .content("Add blank line")
                        .on_click(ctx.message(Msg::AddLine("Spacer"))),
                    Button::new()
                        .content("Add picture")
                        .on_click(ctx.message(Msg::Browse(Pick::Picture(None)))),
                    Button::new()
                        .content("Move up")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::MoveLine(-1))),
                    Button::new()
                        .content("Move down")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::MoveLine(1))),
                    Button::new()
                        .content("Remove")
                        .is_enabled(has_sel)
                        .on_click(ctx.message(Msg::RemoveLine)),
                ))
                .into(),
        ];

        if let Some(i) = self.selected.filter(|i| *i < c.lines.len()) {
            children.push(heading("Selected line"));
            children.push(self.line_editor(i, ctx));
        }

        children.push(heading("Options"));
        children.push(card(vec![
            toggle(
                "Hide lines whose fields are all empty",
                c.hide_empty_lines,
                |c, v| c.hide_empty_lines = v,
                ctx,
            ),
            toggle(
                "Ignore virtual network adapters (Hyper-V, VPN, WSL…)",
                c.hide_virtual_adapters,
                |c, v| c.hide_virtual_adapters = v,
                ctx,
            ),
        ]));

        let reference: Vec<View> = self
            .tokens
            .iter()
            .map(|(t, d)| {
                Grid::new()
                    .columns([GridLength::Pixel(300.0), GridLength::STAR])
                    .children((
                        TextBlock::new()
                            .text(t.as_str())
                            .font_family("Cascadia Mono, Consolas")
                            .is_text_selection_enabled(true),
                        TextBlock::new()
                            .text(d.as_str())
                            .opacity(0.75)
                            .text_wrapping(TextWrapping::Wrap)
                            .grid_column(1),
                    ))
                    .into()
            })
            .collect();
        children.push(
            Expander::new()
                .header("All fields")
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .content(StackPanel::new().spacing(4.0).children(reference))
                .into(),
        );

        StackPanel::new().spacing(12.0).children(children).into()
    }
}

/// For the list of lines: each `{picture:...}` shown as "[picture: file name]".
fn show_pictures(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{picture:") {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let picture = crate::template::PictureRef::parse(&rest[start + 9..start + end]);
        let name = std::path::Path::new(&picture.path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(picture.path);
        out.push_str(&format!("[picture: {name}]"));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}
