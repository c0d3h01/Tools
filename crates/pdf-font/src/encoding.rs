//! Simple-font encodings (ISO 32000-1 §9.6.6 and Annex D): the built-in
//! base encodings and `/Differences`.
//!
//! ```
//! use tools_pdf_font::encoding::{BaseEncoding, Encoding};
//! let mut e = Encoding::base(BaseEncoding::WinAnsi);
//! assert_eq!(e.name(0x80), Some("Euro"));
//! e.set(0x80, "eacute");
//! assert_eq!(e.name(0x80), Some("eacute"));
//! ```

use std::borrow::Cow;

use tools_pdf::Object;

use crate::data::names::{MAC_EXPERT, MAC_ROMAN, NAMES, NAME_OFFSETS, NONE, STANDARD, SYMBOL, WIN_ANSI, ZAPF_DINGBATS};
use crate::data::{packed, packed_find};

/// Name `i` of the shared name table.
pub(crate) fn name_at(i: u16) -> Option<&'static str> {
    if i == NONE {
        return None;
    }
    packed(NAMES, &NAME_OFFSETS, i as usize)
}

/// Index of `name` in the shared name table.
pub(crate) fn name_index(name: &str) -> Option<u16> {
    packed_find(NAMES, &NAME_OFFSETS, name).map(|i| i as u16)
}

/// A predefined encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseEncoding {
    /// Adobe standard Latin encoding, the built-in encoding of most Type 1
    /// Latin fonts.
    Standard,
    /// Windows code page 1252, as PDF defines it (unused codes above 0x20
    /// show a bullet; 0xA0 is a space and 0xAD a hyphen).
    WinAnsi,
    /// Mac OS standard Roman encoding.
    MacRoman,
    /// The encoding of expert fonts (small capitals, old-style figures).
    MacExpert,
    /// The built-in encoding of the Symbol font.
    Symbol,
    /// The built-in encoding of the ZapfDingbats font.
    ZapfDingbats,
}

impl BaseEncoding {
    /// The encoding named by a PDF name (`WinAnsiEncoding`...); the two
    /// font-specific ones have no PDF name.
    pub fn from_pdf_name(n: &[u8]) -> Option<BaseEncoding> {
        Some(match n {
            b"StandardEncoding" => BaseEncoding::Standard,
            b"WinAnsiEncoding" => BaseEncoding::WinAnsi,
            b"MacRomanEncoding" => BaseEncoding::MacRoman,
            b"MacExpertEncoding" => BaseEncoding::MacExpert,
            _ => return None,
        })
    }

    fn table(self) -> &'static [u16; 256] {
        match self {
            BaseEncoding::Standard => &STANDARD,
            BaseEncoding::WinAnsi => &WIN_ANSI,
            BaseEncoding::MacRoman => &MAC_ROMAN,
            BaseEncoding::MacExpert => &MAC_EXPERT,
            BaseEncoding::Symbol => &SYMBOL,
            BaseEncoding::ZapfDingbats => &ZAPF_DINGBATS,
        }
    }

    /// The glyph name for a code.
    pub fn name(self, code: u8) -> Option<&'static str> {
        name_at(self.table()[code as usize])
    }

    /// The code of a glyph name, if the encoding has it.
    pub fn code(self, name: &str) -> Option<u8> {
        let i = name_index(name)?;
        self.table().iter().position(|&v| v == i).map(|p| p as u8)
    }
}

/// 256 glyph names, one per single-byte code.
#[derive(Clone, PartialEq, Eq)]
pub struct Encoding {
    names: Vec<Option<Cow<'static, str>>>,
}

impl std::fmt::Debug for Encoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let set = self.names.iter().filter(|n| n.is_some()).count();
        write!(f, "Encoding({set} codes)")
    }
}

impl Default for Encoding {
    fn default() -> Self {
        Encoding { names: vec![None; 256] }
    }
}

impl Encoding {
    /// An encoding with no names.
    pub fn empty() -> Encoding {
        Encoding::default()
    }

    /// A copy of a predefined encoding.
    pub fn base(b: BaseEncoding) -> Encoding {
        Encoding {
            names: (0..=255u8).map(|c| b.name(c).map(Cow::Borrowed)).collect(),
        }
    }

    /// The glyph name for `code`.
    pub fn name(&self, code: u8) -> Option<&str> {
        self.names.get(code as usize).and_then(|n| n.as_deref())
    }

    /// Sets the glyph name for `code`. Names in the shared table are not
    /// copied.
    pub fn set(&mut self, code: u8, name: &str) {
        let v = match name_index(name).and_then(name_at) {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(name.to_string()),
        };
        if let Some(slot) = self.names.get_mut(code as usize) {
            *slot = Some(v);
        }
    }

    /// Applies a `/Differences` array: an integer sets the next code, each
    /// name after it fills one code. Codes outside 0 to 255 are skipped.
    /// References inside the array are not followed (they are not allowed).
    pub fn apply_differences(&mut self, diffs: &[Object]) {
        let mut code: i64 = -1;
        for o in diffs {
            match o {
                Object::Int(_) | Object::Real(_) => code = o.as_f64().map(|v| v as i64).unwrap_or(-1),
                Object::Name(n) => {
                    if (0..256).contains(&code) {
                        let name = String::from_utf8_lossy(n.as_bytes());
                        self.set(code as u8, &name);
                    }
                    if code >= 0 {
                        code = code.saturating_add(1);
                    }
                }
                _ => {}
            }
        }
    }

    /// True when no code has a name.
    pub fn is_empty(&self) -> bool {
        self.names.iter().all(Option::is_none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tools_pdf::Name;

    #[test]
    fn known_codes() {
        assert_eq!(BaseEncoding::Standard.name(0x27), Some("quoteright"));
        assert_eq!(BaseEncoding::WinAnsi.name(0x27), Some("quotesingle"));
        assert_eq!(BaseEncoding::WinAnsi.name(0x7F), Some("bullet"));
        assert_eq!(BaseEncoding::WinAnsi.name(0xA0), Some("space"));
        assert_eq!(BaseEncoding::MacRoman.name(0x8E), Some("eacute"));
        assert_eq!(BaseEncoding::Symbol.name(0x61), Some("alpha"));
        assert_eq!(BaseEncoding::ZapfDingbats.name(0x21), Some("a1"));
        assert_eq!(BaseEncoding::MacExpert.name(0x61), Some("Asmall"));
        assert_eq!(BaseEncoding::Standard.name(0x80), None);
        assert_eq!(BaseEncoding::MacRoman.code("eacute"), Some(0x8E));
        assert_eq!(BaseEncoding::from_pdf_name(b"WinAnsiEncoding"), Some(BaseEncoding::WinAnsi));
        assert_eq!(BaseEncoding::from_pdf_name(b"Identity-H"), None);
    }

    #[test]
    fn differences() {
        let mut e = Encoding::base(BaseEncoding::Standard);
        let n = |s: &str| Object::Name(Name::from(s));
        e.apply_differences(&[
            Object::Int(65),
            n("Alpha"),
            n("myglyph"),
            Object::Int(300),
            n("x"),
            Object::Int(-4),
            n("y"),
            Object::Int(255),
            n("last"),
            n("past"),
        ]);
        assert_eq!(e.name(65), Some("Alpha"));
        assert_eq!(e.name(66), Some("myglyph"));
        assert_eq!(e.name(67), Some("C"));
        assert_eq!(e.name(255), Some("last"));
        assert!(!e.is_empty());
        assert!(Encoding::empty().is_empty());
    }
}
