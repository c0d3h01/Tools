//! Paths and curve flattening.

use crate::geom::{Matrix, Point, Rect};
use crate::Error;

/// How the inside of a path is decided (ISO 32000 §8.5.3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    /// Inside where the winding number is not zero (`f`, `W`).
    #[default]
    NonZero,
    /// Inside where the winding number is odd (`f*`, `W*`).
    EvenOdd,
}

/// One element of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathEl {
    /// Start a new subpath at a point.
    MoveTo(Point),
    /// A straight line to a point.
    LineTo(Point),
    /// A quadratic Bézier curve: control point, end point.
    QuadTo(Point, Point),
    /// A cubic Bézier curve: two control points, end point.
    CubicTo(Point, Point, Point),
    /// Close the current subpath with a line back to its start.
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verb {
    Move,
    Line,
    Quad,
    Cubic,
    Close,
}

/// A sequence of subpaths made of lines and Bézier curves.
///
/// ```
/// use tools_raster::{Path, Point};
/// let mut p = Path::new();
/// p.move_to(10.0, 10.0);
/// p.line_to(90.0, 10.0);
/// p.cubic_to(120.0, 40.0, 120.0, 80.0, 90.0, 90.0);
/// p.close();
/// assert_eq!(p.elements().count(), 4);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    verbs: Vec<Verb>,
    points: Vec<Point>,
}

impl Path {
    /// An empty path.
    pub fn new() -> Path {
        Path::default()
    }

    /// Whether the path has no elements.
    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    /// Removes every element.
    pub fn clear(&mut self) {
        self.verbs.clear();
        self.points.clear();
    }

    /// Starts a subpath (`m`).
    pub fn move_to(&mut self, x: f64, y: f64) {
        self.verbs.push(Verb::Move);
        self.points.push(Point::new(x, y));
    }

    /// Adds a line (`l`).
    pub fn line_to(&mut self, x: f64, y: f64) {
        self.verbs.push(Verb::Line);
        self.points.push(Point::new(x, y));
    }

    /// Adds a quadratic curve.
    pub fn quad_to(&mut self, x1: f64, y1: f64, x: f64, y: f64) {
        self.verbs.push(Verb::Quad);
        self.points.push(Point::new(x1, y1));
        self.points.push(Point::new(x, y));
    }

    /// Adds a cubic curve (`c`; `v` and `y` repeat the current or end point).
    pub fn cubic_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.verbs.push(Verb::Cubic);
        self.points.push(Point::new(x1, y1));
        self.points.push(Point::new(x2, y2));
        self.points.push(Point::new(x, y));
    }

    /// Closes the current subpath (`h`).
    pub fn close(&mut self) {
        self.verbs.push(Verb::Close);
    }

    /// Adds a closed rectangle subpath as the `re` operator does: from
    /// `(x, y)` along x first, then y. Width and height may be negative.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close();
    }

    /// Adds a closed ellipse made of four cubic curves, centred at
    /// `(cx, cy)` with radii `rx`, `ry`, counter-clockwise in a y-up space.
    pub fn ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64) {
        // The magic constant for a quarter circle with the exact midpoint.
        const K: f64 = 0.552_284_749_830_793_4;
        let (kx, ky) = (rx * K, ry * K);
        self.move_to(cx + rx, cy);
        self.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
        self.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
        self.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
        self.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
        self.close();
    }

    /// Adds a closed circle.
    pub fn circle(&mut self, cx: f64, cy: f64, r: f64) {
        self.ellipse(cx, cy, r, r);
    }

    /// Appends every element of another path.
    pub fn extend(&mut self, other: &Path) {
        self.verbs.extend_from_slice(&other.verbs);
        self.points.extend_from_slice(&other.points);
    }

    /// The elements in order.
    pub fn elements(&self) -> impl Iterator<Item = PathEl> + '_ {
        let mut i = 0usize;
        self.verbs.iter().map(move |v| {
            let p = |k: usize| self.points.get(k).copied().unwrap_or_default();
            match v {
                Verb::Move => {
                    i += 1;
                    PathEl::MoveTo(p(i - 1))
                }
                Verb::Line => {
                    i += 1;
                    PathEl::LineTo(p(i - 1))
                }
                Verb::Quad => {
                    i += 2;
                    PathEl::QuadTo(p(i - 2), p(i - 1))
                }
                Verb::Cubic => {
                    i += 3;
                    PathEl::CubicTo(p(i - 3), p(i - 2), p(i - 1))
                }
                Verb::Close => PathEl::Close,
            }
        })
    }

    /// The bounding box of all points, control points included, or `None`
    /// for an empty path.
    pub fn bounds(&self) -> Option<Rect> {
        let first = self.points.first()?;
        let mut r = Rect {
            x0: first.x,
            y0: first.y,
            x1: first.x,
            y1: first.y,
        };
        for p in &self.points {
            r.x0 = r.x0.min(p.x);
            r.y0 = r.y0.min(p.y);
            r.x1 = r.x1.max(p.x);
            r.y1 = r.y1.max(p.y);
        }
        Some(r)
    }

    /// Whether every coordinate is finite.
    pub fn is_finite(&self) -> bool {
        self.points.iter().all(|p| p.is_finite())
    }

    /// The path with every point transformed.
    pub fn transform(&self, m: &Matrix) -> Path {
        Path {
            verbs: self.verbs.clone(),
            points: self.points.iter().map(|p| m.transform_point(*p)).collect(),
        }
    }

    /// If the path is one axis-aligned rectangle once transformed by `m`,
    /// returns it.
    pub fn as_rect(&self, m: &Matrix) -> Option<Rect> {
        let pts: Vec<Point> = match self.verbs.as_slice() {
            [Verb::Move, Verb::Line, Verb::Line, Verb::Line, Verb::Close]
            | [Verb::Move, Verb::Line, Verb::Line, Verb::Line, Verb::Line, Verb::Close]
            | [Verb::Move, Verb::Line, Verb::Line, Verb::Line, Verb::Line] => self.points.iter().map(|p| m.transform_point(*p)).collect(),
            _ => return None,
        };
        let p = |i: usize| pts.get(i).copied().unwrap_or_default();
        if pts.len() == 5 && p(4) != p(0) {
            return None;
        }
        let (a, b, c, d) = (p(0), p(1), p(2), p(3));
        let horizontal_first = a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x;
        let vertical_first = a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y;
        if !(horizontal_first || vertical_first) {
            return None;
        }
        let r = Rect::new(a.x, a.y, c.x, c.y);
        r.x0.is_finite()
            .then_some(r)
            .filter(|r| r.y0.is_finite() && r.x1.is_finite() && r.y1.is_finite())
    }
}

