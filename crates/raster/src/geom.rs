//! Points, affine matrices and rectangles.

/// A point or vector in user or device space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f64,
    /// Vertical coordinate.
    pub y: f64,
}

impl Point {
    /// A point from its coordinates.
    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    /// Whether both coordinates are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub(crate) fn sub(self, o: Point) -> Point {
        Point::new(self.x - o.x, self.y - o.y)
    }

    pub(crate) fn add(self, o: Point) -> Point {
        Point::new(self.x + o.x, self.y + o.y)
    }

    pub(crate) fn mul(self, k: f64) -> Point {
        Point::new(self.x * k, self.y * k)
    }

    pub(crate) fn dot(self, o: Point) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub(crate) fn cross(self, o: Point) -> f64 {
        self.x * o.y - self.y * o.x
    }

    pub(crate) fn len(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub(crate) fn lerp(self, o: Point, t: f64) -> Point {
        Point::new(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
}

/// An affine transform in PDF order: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
///
/// This is the matrix `[a b c d e f]` of ISO 32000 §8.3.3, applied to row
/// vectors: `[x' y' 1] = [x y 1] × M`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    /// Scale x.
    pub a: f64,
    /// Skew: contribution of x to y.
    pub b: f64,
    /// Skew: contribution of y to x.
    pub c: f64,
    /// Scale y.
    pub d: f64,
    /// Translate x.
    pub e: f64,
    /// Translate y.
    pub f: f64,
}

impl Default for Matrix {
    fn default() -> Self {
        Matrix::identity()
    }
}

impl Matrix {
    /// A matrix from its six entries, in PDF order.
    pub const fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Matrix {
        Matrix { a, b, c, d, e, f }
    }

    /// The identity.
    pub const fn identity() -> Matrix {
        Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    }

    /// A translation.
    pub const fn translate(tx: f64, ty: f64) -> Matrix {
        Matrix::new(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    /// A scale about the origin.
    pub const fn scale(sx: f64, sy: f64) -> Matrix {
        Matrix::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    /// A counter-clockwise rotation (in a y-up space) by `radians`.
    pub fn rotate(radians: f64) -> Matrix {
        let (s, c) = radians.sin_cos();
        Matrix::new(c, s, -s, c, 0.0, 0.0)
    }

    /// The transform that applies `self` first and then `other`.
    ///
    /// The PDF `cm` operator with operand `m` sets `ctm = m.concat(&ctm)`.
    pub fn concat(&self, other: &Matrix) -> Matrix {
        let m = self;
        let n = other;
        Matrix {
            a: m.a * n.a + m.b * n.c,
            b: m.a * n.b + m.b * n.d,
            c: m.c * n.a + m.d * n.c,
            d: m.c * n.b + m.d * n.d,
            e: m.e * n.a + m.f * n.c + n.e,
            f: m.e * n.b + m.f * n.d + n.f,
        }
    }

    /// The determinant of the linear part.
    pub fn determinant(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// The inverse, or `None` if the matrix is singular or not finite.
    pub fn invert(&self) -> Option<Matrix> {
        let det = self.determinant();
        if !det.is_finite() || det == 0.0 || !self.is_finite() {
            return None;
        }
        let id = 1.0 / det;
        let a = self.d * id;
        let b = -self.b * id;
        let c = -self.c * id;
        let d = self.a * id;
        let e = -(self.e * a + self.f * c);
        let f = -(self.e * b + self.f * d);
        let m = Matrix { a, b, c, d, e, f };
        m.is_finite().then_some(m)
    }

    /// Applies the transform to a point.
    pub fn transform_point(&self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }

    /// Applies the linear part (no translation) to a vector.
    pub fn transform_vector(&self, v: Point) -> Point {
        Point::new(self.a * v.x + self.c * v.y, self.b * v.x + self.d * v.y)
    }

    /// Whether every entry is finite.
    pub fn is_finite(&self) -> bool {
        [self.a, self.b, self.c, self.d, self.e, self.f].iter().all(|v| v.is_finite())
    }

    /// Whether the matrix maps axis-aligned rectangles to axis-aligned
    /// rectangles (no rotation other than multiples of 90°, no skew).
    pub fn is_axis_aligned(&self) -> bool {
        (self.b == 0.0 && self.c == 0.0) || (self.a == 0.0 && self.d == 0.0)
    }

    fn singular_values(&self) -> (f64, f64) {
        let s = self.a * self.a + self.b * self.b + self.c * self.c + self.d * self.d;
        let det = self.determinant();
        let disc = (s * s - 4.0 * det * det).max(0.0).sqrt();
        (((s + disc) * 0.5).max(0.0).sqrt(), ((s - disc) * 0.5).max(0.0).sqrt())
    }

    /// The largest factor by which the matrix stretches a vector.
    pub fn max_scale(&self) -> f64 {
        self.singular_values().0
    }

    /// The smallest factor by which the matrix stretches a vector (0 if singular).
    pub fn min_scale(&self) -> f64 {
        self.singular_values().1
    }
}

/// A rectangle with floating-point edges, `x0 ≤ x1` and `y0 ≤ y1` when not empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x0: f64,
    /// Top (smallest y).
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom (largest y).
    pub y1: f64,
}

impl Rect {
    /// A rectangle from two corners in any order.
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }

    /// Whether the rectangle has no area.
    pub fn is_empty(&self) -> bool {
        !(self.x1 > self.x0 && self.y1 > self.y0)
    }

    /// The smallest pixel rectangle containing this one, clamped to ±2^30.
    pub fn round_out(&self) -> IRect {
        let lim = (1u32 << 30) as f64;
        let c = |v: f64| v.clamp(-lim, lim);
        IRect {
            x0: c(self.x0.floor()) as i32,
            y0: c(self.y0.floor()) as i32,
            x1: c(self.x1.ceil()) as i32,
            y1: c(self.y1.ceil()) as i32,
        }
    }
}

/// A half-open rectangle of whole pixels: columns `x0..x1`, rows `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    /// First column.
    pub x0: i32,
    /// First row.
    pub y0: i32,
    /// One past the last column.
    pub x1: i32,
    /// One past the last row.
    pub y1: i32,
}

impl IRect {
    /// A rectangle from its edges.
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> IRect {
        IRect { x0, y0, x1, y1 }
    }

    /// The rectangle `0..width × 0..height`.
    pub const fn from_size(width: u32, height: u32) -> IRect {
        IRect {
            x0: 0,
            y0: 0,
            x1: width as i32,
            y1: height as i32,
        }
    }

    /// Whether the rectangle contains no pixel.
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// Width in pixels (0 if empty).
    pub fn width(&self) -> u32 {
        if self.is_empty() {
            0
        } else {
            (self.x1 as i64 - self.x0 as i64) as u32
        }
    }

    /// Height in pixels (0 if empty).
    pub fn height(&self) -> u32 {
        if self.is_empty() {
            0
        } else {
            (self.y1 as i64 - self.y0 as i64) as u32
        }
    }

    /// The overlap of two rectangles (may be empty).
    pub fn intersect(&self, o: &IRect) -> IRect {
        IRect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        }
    }

    /// Whether `o` lies entirely inside `self`.
    pub fn contains(&self, o: &IRect) -> bool {
        o.is_empty() || (o.x0 >= self.x0 && o.y0 >= self.y0 && o.x1 <= self.x1 && o.y1 <= self.y1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn concat_order_and_inverse() {
        let m = Matrix::scale(2.0, 3.0);
        let n = Matrix::translate(10.0, 20.0);
        let p = Point::new(1.0, 1.0);
        assert!(close(m.concat(&n).transform_point(p), Point::new(12.0, 23.0)));
        assert!(close(n.concat(&m).transform_point(p), Point::new(22.0, 63.0)));
        let r = Matrix::rotate(0.7).concat(&Matrix::new(1.0, 0.3, -0.2, 2.0, 5.0, -7.0));
        let inv = r.invert().unwrap();
        assert!(close(
            inv.transform_point(r.transform_point(Point::new(3.0, -4.0))),
            Point::new(3.0, -4.0)
        ));
        assert!(Matrix::scale(0.0, 1.0).invert().is_none());
        assert!(Matrix::new(f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0).invert().is_none());
    }

    #[test]
    fn scales() {
        let m = Matrix::rotate(0.3).concat(&Matrix::scale(4.0, 0.5));
        assert!((m.max_scale() - 4.0).abs() < 1e-9);
        assert!((m.min_scale() - 0.5).abs() < 1e-9);
        assert!(Matrix::scale(-1.0, 1.0).is_axis_aligned());
        assert!(Matrix::new(0.0, 1.0, -1.0, 0.0, 0.0, 0.0).is_axis_aligned());
        assert!(!Matrix::rotate(0.1).is_axis_aligned());
    }

    #[test]
    fn rects() {
        let a = IRect::new(0, 0, 10, 10);
        let b = IRect::new(5, -5, 20, 5);
        assert_eq!(a.intersect(&b), IRect::new(5, 0, 10, 5));
        assert!(IRect::new(3, 3, 3, 9).is_empty());
        assert_eq!(Rect::new(1.5, 2.2, -0.5, 7.0).round_out(), IRect::new(-1, 2, 2, 7));
        assert_eq!(Rect::new(-1e300, 0.0, 1e300, 1.0).round_out().x0, -(1 << 30));
    }
}
