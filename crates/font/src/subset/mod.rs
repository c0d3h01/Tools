//! Subsetting: a standalone font with only the glyphs a document uses.

mod cff;
mod truetype;

use crate::error::{Error, Result};
use crate::font::{Font, GlyphId, Outlines};
use std::collections::BTreeMap;

/// What to do with TrueType hinting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hinting {
    /// Keep `fpgm`, `prep`, `cvt `, `gasp` and glyph instructions intact.
    #[default]
    Keep,
    /// Remove instructions and hinting tables (smaller output).
    Drop,
}

/// The kind of CFF written for CFF-outline fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CffOutput {
    /// CID-keyed CFF, for PDF `/CIDFontType0C` (works for every source).
    #[default]
    CidKeyed,
    /// Name-keyed CFF with glyph names, for PDF `/Type1C`. Only for
    /// name-keyed sources.
    NameKeyed,
}

/// Subsetting options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsetOptions {
    /// Glyphs to keep. Glyph 0 (`.notdef`) and glyphs that kept glyphs are
    /// built from are always added.
    pub glyphs: Vec<GlyphId>,
    /// Keep original glyph ids (TrueType: unused glyphs become empty; CFF:
    /// glyphs are packed but CID = original glyph id). Default `true`.
    pub keep_glyph_ids: bool,
    /// TrueType hinting. Default [`Hinting::Keep`].
    pub hinting: Hinting,
    /// CFF flavour. Default [`CffOutput::CidKeyed`].
    pub cff_output: CffOutput,
    /// Inline CFF subroutines instead of keeping them. Default `false`.
    pub desubroutinize: bool,
    /// Keep a filtered `kern` table (TrueType and CFF). Default `false`.
    pub keep_kern: bool,
}

impl SubsetOptions {
    /// Default options for these glyphs.
    pub fn new(glyphs: &[GlyphId]) -> Self {
        SubsetOptions {
            glyphs: glyphs.to_vec(),
            keep_glyph_ids: true,
            hinting: Hinting::Keep,
            cff_output: CffOutput::CidKeyed,
            desubroutinize: false,
            keep_kern: false,
        }
    }
}

/// How original glyph ids map to glyph ids in the subset font.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlyphMap {
    old_to_new: BTreeMap<GlyphId, GlyphId>,
    new_to_old: BTreeMap<GlyphId, GlyphId>,
}

impl GlyphMap {
    /// The subset glyph id of an original glyph, if kept.
    pub fn new_id(&self, old: GlyphId) -> Option<GlyphId> {
        self.old_to_new.get(&old).copied()
    }

    /// The original glyph id of a subset glyph.
    pub fn old_id(&self, new: GlyphId) -> Option<GlyphId> {
        self.new_to_old.get(&new).copied()
    }

    pub(crate) fn insert(&mut self, old: GlyphId, new: GlyphId) {
        self.old_to_new.insert(old, new);
        self.new_to_old.insert(new, old);
    }

    /// Number of kept glyphs.
    pub fn len(&self) -> usize {
        self.old_to_new.len()
    }

    /// Whether no glyph is kept (never true for a real subset).
    pub fn is_empty(&self) -> bool {
        self.old_to_new.is_empty()
    }

    /// `(original, subset)` pairs in ascending original order.
    pub fn iter(&self) -> impl Iterator<Item = (GlyphId, GlyphId)> + '_ {
        self.old_to_new.iter().map(|(&o, &n)| (o, n))
    }
}

/// A subset font.
#[derive(Clone, Debug)]
pub struct Subset {
    /// The complete font file (TrueType, or OpenType with `CFF `).
    pub font: Vec<u8>,
    /// For CFF fonts, the bare CFF data for PDF `FontFile3`.
    pub cff: Option<Vec<u8>>,
    /// Original to subset glyph ids.
    pub glyph_map: GlyphMap,
    /// Whether original glyph ids were kept (see [`SubsetOptions`]).
    pub keep_glyph_ids: bool,
}

impl Subset {
    /// The CID a PDF content stream should use for an original glyph:
    /// the original id when ids were kept, else the subset id. Pair it
    /// with `CIDToGIDMap /Identity` for TrueType. For CID-keyed CFF the
    /// charset maps each glyph to this CID.
    pub fn cid(&self, old: GlyphId) -> Option<u16> {
        let new = self.glyph_map.new_id(old)?;
        Some(if self.keep_glyph_ids { old } else { new })
    }
}

/// Writes a subset of `font` with the options given.
pub fn subset(font: &Font, opts: &SubsetOptions) -> Result<Subset> {
    for &g in &opts.glyphs {
        if g >= font.glyph_count() {
            return Err(Error::GlyphOutOfRange(g));
        }
    }
    match &font.outlines {
        Outlines::Glyf(gl) => truetype::subset(font, gl, opts),
        Outlines::Cff(c) => cff::subset(font, c, opts),
        Outlines::None => Err(Error::Unsupported("subsetting fonts without glyf or CFF outlines")),
    }
}

