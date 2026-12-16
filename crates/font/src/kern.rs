//! The `kern` table (format 0 pair kerning).

use crate::error::{Error, Result};
use crate::reader::{u16_at, u32_at, Reader};

/// A format 0 subtable found in the `kern` table.
#[derive(Clone, Copy, Debug)]
struct PairTable<'a> {
    pairs: &'a [u8],
    count: usize,
    override_: bool,
}

/// The usable subtables of a `kern` table (horizontal, format 0, not
/// minimum or cross-stream). At most 64 subtables are read.
#[derive(Clone, Debug)]
pub(crate) struct Kern<'a> {
    tables: Vec<PairTable<'a>>,
}

impl<'a> Kern<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Kern<'a>> {
        let mut tables = Vec::new();
        let version = u16_at(data, 0)?;
        if version == 0 {
            let n = u16_at(data, 2)?;
            let mut pos = 4usize;
            for _ in 0..n.min(64) {
                let mut r = Reader::at(data, pos, "kern subtable")?;
                let _v = r.u16()?;
                let length = r.u16()? as usize;
                let coverage = r.u16()?;
                let format = coverage >> 8;
                let horizontal = coverage & 1 != 0;
                let usable = horizontal && coverage & 0x6 == 0;
                if format == 0 {
                    let count = r.u16()? as usize;
                    r.skip(6)?;
                    let pairs = r.bytes(count * 6).unwrap_or_else(|_| {
                        let rest = data.get(r.pos()..).unwrap_or(&[]);
                        &rest[..rest.len() / 6 * 6]
                    });
                    if usable {
                        tables.push(PairTable {
                            pairs,
                            count: pairs.len() / 6,
                            override_: coverage & 8 != 0,
                        });
                    }
                    // The 16-bit length overflows for big tables; use the pair count.
                    pos = pos + 14 + count * 6;
                } else {
                    if length < 6 {
                        break;
                    }
                    pos += length;
                }
            }
        } else if version == 1 && u16_at(data, 2)? == 0 {
            let n = u32_at(data, 4)?;
            let mut pos = 8usize;
            for _ in 0..n.min(64) {
                let mut r = Reader::at(data, pos, "kern subtable")?;
                let length = r.u32()? as usize;
                let coverage = r.u16()?;
                let _tuple = r.u16()?;
                let format = coverage & 0xff;
                let usable = coverage & 0xE000 == 0;
                if format == 0 && usable {
                    let count = r.u16()? as usize;
                    r.skip(6)?;
                    let pairs = r.bytes(count * 6)?;
                    tables.push(PairTable {
                        pairs,
                        count,
                        override_: false,
                    });
                }
                if length < 8 {
                    break;
                }
                pos = pos.checked_add(length).ok_or(Error::Malformed("kern subtable length"))?;
            }
        } else {
            return Err(Error::Unsupported("kern table version"));
        }
        Ok(Kern { tables })
    }

    /// The kerning value between two glyphs in font units.
    pub fn kerning(&self, left: u16, right: u16) -> i16 {
        let key = ((left as u32) << 16) | right as u32;
        let mut total: i32 = 0;
        for t in &self.tables {
            let (mut lo, mut hi) = (0usize, t.count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let Ok(k) = u32_at(t.pairs, mid * 6) else {
                    break;
                };
                if k < key {
                    lo = mid + 1;
                } else if k > key {
                    hi = mid;
                } else {
                    let v = u16_at(t.pairs, mid * 6 + 4).unwrap_or(0) as i16 as i32;
                    total = if t.override_ { v } else { total + v };
                    break;
                }
            }
        }
        total.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }

    /// Every pair with its combined value, sorted, values summed across
    /// subtables.
    pub fn pairs(&self) -> Vec<(u16, u16, i16)> {
        let mut keys = Vec::new();
        for t in &self.tables {
            for i in 0..t.count {
                if let Ok(k) = u32_at(t.pairs, i * 6) {
                    keys.push(k);
                }
            }
        }
        keys.sort_unstable();
        keys.dedup();
        keys.into_iter()
            .map(|k| {
                let (l, r) = ((k >> 16) as u16, k as u16);
                (l, r, self.kerning(l, r))
            })
            .filter(|p| p.2 != 0)
            .collect()
    }
}

/// Builds a version 0 `kern` table with one format 0 subtable. `pairs`
/// must be sorted by (left, right). Returns `None` when there are too many
/// pairs for one subtable.
pub(crate) fn build_kern(pairs: &[(u16, u16, i16)]) -> Option<Vec<u8>> {
    let n = pairs.len();
    if n == 0 || n > 10920 {
        return None;
    }
    let mut out = Vec::with_capacity(18 + n * 6);
    let pow = 1usize << (usize::BITS - 1 - n.leading_zeros());
    let search_range = (pow * 6) as u16;
    let entry_selector = pow.trailing_zeros() as u16;
    let range_shift = (n * 6) as u16 - search_range;
    for v in [
        0u16,
        1,
        0,
        (14 + n * 6) as u16,
        0x0001,
        n as u16,
        search_range,
        entry_selector,
        range_shift,
    ] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    for &(l, r, v) in pairs {
        out.extend_from_slice(&l.to_be_bytes());
        out.extend_from_slice(&r.to_be_bytes());
        out.extend_from_slice(&v.to_be_bytes());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let pairs = vec![(1, 2, -50), (1, 3, 20), (4, 1, -7)];
        let t = build_kern(&pairs).unwrap();
        let k = Kern::parse(&t).unwrap();
        assert_eq!(k.kerning(1, 2), -50);
        assert_eq!(k.kerning(4, 1), -7);
        assert_eq!(k.kerning(2, 1), 0);
        assert_eq!(k.pairs(), pairs);
        assert!(build_kern(&[]).is_none());
    }

    #[test]
    fn apple_header_and_damage() {
        let ms = build_kern(&[(1, 2, -50)]).unwrap();
        let mut apple = vec![0, 1, 0, 0, 0, 0, 0, 1];
        apple.extend_from_slice(&(8u32 + 6 + 8).to_be_bytes());
        apple.extend_from_slice(&[0, 0, 0, 0]);
        apple.extend_from_slice(&ms[10..]);
        let k = Kern::parse(&apple).unwrap();
        assert_eq!(k.kerning(1, 2), -50);
        // Pair count larger than the data: reads what is there.
        let mut short = ms.clone();
        short[10] = 0xff;
        let k = Kern::parse(&short).unwrap();
        assert_eq!(k.kerning(1, 2), -50);
        assert!(Kern::parse(&[0, 9, 0, 0]).is_err());
        assert!(Kern::parse(&[0]).is_err());
    }
}
