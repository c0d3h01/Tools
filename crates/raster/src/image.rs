//! Image sources and resampling.

use crate::geom::{Matrix, Point};
use crate::Error;

/// Largest image side accepted.
const MAX_IMAGE_SIDE: u32 = 1 << 16;

/// How the bytes of an [`Image`] are laid out (rows from the top, no padding).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// One grey byte per pixel.
    Gray8,
    /// Red, green, blue.
    Rgb8,
    /// Red, green, blue, straight alpha.
    Rgba8,
    /// Red, green, blue, alpha, colours already multiplied by alpha.
    RgbaPremul8,
}

impl ImageFormat {
    /// Bytes per pixel.
    pub fn channels(self) -> usize {
        match self {
            ImageFormat::Gray8 => 1,
            ImageFormat::Rgb8 => 3,
            ImageFormat::Rgba8 | ImageFormat::RgbaPremul8 => 4,
        }
    }
}

/// Pixels to draw: `width × height`, row 0 at the top.
#[derive(Debug, Clone, Copy)]
pub struct Image<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Byte layout.
    pub format: ImageFormat,
    /// The samples, exactly `width × height × channels` bytes.
    pub data: &'a [u8],
}

impl<'a> Image<'a> {
    /// An image, checking that the data length matches.
    pub fn new(width: u32, height: u32, format: ImageFormat, data: &'a [u8]) -> Result<Image<'a>, Error> {
        let img = Image {
            width,
            height,
            format,
            data,
        };
        img.check()?;
        Ok(img)
    }

    fn check(&self) -> Result<(), Error> {
        if self.width == 0 || self.height == 0 || self.width > MAX_IMAGE_SIDE || self.height > MAX_IMAGE_SIDE {
            return Err(Error::BadImage);
        }
        let n = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(self.format.channels()));
        if n != Some(self.data.len()) {
            return Err(Error::BadImage);
        }
        Ok(())
    }
}

/// A 1-bit stencil (a PDF image mask, §8.9.6.2): rows of `ceil(width / 8)`
/// bytes, most significant bit first.
#[derive(Debug, Clone, Copy)]
pub struct BitMask<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The bits.
    pub data: &'a [u8],
    /// Whether 1 bits paint (PDF `Decode [1 0]`); by default 0 bits paint.
    pub paint_ones: bool,
}

impl BitMask<'_> {
    fn check(&self) -> Result<(), Error> {
        if self.width == 0 || self.height == 0 || self.width > MAX_IMAGE_SIDE || self.height > MAX_IMAGE_SIDE {
            return Err(Error::BadImage);
        }
        let stride = (self.width as usize).div_ceil(8);
        if stride.checked_mul(self.height as usize) != Some(self.data.len()) {
            return Err(Error::BadImage);
        }
        Ok(())
    }
}

/// How images are resampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// The nearest source pixel: sharp, blocky when enlarged, aliased when reduced.
    Nearest,
    /// Linear interpolation of the four nearest pixels.
    Bilinear,
    /// Area averaging when reducing (exact box filter for unrotated images,
    /// trilinear mipmaps otherwise) and bilinear when enlarging. Best for
    /// scanned pages.
    #[default]
    Smooth,
}

/// An image placed on the page.
#[derive(Debug, Clone, Copy)]
pub struct ImageDraw<'a> {
    /// The pixels.
    pub image: Image<'a>,
    /// Image pixel space (0..width × 0..height, row 0 at the top) to device
    /// space. For a PDF image: `[1/w 0 0 −1/h 0 1] × CTM`.
    pub matrix: Matrix,
    /// Resampling filter.
    pub filter: Filter,
    /// A grey soft mask (`SMask`) of any size covering the same area; its
    /// values become alpha.
    pub soft_mask: Option<Image<'a>>,
}

