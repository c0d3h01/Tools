//! Text extraction (ISO 32000-1 §9.4, §14.9.4): runs a page's content and
//! its Form XObjects and groups the shown glyphs into text items.

use std::collections::HashMap;
use std::sync::Arc;

use tools_pdf::{content, Dict, Document, ObjRef, Object};

use crate::error::Result;
use crate::font::{LoadOptions, PdfFont};
use crate::util::{concat, finite6, invert};

const ID: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Limits and font options for extraction.
#[derive(Debug, Clone)]
pub struct ExtractOptions {
    /// How fonts are loaded (fallbacks are not needed for text).
    pub load: LoadOptions,
    /// Most glyphs read per page; extraction stops there with a warning.
    pub max_glyphs: usize,
    /// Most Form XObject invocations per page.
    pub max_forms: usize,
    /// Deepest Form XObject nesting.
    pub max_depth: usize,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        ExtractOptions {
            load: LoadOptions::default(),
            max_glyphs: 2_000_000,
            max_forms: 4_096,
            max_depth: 16,
        }
    }
}

/// The writing direction of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left (the text is in logical order).
    Rtl,
    /// Top to bottom (vertical writing).
    Ttb,
}

impl Direction {
    /// `ltr`, `rtl` or `ttb`.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Ltr => "ltr",
            Direction::Rtl => "rtl",
            Direction::Ttb => "ttb",
        }
    }
}

/// A run of text in one font along one baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    /// The text.
    pub text: String,
    /// The text rendering matrix at the item's start, in page user space:
    /// `(e, f)` is the origin, `hypot(c, d)` the font size.
    pub transform: [f64; 6],
    /// Length along the baseline in user space units.
    pub width: f64,
    /// Font size in user space units (for vertical items: length along the
    /// column).
    pub height: f64,
    /// The font's `/BaseFont` without its subset tag.
    pub font_name: String,
    /// A generic CSS family: `serif`, `sans-serif` or `monospace`.
    pub family: String,
    /// The font is bold.
    pub bold: bool,
    /// The font is italic.
    pub italic: bool,
    /// Writing direction.
    pub dir: Direction,
    /// The text that follows starts a new line.
    pub has_eol: bool,
}

/// The text items of a page, in content order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextContent {
    /// The items.
    pub items: Vec<TextItem>,
    /// Problems met (unreadable fonts, limits reached).
    pub warnings: Vec<String>,
}

/// A text run in display space, as the site's `pageText` returns it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// The text.
    pub text: String,
    /// Left of the run, in points from the left of the displayed page.
    pub x: f64,
    /// Baseline, in points from the top of the displayed page.
    pub y: f64,
    /// Width in points.
    pub w: f64,
    /// Font size in points.
    pub size: f64,
    /// A generic CSS family.
    pub font: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
}

/// The text of a page in display space (crop box with `/Rotate` applied,
/// origin at the top left, y down).
#[derive(Debug, Clone, PartialEq)]
pub struct PageText {
    /// Displayed width in points.
    pub width: f64,
    /// Displayed height in points.
    pub height: f64,
    /// Runs in content order.
    pub runs: Vec<TextRun>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Ref(ObjRef),
    Ptr(usize),
}

/// Extracts text from the pages of one document, caching fonts.
pub struct TextExtractor<'d> {
    doc: &'d Document,
    opts: ExtractOptions,
    fonts: HashMap<Key, Option<Arc<PdfFont>>>,
}

#[derive(Clone)]
struct GState {
    ctm: [f64; 6],
    font: Option<Arc<PdfFont>>,
    size: f64,
    char_space: f64,
    word_space: f64,
    hscale: f64,
    leading: f64,
    rise: f64,
}

struct Span {
    actual: Option<String>,
    used: bool,
}

struct Open {
    font: Arc<PdfFont>,
    m: [f64; 6],
    inv: [f64; 6],
    text: String,
    end: f64,
    vertical: bool,
}

