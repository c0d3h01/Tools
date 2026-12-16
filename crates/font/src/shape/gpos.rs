//! `GPOS` subtables: single and pair adjustment, cursive attachment,
//! mark-to-base, mark-to-ligature, mark-to-mark, and context positioning;
//! then the pass that turns attachments into final offsets.

use super::apply::{chain_context, context, Ctx, Iter, MatchResult};
use super::buffer::{Buffer, Dir, GlyphPos, ATTACH_CURSIVE, ATTACH_MARK};
use super::ot::{class_of, coverage, flag, i16_or0, offset16, u16_or0};

/// Applies one subtable at the current glyph. True if it applied.
pub(crate) fn apply(ctx: &mut Ctx, kind: u16, d: &[u8]) -> bool {
    match kind {
        1 => single(ctx, d),
        2 => pair(ctx, d),
        3 => cursive(ctx, d),
        4 => mark_base(ctx, d),
        5 => mark_lig(ctx, d),
        6 => mark_mark(ctx, d),
        7 => context(ctx, d),
        8 => chain_context(ctx, d),
        _ => false,
    }
}

/// Number of 16-bit values in a value record of this format.
fn value_len(format: u16) -> usize {
    (format & 0xff).count_ones() as usize
}

/// Adds a value record (design units, horizontal layout) to a position.
/// Device tables and variation data are not applied.
fn apply_value(format: u16, d: &[u8], off: usize, pos: &mut GlyphPos) {
    let mut o = off;
    let mut next = || {
        let v = i16_or0(d, o) as i32;
        o += 2;
        v
    };
    if format & 0x1 != 0 {
        pos.x_offset = pos.x_offset.wrapping_add(next());
    }
    if format & 0x2 != 0 {
        // Font y grows upward, as do our offsets.
        pos.y_offset = pos.y_offset.wrapping_add(next());
    }
    if format & 0x4 != 0 {
        pos.x_advance = pos.x_advance.wrapping_add(next());
    }
    // A y advance only matters in vertical layout, which is not supported.
}

fn pos_mut(buf: &mut Buffer, i: usize) -> Option<&mut GlyphPos> {
    buf.pos.get_mut(i)
}

fn single(ctx: &mut Ctx, d: &[u8]) -> bool {
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    let format = u16_or0(d, 4);
    let off = match u16_or0(d, 0) {
        1 => 6,
        2 => {
            if i >= u16_or0(d, 6) {
                return false;
            }
            8 + i as usize * value_len(format) * 2
        }
        _ => return false,
    };
    let idx = ctx.buf.idx;
    if let Some(p) = pos_mut(ctx.buf, idx) {
        apply_value(format, d, off, p);
    }
    ctx.buf.idx += 1;
    true
}

/// The next glyph a pair can be formed with.
fn next_glyph(ctx: &mut Ctx) -> Option<usize> {
    let mut it = Iter::new(ctx, false);
    it.reset(ctx, ctx.buf.idx, 1);
    it.set_seq(None);
    if it.next(ctx) {
        Some(it.idx)
    } else {
        None
    }
}

fn pair(ctx: &mut Ctx, d: &[u8]) -> bool {
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    let Some(j) = next_glyph(ctx) else { return false };
    let second = ctx.buf.info.get(j).map_or(0, |x| x.glyph);
    let f1 = u16_or0(d, 4);
    let f2 = u16_or0(d, 6);
    let (l1, l2) = (value_len(f1), value_len(f2));
    let (table, rec) = match u16_or0(d, 0) {
        1 => {
            if i >= u16_or0(d, 8) {
                return false;
            }
            let Some(set) = offset16(d, 10 + i as usize * 2) else {
                return false;
            };
            let n = u16_or0(set, 0) as usize;
            let size = 2 * (1 + l1 + l2);
            let (mut lo, mut hi) = (0usize, n);
            let mut found = None;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = 2 + mid * size;
                let gg = u16_or0(set, at);
                match gg.cmp(&second) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => {
                        found = Some(at + 2);
                        break;
                    }
                }
            }
            let Some(at) = found else { return false };
            if set.len() < at + (l1 + l2) * 2 {
                return false;
            }
            (set, at)
        }
        2 => {
            let c1 = offset16(d, 8).map_or(0, |cd| class_of(cd, g)) as usize;
            let c2 = offset16(d, 10).map_or(0, |cd| class_of(cd, second)) as usize;
            let (n1, n2) = (u16_or0(d, 12) as usize, u16_or0(d, 14) as usize);
            if c1 >= n1 || c2 >= n2 {
                return false;
            }
            let at = 16 + (c1 * n2 + c2) * (l1 + l2) * 2;
            if d.len() < at + (l1 + l2) * 2 {
                return false;
            }
            (d, at)
        }
        _ => return false,
    };
    let idx = ctx.buf.idx;
    if let Some(p) = pos_mut(ctx.buf, idx) {
        apply_value(f1, table, rec, p);
    }
    if let Some(p) = pos_mut(ctx.buf, j) {
        apply_value(f2, table, rec + l1 * 2, p);
    }
    ctx.buf.idx = if l2 != 0 { j + 1 } else { j };
    true
}

