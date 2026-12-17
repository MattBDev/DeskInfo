# Reading a file format nobody documented: the `.bgi` importer

BgInfo saves its settings in `.bgi` files, and Microsoft never said what's inside them. DeskInfo
reads them anyway. This page follows one `.bgi` file through
[`engine/src/bgi.rs`](../../engine/src/bgi.rs) and [`engine/src/picture.rs`](../../engine/src/picture.rs),
from raw bytes to a DeskInfo profile with a PNG logo next to it.

It's a side trip: you don't need it for the rest of the guide. Read
[chapter 3](03-pointers-strings-structs.md) first, because it builds on "bytes at offsets" and
"a struct is fields one after another". Like [the text-encoding page](text-encoding.md), each
section ends with a **So far** line.

**Contents**

1. [How do you read a format nobody wrote down?](#1-how-do-you-read-a-format-nobody-wrote-down)
2. [Records: the file's outer layer](#2-records-the-files-outer-layer)
3. [RTF: the text and its looks](#3-rtf-the-text-and-its-looks)
4. [Pictures inside the text](#4-pictures-inside-the-text)
5. [Bits, nibbles and shifts](#5-bits-nibbles-and-shifts)
6. [A bitmap: a struct saved in a file](#6-a-bitmap-a-struct-saved-in-a-file)
7. [Writing a PNG](#7-writing-a-png)
8. [Naming a file after its contents](#8-naming-a-file-after-its-contents)
9. [Testing without the real files](#9-testing-without-the-real-files)
10. [Try it yourself](#10-try-it-yourself)

---

## 1. How do you read a format nobody wrote down?

You **change one thing and compare**. Save a file in BgInfo. Change a single setting, say the
position from top right to top left, and save again. Then compare the two files byte by byte.
Whatever changed must be the position. Repeat for every setting.

That's exactly how [`docs/bgi-format.md`](../bgi-format.md) was written. The sample files are in
[`samples/`](../../samples/README.md), each one changing a single setting from the one before,
and [`tools/bgi_diff.py`](../../tools/bgi_diff.py) prints what changed between two of them:

```text
python -I tools/bgi_diff.py samples/04-pos-top-right.bgi samples/04-pos-top-left.bgi
```

DeskInfo's importer is **recreated** this way, from what BgInfo saves: only the *files* are
studied, never BgInfo. BgInfo's licence forbids taking the program apart (decompiling or
disassembling `Bginfo.exe`), and this method never needs to: BgInfo is only used the normal
way, to save files. It's slow, but it's honest: every statement in the spec is
marked as confirmed by a sample, or as a guess.

**So far:** an undocumented format is learned one setting at a time, by comparing files.

## 2. Records: the file's outer layer

A `.bgi` file turned out to be a copy of BgInfo's registry settings, one after another. Each
setting is a **record**:

```text
0B 00 00 00              name length: 11            (a 4-byte number)
42 61 63 6B ... 64 00    name: "Background" + a 0   (11 bytes)
04 00 00 00              type: 4 = a number
04 00 00 00              data length: 4
00 00 00 00              data: the number 0
```

The numbers are **little-endian**: the lowest byte comes first. `0B 00 00 00` is
`0x0000000B` = 11. ([Text in computers](text-encoding.md) explains byte order.)

Reading this is like reading a file with Java's `ByteBuffer`: keep a position, read 4 bytes,
move the position on. In Rust it's the `Reader` struct in `bgi.rs`:

```rust
struct Reader<'a> {
    bytes: &'a [u8],   // the whole file (a slice: a view, not a copy)
    at: usize,         // where we are
}

fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
    let end = self.at.checked_add(n).ok_or(NOT_BGI)?;      // no overflow
    let slice = self.bytes.get(self.at..end).ok_or(NOT_BGI)?; // no reading past the end
    self.at = end;
    Ok(slice)
}

fn u32(&mut self) -> Result<u32, String> {
    let b = self.take(4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
```

Two things to notice:

- `self.bytes.get(range)` returns `None` instead of crashing when the range runs past the end.
  A broken or truncated file gives an error message, never a crash. Code reading files from the
  outside world should always work like this.
- `read_records` then loops: name, type, data, until the file ends. Two special types,
  `GROUP_START` and `GROUP_END`, mark a folder of records, like a folder in the registry. The
  custom fields live in a folder called `UserFields`.

The names are in Windows' old "ANSI" code page, Windows-1252, not UTF-8. `decode_ansi` converts
them; [Text in computers](text-encoding.md) explains why code pages exist.

**So far:** the file is a list of (name, type, data) records, read with a position that moves
forward, checking every length.

## 3. RTF: the text and its looks

One record, `RTF`, holds the panel's text in **Rich Text Format**, the format WordPad saves:

```text
{\rtf1\ansi{\fonttbl{\f0 Arial;}}
\pard\b\fs24 Boot Time:\tab\protect <Boot Time>\protect0\par
CPU:\tab <CPU>\par
}
```

RTF has three kinds of thing:

- **Control words** start with `\`: `\b` (bold on), `\b0` (bold off), `\fs24` (font size 24
  half-points = 12 pt), `\tab`, `\par` (end of paragraph), `\qc` (centre this paragraph).
- **Groups** are `{ ... }`. A setting made inside a group ends with the group.
- Everything else is **text**.

Groups nest, and "a setting ends with its group" is exactly how method calls work: a method's
local variables disappear when it returns. So the parser keeps a **stack**. At `{` it pushes a
copy of the current state (font, bold, alignment...); at `}` it pops it back:

```rust
'{' => p.stack.push(p.state.clone()),   // remember the outer state
'}' => p.end_group(),                   // restore it (and finish a picture, see below)
```

`GroupState` is the struct that gets saved and restored. `control_word` changes it (`"b" =>
self.state.style.bold = on`), and `emit` adds each character to the current paragraph with the
current style. At `\par` the paragraph is finished.

Then `convert` turns paragraphs into DeskInfo lines: the text before the first tab is the
label, the rest is the value, and `<Boot Time>` becomes `{BootTime}`.

**So far:** RTF is control words, groups and text. Groups are handled with a stack of states,
just like nested method calls.

## 4. Pictures inside the text

BgInfo's **Insert Image** puts a picture into the RTF. It looks like this, with millions of hex
digits where the `...` is:

```text
{\pict{\*\picprop}\wmetafile8\picw10993\pich10993\picwgoal2835\pichgoal2835
0100090000039f...}
```

- `\pict` starts a picture group. The parser switches to `Destination::Picture`, meaning "the
  text here isn't text, it's picture data".
- `\wmetafile8` says what kind of picture: a Windows Metafile (more below).
- `\picwgoal2835` is how wide BgInfo shows it, in **twips**: 1/1440 of an inch. 2835 twips is
  about 1.97 inches, which DeskInfo turns into 189 pixels (96 pixels per inch).
- The hex digits are the picture's bytes, two digits per byte: `01` `00` `09`...

When the group ends (`end_group`), the picture is stored and a placeholder character, U+FFFC,
goes into the text where the picture was. Later, `convert` replaces each placeholder with a
`{picture:...}` field, so a picture in the middle of a line stays in the middle of the line.

**So far:** a picture is a `\pict` group of hex digits; the parser collects the bytes and leaves
a placeholder where the picture sat.

## 5. Bits, nibbles and shifts

Java has these operators too, but you may not have needed them yet.

A byte is 8 **bits**. Written in hex, a byte is two digits, and each hex digit is exactly 4
bits, called a **nibble**:

```text
hex 9F  =  1001 1111  =  159
           ^^^^ ^^^^
           9    F
```

To build a byte from two hex digits, put the first digit in the high nibble and the second in
the low one:

- `high << 4` **shifts** left by 4 bits: `1001` becomes `1001 0000`. (Like multiplying by 16.)
- `| digit` **ors** in the low nibble: `1001 0000 | 1111` = `1001 1111`.

That's this code in `RtfParser::emit`:

```rust
if let Some(digit) = c.to_digit(16) {               // '9' → 9, 'F' → 15
    match self.picture.high_nibble.take() {
        Some(high) => self.picture.data.push(high << 4 | digit), // second digit: a byte
        None => self.picture.high_nibble = Some(digit),          // first digit: wait
    }
}
```

Each hex digit becomes a byte straight away, so 4 MB of hex text is never copied into a second
4 MB string.

Going the other way, `>>` shifts right, and `&` with a **mask** keeps only some bits. A picture
with 4 bits per pixel packs two pixels into a byte; to get the second one:

```text
byte          = 1011 0110
byte >> 0     = 1011 0110
& 0000 1111   = 0000 0110   → pixel value 6
```

`dib_to_png` in `picture.rs` does exactly that for 1, 4 and 8-bit pictures:
`(byte >> shift) & ((1 << bits) - 1)`. `(1 << bits) - 1` is the mask: for 4 bits, `1 << 4` is
`1 0000`, minus one is `1111`.

**So far:** two hex digits make a byte with `<<` and `|`; `>>` and `&` take bits back out.

## 6. A bitmap: a struct saved in a file

The picture is a **Windows Metafile**: a recording of drawing commands, like "move here, draw a
line, draw this bitmap". When you insert a photo into WordPad or BgInfo, the metafile holds a
single command, "draw this bitmap", with the bitmap inside. So the metafile is just an envelope,
and `dib_in_metafile` walks its commands (each one is a size, a number, and data) until it
finds that one. (Metafiles made of real drawing commands, shapes rather than pixels, are a legacy
format DeskInfo doesn't draw; SVG replaced them.)

The bitmap inside is a **DIB**, a "device-independent bitmap": the pixel format inside a `.bmp`
file. It starts with a C struct, `BITMAPINFOHEADER`, saved byte for byte, just as
[chapter 3](03-pointers-strings-structs.md#a-struct-saved-in-a-file) describes:

```text
offset  size  field          in our logo
0       4     biSize         40 (the header's own size: the cbSize pattern)
4       4     biWidth        831
8       4     biHeight       831 (positive: rows are stored bottom-up!)
12      2     biPlanes       1
14      2     biBitCount     24 bits per pixel: blue, green, red
16      4     biCompression  0 = plain pixels
...
32      4     biClrUsed      how many palette colours (0 here)
```

`dib_to_png` reads it field by field with small helpers like `u32_at(bytes, offset)`, each
returning `None` if the file is too short. Three surprises in this format:

- **Bottom-up rows.** A positive height means the *last* row of the picture comes first. A
  negative height means top-down. Hence `row_index = if bottom_up { height - 1 - y } else { y }`.
- **Blue first.** Pixels are stored blue, green, red, not red, green, blue.
- **Padding.** Every row is padded to a multiple of 4 bytes. The real length of a row is the
  **stride**: `(width * bits).div_ceil(32) * 4`. For 831 pixels at 24 bits that's 2496 bytes,
  three more than the 2493 the pixels need.

**So far:** the metafile is an envelope around a DIB, and a DIB is a C struct followed by rows
of pixels, bottom-up, blue first, padded to 4 bytes.

## 7. Writing a PNG

The DIB is **uncompressed**: our 831×831 logo is 2 MB of pixels, written into the `.bgi` as
4.15 MB of hex. PNG compresses without losing anything, so `encode_png` writes one. A PNG file
is:

```text
89 50 4E 47 0D 0A 1A 0A     the signature: "\x89PNG\r\n\x1a\n"
[IHDR chunk]                width, height, colour type
[IDAT chunk]                the compressed pixels
[IEND chunk]                the end
```

Each **chunk** is: its length, a 4-letter type, the data, and a **CRC**.

- A **CRC-32** is a **checksum**: a 4-byte number computed from the data, so a reader can tell if
  the file was damaged. Java has the same one as `java.util.zip.CRC32`. Our `crc32` function is
  about fifteen lines, and a test checks it against the standard's known answers.
- The pixels are compressed with **zlib**, the same compression Java's
  `java.util.zip.Deflater` makes. That's the only part not written by hand: the `miniz_oxide`
  library does it.
- Before compressing, each row is **filtered**: instead of the pixels, it stores the difference
  from the pixel to the left, or the one above. Neighbouring pixels are usually similar, so the
  differences are small numbers, which compress much better. `encode_png` tries all five PNG
  filters per row and keeps the best.

The result for our logo: **352 KB**, about 12 times smaller than the hex BgInfo stores.

**So far:** a PNG is a signature and checksummed chunks; filtering then zlib makes it small.

## 8. Naming a file after its contents

The PNG is saved as `picture-56850d3c6d7179b9.png`. That number is a **hash** of the file's
bytes: a short fingerprint. The same bytes always give the same hash, so:

- Importing the same `.bgi` twice gives the same file name, and `save_pictures` sees the file is
  already there and doesn't write it again.
- Two profiles with the same logo share one file.

The hash is **FNV-1a**, which is short enough to read:

```rust
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;        // a fixed starting number
    for &b in bytes {
        hash ^= b as u64;                              // mix in the byte (^ is "xor")
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3); // multiply by a fixed prime
    }
    hash
}
```

Why `wrapping_mul` and not `*`? The multiplication overflows: the answer doesn't fit in 64 bits.
In Java, `long` arithmetic silently wraps around, and that's what a hash wants. Rust treats
overflow as a mistake and stops the program in debug builds, so you have to say "wrapping is
intended" with `wrapping_mul`.

FNV-1a is fine for naming files. It's not a *security* hash: someone could deliberately make
two different files with the same hash. For anything where that matters, you'd use SHA-256.

**So far:** a hash names a file by its contents, so duplicates disappear; `wrapping_mul` says
"overflow is intended".

## 9. Testing without the real files

The tests at the bottom of `bgi.rs` and `picture.rs` don't read any real `.bgi` file. They build
small fake ones in code:

- `record`, `number` and `text` build records byte by byte.
- `dib` builds a 2×2 bitmap, `wmf` wraps it in a metafile, and `pict_group` writes that as RTF
  hex.
- `decode_png` reads a PNG back (checking every CRC and undoing the filters), so a test can
  check the pixels came out right.

Why not just commit the real files? Some contain things that shouldn't be public: a user name in
a path, or a personal photo. Fixtures built in code are also tiny, and each one tests one thing.

For the real files there are tests marked `#[ignore]`, which only run when you ask, with a file
you choose:

```bash
cd engine
BGI_FILE=../samples/14-custom-fields.bgi cargo test real_file -- --ignored --nocapture
```

The committed samples are also checked by the Python tests in [`tools/`](../../tools/), which
read every sample and write it back byte for byte:

```bash
python -I -m unittest discover -s tools -v
```

**So far:** fixtures built in code test one thing each and contain nothing private; real files
are checked by ignored tests you run on purpose.

## 10. Try it yourself

1. Run `tools/bgi_diff.py` on `samples/00-default.bgi` and `samples/01-bg-custom-xpblue.bgi`.
   Which records changed? Check the colour against `docs/bgi-format.md` (it's a COLORREF:
   `0x00BBGGRR`).
2. Work out the stride of a 10-pixel-wide, 24-bit DIB by hand, then check with the formula.
3. In `picture.rs`, the test `crc_matches_the_standard` checks `crc32(b"IEND")`. Every PNG ends
   with those same four bytes after `IEND`; open any PNG in a hex viewer and find them.
4. Change one byte in `fnv1a`'s input in a test and print both hashes. How many hex digits
   change?

Back to the [reading order](README.md#reading-order).
