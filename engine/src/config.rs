//! # The settings (`config.json`)
//!
//! This file defines what can go in `config.json`. The settings window (C#, `settings/`) reads
//! and writes the same format with its own classes (`settings/Models/Config.cs`); keep the two in
//! step when adding a setting.
//!
//! ## How JSON becomes a struct
//! The `serde` library reads and writes JSON for us, much like Jackson or Gson in Java:
//! - `#[derive(Serialize, Deserialize)]` on a struct generates the conversion code.
//! - `#[serde(rename_all = "camelCase")]` means the Rust field `font_size` is `fontSize` in JSON.
//! - `#[serde(default)]` means a field missing from the file takes its value from the struct's
//!   `Default` (see `impl Default for Config` below). So every setting is optional, and a config
//!   file from an older version still loads.
//! - `skip_serializing_if` leaves a field out when saving if it has its default value, which
//!   keeps saved files short.
//!
//! The format is a superset of DeskInfo version 1's; [`Config::migrate`] converts the two
//! version-1 keys that changed.

use serde::{Deserialize, Serialize};

/// Everything in `config.json`.
///
/// Colours are text like `#AARRGGBB` (see [`parse_color`]) and choices like `position` are text
/// too, so the JSON is easy to edit by hand. They're turned into enums only when used.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    // ---- layout
    /// TopLeft, TopCenter, TopRight, CenterLeft, Center, CenterRight, BottomLeft, BottomCenter, BottomRight
    pub position: String,
    /// Gap from the work-area edge, in DIPs (scaled per monitor DPI).
    pub margin: f32,
    /// "All" or "Primary".
    pub monitors: String,
    /// Maximum panel content width in DIPs; longer values are cut with "…". 0 = no limit.
    pub text_width_limit: f32,

    // ---- typography (defaults for every line; each line can override)
    pub font: String,
    /// Points at 100% scaling.
    pub font_size: f32,
    pub title_font_size: f32,
    pub title_color: String,
    /// Left, Center, Right
    pub title_align: String,
    pub label_color: String,
    pub value_color: String,
    pub value_bold: bool,
    pub text_shadow: bool,

    // ---- panel behind the text
    pub panel_color: String,
    pub panel_padding: f32,
    pub panel_corner_radius: f32,

    // ---- content
    pub title: String,
    pub lines: Vec<Line>,
    pub hide_empty_lines: bool,
    pub hide_virtual_adapters: bool,

    // ---- background
    pub background: Background,

    // ---- behaviour
    /// In --watch mode, also redraw every N minutes (0 = events only).
    pub refresh_minutes: u32,
    /// Show a notification-area icon while --watch is running.
    pub tray_icon: bool,
    pub export: Export,

    // ---- v1 keys, read for compatibility and folded into `background` by `migrate()`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper_override: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_background_color: Option<String>,

    /// The folder the profile was loaded from. Relative picture paths, like
    /// `{picture:logo.png}`, are found there, so a profile and its pictures can be copied
    /// together. It isn't saved: it's wherever the file is.
    #[serde(skip)]
    pub base_dir: Option<std::path::PathBuf>,
}

/// One line of the panel: a label, and a value that may contain `{Tokens}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Line {
    pub label: String,
    pub value: String,
    /// "Line" (default), "Separator" or "Spacer".
    #[serde(rename = "type", skip_serializing_if = "is_line_type")]
    pub kind: String,
    /// Show at most this many values for multi-value fields (IPs, disks...). 0 = all.
    #[serde(skip_serializing_if = "is_zero")]
    pub max_values: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<LineStyle>,
}

/// Per-line changes to the panel-wide text style. Every field is an `Option`: `None` (missing
/// from the JSON) means "use the panel's setting". `Option<T>` is Rust's version of Java's
/// `Optional<T>`, and replaces `null`, which Rust doesn't have.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LineStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// Value colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<String>,
    /// Left (label and value in columns), Center or Right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// Put a bullet (•) in front of the line, like a bulleted paragraph in BgInfo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<bool>,
}

