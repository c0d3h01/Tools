//! Applying lookups: the glyph-skipping iterator, input/backtrack/lookahead
//! matching, nested lookups for context rules, and the driver that runs one
//! lookup over the buffer.

use super::buffer::{props, Buffer, GlyphInfo};
use super::ot::{class_of, coverage, flag, offset16, u16_or0, Gdef, LookupData, LookupList};
use super::{gpos, gsub};

/// Longest input sequence a context rule may match.
pub(crate) const MAX_CONTEXT_LENGTH: usize = 64;
/// Deepest nesting of lookups called from context rules.
pub(crate) const MAX_NESTING: u32 = 64;

/// A sequence a rule matches glyphs against.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Seq<'a> {
    /// Glyph ids, big-endian u16s.
    Glyphs(&'a [u8]),
    /// Class values (big-endian u16s) in a ClassDef.
    Classes(&'a [u8], &'a [u8]),
    /// 16-bit offsets to Coverage tables: (base the offsets are relative
    /// to, byte position of the offset array in the base).
    Coverages(&'a [u8], usize),
}

impl Seq<'_> {
    pub fn matches(&self, k: usize, glyph: u16) -> bool {
        match *self {
            Seq::Glyphs(a) => crate::reader::u16_at(a, k * 2).is_ok_and(|g| g == glyph),
            Seq::Classes(cd, a) => crate::reader::u16_at(a, k * 2).is_ok_and(|c| c == class_of(cd, glyph)),
            Seq::Coverages(base, pos) => offset16(base, pos + k * 2).is_some_and(|c| coverage(c, glyph).is_some()),
        }
    }
}

