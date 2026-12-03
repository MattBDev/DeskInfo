//! `{Token}` expansion. Platform-neutral: values come from a `Source` (the real one is in sysinfo.rs).
//!
//! Syntax:
//!   {Name}          built-in field, e.g. {ComputerName}
//!   {kind:arg}      custom field, e.g. {env:PATH}, {reg:HKLM\...}, {wmiq:SELECT ...}
//!   {{ and }}       literal braces

pub trait Source {
    /// Returns the value of a token (without braces), or `None` if the token is unknown.
    fn get(&mut self, token: &str) -> Option<String>;
}

enum Piece<'a> {
    Text(&'a str),
    Literal(char),
    Token(&'a str),
}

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

/// Expands a template. Returns "" when the template contains tokens and every one of them is empty,
/// so lines like "Domain: {DnsDomain}" can be hidden on machines where it doesn't apply.
pub fn expand(template: &str, src: &mut dyn Source) -> String {
    let mut out = String::new();
    let (mut any_token, mut any_value) = (false, false);
    for p in parse(template) {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Literal(c) => out.push(c),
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
