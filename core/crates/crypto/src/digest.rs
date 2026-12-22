//! The shared hasher trait, a block buffer the hashes use for padding, and
//! a hasher whose algorithm is picked at run time.

use crate::crc32::Crc32;
use crate::md5::Md5;
use crate::sha1::Sha1;
use crate::sha256::{Sha224, Sha256};
use crate::sha512::{Sha384, Sha512, Sha512_256};
use crate::wipe::wipe_bytes;

/// A cryptographic hash with an incremental interface.
///
/// Every hash type in this crate implements it, so code such as [`crate::Hmac`]
/// can be written once. The types also have inherent `new`, `update` and
/// `finalize` methods returning fixed-size arrays; prefer those when the
/// algorithm is known.
pub trait Digest: Clone {
    /// Digest length in bytes.
    const OUTPUT_LEN: usize;
    /// Internal block length in bytes (64 or 128); HMAC pads keys to this.
    const BLOCK_LEN: usize;
    /// A fresh hasher.
    fn new() -> Self;
    /// Feeds more message bytes. Can be called any number of times.
    fn update(&mut self, data: &[u8]);
    /// Pads the message and returns the digest.
    fn finalize_vec(self) -> Vec<u8>;
    /// Hashes `data` in one go.
    fn digest_vec(data: &[u8]) -> Vec<u8> {
        let mut h = Self::new();
        Digest::update(&mut h, data);
        h.finalize_vec()
    }
}

/// Collects message bytes into `N`-byte blocks and applies Merkle-Damgard
/// padding. Invariant: `fill < N` between calls.
#[derive(Clone)]
pub(crate) struct BlockBuffer<const N: usize> {
    buf: [u8; N],
    fill: usize,
}

impl<const N: usize> BlockBuffer<N> {
    pub(crate) const fn new() -> Self {
        BlockBuffer { buf: [0; N], fill: 0 }
    }

    /// Feeds `data`, calling `compress` for each full block.
    #[inline]
    pub(crate) fn update(&mut self, mut data: &[u8], mut compress: impl FnMut(&[u8; N])) {
        if self.fill > 0 {
            let take = (N - self.fill).min(data.len());
            let (head, rest) = data.split_at(take);
            self.buf[self.fill..self.fill + take].copy_from_slice(head);
            self.fill += take;
            data = rest;
            if self.fill < N {
                return;
            }
            compress(&self.buf);
            self.fill = 0;
        }
        let mut chunks = data.chunks_exact(N);
        for chunk in &mut chunks {
            if let Ok(block) = <&[u8; N]>::try_from(chunk) {
                compress(block);
            }
        }
        let rem = chunks.remainder();
        self.buf[..rem.len()].copy_from_slice(rem);
        self.fill = rem.len();
    }

    /// Appends `0x80`, zeros and `len_field` (placed in the last
    /// `len_field.len()` bytes of the final block), compressing one or two
    /// blocks.
    pub(crate) fn pad(&mut self, len_field: &[u8], mut compress: impl FnMut(&[u8; N])) {
        let l = len_field.len();
        self.buf[self.fill] = 0x80;
        self.fill += 1;
        if self.fill > N - l {
            self.buf[self.fill..].fill(0);
            compress(&self.buf);
            self.fill = 0;
        }
        self.buf[self.fill..N - l].fill(0);
        self.buf[N - l..].copy_from_slice(len_field);
        compress(&self.buf);
        self.fill = 0;
    }
}

impl<const N: usize> Drop for BlockBuffer<N> {
    fn drop(&mut self) {
        wipe_bytes(&mut self.buf);
    }
}

/// The hashes and checksums the site offers, chosen at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HashAlgorithm {
    /// MD5 (RFC 1321), 16 bytes. Checksums only.
    Md5,
    /// SHA-1 (FIPS 180-4), 20 bytes. Checksums only.
    Sha1,
    /// SHA-224, 28 bytes.
    Sha224,
    /// SHA-256, 32 bytes.
    Sha256,
    /// SHA-384, 48 bytes.
    Sha384,
    /// SHA-512, 64 bytes.
    Sha512,
    /// SHA-512/256, 32 bytes.
    Sha512_256,
    /// CRC-32 (IEEE), 4 bytes, big-endian as it is usually printed.
    Crc32,
}

