//! The Arabic engine: joining analysis that picks each letter's
//! positional form feature, and the feature order Arabic fonts expect.

use super::buffer::Buffer;
use super::plan::{ff, Builder, Map, Pause};
use super::unicode::{joining_type, Joining};

/// Positional form features in the order they are applied; the index is
/// the action the joining machine assigns.
pub(crate) const FEATURES: [&[u8; 4]; 7] = [b"isol", b"fina", b"fin2", b"fin3", b"medi", b"med2", b"init"];

const ISOL: u8 = 0;
const FINA: u8 = 1;
const FIN2: u8 = 2;
const FIN3: u8 = 3;
const MEDI: u8 = 4;
const MED2: u8 = 5;
const INIT: u8 = 6;
const NONE: u8 = 7;

/// (action for the previous letter, action for this one, next state),
/// indexed by state and joining type (U, L, R, D, Alaph, Dalath-Rish).
const STATES: [[(u8, u8, u8); 6]; 7] = [
    // State 0: prev was U, not willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (NONE, ISOL, 1),
        (NONE, ISOL, 2),
        (NONE, ISOL, 1),
        (NONE, ISOL, 6),
    ],
    // State 1: prev was R or ISOL/Alaph, not willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (NONE, ISOL, 1),
        (NONE, ISOL, 2),
        (NONE, FIN2, 5),
        (NONE, ISOL, 6),
    ],
    // State 2: prev was D/L in ISOL form, willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (INIT, FINA, 1),
        (INIT, FINA, 3),
        (INIT, FINA, 4),
        (INIT, FINA, 6),
    ],
    // State 3: prev was D in FINA form, willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (MEDI, FINA, 1),
        (MEDI, FINA, 3),
        (MEDI, FINA, 4),
        (MEDI, FINA, 6),
    ],
    // State 4: prev was FINA Alaph, not willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (MED2, ISOL, 1),
        (MED2, ISOL, 2),
        (MED2, FIN2, 5),
        (MED2, ISOL, 6),
    ],
    // State 5: prev was FIN2/FIN3 Alaph, not willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (ISOL, ISOL, 1),
        (ISOL, ISOL, 2),
        (ISOL, FIN2, 5),
        (ISOL, ISOL, 6),
    ],
    // State 6: prev was Dalath/Rish, not willing to join.
    [
        (NONE, NONE, 0),
        (NONE, ISOL, 2),
        (NONE, ISOL, 1),
        (NONE, ISOL, 2),
        (NONE, FIN3, 5),
        (NONE, ISOL, 6),
    ],
];

/// Requests the Arabic features. `arabic` is false for Syriac, which has
/// no pause after `rlig`.
pub(crate) fn collect_features(b: &mut Builder, arabic: bool) {
    b.enable(b"stch", 0);
    b.gsub_pause(Pause::None);
    b.enable(b"ccmp", ff::MANUAL_ZWJ);
    b.enable(b"locl", ff::MANUAL_ZWJ);
    b.gsub_pause(Pause::None);
    for f in FEATURES {
        b.add(f, 0, 1);
        b.gsub_pause(Pause::None);
    }
    b.enable(b"rlig", ff::MANUAL_ZWJ);
    if arabic {
        b.gsub_pause(Pause::None);
    }
    b.enable(b"rclt", ff::MANUAL_ZWJ);
    b.enable(b"calt", ff::MANUAL_ZWJ);
    b.gsub_pause(Pause::None);
    b.enable(b"mset", 0);
}

/// The action (an index into `FEATURES`, or none) for each glyph.
pub(crate) fn joining_actions(buf: &Buffer) -> Vec<u8> {
    let mut actions = vec![NONE; buf.len()];
    let mut prev: Option<usize> = None;
    let mut state = 0usize;
    for (i, g) in buf.info.iter().enumerate() {
        let t = joining_type(g.cp, g.gc);
        let column = match t {
            Joining::T => continue,
            Joining::U => 0,
            Joining::L => 1,
            Joining::R => 2,
            Joining::D => 3,
            Joining::Alaph => 4,
            Joining::DalathRish => 5,
        };
        let Some(&(prev_action, cur_action, next)) = STATES.get(state).and_then(|s| s.get(column)) else {
            break;
        };
        if prev_action != NONE {
            if let Some(p) = prev.and_then(|p| actions.get_mut(p)) {
                *p = prev_action;
            }
        }
        if let Some(a) = actions.get_mut(i) {
            *a = cur_action;
        }
        prev = Some(i);
        state = next as usize;
    }
    actions
}

/// Sets each glyph's positional form mask.
pub(crate) fn setup_masks(buf: &mut Buffer, map: &Map) {
    let masks: Vec<u32> = FEATURES.iter().map(|f| map.one_mask(f)).collect();
    let actions = joining_actions(buf);
    for (g, a) in buf.info.iter_mut().zip(actions) {
        if let Some(&m) = masks.get(a as usize) {
            g.mask |= m;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::buffer::{Dir, GlyphInfo};
    use super::super::set_unicode_props;
    use super::*;

    fn actions(text: &str) -> Vec<u8> {
        let info: Vec<GlyphInfo> = text
            .chars()
            .map(|c| {
                let mut g = GlyphInfo {
                    cp: c as u32,
                    ..GlyphInfo::default()
                };
                set_unicode_props(&mut g);
                g
            })
            .collect();
        joining_actions(&Buffer::new(info, Dir::Rtl))
    }

    #[test]
    fn joining() {
        // Beh Beh Beh: init medi fina.
        assert_eq!(actions("\u{628}\u{628}\u{628}"), vec![INIT, MEDI, FINA]);
        // Alef does not join to the left: Beh Alef Beh = init fina isol.
        assert_eq!(actions("\u{628}\u{627}\u{628}"), vec![INIT, FINA, ISOL]);
        // A transparent mark is skipped.
        assert_eq!(actions("\u{628}\u{64e}\u{628}"), vec![INIT, NONE, FINA]);
        // ZWNJ breaks joining, ZWJ forces it.
        assert_eq!(actions("\u{628}\u{200c}\u{628}"), vec![ISOL, NONE, ISOL]);
        assert_eq!(actions("\u{628}\u{200d}"), vec![INIT, FINA]);
        // A lone letter and non-joining text.
        assert_eq!(actions("\u{628}"), vec![ISOL]);
        assert_eq!(actions("a b"), vec![NONE, NONE, NONE]);
        // Syriac Alaph after a dual-joining letter takes fin2 or med2 rules.
        assert_eq!(actions("\u{712}\u{710}"), vec![INIT, FINA]);
        assert_eq!(actions("\u{710}"), vec![ISOL]);
    }
}