/// Reads an anchor (formats 1-3; the contour point and device tables of
/// formats 2 and 3 are not used).
fn anchor(a: &[u8]) -> (i32, i32) {
    (i16_or0(a, 2) as i32, i16_or0(a, 4) as i32)
}

fn cursive(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let Some(cov) = offset16(d, 2) else { return false };
    let count = u16_or0(d, 4);
    let record = |glyph: u16| coverage(cov, glyph).filter(|&i| i < count).map(|i| 6 + i as usize * 4);
    let j = ctx.buf.idx;
    let Some(this) = record(ctx.buf.cur().glyph) else { return false };
    let Some(entry) = offset16(d, this) else { return false };
    let mut it = Iter::new(ctx, false);
    it.reset(ctx, j, 1);
    it.set_seq(None);
    if !it.prev(ctx) {
        return false;
    }
    let i = it.idx;
    let prev_glyph = ctx.buf.info.get(i).map_or(0, |x| x.glyph);
    let Some(prev) = record(prev_glyph) else { return false };
    let Some(exit) = offset16(d, prev + 2) else { return false };
    let (exit_x, exit_y) = anchor(exit);
    let (entry_x, entry_y) = anchor(entry);
    let dir = ctx.buf.dir;
    let pos = &mut ctx.buf.pos;
    if i >= pos.len() || j >= pos.len() {
        return false;
    }
    match dir {
        Dir::Ltr => {
            pos[i].x_advance = exit_x.wrapping_add(pos[i].x_offset);
            let dd = entry_x.wrapping_add(pos[j].x_offset);
            pos[j].x_advance = pos[j].x_advance.wrapping_sub(dd);
            pos[j].x_offset = pos[j].x_offset.wrapping_sub(dd);
        }
        Dir::Rtl => {
            let dd = exit_x.wrapping_add(pos[i].x_offset);
            pos[i].x_advance = pos[i].x_advance.wrapping_sub(dd);
            pos[i].x_offset = pos[i].x_offset.wrapping_sub(dd);
            pos[j].x_advance = entry_x.wrapping_add(pos[j].x_offset);
        }
    }
    let (mut child, mut parent) = (i, j);
    let mut y_offset = entry_y - exit_y;
    if ctx.lookup_props & flag::RIGHT_TO_LEFT == 0 {
        std::mem::swap(&mut child, &mut parent);
        y_offset = -y_offset;
    }
    reverse_cursive_minor_offset(pos, child, parent);
    pos[child].attach_type = ATTACH_CURSIVE;
    pos[child].attach_chain = parent as i32 - child as i32;
    pos[child].y_offset = y_offset;
    if pos[parent].attach_chain == -pos[child].attach_chain {
        pos[parent].attach_chain = 0;
        pos[parent].y_offset = 0;
    }
    ctx.buf.idx += 1;
    true
}

/// When a glyph that already hangs off a cursive chain gets a new parent,
/// flips the old chain so it hangs off the glyph instead.
fn reverse_cursive_minor_offset(pos: &mut [GlyphPos], start: usize, new_parent: usize) {
    // Walk the chain first (it is bounded by the buffer length), then
    // apply the flips from its far end back, as a recursion would.
    let mut chain_nodes = Vec::new();
    let mut i = start;
    for _ in 0..pos.len() {
        let Some(p) = pos.get(i) else { break };
        let (chain, kind) = (p.attach_chain, p.attach_type);
        if chain == 0 || kind & ATTACH_CURSIVE == 0 {
            break;
        }
        let j = i as i64 + chain as i64;
        if j < 0 || j as usize >= pos.len() {
            break;
        }
        pos[i].attach_chain = 0;
        let j = j as usize;
        chain_nodes.push((i, j, chain, kind));
        if j == new_parent {
            chain_nodes.pop();
            break;
        }
        i = j;
    }
    for &(i, j, chain, kind) in chain_nodes.iter().rev() {
        pos[j].y_offset = pos[i].y_offset.wrapping_neg();
        pos[j].attach_chain = -chain;
        pos[j].attach_type = kind;
    }
}

/// Anchor `col` of row `row` in an anchor matrix (`BaseArray`, a
/// `LigatureAttach` or `Mark2Array`).
fn matrix_anchor(m: &[u8], row: usize, col: usize, cols: usize) -> Option<&[u8]> {
    let rows = u16_or0(m, 0) as usize;
    if row >= rows || col >= cols {
        return None;
    }
    offset16(m, 2 + (row * cols + col) * 2)
}

