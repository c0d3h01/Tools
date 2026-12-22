//! The `CFF ` table: Compact Font Format version 1 (Adobe TN 5176) with
//! Type 2 charstrings (Adobe TN 5177).

pub(crate) mod charstring;
pub(crate) mod dict;
pub(crate) mod index;
pub(crate) mod standard;

use crate::error::{Error, Result};
use crate::reader::{u16_at, Reader};
use dict::{op, Dict};
use index::Index;

/// Most Font DICTs read from a CID-keyed font.
const MAX_FDS: usize = 256;

/// One Private DICT with its local subroutines.
#[derive(Clone, Debug)]
pub(crate) struct Private<'a> {
    pub dict: Dict<'a>,
    pub subrs: Index<'a>,
    pub default_width: f64,
    pub nominal_width: f64,
}

/// How glyphs are identified.
#[derive(Clone, Debug)]
pub(crate) enum Keying<'a> {
    /// Glyph names through the charset; one Private DICT.
    Name(Private<'a>),
    /// CIDs through the charset; Font DICTs chosen by FDSelect.
    Cid { fds: Vec<FontDict<'a>>, fd_select: FdSelect<'a> },
}

/// One entry of the FDArray.
#[derive(Clone, Debug)]
pub(crate) struct FontDict<'a> {
    pub dict: Dict<'a>,
    pub private: Private<'a>,
}

/// The FDSelect structure.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FdSelect<'a> {
    Format0(&'a [u8]),
    Format3 { ranges: &'a [u8], count: usize, sentinel: u16 },
}

impl FdSelect<'_> {
    pub fn fd(&self, gid: u16) -> Option<u8> {
        match *self {
            FdSelect::Format0(d) => d.get(gid as usize).copied(),
            FdSelect::Format3 { ranges, count, sentinel } => {
                if gid >= sentinel {
                    return None;
                }
                // Binary search for the last range whose first <= gid.
                let (mut lo, mut hi) = (0usize, count);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let first = u16_at(ranges, mid * 3).ok()?;
                    if first <= gid {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                if lo == 0 {
                    return None;
                }
                ranges.get((lo - 1) * 3 + 2).copied()
            }
        }
    }
}

/// A parsed CFF font (the first font of the FontSet).
#[derive(Clone, Debug)]
pub(crate) struct Cff<'a> {
    pub data: &'a [u8],
    pub name: &'a [u8],
    pub top: Dict<'a>,
    pub strings: Index<'a>,
    pub gsubrs: Index<'a>,
    pub charstrings: Index<'a>,
    /// 0, 1, 2 for predefined charsets, else an offset.
    pub charset: usize,
    pub keying: Keying<'a>,
}

fn parse_private<'a>(data: &'a [u8], size: usize, offset: usize) -> Result<Private<'a>> {
    let end = offset.checked_add(size).ok_or(Error::Malformed("CFF Private DICT range"))?;
    let bytes = data.get(offset..end).ok_or(Error::Truncated("CFF Private DICT"))?;
    let dict = Dict::parse(bytes)?;
    let subrs = match dict.offset(op::SUBRS)? {
        Some(rel) if rel > 0 => {
            let at = offset.checked_add(rel).ok_or(Error::Malformed("CFF Subrs offset"))?;
            Index::parse_at(data, at)?
        }
        _ => Index::default(),
    };
    let default_width = dict.number(op::DEFAULT_WIDTH_X).unwrap_or(0.0);
    let nominal_width = dict.number(op::NOMINAL_WIDTH_X).unwrap_or(0.0);
    Ok(Private {
        dict,
        subrs,
        default_width,
        nominal_width,
    })
}