/// State shared by every lookup applied in one table pass.
pub(crate) struct Ctx<'a, 'b> {
    pub lookups: &'b LookupList<'a>,
    pub gdef: &'b Gdef<'a>,
    pub gpos: bool,
    pub buf: &'b mut Buffer,
    pub lookup_mask: u32,
    pub lookup_props: u32,
    pub auto_zwj: bool,
    pub auto_zwnj: bool,
    pub per_syllable: bool,
    pub nesting_left: u32,
    /// Mark-to-base search cache: last base found and where the search
    /// stopped.
    pub last_base: Option<usize>,
    pub last_base_until: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Skip {
    Yes,
    Maybe,
    No,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MatchResult {
    Match,
    NotMatch,
    Skip,
}

impl<'a, 'b> Ctx<'a, 'b> {
    pub fn new(lookups: &'b LookupList<'a>, gdef: &'b Gdef<'a>, gpos: bool, buf: &'b mut Buffer) -> Self {
        Ctx {
            lookups,
            gdef,
            gpos,
            buf,
            lookup_mask: 1,
            lookup_props: 0,
            auto_zwj: true,
            auto_zwnj: true,
            per_syllable: false,
            nesting_left: MAX_NESTING,
            last_base: None,
            last_base_until: 0,
        }
    }

    /// Whether a glyph is visible to a lookup with these properties.
    pub fn check_glyph_property(&self, info: &GlyphInfo, match_props: u32) -> bool {
        let gp = info.glyph_props as u32;
        if gp & match_props & flag::IGNORE_FLAGS != 0 {
            return false;
        }
        if gp & props::MARK as u32 != 0 {
            if match_props & flag::USE_MARK_FILTERING_SET != 0 {
                return self.gdef.mark_set_covers((match_props >> 16) as u16, info.glyph);
            }
            if match_props & flag::MARK_ATTACHMENT_TYPE != 0 {
                return match_props & flag::MARK_ATTACHMENT_TYPE == gp & flag::MARK_ATTACHMENT_TYPE;
            }
        }
        true
    }

    // ---- Writing glyphs, keeping glyph properties right ----

    fn set_glyph_class(&mut self, glyph: u16, class_guess: u16, ligature: bool, component: bool) {
        let has_classes = self.gdef.has_glyph_classes();
        let gdef_props = self.gdef.glyph_props(glyph);
        let cur = if self.buf.have_output || self.buf.idx < self.buf.len() {
            self.buf.cur_mut()
        } else {
            None
        };
        let Some(cur) = cur else { return };
        let mut p = cur.glyph_props | props::SUBSTITUTED;
        if ligature {
            p |= props::LIGATED;
            p &= !props::MULTIPLIED;
        }
        if component {
            p |= props::MULTIPLIED;
        }
        if has_classes {
            p = (p & props::PRESERVE) | gdef_props;
        } else if class_guess != 0 {
            p = (p & props::PRESERVE) | class_guess;
        }
        cur.glyph_props = p;
    }

    pub fn replace_glyph(&mut self, glyph: u16) {
        self.set_glyph_class(glyph, 0, false, false);
        self.buf.replace_glyph(glyph);
    }

    pub fn replace_glyph_inplace(&mut self, glyph: u16) {
        self.set_glyph_class(glyph, 0, false, false);
        if let Some(c) = self.buf.cur_mut() {
            c.glyph = glyph;
        }
    }

    pub fn replace_glyph_with_ligature(&mut self, glyph: u16, class_guess: u16) {
        self.set_glyph_class(glyph, class_guess, true, false);
        self.buf.replace_glyph(glyph);
    }

    pub fn output_glyph_for_component(&mut self, glyph: u16, class_guess: u16) -> bool {
        self.set_glyph_class(glyph, class_guess, false, true);
        self.buf.output_glyph(glyph)
    }

    // ---- Nested lookups ----

    /// Applies lookup `index` at the current glyph (from a context rule).
    pub fn recurse(&mut self, index: u16) -> bool {
        if self.nesting_left == 0 || !self.buf.tick() {
            return false;
        }
        let lookups = self.lookups;
        let Some(lk) = lookups.get(index) else { return false };
        if self.buf.idx >= self.buf.len() {
            return false;
        }
        let saved_props = self.lookup_props;
        self.lookup_props = lk.props;
        self.nesting_left -= 1;
        let r = apply_subtables(self, lk);
        self.nesting_left += 1;
        self.lookup_props = saved_props;
        r
    }
}

/// Tries each subtable of a lookup at the current glyph; true at the first
/// that applies.
pub(crate) fn apply_subtables(ctx: &mut Ctx, lk: &LookupData) -> bool {
    for &(kind, data) in &lk.subtables {
        if !ctx.buf.tick() {
            return false;
        }
        let applied = if ctx.gpos {
            gpos::apply(ctx, kind, data)
        } else {
            gsub::apply(ctx, kind, data)
        };
        if applied {
            return true;
        }
    }
    false
}

/// Runs a whole lookup over the buffer.
pub(crate) fn apply_lookup_to_buffer(ctx: &mut Ctx, lk: &LookupData) {
    if ctx.buf.len() == 0 || ctx.lookup_mask == 0 || lk.subtables.is_empty() {
        return;
    }
    ctx.lookup_props = lk.props;
    ctx.last_base = None;
    ctx.last_base_until = 0;
    let reverse = !ctx.gpos && lk.kind == 8;
    if reverse {
        ctx.buf.have_output = false;
        let mut i = ctx.buf.len();
        while i > 0 && ctx.buf.successful {
            i -= 1;
            ctx.buf.idx = i;
            let cur = ctx.buf.cur();
            if cur.mask & ctx.lookup_mask != 0 && ctx.check_glyph_property(&cur, ctx.lookup_props) {
                apply_subtables(ctx, lk);
            }
        }
        ctx.buf.idx = 0;
        return;
    }
    if !ctx.gpos {
        ctx.buf.clear_output();
    } else {
        ctx.buf.have_output = false;
        ctx.buf.idx = 0;
    }
    while ctx.buf.idx < ctx.buf.len() && ctx.buf.successful {
        let cur = ctx.buf.cur();
        let before = (ctx.buf.idx, ctx.buf.out.len(), ctx.buf.len());
        let mut applied = false;
        if cur.mask & ctx.lookup_mask != 0 && ctx.check_glyph_property(&cur, ctx.lookup_props) {
            applied = apply_subtables(ctx, lk);
        }
        if !applied || before == (ctx.buf.idx, ctx.buf.out.len(), ctx.buf.len()) {
            ctx.buf.next_glyph();
        }
    }
    if !ctx.gpos {
        ctx.buf.sync();
    }
}

/// The skipping iterator: steps over glyphs the lookup ignores.
pub(crate) struct Iter<'s> {
    pub idx: usize,
    num_items: usize,
    end: usize,
    props: u32,
    mask: u32,
    ignore_zwnj: bool,
    ignore_zwj: bool,
    ignore_hidden: bool,
    per_syllable: bool,
    syllable: u8,
    seq: Option<Seq<'s>>,
    seq_pos: usize,
}

impl<'s> Iter<'s> {
    /// An iterator for input (`context` false) or backtrack/lookahead.
    pub fn new(ctx: &Ctx, context: bool) -> Iter<'s> {
        Iter {
            idx: 0,
            num_items: 0,
            end: ctx.buf.len(),
            props: ctx.lookup_props,
            mask: if context { u32::MAX } else { ctx.lookup_mask },
            ignore_zwnj: ctx.gpos || (context && ctx.auto_zwnj),
            ignore_zwj: context || ctx.auto_zwj,
            ignore_hidden: ctx.gpos,
            per_syllable: !ctx.gpos && ctx.per_syllable,
            syllable: 0,
            seq: None,
            seq_pos: 0,
        }
    }

