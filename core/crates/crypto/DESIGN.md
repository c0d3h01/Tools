# tools-crypto design

## What it does

Hashes, checksums and ciphers for the Tools site, written from scratch:

- **Hashes** (one-shot and incremental): MD5 (RFC 1321), SHA-1, SHA-224,
  SHA-256, SHA-384, SHA-512 and SHA-512/256 (FIPS 180-4).
- **CRC-32** (the IEEE / ISO 3309 polynomial used by zip, gzip and PNG),
  because the site's file-hash tool offers it beside the digests.
- **HMAC** (RFC 2104) over any of the hashes, with `hmac_sha256` as a shortcut.
- **RC4** stream cipher, keys 1 to 256 bytes.
- **AES-128/192/256** (FIPS 197): key expansion and single-block encrypt and
  decrypt.
- **Block modes** (SP 800-38A): ECB over whole blocks, CBC with and without
  PKCS#7 padding, and the PDF layout where the 16-byte IV is written in front
  of the ciphertext.
- **PDF helper**: the ISO 32000-2 Algorithm 2.B hash used by the standard
  security handler revision 6 (SHA-256/384/512 and AES-128-CBC loop).
- **Hex** encode and decode, and a constant-time byte comparison.

## What it doesn't do

- No random numbers. Anything that needs an IV or a key takes it from the
  caller; in the browser that is `crypto.getRandomValues`.
- No public-key crypto, no AEAD modes, no key derivation besides the PDF hash.
- No PDF key derivation for revisions 2 to 4 (Algorithms 2, 3, 4, 5): those
  are short compositions of MD5 and RC4 and belong in the PDF crate.
- MD5 and SHA-1 are broken for collision resistance. They are here for
  checksums and for reading old PDFs, never for new security decisions.
  RC4 is likewise only here because PDF revisions 2 to 4 need it.

## Public API (summary)

```text
// hashes: each type has new(), update(&[u8]), finalize(self) -> [u8; N],
// reset(), and a one-shot fn; all are Clone so a state can be forked.
Md5, Sha1, Sha224, Sha256, Sha384, Sha512, Sha512_256, Crc32
md5(&[u8]) -> [u8;16]   sha1 -> [u8;20]   sha224 -> [u8;28]  sha256 -> [u8;32]
sha384 -> [u8;48]       sha512 -> [u8;64] sha512_256 -> [u8;32]
crc32(&[u8]) -> u32

trait Digest { OUTPUT_LEN, BLOCK_LEN, new, update, finalize_vec, ... }
enum HashAlgorithm { Md5, Sha1, Sha224, Sha256, Sha384, Sha512, Sha512_256, Crc32 }
  ::from_name(&str) -> Option<Self>, ::name(), ::output_len(), ::hasher() -> AnyHasher
  ::digest(&[u8]) -> Vec<u8>
AnyHasher { update, finalize -> Vec<u8>, algorithm }    // runtime-chosen, Clone

Hmac<D: Digest>::new(key), update, finalize_vec;  hmac_sha256(key, msg) -> [u8;32]

Rc4::new(key) -> Result<Rc4>; apply_keystream(&mut [u8]); skip(n)
rc4(key, data) -> Result<Vec<u8>>

Aes::new(key) -> Result<Aes>   // 16, 24 or 32 bytes
  encrypt_block(&mut [u8;16]), decrypt_block(&mut [u8;16]), key_len()
ecb_encrypt(&Aes, &mut [u8]) -> Result<()>      ecb_decrypt likewise
cbc_encrypt(&Aes, &[u8;16] iv, &mut [u8]) -> Result<()>   // no padding, in place
cbc_decrypt(&Aes, &[u8;16] iv, &mut [u8]) -> Result<()>
cbc_encrypt_pkcs7(&Aes, &[u8;16], &[u8]) -> Vec<u8>
cbc_decrypt_pkcs7(&Aes, &[u8;16], &[u8]) -> Result<Vec<u8>>
cbc_encrypt_iv_prefixed(&Aes, &[u8;16], &[u8]) -> Vec<u8>  // IV || C (PDF)
cbc_decrypt_iv_prefixed(&Aes, &[u8]) -> Result<Vec<u8>>
pkcs7_pad(&[u8]) -> Vec<u8>, pkcs7_unpad(&[u8]) -> Result<&[u8]>

pdf_r6_hash(password, salt: &[u8;8], user_key: &[u8]) -> Result<[u8;32]>

to_hex(&[u8]) -> String, from_hex(&str) -> Result<Vec<u8>>, ct_eq(&[u8], &[u8]) -> bool
Error (Display + std::error::Error), Result<T>
```

