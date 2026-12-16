//! Values for a PDF FontDescriptor.

use crate::font::{Font, Outlines};
use crate::outline::{OutlineBuilder, Rect};

/// FontDescriptor values, in PDF glyph space (1000 units per em) unless
/// noted.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfMetrics {
    /// PostScript name made safe for a PDF name (no subset tag).
    pub postscript_name: String,
    /// Design units per em of the font (not scaled).
    pub units_per_em: u16,
    /// `Ascent`.
    pub ascent: f32,
    /// `Descent` (negative).
    pub descent: f32,
    /// `Leading` (the line gap).
    pub line_gap: f32,
    /// `CapHeight`.
    pub cap_height: f32,
    /// `XHeight`.
    pub x_height: f32,
    /// `FontBBox` as `[x_min, y_min, x_max, y_max]`.
    pub bbox: [f32; 4],
    /// `ItalicAngle` in degrees.
    pub italic_angle: f32,
    /// `StemV`.
    pub stem_v: f32,
    /// `Flags`.
    pub flags: u32,
    /// `AvgWidth`.
    pub avg_width: f32,
    /// `MaxWidth`.
    pub max_width: f32,
    /// `MissingWidth` (advance of glyph 0).
    pub missing_width: f32,
    /// Weight class from `OS/2` (400 when absent).
    pub weight: u16,
}

/// `Flags` bits from ISO 32000 table 123.
pub mod flags {
    /// All glyphs have the same width.
    pub const FIXED_PITCH: u32 = 1;
    /// Glyphs have serifs.
    pub const SERIF: u32 = 1 << 1;
    /// The font uses characters outside the standard Latin set.
    pub const SYMBOLIC: u32 = 1 << 2;
    /// Glyphs look handwritten.
    pub const SCRIPT: u32 = 1 << 3;
    /// The font uses the standard Latin character set.
    pub const NONSYMBOLIC: u32 = 1 << 5;
    /// Glyphs are slanted.
    pub const ITALIC: u32 = 1 << 6;
}

/// Makes a PostScript name usable as a PDF name: only printable ASCII
/// without spaces or PDF delimiters, at most 63 bytes, never empty.
pub fn sanitize_postscript_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_graphic() && !matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}' | '/' | '%' | '#'))
        .take(63)
        .collect();
    if s.is_empty() {
        "Font".to_string()
    } else {
        s
    }
}

/// Collects x positions where a flattened outline crosses a horizontal line.
struct Crossings {
    y: f32,
    xs: Vec<f32>,
    cur: (f32, f32),
    start: (f32, f32),
}

impl Crossings {
    fn seg(&mut self, to: (f32, f32)) {
        let (a, b) = (self.cur, to);
        if (a.1 <= self.y && b.1 > self.y) || (b.1 <= self.y && a.1 > self.y) {
            let t = (self.y - a.1) / (b.1 - a.1);
            self.xs.push(a.0 + t * (b.0 - a.0));
        }
        self.cur = to;
    }
}

