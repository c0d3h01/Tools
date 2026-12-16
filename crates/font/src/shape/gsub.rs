//! `GSUB` subtables: single, multiple, alternate, ligature, context,
//! chaining context and reverse chaining single substitution.

use super::apply::{chain_context, context, match_backtrack, match_input, match_lookahead, Ctx, Seq};
use super::buffer::props;
use super::ot::{coverage, offset16, u16_or0};
use super::unicode::Gc;

/// Applies one subtable at the current glyph. True if it applied.
pub(crate) fn apply(ctx: &mut Ctx, kind: u16, d: &[u8]) -> bool {
    match kind {
        1 => single(ctx, d),
        2 => multiple(ctx, d),
        3 => alternate(ctx, d),
        4 => ligature(ctx, d),
        5 => context(ctx, d),
        6 => chain_context(ctx, d),
        8 => reverse_chain(ctx, d),
        _ => false,
    }
}

fn single(ctx: &mut Ctx, d: &[u8]) -> bool {
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    let new = match u16_or0(d, 0) {
        1 => g.wrapping_add(u16_or0(d, 4)),
        2 => {
            if i >= u16_or0(d, 4) {
                return false;
            }
            u16_or0(d, 6 + i as usize * 2)
        }
        _ => return false,
    };
    ctx.replace_glyph(new);
    true
}

fn multiple(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    if i >= u16_or0(d, 4) {
        return false;
    }
    let Some(seq) = offset16(d, 6 + i as usize * 2) else { return false };
    let count = u16_or0(seq, 0) as usize;
    if seq.len() < 2 + count * 2 {
        return false;
    }
    match count {
        0 => {
            ctx.buf.delete_glyph();
            return true;
        }
        1 => {
            ctx.replace_glyph(u16_or0(seq, 2));
            return true;
        }
        _ => {}
    }
    let cur = ctx.buf.cur();
    let klass = if cur.is_ligature() { props::BASE_GLYPH } else { 0 };
    let lig_id = cur.lig_id();
    for k in 0..count {
        if lig_id == 0 {
            if let Some(c) = ctx.buf.cur_mut() {
                c.set_lig_props_for_component(k as u8);
            }
        }
        if !ctx.output_glyph_for_component(u16_or0(seq, 2 + k * 2), klass) {
            return true;
        }
    }
    ctx.buf.skip_glyph();
    true
}

fn alternate(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    if i >= u16_or0(d, 4) {
        return false;
    }
    let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
    // The first alternate: every feature is requested with value 1.
    if u16_or0(set, 0) == 0 {
        return false;
    }
    ctx.replace_glyph(u16_or0(set, 2));
    true
}

fn ligature(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    if i >= u16_or0(d, 4) {
        return false;
    }
    let Some(set) = offset16(d, 6 + i as usize * 2) else { return false };
    let n = u16_or0(set, 0) as usize;
    for l in 0..n {
        if !ctx.buf.tick() {
            return false;
        }
        let Some(lig) = offset16(set, 2 + l * 2) else { continue };
        let lig_glyph = u16_or0(lig, 0);
        let count = u16_or0(lig, 2) as usize;
        if count == 0 {
            continue;
        }
        if count == 1 {
            ctx.replace_glyph(lig_glyph);
            return true;
        }
        let comps = lig.get(4..).unwrap_or(&[]);
        if comps.len() < (count - 1) * 2 {
            continue;
        }
        let Some(m) = match_input(ctx, count, Some(Seq::Glyphs(comps))) else {
            continue;
        };
        ligate(ctx, &m.positions, m.end, lig_glyph, m.total_components);
        return true;
    }
    false
}

/// Replaces the matched glyphs with a ligature, keeping marks between
/// them and renumbering the ligature components marks attach to.
fn ligate(ctx: &mut Ctx, positions: &[usize], end: usize, lig_glyph: u16, total_components: u32) {
    let count = positions.len();
    let start = ctx.buf.idx;
    ctx.buf.merge_clusters(start, end);
    let info_at = |ctx: &Ctx, i: usize| ctx.buf.info.get(i).copied().unwrap_or_default();
    let first = info_at(ctx, positions[0]);
    let mut is_base_ligature = first.is_base_glyph();
    let mut is_mark_ligature = first.is_mark();
    for &p in &positions[1..] {
        if !info_at(ctx, p).is_mark() {
            is_base_ligature = false;
            is_mark_ligature = false;
            break;
        }
    }
    let is_ligature = !is_base_ligature && !is_mark_ligature;
    let klass = if is_ligature { props::LIGATURE } else { 0 };
    let lig_id = if is_ligature { ctx.buf.next_lig_id() } else { 0 };
    let cur = ctx.buf.cur();
    let mut last_lig_id = cur.lig_id();
    let mut last_num_components = cur.lig_num_comps() as u32;
    let mut components_so_far = last_num_components;
    if is_ligature {
        if let Some(c) = ctx.buf.cur_mut() {
            c.set_lig_props_for_ligature(lig_id, total_components.min(15) as u8);
            if c.gc == Gc::NonSpacingMark {
                c.gc = Gc::OtherLetter;
            }
        }
    }
    ctx.replace_glyph_with_ligature(lig_glyph, klass);
    for &p in &positions[1..count] {
        while ctx.buf.idx < p && ctx.buf.successful {
            if is_ligature {
                if let Some(c) = ctx.buf.cur_mut() {
                    let mut this_comp = c.lig_comp() as u32;
                    if this_comp == 0 {
                        this_comp = last_num_components;
                    }
                    let new_comp = components_so_far.saturating_sub(last_num_components) + this_comp.min(last_num_components);
                    c.set_lig_props_for_mark(lig_id, new_comp.min(15) as u8);
                }
            }
            if !ctx.buf.tick() {
                return;
            }
            ctx.buf.next_glyph();
        }
        let c = ctx.buf.cur();
        last_lig_id = c.lig_id();
        last_num_components = c.lig_num_comps() as u32;
        components_so_far += last_num_components;
        ctx.buf.skip_glyph();
    }
    if !is_mark_ligature && last_lig_id != 0 {
        // Renumber the components of marks that follow.
        let idx = ctx.buf.idx;
        for g in ctx.buf.info.iter_mut().skip(idx) {
            if g.lig_id() != last_lig_id {
                break;
            }
            let this_comp = g.lig_comp() as u32;
            if this_comp == 0 {
                break;
            }
            let new_comp = components_so_far.saturating_sub(last_num_components) + this_comp.min(last_num_components);
            g.set_lig_props_for_mark(lig_id, new_comp.min(15) as u8);
        }
    }
}

fn reverse_chain(ctx: &mut Ctx, d: &[u8]) -> bool {
    if u16_or0(d, 0) != 1 {
        return false;
    }
    let g = ctx.buf.cur().glyph;
    let Some(i) = offset16(d, 2).and_then(|c| coverage(c, g)) else {
        return false;
    };
    let bc = u16_or0(d, 4) as usize;
    let lp = 6 + bc * 2;
    let lc = u16_or0(d, lp) as usize;
    let sp = lp + 2 + lc * 2;
    if i >= u16_or0(d, sp) {
        return false;
    }
    let sub = u16_or0(d, sp + 2 + i as usize * 2);
    if match_backtrack(ctx, bc, Seq::Coverages(d, 6)).is_none() {
        return false;
    }
    if match_lookahead(ctx, lc, Seq::Coverages(d, lp + 2), ctx.buf.idx + 1).is_none() {
        return false;
    }
    ctx.replace_glyph_inplace(sub);
    true
}