/// What goes behind the panel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Background {
    /// "Wallpaper" (your current wallpaper), "Color" or "Image".
    pub mode: String,
    pub color: String,
    pub image: String,
    /// Fill, Fit, Stretch, Center, Tile (for mode "Image").
    pub image_position: String,
}

/// The inventory export: a CSV or JSON file with one row per computer (or per run).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Export {
    pub enabled: bool,
    /// File path; environment variables and UNC paths are allowed.
    pub path: String,
    /// "Csv" or "Json".
    pub format: String,
    /// "Append" (one row/line per run) or "Overwrite".
    pub mode: String,
}

// Helpers for `skip_serializing_if`: "leave this out of the saved file when...".
fn is_zero(v: &u32) -> bool {
    *v == 0
}
#[allow(clippy::ptr_arg)] // serde's skip_serializing_if passes &String
fn is_line_type(v: &String) -> bool {
    v.is_empty() || v.eq_ignore_ascii_case("line")
}

impl Default for Background {
    fn default() -> Self {
        Self {
            mode: "Wallpaper".into(),
            color: "#FF1F2A44".into(),
            image: String::new(),
            image_position: "Fill".into(),
        }
    }
}

impl Default for Export {
    fn default() -> Self {
        Self {
            enabled: false,
            path: String::new(),
            format: "Csv".into(),
            mode: "Append".into(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            position: "TopRight".into(),
            margin: 24.0,
            monitors: "All".into(),
            text_width_limit: 0.0,
            font: "Segoe UI".into(),
            font_size: 10.0,
            title_font_size: 20.0,
            title_color: "#FFFFFFFF".into(),
            title_align: "Left".into(),
            label_color: "#B4FFFFFF".into(),
            value_color: "#FFFFFFFF".into(),
            value_bold: true,
            text_shadow: true,
            panel_color: "#73000000".into(),
            panel_padding: 16.0,
            panel_corner_radius: 10.0,
            title: "{ComputerName}".into(),
            lines: default_lines(),
            hide_empty_lines: true,
            hide_virtual_adapters: true,
            background: Background::default(),
            refresh_minutes: 0,
            tray_icon: false,
            export: Export::default(),
            wallpaper_override: None,
            fallback_background_color: None,
            base_dir: None,
        }
    }
}

/// The lines a new config starts with.
pub fn default_lines() -> Vec<Line> {
    [
        ("User", "{Domain}\\{UserName}"),
        ("OS", "{OS} {OSVersion}"),
        ("Boot time", "{BootTime}"),
        ("Uptime", "{Uptime}"),
        ("IP address", "{IPv4}"),
        ("Gateway", "{Gateway}"),
        ("DNS", "{DNS}"),
        ("MAC", "{MAC}"),
        ("CPU", "{CPU}"),
        ("Memory", "{Memory}"),
        ("Disks", "{Disks}"),
        ("Model", "{Manufacturer} {Model}"),
        ("Serial", "{Serial}"),
        ("Logon server", "{LogonServer}"),
        ("Updated", "{Timestamp}"),
    ]
    .into_iter()
    .map(|(l, v)| Line {
        label: l.into(),
        value: v.into(),
        ..Default::default()
    })
    .collect()
}

impl Config {
    /// Reads a config from JSON text. Fails (with serde's description of the problem) only if
    /// the text isn't valid JSON or a value has the wrong type.
    pub fn from_json(text: &str) -> Result<Config, serde_json::Error> {
        // Tolerate a UTF-8 BOM (Notepad on older Windows writes one).
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut cfg: Config = serde_json::from_str(text)?;
        cfg.migrate(text);
        Ok(cfg)
    }

