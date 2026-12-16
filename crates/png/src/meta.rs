//! Ancillary metadata chunks: reading into [`Metadata`] and writing back.

use crate::chunk::write_chunk;
use tools_flate::InflateOptions;

/// Primary chromaticities and white point (`cHRM`), each value times 100,000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chromaticities {
    /// White point x, y.
    pub white: (u32, u32),
    /// Red x, y.
    pub red: (u32, u32),
    /// Green x, y.
    pub green: (u32, u32),
    /// Blue x, y.
    pub blue: (u32, u32),
}

/// An embedded ICC colour profile (`iCCP`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IccProfile {
    /// The profile's name (1 to 79 Latin-1 characters).
    pub name: String,
    /// The profile itself, decompressed.
    pub data: Vec<u8>,
}

/// Pixel density (`pHYs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalDims {
    /// Pixels per unit horizontally.
    pub x: u32,
    /// Pixels per unit vertically.
    pub y: u32,
    /// The unit is the metre; otherwise only the aspect ratio is known.
    pub per_meter: bool,
}

impl PhysicalDims {
    /// The density for a resolution in dots per inch.
    pub fn from_dpi(dpi: f64) -> PhysicalDims {
        let ppm = (dpi / 0.0254).round().clamp(0.0, u32::MAX as f64) as u32;
        PhysicalDims {
            x: ppm,
            y: ppm,
            per_meter: true,
        }
    }
}

/// How a text chunk is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextKind {
    /// `tEXt`: Latin-1, uncompressed.
    Plain,
    /// `zTXt`: Latin-1, compressed.
    Compressed,
    /// `iTXt`: UTF-8 with a language tag.
    International {
        /// Language tag (for example `en-GB`), may be empty.
        language: String,
        /// The keyword translated into that language, may be empty.
        translated_keyword: String,
        /// Whether the text is compressed.
        compressed: bool,
    },
}

/// A text chunk (`tEXt`, `zTXt` or `iTXt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChunk {
    /// The keyword, such as `Title`, `Author` or `XML:com.adobe.xmp`.
    pub keyword: String,
    /// The text.
    pub text: String,
    /// How it is stored.
    pub kind: TextKind,
}

/// Last modification time (`tIME`), in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    /// Full year, such as 2026.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 60 (leap second).
    pub second: u8,
}

/// Metadata read from, or to be written to, a PNG.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// Image gamma times 100,000 (`gAMA`).
    pub gamma: Option<u32>,
    /// Primary chromaticities (`cHRM`).
    pub chromaticities: Option<Chromaticities>,
    /// The image is sRGB with this rendering intent, 0 to 3 (`sRGB`).
    pub srgb_intent: Option<u8>,
    /// Embedded ICC profile (`iCCP`).
    pub icc_profile: Option<IccProfile>,
    /// Pixel density (`pHYs`).
    pub physical: Option<PhysicalDims>,
    /// Text chunks, in file order.
    pub text: Vec<TextChunk>,
    /// Raw EXIF (TIFF structure) from `eXIf`.
    pub exif: Option<Vec<u8>>,
    /// Last modification time (`tIME`).
    pub modified: Option<Timestamp>,
    /// The file is an animated PNG; only its default image was decoded.
    pub animated: bool,
}

impl Metadata {
    /// A copy that keeps only what changes how the image looks or prints:
    /// gamma, chromaticities, sRGB, the ICC profile and pixel density. Text,
    /// EXIF and the timestamp are dropped.
    pub fn colour_only(&self) -> Metadata {
        Metadata {
            gamma: self.gamma,
            chromaticities: self.chromaticities,
            srgb_intent: self.srgb_intent,
            icc_profile: self.icc_profile.clone(),
            physical: self.physical,
            ..Metadata::default()
        }
    }

