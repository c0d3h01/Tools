//! The font: tables tied together, with outlines, metrics and text mapping.

use crate::cff::{charstring, Cff};
use crate::cmap::Cmap;
use crate::error::{Error, Result};
use crate::glyf::Glyf;
use crate::kern::Kern;
use crate::layout::{LayoutInfo, LayoutTable};
use crate::outline::{BoundsBuilder, Outline, OutlineBuilder, Rect, Tee};
use crate::sfnt::{Directory, TableChecksum, TableRecord, Tag};
use crate::tables::{find_name, Head, Hhea, Hmtx, Maxp, Names, Os2, Post};

/// A glyph id.
pub type GlyphId = u16;

/// The outline format of a font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineKind {
    /// Quadratic outlines in `glyf`.
    TrueType,
    /// Cubic outlines in `CFF `.
    Cff,
    /// No outlines this crate reads (bitmap-only or CFF2 fonts).
    None,
}

#[derive(Clone, Debug)]
pub(crate) enum Outlines<'a> {
    Glyf(Glyf<'a>),
    Cff(Box<Cff<'a>>),
    None,
}

/// A parsed font. It borrows the font file and decodes tables on demand.
#[derive(Clone, Debug)]
pub struct Font<'a> {
    pub(crate) dir: Directory<'a>,
    pub(crate) head: Head,
    pub(crate) hhea: Hhea,
    pub(crate) maxp: Maxp,
    pub(crate) os2: Option<Os2>,
    pub(crate) post: Option<Post>,
    pub(crate) hmtx: Hmtx<'a>,
    pub(crate) cmap: Option<Cmap<'a>>,
    pub(crate) outlines: Outlines<'a>,
    pub(crate) kern: Option<Kern<'a>>,
}

/// A glyph placed by [`Font::map_text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionedGlyph {
    /// The character.
    pub ch: char,
    /// Its glyph (0 when the font lacks the character).
    pub glyph: GlyphId,
    /// Advance width in font units.
    pub advance: u16,
    /// Kerning to add after this glyph, before the next one, in font units.
    pub kern: i16,
}

const fn tag(b: &[u8; 4]) -> Tag {
    Tag::new(b)
}

impl<'a> Font<'a> {
    /// Parses a font file. For a collection, the first font is used.
    pub fn parse(data: &'a [u8]) -> Result<Font<'a>> {
        Self::parse_index(data, 0)
    }

    /// Parses font `index` of a collection (0 for a single font).
    pub fn parse_index(data: &'a [u8], index: u32) -> Result<Font<'a>> {
        let dir = Directory::parse(data, index)?;
        let need = |t: &[u8; 4]| dir.table(tag(t)).ok_or(Error::MissingTable(*t));
        let head = Head::parse(need(b"head")?)?;
        let hhea = Hhea::parse(need(b"hhea")?)?;
        let maxp = Maxp::parse(need(b"maxp")?)?;
        if maxp.num_glyphs == 0 {
            return Err(Error::Malformed("the font has no glyphs"));
        }
        let os2 = dir.table(tag(b"OS/2")).and_then(|t| Os2::parse(t).ok());
        let post = dir.table(tag(b"post")).and_then(|t| Post::parse(t).ok());
        let hmtx = Hmtx::new(need(b"hmtx")?, hhea.number_of_hmetrics, maxp.num_glyphs)?;
        let cmap = match dir.table(tag(b"cmap")) {
            Some(t) => Cmap::parse(t, maxp.num_glyphs).unwrap_or(None),
            None => None,
        };
        let outlines = if let (Some(loca), Some(glyf)) = (dir.table(tag(b"loca")), dir.table(tag(b"glyf"))) {
            Outlines::Glyf(Glyf::new(loca, glyf, head.index_to_loc_format, maxp.num_glyphs)?)
        } else if let Some(cff) = dir.table(tag(b"CFF ")) {
            let c = Cff::parse(cff)?;
            if c.num_glyphs() < maxp.num_glyphs as usize {
                return Err(Error::Malformed("the CFF table has fewer glyphs than maxp says"));
            }
            Outlines::Cff(Box::new(c))
        } else {
            Outlines::None
        };
        let kern = dir.table(tag(b"kern")).and_then(|t| Kern::parse(t).ok());
        Ok(Font {
            dir,
            head,
            hhea,
            maxp,
            os2,
            post,
            hmtx,
            cmap,
            outlines,
            kern,
        })
    }

    /// The whole font file this font was parsed from.
    pub fn data(&self) -> &'a [u8] {
        self.dir.data
    }

    /// The raw bytes of a table.
    pub fn table(&self, t: Tag) -> Option<&'a [u8]> {
        self.dir.table(t)
    }

