//! CFF subsetting.

use super::{build_hmtx, common_tables, CffOutput, GlyphMap, Subset, SubsetOptions};
use crate::cff::charstring::{self, Run, SubrUsage};
use crate::cff::dict::{is_sid_op, op, push_int, push_int5, push_op, Dict, Entry};
use crate::cff::index::{index_size, write_index};
use crate::cff::standard::STANDARD_STRINGS;
use crate::cff::{Cff, Keying, Private};
use crate::error::{Error, Result};
use crate::font::Font;
use crate::outline::{Outline, OutlineBuilder, PathCommand};
use crate::sfnt::Tag;
use crate::writer::{build_sfnt, set_u16, MAX_OUTPUT};
use std::collections::BTreeSet;

struct Null;
impl OutlineBuilder for Null {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

/// Strings of the output String INDEX.
#[derive(Default)]
struct Strings {
    items: Vec<Vec<u8>>,
}

impl Strings {
    fn add(&mut self, s: &[u8]) -> Result<u16> {
        if let Some(i) = self.items.iter().position(|x| x == s) {
            return Ok((i + STANDARD_STRINGS) as u16);
        }
        if self.items.len() + STANDARD_STRINGS >= 65000 {
            return Err(Error::Limit("too many CFF strings"));
        }
        self.items.push(s.to_vec());
        Ok((self.items.len() - 1 + STANDARD_STRINGS) as u16)
    }

    /// Maps a SID of the source font to the output.
    fn remap(&mut self, cff: &Cff, sid: i64) -> Result<u16> {
        if !(0..=65535).contains(&sid) {
            return Err(Error::Malformed("a CFF string id is out of range"));
        }
        let sid = sid as u16;
        if (sid as usize) < STANDARD_STRINGS {
            return Ok(sid);
        }
        let s = cff.custom_string(sid).ok_or(Error::Malformed("a CFF string id does not exist"))?;
        self.add(s)
    }
}

/// Copies DICT entries, dropping `skip` operators and remapping SIDs.
fn copy_dict(cff: &Cff, d: &Dict, skip: &[u16], strings: &mut Strings, out: &mut Vec<u8>) -> Result<()> {
    for Entry {
        op: o,
        operands,
        raw_operands,
    } in &d.entries
    {
        if skip.contains(o) {
            continue;
        }
        if is_sid_op(*o) {
            let Some(first) = operands.first() else {
                continue;
            };
            let sid = strings.remap(cff, first.as_i64())?;
            push_int(sid as i32, out);
        } else {
            out.extend_from_slice(raw_operands);
        }
        push_op(*o, out);
    }
    Ok(())
}

/// Encodes a number for a charstring (integer forms, or 16.16 fixed).
fn cs_number(v: f64, out: &mut Vec<u8>) {
    let r = v.round();
    if (v - r).abs() < 1e-6 && (-32768.0..=32767.0).contains(&r) {
        let i = r as i32;
        match i {
            -107..=107 => out.push((i + 139) as u8),
            108..=1131 => {
                let v = i - 108;
                out.push((v / 256 + 247) as u8);
                out.push((v % 256) as u8);
            }
            -1131..=-108 => {
                let v = -i - 108;
                out.push((v / 256 + 251) as u8);
                out.push((v % 256) as u8);
            }
            _ => {
                out.push(28);
                out.extend_from_slice(&(i as i16).to_be_bytes());
            }
        }
    } else {
        let fixed = (v * 65536.0).round();
        if (i32::MIN as f64..=i32::MAX as f64).contains(&fixed) {
            out.push(255);
            out.extend_from_slice(&(fixed as i32).to_be_bytes());
        } else {
            // Too large for one number: push two halves and add them.
            let half = (v / 2.0).trunc().clamp(-32768.0, 32767.0);
            cs_number(half, out);
            cs_number((v - half).clamp(-32768.0, 32767.0), out);
            out.extend_from_slice(&[12, 10]);
        }
    }
}

/// Re-encodes an outline as a plain charstring (no hints, no subroutines).
fn encode_outline(o: &Outline, width: Option<f64>) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(w) = width {
        cs_number(w, &mut out);
    }
    let (mut cx, mut cy) = (0.0f64, 0.0f64);
    let mut delta = |x: f32, y: f32, out: &mut Vec<u8>| {
        let (dx, dy) = (x as f64 - cx, y as f64 - cy);
        let q = |v: f64| (v * 65536.0).round() / 65536.0;
        let (dx, dy) = (q(dx), q(dy));
        cs_number(dx, out);
        cs_number(dy, out);
        cx += dx;
        cy += dy;
    };
    let mut start = (0.0f32, 0.0f32);
    let mut cur = (0.0f32, 0.0f32);
    for c in &o.commands {
        match *c {
            PathCommand::MoveTo(x, y) => {
                delta(x, y, &mut out);
                out.push(21);
                start = (x, y);
                cur = (x, y);
            }
            PathCommand::LineTo(x, y) => {
                delta(x, y, &mut out);
                out.push(5);
                cur = (x, y);
            }
            PathCommand::QuadTo(x1, y1, x, y) => {
                let c1 = (cur.0 + 2.0 / 3.0 * (x1 - cur.0), cur.1 + 2.0 / 3.0 * (y1 - cur.1));
                let c2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
                delta(c1.0, c1.1, &mut out);
                delta(c2.0, c2.1, &mut out);
                delta(x, y, &mut out);
                out.push(8);
                cur = (x, y);
            }
            PathCommand::CurveTo(x1, y1, x2, y2, x, y) => {
                delta(x1, y1, &mut out);
                delta(x2, y2, &mut out);
                delta(x, y, &mut out);
                out.push(8);
                cur = (x, y);
            }
            PathCommand::Close => cur = start,
        }
    }
    out.push(14);
    out
}

