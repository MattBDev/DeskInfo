//! # Reading BgInfo `.bgi` files
//!
//! The full format, setting by setting, is in `docs/bgi-format.md`.
//!
//! BgInfo saves its settings in a `.bgi` file. The format isn't documented, but it turns out to
//! be a straight copy of BgInfo's registry settings, one value after another. Every value is a
//! **record**:
//!
//! ```text
//! 0B 00 00 00              name length: 11 (a 4-byte little-endian number)
//! 42 61 63 6B ... 64 00    name: "Background" plus a 0 byte, in the Windows-1252 code page
//! 04 00 00 00              type: 4 = a number (REG_DWORD), 1 = text (REG_SZ)
//! 04 00 00 00              data length: 4
//! 00 00 00 00              data: the number 0
//! ```
//!
//! Two special types mark the start and end of a group, like a folder in the registry. The only
//! group BgInfo writes is `UserFields`, which holds the custom fields.
//!
//! The text BgInfo draws is stored as **RTF** (Rich Text Format, the format WordPad uses) in the
//! `RTF` record, with fields written as `<Field Name>`. So converting a `.bgi` file has three
//! steps:
//!
//! 1. [`read_records`]: split the bytes into named values.
//! 2. [`parse_rtf`]: turn the RTF into paragraphs of styled text.
//! 3. [`convert`]: build a DeskInfo [`Config`]: one line per paragraph, `<Field>` becomes
//!    `{Token}`, and fonts and colours become settings.
//!
//! Anything that can't be converted is listed in [`Import::notes`] so the user can fix it by
//! hand. The file itself is never changed.
//!
//! New ideas here: reading binary data with a cursor ([`Reader`]), code pages (see
//! [the text-encoding guide](../../docs/guide/text-encoding.md)), and a small hand-written parser
//! that walks through text one character at a time. The guide's side trip
//! [Reading a file format nobody documented](../../docs/guide/bgi-import.md) walks through
//! this file step by step.

use crate::config::{Config, Line, LineStyle};
use crate::picture;
use std::path::Path;

/// The result of converting a `.bgi` file.
pub struct Import {
    pub config: Config,
    /// Plain-language notes about settings that couldn't be converted.
    pub notes: Vec<String>,
    /// Pictures from the layout, as (file name, file bytes). The lines refer to them as
    /// `{picture:file name}`; [`save_pictures`] writes them to disk.
    pub pictures: Vec<(String, Vec<u8>)>,
}

/// Does this path look like a BgInfo file (by its extension)?
pub fn is_bgi(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("bgi"))
}

/// Converts the bytes of a `.bgi` file into a DeskInfo config. Fails only if the bytes aren't a
/// BgInfo file at all.
pub fn import(bytes: &[u8]) -> Result<Import, String> {
    Ok(convert(&read_records(bytes)?))
}

// ---------------------------------------------------------------------------------------------
// Step 1: records
// ---------------------------------------------------------------------------------------------

/// Registry value types used in `.bgi` files.
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
/// BgInfo's own markers for "a group starts here" and "the group ends here".
const GROUP_START: u32 = 0x8000_8000;
const GROUP_END: u32 = 0x8000_8001;

const NOT_BGI: &str = "This doesn't look like a BgInfo .bgi file.";

/// One value from the file.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(u32),
    Text(String),
    Other,
}

/// Everything read from a `.bgi` file, before converting.
#[derive(Debug, Default)]
struct BgiFile {
    /// The top-level values, by name ("Background", "RTF", "Wallpaper"...).
    values: Vec<(String, Value)>,
    /// The custom fields: (name, definition). The definition starts with a type digit.
    user_fields: Vec<(String, String)>,
}

impl BgiFile {
    fn get(&self, name: &str) -> Option<&Value> {
        self.values
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }

    fn number(&self, name: &str) -> Option<u32> {
        match self.get(name) {
            Some(Value::Number(n)) => Some(*n),
            _ => None,
        }
    }

    fn text(&self, name: &str) -> &str {
        match self.get(name) {
            Some(Value::Text(t)) => t,
            _ => "",
        }
    }
}

/// A cursor over a byte slice: each call reads the next piece and moves forward, like Java's
/// `ByteBuffer` or Python's `io.BytesIO`. Reading past the end gives an error instead of a crash.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    /// The next `n` bytes.
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).ok_or(NOT_BGI)?;
        let slice = self.bytes.get(self.at..end).ok_or(NOT_BGI)?;
        self.at = end;
        Ok(slice)
    }

    /// The next 4 bytes as a little-endian number (lowest byte first, as on every Windows PC).
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A length, then that many bytes.
    fn sized(&mut self) -> Result<&'a [u8], String> {
        let n = self.u32()? as usize;
        self.take(n)
    }
}

/// Step 1: splits the file into records.
fn read_records(bytes: &[u8]) -> Result<BgiFile, String> {
    let mut reader = Reader { bytes, at: 0 };
    let mut file = BgiFile::default();
    let mut group: Option<String> = None;
    while !reader.done() {
        let name = decode_ansi(reader.sized()?);
        let kind = reader.u32()?;
        let data = reader.sized()?;
        match kind {
            GROUP_START => group = Some(name),
            GROUP_END => group = None,
            _ => {
                let value = match kind {
                    REG_DWORD if data.len() == 4 => {
                        Value::Number(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
                    }
                    REG_SZ | REG_EXPAND_SZ => Value::Text(decode_ansi(data)),
                    _ => Value::Other,
                };
                match (&group, value) {
                    (None, value) => file.values.push((name, value)),
                    (Some(g), Value::Text(t)) if g.eq_ignore_ascii_case("UserFields") => {
                        file.user_fields.push((name, t))
                    }
                    _ => {} // a group we don't know about
                }
            }
        }
    }
    if file.get("RTF").is_none() {
        return Err(NOT_BGI.into());
    }
    Ok(file)
}

/// Bytes 0x80-0x9F in the Windows-1252 code page. Bytes below 0x80 are ASCII, and bytes from
/// 0xA0 up have the same number as their Unicode code point, so only this range needs a table.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// One Windows-1252 byte as a Unicode character.
fn cp1252(byte: u8) -> char {
    match byte {
        0x80..=0x9F => CP1252_HIGH[(byte - 0x80) as usize],
        _ => byte as char,
    }
}

/// Windows-1252 text that ends at the first 0 byte (a C string), as a Rust `String`.
fn decode_ansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| cp1252(*b))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Step 2: RTF
// ---------------------------------------------------------------------------------------------
//
// RTF looks like this:
//
//     {\rtf1\ansi{\fonttbl{\f0\fnil Arial;}}{\colortbl ;\red255\green255\blue255;}
//     \cf1\b\fs20 Boot Time:\tab <Boot Time>\par}
//
// - `{` and `}` start and end a group. Formatting set inside a group ends with the group.
// - `\word` or `\word123` is a control word: `\b` bold, `\fs20` size 10 pt (in half points),
//   `\cf1` colour 1 from the colour table, `\tab` a tab, `\par` end of paragraph.
// - `\'e9` is one byte in hex (é in Windows-1252), and `\u233` is a Unicode code point.
// - Everything else is text.
//
// We only need the text, the paragraphs, and the font, size, colour and bold/italic/underline
// of each piece of text. Every other control word is ignored.

