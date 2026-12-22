//! In-place readers for the shared OpenType layout structures: Coverage,
//! ClassDef, `GDEF`, and the lookup list of `GSUB`/`GPOS`.
//!
//! Every read is bounds-checked; damaged data reads as "not covered",
//! class 0 or "no lookup", never as an error that stops shaping.

use super::buffer::props;
use crate::reader::{u16_at, u32_at};

/// Reads a `u16` or 0 when out of range.
pub(crate) fn u16_or0(d: &[u8], off: usize) -> u16 {
    u16_at(d, off).unwrap_or(0)
}

/// Reads an `i16` or 0.
pub(crate) fn i16_or0(d: &[u8], off: usize) -> i16 {
    u16_or0(d, off) as i16
}

/// The sub-table at a 16-bit offset stored at `at`, relative to `d`.
/// `None` for a null offset or one past the end.
pub(crate) fn offset16(d: &[u8], at: usize) -> Option<&[u8]> {
    let off = u16_at(d, at).ok()? as usize;
    if off == 0 {
        return None;
    }
    d.get(off..)
}

/// Like `offset16` for a 32-bit offset.
pub(crate) fn offset32(d: &[u8], at: usize) -> Option<&[u8]> {
    let off = u32_at(d, at).ok()? as usize;
    if off == 0 {
        return None;
    }
    d.get(off..)
}

/// Coverage index of a glyph (formats 1 and 2).
pub(crate) fn coverage(d: &[u8], glyph: u16) -> Option<u16> {
    let format = u16_at(d, 0).ok()?;
    let count = u16_at(d, 2).ok()? as usize;
    match format {
        1 => {
            // Sorted glyph array; a count larger than the data reads only what is there.
            let (mut lo, mut hi) = (0usize, count.min(d.len().saturating_sub(4) / 2));
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = u16_at(d, 4 + mid * 2).ok()?;
                match g.cmp(&glyph) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => return u16::try_from(mid).ok(),
                }
            }
            None
        }
        2 => {
            // Sorted ranges: start, end, start coverage index.
            let (mut lo, mut hi) = (0usize, count.min(d.len().saturating_sub(4) / 6));
            while lo < hi {
                let mid = (lo + hi) / 2;
                let base = 4 + mid * 6;
                let start = u16_at(d, base).ok()?;
                let end = u16_at(d, base + 2).ok()?;
                if glyph < start {
                    hi = mid;
                } else if glyph > end {
                    lo = mid + 1;
                } else {
                    let first = u16_at(d, base + 4).ok()?;
                    return first.checked_add(glyph - start);
                }
            }
            None
        }
        _ => None,
    }
}

/// Class of a glyph in a ClassDef (formats 1 and 2); 0 when not listed.
pub(crate) fn class_of(d: &[u8], glyph: u16) -> u16 {
    let format = u16_or0(d, 0);
    match format {
        1 => {
            let start = u16_or0(d, 2);
            let count = u16_or0(d, 4);
            if glyph < start || glyph - start >= count {
                return 0;
            }
            u16_or0(d, 6 + (glyph - start) as usize * 2)
        }
        2 => {
            let count = u16_or0(d, 2) as usize;
            let (mut lo, mut hi) = (0usize, count.min(d.len().saturating_sub(4) / 6));
            while lo < hi {
                let mid = (lo + hi) / 2;
                let base = 4 + mid * 6;
                let (Ok(start), Ok(end)) = (u16_at(d, base), u16_at(d, base + 2)) else {
                    return 0;
                };
                if glyph < start {
                    hi = mid;
                } else if glyph > end {
                    lo = mid + 1;
                } else {
                    return u16_or0(d, base + 4);
                }
            }
            0
        }
        _ => 0,
    }
}

/// The parts of `GDEF` shaping uses. Ligature carets are not needed.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Gdef<'a> {
    glyph_class: Option<&'a [u8]>,
    mark_attach: Option<&'a [u8]>,
    mark_sets: Option<&'a [u8]>,
}

