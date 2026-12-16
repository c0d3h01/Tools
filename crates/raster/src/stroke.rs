//! Converting strokes to fill outlines.
//!
//! A stroke becomes a union of convex pieces (one per segment, join and cap),
//! all with the same orientation, filled with the nonzero rule. See
//! DESIGN.md, "Stroking".

use crate::geom::{Matrix, Point};
use crate::path::{flatten, Path, Polylines, Sub, MAX_POINTS};
use crate::Error;

/// The shape at the open ends of a stroked subpath (`J`, §8.4.3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    /// The stroke ends square at the end point.
    #[default]
    Butt,
    /// A half disc of the line width's diameter.
    Round,
    /// The stroke goes on half the line width past the end point.
    Square,
}

/// The shape at corners of a stroked path (`j`, §8.4.3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    /// Outer edges extended to meet, unless the miter limit is exceeded.
    #[default]
    Miter,
    /// A pie slice of a disc around the corner.
    Round,
    /// The outer corners joined by a straight line.
    Bevel,
}

/// A dash pattern (`d`, §8.4.3.6): lengths of alternating dashes and gaps in
/// user space, and the distance into the pattern at which each subpath starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dash {
    /// Dash and gap lengths. An odd count repeats the array; an empty array,
    /// an all-zero array or a negative entry means a solid line.
    pub array: Vec<f64>,
    /// Where in the pattern each subpath starts.
    pub phase: f64,
}

/// How a path is stroked.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    /// Line width in user space. Zero draws the thinnest line the device
    /// can show (1 device pixel).
    pub width: f64,
    /// End caps.
    pub cap: LineCap,
    /// Corner joins.
    pub join: LineJoin,
    /// Longest miter, as a ratio of miter length to line width (PDF default 10).
    pub miter_limit: f64,
    /// Dash pattern, or `None` for a solid line.
    pub dash: Option<Dash>,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        StrokeStyle {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            dash: None,
        }
    }
}

/// Device-dependent stroking choices.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StrokeOptions {
    /// Automatic stroke adjustment (§10.7.5): for unrotated strokes, round
    /// the width to whole pixels and put straight lines' edges on pixel
    /// boundaries so equal lines look equal.
    pub stroke_adjust: bool,
    /// Draw any stroke thinner than this many device pixels (in its thinnest
    /// direction) as a line exactly this wide. 0 turns it off; viewers often
    /// use 1 so hairline rules stay visible at low resolution.
    pub thin_line_px: f64,
}

/// Flattening tolerance in device pixels.
pub(crate) const TOLERANCE: f64 = 0.05;
/// Most dashes one stroke may produce before it is drawn solid.
const MAX_DASHES: f64 = (1u32 << 20) as f64;

fn rot90(v: Point) -> Point {
    Point::new(-v.y, v.x)
}

/// Collects one polygon at a time, fixes its orientation and hands it on.
struct Emitter<'a, F: FnMut(&[Point]) -> Result<(), Error>> {
    buf: Vec<Point>,
    to_device: Option<&'a Matrix>,
    tol: f64,
    sink: F,
}

