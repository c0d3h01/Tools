//! Shadings (ISO 32000-1 §8.7.4.5) and patterns (§8.7.3).
//!
//! Axial and radial shadings become the rasterizer's gradients. Function
//! based shadings are evaluated per pixel. Mesh shadings (types 4 to 7) are
//! split into triangles (patches into a grid of small triangles) and
//! filled with Gouraud interpolation into a buffer that then serves as the
//! paint. Tiling patterns render one cell and repeat it.

use std::rc::Rc;

use tools_pdf::content;
use tools_pdf::{Dict, Object, Stream};
use tools_raster::{AxialGradient, Canvas, FillRule, Gradient, IRect, Matrix, Path, Point, RadialGradient, Shader};

use crate::color::ColorSpace;
use crate::error::Result;
use crate::function::{Function, MAX_IO};
use crate::render::{Frame, Interp, OwnedPaint};
use crate::state::{GState, PatternRef};
use crate::util::{dict_num, interp, matrix_obj, numbers, obj_key, rect_obj, BitReader};

/// Most triangles one mesh shading may produce.
const MAX_TRIANGLES: usize = 1 << 20;
/// Most pixels of one tiling pattern cell.
const MAX_TILE_PIXELS: usize = 1 << 22;
/// Longest side of a pattern cell in pixels.
const MAX_TILE_SIDE: f64 = 4096.0;
/// Most cached pattern cells per page.
const MAX_TILES: usize = 32;

/// What identifies a rendered pattern cell: the pattern, its matrix and the
/// colour of an uncoloured pattern.
pub(crate) type TileKey = (usize, [u64; 6], [u32; 3]);

/// One rendered pattern cell.
pub(crate) struct Tile {
    w: usize,
    h: usize,
    /// Premultiplied RGBA.
    data: Vec<[u8; 4]>,
    xstep: f64,
    ystep: f64,
    /// Device space to pattern space.
    inv: Matrix,
}

struct TileShader(Rc<Tile>);

impl TileShader {
    #[inline]
    fn sample(&self, p: Point) -> [u8; 4] {
        let t = &self.0;
        let u = p.x / t.xstep;
        let v = p.y / t.ystep;
        if !u.is_finite() || !v.is_finite() {
            return [0; 4];
        }
        let fu = u - u.floor();
        let fv = v - v.floor();
        let col = ((fu * t.w as f64) as usize).min(t.w - 1);
        let row = ((fv * t.h as f64) as usize).min(t.h - 1);
        t.data.get(row * t.w + col).copied().unwrap_or([0; 4])
    }
}

impl Shader for TileShader {
    fn color_at(&self, x: f64, y: f64) -> Option<[f32; 4]> {
        let c = self.sample(self.0.inv.transform_point(Point::new(x, y)));
        if c[3] == 0 {
            return None;
        }
        let a = c[3] as f32 / 255.0;
        Some([c[0] as f32 / 255.0 / a, c[1] as f32 / 255.0 / a, c[2] as f32 / 255.0 / a, a])
    }

    fn shade_row(&self, x0: i32, y: i32, out: &mut [[u8; 4]]) {
        let t = &*self.0;
        let p = t.inv.transform_point(Point::new(x0 as f64 + 0.5, y as f64 + 0.5));
        let d = t.inv.transform_vector(Point::new(1.0, 0.0));
        // Cell coordinates in 0..1, stepped per pixel and wrapped without
        // a floor per pixel.
        let (mut u, mut v) = (p.x / t.xstep, p.y / t.ystep);
        let (du, dv) = (d.x / t.xstep, d.y / t.ystep);
        if !(u.is_finite() && v.is_finite() && du.abs() < 1.0 && dv.abs() < 1.0) {
            for (i, o) in out.iter_mut().enumerate() {
                *o = self.sample(Point::new(p.x + d.x * i as f64, p.y + d.y * i as f64));
            }
            return;
        }
        u -= u.floor();
        v -= v.floor();
        let (w, h) = (t.w as f64, t.h as f64);
        for o in out.iter_mut() {
            let col = ((u * w) as usize).min(t.w - 1);
            let row = ((v * h) as usize).min(t.h - 1);
            *o = t.data[row * t.w + col];
            u += du;
            v += dv;
            if u >= 1.0 {
                u -= 1.0;
            } else if u < 0.0 {
                u += 1.0;
            }
            if v >= 1.0 {
                v -= 1.0;
            } else if v < 0.0 {
                v += 1.0;
            }
        }
    }
}

