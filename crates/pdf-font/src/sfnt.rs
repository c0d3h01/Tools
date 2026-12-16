//! TrueType lookups that PDF needs and `tools-font` does not offer: `cmap`
//! subtables picked by platform and encoding (ISO 32000-1 §9.6.6.4) and
//! glyph names from the `post` table.

use std::collections::HashMap;

use crate::data::names::MAC_GLYPHS;
use crate::encoding::name_at;

fn u16_at(d: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(p)?, *d.get(p + 1)?]))
}

fn u32_at(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*d.get(p)?, *d.get(p + 1)?, *d.get(p + 2)?, *d.get(p + 3)?]))
}

/// One `cmap` subtable.
#[derive(Debug, Clone)]
pub(crate) struct Subtable<'a> {
    data: &'a [u8],
    format: u16,
}

/// The subtable for `(platform, encoding)`, if the table has one in a
/// format this module reads (0, 4, 6, 12).
pub(crate) fn subtable(cmap: &[u8], platform: u16, encoding: u16) -> Option<Subtable<'_>> {
    let n = u16_at(cmap, 2)? as usize;
    for i in 0..n.min(512) {
        let rec = 4 + i * 8;
        if u16_at(cmap, rec)? != platform || u16_at(cmap, rec + 2)? != encoding {
            continue;
        }
        let off = u32_at(cmap, rec + 4)? as usize;
        let data = cmap.get(off..)?;
        let format = u16_at(data, 0)?;
        if matches!(format, 0 | 4 | 6 | 12) {
            return Some(Subtable { data, format });
        }
    }
    None
}

impl Subtable<'_> {
    /// The glyph for a code; `None` for glyph 0 or a missing code.
    pub(crate) fn glyph(&self, code: u32) -> Option<u16> {
        let d = self.data;
        let g = match self.format {
            0 => *d.get(6 + usize::try_from(code).ok().filter(|&c| c < 256)?)? as u16,
            4 => {
                let code = u16::try_from(code).ok()?;
                let segs = (u16_at(d, 6)? / 2) as usize;
                let ends = 14;
                let starts = ends + segs * 2 + 2;
                let deltas = starts + segs * 2;
                let ranges = deltas + segs * 2;
                // Binary search of the end codes.
                let (mut lo, mut hi) = (0usize, segs);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    if u16_at(d, ends + mid * 2)? < code {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let i = lo;
                if i >= segs {
                    return None;
                }
                let start = u16_at(d, starts + i * 2)?;
                if code < start {
                    return None;
                }
                let delta = u16_at(d, deltas + i * 2)?;
                let range = u16_at(d, ranges + i * 2)? as usize;
                if range == 0 {
                    code.wrapping_add(delta)
                } else {
                    let p = ranges + i * 2 + range + (code - start) as usize * 2;
                    match u16_at(d, p)? {
                        0 => 0,
                        g => g.wrapping_add(delta),
                    }
                }
            }
            6 => {
                let first = u16_at(d, 6)? as u32;
                let count = u16_at(d, 8)? as u32;
                let i = code.checked_sub(first).filter(|&i| i < count)?;
                u16_at(d, 10 + i as usize * 2)?
            }
            12 => {
                let n = u32_at(d, 12)? as usize;
                let (mut lo, mut hi) = (0usize, n.min(d.len() / 12));
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let p = 16 + mid * 12;
                    let (start, end) = (u32_at(d, p)?, u32_at(d, p + 4)?);
                    if code < start {
                        hi = mid;
                    } else if code > end {
                        lo = mid + 1;
                    } else {
                        let g = u32_at(d, p + 8)?.checked_add(code - start)?;
                        return u16::try_from(g).ok().filter(|&g| g != 0);
                    }
                }
                return None;
            }
            _ => return None,
        };
        (g != 0).then_some(g)
    }
}

