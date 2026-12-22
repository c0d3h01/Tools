//! The Indic engine, for Devanagari: syllables, reordering before and after
//! the basic features, and the masks that limit each feature to the right
//! glyphs.

use super::apply::would_substitute;
use super::buffer::{Buffer, GlyphInfo};
use super::indic_machine::{SYLLABLE_ACCEPT, SYLLABLE_NEXT};
use super::ot::LookupList;
use super::plan::{ff, Builder, Map, Pause};
use super::unicode::{indic, Gc};

/// Categories (`GlyphInfo::shaper_a`), as in the generated table.
// Some categories only appear in the syllable patterns (see indic_patterns.rs).
#[allow(dead_code)]
pub(crate) mod cat {
    pub const C: u8 = 1;
    pub const V: u8 = 2;
    pub const N: u8 = 3;
    pub const H: u8 = 4;
    pub const ZWNJ: u8 = 5;
    pub const ZWJ: u8 = 6;
    pub const M: u8 = 7;
    pub const SM: u8 = 8;
    pub const A: u8 = 9;
    pub const PLACEHOLDER: u8 = 10;
    pub const DOTTEDCIRCLE: u8 = 11;
    pub const RS: u8 = 12;
    pub const REPHA: u8 = 13;
    pub const RA: u8 = 14;
    pub const CM: u8 = 15;
    pub const SYMBOL: u8 = 16;
    pub const CS: u8 = 17;
}

/// Positions (`GlyphInfo::shaper_b`), in visual order.
pub(crate) mod pos {
    pub const START: u8 = 0;
    pub const RA_TO_BECOME_REPH: u8 = 1;
    pub const PRE_M: u8 = 2;
    pub const PRE_C: u8 = 3;
    pub const BASE_C: u8 = 4;
    pub const BELOW_C: u8 = 8;
    pub const POST_C: u8 = 11;
    pub const AFTER_POST: u8 = 12;
    pub const SMVD: u8 = 13;
}

const fn flag(c: u8) -> u32 {
    1u32 << c
}

const CONSONANT_FLAGS: u32 =
    flag(cat::C) | flag(cat::CS) | flag(cat::RA) | flag(cat::CM) | flag(cat::V) | flag(cat::PLACEHOLDER) | flag(cat::DOTTEDCIRCLE);
const JOINER_FLAGS: u32 = flag(cat::ZWJ) | flag(cat::ZWNJ);

/// Syllable kinds (the low four bits of `GlyphInfo::syllable`).
#[allow(dead_code)]
pub(crate) mod syl {
    pub const CONSONANT: u8 = 0;
    pub const VOWEL: u8 = 1;
    pub const STANDALONE: u8 = 2;
    pub const SYMBOL: u8 = 3;
    pub const BROKEN: u8 = 4;
    pub const NON_INDIC: u8 = 5;
}