    /// The table directory entries in file order.
    pub fn table_records(&self) -> Vec<TableRecord> {
        (0..self.dir.len()).filter_map(|i| self.dir.record(i)).collect()
    }

    /// Stored and computed checksums of every table. A mismatch is common
    /// in real fonts and is never an error.
    pub fn table_checksums(&self) -> Vec<TableChecksum> {
        self.dir.checksums()
    }

    /// The outline format.
    pub fn kind(&self) -> OutlineKind {
        match self.outlines {
            Outlines::Glyf(_) => OutlineKind::TrueType,
            Outlines::Cff(_) => OutlineKind::Cff,
            Outlines::None => OutlineKind::None,
        }
    }

    /// Whether the CFF outlines are CID-keyed.
    pub fn is_cid_keyed(&self) -> bool {
        matches!(&self.outlines, Outlines::Cff(c) if c.is_cid())
    }

    /// Number of glyphs.
    pub fn glyph_count(&self) -> u16 {
        self.maxp.num_glyphs
    }

    /// Design units per em.
    pub fn units_per_em(&self) -> u16 {
        self.head.units_per_em
    }

    /// The `head` table.
    pub fn head(&self) -> &Head {
        &self.head
    }

    /// The `hhea` table.
    pub fn hhea(&self) -> &Hhea {
        &self.hhea
    }

    /// The `maxp` table.
    pub fn maxp(&self) -> &Maxp {
        &self.maxp
    }

    /// The `OS/2` table, if present and readable.
    pub fn os2(&self) -> Option<&Os2> {
        self.os2.as_ref()
    }

    /// The `post` header, if present and readable.
    pub fn post(&self) -> Option<&Post> {
        self.post.as_ref()
    }