/// A texture that can be fetched as premultiplied 0..1 RGBA.
enum Tex<'a> {
    Img(Image<'a>),
    Bits(BitMask<'a>),
    Level { w: usize, h: usize, ch: usize, data: Vec<u8> },
}

impl Tex<'_> {
    fn dims(&self) -> (usize, usize) {
        match self {
            Tex::Img(i) => (i.width as usize, i.height as usize),
            Tex::Bits(b) => (b.width as usize, b.height as usize),
            Tex::Level { w, h, .. } => (*w, *h),
        }
    }

    fn gray(&self) -> bool {
        match self {
            Tex::Img(i) => i.format == ImageFormat::Gray8,
            Tex::Bits(_) => true,
            Tex::Level { ch, .. } => *ch == 1,
        }
    }

    #[inline]
    fn fetch(&self, x: usize, y: usize) -> [f32; 4] {
        const K: f32 = 1.0 / 255.0;
        match self {
            Tex::Img(i) => {
                let w = i.width as usize;
                let ch = i.format.channels();
                let o = (y * w + x) * ch;
                let px = i.data.get(o..o + ch).unwrap_or(&[]);
                let g = |k: usize| px.get(k).copied().unwrap_or(0) as f32 * K;
                match i.format {
                    ImageFormat::Gray8 => {
                        let v = g(0);
                        [v, v, v, 1.0]
                    }
                    ImageFormat::Rgb8 => [g(0), g(1), g(2), 1.0],
                    ImageFormat::Rgba8 => {
                        let a = g(3);
                        [g(0) * a, g(1) * a, g(2) * a, a]
                    }
                    ImageFormat::RgbaPremul8 => [g(0), g(1), g(2), g(3)],
                }
            }
            Tex::Bits(b) => {
                let stride = (b.width as usize).div_ceil(8);
                let byte = b.data.get(y * stride + x / 8).copied().unwrap_or(0);
                let bit = (byte >> (7 - (x % 8))) & 1 == 1;
                let v = if bit == b.paint_ones { 1.0 } else { 0.0 };
                [v, v, v, 1.0]
            }
            Tex::Level { w, ch, data, .. } => {
                let o = (y * w + x) * ch;
                let px = data.get(o..o + ch).unwrap_or(&[]);
                let g = |k: usize| px.get(k).copied().unwrap_or(0) as f32 * K;
                if *ch == 1 {
                    let v = g(0);
                    [v, v, v, 1.0]
                } else {
                    [g(0), g(1), g(2), g(3)]
                }
            }
        }
    }

    /// Adds `weight ×` pixels `x0..x0 + out.len()` of row `y` to `out`.
    fn accumulate_run(&self, x0: usize, y: usize, weight: f32, out: &mut [[f32; 4]]) {
        const K: f32 = 1.0 / 255.0;
        let wk = weight * K;
        match self {
            Tex::Img(i) => {
                let w = i.width as usize;
                let ch = i.format.channels();
                let start = (y * w + x0) * ch;
                let Some(row) = i.data.get(start..start + out.len() * ch) else {
                    return;
                };
                match i.format {
                    ImageFormat::Gray8 => {
                        for (o, &g) in out.iter_mut().zip(row) {
                            let v = g as f32 * wk;
                            o[0] += v;
                            o[1] += v;
                            o[2] += v;
                            o[3] += weight;
                        }
                    }
                    ImageFormat::Rgb8 => {
                        for (o, p) in out.iter_mut().zip(row.chunks_exact(3)) {
                            o[0] += p[0] as f32 * wk;
                            o[1] += p[1] as f32 * wk;
                            o[2] += p[2] as f32 * wk;
                            o[3] += weight;
                        }
                    }
                    ImageFormat::Rgba8 => {
                        for (o, p) in out.iter_mut().zip(row.chunks_exact(4)) {
                            let a = p[3] as f32 * K;
                            o[0] += p[0] as f32 * wk * a;
                            o[1] += p[1] as f32 * wk * a;
                            o[2] += p[2] as f32 * wk * a;
                            o[3] += a * weight;
                        }
                    }
                    ImageFormat::RgbaPremul8 => {
                        for (o, p) in out.iter_mut().zip(row.chunks_exact(4)) {
                            for k in 0..4 {
                                o[k] += p[k] as f32 * wk;
                            }
                        }
                    }
                }
            }
            _ => {
                for (i, o) in out.iter_mut().enumerate() {
                    let p = self.fetch(x0 + i, y);
                    for k in 0..4 {
                        o[k] += p[k] * weight;
                    }
                }
            }
        }
    }

    /// The next mipmap level: half size (rounded up), 2×2 box average.
    fn half(&self) -> Tex<'static> {
        let (w, h) = self.dims();
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let ch = if self.gray() { 1 } else { 4 };
        let mut data = Vec::with_capacity(nw * nh * ch);
        for y in 0..nh {
            let (y0, y1) = (2 * y, (2 * y + 1).min(h - 1));
            for x in 0..nw {
                let (x0, x1) = (2 * x, (2 * x + 1).min(w - 1));
                let mut s = [0.0f32; 4];
                for (xx, yy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                    let p = self.fetch(xx, yy);
                    for k in 0..4 {
                        s[k] += p[k];
                    }
                }
                let q = |v: f32| (v * 0.25 * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                if ch == 1 {
                    data.push(q(s[0]));
                } else {
                    data.extend_from_slice(&[q(s[0]), q(s[1]), q(s[2]), q(s[3])]);
                }
            }
        }
        Tex::Level { w: nw, h: nh, ch, data }
    }
}