/// Basic features, applied one stage each after initial reordering, then
/// the presentation features after final reordering.
const FEATURES: [(&[u8; 4], u32); 17] = [
    (b"nukt", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"akhn", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"rphf", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"rkrf", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"pref", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"blwf", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"abvf", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"half", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"pstf", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"vatu", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"cjct", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"init", ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"pres", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"abvs", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"blws", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"psts", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
    (b"haln", ff::GLOBAL | ff::MANUAL_JOINERS | ff::PER_SYLLABLE),
];
const BASIC_FEATURES: usize = 11;

/// Requests the Indic features with their pauses.
pub(crate) fn collect_features(b: &mut Builder) {
    b.gsub_pause(Pause::IndicSyllables);
    b.enable(b"locl", ff::PER_SYLLABLE);
    b.enable(b"ccmp", ff::PER_SYLLABLE);
    b.gsub_pause(Pause::IndicInitial);
    for (tag, flags) in &FEATURES[..BASIC_FEATURES] {
        b.add(tag, *flags, 1);
        b.gsub_pause(Pause::None);
    }
    b.gsub_pause(Pause::IndicFinal);
    for (tag, flags) in &FEATURES[BASIC_FEATURES..] {
        b.add(tag, *flags, 1);
    }
}

/// Changes to the common features: no `liga`, and syllables are cleared
/// before the caller's features.
pub(crate) fn override_features(b: &mut Builder) {
    b.disable(b"liga");
    b.gsub_pause(Pause::ClearSyllables);
}

/// What the reordering steps need from the plan and the font.
pub(crate) struct IndicPlan {
    is_old_spec: bool,
    virama_glyph: u16,
    zero_context: bool,
    rphf: Vec<u16>,
    pref: Vec<u16>,
    blwf: Vec<u16>,
    pstf: Vec<u16>,
    vatu: Vec<u16>,
    mask_rphf: u32,
    mask_pref: u32,
    mask_blwf: u32,
    mask_abvf: u32,
    mask_half: u32,
    mask_pstf: u32,
    mask_init: u32,
    dotted_circle: Option<u16>,
}

impl IndicPlan {
    pub fn new(map: &Map, virama_glyph: u16, dotted_circle: Option<u16>) -> IndicPlan {
        let is_old_spec = map.chosen_script[0][3] != b'2';
        let lookups = |tag: &[u8; 4]| -> Vec<u16> { map.stage_lookups(tag).iter().map(|l| l.index).collect() };
        IndicPlan {
            is_old_spec,
            virama_glyph,
            zero_context: !is_old_spec,
            rphf: lookups(b"rphf"),
            pref: lookups(b"pref"),
            blwf: lookups(b"blwf"),
            pstf: lookups(b"pstf"),
            vatu: lookups(b"vatu"),
            mask_rphf: map.mask(b"rphf"),
            mask_pref: map.mask(b"pref"),
            mask_blwf: map.mask(b"blwf"),
            mask_abvf: map.mask(b"abvf"),
            mask_half: map.mask(b"half"),
            mask_pstf: map.mask(b"pstf"),
            mask_init: map.mask(b"init"),
            dotted_circle,
        }
    }

    fn would(&self, gsub: &LookupList, which: &[u16], glyphs: &[u16]) -> bool {
        which
            .iter()
            .any(|&l| gsub.get(l).is_some_and(|lk| would_substitute(lk, glyphs, self.zero_context)))
    }
}

/// Sets each character's Indic category and position.
pub(crate) fn setup_masks(buf: &mut Buffer) {
    for g in &mut buf.info {
        let (c, p) = indic(g.cp);
        g.shaper_a = c;
        g.shaper_b = p;
    }
}

/// Inserts a dotted circle into Devanagari vowel sequences that must not
/// be written (an independent vowel followed by a matra that would make it
/// look like another vowel).
pub(crate) fn preprocess_vowel_constraints(buf: &mut Buffer) {
    let count = buf.len();
    let needs = |a: u32, b: u32| -> bool {
        match a {
            0x0905 => matches!(
                b,
                0x093A | 0x093B | 0x093E | 0x0945 | 0x0946 | 0x0949 | 0x094A | 0x094B | 0x094C | 0x094F | 0x0956 | 0x0957
            ),
            0x0906 => matches!(b, 0x093A | 0x0945 | 0x0946 | 0x0947 | 0x0948),
            0x0909 => b == 0x0941,
            0x090F => matches!(b, 0x0945..=0x0947),
            _ => false,
        }
    };
    if !buf
        .info
        .windows(2)
        .any(|w| needs(w[0].cp, w[1].cp) || (w[0].cp == 0x0930 && w[1].cp == 0x094D))
    {
        return;
    }
    buf.clear_output();
    while buf.idx + 1 < count && buf.successful {
        let a = buf.cur().cp;
        let b = buf.info.get(buf.idx + 1).map_or(0, |g| g.cp);
        let mut matched = needs(a, b);
        if a == 0x0930 && b == 0x094D && buf.info.get(buf.idx + 2).is_some_and(|g| g.cp == 0x0907) {
            buf.next_glyph();
            matched = true;
        }
        buf.next_glyph();
        if matched && buf.idx < count {
            let mut dc = buf.cur();
            dc.cp = 0x25CC;
            dc.uprops &= !super::buffer::uprops::CONTINUATION;
            buf.output_info(dc);
            buf.next_glyph();
        }
    }
    if buf.idx < count {
        buf.next_glyph();
    }
    buf.sync();
}

// ---- Syllables ----

/// Number of Indic categories (the scanner's alphabet).
pub(crate) const CATEGORIES: usize = 18;
/// "No transition" in the syllable machine.
pub(crate) const DEAD: u16 = u16::MAX;
/// "Accepts nothing" in the syllable machine.
pub(crate) const NO_ACCEPT: u8 = u8::MAX;

/// Splits the buffer into syllables (longest match, earlier pattern on a
/// tie, one character of "other" when nothing matches). Returns whether a
/// broken cluster was found.
///
/// Longest-match scanning can look far ahead before falling back to a
/// shorter match; pairs of (DFA state, position) that are known to lead to
/// no match are remembered, so no pair is scanned twice and the whole run
/// takes time linear in its length.
pub(crate) fn find_syllables(buf: &mut Buffer) -> bool {
    let cats: Vec<u8> = buf.info.iter().map(|g| g.shaper_a).collect();
    let n = cats.len();
    let words = SYLLABLE_NEXT.len().div_ceil(64);
    let mut failed = vec![0u64; (n + 1).saturating_mul(words)];
    let is_failed =
        |failed: &[u64], pos: usize, s: u16| failed.get(pos * words + s as usize / 64).is_some_and(|w| w & (1 << (s % 64)) != 0);
    let mut serial: u8 = 1;
    let mut broken = false;
    let mut p = 0;
    let mut trail: Vec<(usize, u16)> = Vec::new();
    while p < n {
        let mut best = (p + 1, syl::NON_INDIC);
        let mut s: u16 = 0;
        let mut i = p;
        trail.clear();
        while let Some(&k) = cats.get(i) {
            let row: Option<&[u16; CATEGORIES]> = SYLLABLE_NEXT.get(s as usize);
            let t = row.and_then(|row| row.get(k as usize)).copied().unwrap_or(DEAD);
            if t == DEAD {
                break;
            }
            i += 1;
            s = t;
            if is_failed(&failed, i, s) {
                break;
            }
            match SYLLABLE_ACCEPT.get(s as usize).copied().filter(|&a| a != NO_ACCEPT) {
                Some(kind) => {
                    best = (i, kind);
                    trail.clear();
                }
                None => trail.push((i, s)),
            }
        }
        // Everything scanned past the match leads nowhere.
        for &(pos, st) in &trail {
            if let Some(w) = failed.get_mut(pos * words + st as usize / 64) {
                *w |= 1 << (st % 64);
            }
        }
        let (end, kind) = best;
        if kind == syl::BROKEN {
            broken = true;
        }
        for g in buf.info.get_mut(p..end).unwrap_or(&mut []) {
            g.syllable = (serial << 4) | kind;
        }
        serial += 1;
        if serial == 16 {
            serial = 1;
        }
        p = end;
    }
    broken
}

/// Clears syllables (before the caller's features).
pub(crate) fn clear_syllables(buf: &mut Buffer) {
    for g in &mut buf.info {
        g.syllable = 0;
    }
}

/// Syllable ranges.
fn syllables(buf: &Buffer) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let len = buf.len();
    for i in 1..=len {
        if i == len || buf.info[i].syllable != buf.info[start].syllable {
            out.push((start, i));
            start = i;
        }
    }
    out
}

