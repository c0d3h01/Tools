//! Drawing text (ISO 32000-1 9.2 to 9.10): fonts embedded as Type0 with
//! Identity-H (TrueType or CFF outlines, subset to the glyphs used), the
//! standard fonts, positioned glyph runs and the content that draws them.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use tools_font::{pdf_flags, subset, subset_tag, Font, OutlineKind, SubsetOptions};

use crate::error::{Error, Result};
use crate::geometry::Matrix;
use crate::object::{Dict, Name, ObjRef, Object, Stream};
use crate::stdfont::StandardFont;
use crate::Document;

/// A font added to a document with [`Document::add_font`] or
/// [`Document::add_standard_font`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontHandle {
    index: usize,
    doc: u64,
    /// The font dictionary. For an embedded font it stays `null` until the
    /// document is saved or [`Document::finish_fonts`] runs.
    pub r: ObjRef,
}

/// One glyph of a run, positioned in font design units (1000 per em for
/// the standard fonts).
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    /// Glyph id in the font (for a standard font, the WinAnsi code).
    pub id: u16,
    /// How far the pen moves after this glyph.
    pub advance: f32,
    /// Horizontal shift of this glyph from the pen (does not move the pen).
    pub x_offset: f32,
    /// Vertical shift of this glyph from the baseline.
    pub y_offset: f32,
    /// The text this glyph stands for: one character, several for a
    /// ligature, or empty for the second and later glyphs of a cluster that
    /// several glyphs draw together (the text goes on the first glyph).
    pub text: String,
}

/// A colour for text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Color {
    /// Grey, 0 (black) to 1 (white).
    Gray(f64),
    /// Red, green, blue, each 0 to 1.
    Rgb(f64, f64, f64),
    /// Cyan, magenta, yellow, black, each 0 to 1.
    Cmyk(f64, f64, f64, f64),
}

/// How glyphs are painted (`Tr`, ISO 32000-1 table 106).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderMode {
    /// Fill (the usual).
    #[default]
    Fill,
    /// Outline only.
    Stroke,
    /// Fill, then outline.
    FillStroke,
    /// Nothing painted: text that can be selected and searched but is not
    /// seen, as in a scanned page's recognised-text layer.
    Invisible,
    /// Fill and add to the clipping path.
    FillClip,
    /// Outline and add to the clipping path.
    StrokeClip,
    /// Fill, outline and add to the clipping path.
    FillStrokeClip,
    /// Only add to the clipping path.
    Clip,
}

impl RenderMode {
    fn code(self) -> u8 {
        match self {
            RenderMode::Fill => 0,
            RenderMode::Stroke => 1,
            RenderMode::FillStroke => 2,
            RenderMode::Invisible => 3,
            RenderMode::FillClip => 4,
            RenderMode::StrokeClip => 5,
            RenderMode::FillStrokeClip => 6,
            RenderMode::Clip => 7,
        }
    }
}

/// A line of glyphs to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// The font.
    pub font: FontHandle,
    /// Font size in user-space units (points on an unscaled page).
    pub size: f64,
    /// The glyphs, from [`Document::layout_text`] or a shaper.
    pub glyphs: Vec<Glyph>,
    /// Where the first glyph's origin goes (on the baseline).
    pub x: f64,
    /// See `x`.
    pub y: f64,
    /// Extra transformation around the origin: its rotation, scale and skew
    /// apply about `(x, y)` and its translation is added. `None` for plain
    /// horizontal text.
    pub matrix: Option<Matrix>,
    /// Fill colour (`None` keeps the current one, black by default).
    pub fill: Option<Color>,
    /// Stroke colour for the outline modes.
    pub stroke: Option<Color>,
    /// Outline width for the outline modes.
    pub line_width: Option<f64>,
    /// How glyphs are painted.
    pub render_mode: RenderMode,
    /// Horizontal scaling in percent (`Tz`; 100 is normal). Used to stretch
    /// a recognised word to its box.
    pub horizontal_scaling: f64,
    /// Opacity 0 to 1 for fill and stroke (adds an `ExtGState`); `None` for
    /// opaque.
    pub opacity: Option<f64>,
}

