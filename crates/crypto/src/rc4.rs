//! RC4 stream cipher. Broken as a cipher; here only because PDF security
//! handler revisions 2 to 4 use it.

use crate::error::{Error, Result};
use crate::wipe::wipe_bytes;

/// An RC4 keystream. Encryption and decryption are the same operation.
#[derive(Clone)]
pub struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    /// Runs the key schedule. `key` must be 1 to 256 bytes (PDF uses 5 to 16).
    pub fn new(key: &[u8]) -> Result<Self> {
        if key.is_empty() || key.len() > 256 {
            return Err(Error::InvalidKeyLength {
                cipher: "RC4",
                got: key.len(),
            });
        }
        let mut s = [0u8; 256];
        for (i, v) in s.iter_mut().enumerate() {
            *v = i as u8;
        }
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, usize::from(j));
        }
        Ok(Rc4 { s, i: 0, j: 0 })
    }

    #[inline]
    fn next_byte(&mut self) -> u8 {
        self.i = self.i.wrapping_add(1);
        let si = self.s[usize::from(self.i)];
        self.j = self.j.wrapping_add(si);
        let sj = self.s[usize::from(self.j)];
        self.s[usize::from(self.i)] = sj;
        self.s[usize::from(self.j)] = si;
        self.s[usize::from(si.wrapping_add(sj))]
    }

    /// XORs the next `data.len()` keystream bytes into `data`, in place.
    pub fn apply_keystream(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            *b ^= self.next_byte();
        }
    }

    /// Discards the next `n` keystream bytes.
    pub fn skip(&mut self, n: u64) {
        for _ in 0..n {
            self.next_byte();
        }
    }
}

impl std::fmt::Debug for Rc4 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rc4 { .. }")
    }
}

impl Drop for Rc4 {
    fn drop(&mut self) {
        wipe_bytes(&mut self.s);
        self.i = 0;
        self.j = 0;
    }
}

/// Encrypts or decrypts `data` with a fresh RC4 keystream under `key`.
pub fn rc4(key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let mut c = Rc4::new(key)?;
    let mut out = data.to_vec();
    c.apply_keystream(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_lengths() {
        assert!(Rc4::new(&[]).is_err());
        assert!(Rc4::new(&[0; 257]).is_err());
        assert!(Rc4::new(&[0; 1]).is_ok());
        assert!(Rc4::new(&[0; 256]).is_ok());
    }

    #[test]
    fn round_trip() {
        let msg = b"Plaintext".to_vec();
        let ct = rc4(b"Key", &msg).unwrap();
        assert_eq!(ct, [0xbb, 0xf3, 0x16, 0xe8, 0xd9, 0x40, 0xaf, 0x0a, 0xd3]);
        assert_eq!(rc4(b"Key", &ct).unwrap(), msg);
    }
}
