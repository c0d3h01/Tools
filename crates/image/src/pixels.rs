//! Pixel work on straight (non-premultiplied) RGBA8 buffers: trim detection,
//! transparency checks, flattening, cropping, resizing, rotating, flipping and
//! palette reduction for lossy PNG.
//!
//! This replaces the canvas steps in the site's `src/engine/tools/photo.ts`
//! (`drawImage` scaling and rotation, `hasAlpha`, `flatten`, `trimBox` and the
//! `pngColors` quantisation that UPNG did), so decoders can hand pixels
//! straight in and encoders can take them straight out.
//!
//! Every function here expects `data.len() == width * height * 4`, rows top to
//! bottom with no padding, and panics if that does not hold. Build images with
//! [`Rgba::new`] to check it up front.
//!
//! # Filtering
//!
//! Resampling ([`resize`] and arbitrary-angle [`rotate`]) works in linear
//! light with premultiplied alpha in `f32`: sRGB bytes are decoded through a
//! lookup table, multiplied by alpha, filtered, then divided by alpha and
//! encoded back. Premultiplying keeps the colour of fully transparent pixels
//! from bleeding into visible ones (no dark fringes around cut-outs), and
//! linear light keeps fine light-on-dark detail from darkening when it is
//! averaged. Compositing onto a colour ([`flatten`], [`composite_over`]) is done
//! in sRGB bytes instead, as a browser canvas does, so a flattened JPEG matches
//! what the site produced before.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use crate::geometry::{quarter_turns, rotated_size, Rect};

/// An RGBA8 image with straight (non-premultiplied) alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, R G B A per pixel, rows top to bottom.
    pub data: Vec<u8>,
}

impl fmt::Debug for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rgba")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Why an [`Rgba`] could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelError {
    /// The buffer is not `width * height * 4` bytes long.
    WrongLength { expected: usize, actual: usize },
    /// `width * height * 4` does not fit in memory on this platform.
    TooLarge,
}

impl fmt::Display for PixelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { expected, actual } => write!(f, "The image data is {actual} bytes but should be {expected}."),
            Self::TooLarge => f.write_str("That image is too large to work on here."),
        }
    }
}

impl std::error::Error for PixelError {}

/// `width * height * 4`, or `None` if it overflows `usize`.
fn byte_len(width: u32, height: u32) -> Option<usize> {
    (width as usize).checked_mul(height as usize)?.checked_mul(4)
}

impl Rgba {
    /// Wraps a buffer, checking that its length matches the size.
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Result<Self, PixelError> {
        let expected = byte_len(width, height).ok_or(PixelError::TooLarge)?;
        if data.len() != expected {
            return Err(PixelError::WrongLength {
                expected,
                actual: data.len(),
            });
        }
        Ok(Self { width, height, data })
    }

    /// An image filled with one colour.
    ///
    /// # Panics
    /// If the size overflows `usize`.
    pub fn filled(width: u32, height: u32, pixel: [u8; 4]) -> Self {
        let len = byte_len(width, height).expect("image size overflows memory");
        let data = pixel.iter().copied().cycle().take(len).collect();
        Self { width, height, data }
    }

    /// A fully transparent image.
    pub fn transparent(width: u32, height: u32) -> Self {
        Self::filled(width, height, [0; 4])
    }

    /// The pixel at (`x`, `y`). Panics outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(x < self.width && y < self.height, "pixel ({x}, {y}) is outside the image");
        let o = self.offset(x, y);
        [self.data[o], self.data[o + 1], self.data[o + 2], self.data[o + 3]]
    }

    /// Sets the pixel at (`x`, `y`). Panics outside the image.
    pub fn set_pixel(&mut self, x: u32, y: u32, pixel: [u8; 4]) {
        assert!(x < self.width && y < self.height, "pixel ({x}, {y}) is outside the image");
        let o = self.offset(x, y);
        self.data[o..o + 4].copy_from_slice(&pixel);
    }

    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    fn row(&self, y: usize) -> &[u8] {
        let stride = self.width as usize * 4;
        &self.data[y * stride..(y + 1) * stride]
    }

    fn check(&self) {
        let expected = byte_len(self.width, self.height);
        assert!(
            expected == Some(self.data.len()),
            "Rgba data is {} bytes for a {}x{} image",
            self.data.len(),
            self.width,
            self.height
        );
    }
}

/* ------------------------------------------------------------- trim */

/// The default trim tolerance, as in the TS.
pub const TRIM_TOLERANCE: u8 = 16;

/// Bounding box of the content inside a uniform border (an exact port of
/// `trimBox`). The border colour is the most common of the four corners (the
/// first in the order top-left, top-right, bottom-left, bottom-right wins a
/// tie); a pixel counts as content when any channel, alpha included, differs
/// from it by more than `tolerance`. Returns `None` when the whole image is
/// border, or the image is empty.
///
/// The TS takes a number; a fractional tolerance `t` there behaves exactly
/// like `floor(t)` here, because channel differences are whole numbers.
pub fn trim_box(img: &Rgba, tolerance: u8) -> Option<Rect> {
    img.check();
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let d = &img.data;
    let at = |x: usize, y: usize| (y * w + x) * 4;
    let px = |o: usize| [d[o], d[o + 1], d[o + 2], d[o + 3]];
    let tol = i16::from(tolerance);
    let diff = |a: u8, b: u8| (i16::from(a) - i16::from(b)).abs();

    let corners = [px(at(0, 0)), px(at(w - 1, 0)), px(at(0, h - 1)), px(at(w - 1, h - 1))];
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(&x, y)| diff(x, y) <= tol);
    let mut bg = corners[0];
    let mut votes = 0;
    for c in corners {
        let n = corners.iter().filter(|&&other| near(c, other)).count();
        if n > votes {
            votes = n;
            bg = c;
        }
    }

    let is_content = |o: usize| (0..4).any(|k| diff(d[o + k], bg[k]) > tol);
    let row_has = |y: usize| (0..w).any(|x| is_content(at(x, y)));
    let top = (0..h).find(|&y| row_has(y))?;
    let bottom = (top + 1..h).rev().find(|&y| row_has(y)).unwrap_or(top);
    let mut left = w - 1;
    let mut right = 0;
    for y in top..=bottom {
        if let Some(x) = (0..left).find(|&x| is_content(at(x, y))) {
            left = x;
        }
        if let Some(x) = (right + 1..w).rev().find(|&x| is_content(at(x, y))) {
            right = x;
        }
    }
    if right < left {
        right = left;
    }
    let n = |v: usize| v as u32;
    Some(Rect::new(n(left), n(top), n(right - left + 1), n(bottom - top + 1)))
}

