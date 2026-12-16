//! Small shared helpers.

use tools_font::OutlineBuilder;

/// Forwards outline commands through an affine matrix `[a b c d e f]`.
pub(crate) struct Transformed<'b> {
    pub inner: &'b mut dyn OutlineBuilder,
    pub m: [f64; 6],
}

impl Transformed<'_> {
    fn t(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.m;
        let (x, y) = (x as f64, y as f64);
        ((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
    }
}

impl OutlineBuilder for Transformed<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.t(x, y);
        self.inner.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.t(x, y);
        self.inner.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.t(x1, y1);
        let (x, y) = self.t(x, y);
        self.inner.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.t(x1, y1);
        let (x2, y2) = self.t(x2, y2);
        let (x, y) = self.t(x, y);
        self.inner.curve_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

/// An outline builder that drops everything (for metrics-only runs).
pub(crate) struct NullBuilder;

impl OutlineBuilder for NullBuilder {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

/// `m1` then `m2` (apply `m1` first), PDF row-vector convention.
pub(crate) fn concat(m1: &[f64; 6], m2: &[f64; 6]) -> [f64; 6] {
    let [a, b, c, d, e, f] = *m1;
    let [a2, b2, c2, d2, e2, f2] = *m2;
    [
        a * a2 + b * c2,
        a * b2 + b * d2,
        c * a2 + d * c2,
        c * b2 + d * d2,
        e * a2 + f * c2 + e2,
        e * b2 + f * d2 + f2,
    ]
}

/// The inverse of an affine matrix, if it has one.
pub(crate) fn invert(m: &[f64; 6]) -> Option<[f64; 6]> {
    let [a, b, c, d, e, f] = *m;
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(e * ia + f * ic), -(e * ib + f * id)])
}

/// Six finite numbers as a matrix (singular ones included), or `None`.
pub(crate) fn finite6(v: &[f64]) -> Option<[f64; 6]> {
    let m: [f64; 6] = v.try_into().ok()?;
    m.iter().all(|x| x.is_finite()).then_some(m)
}

/// A finite, invertible matrix from six numbers, or `None`.
pub(crate) fn finite_matrix(v: &[f64]) -> Option<[f64; 6]> {
    let m: [f64; 6] = v.try_into().ok()?;
    (m.iter().all(|x| x.is_finite()) && (m[0] * m[3] - m[1] * m[2]).abs() > 1e-12).then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invert_round_trips() {
        let m = [2.0, 1.0, -1.0, 3.0, 5.0, 7.0];
        let i = invert(&m).unwrap();
        let id = concat(&m, &i);
        for (got, want) in id.iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) {
            assert!((got - want).abs() < 1e-12);
        }
        assert!(invert(&[0.0; 6]).is_none());
        assert!(finite_matrix(&[1.0, 0.0, 0.0, f64::NAN, 0.0, 0.0]).is_none());
        assert!(finite_matrix(&[1.0, 0.0]).is_none());
    }
}
