//! DEFLATE (RFC 1951), zlib (RFC 1950) and gzip (RFC 1952), written from scratch.
//!
//! Whole-buffer compression and decompression plus the CRC-32 and Adler-32
//! checksums. Decoders never panic on bad input: they return [`Error`], can be
//! capped with [`InflateOptions::max_output`], and in lenient mode hand back
//! whatever decoded before the damage.
//!
//! ```
//! let text = b"hello hello hello hello, world".repeat(10);
//! let packed = tools_flate::zlib_compress(&text, 6);
//! assert!(packed.len() < text.len());
//! assert_eq!(tools_flate::zlib_decompress(&packed).unwrap(), text);
//!
//! // Cap the output size for untrusted input.
//! let opts = tools_flate::InflateOptions { max_output: Some(10), lenient: false };
//! assert_eq!(
//!     tools_flate::zlib_decompress_with(&packed, opts),
//!     Err(tools_flate::Error::TooLarge)
//! );
//! ```

use std::fmt;

mod bits;
mod checksum;
mod deflate;
mod huffman;
mod inflate;
mod tables;
mod wrap;

pub use checksum::Adler32;

/// Why decompression failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The input ended before the stream was complete.
    UnexpectedEof,
    /// The stream is malformed; the message says where.
    Corrupt(&'static str),
    /// A checksum (Adler-32 or CRC-32) did not match.
    Checksum,
    /// The output would exceed the caller's limit.
    TooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnexpectedEof => f.write_str("compressed data ends too early"),
            Error::Corrupt(m) => write!(f, "compressed data is damaged: {m}"),
            Error::Checksum => f.write_str("compressed data failed its checksum"),
            Error::TooLarge => f.write_str("decompressed data is larger than allowed"),
        }
    }
}

impl std::error::Error for Error {}

/// Options for decompression.
#[derive(Debug, Clone, Copy, Default)]
pub struct InflateOptions {
    /// Stop with [`Error::TooLarge`] past this many output bytes.
    pub max_output: Option<usize>,
    /// Return whatever decoded before a truncation or error instead of failing
    /// (PDF readers need this for damaged streams). Checksums are not checked.
    /// [`Error::TooLarge`] is still returned when `max_output` is exceeded.
    pub lenient: bool,
}

/// Compress to a raw DEFLATE stream. `level` is 0 (store) to 9 (best);
/// higher values are treated as 9.
pub fn deflate(data: &[u8], level: u8) -> Vec<u8> {
    deflate::deflate(data, level)
}

/// Decompress a raw DEFLATE stream.
pub fn inflate(data: &[u8]) -> Result<Vec<u8>, Error> {
    inflate_with(data, InflateOptions::default())
}

/// Decompress a raw DEFLATE stream with options. Bytes after the final block
/// are ignored.
pub fn inflate_with(data: &[u8], opts: InflateOptions) -> Result<Vec<u8>, Error> {
    wrap::inflate_raw(data, opts).map(|r| r.out)
}

/// Decompress a raw DEFLATE stream and also return how many input bytes it
/// used (a partly used last byte counts as used), so data that follows the
/// stream can be found.
///
/// ```
/// let mut data = tools_flate::deflate(b"abcabcabc", 6);
/// let n = data.len();
/// data.extend_from_slice(b"TRAILER");
/// let (out, used) = tools_flate::inflate_prefix(&data, Default::default()).unwrap();
/// assert_eq!((out.as_slice(), used), (&b"abcabcabc"[..], n));
/// ```
pub fn inflate_prefix(data: &[u8], opts: InflateOptions) -> Result<(Vec<u8>, usize), Error> {
    wrap::inflate_raw(data, opts).map(|r| (r.out, r.used))
}

/// Compress to a zlib stream.
pub fn zlib_compress(data: &[u8], level: u8) -> Vec<u8> {
    wrap::zlib_compress(data, level)
}

/// Decompress a zlib stream.
pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, Error> {
    zlib_decompress_with(data, InflateOptions::default())
}

/// Decompress a zlib stream with options. In lenient mode a stream whose
/// header is wrong is retried as raw DEFLATE, and the trailer is not checked.
pub fn zlib_decompress_with(data: &[u8], opts: InflateOptions) -> Result<Vec<u8>, Error> {
    wrap::zlib_decompress(data, opts)
}

/// Compress to a gzip member (no file name, modification time 0).
pub fn gzip_compress(data: &[u8], level: u8) -> Vec<u8> {
    wrap::gzip_compress(data, level)
}

/// Decompress a gzip stream (all members, concatenated).
pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, Error> {
    gzip_decompress_with(data, InflateOptions::default())
}

/// Decompress a gzip stream (all members, concatenated) with options.
/// `max_output` applies to the total. Trailing zero bytes are ignored.
pub fn gzip_decompress_with(data: &[u8], opts: InflateOptions) -> Result<Vec<u8>, Error> {
    wrap::gzip_decompress(data, opts)
}

/// CRC-32 (IEEE 802.3, as used by gzip, ZIP and PNG).
pub fn crc32(data: &[u8]) -> u32 {
    Crc32::new().update(data).finish()
}

/// Adler-32 (as used by zlib).
pub fn adler32(data: &[u8]) -> u32 {
    Adler32::new().update(data).finish()
}

/// Incremental CRC-32.
///
/// ```
/// let c = tools_flate::Crc32::new().update(b"1234").update(b"56789").finish();
/// assert_eq!(c, 0xCBF4_3926);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    /// A fresh CRC.
    pub const fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }
    /// Feed bytes.
    #[must_use]
    pub fn update(mut self, data: &[u8]) -> Self {
        self.0 = checksum::crc32_update(self.0, data);
        self
    }
    /// The final value.
    pub fn finish(self) -> u32 {
        !self.0
    }
}