/// Positions the current mark on the glyph at `target`, using row `row` of
/// the anchor matrix `m`.
fn mark_array_apply(ctx: &mut Ctx, marks: &[u8], mark_index: u16, m: &[u8], row: usize, class_count: usize, target: usize) -> bool {
    if mark_index >= u16_or0(marks, 0) {
        return false;
    }
    let rec = 2 + mark_index as usize * 4;
    let class = u16_or0(marks, rec) as usize;
    let Some(mark_anchor) = offset16(marks, rec + 2) else {
        return false;
    };
    let Some(base_anchor) = matrix_anchor(m, row, class, class_count) else {
        return false;
    };
    let (mx, my) = anchor(mark_anchor);
    let (bx, by) = anchor(base_anchor);
    let idx = ctx.buf.idx;
    let Some(o) = pos_mut(ctx.buf, idx) else { return false };
    o.x_offset = bx - mx;
    o.y_offset = by - my;
    o.attach_type = ATTACH_MARK;
    o.attach_chain = target as i32 - idx as i32;
    ctx.buf.idx += 1;
    true
}

/// Whether the glyph at `i` may take marks: only the first glyph of a
/// sequence that a multiple substitution produced does.
fn accept_base(buf: &Buffer, i: usize) -> bool {
    let Some(g) = buf.info.get(i) else { return false };
    if !g.multiplied() || g.lig_comp() == 0 || i == 0 {
        return true;
    }
    let Some(p) = buf.info.get(i - 1) else { return true };
    p.is_mark() || !p.multiplied() || g.lig_id() != p.lig_id() || g.lig_comp() != p.lig_comp().wrapping_add(1)
}

/// Searches back for the glyph a mark attaches to, with the cache that
/// keeps long mark runs linear. `base_cov` adds the multiple-substitution
/// rule of mark-to-base.
fn find_base(ctx: &mut Ctx, base_cov: Option<&[u8]>) -> Option<usize> {
    let idx = ctx.buf.idx;
    if ctx.last_base_until > idx {
        ctx.last_base_until = 0;
        ctx.last_base = None;
    }
    let mut it = Iter::new(ctx, false);
    it.set_props(flag::IGNORE_FLAGS & 0x8);
    it.set_seq(None);
    let mut j = idx;
    while j > ctx.last_base_until {
        if !ctx.buf.tick() {
            break;
        }
        let info = ctx.buf.info.get(j - 1).copied().unwrap_or_default();
        let mut m = it.match_info(ctx, &info);
        if m == MatchResult::Match {
            if let Some(cov) = base_cov {
                if !accept_base(ctx.buf, j - 1) && coverage(cov, info.glyph).is_none() {
                    m = MatchResult::Skip;
                }
            }
        }
        if m == MatchResult::Match {
            ctx.last_base = Some(j - 1);
            break;
        }
        j -= 1;
    }
    ctx.last_base_until = idx;
    ctx.last_base
}

fn mark_base(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let g = ctx.buf.cur().glyph;
    let Some(mark_index) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    let Some(base_cov) = offset16(d, 4) else { return false };
    let Some(base) = find_base(ctx, Some(base_cov)) else { return false };
    let base_glyph = ctx.buf.info.get(base).map_or(0, |x| x.glyph);
    let Some(base_index) = coverage(base_cov, base_glyph) else {
        return false;
    };
    let class_count = u16_or0(d, 6) as usize;
    let (Some(marks), Some(bases)) = (offset16(d, 8), offset16(d, 10)) else {
        return false;
    };
    mark_array_apply(ctx, marks, mark_index, bases, base_index as usize, class_count, base)
}

fn mark_lig(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let cur = ctx.buf.cur();
    let Some(mark_index) = offset16(d, 2).and_then(|c| coverage(c, cur.glyph)) else {
        return false;
    };
    let Some(lig) = find_base(ctx, None) else { return false };
    let lig_info = ctx.buf.info.get(lig).copied().unwrap_or_default();
    let Some(lig_index) = offset16(d, 4).and_then(|c| coverage(c, lig_info.glyph)) else {
        return false;
    };
    let class_count = u16_or0(d, 6) as usize;
    let (Some(marks), Some(ligs)) = (offset16(d, 8), offset16(d, 10)) else {
        return false;
    };
    if lig_index >= u16_or0(ligs, 0) {
        return false;
    }
    let Some(attach) = offset16(ligs, 2 + lig_index as usize * 2) else {
        return false;
    };
    let comp_count = u16_or0(attach, 0) as usize;
    if comp_count == 0 {
        return false;
    }
    let lig_id = lig_info.lig_id();
    let mark_id = cur.lig_id();
    let mark_comp = cur.lig_comp() as usize;
    let comp = if lig_id != 0 && lig_id == mark_id && mark_comp > 0 {
        comp_count.min(mark_comp) - 1
    } else {
        comp_count - 1
    };
    mark_array_apply(ctx, marks, mark_index, attach, comp, class_count, lig)
}

