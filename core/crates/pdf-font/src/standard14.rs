//! The 14 standard fonts (ISO 32000-1 §9.6.2.2): names and aliases, font
//! classes for picking a fallback program, and the advance widths and
//! descriptor values from the Adobe Core 14 AFM files.
//!
//! ```
//! use tools_pdf_font::standard14::Standard14;
//! let f = Standard14::find("ABCDEF+Arial,Bold").unwrap();
//! assert_eq!(f, Standard14::HelveticaBold);
//! assert_eq!(f.width("A"), Some(722));
//! ```

use crate::data::names::STD14_WIDTHS;
use crate::encoding::{name_index, BaseEncoding};

/// Font descriptor flag bits (ISO 32000-1 Table 123).
pub mod flags {
    /// All glyphs have the same width.
    pub const FIXED_PITCH: u32 = 1;
    /// Glyphs have serifs.
    pub const SERIF: u32 = 1 << 1;
    /// The font uses characters outside the standard Latin set.
    pub const SYMBOLIC: u32 = 1 << 2;
    /// Glyphs resemble handwriting.
    pub const SCRIPT: u32 = 1 << 3;
    /// The font uses the standard Latin character set.
    pub const NONSYMBOLIC: u32 = 1 << 5;
    /// Glyphs have dominant vertical strokes that are slanted.
    pub const ITALIC: u32 = 1 << 6;
    /// Bold glyphs are to be painted heavier at small sizes.
    pub const FORCE_BOLD: u32 = 1 << 18;
}

/// The broad look of a font, used to pick a fallback program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    /// Proportional with serifs (Times).
    Serif,
    /// Proportional without serifs (Helvetica).
    Sans,
    /// Fixed pitch (Courier).
    Mono,
    /// The Symbol font (Greek and mathematical symbols).
    Symbol,
    /// The ZapfDingbats font.
    Dingbats,
}

/// A font's family, weight and slant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontClass {
    /// Serif, sans, mono, symbol or dingbats.
    pub family: Family,
    /// Bold (or heavier).
    pub bold: bool,
    /// Italic or oblique.
    pub italic: bool,
}

impl FontClass {
    /// A class.
    pub fn new(family: Family, bold: bool, italic: bool) -> FontClass {
        FontClass { family, bold, italic }
    }

    /// A generic CSS family name: `serif`, `sans-serif` or `monospace`.
    pub fn css_family(&self) -> &'static str {
        match self.family {
            Family::Serif => "serif",
            Family::Mono => "monospace",
            Family::Sans | Family::Symbol | Family::Dingbats => "sans-serif",
        }
    }

    /// Guesses a class from a font name (subset tag allowed) and the font
    /// descriptor's flags, weight and italic angle. The name decides when it
    /// says something; the flags decide otherwise.
    pub fn guess(name: &str, flag_bits: u32, weight: Option<f64>, italic_angle: f64) -> FontClass {
        if let Some(s) = Standard14::find(name) {
            return s.class();
        }
        let n = strip_subset_tag(name).to_ascii_lowercase();
        let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
        let family = if has(&["dingbat", "wingding", "webding"]) {
            Family::Dingbats
        } else if has(&["symbol"]) && !has(&["sans", "serif"]) {
            Family::Symbol
        } else if has(&["mono", "courier", "consol", "typewriter", "fixed", "code", "menlo", "inconsolata"]) {
            Family::Mono
        } else if has(&["sans", "arial", "helvet", "verdana", "tahoma", "calibri", "segoe", "gothic"]) {
            Family::Sans
        } else if has(&[
            "serif",
            "times",
            "roman",
            "georgia",
            "garamond",
            "cambria",
            "book",
            "minion",
            "palatino",
            "caslon",
            "bodoni",
            "century",
            "baskerville",
            "charter",
            "didot",
            "libertine",
            "caladea",
            "mincho",
            "ming",
            "song",
            "batang",
        ]) {
            Family::Serif
        } else if flag_bits & flags::FIXED_PITCH != 0 {
            Family::Mono
        } else if flag_bits & flags::SERIF != 0 {
            Family::Serif
        } else {
            Family::Sans
        };
        let bold = has(&["bold", "black", "heavy", "semibold", "demi", "ultra", "extrab"])
            || flag_bits & flags::FORCE_BOLD != 0
            || weight.is_some_and(|w| w >= 600.0);
        let italic =
            has(&["italic", "oblique", "slant", "kursiv", "inclined"]) || flag_bits & flags::ITALIC != 0 || italic_angle.abs() > 0.5;
        FontClass { family, bold, italic }
    }
}

