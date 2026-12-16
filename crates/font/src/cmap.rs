//! The `cmap` table: character to glyph mapping.

use crate::error::{Error, Result};
use crate::reader::{u16_at, u32_at, Reader};
use crate::tables::{decode_mac_roman, mac_roman_from_char};

/// What kind of characters a cmap subtable maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmapKind {
    /// Unicode code points.
    Unicode,
    /// A Windows symbol cmap: codes are usually in U+F020..U+F0FF.
    Symbol,
    /// Mac Roman single-byte codes (mapped to Unicode by this crate).
    MacRoman,
}

/// The chosen character map subtable.
#[derive(Clone, Copy, Debug)]
pub struct Cmap<'a> {
    sub: &'a [u8],
    format: u16,
    kind: CmapKind,
    platform: u16,
    encoding: u16,
    num_glyphs: u16,
}

fn format_ok(sub: &[u8], format: u16) -> bool {
    match format {
        0 => sub.len() >= 262,
        4 => u16_at(sub, 6).is_ok_and(|x2| sub.len() >= 16 + 4 * x2 as usize && x2 % 2 == 0),
        6 => u16_at(sub, 8).is_ok_and(|n| sub.len() >= 10 + 2 * n as usize),
        12 | 13 => u32_at(sub, 12).is_ok_and(|n| (sub.len() as u64) >= 16 + 12 * n as u64),
        _ => false,
    }
}

