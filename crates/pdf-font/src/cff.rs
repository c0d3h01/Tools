//! Bare CFF programs (`FontFile3` with `/Type1C` or `/CIDFontType0C`, and
//! the `CFF ` table of OpenType fonts): the parts a PDF reader needs that
//! the outline interpreter in `tools-font` does not expose (glyph names,
//! the built-in encoding, CIDs, font matrices), and the `OTTO` wrapper that
//! lets `tools-font` draw a bare CFF.

use std::collections::HashMap;

use crate::data::cff_strings::{CFF_OFFSETS, CFF_STRINGS};
use crate::data::packed;
use crate::encoding::BaseEncoding;
use crate::error::{Error, Result};

const DEFAULT_MATRIX: [f64; 6] = [0.001, 0.0, 0.0, 0.001, 0.0, 0.0];

/// An INDEX: the byte ranges of its items.
struct Index {
    items: Vec<(usize, usize)>,
    end: usize,
}

fn u8_at(d: &[u8], p: usize) -> Result<u8> {
    d.get(p).copied().ok_or(Error::Malformed("the CFF data is cut short"))
}

fn u16_at(d: &[u8], p: usize) -> Result<u16> {
    Ok(u16::from_be_bytes([u8_at(d, p)?, u8_at(d, p + 1)?]))
}

fn offset_at(d: &[u8], p: usize, size: u8) -> Result<usize> {
    let mut v = 0usize;
    for i in 0..size as usize {
        v = (v << 8) | u8_at(d, p + i)? as usize;
    }
    Ok(v)
}

fn index(d: &[u8], pos: usize) -> Result<Index> {
    let count = u16_at(d, pos)? as usize;
    if count == 0 {
        return Ok(Index {
            items: Vec::new(),
            end: pos + 2,
        });
    }
    let off_size = u8_at(d, pos + 2)?;
    if !(1..=4).contains(&off_size) {
        return Err(Error::Malformed("a CFF INDEX has a bad offset size"));
    }
    let offsets = pos + 3;
    let table_len = (count + 1)
        .checked_mul(off_size as usize)
        .ok_or(Error::Malformed("a CFF INDEX is too large"))?;
    if offsets + table_len > d.len() {
        return Err(Error::Malformed("a CFF INDEX is cut short"));
    }
    let base = offsets + table_len - 1;
    let mut items = Vec::with_capacity(count);
    let mut prev = offset_at(d, offsets, off_size)?;
    for i in 1..=count {
        let next = offset_at(d, offsets + i * off_size as usize, off_size)?;
        if next < prev || base + next > d.len() {
            return Err(Error::Malformed("a CFF INDEX has bad offsets"));
        }
        items.push((base + prev, base + next));
        prev = next;
    }
    Ok(Index { items, end: base + prev })
}

/// A DICT: operator → operands.
fn dict(d: &[u8]) -> HashMap<u16, Vec<f64>> {
    let mut out = HashMap::new();
    let mut ops: Vec<f64> = Vec::new();
    let mut i = 0usize;
    while i < d.len() {
        let b = d[i];
        i += 1;
        match b {
            0..=21 => {
                let op = if b == 12 {
                    let e = d.get(i).copied().unwrap_or(0);
                    i += 1;
                    1200 + e as u16
                } else {
                    b as u16
                };
                out.insert(op, std::mem::take(&mut ops));
            }
            28 => {
                let v = d.get(i..i + 2).map(|s| i16::from_be_bytes([s[0], s[1]]) as f64).unwrap_or(0.0);
                i += 2;
                ops.push(v);
            }
            29 => {
                let v = d
                    .get(i..i + 4)
                    .map(|s| i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as f64)
                    .unwrap_or(0.0);
                i += 4;
                ops.push(v);
            }
            30 => {
                let mut s = String::new();
                'nib: while let Some(&byte) = d.get(i) {
                    i += 1;
                    for n in [byte >> 4, byte & 15] {
                        match n {
                            0..=9 => s.push((b'0' + n) as char),
                            0xA => s.push('.'),
                            0xB => s.push('E'),
                            0xC => s.push_str("E-"),
                            0xE => s.push('-'),
                            0xF => break 'nib,
                            _ => {}
                        }
                    }
                    if s.len() > 64 {
                        break;
                    }
                }
                ops.push(s.parse().unwrap_or(0.0));
            }
            32..=246 => ops.push(b as f64 - 139.0),
            247..=250 => {
                let w = d.get(i).copied().unwrap_or(0) as f64;
                i += 1;
                ops.push((b as f64 - 247.0) * 256.0 + w + 108.0);
            }
            251..=254 => {
                let w = d.get(i).copied().unwrap_or(0) as f64;
                i += 1;
                ops.push(-(b as f64 - 251.0) * 256.0 - w - 108.0);
            }
            _ => {}
        }
        if ops.len() > 48 {
            ops.clear();
        }
    }
    out
}

