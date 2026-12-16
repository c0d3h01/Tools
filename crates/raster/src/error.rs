use std::fmt;

/// Why something could not be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The canvas or layer size is zero or larger than the limits.
    BadSize,
    /// A coordinate, matrix entry, width or colour is NaN or infinite.
    NonFinite,
    /// The path, stroke or dash pattern needs more work than the limits allow.
    TooComplex,
    /// The pixel data does not match the stated image size or format.
    BadImage,
    /// Too many nested groups.
    TooDeep,
    /// `pop_group` was called with no group open.
    NoGroup,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::BadSize => "the page is too large to draw at this size; try a lower resolution",
            Error::NonFinite => "a shape has invalid coordinates and was skipped",
            Error::TooComplex => "a shape is too complex to draw and was skipped",
            Error::BadImage => "an image's data does not match its size and was skipped",
            Error::TooDeep => "the page nests transparency groups too deeply to draw",
            Error::NoGroup => "a transparency group was closed that was never opened",
        })
    }
}

impl std::error::Error for Error {}