    /// Reads one ancillary chunk into the metadata. Malformed chunks are
    /// ignored. `budget` limits the bytes that compressed chunks may inflate
    /// to, across the whole file.
    pub(crate) fn read_chunk(&mut self, ty: &[u8; 4], d: &[u8], budget: &mut usize) {
        match ty {
            b"gAMA" if d.len() == 4 => self.gamma = Some(be32(d, 0)),
            b"cHRM" if d.len() == 32 => {
                let v = |i: usize| (be32(d, i * 8), be32(d, i * 8 + 4));
                self.chromaticities = Some(Chromaticities {
                    white: v(0),
                    red: v(1),
                    green: v(2),
                    blue: v(3),
                });
            }
            b"sRGB" if d.len() == 1 && d[0] <= 3 => self.srgb_intent = Some(d[0]),
            b"pHYs" if d.len() == 9 && d[8] <= 1 => {
                self.physical = Some(PhysicalDims {
                    x: be32(d, 0),
                    y: be32(d, 4),
                    per_meter: d[8] == 1,
                });
            }
            b"iCCP" => {
                if let Some((name, [0, comp @ ..])) = keyword(d) {
                    if let Some(data) = inflate(comp, budget) {
                        self.icc_profile = Some(IccProfile { name, data });
                    }
                }
            }
            b"tEXt" => {
                if let Some((keyword, rest)) = keyword(d) {
                    if take(budget, rest.len()) {
                        self.text.push(TextChunk {
                            keyword,
                            text: latin1(rest),
                            kind: TextKind::Plain,
                        });
                    }
                }
            }
            b"zTXt" => {
                if let Some((keyword, [0, comp @ ..])) = keyword(d) {
                    if let Some(t) = inflate(comp, budget) {
                        self.text.push(TextChunk {
                            keyword,
                            text: latin1(&t),
                            kind: TextKind::Compressed,
                        });
                    }
                }
            }
            b"iTXt" => self.read_itxt(d, budget),
            b"eXIf" => {
                if take(budget, d.len()) {
                    self.exif = Some(d.to_vec());
                }
            }
            b"tIME" if d.len() == 7 => {
                let t = Timestamp {
                    year: u16::from_be_bytes([d[0], d[1]]),
                    month: d[2],
                    day: d[3],
                    hour: d[4],
                    minute: d[5],
                    second: d[6],
                };
                let valid = (1..=12).contains(&t.month) && (1..=31).contains(&t.day) && t.hour <= 23 && t.minute <= 59 && t.second <= 60;
                if valid {
                    self.modified = Some(t);
                }
            }
            b"acTL" => self.animated = true,
            _ => {}
        }
    }

    fn read_itxt(&mut self, d: &[u8], budget: &mut usize) {
        let Some((keyword, rest)) = keyword(d) else {
            return;
        };
        let [flag, method, rest @ ..] = rest else {
            return;
        };
        if *flag > 1 || (*flag == 1 && *method != 0) {
            return;
        }
        let Some(lang_end) = rest.iter().position(|&b| b == 0) else {
            return;
        };
        let language = String::from_utf8_lossy(&rest[..lang_end]).into_owned();
        let rest = &rest[lang_end + 1..];
        let Some(tk_end) = rest.iter().position(|&b| b == 0) else {
            return;
        };
        let translated_keyword = String::from_utf8_lossy(&rest[..tk_end]).into_owned();
        let body = &rest[tk_end + 1..];
        let text = if *flag == 1 {
            match inflate(body, budget) {
                Some(t) => t,
                None => return,
            }
        } else {
            if !take(budget, body.len()) {
                return;
            }
            body.to_vec()
        };
        let Ok(text) = String::from_utf8(text) else {
            return;
        };
        self.text.push(TextChunk {
            keyword,
            text,
            kind: TextKind::International {
                language,
                translated_keyword,
                compressed: *flag == 1,
            },
        });
    }