impl TextRun {
    /// A run with default settings: black fill, no transformation.
    pub fn new(font: FontHandle, size: f64, glyphs: Vec<Glyph>, x: f64, y: f64) -> TextRun {
        TextRun {
            font,
            size,
            glyphs,
            x,
            y,
            matrix: None,
            fill: None,
            stroke: None,
            line_width: None,
            render_mode: RenderMode::Fill,
            horizontal_scaling: 100.0,
            opacity: None,
        }
    }
}

/// Font metrics for layout, in 1/1000 em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    /// Design units per em of glyph advances (1000 for standard fonts).
    pub units_per_em: u16,
    /// Ascender height.
    pub ascent: f64,
    /// Descender depth (negative).
    pub descent: f64,
    /// Height of capital letters.
    pub cap_height: f64,
}

struct Embedded {
    data: Arc<Vec<u8>>,
    index: u32,
    cff: bool,
    upem: u16,
    glyph_count: u16,
    cidfont: ObjRef,
    descriptor: ObjRef,
    file: ObjRef,
    to_unicode: ObjRef,
    cid_to_gid: ObjRef,
}

enum Kind {
    Embedded(Box<Embedded>),
    Standard(StandardFont),
}

/// A font added to the document, with the glyphs used so far.
pub(crate) struct FontEntry {
    r: ObjRef,
    kind: Kind,
    /// Glyph id to the text it stands for (`None`: maps to nothing).
    used: BTreeMap<u16, Option<String>>,
}

impl FontEntry {
    fn upem(&self) -> u16 {
        match &self.kind {
            Kind::Embedded(e) => e.upem,
            Kind::Standard(_) => 1000,
        }
    }
}

