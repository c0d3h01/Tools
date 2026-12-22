//! The WebAssembly module that the Tools site loads. `abi` is the only part
//! that talks to JavaScript; `ops` maps each operation name to the crate that
//! does the work.
//!
//! It is built three times (see `scripts/build-wasm.mjs`): the `basic` feature
//! gives the module every tool loads, the `pdf` feature a separate module that
//! draws PDF pages and the `ocr` feature one that recognises text, so tools
//! that don't need those never download them.

pub mod abi;
pub mod ops;
#[cfg(feature = "basic")]
mod ops_codec;
#[cfg(feature = "basic")]
mod ops_data;
#[cfg(feature = "basic")]
mod ops_editor;
#[cfg(feature = "basic")]
mod ops_hash;
#[cfg(feature = "basic")]
mod ops_image;
#[cfg(feature = "ocr")]
mod ops_ocr;
#[cfg(feature = "pdf")]
mod ops_pdf;
#[cfg(feature = "basic")]
mod ops_qr;
#[cfg(feature = "basic")]
mod ops_zip;
pub mod value;