impl<'a> Cmap<'a> {
    /// Picks the best subtable from a `cmap` table. `None` when no usable
    /// subtable exists.
    pub(crate) fn parse(table: &'a [u8], num_glyphs: u16) -> Result<Option<Cmap<'a>>> {
        let mut r = Reader::new(table, "cmap table");
        let _version = r.u16()?;
        let n = r.u16()?;
        let mut best: Option<(u8, Cmap<'a>)> = None;
        for _ in 0..n {
            let platform = r.u16()?;
            let encoding = r.u16()?;
            let offset = r.u32()? as usize;
            let Some(sub) = table.get(offset..) else {
                continue;
            };
            let Ok(format) = u16_at(sub, 0) else { continue };
            if !format_ok(sub, format) {
                continue;
            }
            let full = matches!(format, 12 | 13);
            let (rank, kind) = match (platform, encoding) {
                (3, 10) | (0, 4) | (0, 6) if full => (0, CmapKind::Unicode),
                (0, _) if full => (1, CmapKind::Unicode),
                (3, 1) => (2, CmapKind::Unicode),
                (0, 0..=3) => (3, CmapKind::Unicode),
                (3, 0) => (4, CmapKind::Symbol),
                (1, 0) if !full => (5, CmapKind::MacRoman),
                _ => continue,
            };
            let c = Cmap {
                sub,
                format,
                kind,
                platform,
                encoding,
                num_glyphs,
            };
            if best.as_ref().is_none_or(|(b, _)| rank < *b) {
                best = Some((rank, c));
            }
        }
        Ok(best.map(|(_, c)| c))
    }

    /// The subtable format (0, 4, 6, 12 or 13).
    pub fn format(&self) -> u16 {
        self.format
    }

    /// What kind of codes the subtable maps.
    pub fn kind(&self) -> CmapKind {
        self.kind
    }

    /// Platform and encoding ids of the chosen subtable.
    pub fn platform_encoding(&self) -> (u16, u16) {
        (self.platform, self.encoding)
    }

    /// Whether this is a Windows symbol cmap.
    pub fn is_symbol(&self) -> bool {
        self.kind == CmapKind::Symbol
    }

    /// The glyph for a character, or `None` if it is not mapped (glyph 0
    /// and ids beyond the font also count as not mapped).
    pub fn glyph_index(&self, c: char) -> Option<u16> {
        let g = match self.kind {
            CmapKind::Unicode => self.lookup(c as u32),
            CmapKind::MacRoman => mac_roman_from_char(c).and_then(|b| self.lookup(b as u32)),
            CmapKind::Symbol => {
                let u = c as u32;
                self.lookup(u).or_else(|| if u <= 0xFF { self.lookup(0xF000 + u) } else { None })
            }
        }?;
        if g == 0 || g >= self.num_glyphs {
            None
        } else {
            Some(g)
        }
    }

    fn lookup(&self, c: u32) -> Option<u16> {
        let s = self.sub;
        match self.format {
            0 => {
                if c < 256 {
                    s.get(6 + c as usize).map(|&g| g as u16)
                } else {
                    None
                }
            }
            6 => {
                let first = u16_at(s, 6).ok()? as u32;
                let count = u16_at(s, 8).ok()? as u32;
                if c >= first && c < first + count {
                    u16_at(s, 10 + 2 * (c - first) as usize).ok()
                } else {
                    None
                }
            }
            4 => {
                if c > 0xFFFF {
                    return None;
                }
                let seg_count = (u16_at(s, 6).ok()? / 2) as usize;
                let ends = 14;
                let starts = ends + seg_count * 2 + 2;
                let deltas = starts + seg_count * 2;
                let ranges = deltas + seg_count * 2;
                // Binary search for the first segment whose end >= c.
                let (mut lo, mut hi) = (0usize, seg_count);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    if (u16_at(s, ends + mid * 2).ok()? as u32) < c {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                if lo >= seg_count {
                    return None;
                }
                let i = lo;
                let start = u16_at(s, starts + i * 2).ok()? as u32;
                if c < start {
                    return None;
                }
                let delta = u16_at(s, deltas + i * 2).ok()?;
                let ro_pos = ranges + i * 2;
                let ro = u16_at(s, ro_pos).ok()? as usize;
                if ro == 0 {
                    Some((c as u16).wrapping_add(delta))
                } else {
                    let addr = ro_pos + ro + 2 * (c - start) as usize;
                    let g = u16_at(s, addr).ok()?;
                    if g == 0 {
                        None
                    } else {
                        Some(g.wrapping_add(delta))
                    }
                }
            }
            12 | 13 => {
                let n = u32_at(s, 12).ok()? as usize;
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let base = 16 + mid * 12;
                    let start = u32_at(s, base).ok()?;
                    let end = u32_at(s, base + 4).ok()?;
                    if c < start {
                        hi = mid;
                    } else if c > end {
                        lo = mid + 1;
                    } else {
                        let g = u32_at(s, base + 8).ok()?;
                        let g = if self.format == 12 { g.checked_add(c - start)? } else { g };
                        return u16::try_from(g).ok();
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Calls `f(character, glyph)` for every mapping to a glyph other than
    /// 0 that is inside the font. Overlapping ranges in a damaged table are
    /// skipped, so the walk visits each code at most once.
    pub fn for_each(&self, mut f: impl FnMut(char, u16)) {
        let ng = self.num_glyphs;
        let kind = self.kind;
        let mut emit = |code: u32, g: u16| {
            if g == 0 || g >= ng {
                return;
            }
            let ch = match kind {
                CmapKind::MacRoman => {
                    if code > 0xFF {
                        return;
                    }
                    decode_mac_roman(&[code as u8]).chars().next()
                }
                _ => char::from_u32(code),
            };
            if let Some(ch) = ch {
                f(ch, g);
            }
        };
        let s = self.sub;
        match self.format {
            0 => {
                for c in 0..256u32 {
                    if let Some(&g) = s.get(6 + c as usize) {
                        emit(c, g as u16);
                    }
                }
            }
            6 => {
                let first = u16_at(s, 6).unwrap_or(0) as u32;
                let count = u16_at(s, 8).unwrap_or(0) as u32;
                for i in 0..count {
                    if let Ok(g) = u16_at(s, 10 + 2 * i as usize) {
                        emit(first + i, g);
                    }
                }
            }
            4 => {
                let seg_count = (u16_at(s, 6).unwrap_or(0) / 2) as usize;
                let mut next_allowed = 0u32;
                for i in 0..seg_count {
                    let (Ok(end), Ok(start)) = (u16_at(s, 14 + i * 2), u16_at(s, 16 + seg_count * 2 + i * 2)) else {
                        break;
                    };
                    let (start, end) = (start as u32, end as u32);
                    if start > end || start < next_allowed {
                        continue;
                    }
                    next_allowed = end + 1;
                    for c in start..=end {
                        if let Some(g) = self.lookup(c) {
                            emit(c, g);
                        }
                    }
                }
            }
            12 | 13 => {
                let n = u32_at(s, 12).unwrap_or(0) as usize;
                let mut next_allowed = 0u32;
                for i in 0..n {
                    let base = 16 + i * 12;
                    let (Ok(start), Ok(end), Ok(g0)) = (u32_at(s, base), u32_at(s, base + 4), u32_at(s, base + 8)) else {
                        break;
                    };
                    let end = end.min(0x10FFFF);
                    if start > end || start < next_allowed {
                        continue;
                    }
                    next_allowed = end + 1;
                    for c in start..=end {
                        let g = if self.format == 12 { g0.saturating_add(c - start) } else { g0 };
                        if g >= ng as u32 {
                            if self.format == 12 {
                                break;
                            }
                            continue;
                        }
                        emit(c, g as u16);
                    }
                }
            }
            _ => {}
        }
    }

    /// All mappings as `(character, glyph)` pairs, sorted by character.
    pub fn mappings(&self) -> Vec<(char, u16)> {
        let mut v = Vec::new();
        self.for_each(|c, g| v.push((c, g)));
        v.sort_unstable();
        v.dedup_by_key(|p| p.0);
        v
    }

    /// For each glyph id below the glyph count, the smallest character that
    /// maps to it (`None` if no character does). Useful for `ToUnicode`.
    pub fn reverse_map(&self) -> Vec<Option<char>> {
        let mut out = vec![None; self.num_glyphs as usize];
        self.for_each(|c, g| {
            if let Some(slot) = out.get_mut(g as usize) {
                if slot.is_none_or(|old| c < old) {
                    *slot = Some(c);
                }
            }
        });
        out
    }
}

/// Builds a `cmap` table with a (3,1) format 4 subtable and, when any
/// character is outside the BMP, a (3,10) format 12 subtable. `map` must be
/// sorted by character with no duplicates.
pub(crate) fn build_cmap(map: &[(char, u16)], symbol: bool) -> Result<Vec<u8>> {
    // Format 4 segments over BMP characters: runs of consecutive characters
    // with consecutive glyph ids use idDelta only.
    let bmp: Vec<(u32, u16)> = map
        .iter()
        .filter(|(c, _)| (*c as u32) < 0xFFFF)
        .map(|&(c, g)| (c as u32, g))
        .collect();
    let mut segs: Vec<(u32, u32, u16)> = Vec::new(); // start, end, first glyph
    for &(c, g) in &bmp {
        if let Some(last) = segs.last_mut() {
            if c == last.1 + 1 && g as u32 == last.2 as u32 + (c - last.0) {
                last.1 = c;
                continue;
            }
        }
        segs.push((c, c, g));
    }
    let seg_count = segs.len() + 1;
    if seg_count > 0x7FFF {
        return Err(Error::Limit("too many cmap segments"));
    }
    let mut f4 = Vec::new();
    let pow = if seg_count == 0 {
        1
    } else {
        1usize << (usize::BITS - 1 - seg_count.leading_zeros())
    };
    let search_range = (pow * 2) as u16;
    let entry_selector = pow.trailing_zeros() as u16;
    let range_shift = (seg_count * 2) as u16 - search_range;
    let len = 16 + seg_count * 8;
    for v in [
        4u16,
        len as u16,
        0,
        (seg_count * 2) as u16,
        search_range,
        entry_selector,
        range_shift,
    ] {
        f4.extend_from_slice(&v.to_be_bytes());
    }
    for s in &segs {
        f4.extend_from_slice(&(s.1 as u16).to_be_bytes());
    }
    f4.extend_from_slice(&0xFFFFu16.to_be_bytes());
    f4.extend_from_slice(&0u16.to_be_bytes());
    for s in &segs {
        f4.extend_from_slice(&(s.0 as u16).to_be_bytes());
    }
    f4.extend_from_slice(&0xFFFFu16.to_be_bytes());
    for s in &segs {
        f4.extend_from_slice(&s.2.wrapping_sub(s.0 as u16).to_be_bytes());
    }
    f4.extend_from_slice(&1u16.to_be_bytes());
    for _ in 0..seg_count {
        f4.extend_from_slice(&0u16.to_be_bytes());
    }
    if len > 0xFFFF {
        return Err(Error::Limit("cmap format 4 subtable too large"));
    }

    let need12 = !symbol && map.iter().any(|(c, _)| (*c as u32) > 0xFFFF);
    let mut f12 = Vec::new();
    if need12 {
        let mut groups: Vec<(u32, u32, u32)> = Vec::new();
        for &(c, g) in map {
            let c = c as u32;
            if let Some(last) = groups.last_mut() {
                if c == last.1 + 1 && g as u32 == last.2 + (c - last.0) {
                    last.1 = c;
                    continue;
                }
            }
            groups.push((c, c, g as u32));
        }
        f12.extend_from_slice(&12u16.to_be_bytes());
        f12.extend_from_slice(&0u16.to_be_bytes());
        f12.extend_from_slice(&((16 + groups.len() * 12) as u32).to_be_bytes());
        f12.extend_from_slice(&0u32.to_be_bytes());
        f12.extend_from_slice(&(groups.len() as u32).to_be_bytes());
        for (s, e, g) in groups {
            f12.extend_from_slice(&s.to_be_bytes());
            f12.extend_from_slice(&e.to_be_bytes());
            f12.extend_from_slice(&g.to_be_bytes());
        }
    }

    let n: u16 = if need12 { 2 } else { 1 };
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    let header = 4 + 8 * n as u32;
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&(if symbol { 0u16 } else { 1 }).to_be_bytes());
    out.extend_from_slice(&header.to_be_bytes());
    if need12 {
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&10u16.to_be_bytes());
        out.extend_from_slice(&(header + f4.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(&f4);
    out.extend_from_slice(&f12);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_and_read_back() {
        let map = vec![
            ('A', 3),
            ('B', 4),
            ('C', 5),
            ('a', 9),
            ('é', 2),
            ('\u{FFFE}', 7),
            ('😀', 6),
            ('😁', 8),
        ];
        let mut sorted = map.clone();
        sorted.sort();
        let t = build_cmap(&sorted, false).unwrap();
        let c = Cmap::parse(&t, 10).unwrap().unwrap();
        assert_eq!(c.format(), 12);
        for &(ch, g) in &map {
            assert_eq!(c.glyph_index(ch), Some(g), "{ch}");
        }
        assert_eq!(c.glyph_index('Z'), None);
        assert_eq!(c.mappings(), sorted);
        let rev = c.reverse_map();
        assert_eq!(rev[3], Some('A'));
        assert_eq!(rev[1], None);

        // Only the format 4 subtable when everything is in the BMP.
        let bmp: Vec<_> = sorted.iter().copied().filter(|(c, _)| (*c as u32) < 0xFFFF).collect();
        let t = build_cmap(&bmp, false).unwrap();
        let c = Cmap::parse(&t, 10).unwrap().unwrap();
        assert_eq!(c.format(), 4);
        assert_eq!(c.mappings(), bmp);
        // Glyph ids beyond the font count as unmapped.
        let c = Cmap::parse(&t, 4).unwrap().unwrap();
        assert_eq!(c.glyph_index('B'), None);
        assert_eq!(c.glyph_index('A'), Some(3));
    }

    fn table_with(platform: u16, encoding: u16, sub: &[u8]) -> Vec<u8> {
        let mut t = vec![0, 0, 0, 1];
        t.extend_from_slice(&platform.to_be_bytes());
        t.extend_from_slice(&encoding.to_be_bytes());
        t.extend_from_slice(&12u32.to_be_bytes());
        t.extend_from_slice(sub);
        t
    }

    #[test]
    fn format0_mac_roman() {
        let mut sub = vec![0, 0, 1, 6, 0, 0];
        let mut glyphs = [0u8; 256];
        glyphs[b'A' as usize] = 1;
        glyphs[0x8e] = 2; // é
        sub.extend_from_slice(&glyphs);
        let t = table_with(1, 0, &sub);
        let c = Cmap::parse(&t, 3).unwrap().unwrap();
        assert_eq!(c.kind(), CmapKind::MacRoman);
        assert_eq!(c.glyph_index('A'), Some(1));
        assert_eq!(c.glyph_index('é'), Some(2));
        assert_eq!(c.mappings(), vec![('A', 1), ('é', 2)]);
    }

    #[test]
    fn format6_and_symbol() {
        // format 6, first code 0xF041, 2 entries
        let sub = [0, 6, 0, 14, 0, 0, 0xF0, 0x41, 0, 2, 0, 5, 0, 6];
        let t = table_with(3, 0, &sub);
        let c = Cmap::parse(&t, 10).unwrap().unwrap();
        assert!(c.is_symbol());
        assert_eq!(c.glyph_index('A'), Some(5));
        assert_eq!(c.glyph_index('\u{F042}'), Some(6));
    }

    #[test]
    fn format13() {
        let mut sub = vec![0, 13, 0, 0, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 2];
        for v in [0x4E00u32, 0x4E05, 7, 0x10000, 0x10001, 8] {
            sub.extend_from_slice(&v.to_be_bytes());
        }
        let t = table_with(3, 10, &sub);
        let c = Cmap::parse(&t, 10).unwrap().unwrap();
        assert_eq!(c.glyph_index('\u{4E03}'), Some(7));
        assert_eq!(c.glyph_index('\u{10001}'), Some(8));
        assert_eq!(c.glyph_index('\u{4E06}'), None);
        assert_eq!(c.mappings().len(), 8);
    }

    #[test]
    fn hostile_groups_are_bounded() {
        // 3 overlapping groups each covering all of Unicode.
        let mut sub = vec![0, 12, 0, 0, 0, 0, 0, 52, 0, 0, 0, 0, 0, 0, 0, 3];
        for _ in 0..3 {
            for v in [0u32, 0xFFFF_FFFF, 1] {
                sub.extend_from_slice(&v.to_be_bytes());
            }
        }
        let t = table_with(3, 10, &sub);
        let c = Cmap::parse(&t, 0xFFFF).unwrap().unwrap();
        let mut n = 0usize;
        c.for_each(|_, _| n += 1);
        assert!(n <= 0x110000);
        // Truncated subtable is skipped, not read past the end.
        let mut short = sub.clone();
        short.truncate(30);
        let t = table_with(3, 10, &short);
        assert!(Cmap::parse(&t, 10).unwrap().is_none());
        assert!(Cmap::parse(&[0, 0, 0, 5], 10).is_err());
    }
}
