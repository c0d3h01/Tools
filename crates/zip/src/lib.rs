//! ZIP archives (PKWARE APPNOTE 6.3), read and written in memory, written
//! from scratch on top of `tools-flate`.
//!
//! ```
//! use tools_zip::{FileOptions, ZipArchive, ZipWriter};
//!
//! let mut w = ZipWriter::new();
//! w.add_file("hello.txt", b"hello hello hello hello", FileOptions::default()).unwrap();
//! w.add_dir("images").unwrap();
//! w.add_file("images/dot.png", &[0x89, b'P', b'N', b'G'], FileOptions::stored()).unwrap();
//! let bytes = w.finish();
//!
//! let zip = ZipArchive::new(&bytes).unwrap();
//! let names: Vec<&str> = zip.entries().iter().map(|e| e.name.as_str()).collect();
//! assert_eq!(names, ["hello.txt", "images/", "images/dot.png"]);
//! assert_eq!(zip.read_by_name("hello.txt").unwrap(), b"hello hello hello hello");
//! ```

use std::fmt;

mod cp437;
mod path;
mod read;
mod time;
mod write;

pub use path::safe_path;
pub use read::{Entry, Limits, ZipArchive};
pub use time::DateTime;
pub use write::{FileOptions, ZipWriter};

/// Why reading or writing an archive failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No end-of-central-directory record: this is not a ZIP archive.
    NotZip,
    /// The archive structure is damaged; the message says how.
    Malformed(&'static str),
    /// The archive uses a feature this crate does not read; the message names it.
    Unsupported(String),
    /// The entry is encrypted (password-protected).
    Encrypted,
    /// An entry's data does not match its CRC-32.
    Checksum,
    /// The archive exceeds a [`Limits`] value; the message says which.
    LimitExceeded(&'static str),
    /// An entry's DEFLATE data could not be decompressed.
    Compressed(tools_flate::Error),
    /// No entry has the requested name.
    NotFound,
    /// A name given to the writer cannot be stored; the message says why.
    InvalidName(&'static str),
    /// The writer already has an entry with this name.
    DuplicateName(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotZip => f.write_str("this is not a ZIP archive"),
            Error::Malformed(m) => write!(f, "this ZIP archive is damaged: {m}"),
            Error::Unsupported(m) => write!(f, "this ZIP archive uses {m}, which is not supported"),
            Error::Encrypted => f.write_str("this ZIP entry is password-protected"),
            Error::Checksum => f.write_str("a file in this ZIP archive failed its checksum"),
            Error::LimitExceeded(m) => write!(f, "this ZIP archive is too large: {m}"),
            Error::Compressed(e) => write!(f, "a file in this ZIP archive is damaged: {e}"),
            Error::NotFound => f.write_str("the ZIP archive has no file with that name"),
            Error::InvalidName(m) => write!(f, "this name cannot be used in a ZIP archive: {m}"),
            Error::DuplicateName(n) => write!(f, "the ZIP archive already has a file named {n:?}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Compressed(e) => Some(e),
            _ => None,
        }
    }
}

impl From<tools_flate::Error> for Error {
    fn from(e: tools_flate::Error) -> Self {
        Error::Compressed(e)
    }
}

/// A compression method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// No compression (method 0).
    Stored,
    /// DEFLATE (method 8).
    Deflate,
    /// Any other method code; listed but not readable.
    Other(u16),
}

impl Method {
    /// The method for a header code.
    pub fn from_code(code: u16) -> Self {
        match code {
            0 => Method::Stored,
            8 => Method::Deflate,
            c => Method::Other(c),
        }
    }

    /// The header code.
    pub fn code(self) -> u16 {
        match self {
            Method::Stored => 0,
            Method::Deflate => 8,
            Method::Other(c) => c,
        }
    }

    /// A plain name for messages.
    pub fn name(self) -> String {
        match self.code() {
            0 => "no compression".into(),
            1 => "Shrink compression".into(),
            2..=5 => "Reduce compression".into(),
            6 => "Implode compression".into(),
            8 => "Deflate compression".into(),
            9 => "Deflate64 compression".into(),
            12 => "bzip2 compression".into(),
            14 => "LZMA compression".into(),
            93 => "Zstandard compression".into(),
            95 => "XZ compression".into(),
            98 => "PPMd compression".into(),
            99 => "AES encryption".into(),
            c => format!("compression method {c}"),
        }
    }
}