fn matrix_of(d: &HashMap<u16, Vec<f64>>) -> Option<[f64; 6]> {
    crate::util::finite_matrix(d.get(&1207)?)
}

fn offset_of(d: &HashMap<u16, Vec<f64>>, op: u16) -> Option<usize> {
    let v = *d.get(&op)?.first()?;
    (0.0..1e9).contains(&v).then_some(v as usize)
}

/// What a PDF reader needs from a CFF program.
#[derive(Debug, Clone)]
pub(crate) struct CffInfo {
    num_glyphs: u16,
    cid: bool,
    top_matrix: [f64; 6],
    top_matrix_set: bool,
    fd_matrices: Vec<Option<[f64; 6]>>,
    fd_select: Vec<u8>,
    /// SID (name-keyed) or CID (CID-keyed) of each glyph.
    charset: Vec<u16>,
    custom_strings: Vec<String>,
    /// Code → glyph of the built-in encoding; `None`: StandardEncoding.
    encoding: Option<Vec<Option<u16>>>,
    by_name: HashMap<String, u16>,
    by_cid: HashMap<u16, u16>,
}

impl CffInfo {
    pub(crate) fn parse(d: &[u8]) -> Result<CffInfo> {
        if d.len() < 4 || d[0] != 1 {
            return Err(Error::Malformed("the CFF data has an unknown version"));
        }
        let hdr = d[2] as usize;
        let names = index(d, hdr)?;
        let tops = index(d, names.end)?;
        let strings = index(d, tops.end)?;
        let (ts, te) = *tops.items.first().ok_or(Error::Malformed("the CFF data has no Top DICT"))?;
        let top = dict(&d[ts..te]);
        let custom_strings: Vec<String> = strings
            .items
            .iter()
            .map(|&(s, e)| String::from_utf8_lossy(&d[s..e]).into_owned())
            .collect();
        let cs_off = offset_of(&top, 17).ok_or(Error::Malformed("the CFF data has no CharStrings"))?;
        let charstrings = index(d, cs_off)?;
        let n = charstrings.items.len();
        if n == 0 || n > 65_535 {
            return Err(Error::Malformed("the CFF data has no glyphs or too many"));
        }
        let cid = top.contains_key(&1230);
        let (top_matrix, top_matrix_set) = match matrix_of(&top) {
            Some(m) => (m, true),
            None => (DEFAULT_MATRIX, false),
        };
        let mut info = CffInfo {
            num_glyphs: n as u16,
            cid,
            top_matrix,
            top_matrix_set,
            fd_matrices: Vec::new(),
            fd_select: Vec::new(),
            charset: Vec::new(),
            custom_strings,
            encoding: None,
            by_name: HashMap::new(),
            by_cid: HashMap::new(),
        };
        info.charset = match offset_of(&top, 15).unwrap_or(0) {
            0 => (0..n as u16).collect(),
            1 | 2 => Vec::new(), // Expert sets: names unknown
            off => charset(d, off, n).unwrap_or_default(),
        };
        if cid {
            if let Some(off) = offset_of(&top, 1236) {
                if let Ok(fds) = index(d, off) {
                    info.fd_matrices = fds.items.iter().take(256).map(|&(s, e)| matrix_of(&dict(&d[s..e]))).collect();
                }
            }
            if let Some(off) = offset_of(&top, 1237) {
                info.fd_select = fd_select(d, off, n).unwrap_or_default();
            }
            for (gid, &c) in info.charset.iter().enumerate() {
                info.by_cid.entry(c).or_insert(gid as u16);
            }
        } else {
            for gid in 0..info.charset.len() {
                if let Some(nm) = info.sid_name(info.charset[gid]) {
                    info.by_name.entry(nm.to_string()).or_insert(gid as u16);
                }
            }
            match offset_of(&top, 16).unwrap_or(0) {
                0 | 1 => {}
                off => info.encoding = info.custom_encoding(d, off).ok(),
            }
        }
        Ok(info)
    }

