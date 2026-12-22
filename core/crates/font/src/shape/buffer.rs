//! The glyph buffer: per-glyph information, positions, and the input/output
//! arrays that substitution writes through.

use super::unicode::Gc;

/// Glyph property bits (the low byte matches the lookup flag bits they are
/// tested against).
pub(crate) mod props {
    pub const BASE_GLYPH: u16 = 0x02;
    pub const LIGATURE: u16 = 0x04;
    pub const MARK: u16 = 0x08;
    pub const SUBSTITUTED: u16 = 0x10;
    pub const LIGATED: u16 = 0x20;
    pub const MULTIPLIED: u16 = 0x40;
    pub const PRESERVE: u16 = SUBSTITUTED | LIGATED | MULTIPLIED;
}

/// Unicode property bits.
pub(crate) mod uprops {
    pub const IGNORABLE: u8 = 0x01;
    pub const HIDDEN: u8 = 0x02;
    pub const ZWNJ: u8 = 0x04;
    pub const ZWJ: u8 = 0x08;
    pub const CONTINUATION: u8 = 0x10;
}

/// Everything the shaper knows about one glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GlyphInfo {
    /// Glyph id (0 before mapping).
    pub glyph: u16,
    /// The character this glyph came from (the first one for a ligature).
    pub cp: u32,
    /// Byte offset of the cluster in the input text.
    pub cluster: u32,
    /// Feature mask bits.
    pub mask: u32,
    /// `props::*` bits, mark attachment class in the high byte.
    pub glyph_props: u16,
    /// Ligature id (bits 5 to 7), is-ligature-base (bit 4), component.
    pub lig_props: u8,
    /// Syllable serial (high nibble) and type (low nibble).
    pub syllable: u8,
    /// General category.
    pub gc: Gc,
    /// Combining class (rearranged).
    pub ccc: u8,
    /// `uprops::*` bits.
    pub uprops: u8,
    /// Engine data: Arabic action or Indic category.
    pub shaper_a: u8,
    /// Engine data: Indic position.
    pub shaper_b: u8,
}

impl Default for GlyphInfo {
    fn default() -> Self {
        GlyphInfo {
            glyph: 0,
            cp: 0,
            cluster: 0,
            mask: 0,
            glyph_props: 0,
            lig_props: 0,
            syllable: 0,
            gc: Gc::Unassigned,
            ccc: 0,
            uprops: 0,
            shaper_a: 0,
            shaper_b: 0,
        }
    }
}

const IS_LIG_BASE: u8 = 0x10;

impl GlyphInfo {
    pub fn is_mark(&self) -> bool {
        self.glyph_props & props::MARK != 0
    }
    pub fn is_base_glyph(&self) -> bool {
        self.glyph_props & props::BASE_GLYPH != 0
    }
    pub fn is_ligature(&self) -> bool {
        self.glyph_props & props::LIGATURE != 0
    }
    pub fn substituted(&self) -> bool {
        self.glyph_props & props::SUBSTITUTED != 0
    }
    pub fn ligated(&self) -> bool {
        self.glyph_props & props::LIGATED != 0
    }
    pub fn multiplied(&self) -> bool {
        self.glyph_props & props::MULTIPLIED != 0
    }
    pub fn ligated_and_didnt_multiply(&self) -> bool {
        self.ligated() && !self.multiplied()
    }
    pub fn clear_ligated_and_multiplied(&mut self) {
        self.glyph_props &= !(props::LIGATED | props::MULTIPLIED);
    }
    pub fn lig_id(&self) -> u8 {
        self.lig_props >> 5
    }
    fn ligated_internal(&self) -> bool {
        self.lig_props & IS_LIG_BASE != 0
    }
    pub fn lig_comp(&self) -> u8 {
        if self.ligated_internal() {
            0
        } else {
            self.lig_props & 0x0F
        }
    }
    pub fn lig_num_comps(&self) -> u8 {
        if self.is_ligature() && self.ligated_internal() {
            self.lig_props & 0x0F
        } else {
            1
        }
    }
    pub fn set_lig_props_for_ligature(&mut self, lig_id: u8, num_comps: u8) {
        self.lig_props = (lig_id << 5) | IS_LIG_BASE | (num_comps & 0x0F);
    }
    pub fn set_lig_props_for_mark(&mut self, lig_id: u8, comp: u8) {
        self.lig_props = (lig_id << 5) | (comp & 0x0F);
    }
    pub fn set_lig_props_for_component(&mut self, comp: u8) {
        self.set_lig_props_for_mark(0, comp);
    }
    /// Default-ignorable and not yet replaced by a substitution.
    pub fn is_default_ignorable(&self) -> bool {
        self.uprops & uprops::IGNORABLE != 0 && !self.substituted()
    }
    pub fn is_hidden(&self) -> bool {
        self.uprops & uprops::HIDDEN != 0
    }
    pub fn is_zwnj(&self) -> bool {
        self.gc == Gc::Format && self.uprops & uprops::ZWNJ != 0
    }
    pub fn is_zwj(&self) -> bool {
        self.gc == Gc::Format && self.uprops & uprops::ZWJ != 0
    }
    pub fn is_continuation(&self) -> bool {
        self.uprops & uprops::CONTINUATION != 0
    }
    /// A mark by Unicode (used before glyph classes exist).
    pub fn is_unicode_mark(&self) -> bool {
        self.gc.is_mark()
    }
}