fn is_one_of(g: &GlyphInfo, flags: u32) -> bool {
    // A glyph that ligated is not any category any more.
    !g.ligated() && g.shaper_a < 32 && flags & flag(g.shaper_a) != 0
}
fn is_consonant(g: &GlyphInfo) -> bool {
    is_one_of(g, CONSONANT_FLAGS)
}
fn is_joiner(g: &GlyphInfo) -> bool {
    is_one_of(g, JOINER_FLAGS)
}
fn is_halant(g: &GlyphInfo) -> bool {
    is_one_of(g, flag(cat::H))
}
fn cat_in(g: &GlyphInfo, flags: u32) -> bool {
    g.shaper_a < 32 && flags & flag(g.shaper_a) != 0
}

// ---- Initial reordering ----

/// Initial reordering pause: consonant positions from the font, dotted
/// circles in broken clusters, then each syllable.
pub(crate) fn initial_reordering(plan: &IndicPlan, gsub: &LookupList, buf: &mut Buffer, broken: bool) {
    update_consonant_positions(plan, gsub, buf);
    if broken {
        insert_dotted_circles(plan, buf);
    }
    for (start, end) in syllables(buf) {
        if !buf.tick() {
            return;
        }
        let kind = buf.info.get(start).map_or(syl::NON_INDIC, |g| g.syllable & 0x0F);
        if matches!(kind, syl::CONSONANT | syl::VOWEL | syl::STANDALONE | syl::BROKEN) {
            initial_reordering_consonant_syllable(plan, gsub, buf, start, end);
        }
    }
}

