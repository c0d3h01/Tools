//! The canvas: layers, drawing calls and compositing.

use crate::blend::{composite_f, from_f, over_u8, to_f, BlendMode};
use crate::clip::{mul255, Clip, Mask};
use crate::geom::{IRect, Matrix, Point, Rect};
use crate::image::{BitMask, Filter, ImageDraw, Sampler};
use crate::paint::{premul, Color, Paint, Prepared};
use crate::path::{flatten, FillRule, Path, Polylines};
use crate::raster::Rasterizer;
use crate::stroke::{stroke_polygons, StrokeOptions, StrokeStyle, TOLERANCE};
use crate::Error;

/// Most pixels a canvas, layer or mask may have.
pub(crate) const MAX_PIXELS: usize = 1 << 26;
/// Longest canvas side.
const MAX_SIDE: u32 = 32768;
/// Most layers (the page plus nested groups).
const MAX_LAYERS: usize = 64;

/// Per-call drawing parameters that come from the PDF graphics state.
#[derive(Debug, Clone, Copy)]
pub struct DrawState<'a> {
    /// The current clip.
    pub clip: &'a Clip,
    /// Blend mode (`BM`).
    pub blend: BlendMode,
    /// Constant opacity (`CA` for strokes, `ca` for everything else), 0..1.
    pub alpha: f32,
    /// Soft mask (`SMask` in the graphics state), from [`Canvas::pop_group_to_mask`].
    pub soft_mask: Option<&'a Mask>,
    /// Anti-aliasing. Off thresholds coverage at one half (PDF shading
    /// `AntiAlias false`, or to avoid seams between abutting shapes).
    pub anti_alias: bool,
}

impl<'a> DrawState<'a> {
    /// Normal blending, full opacity, no soft mask, anti-aliased.
    pub fn new(clip: &'a Clip) -> DrawState<'a> {
        DrawState {
            clip,
            blend: BlendMode::Normal,
            alpha: 1.0,
            soft_mask: None,
            anti_alias: true,
        }
    }
}

/// How a transparency group is set up (§11.4.7, §11.6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupOptions {
    /// Start from a transparent layer instead of the backdrop.
    pub isolated: bool,
    /// Each object composites with the group's initial backdrop and
    /// replaces earlier objects in the group where it has shape.
    pub knockout: bool,
    /// Device pixels the group can touch (its `BBox` under the CTM, rounded
    /// out); `None` means the whole current layer. Smaller is faster.
    pub bounds: Option<IRect>,
}

/// What a soft mask is computed from (§11.5.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MaskKind {
    /// The group's alpha.
    Alpha,
    /// The luminosity of the group composited over an opaque backdrop colour
    /// (`BC`, as RGB 0..1).
    Luminosity {
        /// The backdrop colour.
        backdrop: [f32; 3],
    },
}

struct Layer {
    rect: IRect,
    data: Vec<u8>,
    knockout: bool,
    /// Group alpha, for non-isolated groups.
    group_alpha: Option<Vec<u8>>,
}

impl Layer {
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let r = &self.rect;
        if x < r.x0 || y < r.y0 || x >= r.x1 || y >= r.y1 {
            return None;
        }
        Some((y - r.y0) as usize * r.width() as usize + (x - r.x0) as usize)
    }

    fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        self.index(x, y)
            .and_then(|i| self.data.get(i * 4..i * 4 + 4))
            .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
    }
}

/// Where the source colours of a span come from.
enum Src<'s> {
    Paint(Prepared<'s>),
    Image { color: Sampler<'s>, smask: Option<Sampler<'s>> },
    Stencil { paint: Prepared<'s>, mask: Sampler<'s> },
}

