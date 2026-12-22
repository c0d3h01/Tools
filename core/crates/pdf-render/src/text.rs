//! Text objects (ISO 32000-1 §9): text state, positioning, showing glyphs
//! through their outlines or Type 3 glyph procedures, and the text
//! rendering modes (fill, stroke, clip, invisible).

use std::rc::Rc;

use tools_font::OutlineBuilder;
use tools_pdf::content::{self, Operation};
use tools_pdf::Object;
use tools_pdf_font::{FontKind, Glyph, GlyphSource, PdfFont};
use tools_raster::{FillRule, Matrix, Path};

use crate::error::Result;
use crate::render::{Frame, Interp};
use crate::state::GState;
use crate::util::{matrix_ops, num, num0};

/// Builds a raster path from glyph outline commands.
struct PathBuilder<'p>(&'p mut Path);

impl OutlineBuilder for PathBuilder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x as f64, y as f64);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x as f64, y as f64);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1 as f64, y1 as f64, x as f64, y as f64);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1 as f64, y1 as f64, x2 as f64, y2 as f64, x as f64, y as f64);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

impl<'a> Interp<'a> {
    /// Text state and positioning operators.
    pub(crate) fn text_op(&mut self, op: &Operation, gs: &mut GState<'a>, frame: &mut Frame<'a>) {
        let o = &op.operands[..];
        let t = &mut gs.text;
        match op.operator.as_slice() {
            b"Tc" => t.char_space = num0(o, 0),
            b"Tw" => t.word_space = num0(o, 0),
            b"Tz" => t.hscale = num(o, 0).unwrap_or(100.0) / 100.0,
            b"TL" => t.leading = num0(o, 0),
            b"Ts" => t.rise = num0(o, 0),
            b"Tr" => t.render = num(o, 0).map_or(0, |v| v.clamp(0.0, 7.0) as u8),
            b"Tf" => {
                if let Some(size) = num(o, 1) {
                    t.size = size;
                }
                if let Some(name) = o.first().and_then(Object::as_name) {
                    let doc = self.doc;
                    let entry = frame
                        .resources
                        .and_then(|r| doc.resolve_dict(r.get(b"Font")))
                        .and_then(|f| f.get(name));
                    gs.text.font = match entry {
                        Some(e) => self.load_font(e),
                        None => {
                            self.warn(format!("A font is missing: {}", String::from_utf8_lossy(name)));
                            None
                        }
                    };
                }
            }
            b"Td" | b"TD" => {
                let (tx, ty) = (num0(o, 0), num0(o, 1));
                if op.operator == b"TD" {
                    t.leading = -ty;
                }
                frame.tlm = Matrix::translate(tx, ty).concat(&frame.tlm);
                frame.tm = frame.tlm;
            }
            b"Tm" => {
                if let Some(m) = matrix_ops(o) {
                    frame.tlm = m;
                    frame.tm = m;
                }
            }
            b"T*" => next_line(gs, frame),
            _ => {}
        }
    }