/* ------------------------------------------------------ alpha basics */

/// True when any pixel is less than fully opaque.
pub fn has_alpha(img: &Rgba) -> bool {
    img.check();
    img.data.chunks_exact(4).any(|p| p[3] < 255)
}

/// Composites the image onto an opaque colour, as filling a canvas with
/// `background` and drawing the image over it does. Every output pixel is
/// opaque. Used before JPEG, which has no transparency.
pub fn flatten(img: &Rgba, background: [u8; 3]) -> Rgba {
    img.check();
    let mut out = img.clone();
    for p in out.data.chunks_exact_mut(4) {
        let a = u32::from(p[3]);
        for (c, &b) in p[..3].iter_mut().zip(&background) {
            // Exact rounding: x / 255 is never exactly half-way, as 255 is odd.
            *c = ((u32::from(*c) * a + u32::from(b) * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    out
}

/// Composites the image over a colour that may itself be translucent
/// (source-over, straight alpha, in sRGB bytes like a canvas). With an opaque
/// `background` this equals [`flatten`] up to rounding.
pub fn composite_over(img: &Rgba, background: [u8; 4]) -> Rgba {
    img.check();
    if background[3] == 255 {
        return flatten(img, [background[0], background[1], background[2]]);
    }
    let ab = f64::from(background[3]) / 255.0;
    let mut out = img.clone();
    for p in out.data.chunks_exact_mut(4) {
        let a = f64::from(p[3]) / 255.0;
        let ao = a + ab * (1.0 - a);
        if ao <= 0.0 {
            p.copy_from_slice(&[0; 4]);
            continue;
        }
        for (c, &b) in p[..3].iter_mut().zip(&background) {
            let v = (f64::from(*c) * a + f64::from(b) * ab * (1.0 - a)) / ao;
            *c = to_byte(v);
        }
        p[3] = to_byte(ao * 255.0);
    }
    out
}

/// Rounds half up and clamps to a byte.
fn to_byte(v: f64) -> u8 {
    (v + 0.5).floor().clamp(0.0, 255.0) as u8
}

/* ------------------------------------------------------ crop and flip */

/// Copies `rect` out of the image. Parts of `rect` outside the image come out
/// transparent, as `drawImage` with an out-of-range source rectangle does.
pub fn crop(img: &Rgba, rect: Rect) -> Rgba {
    img.check();
    let mut out = Rgba::transparent(rect.width, rect.height);
    let x0 = rect.x.min(img.width);
    let x1 = rect.x.saturating_add(rect.width).min(img.width);
    if x1 <= x0 {
        return out;
    }
    let bytes = (x1 - x0) as usize * 4;
    let dst_stride = rect.width as usize * 4;
    for dy in 0..rect.height {
        let Some(sy) = rect.y.checked_add(dy).filter(|&sy| sy < img.height) else {
            break;
        };
        let s = img.offset(x0, sy);
        let d = dy as usize * dst_stride;
        out.data[d..d + bytes].copy_from_slice(&img.data[s..s + bytes]);
    }
    out
}

/// Mirrors the image left to right.
pub fn flip_horizontal(img: &Rgba) -> Rgba {
    img.check();
    let mut out = img.clone();
    let stride = img.width as usize * 4;
    if stride == 0 {
        return out;
    }
    for row in out.data.chunks_exact_mut(stride) {
        let px: Vec<[u8; 4]> = row.chunks_exact(4).rev().map(|p| [p[0], p[1], p[2], p[3]]).collect();
        for (dst, src) in row.chunks_exact_mut(4).zip(px) {
            dst.copy_from_slice(&src);
        }
    }
    out
}

/// Mirrors the image top to bottom.
pub fn flip_vertical(img: &Rgba) -> Rgba {
    img.check();
    let stride = img.width as usize * 4;
    if stride == 0 {
        return img.clone();
    }
    let data = img.data.chunks_exact(stride).rev().flatten().copied().collect();
    Rgba {
        width: img.width,
        height: img.height,
        data,
    }
}

/* ---------------------------------------------------- linear light */

/// sRGB byte to linear light, 0..=1.
fn decode_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0f32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let c = i as f64 / 255.0;
            let l = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            *v = l as f32;
        }
        t
    })
}

/// Linear light to an sRGB byte, rounding to nearest.
fn encode(l: f32) -> u8 {
    let l = f64::from(l.clamp(0.0, 1.0));
    let s = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    to_byte(s * 255.0)
}

/// A straight sRGB pixel as premultiplied linear light.
fn load(lut: &[f32; 256], p: &[u8]) -> [f32; 4] {
    let a = f32::from(p[3]) / 255.0;
    [lut[p[0] as usize] * a, lut[p[1] as usize] * a, lut[p[2] as usize] * a, a]
}

/// Premultiplied linear light back to a straight sRGB pixel. Filter overshoot
/// is clamped: alpha to 0..=1 and each colour to 0..=alpha.
fn store(v: [f32; 4]) -> [u8; 4] {
    let a = v[3].clamp(0.0, 1.0);
    let alpha = to_byte(f64::from(a) * 255.0);
    if alpha == 0 {
        return [0; 4];
    }
    let c = |x: f32| encode(x.clamp(0.0, a) / a);
    [c(v[0]), c(v[1]), c(v[2]), alpha]
}