impl HashAlgorithm {
    /// Every algorithm, in the order above.
    pub const ALL: [HashAlgorithm; 8] = [
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha224,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha384,
        HashAlgorithm::Sha512,
        HashAlgorithm::Sha512_256,
        HashAlgorithm::Crc32,
    ];

    /// Parses a name such as `"sha256"`, `"SHA-256"`, `"sha512/256"` or
    /// `"crc32"` (case, `-` and `_` don't matter).
    pub fn from_name(name: &str) -> Option<Self> {
        let n: String = name
            .chars()
            .filter(|c| *c != '-' && *c != '_' && *c != ' ')
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Some(match n.as_str() {
            "md5" => HashAlgorithm::Md5,
            "sha1" => HashAlgorithm::Sha1,
            "sha224" => HashAlgorithm::Sha224,
            "sha256" => HashAlgorithm::Sha256,
            "sha384" => HashAlgorithm::Sha384,
            "sha512" => HashAlgorithm::Sha512,
            "sha512/256" | "sha512256" => HashAlgorithm::Sha512_256,
            "crc32" => HashAlgorithm::Crc32,
            _ => return None,
        })
    }

    /// The short lowercase name, matching what [`Self::from_name`] accepts.
    pub fn name(self) -> &'static str {
        match self {
            HashAlgorithm::Md5 => "md5",
            HashAlgorithm::Sha1 => "sha1",
            HashAlgorithm::Sha224 => "sha224",
            HashAlgorithm::Sha256 => "sha256",
            HashAlgorithm::Sha384 => "sha384",
            HashAlgorithm::Sha512 => "sha512",
            HashAlgorithm::Sha512_256 => "sha512_256",
            HashAlgorithm::Crc32 => "crc32",
        }
    }

    /// Digest length in bytes.
    pub fn output_len(self) -> usize {
        match self {
            HashAlgorithm::Md5 => 16,
            HashAlgorithm::Sha1 => 20,
            HashAlgorithm::Sha224 => 28,
            HashAlgorithm::Sha256 | HashAlgorithm::Sha512_256 => 32,
            HashAlgorithm::Sha384 => 48,
            HashAlgorithm::Sha512 => 64,
            HashAlgorithm::Crc32 => 4,
        }
    }

    /// A fresh incremental hasher for this algorithm.
    pub fn hasher(self) -> AnyHasher {
        let inner = match self {
            HashAlgorithm::Md5 => Inner::Md5(Md5::new()),
            HashAlgorithm::Sha1 => Inner::Sha1(Sha1::new()),
            HashAlgorithm::Sha224 => Inner::Sha224(Sha224::new()),
            HashAlgorithm::Sha256 => Inner::Sha256(Sha256::new()),
            HashAlgorithm::Sha384 => Inner::Sha384(Sha384::new()),
            HashAlgorithm::Sha512 => Inner::Sha512(Sha512::new()),
            HashAlgorithm::Sha512_256 => Inner::Sha512_256(Sha512_256::new()),
            HashAlgorithm::Crc32 => Inner::Crc32(Crc32::new()),
        };
        AnyHasher { inner }
    }

    /// Hashes `data` in one go.
    pub fn digest(self, data: &[u8]) -> Vec<u8> {
        let mut h = self.hasher();
        h.update(data);
        h.finalize()
    }
}

#[derive(Clone)]
enum Inner {
    Md5(Md5),
    Sha1(Sha1),
    Sha224(Sha224),
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
    Sha512_256(Sha512_256),
    Crc32(Crc32),
}

/// An incremental hasher for a [`HashAlgorithm`] picked at run time, for
/// example from the hash tool's menu. `Clone` forks the state.
#[derive(Clone)]
pub struct AnyHasher {
    inner: Inner,
}

impl std::fmt::Debug for AnyHasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AnyHasher({:?})", self.algorithm())
    }
}

