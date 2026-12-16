//! Clip regions and 8-bit masks.

use std::rc::Rc;

use crate::geom::{IRect, Matrix, Rect};
use crate::path::{flatten, FillRule, Path, Polylines};
use crate::raster::Rasterizer;
use crate::stroke::TOLERANCE;
use crate::Error;

/// `a·b / 255`, rounded.
#[inline]
pub(crate) fn mul255(a: u8, b: u8) -> u8 {
    let t = a as u32 * b as u32 + 128;
    ((t + (t >> 8)) >> 8) as u8
}

/// An 8-bit coverage mask over a pixel rectangle, with one value for every
/// pixel outside it. Used for clips and soft masks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    rect: IRect,
    data: Vec<u8>,
    outside: u8,
}

impl Mask {
    /// A mask over `rect` with every value set to `value`, and `outside`
    /// everywhere else.
    pub fn new(rect: IRect, value: u8, outside: u8) -> Result<Mask, Error> {
        let n = (rect.width() as usize).checked_mul(rect.height() as usize).ok_or(Error::BadSize)?;
        if n > crate::canvas::MAX_PIXELS {
            return Err(Error::BadSize);
        }
        Ok(Mask {
            rect,
            data: vec![value; n],
            outside,
        })
    }

    /// A mask from rows of values covering `rect`.
    pub fn from_data(rect: IRect, data: Vec<u8>, outside: u8) -> Result<Mask, Error> {
        if data.len() != rect.width() as usize * rect.height() as usize {
            return Err(Error::BadSize);
        }
        Ok(Mask { rect, data, outside })
    }

    /// The rectangle the stored values cover.
    pub fn rect(&self) -> IRect {
        self.rect
    }

    /// The value for pixels outside [`Mask::rect`].
    pub fn outside(&self) -> u8 {
        self.outside
    }

    /// The stored values, row by row.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The value at a pixel.
    pub fn value(&self, x: i32, y: i32) -> u8 {
        let r = &self.rect;
        if x < r.x0 || y < r.y0 || x >= r.x1 || y >= r.y1 {
            return self.outside;
        }
        let i = (y - r.y0) as usize * r.width() as usize + (x - r.x0) as usize;
        self.data.get(i).copied().unwrap_or(self.outside)
    }

    /// Multiplies `cov` (pixels `x0..` of row `y`) by the mask.
    pub(crate) fn apply(&self, y: i32, x0: i32, cov: &mut [u8]) {
        let r = &self.rect;
        if y < r.y0 || y >= r.y1 {
            if self.outside != 255 {
                cov.iter_mut().for_each(|c| *c = mul255(*c, self.outside));
            }
            return;
        }
        let w = r.width() as usize;
        let row_start = (y - r.y0) as usize * w;
        let row = self.data.get(row_start..row_start + w).unwrap_or(&[]);
        for (i, c) in cov.iter_mut().enumerate() {
            let x = x0 as i64 + i as i64;
            let m = if x >= r.x0 as i64 && x < r.x1 as i64 {
                row.get((x - r.x0 as i64) as usize).copied().unwrap_or(0)
            } else {
                self.outside
            };
            *c = mul255(*c, m);
        }
    }
}

/// The current clip: pixels outside [`Clip::bounds`] are never touched, and
/// inside them an optional mask gives partial coverage.
///
/// Cloning is cheap (the mask is shared), so a renderer can keep one in each
/// saved graphics state.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    rect: IRect,
    mask: Option<Rc<Mask>>,
}

fn near_int(v: f64) -> bool {
    (v - v.round()).abs() <= 1.0 / 256.0
}

impl Clip {
    /// No clipping on a canvas of the given size.
    pub fn new(width: u32, height: u32) -> Clip {
        Clip {
            rect: IRect::from_size(width, height),
            mask: None,
        }
    }

    /// The pixels that may be painted.
    pub fn bounds(&self) -> IRect {
        self.rect
    }

    /// Whether nothing can be painted.
    pub fn is_empty(&self) -> bool {
        self.rect.is_empty()
    }

    /// The coverage mask, if the clip is not a plain rectangle.
    pub fn mask(&self) -> Option<&Mask> {
        self.mask.as_deref()
    }

    /// The coverage of one pixel, 0 to 255.
    pub fn value(&self, x: i32, y: i32) -> u8 {
        if x < self.rect.x0 || y < self.rect.y0 || x >= self.rect.x1 || y >= self.rect.y1 {
            return 0;
        }
        self.mask.as_ref().map_or(255, |m| m.value(x, y))
    }