fn update_consonant_positions(plan: &IndicPlan, gsub: &LookupList, buf: &mut Buffer) {
    let virama = plan.virama_glyph;
    if virama == 0 {
        return;
    }
    for i in 0..buf.len() {
        if buf.info[i].shaper_b != pos::BASE_C {
            continue;
        }
        if !buf.tick() {
            return;
        }
        let consonant = buf.info[i].glyph;
        let pair = |a: u16, b: u16, which: &[u16]| plan.would(gsub, which, &[a, b]);
        let both = |which: &[u16]| pair(virama, consonant, which) || pair(consonant, virama, which);
        buf.info[i].shaper_b = if both(&plan.blwf) || both(&plan.vatu) {
            pos::BELOW_C
        } else if both(&plan.pstf) || both(&plan.pref) {
            pos::POST_C
        } else {
            pos::BASE_C
        };
    }
}

fn insert_dotted_circles(plan: &IndicPlan, buf: &mut Buffer) {
    let Some(dc_glyph) = plan.dotted_circle else { return };
    buf.clear_output();
    let mut last_syllable = 0u8;
    while buf.idx < buf.len() && buf.successful {
        let cur = buf.cur();
        let s = cur.syllable;
        if last_syllable != s && s & 0x0F == syl::BROKEN {
            last_syllable = s;
            let dc = GlyphInfo {
                glyph: dc_glyph,
                cp: 0x25CC,
                cluster: cur.cluster,
                mask: cur.mask,
                syllable: s,
                shaper_a: cat::DOTTEDCIRCLE,
                shaper_b: 14,
                gc: Gc::Control,
                ..GlyphInfo::default()
            };
            // After a possible repha.
            while buf.idx < buf.len() && buf.successful && buf.cur().syllable == last_syllable && buf.cur().shaper_a == cat::REPHA {
                buf.next_glyph();
            }
            buf.output_info(dc);
        } else {
            buf.next_glyph();
        }
    }
    buf.sync();
}

