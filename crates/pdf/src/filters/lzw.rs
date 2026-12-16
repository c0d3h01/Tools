//! LZWDecode (ISO 32000-1, 7.4.4), with the TIFF crate's LZW codec: PDF and
//! TIFF (compression 5) use the same code stream.

use crate::error::{Error, Result};

/// Decodes LZW data. `early_change` is the `/EarlyChange` value (1 by default).
/// Damaged data ends the output early instead of failing; more than `max`
/// bytes of output is [`Error::TooLarge`].
pub fn decode(data: &[u8], early_change: bool, max: usize) -> Result<Vec<u8>> {
    // One byte over the limit tells a stream that is too large from one
    // that ends exactly at it.
    let out = tools_tiff::lzw::decode(data, early_change, max.saturating_add(1));
    if out.len() > max {
        return Err(Error::TooLarge("a decompressed stream"));
    }
    Ok(out)
}

/// Encodes with LZW (`/EarlyChange 1`). Used by tests and for completeness.
pub fn encode(data: &[u8]) -> Vec<u8> {
    tools_tiff::lzw::encode(data)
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