    pub fn set_props(&mut self, p: u32) {
        self.props = p;
    }

    pub fn set_seq(&mut self, s: Option<Seq<'s>>) {
        self.seq = s;
        self.seq_pos = 0;
    }

    pub fn reset(&mut self, ctx: &Ctx, start: usize, num_items: usize) {
        self.idx = start;
        self.num_items = num_items;
        self.end = ctx.buf.len();
        self.seq_pos = 0;
        self.syllable = if start == ctx.buf.idx { ctx.buf.cur().syllable } else { 0 };
    }

    fn may_skip(&self, ctx: &Ctx, info: &GlyphInfo) -> Skip {
        if !ctx.check_glyph_property(info, self.props) {
            return Skip::Yes;
        }
        if info.is_default_ignorable()
            && (self.ignore_zwnj || !info.is_zwnj())
            && (self.ignore_zwj || !info.is_zwj())
            && (self.ignore_hidden || !info.is_hidden())
        {
            return Skip::Maybe;
        }
        Skip::No
    }

    /// Some(true/false) for a definite answer, None for "maybe".
    fn may_match(&self, info: &GlyphInfo) -> Option<bool> {
        if info.mask & self.mask == 0 {
            return Some(false);
        }
        if self.per_syllable && self.syllable != 0 && self.syllable != info.syllable {
            return Some(false);
        }
        self.seq.map(|s| s.matches(self.seq_pos, info.glyph))
    }

    pub fn match_info(&self, ctx: &Ctx, info: &GlyphInfo) -> MatchResult {
        let skip = self.may_skip(ctx, info);
        if skip == Skip::Yes {
            return MatchResult::Skip;
        }
        let m = self.may_match(info);
        if m == Some(true) || (m.is_none() && skip == Skip::No) {
            return MatchResult::Match;
        }
        if skip == Skip::No {
            return MatchResult::NotMatch;
        }
        MatchResult::Skip
    }

    /// Steps forward to the next matching glyph in the input.
    pub fn next(&mut self, ctx: &mut Ctx) -> bool {
        while self.idx + self.num_items < self.end {
            if !ctx.buf.tick() {
                return false;
            }
            self.idx += 1;
            let Some(info) = ctx.buf.info.get(self.idx).copied() else {
                return false;
            };
            match self.match_info(ctx, &info) {
                MatchResult::Match => {
                    self.num_items = self.num_items.saturating_sub(1);
                    self.seq_pos += 1;
                    return true;
                }
                MatchResult::NotMatch => return false,
                MatchResult::Skip => continue,
            }
        }
        false
    }

    /// Steps back to the previous matching glyph (in the output during
    /// substitution).
    pub fn prev(&mut self, ctx: &mut Ctx) -> bool {
        while self.idx > 0 && self.idx >= self.num_items.max(1) {
            if !ctx.buf.tick() {
                return false;
            }
            self.idx -= 1;
            let Some(info) = ctx.buf.prev_info(self.idx).copied() else {
                return false;
            };
            match self.match_info(ctx, &info) {
                MatchResult::Match => {
                    self.num_items = self.num_items.saturating_sub(1);
                    self.seq_pos += 1;
                    return true;
                }
                MatchResult::NotMatch => return false,
                MatchResult::Skip => continue,
            }
        }
        false
    }
}

/// A matched input sequence.
pub(crate) struct InputMatch {
    /// Input positions of each matched glyph.
    pub positions: Vec<usize>,
    /// One past the last matched input position.
    pub end: usize,
    /// Ligature components covered.
    pub total_components: u32,
}