fn initial_reordering_consonant_syllable(plan: &IndicPlan, gsub: &LookupList, buf: &mut Buffer, start: usize, end: usize) {
    if end > buf.len() || start >= end {
        return;
    }
    // 1. Find the base consonant.
    let mut base = end;
    let mut has_reph = false;
    let mut limit = start;
    {
        let info = &buf.info;
        if plan.mask_rphf != 0 && start + 3 <= end && !is_joiner(&info[start + 2]) {
            let glyphs = [info[start].glyph, info[start + 1].glyph];
            if plan.would(gsub, &plan.rphf, &glyphs) {
                limit += 2;
                while limit < end && is_joiner(&info[limit]) {
                    limit += 1;
                }
                base = start;
                has_reph = true;
            }
        }
        let mut i = end;
        let mut seen_below = false;
        loop {
            i -= 1;
            if is_consonant(&info[i]) {
                let p = info[i].shaper_b;
                if p != pos::BELOW_C && (p != pos::POST_C || seen_below) {
                    base = i;
                    break;
                }
                if p == pos::BELOW_C {
                    seen_below = true;
                }
                base = i;
            } else if start < i && info[i].shaper_a == cat::ZWJ && info[i - 1].shaper_a == cat::H {
                break;
            }
            if i <= limit {
                break;
            }
        }
        if has_reph && base == start && limit - base <= 2 {
            has_reph = false;
        }
    }

    let info = &mut buf.info;
    for g in &mut info[start..base] {
        g.shaper_b = g.shaper_b.min(pos::PRE_C);
    }
    if base < end {
        info[base].shaper_b = pos::BASE_C;
    }
    // Final consonants (after a matra).
    for i in base + 1..end {
        if info[i].shaper_a == cat::M {
            if let Some(c) = info[i + 1..end].iter_mut().find(|g| is_consonant(g)) {
                c.shaper_b = pos::AFTER_POST;
            }
            break;
        }
    }
    if has_reph {
        info[start].shaper_b = pos::RA_TO_BECOME_REPH;
    }
    // Old spec: move the first post-base halant after the last consonant.
    if plan.is_old_spec {
        for i in base + 1..end {
            if info[i].shaper_a == cat::H {
                let mut j = end - 1;
                while j > i {
                    if is_consonant(&info[j]) {
                        break;
                    }
                    j -= 1;
                }
                if info[j].shaper_a != cat::H && j > i {
                    info[i..=j].rotate_left(1);
                }
                break;
            }
        }
    }
    // Attach misc marks to the previous character to move with it.
    {
        let mut last_pos = pos::START;
        for i in start..end {
            if cat_in(&info[i], JOINER_FLAGS | flag(cat::N) | flag(cat::RS) | flag(cat::CM) | flag(cat::H)) {
                info[i].shaper_b = last_pos;
                if info[i].shaper_a == cat::H && info[i].shaper_b == pos::PRE_M {
                    for j in (start + 1..=i).rev() {
                        if info[j - 1].shaper_b != pos::PRE_M {
                            info[i].shaper_b = info[j - 1].shaper_b;
                            break;
                        }
                    }
                }
            } else if info[i].shaper_b != pos::SMVD {
                last_pos = info[i].shaper_b;
            }
        }
    }
    // Post-base consonants own what comes before them since the last
    // consonant or matra.
    {
        let mut last = base;
        for i in base + 1..end {
            if is_consonant(&info[i]) {
                for j in last + 1..i {
                    if info[j].shaper_b < pos::SMVD {
                        info[j].shaper_b = info[i].shaper_b;
                    }
                }
                last = i;
            } else if info[i].shaper_a == cat::M {
                last = i;
            }
        }
    }

    // Sort by position (stable), tracking where each glyph came from.
    let syllable = info[start].syllable;
    let n = end - start;
    for (k, g) in info[start..end].iter_mut().enumerate() {
        g.syllable = k.min(254) as u8;
    }
    let mut sorted: Vec<GlyphInfo> = info[start..end].to_vec();
    sorted.sort_by_key(|g| g.shaper_b);
    info[start..end].copy_from_slice(&sorted);

    // Find the base again; flip a sequence of left matras.
    let mut first_left_matra = end;
    let mut last_left_matra = end;
    base = end;
    for (i, g) in info.iter().enumerate().take(end).skip(start) {
        if g.shaper_b == pos::BASE_C {
            base = i;
            break;
        } else if g.shaper_b == pos::PRE_M {
            if first_left_matra == end {
                first_left_matra = i;
            }
            last_left_matra = i;
        }
    }
    if first_left_matra < last_left_matra {
        info[first_left_matra..=last_left_matra].reverse();
        let mut i = first_left_matra;
        for j in first_left_matra..=last_left_matra {
            if info[j].shaper_a == cat::M {
                info[i..=j].reverse();
                i = j + 1;
            }
        }
    }

    // Merge the clusters of glyphs that moved across the base.
    if plan.is_old_spec || n > 127 {
        buf.merge_clusters(base, end);
    } else {
        for i in base..end {
            if buf.info[i].syllable == 255 {
                continue;
            }
            let mut min = i;
            let mut max = i;
            let mut j = start + buf.info[i].syllable as usize;
            let mut guard = 0;
            while j != i && j < end && guard <= n {
                min = min.min(j);
                max = max.max(j);
                let next = start + buf.info[j].syllable as usize;
                buf.info[j].syllable = 255;
                j = next;
                guard += 1;
            }
            buf.merge_clusters(base.max(min), max + 1);
        }
    }
    let info = &mut buf.info;
    for g in &mut info[start..end] {
        g.syllable = syllable;
    }

    // Masks.
    for g in info[start..end].iter_mut() {
        if g.shaper_b != pos::RA_TO_BECOME_REPH {
            break;
        }
        g.mask |= plan.mask_rphf;
    }
    let mut pre = plan.mask_half;
    if !plan.is_old_spec {
        pre |= plan.mask_blwf;
    }
    for g in &mut info[start..base] {
        g.mask |= pre;
    }
    let post = plan.mask_blwf | plan.mask_abvf | plan.mask_pstf;
    for g in info.get_mut(base + 1..end).unwrap_or(&mut []) {
        g.mask |= post;
    }
    // Old-spec eyelash Ra.
    if plan.is_old_spec {
        for i in start..base.saturating_sub(1) {
            if info[i].shaper_a == cat::RA && info[i + 1].shaper_a == cat::H && (i + 2 == base || info[i + 2].shaper_a != cat::ZWJ) {
                info[i].mask |= plan.mask_blwf;
                info[i + 1].mask |= plan.mask_blwf;
            }
        }
    }
    // A halant + Ra pair the `pref` lookups would substitute.
    if plan.mask_pref != 0 && base + 2 < end {
        for i in base + 1..end - 1 {
            let glyphs = [info[i].glyph, info[i + 1].glyph];
            if plan.would(gsub, &plan.pref, &glyphs) {
                info[i].mask |= plan.mask_pref;
                info[i + 1].mask |= plan.mask_pref;
                break;
            }
        }
    }
    // ZWNJ disables half forms.
    for i in start + 1..end {
        if is_joiner(&info[i]) {
            let non_joiner = info[i].shaper_a == cat::ZWNJ;
            let mut j = i;
            loop {
                j -= 1;
                if non_joiner {
                    info[j].mask &= !plan.mask_half;
                }
                if !(j > start && !is_consonant(&info[j])) {
                    break;
                }
            }
        }
    }
}