## Data structures and algorithms

**Merkle-Damgard hashes.** Every hasher keeps the chaining state, a one-block
buffer (64 bytes for MD5/SHA-1/SHA-256, 128 for SHA-512 family), the buffer
fill count and the total length in bytes. `update` tops up a partial buffer,
then compresses whole blocks straight from the input slice, then buffers the
tail, so it is O(n) with no allocation. The message length is kept in bytes
as `u64` (MD5, SHA-1, SHA-256 family) or `u128` (SHA-512 family) and turned
into the bit count only at padding time. MD5 stores the bit count modulo
2^64 as RFC 1321 says; the SHA-256 family is defined only below 2^64 bits
(2 EiB), which a browser can't reach, and wraps beyond it. Padding is
`0x80`, zeros, then the length, spilling into a second block when fewer than
8 (or 16) bytes remain, which covers the block-boundary cases.

The compression functions are the straight FIPS 180-4 / RFC 1321 round
functions. MD5 and SHA-1 use a 16-word rolling message schedule; SHA-256
and SHA-512 expand the full 64/80-word schedule first, which measured about
50% faster than the rolling form. SHA-224 and SHA-384 /
SHA-512/256 are the 256 and 512 cores with different initial values and a
truncated output, so they share code through a private core type.

**CRC-32.** Byte-wise table-driven (a 256-entry table built in a `const fn`),
reflected polynomial `0xEDB88320`. Slice-by-8 would be faster but the table
version is already far faster than reading a file in the browser.

**HMAC.** Generic over a `Digest` trait: key longer than the block is hashed,
then padded with zeros, then the usual inner and outer pads. Inner and outer
states are kept so `finalize` is one more compression each.

**RC4.** 256-byte state, KSA then PRGA (`i`, `j` indices as `u8` with wrapping
arithmetic, so no bounds checks can fail). O(1) per byte.

**AES.** The S-box and its inverse are fixed 256-byte tables. Rounds are done
on the state as four big-endian `u32` columns: SubBytes and ShiftRows are
combined as table lookups, MixColumns uses `xtime` on packed bytes (four
bytes in parallel inside a `u32`). Decryption uses the straightforward
inverse cipher (InvShiftRows, InvSubBytes, AddRoundKey, InvMixColumns).
The key schedule is computed once in `Aes::new` (44, 52 or 60 words).

*Timing trade-off.* S-box lookups indexed by secret bytes leak through cache
timing to an attacker who shares the CPU and can time many operations. A
server handling other people's keys should use bitsliced AES or hardware
instructions. Here the code runs inside the user's own browser tab on the
user's own files and password, so the attacker model that cache timing
needs does not apply, and a compact table is clearer and faster than a
bitsliced version written without SIMD. Only 512 bytes of tables are used
(no 4 KiB T-tables), which keeps the cache footprint and the leak small.

**Modes.** ECB and CBC work in place over slices whose length must be a
multiple of 16 (else `Err`). PKCS#7 removal checks that the pad length is 1
to 16, not larger than the data, and that every pad byte matches; any
failure is `Err(Error::BadPadding)`. The check runs over all 16 final bytes
without an early exit. (A padding oracle needs a remote party asking for
many decryptions, which this setting doesn't have, but there is no cost to
doing it the careful way.)

**PDF R6 hash (Algorithm 2.B).** K = SHA-256(password || salt || udata); then
at least 64 rounds of: K1 = (password || K || udata) repeated 64 times,
E = AES-128-CBC(key K[0..16], IV K[16..32], K1) with no padding, choose
SHA-256/384/512 by the sum of the first 16 bytes of E modulo 3, K = hash(E);
stop after round 63 or later once the last byte of E is at most round − 32.
The password is truncated to 127 bytes as the standard says, and `udata`
must be empty or 48 bytes. Work per round is about 64 × (127 + 64 + 48)
bytes at most, so the loop is bounded (the stop rule ends it by round
~255 + 32 at the very latest, since the last byte of E is at most 255).

