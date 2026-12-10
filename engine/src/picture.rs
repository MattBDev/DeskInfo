//! # Pictures from BgInfo files
//!
//! BgInfo keeps an inserted picture inside its RTF text, written out as hexadecimal digits (see
//! `docs/bgi-format.md`). The picture itself comes in one of a few wrappings:
//!
//! - `\pngblip` and `\jpegblip`: a normal PNG or JPEG file. We keep it as it is.
//! - `\dibitmap`: a "device-independent bitmap" (DIB), the pixel layout inside a `.bmp` file.
//! - `\wmetafile`: a Windows Metafile. A metafile is a recording of drawing commands. The ones
//!   RichEdit writes when you insert a picture hold a single "draw this bitmap" command with a
//!   DIB inside, so we take the DIB out.
//!
//! DIBs are uncompressed, so we save them as PNG, which is lossless and usually much smaller.
//! Metafiles made of real drawing commands (lines, shapes) and their successor EMF are legacy
//! vector formats (SVG replaced them), and DeskInfo doesn't draw them.
//!
//! Everything here is plain byte handling, so it runs (and is tested) on any platform. Bits and
//! shifts, the bitmap header and the PNG format are explained in the guide's side trip
//! [Reading a file format nobody documented](../../docs/guide/bgi-import.md).

/// A picture ready to be saved as a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// The file extension: "png" or "jpg".
    pub extension: &'static str,
}

/// Turns the bytes of an RTF `\pict` group into a picture file. `format` is the RTF word that
/// says what the bytes are: "pngblip", "jpegblip", "dibitmap", "wmetafile"...
pub fn from_rtf(format: &str, data: &[u8]) -> Result<Picture, String> {
    match format {
        "pngblip" => Ok(Picture {
            bytes: data.to_vec(),
            extension: "png",
        }),
        "jpegblip" => Ok(Picture {
            bytes: data.to_vec(),
            extension: "jpg",
        }),
        "dibitmap" => png_from_dib(data),
        "wmetafile" => png_from_dib(dib_in_metafile(data)?),
        "emfblip" => {
            Err("it's an EMF drawing, a legacy vector format DeskInfo doesn't draw".into())
        }
        "wbitmap" => Err("it's an old device-dependent bitmap DeskInfo can't read".into()),
        _ => Err("its picture format isn't one DeskInfo knows".into()),
    }
}

fn png_from_dib(dib: &[u8]) -> Result<Picture, String> {
    Ok(Picture {
        bytes: dib_to_png(dib)?,
        extension: "png",
    })
}

/// A 64-bit FNV-1a hash: a quick fingerprint of some bytes. Imported pictures are named after
/// it, so importing the same picture twice gives the same file instead of a copy.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

// ---------------------------------------------------------------------------------------------
// Reading little-endian numbers. `get` returns `None` instead of panicking when a broken file is
// too short.

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

// ---------------------------------------------------------------------------------------------
// Windows Metafiles

/// The optional "placeable" header some metafiles start with.
const PLACEABLE_KEY: u32 = 0x9AC6_CDD7;
const PLACEABLE_HEADER_BYTES: usize = 22;
/// The record numbers that carry a DIB, and how many bytes of other values come before it.
/// Each record starts with its size (4 bytes) and its number (2 bytes).
const DIB_RECORDS: [(u16, usize); 3] = [
    (0x0F43, 22), // META_STRETCHDIB: raster op, colour use, 8 coordinates
    (0x0B41, 20), // META_DIBSTRETCHBLT: raster op, 8 coordinates
    (0x0940, 16), // META_DIBBITBLT: raster op, 6 coordinates
];
const META_EOF: u16 = 0;

/// Finds the DIB inside a metafile made by inserting a picture.
fn dib_in_metafile(wmf: &[u8]) -> Result<&[u8], String> {
    let broken = || "its metafile is damaged".to_string();
    let mut at = 0;
    if u32_at(wmf, 0) == Some(PLACEABLE_KEY) {
        at = PLACEABLE_HEADER_BYTES;
    }
    // The metafile header says how long it is, in 2-byte "words".
    let header_words = u16_at(wmf, at + 2).ok_or_else(broken)? as usize;
    at += header_words * 2;
    while at < wmf.len() {
        let words = u32_at(wmf, at).ok_or_else(broken)? as usize;
        let function = u16_at(wmf, at + 4).ok_or_else(broken)?;
        if function == META_EOF || words < 3 {
            break;
        }
        let end = at.checked_add(words * 2).ok_or_else(broken)?;
        let record = wmf.get(at..end).ok_or_else(broken)?;
        for (number, skip) in DIB_RECORDS {
            // Without a DIB these records are shorter than `6 + skip` bytes.
            if function == number && record.len() > 6 + skip {
                return Ok(&record[6 + skip..]);
            }
        }
        at = end;
    }
    Err("it's a Windows Metafile drawing, a legacy vector format DeskInfo doesn't draw".into())
}