    /// Chunks that go before `PLTE`/`IDAT`.
    pub(crate) fn write_before_palette(&self, out: &mut Vec<u8>, level: u8) {
        if let Some(icc) = &self.icc_profile {
            if let Some(name) = latin1_keyword(&icc.name) {
                let mut d = name;
                d.push(0);
                d.push(0);
                d.extend(tools_flate::zlib_compress(&icc.data, level.max(6)));
                write_chunk(out, b"iCCP", &d);
            }
        } else if let Some(i) = self.srgb_intent {
            write_chunk(out, b"sRGB", &[i.min(3)]);
        }
        if let Some(g) = self.gamma {
            write_chunk(out, b"gAMA", &g.to_be_bytes());
        }
        if let Some(c) = self.chromaticities {
            let mut d = Vec::with_capacity(32);
            for (x, y) in [c.white, c.red, c.green, c.blue] {
                d.extend(x.to_be_bytes());
                d.extend(y.to_be_bytes());
            }
            write_chunk(out, b"cHRM", &d);
        }
    }

    /// Chunks that may go anywhere before `IDAT`.
    pub(crate) fn write_after_palette(&self, out: &mut Vec<u8>, level: u8) {
        if let Some(p) = self.physical {
            write_physical(out, p);
        }
        if let Some(e) = &self.exif {
            write_chunk(out, b"eXIf", e);
        }
        if let Some(t) = self.modified {
            let y = t.year.to_be_bytes();
            write_chunk(out, b"tIME", &[y[0], y[1], t.month, t.day, t.hour, t.minute, t.second]);
        }
        for t in &self.text {
            write_text(out, t, level);
        }
    }
}

pub(crate) fn write_physical(out: &mut Vec<u8>, p: PhysicalDims) {
    let mut d = Vec::with_capacity(9);
    d.extend(p.x.to_be_bytes());
    d.extend(p.y.to_be_bytes());
    d.push(u8::from(p.per_meter));
    write_chunk(out, b"pHYs", &d);
}

fn write_text(out: &mut Vec<u8>, t: &TextChunk, level: u8) {
    let Some(mut d) = latin1_keyword(&t.keyword) else {
        return;
    };
    d.push(0);
    let latin = latin1_bytes(&t.text);
    match (&t.kind, latin) {
        (TextKind::Plain, Some(body)) => {
            d.extend(body);
            write_chunk(out, b"tEXt", &d);
        }
        (TextKind::Compressed, Some(body)) => {
            d.push(0);
            d.extend(tools_flate::zlib_compress(&body, level.max(6)));
            write_chunk(out, b"zTXt", &d);
        }
        (kind, _) => {
            let (language, translated, compressed) = match kind {
                TextKind::International {
                    language,
                    translated_keyword,
                    compressed,
                } => (language.as_str(), translated_keyword.as_str(), *compressed),
                TextKind::Compressed => ("", "", true),
                TextKind::Plain => ("", "", false),
            };
            d.push(u8::from(compressed));
            d.push(0);
            d.extend(language.bytes().filter(|&b| b != 0));
            d.push(0);
            d.extend(translated.bytes().filter(|&b| b != 0));
            d.push(0);
            if compressed {
                d.extend(tools_flate::zlib_compress(t.text.as_bytes(), level.max(6)));
            } else {
                d.extend(t.text.as_bytes());
            }
            write_chunk(out, b"iTXt", &d);
        }
    }
}

fn be32(d: &[u8], at: usize) -> u32 {
    match d.get(at..at + 4) {
        Some(s) => u32::from_be_bytes([s[0], s[1], s[2], s[3]]),
        None => 0,
    }
}

fn take(budget: &mut usize, n: usize) -> bool {
    if n > *budget {
        return false;
    }
    *budget -= n;
    true
}

