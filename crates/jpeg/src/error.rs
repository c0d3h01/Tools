//! The crate's error type.

use std::fmt;

/// Everything that can go wrong while reading or writing a JPEG.
///
/// Every variant carries, or produces, a plain sentence that can be shown to
/// a person as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The bytes do not start with a JPEG start-of-image marker.
    NotJpeg,
    /// The file ends before the part named in the message.
    Truncated(&'static str),
    /// A header or table is malformed; the message says which.
    Invalid(String),
    /// A valid JPEG that uses a feature this crate does not implement.
    Unsupported(String),
    /// The image is larger than the configured limits allow.
    TooLarge(String),
    /// The compressed data is damaged and strict decoding was requested.
    Damaged(String),
    /// The encoder was given arguments that don't fit together.
    BadInput(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotJpeg => f.write_str("This file is not a JPEG image."),
            Error::Truncated(what) => write!(f, "The JPEG ends before {what}. The file may be incomplete."),
            Error::Invalid(msg) => write!(f, "The JPEG is damaged: {msg}."),
            Error::Unsupported(msg) => write!(f, "This JPEG uses {msg}, which is not supported."),
            Error::TooLarge(msg) => write!(f, "The image is too large: {msg}."),
            Error::Damaged(msg) => write!(f, "The JPEG's image data is damaged: {msg}."),
            Error::BadInput(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn invalid(msg: &str) -> Error {
    Error::Invalid(msg.to_string())
}
