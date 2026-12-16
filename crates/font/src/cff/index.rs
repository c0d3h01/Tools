//! CFF INDEX structures.

use crate::error::{Error, Result};
use crate::reader::Reader;

/// A CFF INDEX: an array of variable-length byte strings.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Index<'a> {
    count: usize,
    off_size: u8,
    offsets: &'a [u8],
    data: &'a [u8],
}

impl<'a> Index<'a> {
    /// Parses an INDEX at the reader's position and moves past it.
    pub fn parse(r: &mut Reader<'a>) -> Result<Index<'a>> {
        let count = r.u16()? as usize;
        if count == 0 {
            return Ok(Index::default());
        }
        let off_size = r.u8()?;
        if !(1..=4).contains(&off_size) {
            return Err(Error::Malformed("a CFF INDEX has a bad offset size"));
        }
        let offsets = r.bytes((count + 1) * off_size as usize)?;
        let last = read_off(offsets, count, off_size)?;
        if last == 0 {
            return Err(Error::Malformed("a CFF INDEX offset is zero"));
        }
        let data = r.bytes(last as usize - 1)?;
        Ok(Index {
            count,
            off_size,
            offsets,
            data,
        })
    }

    /// Parses an INDEX at `offset` into `data`.
    pub fn parse_at(data: &'a [u8], offset: usize) -> Result<Index<'a>> {
        let mut r = Reader::at(data, offset, "CFF INDEX")?;
        Index::parse(&mut r)
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn get(&self, i: usize) -> Result<&'a [u8]> {
        if i >= self.count {
            return Err(Error::Malformed("a CFF INDEX entry does not exist"));
        }
        let start = read_off(self.offsets, i, self.off_size)? as usize;
        let end = read_off(self.offsets, i + 1, self.off_size)? as usize;
        if start == 0 || end < start {
            return Err(Error::Malformed("CFF INDEX offsets go backwards"));
        }
        self.data.get(start - 1..end - 1).ok_or(Error::Truncated("CFF INDEX data"))
    }
}

fn read_off(offsets: &[u8], i: usize, size: u8) -> Result<u32> {
    let mut r = Reader::at(offsets, i * size as usize, "CFF INDEX offsets")?;
    r.offset(size)
}

/// Writes an INDEX holding `items`.
pub(crate) fn write_index<T: AsRef<[u8]>>(items: &[T], out: &mut Vec<u8>) -> Result<()> {
    if items.is_empty() {
        out.extend_from_slice(&[0, 0]);
        return Ok(());
    }
    if items.len() > 0xFFFF {
        return Err(Error::Limit("a CFF INDEX would hold more than 65535 entries"));
    }
    let total: usize = items.iter().map(|i| i.as_ref().len()).sum::<usize>() + 1;
    let off_size: u8 = match total {
        0..=0xFF => 1,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 3,
        0x100_0000..=0xFFFF_FFFF => 4,
        _ => return Err(Error::Limit("a CFF INDEX would be larger than 4 GB")),
    };
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    out.push(off_size);
    let mut off = 1u32;
    let put = |v: u32, out: &mut Vec<u8>| {
        let b = v.to_be_bytes();
        out.extend_from_slice(&b[4 - off_size as usize..]);
    };
    put(off, out);
    for i in items {
        off += i.as_ref().len() as u32;
        put(off, out);
    }
    for i in items {
        out.extend_from_slice(i.as_ref());
    }
    Ok(())
}

/// The size in bytes that [`write_index`] produces.
pub(crate) fn index_size<T: AsRef<[u8]>>(items: &[T]) -> usize {
    if items.is_empty() {
        return 2;
    }
    let total: usize = items.iter().map(|i| i.as_ref().len()).sum::<usize>() + 1;
    let off_size = match total {
        0..=0xFF => 1,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 3,
        _ => 4,
    };
    3 + (items.len() + 1) * off_size + total - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for n in [0usize, 1, 3, 300] {
            let items: Vec<Vec<u8>> = (0..n).map(|i| vec![i as u8; i % 7]).collect();
            let mut out = Vec::new();
            write_index(&items, &mut out).unwrap();
            assert_eq!(out.len(), index_size(&items));
            let mut r = Reader::new(&out, "t");
            let idx = Index::parse(&mut r).unwrap();
            assert_eq!(r.remaining(), 0);
            assert_eq!(idx.len(), n);
            for (i, it) in items.iter().enumerate() {
                assert_eq!(idx.get(i).unwrap(), &it[..]);
            }
            assert!(idx.get(n).is_err());
        }
        let big = vec![vec![0u8; 70000]];
        let mut out = Vec::new();
        write_index(&big, &mut out).unwrap();
        assert_eq!(out[2], 3);
    }

    #[test]
    fn damaged() {
        assert!(Index::parse_at(&[0, 1, 5, 1, 1], 0).is_err());
        assert!(Index::parse_at(&[0, 1, 1, 1, 9, 0], 0).is_err());
        assert!(Index::parse_at(&[0, 1, 1, 0, 0], 0).is_err());
        // Offsets going backwards are caught on access.
        let idx = Index::parse_at(&[0, 2, 1, 3, 2, 3, 0xAA, 0xBB], 0).unwrap();
        assert!(idx.get(0).is_err());
        assert_eq!(idx.get(1).unwrap(), &[0xBB]);
        assert!(Index::parse_at(&[0xff, 0xff, 4, 0, 0, 0], 0).is_err());
    }
}