impl<F: FnMut(&[Point]) -> Result<(), Error>> Emitter<'_, F> {
    fn emit(&mut self) -> Result<(), Error> {
        let pts = &mut self.buf;
        if pts.len() >= 3 {
            let mut area = 0.0;
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                area += a.cross(b);
            }
            if area < 0.0 {
                pts.reverse();
            }
            if let Some(m) = self.to_device {
                for p in pts.iter_mut() {
                    *p = m.transform_point(*p);
                }
            }
            (self.sink)(pts)?;
        }
        self.buf.clear();
        Ok(())
    }

    /// Points of an arc around `c` starting at offset `v0` and turning by
    /// `sweep` radians, excluding the start, including the end.
    ///
    /// Inner points sit slightly outside the circle, at the radius where
    /// each polygon sector has the same area as the circle sector, so round
    /// caps and joins have the right weight.
    fn arc(&mut self, c: Point, v0: Point, sweep: f64) {
        let r = v0.len();
        let tol = self.tol * 0.5;
        let step = if r > tol {
            2.0 * (1.0 - tol / r).acos()
        } else {
            std::f64::consts::FRAC_PI_2
        };
        let n = (sweep.abs() / step.max(1e-3)).ceil().clamp(1.0, 256.0) as usize;
        let theta = sweep / n as f64;
        let grow = if theta.abs() > 1e-9 {
            (theta / theta.sin()).abs().sqrt()
        } else {
            1.0
        };
        let (s, co) = theta.sin_cos();
        let mut v = v0;
        for i in 0..n {
            v = Point::new(v.x * co - v.y * s, v.x * s + v.y * co);
            self.buf.push(if i + 1 == n { c.add(v) } else { c.add(v.mul(grow)) });
        }
    }

    fn quad(&mut self, a: Point, b: Point, c: Point, d: Point) -> Result<(), Error> {
        self.buf.extend_from_slice(&[a, b, c, d]);
        self.emit()
    }

    /// A cap at `p` facing `d` (unit vector) with half width `hw`.
    fn cap(&mut self, p: Point, d: Point, hw: f64, cap: LineCap) -> Result<(), Error> {
        let n = rot90(d).mul(hw);
        match cap {
            LineCap::Butt => Ok(()),
            LineCap::Square => {
                let f = d.mul(hw);
                self.quad(p.add(n), p.add(n).add(f), p.sub(n).add(f), p.sub(n))
            }
            LineCap::Round => {
                self.buf.push(p.add(n));
                self.arc(p, n, -std::f64::consts::PI);
                self.emit()
            }
        }
    }

    /// A zero-length dash or degenerate subpath at `p` facing `d`.
    fn dot(&mut self, p: Point, d: Point, hw: f64, cap: LineCap) -> Result<(), Error> {
        match cap {
            LineCap::Butt => Ok(()),
            LineCap::Round => {
                let v = Point::new(hw, 0.0);
                self.buf.push(p.add(v));
                self.arc(p, v, 2.0 * std::f64::consts::PI);
                self.buf.pop();
                self.emit()
            }
            LineCap::Square => {
                let f = d.mul(hw);
                let n = rot90(d).mul(hw);
                self.quad(p.add(n).sub(f), p.add(n).add(f), p.sub(n).add(f), p.sub(n).sub(f))
            }
        }
    }

    fn join(&mut self, p: Point, d0: Point, d1: Point, hw: f64, join: LineJoin, miter_limit: f64) -> Result<(), Error> {
        let cross = d0.cross(d1);
        let dot = d0.dot(d1);
        if cross == 0.0 && dot > 0.0 {
            return Ok(());
        }
        let (n0, n1) = (rot90(d0).mul(hw), rot90(d1).mul(hw));
        if cross == 0.0 {
            // A U-turn: only a round join adds anything.
            return if join == LineJoin::Round {
                self.cap(p, d0, hw, LineCap::Round)
            } else {
                Ok(())
            };
        }
        let (o0, o1) = if cross > 0.0 { (n0.mul(-1.0), n1.mul(-1.0)) } else { (n0, n1) };
        match join {
            LineJoin::Bevel => {
                self.buf.extend_from_slice(&[p, p.add(o0), p.add(o1)]);
                self.emit()
            }
            LineJoin::Miter => {
                let s = o0.add(o1);
                let sl = s.len();
                // Ratio of miter length to line width is 1 / cos(α) = 2·hw / |o0 + o1|.
                if sl > 0.0 && 2.0 * hw / sl <= miter_limit {
                    let tip = p.add(s.mul(2.0 * hw * hw / (sl * sl)));
                    self.quad(p, p.add(o0), tip, p.add(o1))
                } else {
                    self.buf.extend_from_slice(&[p, p.add(o0), p.add(o1)]);
                    self.emit()
                }
            }
            LineJoin::Round => {
                let sweep = o0.cross(o1).atan2(o0.dot(o1));
                self.buf.push(p);
                self.buf.push(p.add(o0));
                self.arc(p, o0, sweep);
                self.emit()
            }
        }
    }
}

