//! Fixed-layout tables: `head`, `hhea`, `maxp`, `OS/2`, `post`, `hmtx`, `name`.

use crate::error::{Error, Result};
use crate::reader::{i16_at, u16_at, Reader};

/// The `head` table.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// Font revision (16.16 fixed).
    pub font_revision: f32,
    /// Stored whole-font checksum adjustment.
    pub checksum_adjustment: u32,
    /// Flags bit field.
    pub flags: u16,
    /// Design units per em (16 to 16384).
    pub units_per_em: u16,
    /// Bounding box of all glyphs: x minimum.
    pub x_min: i16,
    /// Bounding box of all glyphs: y minimum.
    pub y_min: i16,
    /// Bounding box of all glyphs: x maximum.
    pub x_max: i16,
    /// Bounding box of all glyphs: y maximum.
    pub y_max: i16,
    /// Mac style bits (bit 0 bold, bit 1 italic).
    pub mac_style: u16,
    /// Smallest readable size in pixels.
    pub lowest_rec_ppem: u16,
    /// 0 for short `loca` offsets, 1 for long.
    pub index_to_loc_format: i16,
}

impl Head {
    /// Parses a `head` table.
    pub fn parse(d: &[u8]) -> Result<Head> {
        if d.len() < 54 {
            return Err(Error::Truncated("head table"));
        }
        let mut r = Reader::new(d, "head table");
        r.skip(4)?;
        let font_revision = r.fixed()?;
        let checksum_adjustment = r.u32()?;
        if r.u32()? != 0x5F0F_3CF5 {
            // Some fonts carry a wrong magic number; be lenient.
        }
        let flags = r.u16()?;
        let mut units_per_em = r.u16()?;
        if !(16..=16384).contains(&units_per_em) {
            // Out-of-spec value: fall back to the common 1000 rather than fail.
            units_per_em = 1000;
        }
        r.skip(16)?;
        let x_min = r.i16()?;
        let y_min = r.i16()?;
        let x_max = r.i16()?;
        let y_max = r.i16()?;
        let mac_style = r.u16()?;
        let lowest_rec_ppem = r.u16()?;
        r.skip(2)?;
        let index_to_loc_format = r.i16()?;
        Ok(Head {
            font_revision,
            checksum_adjustment,
            flags,
            units_per_em,
            x_min,
            y_min,
            x_max,
            y_max,
            mac_style,
            lowest_rec_ppem,
            index_to_loc_format,
        })
    }
}

/// The `hhea` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hhea {
    /// Typographic ascent.
    pub ascender: i16,
    /// Typographic descent (negative below the baseline).
    pub descender: i16,
    /// Typographic line gap.
    pub line_gap: i16,
    /// Largest advance width.
    pub advance_width_max: u16,
    /// Smallest left side bearing.
    pub min_left_side_bearing: i16,
    /// Smallest right side bearing.
    pub min_right_side_bearing: i16,
    /// Largest `lsb + (xMax - xMin)`.
    pub x_max_extent: i16,
    /// Caret slope rise.
    pub caret_slope_rise: i16,
    /// Caret slope run.
    pub caret_slope_run: i16,
    /// Number of entries with an advance in `hmtx`.
    pub number_of_hmetrics: u16,
}

impl Hhea {
    /// Parses an `hhea` table.
    pub fn parse(d: &[u8]) -> Result<Hhea> {
        if d.len() < 36 {
            return Err(Error::Truncated("hhea table"));
        }
        Ok(Hhea {
            ascender: i16_at(d, 4)?,
            descender: i16_at(d, 6)?,
            line_gap: i16_at(d, 8)?,
            advance_width_max: u16_at(d, 10)?,
            min_left_side_bearing: i16_at(d, 12)?,
            min_right_side_bearing: i16_at(d, 14)?,
            x_max_extent: i16_at(d, 16)?,
            caret_slope_rise: i16_at(d, 18)?,
            caret_slope_run: i16_at(d, 20)?,
            number_of_hmetrics: u16_at(d, 34)?,
        })
    }
}

/// The `maxp` table (only the fields this crate uses).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Maxp {
    /// Table version: `0x00005000` for CFF fonts, `0x00010000` for TrueType.
    pub version: u32,
    /// Number of glyphs in the font.
    pub num_glyphs: u16,
    /// Largest number of points in a simple glyph (version 1 only).
    pub max_points: u16,
    /// Largest number of contours in a simple glyph (version 1 only).
    pub max_contours: u16,
    /// Largest component nesting depth (version 1 only).
    pub max_component_depth: u16,
}