fn load_row(lut: &[f32; 256], img: &Rgba, y: usize, out: &mut [f32]) {
    for (dst, p) in out.chunks_exact_mut(4).zip(img.row(y).chunks_exact(4)) {
        dst.copy_from_slice(&load(lut, p));
    }
}

/* ----------------------------------------------------------- resize */

/// Catmull-Rom cubic (Keys, a = -0.5): interpolating, sharp, little ringing.
fn catmull_rom(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

/// The source pixels, and their normalised weights, behind one output pixel.
struct Taps {
    start: usize,
    weights: Vec<f32>,
}

/// Filter taps for one axis going from `src` to `dst` pixels. On a reduction
/// the kernel is stretched by the scale factor, so it averages over every
/// source pixel the output pixel covers instead of skipping some (which is
/// what aliases); on an enlargement it is used at its natural width.
/// Taps falling outside the image are dropped and the rest renormalised.
fn taps(src: usize, dst: usize) -> Vec<Taps> {
    let scale = src as f64 / dst as f64;
    let stretch = scale.max(1.0);
    let support = 2.0 * stretch;
    (0..dst)
        .map(|i| {
            let center = (i as f64 + 0.5) * scale;
            let lo = ((center - support).floor().max(0.0) as usize).min(src - 1);
            let hi = ((center + support).ceil() as usize).clamp(lo + 1, src);
            let raw: Vec<f64> = (lo..hi).map(|j| catmull_rom((j as f64 + 0.5 - center) / stretch)).collect();
            let sum: f64 = raw.iter().sum();
            if sum.abs() < 1e-9 {
                let nearest = (center.floor() as usize).clamp(lo, hi - 1);
                let mut weights = vec![0.0; hi - lo];
                weights[nearest - lo] = 1.0;
                return Taps { start: lo, weights };
            }
            Taps {
                start: lo,
                weights: raw.iter().map(|w| (w / sum) as f32).collect(),
            }
        })
        .collect()
}

/// Resizes to `width`×`height` with a separable Catmull-Rom filter in
/// premultiplied linear light.
///
/// Reductions stretch the filter by the reduction factor, so detail finer than
/// the new pixel grid is averaged away rather than aliasing; this replaces the
/// site's halving loop (`scaled()`), which existed only because one bilinear
/// `drawImage` pass aliases. Enlargements use the plain Catmull-Rom cubic,
/// which is sharper than bilinear and rings far less than Lanczos. A same-size
/// call returns an unchanged copy.
pub fn resize(img: &Rgba, width: u32, height: u32) -> Rgba {
    img.check();
    if (width, height) == (img.width, img.height) {
        return img.clone();
    }
    if width == 0 || height == 0 {
        return Rgba {
            width,
            height,
            data: Vec::new(),
        };
    }
    if img.width == 0 || img.height == 0 {
        return Rgba::transparent(width, height);
    }
    let lut = decode_lut();
    let (sw, sh) = (img.width as usize, img.height as usize);
    let (dw, dh) = (width as usize, height as usize);
    let tx = taps(sw, dw);
    let ty = taps(sh, dh);
    let mut out = Rgba::transparent(width, height);
    let mut src_row = vec![0f32; sw * 4];
    let mut column = vec![0f32; sw * 4];
    // Vertical pass first, one output row at a time, so the only buffers are a
    // few rows long whatever the image size.
    for (y, t) in ty.iter().enumerate() {
        column.fill(0.0);
        for (k, &wt) in t.weights.iter().enumerate() {
            if wt == 0.0 {
                continue;
            }
            load_row(lut, img, t.start + k, &mut src_row);
            for (acc, s) in column.iter_mut().zip(&src_row) {
                *acc += wt * s;
            }
        }
        let out_row = &mut out.data[y * dw * 4..(y + 1) * dw * 4];
        for (dst, t) in out_row.chunks_exact_mut(4).zip(&tx) {
            let mut acc = [0f32; 4];
            let span = &column[t.start * 4..(t.start + t.weights.len()) * 4];
            for (p, &wt) in span.chunks_exact(4).zip(&t.weights) {
                for (a, v) in acc.iter_mut().zip(p) {
                    *a += wt * v;
                }
            }
            dst.copy_from_slice(&store(acc));
        }
    }
    out
}

/* ----------------------------------------------------------- rotate */

/// Rotates clockwise by `degrees` onto a canvas of
/// [`rotated_size`](crate::geometry::rotated_size), centred as the site does
/// it. See [`transform`].
pub fn rotate(img: &Rgba, degrees: f64, background: Option<[u8; 4]>) -> Rgba {
    transform(img, degrees, false, false, background)
}

/// The Rotate tool's whole canvas step, ported from
/// `translate(W/2, H/2); rotate(θ); scale(flipH ? -1 : 1, flipV ? -1 : 1);
/// drawImage(img, -w/2, -h/2)` on a `W`×`H` canvas from
/// [`rotated_size`](crate::geometry::rotated_size): the flips apply to the
/// source first, then it turns clockwise by `degrees` about its centre.
///
/// Whole multiples of 90° (with or without flips) take an exact path that
/// only moves pixels. Other angles sample bilinearly in premultiplied linear
/// light; canvas areas the turned image does not cover come out transparent,
/// and its edges are anti-aliased. As on the site, an arbitrary angle keeps
/// the quarter-turn canvas size, so the corners are clipped. A NaN or infinite
/// angle draws unrotated, as a canvas ignores such a `rotate()`.
///
/// With `background`, the result is composited over that colour (as filling
/// the canvas first would), which fills the uncovered areas and also shows
/// through any transparency in the source.
pub fn transform(img: &Rgba, degrees: f64, flip_h: bool, flip_v: bool, background: Option<[u8; 4]>) -> Rgba {
    img.check();
    let degrees = if degrees.is_finite() { degrees } else { 0.0 };
    let size = rotated_size(img.width, img.height, degrees);
    let mut out = Rgba::transparent(size.width, size.height);
    if img.width > 0 && img.height > 0 && size.width > 0 && size.height > 0 {
        if degrees % 90.0 == 0.0 {
            transform_exact(img, quarter_turns(degrees).unwrap_or(0), flip_h, flip_v, &mut out);
        } else {
            transform_bilinear(img, degrees, flip_h, flip_v, &mut out);
        }
    }
    match background {
        Some(bg) => composite_over(&out, bg),
        None => out,
    }
}

/// Quarter turns and flips, by moving pixels. Works in doubled coordinates so
/// pixel centres stay whole numbers.
fn transform_exact(img: &Rgba, quarter: u8, flip_h: bool, flip_v: bool, out: &mut Rgba) {
    let (cos, sin): (i64, i64) = match quarter {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        _ => (0, -1),
    };
    let fx = if flip_h { -1 } else { 1 };
    let fy = if flip_v { -1 } else { 1 };
    let (sw, sh) = (i64::from(img.width), i64::from(img.height));
    let (ow, oh) = (i64::from(out.width), i64::from(out.height));
    let stride = out.width as usize * 4;
    for (y, row) in (0..oh).zip(out.data.chunks_exact_mut(stride)) {
        let dy = 2 * y + 1 - oh;
        for (x, dst) in (0..ow).zip(row.chunks_exact_mut(4)) {
            let dx = 2 * x + 1 - ow;
            let u = (cos * dx + sin * dy) * fx;
            let v = (-sin * dx + cos * dy) * fy;
            let (sx, sy) = ((u + sw - 1) / 2, (v + sh - 1) / 2);
            if (0..sw).contains(&sx) && (0..sh).contains(&sy) {
                let o = ((sy * sw + sx) * 4) as usize;
                dst.copy_from_slice(&img.data[o..o + 4]);
            }
        }
    }
}

/// Any angle, by bilinear sampling. Neighbours outside the source count as
/// transparent, which anti-aliases the turned image's edges.
fn transform_bilinear(img: &Rgba, degrees: f64, flip_h: bool, flip_v: bool, out: &mut Rgba) {
    let lut = decode_lut();
    let (sin, cos) = (degrees * std::f64::consts::PI / 180.0).sin_cos();
    let fx = if flip_h { -1.0 } else { 1.0 };
    let fy = if flip_v { -1.0 } else { 1.0 };
    let (sw, sh) = (img.width as i64, img.height as i64);
    let (half_sw, half_sh) = (sw as f64 / 2.0, sh as f64 / 2.0);
    let (half_ow, half_oh) = (f64::from(out.width) / 2.0, f64::from(out.height) / 2.0);
    let sample = |x: i64, y: i64| -> [f32; 4] {
        if (0..sw).contains(&x) && (0..sh).contains(&y) {
            let o = ((y * sw + x) * 4) as usize;
            load(lut, &img.data[o..o + 4])
        } else {
            [0.0; 4]
        }
    };
    let stride = out.width as usize * 4;
    for (y, row) in out.data.chunks_exact_mut(stride).enumerate() {
        let dy = y as f64 + 0.5 - half_oh;
        for (x, dst) in row.chunks_exact_mut(4).enumerate() {
            let dx = x as f64 + 0.5 - half_ow;
            // Inverse of the canvas transform: unrotate, then unflip.
            let u = (cos * dx + sin * dy) * fx;
            let v = (-sin * dx + cos * dy) * fy;
            // Source position in pixel-centre coordinates.
            let sx = u + half_sw - 0.5;
            let sy = v + half_sh - 0.5;
            if sx <= -1.0 || sy <= -1.0 || sx >= sw as f64 || sy >= sh as f64 {
                continue;
            }
            let (x0, y0) = (sx.floor(), sy.floor());
            let (tx, ty) = ((sx - x0) as f32, (sy - y0) as f32);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let weights = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
            let points = [(x0, y0), (x0 + 1, y0), (x0, y0 + 1), (x0 + 1, y0 + 1)];
            let mut acc = [0f32; 4];
            for (&(px, py), &wt) in points.iter().zip(&weights) {
                if wt == 0.0 {
                    continue;
                }
                for (a, v) in acc.iter_mut().zip(sample(px, py)) {
                    *a += wt * v;
                }
            }
            dst.copy_from_slice(&store(acc));
        }
    }
}

/* ------------------------------------------------- palette reduction */

/// Palette size for Compress's lossy PNG at a given quality, as in the TS:
/// 0 (keep lossless) at 0.95 and above, then 256, 128 or 64 colours.
pub fn png_colors_for_quality(quality: f64) -> u16 {
    if quality >= 0.95 {
        0
    } else if quality >= 0.8 {
        256
    } else if quality >= 0.6 {
        128
    } else {
        64
    }
}

/// An image reduced to a palette: one index per pixel, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quantized {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA colours, at most 256.
    pub palette: Vec<[u8; 4]>,
    /// One palette index per pixel.
    pub indices: Vec<u8>,
}

