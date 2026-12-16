//! The WebAssembly module that the Tools site loads. `abi` is the only part
//! that talks to JavaScript; `ops` maps each operation name to the crate that
//! does the work.

pub mod abi;
pub mod ops;
mod ops_codec;
mod ops_hash;
mod ops_image;
mod ops_pdf;
mod ops_qr;
mod ops_zip;
pub mod value;