/// Matches `count` input glyphs starting at the current one; `seq` gives
/// glyphs 2..count.
pub(crate) fn match_input(ctx: &mut Ctx, count: usize, seq: Option<Seq>) -> Option<InputMatch> {
    if count == 0 || count > MAX_CONTEXT_LENGTH {
        return None;
    }
    let mut it = Iter::new(ctx, false);
    it.reset(ctx, ctx.buf.idx, count - 1);
    it.set_seq(seq);
    let first = ctx.buf.cur();
    let first_lig_id = first.lig_id();
    let first_lig_comp = first.lig_comp();
    let mut positions = Vec::with_capacity(count);
    positions.push(ctx.buf.idx);
    let mut total: u32 = 0;
    // 0: not checked, 1: may not skip, 2: may skip.
    let mut ligbase = 0u8;
    for _ in 1..count {
        if !it.next(ctx) {
            return None;
        }
        positions.push(it.idx);
        let this = ctx.buf.info.get(it.idx).copied().unwrap_or_default();
        let this_lig_id = this.lig_id();
        let this_lig_comp = this.lig_comp();
        if first_lig_id != 0 && first_lig_comp != 0 {
            if first_lig_id != this_lig_id || first_lig_comp != this_lig_comp {
                if ligbase == 0 {
                    let mut found = None;
                    let out = &ctx.buf.out;
                    let mut j = out.len();
                    while j > 0 && out[j - 1].lig_id() == first_lig_id {
                        if out[j - 1].lig_comp() == 0 {
                            found = Some(j - 1);
                            break;
                        }
                        j -= 1;
                    }
                    ligbase = match found {
                        Some(k) if ctx.buf.have_output => {
                            let info = ctx.buf.out[k];
                            if it.may_skip(ctx, &info) == Skip::Yes {
                                2
                            } else {
                                1
                            }
                        }
                        _ => 1,
                    };
                }
                if ligbase == 1 {
                    return None;
                }
            }
        } else if this_lig_id != 0 && this_lig_comp != 0 && this_lig_id != first_lig_id {
            return None;
        }
        total += this.lig_num_comps() as u32;
    }
    total += first.lig_num_comps() as u32;
    Some(InputMatch {
        end: it.idx + 1,
        positions,
        total_components: total,
    })
}

/// Matches backtrack glyphs before the current one; the start position.
pub(crate) fn match_backtrack(ctx: &mut Ctx, count: usize, seq: Seq) -> Option<usize> {
    let mut it = Iter::new(ctx, true);
    it.reset(ctx, ctx.buf.backtrack_len(), count);
    it.set_seq(Some(seq));
    for _ in 0..count {
        if !it.prev(ctx) {
            return None;
        }
    }
    Some(it.idx)
}

/// Matches lookahead glyphs from input position `start`; the end position.
pub(crate) fn match_lookahead(ctx: &mut Ctx, count: usize, seq: Seq, start: usize) -> Option<usize> {
    let mut it = Iter::new(ctx, true);
    it.reset(ctx, start.checked_sub(1)?, count);
    it.set_seq(Some(seq));
    for _ in 0..count {
        if !it.next(ctx) {
            return None;
        }
    }
    Some(it.idx + 1)
}

