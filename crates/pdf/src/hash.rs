//! A small non-cryptographic 128-bit hash, for file identifiers and for
//! grouping candidate duplicate streams. It is not meant to resist attack:
//! duplicates are always confirmed by comparing bytes.

/// Incremental 128-bit hash (two independent 64-bit lanes).
#[derive(Debug, Clone)]
pub struct Hash128 {
    a: u64,
    b: u64,
    len: u64,
}

impl Default for Hash128 {
    fn default() -> Self {
        Self::new()
    }
}

impl Hash128 {
    /// A fresh hash.
    pub fn new() -> Self {
        Hash128 {
            a: 0xcbf2_9ce4_8422_2325,
            b: 0x6c62_272e_07bb_0142,
            len: 0,
        }
    }

    /// Feeds bytes.
    pub fn update(&mut self, data: &[u8]) {
        let (mut a, mut b) = (self.a, self.b);
        for &x in data {
            a = (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3);
            b = (b ^ x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        }
        self.a = a;
        self.b = b;
        self.len = self.len.wrapping_add(data.len() as u64);
    }

    /// The 16-byte digest.
    pub fn finish(&self) -> [u8; 16] {
        let x = mix(self.a ^ self.len);
        let y = mix(self.b ^ x);
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&x.to_be_bytes());
        out[8..].copy_from_slice(&y.to_be_bytes());
        out
    }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Hashes bytes in one call.
pub fn hash128(data: &[u8]) -> [u8; 16] {
    let mut h = Hash128::new();
    h.update(data);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_and_sensitive() {
        assert_eq!(hash128(b"abc"), hash128(b"abc"));
        assert_ne!(hash128(b"abc"), hash128(b"abd"));
        assert_ne!(hash128(b""), hash128(b"\0"));
        let mut h = Hash128::new();
        h.update(b"ab");
        h.update(b"c");
        assert_eq!(h.finish(), hash128(b"abc"));
    }
}
