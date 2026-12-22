//! The crate error type.

use std::fmt;

/// Everything that can go wrong while reading or subsetting a font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data ended before a structure that it declares.
    Truncated(&'static str),
    /// A structure holds values that cannot be right.
    Malformed(&'static str),
    /// A table that the operation needs is not in the font.
    MissingTable([u8; 4]),
    /// The font uses a feature this crate does not read.
    Unsupported(&'static str),
    /// A safety limit was reached (recursion depth, operation count, size).
    Limit(&'static str),
    /// A glyph id is not in the font.
    GlyphOutOfRange(u16),
    /// A collection was asked for a font it does not have.
    FontIndexOutOfRange {
        /// The index asked for.
        index: u32,
        /// How many fonts the collection holds.
        count: u32,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated(what) => write!(f, "The font file ends too early: {what} is cut off."),
            Error::Malformed(what) => write!(f, "The font file is damaged: {what}."),
            Error::MissingTable(tag) => write!(f, "The font has no '{}' table, which this needs.", String::from_utf8_lossy(tag)),
            Error::Unsupported(what) => write!(f, "This kind of font is not supported: {what}."),
            Error::Limit(what) => write!(f, "The font is too complex to process: {what}."),
            Error::GlyphOutOfRange(g) => write!(f, "Glyph {g} is not in the font."),
            Error::FontIndexOutOfRange { index, count } => {
                write!(f, "The font collection has {count} fonts, so font {index} does not exist.")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Result with the crate [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
