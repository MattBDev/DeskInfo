//! # Reusable controls
//!
//! Small functions that build one labelled control and wire it to the config. For example
//! `toggle("Text shadow", cfg.text_shadow, |c, v| c.text_shadow = v, ctx)` makes a switch that
//! shows the current value and, when flipped, sends a message that sets it.
//!
//! The `set` arguments are closures (Rust's lambdas) saying which config field to change.
//! `Arc<dyn Fn(...)>` (the `SetText` type) is a closure stored on the heap and shareable between
//! threads, a bit like passing a `BiConsumer<Config, String>` in Java.

use super::*;

pub(super) fn heading(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .font_size(20.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
        .into()
}

pub(super) fn hint(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .opacity(0.7)
        .text_wrapping(TextWrapping::Wrap)
        .into()
}

pub(super) fn card(children: Vec<View>) -> View {
    Border::new()
        .padding(16.0)
        .corner_radius(8.0)
        .background(ThemeBrush::CardBackground)
        .content(StackPanel::new().spacing(12.0).children(children))
        .into()
}

pub(super) fn number(
    header: &str,
    value: f64,
    min: f64,
    max: f64,
    set: impl Fn(&mut Config, f32) + Send + Sync + Clone + 'static,
    ctx: &ViewContext<Settings>,
) -> View {
    NumberBox::new()
        .header(header)
        .minimum(min)
        .maximum(max)
        .value(value)
        .small_change(1.0)
        .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Inline)
        .width(220.0)
        .horizontal_alignment(HorizontalAlignment::Left)
        .on_value_changed(ctx.callback(move |v: Option<f64>| {
            let set = set.clone();
            let v = opt_num(v).unwrap_or(0.0);
            edit(move |c| set(c, v))
        }))
        .into()
}

pub(super) fn toggle(
    header: &str,
    on: bool,
    set: impl Fn(&mut Config, bool) + Send + Sync + Clone + 'static,
    ctx: &ViewContext<Settings>,
) -> View {
    ToggleSwitch::new()
        .header(header)
        .is_on(on)
        .on_toggled(ctx.callback(move |v: bool| {
            let set = set.clone();
            edit(move |c| set(c, v))
        }))
        .into()
}

pub(super) fn text_box(
    header: &str,
    value: &str,
    placeholder: &str,
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    TextBox::new()
        .header(header)
        .text(value)
        .placeholder_text(placeholder)
        .on_text_changed(ctx.callback(move |v: Rc<str>| {
            let set = set.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

pub(super) fn combo(
    header: &str,
    items: &'static [&'static str],
    value: &str,
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    ComboBox::new()
        .header(header)
        .items_source(items.iter().copied())
        .selected_index(index_of(items, value))
        .min_width(220.0)
        .on_selection_changed(ctx.callback(move |i: Option<usize>| {
            let set = set.clone();
            let v = items
                .get(i.unwrap_or(0))
                .copied()
                .unwrap_or_default()
                .to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

/// Hex text box + swatch, with a full ColorPicker (alpha included) in an expander.
pub(super) fn color_field(
    header: &str,
    value: &str,
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    let set2 = set.clone();
    StackPanel::new()
        .spacing(6.0)
        .children((
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    text_box(header, value, "#AARRGGBB, #RRGGBB or a name", set, ctx),
                    Border::new()
                        .width(32.0)
                        .height(32.0)
                        .corner_radius(4.0)
                        .border_thickness(1.0)
                        .border_brush(ThemeBrush::CardStroke)
                        .background(to_color(value))
                        .vertical_alignment(VerticalAlignment::Bottom),
                )),
            Expander::new().header("Pick a color").content(
                ColorPicker::new()
                    .color(to_color(value))
                    .is_alpha_enabled(true)
                    .is_hex_input_visible(false)
                    .on_color_changed(ctx.callback(move |c: Color| {
                        let set = set2.clone();
                        let v = hex(c);
                        edit(move |cfg| set(cfg, v.clone()))
                    })),
            ),
        ))
        .into()
}

pub(super) fn font_box(
    header: &str,
    value: &str,
    fonts: &[String],
    set: SetText,
    ctx: &ViewContext<Settings>,
) -> View {
    // The box filters by what's typed; an exact match shows every font so the list stays browsable.
    let q = value.to_lowercase();
    let q = if fonts.iter().any(|f| f.to_lowercase() == q) {
        String::new()
    } else {
        q
    };
    let matches: Vec<String> = fonts
        .iter()
        .filter(|f| q.is_empty() || f.to_lowercase().contains(&q))
        .take(60)
        .cloned()
        .collect();
    let set2 = set.clone();
    AutoSuggestBox::new()
        .header(header)
        .text(value)
        .placeholder_text("Type to search installed fonts")
        .items_source(matches)
        .min_width(260.0)
        .on_text_changed(ctx.callback(move |v: Rc<str>| {
            let set = set.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .on_suggestion_chosen(ctx.callback(move |v: Rc<str>| {
            let set = set2.clone();
            let v = v.to_string();
            edit(move |c| set(c, v.clone()))
        }))
        .into()
}

pub(super) fn tri(v: Option<bool>) -> &'static str {
    match v {
        None => "Default",
        Some(true) => "On",
        Some(false) => "Off",
    }
}

pub(super) fn from_tri(s: &str) -> Option<bool> {
    match s {
        "On" => Some(true),
        "Off" => Some(false),
        _ => None,
    }
}

pub(super) fn none_if_empty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}
