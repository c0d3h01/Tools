//! DEFLATE decoder (RFC 1951 §3.2).

use crate::bits::BitReader;
use crate::tables::{CLEN_ORDER, DIST_BASE, DIST_EXTRA, FIXED_DIST, FIXED_LIT, LEN_BASE, LEN_EXTRA};
use crate::Error;

const KIND_LEAF: u32 = 0;
const KIND_SUB: u32 = 1;
const KIND_INVALID: u32 = 2;
const INVALID: u32 = KIND_INVALID << 8;

const LIT_ROOT: u32 = 10;
const DIST_ROOT: u32 = 8;
const CLEN_ROOT: u32 = 7;

/// Which code a table is for; decides which incomplete sets are allowed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeKind {
    CodeLengths,
    Literals,
    Distances,
}

/// A two-level Huffman decoding table.
pub(crate) struct Table {
    entries: Vec<u32>,
    root: u32,
}

impl Table {
    fn new(root: u32) -> Self {
        Table { entries: Vec::new(), root }
    }

    /// Builds the table from code lengths (0 = unused symbol).
    fn build(&mut self, lens: &[u8], kind: CodeKind) -> Result<(), Error> {
        let mut count = [0u32; 16];
        for &l in lens {
            if l > 15 {
                return Err(Error::Corrupt("code length over 15"));
            }
            count[l as usize] += 1;
        }
        count[0] = 0;
        let used: u32 = count.iter().sum();
        let mut left: i64 = 1;
        for &c in &count[1..] {
            left = left * 2 - c as i64;
            if left < 0 {
                return Err(Error::Corrupt("over-subscribed Huffman code"));
            }
        }
        if used == 0 {
            match kind {
                CodeKind::Distances => {}
                CodeKind::CodeLengths => return Err(Error::Corrupt("empty code-length code")),
                CodeKind::Literals => return Err(Error::Corrupt("empty literal/length code")),
            }
        } else if left > 0 {
            let single_one_bit = used == 1 && count[1] == 1;
            if kind == CodeKind::CodeLengths || !single_one_bit {
                return Err(Error::Corrupt("incomplete Huffman code"));
            }
        }

        let root = self.root;
        let root_size = 1usize << root;
        self.entries.clear();
        self.entries.resize(root_size, INVALID);

        // Canonical first code per length.
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + count[len - 1]) << 1;
            next[len] = code;
        }

        // Assign codes, bit-reversed for LSB-first lookup.
        let mut codes = [0u16; 320];
        for (sym, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            if let Some(slot) = codes.get_mut(sym) {
                *slot = reverse(c, l as u32) as u16;
            }
        }

        // Subtable widths per root prefix.
        let mut sub_bits = vec![0u8; root_size];
        for (sym, &l) in lens.iter().enumerate() {
            let l = l as u32;
            if l > root {
                let prefix = codes[sym] as usize & (root_size - 1);
                let w = (l - root) as u8;
                if sub_bits[prefix] < w {
                    sub_bits[prefix] = w;
                }
            }
        }
        for (prefix, &w) in sub_bits.iter().enumerate() {
            if w > 0 {
                let off = self.entries.len() as u32;
                self.entries[prefix] = (off << 16) | ((w as u32) << 12) | (KIND_SUB << 8) | root;
                self.entries.resize(self.entries.len() + (1usize << w), INVALID);
            }
        }

        for (sym, &l) in lens.iter().enumerate() {
            let l = l as u32;
            if l == 0 {
                continue;
            }
            let rc = codes[sym] as usize;
            let leaf = ((sym as u32) << 16) | (KIND_LEAF << 8) | l;
            if l <= root {
                let mut i = rc;
                while i < root_size {
                    self.entries[i] = leaf;
                    i += 1 << l;
                }
            } else {
                let prefix = rc & (root_size - 1);
                let sub = self.entries[prefix];
                let off = (sub >> 16) as usize;
                let w = (sub >> 12) & 15;
                let step = 1usize << (l - root);
                let mut i = rc >> root;
                let size = 1usize << w;
                while i < size {
                    if let Some(e) = self.entries.get_mut(off + i) {
                        *e = leaf;
                    }
                    i += step;
                }
            }
        }
        Ok(())
    }
}

fn reverse(code: u32, len: u32) -> u32 {
    code.reverse_bits() >> (32 - len)
}

