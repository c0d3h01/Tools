//! Colours, gradients and shaders.

use crate::geom::{Matrix, Point};
use crate::Error;

/// A colour with straight (not premultiplied) alpha, each component 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Alpha (opacity).
    pub a: f32,
}

impl Color {
    /// Opaque black.
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    /// Opaque white.
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    /// Fully transparent.
    pub const TRANSPARENT: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

    /// An opaque colour.
    pub const fn rgb(r: f32, g: f32, b: f32) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    /// A colour with alpha.
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }

    /// A grey level.
    pub const fn gray(v: f32) -> Color {
        Color::rgb(v, v, v)
    }

    /// Premultiplied 8-bit RGBA. NaN components count as 0.
    pub fn to_premul(self) -> [u8; 4] {
        premul([self.r, self.g, self.b, self.a])
    }
}

/// Straight 0..1 RGBA to premultiplied 8-bit.
#[inline]
pub(crate) fn premul(c: [f32; 4]) -> [u8; 4] {
    let cl = |v: f32| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let a = cl(c[3]);
    let q = |v: f32| (cl(v) * a * 255.0 + 0.5) as u8;
    [q(c[0]), q(c[1]), q(c[2]), (a * 255.0 + 0.5) as u8]
}

/// Number of entries in a gradient's colour table.
const LUT_SIZE: usize = 1024;

/// A colour ramp sampled from a function of `t` in `[0, 1]`.
///
/// The function (for PDF: the shading's `Function` over its `Domain`, then
/// the colour space conversion) is called [`Gradient::SAMPLES`] times, once,
/// when the gradient is made.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    lut: Vec<[u8; 4]>,
}

impl Gradient {
    /// How many times the colour function is sampled.
    pub const SAMPLES: usize = LUT_SIZE;

    /// Samples `f(t)`, which returns straight RGBA in 0..1.
    pub fn new(f: impl Fn(f32) -> [f32; 4]) -> Gradient {
        let lut = (0..LUT_SIZE).map(|i| premul(f(i as f32 / (LUT_SIZE - 1) as f32))).collect();
        Gradient { lut }
    }

    /// A linear ramp between two colours.
    pub fn two_colors(a: Color, b: Color) -> Gradient {
        Gradient::new(|t| {
            [
                a.r + (b.r - a.r) * t,
                a.g + (b.g - a.g) * t,
                a.b + (b.b - a.b) * t,
                a.a + (b.a - a.a) * t,
            ]
        })
    }

    #[inline]
    fn at(&self, t: f32) -> [u8; 4] {
        let i = (t.clamp(0.0, 1.0) * (LUT_SIZE - 1) as f32 + 0.5) as usize;
        self.lut.get(i).copied().unwrap_or([0; 4])
    }
}

/// An axial shading (type 2, §8.7.4.5.3): colour varies along the line
/// from `start` to `end` and is constant across it.
#[derive(Debug, Clone, PartialEq)]
pub struct AxialGradient {
    /// Where `t = 0`, in shading space.
    pub start: Point,
    /// Where `t = 1`, in shading space.
    pub end: Point,
    /// Whether to extend the colour past the start and past the end.
    pub extend: [bool; 2],
    /// Shading space to device space.
    pub matrix: Matrix,
    /// The colours.
    pub gradient: Gradient,
}

/// A radial shading (type 3, §8.7.4.5.4): a family of circles blending from
/// `(c0, r0)` at `t = 0` to `(c1, r1)` at `t = 1`; later circles paint over
/// earlier ones.
#[derive(Debug, Clone, PartialEq)]
pub struct RadialGradient {
    /// Centre of the start circle, in shading space.
    pub c0: Point,
    /// Radius of the start circle.
    pub r0: f64,
    /// Centre of the end circle.
    pub c1: Point,
    /// Radius of the end circle.
    pub r1: f64,
    /// Whether to extend before the start circle and past the end circle.
    pub extend: [bool; 2],
    /// Shading space to device space.
    pub matrix: Matrix,
    /// The colours.
    pub gradient: Gradient,
}

/// A colour per device pixel, for shading types the crate does not build in
/// (function-based and mesh shadings) or any other per-pixel paint.
pub trait Shader {
    /// The straight RGBA colour (0..1) at a device point (a pixel centre),
    /// or `None` where the shading paints nothing.
    fn color_at(&self, x: f64, y: f64) -> Option<[f32; 4]>;