struct Run {
    items: Vec<TextItem>,
    warnings: Vec<String>,
    open: Option<Open>,
    glyphs: usize,
    forms: usize,
    stack: Vec<Key>,
    spans: Vec<Span>,
    stopped: bool,
}

fn nums(ops: &[Object]) -> Vec<f64> {
    ops.iter().map(|o| o.as_f64().unwrap_or(0.0)).collect()
}

fn same_shape(a: &[f64; 6], b: &[f64; 6]) -> bool {
    let scale = a[..4].iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    (0..4).all(|i| (a[i] - b[i]).abs() <= scale * 0.01)
}

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// Visual order to logical order for a mostly right-to-left item: runs of
/// left-to-right letters and digits keep their order, everything else is
/// reversed.
fn reorder_rtl(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let ltr = |c: char| c.is_alphanumeric() && !is_rtl(c);
    let mut runs: Vec<(bool, Vec<char>)> = Vec::new();
    for c in chars {
        let l = ltr(c);
        match runs.last_mut() {
            Some((k, v)) if *k == l => v.push(c),
            _ => runs.push((l, vec![c])),
        }
    }
    let mut out = String::with_capacity(s.len());
    for (l, mut v) in runs.into_iter().rev() {
        if !l {
            v.reverse();
        }
        out.extend(v);
    }
    out
}

impl Run {
    fn close(&mut self, has_eol: bool) {
        let Some(o) = self.open.take() else { return };
        if o.text.trim().is_empty() {
            return;
        }
        let text = o.text.trim_end().to_string();
        let m = o.m;
        let sx = m[0].hypot(m[1]);
        let sy = m[2].hypot(m[3]);
        let (dir, width, height) = if o.vertical {
            (crate::extract::Direction::Ttb, sx, o.end * sy)
        } else {
            let strong_rtl = text.chars().filter(|&c| is_rtl(c)).count();
            let strong_ltr = text.chars().filter(|&c| c.is_alphabetic() && !is_rtl(c)).count();
            let dir = if strong_rtl > strong_ltr { Direction::Rtl } else { Direction::Ltr };
            (dir, o.end * sx, sy)
        };
        let text = if dir == Direction::Rtl { reorder_rtl(&text) } else { text };
        let class = o.font.class();
        self.items.push(TextItem {
            text,
            transform: m,
            width: if width.is_finite() { width.max(0.0) } else { 0.0 },
            height: if height.is_finite() { height } else { 0.0 },
            font_name: o.font.base_font().to_string(),
            family: class.css_family().to_string(),
            bold: class.bold,
            italic: class.italic,
            dir,
            has_eol,
        });
    }

    /// Adds one glyph: `trm` is its text rendering matrix, `end` the user
    /// space point where its advance ends.
    fn add(&mut self, font: &Arc<PdfFont>, text: &str, trm: [f64; 6], end: (f64, f64)) {
        let vertical = font.is_vertical();
        let white = text.chars().all(char::is_whitespace);
        if let Some(o) = &mut self.open {
            let fits = Arc::ptr_eq(&o.font, font) && same_shape(&o.m, &trm);
            let [a, b, c, d, e, f] = o.inv;
            let to_item = |x: f64, y: f64| (a * x + c * y + e, b * x + d * y + f);
            let (gx, gy) = to_item(trm[4], trm[5]);
            let (along, across) = if vertical { (-gy, gx) } else { (gx, gy) };
            let gap = along - o.end;
            if !fits || across.abs() > 0.5 || !(-0.5..=1.5).contains(&gap) {
                self.close(across < -0.5);
            } else {
                let (ex, ey) = to_item(end.0, end.1);
                let new_end = if vertical { -ey } else { ex };
                if white || text.is_empty() {
                    if white && !text.is_empty() && !o.text.ends_with(char::is_whitespace) {
                        o.text.push(' ');
                    }
                } else {
                    if gap > 0.15 && !o.text.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace) {
                        o.text.push(' ');
                    }
                    o.text.push_str(text);
                }
                o.end = o.end.max(new_end);
                return;
            }
        }
        if white || text.is_empty() {
            return;
        }
        let Some(inv) = invert(&trm) else { return };
        let [a, b, c, d, e, f] = inv;
        let (ex, ey) = (a * end.0 + c * end.1 + e, b * end.0 + d * end.1 + f);
        self.open = Some(Open {
            font: font.clone(),
            m: trm,
            inv,
            text: text.to_string(),
            end: if vertical { -ey } else { ex },
            vertical,
        });
    }
}

