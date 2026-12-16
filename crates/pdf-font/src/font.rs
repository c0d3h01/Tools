//! Font dictionaries (ISO 32000-1 §9.5 to §9.10): loading, glyph selection,
//! Unicode text, widths and outlines.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use tools_font::{Font, OutlineBuilder, Tag};
use tools_pdf::{Dict, Document, Object};

use crate::cff::{wrap_otto, CffInfo};
use crate::cmap::CMap;
use crate::encoding::{BaseEncoding, Encoding};
use crate::error::{Error, Result};
use crate::glyphlist::name_to_unicode;
use crate::sfnt::{post_names, subtable};
use crate::standard14::{flags, Family, FontClass, Standard14};
use crate::type1::Type1Font;
use crate::util::{concat, finite_matrix, Transformed};

/// Most entries read from `/Widths`, `/W` and `/W2`.
const MAX_WIDTHS: usize = 65_536;
/// Most Type 3 glyph procedures kept.
const MAX_CHARPROCS: usize = 4_096;

/// Supplies the bytes of a CMap by name (for predefined CMaps and
/// `usecmap`); `None` when the caller has no such CMap.
pub type CMapProvider = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// Fallback font programs (TrueType or OpenType bytes) for fonts that are
/// not embedded or whose program cannot be read, one per [`FontClass`].
#[derive(Clone, Default)]
pub struct Fallbacks {
    fonts: Vec<(FontClass, Arc<Vec<u8>>)>,
}

impl fmt::Debug for Fallbacks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.fonts.iter().map(|(c, b)| (c, b.len()))).finish()
    }
}

impl Fallbacks {
    /// No fallbacks.
    pub fn new() -> Fallbacks {
        Fallbacks::default()
    }

    /// Sets the program for a class, replacing an earlier one.
    pub fn set(&mut self, class: FontClass, program: impl Into<Arc<Vec<u8>>>) {
        let program = program.into();
        match self.fonts.iter_mut().find(|(c, _)| *c == class) {
            Some(slot) => slot.1 = program,
            None => self.fonts.push((class, program)),
        }
    }

    /// True when no fallback is set.
    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// The best program for a class: same family, then same weight, then
    /// same slant. Text families (serif, sans, mono) stand in for each
    /// other; the symbol and dingbats classes take a text font only when
    /// nothing of their own is set.
    pub fn get(&self, class: FontClass) -> Option<&Arc<Vec<u8>>> {
        let text = |f: Family| matches!(f, Family::Serif | Family::Sans | Family::Mono);
        self.fonts
            .iter()
            .map(|(c, b)| {
                let mut score = 0;
                if c.family == class.family {
                    score += 32;
                } else if text(c.family) {
                    let near = if text(class.family) { 8 } else { 4 };
                    score += if c.family == Family::Sans { near * 2 } else { near };
                }
                score += if c.bold == class.bold { 2 } else { 0 };
                score += if c.italic == class.italic { 1 } else { 0 };
                (score, b)
            })
            .max_by_key(|(s, _)| *s)
            .map(|(_, b)| b)
    }
}

/// How fonts are loaded.
#[derive(Clone, Default)]
pub struct LoadOptions {
    /// Fallback programs for fonts that are not embedded.
    pub fallbacks: Fallbacks,
    /// Predefined CMaps by name; without one, predefined CJK CMaps are
    /// approximated (see the crate's design notes).
    pub cmap_provider: Option<CMapProvider>,
}

impl fmt::Debug for LoadOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadOptions")
            .field("fallbacks", &self.fallbacks)
            .field("cmap_provider", &self.cmap_provider.is_some())
            .finish()
    }
}

/// The font dictionary's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontKind {
    /// A simple font with a Type 1 or CFF program (or a standard font).
    Type1,
    /// A multiple-master Type 1 font.
    MMType1,
    /// A simple TrueType font.
    TrueType,
    /// A Type 3 font (glyphs are content streams).
    Type3,
    /// A Type 0 font with a `CIDFontType0` descendant (CFF or Type 1 based).
    CidType0,
    /// A Type 0 font with a `CIDFontType2` descendant (TrueType based).
    CidType2,
}

/// The embedded program's format, as read from its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramKind {
    /// Not embedded, or unreadable.
    None,
    /// A Type 1 program.
    Type1,
    /// A bare CFF program.
    Cff,
    /// A TrueType program.
    TrueType,
    /// An OpenType program with CFF outlines.
    OpenTypeCff,
}

/// Where a glyph's outline comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphSource {
    /// Nothing to draw (no program and no fallback, or an empty code).
    Missing,
    /// A glyph of the embedded program (glyph index, or charstring index
    /// for Type 1 programs).
    Program(u16),
    /// A glyph of the fallback program.
    Fallback(u16),
    /// A Type 3 glyph procedure (see [`PdfFont::type3_glyph`]).
    Type3(u16),
}

/// Vertical metrics of a glyph in vertical writing (§9.7.4.3), in text
/// space units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalMetrics {
    /// The vertical advance (`w1y`, usually negative: downwards).
    pub advance: f64,
    /// The position vector `v` from the horizontal origin to the vertical
    /// origin.
    pub origin: (f64, f64),
}

/// One shown glyph: a character code and what it stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph<'f> {
    /// The character code.
    pub code: u32,
    /// The code's length in bytes (1 for simple fonts).
    pub code_len: u8,
    /// The CID (the code itself for simple fonts).
    pub cid: u32,
    /// The Unicode text (may be empty or several characters).
    pub text: Cow<'f, str>,
    /// What draws the glyph.
    pub source: GlyphSource,
    /// The horizontal advance in text space units (`w0 / 1000` for most
    /// fonts).
    pub width: f64,
    /// Metrics for vertical writing (vertical fonts only).
    pub vertical: Option<VerticalMetrics>,
    /// True for the single-byte code 32, to which word spacing applies.
    pub is_space: bool,
}

/// A Type 3 glyph: the procedure to run with the font's resources.
#[derive(Debug, Clone, Copy)]
pub struct Type3Glyph<'f> {
    /// The decoded glyph procedure (a content stream).
    pub content: &'f [u8],
    /// The font matrix (glyph space to text space).
    pub matrix: [f64; 6],
    /// The font's `/Resources`, or `None` to use the page's.
    pub resources: Option<&'f Object>,
}

