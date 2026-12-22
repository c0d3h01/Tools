//! The PDF revision 6 password hash (ISO 32000-2, Algorithm 2.B).

use crate::aes::Aes;
use crate::error::{Error, Result};
use crate::modes::cbc_encrypt;
use crate::sha256::sha256;
use crate::sha512::{sha384, sha512};
use crate::wipe::wipe_bytes;

/// Computes the ISO 32000-2 Algorithm 2.B hash used by the standard
/// security handler revision 6 (AES-256).
///
/// - `password`: the UTF-8 password after SASLprep; only the first 127
///   bytes are used, as the standard says.
/// - `salt`: the 8-byte validation or key salt from `/U` or `/O`.
/// - `user_key`: empty when hashing for the user password, or the 48-byte
///   `/U` value when hashing for the owner password.
///
/// Returns the 32-byte hash. To check a user password compare it with the
/// first 32 bytes of `/U` (salt = `/U[32..40]`); the file key is then
/// AES-256-CBC-decrypted from `/UE` with key = hash over salt `/U[40..48]`
/// and a zero IV, which the PDF crate does with [`crate::cbc_decrypt`].
///
/// Errors with [`Error::InvalidInput`] if `user_key` is neither empty nor 48
/// bytes.
pub fn pdf_r6_hash(password: &[u8], salt: &[u8; 8], user_key: &[u8]) -> Result<[u8; 32]> {
    if !user_key.is_empty() && user_key.len() != 48 {
        return Err(Error::InvalidInput(
            "The PDF owner hash needs the 48-byte /U value, or none for the user password.",
        ));
    }
    let pw = &password[..password.len().min(127)];

    let mut seed = Vec::with_capacity(pw.len() + 8 + user_key.len());
    seed.extend_from_slice(pw);
    seed.extend_from_slice(salt);
    seed.extend_from_slice(user_key);
    let mut k: Vec<u8> = sha256(&seed).to_vec();
    wipe_bytes(&mut seed);

    let mut round: u32 = 0;
    loop {
        let unit = pw.len() + k.len() + user_key.len();
        let mut e = Vec::with_capacity(unit * 64);
        for _ in 0..64 {
            e.extend_from_slice(pw);
            e.extend_from_slice(&k);
            e.extend_from_slice(user_key);
        }
        let aes = Aes::new(&k[..16])?;
        let mut iv = [0u8; 16];
        iv.copy_from_slice(&k[16..32]);
        // 64 copies always make a whole number of 16-byte blocks.
        cbc_encrypt(&aes, &iv, &mut e)?;
        wipe_bytes(&mut iv);

        // The first 16 bytes of E as a big-endian number, modulo 3, equals
        // the sum of those bytes modulo 3 because 256 = 1 (mod 3).
        let sum: u32 = e.iter().take(16).map(|&b| u32::from(b)).sum();
        let next: Vec<u8> = match sum % 3 {
            0 => sha256(&e).to_vec(),
            1 => sha384(&e).to_vec(),
            _ => sha512(&e).to_vec(),
        };
        wipe_bytes(&mut k);
        k = next;
        round += 1;
        let last = u32::from(e.last().copied().unwrap_or(0));
        wipe_bytes(&mut e);
        // At least 64 rounds; then stop once the last byte of E is at most
        // round - 32. Since that byte is at most 255 this ends by round 287.
        if round >= 64 && last + 32 <= round {
            break;
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&k[..32]);
    wipe_bytes(&mut k);
    Ok(out)
}
