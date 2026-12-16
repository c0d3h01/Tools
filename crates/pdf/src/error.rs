//! The crate's error type.

use std::fmt;

use crate::object::ObjRef;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Why an operation failed. Every message is written for a person reading it.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The bytes do not start with a PDF header.
    NotPdf,
    /// The document is encrypted in a way this crate cannot open: a security
    /// handler other than the standard one, or a damaged encryption
    /// dictionary.
    Encrypted,
    /// The document is encrypted and needs a password: none was given and
    /// the empty password does not open it (`wrong: false`), or the one
    /// given is wrong (`wrong: true`).
    NeedsPassword {
        /// Whether a password was given (and did not match).
        wrong: bool,
    },
    /// The file is damaged beyond what repair could recover.
    Damaged(String),
    /// A syntax error at a byte offset.
    Syntax {
        /// Byte offset in the input where the problem was found.
        offset: usize,
        /// What was wrong.
        message: &'static str,
    },
    /// An object that is referenced does not exist.
    MissingObject(ObjRef),
    /// An object refers to itself while being loaded.
    Cycle(ObjRef),
    /// Nesting is deeper than the configured limit.
    TooDeep,
    /// Something is larger than the configured limit; the text says what.
    TooLarge(&'static str),
    /// A filter could not decode a stream; the text says which and why.
    Filter(String),
    /// A feature the crate does not handle (yet).
    Unsupported(String),
    /// A page number is outside the document.
    PageIndex {
        /// The index asked for (0-based).
        index: usize,
        /// How many pages the document has.
        count: usize,
    },
    /// An argument passed by the caller is not valid.
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotPdf => f.write_str("this file is not a PDF"),
            Error::Encrypted => {
                f.write_str("this PDF is encrypted with a method that cannot be opened here, or its encryption data is damaged")
            }
            Error::NeedsPassword { wrong: false } => f.write_str("this PDF is protected; enter its password to open it"),
            Error::NeedsPassword { wrong: true } => f.write_str("the password is not correct for this PDF; check it and try again"),
            Error::Damaged(m) => write!(f, "this PDF is damaged and could not be read: {m}"),
            Error::Syntax { offset, message } => {
                write!(f, "this PDF has a syntax error at byte {offset}: {message}")
            }
            Error::MissingObject(r) => {
                write!(f, "object {} {} is missing from this PDF", r.num, r.gen)
            }
            Error::Cycle(r) => write!(f, "object {} {} refers to itself", r.num, r.gen),
            Error::TooDeep => f.write_str("this PDF nests objects too deeply to read safely"),
            Error::TooLarge(what) => write!(f, "{what} is larger than allowed"),
            Error::Filter(m) => write!(f, "a stream could not be decoded: {m}"),
            Error::Unsupported(m) => write!(f, "not supported: {m}"),
            Error::PageIndex { index, count } => write!(
                f,
                "page {} does not exist; the document has {} page{}",
                index + 1,
                count,
                if *count == 1 { "" } else { "s" }
            ),
            Error::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

impl From<tools_flate::Error> for Error {
    fn from(e: tools_flate::Error) -> Self {
        match e {
            tools_flate::Error::TooLarge => Error::TooLarge("a decompressed stream"),
            other => Error::Filter(format!("FlateDecode: {other}")),
        }
    }
}
