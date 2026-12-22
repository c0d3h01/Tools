//! Huffman tables: canonical code generation (T.81 Annex C), fast decoding
//! (F.2.2.3 with a lookahead table), encoding tables, and optimal
//! length-limited code construction (Annex K.2).

use crate::bits::BitReader;
use crate::error::{invalid, Error};

/// Number of bits resolved by one table lookup.
const LOOKAHEAD: u32 = 9;

/// A Huffman table ready for decoding.
#[derive(Clone)]
pub(crate) struct Decoder {
    /// Indexed by the next `LOOKAHEAD` bits: `(length << 8) | symbol`, or 0
    /// when the code is longer than `LOOKAHEAD` bits.
    lookup: Vec<u16>,
    /// Largest code of each length 1..=16, or -1 when there is none.
    maxcode: [i32; 17],
    /// `values[code + valoffset[len]]` is the symbol of a `len`-bit code.
    valoffset: [i32; 17],
    values: Vec<u8>,
}

/// Generates the canonical code lengths and codes of C.2 from the BITS list.
/// Fails when the counts over-subscribe the code space.
fn canonical(bits: &[u8; 16], count: usize) -> Result<Vec<(u8, u16)>, Error> {
    let mut out = Vec::with_capacity(count);
    let mut code: u32 = 0;
    for len in 1..=16u32 {
        let n = u32::from(bits[(len - 1) as usize]);
        for _ in 0..n {
            if code >= (1 << len) {
                return Err(invalid("a Huffman table has more codes than fit"));
            }
            out.push((len as u8, code as u16));
            code += 1;
        }
        code <<= 1;
    }
    Ok(out)
}

impl Decoder {
    /// Builds a decoding table from the 16 code counts and the symbols.
    pub fn new(bits: &[u8; 16], values: &[u8]) -> Result<Self, Error> {
        let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
        if total > 256 || total != values.len() {
            return Err(invalid("a Huffman table has the wrong number of symbols"));
        }
        let codes = canonical(bits, total)?;
        let mut lookup = vec![0u16; 1 << LOOKAHEAD];
        let mut maxcode = [-1i32; 17];
        let mut valoffset = [0i32; 17];
        let mut k = 0usize;
        for len in 1..=16usize {
            let n = usize::from(bits[len - 1]);
            if n > 0 {
                let first = i32::from(codes.get(k).map_or(0, |c| c.1));
                valoffset[len] = k as i32 - first;
                maxcode[len] = first + n as i32 - 1;
            }
            k += n;
        }
        for (i, &(len, code)) in codes.iter().enumerate() {
            let len = u32::from(len);
            if len <= LOOKAHEAD {
                let shift = LOOKAHEAD - len;
                let start = usize::from(code) << shift;
                let sym = values.get(i).copied().unwrap_or(0);
                let entry = ((len as u16) << 8) | u16::from(sym);
                for slot in lookup.iter_mut().skip(start).take(1 << shift) {
                    *slot = entry;
                }
            }
        }
        Ok(Decoder {
            lookup,
            maxcode,
            valoffset,
            values: values.to_vec(),
        })
    }

    /// Decodes one symbol, or `None` when the bits match no code.
    #[inline]
    pub fn decode(&self, r: &mut BitReader) -> Option<u8> {
        let look = r.peek(16);
        let e = self.lookup.get((look >> (16 - LOOKAHEAD)) as usize).copied().unwrap_or(0);
        if e != 0 {
            r.consume(u32::from(e >> 8));
            return Some(e as u8);
        }
        for len in (LOOKAHEAD + 1)..=16 {
            let code = (look >> (16 - len)) as i32;
            if code <= self.maxcode[len as usize] {
                r.consume(len);
                let idx = code + self.valoffset[len as usize];
                return usize::try_from(idx).ok().and_then(|i| self.values.get(i)).copied();
            }
        }
        None
    }
}

/// A Huffman table ready for encoding: code and length per symbol.
#[derive(Clone)]
pub(crate) struct Encoder {
    pub code: [u16; 256],
    pub size: [u8; 256],
}