impl AnyHasher {
    /// Feeds more bytes.
    pub fn update(&mut self, data: &[u8]) {
        match &mut self.inner {
            Inner::Md5(h) => h.update(data),
            Inner::Sha1(h) => h.update(data),
            Inner::Sha224(h) => h.update(data),
            Inner::Sha256(h) => h.update(data),
            Inner::Sha384(h) => h.update(data),
            Inner::Sha512(h) => h.update(data),
            Inner::Sha512_256(h) => h.update(data),
            Inner::Crc32(h) => h.update(data),
        }
    }

    /// Returns the digest ([`HashAlgorithm::output_len`] bytes).
    pub fn finalize(self) -> Vec<u8> {
        match self.inner {
            Inner::Md5(h) => h.finalize().to_vec(),
            Inner::Sha1(h) => h.finalize().to_vec(),
            Inner::Sha224(h) => h.finalize().to_vec(),
            Inner::Sha256(h) => h.finalize().to_vec(),
            Inner::Sha384(h) => h.finalize().to_vec(),
            Inner::Sha512(h) => h.finalize().to_vec(),
            Inner::Sha512_256(h) => h.finalize().to_vec(),
            Inner::Crc32(h) => h.finalize().to_be_bytes().to_vec(),
        }
    }

    /// The algorithm this hasher runs.
    pub fn algorithm(&self) -> HashAlgorithm {
        match self.inner {
            Inner::Md5(_) => HashAlgorithm::Md5,
            Inner::Sha1(_) => HashAlgorithm::Sha1,
            Inner::Sha224(_) => HashAlgorithm::Sha224,
            Inner::Sha256(_) => HashAlgorithm::Sha256,
            Inner::Sha384(_) => HashAlgorithm::Sha384,
            Inner::Sha512(_) => HashAlgorithm::Sha512,
            Inner::Sha512_256(_) => HashAlgorithm::Sha512_256,
            Inner::Crc32(_) => HashAlgorithm::Crc32,
        }
    }
}

/// Implements [`Digest`] by delegating to the type's inherent methods.
macro_rules! impl_digest {
    ($ty:ty, $out:expr, $block:expr) => {
        impl $crate::digest::Digest for $ty {
            const OUTPUT_LEN: usize = $out;
            const BLOCK_LEN: usize = $block;
            fn new() -> Self {
                <$ty>::new()
            }
            fn update(&mut self, data: &[u8]) {
                <$ty>::update(self, data)
            }
            fn finalize_vec(self) -> Vec<u8> {
                <$ty>::finalize(self).to_vec()
            }
        }
        impl std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($ty), " { .. }"))
            }
        }
        impl Default for $ty {
            fn default() -> Self {
                <$ty>::new()
            }
        }
    };
}
pub(crate) use impl_digest;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for a in HashAlgorithm::ALL {
            assert_eq!(HashAlgorithm::from_name(a.name()), Some(a));
            assert_eq!(a.digest(b"x").len(), a.output_len());
        }
        assert_eq!(HashAlgorithm::from_name("SHA-512/256"), Some(HashAlgorithm::Sha512_256));
        assert_eq!(HashAlgorithm::from_name("SHA-1"), Some(HashAlgorithm::Sha1));
        assert_eq!(HashAlgorithm::from_name("sha3"), None);
        assert_eq!(HashAlgorithm::from_name(""), None);
    }

    #[test]
    fn padding_spills_into_second_block() {
        // With 56..63 bytes buffered there is no room for 8 length bytes.
        for fill in 0..64usize {
            let mut b = BlockBuffer::<64>::new();
            let mut blocks = 0;
            b.update(&vec![1u8; fill], |_| blocks += 1);
            let mut last = [0u8; 64];
            b.pad(&[9; 8], |blk| {
                blocks += 1;
                last = *blk;
            });
            assert_eq!(blocks, if fill >= 56 { 2 } else { 1 }, "fill {fill}");
            assert_eq!(&last[56..], &[9; 8]);
        }
    }
}