impl Quantized {
    /// Expands the indices back to RGBA, to preview or test the result.
    pub fn to_rgba(&self) -> Rgba {
        let data = self.indices.iter().flat_map(|&i| self.palette[i as usize]).collect();
        Rgba {
            width: self.width,
            height: self.height,
            data,
        }
    }
}

/// One median-cut box: a run of the sorted colour list.
struct ColorBox {
    lo: usize,
    hi: usize,
    pixels: u64,
    range: [u8; 4],
}

impl ColorBox {
    fn new(entries: &[([u8; 4], u32)], lo: usize, hi: usize) -> Self {
        let mut min = [255u8; 4];
        let mut max = [0u8; 4];
        let mut pixels = 0u64;
        for (c, n) in &entries[lo..hi] {
            pixels += u64::from(*n);
            for k in 0..4 {
                min[k] = min[k].min(c[k]);
                max[k] = max[k].max(c[k]);
            }
        }
        let mut range = [0u8; 4];
        for (r, (a, b)) in range.iter_mut().zip(max.iter().zip(&min)) {
            *r = a - b;
        }
        Self { lo, hi, pixels, range }
    }

    /// Splitting priority: widest channel spread times pixel count.
    fn priority(&self) -> u64 {
        if self.hi - self.lo < 2 {
            return 0;
        }
        u64::from(*self.range.iter().max().unwrap_or(&0)) * self.pixels
    }

