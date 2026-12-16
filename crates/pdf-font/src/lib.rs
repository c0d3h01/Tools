//! Fonts inside PDF files and text extraction (ISO 32000-1 §9), written
//! from scratch with no outside crates.
//!
//! [`PdfFont`] loads a font dictionary (Type 0 with CID-keyed descendants,
//! TrueType, Type 1, multiple-master Type 1 and Type 3) with its embedded
//! program (Type 1, bare CFF, TrueType or OpenType), encoding, CMaps and
//! widths. For the bytes of a string it yields the shown [`Glyph`]s: code,
//! CID, Unicode text, advance and where the outline comes from;
//! [`PdfFont::outline`] draws a glyph in text space. [`TextExtractor`] runs
//! page content and returns text items with their position, size and font.
//!
//! ```
//! use tools_pdf::{Dict, Document, Object, Rect};
//! use tools_pdf_font::TextExtractor;
//!
//! let mut doc = Document::new();
//! let font = doc.add(Object::Dict(Dict::from_pairs([
//!     ("Type", Object::name("Font")),
//!     ("Subtype", Object::name("Type1")),
//!     ("BaseFont", Object::name("Helvetica")),
//! ])));
//! let resources = Dict::from_pairs([("Font", Object::Dict(Dict::from_pairs([("F1", Object::Ref(font))])))]);
//! let content = b"BT /F1 12 Tf 72 720 Td (Hello, world) Tj ET";
//! doc.add_page_with(Rect::new(0.0, 0.0, 612.0, 792.0), resources, Some(content)).unwrap();
//!
//! let mut text = TextExtractor::new(&doc);
//! assert_eq!(text.plain_text(0).unwrap(), "Hello, world\n");
//! let item = &text.items(0).unwrap().items[0];
//! assert_eq!(item.transform, [12.0, 0.0, 0.0, 12.0, 72.0, 720.0]);
//! assert!((item.width - 62.676).abs() < 1e-9); // Helvetica widths, built in
//! ```
#![forbid(unsafe_code)]

mod cff;
pub mod cmap;
mod data;
pub mod encoding;
mod error;
mod extract;
mod font;
pub mod glyphlist;
mod sfnt;
pub mod standard14;
pub mod type1;
mod util;

pub use cmap::CMap;
pub use error::{Error, Result};
pub use extract::{Direction, ExtractOptions, PageText, TextContent, TextExtractor, TextItem, TextRun};
pub use font::{
    CMapProvider, Fallbacks, FontKind, FontMetrics, Glyph, GlyphSource, Glyphs, LoadOptions, PdfFont, ProgramKind, Type3Glyph,
    VerticalMetrics,
};
pub use standard14::{Family, FontClass, Standard14};