impl Maxp {
    /// Parses a `maxp` table.
    pub fn parse(d: &[u8]) -> Result<Maxp> {
        let mut r = Reader::new(d, "maxp table");
        let version = r.u32()?;
        let num_glyphs = r.u16()?;
        let (max_points, max_contours, max_component_depth) = if version >= 0x0001_0000 && d.len() >= 32 {
            (u16_at(d, 6)?, u16_at(d, 8)?, u16_at(d, 30)?)
        } else {
            (0, 0, 0)
        };
        Ok(Maxp {
            version,
            num_glyphs,
            max_points,
            max_contours,
            max_component_depth,
        })
    }
}

/// The `OS/2` table. Fields missing from older versions read as 0.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Os2 {
    /// Table version (0 to 5).
    pub version: u16,
    /// Average weighted advance width.
    pub x_avg_char_width: i16,
    /// Weight class: 100 thin to 900 black, 400 regular, 700 bold.
    pub weight_class: u16,
    /// Width class: 1 ultra-condensed to 9 ultra-expanded, 5 normal.
    pub width_class: u16,
    /// Embedding licensing bits.
    pub fs_type: u16,
    /// Strikeout stroke thickness.
    pub strikeout_size: i16,
    /// Strikeout position above the baseline.
    pub strikeout_position: i16,
    /// IBM font family class (high byte class, low byte subclass).
    pub family_class: i16,
    /// PANOSE classification bytes.
    pub panose: [u8; 10],
    /// Unicode range bits.
    pub unicode_range: [u32; 4],
    /// Vendor tag.
    pub vendor_id: [u8; 4],
    /// Selection bits (bit 0 italic, bit 5 bold, bit 6 regular, bit 7 use typo metrics).
    pub fs_selection: u16,
    /// Smallest BMP code point mapped.
    pub first_char_index: u16,
    /// Largest BMP code point mapped.
    pub last_char_index: u16,
    /// Typographic ascender.
    pub typo_ascender: i16,
    /// Typographic descender.
    pub typo_descender: i16,
    /// Typographic line gap.
    pub typo_line_gap: i16,
    /// Windows clipping ascent.
    pub win_ascent: u16,
    /// Windows clipping descent (positive below the baseline).
    pub win_descent: u16,
    /// Code page bits (version 1 and later).
    pub code_page_range: [u32; 2],
    /// Height of lowercase x (version 2 and later; 0 if absent).
    pub x_height: i16,
    /// Height of capital letters (version 2 and later; 0 if absent).
    pub cap_height: i16,
}

impl Os2 {
    /// Parses an `OS/2` table. At least the 68-byte core is required.
    pub fn parse(d: &[u8]) -> Result<Os2> {
        if d.len() < 68 {
            return Err(Error::Truncated("OS/2 table"));
        }
        let mut panose = [0u8; 10];
        panose.copy_from_slice(&d[32..42]);
        let mut unicode_range = [0u32; 4];
        for (i, u) in unicode_range.iter_mut().enumerate() {
            *u = crate::reader::u32_at(d, 42 + i * 4)?;
        }
        let opt = |off: usize| i16_at(d, off).unwrap_or(0);
        let optu = |off: usize| u16_at(d, off).unwrap_or(0);
        let version = u16_at(d, 0)?;
        let (code_page_range, x_height, cap_height) = (
            if version >= 1 && d.len() >= 86 {
                [crate::reader::u32_at(d, 78)?, crate::reader::u32_at(d, 82)?]
            } else {
                [0, 0]
            },
            if version >= 2 && d.len() >= 90 { opt(86) } else { 0 },
            if version >= 2 && d.len() >= 90 { opt(88) } else { 0 },
        );
        Ok(Os2 {
            version,
            x_avg_char_width: i16_at(d, 2)?,
            weight_class: u16_at(d, 4)?,
            width_class: u16_at(d, 6)?,
            fs_type: u16_at(d, 8)?,
            strikeout_size: i16_at(d, 26)?,
            strikeout_position: i16_at(d, 28)?,
            family_class: i16_at(d, 30)?,
            panose,
            unicode_range,
            vendor_id: [d[58], d[59], d[60], d[61]],
            fs_selection: u16_at(d, 62)?,
            first_char_index: u16_at(d, 64)?,
            last_char_index: u16_at(d, 66)?,
            typo_ascender: opt(68),
            typo_descender: opt(70),
            typo_line_gap: opt(72),
            win_ascent: optu(74),
            win_descent: optu(76),
            code_page_range,
            x_height,
            cap_height,
        })
    }
}

