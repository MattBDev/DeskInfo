//! # The info window (`--info`)
//!
//! A small window listing the current values, with a Copy button, like BgInfo's popup. Opened
//! from the tray icon or `DeskInfo.exe --info`. It gets the values by running
//! `DeskInfo.exe --info-json`. Same state → message → update → view pattern as `app/mod.rs`, but
//! small enough to read in one go.

use crate::{cli, native};
use std::path::PathBuf;
use windows_reactor::*;

#[derive(Clone, PartialEq)]
pub struct Args {
    pub config: PathBuf,
}

#[derive(Clone)]
pub enum Msg {
    Loaded(Result<Info, String>),
    Copy,
    Close,
}

#[derive(Clone)]
pub struct Info {
    title: String,
    rows: Vec<(String, String, String)>,
}

pub struct InfoWindow {
    info: Option<Result<Info, String>>,
    copied: bool,
}

fn load(config: PathBuf) -> Result<Info, String> {
    let text = cli::run_with_config(&["--info-json"], &config)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    Ok(Info {
        title: s(&v["title"]),
        rows: v["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (s(&r["label"]), s(&r["value"]), s(&r["type"])))
            .collect(),
    })
}

impl Component for InfoWindow {
    type Input = Args;
    type Message = Msg;

    fn create(args: &Args, context: &ComponentContext<Self>) -> Self {
        let config = args.config.clone();
        context.spawn_background(move |_| Msg::Loaded(load(config)));
        Self {
            info: None,
            copied: false,
        }
    }

    fn update(&mut self, message: Msg, context: &ComponentContext<Self>) {
        match message {
            Msg::Loaded(r) => self.info = Some(r),
            Msg::Copy => {
                if let Some(Ok(info)) = &self.info {
                    let mut text = format!("{}\r\n", info.title);
                    for (l, v, t) in &info.rows {
                        if t == "Line" {
                            text.push_str(&format!("{l}\t{}\r\n", v.replace('\n', "\r\n\t")));
                        }
                    }
                    self.copied = native::copy_text(&text);
                }
            }
            Msg::Close => {
                let _ = context;
                std::process::exit(0);
            }
        }
    }

    fn view(&self, _: &Args, context: &mut ViewContext<Self>) -> View {
        context.window_visuals(WindowVisuals::new().client_size(560.0, 620.0));
        let body: View = match &self.info {
            None => ProgressRing::new()
                .is_active(true)
                .width(48.0)
                .height(48.0)
                .into(),
            Some(Err(e)) => InfoBar::new()
                .is_open(true)
                .severity(InfoBarSeverity::Error)
                .title("Couldn't read system information")
                .message(e.as_str())
                .into(),
            Some(Ok(info)) => {
                let rows: Vec<View> = info
                    .rows
                    .iter()
                    .map(|(l, v, t)| match t.as_str() {
                        "Separator" => Border::new()
                            .height(1.0)
                            .margin(Thickness::new(0.0, 6.0, 0.0, 6.0))
                            .background(ThemeBrush::CardStroke)
                            .into(),
                        "Spacer" => Border::new().height(10.0).into(),
                        _ => Grid::new()
                            .columns([GridLength::Pixel(150.0), GridLength::STAR])
                            .children((
                                TextBlock::new().text(l.as_str()).opacity(0.7),
                                TextBlock::new()
                                    .text(v.as_str())
                                    .is_text_selection_enabled(true)
                                    .text_wrapping(TextWrapping::Wrap)
                                    .grid_column(1),
                            ))
                            .into(),
                    })
                    .collect();
                StackPanel::new()
                    .spacing(6.0)
                    .children(vec![
                        TextBlock::new()
                            .text(info.title.as_str())
                            .font_size(24.0)
                            .font_weight(FontWeight::SEMI_BOLD)
                            .is_text_selection_enabled(true)
                            .into(),
                        StackPanel::new().spacing(4.0).children(rows).into(),
                    ])
                    .into()
            }
        };
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .horizontal_alignment(HorizontalAlignment::Right)
            .children((
                TextBlock::new()
                    .text(if self.copied { "Copied" } else { "" })
                    .vertical_alignment(VerticalAlignment::Center)
                    .opacity(0.7),
                Button::new()
                    .content("Copy")
                    .is_enabled(matches!(self.info, Some(Ok(_))))
                    .on_click(context.message(Msg::Copy)),
                Button::new()
                    .content("Close")
                    .on_click(context.message(Msg::Close)),
            ));
        context.window_frame(
            "DeskInfo",
            Grid::new()
                .rows([GridLength::STAR, GridLength::Auto])
                .margin(Thickness::uniform(20.0))
                .row_spacing(12.0)
                .children((
                    ScrollViewer::new().content(body),
                    Border::new().grid_row(1).content(buttons),
                )),
        )
    }
}
