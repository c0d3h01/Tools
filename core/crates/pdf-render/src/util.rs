//! Small shared helpers: operand access, matrices and bit reading.

use tools_pdf::{Dict, Document, Object};
use tools_raster::{IRect, Matrix, Point, Rect};

/// Operand `i` as a number.
pub(crate) fn num(ops: &[Object], i: usize) -> Option<f64> {
    ops.get(i).and_then(Object::as_f64).filter(|v| v.is_finite())
}

/// Operand `i` as a number, 0 when missing.
pub(crate) fn num0(ops: &[Object], i: usize) -> f64 {
    num(ops, i).unwrap_or(0.0)
}

/// Six numeric operands as a matrix.
pub(crate) fn matrix_ops(ops: &[Object]) -> Option<Matrix> {
    if ops.len() < 6 {
        return None;
    }
    let base = ops.len() - 6;
    let v = |k| num(ops, base + k);
    Some(Matrix::new(v(0)?, v(1)?, v(2)?, v(3)?, v(4)?, v(5)?))
}

/// A `[a b c d e f]` array (references resolved).
pub(crate) fn matrix_obj(doc: &Document, o: Option<&Object>) -> Option<Matrix> {
    let a = doc.resolve(o?).as_array()?;
    if a.len() != 6 {
        return None;
    }
    let mut m = [0.0; 6];
    for (slot, v) in m.iter_mut().zip(a) {
        *slot = doc.resolve(v).as_f64().filter(|v| v.is_finite())?;
    }
    Some(Matrix::new(m[0], m[1], m[2], m[3], m[4], m[5]))
}

/// A numeric array (references resolved); non-numbers become 0.
pub(crate) fn numbers(doc: &Document, o: Option<&Object>) -> Option<Vec<f64>> {
    let a = doc.resolve(o?).as_array()?;
    Some(
        a.iter()
            .map(|v| doc.resolve(v).as_f64().filter(|v| v.is_finite()).unwrap_or(0.0))
            .collect(),
    )
}

/// A number from a dictionary entry.
pub(crate) fn dict_num(doc: &Document, d: &Dict, key: &[u8]) -> Option<f64> {
    d.get(key)
        .map(|o| doc.resolve(o))
        .and_then(Object::as_f64)
        .filter(|v| v.is_finite())
}

/// A boolean from a dictionary entry.
pub(crate) fn dict_bool(doc: &Document, d: &Dict, key: &[u8]) -> Option<bool> {
    d.get(key).map(|o| doc.resolve(o)).and_then(Object::as_bool)
}

/// A rectangle array, normalised so `x0 <= x1` and `y0 <= y1`.
pub(crate) fn rect_obj(doc: &Document, o: Option<&Object>) -> Option<Rect> {
    let v = numbers(doc, o)?;
    if v.len() < 4 {
        return None;
    }
    Some(Rect::new(v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])))
}

/// The device-space bounding box of a user-space rectangle, rounded out.
pub(crate) fn device_bounds(r: &Rect, m: &Matrix) -> IRect {
    let pts = [
        Point::new(r.x0, r.y0),
        Point::new(r.x1, r.y0),
        Point::new(r.x1, r.y1),
        Point::new(r.x0, r.y1),
    ]
    .map(|p| m.transform_point(p));
    let mut out = Rect::new(pts[0].x, pts[0].y, pts[0].x, pts[0].y);
    for p in &pts[1..] {
        out.x0 = out.x0.min(p.x);
        out.y0 = out.y0.min(p.y);
        out.x1 = out.x1.max(p.x);
        out.y1 = out.y1.max(p.y);
    }
    if ![out.x0, out.y0, out.x1, out.y1].iter().all(|v| v.is_finite()) {
        return IRect::default();
    }
    let lim = (1u32 << 30) as f64;
    IRect::new(
        out.x0.floor().clamp(-lim, lim) as i32,
        out.y0.floor().clamp(-lim, lim) as i32,
        out.x1.ceil().clamp(-lim, lim) as i32,
        out.y1.ceil().clamp(-lim, lim) as i32,
    )
}

/// A key for caching things read from the document: the address of the
/// resolved object (stable while the document is borrowed).
pub(crate) fn obj_key(doc: &Document, o: &Object) -> usize {
    doc.resolve(o) as *const Object as usize
}

/// Linear interpolation of `x` from `[x0, x1]` to `[y0, y1]`.
#[inline]
pub(crate) fn interp(x: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> f64 {
    if x1 == x0 {
        y0
    } else {
        y0 + (x - x0) * (y1 - y0) / (x1 - x0)
    }
}

/// Reads big-endian bit fields of up to 32 bits.
pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    /// A reader at the start of `data`.
    pub fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0 }
    }

    /// Reads `n` bits (1 to 32); `None` past the end.
    pub fn read(&mut self, n: u32) -> Option<u32> {
        if n == 0 || n > 32 || self.pos + n as usize > self.data.len() * 8 {
            return None;
        }
        let mut v: u64 = 0;
        for _ in 0..n {
            let byte = self.data.get(self.pos / 8)?;
            let bit = (byte >> (7 - self.pos % 8)) & 1;
            v = (v << 1) | bit as u64;
            self.pos += 1;
        }
        Some(v as u32)
    }

    /// Skips to the next byte boundary.
    pub fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }

    /// Whether `n` more bits are available.
    pub fn has(&self, n: usize) -> bool {
        self.pos + n <= self.data.len() * 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_reader() {
        let mut r = BitReader::new(&[0b1010_1100, 0xFF]);
        assert_eq!(r.read(1), Some(1));
        assert_eq!(r.read(3), Some(0b010));
        assert_eq!(r.read(4), Some(0b1100));
        assert_eq!(r.read(8), Some(0xFF));
        assert_eq!(r.read(1), None);
        let mut r = BitReader::new(&[0x12, 0x34, 0x56]);
        r.read(4);
        r.align();
        assert_eq!(r.read(16), Some(0x3456));
    }

    #[test]
    fn bounds_round_out() {
        let r = Rect::new(0.5, 0.5, 2.2, 3.0);
        assert_eq!(device_bounds(&r, &Matrix::identity()), IRect::new(0, 0, 3, 3));
        let m = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 10.0);
        assert_eq!(device_bounds(&r, &m), IRect::new(0, 7, 3, 10));
    }
}
