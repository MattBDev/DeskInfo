//! # Filling in `{Tokens}`
//!
//! A line's value is a *template*: text with tokens in braces, like `{OS} {OSVersion}`.
//! [`expand`] replaces each token with its value.
//!
//! ```text
//! {Name}          a built-in token, like {ComputerName}
//! {kind:arg}      a custom token, like {env:PATH}, {reg:HKLM\...}, {wmiq:SELECT ...}
//! {picture:path}  a picture, drawn where the token is (see [`PictureRef`])
//! {style:b|i|u|font=Consolas|size=14|color=#FFFF0000} ... {/style}
//!                 text drawn in a different style (see [`SpanStyle`]); spans can nest
//! {{ and }}       a literal { or }
//! ```
//!
//! This file knows nothing about Windows. It gets values from a [`Source`], a *trait*: Rust's
//! version of a Java interface. The real source is `sysinfo::SysInfo`; the tests below use a
//! small fake one. That's why these tests run on any computer.
//!
//! The work happens in two steps: [`parse`] splits the template into [`Piece`]s, then
//! [`expand`] turns each piece into text.

/// Marks where a picture starts and ends in expanded text: `START path|options END`. These are
/// "private use" characters, which Unicode leaves for programs to use internally, so they never
/// turn up in system information. The renderer draws the picture in their place.
pub const PICTURE_START: char = '\u{E000}';
pub const PICTURE_END: char = '\u{E001}';
/// Mark a styled span in expanded text: `STYLE_START options STYLE_OPTIONS_END text STYLE_END`.
/// Same idea as the picture markers.
pub const STYLE_START: char = '\u{E002}';
pub const STYLE_OPTIONS_END: char = '\u{E003}';
pub const STYLE_END: char = '\u{E004}';

/// A `{style:...}` token: formatting for the text up to the matching `{/style}`. Options are
/// separated by `|`, like a picture's. Anything not given keeps the line's own style.
///
/// ```text
/// b  i  u            bold, italic, underline on
/// b=0  i=0  u=0      ...and off (for part of a bold value, say)
/// font=Consolas      font family
/// size=14            size in points
/// color=#FFFF0000    colour, as in the config (#AARRGGBB, #RRGGBB or a name)
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpanStyle {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub font: Option<String>,
    pub size: Option<f32>,
    pub color: Option<String>,
}

impl SpanStyle {
    /// Reads the part after `style:`.
    pub fn parse(arg: &str) -> SpanStyle {
        let mut style = SpanStyle::default();
        for option in arg.split('|') {
            let option = option.trim();
            let (key, value) = match option.split_once('=') {
                Some((k, v)) => (k.trim().to_ascii_lowercase(), Some(v.trim())),
                None => (option.to_ascii_lowercase(), None),
            };
            let on = value.is_none_or(|v| !matches!(v, "0" | "false" | "off" | "no"));
            match key.as_str() {
                "b" | "bold" => style.bold = Some(on),
                "i" | "italic" => style.italic = Some(on),
                "u" | "underline" => style.underline = Some(on),
                "font" => style.font = value.filter(|v| !v.is_empty()).map(str::to_string),
                "size" => {
                    style.size = value
                        .and_then(|v| v.parse::<f32>().ok())
                        .filter(|v| *v > 0.0)
                }
                "color" => style.color = value.filter(|v| !v.is_empty()).map(str::to_string),
                _ => {}
            }
        }
        style
    }

