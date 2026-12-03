//! # The Behavior page
//!
//! Starting at logon, the watcher, the tray icon, refreshing, and the
//! inventory export.

use crate::app::widgets::*;
use crate::app::*;

impl Settings {
    pub(in crate::app) fn behavior_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let c = &self.cfg;
        let logon = self.logon.is_some();
        let watch = self.logon.as_deref().is_some_and(|s| s.contains("--watch"));
        let e = &c.export;
        StackPanel::new()
            .spacing(12.0)
            .children(vec![
                heading("Startup"),
                card(vec![
                    ToggleSwitch::new()
                        .header("Draw the info when I sign in")
                        .is_on(logon)
                        .on_toggled(ctx.callback(move |v: bool| Msg::SetLogon(v, watch || v)))
                        .into(),
                    ToggleSwitch::new()
                        .header("Keep it up to date (redraw on dock/undock, resolution, network and wallpaper changes)")
                        .is_on(watch)
                        .is_enabled(logon)
                        .on_toggled(ctx.callback(|v: bool| Msg::SetLogon(true, v)))
                        .into(),
                    hint("Watching costs about 1.4 MB of memory and no CPU while idle; each redraw runs in a separate short-lived process. It's what fixes the shrunken, tiled wallpaper after docking."),
                    number("Also redraw every N minutes (0 = only on changes)", c.refresh_minutes as f64, 0.0, 1440.0, |c, v| c.refresh_minutes = v.max(0.0) as u32, ctx),
                    toggle("Show a notification-area icon while watching", c.tray_icon, |c, v| c.tray_icon = v, ctx),
                ]),
                heading("Inventory export"),
                card(vec![
                    hint("Like BgInfo's database option: each time the info is drawn, one row with every line is written to a file. A network share works."),
                    toggle("Export", e.enabled, |c, v| c.export.enabled = v, ctx),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            TextBox::new()
                                .header("File")
                                .text(e.path.as_str())
                                .placeholder_text(r"\\server\share\inventory.csv")
                                .min_width(380.0)
                                .on_text_changed(ctx.callback(|v: Rc<str>| {
                                    let v = v.to_string();
                                    edit(move |c| c.export.path = v.clone())
                                })),
                            Button::new().content("Browse…").vertical_alignment(VerticalAlignment::Bottom).on_click(ctx.message(Msg::Browse(Pick::Export))),
                        ))
                        .into(),
                    combo("Format", &["Csv", "Json"], &e.format, Arc::new(|c, v| c.export.format = v), ctx),
                    combo("Mode", &["Append", "Overwrite"], &e.mode, Arc::new(|c, v| c.export.mode = v), ctx),
                ]),
                heading("Troubleshooting"),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        Button::new().content("Open log").on_click(ctx.message(Msg::OpenLog)),
                        Button::new().content("Open settings folder").on_click(ctx.message(Msg::OpenFolder)),
                    ))
                    .into(),
            ])
            .into()
    }
}