/// The header of the `post` table.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    /// Table version (1.0, 2.0, 2.5, 3.0 as 16.16 fixed bits).
    pub version: u32,
    /// Italic angle in degrees counter-clockwise from vertical.
    pub italic_angle: f32,
    /// Underline position.
    pub underline_position: i16,
    /// Underline thickness.
    pub underline_thickness: i16,
    /// Whether the font is monospaced.
    pub is_fixed_pitch: bool,
}

impl Post {
    /// Parses the 32-byte `post` header.
    pub fn parse(d: &[u8]) -> Result<Post> {
        let mut r = Reader::new(d, "post table");
        let version = r.u32()?;
        let italic_angle = r.fixed()?;
        let underline_position = r.i16()?;
        let underline_thickness = r.i16()?;
        let is_fixed_pitch = r.u32()? != 0;
        Ok(Post {
            version,
            italic_angle,
            underline_position,
            underline_thickness,
            is_fixed_pitch,
        })
    }
}

/// Horizontal metrics (`hmtx` with `hhea.numberOfHMetrics`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hmtx<'a> {
    data: &'a [u8],
    num_metrics: u16,
}

impl<'a> Hmtx<'a> {
    pub fn new(data: &'a [u8], num_metrics: u16, num_glyphs: u16) -> Result<Self> {
        // Clamp to what the table holds; a short table only loses metrics.
        let held = (data.len() / 4).min(u16::MAX as usize) as u16;
        let num_metrics = num_metrics.min(held).min(num_glyphs.max(1));
        if num_metrics == 0 && num_glyphs > 0 {
            return Err(Error::Malformed("hmtx has no advance widths"));
        }
        Ok(Hmtx { data, num_metrics })
    }

    #[cfg(test)]
    pub fn num_metrics(&self) -> u16 {
        self.num_metrics
    }

    pub fn advance(&self, g: u16) -> u16 {
        let i = g.min(self.num_metrics.saturating_sub(1)) as usize;
        u16_at(self.data, i * 4).unwrap_or(0)
    }

    pub fn lsb(&self, g: u16) -> i16 {
        let n = self.num_metrics as usize;
        let g = g as usize;
        if g < n {
            i16_at(self.data, g * 4 + 2).unwrap_or(0)
        } else {
            i16_at(self.data, n * 4 + (g - n) * 2).unwrap_or(0)
        }
    }
}

/// Decoded names from the `name` table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// Family name (name 16 if present, else name 1).
    pub family: Option<String>,
    /// Subfamily or style name (name 17 if present, else name 2).
    pub subfamily: Option<String>,
    /// Full name (name 4).
    pub full_name: Option<String>,
    /// PostScript name (name 6).
    pub postscript_name: Option<String>,
    /// Copyright notice (name 0).
    pub copyright: Option<String>,
    /// Version string (name 5).
    pub version: Option<String>,
}

/// Mac Roman bytes 0x80..=0xFF as Unicode.
const MAC_ROMAN: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA,
    0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0,
    0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264,
    0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A,
    0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D, 0x2018,
    0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2,
    0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6,
    0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

/// Maps a Unicode character to its Mac Roman byte, if it has one.
pub(crate) fn mac_roman_from_char(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 {
        return Some(u as u8);
    }
    MAC_ROMAN.iter().position(|&m| m as u32 == u).map(|i| 0x80 + i as u8)
}

/// Decodes Mac Roman bytes.
pub fn decode_mac_roman(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                b as char
            } else {
                char::from_u32(MAC_ROMAN[(b - 0x80) as usize] as u32).unwrap_or('\u{FFFD}')
            }
        })
        .collect()
}

