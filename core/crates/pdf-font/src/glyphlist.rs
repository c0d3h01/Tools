//! Glyph names to Unicode: the Adobe Glyph List and the naming rules for
//! names it does not list (`uniXXXX`, `uXXXX`, suffixes, ligatures).
//!
//! ```
//! use tools_pdf_font::glyphlist::to_unicode;
//! assert_eq!(to_unicode("eacute").as_deref(), Some("é"));
//! assert_eq!(to_unicode("uni00410042").as_deref(), Some("AB"));
//! assert_eq!(to_unicode("f_f_i").as_deref(), Some("ffi"));
//! assert_eq!(to_unicode("a.sc").as_deref(), Some("a"));
//! assert_eq!(to_unicode("g123"), None);
//! ```

use crate::data::glyphlist::{AGL_CODES, AGL_MULTI, AGL_NAMES, AGL_OFFSETS};
use crate::data::names::ZAPF_DINGBATS;
use crate::data::packed_find;
use crate::encoding::name_at;

/// The Unicode text of a glyph name from the Adobe Glyph List alone.
pub fn agl(name: &str) -> Option<String> {
    let i = packed_find(AGL_NAMES, &AGL_OFFSETS, name)?;
    match *AGL_CODES.get(i)? {
        0 => {
            let (_, cps) = AGL_MULTI.iter().find(|(n, _)| *n == name)?;
            let s: String = cps.iter().filter_map(|&c| char::from_u32(c as u32)).collect();
            Some(s)
        }
        c => char::from_u32(c as u32).map(String::from),
    }
}

/// The Unicode value of a ZapfDingbats glyph name (`a1` to `a191`), through
/// its code in the font's built-in encoding.
pub fn zapf_dingbats(name: &str) -> Option<char> {
    let code = (0..256usize).find(|&c| ZAPF_DINGBATS.get(c).and_then(|&i| name_at(i)) == Some(name))?;
    char::from_u32(zapf_code_to_unicode(code as u8)?)
}

/// The Unicode value of a code in the ZapfDingbats built-in encoding. The
/// Dingbats block follows the font's layout, except where the block left
/// slots empty and older characters were used instead.
pub(crate) fn zapf_code_to_unicode(code: u8) -> Option<u32> {
    Some(match code {
        0x20 => 0x20,
        0x25 => 0x260E,
        0x2A => 0x261B,
        0x2B => 0x261E,
        0x48 => 0x2605,
        0x6C => 0x25CF,
        0x6E => 0x25A0,
        0x73 => 0x25B2,
        0x74 => 0x25BC,
        0x75 => 0x25C6,
        0x77 => 0x25D7,
        0x21..=0x7E => 0x2700 + (code as u32 - 0x20),
        0x80..=0x8D => 0x2768 + (code as u32 - 0x80),
        0xA1..=0xA7 => 0x2761 + (code as u32 - 0xA1),
        0xA8 => 0x2663,
        0xA9 => 0x2666,
        0xAA => 0x2665,
        0xAB => 0x2660,
        0xAC..=0xB5 => 0x2460 + (code as u32 - 0xAC),
        0xB6..=0xD4 => 0x2776 + (code as u32 - 0xB6),
        0xD5 => 0x2192,
        0xD6 => 0x2194,
        0xD7 => 0x2195,
        0xD8..=0xEF => 0x2798 + (code as u32 - 0xD8),
        0xF1..=0xFE => 0x27B1 + (code as u32 - 0xF1),
        _ => return None,
    })
}

fn hex_digits(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

fn scalar(v: u32) -> Option<char> {
    if (0xD800..0xE000).contains(&v) {
        return None;
    }
    char::from_u32(v)
}

/// One underscore-separated component.
fn component(c: &str, zapf: bool) -> Option<String> {
    if zapf {
        if let Some(ch) = zapf_dingbats(c) {
            return Some(ch.to_string());
        }
    }
    if let Some(s) = agl(c) {
        return Some(s);
    }
    if let Some(hex) = c.strip_prefix("uni") {
        if !hex.is_empty() && hex.len() % 4 == 0 {
            let mut out = String::new();
            for i in (0..hex.len()).step_by(4) {
                let v = hex_digits(hex.get(i..i + 4)?)?;
                out.push(scalar(v)?);
            }
            return Some(out);
        }
    }
    if let Some(hex) = c.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) {
            return scalar(hex_digits(hex)?).map(String::from);
        }
    }
    None
}

/// The Unicode text of a glyph name, following the glyph list
/// specification: text after the first period is dropped, underscores
/// separate components, and each component is looked up in the list or
/// read as `uniXXXX[XXXX...]` or `uXXXX` to `uXXXXXX`. `None` when no
/// component gives anything.
pub fn to_unicode(name: &str) -> Option<String> {
    name_to_unicode(name, false)
}

/// [`to_unicode`], also reading ZapfDingbats names when `zapf` is set.
pub fn name_to_unicode(name: &str, zapf: bool) -> Option<String> {
    let base = match name.find('.') {
        Some(0) => return if name == ".notdef" { None } else { component(name, zapf) },
        Some(p) => name.get(..p)?,
        None => name,
    };
    let mut out = String::new();
    let mut any = false;
    for c in base.split('_') {
        if let Some(s) = component(c, zapf) {
            out.push_str(&s);
            any = true;
        }
    }
    any.then_some(out)
}

/// The index of `name` in the glyph list (for tests and table checks).
#[cfg(test)]
pub(crate) fn agl_len() -> usize {
    AGL_OFFSETS.len() - 1
}

/// Entry `i` of the glyph list (for tests).
#[cfg(test)]
pub(crate) fn agl_name(i: usize) -> Option<&'static str> {
    crate::data::packed(AGL_NAMES, &AGL_OFFSETS, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_sorted_and_complete() {
        assert!(agl_len() > 4000);
        for i in 1..agl_len() {
            assert!(agl_name(i - 1) < agl_name(i));
        }
        assert_eq!(agl("A").as_deref(), Some("A"));
        assert_eq!(agl("zuhiragana").as_deref(), Some("\u{305A}"));
        assert_eq!(agl("dalethatafpatah").as_deref(), Some("\u{05D3}\u{05B2}"));
        assert_eq!(agl("nonexistent"), None);
    }

    #[test]
    fn naming_rules() {
        assert_eq!(to_unicode("uni20AC").as_deref(), Some("€"));
        assert_eq!(to_unicode("uni20ac").as_deref(), Some("€"));
        assert_eq!(to_unicode("u1F600").as_deref(), Some("😀"));
        assert_eq!(to_unicode("uniD800"), None);
        assert_eq!(to_unicode("uni12"), None);
        assert_eq!(
            to_unicode("Lcommaaccent_uni20AC0308_u1040C.alternate").as_deref(),
            Some("\u{013B}\u{20AC}\u{0308}\u{1040C}")
        );
        assert_eq!(to_unicode(".notdef"), None);
        assert_eq!(to_unicode(""), None);
        assert_eq!(to_unicode("_"), None);
        assert_eq!(to_unicode("f_i").as_deref(), Some("fi"));
    }

    #[test]
    fn dingbats() {
        assert_eq!(zapf_dingbats("a1"), Some('\u{2701}'));
        assert_eq!(zapf_dingbats("a4"), Some('\u{260E}'));
        assert_eq!(name_to_unicode("a100", true).as_deref(), Some("\u{275E}"));
        assert_eq!(zapf_dingbats("space"), Some(' '));
        assert_eq!(zapf_dingbats("A"), None);
    }
}
