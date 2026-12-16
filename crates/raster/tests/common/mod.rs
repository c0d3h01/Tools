//! A tiny interpreter for the scene language in tests/data/scenes.txt.

#![allow(dead_code)]

use std::rc::Rc;
use tools_raster::*;

pub struct Scene {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub content: String,
}

pub fn scenes() -> Vec<Scene> {
    let mut out: Vec<Scene> = Vec::new();
    for line in include_str!("../data/scenes.txt").lines() {
        if let Some(rest) = line.strip_prefix("===") {
            let p: Vec<&str> = rest.split_whitespace().collect();
            out.push(Scene {
                name: p[0].to_string(),
                width: p[1].parse().unwrap(),
                height: p[2].parse().unwrap(),
                content: String::new(),
            });
        } else if let Some(s) = out.last_mut() {
            s.content.push_str(line);
            s.content.push('\n');
        }
    }
    out
}

pub fn tokenize(text: &str) -> Vec<String> {
    let mut toks = Vec::new();
    for line in text.lines() {
        let line = line.split('%').next().unwrap_or("");
        let line = line.replace('[', " [ ").replace(']', " ] ");
        toks.extend(line.split_whitespace().map(|s| s.to_string()));
    }
    toks
}

/// Pixels of the built-in images, matching scripts/make_refs.py.
pub fn image_bytes(name: &str) -> (u32, u32, Vec<u8>, Option<Vec<u8>>) {
    match name {
        "checker" => {
            let mut v = Vec::new();
            for y in 0..8 {
                for x in 0..8 {
                    v.extend_from_slice(if (x + y) % 2 == 0 { &[230, 40, 40] } else { &[30, 60, 200] });
                }
            }
            (8, 8, v, None)
        }
        "ramp" | "smasked" => {
            let mut v = Vec::new();
            let mut m = Vec::new();
            for y in 0..48u32 {
                for x in 0..64u32 {
                    v.extend_from_slice(&[(x * 4) as u8, (y * 5) as u8, 128]);
                    m.push((x * 4) as u8);
                }
            }
            (64, 48, v, (name == "smasked").then_some(m))
        }
        _ => panic!("unknown image {name}"),
    }
}

pub fn glyph_bits() -> (u32, u32, Vec<u8>) {
    let mut rows = Vec::new();
    for y in 0..16 {
        let mut bits: u16 = 0;
        for x in 0..16 {
            let (fx, fy) = (x as f64 - 7.5, y as f64 - 7.5);
            let inside = fx * fx + fy * fy < 49.0 && !((5..=10).contains(&x) && (5..=10).contains(&y));
            bits = (bits << 1) | if inside { 0 } else { 1 };
        }
        rows.extend_from_slice(&bits.to_be_bytes());
    }
    (16, 16, rows)
}

#[derive(Clone)]
struct GState {
    ctm: Matrix,
    clip: Clip,
    fill: Color,
    stroke: Color,
    style: StrokeStyle,
    fill_alpha: f32,
    stroke_alpha: f32,
    blend: BlendMode,
    smask: Option<Rc<Mask>>,
}

pub struct Interp {
    pub canvas: Canvas,
    pub opts: StrokeOptions,
    gs: GState,
    stack: Vec<GState>,
    /// Frames opened by begingroup (false) or beginsmask (true, with backdrop).
    frames: Vec<Option<[f32; 3]>>,
    path: Path,
    pending_clip: Option<FillRule>,
    ops: Vec<String>,
}

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

