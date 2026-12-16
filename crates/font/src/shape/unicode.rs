//! Unicode properties the shaper needs, read from the generated tables.

use super::unicode_tables as t;

/// General category, in the order of the generated table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(crate) enum Gc {
    Control = 0,
    Format,
    Unassigned,
    PrivateUse,
    Surrogate,
    LowercaseLetter,
    ModifierLetter,
    OtherLetter,
    TitlecaseLetter,
    UppercaseLetter,
    SpacingMark,
    EnclosingMark,
    NonSpacingMark,
    DecimalNumber,
    LetterNumber,
    OtherNumber,
    ConnectPunctuation,
    DashPunctuation,
    ClosePunctuation,
    FinalPunctuation,
    InitialPunctuation,
    OtherPunctuation,
    OpenPunctuation,
    CurrencySymbol,
    ModifierSymbol,
    MathSymbol,
    OtherSymbol,
    LineSeparator,
    ParagraphSeparator,
    SpaceSeparator,
}

const GC_ALL: [Gc; 30] = [
    Gc::Control,
    Gc::Format,
    Gc::Unassigned,
    Gc::PrivateUse,
    Gc::Surrogate,
    Gc::LowercaseLetter,
    Gc::ModifierLetter,
    Gc::OtherLetter,
    Gc::TitlecaseLetter,
    Gc::UppercaseLetter,
    Gc::SpacingMark,
    Gc::EnclosingMark,
    Gc::NonSpacingMark,
    Gc::DecimalNumber,
    Gc::LetterNumber,
    Gc::OtherNumber,
    Gc::ConnectPunctuation,
    Gc::DashPunctuation,
    Gc::ClosePunctuation,
    Gc::FinalPunctuation,
    Gc::InitialPunctuation,
    Gc::OtherPunctuation,
    Gc::OpenPunctuation,
    Gc::CurrencySymbol,
    Gc::ModifierSymbol,
    Gc::MathSymbol,
    Gc::OtherSymbol,
    Gc::LineSeparator,
    Gc::ParagraphSeparator,
    Gc::SpaceSeparator,
];

impl Gc {
    pub(crate) fn from_u8(v: u8) -> Gc {
        GC_ALL.get(v as usize).copied().unwrap_or(Gc::Unassigned)
    }

    /// Mn, Mc or Me.
    pub(crate) fn is_mark(self) -> bool {
        matches!(self, Gc::SpacingMark | Gc::EnclosingMark | Gc::NonSpacingMark)
    }
}

/// The value of an inversion map packed as `(start << 8) | value`.
fn invmap(table: &[u32], cp: u32) -> u8 {
    // Index of the last entry whose start is <= cp.
    let key = (cp << 8) | 0xff;
    let i = table.partition_point(|&e| e <= key);
    if i == 0 {
        return 0;
    }
    table.get(i - 1).map_or(0, |&e| (e & 0xff) as u8)
}

/// General category.
pub(crate) fn general_category(cp: u32) -> Gc {
    Gc::from_u8(invmap(t::GENERAL_CATEGORY, cp))
}

/// Combining class, rearranged for shaping (Arabic shadda first and so on).
pub(crate) fn combining_class(cp: u32) -> u8 {
    invmap(t::COMBINING_CLASS, cp)
}

/// Script index into `SCRIPT_TAGS` (0 Unknown, 1 Common, 2 Inherited).
pub(crate) fn script(cp: u32) -> u8 {
    invmap(t::SCRIPT, cp)
}

pub(crate) const SCRIPT_UNKNOWN: u8 = 0;
pub(crate) const SCRIPT_COMMON: u8 = 1;
pub(crate) const SCRIPT_INHERITED: u8 = 2;

/// ISO 15924 code and OpenType tag of a script index.
pub(crate) fn script_tags(index: u8) -> ([u8; 4], [u8; 4]) {
    t::SCRIPT_TAGS
        .get(index as usize)
        .map_or((*b"Zzzz", *b"DFLT"), |(iso, ot)| (**iso, **ot))
}