**Key hygiene.** `Debug` for `Aes`, `Rc4`, `Hmac` and the hashers prints no
state. `Aes`, `Rc4` and the hashers overwrite their state with zeros
on drop (and `Hmac` through its inner hashers). There is no `unsafe`, so
this is a plain write followed by `core::hint::black_box`, which discourages
but cannot strictly guarantee that the compiler keeps the write. Copies made
by moves or by the caller are outside our control.

## Bad input

There is very little parsing. The rules: no `unwrap`, `expect`, or input-driven
indexing that can panic; lengths and key sizes are checked and reported as
`Error` values (`InvalidKeyLength`, `InvalidLength`, `BadPadding`,
`InvalidHex`, `InvalidInput`). Fixed-size arrays are used for blocks and IVs so
the type system rules out wrong IV sizes. Hashing accepts any input length.
No function allocates more than a constant multiple of its input.

## Complexity

All hashes, CRC-32, RC4 and the modes are O(n) time and O(1) extra space
(the padded/unpadded results are O(n) output). AES key expansion is O(1).
`pdf_r6_hash` is O(1) in the input (password capped at 127 bytes, at most
~300 rounds of ~15 KiB).

## Test plan

- Unit tests in each module for internal pieces (padding edge cases, xtime,
  S-box inverse, hex parsing).
- Known-answer vectors in `tests/`:
  - MD5: the full RFC 1321 Appendix A.5 suite.
  - Every SHA variant: FIPS 180-4 / NIST examples "abc", the empty string,
    the 448-bit and 896-bit messages, and one million `a`.
  - AES: FIPS 197 Appendix C (128/192/256) encrypt and decrypt, Appendix A
    key expansion checkpoints, SP 800-38A F.2 CBC vectors for all three key
    sizes, F.1 ECB.
  - RC4: RFC 6229 keystream at the listed offsets for 40-to-256-bit keys.
  - HMAC-SHA256: RFC 4231 cases.
  - CRC-32: the check value `cbf43926` for "123456789".
- Cross-check fixtures in `tests/data/`, made with python3 `hashlib` and the
  `cryptography` package from inputs produced by a splitmix64 generator that
  the Rust tests reimplement:
  - every hash over random lengths 0..10000, including each block boundary
    ±1, so length padding is checked at 55/56/64/111/112/128 and so on;
  - AES-ECB/CBC and RC4 over random keys, IVs and lengths;
  - the PDF R6 hash, from an independent Python transcription that was
    itself checked by having poppler open an AES-256 PDF it encrypted.
- Property tests: incremental == one-shot for random chunkings, cloned
  states diverge correctly, encrypt/decrypt round trips for every mode and
  key size, PKCS#7 corruption (wrong last byte, zero, > 16, inconsistent
  bytes, truncated ciphertext, non-multiple lengths) always gives `Err`.
- Huge lengths: a unit test checks the padding encodes 2^61-byte (2^64-bit)
  boundary lengths correctly, and an `#[ignore]`d test hashes 5 GiB of zeros
  against Python's answers (run with `--release -- --ignored`).
- Throughput: `cargo run --release --example throughput`. On the
  development machine (x86-64, native, one core), 64 MiB inputs:

  | | MB/s | | MB/s |
  | --- | --- | --- | --- |
  | MD5 | 476 | AES-128-CBC encrypt | 123 |
  | SHA-1 | 385 | AES-128-CBC decrypt | 99 |
  | SHA-224/256 | 270-286 | AES-256-CBC encrypt | 122 |
  | SHA-384/512, 512/256 | 438-445 | AES-256-CBC decrypt | 76 |
  | CRC-32 | 462 | RC4 | 461 |

  `pdf_r6_hash` takes about 2 ms per call. WebAssembly is typically
  1.5-2x slower than native for this kind of integer code.

## Fixture scripts

`tests/data/gen_vectors.py` remakes `hash_vectors.txt`, `cipher_vectors.txt`
and `r6_vectors.txt`; `gen_huge.py` remakes `huge_zeros.txt`;
`check_r6_with_poppler.py` checks the Python Algorithm 2.B by writing an
AES-256 PDF and opening it with `pdftoppm` (user, owner and wrong password).
None of them is needed by `cargo test`.