impl<'d> TextExtractor<'d> {
    /// An extractor with default options.
    pub fn new(doc: &'d Document) -> Self {
        Self::with_options(doc, ExtractOptions::default())
    }

    /// An extractor with the given options.
    pub fn with_options(doc: &'d Document, opts: ExtractOptions) -> Self {
        TextExtractor {
            doc,
            opts,
            fonts: HashMap::new(),
        }
    }

    /// The text items of page `page` (0-based), in page user space.
    pub fn items(&mut self, page: usize) -> Result<TextContent> {
        let info = self.doc.page_info(page)?;
        let data = self.doc.page_content(page)?;
        let resources = self.doc.resolve_dict(info.resources.as_ref());
        let mut run = Run {
            items: Vec::new(),
            warnings: Vec::new(),
            open: None,
            glyphs: 0,
            forms: 0,
            stack: Vec::new(),
            spans: Vec::new(),
            stopped: false,
        };
        self.run(&data, resources, ID, 0, &mut run);
        run.close(false);
        Ok(TextContent {
            items: run.items,
            warnings: run.warnings,
        })
    }

    /// The text of page `page` as display-space runs (see [`PageText`]).
    pub fn page_text(&mut self, page: usize) -> Result<PageText> {
        let info = self.doc.page_info(page)?;
        let (width, height) = info.display_size();
        let content = self.items(page)?;
        let to_display = invert(&info.display_matrix().0).unwrap_or(ID);
        let runs = content
            .items
            .into_iter()
            .map(|it| {
                let [a, b, c, d, e, f] = it.transform;
                let (x, y) = (
                    to_display[0] * e + to_display[2] * f + to_display[4],
                    to_display[1] * e + to_display[3] * f + to_display[5],
                );
                let size = Some(c.hypot(d))
                    .filter(|s| *s > 0.0)
                    .or(Some(a.hypot(b)).filter(|s| *s > 0.0))
                    .unwrap_or(10.0);
                TextRun {
                    text: it.text,
                    x,
                    y: height - y,
                    w: it.width,
                    size,
                    font: it.family,
                    bold: it.bold,
                    italic: it.italic,
                }
            })
            .collect();
        Ok(PageText { width, height, runs })
    }

    /// The page's text as plain lines: items on one baseline are joined
    /// with spaces, new baselines start new lines.
    pub fn plain_text(&mut self, page: usize) -> Result<String> {
        let items = self.items(page)?.items;
        let mut out = String::new();
        let mut prev: Option<&TextItem> = None;
        for it in &items {
            if let Some(p) = prev {
                let size = p.transform[2].hypot(p.transform[3]).max(1e-6);
                let new_line = p.has_eol || {
                    // Distance across the previous item's baseline.
                    match invert(&p.transform) {
                        Some(inv) => {
                            let y = inv[1] * it.transform[4] + inv[3] * it.transform[5] + inv[5];
                            y.abs() > 0.5
                        }
                        None => (p.transform[5] - it.transform[5]).abs() > size * 0.5,
                    }
                };
                if new_line {
                    out.push('\n');
                } else if !out.ends_with(char::is_whitespace) && !it.text.starts_with(char::is_whitespace) {
                    out.push(' ');
                }
            }
            out.push_str(&it.text);
            prev = Some(it);
        }
        if !out.is_empty() {
            out.push('\n');
        }
        Ok(out)
    }