/// How a piece of text looks.
#[derive(Debug, Clone, PartialEq)]
struct RunStyle {
    bold: bool,
    italic: bool,
    underline: bool,
    /// In half points, as RTF stores it: 20 = 10 pt.
    half_points: i32,
    /// Index into the colour table (0 = automatic).
    color: i32,
    /// Font number from the font table.
    font: i32,
}

impl Default for RunStyle {
    fn default() -> Self {
        // RTF's defaults: 12 pt, automatic colour, font 0.
        Self {
            bold: false,
            italic: false,
            underline: false,
            half_points: 24,
            color: 0,
            font: 0,
        }
    }
}

/// A piece of text that all has the same style.
#[derive(Debug, Clone)]
struct Run {
    text: String,
    style: RunStyle,
}

/// The place of a picture in the text. Each picture leaves this one character in its
/// paragraph (Unicode's "object replacement character", made for exactly this), and the
/// pictures themselves are kept in [`RtfDocument::pictures`] in the same order.
const PICTURE_MARK: char = '\u{FFFC}';

/// A picture as the RTF stores it: its format word, its displayed width and its bytes.
#[derive(Debug, Default, Clone)]
struct RtfPicture {
    /// "pngblip", "jpegblip", "wmetafile", "dibitmap"...
    format: String,
    /// `\picwgoal`: the width it's shown at, in twips (1/1440 inch).
    goal_width: i32,
    data: Vec<u8>,
    /// Half a byte waiting for its other half, while reading the hex digits.
    high_nibble: Option<u8>,
}

#[derive(Debug, Default)]
struct RtfDocument {
    paragraphs: Vec<Vec<Run>>,
    /// Each paragraph's alignment ("Left", "Center" or "Right"), in the same order.
    alignments: Vec<&'static str>,
    /// Whether each paragraph is a bulleted list item, in the same order.
    bullets: Vec<bool>,
    /// Every picture, in the order of the [`PICTURE_MARK`]s in the text.
    pictures: Vec<RtfPicture>,
    /// (font number, font name).
    fonts: Vec<(i32, String)>,
    /// The colour table. `None` is "automatic" (RTF's default text colour).
    colors: Vec<Option<(u8, u8, u8)>>,
}

/// Where the text we're reading should go.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Destination {
    Text,
    FontTable,
    ColorTable,
    /// Inside `{\pict ...}`: hex digits of picture data.
    Picture,
    /// `{\pntext ...}`: the bullet or number in front of a list item.
    ListText,
    Ignore,
}

/// What each `{ }` group remembers. Leaving the group restores the outer group's copy, the same
/// way a method's local variables disappear when it returns.
#[derive(Debug, Clone)]
struct GroupState {
    destination: Destination,
    style: RunStyle,
    /// `\ucN`: how many fallback characters follow each `\u` code point.
    unicode_skip: usize,
    /// Paragraph alignment: `\ql`, `\qc` or `\qr`, until `\pard` resets it.
    align: &'static str,
}

/// The parser's working state while it walks through the RTF.
struct RtfParser {
    doc: RtfDocument,
    state: GroupState,
    stack: Vec<GroupState>,
    paragraph: Vec<Run>,
    font_number: i32,
    font_name: String,
    rgb: Option<(u8, u8, u8)>,
    /// Characters still to skip after a `\u` code point.
    skip: usize,
    /// The picture being read, inside `{\pict ...}`.
    picture: RtfPicture,
    /// The current paragraph is a bulleted list item.
    bullet: bool,
}

impl RtfParser {
    /// Handles one character of text according to the current destination.
    fn emit(&mut self, c: char) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        match self.state.destination {
            Destination::Text => match self.paragraph.last_mut() {
                Some(run) if run.style == self.state.style => run.text.push(c),
                _ => self.paragraph.push(Run {
                    text: c.to_string(),
                    style: self.state.style.clone(),
                }),
            },
            Destination::FontTable => {
                if c == ';' {
                    let name = std::mem::take(&mut self.font_name).trim().to_string();
                    self.doc.fonts.push((self.font_number, name));
                } else {
                    self.font_name.push(c);
                }
            }
            Destination::ColorTable => {
                if c == ';' {
                    self.doc.colors.push(self.rgb.take());
                }
            }
            Destination::Picture => {
                // Two hex digits make one byte. The 4 MB of hex in a big picture go straight
                // into bytes, never into a second copy of the text.
                if let Some(digit) = c.to_digit(16) {
                    let digit = digit as u8;
                    match self.picture.high_nibble.take() {
                        Some(high) => self.picture.data.push(high << 4 | digit),
                        None => self.picture.high_nibble = Some(digit),
                    }
                }
            }
            Destination::ListText => self.bullet = true,
            Destination::Ignore => {}
        }
    }

    fn end_paragraph(&mut self) {
        if self.state.destination == Destination::Text {
            self.doc
                .paragraphs
                .push(std::mem::take(&mut self.paragraph));
            self.doc.alignments.push(self.state.align);
            self.doc.bullets.push(std::mem::take(&mut self.bullet));
        }
    }

    /// Leaves a `{ }` group. Leaving a `{\pict ...}` group finishes the picture.
    fn end_group(&mut self) {
        let Some(outer) = self.stack.pop() else {
            return;
        };
        let leaving_picture = self.state.destination == Destination::Picture
            && outer.destination != Destination::Picture;
        self.state = outer;
        if leaving_picture {
            self.doc.pictures.push(std::mem::take(&mut self.picture));
            self.emit(PICTURE_MARK);
        }
    }

    /// Handles `\word` or `\wordN`.
    fn control_word(&mut self, word: &str, param: Option<i32>) {
        let on = param != Some(0); // `\b` turns bold on, `\b0` turns it off
        match word {
            "par" | "line" | "sect" | "page" => self.end_paragraph(),
            "tab" => self.emit('\t'),
            "fonttbl" => self.state.destination = Destination::FontTable,
            "colortbl" => self.state.destination = Destination::ColorTable,
            "pict" => {
                self.state.destination = Destination::Picture;
                self.picture = RtfPicture::default();
            }
            "pngblip" | "jpegblip" | "wmetafile" | "dibitmap" | "wbitmap" | "emfblip"
            | "macpict" | "pmmetafile"
                if self.state.destination == Destination::Picture =>
            {
                self.picture.format = word.to_string()
            }
            "picwgoal" => self.picture.goal_width = param.unwrap_or(0),
            "pntext" => self.state.destination = Destination::ListText,
            "stylesheet" | "info" | "header" | "footer" | "listtable" | "listoverridetable"
            | "rsidtbl" | "generator" | "xmlnstbl" | "themedata" | "colorschememapping"
            | "latentstyles" | "datastore" | "object" => {
                self.state.destination = Destination::Ignore
            }
            "f" if self.state.destination == Destination::FontTable => {
                self.font_number = param.unwrap_or(0)
            }
            "f" => self.state.style.font = param.unwrap_or(0),
            "fs" => self.state.style.half_points = param.unwrap_or(24),
            "b" => self.state.style.bold = on,
            "i" => self.state.style.italic = on,
            "ul" => self.state.style.underline = on,
            "ulnone" => self.state.style.underline = false,
            "cf" => self.state.style.color = param.unwrap_or(0),
            "plain" => self.state.style = RunStyle::default(),
            "red" | "green" | "blue" => {
                let (r, g, b) = self.rgb.get_or_insert((0, 0, 0));
                let v = param.unwrap_or(0).clamp(0, 255) as u8;
                match word {
                    "red" => *r = v,
                    "green" => *g = v,
                    _ => *b = v,
                }
            }
            "pard" | "ql" => self.state.align = "Left",
            "qc" => self.state.align = "Center",
            "qr" => self.state.align = "Right",
            "uc" => self.state.unicode_skip = param.unwrap_or(1).max(0) as usize,
            "u" => {
                // \u takes a signed 16-bit number, so characters above 32767 come out negative.
                let n = param.unwrap_or(0);
                let code = if n < 0 { n + 65536 } else { n };
                if let Some(c) = char::from_u32(code as u32) {
                    self.emit(c);
                }
                self.skip = self.state.unicode_skip;
            }
            "emdash" => self.emit('—'),
            "endash" => self.emit('–'),
            "bullet" => self.emit('•'),
            "lquote" => self.emit('‘'),
            "rquote" => self.emit('’'),
            "ldblquote" => self.emit('“'),
            "rdblquote" => self.emit('”'),
            _ => {} // everything else is formatting we don't need
        }
    }
}

