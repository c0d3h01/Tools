//! Block cipher modes over [`Aes`] (NIST SP 800-38A) and PKCS#7 padding.
//!
//! The PDF standard security handler (AESV2 and AESV3) stores each string
//! and stream as `IV || AES-CBC(key, IV, PKCS#7(data))`; see
//! [`cbc_encrypt_iv_prefixed`] and [`cbc_decrypt_iv_prefixed`].

use crate::aes::Aes;
use crate::error::{Error, Result};

/// The AES block length in bytes.
pub const BLOCK_LEN: usize = 16;

fn check_blocks(len: usize) -> Result<()> {
    if len.is_multiple_of(BLOCK_LEN) {
        Ok(())
    } else {
        Err(Error::InvalidLength { got: len })
    }
}

fn blocks_mut(data: &mut [u8]) -> impl Iterator<Item = &mut [u8; BLOCK_LEN]> {
    data.chunks_exact_mut(BLOCK_LEN)
        .filter_map(|c| <&mut [u8; BLOCK_LEN]>::try_from(c).ok())
}

fn xor_into(dst: &mut [u8; BLOCK_LEN], src: &[u8; BLOCK_LEN]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= s;
    }
}

/// Encrypts whole blocks in place with ECB (each block on its own).
/// `data.len()` must be a multiple of 16.
pub fn ecb_encrypt(aes: &Aes, data: &mut [u8]) -> Result<()> {
    check_blocks(data.len())?;
    for b in blocks_mut(data) {
        aes.encrypt_block(b);
    }
    Ok(())
}

/// Decrypts whole blocks in place with ECB. `data.len()` must be a
/// multiple of 16.
pub fn ecb_decrypt(aes: &Aes, data: &mut [u8]) -> Result<()> {
    check_blocks(data.len())?;
    for b in blocks_mut(data) {
        aes.decrypt_block(b);
    }
    Ok(())
}

/// CBC-encrypts whole blocks in place, without padding. `data.len()` must
/// be a multiple of 16 (an empty slice is fine and does nothing).
pub fn cbc_encrypt(aes: &Aes, iv: &[u8; BLOCK_LEN], data: &mut [u8]) -> Result<()> {
    check_blocks(data.len())?;
    let mut prev = *iv;
    for b in blocks_mut(data) {
        xor_into(b, &prev);
        aes.encrypt_block(b);
        prev = *b;
    }
    Ok(())
}

/// CBC-decrypts whole blocks in place, without removing padding.
/// `data.len()` must be a multiple of 16.
pub fn cbc_decrypt(aes: &Aes, iv: &[u8; BLOCK_LEN], data: &mut [u8]) -> Result<()> {
    check_blocks(data.len())?;
    let mut prev = *iv;
    for b in blocks_mut(data) {
        let ct = *b;
        aes.decrypt_block(b);
        xor_into(b, &prev);
        prev = ct;
    }
    Ok(())
}

/// Appends PKCS#7 padding for 16-byte blocks: 1 to 16 bytes, each equal to
/// the pad length. The result is never empty.
pub fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let n = BLOCK_LEN - data.len() % BLOCK_LEN;
    let mut out = Vec::with_capacity(data.len() + n);
    out.extend_from_slice(data);
    out.resize(data.len() + n, n as u8);
    out
}

/// Checks and strips PKCS#7 padding for 16-byte blocks, returning the data
/// before it.
///
/// `data` must be a non-empty multiple of 16 bytes ([`Error::InvalidLength`]
/// otherwise). A pad length of 0 or above 16, or any pad byte that doesn't
/// match, gives [`Error::BadPadding`]. All of the last block is examined
/// whatever the pad length, so the time taken doesn't show where it failed.
pub fn pkcs7_unpad(data: &[u8]) -> Result<&[u8]> {
    check_blocks(data.len())?;
    let start = data.len().checked_sub(BLOCK_LEN).ok_or(Error::BadPadding)?;
    let tail = &data[start..];
    let n = tail[BLOCK_LEN - 1];
    let mut bad = u8::from(n == 0) | u8::from(usize::from(n) > BLOCK_LEN);
    for (i, &b) in tail.iter().enumerate() {
        let in_pad = u8::from(BLOCK_LEN - i <= usize::from(n));
        bad |= in_pad & u8::from(b != n);
    }
    if core::hint::black_box(bad) != 0 {
        return Err(Error::BadPadding);
    }
    Ok(&data[..data.len() - usize::from(n)])
}

