//! AES block cipher (FIPS 197) for 128-, 192- and 256-bit keys.
//!
//! The state is held as four big-endian `u32` columns. SubBytes uses a
//! 256-byte S-box built at compile time from the GF(2^8) inverse and the
//! affine map; MixColumns works on all four bytes of a column at once.
//! S-box lookups depend on secret bytes, which can leak through cache
//! timing to code sharing the CPU; see DESIGN.md for why that is accepted
//! here (the user's own browser, the user's own files and password).

use crate::error::{Error, Result};
use crate::wipe::wipe_u32;
use std::fmt;

const fn make_sbox() -> [u8; 256] {
    let mut sbox = [0u8; 256];
    let mut p: u8 = 1;
    let mut q: u8 = 1;
    loop {
        // p walks the multiplicative group by multiplying with 3;
        // q walks it backwards (division by 3), so q = 1/p.
        p = p ^ (p << 1) ^ (if p & 0x80 != 0 { 0x1b } else { 0 });
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        sbox[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    sbox
}

const fn invert(sbox: &[u8; 256]) -> [u8; 256] {
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[sbox[i] as usize] = i as u8;
        i += 1;
    }
    inv
}

static SBOX: [u8; 256] = make_sbox();
static INV_SBOX: [u8; 256] = invert(&SBOX);

const RCON: [u32; 10] = [
    0x01000000, 0x02000000, 0x04000000, 0x08000000, 0x10000000, 0x20000000, 0x40000000, 0x80000000, 0x1b000000, 0x36000000,
];

#[inline(always)]
fn sb(x: u32, shift: u32) -> u32 {
    u32::from(SBOX[((x >> shift) & 0xff) as usize]) << shift
}

#[inline(always)]
fn isb(x: u32, shift: u32) -> u32 {
    u32::from(INV_SBOX[((x >> shift) & 0xff) as usize]) << shift
}

fn sub_word(x: u32) -> u32 {
    sb(x, 24) | sb(x, 16) | sb(x, 8) | sb(x, 0)
}

/// Multiplies each of the four bytes of `v` by x in GF(2^8).
#[inline(always)]
fn xtime4(v: u32) -> u32 {
    ((v & 0x7f7f_7f7f) << 1) ^ (((v >> 7) & 0x0101_0101).wrapping_mul(0x1b))
}

#[inline(always)]
fn mix_column(x: u32) -> u32 {
    let r1 = x.rotate_left(8);
    xtime4(x ^ r1) ^ r1 ^ x.rotate_left(16) ^ x.rotate_left(24)
}

#[inline(always)]
fn inv_mix_column(x: u32) -> u32 {
    // InvMixColumns = MixColumns after adding 4*(a0+a2) / 4*(a1+a3).
    let t = xtime4(xtime4(x ^ x.rotate_left(16)));
    mix_column(x ^ t)
}

/// An AES key schedule, ready to encrypt and decrypt 16-byte blocks.
///
/// The round keys are overwritten with zeros when it is dropped.
#[derive(Clone)]
pub struct Aes {
    rk: [u32; 60],
    rounds: usize,
}

impl Aes {
    /// Expands a 16-, 24- or 32-byte key (AES-128, -192 or -256).
    pub fn new(key: &[u8]) -> Result<Self> {
        let nk = match key.len() {
            16 => 4,
            24 => 6,
            32 => 8,
            n => return Err(Error::InvalidKeyLength { cipher: "AES", got: n }),
        };
        let rounds = nk + 6;
        let total = 4 * (rounds + 1);
        let mut rk = [0u32; 60];
        for (w, c) in rk.iter_mut().zip(key.chunks_exact(4)) {
            *w = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in nk..total {
            let mut t = rk[i - 1];
            if i % nk == 0 {
                t = sub_word(t.rotate_left(8)) ^ RCON[i / nk - 1];
            } else if nk > 6 && i % nk == 4 {
                t = sub_word(t);
            }
            rk[i] = rk[i - nk] ^ t;
        }
        Ok(Aes { rk, rounds })
    }

    /// Key length in bytes (16, 24 or 32).
    pub fn key_len(&self) -> usize {
        (self.rounds - 6) * 4
    }

    /// Encrypts one block in place.
    pub fn encrypt_block(&self, block: &mut [u8; 16]) {
        let rk = &self.rk;
        let mut s = load(block);
        for (c, w) in s.iter_mut().enumerate() {
            *w ^= rk[c];
        }
        for round in 1..=self.rounds {
            let [s0, s1, s2, s3] = s;
            // SubBytes and ShiftRows: row r of column c comes from column c + r.
            let mut t = [
                sb(s0, 24) | sb(s1, 16) | sb(s2, 8) | sb(s3, 0),
                sb(s1, 24) | sb(s2, 16) | sb(s3, 8) | sb(s0, 0),
                sb(s2, 24) | sb(s3, 16) | sb(s0, 8) | sb(s1, 0),
                sb(s3, 24) | sb(s0, 16) | sb(s1, 8) | sb(s2, 0),
            ];
            if round != self.rounds {
                for w in t.iter_mut() {
                    *w = mix_column(*w);
                }
            }
            for (c, w) in t.iter_mut().enumerate() {
                *w ^= rk[4 * round + c];
            }
            s = t;
        }
        store(&s, block);
    }

    /// Decrypts one block in place.
    pub fn decrypt_block(&self, block: &mut [u8; 16]) {
        let rk = &self.rk;
        let mut s = load(block);
        for (c, w) in s.iter_mut().enumerate() {
            *w ^= rk[4 * self.rounds + c];
        }
        for round in (0..self.rounds).rev() {
            let [s0, s1, s2, s3] = s;
            // InvShiftRows and InvSubBytes: row r of column c comes from column c - r.
            let mut t = [
                isb(s0, 24) | isb(s3, 16) | isb(s2, 8) | isb(s1, 0),
                isb(s1, 24) | isb(s0, 16) | isb(s3, 8) | isb(s2, 0),
                isb(s2, 24) | isb(s1, 16) | isb(s0, 8) | isb(s3, 0),
                isb(s3, 24) | isb(s2, 16) | isb(s1, 8) | isb(s0, 0),
            ];
            for (c, w) in t.iter_mut().enumerate() {
                *w ^= rk[4 * round + c];
            }
            if round != 0 {
                for w in t.iter_mut() {
                    *w = inv_mix_column(*w);
                }
            }
            s = t;
        }
        store(&s, block);
    }

    /// The expanded key words (for tests against FIPS 197 Appendix A).
    #[cfg(test)]
    fn round_keys(&self) -> &[u32] {
        &self.rk[..4 * (self.rounds + 1)]
    }
}

impl Drop for Aes {
    fn drop(&mut self) {
        wipe_u32(&mut self.rk);
    }
}

impl fmt::Debug for Aes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Aes{} {{ .. }}", self.key_len() * 8)
    }
}