/// Values from the font descriptor (or the standard-14 metrics), in glyph
/// space units (1/1000 em for all but Type 3 fonts).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FontMetrics {
    /// Ascender.
    pub ascent: f64,
    /// Descender (negative).
    pub descent: f64,
    /// Height of flat capitals.
    pub cap_height: f64,
    /// Height of flat lower-case letters.
    pub x_height: f64,
    /// Italic angle in degrees counter-clockwise from vertical.
    pub italic_angle: f64,
    /// Font bounding box `[llx lly urx ury]`.
    pub bbox: [f64; 4],
    /// Descriptor flags (see [`crate::standard14::flags`]).
    pub flags: u32,
    /// `/FontWeight`, if given.
    pub weight: Option<f64>,
    /// `/MissingWidth`.
    pub missing_width: f64,
}

/// A TrueType or OpenType program (a bare CFF is wrapped into one).
struct SfntProgram {
    data: Vec<u8>,
    upem: f64,
    num_glyphs: u16,
    kind: ProgramKind,
    cff: Option<CffInfo>,
    bare_cff: bool,
    post: HashMap<String, u16>,
    reverse: Vec<Option<char>>,
    forward: HashMap<char, u16>,
    cmap_range: Option<(usize, usize)>,
}

impl SfntProgram {
    fn parse(data: Vec<u8>) -> Result<SfntProgram> {
        let (upem, num_glyphs, cff, post, reverse, forward, cmap_range) = {
            let f = Font::parse(&data)?;
            let n = f.glyph_count();
            let cff = f.table(Tag::new(b"CFF ")).and_then(|t| CffInfo::parse(t).ok());
            let post = f.table(Tag::new(b"post")).map(|p| post_names(p, n)).unwrap_or_default();
            let reverse = f.cmap().map(|c| c.reverse_map()).unwrap_or_default();
            let mut forward = HashMap::new();
            if let Some(c) = f.cmap() {
                c.for_each(|ch, g| {
                    if g != 0 {
                        forward.entry(ch).or_insert(g);
                    }
                });
            }
            // Where the cmap table sits in the file (it is a sub-slice).
            let cmap_range = f.table(Tag::new(b"cmap")).map(|t| {
                let start = (t.as_ptr() as usize).saturating_sub(data.as_ptr() as usize);
                (start, start + t.len())
            });
            (f.units_per_em() as f64, n, cff, post, reverse, forward, cmap_range)
        };
        let kind = if cff.is_some() {
            ProgramKind::OpenTypeCff
        } else {
            ProgramKind::TrueType
        };
        Ok(SfntProgram {
            data,
            upem,
            num_glyphs,
            kind,
            cff,
            bare_cff: false,
            post,
            reverse,
            forward,
            cmap_range,
        })
    }

    fn bare_cff(cff: &[u8]) -> Result<SfntProgram> {
        let info = CffInfo::parse(cff)?;
        let data = wrap_otto(cff, info.num_glyphs());
        Font::parse(&data)?;
        Ok(SfntProgram {
            data,
            upem: 1000.0,
            num_glyphs: info.num_glyphs(),
            kind: ProgramKind::Cff,
            cff: Some(info),
            bare_cff: true,
            post: HashMap::new(),
            reverse: Vec::new(),
            forward: HashMap::new(),
            cmap_range: None,
        })
    }

    fn font(&self) -> Option<Font<'_>> {
        Font::parse(&self.data).ok()
    }

    /// Glyph space (font units) to text space.
    fn matrix(&self, gid: u16) -> [f64; 6] {
        match (&self.cff, self.bare_cff) {
            (Some(c), true) => c.matrix(gid),
            _ => [1.0 / self.upem, 0.0, 0.0, 1.0 / self.upem, 0.0, 0.0],
        }
    }

    /// The advance in text space.
    fn advance(&self, gid: u16) -> Option<f64> {
        let f = self.font()?;
        if gid >= self.num_glyphs {
            return None;
        }
        if self.bare_cff {
            let w = f.cff_width(gid).ok()??;
            Some(w * self.matrix(gid)[0])
        } else {
            Some(f.advance_width(gid) as f64 / self.upem)
        }
    }

    fn glyph_for_char(&self, c: char) -> Option<u16> {
        self.forward.get(&c).copied()
    }

    fn cmap_lookup(&self, platform: u16, encoding: u16, code: u32) -> Option<u16> {
        let (s, e) = self.cmap_range?;
        subtable(self.data.get(s..e)?, platform, encoding)?.glyph(code)
    }

    fn has_cmap(&self) -> bool {
        self.cmap_range.is_some()
    }

    fn outline(&self, gid: u16, b: &mut dyn OutlineBuilder, after: [f64; 6]) -> Result<bool> {
        let f = Font::parse(&self.data)?;
        let m = concat(&self.matrix(gid), &after);
        let mut t = Transformed { inner: b, m };
        Ok(f.outline(gid, &mut t)?.is_some())
    }
}

enum Program {
    None,
    Type1(Box<Type1Font>),
    Sfnt(Box<SfntProgram>),
}

struct SimpleEntry {
    source: GlyphSource,
    text: String,
    width: f64,
}

enum CidToGid {
    Identity,
    Map(Vec<u16>),
}

struct Composite {
    cmap: CMap,
    to_unicode: Option<CMap>,
    widths: Vec<(u32, u32, f64)>,
    dw: f64,
    w2: Vec<(u32, u32, [f64; 3])>,
    dw2: [f64; 2],
    cid_to_gid: CidToGid,
}

struct Type3Data {
    procs: Vec<Vec<u8>>,
    resources: Option<Object>,
}

/// A loaded font: everything needed to decode strings, extract text and
/// draw glyphs. It owns its data, so it outlives the document borrow.
pub struct PdfFont {
    kind: FontKind,
    base_font: String,
    class: FontClass,
    metrics: FontMetrics,
    program: Program,
    fallback: Option<Box<SfntProgram>>,
    font_matrix: [f64; 6],
    simple: Vec<SimpleEntry>,
    composite: Option<Box<Composite>>,
    type3: Option<Type3Data>,
    embedded: bool,
    warnings: Vec<String>,
}

impl fmt::Debug for PdfFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfFont")
            .field("kind", &self.kind)
            .field("base_font", &self.base_font)
            .field("class", &self.class)
            .field("program", &self.program_kind())
            .finish()
    }
}