fn inflate(comp: &[u8], budget: &mut usize) -> Option<Vec<u8>> {
    let opts = InflateOptions {
        max_output: Some(*budget),
        lenient: false,
    };
    let out = tools_flate::zlib_decompress_with(comp, opts).ok()?;
    take(budget, out.len()).then_some(out)
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn latin1_bytes(s: &str) -> Option<Vec<u8>> {
    s.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect()
}

/// A keyword as Latin-1 bytes, if it is 1 to 79 printable characters.
fn latin1_keyword(s: &str) -> Option<Vec<u8>> {
    let b = latin1_bytes(s)?;
    let ok = (1..=79).contains(&b.len()) && b.iter().all(|&c| (32..=126).contains(&c) || c >= 161);
    ok.then_some(b)
}

/// Splits `keyword\0rest`, checking the keyword's length.
fn keyword(d: &[u8]) -> Option<(String, &[u8])> {
    let end = d.iter().position(|&b| b == 0)?;
    if !(1..=79).contains(&end) {
        return None;
    }
    Some((latin1(&d[..end]), &d[end + 1..]))
}

/// Whether a TIFF-structured EXIF block (optionally after `Exif\0\0`) has a
/// non-zero GPS IFD pointer (tag 0x8825) in IFD0.
pub(crate) fn exif_has_gps(d: &[u8]) -> bool {
    let t = d.strip_prefix(b"Exif\0\0").unwrap_or(d);
    let le = match t.get(0..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return false,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let s = t.get(o..o.checked_add(2)?)?;
        Some(if le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let s = t.get(o..o.checked_add(4)?)?;
        let a = [s[0], s[1], s[2], s[3]];
        Some(if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    };
    let Some(ifd) = u32_at(4) else { return false };
    let ifd = ifd as usize;
    let Some(count) = u16_at(ifd) else {
        return false;
    };
    for k in 0..count as usize {
        let e = ifd.saturating_add(2 + k * 12);
        let (Some(tag), Some(val)) = (u16_at(e), u32_at(e + 8)) else {
            return false;
        };
        if tag == 0x8825 && val > 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exif_gps_pointer() {
        // Little-endian TIFF, IFD0 at 8 with one entry: tag 0x8825, LONG, 1, value 26.
        let mut t = b"II*\0\x08\0\0\0\x01\0".to_vec();
        t.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0]);
        assert!(exif_has_gps(&t));
        let mut no = t.clone();
        no[10] = 0x12;
        no[11] = 0x01;
        assert!(!exif_has_gps(&no));
        assert!(!exif_has_gps(&t[..15]));
        assert!(!exif_has_gps(b"MM\0*\xff\xff\xff\xff"));
        assert!(!exif_has_gps(&[]));
    }

    #[test]
    fn simple_chunks_parse() {
        let mut m = Metadata::default();
        let mut budget = 1000;
        m.read_chunk(b"gAMA", &45455u32.to_be_bytes(), &mut budget);
        m.read_chunk(b"sRGB", &[0], &mut budget);
        m.read_chunk(b"sRGB", &[9], &mut budget); // ignored, keeps 0
        m.read_chunk(b"pHYs", &[0, 0, 0x0B, 0x13, 0, 0, 0x0B, 0x13, 1], &mut budget);
        m.read_chunk(b"tEXt", b"Title\0Caf\xe9", &mut budget);
        m.read_chunk(b"tEXt", b"\0no keyword", &mut budget);
        m.read_chunk(b"tIME", &[0x07, 0xEA, 12, 16, 10, 30, 0], &mut budget);
        m.read_chunk(b"iTXt", b"Author\0\0\0en\0Autor\0J\xc3\xbcrgen", &mut budget);
        assert_eq!(m.gamma, Some(45455));
        assert_eq!(m.srgb_intent, Some(0));
        assert_eq!(
            m.physical,
            Some(PhysicalDims {
                x: 2835,
                y: 2835,
                per_meter: true
            })
        );
        assert_eq!(m.text.len(), 2);
        assert_eq!(m.text[0].text, "Café");
        assert_eq!(m.text[1].text, "Jürgen");
        assert_eq!(m.modified.map(|t| t.year), Some(2026));
        assert_eq!(PhysicalDims::from_dpi(72.0).x, 2835);
    }

    #[test]
    fn budget_limits_text() {
        let mut m = Metadata::default();
        let mut budget = 3;
        m.read_chunk(b"tEXt", b"Title\0long text", &mut budget);
        assert!(m.text.is_empty());
    }
}