/// Decodes one symbol.
#[inline]
fn decode(br: &mut BitReader<'_>, t: &Table) -> Result<u32, Error> {
    if br.available() < 15 {
        br.refill();
    }
    let bits = br.peek();
    let mask = (1u64 << t.root) - 1;
    let mut e = *t.entries.get((bits & mask) as usize).unwrap_or(&INVALID);
    if (e >> 8) & 3 == KIND_SUB {
        let w = (e >> 12) & 15;
        let off = (e >> 16) as usize;
        let idx = off + ((bits >> t.root) & ((1u64 << w) - 1)) as usize;
        e = *t.entries.get(idx).unwrap_or(&INVALID);
    }
    let len = e & 0xFF;
    if (e >> 8) & 3 == KIND_INVALID {
        // An invalid slot may only be reached because the input ran out and
        // the padding zeros happened to point at it.
        return Err(if br.available() < 15 && br_exhausted(br) {
            Error::UnexpectedEof
        } else {
            Error::Corrupt("invalid Huffman code")
        });
    }
    if len > br.available() {
        return Err(Error::UnexpectedEof);
    }
    br.consume(len);
    Ok(e >> 16)
}

fn br_exhausted(br: &BitReader<'_>) -> bool {
    br.byte_pos() + (br.available() as usize).div_ceil(8) >= br.data().len()
}

/// Decoder state for one call.
pub(crate) struct Inflater<'a> {
    br: BitReader<'a>,
    pub(crate) out: Vec<u8>,
    limit: usize,
    lit: Table,
    dist: Table,
    clen: Table,
}

impl<'a> Inflater<'a> {
    pub(crate) fn new(data: &'a [u8], limit: Option<usize>) -> Self {
        let limit = limit.unwrap_or(usize::MAX);
        let guess = data.len().saturating_mul(4).clamp(64, 64 << 20).min(limit);
        Inflater {
            br: BitReader::new(data),
            out: Vec::with_capacity(guess),
            limit,
            lit: Table::new(LIT_ROOT),
            dist: Table::new(DIST_ROOT),
            clen: Table::new(CLEN_ROOT),
        }
    }

    /// Input bytes used so far.
    pub(crate) fn consumed(&self) -> usize {
        self.br.byte_pos()
    }

    /// Decodes blocks until the final one ends.
    pub(crate) fn run(&mut self) -> Result<(), Error> {
        loop {
            let hdr = self.br.bits(3).ok_or(Error::UnexpectedEof)?;
            let last = hdr & 1 == 1;
            match hdr >> 1 {
                0 => self.stored()?,
                1 => {
                    self.lit.build(&FIXED_LIT, CodeKind::Literals)?;
                    self.dist.build(&FIXED_DIST, CodeKind::Distances)?;
                    self.codes()?;
                }
                2 => {
                    self.dynamic_header()?;
                    self.codes()?;
                }
                _ => return Err(Error::Corrupt("invalid block type")),
            }
            if last {
                return Ok(());
            }
        }
    }

    fn room(&self, n: usize) -> Result<(), Error> {
        match self.out.len().checked_add(n) {
            Some(t) if t <= self.limit => Ok(()),
            _ => Err(Error::TooLarge),
        }
    }

    fn stored(&mut self) -> Result<(), Error> {
        let p = self.br.align_to_byte();
        let data = self.br.data();
        let hdr = data.get(p..p + 4).ok_or(Error::UnexpectedEof)?;
        let len = u16::from_le_bytes([hdr[0], hdr[1]]);
        let nlen = u16::from_le_bytes([hdr[2], hdr[3]]);
        if len != !nlen {
            return Err(Error::Corrupt("stored block length check failed"));
        }
        let start = p + 4;
        let len = len as usize;
        let avail = data.len().saturating_sub(start).min(len);
        self.room(avail)?;
        if let Some(s) = data.get(start..start + avail) {
            self.out.extend_from_slice(s);
        }
        if avail < len {
            self.br.seek(data.len());
            return Err(Error::UnexpectedEof);
        }
        self.br.seek(start + len);
        Ok(())
    }