    /// The config as indented JSON, ready to save.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Moves the version-1 keys `wallpaperOverride` and `fallbackBackgroundColor` into the
    /// `background` section, unless the file already has one.
    fn migrate(&mut self, raw: &str) {
        let has_background = serde_json::from_str::<serde_json::Value>(raw)
            .ok()
            .and_then(|v| v.get("background").cloned())
            .is_some();
        if let Some(img) = self.wallpaper_override.take()
            && !img.trim().is_empty()
            && !has_background
        {
            self.background.mode = "Image".into();
            self.background.image = img;
            self.background.image_position = "Fill".into();
        }
        if let Some(c) = self.fallback_background_color.take()
            && !has_background
        {
            self.background.color = c;
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Turning text settings into enums
//
// These parsers never fail: anything they don't recognise gives the default. A typo in the
// config should give a sensible picture, not an error at logon.
// ------------------------------------------------------------------------------------------------

/// Horizontal alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

/// Vertical alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
}

/// Parses any of the 9 positions; case and separators ("top-right", "Top Right") are ignored.
pub fn parse_position(s: &str) -> (HAlign, VAlign) {
    let k: String = s
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    let v = if k.starts_with("top") {
        VAlign::Top
    } else if k.starts_with("bottom") {
        VAlign::Bottom
    } else if k.starts_with("center") || k.starts_with("middle") {
        VAlign::Center
    } else {
        VAlign::Top
    };
    let h = if k.ends_with("left") {
        HAlign::Left
    } else if k.ends_with("right") {
        HAlign::Right
    } else if k.ends_with("center") || k.ends_with("middle") {
        HAlign::Center
    } else {
        HAlign::Right
    };
    (h, v)
}

/// "Left", "Center" or "Right" (default Left).
pub fn parse_align(s: &str) -> HAlign {
    match s.trim().to_ascii_lowercase().as_str() {
        "center" | "centre" | "middle" => HAlign::Center,
        "right" => HAlign::Right,
        _ => HAlign::Left,
    }
}

/// How a picture is fitted to the screen. The names match Windows' own wallpaper settings:
/// Fill (cover, cropping edges), Fit (show all, with bars), Stretch (distort to fit), Center
/// (actual size), Tile (repeat), Span (one picture across all monitors).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)] // names match Windows' wallpaper styles
pub enum Fit {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

/// A fit name (default Fill).
pub fn parse_fit(s: &str) -> Fit {
    match s.trim().to_ascii_lowercase().as_str() {
        "center" | "centre" => Fit::Center,
        "tile" => Fit::Tile,
        "stretch" => Fit::Stretch,
        "fit" => Fit::Fit,
        "span" => Fit::Span,
        _ => Fit::Fill,
    }
}

/// A colour as (alpha, red, green, blue). Accepts `#RRGGBB`, `#AARRGGBB` (alpha first, as in
/// XAML; `00` is invisible, `FF` solid) and a few names. Anything else gives `fallback`.
pub fn parse_color(s: &str, fallback: (u8, u8, u8, u8)) -> (u8, u8, u8, u8) {
    let t = s.trim().trim_start_matches('#');
    // Two hex digits starting at position `i` as a number 0-255, or `None` if they aren't hex.
    let hex = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
    let parsed = if t.len() == 6 && t.is_ascii() {
        match (hex(0), hex(2), hex(4)) {
            (Some(r), Some(g), Some(b)) => Some((255, r, g, b)),
            _ => None,
        }
    } else if t.len() == 8 && t.is_ascii() {
        match (hex(0), hex(2), hex(4), hex(6)) {
            (Some(a), Some(r), Some(g), Some(b)) => Some((a, r, g, b)),
            _ => None,
        }
    } else {
        match t.to_ascii_lowercase().as_str() {
            "white" => Some((255, 255, 255, 255)),
            "black" => Some((255, 0, 0, 0)),
            "transparent" | "none" => Some((0, 0, 0, 0)),
            "red" => Some((255, 255, 0, 0)),
            "green" => Some((255, 0, 128, 0)),
            "blue" => Some((255, 0, 0, 255)),
            "yellow" => Some((255, 255, 255, 0)),
            "gray" | "grey" => Some((255, 128, 128, 128)),
            _ => None,
        }
    };
    parsed.unwrap_or(fallback)
}

// Unit tests, like JUnit tests: `cargo test` runs every `#[test]` function. `#[cfg(test)]` means
// this module is only compiled for testing.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_config_still_loads() {
        let v1 = r##"{"position":"BottomLeft","fontSize":9,"lines":[{"label":"IP","value":"{IPv4}"}],
                     "wallpaperOverride":"C:\\corp.jpg","fallbackBackgroundColor":"#FF000000"}"##;
        let c = Config::from_json(v1).unwrap();
        assert_eq!(c.position, "BottomLeft");
        assert_eq!(c.font_size, 9.0);
        assert_eq!(c.font, "Segoe UI"); // default kept
        assert_eq!(c.lines.len(), 1);
        assert_eq!(c.background.mode, "Image");
        assert_eq!(c.background.image, "C:\\corp.jpg");
        assert_eq!(c.background.color, "#FF000000");
        assert!(c.wallpaper_override.is_none());
    }

