//! Reading, editing and writing PDF files (ISO 32000-1 and ISO 32000-2),
//! written from scratch.
//!
//! The crate covers file structure (classic and stream cross-references,
//! incremental updates, object streams, repair of damaged files), the
//! general stream filters, the page tree, page-level editing (reorder,
//! delete, rotate, crop, merge, split), image embedding, content streams and
//! a deterministic writer with object-stream packing and recompression. It
//! also opens and writes encrypted files (the standard security handler:
//! RC4 and AES read, AES-128 and AES-256 written), draws text with embedded
//! TrueType or CFF fonts (subset, with `ToUnicode`) or the standard fonts,
//! reads and writes outlines (carried through extract and merge), and lists
//! and flattens form fields.
//!
//! ```
//! use tools_pdf::{Document, Rect, SaveOptions};
//!
//! // Build a two-page document, then turn and reorder its pages.
//! let mut doc = Document::new();
//! doc.add_page_with(Rect::new(0.0, 0.0, 200.0, 100.0), Default::default(), Some(b"0 0 1 rg 10 10 50 50 re f"))?;
//! doc.add_page(300.0, 300.0)?;
//! doc.rotate_pages(&[0], 90)?;
//! doc.set_page_order(&[1, 0])?;
//! doc.set_info("Title", Some("Example"))?;
//! let bytes = doc.save(&SaveOptions::default())?;
//!
//! // Read it back.
//! let again = Document::load(bytes)?;
//! assert_eq!(again.page_count()?, 2);
//! assert_eq!(again.page_info(1)?.rotate, 90);
//! assert_eq!(again.info("Title").as_deref(), Some("Example"));
//! # Ok::<(), tools_pdf::Error>(())
//! ```
//!
//! Text, a bookmark and a password:
//!
//! ```
//! use tools_pdf::{Document, Encryption, LoadOptions, OutlineItem, SaveOptions, StandardFont, TextRun};
//!
//! let mut doc = Document::new();
//! doc.add_page(300.0, 200.0)?;
//! let font = doc.add_standard_font(StandardFont::Helvetica)?;
//! let glyphs = doc.layout_text(font, "Hello, café")?;
//! doc.draw_text(0, &TextRun::new(font, 18.0, glyphs, 20.0, 150.0))?;
//! doc.set_outline(&[OutlineItem::new("Start", Some(0))])?;
//! let random = [7u8; 32]; // use real random bytes
//! let opts = SaveOptions { encryption: Some(Encryption::aes256("open", "owner", &random)), ..Default::default() };
//! let bytes = doc.save(&opts)?;
//!
//! let opts = LoadOptions { password: Some("open".into()), ..Default::default() };
//! let again = Document::load_with(bytes, &opts)?;
//! assert_eq!(again.outline()?[0].title, "Start");
//! assert!(again.encryption().is_some());
//! # Ok::<(), tools_pdf::Error>(())
//! ```

#![forbid(unsafe_code)]

pub mod content;
mod crypt;
mod document;
mod error;
pub mod filters;
mod font;
mod form;
mod geometry;
mod hash;
mod image;
mod import;
pub mod lexer;
mod object;
mod outline;
mod pages;
mod parser;
pub mod serialize;
mod stdfont;
mod stdfont_widths;
pub mod text;
mod writer;
mod xref;

pub use crypt::{CryptMethod, Encryption, EncryptionAlgorithm, EncryptionInfo, PasswordKind, Permissions};
pub use document::{Document, LoadOptions, RepairMode};
pub use error::{Error, Result};
pub use font::{Color, FontHandle, FontMetrics, Glyph, RenderMode, TextRun};
pub use form::{FieldKind, FormField};
pub use geometry::{Matrix, Rect};
pub use hash::{hash128, Hash128};
pub use image::{jpeg_info, EmbeddedImage, FoundImage, JpegInfo, PixelFormat};
pub use import::{FormXObject, Importer};
pub use object::{Bytes, Dict, Name, ObjRef, Object, PdfString, Stream, NULL};
pub use outline::{remap_outline, OutlineItem};
pub use pages::{normalize_rotation, PageBox, PageInfo, LETTER};
pub use stdfont::StandardFont;
pub use writer::{DecodeLevel, ObjectStreams, SaveOptions};

/// Safety limits applied while reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Deepest nesting of arrays and dictionaries.
    pub max_depth: u32,
    /// Largest decoded size of one stream, in bytes.
    pub max_decoded: usize,
    /// Most objects in the cross-reference data (and pages in the tree).
    pub max_objects: usize,
    /// Most cross-reference sections followed through `/Prev`.
    pub max_xref_sections: usize,
    /// Most pixels in an image passed in for embedding.
    pub max_image_pixels: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_depth: 256,
            max_decoded: 256 << 20,
            max_objects: 8_000_000,
            max_xref_sections: 4096,
            max_image_pixels: 200_000_000,
        }
    }
}

/// Parses a single direct object from bytes (for tests and tools).
pub fn parse_object(data: &[u8]) -> Result<Object> {
    parser::parse_object(&mut lexer::Lexer::new(data, 0), Limits::default().max_depth)
}
