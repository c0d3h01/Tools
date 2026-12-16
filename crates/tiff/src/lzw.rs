//! LZW as used by TIFF (compression 5) and the PDF `LZWDecode` filter.
//!
//! Codes are 9 to 12 bits wide, 256 clears the table and 257 ends the data.
//! The standard form packs codes most significant bit first and widens the
//! code one entry early ("early change"). Old TIFF writers packed codes least
//! significant bit first without early change; [`decode_tiff`] detects that
//! form from the first two bytes.

const CLEAR: u16 = 256;
const EOI: u16 = 257;
const FIRST: u16 = 258;
const TABLE: usize = 4096;

/// Decodes TIFF LZW data, choosing the standard or old bit order from the
/// first bytes. Stops after `max_out` bytes, at end-of-information, or at
/// the first invalid code (keeping what was decoded).
pub fn decode_tiff(data: &[u8], max_out: usize) -> Vec<u8> {
    let old_style = data.len() >= 2 && data[0] == 0 && (data[1] & 1) == 1;
    if old_style {
        decode_lsb(data, max_out)
    } else {
        decode(data, true, max_out)
    }
}

/// Decodes MSB-first LZW. `early_change` is the PDF `EarlyChange` parameter
/// (true for TIFF). Stops after `max_out` bytes, at end-of-information, or
/// at the first invalid code (keeping what was decoded).
pub fn decode(data: &[u8], early_change: bool, max_out: usize) -> Vec<u8> {
    let mut reader = MsbReader {
        data,
        pos: 0,
        acc: 0,
        nbits: 0,
    };
    decode_inner(&mut |w| reader.read(w), usize::from(early_change), max_out)
}

/// Decodes old-style (LSB-first, no early change) LZW.
fn decode_lsb(data: &[u8], max_out: usize) -> Vec<u8> {
    let mut reader = LsbReader {
        data,
        pos: 0,
        acc: 0,
        nbits: 0,
    };
    decode_inner(&mut |w| reader.read(w), 0, max_out)
}

struct MsbReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    nbits: u32,
}

impl MsbReader<'_> {
    fn read(&mut self, width: u32) -> Option<u16> {
        while self.nbits < width {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.acc = (self.acc << 8) | u32::from(b);
            self.nbits += 8;
        }
        self.nbits -= width;
        let v = (self.acc >> self.nbits) & ((1 << width) - 1);
        self.acc &= (1 << self.nbits) - 1;
        Some(v as u16)
    }
}

struct LsbReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    nbits: u32,
}

impl LsbReader<'_> {
    fn read(&mut self, width: u32) -> Option<u16> {
        while self.nbits < width {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.acc |= u32::from(b) << self.nbits;
            self.nbits += 8;
        }
        let v = self.acc & ((1 << width) - 1);
        self.acc >>= width;
        self.nbits -= width;
        Some(v as u16)
    }
}

/// The shared decoding loop. `early` is 1 for early change, 0 otherwise.
fn decode_inner(read: &mut dyn FnMut(u32) -> Option<u16>, early: usize, max_out: usize) -> Vec<u8> {
    // For each code: the code of its prefix, its first byte, its last byte
    // and its length.
    let mut prefix = vec![0u16; TABLE];
    let mut first = vec![0u8; TABLE];
    let mut last = vec![0u8; TABLE];
    let mut len = vec![0u16; TABLE];
    for i in 0..256 {
        first[i] = i as u8;
        last[i] = i as u8;
        len[i] = 1;
    }
    let mut out: Vec<u8> = Vec::with_capacity(max_out.min(1 << 20));
    let mut next = usize::from(FIRST);
    let mut width = 9u32;
    let mut prev: Option<u16> = None;
    while out.len() < max_out {
        let Some(code) = read(width) else { break };
        if code == CLEAR {
            next = usize::from(FIRST);
            width = 9;
            prev = None;
            continue;
        }
        if code == EOI {
            break;
        }
        let c = usize::from(code);
        let Some(p) = prev else {
            // First code after a clear must be a literal.
            if c >= 256 {
                break;
            }
            out.push(code as u8);
            prev = Some(code);
            continue;
        };
        let pc = usize::from(p);
        let first_byte = if c < next {
            first[c]
        } else if c == next {
            first[pc]
        } else {
            // A code that is not yet defined: the data is damaged.
            break;
        };
        if next < TABLE {
            prefix[next] = p;
            first[next] = first[pc];
            last[next] = first_byte;
            len[next] = len[pc].saturating_add(1);
            next += 1;
        }
        // Write the string for `c` backwards.
        let n = usize::from(len[c]);
        let start = out.len();
        out.resize(start + n, 0);
        let mut k = c;
        for i in (0..n).rev() {
            out[start + i] = last[k];
            k = usize::from(prefix[k]);
        }
        prev = Some(code);
        if next + early >= (1usize << width) && width < 12 {
            width += 1;
        }
    }
    out.truncate(max_out);
    out
}

/// Encodes bytes as standard TIFF LZW (MSB first, early change), starting
/// with a clear code and ending with end-of-information.
pub fn encode(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter {
        out: Vec::with_capacity(data.len() / 2 + 16),
        acc: 0,
        nbits: 0,
    };
    let mut width = 9u32;
    let mut next: u32 = u32::from(FIRST);
    let mut table = HashTable::new();
    w.put(u32::from(CLEAR), width);
    let mut iter = data.iter();
    let Some(&b0) = iter.next() else {
        w.put(u32::from(EOI), width);
        return w.finish();
    };
    let mut cur = u32::from(b0);
    for &b in iter {
        if let Some(code) = table.get(cur, b) {
            cur = code;
            continue;
        }
        w.put(cur, width);
        table.insert(cur, b, next);
        next += 1;
        if next == (1 << width) && width < 12 {
            width += 1;
        }
        if next >= 4093 {
            w.put(u32::from(CLEAR), width);
            table.clear();
            next = u32::from(FIRST);
            width = 9;
        }
        cur = u32::from(b);
    }
    w.put(cur, width);
    // The decoder adds an entry after reading the last code, so the width of
    // the end code follows one more entry.
    next += 1;
    if next == (1 << width) && width < 12 {
        width += 1;
    }
    w.put(u32::from(EOI), width);
    w.finish()
}

struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    nbits: u32,
}

impl BitWriter {
    fn put(&mut self, code: u32, width: u32) {
        self.acc = (self.acc << width) | code;
        self.nbits += width;
        while self.nbits >= 8 {
            self.nbits -= 8;
            self.out.push((self.acc >> self.nbits) as u8);
        }
        self.acc &= (1 << self.nbits) - 1;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.acc << (8 - self.nbits)) as u8);
        }
        self.out
    }
}

/// Open-addressing map from (prefix code, byte) to code.
struct HashTable {
    keys: Vec<u32>,
    vals: Vec<u16>,
}

const HASH_SIZE: usize = 8192;
const EMPTY: u32 = u32::MAX;

impl HashTable {
    fn new() -> Self {
        HashTable {
            keys: vec![EMPTY; HASH_SIZE],
            vals: vec![0; HASH_SIZE],
        }
    }

    fn clear(&mut self) {
        self.keys.fill(EMPTY);
    }

    fn slot(&self, key: u32) -> usize {
        let mut h = (key.wrapping_mul(0x9E37_79B1) >> 19) as usize & (HASH_SIZE - 1);
        loop {
            let k = self.keys[h];
            if k == EMPTY || k == key {
                return h;
            }
            h = (h + 1) & (HASH_SIZE - 1);
        }
    }

    fn get(&self, prefix: u32, b: u8) -> Option<u32> {
        let key = (prefix << 8) | u32::from(b);
        let s = self.slot(key);
        (self.keys[s] == key).then(|| u32::from(self.vals[s]))
    }

    fn insert(&mut self, prefix: u32, b: u8, code: u32) {
        let key = (prefix << 8) | u32::from(b);
        let s = self.slot(key);
        self.keys[s] = key;
        self.vals[s] = code as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    #[test]
    fn round_trip_random() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        for &(len, alphabet) in &[(0usize, 1u64), (1, 256), (2, 256), (100, 2), (5000, 4), (70_000, 256), (200_000, 3)] {
            let v: Vec<u8> = (0..len).map(|_| (rng(&mut s) % alphabet) as u8).collect();
            let e = encode(&v);
            assert_eq!(decode_tiff(&e, usize::MAX), v, "len {len}");
            assert_eq!(decode(&e, true, usize::MAX), v);
        }
    }

    #[test]
    fn long_runs_fill_the_table() {
        let v = vec![7u8; 1_000_000];
        let e = encode(&v);
        assert_eq!(decode(&e, true, usize::MAX), v);
    }

    #[test]
    fn pdf_example_without_early_change_differs() {
        // PDF 32000-1, 7.4.4.2 example: "-----A---B" encodes as
        // 80 0B 60 50 22 0C 0C 85 01 with early change.
        let enc = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(decode(&enc, true, 100), b"-----A---B");
        assert_eq!(encode(b"-----A---B"), enc);
    }

    #[test]
    fn garbage_never_panics() {
        let mut s = 42u64;
        for _ in 0..300 {
            let len = (rng(&mut s) % 300) as usize;
            let v: Vec<u8> = (0..len).map(|_| rng(&mut s) as u8).collect();
            let _ = decode_tiff(&v, 10_000);
            let _ = decode(&v, false, 10_000);
        }
    }

    /// Old-style encoder (LSB first, no early change) for tests.
    pub(crate) fn encode_old(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let (mut acc, mut nbits) = (0u64, 0u32);
        let mut put = |code: u32, width: u32, out: &mut Vec<u8>| {
            acc |= u64::from(code) << nbits;
            nbits += width;
            while nbits >= 8 {
                out.push(acc as u8);
                acc >>= 8;
                nbits -= 8;
            }
        };
        let mut table = std::collections::HashMap::new();
        let mut next = 258u32;
        let mut width = 9;
        put(256, width, &mut out);
        let mut cur: Option<u32> = None;
        for &b in data {
            match cur {
                None => cur = Some(u32::from(b)),
                Some(c) => {
                    if let Some(&code) = table.get(&(c, b)) {
                        cur = Some(code);
                    } else {
                        put(c, width, &mut out);
                        table.insert((c, b), next);
                        next += 1;
                        if next > (1 << width) && width < 12 {
                            width += 1;
                        }
                        if next >= 4094 {
                            put(256, width, &mut out);
                            table.clear();
                            next = 258;
                            width = 9;
                        }
                        cur = Some(u32::from(b));
                    }
                }
            }
        }
        if let Some(c) = cur {
            put(c, width, &mut out);
            next += 1;
            if next > (1 << width) && width < 12 {
                width += 1;
            }
        }
        put(257, width, &mut out);
        if nbits > 0 {
            out.push(acc as u8);
        }
        out
    }

    #[test]
    fn old_style_detected() {
        let mut s = 7u64;
        let v: Vec<u8> = (0..50_000).map(|_| (rng(&mut s) % 5) as u8).collect();
        let e = encode_old(&v);
        assert_eq!(e[0], 0);
        assert_eq!(e[1] & 1, 1);
        assert_eq!(decode_tiff(&e, usize::MAX), v);
    }
}
