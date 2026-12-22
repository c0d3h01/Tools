use std::fmt;

/// Why a PNG could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The bytes do not start with the PNG signature.
    NotPng,
    /// The file ends in the middle of a chunk or before the image data is complete.
    Truncated,
    /// A chunk's CRC does not match its contents (the file is damaged).
    BadCrc,
    /// The chunk layout is wrong; the message says how.
    Malformed(&'static str),
    /// The header asks for something the standard does not allow.
    BadHeader(&'static str),
    /// A critical chunk this decoder does not know about.
    UnknownCritical([u8; 4]),
    /// The image is larger than the configured limits.
    TooLarge,
    /// The compressed image data is damaged.
    Compression(tools_flate::Error),
    /// The pixels handed to the encoder or quantizer do not fit the stated size.
    BadInput(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotPng => f.write_str("this file is not a PNG image"),
            Error::Truncated => f.write_str("the PNG file ends too early; it may be incomplete"),
            Error::BadCrc => f.write_str("the PNG file is damaged (a checksum does not match)"),
            Error::Malformed(m) => write!(f, "the PNG file is damaged: {m}"),
            Error::BadHeader(m) => write!(f, "the PNG header is invalid: {m}"),
            Error::UnknownCritical(t) => write!(
                f,
                "the PNG uses a feature this reader does not support (chunk \"{}\")",
                String::from_utf8_lossy(t)
            ),
            Error::TooLarge => f.write_str("the image is too large to open here"),
            Error::Compression(e) => write!(f, "the PNG image data is damaged: {e}"),
            Error::BadInput(m) => write!(f, "the image could not be written: {m}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Compression(e) => Some(e),
            _ => None,
        }
    }
}