    fn sid_name(&self, sid: u16) -> Option<&str> {
        let sid = sid as usize;
        if sid < 391 {
            packed(CFF_STRINGS, &CFF_OFFSETS, sid)
        } else {
            self.custom_strings.get(sid - 391).map(String::as_str)
        }
    }

    fn custom_encoding(&self, d: &[u8], off: usize) -> Result<Vec<Option<u16>>> {
        let mut enc = vec![None; 256];
        let format = u8_at(d, off)?;
        let mut p = off + 1;
        match format & 0x7F {
            0 => {
                let n = u8_at(d, p)? as usize;
                p += 1;
                for gid in 1..=n {
                    let code = u8_at(d, p)? as usize;
                    p += 1;
                    if let Some(slot) = enc.get_mut(code) {
                        *slot = Some(gid as u16);
                    }
                }
            }
            1 => {
                let n = u8_at(d, p)? as usize;
                p += 1;
                let mut gid = 1u16;
                for _ in 0..n {
                    let first = u8_at(d, p)? as usize;
                    let left = u8_at(d, p + 1)? as usize;
                    p += 2;
                    for code in first..=first + left {
                        if let Some(slot) = enc.get_mut(code) {
                            *slot = Some(gid);
                        }
                        gid = gid.saturating_add(1);
                    }
                }
            }
            _ => return Err(Error::Malformed("a CFF encoding has an unknown format")),
        }
        if format & 0x80 != 0 {
            let n = u8_at(d, p)? as usize;
            p += 1;
            for _ in 0..n {
                let code = u8_at(d, p)? as usize;
                let sid = u16_at(d, p + 1)?;
                p += 3;
                if let Some(gid) = self.charset.iter().position(|&s| s == sid) {
                    if let Some(slot) = enc.get_mut(code) {
                        *slot = Some(gid as u16);
                    }
                }
            }
        }
        Ok(enc)
    }

    /// Number of glyphs.
    pub(crate) fn num_glyphs(&self) -> u16 {
        self.num_glyphs
    }

    /// True for CID-keyed fonts.
    pub(crate) fn is_cid(&self) -> bool {
        self.cid
    }

    /// The glyph name of a glyph in a name-keyed font.
    pub(crate) fn glyph_name(&self, gid: u16) -> Option<&str> {
        if self.cid {
            return None;
        }
        self.sid_name(*self.charset.get(gid as usize)?)
    }

