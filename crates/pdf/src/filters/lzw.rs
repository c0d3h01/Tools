//! LZWDecode (ISO 32000-1, 7.4.4).

use crate::error::{Error, Result};

const CLEAR: u16 = 256;
const EOD: u16 = 257;

/// Decodes LZW data. `early_change` is the `/EarlyChange` value (1 by default).
/// Damaged data ends the output early instead of failing.
pub fn decode(data: &[u8], early_change: bool, max: usize) -> Result<Vec<u8>> {
    // Table entries: (prefix code, last byte, first byte, length).
    let mut prefix = [0u16; 4096];
    let mut last = [0u8; 4096];
    let mut first = [0u8; 4096];
    let mut len = [0u16; 4096];
    for i in 0..256 {
        last[i] = i as u8;
        first[i] = i as u8;
        len[i] = 1;
    }
    let early = u32::from(early_change);
    let mut next: u32 = 258;
    let mut code_len: u32 = 9;
    let mut prev: Option<u16> = None;
    let mut out = Vec::with_capacity(data.len() * 2);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut pos = 0usize;
    let mut scratch = [0u8; 4096];
    loop {
        while bits < code_len {
            let Some(&b) = data.get(pos) else {
                return Ok(out);
            };
            pos += 1;
            buf = (buf << 8) | b as u32;
            bits += 8;
        }
        let code = ((buf >> (bits - code_len)) & ((1 << code_len) - 1)) as u16;
        bits -= code_len;
        buf &= (1u32 << bits).wrapping_sub(1);
        if code == CLEAR {
            next = 258;
            code_len = 9;
            prev = None;
            continue;
        }
        if code == EOD {
            break;
        }
        let entry = match prev {
            None => {
                if code >= 256 {
                    break;
                }
                out.push(code as u8);
                prev = Some(code);
                continue;
            }
            Some(p) => {
                if (code as u32) < next {
                    if (256..258).contains(&code) {
                        break;
                    }
                    if next < 4096 {
                        let n = next as usize;
                        prefix[n] = p;
                        last[n] = first[code as usize];
                        first[n] = first[p as usize];
                        len[n] = len[p as usize].saturating_add(1);
                        next += 1;
                    }
                    code
                } else if code as u32 == next && next < 4096 {
                    let n = next as usize;
                    prefix[n] = p;
                    last[n] = first[p as usize];
                    first[n] = first[p as usize];
                    len[n] = len[p as usize].saturating_add(1);
                    next += 1;
                    code
                } else {
                    break;
                }
            }
        };
        // Write the entry (walk prefixes backwards).
        let l = len[entry as usize] as usize;
        if l == 0 || l > scratch.len() {
            break;
        }
        let mut c = entry;
        for i in (0..l).rev() {
            scratch[i] = last[c as usize];
            c = prefix[c as usize];
        }
        if out.len() + l > max {
            return Err(Error::TooLarge("a decompressed stream"));
        }
        out.extend_from_slice(&scratch[..l]);
        prev = Some(entry);
        if next + early >= (1 << code_len) && code_len < 12 {
            code_len += 1;
        }
    }
    Ok(out)
}

/// Encodes with LZW (`/EarlyChange 1`). Used by tests and for completeness.
pub fn encode(data: &[u8]) -> Vec<u8> {
    use std::collections::HashMap;
    let mut out = Vec::new();
    let mut acc: u64 = 0;
    let mut nbits = 0u32;
    let mut emit = |code: u32, width: u32, out: &mut Vec<u8>| {
        acc = (acc << width) | code as u64;
        nbits += width;
        while nbits >= 8 {
            out.push((acc >> (nbits - 8)) as u8);
            nbits -= 8;
        }
    };
    let mut dict: HashMap<(u32, u8), u32> = HashMap::new();
    let mut next = 258u32;
    let mut width = 9u32;
    emit(CLEAR as u32, width, &mut out);
    let mut cur: Option<u32> = None;
    for &b in data {
        match cur {
            None => cur = Some(b as u32),
            Some(c) => {
                if let Some(&code) = dict.get(&(c, b)) {
                    cur = Some(code);
                } else {
                    emit(c, width, &mut out);
                    dict.insert((c, b), next);
                    next += 1;
                    if next >= (1 << width) && width < 12 {
                        width += 1;
                    }
                    if next >= 4094 {
                        emit(CLEAR as u32, width, &mut out);
                        dict.clear();
                        next = 258;
                        width = 9;
                    }
                    cur = Some(b as u32);
                }
            }
        }
    }
    if let Some(c) = cur {
        emit(c, width, &mut out);
        // The decoder adds an entry after this code, which may widen codes.
        next += 1;
        if next >= (1 << width) && width < 12 {
            width += 1;
        }
    }
    emit(EOD as u32, width, &mut out);
    if nbits > 0 {
        out.push((acc << (8 - nbits)) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_example() {
        // ISO 32000-1, 7.4.4.2, Example 2.
        let enc = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(decode(&enc, true, 1 << 20).unwrap(), b"-----A---B");
    }

    #[test]
    fn round_trip() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        for n in [0usize, 1, 2, 100, 5000, 70000] {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                v.push(if seed.is_multiple_of(3) { b'a' } else { (seed >> 32) as u8 % 7 });
            }
            let enc = encode(&v);
            assert_eq!(decode(&enc, true, 1 << 24).unwrap(), v, "n={n}");
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        let mut seed = 99u64;
        for _ in 0..200 {
            let v: Vec<u8> = (0..300)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (seed >> 33) as u8
                })
                .collect();
            let _ = decode(&v, true, 1 << 20);
            let _ = decode(&v, false, 1 << 20);
        }
    }

    #[test]
    fn limit() {
        let v = vec![b'x'; 100_000];
        let enc = encode(&v);
        assert_eq!(decode(&enc, true, 1000), Err(Error::TooLarge("a decompressed stream")));
    }
}