/// Removes repeated points; returns the cleaned points.
fn dedupe(pts: &[Point], closed: bool, out: &mut Vec<Point>) {
    out.clear();
    for &p in pts {
        match out.last() {
            Some(&q) if (p.x - q.x).abs() <= 1e-12 * (1.0 + q.x.abs()) && (p.y - q.y).abs() <= 1e-12 * (1.0 + q.y.abs()) => {}
            _ => out.push(p),
        }
    }
    if closed && out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
}

fn stroke_polyline<F: FnMut(&[Point]) -> Result<(), Error>>(
    em: &mut Emitter<'_, F>,
    pts: &[Point],
    closed: bool,
    hw: f64,
    style: &StrokeStyle,
) -> Result<(), Error> {
    let n = pts.len();
    if n == 0 {
        return Ok(());
    }
    if n == 1 {
        return if closed && style.cap == LineCap::Round {
            em.dot(pts[0], Point::new(1.0, 0.0), hw, LineCap::Round)
        } else {
            Ok(())
        };
    }
    let seg_count = if closed { n } else { n - 1 };
    let dir = |i: usize| -> Point {
        let a = pts[i % n];
        let b = pts[(i + 1) % n];
        let d = b.sub(a);
        let l = d.len();
        if l > 0.0 {
            d.mul(1.0 / l)
        } else {
            Point::new(1.0, 0.0)
        }
    };
    for i in 0..seg_count {
        let a = pts[i % n];
        let b = pts[(i + 1) % n];
        let nn = rot90(dir(i)).mul(hw);
        em.quad(a.add(nn), b.add(nn), b.sub(nn), a.sub(nn))?;
    }
    let ml = if style.miter_limit.is_finite() {
        style.miter_limit.max(1.0)
    } else {
        10.0
    };
    for i in 1..seg_count {
        em.join(pts[i % n], dir(i - 1), dir(i), hw, style.join, ml)?;
    }
    if closed {
        em.join(pts[0], dir(seg_count - 1), dir(0), hw, style.join, ml)?;
    } else {
        em.cap(pts[0], dir(0).mul(-1.0), hw, style.cap)?;
        em.cap(pts[n - 1], dir(n - 2), hw, style.cap)?;
    }
    Ok(())
}

/// Normalized dash pattern, or `None` for a solid line.
fn dash_pattern(dash: &Option<Dash>) -> Result<Option<(Vec<f64>, f64)>, Error> {
    let Some(d) = dash else { return Ok(None) };
    if d.array.iter().any(|v| !v.is_finite()) || !d.phase.is_finite() {
        return Err(Error::NonFinite);
    }
    if d.array.is_empty() || d.array.len() > 1 << 16 || d.array.iter().any(|&v| v < 0.0) {
        return Ok(None);
    }
    let mut arr = d.array.clone();
    if arr.len() % 2 == 1 {
        arr.extend_from_slice(&d.array);
    }
    let period: f64 = arr.iter().sum();
    if period.is_nan() || period <= 0.0 || !period.is_finite() {
        return Ok(None);
    }
    Ok(Some((arr, d.phase.rem_euclid(period))))
}