/// A six-letter subset tag (`ABCDEF`) derived from the glyph set, for PDF
/// font names such as `ABCDEF+NotoSans`.
pub fn subset_tag(glyphs: &[GlyphId]) -> String {
    let mut g = glyphs.to_vec();
    g.sort_unstable();
    g.dedup();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in g {
        for b in v.to_be_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    (0..6)
        .map(|_| {
            let c = (b'A' + (h % 26) as u8) as char;
            h /= 26;
            c
        })
        .collect()
}

/// The tables shared by both outline kinds: `cmap`, `post` (format 3),
/// `OS/2` with updated character range, `name`, optional `kern`.
pub(crate) fn common_tables(font: &Font, map: &GlyphMap, keep_kern: bool) -> Result<Vec<(crate::sfnt::Tag, Vec<u8>)>> {
    use crate::sfnt::Tag;
    let mut out = Vec::new();
    let mut chars: Vec<(char, u16)> = Vec::new();
    let mut symbol = false;
    if let Some(c) = font.cmap() {
        symbol = c.is_symbol();
        c.for_each(|ch, g| {
            if let Some(n) = map.new_id(g) {
                chars.push((ch, n));
            }
        });
    }
    chars.sort_unstable();
    chars.dedup_by_key(|p| p.0);
    out.push((Tag::new(b"cmap"), crate::cmap::build_cmap(&chars, symbol)?));

    let mut post = vec![0u8; 32];
    post[..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    if let Some(p) = font.table(Tag::new(b"post")) {
        if p.len() >= 32 {
            post[4..32].copy_from_slice(&p[4..32]);
        }
    }
    out.push((Tag::new(b"post"), post));

    if let Some(os2) = font.table(Tag::new(b"OS/2")) {
        let mut os2 = os2.to_vec();
        if os2.len() >= 68 {
            let first = chars.first().map_or(0xFFFF, |c| (c.0 as u32).min(0xFFFF) as u16);
            let last = chars.last().map_or(0xFFFF, |c| (c.0 as u32).min(0xFFFF) as u16);
            crate::writer::set_u16(&mut os2, 64, first);
            crate::writer::set_u16(&mut os2, 66, last);
        }
        out.push((Tag::new(b"OS/2"), os2));
    }
    if let Some(name) = font.table(Tag::new(b"name")) {
        out.push((Tag::new(b"name"), name.to_vec()));
    }
    if keep_kern {
        if let Some(k) = &font.kern {
            let mut pairs: Vec<(u16, u16, i16)> = k
                .pairs()
                .into_iter()
                .filter_map(|(l, r, v)| Some((map.new_id(l)?, map.new_id(r)?, v)))
                .collect();
            pairs.sort_unstable();
            if let Some(t) = crate::kern::build_kern(&pairs) {
                out.push((Tag::new(b"kern"), t));
            }
        }
    }
    Ok(out)
}

/// Rebuilds `hmtx` for glyphs `0..count` given each new glyph's original
/// id (or `None` for an empty slot). Returns the table and numberOfHMetrics.
pub(crate) fn build_hmtx(font: &Font, originals: &[Option<GlyphId>]) -> (Vec<u8>, u16) {
    let metrics: Vec<(u16, i16)> = originals
        .iter()
        .map(|o| o.map_or((0, 0), |g| (font.advance_width(g), font.left_side_bearing(g))))
        .collect();
    let mut n = metrics.len();
    while n > 1 && metrics[n - 1].0 == metrics[n - 2].0 {
        n -= 1;
    }
    let mut out = Vec::with_capacity(n * 4 + (metrics.len() - n) * 2);
    for (i, (adv, lsb)) in metrics.iter().enumerate() {
        if i < n {
            out.extend_from_slice(&adv.to_be_bytes());
        }
        out.extend_from_slice(&lsb.to_be_bytes());
    }
    (out, n as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_stable() {
        let a = subset_tag(&[3, 1, 2]);
        assert_eq!(a, subset_tag(&[1, 2, 3, 3]));
        assert_ne!(a, subset_tag(&[1, 2, 4]));
        assert_eq!(a.len(), 6);
        assert!(a.chars().all(|c| c.is_ascii_uppercase()));
    }

    /// Wraps bare CFF data in a minimal OpenType font.
    fn otf(cff: Vec<u8>, num_glyphs: u16) -> Vec<u8> {
        use crate::sfnt::Tag;
        let mut head = vec![0u8; 54];
        head[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = 0x0000_5000u32.to_be_bytes().to_vec();
        maxp.extend_from_slice(&num_glyphs.to_be_bytes());
        let mut hmtx = 600u16.to_be_bytes().to_vec();
        hmtx.resize(2 + 2 * num_glyphs as usize, 0);
        let tables = vec![
            (Tag::new(b"CFF "), cff),
            (Tag::new(b"head"), head),
            (Tag::new(b"hhea"), hhea),
            (Tag::new(b"maxp"), maxp),
            (Tag::new(b"hmtx"), hmtx),
        ];
        crate::writer::build_sfnt(0x4F54_544F, tables).unwrap()
    }

    #[test]
    fn accented_cff_glyphs_keep_their_parts() {
        let data = otf(crate::cff::charstring::tests::seac_font(), 125);
        let font = Font::parse(&data).unwrap();
        let want = font.glyph_outline(1).unwrap();
        for output in [CffOutput::CidKeyed, CffOutput::NameKeyed] {
            for keep in [true, false] {
                let mut opts = SubsetOptions::new(&[1]);
                opts.cff_output = output;
                opts.keep_glyph_ids = keep;
                let s = subset(&font, &opts).unwrap();
                let sub = Font::parse(&s.font).unwrap();
                assert_eq!(sub.is_cid_keyed(), output == CffOutput::CidKeyed);
                // Name-keyed output keeps the accent's parts (seac stays);
                // CID-keyed output inlines them, as CID fonts have no
                // standard encoding.
                let expect_len = if output == CffOutput::NameKeyed { 4 } else { 2 };
                assert_eq!(s.glyph_map.len(), expect_len, "{output:?}");
                let n = s.glyph_map.new_id(1).unwrap();
                assert_eq!(sub.glyph_outline(n).unwrap(), want, "{output:?} keep={keep}");
                assert_eq!(s.cid(1), Some(if keep { 1 } else { n }));
            }
        }
    }
}
