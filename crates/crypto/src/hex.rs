//! Hex encoding and a constant-time comparison.

use crate::error::{Error, Result};

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Encodes bytes as lowercase hexadecimal, two digits per byte.
pub fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    s
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Decodes hexadecimal (either case) into bytes.
///
/// Leading and trailing whitespace is ignored; anything else that isn't a
/// hex digit, or an odd number of digits, gives [`Error::InvalidHex`].
pub fn from_hex(text: &str) -> Result<Vec<u8>> {
    let t = text.trim().as_bytes();
    if !t.len().is_multiple_of(2) {
        return Err(Error::InvalidHex);
    }
    let mut out = Vec::with_capacity(t.len() / 2);
    for pair in t.chunks_exact(2) {
        let hi = nibble(pair[0]).ok_or(Error::InvalidHex)?;
        let lo = nibble(pair[1]).ok_or(Error::InvalidHex)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Compares two byte strings in time that depends only on their lengths.
///
/// Returns `false` at once if the lengths differ (lengths are not secret
/// for digests and keys of a known size).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    core::hint::black_box(diff) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let all: Vec<u8> = (0..=255).collect();
        let h = to_hex(&all);
        assert_eq!(h.len(), 512);
        assert_eq!(from_hex(&h).unwrap(), all);
        assert_eq!(from_hex(&h.to_uppercase()).unwrap(), all);
        assert_eq!(to_hex(&[]), "");
        assert_eq!(from_hex("  0aFf\n").unwrap(), vec![0x0a, 0xff]);
    }

    #[test]
    fn bad_hex() {
        assert_eq!(from_hex("abc"), Err(Error::InvalidHex));
        assert_eq!(from_hex("zz"), Err(Error::InvalidHex));
        assert_eq!(from_hex("0 a"), Err(Error::InvalidHex));
        assert_eq!(from_hex("é1"), Err(Error::InvalidHex));
    }

    #[test]
    fn compare() {
        assert!(ct_eq(b"", b""));
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }
}