/// Applies the nested lookups of a matched rule. `records` holds
/// (sequence index, lookup index) pairs.
pub(crate) fn apply_nested(ctx: &mut Ctx, count: usize, mut m: InputMatch, records: &[u8], record_count: usize) {
    let mut positions = [0isize; MAX_CONTEXT_LENGTH];
    let mut count = count.min(MAX_CONTEXT_LENGTH).min(m.positions.len());
    let bl = ctx.buf.backtrack_len() as isize;
    let delta0 = bl - ctx.buf.idx as isize;
    for (k, p) in m.positions.drain(..).enumerate().take(count) {
        positions[k] = p as isize + delta0;
    }
    let mut end = bl + m.end as isize - ctx.buf.idx as isize;
    for r in 0..record_count {
        if !ctx.buf.successful {
            break;
        }
        let idx = u16_or0(records, r * 4) as usize;
        let lookup = u16_or0(records, r * 4 + 2);
        if records.len() < r * 4 + 4 || idx >= count {
            continue;
        }
        let orig_len = (ctx.buf.backtrack_len() + ctx.buf.lookahead_len()) as isize;
        if positions[idx] >= orig_len || positions[idx] < 0 {
            continue;
        }
        if !ctx.buf.move_to(positions[idx] as usize) {
            break;
        }
        ctx.recurse(lookup);
        let new_len = (ctx.buf.backtrack_len() + ctx.buf.lookahead_len()) as isize;
        let mut delta = new_len - orig_len;
        if delta == 0 {
            continue;
        }
        end += delta;
        if end < positions[idx] {
            delta += positions[idx] - end;
            end = positions[idx];
        }
        let mut next = idx as isize + 1;
        let cnt = count as isize;
        if delta > 0 {
            if delta + cnt > MAX_CONTEXT_LENGTH as isize {
                break;
            }
        } else {
            delta = delta.max(next - cnt);
            next -= delta;
        }
        // Shift positions[next..count] by delta.
        let (from, to) = (next as usize, (next + delta) as usize);
        let len = (cnt - next).max(0) as usize;
        if from + len <= MAX_CONTEXT_LENGTH && to + len <= MAX_CONTEXT_LENGTH {
            positions.copy_within(from..from + len, to);
        }
        next += delta;
        count = (cnt + delta).clamp(0, MAX_CONTEXT_LENGTH as isize) as usize;
        let next_u = (next.max(0) as usize).min(MAX_CONTEXT_LENGTH);
        for j in idx + 1..next_u {
            positions[j] = positions[j - 1] + 1;
        }
        for p in positions.iter_mut().take(count).skip(next_u) {
            *p += delta;
        }
    }
    ctx.buf.move_to(end.max(0) as usize);
}

/// Matches and applies a context rule.
pub(crate) fn context_rule(ctx: &mut Ctx, count: usize, input: Seq, records: &[u8], record_count: usize) -> bool {
    let Some(m) = match_input(ctx, count, Some(input)) else {
        return false;
    };
    apply_nested(ctx, count, m, records, record_count);
    true
}

/// Matches and applies a chaining context rule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chain_rule(
    ctx: &mut Ctx,
    backtrack: (usize, Seq),
    input: (usize, Seq),
    lookahead: (usize, Seq),
    records: &[u8],
    record_count: usize,
) -> bool {
    let Some(m) = match_input(ctx, input.0, Some(input.1)) else {
        return false;
    };
    if match_lookahead(ctx, lookahead.0, lookahead.1, m.end).is_none() {
        return false;
    }
    if match_backtrack(ctx, backtrack.0, backtrack.1).is_none() {
        return false;
    }
    apply_nested(ctx, input.0, m, records, record_count);
    true
}

/// Context lookups (GSUB 5, GPOS 7).
pub(crate) fn context(ctx: &mut Ctx, d: &[u8]) -> bool {
    let g = ctx.buf.cur().glyph;
    match u16_or0(d, 0) {
        1 => {
            let Some(cov) = offset16(d, 2) else { return false };
            let Some(i) = coverage(cov, g) else { return false };
            let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
            let n = u16_or0(set, 0) as usize;
            for r in 0..n {
                let Some(rule) = offset16(set, 2 + r * 2) else { continue };
                let count = u16_or0(rule, 0) as usize;
                let lc = u16_or0(rule, 2) as usize;
                let input = rule.get(4..).unwrap_or(&[]);
                let records = rule.get(4 + count.saturating_sub(1) * 2..).unwrap_or(&[]);
                if context_rule(ctx, count, Seq::Glyphs(input), records, lc) {
                    return true;
                }
            }
            false
        }
        2 => {
            let Some(cov) = offset16(d, 2) else { return false };
            if coverage(cov, g).is_none() {
                return false;
            }
            let Some(cd) = offset16(d, 4) else { return false };
            let class = class_of(cd, g) as usize;
            let Some(set) = offset16(d, 8 + class * 2).filter(|_| class < u16_or0(d, 6) as usize) else {
                return false;
            };
            let n = u16_or0(set, 0) as usize;
            for r in 0..n {
                let Some(rule) = offset16(set, 2 + r * 2) else { continue };
                let count = u16_or0(rule, 0) as usize;
                let lc = u16_or0(rule, 2) as usize;
                let input = rule.get(4..).unwrap_or(&[]);
                let records = rule.get(4 + count.saturating_sub(1) * 2..).unwrap_or(&[]);
                if context_rule(ctx, count, Seq::Classes(cd, input), records, lc) {
                    return true;
                }
            }
            false
        }
        3 => {
            let count = u16_or0(d, 2) as usize;
            let lc = u16_or0(d, 4) as usize;
            if count == 0 || !offset16(d, 6).is_some_and(|c| coverage(c, g).is_some()) {
                return false;
            }
            let records = d.get(6 + count * 2..).unwrap_or(&[]);
            context_rule(ctx, count, Seq::Coverages(d, 8), records, lc)
        }
        _ => false,
    }
}