/// Finds a script index from an ISO 15924 code or an OpenType script tag.
pub(crate) fn script_from_tag(tag: [u8; 4]) -> Option<u8> {
    let i = t::SCRIPT_TAGS
        .iter()
        .position(|(iso, ot)| **iso == tag || **ot == tag)
        .or_else(|| {
            // Second-generation OpenType tags and lower-case ISO codes.
            let lower = tag.map(|b| b.to_ascii_lowercase());
            let alt: Option<[u8; 4]> = match &lower {
                b"dev2" | b"dev3" => Some(*b"deva"),
                b"bng2" | b"bng3" => Some(*b"beng"),
                b"gjr2" | b"gjr3" => Some(*b"gujr"),
                b"gur2" | b"gur3" => Some(*b"guru"),
                b"knd2" | b"knd3" => Some(*b"knda"),
                b"mlm2" | b"mlm3" => Some(*b"mlym"),
                b"ory2" | b"ory3" => Some(*b"orya"),
                b"tml2" | b"tml3" => Some(*b"taml"),
                b"tel2" | b"tel3" => Some(*b"telu"),
                b"mym2" => Some(*b"mymr"),
                b"hira" => Some(*b"kana"),
                _ => None,
            };
            let want = alt.unwrap_or(lower);
            t::SCRIPT_TAGS
                .iter()
                .position(|(iso, ot)| **ot == want || iso.map(|b| b.to_ascii_lowercase()) == want)
        })?;
    u8::try_from(i).ok()
}

/// Joining type used by Arabic joining.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joining {
    U = 0,
    L = 1,
    R = 2,
    D = 3,
    Alaph = 4,
    DalathRish = 5,
    T = 6,
}

/// Joining type (C is reported as D).
pub(crate) fn joining_type(cp: u32, gc: Gc) -> Joining {
    match invmap(t::JOINING_TYPE, cp) {
        0 => Joining::U,
        1 => Joining::L,
        2 => Joining::R,
        3 => Joining::D,
        4 => Joining::Alaph,
        5 => Joining::DalathRish,
        6 => Joining::T,
        _ => {
            if matches!(gc, Gc::NonSpacingMark | Gc::EnclosingMark | Gc::Format) {
                Joining::T
            } else {
                Joining::U
            }
        }
    }
}

/// Indic category and position (`indic::Cat`/`indic::Pos` values), or
/// (other, end) for characters not in the table.
pub(crate) fn indic(cp: u32) -> (u8, u8) {
    match t::INDIC.binary_search_by_key(&cp, |e| e.0) {
        Ok(i) => t::INDIC.get(i).map_or((0, 14), |e| (e.1, e.2)),
        Err(_) => (0, 14),
    }
}

/// The bidi mirror of a character, if it has one.
pub(crate) fn mirror(cp: u32) -> Option<u32> {
    let c = u16::try_from(cp).ok()?;
    let i = t::MIRRORING.binary_search_by_key(&c, |e| e[0]).ok()?;
    t::MIRRORING.get(i).map(|e| e[1] as u32)
}

/// Whether a character is default-ignorable (invisible when unsupported).
pub(crate) fn is_default_ignorable(cp: u32) -> bool {
    // Inversion list: the number of entries <= cp is odd inside a range.
    let n = t::DEFAULT_IGNORABLE.partition_point(|&e| e <= cp);
    n % 2 == 1
}

/// Canonical decomposition into one or two characters.
pub(crate) fn decompose(cp: u32) -> Option<(u32, Option<u32>)> {
    // Hangul syllables decompose algorithmically.
    if (0xAC00..0xAC00 + 11172).contains(&cp) {
        let s = cp - 0xAC00;
        let t_index = s % 28;
        return Some(if t_index == 0 {
            (0x1100 + s / 588, Some(0x1161 + (s % 588) / 28))
        } else {
            (cp - t_index, Some(0x11A7 + t_index))
        });
    }
    let c = u16::try_from(cp).ok()?;
    let i = t::DECOMPOSITION.binary_search_by_key(&c, |e| e[0]).ok()?;
    let e = t::DECOMPOSITION.get(i)?;
    Some((e[1] as u32, if e[2] == 0 { None } else { Some(e[2] as u32) }))
}