impl<'a> Gdef<'a> {
    pub fn parse(d: Option<&'a [u8]>) -> Gdef<'a> {
        let Some(d) = d else { return Gdef::default() };
        let minor = u16_or0(d, 2);
        Gdef {
            glyph_class: offset16(d, 4),
            mark_attach: offset16(d, 10),
            mark_sets: if minor >= 2 { offset16(d, 12) } else { None },
        }
    }

    pub fn has_glyph_classes(&self) -> bool {
        self.glyph_class.is_some()
    }

    /// Glyph properties: class bits and the mark attachment class in the
    /// high byte.
    pub fn glyph_props(&self, glyph: u16) -> u16 {
        let class = self.glyph_class.map_or(0, |c| class_of(c, glyph));
        match class {
            1 => props::BASE_GLYPH,
            2 => props::LIGATURE,
            3 => {
                let attach = self.mark_attach.map_or(0, |c| class_of(c, glyph)) & 0xff;
                props::MARK | (attach << 8)
            }
            _ => 0,
        }
    }

    /// Whether mark filtering set `set` holds `glyph`.
    pub fn mark_set_covers(&self, set: u16, glyph: u16) -> bool {
        let Some(d) = self.mark_sets else { return false };
        if u16_or0(d, 0) != 1 || set >= u16_or0(d, 2) {
            return false;
        }
        offset32(d, 4 + set as usize * 4).is_some_and(|c| coverage(c, glyph).is_some())
    }
}

/// One lookup: its type, flags and subtables (extensions resolved).
#[derive(Clone, Debug)]
pub(crate) struct LookupData<'a> {
    /// Lookup type of the first subtable after resolving extensions.
    pub kind: u16,
    /// Lookup flags with the mark filtering set in the high 16 bits.
    pub props: u32,
    /// (type, data) of each subtable.
    pub subtables: Vec<(u16, &'a [u8])>,
}

/// Lookup flag bits.
pub(crate) mod flag {
    pub const RIGHT_TO_LEFT: u32 = 0x0001;
    pub const IGNORE_FLAGS: u32 = 0x000E;
    pub const USE_MARK_FILTERING_SET: u32 = 0x0010;
    pub const MARK_ATTACHMENT_TYPE: u32 = 0xFF00;
}

/// The lookups of a `GSUB` or `GPOS` table, read once per shaping call.
#[derive(Clone, Debug, Default)]
pub(crate) struct LookupList<'a> {
    pub lookups: Vec<LookupData<'a>>,
}

impl<'a> LookupList<'a> {
    /// Reads the lookup list. `extension` is 7 for `GSUB` and 9 for `GPOS`.
    pub fn parse(table: Option<&'a [u8]>, extension: u16) -> LookupList<'a> {
        let mut out = LookupList::default();
        let Some(t) = table else { return out };
        let Some(list) = offset16(t, 8) else { return out };
        let count = u16_or0(list, 0) as usize;
        for i in 0..count {
            let lk = match offset16(list, 2 + i * 2) {
                Some(lk) => lk,
                None => {
                    out.lookups.push(LookupData {
                        kind: 0,
                        props: 0,
                        subtables: Vec::new(),
                    });
                    continue;
                }
            };
            let kind = u16_or0(lk, 0);
            let flag = u16_or0(lk, 2) as u32;
            let n = u16_or0(lk, 4) as usize;
            let mut subtables = Vec::with_capacity(n.min(64));
            for s in 0..n {
                let Some(sub) = offset16(lk, 6 + s * 2) else { continue };
                if kind == extension {
                    if u16_or0(sub, 0) != 1 {
                        continue;
                    }
                    let ext_kind = u16_or0(sub, 2);
                    if ext_kind == extension {
                        continue;
                    }
                    if let Some(d) = offset32(sub, 4) {
                        subtables.push((ext_kind, d));
                    }
                } else {
                    subtables.push((kind, sub));
                }
            }
            let mut props = flag;
            if flag & flag::USE_MARK_FILTERING_SET != 0 {
                props |= (u16_or0(lk, 6 + n * 2) as u32) << 16;
            }
            let kind = if kind == extension {
                subtables.first().map_or(0, |s| s.0)
            } else {
                kind
            };
            out.lookups.push(LookupData { kind, props, subtables });
        }
        out
    }

    pub fn get(&self, i: u16) -> Option<&LookupData<'a>> {
        self.lookups.get(i as usize)
    }
}

/// The script list, feature list and language systems, located in place.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FeatureSource<'a> {
    table: Option<&'a [u8]>,
}

/// A chosen language system: the feature indexes it enables.
#[derive(Clone, Debug, Default)]
pub(crate) struct LangSysChoice {
    /// The script tag chosen in the font (for example `dev2`).
    pub script_tag: [u8; 4],
    /// Whether any script was found.
    pub found: bool,
    pub required: Option<u16>,
    pub features: Vec<u16>,
}

impl<'a> FeatureSource<'a> {
    pub fn new(table: Option<&'a [u8]>) -> Self {
        FeatureSource { table }
    }

    pub fn has_data(&self) -> bool {
        self.table.is_some_and(|t| t.len() >= 10)
    }

