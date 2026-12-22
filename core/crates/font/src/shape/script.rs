//! Scripts: splitting text into script runs, script directions, the
//! OpenType script tags to look for, and language tags.

use std::ops::Range;

use super::unicode::{script, script_from_tag, script_tags, SCRIPT_COMMON, SCRIPT_INHERITED, SCRIPT_UNKNOWN};
use super::Direction;
use crate::sfnt::Tag;

/// ISO 15924 codes of the scripts written right to left.
const RTL: [&[u8; 4]; 34] = [
    b"Arab", b"Hebr", b"Syrc", b"Thaa", b"Cprt", b"Khar", b"Phnx", b"Nkoo", b"Lydi", b"Avst", b"Armi", b"Phli", b"Prti", b"Sarb", b"Orkh",
    b"Samr", b"Mand", b"Merc", b"Mero", b"Mani", b"Mend", b"Nbat", b"Narb", b"Palm", b"Phlp", b"Hatr", b"Adlm", b"Rohg", b"Sogo", b"Sogd",
    b"Elym", b"Chrs", b"Yezi", b"Ougr",
];

/// Scripts written in either direction: a requested direction is never
/// reversed for them.
const EITHER: [&[u8; 4]; 4] = [b"Hung", b"Ital", b"Runr", b"Tfng"];

/// The script's own horizontal direction, `None` when it has none.
pub(crate) fn native_direction(index: u8) -> Option<Direction> {
    let iso = script_tags(index).0;
    if RTL.contains(&&iso) {
        Some(Direction::Rtl)
    } else if EITHER.contains(&&iso) {
        None
    } else {
        Some(Direction::Ltr)
    }
}

/// The direction a script is written in: right to left for Arabic,
/// Hebrew, Syriac, Thaana, N'Ko and other right-to-left scripts, left to
/// right for everything else (including unknown tags).
///
/// `script` is an OpenType script tag (`arab`, `dev2`) or an ISO 15924 code
/// (`Arab`).
///
/// ```
/// use tools_font::{script_direction, Direction, Tag};
/// assert_eq!(script_direction(Tag::new(b"arab")), Direction::Rtl);
/// assert_eq!(script_direction(Tag::new(b"Deva")), Direction::Ltr);
/// ```
pub fn script_direction(script: Tag) -> Direction {
    script_from_tag(script.0).and_then(native_direction).unwrap_or(Direction::Ltr)
}

/// Splits text into runs of one script, as byte ranges with the OpenType
/// script tag of each run.
///
/// Characters common to scripts (spaces, digits, punctuation) and combining
/// marks belong to the run they are in; at the start of the text they join
/// the first run with a script. Text with no script at all is one `DFLT`
/// run. Hiragana and katakana are both `kana`, Devanagari is `deva` (the
/// shaper tries `dev2` first on its own). Runs are not bidirectional runs:
/// ordering runs of different directions is up to the caller.
///
/// ```
/// use tools_font::{script_runs, Tag};
/// let runs = script_runs("abc مرحبا");
/// assert_eq!(runs, vec![(0..4, Tag::new(b"latn")), (4..14, Tag::new(b"arab"))]);
/// ```
pub fn script_runs(text: &str) -> Vec<(Range<usize>, Tag)> {
    let mut runs: Vec<(Range<usize>, u8)> = Vec::new();
    let mut current: Option<u8> = None;
    let mut run_start = 0;
    for (i, ch) in text.char_indices() {
        let s = script(ch as u32);
        if s == SCRIPT_COMMON || s == SCRIPT_INHERITED || s == SCRIPT_UNKNOWN {
            continue;
        }
        match current {
            None => current = Some(s),
            Some(c) if c == s || script_tags(c).1 == script_tags(s).1 => {}
            Some(c) => {
                runs.push((run_start..i, c));
                run_start = i;
                current = Some(s);
            }
        }
    }
    match current {
        Some(c) => runs.push((run_start..text.len(), c)),
        None if !text.is_empty() => return vec![(0..text.len(), Tag::new(b"DFLT"))],
        None => {}
    }
    runs.into_iter().map(|(r, s)| (r, Tag(script_tags(s).1))).collect()
}

/// The script of the first character that has one (Common when none).
pub(crate) fn guess_script(text: &str) -> u8 {
    text.chars()
        .map(|c| script(c as u32))
        .find(|&s| s != SCRIPT_COMMON && s != SCRIPT_INHERITED && s != SCRIPT_UNKNOWN)
        .unwrap_or(SCRIPT_COMMON)
}

/// The OpenType script tags to look for, best first.
pub(crate) fn ot_candidates(index: u8) -> Vec<[u8; 4]> {
    let (iso, ot) = script_tags(index);
    let new_tag: Option<&[u8; 4]> = match &iso {
        b"Beng" => Some(b"bng2"),
        b"Deva" => Some(b"dev2"),
        b"Gujr" => Some(b"gjr2"),
        b"Guru" => Some(b"gur2"),
        b"Knda" => Some(b"knd2"),
        b"Mlym" => Some(b"mlm2"),
        b"Orya" => Some(b"ory2"),
        b"Taml" => Some(b"tml2"),
        b"Telu" => Some(b"tel2"),
        b"Mymr" => Some(b"mym2"),
        _ => None,
    };
    let mut v = Vec::new();
    if let Some(t) = new_tag {
        v.push(*t);
    }
    v.push(ot);
    v
}

