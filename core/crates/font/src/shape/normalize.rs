//! Normalization before glyph mapping: decompose characters the font lacks
//! (or, for Indic, every character), put mark runs in canonical order, and
//! recompose where the font has the composed character.

use super::buffer::{uprops, Buffer, GlyphInfo};
use super::set_unicode_props;
use super::unicode::{compose, decompose, general_category, Gc};

/// Longest mark run that is reordered (longer runs are left alone).
const MAX_COMBINING_MARKS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Keep characters the font has; recompose marks onto bases.
    ComposedDiacritics,
    /// Decompose everything that decomposes, then recompose (Indic).
    ComposedDiacriticsNoShortCircuit,
}

/// Engine-specific parts of normalization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flavor {
    Default,
    Arabic,
    Indic,
}

fn decompose_with(flavor: Flavor, ab: u32) -> Option<(u32, Option<u32>)> {
    if flavor == Flavor::Indic && matches!(ab, 0x0931 | 0x09DC | 0x09DD | 0x0B94) {
        return None;
    }
    decompose(ab)
}

fn compose_with(flavor: Flavor, a: u32, b: u32) -> Option<u32> {
    if flavor == Flavor::Indic {
        // Avoid recomposing split matras.
        if general_category(a).is_mark() {
            return None;
        }
        if a == 0x09AF && b == 0x09BC {
            return Some(0x09DF);
        }
    }
    compose(a, b)
}

fn is_variation_selector(cp: u32) -> bool {
    matches!(cp, 0x180B..=0x180D | 0x180F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// Modified combining class (0 for non-marks).
fn cc(g: &GlyphInfo) -> u8 {
    if g.is_unicode_mark() {
        g.ccc
    } else {
        0
    }
}

struct Norm<'f> {
    flavor: Flavor,
    glyph: &'f dyn Fn(u32) -> Option<u16>,
}

impl Norm<'_> {
    fn output_char(&self, buf: &mut Buffer, cp: u32, glyph: u16) {
        let mut g = buf.cur();
        g.cp = cp;
        g.glyph = glyph;
        set_unicode_props(&mut g);
        buf.output_info(g);
    }

    fn next_char(&self, buf: &mut Buffer, glyph: u16) {
        if let Some(c) = buf.cur_mut() {
            c.glyph = glyph;
        }
        buf.next_glyph();
    }

    /// Writes the decomposition of `ab`; the number of characters written.
    fn decompose(&self, buf: &mut Buffer, shortest: bool, ab: u32, depth: u32) -> usize {
        if depth > 8 {
            return 0;
        }
        let Some((a, b)) = decompose_with(self.flavor, ab) else { return 0 };
        let b_glyph = match b {
            Some(b) => match (self.glyph)(b) {
                Some(g) => Some((b, g)),
                None => return 0,
            },
            None => None,
        };
        let a_glyph = (self.glyph)(a);
        if shortest {
            if let Some(ag) = a_glyph {
                self.output_char(buf, a, ag);
                if let Some((b, bg)) = b_glyph {
                    self.output_char(buf, b, bg);
                    return 2;
                }
                return 1;
            }
        }
        let ret = self.decompose(buf, shortest, a, depth + 1);
        if ret > 0 {
            if let Some((b, bg)) = b_glyph {
                self.output_char(buf, b, bg);
                return ret + 1;
            }
            return ret;
        }
        if let Some(ag) = a_glyph {
            self.output_char(buf, a, ag);
            if let Some((b, bg)) = b_glyph {
                self.output_char(buf, b, bg);
                return 2;
            }
            return 1;
        }
        0
    }

    fn decompose_current(&self, buf: &mut Buffer, shortest: bool) {
        let cur = buf.cur();
        let u = cur.cp;
        if shortest {
            if let Some(g) = (self.glyph)(u) {
                self.next_char(buf, g);
                return;
            }
        }
        if self.decompose(buf, shortest, u, 0) > 0 {
            buf.skip_glyph();
            return;
        }
        if !shortest {
            if let Some(g) = (self.glyph)(u) {
                self.next_char(buf, g);
                return;
            }
        }
        if cur.gc == Gc::SpaceSeparator {
            let kind = space_kind(u);
            if kind != 0 {
                if let Some(g) = (self.glyph)(0x20) {
                    // Drawn with the space glyph; its width is set when positioning.
                    if let Some(c) = buf.cur_mut() {
                        c.ccc = kind;
                    }
                    self.next_char(buf, g);
                    return;
                }
            }
        }
        if u == 0x2011 {
            if let Some(g) = (self.glyph)(0x2010) {
                self.next_char(buf, g);
                return;
            }
        }
        self.next_char(buf, 0);
    }

    fn decompose_cluster(&self, buf: &mut Buffer, end: usize) {
        let has_vs = buf
            .info
            .get(buf.idx..end)
            .unwrap_or(&[])
            .iter()
            .any(|g| is_variation_selector(g.cp));
        if has_vs {
            // Variation sequences are passed on as they are; the font's
            // own lookups may handle them.
            while buf.idx < end && buf.successful {
                let g = (self.glyph)(buf.cur().cp).unwrap_or(0);
                self.next_char(buf, g);
            }
            return;
        }
        // Characters in a cluster with marks are always decomposed, so the
        // marks can be reordered and recomposed with their base.
        while buf.idx < end && buf.successful {
            self.decompose_current(buf, false);
        }
    }
}

/// Space kinds: a fraction of the em (1 to 16 means 1/n em).
pub(crate) mod space {
    /// Four eighteenths of an em.
    pub const EM_4_18: u8 = 17;
    /// The width of the space glyph.
    pub const SPACE: u8 = 18;
    /// The width of a digit.
    pub const FIGURE: u8 = 19;
    /// The width of a period or comma.
    pub const PUNCTUATION: u8 = 20;
    /// Half the width of the space glyph.
    pub const NARROW: u8 = 21;
}

