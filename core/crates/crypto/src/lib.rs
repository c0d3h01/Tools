//! Hashes, checksums and ciphers for the Tools site, written from scratch.
//!
//! - Hashes: [`Md5`], [`Sha1`], [`Sha224`], [`Sha256`], [`Sha384`],
//!   [`Sha512`], [`Sha512_256`], each with a one-shot function and an
//!   incremental hasher (`new` / `update` / `finalize`, `Clone` to fork).
//! - Checksum: [`Crc32`] / [`crc32`].
//! - [`Hmac`] over any hash, with [`hmac_sha256`] as a shortcut.
//! - Ciphers: [`Rc4`] and [`Aes`] (128/192/256) with ECB and CBC modes,
//!   PKCS#7 padding and the IV-prefixed layout PDF files use.
//! - [`pdf_r6_hash`]: the password hash of the PDF standard security
//!   handler revision 6 (ISO 32000-2, Algorithm 2.B).
//!
//! MD5, SHA-1 and RC4 are broken for security purposes. They are here for
//! checksums and for reading older PDF files.
//!
//! Nothing here makes random numbers: callers pass IVs in.
//!
//! ```
//! use tools_crypto::{sha256, to_hex, Aes, Sha256, cbc_encrypt_pkcs7, cbc_decrypt_pkcs7};
//!
//! assert_eq!(
//!     to_hex(&sha256(b"abc")),
//!     "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
//! );
//!
//! let mut h = Sha256::new();
//! h.update(b"a");
//! h.update(b"bc");
//! assert_eq!(h.finalize(), sha256(b"abc"));
//!
//! let aes = Aes::new(&[7u8; 32]).unwrap();
//! let iv = [1u8; 16];
//! let sealed = cbc_encrypt_pkcs7(&aes, &iv, b"hello");
//! assert_eq!(cbc_decrypt_pkcs7(&aes, &iv, &sealed).unwrap(), b"hello");
//! ```

mod aes;
mod crc32;
mod digest;
mod error;
mod hex;
mod hmac;
mod md5;
mod modes;
mod pdf;
mod rc4;
mod sha1;
mod sha256;
mod sha512;
mod wipe;

pub use crate::aes::Aes;
pub use crate::crc32::{crc32, Crc32};
pub use crate::digest::{AnyHasher, Digest, HashAlgorithm};
pub use crate::error::{Error, Result};
pub use crate::hex::{ct_eq, from_hex, to_hex};
pub use crate::hmac::{hmac_sha256, Hmac};
pub use crate::md5::{md5, Md5};
pub use crate::modes::{
    cbc_decrypt, cbc_decrypt_iv_prefixed, cbc_decrypt_pkcs7, cbc_encrypt, cbc_encrypt_iv_prefixed, cbc_encrypt_pkcs7, ecb_decrypt,
    ecb_encrypt, pkcs7_pad, pkcs7_unpad, BLOCK_LEN,
};
pub use crate::pdf::pdf_r6_hash;
pub use crate::rc4::{rc4, Rc4};
pub use crate::sha1::{sha1, Sha1};
pub use crate::sha256::{sha224, sha256, Sha224, Sha256};
pub use crate::sha512::{sha384, sha512, sha512_256, Sha384, Sha512, Sha512_256};
