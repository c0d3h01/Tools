//! The content stream interpreter: graphics state, paths, colour, external
//! graphics states, Form XObjects, soft masks and optional content.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use tools_pdf::content::{self, Operation};
use tools_pdf::{Dict, Document, ObjRef, Object, Stream};
use tools_pdf_font::{Family, FontClass, PdfFont};
use tools_raster::{
    AxialGradient, BlendMode, Canvas, Clip, Color, Dash, FillRule, GroupOptions, IRect, LineCap, LineJoin, Mask, MaskKind, Matrix, Paint,
    Path, Point, RadialGradient, Shader, StrokeOptions,
};

use crate::color::{ColorSpace, Parser};
use crate::error::{Error, Result};
use crate::function::{Function, MAX_IO};
use crate::image::Decoded;
use crate::shading::Tile;
use crate::state::{GState, PatternRef};
use crate::util::{device_bounds, dict_bool, dict_num, matrix_obj, matrix_ops, num, num0, numbers, obj_key, rect_obj};
use crate::RenderOptions;

/// Deepest nesting of content streams (forms, patterns, Type 3 glyphs,
/// soft masks, annotation appearances).
pub(crate) const MAX_DEPTH: u32 = 28;
/// Deepest `q` nesting kept per content stream.
pub(crate) const MAX_SAVES: usize = 4096;
/// Most warnings kept per renderer.
const MAX_WARNINGS: usize = 200;
/// Most cached glyph outlines.
const MAX_GLYPHS: usize = 65_536;

/// Things kept between pages: fonts, glyph outlines and colour spaces.
#[derive(Default)]
pub(crate) struct Caches {
    pub fonts: HashMap<usize, Option<Rc<PdfFont>>>,
    pub glyphs: HashMap<(usize, u8, u16), Option<Rc<Path>>>,
    pub colorspaces: HashMap<usize, Option<Rc<ColorSpace>>>,
}

impl Caches {
    pub fn glyph_slot_available(&mut self) {
        if self.glyphs.len() >= MAX_GLYPHS {
            self.glyphs.clear();
        }
    }
}

/// A paint that owns its gradient or shader.
pub(crate) enum OwnedPaint {
    Solid(Color),
    Axial(AxialGradient),
    Radial(RadialGradient),
    Shader(Box<dyn Shader>),
}

impl OwnedPaint {
    pub fn paint(&self) -> Paint<'_> {
        match self {
            OwnedPaint::Solid(c) => Paint::Solid(*c),
            OwnedPaint::Axial(g) => Paint::Axial(g),
            OwnedPaint::Radial(g) => Paint::Radial(g),
            OwnedPaint::Shader(s) => Paint::Shader(s.as_ref()),
        }
    }
}

/// Optional content groups that are off in the default configuration.
#[derive(Default)]
pub(crate) struct OptionalContent {
    active: bool,
    base_off: bool,
    on: HashSet<ObjRef>,
    off: HashSet<ObjRef>,
}

impl OptionalContent {
    pub fn read(doc: &Document) -> OptionalContent {
        let mut oc = OptionalContent::default();
        let Ok(cat) = doc.catalog() else { return oc };
        let Some(props) = doc.resolve_dict(cat.get(b"OCProperties")) else {
            return oc;
        };
        let Some(d) = doc.resolve_dict(props.get(b"D")) else { return oc };
        oc.active = true;
        oc.base_off = d.get(b"BaseState").map(|b| doc.resolve(b)).and_then(Object::as_name) == Some(b"OFF");
        let refs = |key: &[u8]| -> HashSet<ObjRef> {
            d.get(key)
                .map(|o| doc.resolve(o))
                .and_then(Object::as_array)
                .map(|a| a.iter().filter_map(Object::as_ref).collect())
                .unwrap_or_default()
        };
        oc.on = refs(b"ON");
        oc.off = refs(b"OFF");
        oc
    }

    fn group_on(&self, r: ObjRef) -> bool {
        if self.base_off {
            self.on.contains(&r)
        } else {
            !self.off.contains(&r)
        }
    }

    /// Whether content marked with this group or membership dictionary is
    /// shown.
    pub fn visible(&self, doc: &Document, o: &Object) -> bool {
        if !self.active {
            return true;
        }
        if let Some(r) = o.as_ref() {
            let d = doc.resolve(o).as_dict();
            if d.is_none_or(|d| d.get_name(b"Type") != Some(b"OCMD")) {
                return self.group_on(r);
            }
        }
        let Some(d) = doc.resolve(o).as_dict() else { return true };
        if d.get_name(b"Type") != Some(b"OCMD") {
            return true;
        }
        let groups: Vec<ObjRef> = match d.get(b"OCGs") {
            Some(Object::Ref(r)) if doc.resolve(&Object::Ref(*r)).as_array().is_none() => vec![*r],
            Some(o) => doc
                .resolve(o)
                .as_array()
                .map(|a| a.iter().filter_map(Object::as_ref).collect())
                .unwrap_or_default(),
            None => vec![],
        };
        if groups.is_empty() {
            return true;
        }
        let on: Vec<bool> = groups.iter().map(|g| self.group_on(*g)).collect();
        match d.get(b"P").map(|p| doc.resolve(p)).and_then(Object::as_name) {
            Some(b"AllOn") => on.iter().all(|v| *v),
            Some(b"AnyOff") => on.iter().any(|v| !v),
            Some(b"AllOff") => on.iter().all(|v| !v),
            _ => on.iter().any(|v| *v),
        }
    }
}