/// ISO 639 codes and the OpenType language system tags they map to.
const LANGUAGES: [(&[u8; 3], &[u8; 4]); 48] = [
    (b"ar ", b"ARA "),
    (b"as ", b"ASM "),
    (b"be ", b"BEL "),
    (b"bg ", b"BGR "),
    (b"bn ", b"BEN "),
    (b"ca ", b"CAT "),
    (b"cs ", b"CSY "),
    (b"da ", b"DAN "),
    (b"de ", b"DEU "),
    (b"el ", b"ELL "),
    (b"en ", b"ENG "),
    (b"es ", b"ESP "),
    (b"fa ", b"FAR "),
    (b"fi ", b"FIN "),
    (b"fr ", b"FRA "),
    (b"gu ", b"GUJ "),
    (b"he ", b"IWR "),
    (b"hi ", b"HIN "),
    (b"hr ", b"HRV "),
    (b"hu ", b"HUN "),
    (b"it ", b"ITA "),
    (b"ja ", b"JAN "),
    (b"kn ", b"KAN "),
    (b"ko ", b"KOR "),
    (b"kok", b"KOK "),
    (b"ks ", b"KSH "),
    (b"ku ", b"KUR "),
    (b"mai", b"MTH "),
    (b"mk ", b"MKD "),
    (b"ml ", b"MAL "),
    (b"mr ", b"MAR "),
    (b"ne ", b"NEP "),
    (b"nl ", b"NLD "),
    (b"pa ", b"PAN "),
    (b"pl ", b"PLK "),
    (b"ps ", b"PAS "),
    (b"pt ", b"PTG "),
    (b"ro ", b"ROM "),
    (b"ru ", b"RUS "),
    (b"sa ", b"SAN "),
    (b"sd ", b"SND "),
    (b"sr ", b"SRB "),
    (b"ta ", b"TAM "),
    (b"te ", b"TEL "),
    (b"tr ", b"TRK "),
    (b"uk ", b"UKR "),
    (b"ur ", b"URD "),
    (b"zh ", b"ZHS "),
];

/// The language system tags to look for: an OpenType tag as given, or the
/// tag for a lower-case ISO 639 code.
pub(crate) fn language_candidates(lang: Option<Tag>) -> Vec<[u8; 4]> {
    let Some(Tag(t)) = lang else { return Vec::new() };
    let lower = t.iter().take_while(|b| **b != b' ').all(|b| b.is_ascii_lowercase()) && t[0] != b' ';
    let iso_len = t.iter().take_while(|b| **b != b' ').count();
    if lower && (2..=3).contains(&iso_len) && t[iso_len..].iter().all(|b| *b == b' ') {
        let key = [t[0], t[1], t[2]];
        return LANGUAGES.iter().filter(|(k, _)| **k == key).map(|(_, v)| **v).collect();
    }
    vec![t]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs() {
        assert!(script_runs("").is_empty());
        assert_eq!(script_runs("123 !"), vec![(0..5, Tag::new(b"DFLT"))]);
        assert_eq!(script_runs("  hello"), vec![(0..7, Tag::new(b"latn"))]);
        let r = script_runs("नमस्ते world");
        assert_eq!(r, vec![(0..19, Tag::new(b"deva")), (19..24, Tag::new(b"latn"))]);
        // Hiragana and katakana are one run.
        assert_eq!(script_runs("ひらカタ"), vec![(0..12, Tag::new(b"kana"))]);
        // A combining mark stays in the run it follows.
        assert_eq!(script_runs("e\u{301}ب"), vec![(0..3, Tag::new(b"latn")), (3..5, Tag::new(b"arab"))]);
    }

    #[test]
    fn tags() {
        assert_eq!(script_direction(Tag::new(b"arab")), Direction::Rtl);
        assert_eq!(script_direction(Tag::new(b"Hebr")), Direction::Rtl);
        assert_eq!(script_direction(Tag::new(b"dev2")), Direction::Ltr);
        assert_eq!(script_direction(Tag::new(b"zzzz")), Direction::Ltr);
        assert_eq!(ot_candidates(script(0x0915)), vec![*b"dev2", *b"deva"]);
        assert_eq!(ot_candidates(script('a' as u32)), vec![*b"latn"]);
        assert_eq!(language_candidates(Some(Tag::new(b"mr  "))), vec![*b"MAR "]);
        assert_eq!(language_candidates(Some(Tag::new(b"MAR "))), vec![*b"MAR "]);
        assert_eq!(language_candidates(Some(Tag::new(b"xx  "))), Vec::<[u8; 4]>::new());
        assert_eq!(language_candidates(None), Vec::<[u8; 4]>::new());
        assert_eq!(guess_script("12 ب"), script(0x0628));
    }
}