/// Step 2: reads RTF text into paragraphs of styled runs, plus the font and colour tables.
fn parse_rtf(rtf: &str) -> RtfDocument {
    let chars: Vec<char> = rtf.chars().collect();
    let mut p = RtfParser {
        doc: RtfDocument::default(),
        state: GroupState {
            destination: Destination::Text,
            style: RunStyle::default(),
            unicode_skip: 1,
            align: "Left",
        },
        stack: Vec::new(),
        paragraph: Vec::new(),
        font_number: 0,
        font_name: String::new(),
        rgb: None,
        skip: 0,
        picture: RtfPicture::default(),
        bullet: false,
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '{' => p.stack.push(p.state.clone()),
            '}' => p.end_group(),
            '\r' | '\n' => {} // line breaks in the RTF source mean nothing
            '\\' => {
                let Some(&next) = chars.get(i) else { break };
                if next.is_ascii_alphabetic() {
                    // A control word: letters, an optional number, an optional space.
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    let number_start = i;
                    if i < chars.len() && (chars[i] == '-' || chars[i].is_ascii_digit()) {
                        i += 1;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let param = chars[number_start..i]
                        .iter()
                        .collect::<String>()
                        .parse()
                        .ok();
                    if chars.get(i) == Some(&' ') {
                        i += 1;
                    }
                    p.control_word(&word, param);
                } else {
                    // A control symbol: one character after the backslash.
                    i += 1;
                    match next {
                        '\\' | '{' | '}' => p.emit(next),
                        '\'' => {
                            let hex: String = chars.iter().skip(i).take(2).collect();
                            i += 2;
                            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                p.emit(cp1252(byte));
                            }
                        }
                        // `{\*\name ...}` is something newer readers may skip: we skip it.
                        '*' => p.state.destination = Destination::Ignore,
                        '~' => p.emit(' '),
                        '_' => p.emit('-'),
                        _ => {}
                    }
                }
            }
            _ => p.emit(c),
        }
    }
    if !p.paragraph.is_empty() {
        p.doc.paragraphs.push(p.paragraph);
        p.doc.alignments.push(p.state.align);
        p.doc.bullets.push(p.bullet);
    }
    p.doc
}

// ---------------------------------------------------------------------------------------------
// Step 3: build the DeskInfo config
// ---------------------------------------------------------------------------------------------

/// BgInfo's built-in fields and the DeskInfo token that shows the same thing.
const BUILT_IN_FIELDS: &[(&str, &str)] = &[
    ("Boot Time", "{BootTime}"),
    ("CPU", "{CPU}"),
    ("Default Gateway", "{Gateway}"),
    ("DHCP Server", "{DhcpServer}"),
    ("DNS Server", "{DNS}"),
    ("Free Space", "{Disks}"),
    ("Host Name", "{ComputerName}"),
    ("IE Version", "{IEVersion}"),
    ("IP Address", "{IPv4}"),
    ("Logon Domain", "{Domain}"),
    ("Logon Server", "{LogonServer}"),
    ("MAC Address", "{MAC}"),
    ("Machine Domain", "{MachineDomain}"),
    ("Memory", "{Memory}"),
    ("Network Card", "{NetworkCard}"),
    ("Network Speed", "{NetworkSpeed}"),
    ("Network Type", "{NetworkType}"),
    ("OS Version", "{OS}"),
    ("Service Pack", "{ServicePack}"),
    ("Snapshot Time", "{Timestamp}"),
    ("Subnet Mask", "{Subnet}"),
    ("System Type", "{SystemType}"),
    ("User Name", "{UserName}"),
    ("Volumes", "{Volumes}"),
];

// The numbers below come from docs/bgi-format.md, where each one was confirmed by changing one
// setting in BgInfo, saving, and comparing the files.

/// `WallpaperPos` when "Wallpaper Position" is "None": no picture, only the colour.
const WALLPAPER_POS_NONE: u32 = 0;
/// The other "Wallpaper Position" choices (the drop-down's index) and DeskInfo's `imagePosition`.
const WALLPAPER_POSITIONS: &[(u32, &str)] = &[
    (1, "Center"),
    (2, "Tile"),
    (3, "Stretch"),
    (4, "Fit"),
    (5, "Fill"),
    (6, "Span"),
];

/// "Limit lines to N inches wide" is stored in twips: 1/1440 of an inch. BgInfo's default is 22
/// inches, which is wider than any screen, so it's left as "no limit".
const TWIPS_PER_INCH: u32 = 1440;
const DEFAULT_TEXT_WIDTH_TWIPS: u32 = 22 * TWIPS_PER_INCH;

/// The first character of a custom field's definition says what kind it is.
const USER_FIELD_REGISTRY: char = '0';
const USER_FIELD_FILE_VERSION: char = '1';
const USER_FIELD_FILE_CONTENTS: char = '2';
const USER_FIELD_ENVIRONMENT: char = '3';
/// VB Script. These fields aren't converted: an imported file shouldn't run a script on its own.
const USER_FIELD_VB_SCRIPT: char = '4';
const USER_FIELD_FILE_TIME: char = '5';
const USER_FIELD_WMI_QUERY: char = '6';