/// Per content stream state that `q`/`Q` does not save.
pub(crate) struct Frame<'a> {
    pub resources: Option<&'a Dict>,
    /// The stream's default space (pattern space for patterns set here).
    pub base: Matrix,
    pub saved: Vec<GState<'a>>,
    pub path: Path,
    pub cur: Option<(f64, f64)>,
    pub start: (f64, f64),
    pub clip_rule: Option<FillRule>,
    pub tm: Matrix,
    pub tlm: Matrix,
    pub text_clip: Option<Path>,
    /// Colour operators are ignored (uncoloured patterns, Type 3 `d1`).
    pub locked: bool,
    /// Marked-content nesting: true where optional content hides it.
    pub marked: Vec<bool>,
    pub hidden: usize,
}

impl<'a> Frame<'a> {
    pub fn new(resources: Option<&'a Dict>, base: Matrix, locked: bool) -> Self {
        Frame {
            resources,
            base,
            saved: Vec::new(),
            path: Path::new(),
            cur: None,
            start: (0.0, 0.0),
            clip_rule: None,
            tm: Matrix::identity(),
            tlm: Matrix::identity(),
            text_clip: None,
            locked,
            marked: Vec::new(),
            hidden: 0,
        }
    }
}

/// The renderer while it draws one page.
pub(crate) struct Interp<'a> {
    pub doc: &'a Document,
    pub opts: &'a RenderOptions,
    pub cache: &'a mut Caches,
    pub warnings: &'a mut Vec<String>,
    /// Classes of fonts whose text was dropped for lack of a fallback,
    /// sorted.
    pub missing: &'a mut Vec<FontClass>,
    /// Fonts already reported as missing a fallback on this page.
    reported: HashSet<usize>,
    pub canvas: Canvas,
    pub ops: usize,
    pub depth: u32,
    /// Forms and patterns being run (cycle guard).
    pub active: Vec<usize>,
    pub images: HashMap<usize, Option<Rc<Decoded>>>,
    pub tiles: Vec<(crate::shading::TileKey, Rc<Tile>)>,
    pub type3: HashMap<(usize, u16), Rc<Vec<Operation>>>,
    /// The `/Resources` of Type 3 fonts, by font.
    pub t3_resources: HashMap<usize, Option<&'a Dict>>,
    pub oc: OptionalContent,
    pub gray: Rc<ColorSpace>,
    pub rgb: Rc<ColorSpace>,
    pub cmyk: Rc<ColorSpace>,
}

impl<'a> Interp<'a> {
    pub fn new(
        doc: &'a Document,
        opts: &'a RenderOptions,
        cache: &'a mut Caches,
        warnings: &'a mut Vec<String>,
        missing: &'a mut Vec<FontClass>,
        canvas: Canvas,
    ) -> Self {
        Interp {
            doc,
            opts,
            cache,
            warnings,
            missing,
            reported: HashSet::new(),
            canvas,
            ops: 0,
            depth: 0,
            active: Vec::new(),
            images: HashMap::new(),
            tiles: Vec::new(),
            type3: HashMap::new(),
            t3_resources: HashMap::new(),
            oc: OptionalContent::read(doc),
            gray: Rc::new(ColorSpace::Gray),
            rgb: Rc::new(ColorSpace::Rgb),
            cmyk: Rc::new(ColorSpace::Cmyk),
        }
    }

    /// Records a problem once.
    pub fn warn(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.warnings.len() < MAX_WARNINGS && !self.warnings.contains(&msg) {
            self.warnings.push(msg);
        }
    }

    /// Records that text in `font` was not drawn because the font is not
    /// embedded and has no usable fallback: its class goes in the report
    /// and one warning names the font.
    pub fn missing_fallback(&mut self, font: &Rc<PdfFont>) {
        if !self.reported.insert(Rc::as_ptr(font) as usize) {
            return;
        }
        let class = font.class();
        if let Err(i) = self.missing.binary_search(&class) {
            self.missing.insert(i, class);
        }
        let name = font.base_font();
        let what = if name.is_empty() {
            "a font without a name".to_string()
        } else {
            format!("the font {name}")
        };
        let why = if self.opts.fonts.fallbacks.get(class).is_some() {
            "its fallback font could not be read".to_string()
        } else {
            format!("no fallback was given for {}", class_words(class))
        };
        self.warn(format!("Text in {what} was not drawn because the font isn't embedded and {why}."));
    }

    /// Counts one unit of work; fails past the limit.
    pub fn tick(&mut self) -> Result<()> {
        self.ops += 1;
        if self.ops > self.opts.max_operations {
            return Err(Error::TooComplex {
                limit: self.opts.max_operations,
            });
        }
        Ok(())
    }