impl<'a> Cff<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Cff<'a>> {
        let mut r = Reader::new(data, "CFF header");
        let major = r.u8()?;
        let _minor = r.u8()?;
        let hdr_size = r.u8()? as usize;
        let _off_size = r.u8()?;
        if major != 1 {
            return Err(Error::Unsupported("CFF2 and other CFF versions than 1"));
        }
        let mut r = Reader::at(data, hdr_size, "CFF header")?;
        let names = Index::parse(&mut r)?;
        let tops = Index::parse(&mut r)?;
        let strings = Index::parse(&mut r)?;
        let gsubrs = Index::parse(&mut r)?;
        if names.len() == 0 || tops.len() == 0 {
            return Err(Error::Malformed("the CFF font set is empty"));
        }
        let name = names.get(0)?;
        let top = Dict::parse(tops.get(0)?)?;
        if top.number(op::CHARSTRING_TYPE).unwrap_or(2.0) != 2.0 {
            return Err(Error::Unsupported("Type 1 charstrings in CFF"));
        }
        let cs_off = top
            .offset(op::CHAR_STRINGS)?
            .ok_or(Error::Malformed("the CFF font has no CharStrings"))?;
        let charstrings = Index::parse_at(data, cs_off)?;
        if charstrings.len() == 0 {
            return Err(Error::Malformed("the CFF font has no glyphs"));
        }
        let charset = top.offset(op::CHARSET)?.unwrap_or(0);
        let keying = if let Some(ros) = top.get(op::ROS) {
            if ros.len() != 3 {
                return Err(Error::Malformed("the CFF ROS entry needs three operands"));
            }
            let fda = top
                .offset(op::FD_ARRAY)?
                .ok_or(Error::Malformed("a CID-keyed CFF font has no FDArray"))?;
            let fds_index = Index::parse_at(data, fda)?;
            if fds_index.len() == 0 || fds_index.len() > MAX_FDS {
                return Err(Error::Malformed("the CFF FDArray size is out of range"));
            }
            let mut fds = Vec::new();
            for i in 0..fds_index.len() {
                let dict = Dict::parse(fds_index.get(i)?)?;
                let private = match dict.pair(op::PRIVATE)? {
                    Some((size, off)) => parse_private(data, size, off)?,
                    None => Private {
                        dict: Dict::default(),
                        subrs: Index::default(),
                        default_width: 0.0,
                        nominal_width: 0.0,
                    },
                };
                fds.push(FontDict { dict, private });
            }
            let fs_off = top
                .offset(op::FD_SELECT)?
                .ok_or(Error::Malformed("a CID-keyed CFF font has no FDSelect"))?;
            let mut fr = Reader::at(data, fs_off, "CFF FDSelect")?;
            let n = charstrings.len();
            let fd_select = match fr.u8()? {
                0 => FdSelect::Format0(fr.bytes(n)?),
                3 => {
                    let count = fr.u16()? as usize;
                    let ranges = fr.bytes(count * 3)?;
                    let sentinel = fr.u16()?;
                    FdSelect::Format3 { ranges, count, sentinel }
                }
                _ => return Err(Error::Unsupported("CFF FDSelect format")),
            };
            Keying::Cid { fds, fd_select }
        } else {
            let private = match top.pair(op::PRIVATE)? {
                Some((size, off)) => parse_private(data, size, off)?,
                None => return Err(Error::Malformed("the CFF font has no Private DICT")),
            };
            Keying::Name(private)
        };
        Ok(Cff {
            data,
            name,
            top,
            strings,
            gsubrs,
            charstrings,
            charset,
            keying,
        })
    }

    pub fn num_glyphs(&self) -> usize {
        self.charstrings.len()
    }

    pub fn is_cid(&self) -> bool {
        matches!(self.keying, Keying::Cid { .. })
    }

    /// The Private DICT that applies to a glyph.
    pub fn private_for(&self, gid: u16) -> Result<&Private<'a>> {
        match &self.keying {
            Keying::Name(p) => Ok(p),
            Keying::Cid { fds, fd_select, .. } => {
                let fd = fd_select.fd(gid).ok_or(Error::Malformed("FDSelect has no entry for a glyph"))?;
                fds.get(fd as usize)
                    .map(|f| &f.private)
                    .ok_or(Error::Malformed("FDSelect names a Font DICT that does not exist"))
            }
        }
    }

    /// The Font DICT index for a glyph (0 for name-keyed fonts).
    pub fn fd_index(&self, gid: u16) -> Result<u8> {
        match &self.keying {
            Keying::Name(_) => Ok(0),
            Keying::Cid { fds, fd_select, .. } => {
                let fd = fd_select.fd(gid).ok_or(Error::Malformed("FDSelect has no entry for a glyph"))?;
                if fd as usize >= fds.len() {
                    return Err(Error::Malformed("FDSelect names a Font DICT that does not exist"));
                }
                Ok(fd)
            }
        }
    }

    /// The charset as one entry per glyph: the SID (name-keyed) or the CID
    /// (CID-keyed). Glyph 0 is always 0.
    pub fn charset_table(&self) -> Result<Vec<u16>> {
        let n = self.num_glyphs();
        let mut out = Vec::with_capacity(n);
        out.push(0u16);
        match self.charset {
            0 if !self.is_cid() => {
                // ISOAdobe: SIDs 1..=228 in order.
                for g in 1..n {
                    out.push(if g <= 228 { g as u16 } else { 0 });
                }
            }
            1 | 2 if !self.is_cid() => return Err(Error::Unsupported("CFF expert charsets")),
            off => {
                let mut r = Reader::at(self.data, off, "CFF charset")?;
                match r.u8()? {
                    0 => {
                        for _ in 1..n {
                            out.push(r.u16()?);
                        }
                    }
                    f @ (1 | 2) => {
                        while out.len() < n {
                            let first = r.u16()?;
                            let left = if f == 1 { r.u8()? as u32 } else { r.u16()? as u32 };
                            for k in 0..=left {
                                if out.len() >= n {
                                    break;
                                }
                                out.push(first.wrapping_add(k as u16));
                            }
                        }
                    }
                    _ => return Err(Error::Malformed("unknown CFF charset format")),
                }
            }
        }
        Ok(out)
    }

    /// The string for a SID (standard strings are not included; returns
    /// `None` for SIDs below 391).
    pub fn custom_string(&self, sid: u16) -> Option<&'a [u8]> {
        let sid = sid as usize;
        if sid < standard::STANDARD_STRINGS {
            return None;
        }
        self.strings.get(sid - standard::STANDARD_STRINGS).ok()
    }

    /// The glyph whose charset SID is `sid` (name-keyed fonts), used for
    /// standard-encoding accent composition.
    pub fn glyph_for_sid(&self, sid: u16) -> Result<Option<u16>> {
        if self.is_cid() {
            return Ok(None);
        }
        let table = self.charset_table()?;
        Ok(table.iter().position(|&s| s == sid).map(|g| g as u16))
    }

    /// `StdVW` from the (first) Private DICT.
    pub fn std_vw(&self) -> Option<f64> {
        match &self.keying {
            Keying::Name(p) => p.dict.number(op::STD_VW),
            Keying::Cid { fds, .. } => fds.iter().find_map(|f| f.private.dict.number(op::STD_VW)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fdselect3() {
        // ranges: [0 -> fd 0], [5 -> fd 2], sentinel 10
        let r = [0, 0, 0, 0, 5, 2];
        let s = FdSelect::Format3 {
            ranges: &r,
            count: 2,
            sentinel: 10,
        };
        assert_eq!(s.fd(0), Some(0));
        assert_eq!(s.fd(4), Some(0));
        assert_eq!(s.fd(5), Some(2));
        assert_eq!(s.fd(9), Some(2));
        assert_eq!(s.fd(10), None);
        let s = FdSelect::Format0(&[1, 2]);
        assert_eq!(s.fd(1), Some(2));
        assert_eq!(s.fd(2), None);
    }

    #[test]
    fn rejects_damage() {
        assert!(Cff::parse(&[]).is_err());
        assert!(Cff::parse(&[2, 0, 5, 1, 0]).is_err());
        assert!(Cff::parse(&[1, 0, 4, 1, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());
    }
}