impl Interp {
    pub fn new(width: u32, height: u32) -> Interp {
        let mut canvas = Canvas::new(width, height).unwrap();
        canvas.fill_all(Color::WHITE);
        let clip = canvas.full_clip();
        Interp {
            canvas,
            // The reference renderer adjusts strokes, so the comparison does too.
            opts: StrokeOptions {
                stroke_adjust: true,
                thin_line_px: 0.0,
            },
            gs: GState {
                ctm: Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, height as f64),
                clip,
                fill: Color::BLACK,
                stroke: Color::BLACK,
                style: StrokeStyle::default(),
                fill_alpha: 1.0,
                stroke_alpha: 1.0,
                blend: BlendMode::Normal,
                smask: None,
            },
            stack: Vec::new(),
            frames: Vec::new(),
            path: Path::new(),
            pending_clip: None,
            ops: Vec::new(),
        }
    }

    fn n(&self, i: usize) -> f64 {
        num(&self.ops[self.ops.len() - i])
    }

    fn fill(&mut self, rule: FillRule) -> Result<(), Error> {
        let st = DrawState {
            clip: &self.gs.clip,
            blend: self.gs.blend,
            alpha: self.gs.fill_alpha,
            soft_mask: self.gs.smask.as_deref(),
            anti_alias: true,
        };
        self.canvas
            .fill_path(&self.path, &self.gs.ctm, rule, &Paint::Solid(self.gs.fill), &st)
    }

    fn stroke(&mut self) -> Result<(), Error> {
        let st = DrawState {
            clip: &self.gs.clip,
            blend: self.gs.blend,
            alpha: self.gs.stroke_alpha,
            soft_mask: self.gs.smask.as_deref(),
            anti_alias: true,
        };
        self.canvas.stroke_path(
            &self.path,
            &self.gs.ctm,
            &self.gs.style,
            &self.opts,
            &Paint::Solid(self.gs.stroke),
            &st,
        )
    }

    fn end_path(&mut self) -> Result<(), Error> {
        if let Some(rule) = self.pending_clip.take() {
            self.gs.clip = self.gs.clip.intersect_path(&self.path, &self.gs.ctm, rule, true)?;
        }
        self.path.clear();
        Ok(())
    }

    pub fn run(&mut self, text: &str) -> Result<(), Error> {
        for t in tokenize(text) {
            let is_operand = t.starts_with(|c: char| c.is_ascii_digit() || "-./[]".contains(c));
            if is_operand {
                self.ops.push(t);
                continue;
            }
            self.op(&t)?;
            self.ops.clear();
        }
        Ok(())
    }

    fn op(&mut self, op: &str) -> Result<(), Error> {
        match op {
            "q" => self.stack.push(self.gs.clone()),
            "Q" => {
                if let Some(g) = self.stack.pop() {
                    self.gs = g;
                }
            }
            "cm" => {
                let m = Matrix::new(self.n(6), self.n(5), self.n(4), self.n(3), self.n(2), self.n(1));
                self.gs.ctm = m.concat(&self.gs.ctm);
            }
            "w" => self.gs.style.width = self.n(1),
            "J" => {
                self.gs.style.cap = match self.n(1) as i32 {
                    1 => LineCap::Round,
                    2 => LineCap::Square,
                    _ => LineCap::Butt,
                }
            }
            "j" => {
                self.gs.style.join = match self.n(1) as i32 {
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                }
            }
            "M" => self.gs.style.miter_limit = self.n(1),
            "d" => {
                let arr: Vec<f64> = self.ops.iter().filter(|s| *s != "[" && *s != "]").map(|s| num(s)).collect();
                let (phase, arr) = arr.split_last().unwrap();
                self.gs.style.dash = Some(Dash {
                    array: arr.to_vec(),
                    phase: *phase,
                });
            }
            "rg" => self.gs.fill = Color::rgb(self.n(3) as f32, self.n(2) as f32, self.n(1) as f32),
            "RG" => self.gs.stroke = Color::rgb(self.n(3) as f32, self.n(2) as f32, self.n(1) as f32),
            "g" => self.gs.fill = Color::gray(self.n(1) as f32),
            "G" => self.gs.stroke = Color::gray(self.n(1) as f32),
            "ca" => self.gs.fill_alpha = self.n(1) as f32,
            "CA" => self.gs.stroke_alpha = self.n(1) as f32,
            "BM" => self.gs.blend = BlendMode::from_name(&self.ops[self.ops.len() - 1][1..]).unwrap(),
            "m" => self.path.move_to(self.n(2), self.n(1)),
            "l" => self.path.line_to(self.n(2), self.n(1)),
            "c" => self.path.cubic_to(self.n(6), self.n(5), self.n(4), self.n(3), self.n(2), self.n(1)),
            "v" => {
                let cur = last_point(&self.path);
                self.path.cubic_to(cur.x, cur.y, self.n(4), self.n(3), self.n(2), self.n(1));
            }
            "y" => self.path.cubic_to(self.n(4), self.n(3), self.n(2), self.n(1), self.n(2), self.n(1)),
            "h" => self.path.close(),
            "re" => self.path.rect(self.n(4), self.n(3), self.n(2), self.n(1)),
            "W" => self.pending_clip = Some(FillRule::NonZero),
            "W*" => self.pending_clip = Some(FillRule::EvenOdd),
            "n" => self.end_path()?,
            "f" | "F" => {
                self.fill(FillRule::NonZero)?;
                self.end_path()?;
            }
            "f*" => {
                self.fill(FillRule::EvenOdd)?;
                self.end_path()?;
            }
            "S" => {
                self.stroke()?;
                self.end_path()?;
            }
            "s" => {
                self.path.close();
                self.stroke()?;
                self.end_path()?;
            }
            "B" | "B*" | "b" | "b*" => {
                if op.starts_with('b') {
                    self.path.close();
                }
                self.fill(if op.ends_with('*') { FillRule::EvenOdd } else { FillRule::NonZero })?;
                self.stroke()?;
                self.end_path()?;
            }
            "axial" | "radial" => {
                let k: Vec<f64> = self.ops.iter().map(|s| num(s)).collect();
                let col = |i: usize| Color::rgb(k[i] as f32, k[i + 1] as f32, k[i + 2] as f32);
                if op == "axial" {
                    let g = AxialGradient {
                        start: Point::new(k[0], k[1]),
                        end: Point::new(k[2], k[3]),
                        extend: [k[10] != 0.0, k[11] != 0.0],
                        matrix: self.gs.ctm,
                        gradient: Gradient::two_colors(col(4), col(7)),
                    };
                    self.canvas.paint(&Paint::Axial(&g), &state(&self.gs))?;
                } else {
                    let g = RadialGradient {
                        c0: Point::new(k[0], k[1]),
                        r0: k[2],
                        c1: Point::new(k[3], k[4]),
                        r1: k[5],
                        extend: [k[12] != 0.0, k[13] != 0.0],
                        matrix: self.gs.ctm,
                        gradient: Gradient::two_colors(col(6), col(9)),
                    };
                    self.canvas.paint(&Paint::Radial(&g), &state(&self.gs))?;
                }
            }
            "img" => {
                let name = self.ops[self.ops.len() - 1][1..].to_string();
                let (w, h, data, mask) = image_bytes(&name);
                let m = Matrix::new(1.0 / w as f64, 0.0, 0.0, -1.0 / h as f64, 0.0, 1.0).concat(&self.gs.ctm);
                let filter = if m.min_scale() >= 1.0 { Filter::Nearest } else { Filter::Smooth };
                let image = Image::new(w, h, ImageFormat::Rgb8, &data)?;
                let soft_mask = match &mask {
                    Some(m) => Some(Image::new(w, h, ImageFormat::Gray8, m)?),
                    None => None,
                };
                let draw = ImageDraw {
                    image,
                    matrix: m,
                    filter,
                    soft_mask,
                };
                self.canvas.draw_image(&draw, &state(&self.gs))?;
            }
            "imgmask" => {
                let (w, h, bits) = glyph_bits();
                let m = Matrix::new(1.0 / w as f64, 0.0, 0.0, -1.0 / h as f64, 0.0, 1.0).concat(&self.gs.ctm);
                let filter = if m.min_scale() >= 1.0 { Filter::Nearest } else { Filter::Smooth };
                let mask = BitMask {
                    width: w,
                    height: h,
                    data: &bits,
                    paint_ones: false,
                };
                let paint = Paint::Solid(self.gs.fill);
                let st = state(&self.gs);
                self.canvas.draw_image_mask(&mask, &m, filter, &paint, &st)?;
            }
            "begingroup" => {
                let (iso, ko) = (self.n(2) != 0.0, self.n(1) != 0.0);
                self.stack.push(self.gs.clone());
                self.frames.push(None);
                self.gs.blend = BlendMode::Normal;
                self.gs.fill_alpha = 1.0;
                self.gs.stroke_alpha = 1.0;
                self.gs.smask = None;
                self.canvas.push_group(&GroupOptions {
                    isolated: iso,
                    knockout: ko,
                    bounds: None,
                })?;
            }
            "beginsmask" => {
                let bc = [self.n(3) as f32, self.n(2) as f32, self.n(1) as f32];
                self.stack.push(self.gs.clone());
                self.frames.push(Some(bc));
                self.gs.blend = BlendMode::Normal;
                self.gs.fill_alpha = 1.0;
                self.gs.stroke_alpha = 1.0;
                self.gs.smask = None;
                self.canvas.push_group(&GroupOptions {
                    isolated: true,
                    knockout: false,
                    bounds: None,
                })?;
            }
            "endgroup" => {
                self.frames.pop();
                let saved = self.stack.pop().unwrap();
                self.gs = saved;
                let st = state(&self.gs);
                self.canvas.pop_group(&st)?;
            }
            "endsmask" => {
                let bc = self.frames.pop().flatten().unwrap();
                let mask = self.canvas.pop_group_to_mask(MaskKind::Luminosity { backdrop: bc }, None)?;
                self.gs = self.stack.pop().unwrap();
                self.gs.smask = Some(Rc::new(mask));
            }
            other => panic!("unknown operator {other}"),
        }
        Ok(())
    }
}