/// A sequence in a rule: its length and the data it starts at.
type Part<'a> = (usize, &'a [u8]);

/// Reads a chain rule's three sequences (format 1 and 2 layout): returns
/// (backtrack, input, lookahead, records, record count).
fn chain_rule_parts(rule: &[u8]) -> Option<(Part<'_>, Part<'_>, Part<'_>, &[u8], usize)> {
    let bc = u16_or0(rule, 0) as usize;
    let back = rule.get(2..)?;
    let p = 2 + bc * 2;
    let ic = u16_or0(rule, p) as usize;
    let input = rule.get(p + 2..)?;
    let p = p + 2 + ic.saturating_sub(1) * 2;
    let lc = u16_or0(rule, p) as usize;
    let look = rule.get(p + 2..)?;
    let p = p + 2 + lc * 2;
    let rc = u16_or0(rule, p) as usize;
    let records = rule.get(p + 2..)?;
    Some(((bc, back), (ic, input), (lc, look), records, rc))
}

/// Chaining context lookups (GSUB 6, GPOS 8).
pub(crate) fn chain_context(ctx: &mut Ctx, d: &[u8]) -> bool {
    let g = ctx.buf.cur().glyph;
    match u16_or0(d, 0) {
        1 => {
            let Some(cov) = offset16(d, 2) else { return false };
            let Some(i) = coverage(cov, g) else { return false };
            let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
            let n = u16_or0(set, 0) as usize;
            for r in 0..n {
                let Some(rule) = offset16(set, 2 + r * 2) else { continue };
                let Some((b, i, l, rec, rc)) = chain_rule_parts(rule) else {
                    continue;
                };
                if chain_rule(
                    ctx,
                    (b.0, Seq::Glyphs(b.1)),
                    (i.0, Seq::Glyphs(i.1)),
                    (l.0, Seq::Glyphs(l.1)),
                    rec,
                    rc,
                ) {
                    return true;
                }
            }
            false
        }
        2 => {
            let Some(cov) = offset16(d, 2) else { return false };
            if coverage(cov, g).is_none() {
                return false;
            }
            let empty: &[u8] = &[];
            let bcd = offset16(d, 4).unwrap_or(empty);
            let Some(icd) = offset16(d, 6) else { return false };
            let lcd = offset16(d, 8).unwrap_or(empty);
            let class = class_of(icd, g) as usize;
            let Some(set) = offset16(d, 12 + class * 2).filter(|_| class < u16_or0(d, 10) as usize) else {
                return false;
            };
            let n = u16_or0(set, 0) as usize;
            for r in 0..n {
                let Some(rule) = offset16(set, 2 + r * 2) else { continue };
                let Some((b, i, l, rec, rc)) = chain_rule_parts(rule) else {
                    continue;
                };
                if chain_rule(
                    ctx,
                    (b.0, Seq::Classes(bcd, b.1)),
                    (i.0, Seq::Classes(icd, i.1)),
                    (l.0, Seq::Classes(lcd, l.1)),
                    rec,
                    rc,
                ) {
                    return true;
                }
            }
            false
        }
        3 => {
            let bc = u16_or0(d, 2) as usize;
            let bpos = 4;
            let ip = 4 + bc * 2;
            let ic = u16_or0(d, ip) as usize;
            let ipos = ip + 2;
            if ic == 0 || !offset16(d, ipos).is_some_and(|c| coverage(c, g).is_some()) {
                return false;
            }
            let lp = ipos + ic * 2;
            let lc = u16_or0(d, lp) as usize;
            let lpos = lp + 2;
            let rp = lpos + lc * 2;
            let rc = u16_or0(d, rp) as usize;
            let records = d.get(rp + 2..).unwrap_or(&[]);
            chain_rule(
                ctx,
                (bc, Seq::Coverages(d, bpos)),
                (ic, Seq::Coverages(d, ipos + 2)),
                (lc, Seq::Coverages(d, lpos)),
                records,
                rc,
            )
        }
        _ => false,
    }
}