/// How a space character without a glyph of its own is drawn, or 0 for
/// spaces that are left as they are.
fn space_kind(u: u32) -> u8 {
    match u {
        0x0020 | 0x00A0 => space::SPACE,
        0x2001 | 0x2003 | 0x3000 => 1,
        0x2000 | 0x2002 => 2,
        0x2004 => 3,
        0x2005 => 4,
        0x2009 => 5,
        0x2006 => 6,
        0x200A => 16,
        0x2007 => space::FIGURE,
        0x2008 => space::PUNCTUATION,
        0x202F => space::NARROW,
        0x205F => space::EM_4_18,
        _ => 0,
    }
}

/// Normalizes the buffer and sets each character's nominal glyph.
pub(crate) fn normalize(buf: &mut Buffer, mode: Mode, flavor: Flavor, glyph: &dyn Fn(u32) -> Option<u16>) {
    if buf.len() == 0 {
        return;
    }
    let n = Norm { flavor, glyph };
    let shortest = mode == Mode::ComposedDiacritics;

    // First round: decompose.
    let mut all_simple = true;
    buf.clear_output();
    let count = buf.len();
    while buf.idx < count && buf.successful {
        let mut end = buf.idx + 1;
        while end < count && !buf.info[end].is_unicode_mark() {
            end += 1;
        }
        if end < count {
            // Leave one base for the marks to cluster with.
            end -= 1;
        }
        while buf.idx < end && buf.successful {
            n.decompose_current(buf, shortest);
        }
        if buf.idx >= count || !buf.successful {
            break;
        }
        all_simple = false;
        let mut end = buf.idx + 1;
        while end < count && buf.info[end].is_unicode_mark() {
            end += 1;
        }
        if buf.idx + 1 == end {
            n.decompose_current(buf, shortest);
        } else {
            n.decompose_cluster(buf, end);
        }
    }
    buf.sync();

    // Second round: reorder marks by combining class.
    if !all_simple {
        let count = buf.len();
        let mut i = 0;
        while i < count {
            if cc(&buf.info[i]) == 0 {
                i += 1;
                continue;
            }
            let mut end = i + 1;
            while end < count && cc(&buf.info[end]) != 0 {
                end += 1;
            }
            if end - i <= MAX_COMBINING_MARKS {
                buf.sort(i, end, |a, b| cc(a).cmp(&cc(b)));
                if flavor == Flavor::Arabic {
                    reorder_marks_arabic(buf, i, end);
                }
            }
            i = end;
        }
    }
    // A CGJ that blocked no reordering is skippable after all.
    let len = buf.len();
    for i in 1..len.saturating_sub(1) {
        if buf.info[i].cp == 0x034F && (cc(&buf.info[i + 1]) == 0 || cc(&buf.info[i - 1]) <= cc(&buf.info[i + 1])) {
            buf.info[i].uprops &= !uprops::HIDDEN;
        }
    }

    // Third round: recompose.
    if !all_simple {
        buf.clear_output();
        let count = buf.len();
        let mut starter = 0;
        buf.next_glyph();
        while buf.idx < count && buf.successful {
            let cur = buf.cur();
            if cur.is_unicode_mark() {
                let out_len = buf.out.len();
                let prev_cc = buf.out.last().map_or(0, cc);
                if starter + 1 == out_len || prev_cc < cc(&cur) {
                    if let Some(st) = buf.out.get(starter).copied() {
                        if let Some(composed) = compose_with(flavor, st.cp, cur.cp) {
                            if let Some(g) = glyph(composed) {
                                buf.next_glyph();
                                let len = buf.out.len();
                                buf.merge_out_clusters(starter, len);
                                buf.out.pop();
                                if let Some(s) = buf.out.get_mut(starter) {
                                    s.cp = composed;
                                    s.glyph = g;
                                    set_unicode_props(s);
                                }
                                continue;
                            }
                        }
                    }
                }
            }
            buf.next_glyph();
            if buf.out.last().is_some_and(|g| cc(g) == 0) {
                starter = buf.out.len() - 1;
            }
        }
        buf.sync();
    }
}

/// Arabic modifier combining marks, which fonts expect before the other
/// marks of their class.
const MODIFIER_COMBINING_MARKS: [u32; 14] = [
    0x0654, 0x0655, 0x0658, 0x06DC, 0x06E3, 0x06E7, 0x06E8, 0x08CA, 0x08CB, 0x08CD, 0x08CE, 0x08CF, 0x08D3, 0x08F3,
];

fn reorder_marks_arabic(buf: &mut Buffer, start: usize, end: usize) {
    let mut start = start;
    let mut i = start;
    for class in [220u8, 230] {
        while i < end && cc(&buf.info[i]) < class {
            i += 1;
        }
        if i == end {
            break;
        }
        if cc(&buf.info[i]) > class {
            continue;
        }
        let mut j = i;
        while j < end && cc(&buf.info[j]) == class && MODIFIER_COMBINING_MARKS.contains(&buf.info[j].cp) {
            j += 1;
        }
        if i == j {
            continue;
        }
        // Move info[i..j] to the front of the run.
        buf.merge_clusters(start, j);
        buf.info[start..j].rotate_right(j - i);
        let new_start = start + j - i;
        let new_cc = if class == 220 { 22 } else { 26 };
        while start < new_start {
            buf.info[start].ccc = new_cc;
            start += 1;
        }
        i = j;
    }
}