/// Attachment kinds recorded by `GPOS`.
pub(crate) const ATTACH_MARK: u8 = 1;
pub(crate) const ATTACH_CURSIVE: u8 = 2;

/// Position of one glyph in font units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GlyphPos {
    pub x_advance: i32,
    pub y_advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    /// Relative index of the glyph this one is attached to (0: none).
    pub attach_chain: i32,
    /// `ATTACH_MARK` or `ATTACH_CURSIVE`.
    pub attach_type: u8,
}

/// The direction glyphs are laid out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    Ltr,
    Rtl,
}

/// The buffer. During a substitution lookup `info[idx..]` is unread input
/// and `out` is what has been written; positioning works in place on
/// `info` and `pos`.
#[derive(Clone, Debug)]
pub(crate) struct Buffer {
    pub info: Vec<GlyphInfo>,
    pub pos: Vec<GlyphPos>,
    pub out: Vec<GlyphInfo>,
    pub idx: usize,
    pub have_output: bool,
    /// False once a limit was hit; lookups stop applying.
    pub successful: bool,
    /// Glyph count limit.
    pub max_len: usize,
    /// Remaining operations.
    pub ops: i64,
    serial: u8,
    pub dir: Dir,
}

/// The buffer may grow to this many glyphs per input character...
const MAX_LEN_FACTOR: usize = 64;
/// ...but past this many glyphs only to four times the input...
const MAX_LEN_CEILING: usize = 1 << 22;
/// ...and always to at least this many.
const MAX_LEN_MIN: usize = 16384;
/// Operations (subtables tried, glyphs stepped over, nested calls) allowed
/// per input character; fonts with many lookups use a few dozen.
const MAX_OPS_FACTOR: i64 = 1024;
/// Operations allowed for any input.
const MAX_OPS_MIN: i64 = 16384;

impl Buffer {
    pub fn new(info: Vec<GlyphInfo>, dir: Dir) -> Buffer {
        let n = info.len();
        Buffer {
            info,
            pos: Vec::new(),
            out: Vec::new(),
            idx: 0,
            have_output: false,
            successful: true,
            max_len: n
                .saturating_mul(MAX_LEN_FACTOR)
                .min(n.saturating_mul(4).max(MAX_LEN_CEILING))
                .max(MAX_LEN_MIN),
            ops: (n as i64).saturating_mul(MAX_OPS_FACTOR).max(MAX_OPS_MIN),
            serial: 0,
            dir,
        }
    }

    pub fn len(&self) -> usize {
        self.info.len()
    }