    /// A fresh graphics state.
    pub fn new_state(&self, ctm: Matrix, clip: Clip) -> GState<'a> {
        GState::new(ctm, clip, self.gray.clone())
    }

    /// Parses and runs a content stream.
    pub fn run_bytes(&mut self, data: &[u8], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        match content::parse(data) {
            Ok(ops) => self.run(&ops, gs, frame),
            Err(e) => {
                self.warn(format!("Some page content could not be read: {e}"));
                Ok(())
            }
        }
    }

    /// Runs operations. `gs` is the state the content starts with; it is
    /// left as the content leaves it.
    pub fn run(&mut self, ops: &[Operation], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        if self.depth >= MAX_DEPTH {
            self.warn("Content nests too deeply; the innermost part was not drawn.");
            return Ok(());
        }
        self.depth += 1;
        let r = self.run_inner(ops, gs, frame);
        self.depth -= 1;
        // Restore the state of any unbalanced q (the caller saves its own).
        while let Some(g) = frame.saved.pop() {
            *gs = g;
        }
        r
    }

    fn run_inner(&mut self, ops: &[Operation], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        for op in ops {
            self.tick()?;
            self.op(op, gs, frame)?;
        }
        Ok(())
    }

    fn op(&mut self, op: &Operation, gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        let o = &op.operands[..];
        match op.operator.as_slice() {
            // ---------------------------------------------- graphics state
            b"q" => {
                if frame.saved.len() < MAX_SAVES {
                    frame.saved.push(gs.clone());
                }
            }
            b"Q" => {
                if let Some(g) = frame.saved.pop() {
                    *gs = g;
                }
            }
            b"cm" => {
                if let Some(m) = matrix_ops(o) {
                    let ctm = m.concat(&gs.ctm);
                    if ctm.is_finite() {
                        gs.ctm = ctm;
                    }
                }
            }
            b"w" => {
                if let Some(w) = num(o, 0) {
                    gs.style.width = w.abs();
                }
            }
            b"J" => gs.style.cap = cap(num0(o, 0)),
            b"j" => gs.style.join = join(num0(o, 0)),
            b"M" => {
                if let Some(m) = num(o, 0) {
                    gs.style.miter_limit = m.max(1.0);
                }
            }
            b"d" => gs.style.dash = dash(o.first().and_then(Object::as_array).map(|a| a.as_slice()), num0(o, 1)),
            b"ri" | b"i" => {}
            b"gs" => {
                if let Some(name) = o.first().and_then(Object::as_name) {
                    self.ext_gstate(name, gs, frame)?;
                }
            }
            // ---------------------------------------------- paths
            b"m" => {
                if let (Some(x), Some(y)) = (num(o, 0), num(o, 1)) {
                    frame.path.move_to(x, y);
                    frame.cur = Some((x, y));
                    frame.start = (x, y);
                }
            }
            b"l" => {
                if let (Some(x), Some(y)) = (num(o, 0), num(o, 1)) {
                    self.ensure_current(frame, x, y);
                    frame.path.line_to(x, y);
                    frame.cur = Some((x, y));
                }
            }
            b"c" => {
                if o.len() >= 6 {
                    let v: [f64; 6] = std::array::from_fn(|k| num0(o, o.len() - 6 + k));
                    self.ensure_current(frame, v[0], v[1]);
                    frame.path.cubic_to(v[0], v[1], v[2], v[3], v[4], v[5]);
                    frame.cur = Some((v[4], v[5]));
                }
            }
            b"v" => {
                if o.len() >= 4 {
                    let v: [f64; 4] = std::array::from_fn(|k| num0(o, o.len() - 4 + k));
                    let (cx, cy) = frame.cur.unwrap_or((v[0], v[1]));
                    self.ensure_current(frame, cx, cy);
                    frame.path.cubic_to(cx, cy, v[0], v[1], v[2], v[3]);
                    frame.cur = Some((v[2], v[3]));
                }
            }
            b"y" => {
                if o.len() >= 4 {
                    let v: [f64; 4] = std::array::from_fn(|k| num0(o, o.len() - 4 + k));
                    self.ensure_current(frame, v[0], v[1]);
                    frame.path.cubic_to(v[0], v[1], v[2], v[3], v[2], v[3]);
                    frame.cur = Some((v[2], v[3]));
                }
            }
            b"h" => {
                if frame.cur.is_some() {
                    frame.path.close();
                    frame.cur = Some(frame.start);
                }
            }
            b"re" => {
                if o.len() >= 4 {
                    let v: [f64; 4] = std::array::from_fn(|k| num0(o, o.len() - 4 + k));
                    frame.path.rect(v[0], v[1], v[2], v[3]);
                    frame.cur = Some((v[0], v[1]));
                    frame.start = (v[0], v[1]);
                }
            }
            b"S" => self.paint_path(gs, frame, None, true, false)?,
            b"s" => self.paint_path(gs, frame, None, true, true)?,
            b"f" | b"F" => self.paint_path(gs, frame, Some(FillRule::NonZero), false, false)?,
            b"f*" => self.paint_path(gs, frame, Some(FillRule::EvenOdd), false, false)?,
            b"B" => self.paint_path(gs, frame, Some(FillRule::NonZero), true, false)?,
            b"B*" => self.paint_path(gs, frame, Some(FillRule::EvenOdd), true, false)?,
            b"b" => self.paint_path(gs, frame, Some(FillRule::NonZero), true, true)?,
            b"b*" => self.paint_path(gs, frame, Some(FillRule::EvenOdd), true, true)?,
            b"n" => self.end_path(gs, frame),
            b"W" => frame.clip_rule = Some(FillRule::NonZero),
            b"W*" => frame.clip_rule = Some(FillRule::EvenOdd),
            // ---------------------------------------------- colour
            b"CS" | b"cs" => {
                if !frame.locked {
                    let stroke = op.operator == b"CS";
                    if let Some(cs) = o.first().and_then(|n| self.color_space(frame.resources, n)) {
                        let mut init = [0.0; MAX_IO];
                        let n = cs.initial(&mut init);
                        let ink = if stroke { &mut gs.stroke } else { &mut gs.fill };
                        ink.rgb = cs.to_rgb(&init[..n]);
                        ink.cs = cs;
                        ink.pattern = None;
                    }
                }
            }
            b"SC" | b"SCN" | b"sc" | b"scn" => {
                if !frame.locked {
                    let stroke = op.operator[0] == b'S';
                    self.set_color(gs, stroke, o, frame);
                }
            }
            b"G" | b"g" => self.device_color(gs, frame, op.operator == b"G", 1, o),
            b"RG" | b"rg" => self.device_color(gs, frame, op.operator == b"RG", 3, o),
            b"K" | b"k" => self.device_color(gs, frame, op.operator == b"K", 4, o),
            // ---------------------------------------------- shading, images, forms
            b"sh" => {
                if frame.hidden == 0 {
                    if let Some(name) = o.first().and_then(Object::as_name) {
                        self.shade(name, gs, frame)?;
                    }
                }
            }
            b"Do" => {
                if frame.hidden == 0 {
                    if let Some(name) = o.first().and_then(Object::as_name) {
                        self.xobject(name, gs, frame)?;
                    }
                }
            }
            b"BI" => {
                if frame.hidden == 0 {
                    if let (Some(Object::Dict(d)), Some(data)) = (o.first(), o.get(1).and_then(Object::as_str_bytes)) {
                        self.inline_image(d, data, gs, frame)?;
                    }
                }
            }
            // ---------------------------------------------- text
            b"BT" => {
                frame.tm = Matrix::identity();
                frame.tlm = Matrix::identity();
                frame.text_clip = None;
            }
            b"ET" => self.end_text(gs, frame),
            b"Tc" | b"Tw" | b"Tz" | b"TL" | b"Ts" | b"Tr" | b"Tf" | b"Td" | b"TD" | b"Tm" | b"T*" => self.text_op(op, gs, frame),
            b"Tj" | b"TJ" | b"'" | b"\"" => self.show_op(op, gs, frame)?,
            // ---------------------------------------------- Type 3 glyphs
            b"d0" => {}
            b"d1" => frame.locked = true,
            // ---------------------------------------------- marked content
            b"BMC" => self.begin_marked(frame, false),
            b"BDC" => {
                let hide = o.first().and_then(Object::as_name) == Some(b"OC") && !self.oc_operand_visible(o.get(1), frame.resources);
                self.begin_marked(frame, hide);
            }
            b"EMC" => {
                if let Some(h) = frame.marked.pop() {
                    if h {
                        frame.hidden = frame.hidden.saturating_sub(1);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn ensure_current(&self, frame: &mut Frame<'a>, x: f64, y: f64) {
        if frame.cur.is_none() {
            frame.path.move_to(x, y);
            frame.start = (x, y);
        }
    }

    fn begin_marked(&self, frame: &mut Frame<'a>, hide: bool) {
        if frame.marked.len() < 1024 {
            frame.marked.push(hide);
            if hide {
                frame.hidden += 1;
            }
        }
    }

    fn oc_operand_visible(&self, o: Option<&Object>, resources: Option<&'a Dict>) -> bool {
        let entry = match o {
            Some(Object::Name(n)) => resources
                .and_then(|r| self.doc.resolve_dict(r.get(b"Properties")))
                .and_then(|p| p.get(n.as_bytes())),
            Some(other) => Some(other),
            None => None,
        };
        entry.is_none_or(|e| self.oc.visible(self.doc, e))
    }

    /// Applies a pending clip and starts a new path.
    pub fn end_path(&mut self, gs: &mut GState<'a>, frame: &mut Frame<'a>) {
        if let Some(rule) = frame.clip_rule.take() {
            match gs.clip.intersect_path(&frame.path, &gs.ctm, rule, true) {
                Ok(c) => gs.clip = c,
                Err(e) => self.warn(format!("A clipping path was ignored: {e}")),
            }
        }
        frame.path.clear();
        frame.cur = None;
    }

    fn paint_path(&mut self, gs: &mut GState<'a>, frame: &mut Frame<'a>, fill: Option<FillRule>, stroke: bool, close: bool) -> Result<()> {
        if close && frame.cur.is_some() {
            frame.path.close();
        }
        if frame.hidden == 0 && !frame.path.is_empty() {
            let path = std::mem::take(&mut frame.path);
            if let Some(rule) = fill {
                self.fill(&path, &gs.ctm, rule, gs);
            }
            if stroke {
                self.stroke(&path, &gs.ctm, gs);
            }
            frame.path = path;
        }
        self.end_path(gs, frame);
        Ok(())
    }

    /// The device area a shape in user space may touch, for paints that
    /// are computed per area (meshes, tiles).
    pub fn area_of(&self, path: &Path, ctm: &Matrix, gs: &GState<'a>, pad: f64) -> IRect {
        let clip = gs.clip.bounds();
        match path.bounds() {
            Some(b) => {
                let r = tools_raster::Rect::new(b.x0 - pad, b.y0 - pad, b.x1 + pad, b.y1 + pad);
                device_bounds(&r, ctm).intersect(&clip)
            }
            None => IRect::default(),
        }
    }

    /// Fills a path with the current fill colour or pattern.
    pub fn fill(&mut self, path: &Path, ctm: &Matrix, rule: FillRule, gs: &GState<'a>) {
        if gs.fill.invisible() {
            return;
        }
        let area = self.area_of(path, ctm, gs, 0.0);
        if area.is_empty() {
            return;
        }
        let Some(paint) = self.paint_for(gs, false, area) else { return };
        if let Err(e) = self.canvas.fill_path(path, ctm, rule, &paint.paint(), &gs.draw_state(false)) {
            self.warn(format!("A shape was not drawn: {e}"));
        }
    }

    /// Strokes a path with the current stroke colour or pattern.
    pub fn stroke(&mut self, path: &Path, ctm: &Matrix, gs: &GState<'a>) {
        if gs.stroke.invisible() {
            return;
        }
        let pad = gs.style.width * gs.style.miter_limit.max(2.0);
        let area = self.area_of(path, ctm, gs, pad);
        if area.is_empty() {
            return;
        }
        let Some(paint) = self.paint_for(gs, true, area) else { return };
        let opts = StrokeOptions {
            stroke_adjust: gs.stroke_adjust,
            thin_line_px: 0.0,
        };
        // A degenerate subpath with round caps paints a dot (§8.5.3.2).
        let dots = if gs.style.cap == LineCap::Round { close_dots(path) } else { None };
        let path = dots.as_ref().unwrap_or(path);
        if let Err(e) = self
            .canvas
            .stroke_path(path, ctm, &gs.style, &opts, &paint.paint(), &gs.draw_state(true))
        {
            self.warn(format!("A line was not drawn: {e}"));
        }
    }

    /// The paint for the current fill or stroke colour over a device area.
    pub fn paint_for(&mut self, gs: &GState<'a>, stroke: bool, area: IRect) -> Option<OwnedPaint> {
        let ink = gs.ink(stroke);
        if ink.cs.is_none() {
            return None;
        }
        match ink.pattern {
            Some(p) => self.pattern_paint(p, ink.rgb, area),
            None if matches!(*ink.cs, ColorSpace::Pattern(_)) => None,
            None => Some(OwnedPaint::Solid(ink.color())),
        }
    }

    // ---------------------------------------------------------- colour

    /// A colour space named or given by an operand.
    pub fn color_space(&mut self, resources: Option<&'a Dict>, o: &Object) -> Option<Rc<ColorSpace>> {
        if let Some(name) = o.as_name() {
            match name {
                b"DeviceGray" | b"G" | b"CalGray" => return Some(self.gray.clone()),
                b"DeviceRGB" | b"RGB" | b"CalRGB" => return Some(self.rgb.clone()),
                b"DeviceCMYK" | b"CMYK" => return Some(self.cmyk.clone()),
                b"Pattern" => return Some(Rc::new(ColorSpace::Pattern(None))),
                _ => {}
            }
            let entry = resources
                .and_then(|r| self.doc.resolve_dict(r.get(b"ColorSpace")))
                .and_then(|c| c.get(name));
            return match entry {
                Some(e) => self.color_space_obj(resources, e),
                None => {
                    self.warn(format!("A colour space is missing: {}", String::from_utf8_lossy(name)));
                    None
                }
            };
        }
        Parser { doc: self.doc, resources }.parse(o).map(Rc::new)
    }

    /// A colour space held in the document, cached.
    pub fn color_space_obj(&mut self, resources: Option<&'a Dict>, o: &'a Object) -> Option<Rc<ColorSpace>> {
        let resolved = self.doc.resolve(o);
        if let Some(name) = resolved.as_name() {
            if matches!(
                name,
                b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"Pattern" | b"G" | b"RGB" | b"CMYK"
            ) {
                return self.color_space(resources, resolved);
            }
        }
        let key = obj_key(self.doc, o);
        if let Some(c) = self.cache.colorspaces.get(&key) {
            return c.clone();
        }
        let cs = Parser { doc: self.doc, resources }.parse(o).map(Rc::new);
        if cs.is_none() {
            self.warn("A colour space could not be read; shapes in it were not drawn.");
        }
        self.cache.colorspaces.insert(key, cs.clone());
        cs
    }

    fn device_color(&mut self, gs: &mut GState<'a>, frame: &Frame<'a>, stroke: bool, n: usize, o: &[Object]) {
        if frame.locked {
            return;
        }
        let cs = match n {
            1 => self.gray.clone(),
            3 => self.rgb.clone(),
            _ => self.cmyk.clone(),
        };
        let mut c = [0.0; 4];
        for (k, slot) in c.iter_mut().enumerate().take(n) {
            *slot = num0(o, k);
        }
        let ink = if stroke { &mut gs.stroke } else { &mut gs.fill };
        ink.rgb = cs.to_rgb(&c[..n]);
        ink.cs = cs;
        ink.pattern = None;
    }

    fn set_color(&mut self, gs: &mut GState<'a>, stroke: bool, o: &[Object], frame: &Frame<'a>) {
        let mut comps = [0.0; MAX_IO];
        let mut n = 0;
        for v in o {
            if let Some(x) = v.as_f64() {
                if n < MAX_IO {
                    comps[n] = if x.is_finite() { x } else { 0.0 };
                    n += 1;
                }
            }
        }
        let ink = if stroke { &mut gs.stroke } else { &mut gs.fill };
        if let ColorSpace::Pattern(base) = &*ink.cs {
            if let Some(name) = o.last().and_then(Object::as_name) {
                let obj = frame
                    .resources
                    .and_then(|r| self.doc.resolve_dict(r.get(b"Pattern")))
                    .and_then(|p| p.get(name));
                ink.pattern = obj.map(|obj| PatternRef { obj, base: frame.base });
                if let Some(b) = base {
                    ink.rgb = b.to_rgb(&comps[..n.min(b.n())]);
                }
                if ink.pattern.is_none() {
                    self.warn(format!("A pattern is missing: {}", String::from_utf8_lossy(name)));
                }
            }
            return;
        }
        let want = ink.cs.n();
        if n < want {
            // Too few operands: keep the missing components at 0.
            comps[n..want.min(MAX_IO)].fill(0.0);
        }
        ink.rgb = ink.cs.to_rgb(&comps[..want.min(MAX_IO)]);
        ink.pattern = None;
    }

    // ---------------------------------------------------------- ExtGState

    fn ext_gstate(&mut self, name: &[u8], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        let doc = self.doc;
        let Some(d) = frame
            .resources
            .and_then(|r| doc.resolve_dict(r.get(b"ExtGState")))
            .and_then(|e| doc.resolve_dict(e.get(name)))
        else {
            self.warn(format!("A graphics state is missing: {}", String::from_utf8_lossy(name)));
            return Ok(());
        };
        if let Some(w) = dict_num(doc, d, b"LW") {
            gs.style.width = w.abs();
        }
        if let Some(v) = dict_num(doc, d, b"LC") {
            gs.style.cap = cap(v);
        }
        if let Some(v) = dict_num(doc, d, b"LJ") {
            gs.style.join = join(v);
        }
        if let Some(v) = dict_num(doc, d, b"ML") {
            gs.style.miter_limit = v.max(1.0);
        }
        if let Some(a) = d.get(b"D").map(|o| doc.resolve(o)).and_then(Object::as_array) {
            let arr = a.first().map(|x| doc.resolve(x)).and_then(Object::as_array).map(|v| v.as_slice());
            let phase = a.get(1).map(|x| doc.resolve(x)).and_then(Object::as_f64).unwrap_or(0.0);
            gs.style.dash = dash(arr, phase);
        }
        if let Some(v) = dict_bool(doc, d, b"SA") {
            gs.stroke_adjust = v;
        }
        if let Some(v) = dict_num(doc, d, b"CA") {
            gs.stroke_alpha = v.clamp(0.0, 1.0) as f32;
        }
        if let Some(v) = dict_num(doc, d, b"ca") {
            gs.fill_alpha = v.clamp(0.0, 1.0) as f32;
        }
        if let Some(bm) = d.get(b"BM").map(|o| doc.resolve(o)) {
            let names: Vec<&[u8]> = match bm {
                Object::Name(n) => vec![n.as_bytes()],
                Object::Array(a) => a.iter().filter_map(|x| doc.resolve(x).as_name()).collect(),
                _ => vec![],
            };
            // The first mode this renderer knows wins (§11.6.3).
            gs.blend = names
                .iter()
                .find_map(|n| std::str::from_utf8(n).ok().and_then(BlendMode::from_name))
                .unwrap_or(BlendMode::Normal);
        }
        if let Some(f) = d.get(b"Font").map(|o| doc.resolve(o)).and_then(Object::as_array) {
            if let (Some(fo), Some(size)) = (f.first(), f.get(1).map(|s| doc.resolve(s)).and_then(Object::as_f64)) {
                gs.text.font = self.load_font(fo);
                gs.text.size = size;
            }
        }
        if let Some(sm) = d.get(b"SMask") {
            match doc.resolve(sm) {
                Object::Name(n) if n.as_bytes() == b"None" => gs.soft_mask = None,
                Object::Dict(smd) => gs.soft_mask = self.soft_mask(smd, gs)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Computes a soft mask from an `SMask` dictionary with the current
    /// matrix (§11.6.5.2).
    fn soft_mask(&mut self, smd: &'a Dict, gs: &GState<'a>) -> Result<Option<Rc<Mask>>> {
        let doc = self.doc;
        let Some(group) = smd.get(b"G").map(|g| doc.resolve(g)).and_then(Object::as_stream) else {
            self.warn("A soft mask has no group and was ignored.");
            return Ok(None);
        };
        let key = obj_key(doc, smd.get(b"G").unwrap_or(&Object::Null));
        if self.active.contains(&key) {
            return Ok(None);
        }
        let luminosity = smd.get(b"S").map(|s| doc.resolve(s)).and_then(Object::as_name) != Some(b"Alpha");
        let backdrop = if luminosity {
            let group_cs = doc
                .resolve_dict(group.dict.get(b"Group"))
                .and_then(|g| g.get(b"CS"))
                .and_then(|c| self.color_space_obj(doc.resolve_dict(group.dict.get(b"Resources")), c));
            let bc = numbers(doc, smd.get(b"BC"));
            match (group_cs, bc) {
                (Some(cs), Some(bc)) => cs.to_rgb(&bc),
                (None, Some(bc)) => crate::color::device_for(bc.len()).to_rgb(&bc),
                _ => [0.0; 3],
            }
        } else {
            [0.0; 3]
        };
        let transfer = smd
            .get(b"TR")
            .filter(|t| doc.resolve(t).as_name() != Some(b"Identity"))
            .and_then(|t| Function::parse(doc, t));
        let m = matrix_obj(doc, group.dict.get(b"Matrix")).unwrap_or(Matrix::identity());
        let ctm = m.concat(&gs.ctm);
        let full = self.canvas.full_clip();
        let bounds = rect_obj(doc, group.dict.get(b"BBox")).map(|b| device_bounds(&b, &ctm).intersect(&full.bounds()));
        if let Err(e) = self.canvas.push_group(&GroupOptions {
            isolated: true,
            knockout: false,
            bounds,
        }) {
            self.warn(format!("A soft mask was ignored: {e}"));
            return Ok(None);
        }
        let mut clip = full;
        if let Some(b) = rect_obj(doc, group.dict.get(b"BBox")) {
            let mut p = Path::new();
            p.rect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
            if let Ok(c) = clip.intersect_path(&p, &ctm, FillRule::NonZero, true) {
                clip = c;
            }
        }
        let mut inner = self.new_state(ctm, clip);
        let res = doc.resolve_dict(group.dict.get(b"Resources"));
        let r = match doc.decode_stream(group) {
            Ok(data) => {
                self.active.push(key);
                let mut frame = Frame::new(res, ctm, false);
                let r = self.run_bytes(&data, &mut inner, &mut frame);
                self.active.pop();
                r
            }
            Err(e) => {
                self.warn(format!("A soft mask could not be read: {e}"));
                Ok(())
            }
        };
        let kind = if luminosity {
            MaskKind::Luminosity { backdrop }
        } else {
            MaskKind::Alpha
        };
        let tr = transfer.map(|f| move |v: f32| f.eval1(v as f64) as f32);
        let mask = match &tr {
            Some(f) => self.canvas.pop_group_to_mask(kind, Some(f)),
            None => self.canvas.pop_group_to_mask(kind, None),
        };
        r?;
        match mask {
            Ok(m) => Ok(Some(Rc::new(m))),
            Err(e) => {
                self.warn(format!("A soft mask was ignored: {e}"));
                Ok(None)
            }
        }
    }

    // ---------------------------------------------------------- XObjects

    fn xobject(&mut self, name: &[u8], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        let doc = self.doc;
        let Some(entry) = frame
            .resources
            .and_then(|r| doc.resolve_dict(r.get(b"XObject")))
            .and_then(|x| x.get(name))
        else {
            self.warn(format!("An image or form is missing: {}", String::from_utf8_lossy(name)));
            return Ok(());
        };
        let Some(stream) = doc.resolve(entry).as_stream() else {
            return Ok(());
        };
        if let Some(oc) = stream.dict.get(b"OC") {
            if !self.oc.visible(doc, oc) {
                return Ok(());
            }
        }
        match stream.dict.get(b"Subtype").map(|s| doc.resolve(s)).and_then(Object::as_name) {
            Some(b"Image") => self.image_xobject(entry, stream, gs, frame),
            Some(b"Form") => {
                let key = obj_key(doc, entry);
                self.form(stream, key, gs, frame.resources)
            }
            _ => Ok(()),
        }
    }

    /// Runs a Form XObject (§8.10) with the current state, as a
    /// transparency group when it is one.
    pub fn form(&mut self, stream: &'a Stream, key: usize, gs: &GState<'a>, parent: Option<&'a Dict>) -> Result<()> {
        let doc = self.doc;
        if self.active.contains(&key) {
            self.warn("A form draws itself; the repeat was skipped.");
            return Ok(());
        }
        let data = match doc.decode_stream(stream) {
            Ok(d) => d,
            Err(e) => {
                self.warn(format!("A form could not be read: {e}"));
                return Ok(());
            }
        };
        let m = matrix_obj(doc, stream.dict.get(b"Matrix")).unwrap_or(Matrix::identity());
        let ctm = m.concat(&gs.ctm);
        if !ctm.is_finite() {
            return Ok(());
        }
        let mut inner = gs.clone();
        inner.ctm = ctm;
        let bbox = rect_obj(doc, stream.dict.get(b"BBox"));
        if let Some(b) = bbox {
            let mut p = Path::new();
            p.rect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
            if let Ok(c) = inner.clip.intersect_path(&p, &ctm, FillRule::NonZero, true) {
                inner.clip = c;
            }
        }
        if inner.clip.is_empty() {
            return Ok(());
        }
        let res = doc.resolve_dict(stream.dict.get(b"Resources")).or(parent);
        let group = doc
            .resolve_dict(stream.dict.get(b"Group"))
            .filter(|g| g.get(b"S").map(|s| doc.resolve(s)).and_then(Object::as_name) == Some(b"Transparency"));
        self.active.push(key);
        let r = match group {
            Some(g) => {
                let isolated = dict_bool(doc, g, b"I").unwrap_or(false);
                let knockout = dict_bool(doc, g, b"K").unwrap_or(false);
                let bounds = Some(match bbox {
                    Some(b) => device_bounds(&b, &ctm).intersect(&inner.clip.bounds()),
                    None => inner.clip.bounds(),
                });
                match self.canvas.push_group(&GroupOptions {
                    isolated,
                    knockout,
                    bounds,
                }) {
                    Ok(()) => {
                        inner.fill_alpha = 1.0;
                        inner.stroke_alpha = 1.0;
                        inner.blend = BlendMode::Normal;
                        inner.soft_mask = None;
                        let mut frame = Frame::new(res, ctm, false);
                        let r = self.run_bytes(&data, &mut inner, &mut frame);
                        let state = gs.draw_state(false);
                        if let Err(e) = self.canvas.pop_group(&state) {
                            self.warn(format!("A transparency group was not drawn: {e}"));
                        }
                        r
                    }
                    Err(e) => {
                        self.warn(format!("A transparency group was drawn without its effects: {e}"));
                        let mut frame = Frame::new(res, ctm, false);
                        self.run_bytes(&data, &mut inner, &mut frame)
                    }
                }
            }
            None => {
                let mut frame = Frame::new(res, ctm, false);
                self.run_bytes(&data, &mut inner, &mut frame)
            }
        };
        self.active.pop();
        r
    }

    // ---------------------------------------------------------- fonts

    /// Loads (or finds in the cache) a font from a font resource entry.
    pub fn load_font(&mut self, entry: &'a Object) -> Option<Rc<PdfFont>> {
        let key = obj_key(self.doc, entry);
        let font = match self.cache.fonts.get(&key) {
            Some(f) => f.clone(),
            None => self.load_font_uncached(entry, key),
        };
        if let Some(f) = font.as_ref().filter(|f| f.kind() == tools_pdf_font::FontKind::Type3) {
            let res = self
                .doc
                .resolve_dict(Some(entry))
                .and_then(|d| self.doc.resolve_dict(d.get(b"Resources")));
            self.t3_resources.insert(Rc::as_ptr(f) as usize, res);
        }
        font
    }

    fn load_font_uncached(&mut self, entry: &'a Object, key: usize) -> Option<Rc<PdfFont>> {
        let loaded = match PdfFont::load(self.doc, entry, &self.opts.fonts) {
            Ok(f) => Some(Rc::new(f)),
            Err(e) => {
                self.warn(format!("A font could not be loaded, so its text was not drawn: {e}"));
                None
            }
        };
        self.cache.fonts.insert(key, loaded.clone());
        loaded
    }
}

/// A font class in words, such as "sans-serif regular" or "serif bold
/// italic".
pub(crate) fn class_words(c: FontClass) -> String {
    let family = match c.family {
        Family::Serif => "serif",
        Family::Sans => "sans-serif",
        Family::Mono => "monospace",
        Family::Symbol => "symbol",
        Family::Dingbats => "dingbats",
    };
    let style = match (c.bold, c.italic) {
        (false, false) => "regular",
        (true, false) => "bold",
        (false, true) => "italic",
        (true, true) => "bold italic",
    };
    format!("{family} {style}")
}

fn cap(v: f64) -> LineCap {
    match v as i64 {
        1 => LineCap::Round,
        2 => LineCap::Square,
        _ => LineCap::Butt,
    }
}

fn join(v: f64) -> LineJoin {
    match v as i64 {
        1 => LineJoin::Round,
        2 => LineJoin::Bevel,
        _ => LineJoin::Miter,
    }
}

fn dash(array: Option<&[Object]>, phase: f64) -> Option<Dash> {
    let a: Vec<f64> = array?.iter().filter_map(Object::as_f64).filter(|v| v.is_finite()).collect();
    if a.is_empty() || a.iter().all(|v| *v == 0.0) || a.iter().any(|v| *v < 0.0) {
        return None;
    }
    Some(Dash {
        array: a,
        phase: if phase.is_finite() { phase } else { 0.0 },
    })
}

/// The path with its open subpaths of zero length closed, so that round
/// caps draw them as dots; `None` when there are none.
fn close_dots(path: &Path) -> Option<Path> {
    use tools_raster::PathEl;
    let mut out = Path::new();
    let mut changed = false;
    let mut start: Option<Point> = None;
    let mut degenerate = true;
    let mut open = false;
    let end = |out: &mut Path, open: bool, degenerate: bool, changed: &mut bool| {
        if open && degenerate {
            out.close();
            *changed = true;
        }
    };
    for el in path.elements() {
        let pts: &[Point] = match &el {
            PathEl::MoveTo(p) => {
                end(&mut out, open, degenerate, &mut changed);
                start = Some(*p);
                degenerate = true;
                open = false;
                out.move_to(p.x, p.y);
                continue;
            }
            PathEl::LineTo(p) => {
                out.line_to(p.x, p.y);
                std::slice::from_ref(p)
            }
            PathEl::QuadTo(a, b) => {
                out.quad_to(a.x, a.y, b.x, b.y);
                &[*a, *b]
            }
            PathEl::CubicTo(a, b, c) => {
                out.cubic_to(a.x, a.y, b.x, b.y, c.x, c.y);
                &[*a, *b, *c]
            }
            PathEl::Close => {
                out.close();
                open = false;
                continue;
            }
        };
        open = true;
        if let Some(s) = start {
            degenerate &= pts.iter().all(|q| q.x == s.x && q.y == s.y);
        }
    }
    end(&mut out, open, degenerate, &mut changed);
    changed.then_some(out)
}