    /// `Tj`, `TJ`, `'` and `"`.
    pub(crate) fn show_op(&mut self, op: &Operation, gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        let o = &op.operands[..];
        match op.operator.as_slice() {
            b"Tj" => {
                if let Some(s) = o.last().and_then(Object::as_str_bytes) {
                    self.show(s, gs, frame)?;
                }
            }
            b"'" => {
                next_line(gs, frame);
                if let Some(s) = o.last().and_then(Object::as_str_bytes) {
                    self.show(s, gs, frame)?;
                }
            }
            b"\"" => {
                if o.len() >= 3 {
                    gs.text.word_space = num0(o, o.len() - 3);
                    gs.text.char_space = num0(o, o.len() - 2);
                }
                next_line(gs, frame);
                if let Some(s) = o.last().and_then(Object::as_str_bytes) {
                    self.show(s, gs, frame)?;
                }
            }
            b"TJ" => {
                let Some(a) = o.first().and_then(Object::as_array) else {
                    return Ok(());
                };
                for el in a {
                    match el {
                        Object::String(s) => self.show(&s.bytes, gs, frame)?,
                        other => {
                            if let Some(adj) = other.as_f64().filter(|v| v.is_finite()) {
                                let t = &gs.text;
                                let d = -adj / 1000.0 * t.size;
                                let vertical = t.font.as_ref().is_some_and(|f| f.is_vertical());
                                let m = if vertical {
                                    Matrix::translate(0.0, d)
                                } else {
                                    Matrix::translate(d * t.hscale, 0.0)
                                };
                                frame.tm = m.concat(&frame.tm);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Ends a text object: applies the text clip of modes 4 to 7.
    pub(crate) fn end_text(&mut self, gs: &mut GState<'a>, frame: &mut Frame<'a>) {
        if let Some(p) = frame.text_clip.take() {
            match gs.clip.intersect_path(&p, &Matrix::identity(), FillRule::NonZero, true) {
                Ok(c) => gs.clip = c,
                Err(e) => self.warn(format!("Text used as a clipping path was ignored: {e}")),
            }
        }
    }

    /// The outline of a glyph in text space (em = 1), cached.
    fn glyph_path(&mut self, font: &Rc<PdfFont>, g: &Glyph<'_>) -> Option<Rc<Path>> {
        let (kind, id) = match g.source {
            GlyphSource::Program(i) => (0u8, i),
            GlyphSource::Fallback(i) => (1u8, i),
            _ => return None,
        };
        let key = (Rc::as_ptr(font) as usize, kind, id);
        if let Some(p) = self.cache.glyphs.get(&key) {
            return p.clone();
        }
        let mut path = Path::new();
        let drawn = font.outline(g, &mut PathBuilder(&mut path));
        let out = match drawn {
            Ok(true) if !path.is_empty() && path.is_finite() => Some(Rc::new(path)),
            Ok(_) => None,
            Err(e) => {
                self.warn(format!("A glyph of {} could not be drawn: {e}", font.base_font()));
                None
            }
        };
        self.cache.glyph_slot_available();
        self.cache.glyphs.insert(key, out.clone());
        out
    }

    fn show(&mut self, bytes: &[u8], gs: &mut GState<'a>, frame: &mut Frame<'a>) -> Result<()> {
        let Some(font) = gs.text.font.clone() else {
            self.warn("Text was shown before a font was chosen and was not drawn.");
            return Ok(());
        };
        let t = gs.text.clone();
        let mode = t.render;
        let fills = matches!(mode, 0 | 2 | 4 | 6);
        let strokes = matches!(mode, 1 | 2 | 5 | 6);
        let clips = mode >= 4;
        let visible = frame.hidden == 0;
        let type3 = font.kind() == FontKind::Type3;
        // Text that would show or clip, in a font with nothing to draw it.
        let marks = (visible && mode != 3 && mode != 7) || clips;
        if marks && !type3 && !bytes.is_empty() && !font.is_embedded() && !font.uses_fallback() {
            self.missing_fallback(&font);
        }
        let vertical = font.is_vertical();
        let fm = font.font_matrix();
        let font_matrix = Matrix::new(fm[0], fm[1], fm[2], fm[3], fm[4], fm[5]);
        // Text space to user space without the text matrix.
        let size_m = Matrix::new(t.size * t.hscale, 0.0, 0.0, t.size, 0.0, t.rise);
        // The fill paint is the same for the whole string.
        let fill_paint = if visible && fills && !type3 && !gs.fill.invisible() {
            let area = gs.clip.bounds().intersect(&self.canvas.full_clip().bounds());
            if area.is_empty() {
                None
            } else {
                self.paint_for(gs, false, area)
            }
        } else {
            None
        };
        for g in font.glyphs(bytes) {
            self.tick()?;
            let mut glyph_m = size_m.concat(&frame.tm);
            if let Some(v) = g.vertical.filter(|_| vertical) {
                glyph_m = Matrix::translate(-v.origin.0, -v.origin.1).concat(&glyph_m);
            }
            let device = glyph_m.concat(&gs.ctm);
            if type3 {
                if visible && mode != 3 && mode != 7 {
                    self.type3_glyph(&font, &g, font_matrix.concat(&device), gs, frame)?;
                }
            } else if device.is_finite() && device.determinant() != 0.0 {
                if let Some(path) = self.glyph_path(&font, &g) {
                    if visible {
                        if let Some(p) = &fill_paint {
                            if let Err(e) = self
                                .canvas
                                .fill_path(&path, &device, FillRule::NonZero, &p.paint(), &gs.draw_state(false))
                            {
                                self.warn(format!("A glyph was not drawn: {e}"));
                            }
                        }
                        if strokes {
                            let user = path.transform(&glyph_m);
                            let ctm = gs.ctm;
                            self.stroke(&user, &ctm, gs);
                        }
                    }
                    if clips {
                        let dev = path.transform(&device);
                        frame.text_clip.get_or_insert_with(Path::new).extend(&dev);
                    }
                }
            }
            // Advance (§9.4.4).
            let spacing = t.char_space + if g.is_space { t.word_space } else { 0.0 };
            let adv = if vertical {
                let w1 = g.vertical.map_or(-1.0, |v| v.advance);
                Matrix::translate(0.0, w1 * t.size + spacing)
            } else {
                Matrix::translate((g.width * t.size + spacing) * t.hscale, 0.0)
            };
            frame.tm = adv.concat(&frame.tm);
        }
        if clips && frame.text_clip.is_none() {
            // Clipping text that drew nothing still starts a (empty) clip.
            frame.text_clip = Some(Path::new());
        }
        Ok(())
    }

    /// Runs a Type 3 glyph procedure with `m` mapping glyph space to device
    /// space.
    fn type3_glyph(&mut self, font: &Rc<PdfFont>, g: &Glyph<'_>, m: Matrix, gs: &GState<'a>, frame: &Frame<'a>) -> Result<()> {
        let Some(t3) = font.type3_glyph(g) else { return Ok(()) };
        let GlyphSource::Type3(id) = g.source else { return Ok(()) };
        if !m.is_finite() {
            return Ok(());
        }
        let key = (Rc::as_ptr(font) as usize, id);
        let ops = match self.type3.get(&key) {
            Some(ops) => ops.clone(),
            None => {
                let ops = Rc::new(content::parse(t3.content).unwrap_or_default());
                self.type3.insert(key, ops.clone());
                ops
            }
        };
        // The procedure's resources: the font's own, else the page's.
        let own = self.t3_resources.get(&(Rc::as_ptr(font) as usize)).copied().flatten();
        let res = if t3.resources.is_some() {
            own.or(frame.resources)
        } else {
            frame.resources
        };
        let mut inner = gs.clone();
        inner.ctm = m;
        inner.text = Default::default();
        let mut f = Frame::new(res, m, false);
        self.run(&ops, &mut inner, &mut f)
    }
}

fn next_line(gs: &GState<'_>, frame: &mut Frame<'_>) {
    frame.tlm = Matrix::translate(0.0, -gs.text.leading).concat(&frame.tlm);
    frame.tm = frame.tlm;
}
