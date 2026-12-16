//! Finding the fallback fonts pages need without drawing them.
//!
//! The scan reads content streams the way the interpreter does, but keeps
//! only what decides which fonts show text: the font and render mode (saved
//! by `q`, restored by `Q`), and optional content. It follows the same
//! streams the renderer runs: Form XObjects, Type 3 glyph procedures, tiling
//! pattern cells, soft-mask groups and annotation appearances.
//!
//! Fonts count only when a text-showing operator uses them, not when they
//! are merely listed in resources: resource dictionaries are often shared by
//! every page and list fonts a page never uses, and the content has to be
//! parsed anyway to follow forms. Parsing is far cheaper than drawing, and
//! each stream is read once per state it is entered with.

use std::collections::{BTreeSet, HashMap, HashSet};

use tools_pdf::content::{self, Operation};
use tools_pdf::{Dict, Document, Object, Stream};
use tools_pdf_font::{FontClass, FontKind, LoadOptions, PdfFont};

use crate::annot::{normal_appearance, page_annots};
use crate::error::{Error, Result};
use crate::render::{OptionalContent, MAX_DEPTH, MAX_SAVES};
use crate::util::{num, obj_key};
use crate::{page_resources, RenderOptions};

/// Most glyph procedures read per Type 3 font (as `tools-pdf-font` keeps).
const MAX_CHARPROCS: usize = 4096;

/// The part of the graphics state that decides whether text needs a font.
#[derive(Clone, Copy, Default)]
struct Text<'a> {
    /// The font resource entry chosen by `Tf` (or `gs`).
    font: Option<&'a Object>,
    mode: u8,
}

/// What a font needs to show text.
#[derive(Clone, Copy)]
enum Need<'a> {
    /// Nothing more: an embedded program, or a font that cannot be loaded
    /// at all (a fallback would not help).
    Nothing,
    /// A fallback program of this class.
    Fallback(FontClass),
    /// A Type 3 font: its glyph procedures may use other fonts.
    Type3(&'a Dict),
}

struct Scan<'a> {
    doc: &'a Document,
    annotations: bool,
    max_ops: usize,
    ops: usize,
    depth: u32,
    oc: OptionalContent,
    load: LoadOptions,
    fonts: HashMap<usize, Need<'a>>,
    found: BTreeSet<FontClass>,
    /// Streams already read, by (stream, resources, font, render mode).
    done: HashSet<(usize, usize, usize, u8)>,
    /// Type 3 fonts whose glyph procedures were read, by (font, resources).
    type3_done: HashSet<(usize, usize)>,
    /// Streams being read (cycle guard).
    active: Vec<usize>,
}

/// The classes of the fonts that are not embedded and would show text on
/// the given pages (all pages when `pages` is `None`), sorted, without
/// repeats, found without drawing anything.
///
/// A font counts when a text-showing operator uses it, on the page or in a
/// Form XObject (at any depth), a Type 3 glyph procedure, a tiling pattern
/// cell, a soft-mask group, or an annotation appearance when
/// [`RenderOptions::annotations`] is on. Invisible text (render mode 3, as
/// in the text layer of a scan), text in optional content that is off and
/// empty strings need no fallback; text used as a clipping path does. Fonts
/// listed in resources but never chosen do not count.
///
/// The answer does not depend on [`RenderOptions::fonts`]: it lists every
/// class that needs a fallback, whether or not one is set, so a caller can
/// fetch exactly those programs and pass them in. Embedded programs are
/// read to check that they load, as the renderer would. A class here that
/// gets a program is drawn; see [`crate::Renderer::missing_fallbacks`] for
/// what a render actually dropped.
///
/// Fails when a page cannot be read (an index past the end, for example)
/// or when a page needs more than [`RenderOptions::max_operations`]
/// operators, the limit a render of it would hit. Nesting is cut at the
/// renderer's depth, and a form that draws itself is read once.
pub fn fallbacks_needed(doc: &Document, pages: Option<&[usize]>, opts: &RenderOptions) -> Result<Vec<FontClass>> {
    let all: Vec<usize>;
    let pages = match pages {
        Some(p) => p,
        None => {
            all = (0..doc.page_count()?).collect();
            &all
        }
    };
    let mut scan = Scan {
        doc,
        annotations: opts.annotations,
        max_ops: opts.max_operations,
        ops: 0,
        depth: 0,
        oc: OptionalContent::read(doc),
        // No fallbacks: the class is all the scan needs, and parsing a
        // fallback program for every font would be wasted.
        load: LoadOptions {
            fallbacks: Default::default(),
            cmap_provider: opts.fonts.cmap_provider.clone(),
        },
        fonts: HashMap::new(),
        found: BTreeSet::new(),
        done: HashSet::new(),
        type3_done: HashSet::new(),
        active: Vec::new(),
    };
    for &i in pages {
        scan.page(i)?;
    }
    Ok(scan.found.into_iter().collect())
}