/// Glyph width in 1/1000 em, rounded to 1/1000 so `/W` and the `TJ`
/// adjustments use the same number.
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn push_num(out: &mut Vec<u8>, v: f64) {
    let v = if v.is_finite() { (v * 10000.0).round() / 10000.0 } else { 0.0 };
    let v = if v == 0.0 { 0.0 } else { v };
    let mut s = format!("{v:.4}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    out.extend_from_slice(s.as_bytes());
}

fn push_color(out: &mut Vec<u8>, c: &Color, stroke: bool) {
    let (vals, op): (Vec<f64>, &str) = match *c {
        Color::Gray(g) => (vec![g], if stroke { "G" } else { "g" }),
        Color::Rgb(r, g, b) => (vec![r, g, b], if stroke { "RG" } else { "rg" }),
        Color::Cmyk(c, m, y, k) => (vec![c, m, y, k], if stroke { "K" } else { "k" }),
    };
    for v in vals {
        push_num(out, v.clamp(0.0, 1.0));
        out.push(b' ');
    }
    out.extend_from_slice(op.as_bytes());
    out.push(b'\n');
}

fn utf16be(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

fn hex_into(out: &mut Vec<u8>, b: &[u8]) {
    const D: &[u8; 16] = b"0123456789ABCDEF";
    for &c in b {
        out.push(D[usize::from(c >> 4)]);
        out.push(D[usize::from(c & 15)]);
    }
}

/// A number for each document made, so a font handle cannot be used with
/// another document.
pub(crate) fn next_uid() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Builds runs with the font's character map and `kern` pairs: one glyph
/// per character, each carrying its character. This is the one place to
/// switch to a shaper.
fn simple_layout(font: &Font, text: &str) -> Vec<Glyph> {
    font.map_text(text)
        .into_iter()
        .map(|g| Glyph {
            id: g.glyph,
            advance: f32::from(g.advance) + f32::from(g.kern),
            x_offset: 0.0,
            y_offset: 0.0,
            text: g.ch.to_string(),
        })
        .collect()
}

impl Document {
    /// Adds a TrueType or OpenType (CFF) font from its file bytes for
    /// drawing text. Only the glyphs used are embedded, when the document
    /// is saved.
    pub fn add_font(&mut self, data: Vec<u8>) -> Result<FontHandle> {
        self.add_font_index(data, 0)
    }

    /// Like [`Document::add_font`], for font `index` of a TrueType
    /// collection.
    pub fn add_font_index(&mut self, data: Vec<u8>, index: u32) -> Result<FontHandle> {
        let (cff, upem, glyph_count) = {
            let f = Font::parse_index(&data, index).map_err(|e| Error::Invalid(format!("this font could not be read: {e}")))?;
            let cff = match f.kind() {
                OutlineKind::TrueType => false,
                OutlineKind::Cff => true,
                _ => return Err(Error::Invalid("this font has no outlines that can be embedded".into())),
            };
            if f.glyph_count() == 0 || f.units_per_em() == 0 {
                return Err(Error::Invalid("this font has no glyphs".into()));
            }
            (cff, f.units_per_em(), f.glyph_count())
        };
        let r = self.add(Object::Null);
        let mut reserve = || self.add(Object::Null);
        let e = Embedded {
            data: Arc::new(data),
            index,
            cff,
            upem,
            glyph_count,
            cidfont: reserve(),
            descriptor: reserve(),
            file: reserve(),
            to_unicode: reserve(),
            cid_to_gid: reserve(),
        };
        self.fonts.push(FontEntry {
            r,
            kind: Kind::Embedded(Box::new(e)),
            used: BTreeMap::new(),
        });
        Ok(FontHandle {
            index: self.fonts.len() - 1,
            doc: self.uid,
            r,
        })
    }

    /// Adds one of the standard fonts (no embedding; WinAnsi text only).
    /// Adding the same font twice gives the same handle.
    pub fn add_standard_font(&mut self, font: StandardFont) -> Result<FontHandle> {
        if let Some(i) = self.fonts.iter().position(|f| matches!(f.kind, Kind::Standard(s) if s == font)) {
            return Ok(FontHandle {
                index: i,
                doc: self.uid,
                r: self.fonts[i].r,
            });
        }
        let widths: Vec<Object> = font.widths().iter().map(|&w| Object::Int(i64::from(w))).collect();
        let r = self.add(Object::Dict(Dict::from_pairs([
            ("Type", Object::name("Font")),
            ("Subtype", Object::name("Type1")),
            ("BaseFont", Object::name(font.name())),
            ("Encoding", Object::name("WinAnsiEncoding")),
            ("FirstChar", Object::Int(32)),
            ("LastChar", Object::Int(255)),
            ("Widths", Object::Array(widths)),
        ])));
        self.fonts.push(FontEntry {
            r,
            kind: Kind::Standard(font),
            used: BTreeMap::new(),
        });
        Ok(FontHandle {
            index: self.fonts.len() - 1,
            doc: self.uid,
            r,
        })
    }

    fn font_entry(&self, h: FontHandle) -> Result<&FontEntry> {
        self.fonts
            .get(h.index)
            .filter(|f| f.r == h.r && h.doc == self.uid)
            .ok_or_else(|| Error::Invalid("this font was not added to this document".into()))
    }

    /// Turns text into a run of glyphs with the font's character map and
    /// pair kerning (no complex-script shaping yet). Characters the font
    /// lacks become glyph 0. For a standard font, characters outside
    /// WinAnsi are an error.
    pub fn layout_text(&self, font: FontHandle, text: &str) -> Result<Vec<Glyph>> {
        let e = self.font_entry(font)?;
        match &e.kind {
            Kind::Standard(s) => text
                .chars()
                .map(|c| {
                    let code = StandardFont::encode(c).ok_or_else(|| {
                        Error::Invalid(format!(
                            "“{c}” cannot be drawn with {}; add a font that has it with add_font",
                            s.name()
                        ))
                    })?;
                    Ok(Glyph {
                        id: u16::from(code),
                        advance: f32::from(s.width(code)),
                        x_offset: 0.0,
                        y_offset: 0.0,
                        text: c.to_string(),
                    })
                })
                .collect(),
            Kind::Embedded(em) => {
                let f = Font::parse_index(&em.data, em.index).map_err(|e| Error::Invalid(e.to_string()))?;
                Ok(simple_layout(&f, text))
            }
        }
    }

    /// Width of glyphs at `size`, in user-space units.
    pub fn text_width(&self, font: FontHandle, glyphs: &[Glyph], size: f64) -> Result<f64> {
        let e = self.font_entry(font)?;
        let units: f64 = glyphs.iter().map(|g| f64::from(g.advance)).sum();
        Ok(units * size / f64::from(e.upem()))
    }

    /// Ascent, descent and cap height of a font, for placing text.
    pub fn font_metrics(&self, font: FontHandle) -> Result<FontMetrics> {
        let e = self.font_entry(font)?;
        Ok(match &e.kind {
            Kind::Standard(s) => FontMetrics {
                units_per_em: 1000,
                ascent: s.ascent(),
                descent: s.descent(),
                cap_height: s.ascent(),
            },
            Kind::Embedded(em) => {
                let f = Font::parse_index(&em.data, em.index).map_err(|e| Error::Invalid(e.to_string()))?;
                let m = f.pdf_metrics();
                FontMetrics {
                    units_per_em: em.upem,
                    ascent: f64::from(m.ascent),
                    descent: f64::from(m.descent),
                    cap_height: f64::from(m.cap_height),
                }
            }
        })
    }

    /// Glyph widths in 1/1000 em as written in the font dictionary.
    fn glyph_widths(&self, e: &FontEntry, ids: impl Iterator<Item = u16>) -> Result<HashMap<u16, f64>> {
        let mut out = HashMap::new();
        match &e.kind {
            Kind::Standard(s) => {
                for id in ids {
                    out.insert(id, f64::from(s.width(u8::try_from(id).unwrap_or(0))));
                }
            }
            Kind::Embedded(em) => {
                let f = Font::parse_index(&em.data, em.index).map_err(|e| Error::Invalid(e.to_string()))?;
                for id in ids {
                    out.insert(id, round3(f64::from(f.advance_width(id)) * 1000.0 / f64::from(em.upem)));
                }
            }
        }
        Ok(out)
    }

    /// The name of `value` in page `i`'s resources under `category`, adding
    /// it when it is not there yet.
    fn resource_name(&mut self, i: usize, category: &str, prefix: &str, value: Object) -> Result<Name> {
        let page = self.page_dict(i)?;
        let existing = self
            .resolve_dict(page.get(b"Resources"))
            .and_then(|res| self.resolve_dict(res.get(category.as_bytes())))
            .and_then(|d| d.iter().find(|(_, v)| **v == value).map(|(k, _)| k.clone()));
        match existing {
            Some(n) => Ok(n),
            None => self.add_resource(i, category, prefix, value),
        }
    }

    /// The content operators that draw `run` on page `i` (`q ... Q`
    /// around a text object). The font (and an `ExtGState` for opacity) is
    /// added to the page's resources and the glyphs are recorded for
    /// embedding. Add the operators with [`Document::add_content`], or use
    /// [`Document::draw_text`].
    pub fn text_ops(&mut self, i: usize, run: &TextRun) -> Result<Vec<u8>> {
        if !(run.size.is_finite() && run.size > 0.0) {
            return Err(Error::Invalid("the font size must be a positive number".into()));
        }
        let entry = self.font_entry(run.font)?;
        let upem = f64::from(entry.upem());
        let two_byte = matches!(entry.kind, Kind::Embedded(_));
        if let Kind::Embedded(em) = &entry.kind {
            if let Some(g) = run.glyphs.iter().find(|g| g.id >= em.glyph_count) {
                return Err(Error::Invalid(format!("glyph {} is not in this font", g.id)));
            }
        } else if let Some(g) = run.glyphs.iter().find(|g| !(32..=255).contains(&g.id)) {
            return Err(Error::Invalid(format!("code {} is not a WinAnsi character code", g.id)));
        }
        let widths = self.glyph_widths(entry, run.glyphs.iter().map(|g| g.id))?;

        // Record the glyphs and their text; a glyph met before with another
        // text makes the run carry /ActualText.
        let mut conflict = false;
        if two_byte {
            let entry = self
                .fonts
                .get_mut(run.font.index)
                .ok_or_else(|| Error::Invalid("this font was not added to this document".into()))?;
            for g in &run.glyphs {
                let t = (!g.text.is_empty()).then(|| g.text.clone());
                match entry.used.get(&g.id) {
                    None => {
                        entry.used.insert(g.id, t);
                    }
                    Some(existing) if *existing != t => conflict = true,
                    _ => {}
                }
            }
        }

        let font_name = self.resource_name(i, "Font", "F", Object::Ref(run.font.r))?;
        let gs_name = match run.opacity {
            Some(a) if a < 1.0 => {
                let a = a.clamp(0.0, 1.0);
                let gs = Object::Dict(Dict::from_pairs([
                    ("Type", Object::name("ExtGState")),
                    ("ca", Object::Real(a)),
                    ("CA", Object::Real(a)),
                ]));
                Some(self.resource_name(i, "ExtGState", "GS", gs)?)
            }
            _ => None,
        };

        let mut out = Vec::new();
        out.extend_from_slice(b"q\n");
        if let Some(n) = &gs_name {
            crate::serialize::write_name(&mut out, &n.0);
            out.extend_from_slice(b" gs\n");
        }
        if let Some(c) = &run.fill {
            push_color(&mut out, c, false);
        }
        if let Some(c) = &run.stroke {
            push_color(&mut out, c, true);
        }
        if let Some(w) = run.line_width {
            push_num(&mut out, w.max(0.0));
            out.extend_from_slice(b" w\n");
        }
        if conflict {
            let text: String = run.glyphs.iter().map(|g| g.text.as_str()).collect();
            let mut b = vec![0xFE, 0xFF];
            b.extend_from_slice(&utf16be(&text));
            out.extend_from_slice(b"/Span <</ActualText <");
            hex_into(&mut out, &b);
            out.extend_from_slice(b">>> BDC\n");
        }
        out.extend_from_slice(b"BT\n");
        crate::serialize::write_name(&mut out, &font_name.0);
        out.push(b' ');
        push_num(&mut out, run.size);
        out.extend_from_slice(b" Tf\n");
        let m = run.matrix.unwrap_or(Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])).0;
        for v in [m[0], m[1], m[2], m[3], run.x + m[4], run.y + m[5]] {
            push_num(&mut out, v);
            out.push(b' ');
        }
        out.extend_from_slice(b"Tm\n");
        if run.render_mode != RenderMode::Fill {
            out.extend_from_slice(format!("{} Tr\n", run.render_mode.code()).as_bytes());
        }
        if run.horizontal_scaling.is_finite() && (run.horizontal_scaling - 100.0).abs() > 1e-9 {
            push_num(&mut out, run.horizontal_scaling);
            out.extend_from_slice(b" Tz\n");
        }

        // Glyphs: positions in 1/1000 text-space units.
        let k = 1000.0 / upem;
        let mut actual = 0.0f64;
        let mut target = 0.0f64;
        let mut rise = 0.0f64;
        let mut items: Vec<u8> = Vec::new();
        let mut in_string = false;
        let flush = |out: &mut Vec<u8>, items: &mut Vec<u8>, in_string: &mut bool| {
            if *in_string {
                items.push(b'>');
                *in_string = false;
            }
            if !items.is_empty() {
                out.push(b'[');
                out.extend_from_slice(items);
                out.extend_from_slice(b"] TJ\n");
                items.clear();
            }
        };
        for g in &run.glyphs {
            let want_rise = round3(f64::from(g.y_offset) * run.size / upem);
            if (want_rise - rise).abs() > 1e-9 {
                flush(&mut out, &mut items, &mut in_string);
                push_num(&mut out, want_rise);
                out.extend_from_slice(b" Ts\n");
                rise = want_rise;
            }
            let want = target + f64::from(g.x_offset) * k;
            let delta = round3(want - actual);
            if delta.abs() >= 0.001 {
                if in_string {
                    items.push(b'>');
                    in_string = false;
                }
                if !items.is_empty() {
                    items.push(b' ');
                }
                push_num(&mut items, -delta);
                items.push(b' ');
                actual += delta;
            }
            if !in_string {
                items.push(b'<');
                in_string = true;
            }
            if two_byte {
                hex_into(&mut items, &g.id.to_be_bytes());
            } else {
                hex_into(&mut items, &[g.id as u8]);
            }
            actual += widths.get(&g.id).copied().unwrap_or(0.0);
            target += f64::from(g.advance) * k;
        }
        flush(&mut out, &mut items, &mut in_string);
        out.extend_from_slice(b"ET\n");
        if conflict {
            out.extend_from_slice(b"EMC\n");
        }
        out.extend_from_slice(b"Q\n");
        Ok(out)
    }

    /// Draws `run` on page `i`, above the existing content.
    pub fn draw_text(&mut self, i: usize, run: &TextRun) -> Result<()> {
        let ops = self.text_ops(i, run)?;
        self.add_content(i, &ops, true)
    }

    /// Writes the embedded fonts' objects (subsets of the glyphs used so
    /// far) into the document now. Saving does this by itself; call it to
    /// inspect the font objects before saving. Text drawn afterwards with
    /// the same font updates them again at the next save or call.
    pub fn finish_fonts(&mut self) -> Result<()> {
        for (r, o) in self.font_objects()? {
            self.put(r, o);
        }
        Ok(())
    }

    /// The generated objects of every embedded font.
    pub(crate) fn font_objects(&self) -> Result<Vec<(ObjRef, Object)>> {
        let mut out = Vec::new();
        for e in &self.fonts {
            if let Kind::Embedded(em) = &e.kind {
                self.embedded_font_objects(e, em, &mut out)?;
            }
        }
        Ok(out)
    }

    fn embedded_font_objects(&self, e: &FontEntry, em: &Embedded, out: &mut Vec<(ObjRef, Object)>) -> Result<()> {
        let font = Font::parse_index(&em.data, em.index).map_err(|x| Error::Invalid(format!("an embedded font could not be read: {x}")))?;
        let metrics = font.pdf_metrics();
        let mut glyphs: Vec<u16> = e.used.keys().copied().collect();
        if glyphs.is_empty() {
            glyphs.push(0);
        }
        let tag = subset_tag(&glyphs);
        let base = format!("{tag}+{}", metrics.postscript_name);

        // The font program: a subset, or the whole font if subsetting fails.
        let mut opts = SubsetOptions::new(&glyphs);
        opts.keep_glyph_ids = em.cff;
        let sub = subset(&font, &opts).ok();
        let (file_stream, cid_to_gid): (Stream, Option<Object>) = match (&sub, em.cff) {
            (Some(s), false) => {
                let mut d = Dict::new();
                d.set("Length1", s.font.len());
                (Stream::flate(d, &s.font), Some(Object::Ref(em.cid_to_gid)))
            }
            (Some(s), true) => match &s.cff {
                Some(cff) => (
                    Stream::flate(Dict::from_pairs([("Subtype", Object::name("CIDFontType0C"))]), cff),
                    None,
                ),
                None => (
                    Stream::flate(Dict::from_pairs([("Subtype", Object::name("OpenType"))]), &em.data),
                    None,
                ),
            },
            (None, false) => {
                let mut d = Dict::new();
                d.set("Length1", em.data.len());
                (Stream::flate(d, &em.data), Some(Object::name("Identity")))
            }
            (None, true) => (
                Stream::flate(Dict::from_pairs([("Subtype", Object::name("OpenType"))]), &em.data),
                None,
            ),
        };
        if let (Some(s), false) = (&sub, em.cff) {
            let mut map = vec![0u8; (usize::from(glyphs.iter().copied().max().unwrap_or(0)) + 1) * 2];
            for (old, new) in s.glyph_map.iter() {
                let at = usize::from(old) * 2;
                if let Some(slot) = map.get_mut(at..at + 2) {
                    slot.copy_from_slice(&new.to_be_bytes());
                }
            }
            out.push((em.cid_to_gid, Object::Stream(Stream::flate(Dict::new(), &map))));
        }
        out.push((em.file, Object::Stream(file_stream)));

        // Widths.
        let widths = self.glyph_widths(e, glyphs.iter().copied())?;
        // /DW must be an integer (ISO 32000-1 table 117; some readers ignore
        // a real there): the most common width among the integral ones.
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        for w in widths.values().filter(|w| w.fract() == 0.0 && w.abs() < 1e9) {
            *counts.entry(*w as i64).or_default() += 1;
        }
        let dw = counts.iter().max_by_key(|(w, n)| (**n, -**w)).map_or(1000.0, |(w, _)| *w as f64);
        let w_array = compact_widths(&glyphs, &widths, dw);

        // Descriptor.
        let mut flags = metrics.flags;
        flags &= !pdf_flags::NONSYMBOLIC;
        flags |= pdf_flags::SYMBOLIC;
        let mut fd = Dict::from_pairs([
            ("Type", Object::name("FontDescriptor")),
            ("FontName", Object::Name(Name::from(base.as_str()))),
            ("Flags", Object::Int(i64::from(flags))),
            (
                "FontBBox",
                Object::Array(metrics.bbox.iter().map(|&v| Object::Int(f64::from(v).round() as i64)).collect()),
            ),
            ("ItalicAngle", Object::Real(round3(f64::from(metrics.italic_angle)))),
            ("Ascent", Object::Real(round3(f64::from(metrics.ascent)))),
            ("Descent", Object::Real(round3(f64::from(metrics.descent)))),
            ("CapHeight", Object::Real(round3(f64::from(metrics.cap_height)))),
            ("StemV", Object::Real(round3(f64::from(metrics.stem_v)))),
        ]);
        if metrics.x_height > 0.0 {
            fd.set("XHeight", Object::Real(round3(f64::from(metrics.x_height))));
        }
        let file_key = if em.cff { "FontFile3" } else { "FontFile2" };
        fd.set(file_key, em.file);
        out.push((em.descriptor, Object::Dict(fd)));

        // CIDFont.
        let mut cid = Dict::from_pairs([
            ("Type", Object::name("Font")),
            ("Subtype", Object::name(if em.cff { "CIDFontType0" } else { "CIDFontType2" })),
            ("BaseFont", Object::Name(Name::from(base.as_str()))),
            (
                "CIDSystemInfo",
                Object::Dict(Dict::from_pairs([
                    ("Registry", Object::string("Adobe")),
                    ("Ordering", Object::string("Identity")),
                    ("Supplement", Object::Int(0)),
                ])),
            ),
            ("FontDescriptor", Object::Ref(em.descriptor)),
            ("DW", num_object(dw)),
        ]);
        if !w_array.is_empty() {
            cid.set("W", Object::Array(w_array));
        }
        if let Some(m) = cid_to_gid {
            cid.set("CIDToGIDMap", m);
        }
        out.push((em.cidfont, Object::Dict(cid)));

        // ToUnicode.
        out.push((em.to_unicode, Object::Stream(Stream::flate(Dict::new(), &to_unicode_cmap(&e.used)))));

        // The Type0 font.
        out.push((
            e.r,
            Object::Dict(Dict::from_pairs([
                ("Type", Object::name("Font")),
                ("Subtype", Object::name("Type0")),
                ("BaseFont", Object::Name(Name::from(base.as_str()))),
                ("Encoding", Object::name("Identity-H")),
                ("DescendantFonts", Object::Array(vec![Object::Ref(em.cidfont)])),
                ("ToUnicode", Object::Ref(em.to_unicode)),
            ])),
        ));
        Ok(())
    }
}