/// Glyph names from a `post` table: name → glyph (first glyph wins).
pub(crate) fn post_names(post: &[u8], num_glyphs: u16) -> HashMap<String, u16> {
    let mut out = HashMap::new();
    let Some(version) = u32_at(post, 0) else { return out };
    match version {
        0x0001_0000 => {
            for g in 0..num_glyphs.min(258) {
                if let Some(n) = MAC_GLYPHS.get(g as usize).and_then(|&i| name_at(i)) {
                    out.entry(n.to_string()).or_insert(g);
                }
            }
        }
        0x0002_0000 => {
            let Some(n) = u16_at(post, 32) else { return out };
            let n = n.min(num_glyphs) as usize;
            // The Pascal strings follow the index array.
            let mut strings = Vec::new();
            let mut p = 34 + n * 2;
            while let Some(&len) = post.get(p) {
                let Some(s) = post.get(p + 1..p + 1 + len as usize) else { break };
                strings.push(String::from_utf8_lossy(s).into_owned());
                p += 1 + len as usize;
                if strings.len() > 65_536 {
                    break;
                }
            }
            for g in 0..n {
                let Some(idx) = u16_at(post, 34 + g * 2) else { break };
                let name = if idx < 258 {
                    MAC_GLYPHS.get(idx as usize).and_then(|&i| name_at(i)).map(str::to_string)
                } else {
                    strings.get(idx as usize - 258).cloned()
                };
                if let Some(name) = name {
                    out.entry(name).or_insert(g as u16);
                }
            }
        }
        0x0002_5000 => {
            let Some(n) = u16_at(post, 32) else { return out };
            for g in 0..n.min(num_glyphs).min(258) {
                let Some(&off) = post.get(34 + g as usize) else { break };
                let idx = g as i32 + off as i8 as i32;
                if let Some(name) = usize::try_from(idx).ok().and_then(|i| MAC_GLYPHS.get(i)).and_then(|&i| name_at(i)) {
                    out.entry(name.to_string()).or_insert(g);
                }
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmap_with(format_data: Vec<u8>, platform: u16, encoding: u16) -> Vec<u8> {
        let mut t = vec![0, 0, 0, 1];
        t.extend_from_slice(&platform.to_be_bytes());
        t.extend_from_slice(&encoding.to_be_bytes());
        t.extend_from_slice(&12u32.to_be_bytes());
        t.extend(format_data);
        t
    }

    #[test]
    fn format0_and_6() {
        let mut f0 = vec![0, 0, 1, 6, 0, 0];
        f0.extend((0..256).map(|i| if i == 65 { 7 } else { 0 }));
        let t = cmap_with(f0, 1, 0);
        let s = subtable(&t, 1, 0).unwrap();
        assert_eq!(s.glyph(65), Some(7));
        assert_eq!(s.glyph(66), None);
        assert_eq!(s.glyph(300), None);
        assert!(subtable(&t, 3, 1).is_none());

        let f6 = vec![0, 6, 0, 14, 0, 0, 0, 0x20, 0, 2, 0, 3, 0, 4];
        let t = cmap_with(f6, 3, 0);
        let s = subtable(&t, 3, 0).unwrap();
        assert_eq!(s.glyph(0x20), Some(3));
        assert_eq!(s.glyph(0x21), Some(4));
        assert_eq!(s.glyph(0x22), None);
    }

    #[test]
    fn format4_and_12() {
        // Two segments: 0x41..0x43 delta +1 and the 0xFFFF terminator, plus
        // 0xF020..0xF021 through glyphIdArray.
        let mut f4 = vec![0, 4, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0];
        for v in [0x43u16, 0xF021, 0xFFFF, 0, 0x41, 0xF020, 0xFFFF, 1, 0, 1, 0, 4, 0, 9, 10] {
            f4.extend_from_slice(&v.to_be_bytes());
        }
        let t = cmap_with(f4, 3, 0);
        let s = subtable(&t, 3, 0).unwrap();
        assert_eq!(s.glyph(0x41), Some(0x42));
        assert_eq!(s.glyph(0x44), None);
        assert_eq!(s.glyph(0xF020), Some(9));
        assert_eq!(s.glyph(0xF021), Some(10));
        assert_eq!(s.glyph(0x1F600), None);

        let mut f12 = vec![0, 12, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 1];
        for v in [0x1F600u32, 0x1F602, 5] {
            f12.extend_from_slice(&v.to_be_bytes());
        }
        let t = cmap_with(f12, 3, 10);
        let s = subtable(&t, 3, 10).unwrap();
        assert_eq!(s.glyph(0x1F601), Some(6));
        assert_eq!(s.glyph(0x1F603), None);
    }

    #[test]
    fn truncated_tables_are_safe() {
        for cut in 0..40 {
            let f4 = vec![0, 4, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0x43];
            let t = cmap_with(f4, 3, 1);
            let t = &t[..cut.min(t.len())];
            if let Some(s) = subtable(t, 3, 1) {
                let _ = s.glyph(0x41);
            }
            let _ = post_names(t, 10);
        }
    }

    #[test]
    fn post_formats() {
        let mut p = vec![0, 1, 0, 0];
        p.extend([0; 28]);
        let names = post_names(&p, 5);
        assert_eq!(names.get(".notdef"), Some(&0));
        assert_eq!(names.get("space"), Some(&3));
        assert_eq!(names.len(), 5);

        let mut p = vec![0, 2, 0, 0];
        p.extend([0; 28]);
        p.extend_from_slice(&[0, 3, 0, 0, 1, 2, 0, 36]);
        p.extend_from_slice(b"\x05f_f_i");
        let names = post_names(&p, 3);
        assert_eq!(names.get("f_f_i"), Some(&1));
        assert_eq!(names.get("A"), Some(&2));
    }
}
