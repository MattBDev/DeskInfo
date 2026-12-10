//! # Filling in `{Tokens}`
//!
//! A line's value is a *template*: text with tokens in braces, like `{OS} {OSVersion}`.
//! [`expand`] replaces each token with its value.
//!
//! ```text
//! {Name}          a built-in token, like {ComputerName}
//! {kind:arg}      a custom token, like {env:PATH}, {reg:HKLM\...}, {wmiq:SELECT ...}
//! {picture:path}  a picture, drawn where the token is (see [`PictureRef`])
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
/// The settings app uses this to edit a picture's width or path.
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

/// A piece of expanded text: plain text, or a picture.
#[derive(Debug, PartialEq)]
pub enum Segment<'a> {
    Text(&'a str),
    Picture(PictureRef),
}

/// Splits expanded text into text and pictures, in order.
pub fn segments(text: &str) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(PICTURE_START) {
        let after = &rest[start + PICTURE_START.len_utf8()..];
        let Some(end) = after.find(PICTURE_END) else {
            break;
        };
        if start > 0 {
            out.push(Segment::Text(&rest[..start]));
        }
        out.push(Segment::Picture(PictureRef::parse(&after[..end])));
        rest = &after[end + PICTURE_END.len_utf8()..];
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

/// Expanded text with the pictures taken out, for text-only outputs (the inventory file, the
/// info window).
pub fn strip_pictures(text: &str) -> String {
    let joined: String = segments(text)
        .into_iter()
        .filter_map(|s| match s {
            Segment::Text(t) => Some(t),
            Segment::Picture(_) => None,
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
    tidy(&out)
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
        .filter(|l| !l.is_empty())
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
