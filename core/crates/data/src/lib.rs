//! The Files & data tools' own logic: Base64, JSON, CSV, file sniffing and
//! ICO. Plain Rust with no dependencies, so `cargo test` runs it natively.

pub mod base64;
pub mod csv;
pub mod ico;
pub mod json;
pub mod sniff;
