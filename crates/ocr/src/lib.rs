//! Text recognition, written from scratch: reads the LSTM language files
//! (`<lang>.traineddata`, optionally gzip-compressed) used by the site's OCR
//! tool and recognises printed text in page images.
//!
//! [`Model::load`] reads a language file once; [`recognize`] then finds the
//! text lines on a page, reads each with the model's network and returns
//! the text with every line's baseline and every word's box and confidence,
//! grouped into blocks and paragraphs. Everything runs on the calling
//! thread with no file system, clock or threads, so it suits WebAssembly.
//!
//! ```
//! use tools_ocr::{recognize, ImageRef, Model, Options};
//!
//! /// Recognises an RGBA page; `report` gets the fraction done and returns
//! /// false to cancel.
//! fn page_text(language_file: &[u8], rgba: &[u8], width: u32, height: u32, report: &mut dyn FnMut(f32) -> bool) -> tools_ocr::Result<String> {
//!     let model = Model::load(language_file)?;
//!     let page = recognize(&model, ImageRef::rgba(width, height, rgba), &Options::default(), report)?;
//!     for word in page.words() {
//!         let b = word.bbox;
//!         println!("{} at ({}, {})-({}, {}), confidence {:.0}", word.text, b.x0, b.y0, b.x1, b.y1, word.confidence);
//!     }
//!     Ok(page.text)
//! }
//!
//! // A real language file is several megabytes; anything else is refused
//! // with an error that says what is wrong.
//! let err = page_text(b"not a language file", &[], 0, 0, &mut |_| true).unwrap_err();
//! assert!(err.to_string().contains("language file"));
//! ```
//!
//! The parts are usable on their own: [`model`] reads files, [`net`] runs
//! the network on a line image, [`decode`] turns its output into words and
//! [`layout`] finds lines on a page. `DESIGN.md` describes the file format
//! as read, the algorithms and what is not supported.

pub mod decode;
mod error;
pub mod layout;
pub mod model;
pub mod net;
mod recognize;

pub use error::{Error, Result};
pub use layout::{ImageRef, PixelFormat, Rect};
pub use model::Model;
pub use recognize::{read_line_image, recognize, Block, Line, Options, Page, Paragraph, Word, DEFAULT_MAX_PIXELS};