/// A function-based shading (type 1), evaluated per pixel.
struct FunctionShader {
    /// Device space to the shading's domain space.
    inv: Matrix,
    domain: [f64; 4],
    func: Function,
    cs: Rc<ColorSpace>,
}

impl Shader for FunctionShader {
    fn color_at(&self, x: f64, y: f64) -> Option<[f32; 4]> {
        let p = self.inv.transform_point(Point::new(x, y));
        let [x0, x1, y0, y1] = self.domain;
        if p.x < x0.min(x1) || p.x > x0.max(x1) || p.y < y0.min(y1) || p.y > y0.max(y1) {
            return None;
        }
        let mut out = [0.0; MAX_IO];
        let n = self.func.eval(&[p.x, p.y], &mut out);
        let c = self.cs.to_rgb(&out[..n]);
        Some([c[0], c[1], c[2], 1.0])
    }
}

/// A mesh shading drawn into a buffer over a device rectangle.
struct MeshShader {
    rect: IRect,
    data: Vec<[u8; 4]>,
}

impl Shader for MeshShader {
    fn color_at(&self, x: f64, y: f64) -> Option<[f32; 4]> {
        let (xi, yi) = (x.floor() as i32, y.floor() as i32);
        let r = &self.rect;
        if xi < r.x0 || yi < r.y0 || xi >= r.x1 || yi >= r.y1 {
            return None;
        }
        let c = self.data.get((yi - r.y0) as usize * r.width() as usize + (xi - r.x0) as usize)?;
        (c[3] != 0).then(|| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0])
    }

    fn shade_row(&self, x0: i32, y: i32, out: &mut [[u8; 4]]) {
        let r = &self.rect;
        if y < r.y0 || y >= r.y1 {
            out.fill([0; 4]);
            return;
        }
        let w = r.width() as usize;
        let row = &self.data[(y - r.y0) as usize * w..(y - r.y0) as usize * w + w];
        for (i, o) in out.iter_mut().enumerate() {
            let x = x0 + i as i32;
            *o = if x < r.x0 || x >= r.x1 { [0; 4] } else { row[(x - r.x0) as usize] };
        }
    }
}

/// A mesh vertex in device space with its colour: RGB, or `[t, 0, 0]`
/// when the shading has a function.
#[derive(Debug, Clone, Copy)]
struct Vertex {
    p: Point,
    c: [f64; 3],
}

/// How vertex values become colours.
struct ColorMap {
    /// For shadings with a function: colours of `t` from `t0` to `t1`.
    lut: Option<(Vec<[u8; 3]>, f64, f64)>,
}

impl ColorMap {
    fn color(&self, c: &[f64; 3]) -> [u8; 4] {
        match &self.lut {
            Some((lut, t0, t1)) => {
                let k = if t1 == t0 { 0.0 } else { (c[0] - t0) / (t1 - t0) };
                let i = (k.clamp(0.0, 1.0) * (lut.len() - 1) as f64 + 0.5) as usize;
                let v = lut.get(i).copied().unwrap_or([0; 3]);
                [v[0], v[1], v[2], 255]
            }
            None => {
                let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                [q(c[0]), q(c[1]), q(c[2]), 255]
            }
        }
    }
}