/// Applies a dash pattern; zero-length dashes go to `dots` with their direction.
fn apply_dash(input: &Polylines, arr: &[f64], phase: f64, out: &mut Polylines, dots: &mut Vec<(Point, Point)>) -> Result<(), Error> {
    out.clear();
    dots.clear();
    // Starting state from the phase.
    let mut idx0 = 0usize;
    let mut rem0 = phase;
    while idx0 < arr.len() && rem0 > 0.0 && rem0 >= arr[idx0] {
        rem0 -= arr[idx0];
        idx0 += 1;
    }
    let idx0 = idx0 % arr.len();
    let rem0 = arr[idx0] - rem0;
    let mut steps = 0usize;
    for s in &input.subs {
        let pts = input.sub_points(s);
        if pts.len() < 2 {
            continue;
        }
        let (mut idx, mut rem) = (idx0, rem0);
        let mut on = idx % 2 == 0;
        let first_sub = out.subs.len();
        let starts_on = on;
        if on {
            out.subs.push(Sub {
                start: out.pts.len(),
                end: out.pts.len(),
                closed: false,
            });
            out.pts.push(pts[0]);
        }
        let seg_count = if s.closed { pts.len() } else { pts.len() - 1 };
        let mut last_dir = Point::new(1.0, 0.0);
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            let d = b.sub(a);
            let len = d.len();
            if len <= 0.0 {
                continue;
            }
            let u = d.mul(1.0 / len);
            last_dir = u;
            let mut pos = 0.0;
            loop {
                steps += 1;
                if steps > 1 << 22 || out.pts.len() >= MAX_POINTS {
                    return Err(Error::TooComplex);
                }
                if rem <= len - pos {
                    pos += rem;
                    let q = a.add(u.mul(pos));
                    if on {
                        // End the current dash.
                        let st = out.subs.last().map(|s| s.start).unwrap_or(0);
                        let only_start = out.pts.len() == st + 1 && out.pts.get(st) == Some(&q);
                        if only_start {
                            out.pts.pop();
                            out.subs.pop();
                            dots.push((q, u));
                        } else {
                            out.pts.push(q);
                            if let Some(l) = out.subs.last_mut() {
                                l.end = out.pts.len();
                            }
                        }
                    } else {
                        out.subs.push(Sub {
                            start: out.pts.len(),
                            end: out.pts.len(),
                            closed: false,
                        });
                        out.pts.push(q);
                    }
                    on = !on;
                    idx = (idx + 1) % arr.len();
                    rem = arr[idx];
                } else {
                    rem -= len - pos;
                    if on {
                        out.pts.push(b);
                    }
                    break;
                }
            }
        }
        if on {
            let st = out.subs.last().map(|s| s.start).unwrap_or(0);
            if out.pts.len() == st + 1 {
                // A dash that started exactly at the end: a dot.
                let p = out.pts.pop().unwrap_or_default();
                out.subs.pop();
                dots.push((p, last_dir));
            } else if let Some(l) = out.subs.last_mut() {
                l.end = out.pts.len();
            }
            // A closed subpath whose dash runs through the start point is
            // joined there instead of capped twice.
            let n_new = out.subs.len() - first_sub;
            if s.closed && starts_on && n_new >= 2 {
                if let Some(first) = out.subs.get(first_sub).copied().filter(|f| out.pts.get(f.start) == Some(&pts[0])) {
                    let extra: Vec<Point> = out.pts.get(first.start + 1..first.end).unwrap_or(&[]).to_vec();
                    out.pts.extend_from_slice(&extra);
                    if let Some(l) = out.subs.last_mut() {
                        l.end = out.pts.len();
                    }
                    if let Some(f) = out.subs.get_mut(first_sub) {
                        f.end = f.start;
                    }
                }
            }
        }
    }
    Ok(())
}

fn total_length(lines: &Polylines) -> f64 {
    let mut t = 0.0;
    for s in &lines.subs {
        let pts = lines.sub_points(s);
        for w in pts.windows(2) {
            t += w[1].sub(w[0]).len();
        }
        if s.closed {
            if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
                t += a.sub(*b).len();
            }
        }
    }
    t
}