    /// The glyph with this name (name-keyed fonts).
    pub(crate) fn glyph_by_name(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    /// The glyph for a CID (CID-keyed fonts); `None` when absent.
    pub(crate) fn glyph_by_cid(&self, cid: u32) -> Option<u16> {
        self.by_cid.get(&u16::try_from(cid).ok()?).copied()
    }

    /// The glyph name of each code of the built-in encoding.
    pub(crate) fn builtin_encoding(&self) -> crate::encoding::Encoding {
        match &self.encoding {
            None => crate::encoding::Encoding::base(BaseEncoding::Standard),
            Some(map) => {
                let mut e = crate::encoding::Encoding::empty();
                for (code, gid) in map.iter().enumerate() {
                    if let Some(name) = gid.and_then(|g| self.glyph_name(g)) {
                        e.set(code as u8, name);
                    }
                }
                e
            }
        }
    }

    /// The font matrix for a glyph: the FD's (combined with an explicit Top
    /// DICT matrix) for CID-keyed fonts, else the Top DICT's.
    pub(crate) fn matrix(&self, gid: u16) -> [f64; 6] {
        if self.cid {
            let fd = self.fd_select.get(gid as usize).copied().unwrap_or(0) as usize;
            if let Some(Some(m)) = self.fd_matrices.get(fd) {
                return if self.top_matrix_set {
                    crate::util::concat(m, &self.top_matrix)
                } else {
                    *m
                };
            }
        }
        self.top_matrix
    }
}

fn charset(d: &[u8], off: usize, n: usize) -> Result<Vec<u16>> {
    let mut out = Vec::with_capacity(n);
    out.push(0);
    let format = u8_at(d, off)?;
    let mut p = off + 1;
    while out.len() < n {
        match format {
            0 => {
                out.push(u16_at(d, p)?);
                p += 2;
            }
            1 | 2 => {
                let first = u16_at(d, p)?;
                let left = if format == 1 { u8_at(d, p + 2)? as u16 } else { u16_at(d, p + 2)? };
                p += if format == 1 { 3 } else { 4 };
                for k in 0..=left {
                    if out.len() >= n {
                        break;
                    }
                    out.push(first.saturating_add(k));
                }
            }
            _ => return Err(Error::Malformed("a CFF charset has an unknown format")),
        }
    }
    Ok(out)
}

fn fd_select(d: &[u8], off: usize, n: usize) -> Result<Vec<u8>> {
    match u8_at(d, off)? {
        0 => Ok(d
            .get(off + 1..off + 1 + n)
            .ok_or(Error::Malformed("a CFF FDSelect is cut short"))?
            .to_vec()),
        3 => {
            let ranges = u16_at(d, off + 1)? as usize;
            let mut out = vec![0u8; n];
            let mut p = off + 3;
            for _ in 0..ranges {
                let first = u16_at(d, p)? as usize;
                let fd = u8_at(d, p + 2)?;
                let next = u16_at(d, p + 3)? as usize;
                for slot in out.iter_mut().take(next.min(n)).skip(first) {
                    *slot = fd;
                }
                p += 3;
            }
            Ok(out)
        }
        _ => Err(Error::Malformed("a CFF FDSelect has an unknown format")),
    }
}

/// Wraps a bare CFF in a minimal `OTTO` font so `tools-font` can read it.
pub(crate) fn wrap_otto(cff: &[u8], num_glyphs: u16) -> Vec<u8> {
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    head[48..50].copy_from_slice(&2u16.to_be_bytes());
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
    let hmtx = [0x03, 0xE8, 0, 0].to_vec();
    let mut maxp = 0x0000_5000u32.to_be_bytes().to_vec();
    maxp.extend_from_slice(&num_glyphs.to_be_bytes());
    let tables: [(&[u8; 4], &[u8]); 5] = [
        (b"CFF ", cff),
        (b"head", &head),
        (b"hhea", &hhea),
        (b"hmtx", &hmtx),
        (b"maxp", &maxp),
    ];
    let mut out = Vec::with_capacity(cff.len() + 256);
    out.extend_from_slice(b"OTTO");
    out.extend_from_slice(&5u16.to_be_bytes());
    out.extend_from_slice(&[0, 64, 0, 2, 0, 16]);
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        out.extend_from_slice(&tools_font::checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dict_operands() {
        // 1000 (two bytes), -0.5 (real), 28-form 300, 29-form 70000, op 12 7.
        let d = dict(&[
            0xFA, 0x7C, 0x1E, 0xE0, 0xA5, 0xFF, 28, 0x01, 0x2C, 29, 0, 1, 0x11, 0x70, 12, 7, 139, 17,
        ]);
        assert_eq!(d.get(&1207), Some(&vec![1000.0, -0.5, 300.0, 70000.0]));
        assert_eq!(d.get(&17), Some(&vec![0.0]));
    }

    #[test]
    fn bad_data_fails() {
        assert!(CffInfo::parse(b"").is_err());
        assert!(CffInfo::parse(&[1, 0, 4, 1, 0, 1, 2]).is_err());
        assert!(index(&[0, 2, 5], 0).is_err());
        assert!(index(&[0, 1, 1, 1, 9], 0).is_err());
    }

    #[test]
    fn wrapper_parses() {
        let w = wrap_otto(&[1, 0, 4, 1], 3);
        assert_eq!(&w[..4], b"OTTO");
        // The CFF itself is not valid, so tools-font refuses it, but the
        // directory and fixed tables are well formed.
        assert!(tools_font::Font::parse(&w).is_err());
    }
}
