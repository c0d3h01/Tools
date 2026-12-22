//! PNG decoder and encoder, lossless metadata stripping and a colour
//! quantizer for "lossy PNG", written from scratch.
//!
//! - [`decode`] reads every colour type, bit depth (1, 2, 4, 8, 16) and the
//!   Adam7 interlace, with CRC checks, size limits and an optional lenient
//!   mode for damaged files.
//! - [`encode`] writes a PNG from 8- or 16-bit RGBA, RGB, grey, grey-alpha or
//!   indexed pixels, picking the smallest colour layout and row filters.
//! - [`strip_metadata`] drops text, EXIF and timestamp chunks while copying
//!   the image data byte for byte.
//! - [`quantize`] reduces RGBA8 pixels to at most 256 colours, keeping
//!   transparency and sharp edges; [`encode_lossy`] and [`optimize`] build on
//!   it.
//!
//! ```no_run
//! use tools_png::{decode, encode, DecodeOptions, EncodeOptions, ImageRef, Output, PixelsRef};
//!
//! # fn main() -> Result<(), tools_png::Error> {
//! # let png_bytes: Vec<u8> = Vec::new();
//! let opts = DecodeOptions { output: Output::Rgba8, ..DecodeOptions::default() };
//! let img = decode(&png_bytes, &opts)?;
//! let rgba = img.pixels.as_u8().unwrap_or(&[]);
//! let again = encode(
//!     &ImageRef { width: img.header.width, height: img.header.height, pixels: PixelsRef::Rgba8(rgba) },
//!     &EncodeOptions::default(),
//! )?;
//! # let _ = again;
//! # Ok(())
//! # }
//! ```

mod chunk;
mod decode;
mod encode;
mod error;
mod filter;
mod lossy;
mod meta;
mod quant;
mod reduce;
mod types;

pub use chunk::{strip_metadata, StripFound, StripOptions, Stripped};
pub use decode::{decode, read_info, DecodeOptions, Decoded, Info, Layout, Output, Pixels};
pub use encode::{encode, EncodeOptions, FilterStrategy, ImageRef, PixelsRef};
pub use error::Error;
pub use filter::{filter_row, unfilter_row, FilterType};
pub use lossy::{colors_for_quality, encode_lossy, optimize, LossyOptions, OptimizeOptions, Optimized};
pub use meta::{Chromaticities, IccProfile, Metadata, PhysicalDims, TextChunk, TextKind, Timestamp};
pub use quant::{quantize, QuantizeOptions, Quantized};
pub use types::{ColorType, Header, Transparency};

/// The eight bytes every PNG file starts with.
pub const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
