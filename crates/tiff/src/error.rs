//! The crate's error type.

use std::fmt;

/// Why reading or writing a TIFF failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data does not start with a TIFF header.
    NotTiff,
    /// The data ends before something it promises; the message says what.
    Truncated(&'static str),
    /// The data is malformed; the message says how.
    Corrupt(String),
    /// The file uses a feature this crate does not decode; the message names it.
    Unsupported(String),
    /// A size or count is larger than the configured [`crate::Limits`] allow.
    LimitExceeded(&'static str),
    /// A page index past the last page.
    PageOutOfRange,
    /// The caller passed inconsistent input to the writer or encoder.
    InvalidInput(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotTiff => f.write_str("the file is not a TIFF image"),
            Error::Truncated(what) => write!(f, "the TIFF file ends too early ({what})"),
            Error::Corrupt(m) => write!(f, "the TIFF file is damaged: {m}"),
            Error::Unsupported(m) => {
                write!(f, "this TIFF uses a feature that is not supported: {m}")
            }
            Error::LimitExceeded(what) => write!(f, "the TIFF image is too large to open ({what})"),
            Error::PageOutOfRange => f.write_str("the TIFF file has no page with that number"),
            Error::InvalidInput(m) => write!(f, "the image data passed in is not valid: {m}"),
        }
    }
}

impl std::error::Error for Error {}

/// Shorthand for building [`Error::Corrupt`].
pub(crate) fn corrupt(msg: impl Into<String>) -> Error {
    Error::Corrupt(msg.into())
}

/// Shorthand for building [`Error::Unsupported`].
pub(crate) fn unsupported(msg: impl Into<String>) -> Error {
    Error::Unsupported(msg.into())
}

/// The crate's result type.
pub type Result<T> = std::result::Result<T, Error>;