/// BgInfo's `Position` value is the ID of the radio button picked in its 3 x 3 "Locate on
/// screen" grid. The IDs aren't in grid order: the corners were added first.
const POSITIONS: &[(u32, &str)] = &[
    (1019, "TopLeft"),
    (1026, "TopCenter"),
    (1020, "TopRight"),
    (1027, "CenterLeft"),
    (1028, "Center"),
    (1029, "CenterRight"),
    (1021, "BottomLeft"),
    (1030, "BottomCenter"),
    (1022, "BottomRight"),
];

/// BgInfo's `Monitor` value: "Primary display monitor" or "All display monitors". On a PC with
/// several monitors BgInfo also offers a "Monitor located at" grid; picking a spot there stores
/// that button's ID instead, and the IDs match the [`POSITIONS`] grid. DeskInfo can't pick a
/// monitor by where it sits, so those keep "All" and add a note.
const MONITOR_PRIMARY: u32 = 1115;
const MONITOR_ALL: u32 = 1116;

/// Step 3: turns the records into a DeskInfo config.
fn convert(file: &BgiFile) -> Import {
    let mut notes = Vec::new();
    let doc = parse_rtf(file.text("RTF"));
    let fields = FieldMap::new(file, &mut notes);

    let mut config = Config {
        title: String::new(), // BgInfo has no title line
        lines: Vec::new(),
        ..Config::default()
    };

    let (pictures, picture_fields) = convert_pictures(&doc, &mut notes);
    let mut picture_fields = picture_fields.into_iter();
    // Puts each picture's `{picture:...}` field where its mark is.
    let mut place_pictures = |text: &str| -> String {
        text.split(PICTURE_MARK)
            .enumerate()
            .flat_map(|(i, piece)| {
                let field = if i > 0 {
                    picture_fields.next().unwrap_or_default()
                } else {
                    String::new()
                };
                [field, piece.to_string()]
            })
            .collect()
    };

    // Each paragraph becomes a line: the text before the first tab is the label, the rest is
    // the value.
    let mut base: Option<(RunStyle, RunStyle)> = None;
    for (index, paragraph) in doc.paragraphs.iter().enumerate() {
        let text: String = paragraph.iter().map(|r| r.text.as_str()).collect();
        if text.trim().is_empty() {
            config.lines.push(Line {
                kind: "Spacer".into(),
                ..Line::default()
            });
            continue;
        }
        let (mut label_runs, mut value_runs) = split_at_first_tab(paragraph);
        // A paragraph holding only pictures is a picture line: it goes in the value, and
        // DeskInfo draws a line with no label and only pictures from the left edge.
        if value_runs.is_empty()
            && join(&label_runs)
                .replace(PICTURE_MARK, "")
                .trim()
                .is_empty()
        {
            std::mem::swap(&mut label_runs, &mut value_runs);
        }
        let mut label = place_pictures(&fields.replace(&join(&label_runs), &mut notes));
        let mut value =
            place_pictures(&fields.replace(&join(&value_runs).replace('\t', " "), &mut notes));
        if doc.bullets.get(index) == Some(&true) {
            let text = if label.trim().is_empty() {
                &mut value
            } else {
                &mut label
            };
            *text = format!("• {}", text.trim_start());
        }
        if label.trim().is_empty() && value.trim().is_empty() {
            continue; // only pictures that couldn't be converted
        }
        let label_style = first_visible_style(&label_runs);
        let value_style = first_visible_style(&value_runs).or_else(|| label_style.clone());

        let mut line = Line {
            label: label.trim().to_string(),
            value: value.trim().to_string(),
            ..Line::default()
        };
        if let Some(value_style) = value_style {
            let label_style = label_style.unwrap_or_else(|| value_style.clone());
            // The first line sets the panel-wide style. Lines that look different from it,
            // and italic or underlined lines (the panel has no such setting), get their own.
            let (base_label, base_value) =
                base.get_or_insert_with(|| (label_style.clone(), value_style.clone()));
            line.style = line_style(&doc, base_label, base_value, &label_style, &value_style);
        }
        let align = doc.alignments.get(index).copied().unwrap_or("Left");
        if align != "Left" {
            line.style.get_or_insert_with(LineStyle::default).align = Some(align.into());
        }
        config.lines.push(line);
    }
    // BgInfo files usually end with an empty paragraph, and a gap at the edges means nothing.
    while config.lines.last().is_some_and(|l| l.kind == "Spacer") {
        config.lines.pop();
    }
    while config.lines.first().is_some_and(|l| l.kind == "Spacer") {
        config.lines.remove(0);
    }

    if let Some((label, value)) = &base {
        config.font = font_name(&doc, value.font).unwrap_or(config.font);
        config.font_size = value.half_points as f32 / 2.0;
        config.value_bold = value.bold;
        config.value_color = color_hex(&doc, value.color);
        config.label_color = color_hex(&doc, label.color);
    }

    convert_background(file, &mut config, &mut notes);

    // DeskInfo's limit is in pixels at 100 % scaling, which is 96 per inch.
    if let Some(twips) = file.number("TextWidth2")
        && twips != DEFAULT_TEXT_WIDTH_TWIPS
        && twips > 0
    {
        config.text_width_limit = (twips as f32 / TWIPS_PER_INCH as f32 * 96.0).round();
    }

    if let Some(position) = file.number("Position") {
        match POSITIONS.iter().find(|(id, _)| *id == position) {
            Some((_, name)) => config.position = name.to_string(),
            None => notes.push(
                "The panel position wasn't converted (DeskInfo doesn't know this BgInfo position \
             yet). Choose it on the Layout page."
                    .into(),
            ),
        }
    }
    convert_monitor(file, &mut config, &mut notes);

    let database = file.text("Database").trim();
    if !database.is_empty() {
        // BgInfo logs to an Access (.mdb), Excel (.xls) or text (.txt) file. DeskInfo writes
        // CSV or JSON instead, so the setting is described rather than converted.
        let kind = match Path::new(database)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref()
        {
            Some("mdb") => "an Access database",
            Some("xls") => "an Excel workbook",
            Some("txt") => "a text file",
            _ => "a database",
        };
        notes.push(format!(
            "BgInfo logged each run to {kind} ({database}). DeskInfo can write the same \
             information to a CSV or JSON file instead: turn on the inventory export on the \
             Behavior page."
        ));
    }
    Import {
        config,
        notes,
        pictures,
    }
}