enum Mode {
    Nearest,
    Bilinear,
    /// Box filter with half-widths in texture pixels.
    Box(f32, f32),
    /// Trilinear between levels `l` and `l + 1` with weight `t`.
    Mip(usize, f32),
}

/// Samples a texture through device → texture coordinates.
pub(crate) struct Sampler<'a> {
    levels: Vec<Tex<'a>>,
    inv: Matrix,
    mode: Mode,
}

fn bilinear(t: &Tex<'_>, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = t.dims();
    let x = u - 0.5;
    let y = v - 0.5;
    let xf = x.floor();
    let yf = y.floor();
    let fx = x - xf;
    let fy = y - yf;
    let cx = |i: f32| (i.max(0.0) as usize).min(w - 1);
    let cy = |i: f32| (i.max(0.0) as usize).min(h - 1);
    let (x0, x1, y0, y1) = (cx(xf), cx(xf + 1.0), cy(yf), cy(yf + 1.0));
    let a = t.fetch(x0, y0);
    let b = t.fetch(x1, y0);
    let c = t.fetch(x0, y1);
    let d = t.fetch(x1, y1);
    let mut r = [0.0; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        r[k] = top + (bot - top) * fy;
    }
    r
}

fn box_range(c: f32, half: f32, size: usize) -> (f32, f32) {
    let s = size as f32;
    let lo = (c - half).clamp(0.0, s);
    let hi = (c + half).clamp(0.0, s);
    if hi - lo < 1e-4 {
        let m = c.clamp(0.0, s - 1e-3).floor();
        (m, m + 1.0)
    } else {
        (lo, hi)
    }
}

fn box_sample(t: &Tex<'_>, u: f32, v: f32, hu: f32, hv: f32) -> [f32; 4] {
    let (w, h) = t.dims();
    let (u0, u1) = box_range(u, hu, w);
    let (v0, v1) = box_range(v, hv, h);
    let mut s = [0.0f32; 4];
    let mut tw = 0.0f32;
    let (i0, i1) = (u0.floor() as usize, (u1.ceil() as usize).min(w));
    let (j0, j1) = (v0.floor() as usize, (v1.ceil() as usize).min(h));
    for j in j0..j1 {
        let jf = j as f32;
        let wy = (v1.min(jf + 1.0) - v0.max(jf)).max(0.0);
        if wy <= 0.0 {
            continue;
        }
        for i in i0..i1 {
            let iff = i as f32;
            let wx = (u1.min(iff + 1.0) - u0.max(iff)).max(0.0);
            let wgt = wx * wy;
            if wgt <= 0.0 {
                continue;
            }
            let p = t.fetch(i, j);
            for k in 0..4 {
                s[k] += p[k] * wgt;
            }
            tw += wgt;
        }
    }
    if tw > 0.0 {
        s.map(|v| v / tw)
    } else {
        t.fetch(i0.min(w - 1), j0.min(h - 1))
    }
}