    #[test]
    fn explicit_background_wins_over_v1_keys() {
        let j =
            r##"{"wallpaperOverride":"x.jpg","background":{"mode":"Color","color":"#FF112233"}}"##;
        let c = Config::from_json(j).unwrap();
        assert_eq!(c.background.mode, "Color");
        assert_eq!(c.background.color, "#FF112233");
        assert_eq!(c.background.image_position, "Fill");
    }

    #[test]
    fn bom_and_roundtrip() {
        let c = Config::default();
        let j = format!("\u{feff}{}", c.to_json());
        assert_eq!(Config::from_json(&j).unwrap(), c);
        assert!(!c.to_json().contains("wallpaperOverride"));
        assert!(!c.to_json().contains("\"type\""));
    }

    #[test]
    fn per_line_style_parses() {
        let j = r##"{"lines":[{"label":"A","value":"b","type":"Separator","maxValues":2,
                    "style":{"bold":false,"fontSize":14,"align":"Right","color":"#FFFF0000"}}]}"##;
        let c = Config::from_json(j).unwrap();
        let l = &c.lines[0];
        assert_eq!(l.kind, "Separator");
        assert_eq!(l.max_values, 2);
        let s = l.style.as_ref().unwrap();
        assert_eq!(s.bold, Some(false));
        assert_eq!(s.font_size, Some(14.0));
        assert_eq!(parse_align(s.align.as_deref().unwrap()), HAlign::Right);
    }

    #[test]
    fn positions() {
        use HAlign::{Left, Right};
        use VAlign::{Bottom, Top};
        let cases = [
            ("TopLeft", (Left, Top)),
            ("TopCenter", (HAlign::Center, Top)),
            ("top-right", (Right, Top)),
            ("CenterLeft", (Left, VAlign::Center)),
            ("Center", (HAlign::Center, VAlign::Center)),
            ("Center Right", (Right, VAlign::Center)),
            ("BottomLeft", (Left, Bottom)),
            ("bottomcenter", (HAlign::Center, Bottom)),
            ("BottomRight", (Right, Bottom)),
            ("nonsense", (Right, Top)),
        ];
        for (s, want) in cases {
            assert_eq!(parse_position(s), want, "{s}");
        }
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#73000000", (1, 1, 1, 1)), (0x73, 0, 0, 0));
        assert_eq!(parse_color("FF8800", (1, 1, 1, 1)), (255, 0xFF, 0x88, 0));
        assert_eq!(parse_color("white", (1, 1, 1, 1)), (255, 255, 255, 255));
        assert_eq!(parse_color("#zz", (1, 2, 3, 4)), (1, 2, 3, 4));
        assert_eq!(parse_color("#ÿÿÿ", (1, 2, 3, 4)), (1, 2, 3, 4));
    }
}