/// Fills one triangle with Gouraud interpolation (pixel centres inside or
/// on an edge are painted).
fn fill_triangle(buf: &mut [[u8; 4]], rect: &IRect, v: [Vertex; 3], map: &ColorMap) {
    let [a, b, c] = v;
    let area = (b.p.x - a.p.x) * (c.p.y - a.p.y) - (c.p.x - a.p.x) * (b.p.y - a.p.y);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    let minx = a.p.x.min(b.p.x).min(c.p.x).floor().max(rect.x0 as f64) as i32;
    let maxx = a.p.x.max(b.p.x).max(c.p.x).ceil().min(rect.x1 as f64) as i32;
    let miny = a.p.y.min(b.p.y).min(c.p.y).floor().max(rect.y0 as f64) as i32;
    let maxy = a.p.y.max(b.p.y).max(c.p.y).ceil().min(rect.y1 as f64) as i32;
    let w = rect.width() as usize;
    let eps = -1e-7;
    for y in miny..maxy {
        let py = y as f64 + 0.5;
        for x in minx..maxx {
            let px = x as f64 + 0.5;
            let w0 = ((b.p.x - px) * (c.p.y - py) - (c.p.x - px) * (b.p.y - py)) / area;
            let w1 = ((c.p.x - px) * (a.p.y - py) - (a.p.x - px) * (c.p.y - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < eps || w1 < eps || w2 < eps {
                continue;
            }
            let col = [0, 1, 2].map(|k| w0 * a.c[k] + w1 * b.c[k] + w2 * c.c[k]);
            let i = (y - rect.y0) as usize * w + (x - rect.x0) as usize;
            if let Some(slot) = buf.get_mut(i) {
                *slot = map.color(&col);
            }
        }
    }
}

/// Reads mesh data fields (§8.7.4.5.5 to §8.7.4.5.8).
struct MeshReader<'d> {
    bits: BitReader<'d>,
    bpcoord: u32,
    bpcomp: u32,
    bpflag: u32,
    decode: Vec<f64>,
    ncomp: usize,
}

impl MeshReader<'_> {
    fn point(&mut self) -> Option<Point> {
        let max = ((1u64 << self.bpcoord) - 1) as f64;
        let x = self.bits.read(self.bpcoord)? as f64;
        let y = self.bits.read(self.bpcoord)? as f64;
        let d = |i: usize| self.decode.get(i).copied().unwrap_or(0.0);
        Some(Point::new(interp(x, 0.0, max, d(0), d(1)), interp(y, 0.0, max, d(2), d(3))))
    }

    fn color(&mut self, out: &mut [f64; MAX_IO]) -> Option<()> {
        let max = ((1u64 << self.bpcomp) - 1) as f64;
        for (i, slot) in out.iter_mut().enumerate().take(self.ncomp) {
            let v = self.bits.read(self.bpcomp)? as f64;
            let lo = self.decode.get(4 + 2 * i).copied().unwrap_or(0.0);
            let hi = self.decode.get(5 + 2 * i).copied().unwrap_or(1.0);
            *slot = interp(v, 0.0, max, lo, hi);
        }
        Some(())
    }

    fn flag(&mut self) -> Option<u32> {
        self.bits.read(self.bpflag)
    }
}

fn bernstein(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t]
}

/// Grid positions `(u, v)` of the points of a patch, in stream order.
const PATCH_ORDER: [(usize, usize); 16] = [
    (0, 0),
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 3),
    (2, 3),
    (3, 3),
    (3, 2),
    (3, 1),
    (3, 0),
    (2, 0),
    (1, 0),
    (1, 1),
    (1, 2),
    (2, 2),
    (2, 1),
];

