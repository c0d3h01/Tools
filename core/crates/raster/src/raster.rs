//! Exact-area scan conversion with a one-row accumulation buffer.
//!
//! See DESIGN.md, "Scan conversion". Edges are clipped to the target
//! rectangle in f64 and stored relative to its origin in f32; each pixel row
//! is processed by walking the active edges' pieces across cells into
//! `acc`, then sweeping a prefix sum that gives each pixel's average winding
//! number, to which the fill rule is applied.

use crate::geom::{IRect, Point};
use crate::path::{FillRule, Polylines};
use crate::Error;

/// Most edges one fill may have.
const MAX_EDGES: usize = 1 << 22;

#[derive(Debug, Clone, Copy)]
struct Edge {
    x0: f32,
    y0: f32,
    y1: f32,
    dxdy: f32,
    dir: f32,
}

/// Reusable scan converter.
#[derive(Debug, Default)]
pub(crate) struct Rasterizer {
    edges: Vec<Edge>,
    active: Vec<usize>,
    acc: Vec<f32>,
    cov: Vec<u8>,
    width: usize,
    height: usize,
    origin: (i32, i32),
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

impl Rasterizer {
    /// Starts a new shape over the pixel rectangle `rect`.
    pub fn reset(&mut self, rect: IRect) {
        self.edges.clear();
        self.width = rect.width() as usize;
        self.height = rect.height() as usize;
        self.origin = (rect.x0, rect.y0);
    }

    /// Adds every subpath of `lines` (in device pixels) as a closed polygon.
    pub fn add_polylines(&mut self, lines: &Polylines) -> Result<(), Error> {
        for s in &lines.subs {
            let pts = lines.sub_points(s);
            if pts.len() < 2 {
                continue;
            }
            for w in pts.windows(2) {
                self.add_line(w[0], w[1])?;
            }
            if let (Some(&a), Some(&b)) = (pts.last(), pts.first()) {
                self.add_line(a, b)?;
            }
        }
        Ok(())
    }

    /// Adds one closed polygon given by its vertices (device pixels).
    pub fn add_polygon(&mut self, pts: &[Point]) -> Result<(), Error> {
        if pts.len() < 2 {
            return Ok(());
        }
        for w in pts.windows(2) {
            self.add_line(w[0], w[1])?;
        }
        if let (Some(&a), Some(&b)) = (pts.last(), pts.first()) {
            self.add_line(a, b)?;
        }
        Ok(())
    }

    /// Adds one edge in device pixels, clipped to the rectangle.
    pub fn add_line(&mut self, p: Point, q: Point) -> Result<(), Error> {
        if !p.is_finite() || !q.is_finite() {
            return Err(Error::NonFinite);
        }
        if p.y == q.y {
            return Ok(());
        }
        let (mut a, mut b, dir) = if q.y > p.y { (p, q, 1.0f32) } else { (q, p, -1.0f32) };
        let ox = self.origin.0 as f64;
        let oy = self.origin.1 as f64;
        let (cx0, cy0, cx1, cy1) = (ox, oy, ox + self.width as f64, oy + self.height as f64);
        if b.y <= cy0 || a.y >= cy1 {
            return Ok(());
        }
        if a.y < cy0 {
            a = Point::new(lerp(a.x, b.x, (cy0 - a.y) / (b.y - a.y)), cy0);
        }
        if b.y > cy1 {
            b = Point::new(lerp(a.x, b.x, (cy1 - a.y) / (b.y - a.y)), cy1);
        }
        if a.x >= cx1 && b.x >= cx1 {
            return Ok(());
        }
        // Split where the segment crosses the left and right borders.
        let mut ys = [a.y, b.y, b.y, b.y];
        let mut n = 1;
        for bx in [cx0, cx1] {
            if (a.x < bx) != (b.x < bx) && a.x != b.x {
                let t = (bx - a.x) / (b.x - a.x);
                let y = lerp(a.y, b.y, t);
                if y > a.y && y < b.y {
                    ys[n] = y;
                    n += 1;
                }
            }
        }
        ys[n] = b.y;
        n += 1;
        let used = &mut ys[1..n];
        used.sort_by(|x, y| x.total_cmp(y));
        let mut prev = a;
        for &y in used.iter() {
            let t = if b.y > a.y { (y - a.y) / (b.y - a.y) } else { 1.0 };
            let cur = Point::new(lerp(a.x, b.x, t), y);
            if cur.y > prev.y {
                let mid = (prev.x + cur.x) * 0.5;
                if mid < cx1 {
                    let (x0, x1) = if mid <= cx0 {
                        (cx0, cx0)
                    } else {
                        (prev.x.clamp(cx0, cx1), cur.x.clamp(cx0, cx1))
                    };
                    self.push_edge(x0 - ox, prev.y - oy, x1 - ox, cur.y - oy, dir)?;
                }
            }
            prev = cur;
        }
        Ok(())
    }