// ---- Final reordering ----

/// Final reordering pause.
pub(crate) fn final_reordering(plan: &IndicPlan, buf: &mut Buffer) {
    for (start, end) in syllables(buf) {
        if !buf.tick() {
            return;
        }
        final_reordering_syllable(plan, buf, start, end);
    }
}

fn final_reordering_syllable(plan: &IndicPlan, buf: &mut Buffer, start: usize, end: usize) {
    if end > buf.len() || start >= end {
        return;
    }
    // Recover halants that a ligature and a decomposition split back out.
    if plan.virama_glyph != 0 {
        for g in &mut buf.info[start..end] {
            if g.glyph == plan.virama_glyph && g.ligated() && g.multiplied() {
                g.shaper_a = cat::H;
                g.clear_ligated_and_multiplied();
            }
        }
    }

    let mut try_pref = plan.mask_pref != 0;
    let mut base = start;
    {
        let info = &mut buf.info;
        while base < end {
            if info[base].shaper_b >= pos::BASE_C {
                if try_pref && base + 1 < end {
                    for i in base + 1..end {
                        if info[i].mask & plan.mask_pref != 0 {
                            if !(info[i].substituted() && info[i].ligated_and_didnt_multiply()) {
                                // A pref candidate that formed nothing: the
                                // base is around here.
                                base = i;
                                while base < end && is_halant(&info[base]) {
                                    base += 1;
                                }
                                if base < end {
                                    info[base].shaper_b = pos::BASE_C;
                                }
                                try_pref = false;
                            }
                            break;
                        }
                    }
                    if base == end {
                        break;
                    }
                }
                if start < base && info[base].shaper_b > pos::BASE_C {
                    base -= 1;
                }
                break;
            }
            base += 1;
        }
        if base == end && start < base && is_one_of(&info[base - 1], flag(cat::ZWJ)) {
            base -= 1;
        }
        if base < end {
            while start < base && is_one_of(&info[base], flag(cat::N) | flag(cat::H)) {
                base -= 1;
            }
        }
    }

    // Pre-base matra: move it to just before the base, after the last
    // standalone halant.
    if start + 1 < end && start < base {
        let mut new_pos = if base == end { base.saturating_sub(2) } else { base - 1 };
        let info = &buf.info;
        loop {
            while new_pos > start && !is_one_of(&info[new_pos], flag(cat::M) | flag(cat::H)) {
                new_pos -= 1;
            }
            if is_halant(&info[new_pos]) && info[new_pos].shaper_b != pos::PRE_M {
                if new_pos + 1 < end && info[new_pos + 1].shaper_a == cat::ZWJ && new_pos > start {
                    new_pos -= 1;
                    continue;
                }
            } else {
                new_pos = start;
            }
            break;
        }
        if start < new_pos && buf.info[new_pos].shaper_b != pos::PRE_M {
            let mut i = new_pos;
            while i > start {
                if buf.info[i - 1].shaper_b == pos::PRE_M {
                    let old_pos = i - 1;
                    if old_pos < base && base <= new_pos {
                        base -= 1;
                    }
                    buf.info[old_pos..=new_pos].rotate_left(1);
                    buf.merge_clusters(new_pos, end.min(base + 1));
                    new_pos -= 1;
                }
                i -= 1;
            }
        } else {
            for i in start..base {
                if buf.info[i].shaper_b == pos::PRE_M {
                    buf.merge_clusters(i, end.min(base + 1));
                    break;
                }
            }
        }
    }

    // Reph: move it if the Ra + halant became a reph.
    let first = buf.info[start];
    if start + 1 < end && first.shaper_b == pos::RA_TO_BECOME_REPH && ((first.shaper_a == cat::REPHA) ^ first.ligated_and_didnt_multiply())
    {
        let info = &buf.info;
        // Step 2: after the first explicit halant before the base.
        let mut new_reph_pos = start + 1;
        while new_reph_pos < base && !is_halant(&info[new_reph_pos]) {
            new_reph_pos += 1;
        }
        let found = if new_reph_pos < base && is_halant(&info[new_reph_pos]) {
            if new_reph_pos + 1 < base && is_joiner(&info[new_reph_pos + 1]) {
                new_reph_pos += 1;
            }
            true
        } else {
            false
        };
        if !found {
            // Step 6 (Devanagari puts reph before post-base forms; steps 3
            // to 5 find nothing new): the end, before syllable modifiers.
            new_reph_pos = end - 1;
            while new_reph_pos > start && info[new_reph_pos].shaper_b == pos::SMVD {
                new_reph_pos -= 1;
            }
            if is_halant(&info[new_reph_pos]) {
                // The bound moves as the position does.
                let mut i = base + 1;
                while i < new_reph_pos {
                    if info[i].shaper_a == cat::M {
                        new_reph_pos -= 1;
                    }
                    i += 1;
                }
            }
        }
        buf.merge_clusters(start, new_reph_pos + 1);
        buf.info[start..=new_reph_pos].rotate_left(1);
        if start < base && base <= new_reph_pos {
            base -= 1;
        }
    }

    // Pre-base reordering Ra.
    if try_pref && base + 1 < end {
        for i in base + 1..end {
            if buf.info[i].mask & plan.mask_pref != 0 {
                if buf.info[i].ligated_and_didnt_multiply() {
                    let mut new_pos = base;
                    while new_pos > start && !is_one_of(&buf.info[new_pos - 1], flag(cat::M) | flag(cat::H)) {
                        new_pos -= 1;
                    }
                    if new_pos > start && is_halant(&buf.info[new_pos - 1]) && new_pos < end && is_joiner(&buf.info[new_pos]) {
                        new_pos += 1;
                    }
                    let old_pos = i;
                    buf.merge_clusters(new_pos, old_pos + 1);
                    buf.info[new_pos..=old_pos].rotate_right(1);
                }
                break;
            }
        }
    }

    // `init` on a word-initial pre-base matra.
    if buf.info[start].shaper_b == pos::PRE_M {
        let word_start = start == 0
            || !matches!(
                buf.info[start - 1].gc,
                Gc::Format
                    | Gc::Unassigned
                    | Gc::PrivateUse
                    | Gc::Surrogate
                    | Gc::LowercaseLetter
                    | Gc::ModifierLetter
                    | Gc::OtherLetter
                    | Gc::TitlecaseLetter
                    | Gc::UppercaseLetter
                    | Gc::SpacingMark
                    | Gc::EnclosingMark
                    | Gc::NonSpacingMark
            );
        if word_start {
            buf.info[start].mask |= plan.mask_init;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::buffer::Dir;
    use super::*;

    fn kinds(text: &str) -> Vec<(u8, u8)> {
        let info: Vec<GlyphInfo> = text
            .chars()
            .map(|ch| GlyphInfo {
                cp: ch as u32,
                ..GlyphInfo::default()
            })
            .collect();
        let mut buf = Buffer::new(info, Dir::Ltr);
        setup_masks(&mut buf);
        find_syllables(&mut buf);
        buf.info.iter().map(|g| (g.syllable >> 4, g.syllable & 0x0F)).collect()
    }

    #[test]
    fn syllable_scanner() {
        // क्षत्रिय: क्ष, त्रि, य.
        let k = kinds("क्षत्रिय");
        assert_eq!(k.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1, 1, 1, 2, 2, 2, 2, 3]);
        assert!(k.iter().all(|x| x.1 == syl::CONSONANT));
        // A vowel syllable with a bindu, then a consonant syllable.
        let k = kinds("अंक");
        assert_eq!(k, vec![(1, syl::VOWEL), (1, syl::VOWEL), (2, syl::CONSONANT)]);
        // A lone matra is a broken cluster; a space is "other".
        let k = kinds("ि क");
        assert_eq!(k, vec![(1, syl::BROKEN), (2, syl::NON_INDIC), (3, syl::CONSONANT)]);
        // Reph + consonant + halant + ZWNJ ends a syllable.
        let k = kinds("र्क्\u{200c}ष");
        assert_eq!(k.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1, 1, 1, 1, 1, 2]);
        // Eyelash Ra: Ra halant ZWJ ya.
        let k = kinds("र्\u{200d}य");
        assert_eq!(k.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1, 1, 1, 1]);
        // The dotted circle stands alone with its marks.
        assert_eq!(kinds("\u{25cc}ि"), vec![(1, syl::STANDALONE), (1, syl::STANDALONE)]);
        assert!(kinds("").is_empty());
        // A long run that keeps a pattern alive without completing it: the
        // consonant takes one joiner and each other joiner is "other".
        let text = format!("क{}", "\u{200d}".repeat(3000));
        let k = kinds(&text);
        assert_eq!(k.len(), 3001);
        assert_eq!(&k[..2], &[(1, syl::CONSONANT), (1, syl::CONSONANT)]);
        assert!(k[2..].iter().all(|x| x.1 == syl::NON_INDIC));
        assert!(SYLLABLE_NEXT.len() < 1024);
    }

    #[test]
    fn vowel_constraints() {
        let info: Vec<GlyphInfo> = "अा"
            .chars()
            .map(|ch| GlyphInfo {
                cp: ch as u32,
                ..GlyphInfo::default()
            })
            .collect();
        let mut buf = Buffer::new(info, Dir::Ltr);
        preprocess_vowel_constraints(&mut buf);
        assert_eq!(buf.info.iter().map(|g| g.cp).collect::<Vec<_>>(), vec![0x0905, 0x25CC, 0x093E]);
    }
}