impl<'a> Interp<'a> {
    /// The paint of a pattern colour over a device area.
    pub(crate) fn pattern_paint(&mut self, p: PatternRef<'a>, rgb: [f32; 3], area: IRect) -> Option<OwnedPaint> {
        let doc = self.doc;
        let obj = doc.resolve(p.obj);
        let dict = match obj {
            Object::Dict(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return None,
        };
        let m = matrix_obj(doc, dict.get(b"Matrix")).unwrap_or(Matrix::identity()).concat(&p.base);
        if !m.is_finite() || m.determinant() == 0.0 {
            return None;
        }
        match dict.get(b"PatternType").map(|t| doc.resolve(t)).and_then(Object::as_int) {
            Some(1) => {
                let s = obj.as_stream()?;
                match self.tile(p.obj, s, m, rgb) {
                    Ok(Some(t)) => Some(OwnedPaint::Shader(Box::new(TileShader(t)))),
                    _ => None,
                }
            }
            Some(2) => {
                let sh = dict.get(b"Shading")?;
                self.shading_paint(sh, m, area)
            }
            _ => None,
        }
    }

    /// The `sh` operator: paints a shading over the clip region.
    pub(crate) fn shade(&mut self, name: &[u8], gs: &GState<'a>, frame: &Frame<'a>) -> Result<()> {
        let doc = self.doc;
        let Some(sh) = frame
            .resources
            .and_then(|r| doc.resolve_dict(r.get(b"Shading")))
            .and_then(|s| s.get(name))
        else {
            self.warn(format!("A shading is missing: {}", String::from_utf8_lossy(name)));
            return Ok(());
        };
        let dict = match doc.resolve(sh) {
            Object::Dict(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return Ok(()),
        };
        let mut clip = gs.clip.clone();
        if let Some(b) = rect_obj(doc, dict.get(b"BBox")) {
            let mut p = Path::new();
            p.rect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
            if let Ok(c) = clip.intersect_path(&p, &gs.ctm, FillRule::NonZero, true) {
                clip = c;
            }
        }
        let area = clip.bounds().intersect(&self.canvas.full_clip().bounds());
        if area.is_empty() {
            return Ok(());
        }
        let Some(paint) = self.shading_paint(sh, gs.ctm, area) else {
            return Ok(());
        };
        let mut state = gs.draw_state(false);
        state.clip = &clip;
        if let Some(false) = dict.get(b"AntiAlias").map(|a| doc.resolve(a)).and_then(Object::as_bool) {
            state.anti_alias = true;
        }
        if let Err(e) = self.canvas.paint(&paint.paint(), &state) {
            self.warn(format!("A shading was not drawn: {e}"));
        }
        Ok(())
    }

    /// A shading as a paint, with `m` mapping shading space to device
    /// space. Mesh shadings are drawn for `area` only.
    pub(crate) fn shading_paint(&mut self, sh: &'a Object, m: Matrix, area: IRect) -> Option<OwnedPaint> {
        let doc = self.doc;
        let obj = doc.resolve(sh);
        let (dict, stream) = match obj {
            Object::Dict(d) => (d, None),
            Object::Stream(s) => (&s.dict, Some(s)),
            _ => return None,
        };
        let Some(cs) = dict.get(b"ColorSpace").and_then(|c| self.color_space_obj(None, c)) else {
            self.warn("A shading has no usable colour space and was not drawn.");
            return None;
        };
        let func = dict.get(b"Function").and_then(|f| Function::parse(doc, f));
        let ty = dict
            .get(b"ShadingType")
            .map(|t| doc.resolve(t))
            .and_then(Object::as_int)
            .unwrap_or(0);
        let extend = {
            let a = dict.get(b"Extend").map(|e| doc.resolve(e)).and_then(Object::as_array);
            let b = |i: usize| {
                a.and_then(|a| a.get(i))
                    .map(|v| doc.resolve(v))
                    .and_then(Object::as_bool)
                    .unwrap_or(false)
            };
            [b(0), b(1)]
        };
        let domain = numbers(doc, dict.get(b"Domain"));
        match ty {
            2 | 3 => {
                let Some(func) = func else {
                    self.warn("A shading has no function and was not drawn.");
                    return None;
                };
                let coords = numbers(doc, dict.get(b"Coords"))?;
                let (t0, t1) = match domain.as_deref() {
                    Some([a, b, ..]) => (*a, *b),
                    _ => (0.0, 1.0),
                };
                let gradient = Gradient::new(|t| {
                    let mut out = [0.0; MAX_IO];
                    let n = func.eval(&[t0 + t as f64 * (t1 - t0)], &mut out);
                    let c = cs.to_rgb(&out[..n]);
                    [c[0], c[1], c[2], 1.0]
                });
                if ty == 2 && coords.len() >= 4 {
                    Some(OwnedPaint::Axial(AxialGradient {
                        start: Point::new(coords[0], coords[1]),
                        end: Point::new(coords[2], coords[3]),
                        extend,
                        matrix: m,
                        gradient,
                    }))
                } else if ty == 3 && coords.len() >= 6 {
                    Some(OwnedPaint::Radial(RadialGradient {
                        c0: Point::new(coords[0], coords[1]),
                        r0: coords[2].max(0.0),
                        c1: Point::new(coords[3], coords[4]),
                        r1: coords[5].max(0.0),
                        extend,
                        matrix: m,
                        gradient,
                    }))
                } else {
                    None
                }
            }
            1 => {
                let func = func?;
                let d = domain.filter(|d| d.len() >= 4).unwrap_or_else(|| vec![0.0, 1.0, 0.0, 1.0]);
                let sm = matrix_obj(doc, dict.get(b"Matrix")).unwrap_or(Matrix::identity());
                let inv = sm.concat(&m).invert()?;
                Some(OwnedPaint::Shader(Box::new(FunctionShader {
                    inv,
                    domain: [d[0], d[1], d[2], d[3]],
                    func,
                    cs,
                })))
            }
            4..=7 => {
                let s = stream?;
                if area.is_empty() {
                    return None;
                }
                self.mesh(dict, s, ty, &cs, func.as_ref(), m, area)
                    .map(|b| OwnedPaint::Shader(Box::new(b) as Box<dyn Shader>))
            }
            _ => {
                self.warn(format!("A shading of type {ty} is not supported and was not drawn."));
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mesh(
        &mut self,
        dict: &Dict,
        s: &Stream,
        ty: i64,
        cs: &ColorSpace,
        func: Option<&Function>,
        m: Matrix,
        area: IRect,
    ) -> Option<MeshShader> {
        let doc = self.doc;
        let data = match doc.decode_stream(s) {
            Ok(d) => d,
            Err(e) => {
                self.warn(format!("A shading could not be read: {e}"));
                return None;
            }
        };
        let bits = |k: &[u8]| dict_num(doc, dict, k).map(|v| v as u32).filter(|v| (1..=32).contains(v));
        let bpcoord = bits(b"BitsPerCoordinate")?;
        let bpcomp = bits(b"BitsPerComponent")?.min(16);
        let bpflag = if ty == 5 { 8 } else { bits(b"BitsPerFlag")?.min(8) };
        let decode = numbers(doc, dict.get(b"Decode"))?;
        let ncomp = if func.is_some() { 1 } else { cs.n().min(MAX_IO) };
        let mut rd = MeshReader {
            bits: BitReader::new(&data),
            bpcoord,
            bpcomp,
            bpflag,
            decode,
            ncomp,
        };
        // Vertex values: RGB, or the parameter t for function shadings.
        let lut = func.map(|f| {
            let (t0, t1) = (rd.decode.get(4).copied().unwrap_or(0.0), rd.decode.get(5).copied().unwrap_or(1.0));
            let lut: Vec<[u8; 3]> = (0..256)
                .map(|i| {
                    let mut out = [0.0; MAX_IO];
                    let n = f.eval(&[t0 + (t1 - t0) * i as f64 / 255.0], &mut out);
                    crate::color::to_u8(cs.to_rgb(&out[..n]))
                })
                .collect();
            (lut, t0, t1)
        });
        let has_func = lut.is_some();
        let map = ColorMap { lut };
        let mut comps = [0.0; MAX_IO];
        let mut value = |rd: &mut MeshReader<'_>| -> Option<[f64; 3]> {
            rd.color(&mut comps)?;
            if has_func {
                Some([comps[0], 0.0, 0.0])
            } else {
                let c = cs.to_rgb(&comps[..ncomp]);
                Some([c[0] as f64, c[1] as f64, c[2] as f64])
            }
        };
        let w = area.width() as usize;
        let mut buf = vec![[0u8; 4]; w * area.height() as usize];
        let count = std::cell::Cell::new(0usize);
        let tri = |buf: &mut Vec<[u8; 4]>, v: [Vertex; 3]| {
            count.set(count.get() + 1);
            if count.get() <= MAX_TRIANGLES {
                fill_triangle(buf, &area, v, &map);
            }
        };
        let dev = |p: Point| m.transform_point(p);
        match ty {
            4 => {
                let mut last: Option<[Vertex; 3]> = None;
                while rd.bits.has(1) {
                    let Some(flag) = rd.flag() else { break };
                    let read_vertex = |rd: &mut MeshReader<'_>, value: &mut dyn FnMut(&mut MeshReader<'_>) -> Option<[f64; 3]>| {
                        let p = rd.point()?;
                        let c = value(rd)?;
                        rd.bits.align();
                        Some(Vertex { p: dev(p), c })
                    };
                    let Some(v) = read_vertex(&mut rd, &mut value) else { break };
                    let t = match (flag, last) {
                        (1, Some([_, b, c])) => [b, c, v],
                        (2, Some([a, _, c])) => [a, c, v],
                        _ => {
                            let mut more = [v; 2];
                            let mut ok = true;
                            for slot in more.iter_mut() {
                                if rd.flag().is_none() {
                                    ok = false;
                                    break;
                                }
                                match read_vertex(&mut rd, &mut value) {
                                    Some(x) => *slot = x,
                                    None => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            if !ok {
                                break;
                            }
                            [v, more[0], more[1]]
                        }
                    };
                    tri(&mut buf, t);
                    last = Some(t);
                }
            }
            5 => {
                let per_row = dict_num(doc, dict, b"VerticesPerRow").unwrap_or(0.0);
                if !(2.0..=1e6).contains(&per_row) {
                    return None;
                }
                let per_row = per_row as usize;
                let mut prev: Vec<Vertex> = Vec::new();
                let mut row: Vec<Vertex> = Vec::with_capacity(per_row);
                'rows: loop {
                    row.clear();
                    for _ in 0..per_row {
                        let Some(p) = rd.point() else { break 'rows };
                        let Some(c) = value(&mut rd) else { break 'rows };
                        row.push(Vertex { p: dev(p), c });
                    }
                    if prev.len() == per_row {
                        for k in 0..per_row - 1 {
                            tri(&mut buf, [prev[k], prev[k + 1], row[k]]);
                            tri(&mut buf, [prev[k + 1], row[k + 1], row[k]]);
                        }
                    }
                    std::mem::swap(&mut prev, &mut row);
                }
            }
            _ => {
                let tensor = ty == 7;
                let mut prev: Option<([Point; 16], [[f64; 3]; 4])> = None;
                while rd.bits.has(8) {
                    let Some(flag) = rd.flag() else { break };
                    let mut pts = [Point::new(0.0, 0.0); 16];
                    let mut cols = [[0.0; 3]; 4];
                    let (first_pt, first_col) = match (flag, &prev) {
                        (1..=3, Some((pp, pc))) => {
                            let (pi, ci) = match flag {
                                1 => ([3, 4, 5, 6], [1, 2]),
                                2 => ([6, 7, 8, 9], [2, 3]),
                                _ => ([9, 10, 11, 0], [3, 0]),
                            };
                            for k in 0..4 {
                                pts[k] = pp[pi[k]];
                            }
                            cols[0] = pc[ci[0]];
                            cols[1] = pc[ci[1]];
                            (4, 2)
                        }
                        _ => (0, 0),
                    };
                    let total = if tensor { 16 } else { 12 };
                    let mut ok = true;
                    for slot in pts.iter_mut().take(total).skip(first_pt) {
                        match rd.point() {
                            Some(p) => *slot = p,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    for slot in cols.iter_mut().skip(first_col) {
                        match value(&mut rd) {
                            Some(c) => *slot = c,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    rd.bits.align();
                    if !ok {
                        break;
                    }
                    if !tensor {
                        coons_interior(&mut pts);
                    }
                    self.patch(&pts, &cols, &m, &mut |v| tri(&mut buf, v));
                    prev = Some((pts, cols));
                    if count.get() > MAX_TRIANGLES {
                        break;
                    }
                }
            }
        }
        if count.get() > MAX_TRIANGLES {
            self.warn("A shading has too many parts; only the first were drawn.");
        }
        Some(MeshShader { rect: area, data: buf })
    }

    /// Splits a tensor patch (points in stream order, shading space) into
    /// device-space triangles.
    fn patch(&self, pts: &[Point; 16], cols: &[[f64; 3]; 4], m: &Matrix, emit: &mut dyn FnMut([Vertex; 3])) {
        let mut grid = [[Point::new(0.0, 0.0); 4]; 4];
        for (k, &(i, j)) in PATCH_ORDER.iter().enumerate() {
            grid[i][j] = m.transform_point(pts[k]);
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in grid.iter().flatten() {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        let size = (x1 - x0).max(y1 - y0);
        if !size.is_finite() {
            return;
        }
        let n = ((size / 4.0).ceil() as usize).clamp(2, 40);
        let at = |u: f64, v: f64| -> Vertex {
            let bu = bernstein(u);
            let bv = bernstein(v);
            let mut p = Point::new(0.0, 0.0);
            for i in 0..4 {
                for j in 0..4 {
                    let w = bu[i] * bv[j];
                    p.x += grid[i][j].x * w;
                    p.y += grid[i][j].y * w;
                }
            }
            // Corner colours: c1 (0,0), c2 (0,1), c3 (1,1), c4 (1,0).
            let c = [0, 1, 2]
                .map(|k| (1.0 - u) * (1.0 - v) * cols[0][k] + (1.0 - u) * v * cols[1][k] + u * v * cols[2][k] + u * (1.0 - v) * cols[3][k]);
            Vertex { p, c }
        };
        let mut prev_row: Vec<Vertex> = (0..=n).map(|j| at(0.0, j as f64 / n as f64)).collect();
        let mut row: Vec<Vertex> = Vec::with_capacity(n + 1);
        for i in 1..=n {
            let u = i as f64 / n as f64;
            row.clear();
            row.extend((0..=n).map(|j| at(u, j as f64 / n as f64)));
            for j in 0..n {
                emit([prev_row[j], prev_row[j + 1], row[j]]);
                emit([prev_row[j + 1], row[j + 1], row[j]]);
            }
            std::mem::swap(&mut prev_row, &mut row);
        }
    }

    /// Renders one cell of a tiling pattern (§8.7.3.2), cached per page.
    fn tile(&mut self, key_obj: &'a Object, s: &'a Stream, m: Matrix, rgb: [f32; 3]) -> Result<Option<Rc<Tile>>> {
        let doc = self.doc;
        let d = &s.dict;
        let uncoloured = d.get(b"PaintType").map(|t| doc.resolve(t)).and_then(Object::as_int) == Some(2);
        let okey = obj_key(doc, key_obj);
        let key: TileKey = (
            okey,
            [m.a, m.b, m.c, m.d, m.e, m.f].map(f64::to_bits),
            if uncoloured { rgb.map(f32::to_bits) } else { [0; 3] },
        );
        if let Some((_, t)) = self.tiles.iter().find(|(k, _)| *k == key) {
            return Ok(Some(t.clone()));
        }
        if self.active.contains(&okey) {
            return Ok(None);
        }
        let Some(bbox) = rect_obj(doc, d.get(b"BBox")) else {
            return Ok(None);
        };
        let xstep = dict_num(doc, d, b"XStep").map(f64::abs).filter(|v| *v > 1e-9);
        let ystep = dict_num(doc, d, b"YStep").map(f64::abs).filter(|v| *v > 1e-9);
        let (Some(xs), Some(ys)) = (xstep, ystep) else {
            self.warn("A pattern has no step and was not drawn.");
            return Ok(None);
        };
        let vx = m.transform_vector(Point::new(xs, 0.0));
        let vy = m.transform_vector(Point::new(0.0, ys));
        let mut tw = vx.x.hypot(vx.y).ceil().clamp(1.0, MAX_TILE_SIDE);
        let mut th = vy.x.hypot(vy.y).ceil().clamp(1.0, MAX_TILE_SIDE);
        if !tw.is_finite() || !th.is_finite() {
            return Ok(None);
        }
        while (tw * th) as usize > MAX_TILE_PIXELS {
            tw = (tw / 2.0).ceil();
            th = (th / 2.0).ceil();
        }
        let (tw, th) = (tw as u32, th as u32);
        let Some(inv) = m.invert() else { return Ok(None) };
        let data = match doc.decode_stream(s) {
            Ok(d) => d,
            Err(e) => {
                self.warn(format!("A pattern could not be read: {e}"));
                return Ok(None);
            }
        };
        let ops = content::parse(&data).unwrap_or_default();
        let canvas = match Canvas::new(tw, th) {
            Ok(c) => c,
            Err(e) => {
                self.warn(format!("A pattern was not drawn: {e}"));
                return Ok(None);
            }
        };
        let saved = std::mem::replace(&mut self.canvas, canvas);
        let to_tile = Matrix::scale(tw as f64 / xs, th as f64 / ys);
        let res = doc.resolve_dict(d.get(b"Resources"));
        let range = |lo: f64, hi: f64, step: f64| {
            let k0 = (-hi / step).floor() as i64;
            let k1 = (1.0 - lo / step).ceil() as i64;
            (k0.max(-4), k1.min(4))
        };
        let (kx0, kx1) = range(bbox.x0, bbox.x1, xs);
        let (ky0, ky1) = range(bbox.y0, bbox.y1, ys);
        self.active.push(okey);
        let mut result = Ok(());
        'outer: for ky in ky0..=ky1 {
            for kx in kx0..=kx1 {
                let ctm = Matrix::translate(kx as f64 * xs, ky as f64 * ys).concat(&to_tile);
                let mut clip = self.canvas.full_clip();
                let mut p = Path::new();
                p.rect(bbox.x0, bbox.y0, bbox.x1 - bbox.x0, bbox.y1 - bbox.y0);
                if let Ok(c) = clip.intersect_path(&p, &ctm, FillRule::NonZero, true) {
                    clip = c;
                }
                if clip.is_empty() {
                    continue;
                }
                let mut gs = self.new_state(ctm, clip);
                if uncoloured {
                    gs.fill.rgb = rgb;
                    gs.stroke.rgb = rgb;
                }
                let mut frame = Frame::new(res, ctm, uncoloured);
                result = self.run(&ops, &mut gs, &mut frame);
                if result.is_err() {
                    break 'outer;
                }
            }
        }
        self.active.pop();
        let tile_canvas = std::mem::replace(&mut self.canvas, saved);
        result?;
        let px: Vec<[u8; 4]> = tile_canvas.data().chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        let tile = Rc::new(Tile {
            w: tw as usize,
            h: th as usize,
            data: px,
            xstep: xs,
            ystep: ys,
            inv,
        });
        if self.tiles.len() >= MAX_TILES {
            self.tiles.remove(0);
        }
        self.tiles.push((key, tile.clone()));
        Ok(Some(tile))
    }
}

/// The four inner points of a Coons patch (§8.7.4.5.7, as a tensor patch).
fn coons_interior(pts: &mut [Point; 16]) {
    let g = |i: usize, j: usize| {
        let k = PATCH_ORDER.iter().position(|&(a, b)| a == i && b == j).unwrap_or(0);
        pts[k]
    };
    let combo = |terms: &[(f64, Point)]| {
        let mut p = Point::new(0.0, 0.0);
        for (w, q) in terms {
            p.x += w * q.x / 9.0;
            p.y += w * q.y / 9.0;
        }
        p
    };
    let (p00, p01, p02, p03) = (g(0, 0), g(0, 1), g(0, 2), g(0, 3));
    let (p10, p13, p20, p23) = (g(1, 0), g(1, 3), g(2, 0), g(2, 3));
    let (p30, p31, p32, p33) = (g(3, 0), g(3, 1), g(3, 2), g(3, 3));
    let p11 = combo(&[
        (-4.0, p00),
        (6.0, p01),
        (6.0, p10),
        (-2.0, p03),
        (-2.0, p30),
        (3.0, p31),
        (3.0, p13),
        (-1.0, p33),
    ]);
    let p12 = combo(&[
        (-4.0, p03),
        (6.0, p02),
        (6.0, p13),
        (-2.0, p00),
        (-2.0, p33),
        (3.0, p32),
        (3.0, p10),
        (-1.0, p30),
    ]);
    let p21 = combo(&[
        (-4.0, p30),
        (6.0, p31),
        (6.0, p20),
        (-2.0, p33),
        (-2.0, p00),
        (3.0, p01),
        (3.0, p23),
        (-1.0, p03),
    ]);
    let p22 = combo(&[
        (-4.0, p33),
        (6.0, p32),
        (6.0, p23),
        (-2.0, p30),
        (-2.0, p03),
        (3.0, p02),
        (3.0, p20),
        (-1.0, p00),
    ]);
    pts[12] = p11;
    pts[13] = p12;
    pts[14] = p22;
    pts[15] = p21;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_fill_interpolates() {
        let rect = IRect::new(0, 0, 10, 10);
        let mut buf = vec![[0u8; 4]; 100];
        let v = |x: f64, y: f64, c: [f64; 3]| Vertex { p: Point::new(x, y), c };
        let map = ColorMap { lut: None };
        fill_triangle(
            &mut buf,
            &rect,
            [
                v(0.0, 0.0, [1.0, 0.0, 0.0]),
                v(10.0, 0.0, [0.0, 1.0, 0.0]),
                v(0.0, 10.0, [0.0, 0.0, 1.0]),
            ],
            &map,
        );
        // Near the red corner.
        let c = buf[0];
        assert!(c[0] > 200 && c[3] == 255, "{c:?}");
        // Outside the triangle.
        assert_eq!(buf[99], [0; 4]);
    }

    #[test]
    fn coons_of_a_flat_square_is_flat() {
        // Edges of the unit square in stream order with straight sides.
        let mut pts = [Point::new(0.0, 0.0); 16];
        for (k, &(i, j)) in PATCH_ORDER.iter().enumerate().take(12) {
            pts[k] = Point::new(i as f64 / 3.0, j as f64 / 3.0);
        }
        coons_interior(&mut pts);
        assert!((pts[12].x - 1.0 / 3.0).abs() < 1e-9 && (pts[12].y - 1.0 / 3.0).abs() < 1e-9);
        assert!((pts[14].x - 2.0 / 3.0).abs() < 1e-9 && (pts[14].y - 2.0 / 3.0).abs() < 1e-9);
    }
}