    /// Fills `out` with premultiplied colours for pixels `x0..` of row `y`
    /// (transparent where nothing is painted). The default calls
    /// [`Shader::color_at`] at each pixel centre.
    fn shade_row(&self, x0: i32, y: i32, out: &mut [[u8; 4]]) {
        let yc = y as f64 + 0.5;
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.color_at(x0 as f64 + i as f64 + 0.5, yc).map_or([0; 4], premul);
        }
    }
}

/// What fills a shape.
#[derive(Clone, Copy)]
pub enum Paint<'a> {
    /// One colour.
    Solid(Color),
    /// An axial gradient.
    Axial(&'a AxialGradient),
    /// A radial gradient.
    Radial(&'a RadialGradient),
    /// A caller-defined shader.
    Shader(&'a dyn Shader),
}

impl std::fmt::Debug for Paint<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Paint::Solid(c) => f.debug_tuple("Solid").field(c).finish(),
            Paint::Axial(g) => f.debug_tuple("Axial").field(g).finish(),
            Paint::Radial(g) => f.debug_tuple("Radial").field(g).finish(),
            Paint::Shader(_) => f.write_str("Shader"),
        }
    }
}

/// A paint ready to fill rows.
pub(crate) enum Prepared<'a> {
    Solid([u8; 4]),
    Axial {
        g: &'a Gradient,
        inv: Matrix,
        p0: Point,
        dir: Point,
        extend: [bool; 2],
    },
    Radial {
        g: &'a RadialGradient,
        inv: Matrix,
    },
    Shader(&'a dyn Shader),
    Nothing,
}