    fn push_edge(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, dir: f32) -> Result<(), Error> {
        let (fy0, fy1) = (y0 as f32, y1 as f32);
        if fy1 <= fy0 {
            return Ok(());
        }
        if self.edges.len() >= MAX_EDGES {
            return Err(Error::TooComplex);
        }
        // Slope in f64, kept finite so `0 × slope` can never be NaN.
        let dxdy = ((x1 - x0) / (y1 - y0)).clamp(-1e30, 1e30);
        let dxdy = if dxdy.is_nan() { 0.0 } else { dxdy as f32 };
        self.edges.push(Edge {
            x0: x0 as f32,
            y0: fy0,
            y1: fy1,
            dxdy,
            dir,
        });
        Ok(())
    }

    /// Bounds of the added edges in device pixels, or `None` if there are none.
    /// Horizontal extent runs to the right border because a shape may be
    /// open on the right.
    pub fn row_range(&self) -> Option<(usize, usize)> {
        let mut y0 = f32::INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for e in &self.edges {
            y0 = y0.min(e.y0);
            y1 = y1.max(e.y1);
        }
        if y1 <= y0 {
            return None;
        }
        Some(((y0.floor().max(0.0)) as usize, (y1.ceil() as usize).min(self.height)))
    }

    /// Converts the shape to coverage and calls `emit(y, x, coverage)` for
    /// every row with anything inside, with `y` and `x` in device pixels.
    pub fn render(&mut self, rule: FillRule, anti_alias: bool, mut emit: impl FnMut(i32, i32, &[u8])) {
        let Some((ry0, ry1)) = self.row_range() else { return };
        let w = self.width;
        // `acc` is all zeros between calls (every row clears what it
        // touched), so it only ever grows.
        if self.acc.len() < w + 2 {
            self.acc.resize(w + 2, 0.0);
        }
        if self.cov.len() < w {
            self.cov.resize(w, 0);
        }
        self.edges.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        self.active.clear();
        let mut next = 0usize;
        let wf = w as f32;
        for y in ry0..ry1 {
            let yf = y as f32;
            let ybot = yf + 1.0;
            while next < self.edges.len() && self.edges[next].y0 < ybot {
                self.active.push(next);
                next += 1;
            }
            let edges = &self.edges;
            self.active.retain(|&i| edges.get(i).is_some_and(|e| e.y1 > yf));
            if self.active.is_empty() {
                continue;
            }
            let mut xmin = usize::MAX;
            let mut xmax = 0usize;
            for &i in &self.active {
                let Some(e) = self.edges.get(i) else { continue };
                let ya = e.y0.max(yf);
                let yb = e.y1.min(ybot);
                if yb <= ya {
                    continue;
                }
                let xa = (e.x0 + (ya - e.y0) * e.dxdy).clamp(0.0, wf);
                let xb = (e.x0 + (yb - e.y0) * e.dxdy).clamp(0.0, wf);
                let dy = (yb - ya) * e.dir;
                let (l, r) = if xa < xb { (xa, xb) } else { (xb, xa) };
                let c0 = (l as usize).min(w);
                let c1 = (r as usize).min(w);
                xmin = xmin.min(c0);
                xmax = xmax.max(c1);
                accumulate(&mut self.acc, l, r, c0, c1, dy);
            }
            if xmin == usize::MAX {
                continue;
            }
            // Sweep: prefix sum gives the average winding number per pixel.
            let mut s = 0.0f32;
            let mut end = w;
            let clear_to = (xmax + 2).min(w + 2);
            for x in xmin..w {
                let a = self.acc.get_mut(x).map(std::mem::take).unwrap_or(0.0);
                s += a;
                if x > xmax && s.abs() < 1e-4 {
                    end = x;
                    break;
                }
                let c = coverage(s, rule, anti_alias);
                if let Some(slot) = self.cov.get_mut(x) {
                    *slot = c;
                }
            }
            for v in self.acc.get_mut(xmin..clear_to).unwrap_or(&mut []) {
                *v = 0.0;
            }
            if let Some(row) = self.cov.get(xmin..end) {
                // Trim zero coverage at both ends.
                let first = row.iter().position(|&c| c != 0);
                if let Some(f) = first {
                    let last = row.iter().rposition(|&c| c != 0).unwrap_or(f);
                    if let Some(span) = row.get(f..=last) {
                        emit(self.origin.1 + y as i32, self.origin.0 + (xmin + f) as i32, span);
                    }
                }
            }
        }
    }
}

/// Adds a straight piece of edge inside one row, spanning x from `l` to `r`
/// (cells `c0..=c1`) with signed height `dy`.
#[inline]
fn accumulate(acc: &mut [f32], l: f32, r: f32, c0: usize, c1: usize, dy: f32) {
    if c0 == c1 || r - l < 1e-6 {
        let mid = (l + r) * 0.5 - c0 as f32;
        add(acc, c0, dy * (1.0 - mid));
        add(acc, c0 + 1, dy * mid);
        return;
    }
    let per_x = dy / (r - l);
    for c in c0..=c1 {
        let cx = c as f32;
        let xs = l.max(cx);
        let xe = r.min(cx + 1.0);
        if xe <= xs {
            continue;
        }
        let part = per_x * (xe - xs);
        let mid = (xs + xe) * 0.5 - cx;
        add(acc, c, part * (1.0 - mid));
        add(acc, c + 1, part * mid);
    }
}

#[inline]
fn add(acc: &mut [f32], i: usize, v: f32) {
    if let Some(a) = acc.get_mut(i) {
        *a += v;
    }
}

#[inline]
fn coverage(w: f32, rule: FillRule, anti_alias: bool) -> u8 {
    let a = w.abs();
    let c = match rule {
        FillRule::NonZero => a.min(1.0),
        FillRule::EvenOdd => {
            let t = a - 2.0 * (a * 0.5).floor();
            if t > 1.0 {
                2.0 - t
            } else {
                t
            }
        }
    };
    if anti_alias {
        (c * 255.0 + 0.5) as u8
    } else if c >= 0.5 {
        255
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(r: &mut Rasterizer, rule: FillRule, w: usize, h: usize) -> Vec<u8> {
        let mut img = vec![0u8; w * h];
        r.render(rule, true, |y, x, cov| {
            for (i, &c) in cov.iter().enumerate() {
                img[y as usize * w + x as usize + i] = c;
            }
        });
        img
    }

    fn poly(r: &mut Rasterizer, pts: &[(f64, f64)]) {
        let pts: Vec<Point> = pts.iter().map(|&(x, y)| Point::new(x, y)).collect();
        r.add_polygon(&pts).unwrap();
    }

    #[test]
    fn fractional_rect_is_exact() {
        let mut r = Rasterizer::default();
        r.reset(IRect::new(0, 0, 8, 8));
        poly(&mut r, &[(1.25, 2.5), (5.75, 2.5), (5.75, 6.0), (1.25, 6.0)]);
        let img = render(&mut r, FillRule::NonZero, 8, 8);
        let at = |x: usize, y: usize| img[y * 8 + x] as f32 / 255.0;
        assert!((at(1, 2) - 0.75 * 0.5).abs() < 0.003);
        assert!((at(3, 4) - 1.0).abs() < 0.003);
        assert!((at(5, 3) - 0.75).abs() < 0.003);
        assert_eq!(at(6, 3), 0.0);
        assert_eq!(at(3, 6), 0.0);
    }

    #[test]
    fn open_to_the_right_and_left() {
        let mut r = Rasterizer::default();
        r.reset(IRect::new(10, 10, 20, 20));
        poly(&mut r, &[(-1e30, 12.0), (1e30, 12.0), (1e30, 14.0), (-1e30, 14.0)]);
        let img = render(&mut r, FillRule::NonZero, 30, 30);
        for x in 10..20 {
            assert_eq!(img[12 * 30 + x], 255);
            assert_eq!(img[13 * 30 + x], 255);
            assert_eq!(img[14 * 30 + x], 0);
        }
        assert_eq!(img[12 * 30 + 9], 0);
    }

    #[test]
    fn even_odd_hole() {
        let mut r = Rasterizer::default();
        r.reset(IRect::new(0, 0, 10, 10));
        poly(&mut r, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        poly(&mut r, &[(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)]);
        let eo = render(&mut r, FillRule::EvenOdd, 10, 10);
        assert_eq!(eo[5 * 10 + 5], 0);
        assert_eq!(eo[5 * 10 + 1], 255);
        let nz = render(&mut r, FillRule::NonZero, 10, 10);
        assert_eq!(nz[5 * 10 + 5], 255);
    }

    #[test]
    fn coverage_rules() {
        assert_eq!(coverage(0.5, FillRule::EvenOdd, true), 128);
        assert_eq!(coverage(1.5, FillRule::EvenOdd, true), 128);
        assert_eq!(coverage(2.0, FillRule::EvenOdd, true), 0);
        assert_eq!(coverage(-3.0, FillRule::EvenOdd, true), 255);
        assert_eq!(coverage(-2.0, FillRule::NonZero, true), 255);
        assert_eq!(coverage(0.4, FillRule::NonZero, false), 0);
    }
}
