//! The crate's error type.

use std::fmt;

/// Why reading a language file or recognising an image failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The language file ended before `what` was complete.
    Truncated(&'static str),
    /// The language file is damaged or not a language file; the message says
    /// what was wrong.
    Corrupt(String),
    /// The language file uses a feature this engine does not support.
    Unsupported(String),
    /// The gzip-compressed language file could not be decompressed.
    Decompress(tools_flate::Error),
    /// The image is larger than the limit in
    /// [`Options::max_pixels`](crate::Options::max_pixels).
    ImageTooLarge {
        /// Image width in pixels.
        width: u32,
        /// Image height in pixels.
        height: u32,
        /// The limit on `width * height`.
        max_pixels: u64,
    },
    /// The image description does not match its pixel buffer; the message
    /// says how.
    InvalidImage(&'static str),
    /// The progress callback asked to stop.
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated(what) => write!(f, "the language file ends too early (while reading {what}); download it again"),
            Error::Corrupt(m) => write!(f, "the language file is damaged: {m}; download it again"),
            Error::Unsupported(m) => write!(f, "the language file uses something this engine can't read: {m}"),
            Error::Decompress(e) => write!(f, "the language file could not be unpacked ({e}); download it again"),
            Error::ImageTooLarge { width, height, max_pixels } => write!(
                f,
                "the image is too large to recognise ({width} x {height} pixels, the limit is {max_pixels} pixels); use a lower resolution"
            ),
            Error::InvalidImage(m) => write!(f, "the image can't be read: {m}"),
            Error::Cancelled => f.write_str("text recognition was cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<tools_flate::Error> for Error {
    fn from(e: tools_flate::Error) -> Self {
        Error::Decompress(e)
    }
}

/// Shorthand for results in this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// A [`Error::Corrupt`] with a formatted message.
pub(crate) fn corrupt(msg: impl Into<String>) -> Error {
    Error::Corrupt(msg.into())
}
