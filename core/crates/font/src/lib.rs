//! tools-font: reads TrueType and OpenType (CFF) fonts, draws glyph
//! outlines, gives metrics for PDF font descriptors, measures text, shapes
//! text with the font's `GSUB` and `GPOS` tables (Latin and other simple
//! scripts, Arabic, Devanagari) and writes subset fonts for embedding. No
//! dependencies; runs in WebAssembly.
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
//!
//! Shaping works on one run of one script and direction; split a line with
//! [`script_runs`] (and a bidi algorithm for mixed directions) first:
//!
//! ```
//! use tools_font::{script_runs, Font, ShapeOptions};
//!
//! # fn main() -> Result<(), tools_font::Error> {
//! let data = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dejavu-sans-shaping.ttf"));
//! let font = Font::parse(data)?;
//! let text = "office سلام";
//! for (range, script) in script_runs(text) {
//!     let opts = ShapeOptions { script: Some(script), ..ShapeOptions::default() };
//!     for g in font.shape(&text[range.clone()], &opts)? {
//!         // g.cluster is a byte offset into the run; advances and offsets
//!         // are in font units (divide by units_per_em and multiply by the
//!         // font size).
//!         let _ = (g.glyph, range.start + g.cluster, g.x_advance, g.x_offset, g.y_offset);
//!     }
//! }
//! // "ffi" became one ligature glyph.
//! assert_eq!(font.shape("office", &ShapeOptions::default())?.len(), 4);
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
mod shape;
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
pub use shape::{script_direction, script_runs, Direction, ShapeOptions, ShapedGlyph};
pub use subset::{subset, subset_tag, CffOutput, GlyphMap, Hinting, Subset, SubsetOptions};
pub use tables::{decode_mac_roman, decode_utf16be, Head, Hhea, Maxp, Names, Os2, Post};
