//! MD5 (RFC 1321). For checksums and PDF revisions 2 to 4 only: MD5 is
//! broken for collision resistance and must not protect anything new.

use crate::digest::{impl_digest, BlockBuffer};
use crate::wipe::wipe_u32;

const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4,
    11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// `floor(abs(sin(i + 1)) * 2^32)`, RFC 1321 section 3.4.
const K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1,
    0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453,
    0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942,
    0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
    0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d,
    0x85845dd1, 0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

const IV: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];

fn compress(state: &mut [u32; 4], block: &[u8; 64]) {
    let mut m = [0u32; 16];
    for (w, c) in m.iter_mut().zip(block.chunks_exact(4)) {
        *w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
    }
    let [mut a, mut b, mut c, mut d] = *state;
    for i in 0..64 {
        let (f, g) = match i / 16 {
            0 => ((b & c) | (!b & d), i),
            1 => ((d & b) | (!d & c), (5 * i + 1) & 15),
            2 => (b ^ c ^ d, (3 * i + 5) & 15),
            _ => (c ^ (b | !d), (7 * i) & 15),
        };
        let x = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
        a = d;
        d = c;
        c = b;
        b = b.wrapping_add(x.rotate_left(S[i]));
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    wipe_u32(&mut m);
}

/// Incremental MD5. `Clone` forks the state.
#[derive(Clone)]
pub struct Md5 {
    state: [u32; 4],
    buf: BlockBuffer<64>,
    len: u64,
}

impl Md5 {
    /// Digest length in bytes.
    pub const OUTPUT_LEN: usize = 16;

    /// A fresh hasher.
    pub const fn new() -> Self {
        Md5 {
            state: IV,
            buf: BlockBuffer::new(),
            len: 0,
        }
    }

    /// Feeds more bytes.
    pub fn update(&mut self, data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        let state = &mut self.state;
        self.buf.update(data, |b| compress(state, b));
    }

    /// Pads and returns the 16-byte digest.
    pub fn finalize(mut self) -> [u8; 16] {
        // RFC 1321 keeps the bit length modulo 2^64.
        let bits = self.len.wrapping_mul(8);
        let state = &mut self.state;
        self.buf.pad(&bits.to_le_bytes(), |b| compress(state, b));
        let mut out = [0u8; 16];
        for (o, w) in out.chunks_exact_mut(4).zip(self.state.iter()) {
            o.copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Starts over as if new.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Drop for Md5 {
    fn drop(&mut self) {
        wipe_u32(&mut self.state);
    }
}

impl_digest!(Md5, 16, 64);

/// MD5 of `data` in one go.
pub fn md5(data: &[u8]) -> [u8; 16] {
    let mut h = Md5::new();
    h.update(data);
    h.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bit count is kept modulo 2^64, so a length of 2^61 + 5 bytes
    /// pads exactly like 5 bytes would (with the same buffered tail).
    #[test]
    fn huge_length_wraps_like_rfc1321() {
        let mut a = Md5::new();
        a.update(b"hello");
        a.len = (1u64 << 61) + 5;
        let mut b = Md5::new();
        b.update(b"hello");
        assert_eq!(a.finalize(), b.finalize());
    }
}
