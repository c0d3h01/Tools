//! Text shaping: characters to positioned glyphs with `GSUB` and `GPOS`.
//!
//! See DESIGN.md, "Shaping", for the pipeline and the engines.

mod apply;
mod arabic;
mod buffer;
mod gpos;
mod gsub;
mod indic;
mod indic_machine;
#[cfg(test)]
mod indic_patterns;
mod normalize;
mod ot;
mod plan;
mod script;
mod unicode;
mod unicode_tables;

#[cfg(test)]
mod tests;

use crate::error::{Error, Result};
use crate::font::{Font, GlyphId};
use crate::sfnt::Tag;

use apply::{Ctx, Iter};
use buffer::{props, uprops, Buffer, Dir, GlyphInfo, GlyphPos};
use normalize::{space, Flavor, Mode};
use ot::{FeatureSource, Gdef, LookupList};
use plan::{ff, Builder, Pause, Tables};
use unicode::{combining_class, general_category, is_default_ignorable, mirror, script_tags, Gc};

pub use script::{script_direction, script_runs};

/// Text direction of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
}

/// How to shape a run of text. `ShapeOptions::default()` guesses the script
/// from the text and uses its direction and default language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShapeOptions<'a> {
    /// OpenType script tag (`latn`, `arab`, `deva`, `dev2`, ...) or ISO
    /// 15924 code (`Latn`, `Arab`, `Deva`). `None` takes the script of the
    /// first character that has one.
    pub script: Option<Tag>,
    /// OpenType language system tag (`MAR `, `URD `) or lower-case ISO 639
    /// code padded with spaces (`mr  `, `ur  `). `None` uses the script's
    /// default language system.
    pub language: Option<Tag>,
    /// `None` takes the script's own direction.
    pub direction: Option<Direction>,
    /// Features to turn on (`true`) or off (`false`) for the whole run,
    /// after the defaults.
    pub features: &'a [(Tag, bool)],
}

/// One positioned glyph. Values are in font units; `y` grows upward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShapedGlyph {
    /// Glyph id.
    pub glyph: GlyphId,
    /// Byte offset in the text of the first character of the cluster this
    /// glyph belongs to.
    pub cluster: usize,
    /// How far to move the pen after the glyph, horizontally.
    pub x_advance: i32,
    /// How far to move the pen after the glyph, vertically (0 in
    /// horizontal text).
    pub y_advance: i32,
    /// Horizontal offset of the glyph from the pen position.
    pub x_offset: i32,
    /// Vertical offset of the glyph from the pen position.
    pub y_offset: i32,
}

/// Longest text `shape` accepts, in bytes.
const MAX_TEXT: usize = 16 << 20;

/// Sets general category, combining class and the Unicode property bits
/// from the character.
pub(crate) fn set_unicode_props(g: &mut GlyphInfo) {
    let u = g.cp;
    let gc = general_category(u);
    let mut up = 0;
    let mut ccc = 0;
    if u >= 0x80 {
        if is_default_ignorable(u) {
            up |= uprops::IGNORABLE;
            match u {
                0x200C => up |= uprops::ZWNJ,
                0x200D => up |= uprops::ZWJ,
                0x180B..=0x180D | 0x180F | 0xE0020..=0xE007F | 0x034F => up |= uprops::HIDDEN,
                _ => {}
            }
        }
        if gc.is_mark() {
            up |= uprops::CONTINUATION;
            ccc = combining_class(u);
        }
    }
    g.gc = gc;
    g.ccc = ccc;
    g.uprops = up;
}

fn is_regional_indicator(cp: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&cp)
}