#[inline(always)]
fn load(b: &[u8; 16]) -> [u32; 4] {
    [
        u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
        u32::from_be_bytes([b[8], b[9], b[10], b[11]]),
        u32::from_be_bytes([b[12], b[13], b[14], b[15]]),
    ]
}

#[inline(always)]
fn store(s: &[u32; 4], b: &mut [u8; 16]) {
    for (o, w) in b.chunks_exact_mut(4).zip(s) {
        o.copy_from_slice(&w.to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sbox_spot_values() {
        assert_eq!(SBOX[0x00], 0x63);
        assert_eq!(SBOX[0x01], 0x7c);
        assert_eq!(SBOX[0x53], 0xed);
        assert_eq!(SBOX[0xff], 0x16);
        assert_eq!(INV_SBOX[0x63], 0x00);
        for i in 0..256 {
            assert_eq!(usize::from(INV_SBOX[usize::from(SBOX[i])]), i);
        }
    }

    #[test]
    fn mix_columns_example() {
        // FIPS 197 section 5.1.3 style test column: db 13 53 45 -> 8e 4d a1 bc.
        assert_eq!(mix_column(0xdb135345), 0x8e4da1bc);
        assert_eq!(inv_mix_column(0x8e4da1bc), 0xdb135345);
        assert_eq!(mix_column(0x01010101), 0x01010101);
        assert_eq!(mix_column(0xc6c6c6c6), 0xc6c6c6c6);
    }

    #[test]
    fn key_expansion_appendix_a() {
        // FIPS 197 A.1: AES-128 key 2b7e1516..., last word w[43] = b6630ca6.
        let key = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c,
        ];
        let a = Aes::new(&key).unwrap();
        let rk = a.round_keys();
        assert_eq!(rk.len(), 44);
        assert_eq!(rk[4], 0xa0fafe17);
        assert_eq!(rk[43], 0xb6630ca6);
        // A.2: AES-192, w[51] = 01002202.
        let key192: Vec<u8> = [0x8e73b0f7u32, 0xda0e6452, 0xc810f32b, 0x809079e5, 0x62f8ead2, 0x522c6b7b]
            .iter()
            .flat_map(|w| w.to_be_bytes())
            .collect();
        let a = Aes::new(&key192).unwrap();
        assert_eq!(a.round_keys().len(), 52);
        assert_eq!(a.round_keys()[6], 0xfe0c91f7);
        assert_eq!(a.round_keys()[51], 0x01002202);
        // A.3: AES-256, w[59] = 706c631e.
        let key256: Vec<u8> = [
            0x603deb10u32,
            0x15ca71be,
            0x2b73aef0,
            0x857d7781,
            0x1f352c07,
            0x3b6108d7,
            0x2d9810a3,
            0x0914dff4,
        ]
        .iter()
        .flat_map(|w| w.to_be_bytes())
        .collect();
        let a = Aes::new(&key256).unwrap();
        assert_eq!(a.round_keys().len(), 60);
        assert_eq!(a.round_keys()[8], 0x9ba35411);
        assert_eq!(a.round_keys()[12], 0xa8b09c1a);
        assert_eq!(a.round_keys()[59], 0x706c631e);
    }

    #[test]
    fn bad_key_lengths() {
        for n in [0, 1, 15, 17, 23, 25, 31, 33, 64] {
            let e = Aes::new(&vec![0; n]).unwrap_err();
            assert_eq!(e, Error::InvalidKeyLength { cipher: "AES", got: n });
            assert!(e.to_string().contains("16, 24 or 32"));
        }
    }
}
