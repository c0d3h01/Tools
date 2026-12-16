//! The sfnt container: the table directory of a font or a font collection.

use crate::error::{Error, Result};
use crate::reader::{u32_at, Reader};
use std::fmt;

/// A four-byte table or feature tag such as `head` or `kern`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(pub [u8; 4]);

impl Tag {
    /// Makes a tag from four bytes, for example `Tag::new(b"glyf")`.
    pub const fn new(bytes: &[u8; 4]) -> Tag {
        Tag(*bytes)
    }

    /// The tag as a string, with bytes outside printable ASCII shown as `?`.
    pub fn as_string(&self) -> String {
        self.0
            .iter()
            .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' })
            .collect()
    }
}

impl fmt::Debug for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tag({})", self.as_string())
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_string())
    }
}

/// One entry of the table directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRecord {
    /// The table tag.
    pub tag: Tag,
    /// The checksum stored in the directory.
    pub checksum: u32,
    /// Offset of the table from the start of the file.
    pub offset: u32,
    /// Length of the table in bytes (without padding).
    pub length: u32,
}

/// The result of checking one table's checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableChecksum {
    /// The table tag.
    pub tag: Tag,
    /// The checksum stored in the directory.
    pub stored: u32,
    /// The checksum computed from the table bytes (for `head`, with
    /// `checksumAdjustment` treated as zero).
    pub computed: u32,
}

impl TableChecksum {
    /// Whether the stored and computed checksums agree.
    pub fn matches(&self) -> bool {
        self.stored == self.computed
    }
}

/// The OpenType checksum: the wrapping sum of big-endian `u32`s, with the
/// last partial word padded with zeros.
pub fn checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    let mut chunks = data.chunks_exact(4);
    for c in &mut chunks {
        sum = sum.wrapping_add(u32::from_be_bytes([c[0], c[1], c[2], c[3]]));
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut w = [0u8; 4];
        w[..rest.len()].copy_from_slice(rest);
        sum = sum.wrapping_add(u32::from_be_bytes(w));
    }
    sum
}

const TTCF: u32 = 0x7474_6366;

fn is_sfnt_version(v: u32) -> bool {
    matches!(v, 0x0001_0000 | 0x4F54_544F | 0x7472_7565 | 0x7479_7031)
}

/// How many fonts the file holds: the font count of a TrueType Collection,
/// or 1 for a single font.
pub fn collection_len(data: &[u8]) -> Result<u32> {
    let tag = u32_at(data, 0).map_err(|_| Error::Truncated("font header"))?;
    if tag == TTCF {
        let n = u32_at(data, 8).map_err(|_| Error::Truncated("collection header"))?;
        if n == 0 {
            return Err(Error::Malformed("the collection holds no fonts"));
        }
        // Each font needs a 4-byte offset; reject counts the data cannot hold.
        if (n as u64) * 4 + 12 > data.len() as u64 {
            return Err(Error::Truncated("collection font offsets"));
        }
        Ok(n)
    } else if is_sfnt_version(tag) {
        Ok(1)
    } else if &data[..4.min(data.len())] == b"wOFF" || &data[..4.min(data.len())] == b"wOF2" {
        Err(Error::Unsupported("WOFF compressed fonts"))
    } else {
        Err(Error::Malformed("the file does not start like a TrueType or OpenType font"))
    }
}

/// The table directory of one font.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Directory<'a> {
    pub data: &'a [u8],
    records: &'a [u8],
}

impl<'a> Directory<'a> {
    pub fn parse(data: &'a [u8], index: u32) -> Result<Self> {
        let count = collection_len(data)?;
        let start = if u32_at(data, 0)? == TTCF {
            if index >= count {
                return Err(Error::FontIndexOutOfRange { index, count });
            }
            let off_pos = 12usize + index as usize * 4;
            u32_at(data, off_pos)? as usize
        } else if index != 0 {
            return Err(Error::FontIndexOutOfRange { index, count: 1 });
        } else {
            0
        };
        let mut r = Reader::at(data, start, "table directory")?;
        let sfnt_version = r.u32()?;
        if !is_sfnt_version(sfnt_version) {
            return Err(Error::Malformed("a font in the collection has an unknown version"));
        }
        let num = r.u16()? as usize;
        r.skip(6)?;
        let records = r.bytes(num * 16)?;
        Ok(Directory { data, records })
    }

    pub fn len(&self) -> usize {
        self.records.len() / 16
    }

    pub fn record(&self, i: usize) -> Option<TableRecord> {
        let b = self.records.get(i * 16..i * 16 + 16)?;
        Some(TableRecord {
            tag: Tag([b[0], b[1], b[2], b[3]]),
            checksum: u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
            offset: u32::from_be_bytes([b[8], b[9], b[10], b[11]]),
            length: u32::from_be_bytes([b[12], b[13], b[14], b[15]]),
        })
    }

    pub fn find(&self, tag: Tag) -> Option<TableRecord> {
        (0..self.len()).filter_map(|i| self.record(i)).find(|r| r.tag == tag)
    }

    /// The bytes of a table, or `None` if absent or out of range.
    pub fn table(&self, tag: Tag) -> Option<&'a [u8]> {
        let r = self.find(tag)?;
        let start = r.offset as usize;
        let end = start.checked_add(r.length as usize)?;
        self.data.get(start..end)
    }

    pub fn checksums(&self) -> Vec<TableChecksum> {
        let mut out = Vec::with_capacity(self.len());
        for i in 0..self.len() {
            let Some(r) = self.record(i) else { continue };
            let start = r.offset as usize;
            let Some(end) = start.checked_add(r.length as usize) else {
                continue;
            };
            let Some(bytes) = self.data.get(start..end) else {
                continue;
            };
            let mut computed = checksum(bytes);
            if r.tag == Tag::new(b"head") && bytes.len() >= 12 {
                let adj = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
                computed = computed.wrapping_sub(adj);
            }
            out.push(TableChecksum {
                tag: r.tag,
                stored: r.checksum,
                computed,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_pads() {
        assert_eq!(checksum(&[0, 0, 0, 1, 0, 0, 0, 2]), 3);
        assert_eq!(checksum(&[1]), 0x0100_0000);
        assert_eq!(checksum(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 2]), 1);
    }

    #[test]
    fn rejects_junk() {
        assert!(collection_len(&[]).is_err());
        assert!(collection_len(b"wOFF\0\0\0\0").is_err());
        assert!(collection_len(b"abcd").is_err());
        assert_eq!(collection_len(&[0, 1, 0, 0]).unwrap(), 1);
        // Collection that claims a billion fonts.
        let mut d = b"ttcf\0\x01\0\0".to_vec();
        d.extend_from_slice(&0x4000_0000u32.to_be_bytes());
        assert!(collection_len(&d).is_err());
        // Directory that claims more tables than it has.
        let d = [0, 1, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0];
        assert!(Directory::parse(&d, 0).is_err());
        assert!(Directory::parse(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 1).is_err());
    }

    #[test]
    fn tag_display() {
        assert_eq!(Tag::new(b"OS/2").to_string(), "OS/2");
        assert_eq!(Tag([0, b'a', b'b', b'c']).as_string(), "?abc");
    }
}