/// Turns the layout's pictures into files. Returns the files, as (name, bytes), and for each
/// picture in order its `{picture:...}` field ("" if it couldn't be converted).
///
/// A file is named after a fingerprint of its bytes, so the same picture always gets the same
/// name: importing a file again, or two profiles with the same logo, share one file.
fn convert_pictures(
    doc: &RtfDocument,
    notes: &mut Vec<String>,
) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut fields = Vec::new();
    for rtf_picture in &doc.pictures {
        match picture::from_rtf(&rtf_picture.format, &rtf_picture.data) {
            Ok(converted) => {
                let name = format!(
                    "picture-{:016x}.{}",
                    picture::fnv1a(&converted.bytes),
                    converted.extension
                );
                let mut field = format!("{{picture:{name}");
                // BgInfo's displayed width is in twips; DeskInfo's in pixels at 96 per inch.
                if rtf_picture.goal_width > 0 {
                    let pixels =
                        (rtf_picture.goal_width as f32 / TWIPS_PER_INCH as f32 * 96.0).round();
                    field.push_str(&format!("|width={pixels}"));
                }
                field.push('}');
                if !files.iter().any(|(n, _)| *n == name) {
                    files.push((name, converted.bytes));
                }
                fields.push(field);
            }
            Err(reason) => {
                notes.push(format!(
                    "A picture in the layout wasn't converted: {reason}. Add it again on the \
                     Content page with Insert picture, from a PNG, JPEG or WebP file."
                ));
                fields.push(String::new());
            }
        }
    }
    (files, fields)
}

/// Writes the imported pictures into `dir` (files already there are left alone: the name says
/// what's in them) and points the `{picture:...}` fields at them.
pub fn save_pictures(import: &mut Import, dir: &Path) {
    if import.pictures.is_empty() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(dir) {
        import.notes.push(format!(
            "The pictures couldn't be saved in {}: {e}",
            dir.display()
        ));
        return;
    }
    for (name, bytes) in &import.pictures {
        let path = dir.join(name);
        if !path.exists()
            && let Err(e) = std::fs::write(&path, bytes)
        {
            import.notes.push(format!(
                "The picture {} couldn't be saved: {e}",
                path.display()
            ));
        }
        let full = path.to_string_lossy();
        for line in &mut import.config.lines {
            for text in [&mut line.label, &mut line.value] {
                *text = text.replace(&format!("{{picture:{name}"), &format!("{{picture:{full}"));
            }
        }
    }
}

/// Which monitors to draw on.
fn convert_monitor(file: &BgiFile, config: &mut Config, notes: &mut Vec<String>) {
    match file.number("Monitor") {
        Some(MONITOR_PRIMARY) => config.monitors = "Primary".into(),
        Some(MONITOR_ALL) | None => config.monitors = "All".into(),
        Some(other) => {
            config.monitors = "All".into();
            let place = POSITIONS
                .iter()
                .find(|(id, _)| *id == other)
                .map(|(_, name)| format!(" (the one at {})", spaced(name)))
                .unwrap_or_default();
            notes.push(format!(
                "BgInfo drew on one particular monitor{place}. DeskInfo draws on all monitors or \
                 only the primary one, so it was set to all. Change it on the Layout page."
            ));
        }
    }
}