/// CBC-encrypts `plaintext` with PKCS#7 padding. The output is 1 to 16
/// bytes longer than the input and does not include the IV.
pub fn cbc_encrypt_pkcs7(aes: &Aes, iv: &[u8; BLOCK_LEN], plaintext: &[u8]) -> Vec<u8> {
    let mut buf = pkcs7_pad(plaintext);
    // The padded length is always a whole number of blocks.
    let _ = cbc_encrypt(aes, iv, &mut buf);
    buf
}

/// CBC-decrypts `ciphertext` (without IV) and strips PKCS#7 padding.
///
/// Errors: [`Error::InvalidLength`] if it isn't a non-empty multiple of 16
/// bytes, [`Error::BadPadding`] if the padding is wrong (usually a wrong key).
pub fn cbc_decrypt_pkcs7(aes: &Aes, iv: &[u8; BLOCK_LEN], ciphertext: &[u8]) -> Result<Vec<u8>> {
    if ciphertext.is_empty() {
        return Err(Error::InvalidLength { got: 0 });
    }
    check_blocks(ciphertext.len())?;
    let mut buf = ciphertext.to_vec();
    cbc_decrypt(aes, iv, &mut buf)?;
    let keep = pkcs7_unpad(&buf)?.len();
    buf.truncate(keep);
    Ok(buf)
}

/// Encrypts as PDF does: returns `iv || CBC(PKCS#7(plaintext))`.
///
/// The caller supplies a fresh random IV for every string and stream.
pub fn cbc_encrypt_iv_prefixed(aes: &Aes, iv: &[u8; BLOCK_LEN], plaintext: &[u8]) -> Vec<u8> {
    let ct = cbc_encrypt_pkcs7(aes, iv, plaintext);
    let mut out = Vec::with_capacity(BLOCK_LEN + ct.len());
    out.extend_from_slice(iv);
    out.extend_from_slice(&ct);
    out
}

/// Decrypts PDF-style data: the first 16 bytes are the IV, the rest is
/// CBC ciphertext with PKCS#7 padding.
///
/// This is strict: data of exactly 16 bytes (an IV and nothing else) is
/// [`Error::InvalidLength`], and bad padding is [`Error::BadPadding`]. A PDF
/// reader that wants to be lenient with damaged files can use
/// [`cbc_decrypt`] and [`pkcs7_unpad`] directly.
pub fn cbc_decrypt_iv_prefixed(aes: &Aes, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < BLOCK_LEN {
        return Err(Error::InvalidLength { got: data.len() });
    }
    let (iv, ct) = data.split_at(BLOCK_LEN);
    let iv = <&[u8; BLOCK_LEN]>::try_from(iv).map_err(|_| Error::InvalidLength { got: data.len() })?;
    cbc_decrypt_pkcs7(aes, iv, ct).map_err(|e| match e {
        Error::InvalidLength { .. } => Error::InvalidLength { got: data.len() },
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_lengths() {
        for len in 0..40 {
            let p = pkcs7_pad(&vec![0xaa; len]);
            assert_eq!(p.len() % 16, 0);
            assert!(p.len() > len && p.len() <= len + 16);
            assert_eq!(pkcs7_unpad(&p).unwrap().len(), len);
        }
    }

    #[test]
    fn unpad_rejects() {
        let mut b = [5u8; 16];
        assert!(pkcs7_unpad(&b).is_ok());
        b[15] = 0;
        assert_eq!(pkcs7_unpad(&b), Err(Error::BadPadding));
        b[15] = 17;
        assert_eq!(pkcs7_unpad(&b), Err(Error::BadPadding));
        b[15] = 255;
        assert_eq!(pkcs7_unpad(&b), Err(Error::BadPadding));
        let mut c = [3u8; 16];
        c[13] = 2;
        assert_eq!(pkcs7_unpad(&c), Err(Error::BadPadding));
        let full = [16u8; 16];
        assert_eq!(pkcs7_unpad(&full).unwrap(), &[] as &[u8]);
        assert_eq!(pkcs7_unpad(&[]), Err(Error::BadPadding));
        assert_eq!(pkcs7_unpad(&[1u8; 15]), Err(Error::InvalidLength { got: 15 }));
    }
}