fn private_bytes(cff: &Cff, p: &Private, strings: &mut Strings, with_subrs: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    copy_dict(cff, &p.dict, &[op::SUBRS], strings, &mut out)?;
    if with_subrs {
        let len = out.len() + 6;
        push_int5(len as i32, &mut out);
        push_op(op::SUBRS, &mut out);
    }
    Ok(out)
}

pub(crate) fn subset(font: &Font, cff: &Cff, opts: &SubsetOptions) -> Result<Subset> {
    let name_keyed_out = match opts.cff_output {
        CffOutput::CidKeyed => false,
        CffOutput::NameKeyed => {
            if cff.is_cid() {
                return Err(Error::Unsupported("name-keyed output from a CID-keyed CFF font"));
            }
            true
        }
    };
    let num_glyphs = font.glyph_count();
    // Font DICTs (or the one Private DICT) and their subroutine usage.
    let privates: Vec<&Private> = match &cff.keying {
        Keying::Name(p) => vec![p],
        Keying::Cid { fds, .. } => fds.iter().map(|f| &f.private).collect(),
    };
    let mut gused = vec![false; cff.gsubrs.len()];
    let mut lused: Vec<Vec<bool>> = privates.iter().map(|p| vec![false; p.subrs.len()]).collect();

    // Closure over accent components, recording subroutine use.
    let mut kept: BTreeSet<u16> = opts.glyphs.iter().copied().collect();
    kept.insert(0);
    let mut work: Vec<u16> = kept.iter().copied().collect();
    let mut infos = std::collections::BTreeMap::new();
    while let Some(g) = work.pop() {
        let fd = cff.fd_index(g)? as usize;
        let local = lused
            .get_mut(fd)
            .ok_or(Error::Malformed("FDSelect names a Font DICT that does not exist"))?;
        let outcome = charstring::interpret(
            cff,
            g,
            Run {
                builder: &mut Null,
                usage: Some(SubrUsage { global: &mut gused, local }),
                flatten: None,
                dx: 0.0,
                dy: 0.0,
            },
        )?;
        // Name-keyed output keeps `seac` and so needs its parts; CID-keyed
        // output draws accented glyphs in full (see below).
        if let (Some(seac), true) = (outcome.seac, name_keyed_out) {
            let (b, a) = charstring::seac_glyphs(cff, &seac)?;
            for c in [b, a] {
                if c >= num_glyphs {
                    return Err(Error::Malformed("an accent glyph is beyond the font"));
                }
                if kept.insert(c) {
                    work.push(c);
                }
            }
        }
        infos.insert(g, outcome);
    }
    let kept: Vec<u16> = kept.into_iter().collect();
    let mut map = GlyphMap::default();
    for (i, &g) in kept.iter().enumerate() {
        map.insert(g, i as u16);
    }

    // CharStrings.
    let mut charstrings = Vec::with_capacity(kept.len());
    let mut total = 0usize;
    for &g in &kept {
        let info = infos.get(&g).ok_or(Error::Malformed("glyph analysis is missing"))?;
        let cs = if info.seac.is_some() && !name_keyed_out {
            // No glyph names in CID-keyed output: draw the composed glyph.
            let mut o = Outline::new();
            charstring::outline(cff, g, &mut o)?;
            encode_outline(&o, info.width)
        } else if opts.desubroutinize {
            charstring::flatten(cff, g)?
        } else {
            cff.charstrings.get(g as usize)?.to_vec()
        };
        total += cs.len();
        if total > MAX_OUTPUT {
            return Err(Error::Limit("the subset CharStrings are larger than 256 MB"));
        }
        charstrings.push(cs);
    }

    // Subroutines: unused ones become a single `return`.
    let keep_subrs = !opts.desubroutinize;
    let prune = |index: &crate::cff::index::Index, used: &[bool]| -> Result<Vec<Vec<u8>>> {
        (0..index.len())
            .map(|i| {
                if used.get(i).copied().unwrap_or(false) {
                    index.get(i).map(|s| s.to_vec())
                } else {
                    Ok(vec![11])
                }
            })
            .collect()
    };
    let gsubrs: Vec<Vec<u8>> = if keep_subrs { prune(&cff.gsubrs, &gused)? } else { Vec::new() };

    // Font DICTs used, in order, and the new FDSelect.
    let old_fds: Vec<u8> = kept.iter().map(|&g| cff.fd_index(g)).collect::<Result<_>>()?;
    let used_fds: Vec<u8> = old_fds.iter().copied().collect::<BTreeSet<u8>>().into_iter().collect();
    let new_fd = |old: u8| used_fds.iter().position(|&f| f == old).unwrap_or(0) as u8;

    let mut strings = Strings::default();
    let charset_table = cff.charset_table();

    // charset
    let ids: Vec<u16> = if name_keyed_out {
        let t = charset_table?;
        kept.iter()
            .map(|&g| strings.remap(cff, *t.get(g as usize).unwrap_or(&0) as i64))
            .collect::<Result<_>>()?
    } else if opts.keep_glyph_ids {
        kept.clone()
    } else {
        (0..kept.len() as u16).collect()
    };
    let charset = encode_charset(&ids);

    // FDSelect (format 3).
    let mut fdselect = vec![3u8];
    let mut ranges: Vec<(u16, u8)> = Vec::new();
    for (i, &f) in old_fds.iter().enumerate() {
        let nf = new_fd(f);
        if ranges.last().is_none_or(|r| r.1 != nf) {
            ranges.push((i as u16, nf));
        }
    }
    fdselect.extend_from_slice(&(ranges.len() as u16).to_be_bytes());
    for (first, fd) in &ranges {
        fdselect.extend_from_slice(&first.to_be_bytes());
        fdselect.push(*fd);
    }
    fdselect.extend_from_slice(&(kept.len() as u16).to_be_bytes());

    // Private DICTs and local subroutines for each output Font DICT.
    let out_privates: Vec<(Vec<u8>, Vec<Vec<u8>>)> = used_fds
        .iter()
        .map(|&f| {
            let p = privates[f as usize];
            let subrs = if keep_subrs {
                prune(&p.subrs, &lused[f as usize])?
            } else {
                Vec::new()
            };
            let bytes = private_bytes(cff, p, &mut strings, !subrs.is_empty())?;
            Ok((bytes, subrs))
        })
        .collect::<Result<_>>()?;

    // Top DICT entries copied from the source.
    let skip_top = [
        op::ROS,
        op::CHAR_STRINGS,
        op::CHARSET,
        op::ENCODING,
        op::PRIVATE,
        op::FD_ARRAY,
        op::FD_SELECT,
        op::CID_COUNT,
        op::UID_BASE,
        op::UNIQUE_ID,
        op::XUID,
    ];
    let mut top_fixed = Vec::new();
    let mut registry = (0u16, 0u16);
    if !name_keyed_out {
        registry = (strings.add(b"Adobe")?, strings.add(b"Identity")?);
    }
    copy_dict(cff, &cff.top, &skip_top, &mut strings, &mut top_fixed)?;

    // Font DICT bodies (without the Private entry).
    let fd_bodies: Vec<Vec<u8>> = if name_keyed_out {
        Vec::new()
    } else {
        match &cff.keying {
            Keying::Cid { fds, .. } => used_fds
                .iter()
                .map(|&f| {
                    let mut b = Vec::new();
                    copy_dict(cff, &fds[f as usize].dict, &[op::PRIVATE], &mut strings, &mut b)?;
                    Ok(b)
                })
                .collect::<Result<_>>()?,
            Keying::Name(_) => {
                let mut b = Vec::new();
                let fname = strings.add(cff.name)?;
                push_int(fname as i32, &mut b);
                push_op(op::FONT_NAME, &mut b);
                vec![b]
            }
        }
    };

    // Layout: header, Name, Top DICT, String, Global Subrs, charset,
    // FDSelect, CharStrings, FDArray, Private DICTs with Subrs.
    let max_cid = ids.iter().copied().max().unwrap_or(0) as i32;
    let build_top = |cs_off: usize, charset_off: usize, fdsel_off: usize, fda_off: usize, priv_size: usize, priv_off: usize| {
        let mut t = Vec::new();
        if !name_keyed_out {
            push_int(registry.0 as i32, &mut t);
            push_int(registry.1 as i32, &mut t);
            push_int(0, &mut t);
            push_op(op::ROS, &mut t);
        }
        t.extend_from_slice(&top_fixed);
        push_int5(charset_off as i32, &mut t);
        push_op(op::CHARSET, &mut t);
        push_int5(cs_off as i32, &mut t);
        push_op(op::CHAR_STRINGS, &mut t);
        if name_keyed_out {
            push_int5(priv_size as i32, &mut t);
            push_int5(priv_off as i32, &mut t);
            push_op(op::PRIVATE, &mut t);
        } else {
            push_int(max_cid + 1, &mut t);
            push_op(op::CID_COUNT, &mut t);
            push_int5(fdsel_off as i32, &mut t);
            push_op(op::FD_SELECT, &mut t);
            push_int5(fda_off as i32, &mut t);
            push_op(op::FD_ARRAY, &mut t);
        }
        t
    };
    let top_len = build_top(0, 0, 0, 0, 0, 0).len();
    let mut out = vec![1u8, 0, 4, 4];
    write_index(&[cff.name], &mut out)?;
    let top_index_len = index_size(&[vec![0u8; top_len]]);
    let strings_len = index_size(&strings.items);
    let gsubrs_len = index_size(&gsubrs);
    let charset_off = out.len() + top_index_len + strings_len + gsubrs_len;
    let fdsel_off = charset_off + charset.len();
    let cs_off = if name_keyed_out { fdsel_off } else { fdsel_off + fdselect.len() };
    let cs_len = index_size(&charstrings);
    let fda_off = cs_off + cs_len;
    // FDArray entries hold 5-byte Private size and offset: 11 bytes each.
    let fd_entries_len: Vec<usize> = fd_bodies.iter().map(|b| b.len() + 11).collect();
    let fda_len = if name_keyed_out {
        0
    } else {
        index_size(&fd_entries_len.iter().map(|&l| vec![0u8; l]).collect::<Vec<_>>())
    };
    let mut priv_off = fda_off + fda_len;
    let mut priv_positions = Vec::new();
    for (bytes, subrs) in &out_privates {
        priv_positions.push(priv_off);
        priv_off += bytes.len() + if subrs.is_empty() { 0 } else { index_size(subrs) };
    }
    let first_priv = priv_positions.first().copied().unwrap_or(0);
    let first_priv_size = out_privates.first().map_or(0, |p| p.0.len());
    let top = build_top(cs_off, charset_off, fdsel_off, fda_off, first_priv_size, first_priv);
    write_index(&[top], &mut out)?;
    write_index(&strings.items, &mut out)?;
    write_index(&gsubrs, &mut out)?;
    debug_assert_eq!(out.len(), charset_off);
    out.extend_from_slice(&charset);
    if !name_keyed_out {
        out.extend_from_slice(&fdselect);
    }
    write_index(&charstrings, &mut out)?;
    if !name_keyed_out {
        let entries: Vec<Vec<u8>> = fd_bodies
            .iter()
            .zip(&out_privates)
            .zip(&priv_positions)
            .map(|((body, (pbytes, _)), &pos)| {
                let mut e = body.clone();
                push_int5(pbytes.len() as i32, &mut e);
                push_int5(pos as i32, &mut e);
                push_op(op::PRIVATE, &mut e);
                e
            })
            .collect();
        write_index(&entries, &mut out)?;
    }
    for (bytes, subrs) in &out_privates {
        out.extend_from_slice(bytes);
        if !subrs.is_empty() {
            write_index(subrs, &mut out)?;
        }
    }
    if out.len() != priv_off {
        return Err(Error::Malformed("internal CFF layout mismatch"));
    }

    // The OpenType wrapper.
    let originals: Vec<Option<u16>> = kept.iter().map(|&g| Some(g)).collect();
    let (hmtx, num_hmetrics) = build_hmtx(font, &originals);
    let need = |t: &[u8; 4]| font.table(Tag::new(t)).ok_or(Error::MissingTable(*t));
    let head = need(b"head")?.to_vec();
    let mut hhea = need(b"hhea")?.to_vec();
    set_u16(&mut hhea, 34, num_hmetrics);
    let mut maxp = vec![0, 0, 0x50, 0];
    maxp.extend_from_slice(&(kept.len() as u16).to_be_bytes());
    let mut tables = vec![
        (Tag::new(b"CFF "), out.clone()),
        (Tag::new(b"head"), head),
        (Tag::new(b"hhea"), hhea),
        (Tag::new(b"maxp"), maxp),
        (Tag::new(b"hmtx"), hmtx),
    ];
    tables.extend(common_tables(font, &map, opts.keep_kern)?);
    let otf = build_sfnt(0x4F54_544F, tables)?;
    Ok(Subset {
        font: otf,
        cff: Some(out),
        glyph_map: map,
        keep_glyph_ids: opts.keep_glyph_ids,
    })
}