// ---- "Would this lookup substitute this glyph sequence?" ----

fn would_match(glyphs: &[u16], count: usize, seq: Seq) -> bool {
    count == glyphs.len() && glyphs.iter().skip(1).enumerate().all(|(k, &g)| seq.matches(k, g))
}

/// Whether a `GSUB` lookup would apply to exactly `glyphs` (with no
/// context when `zero_context`), without applying it.
pub(crate) fn would_substitute(lk: &LookupData, glyphs: &[u16], zero_context: bool) -> bool {
    let Some(&first) = glyphs.first() else { return false };
    lk.subtables.iter().any(|&(kind, d)| match kind {
        1..=3 | 8 => glyphs.len() == 1 && offset16(d, 2).is_some_and(|c| coverage(c, first).is_some()),
        4 => {
            let Some(i) = offset16(d, 2).and_then(|c| coverage(c, first)) else {
                return false;
            };
            let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
            (0..u16_or0(set, 0) as usize).any(|l| {
                offset16(set, 2 + l * 2).is_some_and(|lig| {
                    let n = u16_or0(lig, 2) as usize;
                    would_match(glyphs, n, Seq::Glyphs(lig.get(4..).unwrap_or(&[])))
                })
            })
        }
        5 => match u16_or0(d, 0) {
            1 => {
                let Some(i) = offset16(d, 2).and_then(|c| coverage(c, first)) else {
                    return false;
                };
                let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
                (0..u16_or0(set, 0) as usize).any(|r| {
                    offset16(set, 2 + r * 2)
                        .is_some_and(|rule| would_match(glyphs, u16_or0(rule, 0) as usize, Seq::Glyphs(rule.get(4..).unwrap_or(&[]))))
                })
            }
            2 => {
                let Some(cd) = offset16(d, 4) else { return false };
                let class = class_of(cd, first) as usize;
                if class >= u16_or0(d, 6) as usize {
                    return false;
                }
                let Some(set) = offset16(d, 8 + class * 2) else { return false };
                (0..u16_or0(set, 0) as usize).any(|r| {
                    offset16(set, 2 + r * 2)
                        .is_some_and(|rule| would_match(glyphs, u16_or0(rule, 0) as usize, Seq::Classes(cd, rule.get(4..).unwrap_or(&[]))))
                })
            }
            3 => {
                let count = u16_or0(d, 2) as usize;
                offset16(d, 6).is_some_and(|c| coverage(c, first).is_some()) && would_match(glyphs, count, Seq::Coverages(d, 8))
            }
            _ => false,
        },
        6 => match u16_or0(d, 0) {
            1 => {
                let Some(i) = offset16(d, 2).and_then(|c| coverage(c, first)) else {
                    return false;
                };
                let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
                (0..u16_or0(set, 0) as usize).any(|r| {
                    offset16(set, 2 + r * 2).and_then(chain_rule_parts).is_some_and(|(b, i, l, _, _)| {
                        (!zero_context || (b.0 == 0 && l.0 == 0)) && would_match(glyphs, i.0, Seq::Glyphs(i.1))
                    })
                })
            }
            2 => {
                let Some(icd) = offset16(d, 6) else { return false };
                let class = class_of(icd, first) as usize;
                if class >= u16_or0(d, 10) as usize {
                    return false;
                }
                let Some(set) = offset16(d, 12 + class * 2) else { return false };
                (0..u16_or0(set, 0) as usize).any(|r| {
                    offset16(set, 2 + r * 2).and_then(chain_rule_parts).is_some_and(|(b, i, l, _, _)| {
                        (!zero_context || (b.0 == 0 && l.0 == 0)) && would_match(glyphs, i.0, Seq::Classes(icd, i.1))
                    })
                })
            }
            3 => {
                let bc = u16_or0(d, 2) as usize;
                let ip = 4 + bc * 2;
                let ic = u16_or0(d, ip) as usize;
                let lc = u16_or0(d, ip + 2 + ic * 2) as usize;
                (!zero_context || (bc == 0 && lc == 0))
                    && offset16(d, ip + 2).is_some_and(|c| coverage(c, first).is_some())
                    && would_match(glyphs, ic, Seq::Coverages(d, ip + 4))
            }
            _ => false,
        },
        _ => false,
    })
}