impl OutlineBuilder for Crossings {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cur = (x, y);
        self.start = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.seg((x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.cur;
        for i in 1..=16 {
            let t = i as f32 / 16.0;
            let mt = 1.0 - t;
            self.seg((
                mt * mt * p0.0 + 2.0 * mt * t * x1 + t * t * x,
                mt * mt * p0.1 + 2.0 * mt * t * y1 + t * t * y,
            ));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.cur;
        for i in 1..=16 {
            let t = i as f32 / 16.0;
            let mt = 1.0 - t;
            let (a, b, c, d) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
            self.seg((a * p0.0 + b * x1 + c * x2 + d * x, a * p0.1 + b * y1 + c * y2 + d * y));
        }
    }
    fn close(&mut self) {
        let s = self.start;
        self.seg(s);
    }
}

impl Font<'_> {
    fn char_bbox(&self, c: char) -> Option<Rect> {
        let g = self.glyph_index(c)?;
        self.glyph_bbox(g).ok().flatten()
    }

    /// Measures the vertical stem of `l` or `I` at mid height, in font units.
    fn measured_stem(&self) -> Option<f32> {
        for c in ['l', 'I'] {
            let Some(g) = self.glyph_index(c) else {
                continue;
            };
            let Ok(Some(bb)) = self.glyph_bbox(g) else {
                continue;
            };
            let mut cr = Crossings {
                y: (bb.y_min + bb.y_max) / 2.0,
                xs: Vec::new(),
                cur: (0.0, 0.0),
                start: (0.0, 0.0),
            };
            if self.outline(g, &mut cr).is_err() {
                continue;
            }
            cr.xs.sort_by(|a, b| a.total_cmp(b));
            if cr.xs.len() >= 2 {
                let w = cr.xs[1] - cr.xs[0];
                if w > 0.0 && w < self.units_per_em() as f32 / 2.0 {
                    return Some(w);
                }
            }
        }
        None
    }

    /// Advance width of a glyph in PDF glyph space (1000 units per em).
    pub fn pdf_width(&self, g: u16) -> f32 {
        self.advance_width(g) as f32 * 1000.0 / self.units_per_em() as f32
    }

    /// Values for a PDF `FontDescriptor`.
    pub fn pdf_metrics(&self) -> PdfMetrics {
        let s = 1000.0 / self.units_per_em() as f32;
        let os2 = self.os2();
        let use_typo = os2.is_some_and(|o| o.fs_selection & 0x80 != 0);
        let (asc, desc, gap) = match os2 {
            Some(o) if use_typo || (self.hhea.ascender == 0 && self.hhea.descender == 0) => {
                if o.typo_ascender != 0 || o.typo_descender != 0 {
                    (o.typo_ascender as f32, o.typo_descender as f32, o.typo_line_gap as f32)
                } else {
                    (o.win_ascent as f32, -(o.win_descent as f32), 0.0)
                }
            }
            _ => (self.hhea.ascender as f32, self.hhea.descender as f32, self.hhea.line_gap as f32),
        };
        let (asc, desc) = if asc == 0.0 && desc == 0.0 {
            (self.head.y_max as f32, self.head.y_min as f32)
        } else {
            (asc, desc)
        };
        let cap = match os2 {
            Some(o) if o.cap_height > 0 => o.cap_height as f32,
            _ => self.char_bbox('H').map_or(asc, |b| b.y_max),
        };
        let xh = match os2 {
            Some(o) if o.x_height > 0 => o.x_height as f32,
            _ => self.char_bbox('x').map_or(0.0, |b| b.y_max),
        };
        let weight = os2.map_or(400, |o| if o.weight_class == 0 { 400 } else { o.weight_class });
        let cff_stem = match &self.outlines {
            Outlines::Cff(c) => c.std_vw().map(|v| v as f32),
            _ => None,
        };
        let stem_v = match cff_stem.or_else(|| self.measured_stem()) {
            Some(v) => v * s,
            None => {
                let w = weight as f32 / 65.0;
                50.0 + w * w
            }
        };
        let italic_angle = self.post().map_or(0.0, |p| p.italic_angle);

        let mut f = 0u32;
        let panose = os2.map(|o| o.panose).unwrap_or([0; 10]);
        if self.post().is_some_and(|p| p.is_fixed_pitch) || (panose[0] == 2 && panose[3] == 9) {
            f |= flags::FIXED_PITCH;
        }
        let class = os2.map_or(0, |o| (o.family_class >> 8) as u8);
        let serif = match class {
            1..=5 | 7 => true,
            8 => false,
            _ => panose[0] == 2 && (2..=10).contains(&panose[1]),
        };
        if serif {
            f |= flags::SERIF;
        }
        if class == 10 || panose[0] == 3 {
            f |= flags::SCRIPT;
        }
        let latin = self
            .cmap()
            .is_some_and(|c| !c.is_symbol() && ('A'..='Z').chain('a'..='z').chain('0'..='9').all(|ch| c.glyph_index(ch).is_some()));
        f |= if latin { flags::NONSYMBOLIC } else { flags::SYMBOLIC };
        if italic_angle != 0.0 || os2.is_some_and(|o| o.fs_selection & 1 != 0) || self.head.mac_style & 2 != 0 {
            f |= flags::ITALIC;
        }
        let ps = self.names().postscript_name.or_else(|| self.names().full_name).unwrap_or_default();
        PdfMetrics {
            postscript_name: sanitize_postscript_name(&ps),
            units_per_em: self.units_per_em(),
            ascent: asc * s,
            descent: desc * s,
            line_gap: gap * s,
            cap_height: cap * s,
            x_height: xh * s,
            bbox: [
                self.head.x_min as f32 * s,
                self.head.y_min as f32 * s,
                self.head.x_max as f32 * s,
                self.head.y_max as f32 * s,
            ],
            italic_angle,
            stem_v,
            flags: f,
            avg_width: os2.map_or(0.0, |o| o.x_avg_char_width as f32 * s),
            max_width: self.hhea.advance_width_max as f32 * s,
            missing_width: self.pdf_width(0),
            weight,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_postscript_name("Noto Sans/Bold (x)"), "NotoSansBoldx");
        assert_eq!(sanitize_postscript_name(""), "Font");
        assert_eq!(sanitize_postscript_name("Ünï"), "n");
        assert_eq!(sanitize_postscript_name(&"A".repeat(100)).len(), 63);
    }
}