/// Canonical composition of two characters, if Unicode allows it.
pub(crate) fn compose(a: u32, b: u32) -> Option<u32> {
    // Hangul LV and LVT.
    if (0x1100..0x1113).contains(&a) && (0x1161..0x1176).contains(&b) {
        return Some(0xAC00 + ((a - 0x1100) * 21 + (b - 0x1161)) * 28);
    }
    if (0xAC00..0xAC00 + 11172).contains(&a) && (a - 0xAC00).is_multiple_of(28) && (0x11A8..0x11C3).contains(&b) {
        return Some(a + b - 0x11A7);
    }
    let (a, b) = (u16::try_from(a).ok()?, u16::try_from(b).ok()?);
    let i = t::COMPOSITION.binary_search_by(|e| (e[0], e[1]).cmp(&(a, b))).ok()?;
    t::COMPOSITION.get(i).map(|e| e[2] as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties() {
        assert_eq!(general_category('a' as u32), Gc::LowercaseLetter);
        assert_eq!(general_category(0x0301), Gc::NonSpacingMark);
        assert_eq!(general_category(0x093F), Gc::SpacingMark);
        assert_eq!(general_category(0x200D), Gc::Format);
        assert_eq!(general_category(0x10FFFF), Gc::Unassigned);
        assert_eq!(combining_class(0x0301), 230);
        assert_eq!(combining_class(0x094D), 9);
        // Shadda sorts before the other Arabic vowel signs.
        assert!(combining_class(0x0651) < combining_class(0x064E));
        assert_eq!(combining_class('a' as u32), 0);
        assert_eq!(script_tags(script('a' as u32)).1, *b"latn");
        assert_eq!(script_tags(script(0x0915)).1, *b"deva");
        assert_eq!(script_tags(script(0x0628)).1, *b"arab");
        assert_eq!(script_tags(script(0x3042)).1, *b"kana");
        assert_eq!(script_tags(script(0x4E00)).1, *b"hani");
        assert_eq!(script(' ' as u32), SCRIPT_COMMON);
        assert_eq!(script(0x0301), SCRIPT_INHERITED);
        assert_eq!(script_from_tag(*b"dev2"), Some(script(0x0915)));
        assert_eq!(script_from_tag(*b"Deva"), Some(script(0x0915)));
        assert_eq!(script_from_tag(*b"Hira"), Some(script(0x3042)));
        assert_eq!(script_from_tag(*b"zzzq"), None);
        assert_eq!(joining_type(0x0628, Gc::OtherLetter), Joining::D);
        assert_eq!(joining_type(0x0627, Gc::OtherLetter), Joining::R);
        assert_eq!(joining_type(0x064E, Gc::NonSpacingMark), Joining::T);
        assert_eq!(joining_type(0x200D, Gc::Format), Joining::D);
        assert_eq!(joining_type(0x200C, Gc::Format), Joining::U);
        assert_eq!(joining_type(0x0640, Gc::ModifierLetter), Joining::D);
        assert_eq!(joining_type(0x0710, Gc::OtherLetter), Joining::Alaph);
        assert_eq!(joining_type('a' as u32, Gc::LowercaseLetter), Joining::U);
        assert_eq!(mirror('(' as u32), Some(')' as u32));
        assert_eq!(mirror('a' as u32), None);
        assert!(is_default_ignorable(0x200D));
        assert!(is_default_ignorable(0x00AD));
        assert!(!is_default_ignorable('a' as u32));
        assert!(is_default_ignorable(0xE0001));
        assert_eq!(decompose(0x00E9), Some(('e' as u32, Some(0x0301))));
        assert_eq!(decompose(0x0958), Some((0x0915, Some(0x093C))));
        assert_eq!(compose('e' as u32, 0x0301), Some(0x00E9));
        // A composition exclusion does not compose.
        assert_eq!(compose(0x0915, 0x093C), None);
        assert_eq!(compose(0x0928, 0x093C), Some(0x0929));
        assert_eq!(decompose(0xD55C), Some((0xD558, Some(0x11AB))));
        assert_eq!(compose(0xD558, 0x11AB), Some(0xD55C));
        assert_eq!(compose(0x1112, 0x1161), Some(0xD558));
        assert_eq!(indic(0x0915), (1, 4));
        assert_eq!(indic(0x093F).1, 2);
    }
}