    /// Uses up one operation; false (and the buffer stops) when none are left.
    pub fn tick(&mut self) -> bool {
        self.ops -= 1;
        if self.ops < 0 {
            self.successful = false;
        }
        self.successful
    }

    /// A fresh ligature id (1 to 7, cycling).
    pub fn next_lig_id(&mut self) -> u8 {
        self.serial = self.serial.wrapping_add(1);
        let mut id = self.serial & 7;
        if id == 0 {
            self.serial = self.serial.wrapping_add(1);
            id = self.serial & 7;
        }
        id
    }

    /// The current input glyph. Callers check `idx < len()` first.
    pub fn cur(&self) -> GlyphInfo {
        self.info.get(self.idx).copied().unwrap_or_default()
    }

    pub fn cur_mut(&mut self) -> Option<&mut GlyphInfo> {
        self.info.get_mut(self.idx)
    }

    /// Glyphs before the current one: the output during substitution, the
    /// input otherwise.
    pub fn backtrack_len(&self) -> usize {
        if self.have_output {
            self.out.len()
        } else {
            self.idx
        }
    }

    pub fn lookahead_len(&self) -> usize {
        self.len().saturating_sub(self.idx)
    }

    /// A glyph before the current one (see `backtrack_len`).
    pub fn prev_info(&self, i: usize) -> Option<&GlyphInfo> {
        if self.have_output {
            self.out.get(i)
        } else {
            self.info.get(i)
        }
    }

    pub fn clear_output(&mut self) {
        self.have_output = true;
        self.out.clear();
        self.idx = 0;
    }

    fn room(&mut self, extra: usize) -> bool {
        if self.out.len() + self.lookahead_len() + extra > self.max_len {
            self.successful = false;
        }
        self.successful
    }

    /// Copies the current glyph to the output and moves on.
    pub fn next_glyph(&mut self) {
        if self.have_output {
            if let Some(&g) = self.info.get(self.idx) {
                self.out.push(g);
            }
        }
        self.idx += 1;
    }

    /// Moves on without output.
    pub fn skip_glyph(&mut self) {
        self.idx += 1;
    }

    /// Writes the current glyph with a new id and moves on.
    pub fn replace_glyph(&mut self, glyph: u16) {
        let mut g = self.cur();
        g.glyph = glyph;
        if self.have_output {
            self.out.push(g);
        } else if let Some(c) = self.info.get_mut(self.idx) {
            *c = g;
        }
        self.idx += 1;
    }

    /// Writes a copy of the current glyph with a new id, without moving on.
    pub fn output_glyph(&mut self, glyph: u16) -> bool {
        if !self.room(1) {
            return false;
        }
        let mut g = if self.idx < self.len() {
            self.cur()
        } else {
            self.out.last().copied().unwrap_or_default()
        };
        g.glyph = glyph;
        self.out.push(g);
        true
    }

    /// Writes a glyph to the output.
    pub fn output_info(&mut self, g: GlyphInfo) -> bool {
        if !self.room(1) {
            return false;
        }
        self.out.push(g);
        true
    }

    /// Deletes the current glyph, merging its cluster into a neighbour if
    /// it would otherwise disappear.
    pub fn delete_glyph(&mut self) {
        let cluster = self.cur().cluster;
        let next_same = self.info.get(self.idx + 1).is_some_and(|g| g.cluster == cluster);
        let prev_same = self.out.last().is_some_and(|g| g.cluster == cluster);
        if !(next_same || prev_same) {
            if let Some(last) = self.out.last().copied() {
                if cluster < last.cluster {
                    let old = last.cluster;
                    for g in self.out.iter_mut().rev() {
                        if g.cluster != old {
                            break;
                        }
                        g.cluster = cluster;
                    }
                }
            } else if self.idx + 1 < self.len() {
                self.merge_clusters(self.idx, self.idx + 2);
            }
        }
        self.skip_glyph();
    }