impl Src<'_> {
    fn solid(&self) -> Option<[u8; 4]> {
        match self {
            Src::Paint(Prepared::Solid(c)) => Some(*c),
            _ => None,
        }
    }

    /// Fills `out` and may reduce `shape` (stencil masks).
    fn row(&self, x0: i32, y: i32, out: &mut [[u8; 4]], fbuf: &mut [[f32; 4]], shape: &mut [u8]) {
        match self {
            Src::Paint(p) => p.row(x0, y, out),
            Src::Image { color, smask } => {
                color.row(x0, y, fbuf);
                for (o, f) in out.iter_mut().zip(fbuf.iter()) {
                    *o = from_f(*f);
                }
                if let Some(m) = smask {
                    m.row(x0, y, fbuf);
                    for (o, f) in out.iter_mut().zip(fbuf.iter()) {
                        let a = (f[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        *o = o.map(|v| mul255(v, a));
                    }
                }
            }
            Src::Stencil { paint, mask } => {
                paint.row(x0, y, out);
                mask.row(x0, y, fbuf);
                for (s, f) in shape.iter_mut().zip(fbuf.iter()) {
                    *s = mul255(*s, (f[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                }
            }
        }
    }
}

/// A premultiplied RGBA8 drawing surface with a stack of transparency layers.
///
/// ```
/// use tools_raster::{Canvas, Clip, Color, DrawState, FillRule, Matrix, Paint, Path};
/// # fn main() -> Result<(), tools_raster::Error> {
/// let mut canvas = Canvas::new(100, 100)?;
/// canvas.fill_all(Color::WHITE);
/// let clip = Clip::new(100, 100);
/// let mut star = Path::new();
/// star.move_to(50.0, 5.0);
/// for k in 1..5 {
///     let a = k as f64 * 4.0 * std::f64::consts::PI / 5.0;
///     star.line_to(50.0 + 45.0 * a.sin(), 50.0 - 45.0 * a.cos());
/// }
/// star.close();
/// canvas.fill_path(&star, &Matrix::identity(), FillRule::EvenOdd, &Paint::Solid(Color::BLACK), &DrawState::new(&clip))?;
/// assert_eq!(canvas.pixel(50, 50), [255, 255, 255, 255]); // the centre is outside under even-odd
/// assert_eq!(canvas.pixel(50, 15), [0, 0, 0, 255]);
/// # Ok(())
/// # }
/// ```
pub struct Canvas {
    width: u32,
    height: u32,
    layers: Vec<Layer>,
    raster: Rasterizer,
    lines: Polylines,
    shape: Vec<u8>,
    cov: Vec<u8>,
    paint_buf: Vec<[u8; 4]>,
    fbuf: Vec<[f32; 4]>,
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("layers", &self.layers.len())
            .finish()
    }
}

fn to_rect(r: &IRect) -> Rect {
    Rect {
        x0: r.x0 as f64,
        y0: r.y0 as f64,
        x1: r.x1 as f64,
        y1: r.y1 as f64,
    }
}

fn check_alpha(a: f32) -> Result<u8, Error> {
    if !a.is_finite() {
        return Err(Error::NonFinite);
    }
    Ok((a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

impl Canvas {
    /// A transparent canvas. Width and height must be 1..=32768 with at
    /// most 2^26 pixels.
    pub fn new(width: u32, height: u32) -> Result<Canvas, Error> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || width as usize * height as usize > MAX_PIXELS {
            return Err(Error::BadSize);
        }
        let n = width as usize * height as usize * 4;
        let w = width as usize;
        Ok(Canvas {
            width,
            height,
            layers: vec![Layer {
                rect: IRect::from_size(width, height),
                data: vec![0; n],
                knockout: false,
                group_alpha: None,
            }],
            raster: Rasterizer::default(),
            lines: Polylines::default(),
            shape: vec![0; w],
            cov: vec![0; w],
            paint_buf: vec![[0; 4]; w],
            fbuf: vec![[0.0; 4]; w],
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// A clip that lets everything through.
    pub fn full_clip(&self) -> Clip {
        Clip::new(self.width, self.height)
    }

    /// Number of open groups.
    pub fn group_depth(&self) -> usize {
        self.layers.len() - 1
    }

    /// The page's pixels, premultiplied RGBA, row by row. Only meaningful
    /// when no group is open.
    pub fn data(&self) -> &[u8] {
        self.layers.first().map_or(&[], |l| &l.data)
    }

    /// One premultiplied pixel of the page (transparent outside).
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        self.layers.first().map_or([0; 4], |l| l.pixel(x, y))
    }

    /// The page as straight-alpha RGBA.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = self.data().to_vec();
        for p in out.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for v in &mut p[..3] {
                    *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// The page as RGB over a white background.
    pub fn to_rgb8_on_white(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width as usize * self.height as usize * 3);
        for p in self.data().chunks_exact(4) {
            let k = 255 - p[3];
            out.extend_from_slice(&[p[0].saturating_add(k), p[1].saturating_add(k), p[2].saturating_add(k)]);
        }
        out
    }

    /// Sets every pixel of the current layer to a colour (no blending).
    pub fn fill_all(&mut self, color: Color) {
        let c = color.to_premul();
        if let Some(l) = self.layers.last_mut() {
            for p in l.data.chunks_exact_mut(4) {
                p.copy_from_slice(&c);
            }
        }
    }

    fn target(&self, state: &DrawState<'_>) -> IRect {
        self.layers
            .last()
            .map_or(IRect::default(), |l| l.rect)
            .intersect(&state.clip.bounds())
    }

    /// Fills a path (`f`, `f*`).
    pub fn fill_path(&mut self, path: &Path, ctm: &Matrix, rule: FillRule, paint: &Paint<'_>, state: &DrawState<'_>) -> Result<(), Error> {
        let src = Src::Paint(Prepared::new(paint)?);
        let target = self.target(state);
        flatten(path, ctm, TOLERANCE, Some(to_rect(&target)), &mut self.lines)?;
        if target.is_empty() {
            return Ok(());
        }
        self.raster.reset(target);
        self.raster.add_polylines(&self.lines)?;
        self.render(rule, &src, state)
    }

    /// Strokes a path (`S`).
    pub fn stroke_path(
        &mut self,
        path: &Path,
        ctm: &Matrix,
        style: &StrokeStyle,
        opts: &StrokeOptions,
        paint: &Paint<'_>,
        state: &DrawState<'_>,
    ) -> Result<(), Error> {
        let src = Src::Paint(Prepared::new(paint)?);
        let target = self.target(state);
        self.raster.reset(target);
        let raster = &mut self.raster;
        stroke_polygons(path, ctm, style, opts, |pts| raster.add_polygon(pts))?;
        if target.is_empty() {
            return Ok(());
        }
        self.render(FillRule::NonZero, &src, state)
    }

    /// Paints the whole clip region (`sh`).
    pub fn paint(&mut self, paint: &Paint<'_>, state: &DrawState<'_>) -> Result<(), Error> {
        let src = Src::Paint(Prepared::new(paint)?);
        let target = self.target(state);
        if target.is_empty() {
            return Ok(());
        }
        self.raster.reset(target);
        let r = to_rect(&target);
        self.raster.add_polygon(&[
            Point::new(r.x0, r.y0),
            Point::new(r.x1, r.y0),
            Point::new(r.x1, r.y1),
            Point::new(r.x0, r.y1),
        ])?;
        self.render(FillRule::NonZero, &src, state)
    }

    fn add_unit_parallelogram(&mut self, w: u32, h: u32, m: &Matrix) -> Result<(), Error> {
        let (w, h) = (w as f64, h as f64);
        let pts = [Point::new(0.0, 0.0), Point::new(w, 0.0), Point::new(w, h), Point::new(0.0, h)].map(|p| m.transform_point(p));
        self.raster.add_polygon(&pts)
    }

    /// Draws an image (`Do` with an image XObject, or an inline image).
    pub fn draw_image(&mut self, draw: &ImageDraw<'_>, state: &DrawState<'_>) -> Result<(), Error> {
        if !draw.matrix.is_finite() {
            return Err(Error::NonFinite);
        }
        let Some(color) = Sampler::image(draw.image, &draw.matrix, draw.filter)? else {
            return Ok(());
        };
        let smask = match draw.soft_mask {
            Some(sm) => {
                let to_img = Matrix::scale(
                    draw.image.width as f64 / sm.width.max(1) as f64,
                    draw.image.height as f64 / sm.height.max(1) as f64,
                );
                Sampler::image(sm, &to_img.concat(&draw.matrix), draw.filter)?
            }
            None => None,
        };
        let src = Src::Image { color, smask };
        let target = self.target(state);
        if target.is_empty() {
            return Ok(());
        }
        self.raster.reset(target);
        self.add_unit_parallelogram(draw.image.width, draw.image.height, &draw.matrix)?;
        self.render(FillRule::NonZero, &src, state)
    }

    /// Paints `paint` through a 1-bit stencil mask (an image mask), with
    /// `matrix` mapping mask pixel space to device space as for images.
    pub fn draw_image_mask(
        &mut self,
        mask: &BitMask<'_>,
        matrix: &Matrix,
        filter: Filter,
        paint: &Paint<'_>,
        state: &DrawState<'_>,
    ) -> Result<(), Error> {
        if !matrix.is_finite() {
            return Err(Error::NonFinite);
        }
        let paint = Prepared::new(paint)?;
        let Some(sampler) = Sampler::bits(*mask, matrix, filter)? else {
            return Ok(());
        };
        let src = Src::Stencil { paint, mask: sampler };
        let target = self.target(state);
        if target.is_empty() {
            return Ok(());
        }
        self.raster.reset(target);
        self.add_unit_parallelogram(mask.width, mask.height, matrix)?;
        self.render(FillRule::NonZero, &src, state)
    }

    fn render(&mut self, rule: FillRule, src: &Src<'_>, state: &DrawState<'_>) -> Result<(), Error> {
        let alpha = check_alpha(state.alpha)?;
        let Canvas {
            raster,
            layers,
            shape,
            cov,
            paint_buf,
            fbuf,
            ..
        } = self;
        let n_layers = layers.len();
        let (lower, top) = layers.split_at_mut(n_layers - 1);
        let Some(target) = top.first_mut() else { return Ok(()) };
        let parent = lower.last();
        let solid = src.solid();
        raster.render(rule, state.anti_alias, |y, x, c| {
            let n = c.len();
            let (Some(sh), Some(cv), Some(pb), Some(fb)) =
                (shape.get_mut(..n), cov.get_mut(..n), paint_buf.get_mut(..n), fbuf.get_mut(..n))
            else {
                return;
            };
            sh.copy_from_slice(c);
            if let Some(m) = state.clip.mask() {
                m.apply(y, x, sh);
            }
            if solid.is_none() {
                src.row(x, y, pb, fb, sh);
            }
            cv.copy_from_slice(sh);
            if let Some(m) = state.soft_mask {
                m.apply(y, x, cv);
            }
            if alpha != 255 {
                cv.iter_mut().for_each(|v| *v = mul255(*v, alpha));
            }
            let row = match solid {
                Some(s) => Row::Solid(s),
                None => Row::Pixels(pb),
            };
            composite_row(target, parent, y, x, cv, sh, row, state.blend);
        });
        Ok(())
    }

    /// Starts a transparency group: drawing goes to a new layer until
    /// [`Canvas::pop_group`] or [`Canvas::pop_group_to_mask`].
    pub fn push_group(&mut self, opts: &GroupOptions) -> Result<(), Error> {
        if self.layers.len() >= MAX_LAYERS {
            return Err(Error::TooDeep);
        }
        let Some(parent) = self.layers.last() else {
            return Err(Error::NoGroup);
        };
        let rect = opts.bounds.map_or(parent.rect, |b| b.intersect(&parent.rect));
        let rect = if rect.is_empty() { IRect::default() } else { rect };
        let (w, h) = (rect.width() as usize, rect.height() as usize);
        let mut data = vec![0u8; w * h * 4];
        if !opts.isolated {
            for y in 0..h {
                let py = rect.y0 + y as i32;
                if let (Some(pi), Some(dst)) = (parent.index(rect.x0, py), data.get_mut(y * w * 4..(y + 1) * w * 4)) {
                    if let Some(src) = parent.data.get(pi * 4..pi * 4 + w * 4) {
                        dst.copy_from_slice(src);
                    }
                }
            }
        }
        let group_alpha = (!opts.isolated).then(|| vec![0u8; w * h]);
        self.layers.push(Layer {
            rect,
            data,
            knockout: opts.knockout,
            group_alpha,
        });
        Ok(())
    }

    /// Ends the current group and composites it onto the layer below with
    /// the state's blend mode, opacity, soft mask and clip.
    pub fn pop_group(&mut self, state: &DrawState<'_>) -> Result<(), Error> {
        if self.layers.len() < 2 {
            return Err(Error::NoGroup);
        }
        let alpha = check_alpha(state.alpha)?;
        let Some(layer) = self.layers.pop() else {
            return Err(Error::NoGroup);
        };
        let n_layers = self.layers.len();
        let (lower, top) = self.layers.split_at_mut(n_layers - 1);
        let Some(target) = top.first_mut() else {
            return Err(Error::NoGroup);
        };
        let parent = lower.last();
        let rect = layer.rect.intersect(&state.clip.bounds()).intersect(&target.rect);
        if rect.is_empty() {
            return Ok(());
        }
        let w = rect.width() as usize;
        let lw = layer.rect.width() as usize;
        let mut src = vec![[0u8; 4]; w];
        let mut shape = vec![0u8; w];
        let mut cov = vec![0u8; w];
        for y in rect.y0..rect.y1 {
            let base = (y - layer.rect.y0) as usize * lw + (rect.x0 - layer.rect.x0) as usize;
            for (i, s) in src.iter_mut().enumerate() {
                let p = layer
                    .data
                    .get((base + i) * 4..(base + i) * 4 + 4)
                    .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]]);
                *s = match &layer.group_alpha {
                    None => p,
                    Some(ga) => {
                        let ag = ga.get(base + i).copied().unwrap_or(0);
                        remove_backdrop(p, target.pixel(rect.x0 + i as i32, y), ag)
                    }
                };
            }
            shape.fill(255);
            if let Some(m) = state.clip.mask() {
                m.apply(y, rect.x0, &mut shape);
            }
            cov.copy_from_slice(&shape);
            if let Some(m) = state.soft_mask {
                m.apply(y, rect.x0, &mut cov);
            }
            if alpha != 255 {
                cov.iter_mut().for_each(|v| *v = mul255(*v, alpha));
            }
            composite_row(target, parent, y, rect.x0, &cov, &shape, Row::Pixels(&src), state.blend);
        }
        Ok(())
    }

    /// Ends the current group and turns it into a soft mask instead of
    /// drawing it. `transfer` is the soft mask's `TR` function on 0..1.
    pub fn pop_group_to_mask(&mut self, kind: MaskKind, transfer: Option<&dyn Fn(f32) -> f32>) -> Result<Mask, Error> {
        if self.layers.len() < 2 {
            return Err(Error::NoGroup);
        }
        let Some(layer) = self.layers.pop() else {
            return Err(Error::NoGroup);
        };
        let lut: Vec<u8> = (0..256)
            .map(|i| {
                let v = i as f32 / 255.0;
                let t = transfer.map_or(v, |f| f(v));
                if t.is_finite() {
                    (t.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
                } else {
                    0
                }
            })
            .collect();
        let tr = |v: u8| lut.get(v as usize).copied().unwrap_or(v);
        let lum = |r: f32, g: f32, b: f32| -> u8 { ((0.30 * r + 0.59 * g + 0.11 * b).clamp(0.0, 1.0) * 255.0 + 0.5) as u8 };
        let n = layer.rect.width() as usize * layer.rect.height() as usize;
        let mut data = Vec::with_capacity(n);
        let outside = match kind {
            MaskKind::Alpha => {
                for i in 0..n {
                    let a = match &layer.group_alpha {
                        Some(ga) => ga.get(i).copied().unwrap_or(0),
                        None => layer.data.get(i * 4 + 3).copied().unwrap_or(0),
                    };
                    data.push(tr(a));
                }
                tr(0)
            }
            MaskKind::Luminosity { backdrop } => {
                let bc = backdrop.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
                for px in layer.data.chunks_exact(4) {
                    let p = to_f([px[0], px[1], px[2], px[3]]);
                    let k = 1.0 - p[3];
                    data.push(tr(lum(p[0] + bc[0] * k, p[1] + bc[1] * k, p[2] + bc[2] * k)));
                }
                tr(lum(bc[0], bc[1], bc[2]))
            }
        };
        Mask::from_data(layer.rect, data, outside)
    }
}

/// §11.4.8: the group's own colour, without the backdrop it was drawn on.
fn remove_backdrop(p: [u8; 4], backdrop: [u8; 4], ag: u8) -> [u8; 4] {
    if ag == 0 {
        return [0; 4];
    }
    let pn = to_f(p);
    let b = to_f(backdrop);
    let ag = ag as f32 / 255.0;
    let a0 = b[3];
    let mut out = [0.0f32; 4];
    for k in 0..3 {
        let cn = if pn[3] > 0.0 { pn[k] / pn[3] } else { 0.0 };
        let c0 = if a0 > 0.0 { b[k] / a0 } else { 0.0 };
        let c = (cn + (cn - c0) * (a0 / ag - a0)).clamp(0.0, 1.0);
        out[k] = c;
    }
    out[3] = ag;
    premul(out)
}

enum Row<'a> {
    Solid([u8; 4]),
    Pixels(&'a [[u8; 4]]),
}

/// Composites one span into `target`. `cov` is shape × opacity, `shape` is
/// shape alone (used by knockout groups).
#[allow(clippy::too_many_arguments)]
fn composite_row(target: &mut Layer, parent: Option<&Layer>, y: i32, x0: i32, cov: &[u8], shape: &[u8], row: Row<'_>, blend: BlendMode) {
    let Some(start) = target.index(x0, y) else { return };
    let row_end = start + (target.rect.x1 - x0).max(0) as usize;
    let n = cov.len().min(row_end - start);
    let Some(dst) = target.data.get_mut(start * 4..(start + n) * 4) else {
        return;
    };
    let mut ga = target.group_alpha.as_mut().and_then(|g| g.get_mut(start..start + n));
    let src_at = |i: usize| match &row {
        Row::Solid(s) => *s,
        Row::Pixels(p) => p.get(i).copied().unwrap_or([0; 4]),
    };
    if target.knockout {
        for (i, d) in dst.chunks_exact_mut(4).enumerate() {
            let sh = shape.get(i).copied().unwrap_or(0);
            if sh == 0 {
                continue;
            }
            let c = cov.get(i).copied().unwrap_or(0) as f32;
            let opacity = c / sh as f32;
            let s = to_f(src_at(i)).map(|v| v * opacity);
            let init = match (&ga, parent) {
                (Some(_), Some(p)) => to_f(p.pixel(x0 + i as i32, y)),
                _ => [0.0; 4],
            };
            let r = composite_f(blend, init, s);
            let f = sh as f32 / 255.0;
            let cur = to_f([d[0], d[1], d[2], d[3]]);
            let out = from_f([0, 1, 2, 3].map(|k| cur[k] + (r[k] - cur[k]) * f));
            d.copy_from_slice(&out);
            if let Some(g) = ga.as_mut().and_then(|g| g.get_mut(i)) {
                let gv = *g as f32 / 255.0;
                *g = ((gv + (s[3] - gv) * f).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        return;
    }
    if let (Row::Solid(s), BlendMode::Normal, None) = (&row, blend, &ga) {
        // Solid source-over: the scaled colour only changes with coverage.
        let s = *s;
        let (mut last, mut ss, mut k) = (255u8, s, 255 - s[3]);
        for (d, &c) in dst.chunks_exact_mut(4).zip(cov) {
            if c == 0 {
                continue;
            }
            if c != last {
                last = c;
                ss = s.map(|v| mul255(v, c));
                k = 255 - ss[3];
            }
            if k == 0 {
                d.copy_from_slice(&ss);
            } else {
                for (dv, sv) in d.iter_mut().zip(ss) {
                    *dv = sv.saturating_add(mul255(*dv, k));
                }
            }
        }
        return;
    }
    for (i, d) in dst.chunks_exact_mut(4).enumerate() {
        let c = cov.get(i).copied().unwrap_or(0);
        if c == 0 {
            continue;
        }
        let s = src_at(i);
        if blend == BlendMode::Normal {
            over_u8(d, s, c);
        } else {
            let sf = to_f(s).map(|v| v * (c as f32 / 255.0));
            let out = from_f(composite_f(blend, to_f([d[0], d[1], d[2], d[3]]), sf));
            d.copy_from_slice(&out);
        }
        if let Some(g) = ga.as_mut().and_then(|g| g.get_mut(i)) {
            let sa = mul255(s[3], c);
            *g = sa.saturating_add(mul255(*g, 255 - sa));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_limits() {
        assert_eq!(Canvas::new(0, 10).unwrap_err(), Error::BadSize);
        assert_eq!(Canvas::new(40000, 10).unwrap_err(), Error::BadSize);
        assert_eq!(Canvas::new(10000, 10000).unwrap_err(), Error::BadSize);
        assert!(Canvas::new(8192, 8192).is_ok());
    }

    #[test]
    fn remove_backdrop_recovers_source() {
        // Backdrop opaque grey, group content: red at alpha 0.5 composited over it.
        let b = [128, 128, 128, 255];
        let s = [128, 0, 0, 128];
        let mut p = b;
        over_u8(&mut p, s, 255);
        let r = remove_backdrop(p, b, 128);
        assert!((r[0] as i32 - 128).abs() <= 2 && r[1] <= 2 && r[3] == 128, "{r:?}");
    }
}
