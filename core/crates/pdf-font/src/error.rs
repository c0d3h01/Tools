//! The crate's error type.

use std::fmt;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Why an operation failed. Every message is written for a person reading it.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The PDF itself could not be read.
    Pdf(tools_pdf::Error),
    /// An embedded TrueType or OpenType program could not be read.
    Font(tools_font::Error),
    /// A font program or font dictionary is damaged; the text says what.
    Malformed(&'static str),
    /// Something is larger than the crate allows; the text says what.
    TooLarge(&'static str),
    /// A glyph program ran longer than allowed or called itself.
    Runaway(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Pdf(e) => e.fmt(f),
            Error::Font(e) => write!(f, "an embedded font could not be read: {e}"),
            Error::Malformed(m) => write!(f, "a font in this PDF is damaged: {m}"),
            Error::TooLarge(what) => write!(f, "{what} is larger than this reader allows"),
            Error::Runaway(what) => write!(f, "a glyph in this PDF could not be drawn: {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<tools_pdf::Error> for Error {
    fn from(e: tools_pdf::Error) -> Self {
        Error::Pdf(e)
    }
}

impl From<tools_font::Error> for Error {
    fn from(e: tools_font::Error) -> Self {
        Error::Font(e)
    }
}
