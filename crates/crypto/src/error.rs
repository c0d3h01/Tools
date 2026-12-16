//! The crate's error type.

use std::fmt;

/// Something the caller passed in can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A key has a length the cipher doesn't accept.
    InvalidKeyLength {
        /// The cipher, for the message.
        cipher: &'static str,
        /// The length that was given, in bytes.
        got: usize,
    },
    /// Data for a block mode isn't a whole number of 16-byte blocks.
    InvalidLength {
        /// The length that was given, in bytes.
        got: usize,
    },
    /// PKCS#7 padding is missing or damaged, which usually means a wrong key
    /// or a damaged file.
    BadPadding,
    /// Text that should be hexadecimal isn't.
    InvalidHex,
    /// Some other argument is out of range; the text says which.
    InvalidInput(&'static str),
}

/// Shorthand for `std::result::Result<T, Error>`.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidKeyLength { cipher, got } => match *cipher {
                "AES" => write!(
                    f,
                    "The AES key is {got} bytes long; it must be 16, 24 or 32 bytes."
                ),
                _ => write!(
                    f,
                    "The {cipher} key is {got} bytes long; it must be 1 to 256 bytes."
                ),
            },
            Error::InvalidLength { got } => write!(
                f,
                "The encrypted data is {got} bytes long, which is not a whole number of 16-byte blocks. The file may be cut short or damaged."
            ),
            Error::BadPadding => write!(
                f,
                "The data could not be decrypted: the padding at the end is wrong. Check the password, or the file may be damaged."
            ),
            Error::InvalidHex => write!(
                f,
                "The text is not valid hexadecimal. Use only 0-9 and a-f, two digits per byte."
            ),
            Error::InvalidInput(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for Error {}