    /// Intersects with a device-space rectangle. Edges within 1/256 pixel of
    /// whole pixels just shrink the bounds; others make a mask.
    pub fn intersect_rect(&self, r: &Rect) -> Result<Clip, Error> {
        if ![r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()) {
            return Err(Error::NonFinite);
        }
        if [r.x0, r.y0, r.x1, r.y1].iter().all(|&v| near_int(v)) {
            let lim = (1u32 << 30) as f64;
            let ir = IRect::new(
                r.x0.round().clamp(-lim, lim) as i32,
                r.y0.round().clamp(-lim, lim) as i32,
                r.x1.round().clamp(-lim, lim) as i32,
                r.y1.round().clamp(-lim, lim) as i32,
            );
            return Ok(Clip {
                rect: self.rect.intersect(&ir),
                mask: self.mask.clone(),
            });
        }
        let mut p = Path::new();
        p.rect(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0);
        self.intersect_general(&p, &Matrix::identity(), FillRule::NonZero, true)
    }

    /// Intersects with a path (`W` or `W*` followed by a painting operator).
    pub fn intersect_path(&self, path: &Path, ctm: &Matrix, rule: FillRule, anti_alias: bool) -> Result<Clip, Error> {
        if !ctm.is_finite() || !path.is_finite() {
            return Err(Error::NonFinite);
        }
        if let Some(r) = path.as_rect(ctm) {
            if anti_alias || [r.x0, r.y0, r.x1, r.y1].iter().all(|&v| near_int(v)) {
                return self.intersect_rect(&r);
            }
        }
        self.intersect_general(path, ctm, rule, anti_alias)
    }

    fn intersect_general(&self, path: &Path, ctm: &Matrix, rule: FillRule, anti_alias: bool) -> Result<Clip, Error> {
        if self.rect.is_empty() {
            return Ok(self.clone());
        }
        let cur = Rect {
            x0: self.rect.x0 as f64,
            y0: self.rect.y0 as f64,
            x1: self.rect.x1 as f64,
            y1: self.rect.y1 as f64,
        };
        let mut lines = Polylines::default();
        flatten(path, ctm, TOLERANCE, Some(cur), &mut lines)?;
        let mut b = Rect {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        };
        for p in &lines.pts {
            b.x0 = b.x0.min(p.x);
            b.y0 = b.y0.min(p.y);
            b.x1 = b.x1.max(p.x);
            b.y1 = b.y1.max(p.y);
        }
        if b.is_empty() {
            return Ok(Clip {
                rect: IRect::default(),
                mask: None,
            });
        }
        let rect = b.round_out().intersect(&self.rect);
        if rect.is_empty() {
            return Ok(Clip {
                rect: IRect::default(),
                mask: None,
            });
        }
        let mut mask = Mask::new(rect, 0, 0)?;
        let mut ras = Rasterizer::default();
        ras.reset(rect);
        ras.add_polylines(&lines)?;
        let w = rect.width() as usize;
        let old = self.mask.as_deref();
        ras.render(rule, anti_alias, |y, x, cov| {
            let start = (y - rect.y0) as usize * w + (x - rect.x0) as usize;
            if let Some(dst) = mask.data.get_mut(start..start + cov.len()) {
                dst.copy_from_slice(cov);
                if let Some(m) = old {
                    m.apply(y, x, dst);
                }
            }
        });
        Ok(Clip {
            rect,
            mask: Some(Rc::new(mask)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul255_is_exact() {
        for a in 0..=255u32 {
            for b in 0..=255u32 {
                let want = ((a * b) as f64 / 255.0).round() as u8;
                assert_eq!(mul255(a as u8, b as u8), want, "{a} {b}");
            }
        }
    }

    #[test]
    fn rect_fast_path_and_nesting() {
        let c = Clip::new(100, 100);
        let mut p = Path::new();
        p.rect(10.0, 10.0, 50.0, 50.0);
        let c1 = c.intersect_path(&p, &Matrix::identity(), FillRule::NonZero, true).unwrap();
        assert_eq!(c1.bounds(), IRect::new(10, 10, 60, 60));
        assert!(c1.mask().is_none());
        let mut q = Path::new();
        q.circle(60.0, 60.0, 20.0);
        let c2 = c1.intersect_path(&q, &Matrix::identity(), FillRule::NonZero, true).unwrap();
        assert_eq!(c2.bounds(), IRect::new(40, 40, 60, 60));
        assert_eq!(c2.value(59, 59), 255);
        assert_eq!(c2.value(41, 41), 0);
        assert_eq!(c2.value(70, 70), 0);
        let c3 = c2.intersect_rect(&Rect::new(50.5, 0.0, 100.0, 100.0)).unwrap();
        assert_eq!(c3.value(50, 55), 128);
        assert_eq!(c3.value(55, 55), 255);
    }
}