impl Encoder {
    /// Builds the per-symbol codes from a BITS list and symbols.
    pub fn new(bits: &[u8; 16], values: &[u8]) -> Result<Self, Error> {
        let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
        if total > 256 || total != values.len() {
            return Err(invalid("a Huffman table has the wrong number of symbols"));
        }
        let codes = canonical(bits, total)?;
        let mut enc = Encoder {
            code: [0; 256],
            size: [0; 256],
        };
        for (&(len, code), &sym) in codes.iter().zip(values.iter()) {
            enc.code[usize::from(sym)] = code;
            enc.size[usize::from(sym)] = len;
        }
        Ok(enc)
    }
}

/// An optimal Huffman table for the given symbol counts, built with the
/// procedure of Annex K.2: code lengths from repeated merging of the two
/// least frequent entries, with a reserved symbol so no code is all ones,
/// lengths limited to 16 bits, and symbols sorted by length then value.
/// Returns the BITS list and the symbols.
pub(crate) fn optimal_table(freq_in: &[u32; 256]) -> ([u8; 16], Vec<u8>) {
    let mut freq = [0u64; 257];
    for (f, &x) in freq.iter_mut().zip(freq_in.iter()) {
        *f = u64::from(x);
    }
    freq[256] = 1; // reserved code point (K.2, figure K.1 note)
    let mut codesize = [0u32; 257];
    let mut others = [-1i32; 257];
    loop {
        // c1: smallest nonzero frequency; on ties the larger index wins.
        let mut c1: i32 = -1;
        let mut v = u64::MAX;
        for (i, &f) in freq.iter().enumerate() {
            if f != 0 && f <= v {
                v = f;
                c1 = i as i32;
            }
        }
        let mut c2: i32 = -1;
        let mut v = u64::MAX;
        for (i, &f) in freq.iter().enumerate() {
            if f != 0 && f <= v && i as i32 != c1 {
                v = f;
                c2 = i as i32;
            }
        }
        if c2 < 0 || c1 < 0 {
            break;
        }
        let (a, b) = (c1 as usize, c2 as usize);
        freq[a] += freq[b];
        freq[b] = 0;
        let mut c = a;
        codesize[c] += 1;
        while others[c] >= 0 {
            c = others[c] as usize;
            codesize[c] += 1;
        }
        others[c] = c2;
        let mut c = b;
        codesize[c] += 1;
        while others[c] >= 0 {
            c = others[c] as usize;
            codesize[c] += 1;
        }
    }
    // Count codes per length; lengths can reach 256 in theory.
    let mut bits = [0u32; 258];
    for &s in codesize.iter() {
        if s > 0 {
            bits[s as usize] += 1;
        }
    }
    // K.2 figure K.3: move codes longer than 16 bits up the tree.
    let mut i = 257usize;
    while i > 16 {
        while bits[i] > 0 {
            let mut j = i - 2;
            while j > 0 && bits[j] == 0 {
                j -= 1;
            }
            bits[i] -= 2;
            bits[i - 1] += 1;
            bits[j + 1] += 2;
            bits[j] -= 1;
        }
        i -= 1;
    }
    // Remove the reserved code from the longest length present.
    let mut i = 16usize;
    while i > 0 && bits[i] == 0 {
        i -= 1;
    }
    if i > 0 {
        bits[i] -= 1;
    }
    let mut out_bits = [0u8; 16];
    for (o, &b) in out_bits.iter_mut().zip(bits.iter().skip(1)) {
        *o = b as u8;
    }
    let mut values = Vec::new();
    for len in 1..=257u32 {
        for (sym, &s) in codesize.iter().enumerate().take(256) {
            if s == len {
                values.push(sym as u8);
            }
        }
    }
    (out_bits, values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::*;

    #[test]
    fn standard_tables_build() {
        Decoder::new(&DC_LUMA_BITS, &DC_VALUES).unwrap();
        Decoder::new(&AC_LUMA_BITS, &AC_LUMA_VALUES).unwrap();
        Decoder::new(&AC_CHROMA_BITS, &AC_CHROMA_VALUES).unwrap();
        let e = Encoder::new(&DC_LUMA_BITS, &DC_VALUES).unwrap();
        // Table K.3: category 0 is "00", category 11 is "111111110".
        assert_eq!((e.size[0], e.code[0]), (2, 0));
        assert_eq!((e.size[11], e.code[11]), (9, 0b1_1111_1110));
        let e = Encoder::new(&AC_LUMA_BITS, &AC_LUMA_VALUES).unwrap();
        // Table K.5: EOB is "1010", ZRL is "11111111001".
        assert_eq!((e.size[0x00], e.code[0x00]), (4, 0b1010));
        assert_eq!((e.size[0xF0], e.code[0xF0]), (11, 0b111_1111_1001));
    }

    #[test]
    fn oversubscribed_table_is_rejected() {
        let mut bits = [0u8; 16];
        bits[0] = 3; // three 1-bit codes
        assert!(Decoder::new(&bits, &[1, 2, 3]).is_err());
        assert!(Decoder::new(&bits, &[1, 2]).is_err());
    }

    #[test]
    fn decode_round_trip_long_codes() {
        let enc = Encoder::new(&AC_LUMA_BITS, &AC_LUMA_VALUES).unwrap();
        let dec = Decoder::new(&AC_LUMA_BITS, &AC_LUMA_VALUES).unwrap();
        // Write every symbol, then read them back.
        let mut w = crate::encoder::BitWriter::new();
        for &s in AC_LUMA_VALUES.iter() {
            w.put(u32::from(enc.code[usize::from(s)]), u32::from(enc.size[usize::from(s)]));
        }
        let data = w.finish();
        let mut r = BitReader::new(&data, 0);
        for &s in AC_LUMA_VALUES.iter() {
            assert_eq!(dec.decode(&mut r), Some(s));
        }
    }

    fn check_limits(bits: &[u8; 16], values: &[u8], used: usize) {
        let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
        assert_eq!(total, values.len());
        assert_eq!(total, used);
        // Kraft sum strictly below 1 (no all-ones code).
        let kraft: f64 = bits
            .iter()
            .enumerate()
            .map(|(i, &b)| f64::from(b) / f64::from(1u32 << (i + 1)))
            .sum();
        assert!(kraft < 1.0, "kraft {kraft}");
        let enc = Encoder::new(bits, values).unwrap();
        for &v in values {
            let s = enc.size[usize::from(v)];
            assert!((1..=16).contains(&s));
            assert_ne!(u32::from(enc.code[usize::from(v)]), (1u32 << s) - 1, "all-ones code");
        }
    }

    #[test]
    fn optimal_table_simple() {
        let mut f = [0u32; 256];
        f[0] = 100;
        f[1] = 50;
        f[2] = 25;
        f[3] = 1;
        let (bits, values) = optimal_table(&f);
        check_limits(&bits, &values, 4);
        assert_eq!(values[0], 0);
    }

    #[test]
    fn optimal_table_single_symbol() {
        let mut f = [0u32; 256];
        f[7] = 10;
        let (bits, values) = optimal_table(&f);
        check_limits(&bits, &values, 1);
    }

    #[test]
    fn optimal_table_limits_lengths() {
        // Fibonacci counts give a maximally skewed tree far deeper than 16.
        let mut f = [0u32; 256];
        let (mut a, mut b) = (1u32, 1u32);
        for slot in f.iter_mut().take(40) {
            *slot = a;
            let c = a.saturating_add(b);
            a = b;
            b = c;
        }
        let (bits, values) = optimal_table(&f);
        check_limits(&bits, &values, 40);
        // All 256 symbols used equally.
        let f = [1000u32; 256];
        let (bits, values) = optimal_table(&f);
        check_limits(&bits, &values, 256);
    }
}