fn num_object(v: f64) -> Object {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        Object::Int(v as i64)
    } else {
        Object::Real(v)
    }
}

/// The `/W` array: CIDs whose width is `dw` are left out; runs of three or
/// more equal widths become `first last w`, other consecutive CIDs
/// `first [w ...]`.
pub(crate) fn compact_widths(cids: &[u16], widths: &HashMap<u16, f64>, dw: f64) -> Vec<Object> {
    let mut list: Vec<(u16, f64)> = cids
        .iter()
        .filter_map(|&c| widths.get(&c).map(|&w| (c, w)))
        .filter(|&(_, w)| (w - dw).abs() > 1e-9)
        .collect();
    list.sort_by_key(|&(c, _)| c);
    list.dedup_by_key(|&mut (c, _)| c);
    let mut out = Vec::new();
    let mut i = 0;
    while i < list.len() {
        // A run of consecutive CIDs.
        let mut j = i + 1;
        while j < list.len() && u32::from(list[j].0) == u32::from(list[j - 1].0) + 1 {
            j += 1;
        }
        let run = &list[i..j];
        let mut k = 0;
        let mut pending: Vec<(u16, f64)> = Vec::new();
        let flush = |pending: &mut Vec<(u16, f64)>, out: &mut Vec<Object>| {
            if let Some(&(first, _)) = pending.first() {
                out.push(Object::Int(i64::from(first)));
                out.push(Object::Array(pending.iter().map(|&(_, w)| num_object(w)).collect()));
                pending.clear();
            }
        };
        while k < run.len() {
            let mut m = k + 1;
            while m < run.len() && (run[m].1 - run[k].1).abs() < 1e-9 {
                m += 1;
            }
            if m - k >= 3 {
                flush(&mut pending, &mut out);
                out.push(Object::Int(i64::from(run[k].0)));
                out.push(Object::Int(i64::from(run[m - 1].0)));
                out.push(num_object(run[k].1));
            } else {
                pending.extend_from_slice(&run[k..m]);
            }
            k = m;
        }
        flush(&mut pending, &mut out);
        i = j;
    }
    out
}