/// Strokes `path` under `ctm` and hands each device-space polygon of the
/// outline to `sink`. Fill the union with the nonzero rule.
pub(crate) fn stroke_polygons<F: FnMut(&[Point]) -> Result<(), Error>>(
    path: &Path,
    ctm: &Matrix,
    style: &StrokeStyle,
    opts: &StrokeOptions,
    sink: F,
) -> Result<(), Error> {
    if !ctm.is_finite() || !style.width.is_finite() || !path.is_finite() {
        return Err(Error::NonFinite);
    }
    let width = style.width.abs();
    let max_s = ctm.max_scale();
    let min_s = ctm.min_scale();
    if !max_s.is_finite() {
        return Err(Error::NonFinite);
    }
    // Choose where to stroke: user space (exact pen) or device space.
    let mut device_width = None;
    let mut snap = false;
    if width == 0.0 {
        device_width = Some(1.0);
    } else if opts.thin_line_px > 0.0 && width * min_s < opts.thin_line_px {
        device_width = Some(opts.thin_line_px);
    } else if opts.stroke_adjust && ctm.is_axis_aligned() {
        let (sx, sy) = (ctm.a.hypot(ctm.b), ctm.c.hypot(ctm.d));
        if sx > 0.0 && (sx - sy).abs() <= 0.01 * sx {
            device_width = Some((width * sx).round().max(1.0));
            snap = !path
                .elements()
                .any(|e| matches!(e, crate::PathEl::QuadTo(..) | crate::PathEl::CubicTo(..)));
        }
    }
    if max_s == 0.0 && device_width.is_none() {
        return Ok(());
    }
    let tol_user = if max_s > 0.0 { TOLERANCE / max_s } else { TOLERANCE };
    let mut lines = Polylines::default();
    flatten(path, &Matrix::identity(), tol_user, None, &mut lines)?;

    let mut dashed = Polylines::default();
    let mut dots = Vec::new();
    let mut use_dashed = false;
    if let Some((arr, phase)) = dash_pattern(&style.dash)? {
        let period: f64 = arr.iter().sum();
        let count = total_length(&lines) / period * arr.len() as f64;
        if count.is_finite() && count <= MAX_DASHES {
            apply_dash(&lines, &arr, phase, &mut dashed, &mut dots)?;
            use_dashed = true;
        }
    }
    let src = if use_dashed { &mut dashed } else { &mut lines };

    let (hw, to_device, tol) = match device_width {
        Some(w) => {
            for p in src.pts.iter_mut() {
                *p = ctm.transform_point(*p);
                if snap {
                    let odd = (w as i64) % 2 == 1;
                    let s = |v: f64| if odd { v.floor() + 0.5 } else { v.round() };
                    *p = Point::new(s(p.x), s(p.y));
                }
            }
            for (p, d) in dots.iter_mut() {
                *p = ctm.transform_point(*p);
                let v = ctm.transform_vector(*d);
                let l = v.len();
                *d = if l > 0.0 { v.mul(1.0 / l) } else { Point::new(1.0, 0.0) };
            }
            (w * 0.5, None, TOLERANCE)
        }
        None => (width * 0.5, Some(ctm), tol_user),
    };
    let src: &Polylines = src;
    let mut em = Emitter {
        buf: Vec::with_capacity(64),
        to_device,
        tol,
        sink,
    };
    let mut tmp = Vec::new();
    for s in &src.subs {
        dedupe(src.sub_points(s), s.closed, &mut tmp);
        let pts = std::mem::take(&mut tmp);
        let degenerate_open = !s.closed && pts.len() == 1 && s.end - s.start >= 2;
        if degenerate_open {
            if style.cap == LineCap::Round {
                em.dot(pts[0], Point::new(1.0, 0.0), hw, LineCap::Round)?;
            }
        } else {
            stroke_polyline(&mut em, &pts, s.closed, hw, style)?;
        }
        tmp = pts;
    }
    for (p, d) in &dots {
        em.dot(*p, *d, hw, style.cap)?;
    }
    Ok(())
}