/// Most points a flattened or stroked path may have.
pub(crate) const MAX_POINTS: usize = 1 << 22;
/// Most line segments one curve is split into.
const MAX_CURVE_SEGMENTS: f64 = 512.0;

/// One subpath of a polyline set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sub {
    pub start: usize,
    pub end: usize,
    pub closed: bool,
}

/// Flattened subpaths: points in one buffer, subpaths as index ranges.
#[derive(Debug, Default, Clone)]
pub(crate) struct Polylines {
    pub pts: Vec<Point>,
    pub subs: Vec<Sub>,
}

impl Polylines {
    pub fn clear(&mut self) {
        self.pts.clear();
        self.subs.clear();
    }

    pub fn sub_points(&self, s: &Sub) -> &[Point] {
        self.pts.get(s.start..s.end).unwrap_or(&[])
    }

    fn push(&mut self, p: Point) -> Result<(), Error> {
        if self.pts.len() >= MAX_POINTS {
            return Err(Error::TooComplex);
        }
        self.pts.push(p);
        Ok(())
    }

    fn begin(&mut self, p: Point) -> Result<(), Error> {
        self.end_sub(false);
        let start = self.pts.len();
        self.subs.push(Sub {
            start,
            end: start,
            closed: false,
        });
        self.push(p)
    }

    fn end_sub(&mut self, closed: bool) {
        let n = self.pts.len();
        if let Some(s) = self.subs.last_mut() {
            if s.end == s.start || s.end == n {
                if s.end == s.start {
                    s.end = n;
                }
                s.closed |= closed;
            }
        }
    }
}

fn wang_segments(dd: f64, k: f64, tol: f64) -> usize {
    let n = (k * dd / tol).sqrt().ceil();
    if n.is_nan() {
        1
    } else {
        n.clamp(1.0, MAX_CURVE_SEGMENTS) as usize
    }
}

fn outside(cull: &Option<Rect>, pts: &[Point]) -> bool {
    let Some(r) = cull else { return false };
    pts.iter().all(|p| p.y <= r.y0) || pts.iter().all(|p| p.y >= r.y1) || pts.iter().all(|p| p.x >= r.x1) || pts.iter().all(|p| p.x <= r.x0)
}