fn num(doc: &Document, o: Option<&Object>) -> Option<f64> {
    o.map(|o| doc.resolve(o)).and_then(Object::as_f64)
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Keeps text that is worth extracting: drops control characters other
/// than tab, line feed and carriage return.
fn clean(s: String) -> String {
    if s.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')) {
        s.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect()
    } else {
        s
    }
}

struct Descriptor<'d> {
    metrics: FontMetrics,
    dict: Option<&'d Dict>,
}

fn descriptor<'d>(doc: &'d Document, font: &'d Dict) -> Descriptor<'d> {
    let Some(d) = doc.resolve_dict(font.get(b"FontDescriptor")) else {
        return Descriptor {
            metrics: FontMetrics::default(),
            dict: None,
        };
    };
    let n = |k: &[u8]| num(doc, d.get(k));
    let bbox = d
        .get(b"FontBBox")
        .map(|o| doc.resolve(o))
        .and_then(Object::as_array)
        .and_then(|a| {
            let v: Vec<f64> = a.iter().filter_map(|o| doc.resolve(o).as_f64()).collect();
            (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
        })
        .unwrap_or_default();
    Descriptor {
        metrics: FontMetrics {
            ascent: n(b"Ascent").unwrap_or(0.0),
            descent: n(b"Descent").unwrap_or(0.0),
            cap_height: n(b"CapHeight").unwrap_or(0.0),
            x_height: n(b"XHeight").unwrap_or(0.0),
            italic_angle: n(b"ItalicAngle").unwrap_or(0.0),
            bbox,
            flags: n(b"Flags").filter(|f| *f >= 0.0 && *f <= u32::MAX as f64).unwrap_or(0.0) as u32,
            weight: n(b"FontWeight"),
            missing_width: n(b"MissingWidth").unwrap_or(0.0),
        },
        dict: Some(d),
    }
}

#[derive(Clone, Copy)]
enum Try {
    Sfnt,
    Cff,
    Type1,
}

/// Reads and sniffs the embedded program.
fn load_program(doc: &Document, desc: Option<&Dict>, warnings: &mut Vec<String>) -> Program {
    let Some(desc) = desc else { return Program::None };
    let mut found = None;
    for key in [&b"FontFile"[..], b"FontFile2", b"FontFile3"] {
        if let Some(s) = desc.get(key).map(|o| doc.resolve(o)).and_then(Object::as_stream) {
            found = Some((key, s));
            break;
        }
    }
    let Some((key, stream)) = found else { return Program::None };
    let data = match doc.decode_stream(stream) {
        Ok(d) => d,
        Err(e) => {
            warnings.push(format!("The embedded font could not be read: {e}"));
            return Program::None;
        }
    };
    let sub = stream.dict.get_name(b"Subtype").unwrap_or(b"");
    let head = data.get(..4).unwrap_or(&[]);
    let is_sfnt = matches!(head, [0, 1, 0, 0] | b"true" | b"OTTO" | b"ttcf" | b"typ1");
    let is_type1 = data.starts_with(b"%!") || data.starts_with(&[0x80, 0x01]);
    let is_cff = data.first() == Some(&1) && data.get(2).is_some_and(|&h| (4..=32).contains(&h));
    let order: [Try; 3] = if is_sfnt {
        [Try::Sfnt, Try::Cff, Try::Type1]
    } else if is_type1 {
        [Try::Type1, Try::Cff, Try::Sfnt]
    } else if is_cff {
        [Try::Cff, Try::Sfnt, Try::Type1]
    } else if key == b"FontFile2" || sub == b"OpenType" {
        [Try::Sfnt, Try::Cff, Try::Type1]
    } else if key == b"FontFile3" {
        [Try::Cff, Try::Sfnt, Try::Type1]
    } else {
        [Try::Type1, Try::Cff, Try::Sfnt]
    };
    let mut first_err = None;
    for k in order {
        let r = match k {
            Try::Sfnt => SfntProgram::parse(data.clone()).map(|p| Program::Sfnt(Box::new(p))),
            Try::Cff => SfntProgram::bare_cff(&data).map(|p| Program::Sfnt(Box::new(p))),
            Try::Type1 => Type1Font::parse(&data).map(|p| Program::Type1(Box::new(p))),
        };
        match r {
            Ok(p) => return p,
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    if let Some(e) = first_err {
        warnings.push(format!("The embedded font could not be read: {e}"));
    }
    Program::None
}

fn load_cmap(doc: &Document, o: Option<&Object>, provider: &dyn Fn(&str) -> Option<Vec<u8>>, warnings: &mut Vec<String>) -> Option<CMap> {
    match doc.resolve(o?) {
        Object::Name(n) => {
            let name = lossy(&n.0);
            if name == "Identity-H" || name == "Identity-V" {
                return Some(CMap::identity(name.ends_with('V')));
            }
            if let Some(bytes) = provider(&name) {
                match CMap::parse(&bytes, provider) {
                    Ok(c) => return Some(c),
                    Err(e) => warnings.push(format!("The CMap {name} could not be read: {e}")),
                }
            }
            CMap::predefined(&name)
        }
        Object::Stream(s) => {
            let data = match doc.decode_stream(s) {
                Ok(d) => d,
                Err(e) => {
                    warnings.push(format!("A CMap could not be read: {e}"));
                    return None;
                }
            };
            let parsed = match s.dict.get(b"UseCMap").map(|u| doc.resolve(u)) {
                Some(Object::Name(n)) => {
                    let parent = load_cmap(doc, Some(&Object::Name(n.clone())), provider, warnings);
                    match parent {
                        Some(p) => CMap::parse_with_parent(&data, &p, provider),
                        None => CMap::parse(&data, provider),
                    }
                }
                _ => CMap::parse(&data, provider),
            };
            match parsed {
                Ok(c) => Some(c),
                Err(e) => {
                    warnings.push(format!("A CMap could not be read: {e}"));
                    None
                }
            }
        }
        _ => None,
    }
}

impl PdfFont {
    /// Loads a font dictionary (or a reference to one). Fails only when the
    /// object is not a font dictionary or is a Type 0 font with a Type 0
    /// descendant; a broken program or encoding gives a font without it
    /// and a warning.
    pub fn load(doc: &Document, font: &Object, opts: &LoadOptions) -> Result<PdfFont> {
        let dict = doc
            .resolve(font)
            .as_dict()
            .ok_or(Error::Malformed("the font is not a dictionary"))?;
        let none = |_: &str| None;
        let provider: &dyn Fn(&str) -> Option<Vec<u8>> = match &opts.cmap_provider {
            Some(p) => &**p,
            None => &none,
        };
        match dict.get_name(b"Subtype") {
            Some(b"Type0") => Self::load_composite(doc, dict, opts, provider),
            Some(b"Type3") => Ok(Self::load_type3(doc, dict, provider)),
            Some(b"TrueType") => Ok(Self::load_simple(doc, dict, opts, provider, FontKind::TrueType)),
            Some(b"MMType1") => Ok(Self::load_simple(doc, dict, opts, provider, FontKind::MMType1)),
            _ => Ok(Self::load_simple(doc, dict, opts, provider, FontKind::Type1)),
        }
    }

    fn base_name(doc: &Document, dict: &Dict) -> String {
        match dict.get(b"BaseFont").map(|o| doc.resolve(o)) {
            Some(Object::Name(n)) => lossy(&n.0),
            Some(Object::String(s)) => lossy(&s.bytes),
            _ => match dict.get(b"Name").map(|o| doc.resolve(o)) {
                Some(Object::Name(n)) => lossy(&n.0),
                _ => String::new(),
            },
        }
    }

    fn fallback_for(class: FontClass, opts: &LoadOptions, warnings: &mut Vec<String>) -> Option<Box<SfntProgram>> {
        let bytes = opts.fallbacks.get(class)?;
        match SfntProgram::parse(bytes.as_ref().clone()) {
            Ok(p) => Some(Box::new(p)),
            Err(e) => {
                warnings.push(format!("The fallback font could not be read: {e}"));
                None
            }
        }
    }

    fn load_simple(doc: &Document, dict: &Dict, opts: &LoadOptions, provider: &dyn Fn(&str) -> Option<Vec<u8>>, kind: FontKind) -> PdfFont {
        let mut warnings = Vec::new();
        let raw_name = Self::base_name(doc, dict);
        let base_font = crate::standard14::strip_subset_tag(&raw_name).to_string();
        let desc = descriptor(doc, dict);
        let program = load_program(doc, desc.dict, &mut warnings);
        let embedded = !matches!(program, Program::None);
        let std14 = Standard14::find(&base_font);
        let mut metrics = desc.metrics.clone();
        if desc.dict.is_none() {
            if let Some(s) = std14 {
                let m = s.metrics();
                metrics = FontMetrics {
                    ascent: m.ascent,
                    descent: m.descent,
                    cap_height: m.cap_height,
                    x_height: m.x_height,
                    italic_angle: m.italic_angle,
                    bbox: m.bbox,
                    flags: m.flags,
                    weight: None,
                    missing_width: 0.0,
                };
            }
        }
        let class = match std14 {
            Some(s) if !embedded || desc.dict.is_none() => s.class(),
            _ => FontClass::guess(&base_font, metrics.flags, metrics.weight, metrics.italic_angle),
        };
        let symbolic_flag = metrics.flags & flags::SYMBOLIC != 0 && metrics.flags & flags::NONSYMBOLIC == 0;
        let zapf = matches!(std14, Some(Standard14::ZapfDingbats)) || class.family == Family::Dingbats;

        // The encoding.
        let enc_obj = dict.get(b"Encoding").map(|o| doc.resolve(o));
        let mut base: Option<BaseEncoding> = None;
        let mut diffs: Option<&Vec<Object>> = None;
        match enc_obj {
            Some(Object::Name(n)) => base = BaseEncoding::from_pdf_name(&n.0),
            Some(o @ (Object::Dict(_) | Object::Stream(_))) => {
                if let Some(d) = o.as_dict() {
                    base = d.get_name(b"BaseEncoding").and_then(BaseEncoding::from_pdf_name);
                    diffs = d.get(b"Differences").map(|o| doc.resolve(o)).and_then(Object::as_array);
                }
            }
            _ => {}
        }
        let has_encoding = enc_obj.is_some_and(|o| !o.is_null());
        let program_encoding = || -> Option<Encoding> {
            match &program {
                Program::Type1(t) => Some(t.builtin_encoding()),
                Program::Sfnt(s) if s.bare_cff => s.cff.as_ref().filter(|c| !c.is_cid()).map(|c| c.builtin_encoding()),
                _ => None,
            }
        };
        let mut encoding = match base {
            Some(b) => Some(Encoding::base(b)),
            None => {
                if let Some(e) = program_encoding() {
                    Some(e)
                } else if let (Some(s), false) = (std14, embedded) {
                    Some(Encoding::base(s.builtin_encoding()))
                } else if kind == FontKind::TrueType {
                    // §9.6.6.4: symbolic TrueType fonts without an encoding
                    // are looked up by code.
                    (has_encoding || !symbolic_flag).then(|| Encoding::base(BaseEncoding::Standard))
                } else if class.family == Family::Symbol {
                    Some(Encoding::base(BaseEncoding::Symbol))
                } else if zapf {
                    Some(Encoding::base(BaseEncoding::ZapfDingbats))
                } else {
                    Some(Encoding::base(BaseEncoding::Standard))
                }
            }
        };
        if let Some(d) = diffs {
            encoding.get_or_insert_with(Encoding::empty).apply_differences(d);
        }
        let to_unicode = load_cmap(doc, dict.get(b"ToUnicode"), provider, &mut warnings).filter(|c| c.has_unicode());

        let fallback = if embedded {
            None
        } else {
            Self::fallback_for(class, opts, &mut warnings)
        };

        // Widths.
        let first = num(doc, dict.get(b"FirstChar")).unwrap_or(0.0);
        let widths: Option<Vec<f64>> = dict
            .get(b"Widths")
            .map(|o| doc.resolve(o))
            .and_then(Object::as_array)
            .map(|a| a.iter().take(MAX_WIDTHS).map(|o| doc.resolve(o).as_f64().unwrap_or(0.0)).collect());
        let builtin = program_encoding();

        let mut simple = Vec::with_capacity(256);
        for code in 0..=255u8 {
            let name = encoding.as_ref().and_then(|e| e.name(code)).map(str::to_string);
            // Unicode text.
            let mut text = to_unicode.as_ref().and_then(|t| t.unicode(code as u32, 1));
            if text.is_none() {
                text = name.as_deref().and_then(|n| name_to_unicode(n, zapf));
            }
            // Glyph.
            let source = match &program {
                Program::Type1(t) => {
                    let i = name
                        .as_deref()
                        .and_then(|n| t.glyph_index(n))
                        .or_else(|| builtin.as_ref().and_then(|e| e.name(code)).and_then(|n| t.glyph_index(n)))
                        .unwrap_or_else(|| t.notdef());
                    GlyphSource::Program(i.min(u16::MAX as usize) as u16)
                }
                Program::Sfnt(s) => {
                    let g = Self::simple_sfnt_glyph(
                        s,
                        code,
                        name.as_deref(),
                        text.as_deref(),
                        kind,
                        has_encoding,
                        symbolic_flag,
                        &builtin,
                    );
                    if text.is_none() {
                        text = s.reverse.get(g as usize).copied().flatten().map(|c| {
                            let c = c as u32;
                            let c = if (0xF020..=0xF0FF).contains(&c) { c - 0xF000 } else { c };
                            char::from_u32(c).unwrap_or('\u{FFFD}').to_string()
                        });
                    }
                    GlyphSource::Program(g)
                }
                Program::None => GlyphSource::Missing,
            };
            if text.is_none() && name.is_none() && (0x20..0x7F).contains(&code) {
                text = Some((code as char).to_string());
            }
            if text.is_none() && name.is_some() {
                // A name outside the glyph list: read the code through the
                // usual Latin encoding rather than lose it.
                if let Some(n) = BaseEncoding::WinAnsi.name(code) {
                    if code >= 0x20 && !name.as_deref().is_some_and(|x| x.starts_with(".notdef")) {
                        text = name_to_unicode(n, false);
                    }
                }
            }
            let text = clean(text.unwrap_or_default());
            let source = match (source, &fallback) {
                (GlyphSource::Missing, Some(f)) => text
                    .chars()
                    .next()
                    .and_then(|c| f.glyph_for_char(c))
                    .map_or(GlyphSource::Missing, GlyphSource::Fallback),
                (s, _) => s,
            };
            // Width.
            let i = code as f64 - first;
            let width = match &widths {
                Some(w) if i >= 0.0 && (i as usize) < w.len() => w.get(i as usize).copied().unwrap_or(0.0) / 1000.0,
                Some(_) => metrics.missing_width / 1000.0,
                None => {
                    let std = std14.and_then(|s| name.as_deref().and_then(|n| s.width(n)));
                    match std {
                        Some(w) => w as f64 / 1000.0,
                        None => {
                            let adv = match (&program, source) {
                                (Program::Type1(t), GlyphSource::Program(g)) => t.advance(g as usize).ok().map(|a| a * t.font_matrix()[0]),
                                (Program::Sfnt(s), GlyphSource::Program(g)) => s.advance(g),
                                (_, GlyphSource::Fallback(g)) => fallback.as_ref().and_then(|f| f.advance(g)),
                                _ => None,
                            };
                            adv.unwrap_or(metrics.missing_width / 1000.0)
                        }
                    }
                }
            };
            simple.push(SimpleEntry {
                source,
                text,
                width: if width.is_finite() { width } else { 0.0 },
            });
        }
        PdfFont {
            kind,
            base_font,
            class,
            metrics,
            program,
            fallback,
            font_matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
            simple,
            composite: None,
            type3: None,
            embedded,
            warnings,
        }
    }

    /// Glyph selection for simple fonts with an sfnt program (§9.6.6.4).
    #[allow(clippy::too_many_arguments)]
    fn simple_sfnt_glyph(
        s: &SfntProgram,
        code: u8,
        name: Option<&str>,
        text: Option<&str>,
        kind: FontKind,
        has_encoding: bool,
        symbolic: bool,
        builtin: &Option<Encoding>,
    ) -> u16 {
        let c = code as u32;
        let by_name = || -> Option<u16> {
            let name = name?;
            if let Some(g) = s.cff.as_ref().and_then(|cff| cff.glyph_by_name(name)) {
                return Some(g);
            }
            let uni = name_to_unicode(name, false).or_else(|| text.map(str::to_string));
            if let Some(ch) = uni.as_deref().and_then(|u| {
                let mut it = u.chars();
                let ch = it.next()?;
                it.next().is_none().then_some(ch)
            }) {
                if let Some(g) = s.cmap_lookup(3, 1, ch as u32).or_else(|| s.cmap_lookup(3, 10, ch as u32)) {
                    return Some(g);
                }
            }
            if let Some(&g) = s.post.get(name) {
                return Some(g);
            }
            if let Some(mac) = BaseEncoding::MacRoman.code(name) {
                if let Some(g) = s.cmap_lookup(1, 0, mac as u32) {
                    return Some(g);
                }
            }
            None
        };
        let by_code = || -> Option<u16> {
            for off in [0u32, 0xF000, 0xF100, 0xF200] {
                if let Some(g) = s.cmap_lookup(3, 0, c + off) {
                    return Some(g);
                }
            }
            s.cmap_lookup(1, 0, c)
                .or_else(|| s.cmap_lookup(3, 1, c))
                .or_else(|| s.cmap_lookup(3, 1, c + 0xF000))
        };
        let cff_builtin = || {
            builtin
                .as_ref()
                .and_then(|e| e.name(code))
                .and_then(|n| s.cff.as_ref()?.glyph_by_name(n))
        };
        let names_first = kind != FontKind::TrueType || has_encoding || !symbolic;
        let g = if names_first {
            by_name().or_else(by_code)
        } else {
            by_code().or_else(by_name)
        };
        g.or_else(cff_builtin)
            .or_else(|| (!s.has_cmap() && c < s.num_glyphs as u32).then_some(c as u16))
            .unwrap_or(0)
    }

    fn load_composite(doc: &Document, dict: &Dict, opts: &LoadOptions, provider: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<PdfFont> {
        let mut warnings = Vec::new();
        let desc_font = dict
            .get(b"DescendantFonts")
            .map(|o| doc.resolve(o))
            .and_then(|o| match o {
                Object::Array(a) => a.first().map(|o| doc.resolve(o)),
                o => Some(o),
            })
            .and_then(Object::as_dict);
        let Some(cid_font) = desc_font else {
            return Err(Error::Malformed("the Type 0 font has no descendant font"));
        };
        let sub = cid_font.get_name(b"Subtype").unwrap_or(b"");
        if sub == b"Type0" {
            return Err(Error::Malformed("the Type 0 font's descendant is itself a Type 0 font"));
        }
        let kind = if sub == b"CIDFontType2" {
            FontKind::CidType2
        } else {
            FontKind::CidType0
        };
        let mut raw_name = Self::base_name(doc, dict);
        if raw_name.is_empty() {
            raw_name = Self::base_name(doc, cid_font);
        }
        // "Name-Encoding" for predefined CMaps: keep the font part.
        let enc_name = dict.get(b"Encoding").map(|o| doc.resolve(o)).and_then(Object::as_name).map(lossy);
        if let Some(e) = &enc_name {
            if let Some(stripped) = raw_name.strip_suffix(&format!("-{e}")) {
                raw_name = stripped.to_string();
            }
        }
        let base_font = crate::standard14::strip_subset_tag(&raw_name).to_string();
        let desc = descriptor(doc, cid_font);
        let program = load_program(doc, desc.dict, &mut warnings);
        let embedded = !matches!(program, Program::None);
        let metrics = desc.metrics.clone();
        let class = FontClass::guess(&base_font, metrics.flags, metrics.weight, metrics.italic_angle);
        let cmap = match load_cmap(doc, dict.get(b"Encoding"), provider, &mut warnings) {
            Some(c) => c,
            None => {
                if dict.get(b"Encoding").is_some() {
                    warnings.push("The font's CMap is not available; two-byte codes are assumed.".to_string());
                }
                CMap::identity(false)
            }
        };
        let to_unicode = load_cmap(doc, dict.get(b"ToUnicode"), provider, &mut warnings).filter(|c| c.has_unicode());
        let n = |k: &[u8]| num(doc, cid_font.get(k));
        let dw = n(b"DW").unwrap_or(1000.0);
        let widths = read_w(doc, cid_font.get(b"W"), 1);
        let dw2 = cid_font
            .get(b"DW2")
            .map(|o| doc.resolve(o))
            .and_then(Object::as_array)
            .and_then(|a| Some([doc.resolve(a.first()?).as_f64()?, doc.resolve(a.get(1)?).as_f64()?]))
            .unwrap_or([880.0, -1000.0]);
        let w2 = read_w(doc, cid_font.get(b"W2"), 3);
        let cid_to_gid = match cid_font.get(b"CIDToGIDMap").map(|o| doc.resolve(o)) {
            Some(Object::Stream(s)) => match doc.decode_stream(s) {
                Ok(d) => CidToGid::Map(d.chunks_exact(2).take(65_536).map(|c| u16::from_be_bytes([c[0], c[1]])).collect()),
                Err(e) => {
                    warnings.push(format!("The CIDToGIDMap could not be read: {e}"));
                    CidToGid::Identity
                }
            },
            _ => CidToGid::Identity,
        };
        let fallback = if embedded {
            None
        } else {
            Self::fallback_for(class, opts, &mut warnings)
        };
        Ok(PdfFont {
            kind,
            base_font,
            class,
            metrics,
            program,
            fallback,
            font_matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
            simple: Vec::new(),
            composite: Some(Box::new(Composite {
                cmap,
                to_unicode,
                widths: widths.into_iter().map(|(lo, hi, v)| (lo, hi, v[0])).collect(),
                dw,
                w2,
                dw2,
                cid_to_gid,
            })),
            type3: None,
            embedded,
            warnings,
        })
    }

    fn load_type3(doc: &Document, dict: &Dict, provider: &dyn Fn(&str) -> Option<Vec<u8>>) -> PdfFont {
        let mut warnings = Vec::new();
        let base_font = Self::base_name(doc, dict);
        let desc = descriptor(doc, dict);
        let metrics = desc.metrics.clone();
        let class = FontClass::guess(&base_font, metrics.flags, metrics.weight, metrics.italic_angle);
        let font_matrix = dict
            .get(b"FontMatrix")
            .map(|o| doc.resolve(o))
            .and_then(Object::as_array)
            .and_then(|a| finite_matrix(&a.iter().filter_map(|o| doc.resolve(o).as_f64()).collect::<Vec<_>>()))
            .filter(|m| m[0] * m[3] - m[1] * m[2] != 0.0)
            .unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
        let mut encoding = Encoding::empty();
        if let Some(e) = doc.resolve_dict(dict.get(b"Encoding")) {
            if let Some(b) = e.get_name(b"BaseEncoding").and_then(BaseEncoding::from_pdf_name) {
                encoding = Encoding::base(b);
            }
            if let Some(d) = e.get(b"Differences").map(|o| doc.resolve(o)).and_then(Object::as_array) {
                encoding.apply_differences(d);
            }
        }
        let to_unicode = load_cmap(doc, dict.get(b"ToUnicode"), provider, &mut warnings).filter(|c| c.has_unicode());
        let mut procs = Vec::new();
        let mut proc_index: HashMap<Vec<u8>, u16> = HashMap::new();
        if let Some(cp) = doc.resolve_dict(dict.get(b"CharProcs")) {
            for (k, v) in cp.iter().take(MAX_CHARPROCS) {
                if let Some(s) = doc.resolve(v).as_stream() {
                    match doc.decode_stream(s) {
                        Ok(d) => {
                            proc_index.insert(k.0.clone(), procs.len() as u16);
                            procs.push(d);
                        }
                        Err(e) => warnings.push(format!("A Type 3 glyph could not be read: {e}")),
                    }
                }
            }
        }
        let resources = dict
            .get(b"Resources")
            .map(|o| doc.resolve(o).clone())
            .filter(|o| o.as_dict().is_some());
        let first = num(doc, dict.get(b"FirstChar")).unwrap_or(0.0);
        let widths: Vec<f64> = dict
            .get(b"Widths")
            .map(|o| doc.resolve(o))
            .and_then(Object::as_array)
            .map(|a| a.iter().take(MAX_WIDTHS).map(|o| doc.resolve(o).as_f64().unwrap_or(0.0)).collect())
            .unwrap_or_default();
        let mut simple = Vec::with_capacity(256);
        for code in 0..=255u8 {
            let name = encoding.name(code);
            let source = name
                .and_then(|n| proc_index.get(n.as_bytes()))
                .map_or(GlyphSource::Missing, |&i| GlyphSource::Type3(i));
            let text = to_unicode
                .as_ref()
                .and_then(|t| t.unicode(code as u32, 1))
                .or_else(|| name.and_then(|n| name_to_unicode(n, false)))
                .unwrap_or_default();
            let i = code as f64 - first;
            let w = if i >= 0.0 {
                widths.get(i as usize).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let width = w * font_matrix[0];
            simple.push(SimpleEntry {
                source,
                text: clean(text),
                width: if width.is_finite() { width } else { 0.0 },
            });
        }
        PdfFont {
            kind: FontKind::Type3,
            base_font,
            class,
            metrics,
            program: Program::None,
            fallback: None,
            font_matrix,
            simple,
            composite: None,
            type3: Some(Type3Data { procs, resources }),
            embedded: true,
            warnings,
        }
    }

    /// The font dictionary's type.
    pub fn kind(&self) -> FontKind {
        self.kind
    }

    /// The embedded program's format.
    pub fn program_kind(&self) -> ProgramKind {
        match &self.program {
            Program::None => ProgramKind::None,
            Program::Type1(_) => ProgramKind::Type1,
            Program::Sfnt(s) => s.kind,
        }
    }

    /// The `/BaseFont` name without its subset tag.
    pub fn base_font(&self) -> &str {
        &self.base_font
    }

    /// The font's family, weight and slant (from the name and descriptor).
    pub fn class(&self) -> FontClass {
        self.class
    }

    /// True for vertical writing (a `-V` CMap).
    pub fn is_vertical(&self) -> bool {
        self.composite.as_ref().is_some_and(|c| c.cmap.is_vertical())
    }

    /// True when the font has a usable embedded program (Type 3 fonts count
    /// as embedded).
    pub fn is_embedded(&self) -> bool {
        self.embedded
    }

    /// True when glyphs are drawn from a fallback program.
    pub fn uses_fallback(&self) -> bool {
        self.fallback.is_some()
    }

    /// Descriptor values.
    pub fn metrics(&self) -> &FontMetrics {
        &self.metrics
    }

    /// The font matrix (glyph space to text space): the Type 3
    /// `/FontMatrix`, else 1/1000 scaling.
    pub fn font_matrix(&self) -> [f64; 6] {
        self.font_matrix
    }

    /// Problems met while loading (the font still works without the part
    /// concerned).
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The glyphs a string shows, in order.
    pub fn glyphs<'f, 'b>(&'f self, bytes: &'b [u8]) -> Glyphs<'f, 'b> {
        Glyphs { font: self, bytes, pos: 0 }
    }

    fn composite_glyph<'f>(&'f self, c: &'f Composite, code: u32, len: usize) -> Glyph<'f> {
        let cid = c.cmap.cid(code, len).or_else(|| c.cmap.notdef_cid(code, len)).unwrap_or(0);
        let source = self.cid_source(c, cid, code, len);
        let mut text = c.to_unicode.as_ref().and_then(|t| t.unicode(code, len));
        if text.is_none() && c.cmap.codes_are_unicode() {
            text = c.cmap.unicode(code, len);
        }
        if text.is_none() {
            if let (Program::Sfnt(s), GlyphSource::Program(g)) = (&self.program, source) {
                text = s.reverse.get(g as usize).copied().flatten().map(String::from);
                if text.is_none() {
                    text = s
                        .cff
                        .as_ref()
                        .and_then(|cff| cff.glyph_name(g))
                        .and_then(|n| name_to_unicode(n, false));
                }
            }
        }
        let width = Self::lookup(&c.widths, cid).unwrap_or(c.dw) / 1000.0;
        let vertical = c.cmap.is_vertical().then(|| {
            let (w1, vx, vy) = match Self::lookup(&c.w2, cid) {
                Some([w1, vx, vy]) => (w1, vx, vy),
                None => (c.dw2[1], width * 1000.0 / 2.0, c.dw2[0]),
            };
            VerticalMetrics {
                advance: w1 / 1000.0,
                origin: (vx / 1000.0, vy / 1000.0),
            }
        });
        let source = match (source, &self.fallback) {
            (GlyphSource::Missing, Some(f)) => text
                .as_deref()
                .and_then(|t| t.chars().next())
                .and_then(|ch| f.glyph_for_char(ch))
                .map_or(GlyphSource::Missing, GlyphSource::Fallback),
            (s, _) => s,
        };
        Glyph {
            code,
            code_len: len as u8,
            cid,
            text: Cow::Owned(clean(text.unwrap_or_default())),
            source,
            width: if width.is_finite() { width } else { 0.0 },
            vertical,
            is_space: len == 1 && code == 32,
        }
    }

    fn lookup<T: Copy>(list: &[(u32, u32, T)], cid: u32) -> Option<T> {
        let i = list.partition_point(|e| e.0 <= cid).checked_sub(1)?;
        list.get(i).filter(|e| e.1 >= cid).map(|e| e.2)
    }

    fn cid_source(&self, c: &Composite, cid: u32, code: u32, len: usize) -> GlyphSource {
        match &self.program {
            Program::None => GlyphSource::Missing,
            Program::Type1(t) => {
                // A CID-keyed Type 1 program is not supported; a name-keyed
                // one is indexed by CID.
                if (cid as usize) < t.glyph_count() {
                    GlyphSource::Program(cid as u16)
                } else {
                    GlyphSource::Program(t.notdef() as u16)
                }
            }
            Program::Sfnt(s) => {
                let gid = if c.cmap.is_approximate() && c.cmap.codes_are_unicode() {
                    // Without the CMap file the CID is unknown: find the
                    // character in the program's own cmap.
                    c.cmap
                        .unicode(code, len)
                        .and_then(|t| t.chars().next())
                        .and_then(|ch| s.glyph_for_char(ch))
                        .unwrap_or(0)
                } else if let Some(cff) = s.cff.as_ref().filter(|c| c.is_cid()) {
                    cff.glyph_by_cid(cid).unwrap_or(0)
                } else {
                    match &c.cid_to_gid {
                        CidToGid::Identity => u16::try_from(cid).unwrap_or(0),
                        CidToGid::Map(m) => m.get(cid as usize).copied().unwrap_or(0),
                    }
                };
                GlyphSource::Program(if gid < s.num_glyphs { gid } else { 0 })
            }
        }
    }

    /// Draws a glyph through `b` in text space units (one em is 1.0 for
    /// all but Type 3 fonts; y up). Returns `false` when there is nothing
    /// to draw (missing glyphs and Type 3 glyphs, which the caller runs
    /// with [`PdfFont::type3_glyph`]). Fallback glyphs are stretched
    /// horizontally to the width the PDF gives them.
    pub fn outline(&self, g: &Glyph, b: &mut dyn OutlineBuilder) -> Result<bool> {
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        match g.source {
            GlyphSource::Missing | GlyphSource::Type3(_) => Ok(false),
            GlyphSource::Program(i) => match &self.program {
                Program::None => Ok(false),
                Program::Type1(t) => {
                    let mut tr = Transformed {
                        inner: b,
                        m: t.font_matrix(),
                    };
                    t.outline(i as usize, &mut tr)?;
                    Ok(true)
                }
                Program::Sfnt(s) => s.outline(i, b, id),
            },
            GlyphSource::Fallback(i) => {
                let Some(f) = &self.fallback else { return Ok(false) };
                let mut m = id;
                if let Some(adv) = f.advance(i).filter(|a| *a > 0.0) {
                    if g.width > 0.0 && !self.is_vertical() {
                        m[0] = (g.width / adv).clamp(0.25, 4.0);
                    }
                }
                f.outline(i, b, m)
            }
        }
    }

    /// The glyph procedure of a Type 3 glyph.
    pub fn type3_glyph(&self, g: &Glyph) -> Option<Type3Glyph<'_>> {
        let GlyphSource::Type3(i) = g.source else { return None };
        let t3 = self.type3.as_ref()?;
        Some(Type3Glyph {
            content: t3.procs.get(i as usize)?,
            matrix: self.font_matrix,
            resources: t3.resources.as_ref(),
        })
    }
}

/// Reads `/W` (`n` = 1) or `/W2` (`n` = 3) into sorted CID ranges.
fn read_w(doc: &Document, o: Option<&Object>, n: usize) -> Vec<(u32, u32, [f64; 3])> {
    let Some(a) = o.map(|o| doc.resolve(o)).and_then(Object::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<(u32, u32, [f64; 3])> = Vec::new();
    let cid_of = |o: &Object| {
        doc.resolve(o)
            .as_f64()
            .filter(|v| *v >= 0.0 && *v <= u32::MAX as f64)
            .map(|v| v as u32)
    };
    let mut i = 0;
    while i < a.len() && out.len() < MAX_WIDTHS * 4 {
        let Some(first) = cid_of(&a[i]) else { break };
        match a.get(i + 1).map(|o| doc.resolve(o)) {
            Some(Object::Array(list)) => {
                let vals: Vec<f64> = list.iter().map(|o| doc.resolve(o).as_f64().unwrap_or(0.0)).collect();
                for (k, chunk) in vals.chunks_exact(n).enumerate().take(MAX_WIDTHS) {
                    let cid = first.saturating_add(k as u32);
                    let mut v = [0.0; 3];
                    v[..n].copy_from_slice(chunk);
                    out.push((cid, cid, v));
                }
                i += 2;
            }
            Some(_) => {
                let Some(last) = a.get(i + 1).and_then(cid_of) else { break };
                let mut v = [0.0; 3];
                for (k, slot) in v.iter_mut().enumerate().take(n) {
                    *slot = a.get(i + 2 + k).map(|o| doc.resolve(o)).and_then(Object::as_f64).unwrap_or(0.0);
                }
                if last >= first {
                    out.push((first, last, v));
                }
                i += 2 + n;
            }
            None => break,
        }
    }
    // Earlier entries win where ranges overlap: keep them after a stable sort
    // and drop later overlaps.
    out.sort_by_key(|e| e.0);
    let mut clean: Vec<(u32, u32, [f64; 3])> = Vec::with_capacity(out.len());
    for e in out {
        match clean.last().map(|p| p.1) {
            Some(prev_hi) if e.0 <= prev_hi => {
                if e.1 > prev_hi {
                    clean.push((prev_hi + 1, e.1, e.2));
                }
            }
            _ => clean.push(e),
        }
    }
    clean
}

/// Iterator over the glyphs of a string; see [`PdfFont::glyphs`].
#[derive(Debug, Clone)]
pub struct Glyphs<'f, 'b> {
    font: &'f PdfFont,
    bytes: &'b [u8],
    pos: usize,
}

impl<'f> Iterator for Glyphs<'f, '_> {
    type Item = Glyph<'f>;

    fn next(&mut self) -> Option<Glyph<'f>> {
        let font = self.font;
        if let Some(c) = &font.composite {
            let (code, len) = c.cmap.next_code(self.bytes, self.pos);
            if len == 0 {
                return None;
            }
            self.pos += len;
            return Some(font.composite_glyph(c, code, len));
        }
        let &b = self.bytes.get(self.pos)?;
        self.pos += 1;
        let e = font.simple.get(b as usize)?;
        Some(Glyph {
            code: b as u32,
            code_len: 1,
            cid: b as u32,
            text: Cow::Borrowed(&e.text),
            source: e.source,
            width: e.width,
            vertical: None,
            is_space: b == 32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_can_be_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<PdfFont>();
        shared::<LoadOptions>();
    }

    #[test]
    fn fallback_choice() {
        let mut f = Fallbacks::new();
        assert!(f.get(FontClass::new(Family::Sans, false, false)).is_none());
        f.set(FontClass::new(Family::Sans, false, false), vec![1]);
        f.set(FontClass::new(Family::Serif, true, false), vec![2]);
        f.set(FontClass::new(Family::Serif, false, false), vec![3]);
        let pick = |f: &Fallbacks, c| f.get(c).map(|b| b[0]);
        assert_eq!(pick(&f, FontClass::new(Family::Serif, true, true)), Some(2));
        assert_eq!(pick(&f, FontClass::new(Family::Serif, false, true)), Some(3));
        assert_eq!(pick(&f, FontClass::new(Family::Mono, false, false)), Some(1));
        assert_eq!(pick(&f, FontClass::new(Family::Symbol, false, false)), Some(1));
        f.set(FontClass::new(Family::Sans, false, false), vec![9]);
        assert_eq!(pick(&f, FontClass::new(Family::Sans, false, false)), Some(9));
    }

    #[test]
    fn w_arrays() {
        let doc = Document::new();
        let w = Object::Array(vec![
            Object::Int(1),
            Object::Array(vec![Object::Int(500), Object::Int(600)]),
            Object::Int(10),
            Object::Int(20),
            Object::Int(700),
            Object::Int(2),
            Object::Int(2),
            Object::Int(999), // overlaps the first entry: ignored
            Object::name("junk"),
        ]);
        let r = read_w(&doc, Some(&w), 1);
        let get = |cid| PdfFont::lookup(&r, cid).map(|v| v[0]);
        assert_eq!(get(1), Some(500.0));
        assert_eq!(get(2), Some(600.0));
        assert_eq!(get(15), Some(700.0));
        assert_eq!(get(21), None);
        assert_eq!(get(0), None);
    }
}