    /// Writes it back as a token's argument (the part after `style:`).
    #[allow(dead_code)] // used by the tests; the settings window writes these itself
    pub fn to_arg(&self) -> String {
        let flag = |name: &str, v: Option<bool>| match v {
            Some(true) => Some(name.to_string()),
            Some(false) => Some(format!("{name}=0")),
            None => None,
        };
        [
            flag("b", self.bold),
            flag("i", self.italic),
            flag("u", self.underline),
            self.font.as_ref().map(|f| format!("font={f}")),
            self.size.map(|s| format!("size={s}")),
            self.color.as_ref().map(|c| format!("color={c}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("|")
    }
}

/// A `{picture:...}` token: `{picture:logo.png}`, `{picture:logo.png|width=120|transparent}`.
/// `|` separates the options because Windows paths can't contain it.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureRef {
    /// As written: absolute, relative to the profile's folder, or with `%VARIABLES%`.
    pub path: String,
    /// Width in pixels at 100 % scaling. 0 = the picture's own size.
    pub width: f32,
    /// Make the colour of the top-left pixel see-through, for logos saved without transparency.
    pub transparent: bool,
}

impl PictureRef {
    /// Reads the part after `picture:`.
    pub fn parse(arg: &str) -> PictureRef {
        let mut parts = arg.split('|');
        let mut picture = PictureRef {
            path: parts.next().unwrap_or("").trim().to_string(),
            width: 0.0,
            transparent: false,
        };
        for option in parts {
            let option = option.trim();
            if option.eq_ignore_ascii_case("transparent") {
                picture.transparent = true;
            } else if let Some((key, value)) = option.split_once('=')
                && key.trim().eq_ignore_ascii_case("width")
            {
                picture.width = value.trim().parse::<f32>().unwrap_or(0.0).max(0.0);
            }
        }
        picture
    }

    /// Writes it back as a token's argument (the part after `picture:`).
    pub fn to_arg(&self) -> String {
        let mut arg = self.path.clone();
        if self.width > 0.0 {
            arg.push_str(&format!("|width={}", self.width));
        }
        if self.transparent {
            arg.push_str("|transparent");
        }
        arg
    }
}

/// Changes the `{picture:...}` tokens in a template (not yet expanded) with `change`, which
/// gets each picture's number (0, 1, ...) and the picture. The rest of the text is untouched.
/// Not used by the program itself (the settings window has its own C# version in
/// `settings/Text/Markup.cs`); kept, with its tests, as the reference for the token format.
#[allow(dead_code)]
pub fn map_pictures(template: &str, mut change: impl FnMut(usize, &mut PictureRef)) -> String {
    let mut out = String::new();
    let mut index = 0;
    for piece in parse(template) {
        match piece {
            Piece::Token(t) if t.starts_with("picture:") => {
                let mut picture = PictureRef::parse(&t["picture:".len()..]);
                change(index, &mut picture);
                index += 1;
                out.push_str(&format!("{{picture:{}}}", picture.to_arg()));
            }
            Piece::Token(t) => out.push_str(&format!("{{{t}}}")),
            Piece::Text(t) => out.push_str(t),
            Piece::Literal(c) => {
                out.push(c);
                out.push(c);
            }
        }
    }
    out
}

/// The pictures in a template (not yet expanded), in order.
#[allow(dead_code)]
pub fn pictures_in(template: &str) -> Vec<PictureRef> {
    let mut found = Vec::new();
    map_pictures(template, |_, p| found.push(p.clone()));
    found
}

/// A piece of expanded text: plain text, a picture, or the start or end of a styled span.
#[derive(Debug, PartialEq)]
pub enum Segment<'a> {
    Text(&'a str),
    Picture(PictureRef),
    StyleStart(SpanStyle),
    StyleEnd,
}

/// Splits expanded text into text, pictures and style marks, in order.
pub fn segments(text: &str) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find([PICTURE_START, STYLE_START, STYLE_END]) {
        if start > 0 {
            out.push(Segment::Text(&rest[..start]));
        }
        let mark = rest[start..].chars().next().unwrap_or(STYLE_END);
        let after = &rest[start + mark.len_utf8()..];
        if mark == STYLE_END {
            out.push(Segment::StyleEnd);
            rest = after;
            continue;
        }
        let close = if mark == PICTURE_START {
            PICTURE_END
        } else {
            STYLE_OPTIONS_END
        };
        let Some(end) = after.find(close) else {
            rest = after;
            break;
        };
        out.push(if mark == PICTURE_START {
            Segment::Picture(PictureRef::parse(&after[..end]))
        } else {
            Segment::StyleStart(SpanStyle::parse(&after[..end]))
        });
        rest = &after[end + close.len_utf8()..];
    }
    if !rest.is_empty() {
        out.push(Segment::Text(rest));
    }
    out
}

/// Does expanded text hold a picture?
pub fn has_pictures(text: &str) -> bool {
    text.contains(PICTURE_START)
}

/// Expanded text with the pictures and style marks taken out, for text-only outputs (the
/// inventory file, the info window).
pub fn strip_pictures(text: &str) -> String {
    let joined: String = segments(text)
        .into_iter()
        .filter_map(|s| match s {
            Segment::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    joined.trim().to_string()
}

/// Anything that can look up token values.
pub trait Source {
    /// Returns the value of a token (without braces), or `None` if the token is unknown.
    fn get(&mut self, token: &str) -> Option<String>;
}

/// One part of a template.
///
/// `&'a str` is a *string slice*: a view into part of the template's text, not a copy (like a
/// Java `substring` that shares the original's memory). The `'a` says the piece can't outlive the
/// template it points into; the compiler checks this.
enum Piece<'a> {
    /// Plain text, copied as it is.
    Text(&'a str),
    /// `{{` or `}}`: a single brace.
    Literal(char),
    /// The text between `{` and `}`, like `OS` or `env:PATH`.
    Token(&'a str),
}

/// Splits a template into pieces.
///
/// It walks the text one byte at a time with an index `i`, and `start` marks where the current
/// run of plain text began. (Looking at bytes is safe here because `{`, `}` and `:` are single
/// bytes in UTF-8, and never appear inside a multi-byte character.) A `{` that doesn't start a
/// valid token is kept as plain text.
fn parse(template: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let b = template.as_bytes();
    let (mut i, mut start) = (0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'{' if b.get(i + 1) == Some(&b'{') => {
                if start < i {
                    out.push(Piece::Text(&template[start..i]));
                }
                out.push(Piece::Literal('{'));
                i += 2;
                start = i;
            }
            b'}' if b.get(i + 1) == Some(&b'}') => {
                if start < i {
                    out.push(Piece::Text(&template[start..i]));
                }
                out.push(Piece::Literal('}'));
                i += 2;
                start = i;
            }
            // `{/style}` ends a styled span; `/` isn't allowed in other token names.
            b'{' if template[i + 1..].starts_with("/style}") => {
                if start < i {
                    out.push(Piece::Text(&template[start..i]));
                }
                out.push(Piece::Token("/style"));
                i += "{/style}".len();
                start = i;
            }
            b'{' => {
                // Token name: letters/digits/_ then optionally ":" and anything up to the next "}".
                let rest = &template[i + 1..];
                let name_len = rest
                    .bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    .count();
                let end = if name_len > 0 && rest.as_bytes().get(name_len) == Some(&b'}') {
                    Some(name_len)
                } else if name_len > 0 && rest.as_bytes().get(name_len) == Some(&b':') {
                    rest[name_len + 1..]
                        .find('}')
                        .filter(|p| *p > 0)
                        .map(|p| name_len + 1 + p)
                } else {
                    None
                };
                match end {
                    Some(e) => {
                        if start < i {
                            out.push(Piece::Text(&template[start..i]));
                        }
                        out.push(Piece::Token(&rest[..e]));
                        i += e + 2;
                        start = i;
                    }
                    None => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    if start < b.len() {
        out.push(Piece::Text(&template[start..]));
    }
    out
}

#[allow(dead_code)]
/// All token names used in a template (for e.g. pre-fetching or validation).
pub fn tokens(template: &str) -> Vec<String> {
    parse(template)
        .into_iter()
        .filter_map(|p| {
            if let Piece::Token(t) = p {
                Some(t.to_string())
            } else {
                None
            }
        })
        .collect()
}

/// Fills in every token. A token the source doesn't know stays visible as `{Name}`, so a typo
/// is easy to spot.
///
/// Returns "" when the template has tokens and every one of them is empty, so a line like
/// "Domain: {DnsDomain}" can be hidden on a PC that isn't in a domain.
pub fn expand(template: &str, src: &mut dyn Source) -> String {
    let mut out = String::new();
    let (mut any_token, mut any_value) = (false, false);
    for p in parse(template) {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Literal(c) => out.push(c),
            Piece::Token(t) if t.starts_with("picture:") => {
                // A picture is content, so a line with only a picture isn't "empty".
                any_value = true;
                out.push(PICTURE_START);
                out.push_str(&t["picture:".len()..]);
                out.push(PICTURE_END);
            }
            // Styles are neither a field nor a value: a line of styled fields that are all
            // empty is still hidden.
            Piece::Token(t) if t.starts_with("style:") => {
                out.push(STYLE_START);
                out.push_str(&t["style:".len()..]);
                out.push(STYLE_OPTIONS_END);
            }
            Piece::Token("/style") => out.push(STYLE_END),
            Piece::Token(t) => {
                any_token = true;
                match src.get(t) {
                    Some(v) => {
                        if !v.trim().is_empty() {
                            any_value = true;
                        }
                        out.push_str(&v);
                    }
                    None => {
                        // Unknown: leave it visible so a typo is obvious.
                        any_value = true;
                        out.push('{');
                        out.push_str(t);
                        out.push('}');
                    }
                }
            }
        }
    }
    if any_token && !any_value {
        return String::new();
    }
    tidy(&split_styles_at_line_breaks(&out))
}

/// The renderer draws each line of a value on its own, so a span that covers a line break (a
/// styled field with several values, say) is closed before the break and opened again after
/// it. Unclosed spans are closed at the end, and stray ends are dropped.
fn split_styles_at_line_breaks(text: &str) -> String {
    if !text.contains(STYLE_START) && !text.contains(STYLE_END) {
        return text.to_string();
    }
    let mut out = String::new();
    let mut open: Vec<String> = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            STYLE_START => {
                let options: String = chars
                    .by_ref()
                    .take_while(|c| *c != STYLE_OPTIONS_END)
                    .collect();
                out.push(STYLE_START);
                out.push_str(&options);
                out.push(STYLE_OPTIONS_END);
                open.push(options);
            }
            STYLE_END => {
                if open.pop().is_some() {
                    out.push(STYLE_END);
                }
            }
            '\n' => {
                out.extend(std::iter::repeat_n(STYLE_END, open.len()));
                out.push('\n');
                for options in &open {
                    out.push(STYLE_START);
                    out.push_str(options);
                    out.push(STYLE_OPTIONS_END);
                }
            }
            c => out.push(c),
        }
    }
    out.extend(std::iter::repeat_n(STYLE_END, open.len()));
    out
}

/// Is there anything to see in a line of expanded text: text or a picture, not only style marks?
fn is_visible(line: &str) -> bool {
    segments(line).iter().any(|s| match s {
        Segment::Text(t) => !t.trim().is_empty(),
        Segment::Picture(_) => true,
        _ => false,
    })
}

/// Cleans up leftovers of empty tokens: "\user" when there's no domain, trailing spaces, blank lines.
fn tidy(s: &str) -> String {
    let lines: Vec<String> = s
        .replace("\r\n", "\n")
        .split('\n')
        .map(|l| {
            let l = l.trim_end();
            let t = l.trim_start();
            // A single leading backslash (not a UNC "\\server") is a separator whose left side was empty.
            let t = if t.starts_with('\\') && !t.starts_with("\\\\") {
                t[1..].trim_start()
            } else {
                t
            };
            t.to_string()
        })
        .filter(|l| is_visible(l))
        .collect();
    lines.join("\n")
}

/// Keeps at most `max` lines of a multi-value field (0 = all).
pub fn limit_values(v: &str, max: u32) -> String {
    if max == 0 {
        return v.to_string();
    }
    v.split('\n')
        .take(max as usize)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake(HashMap<&'static str, &'static str>, Vec<String>);
    impl Source for Fake {
        fn get(&mut self, t: &str) -> Option<String> {
            self.1.push(t.to_string());
            if t.contains(':') {
                return Some(format!("<{t}>"));
            }
            self.0.get(t).map(|s| s.to_string())
        }
    }
    fn src() -> Fake {
        Fake(
            HashMap::from([
                ("ComputerName", "PC1"),
                ("Domain", ""),
                ("UserName", "matt"),
                ("IPv4", "10.0.0.2 (Ethernet)\n192.168.1.5 (Wi-Fi)"),
                ("Empty", ""),
            ]),
            vec![],
        )
    }

    #[test]
    fn pictures() {
        let mut s = src();
        let text = expand(
            r"{picture:C:\logo.png|width=120|transparent} {ComputerName}",
            &mut s,
        );
        // Pictures aren't looked up in the source.
        assert_eq!(s.1, ["ComputerName"]);
        assert_eq!(
            segments(&text),
            [
                Segment::Picture(PictureRef {
                    path: r"C:\logo.png".into(),
                    width: 120.0,
                    transparent: true,
                }),
                Segment::Text(" PC1"),
            ]
        );
        assert_eq!(strip_pictures(&text), "PC1");
        // A line with a picture and an empty field isn't hidden.
        assert!(has_pictures(&expand("{picture:a.png}{Empty}", &mut src())));
        assert_eq!(PictureRef::parse("a.png|width=x").width, 0.0);
        assert_eq!(
            PictureRef::parse("a.png| WIDTH = 50 ").to_arg(),
            "a.png|width=50"
        );
    }

    #[test]
    fn changing_pictures() {
        let template = "{{x}} {picture:a.png} {OS} {picture:C:\\b.png|width=10}";
        let changed = map_pictures(template, |i, p| {
            if i == 1 {
                p.width = 20.0;
                p.transparent = true;
            }
        });
        assert_eq!(
            changed,
            "{{x}} {picture:a.png} {OS} {picture:C:\\b.png|width=20|transparent}"
        );
        let paths: Vec<String> = pictures_in(template).into_iter().map(|p| p.path).collect();
        assert_eq!(paths, ["a.png", "C:\\b.png"]);
        // Text with no pictures comes back the same.
        assert_eq!(map_pictures("{{a}} {b:c} d", |_, _| {}), "{{a}} {b:c} d");
    }

    #[test]
    fn styles() {
        let text = expand(
            "{style:b|color=#FFFF0000}Host{/style} {style:i|font=Consolas|size=12}{ComputerName}{/style}",
            &mut src(),
        );
        assert_eq!(
            segments(&text),
            [
                Segment::StyleStart(SpanStyle {
                    bold: Some(true),
                    color: Some("#FFFF0000".into()),
                    ..Default::default()
                }),
                Segment::Text("Host"),
                Segment::StyleEnd,
                Segment::Text(" "),
                Segment::StyleStart(SpanStyle {
                    italic: Some(true),
                    font: Some("Consolas".into()),
                    size: Some(12.0),
                    ..Default::default()
                }),
                Segment::Text("PC1"),
                Segment::StyleEnd,
            ]
        );
        assert_eq!(strip_pictures(&text), "Host PC1");
        // Styles don't count as values: an all-empty line is still hidden.
        assert_eq!(expand("{style:b}{Empty}{/style}", &mut src()), "");
        // A span over a multi-value field is split at the line break.
        let multi = expand("{style:u}{IPv4}{/style}", &mut src());
        let lines: Vec<&str> = multi.split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .all(|l| l.starts_with(STYLE_START) && l.ends_with(STYLE_END))
        );
        assert_eq!(strip_pictures(lines[1]), "192.168.1.5 (Wi-Fi)");
        // Off switches, round trip, and the `{/style}` token survives map_pictures.
        let s = SpanStyle::parse("b=0| I |u=off|size=x|font=");
        assert_eq!(
            (s.bold, s.italic, s.underline, s.size, s.font.clone()),
            (Some(false), Some(true), Some(false), None, None)
        );
        assert_eq!(SpanStyle::parse(&s.to_arg()), s);
        let t = "{style:b}a{/style} {picture:x.png}";
        assert_eq!(map_pictures(t, |_, _| {}), t);
    }

    #[test]
    fn basic() {
        assert_eq!(expand("Host {ComputerName}!", &mut src()), "Host PC1!");
    }

    #[test]
    fn empty_domain_tidied() {
        assert_eq!(expand("{Domain}\\{UserName}", &mut src()), "matt");
    }

    #[test]
    fn all_empty_hides_line() {
        assert_eq!(expand("Domain: {Empty}", &mut src()), "");
        assert_eq!(expand("plain text", &mut src()), "plain text");
    }

    #[test]
    fn unknown_token_stays_visible() {
        assert_eq!(expand("{Nope}", &mut src()), "{Nope}");
    }

    #[test]
    fn custom_tokens_keep_their_argument() {
        let mut s = src();
        let r = expand(
            r"{wmiq:root\cimv2|SELECT Name FROM Win32_Process WHERE Name='x'}",
            &mut s,
        );
        assert_eq!(
            r,
            r"<wmiq:root\cimv2|SELECT Name FROM Win32_Process WHERE Name='x'>"
        );
        assert_eq!(
            expand(r"{reg:HKLM\SOFTWARE\X\Y}", &mut src()),
            r"<reg:HKLM\SOFTWARE\X\Y>"
        );
    }

    #[test]
    fn braces_and_malformed() {
        assert_eq!(
            expand("{{literal}} {ComputerName}", &mut src()),
            "{literal} PC1"
        );
        assert_eq!(
            expand("a { b } {} {:x} {Computer", &mut src()),
            "a { b } {} {:x} {Computer"
        );
    }

    #[test]
    fn multiline_and_limit() {
        let v = expand("{IPv4}", &mut src());
        assert_eq!(v.lines().count(), 2);
        assert_eq!(limit_values(&v, 1), "10.0.0.2 (Ethernet)");
        assert_eq!(limit_values(&v, 0), v);
    }

    #[test]
    fn unc_is_not_stripped() {
        assert_eq!(
            expand(r"\\server\share {ComputerName}", &mut src()),
            r"\\server\share PC1"
        );
    }

    #[test]
    fn token_list() {
        assert_eq!(
            tokens("{A} x {env:PATH} {{B}}"),
            vec!["A".to_string(), "env:PATH".to_string()]
        );
    }
}