impl<'a> Prepared<'a> {
    pub fn new(p: &Paint<'a>) -> Result<Prepared<'a>, Error> {
        Ok(match *p {
            Paint::Solid(c) => {
                if ![c.r, c.g, c.b, c.a].iter().all(|v| v.is_finite()) {
                    return Err(Error::NonFinite);
                }
                Prepared::Solid(c.to_premul())
            }
            Paint::Axial(a) => {
                let d = a.end.sub(a.start);
                let l2 = d.dot(d);
                match a.matrix.invert() {
                    Some(inv) if l2 > 0.0 && l2.is_finite() && a.start.is_finite() => Prepared::Axial {
                        g: &a.gradient,
                        inv,
                        p0: a.start,
                        dir: d.mul(1.0 / l2),
                        extend: a.extend,
                    },
                    _ => Prepared::Nothing,
                }
            }
            Paint::Radial(r) => {
                let ok = r.c0.is_finite() && r.c1.is_finite() && r.r0.is_finite() && r.r1.is_finite();
                match r.matrix.invert() {
                    Some(inv) if ok => Prepared::Radial { g: r, inv },
                    _ => Prepared::Nothing,
                }
            }
            Paint::Shader(s) => Prepared::Shader(s),
        })
    }

    /// Fills `out` with premultiplied colours for pixels `x0..` of row `y`.
    pub fn row(&self, x0: i32, y: i32, out: &mut [[u8; 4]]) {
        match self {
            Prepared::Solid(c) => out.fill(*c),
            Prepared::Nothing => out.fill([0; 4]),
            Prepared::Shader(s) => s.shade_row(x0, y, out),
            Prepared::Axial { g, inv, p0, dir, extend } => {
                let p = inv.transform_point(Point::new(x0 as f64 + 0.5, y as f64 + 0.5));
                let t0 = p.sub(*p0).dot(*dir);
                let dt = inv.transform_vector(Point::new(1.0, 0.0)).dot(*dir);
                for (i, o) in out.iter_mut().enumerate() {
                    let t = (t0 + dt * i as f64) as f32;
                    *o = if (t < 0.0 && !extend[0]) || (t > 1.0 && !extend[1]) || t.is_nan() {
                        [0; 4]
                    } else {
                        g.at(t)
                    };
                }
            }
            Prepared::Radial { g, inv } => {
                let yc = y as f64 + 0.5;
                for (i, o) in out.iter_mut().enumerate() {
                    let p = inv.transform_point(Point::new(x0 as f64 + i as f64 + 0.5, yc));
                    *o = match radial_t(g, p) {
                        Some(s) => g.gradient.at(s as f32),
                        None => [0; 4],
                    };
                }
            }
        }
    }
}

/// The largest `s` for which `p` lies on the circle `c(s), r(s)` with
/// `r(s) ≥ 0` and `s` in the allowed range, per §8.7.4.5.4.
pub(crate) fn radial_t(g: &RadialGradient, p: Point) -> Option<f64> {
    let cd = g.c1.sub(g.c0);
    let dr = g.r1 - g.r0;
    let pd = p.sub(g.c0);
    let a = cd.dot(cd) - dr * dr;
    let b = pd.dot(cd) + g.r0 * dr;
    let c = pd.dot(pd) - g.r0 * g.r0;
    let ok = |s: f64| -> bool { s.is_finite() && g.r0 + s * dr >= 0.0 && (s >= 0.0 || g.extend[0]) && (s <= 1.0 || g.extend[1]) };
    let scale = cd.dot(cd) + dr * dr;
    if a.abs() <= 1e-12 * scale.max(1e-300) {
        // Linear case: 2·b·s = c.
        if b == 0.0 {
            return None;
        }
        let s = c / (2.0 * b);
        return ok(s).then_some(s);
    }
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let (s1, s2) = ((b + sq) / a, (b - sq) / a);
    let (hi, lo) = if s1 >= s2 { (s1, s2) } else { (s2, s1) };
    if ok(hi) {
        Some(hi)
    } else if ok(lo) {
        Some(lo)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radial(c0: (f64, f64), r0: f64, c1: (f64, f64), r1: f64, extend: [bool; 2]) -> RadialGradient {
        RadialGradient {
            c0: Point::new(c0.0, c0.1),
            r0,
            c1: Point::new(c1.0, c1.1),
            r1,
            extend,
            matrix: Matrix::identity(),
            gradient: Gradient::two_colors(Color::BLACK, Color::WHITE),
        }
    }

    #[test]
    fn concentric() {
        let g = radial((0.0, 0.0), 10.0, (0.0, 0.0), 50.0, [false, false]);
        assert!((radial_t(&g, Point::new(30.0, 0.0)).unwrap() - 0.5).abs() < 1e-12);
        assert!(radial_t(&g, Point::new(5.0, 0.0)).is_none());
        assert!(radial_t(&g, Point::new(60.0, 0.0)).is_none());
        let e = radial((0.0, 0.0), 10.0, (0.0, 0.0), 50.0, [true, true]);
        assert!((radial_t(&e, Point::new(5.0, 0.0)).unwrap() + 0.125).abs() < 1e-12);
        assert!((radial_t(&e, Point::new(70.0, 0.0)).unwrap() - 1.5).abs() < 1e-12);
    }

    #[test]
    fn cone_takes_largest_s() {
        // Two equal circles side by side: a = |cd|² > 0, a cylinder.
        let g = radial((0.0, 0.0), 10.0, (40.0, 0.0), 10.0, [false, false]);
        // A point inside both circles uses the later one.
        // |35 − 40s| = 10 gives s = 1.125 (outside, not extended) or 0.625.
        let s = radial_t(&g, Point::new(35.0, 0.0)).unwrap();
        assert!((s - 0.625).abs() < 1e-12);
        let e = radial((0.0, 0.0), 10.0, (40.0, 0.0), 10.0, [false, true]);
        assert!((radial_t(&e, Point::new(35.0, 0.0)).unwrap() - 1.125).abs() < 1e-12);
        let pc = Point::new(20.0, 0.0);
        let s = radial_t(&g, pc).unwrap();
        // The circle at s has centre 40s, radius 10: |20 - 40s| = 10 → s = 0.75 (largest).
        assert!((s - 0.75).abs() < 1e-12);
        // Outside the swept region.
        assert!(radial_t(&g, Point::new(20.0, 30.0)).is_none());
    }

    #[test]
    fn linear_case() {
        // r grows exactly as the centre moves: a = 0.
        let g = radial((0.0, 0.0), 0.0, (10.0, 0.0), 10.0, [false, false]);
        let s = radial_t(&g, Point::new(10.0, 5.0)).unwrap();
        let c = Point::new(10.0 * s, 0.0);
        assert!((Point::new(10.0, 5.0).sub(c).len() - 10.0 * s).abs() < 1e-9);
    }

    #[test]
    fn gradient_lut() {
        let g = Gradient::two_colors(Color::BLACK, Color::WHITE);
        assert_eq!(g.at(0.0), [0, 0, 0, 255]);
        assert_eq!(g.at(1.0), [255, 255, 255, 255]);
        assert_eq!(g.at(0.5)[0], 128);
        assert_eq!(Color::rgba(1.0, 0.5, f32::NAN, 0.5).to_premul(), [128, 64, 0, 128]);
    }
}
