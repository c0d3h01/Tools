//! The 12 Latin standard fonts (ISO 32000-1 9.6.2.2) with WinAnsiEncoding.

use crate::stdfont_widths::FONTS;

/// One of the 12 Latin standard fonts every PDF reader provides. Text in
/// them is limited to the WinAnsi character set (Western European).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StandardFont {
    /// Helvetica.
    Helvetica,
    /// Helvetica-Bold.
    HelveticaBold,
    /// Helvetica-Oblique.
    HelveticaOblique,
    /// Helvetica-BoldOblique.
    HelveticaBoldOblique,
    /// Times-Roman.
    TimesRoman,
    /// Times-Bold.
    TimesBold,
    /// Times-Italic.
    TimesItalic,
    /// Times-BoldItalic.
    TimesBoldItalic,
    /// Courier.
    Courier,
    /// Courier-Bold.
    CourierBold,
    /// Courier-Oblique.
    CourierOblique,
    /// Courier-BoldOblique.
    CourierBoldOblique,
}

const ALL: [StandardFont; 12] = [
    StandardFont::Helvetica,
    StandardFont::HelveticaBold,
    StandardFont::HelveticaOblique,
    StandardFont::HelveticaBoldOblique,
    StandardFont::TimesRoman,
    StandardFont::TimesBold,
    StandardFont::TimesItalic,
    StandardFont::TimesBoldItalic,
    StandardFont::Courier,
    StandardFont::CourierBold,
    StandardFont::CourierOblique,
    StandardFont::CourierBoldOblique,
];

/// Unicode values of WinAnsi codes 0x80 to 0x9F (0 = unused).
const HIGH: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019,
    0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

impl StandardFont {
    fn index(self) -> usize {
        ALL.iter().position(|&f| f == self).unwrap_or(0)
    }

    /// The PostScript name, e.g. `Times-Roman`.
    pub fn name(self) -> &'static str {
        FONTS.get(self.index()).map_or("Helvetica", |f| f.0)
    }

    /// The font with this PostScript name (also the common aliases
    /// `Arial`, `TimesNewRoman` and `CourierNew` with their styles).
    pub fn from_name(name: &str) -> Option<StandardFont> {
        let n = match name {
            "Arial" => "Helvetica",
            "Arial,Bold" | "Arial-Bold" | "Arial-BoldMT" => "Helvetica-Bold",
            "Arial,Italic" | "Arial-Italic" | "Arial-ItalicMT" => "Helvetica-Oblique",
            "Arial,BoldItalic" | "Arial-BoldItalic" | "Arial-BoldItalicMT" => "Helvetica-BoldOblique",
            "TimesNewRoman" | "TimesNewRomanPSMT" | "Times" => "Times-Roman",
            "TimesNewRoman,Bold" | "TimesNewRomanPS-BoldMT" => "Times-Bold",
            "TimesNewRoman,Italic" | "TimesNewRomanPS-ItalicMT" => "Times-Italic",
            "TimesNewRoman,BoldItalic" | "TimesNewRomanPS-BoldItalicMT" => "Times-BoldItalic",
            "CourierNew" | "CourierNewPSMT" => "Courier",
            "CourierNew,Bold" | "CourierNewPS-BoldMT" => "Courier-Bold",
            other => other,
        };
        ALL.iter().copied().find(|f| f.name() == n)
    }

    /// Every standard font this crate offers.
    pub fn all() -> [StandardFont; 12] {
        ALL
    }

    /// The WinAnsi code for a character, if it has one.
    pub fn encode(c: char) -> Option<u8> {
        let cp = c as u32;
        match cp {
            0x20..=0x7E | 0xA0..=0xFF => Some(cp as u8),
            _ => HIGH.iter().position(|&u| u != 0 && u32::from(u) == cp).map(|i| 0x80 + i as u8),
        }
    }

    /// The character a WinAnsi code stands for.
    pub fn decode(code: u8) -> Option<char> {
        match code {
            0x20..=0x7E | 0xA0..=0xFF => Some(code as char),
            0x80..=0x9F => HIGH
                .get(usize::from(code - 0x80))
                .filter(|&&u| u != 0)
                .and_then(|&u| char::from_u32(u32::from(u))),
            _ => None,
        }
    }

    /// True when every character of `text` can be drawn with these fonts.
    pub fn can_encode(text: &str) -> bool {
        text.chars().all(|c| StandardFont::encode(c).is_some())
    }

    /// Width of a WinAnsi code in 1/1000 em (0 for unused codes).
    pub fn width(self, code: u8) -> u16 {
        let i = usize::from(code).wrapping_sub(32);
        FONTS.get(self.index()).and_then(|f| f.3.get(i)).copied().unwrap_or(0)
    }

    /// The widths of codes 32 to 255, for the font's `/Widths` array.
    pub(crate) fn widths(self) -> &'static [u16; 224] {
        &FONTS[self.index()].3
    }

    /// Ascender height in 1/1000 em.
    pub fn ascent(self) -> f64 {
        FONTS.get(self.index()).map_or(718.0, |f| f64::from(f.1))
    }

    /// Descender depth in 1/1000 em (negative).
    pub fn descent(self) -> f64 {
        FONTS.get(self.index()).map_or(-207.0, |f| f64::from(f.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_round_trips() {
        for code in 32u8..=255 {
            if let Some(c) = StandardFont::decode(code) {
                assert_eq!(StandardFont::encode(c), Some(code), "{code:#x}");
            }
        }
        assert_eq!(StandardFont::encode('€'), Some(0x80));
        assert_eq!(StandardFont::encode('é'), Some(0xE9));
        assert_eq!(StandardFont::encode('ā'), None);
        assert!(StandardFont::can_encode("Café – 10 €"));
        assert!(!StandardFont::can_encode("नमस्ते"));
    }

    #[test]
    fn known_widths() {
        assert_eq!(StandardFont::Helvetica.width(b'A'), 667);
        assert_eq!(StandardFont::TimesRoman.width(b' '), 250);
        assert_eq!(StandardFont::Courier.width(b'W'), 600);
        assert_eq!(StandardFont::HelveticaBold.width(0x80), 556);
        assert_eq!(StandardFont::Helvetica.width(0x81), 0);
        assert_eq!(StandardFont::from_name("Arial"), Some(StandardFont::Helvetica));
        assert_eq!(
            StandardFont::from_name("Courier-BoldOblique"),
            Some(StandardFont::CourierBoldOblique)
        );
        for f in StandardFont::all() {
            assert_eq!(StandardFont::from_name(f.name()), Some(f));
        }
    }
}