fn state(gs: &GState) -> DrawState<'_> {
    DrawState {
        clip: &gs.clip,
        blend: gs.blend,
        alpha: gs.fill_alpha,
        soft_mask: gs.smask.as_deref(),
        anti_alias: true,
    }
}

fn last_point(p: &Path) -> Point {
    let mut cur = Point::default();
    let mut start = Point::default();
    for e in p.elements() {
        match e {
            PathEl::MoveTo(q) => {
                cur = q;
                start = q;
            }
            PathEl::LineTo(q) | PathEl::QuadTo(_, q) | PathEl::CubicTo(_, _, q) => cur = q,
            PathEl::Close => cur = start,
        }
    }
    cur
}

pub fn render_scene(s: &Scene) -> Vec<u8> {
    let mut it = Interp::new(s.width, s.height);
    it.run(&s.content).unwrap();
    it.canvas.to_rgb8_on_white()
}

pub struct Diff {
    pub mean: f64,
    pub max: u8,
    /// Fraction of pixels where some channel differs by more than 48.
    pub bad: f64,
}

pub fn compare_rgb(a: &[u8], b: &[u8]) -> Diff {
    assert_eq!(a.len(), b.len());
    let mut sum = 0u64;
    let mut max = 0u8;
    let mut bad = 0usize;
    for (pa, pb) in a.chunks_exact(3).zip(b.chunks_exact(3)) {
        let mut m = 0u8;
        for k in 0..3 {
            let d = pa[k].abs_diff(pb[k]);
            sum += d as u64;
            m = m.max(d);
        }
        max = max.max(m);
        if m > 48 {
            bad += 1;
        }
    }
    Diff {
        mean: sum as f64 / a.len() as f64,
        max,
        bad: bad as f64 / (a.len() / 3) as f64,
    }
}

pub fn read_png_rgb(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let d = tools_png::decode(bytes, &tools_png::DecodeOptions::default()).unwrap();
    let rgba = d.pixels.as_u8().unwrap();
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    (d.header.width, d.header.height, rgb)
}

pub fn write_png_rgb(path: &str, w: u32, h: u32, rgb: &[u8]) {
    let img = tools_png::ImageRef {
        width: w,
        height: h,
        pixels: tools_png::PixelsRef::Rgb8(rgb),
    };
    let opts = tools_png::EncodeOptions {
        reduce: false,
        ..Default::default()
    };
    let bytes = tools_png::encode(&img, &opts).unwrap();
    std::fs::write(path, bytes).unwrap();
}