/// Removes a subset tag (`ABCDEF+`) from a font name.
pub fn strip_subset_tag(name: &str) -> &str {
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(u8::is_ascii_uppercase) {
        name.get(7..).unwrap_or(name)
    } else {
        name
    }
}

/// One of the 14 standard fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Standard14 {
    Courier,
    CourierBold,
    CourierOblique,
    CourierBoldOblique,
    Helvetica,
    HelveticaBold,
    HelveticaOblique,
    HelveticaBoldOblique,
    TimesRoman,
    TimesBold,
    TimesItalic,
    TimesBoldItalic,
    Symbol,
    ZapfDingbats,
}

/// Values for a font descriptor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Std14Metrics {
    /// Font bounding box `[llx lly urx ury]` in 1/1000 em.
    pub bbox: [f64; 4],
    /// Ascender.
    pub ascent: f64,
    /// Descender (negative).
    pub descent: f64,
    /// Height of flat capitals.
    pub cap_height: f64,
    /// Height of flat lower-case letters.
    pub x_height: f64,
    /// Degrees counter-clockwise from vertical (negative for a right slant).
    pub italic_angle: f64,
    /// Descriptor flags.
    pub flags: u32,
}

const ALL: [Standard14; 14] = [
    Standard14::Courier,
    Standard14::CourierBold,
    Standard14::CourierOblique,
    Standard14::CourierBoldOblique,
    Standard14::Helvetica,
    Standard14::HelveticaBold,
    Standard14::HelveticaOblique,
    Standard14::HelveticaBoldOblique,
    Standard14::TimesRoman,
    Standard14::TimesBold,
    Standard14::TimesItalic,
    Standard14::TimesBoldItalic,
    Standard14::Symbol,
    Standard14::ZapfDingbats,
];

impl Standard14 {
    /// All 14, in AFM file order.
    pub fn all() -> [Standard14; 14] {
        ALL
    }

    fn index(self) -> usize {
        ALL.iter().position(|&s| s == self).unwrap_or(0)
    }

