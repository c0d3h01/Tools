//! JPEG decoding, encoding and lossless metadata editing (ITU-T T.81,
//! JFIF T.871), written from scratch with no outside crates and no `unsafe`.
//!
//! - [`decode`] reads baseline, extended sequential and progressive Huffman
//!   JPEGs with 1, 3 or 4 components (grayscale, YCbCr, RGB, CMYK, YCCK),
//!   any sampling factors and restart intervals. Damaged data is decoded as
//!   far as possible and reported in [`Image::warnings`].
//! - [`encode`] writes baseline JPEGs at quality 1 to 100 with 4:4:4, 4:2:2
//!   or 4:2:0 chroma, optionally with optimised Huffman tables, and
//!   [`encode_to_size`] finds the best quality under a byte budget.
//! - [`meta`] reads EXIF orientation and strips or rewrites metadata
//!   segments without re-encoding.
//!
//! ```
//! use tools_jpeg::{decode, encode, EncodeOptions, PixelFormat, RawImage};
//!
//! // A 16x16 gradient.
//! let pixels: Vec<u8> = (0..16 * 16).flat_map(|i| [(i % 16 * 16) as u8, (i / 16 * 16) as u8, 128]).collect();
//! let img = RawImage { pixels: &pixels, width: 16, height: 16, format: PixelFormat::Rgb };
//! let jpeg = encode(&img, &EncodeOptions { quality: 90, ..EncodeOptions::default() })?;
//!
//! let back = decode(&jpeg)?;
//! assert_eq!((back.width, back.height, back.components()), (16, 16, 3));
//! assert!(back.warnings.is_empty());
//! # Ok::<(), tools_jpeg::Error>(())
//! ```

mod bits;
mod color;
mod dct;
mod decoder;
mod encoder;
mod error;
mod huffman;
pub mod meta;
mod tables;

pub use color::cmyk_to_rgb;
pub use decoder::{
    decode, decode_with, read_header, read_header_lenient, Adobe, Coding, ColorSpace, DecodeOptions, Header, Image, Jfif, Metadata,
};
pub use encoder::{encode, encode_to_size, Density, EncodeOptions, PixelFormat, RawImage, SizedEncoding, Subsampling};
pub use error::Error;
