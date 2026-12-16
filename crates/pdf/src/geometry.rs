//! Rectangles and transformation matrices (ISO 32000-1, 7.9.5 and 8.3).

use crate::object::Object;

/// A rectangle with normalised corners (`llx <= urx`, `lly <= ury`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Lower-left x.
    pub llx: f64,
    /// Lower-left y.
    pub lly: f64,
    /// Upper-right x.
    pub urx: f64,
    /// Upper-right y.
    pub ury: f64,
}

impl Rect {
    /// A rectangle from any two corners; corners are normalised.
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        Rect {
            llx: x1.min(x2),
            lly: y1.min(y2),
            urx: x1.max(x2),
            ury: y1.max(y2),
        }
    }

    /// A rectangle from origin and size.
    pub fn from_xywh(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect::new(x, y, x + w, y + h)
    }

    /// Reads `[a b c d]`; numbers that are not finite make it invalid.
    pub fn from_object(o: &Object) -> Option<Rect> {
        let a = o.as_array()?;
        if a.len() < 4 {
            return None;
        }
        let v: Option<Vec<f64>> = a.iter().take(4).map(Object::as_f64).collect();
        let v = v?;
        Some(Rect::new(v[0], v[1], v[2], v[3]))
    }

    /// `[llx lly urx ury]`.
    pub fn to_object(&self) -> Object {
        Object::numbers(&[self.llx, self.lly, self.urx, self.ury])
    }

    /// Width.
    pub fn width(&self) -> f64 {
        self.urx - self.llx
    }

    /// Height.
    pub fn height(&self) -> f64 {
        self.ury - self.lly
    }

    /// The overlap of two rectangles, or `None` when they do not overlap.
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect {
            llx: self.llx.max(o.llx),
            lly: self.lly.max(o.lly),
            urx: self.urx.min(o.urx),
            ury: self.ury.min(o.ury),
        };
        (r.urx > r.llx && r.ury > r.lly).then_some(r)
    }

    /// True when the rectangle has positive area.
    pub fn is_valid(&self) -> bool {
        self.width() > 0.0 && self.height() > 0.0
    }
}

/// An affine matrix `[a b c d e f]` in PDF's row-vector convention.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    /// The identity.
    pub const IDENTITY: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// A translation.
    pub fn translate(x: f64, y: f64) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// A scale.
    pub fn scale(sx: f64, sy: f64) -> Matrix {
        Matrix([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    /// A counter-clockwise rotation by `degrees`. Multiples of 90 are exact.
    pub fn rotate(degrees: f64) -> Matrix {
        let d = degrees.rem_euclid(360.0);
        let (s, c) = if d == 0.0 {
            (0.0, 1.0)
        } else if d == 90.0 {
            (1.0, 0.0)
        } else if d == 180.0 {
            (0.0, -1.0)
        } else if d == 270.0 {
            (-1.0, 0.0)
        } else {
            d.to_radians().sin_cos()
        };
        Matrix([c, s, -s, c, 0.0, 0.0])
    }

    /// `self` then `other` (apply `self` first).
    pub fn then(&self, other: &Matrix) -> Matrix {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = other.0;
        Matrix([
            a * a2 + b * c2,
            a * b2 + b * d2,
            c * a2 + d * c2,
            c * b2 + d * d2,
            e * a2 + f * c2 + e2,
            e * b2 + f * d2 + f2,
        ])
    }

    /// Transforms a point.
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Reads `[a b c d e f]`.
    pub fn from_object(o: &Object) -> Option<Matrix> {
        let a = o.as_array()?;
        if a.len() != 6 {
            return None;
        }
        let mut m = [0.0; 6];
        for (slot, v) in m.iter_mut().zip(a) {
            *slot = v.as_f64()?;
        }
        Some(Matrix(m))
    }

    /// `[a b c d e f]`.
    pub fn to_object(&self) -> Object {
        Object::numbers(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_normalises() {
        let r = Rect::new(100.0, 200.0, 0.0, 50.0);
        assert_eq!(
            r,
            Rect {
                llx: 0.0,
                lly: 50.0,
                urx: 100.0,
                ury: 200.0
            }
        );
        assert_eq!(r.width(), 100.0);
        let r2 = Rect::from_object(&Object::numbers(&[612.0, 792.0, 0.0, 0.0])).unwrap();
        assert_eq!(r2, Rect::new(0.0, 0.0, 612.0, 792.0));
        assert!(Rect::from_object(&Object::numbers(&[1.0, 2.0])).is_none());
        assert_eq!(
            Rect::new(0.0, 0.0, 10.0, 10.0).intersect(&Rect::new(5.0, 5.0, 20.0, 20.0)),
            Some(Rect::new(5.0, 5.0, 10.0, 10.0))
        );
        assert_eq!(Rect::new(0.0, 0.0, 1.0, 1.0).intersect(&Rect::new(2.0, 2.0, 3.0, 3.0)), None);
    }

    #[test]
    fn matrices() {
        let m = Matrix::rotate(90.0).then(&Matrix::translate(10.0, 0.0));
        assert_eq!(m.apply(1.0, 0.0), (10.0, 1.0));
        assert_eq!(Matrix::scale(2.0, 3.0).apply(1.0, 1.0), (2.0, 3.0));
        assert_eq!(Matrix::IDENTITY.then(&Matrix::IDENTITY), Matrix::IDENTITY);
    }
}