/// Encodes a charset (ids for glyphs 1..) in format 0 or 2, whichever is
/// smaller.
fn encode_charset(ids: &[u16]) -> Vec<u8> {
    let rest = ids.get(1..).unwrap_or(&[]);
    let mut ranges: Vec<(u16, u16)> = Vec::new();
    for &id in rest {
        if let Some(r) = ranges.last_mut() {
            if r.0 as u32 + r.1 as u32 + 1 == id as u32 && r.1 < 0xFFFF {
                r.1 += 1;
                continue;
            }
        }
        ranges.push((id, 0));
    }
    if 1 + ranges.len() * 4 < 1 + rest.len() * 2 {
        let mut out = vec![2u8];
        for (first, left) in ranges {
            out.extend_from_slice(&first.to_be_bytes());
            out.extend_from_slice(&left.to_be_bytes());
        }
        out
    } else {
        let mut out = vec![0u8];
        for &id in rest {
            out.extend_from_slice(&id.to_be_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charset_forms() {
        let ids: Vec<u16> = (0..100).collect();
        let c = encode_charset(&ids);
        assert_eq!(c, vec![2, 0, 1, 0, 98]);
        let c = encode_charset(&[0, 5, 9]);
        assert_eq!(c, vec![0, 0, 5, 0, 9]);
        assert_eq!(encode_charset(&[0]), vec![0]);
    }

    #[test]
    fn numbers() {
        use crate::cff::charstring::tests::tiny_cff;
        for v in [
            0.0, 1.0, -1.0, 107.0, 108.0, -108.0, 1131.0, -1131.0, 1132.0, -2000.0, 32767.0, 0.5, -0.25, 40000.0, -50000.0,
        ] {
            let mut g = Vec::new();
            cs_number(v, &mut g);
            cs_number(-v, &mut g);
            g.push(21);
            g.push(14);
            let data = tiny_cff(&[vec![14], g], &[], &[]);
            let cff = Cff::parse(&data).unwrap();
            let mut o = Outline::new();
            charstring::outline(&cff, 1, &mut o).unwrap();
            assert_eq!(o.commands[0], PathCommand::MoveTo(v as f32, -v as f32), "value {v}");
        }
    }

    #[test]
    fn re_encoded_outline_round_trips() {
        use crate::cff::charstring::tests::tiny_cff;
        let mut src = Outline::new();
        src.commands = vec![
            PathCommand::MoveTo(10.0, 20.0),
            PathCommand::LineTo(300.5, 20.0),
            PathCommand::QuadTo(300.0, 400.0, 150.0, 400.0),
            PathCommand::CurveTo(100.0, 400.0, 10.0, 300.0, 10.0, 20.0),
            PathCommand::Close,
            PathCommand::MoveTo(-5.0, -5.0),
            PathCommand::LineTo(-5.0, 5.0),
            PathCommand::Close,
        ];
        let g = encode_outline(&src, Some(512.0));
        let data = tiny_cff(&[vec![14], g], &[], &[]);
        let cff = Cff::parse(&data).unwrap();
        let mut o = Outline::new();
        let r = charstring::outline(&cff, 1, &mut o).unwrap();
        assert_eq!(r.width, Some(512.0));
        assert_eq!(o.commands.len(), src.commands.len());
        match (o.commands[2], o.commands[0]) {
            (PathCommand::CurveTo(_, _, _, _, x, y), PathCommand::MoveTo(..)) => {
                assert_eq!((x, y), (150.0, 400.0))
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(o.commands[5], PathCommand::MoveTo(-5.0, -5.0));
    }
}
