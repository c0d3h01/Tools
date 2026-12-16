//! ASCIIHexDecode and ASCII85Decode (ISO 32000-1, 7.4.2 and 7.4.3), plus
//! RunLengthDecode (7.4.5).

use crate::error::{Error, Result};
use crate::lexer::{hex_val, is_white};

/// Decodes ASCII hex. Stops at `>`; white space and junk are skipped; an odd
/// final digit counts as if followed by 0.
pub fn hex_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2);
    let mut hi: Option<u8> = None;
    for &c in data {
        if c == b'>' {
            break;
        }
        let Some(v) = hex_val(c) else { continue };
        match hi.take() {
            Some(h) => out.push((h << 4) | v),
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

/// Encodes as ASCII hex with a `>` end marker, 64 digits per line.
pub fn hex_encode(data: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(data.len() * 2 + data.len() / 32 + 2);
    for (i, &b) in data.iter().enumerate() {
        if i > 0 && i % 32 == 0 {
            out.push(b'\n');
        }
        out.push(DIGITS[(b >> 4) as usize]);
        out.push(DIGITS[(b & 15) as usize]);
    }
    out.push(b'>');
    out
}

/// Decodes ASCII base-85. Accepts a leading `<~`, `z` groups, a partial last
/// group, and a missing `~>`.
pub fn a85_decode(data: &[u8], max: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() * 4 / 5 + 4);
    let mut group = [0u8; 5];
    let mut n = 0usize;
    let mut i = 0usize;
    // Skip white space and an optional "<~".
    while i < data.len() && is_white(data[i]) {
        i += 1;
    }
    if data.get(i..i + 2) == Some(b"<~") {
        i += 2;
    }
    while i < data.len() {
        let c = data[i];
        i += 1;
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[n] = c - b'!';
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
                    out.extend_from_slice(&(v as u32).to_be_bytes());
                    n = 0;
                }
            }
            _ => {}
        }
        if out.len() > max {
            return Err(Error::TooLarge("a decompressed stream"));
        }
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
        out.extend_from_slice(&(v as u32).to_be_bytes()[..n - 1]);
    }
    Ok(out)
}

/// Encodes as ASCII base-85 with the `~>` end marker.
pub fn a85_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 5 / 4 + 4);
    let mut line = 0usize;
    for chunk in data.chunks(4) {
        let mut b = [0u8; 4];
        b[..chunk.len()].copy_from_slice(chunk);
        let mut v = u32::from_be_bytes(b);
        if chunk.len() == 4 && v == 0 {
            out.push(b'z');
            line += 1;
        } else {
            let mut digits = [0u8; 5];
            for d in digits.iter_mut().rev() {
                *d = (v % 85) as u8 + b'!';
                v /= 85;
            }
            out.extend_from_slice(&digits[..chunk.len() + 1]);
            line += chunk.len() + 1;
        }
        if line >= 75 {
            out.push(b'\n');
            line = 0;
        }
    }
    out.extend_from_slice(b"~>");
    out
}

/// Decodes RunLengthDecode data; truncated runs keep what is there.
pub fn rl_decode(data: &[u8], max: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() * 2);
    let mut i = 0usize;
    while let Some(&l) = data.get(i) {
        i += 1;
        if l == 128 {
            break;
        }
        if l < 128 {
            let n = l as usize + 1;
            let end = (i + n).min(data.len());
            out.extend_from_slice(&data[i..end]);
            i = end;
        } else {
            let Some(&b) = data.get(i) else { break };
            i += 1;
            out.extend(std::iter::repeat_n(b, 257 - l as usize));
        }
        if out.len() > max {
            return Err(Error::TooLarge("a decompressed stream"));
        }
    }
    Ok(out)
}

/// Encodes with RunLengthDecode.
pub fn rl_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        let mut run = 1;
        while i + run < data.len() && data[i + run] == b && run < 128 {
            run += 1;
        }
        if run >= 2 {
            out.push((257 - run) as u8);
            out.push(b);
            i += run;
        } else {
            let start = i;
            while i < data.len() && i - start < 128 && !(i + 1 < data.len() && data[i] == data[i + 1]) {
                i += 1;
            }
            if i == start {
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(&data[start..i]);
        }
    }
    out.push(128);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex() {
        assert_eq!(hex_decode(b"48 656c6C6f>ignored"), b"Hello");
        assert_eq!(hex_decode(b"7"), &[0x70]);
        assert_eq!(hex_decode(&hex_encode(b"\x00\xffabc")), b"\x00\xffabc");
    }

    #[test]
    fn a85_known_answers() {
        assert_eq!(a85_encode(b"Man "), b"9jqo^~>");
        assert_eq!(a85_decode(b"9jqo^~>", 100).unwrap(), b"Man ");
        assert_eq!(a85_decode(b"<~9jqo^BlbD-BleB1DJ+*+F(f,q~>", 100).unwrap(), b"Man is distinguished");
        assert_eq!(a85_decode(b"z", 100).unwrap(), &[0, 0, 0, 0]);
        assert_eq!(a85_decode(b"9jqo", 100).unwrap(), b"Man");
    }

    #[test]
    fn a85_round_trip() {
        let mut seed = 7u32;
        for n in 0..40 {
            let v: Vec<u8> = (0..n * 7)
                .map(|i| {
                    seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                    if i % 9 < 4 {
                        0
                    } else {
                        (seed >> 16) as u8
                    }
                })
                .collect();
            assert_eq!(a85_decode(&a85_encode(&v), 1 << 20).unwrap(), v);
        }
    }

    #[test]
    fn run_length() {
        let v = b"aaaaaaaaaaaaabcdefggggggggggggggggggggggggggggggggggggggggggggg".to_vec();
        assert_eq!(rl_decode(&rl_encode(&v), 1 << 20).unwrap(), v);
        assert_eq!(rl_decode(&[2, b'a', b'b', b'c', 254, b'z', 128], 100).unwrap(), b"abczzz");
        assert_eq!(rl_decode(&[5, b'a'], 100).unwrap(), b"a");
        assert!(rl_decode(&[129, 0, 129, 0, 129, 0], 200).is_err());
        let long: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 13) as u8).collect();
        assert_eq!(rl_decode(&rl_encode(&long), 1 << 20).unwrap(), long);
    }
}