impl<'a> Sampler<'a> {
    fn build(base: Tex<'a>, to_device: &Matrix, filter: Filter) -> Option<Sampler<'a>> {
        let inv = to_device.invert()?;
        let fx = inv.a.hypot(inv.b) as f32;
        let fy = inv.c.hypot(inv.d) as f32;
        let mode = match filter {
            Filter::Nearest => Mode::Nearest,
            Filter::Bilinear => Mode::Bilinear,
            Filter::Smooth => {
                if inv.is_axis_aligned() {
                    let hu = ((inv.a.abs() + inv.c.abs()) as f32).max(1.0) * 0.5;
                    let hv = ((inv.b.abs() + inv.d.abs()) as f32).max(1.0) * 0.5;
                    if hu <= 0.5 && hv <= 0.5 {
                        Mode::Bilinear
                    } else {
                        Mode::Box(hu, hv)
                    }
                } else {
                    let f = fx.max(fy);
                    if f.is_finite() && f > 1.0 {
                        let lf = f.log2();
                        Mode::Mip(lf.floor() as usize, lf - lf.floor())
                    } else {
                        Mode::Bilinear
                    }
                }
            }
        };
        let mut levels = vec![base];
        if let Mode::Mip(l, _) = mode {
            while levels.len() < l + 2 {
                let last = levels.last()?;
                let (w, h) = last.dims();
                if w == 1 && h == 1 {
                    break;
                }
                let next = last.half();
                levels.push(next);
            }
        }
        Some(Sampler { levels, inv, mode })
    }

    /// A sampler for an image, or `None` if the matrix is singular.
    pub fn image(img: Image<'a>, to_device: &Matrix, filter: Filter) -> Result<Option<Sampler<'a>>, Error> {
        img.check()?;
        Ok(Sampler::build(Tex::Img(img), to_device, filter))
    }

    /// A sampler for a stencil mask (coverage in every channel).
    pub fn bits(mask: BitMask<'a>, to_device: &Matrix, filter: Filter) -> Result<Option<Sampler<'a>>, Error> {
        mask.check()?;
        Ok(Sampler::build(Tex::Bits(mask), to_device, filter))
    }

    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let Some(base) = self.levels.first() else { return [0.0; 4] };
        match self.mode {
            Mode::Nearest => {
                let (w, h) = base.dims();
                let x = (u.max(0.0) as usize).min(w - 1);
                let y = (v.max(0.0) as usize).min(h - 1);
                base.fetch(x, y)
            }
            Mode::Bilinear => bilinear(base, u, v),
            Mode::Box(hu, hv) => box_sample(base, u, v, hu, hv),
            Mode::Mip(l, t) => {
                let (w0, h0) = base.dims();
                let at = |k: usize| -> [f32; 4] {
                    let k = k.min(self.levels.len() - 1);
                    let Some(tex) = self.levels.get(k) else { return [0.0; 4] };
                    let (w, h) = tex.dims();
                    bilinear(tex, u * w as f32 / w0 as f32, v * h as f32 / h0 as f32)
                };
                let a = at(l);
                if t <= 0.0 || l + 1 >= self.levels.len() {
                    return a;
                }
                let b = at(l + 1);
                [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
            }
        }
    }

    /// The separable box filter for unrotated images: one pass over the
    /// source rows under this device row, then one over columns.
    fn box_row(&self, base: &Tex<'_>, hu: f32, hv: f32, x0: i32, y: i32, out: &mut [[f32; 4]]) {
        let (w, h) = base.dims();
        let v = (self.inv.d * (y as f64 + 0.5) + self.inv.f) as f32;
        let ua = (self.inv.a * (x0 as f64 + 0.5) + self.inv.e) as f32;
        let ub = (self.inv.a * (x0 as f64 + out.len() as f64 - 0.5) + self.inv.e) as f32;
        if !(v.is_finite() && ua.is_finite() && ub.is_finite()) {
            out.fill([0.0; 4]);
            return;
        }
        let (lo, hi) = (ua.min(ub), ua.max(ub));
        let k0 = box_range(lo, hu, w).0.floor() as usize;
        let k1 = (box_range(hi, hu, w).1.ceil() as usize).clamp(k0 + 1, w.max(k0 + 1));
        let (v0, v1) = box_range(v, hv, h);
        let mut cols = vec![[0.0f32; 4]; k1 - k0];
        let mut tw = 0.0f32;
        for j in (v0.floor() as usize)..(v1.ceil() as usize).min(h) {
            let jf = j as f32;
            let wy = (v1.min(jf + 1.0) - v0.max(jf)).max(0.0);
            if wy > 0.0 {
                base.accumulate_run(k0, j, wy, &mut cols);
                tw += wy;
            }
        }
        if tw <= 0.0 {
            out.fill([0.0; 4]);
            return;
        }
        for (i, o) in out.iter_mut().enumerate() {
            let u = (self.inv.a * (x0 as f64 + i as f64 + 0.5) + self.inv.e) as f32;
            let (u0, u1) = box_range(u, hu, w);
            let mut s = [0.0f32; 4];
            let mut sw = 0.0f32;
            let i1 = (u1.ceil() as usize).min(k1);
            for k in (u0.floor() as usize).max(k0)..i1 {
                let kf = k as f32;
                let wx = (u1.min(kf + 1.0) - u0.max(kf)).max(0.0);
                if let Some(c) = cols.get(k - k0) {
                    for ch in 0..4 {
                        s[ch] += c[ch] * wx;
                    }
                    sw += wx;
                }
            }
            let norm = sw * tw;
            *o = if norm > 0.0 { s.map(|v| v / norm) } else { [0.0; 4] };
        }
    }

    /// Samples pixels `x0..` of device row `y` into premultiplied 0..1 RGBA.
    pub fn row(&self, x0: i32, y: i32, out: &mut [[f32; 4]]) {
        if let (Mode::Box(hu, hv), Some(base)) = (&self.mode, self.levels.first()) {
            if self.inv.b == 0.0 && self.inv.c == 0.0 {
                self.box_row(base, *hu, *hv, x0, y, out);
                return;
            }
        }
        let p = self.inv.transform_point(Point::new(x0 as f64 + 0.5, y as f64 + 0.5));
        let (du, dv) = (self.inv.a, self.inv.b);
        for (i, o) in out.iter_mut().enumerate() {
            let u = (p.x + du * i as f64) as f32;
            let v = (p.y + dv * i as f64) as f32;
            *o = if u.is_finite() && v.is_finite() {
                self.sample(u, v)
            } else {
                [0.0; 4]
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_sizes() {
        assert!(Image::new(2, 2, ImageFormat::Rgb8, &[0; 12]).is_ok());
        assert_eq!(Image::new(2, 2, ImageFormat::Rgb8, &[0; 11]).unwrap_err(), Error::BadImage);
        assert!(Image::new(0, 2, ImageFormat::Gray8, &[]).is_err());
        let m = BitMask {
            width: 9,
            height: 2,
            data: &[0; 4],
            paint_ones: false,
        };
        assert!(m.check().is_ok());
    }

    #[test]
    fn box_filter_averages_exactly() {
        // A 4×1 image of 0, 255, 0, 255 drawn into 2 pixels: each averages to 127.5.
        let data = [0u8, 255, 0, 255];
        let img = Image::new(4, 1, ImageFormat::Gray8, &data).unwrap();
        let s = Sampler::image(img, &Matrix::scale(0.5, 1.0), Filter::Smooth).unwrap().unwrap();
        let mut out = [[0.0f32; 4]; 2];
        s.row(0, 0, &mut out);
        assert!((out[0][0] - 0.5).abs() < 1e-6 && (out[1][0] - 0.5).abs() < 1e-6);
        let n = Sampler::image(img, &Matrix::scale(0.5, 1.0), Filter::Nearest).unwrap().unwrap();
        n.row(0, 0, &mut out);
        assert_eq!(out[0][0], 1.0);
    }

    #[test]
    fn mipmap_on_rotated_minify() {
        let data: Vec<u8> = (0..64 * 64).map(|i| if (i % 64 + i / 64) % 2 == 0 { 255 } else { 0 }).collect();
        let img = Image::new(64, 64, ImageFormat::Gray8, &data).unwrap();
        let m = Matrix::scale(0.125, 0.125)
            .concat(&Matrix::rotate(0.3))
            .concat(&Matrix::translate(10.0, 10.0));
        let s = Sampler::image(img, &m, Filter::Smooth).unwrap().unwrap();
        let mut out = [[0.0f32; 4]; 4];
        s.row(9, 12, &mut out);
        for o in out {
            assert!((o[0] - 0.5).abs() < 0.05, "{o:?}");
        }
        assert!(Sampler::image(img, &Matrix::scale(0.0, 1.0), Filter::Smooth).unwrap().is_none());
    }

    #[test]
    fn bits_fetch() {
        let data = [0b1010_0000u8];
        let m = BitMask {
            width: 3,
            height: 1,
            data: &data,
            paint_ones: true,
        };
        let t = Tex::Bits(m);
        assert_eq!(t.fetch(0, 0)[0], 1.0);
        assert_eq!(t.fetch(1, 0)[0], 0.0);
    }
}