    /// The chosen character map, if the font has a usable one.
    pub fn cmap(&self) -> Option<&Cmap<'a>> {
        self.cmap.as_ref()
    }

    /// Decodes name `id` from the `name` table.
    pub fn name(&self, id: u16) -> Option<String> {
        find_name(self.dir.table(tag(b"name"))?, id)
    }

    /// The commonly used names. For CFF fonts without a name table, the
    /// PostScript name falls back to the CFF font name.
    pub fn names(&self) -> Names {
        let mut n = Names {
            family: self.name(16).or_else(|| self.name(1)),
            subfamily: self.name(17).or_else(|| self.name(2)),
            full_name: self.name(4),
            postscript_name: self.name(6),
            copyright: self.name(0),
            version: self.name(5),
        };
        if n.postscript_name.is_none() {
            if let Outlines::Cff(c) = &self.outlines {
                n.postscript_name = Some(String::from_utf8_lossy(c.name).into_owned());
            }
        }
        n
    }

    /// The glyph for a character, or `None` if the font lacks it.
    pub fn glyph_index(&self, c: char) -> Option<GlyphId> {
        self.cmap.as_ref()?.glyph_index(c)
    }

    /// Advance width in font units (0 for glyph ids beyond the font).
    pub fn advance_width(&self, g: GlyphId) -> u16 {
        if g >= self.maxp.num_glyphs {
            return 0;
        }
        self.hmtx.advance(g)
    }

    /// Left side bearing in font units.
    pub fn left_side_bearing(&self, g: GlyphId) -> i16 {
        if g >= self.maxp.num_glyphs {
            return 0;
        }
        self.hmtx.lsb(g)
    }

    /// Draws a glyph into `b` and returns its control box (`None` for an
    /// empty glyph such as a space).
    pub fn outline(&self, g: GlyphId, b: &mut dyn OutlineBuilder) -> Result<Option<Rect>> {
        if g >= self.maxp.num_glyphs {
            return Err(Error::GlyphOutOfRange(g));
        }
        let mut tee = Tee {
            inner: b,
            bounds: BoundsBuilder::default(),
        };
        match &self.outlines {
            Outlines::Glyf(gl) => gl.outline(g, &mut tee)?,
            Outlines::Cff(c) => {
                charstring::outline(c, g, &mut tee)?;
            }
            Outlines::None => return Err(Error::Unsupported("fonts without glyf or CFF outlines")),
        }
        Ok(tee.bounds.rect())
    }

    /// The outline of a glyph as a list of commands.
    pub fn glyph_outline(&self, g: GlyphId) -> Result<Outline> {
        let mut o = Outline::new();
        self.outline(g, &mut o)?;
        Ok(o)
    }

    /// The bounding box of a glyph: the box stored in the glyph header for
    /// TrueType, the control box of the outline for CFF. `None` for empty
    /// glyphs.
    pub fn glyph_bbox(&self, g: GlyphId) -> Result<Option<Rect>> {
        match &self.outlines {
            Outlines::Glyf(gl) => Ok(gl.header_bbox(g)?.map(|b| Rect {
                x_min: b[0] as f32,
                y_min: b[1] as f32,
                x_max: b[2] as f32,
                y_max: b[3] as f32,
            })),
            _ => {
                let mut bb = BoundsBuilder::default();
                self.outline(g, &mut bb)?;
                Ok(bb.rect())
            }
        }
    }

    /// The width a CFF charstring declares (nominalWidthX plus its width
    /// operand, or defaultWidthX). `None` for TrueType fonts.
    pub fn cff_width(&self, g: GlyphId) -> Result<Option<f64>> {
        let Outlines::Cff(c) = &self.outlines else {
            return Ok(None);
        };
        struct Null;
        impl OutlineBuilder for Null {
            fn move_to(&mut self, _: f32, _: f32) {}
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        if g >= self.maxp.num_glyphs {
            return Err(Error::GlyphOutOfRange(g));
        }
        let out = charstring::interpret(
            c,
            g,
            charstring::Run {
                builder: &mut Null,
                usage: None,
                flatten: None,
                dx: 0.0,
                dy: 0.0,
            },
        )?;
        let p = c.private_for(g)?;
        Ok(Some(match out.width {
            Some(w) => p.nominal_width + w,
            None => p.default_width,
        }))
    }

    /// Pair kerning from the `kern` table in font units (0 if none).
    pub fn kerning(&self, left: GlyphId, right: GlyphId) -> i16 {
        self.kern.as_ref().map_or(0, |k| k.kerning(left, right))
    }

    /// Whether the font has a usable `kern` table.
    pub fn has_kerning(&self) -> bool {
        self.kern.as_ref().is_some_and(|k| !k.pairs().is_empty())
    }

    /// Maps text to glyphs one character at a time (no shaping), with
    /// advances and `kern`-table kerning between neighbours.
    pub fn map_text(&self, text: &str) -> Vec<PositionedGlyph> {
        let mut out: Vec<PositionedGlyph> = Vec::with_capacity(text.len());
        for ch in text.chars() {
            let glyph = self.glyph_index(ch).unwrap_or(0);
            if let Some(prev) = out.last_mut() {
                prev.kern = self.kerning(prev.glyph, glyph);
            }
            out.push(PositionedGlyph {
                ch,
                glyph,
                advance: self.advance_width(glyph),
                kern: 0,
            });
        }
        out
    }

    /// Width of `text` at `size` (in the same unit as `size`, for example
    /// points), including kerning.
    pub fn text_width(&self, text: &str, size: f32) -> f32 {
        let units: i64 = self.map_text(text).iter().map(|g| g.advance as i64 + g.kern as i64).sum();
        units as f32 * size / self.units_per_em() as f32
    }

    /// Scripts, features and lookups of `GSUB` and `GPOS`.
    pub fn layout_tables(&self) -> LayoutInfo {
        LayoutInfo {
            gsub: self.dir.table(tag(b"GSUB")).and_then(|t| LayoutTable::parse(t, 7).ok()),
            gpos: self.dir.table(tag(b"GPOS")).and_then(|t| LayoutTable::parse(t, 9).ok()),
        }
    }
}