/// The outline of a stroke as a device-space path of closed polygons, to be
/// filled with [`FillRule::NonZero`](crate::FillRule::NonZero). Useful for
/// clipping to a stroke (text render modes) or caching.
pub fn stroke_outline(path: &Path, ctm: &Matrix, style: &StrokeStyle, opts: &StrokeOptions) -> Result<Path, Error> {
    let mut out = Path::new();
    let mut count = 0usize;
    stroke_polygons(path, ctm, style, opts, |pts| {
        count += pts.len();
        if count > MAX_POINTS {
            return Err(Error::TooComplex);
        }
        if let Some((first, rest)) = pts.split_first() {
            out.move_to(first.x, first.y);
            for p in rest {
                out.line_to(p.x, p.y);
            }
            out.close();
        }
        Ok(())
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polyline(pts: &[(f64, f64)], closed: bool) -> Polylines {
        let pts: Vec<Point> = pts.iter().map(|&(x, y)| Point::new(x, y)).collect();
        let subs = vec![Sub {
            start: 0,
            end: pts.len(),
            closed,
        }];
        Polylines { pts, subs }
    }

    #[test]
    fn dash_walk() {
        let l = polyline(&[(0.0, 0.0), (10.0, 0.0)], false);
        let mut out = Polylines::default();
        let mut dots = Vec::new();
        apply_dash(&l, &[3.0, 2.0], 1.0, &mut out, &mut dots).unwrap();
        let xs: Vec<(f64, f64)> = out.subs.iter().map(|s| (out.pts[s.start].x, out.pts[s.end - 1].x)).collect();
        assert_eq!(xs, vec![(0.0, 2.0), (4.0, 7.0), (9.0, 10.0)]);
        assert!(dots.is_empty());
        apply_dash(&l, &[0.0, 5.0], 0.0, &mut out, &mut dots).unwrap();
        assert!(out.subs.is_empty());
        assert_eq!(dots.len(), 3);
        assert_eq!(dots[1].0, Point::new(5.0, 0.0));
    }

    #[test]
    fn closed_dash_joins_through_start() {
        let l = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true);
        let mut out = Polylines::default();
        let mut dots = Vec::new();
        apply_dash(&l, &[6.0, 4.0], 0.0, &mut out, &mut dots).unwrap();
        // Perimeter 40 = four periods; the last gap (36..40) is off, so no merge.
        assert_eq!(out.subs.iter().filter(|s| s.end > s.start).count(), 4);
        apply_dash(&l, &[6.0, 4.0], 8.0, &mut out, &mut dots).unwrap();
        // Phase 8: starts in a gap (2 left); dashes 2..8, 12..18, 22..28, 32..38.
        let live: Vec<&Sub> = out.subs.iter().filter(|s| s.end > s.start).collect();
        assert_eq!(live.len(), 4);
        apply_dash(&l, &[6.0, 4.0], 2.0, &mut out, &mut dots).unwrap();
        // Phase 2: on at start (4 left), last dash runs from 38 to 40 and is merged.
        let live: Vec<&Sub> = out.subs.iter().filter(|s| s.end > s.start).collect();
        assert_eq!(live.len(), 4);
        let merged = live.last().unwrap();
        let pts = out.sub_points(merged);
        assert_eq!(pts.first(), Some(&Point::new(0.0, 2.0)));
        assert_eq!(pts.last(), Some(&Point::new(4.0, 0.0)));
    }

    #[test]
    fn bad_dashes_are_solid() {
        assert!(dash_pattern(&Some(Dash {
            array: vec![0.0, 0.0],
            phase: 0.0
        }))
        .unwrap()
        .is_none());
        assert!(dash_pattern(&Some(Dash {
            array: vec![-1.0, 2.0],
            phase: 0.0
        }))
        .unwrap()
        .is_none());
        assert!(dash_pattern(&Some(Dash {
            array: vec![f64::NAN],
            phase: 0.0
        }))
        .is_err());
        let (a, p) = dash_pattern(&Some(Dash {
            array: vec![2.0],
            phase: -1.0,
        }))
        .unwrap()
        .unwrap();
        assert_eq!(a, vec![2.0, 2.0]);
        assert_eq!(p, 3.0);
    }

    #[test]
    fn outline_counts() {
        let mut p = Path::new();
        p.move_to(0.0, 0.0);
        p.line_to(10.0, 0.0);
        p.line_to(10.0, 10.0);
        let style = StrokeStyle {
            width: 2.0,
            ..Default::default()
        };
        let o = stroke_outline(&p, &Matrix::identity(), &style, &StrokeOptions::default()).unwrap();
        // Two segment rectangles and one miter join.
        assert_eq!(o.elements().filter(|e| matches!(e, crate::PathEl::Close)).count(), 3);
        let b = o.bounds().unwrap();
        assert!((b.x1 - 11.0).abs() < 1e-9 && (b.y0 + 1.0).abs() < 1e-9);
    }
}