/// Decodes UTF-16BE; unpaired surrogates become U+FFFD.
pub fn decode_utf16be(bytes: &[u8]) -> String {
    let units = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

/// One record of the `name` table.
#[derive(Clone, Copy, Debug)]
struct NameRecord {
    platform: u16,
    encoding: u16,
    language: u16,
    name_id: u16,
    length: u16,
    offset: u16,
}

/// Finds and decodes name `id`, preferring Windows English, then any
/// Windows or Unicode record, then Mac Roman.
pub(crate) fn find_name(table: &[u8], id: u16) -> Option<String> {
    let mut r = Reader::new(table, "name table");
    let _format = r.u16().ok()?;
    let count = r.u16().ok()?;
    let string_offset = r.u16().ok()? as usize;
    let mut best: Option<(u8, NameRecord)> = None;
    for _ in 0..count {
        let rec = NameRecord {
            platform: r.u16().ok()?,
            encoding: r.u16().ok()?,
            language: r.u16().ok()?,
            name_id: r.u16().ok()?,
            length: r.u16().ok()?,
            offset: r.u16().ok()?,
        };
        if rec.name_id != id || rec.length == 0 {
            continue;
        }
        let rank = match (rec.platform, rec.encoding, rec.language) {
            (3, 1 | 10, 0x409) => 0,
            (3, 1 | 10, _) => 1,
            (0, _, _) => 2,
            (1, 0, 0) => 3,
            (1, 0, _) => 4,
            (3, 0, _) => 5,
            _ => continue,
        };
        if best.as_ref().is_none_or(|(b, _)| rank < *b) {
            best = Some((rank, rec));
        }
    }
    let (_, rec) = best?;
    let start = string_offset.checked_add(rec.offset as usize)?;
    let bytes = table.get(start..start.checked_add(rec.length as usize)?)?;
    let s = if rec.platform == 1 {
        decode_mac_roman(bytes)
    } else {
        decode_utf16be(bytes)
    };
    let s = s.trim_end_matches('\0').to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roman() {
        assert_eq!(decode_mac_roman(b"Caf\x8e \xa9"), "Café ©");
        assert_eq!(mac_roman_from_char('é'), Some(0x8e));
        assert_eq!(mac_roman_from_char('A'), Some(b'A'));
        assert_eq!(mac_roman_from_char('ア'), None);
    }

    #[test]
    fn utf16() {
        assert_eq!(decode_utf16be(&[0, b'A', 0xD8, 0x3D, 0xDE, 0x00]), "A😀");
        assert_eq!(decode_utf16be(&[0xD8, 0x3D, 0, b'B']), "\u{FFFD}B");
    }

    fn name_table(records: &[(u16, u16, u16, u16, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut strings = Vec::new();
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&(records.len() as u16).to_be_bytes());
        out.extend_from_slice(&(6 + 12 * records.len() as u16).to_be_bytes());
        for &(p, e, l, id, s) in records {
            for v in [p, e, l, id, s.len() as u16, strings.len() as u16] {
                out.extend_from_slice(&v.to_be_bytes());
            }
            strings.extend_from_slice(s);
        }
        out.extend_from_slice(&strings);
        out
    }

    #[test]
    fn name_preference() {
        let t = name_table(&[
            (1, 0, 0, 1, b"Mac Name"),
            (3, 1, 0x407, 1, &[0, b'D', 0, b'e']),
            (3, 1, 0x409, 1, &[0, b'E', 0, b'n']),
            (1, 0, 0, 4, b"Only \x8e"),
        ]);
        assert_eq!(find_name(&t, 1).as_deref(), Some("En"));
        assert_eq!(find_name(&t, 4).as_deref(), Some("Only é"));
        assert_eq!(find_name(&t, 6), None);
        // Record pointing past the end.
        let mut bad = name_table(&[(3, 1, 0x409, 1, b"\0A")]);
        bad.truncate(bad.len() - 1);
        assert_eq!(find_name(&bad, 1), None);
    }

    #[test]
    fn short_tables() {
        assert!(Head::parse(&[0; 53]).is_err());
        assert!(Hhea::parse(&[0; 35]).is_err());
        assert!(Os2::parse(&[0; 67]).is_err());
        assert!(Maxp::parse(&[0; 5]).is_err());
        assert!(Post::parse(&[0; 15]).is_err());
        let os2 = Os2::parse(&[0; 68]).unwrap();
        assert_eq!(os2.cap_height, 0);
    }

    #[test]
    fn hmtx_lookup() {
        let d = [0, 100, 0, 5, 0, 200, 255, 255, 0, 7, 0, 8];
        let h = Hmtx::new(&d, 2, 4).unwrap();
        assert_eq!(h.advance(0), 100);
        assert_eq!(h.advance(1), 200);
        assert_eq!(h.advance(3), 200);
        assert_eq!(h.lsb(1), -1);
        assert_eq!(h.lsb(2), 7);
        assert_eq!(h.lsb(3), 8);
        assert_eq!(h.lsb(9), 0);
        // numberOfHMetrics larger than the table: clamped.
        let h = Hmtx::new(&d, 50, 4).unwrap();
        assert_eq!(h.num_metrics(), 3);
        assert!(Hmtx::new(&[], 1, 4).is_err());
    }
}