// ---------------------------------------------------------------------------------------------
// DIBs

/// `biCompression` for plain, uncompressed pixels.
const BI_RGB: u32 = 0;

/// Converts a DIB (a BITMAPINFOHEADER, maybe a palette, then the pixels) to a PNG file.
pub fn dib_to_png(dib: &[u8]) -> Result<Vec<u8>, String> {
    let broken = || "its bitmap is damaged".to_string();
    let header_size = u32_at(dib, 0).ok_or_else(broken)? as usize;
    let width = i32_at(dib, 4).ok_or_else(broken)?;
    let height = i32_at(dib, 8).ok_or_else(broken)?;
    let bits = u16_at(dib, 14).ok_or_else(broken)? as usize;
    let compression = u32_at(dib, 16).ok_or_else(broken)?;
    let colors_used = u32_at(dib, 32).ok_or_else(broken)? as usize;
    if header_size < 40 || width <= 0 || height == 0 {
        return Err(broken());
    }
    if compression != BI_RGB || ![1, 4, 8, 24, 32].contains(&bits) {
        return Err("its bitmap uses a compression DeskInfo can't read".into());
    }

    let width = width as usize;
    // A positive height means the rows are stored bottom-up, a negative one top-down.
    let bottom_up = height > 0;
    let height = height.unsigned_abs() as usize;

    // Pictures with up to 256 colours store a palette: 4 bytes (blue, green, red, unused) each.
    let palette_len = if bits <= 8 {
        if colors_used == 0 {
            1 << bits
        } else {
            colors_used
        }
    } else {
        0
    };
    let palette = dib
        .get(header_size..header_size + palette_len * 4)
        .ok_or_else(broken)?;
    let pixels = &dib[header_size + palette_len * 4..];
    // Every row is padded to a multiple of 4 bytes.
    let stride = (width * bits).div_ceil(32) * 4;
    if pixels.len() < stride * height {
        return Err(broken());
    }

    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row_index = if bottom_up { height - 1 - y } else { y };
        let row = &pixels[row_index * stride..(row_index + 1) * stride];
        for x in 0..width {
            let (b, g, r, a) = match bits {
                32 => (row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]),
                24 => (row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255),
                _ => {
                    // 1, 4 or 8 bits: an index into the palette, packed from the high bits.
                    let bit = x * bits;
                    let byte = row[bit / 8];
                    let shift = 8 - bits - (bit % 8);
                    let index = ((byte >> shift) as usize) & ((1 << bits) - 1);
                    let p = palette.get(index * 4..index * 4 + 3).ok_or_else(broken)?;
                    (p[0], p[1], p[2], 255)
                }
            };
            rgba.extend([r, g, b, a]);
        }
    }

    // A 32-bit DIB's fourth byte is usually unused and 0. Only when some pixel has a non-zero
    // value is it really transparency.
    // Every fourth byte, starting at index 3, is an alpha byte.
    let has_alpha = bits == 32 && rgba.iter().skip(3).step_by(4).any(|&a| a != 0);
    if bits == 32 && !has_alpha {
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    Ok(encode_png(width as u32, height as u32, &rgba, has_alpha))
}

// ---------------------------------------------------------------------------------------------
// PNG

/// Writes a PNG file from RGBA pixels (4 bytes per pixel, rows top-down). With `alpha` false,
/// the alpha bytes are dropped and the file stores RGB only, which is smaller.
pub fn encode_png(width: u32, height: u32, rgba: &[u8], alpha: bool) -> Vec<u8> {
    let channels = if alpha { 4 } else { 3 };
    let row_bytes = width as usize * channels;
    let rows: Vec<Vec<u8>> = rgba
        .chunks_exact(width as usize * 4)
        .map(|row| {
            if alpha {
                row.to_vec()
            } else {
                // Keep red, green and blue; drop every fourth byte (alpha).
                row.iter()
                    .enumerate()
                    .filter(|(i, _)| i % 4 != 3)
                    .map(|(_, &b)| b)
                    .collect()
            }
        })
        .collect();

    // Each row starts with a "filter" byte. A filter stores differences from neighbouring
    // pixels instead of the pixels, which compresses better. We try all five and keep the one
    // whose bytes are closest to 0, the usual rule of thumb.
    let mut filtered = Vec::with_capacity((row_bytes + 1) * rows.len());
    let empty = vec![0; row_bytes];
    for (y, row) in rows.iter().enumerate() {
        let above = if y == 0 { &empty } else { &rows[y - 1] };
        let best = (0..5u8)
            .map(|kind| filter_row(kind, row, above, channels))
            .min_by_key(|candidate| {
                candidate[1..]
                    .iter()
                    .map(|&b| (b as i8).unsigned_abs() as u32)
                    .sum::<u32>()
            })
            .expect("five candidates");
        filtered.extend(best);
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&filtered, 9);

    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    let color_type = if alpha { 6 } else { 2 }; // RGBA or RGB
    header.extend([8, color_type, 0, 0, 0]); // 8 bits per channel, no interlacing
    write_chunk(&mut png, b"IHDR", &header);
    write_chunk(&mut png, b"IDAT", &compressed);
    write_chunk(&mut png, b"IEND", &[]);
    png
}