    /// Picks the first script of `candidates` the font has (then `DFLT`,
    /// `dflt`, `latn`), and the language system for `lang` or the default.
    pub fn select(&self, candidates: &[[u8; 4]], lang: &[[u8; 4]]) -> LangSysChoice {
        let mut choice = LangSysChoice::default();
        let Some(t) = self.table else { return choice };
        let Some(list) = offset16(t, 4) else { return choice };
        let count = u16_or0(list, 0) as usize;
        let find = |tag: &[u8; 4]| -> Option<&'a [u8]> {
            for i in 0..count {
                let rec = 2 + i * 6;
                if list.get(rec..rec + 4) == Some(&tag[..]) {
                    return offset16(list, rec + 4);
                }
            }
            None
        };
        let mut script = None;
        for tag in candidates.iter().chain([b"DFLT", b"dflt", b"latn"]) {
            if let Some(s) = find(tag) {
                script = Some((*tag, s));
                break;
            }
        }
        let Some((tag, s)) = script else { return choice };
        choice.script_tag = tag;
        choice.found = true;
        let mut langsys = None;
        let n = u16_or0(s, 2) as usize;
        'outer: for want in lang {
            for i in 0..n {
                let rec = 4 + i * 6;
                if s.get(rec..rec + 4) == Some(&want[..]) {
                    langsys = offset16(s, rec + 4);
                    break 'outer;
                }
            }
        }
        let langsys = langsys.or_else(|| offset16(s, 0));
        let Some(ls) = langsys else { return choice };
        let req = u16_or0(ls, 2);
        choice.required = if req == 0xFFFF { None } else { Some(req) };
        let fc = u16_or0(ls, 4) as usize;
        for i in 0..fc {
            if let Ok(f) = u16_at(ls, 6 + i * 2) {
                choice.features.push(f);
            }
        }
        choice
    }

    /// Tag and lookup indexes of feature `index`.
    pub fn feature(&self, index: u16) -> Option<([u8; 4], Vec<u16>)> {
        let t = self.table?;
        let list = offset16(t, 6)?;
        if index >= u16_or0(list, 0) {
            return None;
        }
        let rec = 2 + index as usize * 6;
        let tag: [u8; 4] = list.get(rec..rec + 4)?.try_into().ok()?;
        let f = offset16(list, rec + 4)?;
        let n = u16_or0(f, 2) as usize;
        let mut lookups = Vec::with_capacity(n.min(256));
        for i in 0..n {
            if let Ok(l) = u16_at(f, 4 + i * 2) {
                lookups.push(l);
            }
        }
        Some((tag, lookups))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    #[test]
    fn coverage_and_classes() {
        let c1 = be(&[1, 3, 5, 9, 20]);
        assert_eq!(coverage(&c1, 5), Some(0));
        assert_eq!(coverage(&c1, 20), Some(2));
        assert_eq!(coverage(&c1, 6), None);
        let c2 = be(&[2, 2, 10, 12, 0, 20, 20, 3]);
        assert_eq!(coverage(&c2, 11), Some(1));
        assert_eq!(coverage(&c2, 20), Some(3));
        assert_eq!(coverage(&c2, 13), None);
        assert_eq!(coverage(&[0, 3], 1), None);
        // Truncated: never panics.
        for cut in 0..c2.len() {
            let _ = coverage(&c2[..cut], 11);
        }
        // Huge declared counts read only what is there.
        assert_eq!(coverage(&be(&[1, 0xFFFF, 5]), 5), Some(0));
        let k1 = be(&[1, 10, 3, 1, 2, 3]);
        assert_eq!(class_of(&k1, 11), 2);
        assert_eq!(class_of(&k1, 13), 0);
        assert_eq!(class_of(&k1, 9), 0);
        let k2 = be(&[2, 2, 5, 6, 7, 30, 40, 1]);
        assert_eq!(class_of(&k2, 6), 7);
        assert_eq!(class_of(&k2, 35), 1);
        assert_eq!(class_of(&k2, 41), 0);
        for cut in 0..k2.len() {
            let _ = class_of(&k2[..cut], 35);
        }
    }

    #[test]
    fn gdef() {
        // version 1.2, glyph class def at 14, attach list 0, lig caret 0,
        // mark attach class def at 26, mark glyph sets at 36.
        let mut d = be(&[1, 2, 14, 0, 0, 26, 36]);
        d.extend(be(&[1, 1, 3, 1, 3, 3])); // glyphs 1..3: base, mark, mark
        d.extend(be(&[1, 2, 2, 5, 6])); // glyph 2 attach class 5, glyph 3 class 6
        assert_eq!(d.len(), 36);
        d.extend(be(&[1, 1, 0, 8])); // one set at offset 8
        d.extend(be(&[1, 1, 3]));
        let g = Gdef::parse(Some(&d));
        assert!(g.has_glyph_classes());
        assert_eq!(g.glyph_props(1), props::BASE_GLYPH);
        assert_eq!(g.glyph_props(2), props::MARK | (5 << 8));
        assert_eq!(g.glyph_props(9), 0);
        assert!(g.mark_set_covers(0, 3));
        assert!(!g.mark_set_covers(0, 2));
        assert!(!g.mark_set_covers(1, 3));
        for cut in 0..d.len() {
            let g = Gdef::parse(Some(&d[..cut]));
            let _ = (g.glyph_props(2), g.mark_set_covers(0, 3));
        }
    }
}
