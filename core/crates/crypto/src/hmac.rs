//! HMAC (RFC 2104) over any [`Digest`].

use crate::digest::Digest;
use crate::sha256::Sha256;
use crate::wipe::wipe_bytes;

/// Incremental HMAC with hash `D`, for example `Hmac::<Sha256>::new(key)`.
/// `Clone` forks the state.
#[derive(Clone)]
pub struct Hmac<D: Digest> {
    inner: D,
    outer: D,
}

impl<D: Digest> std::fmt::Debug for Hmac<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hmac { .. }")
    }
}

impl<D: Digest> Hmac<D> {
    /// Starts an HMAC with `key` (any length; keys longer than the hash
    /// block are hashed first, as RFC 2104 says).
    pub fn new(key: &[u8]) -> Self {
        let mut k0 = vec![0u8; D::BLOCK_LEN];
        if key.len() > D::BLOCK_LEN {
            let mut hk = D::digest_vec(key);
            k0[..hk.len()].copy_from_slice(&hk);
            wipe_bytes(&mut hk);
        } else {
            k0[..key.len()].copy_from_slice(key);
        }
        let mut pad: Vec<u8> = k0.iter().map(|b| b ^ 0x36).collect();
        let mut inner = D::new();
        inner.update(&pad);
        for (p, k) in pad.iter_mut().zip(&k0) {
            *p = k ^ 0x5c;
        }
        let mut outer = D::new();
        outer.update(&pad);
        wipe_bytes(&mut pad);
        wipe_bytes(&mut k0);
        Hmac { inner, outer }
    }

    /// Feeds more message bytes.
    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    /// Returns the tag (`D::OUTPUT_LEN` bytes).
    pub fn finalize_vec(self) -> Vec<u8> {
        let Hmac { inner, mut outer } = self;
        let mut ih = inner.finalize_vec();
        outer.update(&ih);
        wipe_bytes(&mut ih);
        outer.finalize_vec()
    }
}

/// HMAC-SHA256 of `message` under `key`.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut h = Hmac::<Sha256>::new(key);
    h.update(message);
    let tag = h.finalize_vec();
    let mut out = [0u8; 32];
    out.copy_from_slice(&tag);
    out
}
