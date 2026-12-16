//! The crate's error type.

use std::fmt;

/// Why a page could not be drawn. Problems inside the page (a broken image,
/// an unreadable font, a bad operator) do not fail the page: they are
/// skipped and listed in [`crate::Renderer::warnings`].
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The document or page could not be read.
    Pdf(tools_pdf::Error),
    /// The page would need more pixels than allowed.
    TooLarge {
        /// Width in pixels at the requested scale.
        width: u64,
        /// Height in pixels at the requested scale.
        height: u64,
        /// The most pixels allowed.
        limit: u64,
    },
    /// The page needs more drawing operations than allowed.
    TooComplex {
        /// The most operations allowed.
        limit: usize,
    },
    /// The options are not usable (a scale that is zero, negative or not a
    /// number).
    Options(&'static str),
    /// The drawing surface could not be made.
    Canvas(tools_raster::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Pdf(e) => e.fmt(f),
            Error::TooLarge { width, height, limit } => write!(
                f,
                "the page would be {width} by {height} pixels, more than the {limit} pixels allowed; choose a lower resolution"
            ),
            Error::TooComplex { limit } => write!(
                f,
                "the page needs more than {limit} drawing operations, so it was not drawn; it may be damaged or made to slow readers down"
            ),
            Error::Options(m) => f.write_str(m),
            Error::Canvas(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<tools_pdf::Error> for Error {
    fn from(e: tools_pdf::Error) -> Self {
        Error::Pdf(e)
    }
}

impl From<tools_raster::Error> for Error {
    fn from(e: tools_raster::Error) -> Self {
        Error::Canvas(e)
    }
}

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