    /// Copies the rest of the input to the output and makes the output the
    /// new input.
    pub fn sync(&mut self) {
        if self.have_output {
            if self.idx < self.info.len() {
                let rest = self.info.get(self.idx..).unwrap_or(&[]).to_vec();
                self.out.extend_from_slice(&rest);
            }
            std::mem::swap(&mut self.info, &mut self.out);
            self.out.clear();
        }
        self.have_output = false;
        self.idx = 0;
    }

    /// Moves the boundary between output and input so that `i` glyphs are
    /// before it (counted in the combined sequence output + input).
    pub fn move_to(&mut self, i: usize) -> bool {
        if !self.have_output {
            self.idx = i.min(self.len());
            return true;
        }
        let out_len = self.out.len();
        if out_len < i {
            let count = (i - out_len).min(self.lookahead_len());
            let end = self.idx + count;
            if let Some(s) = self.info.get(self.idx..end) {
                self.out.extend_from_slice(s);
            }
            self.idx = end;
        } else if out_len > i {
            let count = out_len - i;
            if self.idx < count {
                let need = count - self.idx;
                self.info.splice(0..0, std::iter::repeat_n(GlyphInfo::default(), need));
                self.idx += need;
            }
            self.idx -= count;
            for (k, g) in self.out.drain(i..).enumerate() {
                if let Some(slot) = self.info.get_mut(self.idx + k) {
                    *slot = g;
                }
            }
        }
        true
    }

    /// Gives `info[start..end]` the smallest cluster among them, extending
    /// the range over neighbours that share a boundary cluster.
    pub fn merge_clusters(&mut self, mut start: usize, mut end: usize) {
        let len = self.len();
        end = end.min(len);
        if end <= start || end - start < 2 {
            return;
        }
        let Some(mut cluster) = self.info.get(start).map(|g| g.cluster) else {
            return;
        };
        for g in self.info.get(start + 1..end).unwrap_or(&[]) {
            cluster = cluster.min(g.cluster);
        }
        if cluster != self.info[end - 1].cluster {
            while end < len && self.info[end - 1].cluster == self.info[end].cluster {
                end += 1;
            }
        }
        if cluster != self.info[start].cluster {
            while self.idx < start && self.info[start - 1].cluster == self.info[start].cluster {
                start -= 1;
            }
        }
        if self.idx == start && self.info[start].cluster != cluster && self.have_output {
            let edge = self.info[start].cluster;
            for g in self.out.iter_mut().rev() {
                if g.cluster != edge {
                    break;
                }
                g.cluster = cluster;
            }
        }
        for g in self.info.get_mut(start..end).unwrap_or(&mut []) {
            g.cluster = cluster;
        }
    }

    /// `merge_clusters` for the output array.
    pub fn merge_out_clusters(&mut self, mut start: usize, mut end: usize) {
        let out_len = self.out.len();
        end = end.min(out_len);
        if end <= start || end - start < 2 {
            return;
        }
        let mut cluster = self.out[start].cluster;
        for g in &self.out[start + 1..end] {
            cluster = cluster.min(g.cluster);
        }
        while start > 0 && self.out[start - 1].cluster == self.out[start].cluster {
            start -= 1;
        }
        while end < out_len && self.out[end - 1].cluster == self.out[end].cluster {
            end += 1;
        }
        if end == out_len {
            let edge = self.out[end - 1].cluster;
            for g in self.info.iter_mut().skip(self.idx) {
                if g.cluster != edge {
                    break;
                }
                g.cluster = cluster;
            }
        }
        for g in &mut self.out[start..end] {
            g.cluster = cluster;
        }
    }

    /// Stable insertion sort of `info[start..end]`, merging the clusters of
    /// glyphs that move.
    pub fn sort(&mut self, start: usize, end: usize, cmp: impl Fn(&GlyphInfo, &GlyphInfo) -> std::cmp::Ordering) {
        let end = end.min(self.len());
        for i in start + 1..end {
            let mut j = i;
            while j > start && cmp(&self.info[j - 1], &self.info[i]) == std::cmp::Ordering::Greater {
                j -= 1;
            }
            if i == j {
                continue;
            }
            self.merge_clusters(j, i + 1);
            let t = self.info[i];
            self.info.copy_within(j..i, j + 1);
            self.info[j] = t;
        }
    }

