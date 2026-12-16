//! SHA-1 (FIPS 180-4). For checksums only: SHA-1 collisions can be made in
//! practice, so it must not be used for signatures or anything new.

use crate::digest::{impl_digest, BlockBuffer};
use crate::wipe::wipe_u32;

const IV: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];

fn compress(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 16];
    for (x, c) in w.iter_mut().zip(block.chunks_exact(4)) {
        *x = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for t in 0..80 {
        let wt = if t < 16 {
            w[t]
        } else {
            let v = (w[(t + 13) & 15] ^ w[(t + 8) & 15] ^ w[(t + 2) & 15] ^ w[t & 15]).rotate_left(1);
            w[t & 15] = v;
            v
        };
        let (f, k) = match t / 20 {
            0 => ((b & c) | (!b & d), 0x5a827999),
            1 => (b ^ c ^ d, 0x6ed9eba1),
            2 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
            _ => (b ^ c ^ d, 0xca62c1d6),
        };
        let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wt);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = tmp;
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(v);
    }
    wipe_u32(&mut w);
}

/// Incremental SHA-1. `Clone` forks the state. Checksums only.
#[derive(Clone)]
pub struct Sha1 {
    state: [u32; 5],
    buf: BlockBuffer<64>,
    len: u64,
}

impl Sha1 {
    /// Digest length in bytes.
    pub const OUTPUT_LEN: usize = 20;

    /// A fresh hasher.
    pub const fn new() -> Self {
        Sha1 {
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

    /// Pads and returns the 20-byte digest.
    pub fn finalize(mut self) -> [u8; 20] {
        let bits = self.len.wrapping_mul(8);
        let state = &mut self.state;
        self.buf.pad(&bits.to_be_bytes(), |b| compress(state, b));
        let mut out = [0u8; 20];
        for (o, w) in out.chunks_exact_mut(4).zip(self.state.iter()) {
            o.copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    /// Starts over as if new.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Drop for Sha1 {
    fn drop(&mut self) {
        wipe_u32(&mut self.state);
    }
}

impl_digest!(Sha1, 20, 64);

/// SHA-1 of `data` in one go. Checksums only.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(data);
    h.finalize()
}