    fn dynamic_header(&mut self) -> Result<(), Error> {
        let eof = Error::UnexpectedEof;
        let hlit = self.br.bits(5).ok_or(eof.clone())? as usize + 257;
        let hdist = self.br.bits(5).ok_or(eof.clone())? as usize + 1;
        let hclen = self.br.bits(4).ok_or(eof.clone())? as usize + 4;
        if hlit > 286 {
            return Err(Error::Corrupt("too many literal/length codes"));
        }
        if hdist > 30 {
            return Err(Error::Corrupt("too many distance codes"));
        }
        let mut cl = [0u8; 19];
        for &i in &CLEN_ORDER[..hclen] {
            cl[i] = self.br.bits(3).ok_or(eof.clone())? as u8;
        }
        self.clen.build(&cl, CodeKind::CodeLengths)?;

        let total = hlit + hdist;
        let mut lens = [0u8; 286 + 30];
        let mut i = 0;
        while i < total {
            let sym = decode(&mut self.br, &self.clen)?;
            let (val, n) = match sym {
                0..=15 => (sym as u8, 1),
                16 => {
                    if i == 0 {
                        return Err(Error::Corrupt("repeat with no previous length"));
                    }
                    let r = self.br.bits(2).ok_or(eof.clone())? as usize + 3;
                    (lens[i - 1], r)
                }
                17 => (0, self.br.bits(3).ok_or(eof.clone())? as usize + 3),
                18 => (0, self.br.bits(7).ok_or(eof.clone())? as usize + 11),
                _ => return Err(Error::Corrupt("invalid code-length symbol")),
            };
            if i + n > total {
                return Err(Error::Corrupt("code lengths run past the end"));
            }
            lens[i..i + n].fill(val);
            i += n;
        }
        if lens[256] == 0 {
            return Err(Error::Corrupt("missing end-of-block code"));
        }
        self.lit.build(&lens[..hlit], CodeKind::Literals)?;
        self.dist.build(&lens[hlit..total], CodeKind::Distances)?;
        Ok(())
    }

    /// Decodes literal/length and distance codes until end of block.
    fn codes(&mut self) -> Result<(), Error> {
        let eof = Error::UnexpectedEof;
        loop {
            self.br.refill();
            let sym = decode(&mut self.br, &self.lit)?;
            if sym < 256 {
                if self.out.len() >= self.limit {
                    return Err(Error::TooLarge);
                }
                self.out.push(sym as u8);
                continue;
            }
            if sym == 256 {
                return Ok(());
            }
            let li = (sym - 257) as usize;
            let (base, extra) = match (LEN_BASE.get(li), LEN_EXTRA.get(li)) {
                (Some(&b), Some(&e)) => (b as usize, e as u32),
                _ => return Err(Error::Corrupt("invalid literal/length code")),
            };
            let len = base + self.br.bits(extra).ok_or(eof.clone())? as usize;
            let ds = decode(&mut self.br, &self.dist)? as usize;
            let (dbase, dextra) = match (DIST_BASE.get(ds), DIST_EXTRA.get(ds)) {
                (Some(&b), Some(&e)) => (b as usize, e as u32),
                _ => return Err(Error::Corrupt("invalid distance code")),
            };
            let dist = dbase + self.br.bits(dextra).ok_or(eof.clone())? as usize;
            if dist > self.out.len() {
                return Err(Error::Corrupt("distance too far back"));
            }
            self.room(len)?;
            let start = self.out.len() - dist;
            if dist >= len {
                self.out.extend_from_within(start..start + len);
            } else {
                let mut left = len;
                while left > 0 {
                    let n = left.min(self.out.len() - start);
                    self.out.extend_from_within(start..start + n);
                    left -= n;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(lens: &[u8], kind: CodeKind) -> Result<Table, Error> {
        let mut t = Table::new(LIT_ROOT);
        t.build(lens, kind)?;
        Ok(t)
    }

    #[test]
    fn tree_validation() {
        // Complete.
        assert!(build(&[1, 1], CodeKind::Literals).is_ok());
        assert!(build(&[2, 2, 2, 2], CodeKind::CodeLengths).is_ok());
        // Over-subscribed.
        assert!(build(&[1, 1, 1], CodeKind::Literals).is_err());
        // Incomplete with more than one code.
        assert!(build(&[2, 2, 2], CodeKind::Literals).is_err());
        // Single code of length 1: allowed for literals/distances only.
        assert!(build(&[0, 1], CodeKind::Distances).is_ok());
        assert!(build(&[1], CodeKind::Literals).is_ok());
        assert!(build(&[1], CodeKind::CodeLengths).is_err());
        // Single code of length 2 is not allowed.
        assert!(build(&[2], CodeKind::Distances).is_err());
        // Empty distance code is allowed, others not.
        assert!(build(&[0, 0], CodeKind::Distances).is_ok());
        assert!(build(&[0, 0], CodeKind::CodeLengths).is_err());
    }

    #[test]
    fn long_codes_use_subtables() {
        // A complete code with lengths up to 15.
        let mut lens = vec![0u8; 16];
        for (i, l) in lens.iter_mut().enumerate().take(15) {
            *l = (i + 1) as u8;
        }
        lens[15] = 15;
        let t = build(&lens, CodeKind::Literals).unwrap();
        assert!(t.entries.len() > 1 << LIT_ROOT);
    }
}