    /// The PostScript name.
    pub fn name(self) -> &'static str {
        [
            "Courier",
            "Courier-Bold",
            "Courier-Oblique",
            "Courier-BoldOblique",
            "Helvetica",
            "Helvetica-Bold",
            "Helvetica-Oblique",
            "Helvetica-BoldOblique",
            "Times-Roman",
            "Times-Bold",
            "Times-Italic",
            "Times-BoldItalic",
            "Symbol",
            "ZapfDingbats",
        ][self.index()]
    }

    /// Finds the standard font a name refers to: the 14 names, the names
    /// of their common metric-compatible alternatives (Arial, Times New
    /// Roman, Courier New) and style suffixes (`,Bold`, `-BoldItalicMT`,
    /// `PSMT`). A subset tag is ignored.
    pub fn find(name: &str) -> Option<Standard14> {
        let n: String = strip_subset_tag(name).chars().filter(|c| !c.is_whitespace()).collect();
        let lower = n.to_ascii_lowercase();
        let split = lower.find([',', '-']).unwrap_or(lower.len());
        let (fam, style) = lower.split_at(split);
        let mut fam = fam.to_string();
        for suffix in ["psmt", "mt", "ps"] {
            if fam.len() > suffix.len() + 2 {
                if let Some(f) = fam.strip_suffix(suffix) {
                    fam = f.to_string();
                }
            }
        }
        // Style words may also be glued to the family ("ArialBold").
        let mut bold = style.contains("bold") || style.contains("black") || style.contains("heavy");
        let mut italic = style.contains("italic") || style.contains("oblique");
        for (word, is_bold) in [
            ("bolditalic", true),
            ("boldoblique", true),
            ("bold", true),
            ("italic", false),
            ("oblique", false),
        ] {
            if let Some(f) = fam.strip_suffix(word) {
                if !f.is_empty() {
                    fam = f.to_string();
                    bold |= is_bold;
                    italic |= word.contains("italic") || word.contains("oblique");
                    break;
                }
            }
        }
        use Standard14::*;
        let pick = |r: Standard14, b: Standard14, i: Standard14, bi: Standard14| match (bold, italic) {
            (false, false) => r,
            (true, false) => b,
            (false, true) => i,
            (true, true) => bi,
        };
        Some(match fam.as_str() {
            "helvetica" | "helv" | "arial" | "arialmt" => pick(Helvetica, HelveticaBold, HelveticaOblique, HelveticaBoldOblique),
            "times" | "timesroman" | "timesnewroman" | "timesnewromanps" | "tiro" => {
                pick(TimesRoman, TimesBold, TimesItalic, TimesBoldItalic)
            }
            "courier" | "couriernew" | "couriernewps" | "cour" => pick(Courier, CourierBold, CourierOblique, CourierBoldOblique),
            "symbol" | "symbolmt" => Symbol,
            "zapfdingbats" | "dingbats" | "itczapfdingbats" | "zadb" => ZapfDingbats,
            _ => return None,
        })
    }

    /// The font's class.
    pub fn class(self) -> FontClass {
        use Standard14::*;
        let family = match self {
            Courier | CourierBold | CourierOblique | CourierBoldOblique => Family::Mono,
            Helvetica | HelveticaBold | HelveticaOblique | HelveticaBoldOblique => Family::Sans,
            TimesRoman | TimesBold | TimesItalic | TimesBoldItalic => Family::Serif,
            Symbol => Family::Symbol,
            ZapfDingbats => Family::Dingbats,
        };
        let bold = matches!(
            self,
            CourierBold | CourierBoldOblique | HelveticaBold | HelveticaBoldOblique | TimesBold | TimesBoldItalic
        );
        let italic = matches!(
            self,
            CourierOblique | CourierBoldOblique | HelveticaOblique | HelveticaBoldOblique | TimesItalic | TimesBoldItalic
        );
        FontClass { family, bold, italic }
    }

    /// The font's built-in encoding: Symbol and ZapfDingbats have their
    /// own, the others use StandardEncoding.
    pub fn builtin_encoding(self) -> BaseEncoding {
        match self {
            Standard14::Symbol => BaseEncoding::Symbol,
            Standard14::ZapfDingbats => BaseEncoding::ZapfDingbats,
            _ => BaseEncoding::Standard,
        }
    }

    /// The advance width of a glyph in 1/1000 em.
    pub fn width(self, glyph_name: &str) -> Option<u16> {
        let i = name_index(glyph_name)?;
        let table = STD14_WIDTHS.get(self.index())?;
        table
            .binary_search_by_key(&i, |&(n, _)| n)
            .ok()
            .and_then(|p| table.get(p))
            .map(|&(_, w)| w)
    }

    /// Descriptor values from the AFM file.
    pub fn metrics(self) -> Std14Metrics {
        use Standard14::*;
        // bbox, ascent, descent, cap height, x height, italic angle
        let (bbox, asc, desc, cap, x, angle): ([f64; 4], f64, f64, f64, f64, f64) = match self {
            Courier => ([-23.0, -250.0, 715.0, 805.0], 629.0, -157.0, 562.0, 426.0, 0.0),
            CourierBold => ([-113.0, -250.0, 749.0, 801.0], 626.0, -142.0, 562.0, 439.0, 0.0),
            CourierOblique => ([-27.0, -250.0, 849.0, 805.0], 629.0, -157.0, 562.0, 426.0, -12.0),
            CourierBoldOblique => ([-57.0, -250.0, 869.0, 801.0], 626.0, -142.0, 562.0, 439.0, -12.0),
            Helvetica => ([-166.0, -225.0, 1000.0, 931.0], 718.0, -207.0, 718.0, 523.0, 0.0),
            HelveticaBold => ([-170.0, -228.0, 1003.0, 962.0], 718.0, -207.0, 718.0, 532.0, 0.0),
            HelveticaOblique => ([-170.0, -225.0, 1116.0, 931.0], 718.0, -207.0, 718.0, 523.0, -12.0),
            HelveticaBoldOblique => ([-174.0, -228.0, 1114.0, 962.0], 718.0, -207.0, 718.0, 532.0, -12.0),
            TimesRoman => ([-168.0, -218.0, 1000.0, 898.0], 683.0, -217.0, 662.0, 450.0, 0.0),
            TimesBold => ([-168.0, -218.0, 1000.0, 935.0], 676.0, -205.0, 676.0, 461.0, 0.0),
            TimesItalic => ([-169.0, -217.0, 1010.0, 883.0], 683.0, -205.0, 653.0, 441.0, -15.5),
            TimesBoldItalic => ([-200.0, -218.0, 996.0, 921.0], 699.0, -205.0, 669.0, 462.0, -15.0),
            Symbol => ([-180.0, -293.0, 1090.0, 1010.0], 1010.0, -293.0, 1010.0, 500.0, 0.0),
            ZapfDingbats => ([-1.0, -143.0, 981.0, 820.0], 820.0, -143.0, 820.0, 500.0, 0.0),
        };
        let class = self.class();
        let mut f = match class.family {
            Family::Symbol | Family::Dingbats => flags::SYMBOLIC,
            _ => flags::NONSYMBOLIC,
        };
        if class.family == Family::Mono {
            f |= flags::FIXED_PITCH;
        }
        if class.family == Family::Serif {
            f |= flags::SERIF;
        }
        if class.italic {
            f |= flags::ITALIC;
        }
        Std14Metrics {
            bbox,
            ascent: asc,
            descent: desc,
            cap_height: cap,
            x_height: x,
            italic_angle: angle,
            flags: f,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_aliases() {
        use Standard14::*;
        for s in Standard14::all() {
            assert_eq!(Standard14::find(s.name()), Some(s), "{}", s.name());
        }
        assert_eq!(Standard14::find("Arial"), Some(Helvetica));
        assert_eq!(Standard14::find("ArialMT"), Some(Helvetica));
        assert_eq!(Standard14::find("Arial-BoldMT"), Some(HelveticaBold));
        assert_eq!(Standard14::find("Arial,BoldItalic"), Some(HelveticaBoldOblique));
        assert_eq!(Standard14::find("Arial-ItalicMT"), Some(HelveticaOblique));
        assert_eq!(Standard14::find("TimesNewRomanPSMT"), Some(TimesRoman));
        assert_eq!(Standard14::find("TimesNewRomanPS-BoldItalicMT"), Some(TimesBoldItalic));
        assert_eq!(Standard14::find("Times New Roman,Bold"), Some(TimesBold));
        assert_eq!(Standard14::find("CourierNewPSMT"), Some(Courier));
        assert_eq!(Standard14::find("CourierNew,Italic"), Some(CourierOblique));
        assert_eq!(Standard14::find("ArialBold"), Some(HelveticaBold));
        assert_eq!(Standard14::find("XYZABC+Helvetica"), Some(Helvetica));
        assert_eq!(Standard14::find("Dingbats"), Some(ZapfDingbats));
        assert_eq!(Standard14::find("DejaVuSans"), None);
        assert_eq!(Standard14::find(""), None);
        assert_eq!(Standard14::find("-"), None);
    }

    #[test]
    fn widths() {
        assert_eq!(Standard14::Helvetica.width("space"), Some(278));
        assert_eq!(Standard14::Courier.width("W"), Some(600));
        assert_eq!(Standard14::TimesRoman.width("A"), Some(722));
        assert_eq!(Standard14::Symbol.width("alpha"), Some(631));
        assert_eq!(Standard14::ZapfDingbats.width("a1"), Some(974));
        assert_eq!(Standard14::Helvetica.width("nonexistent"), None);
    }

    #[test]
    fn guessing() {
        let c = FontClass::guess("ABCDEF+NotoSerif-BoldItalic", 0, None, 0.0);
        assert_eq!(c, FontClass::new(Family::Serif, true, true));
        assert_eq!(FontClass::guess("DejaVuSansMono", 0, None, 0.0).family, Family::Mono);
        assert_eq!(
            FontClass::guess("F1", flags::SERIF, Some(700.0), -11.0),
            FontClass::new(Family::Serif, true, true)
        );
        assert_eq!(FontClass::guess("F2", flags::FIXED_PITCH, None, 0.0).family, Family::Mono);
        assert_eq!(FontClass::guess("Wingdings-Regular", 0, None, 0.0).family, Family::Dingbats);
        assert_eq!(FontClass::guess("Calibri", 0, None, 0.0).css_family(), "sans-serif");
        assert_eq!(strip_subset_tag("ABCDEF+Foo"), "Foo");
        assert_eq!(strip_subset_tag("ABCDEf+Foo"), "ABCDEf+Foo");
    }
}
