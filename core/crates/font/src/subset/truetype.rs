//! TrueType (`glyf`) subsetting.

use super::{build_hmtx, common_tables, GlyphMap, Hinting, Subset, SubsetOptions};
use crate::error::{Error, Result};
use crate::font::Font;
use crate::glyf::{strip_instructions, Components, Glyf};
use crate::reader::u16_at;
use crate::sfnt::Tag;
use crate::writer::{build_sfnt, set_u16, MAX_OUTPUT};
use std::collections::BTreeSet;

/// The requested glyphs plus `.notdef` and every composite component.
pub(crate) fn closure(gl: &Glyf, num_glyphs: u16, glyphs: &[u16]) -> Result<BTreeSet<u16>> {
    let mut set: BTreeSet<u16> = glyphs.iter().copied().collect();
    set.insert(0);
    let mut work: Vec<u16> = set.iter().copied().collect();
    while let Some(g) = work.pop() {
        let data = gl.glyph_data(g)?;
        if data.len() < 10 || (u16_at(data, 0)? as i16) >= 0 {
            continue;
        }
        for c in Components::new(data)? {
            let c = c?;
            if c.glyph >= num_glyphs {
                return Err(Error::Malformed("a composite glyph refers to a glyph that does not exist"));
            }
            if set.insert(c.glyph) {
                work.push(c.glyph);
            }
        }
    }
    Ok(set)
}

pub(crate) fn subset(font: &Font, gl: &Glyf, opts: &SubsetOptions) -> Result<Subset> {
    let kept = closure(gl, font.glyph_count(), &opts.glyphs)?;
    let mut map = GlyphMap::default();
    let max = kept.iter().next_back().copied().unwrap_or(0);
    // `originals[new]` is the original glyph placed at `new`, if any.
    let originals: Vec<Option<u16>> = if opts.keep_glyph_ids {
        for &g in &kept {
            map.insert(g, g);
        }
        (0..=max).map(|g| if kept.contains(&g) { Some(g) } else { None }).collect()
    } else {
        for (i, &g) in kept.iter().enumerate() {
            map.insert(g, i as u16);
        }
        kept.iter().map(|&g| Some(g)).collect()
    };

    // glyf and loca
    let mut glyf = Vec::new();
    let mut offsets = Vec::with_capacity(originals.len() + 1);
    for orig in &originals {
        offsets.push(glyf.len());
        let Some(g) = *orig else { continue };
        let data = gl.glyph_data(g)?;
        if data.is_empty() {
            continue;
        }
        let mut d = if opts.hinting == Hinting::Drop {
            strip_instructions(data)?
        } else {
            data.to_vec()
        };
        if (u16_at(&d, 0)? as i16) < 0 && !opts.keep_glyph_ids {
            let comps: Vec<_> = Components::new(&d)?.collect::<Result<Vec<_>>>()?;
            for c in comps {
                let n = map.new_id(c.glyph).ok_or(Error::Malformed("a composite component was not kept"))?;
                set_u16(&mut d, c.glyph_pos, n);
            }
        }
        glyf.extend_from_slice(&d);
        if glyf.len() % 2 == 1 {
            glyf.push(0);
        }
        if glyf.len() > MAX_OUTPUT {
            return Err(Error::Limit("the subset glyph data is larger than 256 MB"));
        }
    }
    offsets.push(glyf.len());
    let short = glyf.len() / 2 <= 0xFFFF;
    let mut loca = Vec::with_capacity(offsets.len() * if short { 2 } else { 4 });
    for o in offsets {
        if short {
            loca.extend_from_slice(&((o / 2) as u16).to_be_bytes());
        } else {
            loca.extend_from_slice(&(o as u32).to_be_bytes());
        }
    }
    let num_glyphs = originals.len() as u16;

    let (hmtx, num_hmetrics) = build_hmtx(font, &originals);
    let need = |t: &[u8; 4]| font.table(Tag::new(t)).ok_or(Error::MissingTable(*t));
    let mut head = need(b"head")?.to_vec();
    set_u16(&mut head, 50, if short { 0 } else { 1 });
    let mut hhea = need(b"hhea")?.to_vec();
    set_u16(&mut hhea, 34, num_hmetrics);
    let mut maxp = need(b"maxp")?.to_vec();
    set_u16(&mut maxp, 4, num_glyphs);
    if opts.hinting == Hinting::Drop && maxp.len() >= 32 {
        set_u16(&mut maxp, 14, 1); // maxZones
        for off in [16, 18, 20, 22, 24, 26] {
            set_u16(&mut maxp, off, 0);
        }
    }

    let mut tables = vec![
        (Tag::new(b"head"), head),
        (Tag::new(b"hhea"), hhea),
        (Tag::new(b"maxp"), maxp),
        (Tag::new(b"hmtx"), hmtx),
        (Tag::new(b"loca"), loca),
        (Tag::new(b"glyf"), glyf),
    ];
    if opts.hinting == Hinting::Keep {
        for t in [b"cvt ", b"fpgm", b"prep", b"gasp"] {
            if let Some(d) = font.table(Tag::new(t)) {
                tables.push((Tag::new(t), d.to_vec()));
            }
        }
    } else if let Some(d) = font.table(Tag::new(b"gasp")) {
        tables.push((Tag::new(b"gasp"), d.to_vec()));
    }
    tables.extend(common_tables(font, &map, opts.keep_kern)?);
    let out = build_sfnt(0x0001_0000, tables)?;
    Ok(Subset {
        font: out,
        cff: None,
        glyph_map: map,
        keep_glyph_ids: opts.keep_glyph_ids,
    })
}
