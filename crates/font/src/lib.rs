//! tools-font: reads TrueType and OpenType (CFF) fonts, draws glyph
//! outlines, gives metrics for PDF font descriptors, measures text and
//! writes subset fonts for embedding. No dependencies; runs in WebAssembly.
//!
//! ```
//! use tools_font::{subset, Font, SubsetOptions};
//!
//! # fn main() -> Result<(), tools_font::Error> {
//! // The bytes of a .ttf, .otf or .ttc file.
//! let data = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dejavu-sans-subset.ttf"));
//! let font = Font::parse(data)?;
//! let width = font.text_width("Hello", 12.0); // in points at 12 pt
//! let glyphs: Vec<u16> = font.map_text("Hello").iter().map(|g| g.glyph).collect();
//! let sub = subset(&font, &SubsetOptions::new(&glyphs))?;
//! let metrics = font.pdf_metrics();
//! assert_eq!(metrics.postscript_name, "DejaVuSans");
//! assert!(width > 20.0 && sub.font.len() < data.len());
//! # Ok(())
//! # }
//! ```

mod cff;
mod cmap;
mod error;
mod font;
mod glyf;
mod kern;
mod layout;
mod metrics;
mod outline;
mod reader;
mod sfnt;
mod subset;
mod tables;
mod writer;

pub use cmap::{Cmap, CmapKind};
pub use error::{Error, Result};
pub use font::{Font, GlyphId, OutlineKind, PositionedGlyph};
pub use layout::{Feature, LangSys, LayoutInfo, LayoutTable, Lookup, Script};
pub use metrics::{flags as pdf_flags, sanitize_postscript_name, PdfMetrics};
pub use outline::{Outline, OutlineBuilder, PathCommand, Rect};
pub use sfnt::{checksum, collection_len, TableChecksum, TableRecord, Tag};
pub use subset::{subset, subset_tag, CffOutput, GlyphMap, Hinting, Subset, SubsetOptions};
pub use tables::{decode_mac_roman, decode_utf16be, Head, Hhea, Maxp, Names, Os2, Post};