    fn font(&mut self, resources: Option<&Dict>, name: &[u8], run: &mut Run) -> Option<Arc<PdfFont>> {
        let fonts = self.doc.resolve_dict(resources?.get(b"Font"))?;
        let entry = fonts.get(name)?;
        self.load_font(entry, run)
    }

    fn load_font(&mut self, entry: &Object, run: &mut Run) -> Option<Arc<PdfFont>> {
        let key = match entry {
            Object::Ref(r) => Key::Ref(*r),
            o => Key::Ptr(self.doc.resolve(o) as *const Object as usize),
        };
        if let Some(f) = self.fonts.get(&key) {
            return f.clone();
        }
        let loaded = match PdfFont::load(self.doc, entry, &self.opts.load) {
            Ok(f) => {
                for w in f.warnings() {
                    run.warnings.push(format!("{}: {w}", f.base_font()));
                }
                Some(Arc::new(f))
            }
            Err(e) => {
                run.warnings.push(format!("A font could not be loaded: {e}"));
                None
            }
        };
        self.fonts.insert(key, loaded.clone());
        loaded
    }

    fn run(&mut self, data: &[u8], resources: Option<&Dict>, ctm: [f64; 6], depth: usize, run: &mut Run) {
        let ops = match content::parse(data) {
            Ok(o) => o,
            Err(e) => {
                run.warnings.push(format!("The content could not be read: {e}"));
                return;
            }
        };
        let doc = self.doc;
        let mut gs = GState {
            ctm,
            font: None,
            size: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            hscale: 1.0,
            leading: 0.0,
            rise: 0.0,
        };
        let mut saved: Vec<GState> = Vec::new();
        let mut tm = ID;
        let mut tlm = ID;
        let span_base = run.spans.len();
        for op in &ops {
            if run.stopped {
                return;
            }
            let o = &op.operands;
            let n = || nums(o);
            match op.operator.as_slice() {
                b"q" => {
                    if saved.len() < 1024 {
                        saved.push(gs.clone());
                    }
                }
                b"Q" => {
                    if let Some(g) = saved.pop() {
                        gs = g;
                    }
                }
                b"cm" => {
                    if let Some(m) = finite6(&n()) {
                        gs.ctm = concat(&m, &gs.ctm);
                    }
                }
                b"BT" => {
                    tm = ID;
                    tlm = ID;
                }
                b"Tc" => gs.char_space = n().first().copied().unwrap_or(0.0),
                b"Tw" => gs.word_space = n().first().copied().unwrap_or(0.0),
                b"Tz" => gs.hscale = n().first().copied().unwrap_or(100.0) / 100.0,
                b"TL" => gs.leading = n().first().copied().unwrap_or(0.0),
                b"Ts" => gs.rise = n().first().copied().unwrap_or(0.0),
                b"Tf" => {
                    if let (Some(name), Some(size)) = (o.first().and_then(Object::as_name), o.get(1).and_then(Object::as_f64)) {
                        gs.font = self.font(resources, name, run);
                        gs.size = size;
                    }
                }
                b"gs" => {
                    let ext = o.first().and_then(Object::as_name).and_then(|name| {
                        doc.resolve_dict(resources?.get(b"ExtGState"))
                            .and_then(|d| doc.resolve_dict(d.get(name)))
                    });
                    if let Some(f) = ext.and_then(|e| e.get(b"Font")).map(|f| doc.resolve(f)).and_then(Object::as_array) {
                        if let (Some(fo), Some(size)) = (f.first(), f.get(1).map(|s| doc.resolve(s)).and_then(Object::as_f64)) {
                            gs.font = self.load_font(fo, run);
                            gs.size = size;
                        }
                    }
                }
                b"Td" | b"TD" => {
                    let v = n();
                    let (tx, ty) = (v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0));
                    if op.operator == b"TD" {
                        gs.leading = -ty;
                    }
                    tlm = concat(&[1.0, 0.0, 0.0, 1.0, tx, ty], &tlm);
                    tm = tlm;
                }
                b"Tm" => {
                    if let Some(m) = finite6(&n()) {
                        tlm = m;
                        tm = m;
                    }
                }
                b"T*" => {
                    tlm = concat(&[1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], &tlm);
                    tm = tlm;
                }
                b"Tj" | b"'" | b"\"" => {
                    if op.operator == b"\"" {
                        let v = n();
                        gs.word_space = v.first().copied().unwrap_or(gs.word_space);
                        gs.char_space = v.get(1).copied().unwrap_or(gs.char_space);
                    }
                    if op.operator != b"Tj" {
                        tlm = concat(&[1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], &tlm);
                        tm = tlm;
                    }
                    if let Some(s) = o.last().and_then(Object::as_str_bytes) {
                        self.show(s, &gs, &mut tm, run);
                    }
                }
                b"TJ" => {
                    if let Some(a) = o.first().and_then(Object::as_array) {
                        for el in a {
                            match el {
                                Object::String(s) => self.show(&s.bytes, &gs, &mut tm, run),
                                o => {
                                    if let Some(adj) = o.as_f64() {
                                        let d = -adj / 1000.0 * gs.size;
                                        let vertical = gs.font.as_ref().is_some_and(|f| f.is_vertical());
                                        let t = if vertical {
                                            [1.0, 0.0, 0.0, 1.0, 0.0, d]
                                        } else {
                                            [1.0, 0.0, 0.0, 1.0, d * gs.hscale, 0.0]
                                        };
                                        tm = concat(&t, &tm);
                                    }
                                }
                            }
                        }
                    }
                }
                b"BDC" | b"BMC" => {
                    let props = if op.operator == b"BDC" {
                        match o.get(1) {
                            Some(Object::Dict(d)) => Some(d),
                            Some(Object::Name(nm)) => doc.resolve_dict(
                                resources
                                    .and_then(|r| doc.resolve_dict(r.get(b"Properties")))
                                    .and_then(|p| p.get(&nm.0)),
                            ),
                            Some(o) => doc.resolve(o).as_dict(),
                            None => None,
                        }
                    } else {
                        None
                    };
                    let actual = props
                        .and_then(|p| p.get(b"ActualText"))
                        .map(|a| doc.resolve(a))
                        .and_then(Object::as_str_bytes)
                        .map(tools_pdf::text::decode_text);
                    if run.spans.len() < 256 {
                        run.spans.push(Span { actual, used: false });
                    }
                }
                b"EMC" => {
                    if run.spans.len() > span_base {
                        run.spans.pop();
                    }
                }
                b"Do" => {
                    if let Some(name) = o.first().and_then(Object::as_name) {
                        self.form(resources, name, &gs, depth, run);
                    }
                }
                _ => {}
            }
        }
        run.spans.truncate(span_base);
    }

    fn form(&mut self, resources: Option<&Dict>, name: &[u8], gs: &GState, depth: usize, run: &mut Run) {
        let doc = self.doc;
        let Some(xobjects) = resources.and_then(|r| doc.resolve_dict(r.get(b"XObject"))) else {
            return;
        };
        let Some(entry) = xobjects.get(name) else { return };
        let target = doc.resolve(entry);
        let Some(stream) = target.as_stream() else { return };
        if stream.dict.get_name(b"Subtype") != Some(b"Form") {
            return;
        }
        let key = match entry {
            Object::Ref(r) => Key::Ref(*r),
            _ => Key::Ptr(target as *const Object as usize),
        };
        if run.stack.contains(&key) {
            return;
        }
        if depth + 1 > self.opts.max_depth {
            run.warnings.push("Forms nest too deeply; the innermost were skipped.".to_string());
            return;
        }
        run.forms += 1;
        if run.forms > self.opts.max_forms {
            if run.forms == self.opts.max_forms + 1 {
                run.warnings
                    .push("The page draws too many forms; the rest were skipped.".to_string());
            }
            return;
        }
        let data = match doc.decode_stream(stream) {
            Ok(d) => d,
            Err(e) => {
                run.warnings.push(format!("A form could not be read: {e}"));
                return;
            }
        };
        let m = stream
            .dict
            .get(b"Matrix")
            .map(|o| doc.resolve(o))
            .and_then(Object::as_array)
            .and_then(|a| finite6(&a.iter().filter_map(|o| doc.resolve(o).as_f64()).collect::<Vec<_>>()))
            .unwrap_or(ID);
        let res = doc.resolve_dict(stream.dict.get(b"Resources")).or(resources);
        run.stack.push(key);
        self.run(&data, res, concat(&m, &gs.ctm), depth + 1, run);
        run.stack.pop();
    }

    fn show(&mut self, bytes: &[u8], gs: &GState, tm: &mut [f64; 6], run: &mut Run) {
        let Some(font) = gs.font.clone() else { return };
        let fm = font.font_matrix();
        let type3 = font.kind() == crate::font::FontKind::Type3;
        // For Type 3 fonts, the glyph-space em (1000 units through the font
        // matrix) sets the size.
        let em = if type3 {
            [fm[0] * 1000.0, fm[1] * 1000.0, fm[2] * 1000.0, fm[3] * 1000.0, 0.0, 0.0]
        } else {
            ID
        };
        let vertical = font.is_vertical();
        for g in font.glyphs(bytes) {
            run.glyphs += 1;
            if run.glyphs > self.opts.max_glyphs {
                run.warnings
                    .push("The page shows too many glyphs; the rest were skipped.".to_string());
                run.stopped = true;
                return;
            }
            let base = concat(&[gs.size * gs.hscale, 0.0, 0.0, gs.size, 0.0, gs.rise], tm);
            let base = concat(&base, &gs.ctm);
            let trm = concat(&em, &base);
            let spacing = gs.char_space + if g.is_space { gs.word_space } else { 0.0 };
            let advance = if vertical {
                let w1 = g.vertical.map_or(-1.0, |v| v.advance);
                [1.0, 0.0, 0.0, 1.0, 0.0, w1 * gs.size + spacing]
            } else {
                [1.0, 0.0, 0.0, 1.0, (g.width * gs.size + spacing) * gs.hscale, 0.0]
            };
            *tm = concat(&advance, tm);
            let after = concat(&[gs.size * gs.hscale, 0.0, 0.0, gs.size, 0.0, gs.rise], tm);
            let after = concat(&after, &gs.ctm);
            // ActualText: the first glyph of the span carries the text, the
            // others only advance.
            let text: std::borrow::Cow<str> = match run.spans.iter_mut().rev().find(|s| s.actual.is_some()) {
                Some(span) if span.used => "".into(),
                Some(span) => {
                    span.used = true;
                    span.actual.clone().unwrap_or_default().into()
                }
                None => g.text.clone(),
            };
            run.add(&font, &text, trm, (after[4], after[5]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtl_reordering() {
        assert_eq!(reorder_rtl("םולש"), "שלום");
        assert_eq!(reorder_rtl("2024 םולש"), "שלום 2024");
        assert_eq!(reorder_rtl("abc"), "abc");
    }

    #[test]
    fn shape_comparison() {
        assert!(same_shape(&[10.0, 0.0, 0.0, 10.0, 0.0, 0.0], &[10.05, 0.0, 0.0, 10.0, 5.0, 5.0]));
        assert!(!same_shape(&[10.0, 0.0, 0.0, 10.0, 0.0, 0.0], &[12.0, 0.0, 0.0, 12.0, 0.0, 0.0]));
    }
}