/// "BottomCenter" as "bottom center".
fn spaced(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Background: BgInfo can use the user's wallpaper, an image, or a colour.
fn convert_background(file: &BgiFile, config: &mut Config, notes: &mut Vec<String>) {
    // BgInfo stores colours as COLORREF numbers: 0x00BBGGRR (blue in the high byte).
    let color = file.number("Background").unwrap_or(0);
    let (r, g, b) = (color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF);
    let rgb = format!("{r:02X}{g:02X}{b:02X}");
    let image = file.text("Wallpaper").trim();
    // "Wallpaper Position: None" (0) means no picture, only the background colour. BgInfo still
    // remembers the picture's path, so the path alone doesn't say a picture is used.
    let no_picture = file.number("WallpaperPos") == Some(WALLPAPER_POS_NONE);
    if file.number("WallpaperUser") == Some(1) {
        config.background.mode = "Wallpaper".into();
    } else if !image.is_empty() && !no_picture {
        config.background.mode = "Image".into();
        config.background.image = image.to_string();
        let position = file.number("WallpaperPos");
        match WALLPAPER_POSITIONS
            .iter()
            .find(|(id, _)| Some(*id) == position)
        {
            Some((_, name)) => config.background.image_position = name.to_string(),
            None => notes.push(
                "The wallpaper's position (fill, fit, tile...) wasn't converted. Check it on the \
                 Background page."
                    .into(),
            ),
        }
    } else {
        config.background.mode = "Color".into();
    }
    config.background.color = format!("#{rgb}");
    // BgInfo draws text straight onto the picture unless "opaque text box" is on, in which case
    // it fills the box with the background colour.
    config.panel_color = if file.number("OpaqueTextBox") == Some(1) {
        format!("#FF{rgb}")
    } else {
        "#00000000".into()
    };
}

/// The style for a line that looks different from the first one, or `None` if it doesn't.
fn line_style(
    doc: &RtfDocument,
    base_label: &RunStyle,
    base_value: &RunStyle,
    label: &RunStyle,
    value: &RunStyle,
) -> Option<LineStyle> {
    let style = LineStyle {
        font: (value.font != base_value.font)
            .then(|| font_name(doc, value.font))
            .flatten(),
        font_size: (value.half_points != base_value.half_points)
            .then_some(value.half_points as f32 / 2.0),
        bold: (value.bold != base_value.bold).then_some(value.bold),
        // The panel has no italic or underline setting of its own, so these are per-line only.
        italic: value.italic.then_some(true),
        underline: value.underline.then_some(true),
        color: (value.color != base_value.color).then(|| color_hex(doc, value.color)),
        label_color: (label.color != base_label.color).then(|| color_hex(doc, label.color)),
        ..LineStyle::default()
    };
    (style != LineStyle::default()).then_some(style)
}

/// Splits a paragraph's runs at the first tab: (before, after).
fn split_at_first_tab(paragraph: &[Run]) -> (Vec<Run>, Vec<Run>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut found = false;
    for run in paragraph {
        if found {
            after.push(run.clone());
            continue;
        }
        match run.text.split_once('\t') {
            Some((head, tail)) => {
                found = true;
                before.push(Run {
                    text: head.into(),
                    style: run.style.clone(),
                });
                after.push(Run {
                    text: tail.into(),
                    style: run.style.clone(),
                });
            }
            None => before.push(run.clone()),
        }
    }
    if found {
        (before, after)
    } else {
        (Vec::new(), before) // no tab: the whole paragraph is the value
    }
}

fn join(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// The style of the first run that has text in it (not only spaces or pictures).
fn first_visible_style(runs: &[Run]) -> Option<RunStyle> {
    runs.iter()
        .find(|r| !r.text.replace(PICTURE_MARK, "").trim().is_empty())
        .map(|r| r.style.clone())
}

fn font_name(doc: &RtfDocument, number: i32) -> Option<String> {
    doc.fonts
        .iter()
        .find(|(n, _)| *n == number)
        .map(|(_, name)| name.clone())
        .filter(|name| !name.is_empty())
}

/// A colour-table entry as `#RRGGBB`. "Automatic" is black, as in WordPad.
fn color_hex(doc: &RtfDocument, index: i32) -> String {
    let rgb = usize::try_from(index)
        .ok()
        .and_then(|i| doc.colors.get(i).copied().flatten())
        .unwrap_or((0, 0, 0));
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

/// Turns BgInfo's `<Field Name>`s into DeskInfo's `{Token}`s.
struct FieldMap {
    /// (BgInfo name, DeskInfo token text).
    known: Vec<(String, String)>,
}

impl FieldMap {
    fn new(file: &BgiFile, notes: &mut Vec<String>) -> Self {
        let mut known = Vec::new();
        // Custom fields come first: a custom field can have the same name as a built-in one.
        for (name, definition) in &file.user_fields {
            let mut chars = definition.chars();
            let kind = chars.next();
            let rest = chars.as_str().trim();
            let token = match kind {
                Some(USER_FIELD_REGISTRY) => format!("{{reg:{}}}", without_64_bit_view(rest)),
                Some(USER_FIELD_ENVIRONMENT) => format!("{{env:{rest}}}"),
                Some(USER_FIELD_FILE_VERSION) => format!("{{fileversion:{rest}}}"),
                Some(USER_FIELD_FILE_CONTENTS) => format!("{{file:{rest}}}"),
                Some(USER_FIELD_FILE_TIME) => format!("{{filetime:{rest}}}"),
                Some(USER_FIELD_WMI_QUERY) => format!("{{wmiq:{rest}}}"),
                Some(USER_FIELD_VB_SCRIPT) => {
                    notes.push(format!(
                        "The custom field <{name}> runs a VB Script ({rest}). Imported files don't run \
                         scripts, so it wasn't converted. To show a script's output, rewrite it in \
                         PowerShell and add {{script:C:\\path\\script.ps1}} on the Content page."
                    ));
                    continue;
                }
                _ => {
                    notes.push(format!(
                        "The custom field <{name}> uses a kind of BgInfo field DeskInfo can't \
                         convert yet. Replace it with a field from the Content page."
                    ));
                    continue;
                }
            };
            known.push((name.clone(), token));
        }
        for (name, token) in BUILT_IN_FIELDS {
            known.push((name.to_string(), token.to_string()));
        }
        Self { known }
    }

    /// Replaces each `<Name>` in `text`. Braces in the rest of the text are doubled so DeskInfo
    /// shows them as they are instead of reading them as tokens. Unknown fields stay visible as
    /// `<Name>`, and a note says so.
    fn replace(&self, text: &str, notes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(open) = rest.find('<') {
            out.push_str(&escape_braces(&rest[..open]));
            let after = &rest[open + 1..];
            let Some(close) = after.find('>') else {
                rest = &rest[open..];
                break;
            };
            let name = &after[..close];
            match self
                .known
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
            {
                Some((_, token)) => out.push_str(token),
                None => {
                    let note = format!(
                        "The field <{name}> isn't one DeskInfo knows. It's shown as text; \
                         replace it with a field from the Content page."
                    );
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                    out.push_str(&escape_braces(&format!("<{name}>")));
                }
            }
            rest = &after[close + 1..];
        }
        out.push_str(&escape_braces(rest));
        out
    }
}

/// BgInfo writes `HKEY_LOCAL_MACHINE64\...` when its "64-bit registry view" box is ticked.
/// DeskInfo is a 64-bit program, so it always reads that view; the `64` is just removed.
fn without_64_bit_view(path: &str) -> String {
    match path.split_once('\\') {
        Some((hive, rest)) if hive.len() > 2 && hive.ends_with("64") => {
            format!("{}\\{rest}", &hive[..hive.len() - 2])
        }
        _ => path.to_string(),
    }
}

fn escape_braces(text: &str) -> String {
    text.replace('{', "{{").replace('}', "}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds one record the way BgInfo writes it.
    fn record(name: &str, kind: u32, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let name = [name.as_bytes(), &[0]].concat();
        out.extend((name.len() as u32).to_le_bytes());
        out.extend(name);
        out.extend(kind.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    fn number(name: &str, n: u32) -> Vec<u8> {
        record(name, REG_DWORD, &n.to_le_bytes())
    }

    fn text(name: &str, t: &str) -> Vec<u8> {
        record(name, REG_SZ, &[t.as_bytes(), &[0]].concat())
    }

    /// A file shaped like BgInfo's default configuration.
    fn default_bgi() -> Vec<u8> {
        let rtf = r"{\rtf1\ansi\ansicpg1252\deff0\nouicompat\deflang1033{\fonttbl{\f0\fnil\fcharset0 Arial;}}
{\colortbl ;\red255\green255\blue255;}
{\*\generator Riched20 10.0.26100}\viewkind4\uc1
\pard\fi-2880\li2880\tx2880\cf1\b\fs20 Machine Name:\tab\protect <Machine Name>\protect0\par
Boot Time:\tab\protect <Boot Time>\protect0\par
IP Address:\tab\protect <IP Address>\protect0\par
OS Version:\tab\protect <OS Version>\protect0  \protect <EditionID>\protect0\par
User Name:\tab\protect <User Name>\protect0\par
\par
}
";
        [
            number("Background", 0),
            number("Position", 0x3FC),
            text("OutputFile", "%Temp%\\BGInfo.bmp"),
            text("Database", ""),
            text(
                "Wallpaper",
                "C:\\WINDOWS\\web\\wallpaper\\Windows\\img0.jpg",
            ),
            number("WallpaperPos", 5),
            number("WallpaperUser", 1),
            number("OpaqueTextBox", 0),
            text("RTF", rtf),
            record("UserFields", GROUP_START, &[]),
            text(
                "EditionID",
                "0HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\EditionID",
            ),
            text("Machine Name", "3COMPUTERNAME"),
            record("", GROUP_END, &[]),
        ]
        .concat()
    }

    #[test]
    fn reads_records_and_custom_fields() {
        let file = read_records(&default_bgi()).unwrap();
        assert_eq!(file.number("Position"), Some(0x3FC));
        assert_eq!(file.text("OutputFile"), "%Temp%\\BGInfo.bmp");
        assert_eq!(file.user_fields.len(), 2);
        assert_eq!(
            file.user_fields[1],
            ("Machine Name".into(), "3COMPUTERNAME".into())
        );
    }

    #[test]
    fn rejects_other_files() {
        assert!(import(b"{ \"position\": \"TopLeft\" }").is_err());
        assert!(import(&[]).is_err());
        // A record whose length points past the end of the file.
        assert!(import(&[0xFF, 0, 0, 0, b'A']).is_err());
    }

    #[test]
    fn converts_the_default_file() {
        let Import { config, notes, .. } = import(&default_bgi()).unwrap();
        let lines: Vec<(&str, &str)> = config
            .lines
            .iter()
            .map(|l| (l.label.as_str(), l.value.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                ("Machine Name:", "{env:COMPUTERNAME}"),
                ("Boot Time:", "{BootTime}"),
                ("IP Address:", "{IPv4}"),
                (
                    "OS Version:",
                    "{OS} {reg:HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\EditionID}"
                ),
                ("User Name:", "{UserName}"),
            ]
        );
        assert!(config.lines.iter().all(|l| l.style.is_none()));
        assert_eq!(config.font, "Arial");
        assert_eq!(config.font_size, 10.0);
        assert!(config.value_bold);
        assert_eq!(config.value_color, "#FFFFFF");
        assert_eq!(config.label_color, "#FFFFFF");
        assert_eq!(config.title, "");
        assert_eq!(config.background.mode, "Wallpaper");
        assert_eq!(config.panel_color, "#00000000");
        assert_eq!(config.position, "TopRight");
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn every_custom_field_kind_and_position() {
        let rtf =
            r"{\rtf1 V:\tab <V>\par C:\tab <C>\par T:\tab <T>\par W:\tab <W>\par S:\tab <S>\par}";
        let bytes = [
            number("Position", 1028),
            text("RTF", rtf),
            record("UserFields", GROUP_START, &[]),
            text("V", "1C:\\Windows\\System32\\notepad.exe"),
            text("C", "2C:\\Windows\\win.ini"),
            text("T", "5C:\\Windows\\win.ini"),
            text("W", "6SELECT Manufacturer FROM Win32_ComputerSystem"),
            text("S", "9C:\\unknown.vbs"),
            record("", GROUP_END, &[]),
        ]
        .concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        let values: Vec<&str> = config.lines.iter().map(|l| l.value.as_str()).collect();
        assert_eq!(
            values,
            [
                "{fileversion:C:\\Windows\\System32\\notepad.exe}",
                "{file:C:\\Windows\\win.ini}",
                "{filetime:C:\\Windows\\win.ini}",
                "{wmiq:SELECT Manufacturer FROM Win32_ComputerSystem}",
                "<S>",
            ]
        );
        assert_eq!(config.position, "Center");
        // The unknown kind is reported twice: once as a custom field, once as an unknown name.
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn wallpaper_position_none_means_colour_only() {
        let bytes = [
            number("Background", 0),
            number("Position", 1026),
            text(
                "Wallpaper",
                "C:\\WINDOWS\\web\\wallpaper\\Windows\\img0.jpg",
            ),
            number("WallpaperPos", 0),
            number("WallpaperUser", 0),
            text("RTF", r"{\rtf1 A}"),
        ]
        .concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        assert_eq!(config.background.mode, "Color");
        assert_eq!(config.background.color, "#000000");
        assert_eq!(config.position, "TopCenter");
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn centred_picture_width_limit_and_centre_right() {
        let bytes = [
            number("Background", 0x0098_4E00), // Windows XP blue
            number("Position", 1029),
            number("TextWidth2", 5 * TWIPS_PER_INCH),
            text("Wallpaper", "C:\\pic.jpg"),
            number("WallpaperPos", 1),
            number("WallpaperUser", 0),
            text("RTF", r"{\rtf1 A}"),
        ]
        .concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        assert_eq!(config.position, "CenterRight");
        assert_eq!(config.background.mode, "Image");
        assert_eq!(config.background.image_position, "Center");
        assert_eq!(config.background.color, "#004E98");
        assert_eq!(config.text_width_limit, 480.0);
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn unknown_position_keeps_the_default_and_says_so() {
        let bytes = [number("Position", 9999), text("RTF", r"{\rtf1 A}")].concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        assert_eq!(config.position, "TopRight");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn rtf_escapes_and_styles() {
        let doc = parse_rtf(
            r"{\rtf1{\colortbl ;\red255\green0\blue0;}Caf\'e9 \{x\}\tab\cf1\i A\u8364?B\par}",
        );
        let text: String = doc.paragraphs[0].iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, "Café {x}\tA€B");
        let last = doc.paragraphs[0].last().unwrap();
        assert!(last.style.italic);
        assert_eq!(color_hex(&doc, last.style.color), "#FF0000");
    }

    #[test]
    fn fields_braces_and_unknown_names() {
        let file = BgiFile::default();
        let mut notes = Vec::new();
        let map = FieldMap::new(&file, &mut notes);
        assert_eq!(map.replace("<cpu> {x}", &mut notes), "{CPU} {{x}}");
        assert_eq!(map.replace("<Nope>", &mut notes), "<Nope>");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn colour_background_and_opaque_box() {
        let bytes = [
            number("Background", 0x0080_4020), // COLORREF: blue 0x80, green 0x40, red 0x20
            number("WallpaperUser", 0),
            number("OpaqueTextBox", 1),
            text("RTF", r"{\rtf1 A}"),
        ]
        .concat();
        let Import { config, .. } = import(&bytes).unwrap();
        assert_eq!(config.background.mode, "Color");
        assert_eq!(config.background.color, "#204080");
        assert_eq!(config.panel_color, "#FF204080");
    }

    #[test]
    fn line_styles_differ_from_the_first_line() {
        let rtf = r"{\rtf1{\fonttbl{\f0 Arial;}{\f1 Consolas;}}\fs20 A:\tab one\par \f1\fs28 B:\tab two\par}";
        let bytes = [text("RTF", rtf)].concat();
        let Import { config, .. } = import(&bytes).unwrap();
        assert_eq!(config.font, "Arial");
        let style = config.lines[1].style.clone().unwrap();
        assert_eq!(style.font.as_deref(), Some("Consolas"));
        assert_eq!(style.font_size, Some(14.0));
    }

    #[test]
    fn all_nine_positions() {
        for &(id, name) in POSITIONS {
            let bytes = [number("Position", id), text("RTF", r"{\rtf1 A}")].concat();
            let Import { config, notes, .. } = import(&bytes).unwrap();
            assert_eq!(config.position, name);
            assert!(notes.is_empty(), "{notes:?}");
        }
    }

    #[test]
    fn tiled_picture() {
        let bytes = [
            text("Wallpaper", "C:\\pic.jpg"),
            number("WallpaperPos", 2),
            number("WallpaperUser", 0),
            text("RTF", r"{\rtf1 A}"),
        ]
        .concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        assert_eq!(config.background.image_position, "Tile");
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn monitors() {
        let monitor = |id| {
            let bytes = [number("Monitor", id), text("RTF", r"{\rtf1 A}")].concat();
            import(&bytes).unwrap()
        };
        let primary = monitor(MONITOR_PRIMARY);
        assert_eq!(primary.config.monitors, "Primary");
        assert!(primary.notes.is_empty());
        let all = monitor(MONITOR_ALL);
        assert_eq!(all.config.monitors, "All");
        assert!(all.notes.is_empty());
        // "Monitor located at" the middle right of the desktop.
        let located = monitor(1029);
        assert_eq!(located.config.monitors, "All");
        assert_eq!(located.notes.len(), 1);
        assert!(
            located.notes[0].contains("center right"),
            "{:?}",
            located.notes
        );
    }

    #[test]
    fn registry_64_bit_view_and_vb_script() {
        let rtf = r"{\rtf1 R:\tab <R>\par S:\tab <S>\par}";
        let bytes = [
            text("RTF", rtf),
            record("UserFields", GROUP_START, &[]),
            text("R", "0HKEY_LOCAL_MACHINE64\\SOFTWARE\\Example\\Value"),
            text("S", "4C:\\scripts\\info.vbs"),
            record("", GROUP_END, &[]),
        ]
        .concat();
        let Import { config, notes, .. } = import(&bytes).unwrap();
        assert_eq!(
            config.lines[0].value,
            "{reg:HKEY_LOCAL_MACHINE\\SOFTWARE\\Example\\Value}"
        );
        // The VB Script field stays as text, and one note explains why.
        assert_eq!(config.lines[1].value, "<S>");
        assert!(notes.iter().any(|n| n.contains("VB Script")), "{notes:?}");
    }

    #[test]
    fn paragraph_alignment() {
        let rtf = r"{\rtf1\pard\qc A:\tab one\par \qr B:\tab two\par \pard C:\tab three\par}";
        let Import { config, .. } = import(&text("RTF", rtf)).unwrap();
        let aligns: Vec<Option<&str>> = config
            .lines
            .iter()
            .map(|l| l.style.as_ref().and_then(|s| s.align.as_deref()))
            .collect();
        assert_eq!(aligns, [Some("Center"), Some("Right"), None]);
    }

    #[test]
    fn italic_first_line_stays_italic() {
        let rtf = r"{\rtf1\i\ul A:\tab one\par\i0\ulnone B:\tab two\par}";
        let Import { config, .. } = import(&text("RTF", rtf)).unwrap();
        let first = config.lines[0].style.clone().unwrap();
        assert_eq!((first.italic, first.underline), (Some(true), Some(true)));
        assert!(config.lines[1].style.is_none());
    }

    #[test]
    fn database_note_names_the_format() {
        let bytes = [
            text("Database", "C:\\logs\\pcs.mdb"),
            text("RTF", r"{\rtf1 A}"),
        ]
        .concat();
        let Import { notes, .. } = import(&bytes).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("Access database"), "{notes:?}");
    }

    /// `{\pict ...}` with a 2×2 picture inside a metafile, written as hex like BgInfo does.
    fn pict_group() -> String {
        use crate::picture::tests::{dib, wmf};
        let picture = wmf(&dib(
            2,
            2,
            24,
            &[],
            &[&[0, 0, 255, 0, 255, 0], &[255, 0, 0, 255, 255, 255]],
        ));
        let hex: String = picture.iter().map(|b| format!("{b:02x}")).collect();
        // Split the hex over several lines, as RichEdit does.
        let lines: Vec<&str> = hex
            .as_bytes()
            .chunks(128)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect();
        format!(
            "{{\\pict{{\\*\\picprop}}\\wmetafile8\\picw53\\pich53\\picwgoal2835\\pichgoal2835 \n{}}}",
            lines.join("\n")
        )
    }

    #[test]
    fn picture_on_its_own_line_and_inside_a_line() {
        let pict = pict_group();
        let rtf = format!(
            "{{\\rtf1\\pard\\fi-2880\\li2880\\tx2880\\b {pict}\\par Boot Time:\\tab{pict}<Boot Time>\\par}}"
        );
        let Import {
            config,
            notes,
            pictures,
        } = import(&text("RTF", &rtf)).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        // The same picture twice is one file.
        assert_eq!(pictures.len(), 1);
        let (name, png) = &pictures[0];
        assert!(
            name.starts_with("picture-") && name.ends_with(".png"),
            "{name}"
        );
        let (w, h, _, _) = crate::picture::tests::decode_png(png);
        assert_eq!((w, h), (2, 2));

        let field = format!("{{picture:{name}|width=189}}");
        assert_eq!(config.lines[0].label, "");
        assert_eq!(config.lines[0].value, field);
        assert_eq!(config.lines[1].label, "Boot Time:");
        assert_eq!(config.lines[1].value, format!("{field}{{BootTime}}"));
        // The picture-only line doesn't decide the panel's font: the text line does.
        assert!(config.value_bold);
    }

    #[test]
    fn pictures_deskinfo_doesnt_draw() {
        let rtf = r"{\rtf1 A:\tab x\par{\pict\emfblip 0102}\par}";
        let Import {
            config,
            notes,
            pictures,
        } = import(&text("RTF", rtf)).unwrap();
        assert!(pictures.is_empty());
        assert_eq!(config.lines.len(), 1);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("EMF"), "{notes:?}");
    }

    #[test]
    fn jpeg_pictures_are_kept_as_they_are() {
        let rtf = r"{\rtf1{\pict\jpegblip\picwgoal1440 ffd8ffe0}\par}";
        let Import {
            config, pictures, ..
        } = import(&text("RTF", rtf)).unwrap();
        assert_eq!(pictures[0].1, [0xFF, 0xD8, 0xFF, 0xE0]);
        assert!(pictures[0].0.ends_with(".jpg"));
        assert!(config.lines[0].value.ends_with("|width=96}"));
    }

    #[test]
    fn bulleted_line() {
        let rtf = r"{\rtf1\pard{\pntext\f1\'B7\tab}{\*\pn\pnlvlblt\pnf1\pnindent0{\pntxtb\'B7}}\tx2880 Logon Server:\tab <Logon Server>\par\pard Next:\tab x\par}";
        let Import { config, .. } = import(&text("RTF", rtf)).unwrap();
        assert_eq!(config.lines[0].label, "• Logon Server:");
        assert_eq!(config.lines[0].value, "{LogonServer}");
        assert_eq!(config.lines[1].label, "Next:");
    }

    #[test]
    fn saving_pictures() {
        let rtf = format!("{{\\rtf1 {}\\par}}", pict_group());
        let mut first = import(&text("RTF", &rtf)).unwrap();
        let dir = std::env::temp_dir().join(format!("deskinfo-bgi-test-{}", std::process::id()));
        save_pictures(&mut first, &dir);
        let file = dir.join(&first.pictures[0].0);
        assert!(file.exists());
        assert_eq!(
            first.config.lines[0].value,
            format!("{{picture:{}|width=189}}", file.display())
        );
        // A second import finds the file already there and leaves it alone.
        let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
        let mut second = import(&text("RTF", &rtf)).unwrap();
        save_pictures(&mut second, &dir);
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            modified
        );
        assert!(second.notes.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Checks a real `.bgi` file: `BGI_FILE=path cargo test bgi -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_file_from_env() {
        let path = std::env::var("BGI_FILE").expect("set BGI_FILE to a .bgi file");
        let Import {
            config,
            notes,
            pictures,
        } = import(&std::fs::read(path).unwrap()).unwrap();
        println!("{}\n{notes:#?}", config.to_json());
        for (name, bytes) in pictures {
            println!("picture {name}: {} bytes", bytes.len());
        }
    }
}