/// A ToUnicode CMap from glyph ids (= CIDs) to text.
pub(crate) fn to_unicode_cmap(used: &BTreeMap<u16, Option<String>>) -> Vec<u8> {
    let mut s = Vec::new();
    s.extend_from_slice(
        b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(u16, Vec<u8>)> = used
        .iter()
        .filter_map(|(&g, t)| {
            let t = t.as_ref()?;
            let mut b = utf16be(t);
            // A destination string holds at most 512 bytes.
            b.truncate(512);
            (!b.is_empty() && g != 0).then_some((g, b))
        })
        .collect();
    for chunk in entries.chunks(100) {
        s.extend_from_slice(format!("{} beginbfchar\n", chunk.len()).as_bytes());
        for (g, b) in chunk {
            s.push(b'<');
            hex_into(&mut s, &g.to_be_bytes());
            s.extend_from_slice(b"> <");
            hex_into(&mut s, b);
            s.extend_from_slice(b">\n");
        }
        s.extend_from_slice(b"endbfchar\n");
    }
    s.extend_from_slice(b"endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_compact() {
        let cids: Vec<u16> = vec![1, 2, 3, 4, 5, 10, 11, 20];
        let mut w = HashMap::new();
        for c in &cids {
            w.insert(*c, 500.0);
        }
        w.insert(10, 250.5);
        w.insert(20, 600.0);
        w.insert(5, 700.0);
        let a = compact_widths(&cids, &w, 500.0);
        // 1..4 equal dw: dropped. 5 alone, 10 alone (11 = dw), 20 alone.
        assert_eq!(
            a,
            vec![
                Object::Int(5),
                Object::Array(vec![Object::Int(700)]),
                Object::Int(10),
                Object::Array(vec![Object::Real(250.5)]),
                Object::Int(20),
                Object::Array(vec![Object::Int(600)]),
            ]
        );
        let cids: Vec<u16> = (1..=6).collect();
        let mut w = HashMap::new();
        for (i, c) in cids.iter().enumerate() {
            w.insert(*c, if i < 4 { 300.0 } else { 400.0 + i as f64 });
        }
        let a = compact_widths(&cids, &w, 1000.0);
        assert_eq!(
            a,
            vec![
                Object::Int(1),
                Object::Int(4),
                Object::Int(300),
                Object::Int(5),
                Object::Array(vec![Object::Int(404), Object::Int(405)]),
            ]
        );
    }

    #[test]
    fn cmap_has_ligatures() {
        let mut used = BTreeMap::new();
        used.insert(0u16, Some("x".to_string()));
        used.insert(5u16, Some("fi".to_string()));
        used.insert(6u16, None);
        let c = String::from_utf8(to_unicode_cmap(&used)).unwrap();
        assert!(c.contains("1 beginbfchar\n<0005> <00660069>\n"));
        assert!(!c.contains("<0000> <0078>"));
    }

    #[test]
    fn numbers() {
        let mut v = Vec::new();
        push_num(&mut v, 1.0);
        v.push(b' ');
        push_num(&mut v, -0.00001);
        v.push(b' ');
        push_num(&mut v, 12.34567);
        v.push(b' ');
        push_num(&mut v, f64::NAN);
        assert_eq!(v, b"1 0 12.3457 0");
    }
}