    /// The box's colour: the pixel-weighted mean, with colour weighted by
    /// alpha too, so near-invisible pixels do not tint the entry.
    fn mean(&self, entries: &[([u8; 4], u32)]) -> [u8; 4] {
        let mut sum_c = [0f64; 3];
        let mut sum_a = 0f64;
        let mut count = 0f64;
        for (c, n) in &entries[self.lo..self.hi] {
            let n = f64::from(*n);
            let wa = f64::from(c[3]) * n;
            for (s, &v) in sum_c.iter_mut().zip(c) {
                *s += f64::from(v) * wa;
            }
            sum_a += wa;
            count += n;
        }
        let colour = |s: f64| if sum_a > 0.0 { to_byte(s / sum_a) } else { 0 };
        [colour(sum_c[0]), colour(sum_c[1]), colour(sum_c[2]), to_byte(sum_a / count)]
    }
}

/// Reduces the image to at most `max_colors` colours (clamped to 1..=256)
/// for an indexed PNG, by median cut in RGBA space.
///
/// All fully transparent pixels share one entry, whatever their colour bytes.
/// If the image already has few enough colours it is kept exactly, with the
/// palette in ascending RGBA order. Otherwise the colour box with the widest
/// channel spread times pixel count is split at its pixel-weighted median,
/// until there are `max_colors` boxes; each box's colour is its weighted mean,
/// and every pixel takes the index of the box its colour fell into. The
/// result is deterministic and there is no dithering.
pub fn quantize(img: &Rgba, max_colors: usize) -> Quantized {
    img.check();
    let max_colors = max_colors.clamp(1, 256);
    let key = |p: &[u8]| {
        if p[3] == 0 {
            0
        } else {
            u32::from_be_bytes([p[0], p[1], p[2], p[3]])
        }
    };
    let mut counts: HashMap<u32, u32> = HashMap::new();
    for p in img.data.chunks_exact(4) {
        *counts.entry(key(p)).or_insert(0) += 1;
    }
    let mut entries: Vec<([u8; 4], u32)> = counts.into_iter().map(|(k, n)| (k.to_be_bytes(), n)).collect();
    entries.sort_unstable_by_key(|&(c, _)| u32::from_be_bytes(c));

    let mut boxes = vec![ColorBox::new(&entries, 0, entries.len())];
    if entries.len() > max_colors {
        while boxes.len() < max_colors {
            let Some((i, b)) = boxes.iter().enumerate().max_by_key(|(i, b)| (b.priority(), std::cmp::Reverse(*i))) else {
                break;
            };
            if b.priority() == 0 {
                break;
            }
            let (lo, hi) = (b.lo, b.hi);
            let ch = (0..4).max_by_key(|&k| (b.range[k], std::cmp::Reverse(k))).unwrap_or(0);
            let half = b.pixels.div_ceil(2);
            // Stable, so ties keep the ascending colour order.
            entries[lo..hi].sort_by_key(|&(c, _)| c[ch]);
            let mut seen = 0u64;
            let mut mid = hi - 1;
            for (j, (_, n)) in entries[lo..hi].iter().enumerate() {
                seen += u64::from(*n);
                if seen >= half {
                    mid = lo + j + 1;
                    break;
                }
            }
            let mid = mid.clamp(lo + 1, hi - 1);
            boxes[i] = ColorBox::new(&entries, lo, mid);
            boxes.push(ColorBox::new(&entries, mid, hi));
        }
    } else {
        boxes = (0..entries.len()).map(|i| ColorBox::new(&entries, i, i + 1)).collect();
    }

    let mut index_of: HashMap<u32, u8> = HashMap::with_capacity(entries.len());
    let mut palette = Vec::with_capacity(boxes.len());
    for (i, b) in boxes.iter().enumerate() {
        palette.push(b.mean(&entries));
        for (c, _) in &entries[b.lo..b.hi] {
            index_of.insert(u32::from_be_bytes(*c), i as u8);
        }
    }
    let indices = img.data.chunks_exact(4).map(|p| index_of[&key(p)]).collect();
    Quantized {
        width: img.width,
        height: img.height,
        palette,
        indices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w`×`h` image whose pixel (x, y) is [x, y, x + 10 * y, 255].
    fn numbered(w: u32, h: u32) -> Rgba {
        let mut img = Rgba::transparent(w, h);
        for y in 0..h {
            for x in 0..w {
                img.set_pixel(x, y, [x as u8, y as u8, (x + 10 * y) as u8, 255]);
            }
        }
        img
    }

    fn pixels_of(img: &Rgba) -> Vec<[u8; 4]> {
        img.data.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
    }

    /// The TS test image: white with a [20, 40, 60] box.
    fn boxed(w: u32, h: u32, bx: u32, by: u32, bw: u32, bh: u32) -> Rgba {
        let mut img = Rgba::filled(w, h, [255; 4]);
        for y in by..by + bh {
            for x in bx..bx + bw {
                img.set_pixel(x, y, [20, 40, 60, 255]);
            }
        }
        img
    }

    #[test]
    fn new_checks_the_buffer_length() {
        assert!(Rgba::new(2, 2, vec![0; 16]).is_ok());
        assert_eq!(
            Rgba::new(2, 2, vec![0; 15]),
            Err(PixelError::WrongLength { expected: 16, actual: 15 })
        );
        assert_eq!(Rgba::filled(3, 1, [1, 2, 3, 4]).data, vec![1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4]);
    }

    #[test]
    fn trim_finds_content_inside_a_white_border() {
        assert_eq!(
            trim_box(&boxed(50, 40, 7, 5, 20, 12), TRIM_TOLERANCE),
            Some(Rect::new(7, 5, 20, 12))
        );
    }

    #[test]
    fn trim_returns_none_for_a_blank_image() {
        assert_eq!(trim_box(&Rgba::filled(10, 10, [255; 4]), TRIM_TOLERANCE), None);
        assert_eq!(trim_box(&Rgba::transparent(0, 0), TRIM_TOLERANCE), None);
    }

    #[test]
    fn trim_ignores_near_white_noise_within_tolerance() {
        let mut img = boxed(30, 30, 10, 10, 5, 5);
        img.data[0] = 245;
        assert_eq!(trim_box(&img, 16), Some(Rect::new(10, 10, 5, 5)));
        // With no tolerance the noisy corner pixel itself is content.
        assert_eq!(trim_box(&img, 0), Some(Rect::new(0, 0, 15, 15)));
    }

    #[test]
    fn trim_border_colour_is_the_corner_majority() {
        // Top-left corner differs; the other three outvote it, so that corner
        // counts as content.
        let mut img = boxed(20, 20, 8, 8, 4, 4);
        img.set_pixel(0, 0, [0, 0, 0, 255]);
        assert_eq!(trim_box(&img, TRIM_TOLERANCE), Some(Rect::new(0, 0, 12, 12)));
        // Two against two: the first corner (top-left) wins the tie.
        let mut img = Rgba::filled(10, 10, [255; 4]);
        for y in 5..10 {
            for x in 0..10 {
                img.set_pixel(x, y, [0, 0, 0, 255]);
            }
        }
        assert_eq!(trim_box(&img, TRIM_TOLERANCE), Some(Rect::new(0, 5, 10, 5)));
    }

    #[test]
    fn trim_compares_alpha_too() {
        let mut img = Rgba::filled(8, 8, [255, 255, 255, 0]);
        img.set_pixel(3, 4, [255, 255, 255, 200]);
        assert_eq!(trim_box(&img, TRIM_TOLERANCE), Some(Rect::new(3, 4, 1, 1)));
    }

    #[test]
    fn detects_transparency() {
        let mut img = Rgba::filled(3, 3, [9, 9, 9, 255]);
        assert!(!has_alpha(&img));
        img.set_pixel(2, 2, [9, 9, 9, 254]);
        assert!(has_alpha(&img));
    }

    #[test]
    fn flatten_composites_onto_an_opaque_colour() {
        let mut img = Rgba::new(3, 1, vec![255, 0, 0, 128, 10, 20, 30, 255, 1, 2, 3, 0]).unwrap();
        img = flatten(&img, [255, 255, 255]);
        // 255 * 128 + 255 * 127 = 255; 0 * 128 + 255 * 127 = 127.0 after rounding.
        assert_eq!(pixels_of(&img), vec![[255, 127, 127, 255], [10, 20, 30, 255], [255, 255, 255, 255]]);
        assert!(!has_alpha(&img));
    }

    #[test]
    fn composite_over_a_translucent_colour() {
        let img = Rgba::new(2, 1, vec![0, 0, 0, 0, 200, 100, 0, 255]).unwrap();
        let out = composite_over(&img, [10, 20, 30, 128]);
        assert_eq!(pixels_of(&out), vec![[10, 20, 30, 128], [200, 100, 0, 255]]);
        let clear = composite_over(&Rgba::transparent(1, 1), [0, 0, 0, 0]);
        assert_eq!(clear.data, vec![0; 4]);
    }

    #[test]
    fn crop_copies_exact_pixels() {
        let img = numbered(5, 4);
        let out = crop(&img, Rect::new(1, 2, 3, 2));
        assert_eq!((out.width, out.height), (3, 2));
        assert_eq!(out.pixel(0, 0), img.pixel(1, 2));
        assert_eq!(out.pixel(2, 1), img.pixel(3, 3));
        assert_eq!(
            pixels_of(&out),
            vec![
                [1, 2, 21, 255],
                [2, 2, 22, 255],
                [3, 2, 23, 255],
                [1, 3, 31, 255],
                [2, 3, 32, 255],
                [3, 3, 33, 255]
            ]
        );
    }

    #[test]
    fn crop_outside_the_image_is_transparent() {
        let img = numbered(3, 3);
        let out = crop(&img, Rect::new(2, 1, 3, 3));
        assert_eq!(out.pixel(0, 0), img.pixel(2, 1));
        assert_eq!(out.pixel(0, 1), img.pixel(2, 2));
        assert_eq!(out.pixel(1, 0), [0; 4]);
        assert_eq!(out.pixel(0, 2), [0; 4]);
        assert_eq!(crop(&img, Rect::new(10, 10, 2, 2)).data, vec![0; 16]);
    }

    #[test]
    fn flips_mirror_exactly() {
        let img = numbered(3, 2);
        let h = flip_horizontal(&img);
        let v = flip_vertical(&img);
        for y in 0..2 {
            for x in 0..3 {
                assert_eq!(h.pixel(x, y), img.pixel(2 - x, y));
                assert_eq!(v.pixel(x, y), img.pixel(x, 1 - y));
            }
        }
        assert_eq!(flip_horizontal(&h), img);
        assert_eq!(flip_vertical(&v), img);
    }

    #[test]
    fn quarter_turns_move_pixels_exactly() {
        let img = numbered(3, 2);
        let r90 = rotate(&img, 90.0, None);
        let r180 = rotate(&img, 180.0, None);
        let r270 = rotate(&img, 270.0, None);
        assert_eq!((r90.width, r90.height), (2, 3));
        assert_eq!((r180.width, r180.height), (3, 2));
        assert_eq!((r270.width, r270.height), (2, 3));
        for y in 0..2 {
            for x in 0..3 {
                let p = img.pixel(x, y);
                // Clockwise: (x, y) goes to (h - 1 - y, x).
                assert_eq!(r90.pixel(1 - y, x), p);
                assert_eq!(r180.pixel(2 - x, 1 - y), p);
                assert_eq!(r270.pixel(y, 2 - x), p);
            }
        }
        // The top-left pixel ends up top-right after a clockwise quarter turn.
        assert_eq!(r90.pixel(1, 0), img.pixel(0, 0));
        assert_eq!(rotate(&img, -90.0, None), r270);
        assert_eq!(rotate(&img, 450.0, None), r90);
        assert_eq!(rotate(&img, 360.0, None), img);
        assert_eq!(rotate(&img, 0.0, None), img);
        assert_eq!(rotate(&img, f64::NAN, None), img);
    }

    #[test]
    fn flips_apply_to_the_source_before_the_turn() {
        let img = numbered(4, 3);
        assert_eq!(transform(&img, 0.0, true, false, None), flip_horizontal(&img));
        assert_eq!(transform(&img, 0.0, false, true, None), flip_vertical(&img));
        assert_eq!(transform(&img, 90.0, true, false, None), rotate(&flip_horizontal(&img), 90.0, None));
        assert_eq!(transform(&img, 270.0, false, true, None), rotate(&flip_vertical(&img), 270.0, None));
        assert_eq!(transform(&img, 0.0, true, true, None), rotate(&img, 180.0, None));
    }

    #[test]
    fn arbitrary_rotation_keeps_a_uniform_image_uniform_inside() {
        let colour = [200, 120, 40, 255];
        let img = Rgba::filled(60, 40, colour);
        let out = rotate(&img, 30.0, None);
        assert_eq!((out.width, out.height), (60, 40));
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let mut inside = 0;
        for y in 0..out.height {
            for x in 0..out.width {
                let dx = f64::from(x) + 0.5 - 30.0;
                let dy = f64::from(y) + 0.5 - 20.0;
                let u = cos * dx + sin * dy;
                let v = -sin * dx + cos * dy;
                // Every bilinear neighbour is inside the source.
                if u.abs() < 29.0 && v.abs() < 19.0 {
                    assert_eq!(out.pixel(x, y), colour, "at ({x}, {y})");
                    inside += 1;
                }
            }
        }
        assert!(inside > 1000);
        // The canvas corners are not covered.
        assert_eq!(out.pixel(0, 0), [0; 4]);
        assert_eq!(out.pixel(59, 39), [0; 4]);
        // Edges are anti-aliased: some pixels are part-covered.
        assert!(out.data.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255));
        // Part-covered pixels keep the source colour rather than darkening.
        for p in out.data.chunks_exact(4).filter(|p| p[3] > 8) {
            assert_eq!(&p[..3], &colour[..3]);
        }
    }

    #[test]
    fn arbitrary_rotation_uses_the_quarter_turn_canvas() {
        let img = Rgba::filled(40, 20, [1, 2, 3, 255]);
        let out = rotate(&img, 45.0, None);
        assert_eq!((out.width, out.height), (20, 40));
        assert_eq!(out.pixel(10, 20), [1, 2, 3, 255]);
    }

    #[test]
    fn rotation_background_fills_uncovered_areas() {
        let img = Rgba::filled(30, 30, [0, 0, 255, 255]);
        let out = rotate(&img, 20.0, Some([255, 255, 255, 255]));
        assert!(!has_alpha(&out));
        assert_eq!(out.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(out.pixel(15, 15), [0, 0, 255, 255]);
        let exact = rotate(&Rgba::filled(2, 2, [0, 0, 0, 0]), 90.0, Some([9, 8, 7, 255]));
        assert_eq!(exact.data, Rgba::filled(2, 2, [9, 8, 7, 255]).data);
    }

    #[test]
    fn srgb_round_trips_every_byte() {
        let lut = decode_lut();
        for (i, &l) in lut.iter().enumerate() {
            assert_eq!(encode(l) as usize, i);
            assert_eq!(encode(l * (1.0 + 1e-5)) as usize, i);
            assert_eq!(encode(l * (1.0 - 1e-5)) as usize, i);
        }
    }

    #[test]
    fn resize_gives_the_asked_size() {
        let img = numbered(17, 9);
        for (w, h) in [(5, 3), (34, 18), (1, 1), (17, 4), (40, 9), (3, 30)] {
            let out = resize(&img, w, h);
            assert_eq!((out.width, out.height, out.data.len()), (w, h, (w * h * 4) as usize));
        }
        assert_eq!(resize(&img, 17, 9), img);
        assert!(resize(&img, 0, 5).data.is_empty());
    }

    #[test]
    fn resize_keeps_a_uniform_image_uniform() {
        for colour in [[200, 120, 40, 255], [13, 250, 77, 128], [1, 1, 1, 1]] {
            let img = Rgba::filled(37, 23, colour);
            for (w, h) in [(10, 7), (11, 5), (90, 61), (37, 50), (1, 1), (4, 23)] {
                let out = resize(&img, w, h);
                assert!(out.data.chunks_exact(4).all(|p| p == colour), "{colour:?} at {w}x{h}");
            }
        }
    }

    #[test]
    fn resize_averages_in_linear_light() {
        // Black and white side by side average to half the light, which is
        // sRGB 188, not the 128 a gamma-space average gives.
        let img = Rgba::new(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        assert_eq!(resize(&img, 1, 1).data, vec![188, 188, 188, 255]);
    }

    #[test]
    fn resize_transparent_border_does_not_bleed() {
        // Opaque blue in the middle of fully transparent pixels whose colour
        // bytes are red: no red may reach the output, and no darkening either.
        let mut img = Rgba::filled(40, 40, [255, 0, 0, 0]);
        for y in 10..30 {
            for x in 10..30 {
                img.set_pixel(x, y, [0, 0, 255, 255]);
            }
        }
        for (w, h) in [(13, 13), (7, 9), (100, 100)] {
            let out = resize(&img, w, h);
            let mut partial = 0;
            for p in out.data.chunks_exact(4) {
                if p[3] == 0 {
                    assert_eq!(p, [0, 0, 0, 0]);
                } else {
                    assert_eq!(&p[..3], &[0, 0, 255], "at {w}x{h}");
                    if p[3] < 255 {
                        partial += 1;
                    }
                }
            }
            assert!(partial > 0, "edges should be part transparent at {w}x{h}");
        }
    }

    #[test]
    fn resize_transparent_black_does_not_darken_white() {
        let mut img = Rgba::transparent(31, 31);
        for y in 8..23 {
            for x in 8..23 {
                img.set_pixel(x, y, [255, 255, 255, 255]);
            }
        }
        let out = resize(&img, 10, 10);
        for p in out.data.chunks_exact(4).filter(|p| p[3] > 0) {
            assert_eq!(&p[..3], &[255, 255, 255]);
        }
    }

    #[test]
    fn downscaling_fine_detail_does_not_alias() {
        // One-pixel stripes: a point sampler would keep whole stripes, the
        // filter turns them into an even grey.
        let mut img = Rgba::transparent(300, 60);
        for y in 0..60 {
            for x in 0..300 {
                let v = if x % 2 == 0 { 0 } else { 255 };
                img.set_pixel(x, y, [v, v, v, 255]);
            }
        }
        let out = resize(&img, 97, 20);
        // The first and last columns see the stripes through a clipped window
        // and lean a little dark or light, so judge the evenness without them.
        let all: Vec<u8> = out.data.chunks_exact(4).map(|p| p[0]).collect();
        let inner: Vec<u8> = all.chunks_exact(97).flat_map(|row| row[1..96].iter().copied()).collect();
        let (lo, hi) = (*inner.iter().min().unwrap(), *inner.iter().max().unwrap());
        assert!(hi - lo <= 4, "stripes survived: {lo}..{hi}");
        assert!((184..=192).contains(&lo), "grey is {lo}");
        assert!(all.iter().all(|v| (176..=200).contains(v)));
    }

    #[test]
    fn upscaling_interpolates_smoothly() {
        let img = Rgba::new(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        let out = resize(&img, 8, 1);
        let values: Vec<u8> = out.data.chunks_exact(4).map(|p| p[0]).collect();
        assert!(values.windows(2).all(|w| w[0] <= w[1]), "{values:?}");
        assert_eq!((values[0], values[7]), (0, 255));
        // Upscaling twice over gives back the source pixels at their centres.
        let img = numbered(6, 5);
        let big = resize(&img, 12, 10);
        let back = resize(&big, 6, 5);
        for (a, b) in img.data.iter().zip(&back.data) {
            assert!(a.abs_diff(*b) <= 3, "{a} vs {b}");
        }
    }

    #[test]
    fn png_palette_size_follows_quality() {
        assert_eq!(png_colors_for_quality(0.95), 0);
        assert_eq!(png_colors_for_quality(0.8), 256);
        assert_eq!(png_colors_for_quality(0.75), 128);
        assert_eq!(png_colors_for_quality(0.3), 64);
    }

    #[test]
    fn quantize_keeps_few_colours_exactly() {
        let img = numbered(4, 3);
        let q = quantize(&img, 256);
        assert_eq!(q.palette.len(), 12);
        assert_eq!(q.indices.len(), 12);
        assert_eq!(q.to_rgba(), img);
        let mut sorted = q.palette.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, q.palette);
    }

    #[test]
    fn quantize_merges_all_transparent_pixels() {
        let img = Rgba::new(3, 1, vec![255, 0, 0, 0, 0, 255, 0, 0, 9, 9, 9, 255]).unwrap();
        let q = quantize(&img, 256);
        assert_eq!(q.palette, vec![[0, 0, 0, 0], [9, 9, 9, 255]]);
        assert_eq!(q.indices, vec![0, 0, 1]);
    }

    #[test]
    fn quantize_limits_the_palette_and_stays_close() {
        let mut img = Rgba::transparent(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                img.set_pixel(x, y, [(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255]);
            }
        }
        for n in [64, 16, 2] {
            let q = quantize(&img, n);
            assert_eq!(q.palette.len(), n);
            assert!(q.indices.iter().all(|&i| (i as usize) < n));
            let back = q.to_rgba();
            let err: u64 = img.data.iter().zip(&back.data).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            let mean = err as f64 / img.data.len() as f64;
            let limit = match n {
                64 => 6.0,
                16 => 12.0,
                _ => 40.0,
            };
            assert!(mean < limit, "mean error {mean} with {n} colours");
            assert!(back.data.chunks_exact(4).all(|p| p[3] == 255));
        }
        assert_eq!(quantize(&img, 16), quantize(&img, 16));
        let one = quantize(&img, 0);
        assert_eq!(one.palette.len(), 1);
        assert!(one.indices.iter().all(|&i| i == 0));
    }

    #[test]
    fn quantize_keeps_transparency_apart_from_colour() {
        let mut img = Rgba::transparent(32, 32);
        for y in 0..16 {
            for x in 0..32 {
                img.set_pixel(x, y, [(x * 8) as u8, 100, (y * 16) as u8, 255]);
            }
        }
        let q = quantize(&img, 8);
        let back = q.to_rgba();
        for y in 16..32 {
            for x in 0..32 {
                assert_eq!(back.pixel(x, y), [0, 0, 0, 0]);
            }
        }
        for y in 0..16 {
            assert_eq!(back.pixel(0, y)[3], 255);
        }
    }
}
