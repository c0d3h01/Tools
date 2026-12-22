//! Writing an sfnt file from tables.

use crate::error::{Error, Result};
use crate::sfnt::{checksum, Tag};

/// Largest font this crate writes.
pub(crate) const MAX_OUTPUT: usize = 256 << 20;

/// Assembles a font from `(tag, bytes)` tables: sorts them, pads each to 4
/// bytes, writes the directory with checksums and sets
/// `head.checksumAdjustment`.
pub(crate) fn build_sfnt(version: u32, mut tables: Vec<(Tag, Vec<u8>)>) -> Result<Vec<u8>> {
    tables.sort_by_key(|t| t.0);
    let n = tables.len();
    if n == 0 || n > 64 {
        return Err(Error::Malformed("a font needs between 1 and 64 tables"));
    }
    let total: usize = 12 + 16 * n + tables.iter().map(|t| (t.1.len() + 3) & !3).sum::<usize>();
    if total > MAX_OUTPUT {
        return Err(Error::Limit("the output font would be larger than 256 MB"));
    }
    let pow = 1usize << (usize::BITS - 1 - n.leading_zeros());
    let search_range = (pow * 16) as u16;
    let entry_selector = pow.trailing_zeros() as u16;
    let range_shift = (n * 16) as u16 - search_range;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&version.to_be_bytes());
    for v in [n as u16, search_range, entry_selector, range_shift] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut offset = 12 + 16 * n;
    let mut head_pos = None;
    for (tag, data) in &mut tables {
        if *tag == Tag::new(b"head") {
            if data.len() < 12 {
                return Err(Error::Malformed("the head table is too short"));
            }
            data[8..12].copy_from_slice(&[0; 4]);
            head_pos = Some(offset);
        }
        out.extend_from_slice(&tag.0);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += (data.len() + 3) & !3;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    if let Some(p) = head_pos {
        let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[p + 8..p + 12].copy_from_slice(&adj.to_be_bytes());
    }
    Ok(out)
}

/// Overwrites a big-endian `u16` at `pos` if it is inside `out`.
pub(crate) fn set_u16(out: &mut [u8], pos: usize, v: u16) {
    if let Some(s) = out.get_mut(pos..pos + 2) {
        s.copy_from_slice(&v.to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt::Directory;

    #[test]
    fn directory_and_checksums() {
        let mut head = vec![0u8; 54];
        head[12..16].copy_from_slice(&0x5F0F3CF5u32.to_be_bytes());
        let tables = vec![
            (Tag::new(b"zzzz"), vec![1, 2, 3]),
            (Tag::new(b"head"), head),
            (Tag::new(b"aaaa"), vec![9; 5]),
        ];
        let f = build_sfnt(0x0001_0000, tables).unwrap();
        assert_eq!(checksum(&f), 0xB1B0_AFBA);
        let d = Directory::parse(&f, 0).unwrap();
        assert_eq!(d.record(0).unwrap().tag, Tag::new(b"aaaa"));
        assert_eq!(d.table(Tag::new(b"zzzz")).unwrap(), &[1, 2, 3]);
        assert!(d.checksums().iter().all(|c| c.matches()));
        assert_eq!(&f[6..12], &[0, 32, 0, 1, 0, 16]);
    }
}