    pub fn reverse_range(&mut self, start: usize, end: usize) {
        let end = end.min(self.len());
        if start < end {
            self.info[start..end].reverse();
            if self.pos.len() >= end {
                self.pos[start..end].reverse();
            }
        }
    }

    /// Reverses each grapheme's glyph order back after the whole buffer was
    /// reversed, so graphemes keep their logical inner order.
    pub fn reverse_graphemes(&mut self) {
        let len = self.len();
        let mut start = 0;
        for i in 1..=len {
            if i == len || !self.info[i].is_continuation() {
                self.reverse_range(start, i);
                start = i;
            }
        }
        self.reverse_range(0, len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(clusters: &[u32]) -> Buffer {
        let info = clusters
            .iter()
            .enumerate()
            .map(|(i, &c)| GlyphInfo {
                glyph: i as u16,
                cluster: c,
                ..Default::default()
            })
            .collect();
        Buffer::new(info, Dir::Ltr)
    }

    #[test]
    fn output_and_move() {
        let mut b = buf(&[0, 1, 2, 3, 4]);
        b.clear_output();
        b.next_glyph();
        b.replace_glyph(9);
        assert!(b.output_glyph(7));
        b.skip_glyph();
        assert_eq!(b.out.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![0, 9, 7]);
        assert!(b.move_to(1));
        assert_eq!(b.out.len(), 1);
        assert_eq!(b.info[b.idx].glyph, 9);
        assert!(b.move_to(4));
        assert_eq!(b.out.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![0, 9, 7, 3]);
        b.sync();
        assert_eq!(b.info.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![0, 9, 7, 3, 4]);
        // Rewinding past the start of the input makes room.
        let mut b = buf(&[0, 1]);
        b.clear_output();
        assert!(b.output_glyph(5));
        assert!(b.output_glyph(6));
        assert!(b.output_glyph(7));
        assert!(b.move_to(0));
        assert_eq!(b.out.len(), 0);
        b.sync();
        assert_eq!(b.info.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![5, 6, 7, 0, 1]);
    }

    #[test]
    fn clusters() {
        let mut b = buf(&[0, 1, 2, 2, 5]);
        b.merge_clusters(1, 3);
        assert_eq!(b.info.iter().map(|g| g.cluster).collect::<Vec<_>>(), vec![0, 1, 1, 1, 5]);
        let mut b = buf(&[0, 3, 1, 2]);
        b.sort(0, 4, |a, b| a.cluster.cmp(&b.cluster));
        // Moving a glyph back merges the clusters it passes, which changes later keys too.
        assert_eq!(b.info.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![0, 2, 1, 3]);
        assert_eq!(b.info.iter().map(|g| g.cluster).collect::<Vec<_>>(), vec![0, 1, 1, 2]);
        let mut b = buf(&[0, 1, 2]);
        b.clear_output();
        b.next_glyph();
        b.delete_glyph();
        b.next_glyph();
        b.sync();
        assert_eq!(
            b.info.iter().map(|g| (g.glyph, g.cluster)).collect::<Vec<_>>(),
            vec![(0, 0), (2, 2)]
        );
        let mut b = buf(&[0, 1]);
        b.clear_output();
        b.delete_glyph();
        b.next_glyph();
        b.sync();
        assert_eq!(b.info[0].cluster, 0);
    }

    #[test]
    fn limits() {
        let mut b = buf(&[0]);
        b.max_len = 3;
        b.clear_output();
        assert!(b.output_glyph(1));
        assert!(b.output_glyph(1));
        assert!(!b.output_glyph(1));
        assert!(!b.successful);
        let mut b = buf(&[0]);
        b.ops = 1;
        assert!(b.tick());
        assert!(!b.tick());
        assert_eq!(b.next_lig_id(), 1);
        for _ in 0..20 {
            assert_ne!(b.next_lig_id(), 0);
        }
    }
}