/// One row with PNG filter `kind` applied, starting with the filter byte.
fn filter_row(kind: u8, row: &[u8], above: &[u8], channels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(row.len() + 1);
    out.push(kind);
    for i in 0..row.len() {
        let left = if i >= channels { row[i - channels] } else { 0 };
        let up = above[i];
        let up_left = if i >= channels {
            above[i - channels]
        } else {
            0
        };
        let predicted = match kind {
            0 => 0,
            1 => left,
            2 => up,
            3 => ((left as u16 + up as u16) / 2) as u8,
            _ => paeth(left, up, up_left),
        };
        out.push(row[i].wrapping_sub(predicted));
    }
    out
}

/// PNG's "Paeth" predictor: whichever neighbour is closest to left + up - up_left.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = (
        (p - a as i16).abs(),
        (p - b as i16).abs(),
        (p - c as i16).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// A PNG chunk: length, 4-letter type, data, and a CRC-32 checksum of the type and data.
fn write_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    png.extend(kind);
    png.extend(data);
    png.extend(crc32(&[kind.as_slice(), data].concat()).to_be_bytes());
}

/// CRC-32, the checksum PNG uses, computed bit by bit. Pictures are small enough that a lookup
/// table isn't worth it.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A DIB of `width` × `height` pixels, `bits` per pixel, rows bottom-up, built from
    /// top-down rows of already-packed bytes.
    pub(crate) fn dib(
        width: i32,
        height: i32,
        bits: u16,
        palette: &[u8],
        rows: &[&[u8]],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(40u32.to_le_bytes());
        out.extend(width.to_le_bytes());
        out.extend(height.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(bits.to_le_bytes());
        out.extend([0u8; 16]); // compression, image size, resolution
        out.extend(((palette.len() / 4) as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(palette);
        for row in rows.iter().rev() {
            let mut row = row.to_vec();
            while row.len() % 4 != 0 {
                row.push(0);
            }
            out.extend(row);
        }
        out
    }

    /// A metafile with one META_STRETCHDIB record holding `dib`.
    pub(crate) fn wmf(dib: &[u8]) -> Vec<u8> {
        let mut record = Vec::new();
        record.extend([0u8; 22]); // raster op, colour use, coordinates
        record.extend(dib);
        if record.len() % 2 == 1 {
            record.push(0);
        }
        let mut out = Vec::new();
        out.extend(1u16.to_le_bytes()); // in memory
        out.extend(9u16.to_le_bytes()); // header: 9 words
        out.extend([0u8; 14]);
        out.extend((((record.len() + 6) / 2) as u32).to_le_bytes());
        out.extend(0x0F43u16.to_le_bytes());
        out.extend(record);
        out.extend(3u32.to_le_bytes());
        out.extend(0u16.to_le_bytes()); // EOF
        out
    }

    /// Reads a PNG back: (width, height, colour type, unfiltered rows).
    pub(crate) fn decode_png(png: &[u8]) -> (u32, u32, u8, Vec<Vec<u8>>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let (mut at, mut idat, mut head) = (8, Vec::new(), (0, 0, 0));
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind = &png[at + 4..at + 8];
            let data = &png[at + 8..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&png[at + 4..at + 8 + len]), "CRC of {kind:?}");
            match kind {
                b"IHDR" => {
                    head = (
                        u32::from_be_bytes(data[0..4].try_into().unwrap()),
                        u32::from_be_bytes(data[4..8].try_into().unwrap()),
                        data[9],
                    )
                }
                b"IDAT" => idat.extend(data),
                _ => {}
            }
            at += 12 + len;
        }
        let channels = if head.2 == 6 { 4 } else { 3 };
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).unwrap();
        let stride = head.0 as usize * channels + 1;
        let mut rows: Vec<Vec<u8>> = Vec::new();
        for chunk in raw.chunks_exact(stride) {
            let (kind, data) = (chunk[0], &chunk[1..]);
            let above = rows.last().cloned().unwrap_or(vec![0; data.len()]);
            let mut row = vec![0u8; data.len()];
            for i in 0..data.len() {
                let left = if i >= channels { row[i - channels] } else { 0 };
                let up_left = if i >= channels {
                    above[i - channels]
                } else {
                    0
                };
                let predicted = match kind {
                    0 => 0,
                    1 => left,
                    2 => above[i],
                    3 => ((left as u16 + above[i] as u16) / 2) as u8,
                    _ => paeth(left, above[i], up_left),
                };
                row[i] = data[i].wrapping_add(predicted);
            }
            rows.push(row);
        }
        (head.0, head.1, head.2, rows)
    }

    #[test]
    fn crc_matches_the_standard() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn colour_dib_in_a_metafile() {
        // 2×2, 24 bits: top row red, green; bottom row blue, white. Stored as BGR.
        let dib = dib(
            2,
            2,
            24,
            &[],
            &[&[0, 0, 255, 0, 255, 0], &[255, 0, 0, 255, 255, 255]],
        );
        let picture = from_rtf("wmetafile", &wmf(&dib)).unwrap();
        assert_eq!(picture.extension, "png");
        let (w, h, color_type, rows) = decode_png(&picture.bytes);
        assert_eq!((w, h, color_type), (2, 2, 2));
        assert_eq!(
            rows,
            [vec![255, 0, 0, 0, 255, 0], vec![0, 0, 255, 255, 255, 255]]
        );
    }

    #[test]
    fn palette_and_alpha_dibs() {
        // 1 bit per pixel: palette black, yellow; pixels 0b10 = yellow, black.
        let mono = dib(2, 1, 1, &[0, 0, 0, 0, 0, 255, 255, 0], &[&[0b1000_0000]]);
        let (_, _, _, rows) = decode_png(&dib_to_png(&mono).unwrap());
        assert_eq!(rows, [vec![255, 255, 0, 0, 0, 0]]);

        // 32 bits with a half-transparent pixel keeps its alpha.
        let see_through = dib(1, 1, 32, &[], &[&[10, 20, 30, 128]]);
        let (_, _, color_type, rows) = decode_png(&dib_to_png(&see_through).unwrap());
        assert_eq!(color_type, 6);
        assert_eq!(rows, [vec![30, 20, 10, 128]]);

        // 32 bits with only zeros in the fourth byte is opaque.
        let opaque = dib(1, 1, 32, &[], &[&[10, 20, 30, 0]]);
        assert_eq!(decode_png(&dib_to_png(&opaque).unwrap()).2, 2);
    }

    #[test]
    fn formats_kept_and_refused() {
        let png = encode_png(1, 1, &[1, 2, 3, 255], false);
        assert_eq!(from_rtf("pngblip", &png).unwrap().bytes, png);
        assert_eq!(from_rtf("jpegblip", b"\xFF\xD8").unwrap().extension, "jpg");
        assert!(from_rtf("emfblip", b"").is_err());
        // A metafile with no bitmap in it: just the header and EOF.
        let mut vector = wmf(&[]);
        vector.truncate(18);
        vector.extend(3u32.to_le_bytes());
        vector.extend(0u16.to_le_bytes());
        assert!(
            from_rtf("wmetafile", &vector)
                .unwrap_err()
                .contains("vector")
        );
        assert!(from_rtf("dibitmap", &[1, 2, 3]).is_err());
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}

#[cfg(test)]
mod real_file {
    /// `BGI_FILE=path PNG_OUT=out.png cargo test picture_from_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn picture_from_real_file() {
        let bytes = std::fs::read(std::env::var("BGI_FILE").unwrap()).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let start = text.find("\\pichgoal").unwrap();
        let hex_start = text[start..].find(' ').unwrap() + start + 1;
        let hex_end = text[hex_start..].find('}').unwrap() + hex_start;
        let hex: Vec<u8> = text[hex_start..hex_end]
            .bytes()
            .filter(u8::is_ascii_hexdigit)
            .collect();
        let data: Vec<u8> = hex
            .chunks(2)
            .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
            .collect();
        let started = std::time::Instant::now();
        let picture = super::from_rtf("wmetafile", &data).unwrap();
        println!(
            "hex {} bytes, metafile {} bytes, png {} bytes, {:?}",
            hex.len(),
            data.len(),
            picture.bytes.len(),
            started.elapsed()
        );
        std::fs::write(std::env::var("PNG_OUT").unwrap(), &picture.bytes).unwrap();
    }
}