fn mark_mark(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let cur = ctx.buf.cur();
    let Some(mark1_index) = offset16(d, 2).and_then(|c| coverage(c, cur.glyph)) else {
        return false;
    };
    let mut it = Iter::new(ctx, false);
    it.reset(ctx, ctx.buf.idx, 1);
    it.set_props(ctx.lookup_props & !flag::IGNORE_FLAGS);
    it.set_seq(None);
    if !it.prev(ctx) {
        return false;
    }
    let j = it.idx;
    let prev = ctx.buf.info.get(j).copied().unwrap_or_default();
    if !prev.is_mark() {
        return false;
    }
    let (id1, id2) = (cur.lig_id(), prev.lig_id());
    let (comp1, comp2) = (cur.lig_comp(), prev.lig_comp());
    let good = if id1 == id2 {
        id1 == 0 || comp1 == comp2
    } else {
        (id1 > 0 && comp1 == 0) || (id2 > 0 && comp2 == 0)
    };
    if !good {
        return false;
    }
    let Some(mark2_index) = offset16(d, 4).and_then(|c| coverage(c, prev.glyph)) else {
        return false;
    };
    let class_count = u16_or0(d, 6) as usize;
    let (Some(marks), Some(marks2)) = (offset16(d, 8), offset16(d, 10)) else {
        return false;
    };
    mark_array_apply(ctx, marks, mark1_index, marks2, mark2_index as usize, class_count, j)
}

/// Turns attachments into offsets relative to each glyph's own pen
/// position: marks take their base's offset minus the advances between
/// them, cursive glyphs their parent's vertical offset.
pub(crate) fn propagate_attachments(pos: &mut [GlyphPos], dir: Dir) {
    // Advances do not change here, so the sum of the advances between a
    // mark and its base comes from running totals.
    let mut sum_x = Vec::with_capacity(pos.len() + 1);
    let mut sum_y = Vec::with_capacity(pos.len() + 1);
    let (mut x, mut y) = (0i32, 0i32);
    sum_x.push(0);
    sum_y.push(0);
    for p in pos.iter() {
        x = x.wrapping_add(p.x_advance);
        y = y.wrapping_add(p.y_advance);
        sum_x.push(x);
        sum_y.push(y);
    }
    let sums = Sums { x: &sum_x, y: &sum_y };
    for i in 0..pos.len() {
        propagate(pos, i, dir, &sums, super::apply::MAX_NESTING);
    }
}

/// Running totals of the advances: entry `k` is the sum over glyphs `0..k`.
struct Sums<'a> {
    x: &'a [i32],
    y: &'a [i32],
}

impl Sums<'_> {
    /// Sums of the advances of glyphs `from..to`.
    fn between(&self, from: usize, to: usize) -> (i32, i32) {
        let at = |v: &[i32], k: usize| v.get(k).copied().unwrap_or(0);
        (
            at(self.x, to).wrapping_sub(at(self.x, from)),
            at(self.y, to).wrapping_sub(at(self.y, from)),
        )
    }
}

fn propagate(pos: &mut [GlyphPos], i: usize, dir: Dir, sums: &Sums, depth: u32) {
    let Some(p) = pos.get(i) else { return };
    let (chain, kind) = (p.attach_chain, p.attach_type);
    if chain == 0 {
        return;
    }
    pos[i].attach_chain = 0;
    let j = i as i64 + chain as i64;
    if j < 0 || j as usize >= pos.len() || depth == 0 {
        return;
    }
    let j = j as usize;
    propagate(pos, j, dir, sums, depth - 1);
    let (base_x, base_y) = (pos[j].x_offset, pos[j].y_offset);
    let p = &mut pos[i];
    if kind & ATTACH_CURSIVE != 0 {
        p.y_offset = p.y_offset.wrapping_add(base_y);
    } else if kind & ATTACH_MARK != 0 && j < i {
        p.x_offset = p.x_offset.wrapping_add(base_x);
        p.y_offset = p.y_offset.wrapping_add(base_y);
        match dir {
            Dir::Ltr => {
                let (dx, dy) = sums.between(j, i);
                p.x_offset = p.x_offset.wrapping_sub(dx);
                p.y_offset = p.y_offset.wrapping_sub(dy);
            }
            Dir::Rtl => {
                let (dx, dy) = sums.between(j + 1, i + 1);
                p.x_offset = p.x_offset.wrapping_add(dx);
                p.y_offset = p.y_offset.wrapping_add(dy);
            }
        }
    }
}
