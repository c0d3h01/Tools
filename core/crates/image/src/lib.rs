//! The image tools' own logic: sizes and crops, pixel work on RGBA buffers,
//! and lossless metadata removal. Decoding and encoding live in the codec
//! crates; this crate only ever sees pixels or container bytes.

pub mod geometry;
pub mod metadata;
pub mod pixels;