fn dict_key(d: Option<&Dict>) -> usize {
    d.map_or(0, |d| d as *const Dict as usize)
}

impl<'a> Scan<'a> {
    fn page(&mut self, i: usize) -> Result<()> {
        let doc = self.doc;
        let page = doc.page_dict(i)?;
        self.ops = 0;
        let res = page_resources(doc, page);
        // Unreadable content draws nothing, as in the renderer.
        if let Ok(data) = doc.page_content(i) {
            if let Ok(ops) = content::parse(&data) {
                self.run(&ops, res, Text::default())?;
            }
        }
        if self.annotations {
            for entry in page_annots(doc, page) {
                self.tick()?;
                if let Some((ap_entry, stream, _)) = normal_appearance(doc, &self.oc, entry) {
                    let own = doc.resolve_dict(stream.dict.get(b"Resources"));
                    self.stream(stream, obj_key(doc, ap_entry), own, Text::default())?;
                }
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<()> {
        self.ops += 1;
        if self.ops > self.max_ops {
            return Err(Error::TooComplex { limit: self.max_ops });
        }
        Ok(())
    }

    /// Reads a content stream entered with `text`, unless it was read with
    /// the same resources and state before, or is being read already.
    fn stream(&mut self, s: &'a Stream, key: usize, res: Option<&'a Dict>, text: Text<'a>) -> Result<()> {
        if self.depth >= MAX_DEPTH || self.active.contains(&key) {
            return Ok(());
        }
        let font = text.font.map_or(0, |f| obj_key(self.doc, f));
        if !self.done.insert((key, dict_key(res), font, text.mode)) {
            return Ok(());
        }
        let Ok(data) = self.doc.decode_stream(s) else { return Ok(()) };
        let Ok(ops) = content::parse(&data) else { return Ok(()) };
        self.active.push(key);
        self.depth += 1;
        let r = self.run(&ops, res, text);
        self.depth -= 1;
        self.active.pop();
        r
    }

    fn run(&mut self, ops: &[Operation], res: Option<&'a Dict>, mut text: Text<'a>) -> Result<()> {
        let doc = self.doc;
        let mut saved: Vec<Text<'a>> = Vec::new();
        let mut marked: Vec<bool> = Vec::new();
        let mut hidden = 0usize;
        let lookup =
            |cat: &[u8], name: &[u8]| -> Option<&'a Object> { res.and_then(|r| doc.resolve_dict(r.get(cat))).and_then(|d| d.get(name)) };
        for op in ops {
            self.tick()?;
            let o = &op.operands[..];
            let name = o.first().and_then(Object::as_name);
            match op.operator.as_slice() {
                b"q" => {
                    if saved.len() < MAX_SAVES {
                        saved.push(text);
                    }
                }
                b"Q" => {
                    if let Some(t) = saved.pop() {
                        text = t;
                    }
                }
                b"Tf" => {
                    if let Some(n) = name {
                        text.font = lookup(b"Font", n);
                    }
                }
                b"Tr" => text.mode = num(o, 0).map_or(0, |v| v.clamp(0.0, 7.0) as u8),
                b"Tj" | b"'" | b"\"" => {
                    if o.last().and_then(Object::as_str_bytes).is_some_and(|s| !s.is_empty()) {
                        self.show(text, res, hidden == 0)?;
                    }
                }
                b"TJ" => {
                    let shows = o
                        .first()
                        .and_then(Object::as_array)
                        .is_some_and(|a| a.iter().any(|e| matches!(e, Object::String(s) if !s.bytes.is_empty())));
                    if shows {
                        self.show(text, res, hidden == 0)?;
                    }
                }
                b"gs" => {
                    if let Some(d) = name.and_then(|n| doc.resolve_dict(lookup(b"ExtGState", n))) {
                        self.ext_gstate(d, &mut text)?;
                    }
                }
                b"Do" => {
                    if let (0, Some(entry)) = (hidden, name.and_then(|n| lookup(b"XObject", n))) {
                        self.xobject(entry, res, text)?;
                    }
                }
                b"scn" | b"SCN" => {
                    // A pattern chosen as a colour; its cell is read even if
                    // nothing is painted with it.
                    if let Some(entry) = o.last().and_then(Object::as_name).and_then(|n| lookup(b"Pattern", n)) {
                        self.pattern(entry)?;
                    }
                }
                b"BMC" | b"BDC" => {
                    if marked.len() < 1024 {
                        let hide = op.operator == b"BDC" && name == Some(b"OC") && !self.oc_visible(o.get(1), res);
                        marked.push(hide);
                        hidden += hide as usize;
                    }
                }
                b"EMC" => hidden -= marked.pop().unwrap_or(false) as usize,
                _ => {}
            }
        }
        Ok(())
    }

    fn oc_visible(&self, o: Option<&Object>, res: Option<&'a Dict>) -> bool {
        let doc = self.doc;
        let entry = match o {
            Some(Object::Name(n)) => res
                .and_then(|r| doc.resolve_dict(r.get(b"Properties")))
                .and_then(|p| p.get(n.as_bytes())),
            other => other,
        };
        entry.is_none_or(|e| self.oc.visible(doc, e))
    }

    /// A string shown with `text` (§9.3.6): what the renderer would need.
    fn show(&mut self, text: Text<'a>, res: Option<&'a Dict>, visible: bool) -> Result<()> {
        let Some(entry) = text.font else { return Ok(()) };
        let draws = visible && text.mode != 3 && text.mode != 7;
        let clips = text.mode >= 4;
        match self.font(entry) {
            Need::Fallback(class) if draws || clips => {
                self.found.insert(class);
            }
            Need::Type3(d) if draws => self.type3(d, obj_key(self.doc, entry), res)?,
            _ => {}
        }
        Ok(())
    }

    fn font(&mut self, entry: &'a Object) -> Need<'a> {
        let doc = self.doc;
        let key = obj_key(doc, entry);
        if let Some(n) = self.fonts.get(&key) {
            return *n;
        }
        let need = match PdfFont::load(doc, entry, &self.load) {
            Ok(f) if f.kind() == FontKind::Type3 => doc.resolve_dict(Some(entry)).map_or(Need::Nothing, Need::Type3),
            Ok(f) if !f.is_embedded() => Need::Fallback(f.class()),
            _ => Need::Nothing,
        };
        self.fonts.insert(key, need);
        need
    }

    /// Reads every glyph procedure of a Type 3 font, with the font's own
    /// resources or else those of the stream that shows it.
    fn type3(&mut self, font: &'a Dict, key: usize, res: Option<&'a Dict>) -> Result<()> {
        let doc = self.doc;
        let res = doc.resolve_dict(font.get(b"Resources")).or(res);
        if !self.type3_done.insert((key, dict_key(res))) {
            return Ok(());
        }
        let Some(procs) = doc.resolve_dict(font.get(b"CharProcs")) else {
            return Ok(());
        };
        for (_, p) in procs.iter().take(MAX_CHARPROCS) {
            self.tick()?;
            if let Some(s) = doc.resolve(p).as_stream() {
                self.stream(s, obj_key(doc, p), res, Text::default())?;
            }
        }
        Ok(())
    }

    /// `gs`: a font (§8.4.5) and a soft mask, whose group runs in a fresh
    /// state with its own resources.
    fn ext_gstate(&mut self, d: &'a Dict, text: &mut Text<'a>) -> Result<()> {
        let doc = self.doc;
        if let Some(f) = d.get(b"Font").map(|o| doc.resolve(o)).and_then(Object::as_array) {
            if let (Some(fo), Some(_)) = (f.first(), f.get(1).map(|s| doc.resolve(s)).and_then(Object::as_f64)) {
                text.font = Some(fo);
            }
        }
        if let Some(smd) = doc.resolve_dict(d.get(b"SMask")) {
            if let Some(g) = smd.get(b"G") {
                if let Some(s) = doc.resolve(g).as_stream() {
                    let own = doc.resolve_dict(s.dict.get(b"Resources"));
                    self.stream(s, obj_key(doc, g), own, Text::default())?;
                }
            }
        }
        Ok(())
    }

    /// `Do`: a Form XObject inherits the state and, without resources of
    /// its own, the caller's resources.
    fn xobject(&mut self, entry: &'a Object, res: Option<&'a Dict>, text: Text<'a>) -> Result<()> {
        let doc = self.doc;
        let Some(s) = doc.resolve(entry).as_stream() else { return Ok(()) };
        if s.dict.get(b"OC").is_some_and(|oc| !self.oc.visible(doc, oc)) {
            return Ok(());
        }
        if s.dict.get(b"Subtype").map(|t| doc.resolve(t)).and_then(Object::as_name) != Some(b"Form") {
            return Ok(());
        }
        let own = doc.resolve_dict(s.dict.get(b"Resources")).or(res);
        self.stream(s, obj_key(doc, entry), own, text)
    }

    /// A tiling pattern's cell runs in a fresh state with its own
    /// resources; shading patterns hold no text.
    fn pattern(&mut self, entry: &'a Object) -> Result<()> {
        let doc = self.doc;
        let Some(s) = doc.resolve(entry).as_stream() else { return Ok(()) };
        if s.dict.get(b"PatternType").map(|t| doc.resolve(t)).and_then(Object::as_int) != Some(1) {
            return Ok(());
        }
        let own = doc.resolve_dict(s.dict.get(b"Resources"));
        self.stream(s, obj_key(doc, entry), own, Text::default())
    }
}