/// Marks grapheme continuations beyond marks: emoji modifiers, the second
/// regional indicator of a pair, ZWJ and the halfwidth sound marks and tags.
fn mark_continuations(info: &mut [GlyphInfo]) {
    for i in 0..info.len() {
        let g = info[i];
        if matches!(
            g.gc,
            Gc::LowercaseLetter | Gc::UppercaseLetter | Gc::TitlecaseLetter | Gc::OtherLetter | Gc::SpaceSeparator
        ) {
            continue;
        }
        let cont = if g.gc == Gc::ModifierSymbol && (0x1F3FB..=0x1F3FF).contains(&g.cp) {
            true
        } else if i > 0 && is_regional_indicator(g.cp) {
            is_regional_indicator(info[i - 1].cp) && !info[i - 1].is_continuation()
        } else {
            g.is_zwj() || matches!(g.cp, 0xFF9E..=0xFF9F | 0xE0020..=0xE007F)
        };
        if cont {
            info[i].uprops |= uprops::CONTINUATION;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    Default,
    Arabic,
    Indic,
}

/// Font tables shaping reads, parsed once per call.
struct Layout<'a> {
    gsub: LookupList<'a>,
    gpos: LookupList<'a>,
    gdef: Gdef<'a>,
    sources: [FeatureSource<'a>; 2],
    has_gpos: bool,
}

impl<'a> Layout<'a> {
    fn new(font: &Font<'a>) -> Layout<'a> {
        let gsub = font.table(Tag::new(b"GSUB"));
        let gpos = font.table(Tag::new(b"GPOS"));
        let gdef = font.table(Tag::new(b"GDEF"));
        let has_gpos = FeatureSource::new(gpos).has_data();
        Layout {
            gsub: LookupList::parse(gsub, 7),
            gpos: LookupList::parse(gpos, 9),
            gdef: Gdef::parse(gdef),
            sources: [FeatureSource::new(gsub), FeatureSource::new(gpos)],
            has_gpos,
        }
    }
}

impl Font<'_> {
    /// Shapes one run of text (one script, one direction): maps characters
    /// to glyphs and applies the font's `GSUB` and `GPOS` features with the
    /// script's shaping engine (default, Arabic, or Indic for Devanagari).
    ///
    /// Glyphs come in visual order for the run's direction; advances and
    /// offsets are in font units. Bidirectional reordering is the caller's
    /// job: split text with [`script_runs`] and shape each run.
    ///
    /// ```
    /// use tools_font::{Font, ShapeOptions};
    ///
    /// # fn main() -> Result<(), tools_font::Error> {
    /// let data = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dejavu-sans-subset.ttf"));
    /// let font = Font::parse(data)?;
    /// let glyphs = font.shape("AV", &ShapeOptions::default())?;
    /// assert_eq!(glyphs.len(), 2);
    /// assert_eq!(glyphs[1].cluster, 1);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// `Error::Limit` for text over 16 MB. Damaged layout tables do not
    /// cause errors: what cannot be read is skipped.
    pub fn shape(&self, text: &str, opts: &ShapeOptions) -> Result<Vec<ShapedGlyph>> {
        if text.len() > MAX_TEXT {
            return Err(Error::Limit("text to shape"));
        }
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let layout = Layout::new(self);

        // Script, direction and language.
        let (script_index, candidates) = match opts.script {
            Some(tag) => match unicode::script_from_tag(tag.0) {
                Some(i) => (Some(i), script::ot_candidates(i)),
                None => (None, vec![tag.0]),
            },
            None => {
                let i = script::guess_script(text);
                (Some(i), script::ot_candidates(i))
            }
        };
        let native = script_index.map_or(Some(Direction::Ltr), script::native_direction);
        let target = opts.direction.or(native).unwrap_or(Direction::Ltr);
        let langs = script::language_candidates(opts.language);
        let iso = script_index.map(|i| script_tags(i).0);

        // Engine.
        let chosen = layout.sources[0].select(&candidates, &langs).script_tag;
        let engine = match iso.as_ref() {
            Some(b"Arab") => Engine::Arabic,
            Some(b"Syrc") if &chosen != b"DFLT" => Engine::Arabic,
            Some(b"Deva") if &chosen != b"DFLT" && &chosen != b"latn" => Engine::Indic,
            _ => Engine::Default,
        };

        // Plan.
        let mut b = Builder::default();
        b.enable(b"rvrn", 0);
        b.gsub_pause(Pause::None);
        match target {
            Direction::Ltr => {
                b.enable(b"ltra", 0);
                b.enable(b"ltrm", 0);
            }
            Direction::Rtl => {
                b.enable(b"rtla", 0);
                b.add(b"rtlm", 0, 1);
            }
        }
        match engine {
            Engine::Arabic => arabic::collect_features(&mut b, iso.as_ref() == Some(b"Arab")),
            Engine::Indic => indic::collect_features(&mut b),
            Engine::Default => {}
        }
        for tag in [b"abvm", b"blwm", b"ccmp", b"locl"] {
            b.add(tag, ff::GLOBAL, 1);
        }
        b.add(b"mark", ff::GLOBAL | ff::MANUAL_JOINERS, 1);
        b.add(b"mkmk", ff::GLOBAL | ff::MANUAL_JOINERS, 1);
        b.add(b"rlig", ff::GLOBAL, 1);
        for tag in [b"calt", b"clig", b"curs", b"dist"] {
            b.add(tag, ff::GLOBAL, 1);
        }
        b.add(b"kern", ff::GLOBAL | ff::HAS_FALLBACK, 1);
        for tag in [b"liga", b"rclt"] {
            b.add(tag, ff::GLOBAL, 1);
        }
        if engine == Engine::Indic {
            indic::override_features(&mut b);
        }
        for (tag, on) in opts.features {
            b.add(&tag.0, ff::GLOBAL, u32::from(*on));
        }
        let tables = Tables {
            sources: layout.sources,
            lookup_counts: [layout.gsub.lookups.len(), layout.gpos.lookups.len()],
        };
        let map = b.compile(&tables, &candidates, &langs);

        let apply_gpos = layout.has_gpos;
        let apply_kern = (!map.found(1, b"kern") || !apply_gpos) && self.has_kerning();
        let zero_marks = engine != Engine::Indic;

        // Characters.
        let mut info: Vec<GlyphInfo> = text
            .char_indices()
            .map(|(i, c)| {
                let mut g = GlyphInfo {
                    cp: c as u32,
                    cluster: i as u32,
                    mask: map.global_mask,
                    ..GlyphInfo::default()
                };
                set_unicode_props(&mut g);
                g
            })
            .collect();
        mark_continuations(&mut info);
        let mut buf = Buffer::new(info, if target == Direction::Rtl { Dir::Rtl } else { Dir::Ltr });

        // Clusters: each grapheme is one cluster.
        if text.bytes().any(|b| b >= 0x80) {
            let len = buf.len();
            let mut start = 0;
            for i in 1..=len {
                if i == len || !buf.info[i].is_continuation() {
                    buf.merge_clusters(start, i);
                    start = i;
                }
            }
        }

        // Shape in the script's own direction.
        let mut horiz = native;
        if horiz == Some(Direction::Rtl) && target == Direction::Ltr {
            let mut number = false;
            let mut letter = false;
            for g in &buf.info {
                if g.gc == Gc::DecimalNumber {
                    number = true;
                } else if matches!(
                    g.gc,
                    Gc::LowercaseLetter | Gc::ModifierLetter | Gc::OtherLetter | Gc::TitlecaseLetter | Gc::UppercaseLetter
                ) {
                    letter = true;
                    break;
                }
            }
            if number && !letter {
                horiz = Some(Direction::Ltr);
            }
        }
        if let Some(h) = horiz {
            if h != target {
                buf.reverse_graphemes();
                buf.dir = if h == Direction::Rtl { Dir::Rtl } else { Dir::Ltr };
            }
        }

        if engine == Engine::Indic {
            indic::preprocess_vowel_constraints(&mut buf);
        }

        // Mirroring.
        let glyph_of = |cp: u32| -> Option<u16> { char::from_u32(cp).and_then(|c| self.glyph_index(c)).filter(|&g| g != 0) };
        if target == Direction::Rtl {
            let rtlm = map.one_mask(b"rtlm");
            for g in &mut buf.info {
                match mirror(g.cp) {
                    Some(m) if glyph_of(m).is_some() => g.cp = m,
                    _ => g.mask |= rtlm,
                }
            }
        }

        // Normalization (which also maps characters to glyphs).
        let (mode, flavor) = match engine {
            Engine::Default => (Mode::ComposedDiacritics, Flavor::Default),
            Engine::Arabic => (Mode::ComposedDiacritics, Flavor::Arabic),
            Engine::Indic => (Mode::ComposedDiacriticsNoShortCircuit, Flavor::Indic),
        };
        normalize::normalize(&mut buf, mode, flavor, &glyph_of);

        match engine {
            Engine::Arabic => arabic::setup_masks(&mut buf, &map),
            Engine::Indic => indic::setup_masks(&mut buf),
            Engine::Default => {}
        }

        // Glyph classes.
        let synthesize = !layout.gdef.has_glyph_classes();
        for g in &mut buf.info {
            g.glyph_props = if synthesize {
                if g.gc != Gc::NonSpacingMark || g.is_default_ignorable() {
                    props::BASE_GLYPH
                } else {
                    props::MARK
                }
            } else {
                layout.gdef.glyph_props(g.glyph)
            };
            g.lig_props = 0;
            g.syllable = 0;
        }

        // Substitution.
        let indic_plan = (engine == Engine::Indic).then(|| indic::IndicPlan::new(&map, glyph_of(0x094D).unwrap_or(0), glyph_of(0x25CC)));
        let mut broken = false;
        map.apply(0, &layout.gsub, &layout.gdef, &mut buf, |p, buf| match p {
            Pause::IndicSyllables => broken = indic::find_syllables(buf),
            Pause::IndicInitial => {
                if let Some(plan) = &indic_plan {
                    indic::initial_reordering(plan, &layout.gsub, buf, broken);
                }
            }
            Pause::IndicFinal => {
                if let Some(plan) = &indic_plan {
                    indic::final_reordering(plan, buf);
                }
            }
            Pause::ClearSyllables => indic::clear_syllables(buf),
            Pause::None => {}
        });

        // Positioning.
        buf.pos = buf
            .info
            .iter()
            .map(|g| GlyphPos {
                x_advance: self.advance_width(g.glyph) as i32,
                ..GlyphPos::default()
            })
            .collect();
        self.fallback_spaces(&mut buf);
        let adjust_offsets = !apply_gpos && buf.dir == Dir::Ltr;
        if apply_gpos {
            map.apply(1, &layout.gpos, &layout.gdef, &mut buf, |_, _| {});
        }
        if apply_kern {
            self.legacy_kern(&mut buf, map.mask(b"kern"));
        }
        if zero_marks {
            for (g, p) in buf.info.iter().zip(buf.pos.iter_mut()) {
                if g.is_mark() {
                    if adjust_offsets {
                        p.x_offset = p.x_offset.wrapping_sub(p.x_advance);
                        p.y_offset = p.y_offset.wrapping_sub(p.y_advance);
                    }
                    p.x_advance = 0;
                    p.y_advance = 0;
                }
            }
        }
        for (g, p) in buf.info.iter().zip(buf.pos.iter_mut()) {
            if g.is_default_ignorable() {
                *p = GlyphPos::default();
            }
        }
        gpos::propagate_attachments(&mut buf.pos, buf.dir);
        if buf.dir == Dir::Rtl {
            let len = buf.len();
            buf.reverse_range(0, len);
        }

        // Hide default ignorables.
        if buf.info.iter().any(|g| g.is_default_ignorable()) {
            match glyph_of(' ' as u32) {
                Some(space) => {
                    for g in &mut buf.info {
                        if g.is_default_ignorable() {
                            g.glyph = space;
                        }
                    }
                }
                None => delete_ignorables(&mut buf),
            }
        }

        Ok(buf
            .info
            .iter()
            .zip(&buf.pos)
            .map(|(g, p)| ShapedGlyph {
                glyph: g.glyph,
                cluster: g.cluster as usize,
                x_advance: p.x_advance,
                y_advance: p.y_advance,
                x_offset: p.x_offset,
                y_offset: p.y_offset,
            })
            .collect())
    }

    /// Applies the `kern` table to pairs of non-mark glyphs, splitting each
    /// value between the two glyphs.
    /// Gives space characters drawn with the space glyph their own widths.
    fn fallback_spaces(&self, buf: &mut Buffer) {
        let upem = i32::from(self.units_per_em());
        let width_of = |chars: &[char]| {
            chars
                .iter()
                .find_map(|&c| self.glyph_index(c))
                .map(|g| i32::from(self.advance_width(g)))
        };
        for (g, p) in buf.info.iter().zip(buf.pos.iter_mut()) {
            if g.gc != Gc::SpaceSeparator || g.ligated() {
                continue;
            }
            match g.ccc {
                0 | space::SPACE => {}
                n @ 1..=16 => p.x_advance = (upem + i32::from(n) / 2) / i32::from(n),
                space::EM_4_18 => p.x_advance = upem * 4 / 18,
                space::FIGURE => {
                    if let Some(w) = width_of(&['0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) {
                        p.x_advance = w;
                    }
                }
                space::PUNCTUATION => {
                    if let Some(w) = width_of(&['.', ',']) {
                        p.x_advance = w;
                    }
                }
                space::NARROW => p.x_advance /= 2,
                _ => {}
            }
        }
    }

    fn legacy_kern(&self, buf: &mut Buffer, kern_mask: u32) {
        if kern_mask == 0 {
            return;
        }
        let lookups = LookupList::default();
        let gdef = Gdef::default();
        let mut ctx = Ctx::new(&lookups, &gdef, true, buf);
        ctx.lookup_mask = kern_mask;
        ctx.lookup_props = 0x8;
        let count = ctx.buf.len();
        let mut idx = 0;
        while idx < count {
            if ctx.buf.info[idx].mask & kern_mask == 0 {
                idx += 1;
                continue;
            }
            ctx.buf.idx = idx;
            let mut it = Iter::new(&ctx, false);
            it.reset(&ctx, idx, 1);
            if !it.next(&mut ctx) {
                idx += 1;
                continue;
            }
            let (i, j) = (idx, it.idx);
            let kern = self.kerning(ctx.buf.info[i].glyph, ctx.buf.info[j].glyph) as i32;
            if kern != 0 {
                let k1 = kern >> 1;
                let k2 = kern - k1;
                ctx.buf.pos[i].x_advance = ctx.buf.pos[i].x_advance.wrapping_add(k1);
                ctx.buf.pos[j].x_advance = ctx.buf.pos[j].x_advance.wrapping_add(k2);
                ctx.buf.pos[j].x_offset = ctx.buf.pos[j].x_offset.wrapping_add(k2);
            }
            idx = j;
        }
        ctx.buf.idx = 0;
    }
}

/// Removes default ignorables in place, merging their clusters into a
/// neighbour.
fn delete_ignorables(buf: &mut Buffer) {
    let count = buf.len();
    let mut j = 0;
    for i in 0..count {
        let g = buf.info[i];
        if g.is_default_ignorable() {
            let cluster = g.cluster;
            if i + 1 < count && buf.info[i + 1].cluster == cluster {
                continue;
            }
            if j > 0 {
                if cluster < buf.info[j - 1].cluster {
                    let old = buf.info[j - 1].cluster;
                    for k in (0..j).rev() {
                        if buf.info[k].cluster != old {
                            break;
                        }
                        buf.info[k].cluster = cluster;
                    }
                }
                continue;
            }
            if i + 1 < count {
                buf.merge_clusters(i, i + 2);
            }
            continue;
        }
        if j != i {
            buf.info[j] = buf.info[i];
            if let (Some(&p), true) = (buf.pos.get(i), j < buf.pos.len()) {
                buf.pos[j] = p;
            }
        }
        j += 1;
    }
    buf.info.truncate(j);
    buf.pos.truncate(j);
}