/// Flattens `path` transformed by `m` into polylines with at most `tol`
/// deviation (in output units). Curves whose control points all lie on one
/// side outside `cull` become their chords.
pub(crate) fn flatten(path: &Path, m: &Matrix, tol: f64, cull: Option<Rect>, out: &mut Polylines) -> Result<(), Error> {
    out.clear();
    if !m.is_finite() || !path.is_finite() {
        return Err(Error::NonFinite);
    }
    let tol = if tol.is_finite() && tol > 0.0 { tol } else { 0.1 };
    let mut cur = Point::default();
    let mut start = Point::default();
    let mut open = false;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                let p = m.transform_point(p);
                out.begin(p)?;
                cur = p;
                start = p;
                open = true;
            }
            PathEl::Close => {
                if open {
                    out.end_sub(true);
                    open = false;
                    cur = start;
                }
            }
            el => {
                if !open {
                    out.begin(cur)?;
                    start = cur;
                    open = true;
                }
                match el {
                    PathEl::LineTo(p) => {
                        cur = m.transform_point(p);
                        out.push(cur)?;
                    }
                    PathEl::QuadTo(p1, p2) => {
                        let (p1, p2) = (m.transform_point(p1), m.transform_point(p2));
                        if !outside(&cull, &[cur, p1, p2]) {
                            let dd = cur.sub(p1.mul(2.0)).add(p2).len();
                            let n = wang_segments(dd, 0.25, tol);
                            for i in 1..n {
                                let t = i as f64 / n as f64;
                                out.push(cur.lerp(p1, t).lerp(p1.lerp(p2, t), t))?;
                            }
                        }
                        cur = p2;
                        out.push(cur)?;
                    }
                    PathEl::CubicTo(p1, p2, p3) => {
                        let (p1, p2, p3) = (m.transform_point(p1), m.transform_point(p2), m.transform_point(p3));
                        if !outside(&cull, &[cur, p1, p2, p3]) {
                            let d1 = cur.sub(p1.mul(2.0)).add(p2).len();
                            let d2 = p1.sub(p2.mul(2.0)).add(p3).len();
                            let n = wang_segments(d1.max(d2), 0.75, tol);
                            for i in 1..n {
                                let t = i as f64 / n as f64;
                                let u = 1.0 - t;
                                let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                                out.push(Point::new(
                                    a * cur.x + b * p1.x + c * p2.x + d * p3.x,
                                    a * cur.y + b * p1.y + c * p2.y + d * p3.y,
                                ))?;
                            }
                        }
                        cur = p3;
                        out.push(cur)?;
                    }
                    _ => {}
                }
            }
        }
    }
    out.end_sub(false);
    if out.pts.iter().any(|p| !p.is_finite()) {
        return Err(Error::NonFinite);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_circle_within_tolerance() {
        let mut p = Path::new();
        p.circle(0.0, 0.0, 100.0);
        let mut out = Polylines::default();
        flatten(&p, &Matrix::identity(), 0.1, None, &mut out).unwrap();
        assert_eq!(out.subs.len(), 1);
        assert!(out.subs[0].closed);
        let pts = out.sub_points(&out.subs[0]);
        assert!(pts.len() > 40 && pts.len() < 200, "{}", pts.len());
        // Chord midpoints stay within tolerance of the circle (plus the
        // cubic's own 0.03% approximation error).
        for w in pts.windows(2) {
            let mid = w[0].lerp(w[1], 0.5);
            let err = 100.0 - mid.len();
            assert!(err < 0.1 + 0.03, "{err}");
        }
    }

    #[test]
    fn subpaths_and_close() {
        let mut p = Path::new();
        p.move_to(0.0, 0.0);
        p.line_to(10.0, 0.0);
        p.close();
        p.line_to(0.0, 10.0);
        p.move_to(5.0, 5.0);
        let mut out = Polylines::default();
        flatten(&p, &Matrix::identity(), 0.1, None, &mut out).unwrap();
        assert_eq!(out.subs.len(), 3);
        assert!(out.subs[0].closed && !out.subs[1].closed);
        assert_eq!(out.sub_points(&out.subs[1]), &[Point::new(0.0, 0.0), Point::new(0.0, 10.0)]);
        assert_eq!(out.sub_points(&out.subs[2]).len(), 1);
    }

    #[test]
    fn huge_curves_are_bounded() {
        let mut p = Path::new();
        p.move_to(0.0, 0.0);
        p.cubic_to(1e200, -1e200, -1e200, 1e200, 1.0, 1.0);
        let mut out = Polylines::default();
        flatten(&p, &Matrix::identity(), 0.1, None, &mut out).unwrap();
        assert!(out.pts.len() <= 600);
        let mut q = Path::new();
        q.move_to(f64::NAN, 0.0);
        assert_eq!(flatten(&q, &Matrix::identity(), 0.1, None, &mut out).unwrap_err(), Error::NonFinite);
        // Overflow to infinity during the transform is caught too.
        let mut r = Path::new();
        r.move_to(1e300, 1e300);
        assert_eq!(
            flatten(&r, &Matrix::scale(1e300, 1e300), 0.1, None, &mut out).unwrap_err(),
            Error::NonFinite
        );
    }

    #[test]
    fn rect_detection() {
        let mut p = Path::new();
        p.rect(10.0, 20.0, 30.0, -5.0);
        let r = p.as_rect(&Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 100.0)).unwrap();
        assert_eq!(r, Rect::new(10.0, 80.0, 40.0, 85.0));
        assert!(p.as_rect(&Matrix::rotate(0.2)).is_none());
    }
}
