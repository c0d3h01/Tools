//! Text recognition, written from scratch: reads the LSTM language files
//! (`<lang>.traineddata`, optionally gzip-compressed) used by the site's OCR
//! tool and recognises text in page images.
//!
//! ```
//! # fn main() {
//! // A real language file is several megabytes; anything else is refused
//! // with an error that says what is wrong.
//! let err = tools_ocr::Model::load(b"not a language file").unwrap_err();
//! assert!(err.to_string().contains("language file"));
//! # }
//! ```

pub mod decode;
mod error;
pub mod layout;
pub mod model;
pub mod net;

pub use error::{Error, Result};
pub use model::Model;
