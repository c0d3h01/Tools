//! Colour quantizer: RGBA8 to at most 256 colours.
//!
//! Variance-minimizing binary splits along principal axes build the first
//! palette, weighted k-means refines it, and mapping uses an exact
//! nearest-colour search pruned by projection on the palette's principal
//! axis, with optional edge-aware Floyd–Steinberg dithering. See DESIGN.md.

// Fixed-size 4-D vector arithmetic reads best with explicit indices.
#![allow(clippy::needless_range_loop)]

use crate::Error;
use std::collections::{BinaryHeap, HashMap};

/// Options for [`quantize`].
#[derive(Debug, Clone, Copy)]
pub struct QuantizeOptions {
    /// Most colours in the palette, 2 to 256 (a fully transparent entry, if
    /// needed, counts as one).
    pub max_colors: u16,
    /// Dithering strength from 0 (none) to 1 (full Floyd–Steinberg, still
    /// damped at edges and in flat areas).
    pub dither: f32,
    /// Most k-means refinement passes (0 keeps the split palette as is).
    pub iterations: u8,
}

impl Default for QuantizeOptions {
    fn default() -> Self {
        QuantizeOptions {
            max_colors: 256,
            dither: 0.5,
            iterations: 6,
        }
    }
}

/// The result of [`quantize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quantized {
    /// The colours, straight (not premultiplied) RGBA. Every entry is used.
    pub palette: Vec<[u8; 4]>,
    /// One palette index per pixel.
    pub indices: Vec<u8>,
    /// The image had no more colours than allowed, so nothing changed.
    pub exact: bool,
}

/// Square roots of the channel weights (red, green, blue, alpha) applied to
/// premultiplied colours, so squared distance is a weighted squared error.
const W: [f32; 4] = [0.894_427_2, 1.0, 0.774_596_7, 1.0];
/// Histogram size past which colours are merged into coarser buckets.
const MAX_POINTS: usize = 262_144;

type V4 = [f32; 4];

#[inline]
fn work(c: [u8; 4]) -> V4 {
    let a = f32::from(c[3]) / 255.0;
    [
        f32::from(c[0]) * a * W[0],
        f32::from(c[1]) * a * W[1],
        f32::from(c[2]) * a * W[2],
        f32::from(c[3]) * W[3],
    ]
}

/// Back to straight RGBA8, rounding.
fn unwork(v: V4) -> [u8; 4] {
    let a = (v[3] / W[3]).round().clamp(0.0, 255.0);
    if a == 0.0 {
        return [0, 0, 0, 0];
    }
    let s = 255.0 / a;
    let ch = |i: usize| (v[i] / W[i] * s).round().clamp(0.0, 255.0) as u8;
    [ch(0), ch(1), ch(2), a as u8]
}

#[inline]
fn dist(a: &V4, b: &V4) -> f32 {
    let d0 = a[0] - b[0];
    let d1 = a[1] - b[1];
    let d2 = a[2] - b[2];
    let d3 = a[3] - b[3];
    d0 * d0 + d1 * d1 + d2 * d2 + d3 * d3
}

#[inline]
fn dot(a: &V4, b: &V4) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

/// A histogram point: a colour (or bucket mean) in working space and its weight.
#[derive(Debug, Clone, Copy)]
struct Point {
    v: V4,
    w: f64,
}

/// Principal axis of weighted points by power iteration on the covariance.
fn principal_axis(pts: &[Point]) -> V4 {
    let mut tw = 0.0f64;
    let mut mean = [0.0f64; 4];
    for p in pts {
        tw += p.w;
        for (m, v) in mean.iter_mut().zip(p.v) {
            *m += p.w * f64::from(v);
        }
    }
    if tw <= 0.0 {
        return [0.5; 4];
    }
    mean.iter_mut().for_each(|m| *m /= tw);
    let mut cov = [[0.0f64; 4]; 4];
    for p in pts {
        let d: [f64; 4] = std::array::from_fn(|i| f64::from(p.v[i]) - mean[i]);
        for i in 0..4 {
            for j in i..4 {
                cov[i][j] += p.w * d[i] * d[j];
            }
        }
    }
    for i in 0..4 {
        for j in 0..i {
            cov[i][j] = cov[j][i];
        }
    }
    // Start from the axis with the largest variance.
    let mut e = [0.0f64; 4];
    let big = (0..4).fold(0, |b, i| if cov[i][i] > cov[b][b] { i } else { b });
    e[big] = 1.0;
    for _ in 0..12 {
        let n: [f64; 4] = std::array::from_fn(|i| (0..4).map(|j| cov[i][j] * e[j]).sum());
        let len = n.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len <= 1e-12 {
            break;
        }
        e = n.map(|x| x / len);
    }
    e.map(|x| x as f32)
}

/// A box of points `start..end` and its total squared error.
#[derive(Debug, Clone, Copy)]
struct Bin {
    start: usize,
    end: usize,
    sse: f64,
}

impl PartialEq for Bin {
    fn eq(&self, o: &Self) -> bool {
        self.sse == o.sse
    }
}
impl Eq for Bin {}
impl PartialOrd for Bin {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Bin {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.sse.total_cmp(&o.sse)
    }
}

fn sse_of(pts: &[Point]) -> f64 {
    let (mut w, mut s, mut q) = (0.0f64, [0.0f64; 4], 0.0f64);
    for p in pts {
        w += p.w;
        for i in 0..4 {
            let v = f64::from(p.v[i]);
            s[i] += p.w * v;
            q += p.w * v * v;
        }
    }
    if w <= 0.0 {
        0.0
    } else {
        (q - s.iter().map(|x| x * x).sum::<f64>() / w).max(0.0)
    }
}

/// Sorts a box along its principal axis and returns the cut that minimizes
/// the summed squared error of the two halves, with both halves' errors.
fn best_cut(pts: &mut [Point]) -> Option<(usize, f64, f64)> {
    if pts.len() < 2 {
        return None;
    }
    let axis = principal_axis(pts);
    pts.sort_by(|a, b| dot(&a.v, &axis).total_cmp(&dot(&b.v, &axis)));
    let n = pts.len();
    // Suffix sums let each cut be scored in O(1).
    let mut tw = 0.0f64;
    let mut ts = [0.0f64; 4];
    let mut tq = 0.0f64;
    for p in pts.iter() {
        tw += p.w;
        for i in 0..4 {
            let v = f64::from(p.v[i]);
            ts[i] += p.w * v;
            tq += p.w * v * v;
        }
    }
    let (mut lw, mut ls, mut lq) = (0.0f64, [0.0f64; 4], 0.0f64);
    let mut best: Option<(usize, f64, f64)> = None;
    let mut best_total = f64::INFINITY;
    for (k, p) in pts.iter().enumerate().take(n - 1) {
        lw += p.w;
        for i in 0..4 {
            let v = f64::from(p.v[i]);
            ls[i] += p.w * v;
            lq += p.w * v * v;
        }
        let rw = tw - lw;
        if lw <= 0.0 || rw <= 0.0 {
            continue;
        }
        let rs: [f64; 4] = std::array::from_fn(|i| ts[i] - ls[i]);
        let le = (lq - ls.iter().map(|x| x * x).sum::<f64>() / lw).max(0.0);
        let re = (tq - lq - rs.iter().map(|x| x * x).sum::<f64>() / rw).max(0.0);
        if le + re < best_total {
            best_total = le + re;
            best = Some((k + 1, le, re));
        }
    }
    best
}

fn mean(pts: &[Point]) -> V4 {
    let mut w = 0.0f64;
    let mut s = [0.0f64; 4];
    for p in pts {
        w += p.w;
        for i in 0..4 {
            s[i] += p.w * f64::from(p.v[i]);
        }
    }
    if w <= 0.0 {
        return [0.0; 4];
    }
    s.map(|x| (x / w) as f32)
}

/// Splits the points into at most `k` boxes; returns their means and, for
/// each point (in the new order), its box.
fn split(pts: &mut [Point], k: usize) -> (Vec<V4>, Vec<u16>) {
    let mut heap = BinaryHeap::new();
    let mut done: Vec<Bin> = Vec::new();
    heap.push(Bin {
        start: 0,
        end: pts.len(),
        sse: sse_of(pts),
    });
    while heap.len() + done.len() < k {
        let Some(b) = heap.pop() else { break };
        if b.sse <= 0.0 {
            done.push(b);
            continue;
        }
        let slice = &mut pts[b.start..b.end];
        match best_cut(slice) {
            Some((cut, le, re)) => {
                heap.push(Bin {
                    start: b.start,
                    end: b.start + cut,
                    sse: le,
                });
                heap.push(Bin {
                    start: b.start + cut,
                    end: b.end,
                    sse: re,
                });
            }
            None => done.push(b),
        }
    }
    done.extend(heap);
    let mut centres = Vec::with_capacity(done.len());
    let mut assign = vec![0u16; pts.len()];
    for (i, b) in done.iter().enumerate() {
        centres.push(mean(&pts[b.start..b.end]));
        assign[b.start..b.end].fill(i as u16);
    }
    (centres, assign)
}

/// Exact nearest-colour search over a small palette, pruned by projection
/// onto the palette's principal axis.
struct Nearest {
    cols: Vec<V4>,
    axis: V4,
    /// (projection, palette index), sorted by projection.
    order: Vec<(f32, u16)>,
}

impl Nearest {
    fn new(cols: Vec<V4>) -> Nearest {
        let pts: Vec<Point> = cols.iter().map(|&v| Point { v, w: 1.0 }).collect();
        let axis = principal_axis(&pts);
        let mut order: Vec<(f32, u16)> = cols.iter().enumerate().map(|(i, c)| (dot(c, &axis), i as u16)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        Nearest { cols, axis, order }
    }

    /// The nearest colour to `v` and its squared distance. `hint` is a good
    /// guess (any valid index) that tightens the bound from the start.
    fn find(&self, v: &V4, hint: usize) -> (usize, f32) {
        let hint = if hint < self.cols.len() { hint } else { 0 };
        let mut best = hint;
        let mut bd = self.cols.get(hint).map_or(f32::INFINITY, |c| dist(v, c));
        let q = dot(v, &self.axis);
        let start = self.order.partition_point(|e| e.0 < q);
        let mut lo = start;
        let mut hi = start;
        let n = self.order.len();
        loop {
            let gl = if lo > 0 { q - self.order[lo - 1].0 } else { f32::INFINITY };
            let gh = if hi < n { self.order[hi].0 - q } else { f32::INFINITY };
            let (gap, i) = if gl <= gh {
                if lo == 0 {
                    break;
                }
                lo -= 1;
                (gl, self.order[lo].1)
            } else {
                hi += 1;
                (gh, self.order[hi - 1].1)
            };
            if gap * gap >= bd {
                break;
            }
            let d = dist(v, &self.cols[i as usize]);
            if d < bd {
                bd = d;
                best = i as usize;
            }
        }
        (best, bd)
    }
}

/// Builds the histogram of visible pixels: exact colours, or buckets of
/// fewer bits per channel when there are too many.
fn histogram(rgba: &[u8]) -> (Vec<Point>, bool) {
    let mut exact: HashMap<u32, u32> = HashMap::new();
    let mut overflow = false;
    for p in rgba.chunks_exact(4) {
        if p[3] == 0 {
            continue;
        }
        *exact.entry(u32::from_be_bytes([p[0], p[1], p[2], p[3]])).or_insert(0) += 1;
        if exact.len() > MAX_POINTS {
            overflow = true;
            break;
        }
    }
    if !overflow {
        // Sorted so the result never depends on hash order.
        let mut keyed: Vec<(u32, u32)> = exact.into_iter().collect();
        keyed.sort_unstable();
        let pts = keyed
            .into_iter()
            .map(|(k, n)| Point {
                v: work(k.to_be_bytes()),
                w: f64::from(n),
            })
            .collect();
        return (pts, true);
    }
    drop(exact);
    for shift in 1..=4u32 {
        let mut b: HashMap<u32, (f64, [f64; 4])> = HashMap::new();
        let mut over = false;
        for p in rgba.chunks_exact(4) {
            if p[3] == 0 {
                continue;
            }
            let key = u32::from_be_bytes([p[0] >> shift, p[1] >> shift, p[2] >> shift, p[3] >> shift]);
            let v = work([p[0], p[1], p[2], p[3]]);
            let e = b.entry(key).or_insert((0.0, [0.0; 4]));
            e.0 += 1.0;
            for i in 0..4 {
                e.1[i] += f64::from(v[i]);
            }
            if b.len() > MAX_POINTS && shift < 4 {
                over = true;
                break;
            }
        }
        if !over {
            let mut keyed: Vec<(u32, (f64, [f64; 4]))> = b.into_iter().collect();
            keyed.sort_unstable_by_key(|e| e.0);
            let pts = keyed
                .into_iter()
                .map(|(_, (w, s))| Point {
                    v: s.map(|x| (x / w) as f32),
                    w,
                })
                .collect();
            return (pts, false);
        }
    }
    (Vec::new(), false)
}

/// Weighted k-means on the histogram. `fixed` colours (the transparent
/// entry) take part in assignment but never move.
fn refine(pts: &[Point], centres: &mut [V4], assign: &mut [u16], fixed: usize, iterations: u8) {
    let k = centres.len();
    let mut prev_err = f64::INFINITY;
    for _ in 0..iterations {
        // Update step.
        let mut acc = vec![(0.0f64, [0.0f64; 4]); k];
        for (p, &a) in pts.iter().zip(assign.iter()) {
            let e = &mut acc[a as usize];
            e.0 += p.w;
            for i in 0..4 {
                e.1[i] += p.w * f64::from(p.v[i]);
            }
        }
        let mut empty = Vec::new();
        for (j, (w, s)) in acc.iter().enumerate().skip(fixed) {
            if *w > 0.0 {
                centres[j] = s.map(|x| (x / w) as f32);
            } else {
                empty.push(j);
            }
        }
        // Assignment step.
        let nn = Nearest::new(centres.to_vec());
        let mut err = 0.0f64;
        let mut worst: Vec<(f64, usize)> = Vec::new();
        for (i, (p, a)) in pts.iter().zip(assign.iter_mut()).enumerate() {
            let (j, d) = nn.find(&p.v, *a as usize);
            *a = j as u16;
            let e = p.w * f64::from(d);
            err += e;
            if !empty.is_empty() {
                worst.push((e, i));
            }
        }
        // Re-seed empty colours at the worst-served points.
        if !empty.is_empty() {
            worst.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (&j, &(_, i)) in empty.iter().zip(worst.iter()) {
                centres[j] = pts[i].v;
                assign[i] = j as u16;
            }
        }
        if empty.is_empty() && prev_err.is_finite() && prev_err - err <= prev_err * 1e-3 {
            break;
        }
        prev_err = err;
    }
}

/// Per-pixel share (0..=255) of incoming dither error a pixel accepts:
/// none across strong edges or in exactly flat 3×3 areas, all in smooth areas.
fn dither_map(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    const LO: f32 = 24.0;
    const HI: f32 = 96.0;
    let px = |x: usize, y: usize| -> [u8; 4] {
        let o = (y * w + x) * 4;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    };
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let c = px(x, y);
            let cv = work(c);
            let mut flat = true;
            let mut edge = 0.0f32;
            for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let n = px(nx as usize, ny as usize);
                if n != c {
                    flat = false;
                    edge = edge.max(dist(&cv, &work(n)));
                }
            }
            out[y * w + x] = if flat {
                0
            } else {
                let e = edge.sqrt();
                let t = ((HI - e) / (HI - LO)).clamp(0.0, 1.0);
                (t * 255.0).round() as u8
            };
        }
    }
    out
}

/// Reduces RGBA8 pixels to at most `opts.max_colors` colours.
///
/// Fully transparent pixels always map to one entry `(0, 0, 0, 0)`. When the
/// image already has few enough colours the palette is exact.
///
/// ```no_run
/// let rgba = vec![0u8; 4 * 64 * 64];
/// let q = tools_png::quantize(&rgba, 64, 64, &tools_png::QuantizeOptions::default())?;
/// assert!(q.palette.len() <= 256);
/// # Ok::<(), tools_png::Error>(())
/// ```
pub fn quantize(rgba: &[u8], width: u32, height: u32, opts: &QuantizeOptions) -> Result<Quantized, Error> {
    let (w, h) = (width as usize, height as usize);
    let n = w.checked_mul(h).ok_or(Error::TooLarge)?;
    if width == 0 || height == 0 || n.checked_mul(4) != Some(rgba.len()) {
        return Err(Error::BadInput("the pixel buffer does not match the width and height"));
    }
    let max = usize::from(opts.max_colors.clamp(2, 256));
    let has_clear = rgba.chunks_exact(4).any(|p| p[3] == 0);
    let fixed = usize::from(has_clear);
    let budget = max - fixed;
    let mut indices = Vec::new();
    indices.try_reserve_exact(n).map_err(|_| Error::TooLarge)?;

    let (mut pts, exact_hist) = histogram(rgba);
    if exact_hist && pts.len() <= budget {
        // Few enough colours: lossless.
        let mut palette: Vec<[u8; 4]> = Vec::with_capacity(pts.len() + fixed);
        if has_clear {
            palette.push([0, 0, 0, 0]);
        }
        let mut map: HashMap<u32, u8> = HashMap::new();
        for p in rgba.chunks_exact(4) {
            let c = [p[0], p[1], p[2], p[3]];
            let k = if c[3] == 0 { 0 } else { u32::from_be_bytes(c) };
            let len = palette.len();
            let i = *map.entry(k).or_insert_with(|| {
                if c[3] == 0 {
                    0
                } else {
                    palette.push(c);
                    len as u8
                }
            });
            indices.push(i);
        }
        return Ok(Quantized {
            palette,
            indices,
            exact: true,
        });
    }

    // Initial palette from variance-minimizing splits, then k-means.
    let (split_centres, split_assign) = split(&mut pts, budget);
    let mut centres: Vec<V4> = Vec::with_capacity(split_centres.len() + fixed);
    if has_clear {
        centres.push([0.0; 4]);
    }
    centres.extend(split_centres);
    let mut assign: Vec<u16> = split_assign.iter().map(|&a| a + fixed as u16).collect();
    refine(&pts, &mut centres, &mut assign, fixed, opts.iterations);
    drop(pts);

    // Final palette in RGBA8; mapping measures against the rounded colours.
    let mut palette: Vec<[u8; 4]> = centres.iter().map(|&c| unwork(c)).collect();
    if has_clear {
        palette[0] = [0, 0, 0, 0];
    }
    let nn = Nearest::new(palette.iter().map(|&c| work(c)).collect());
    let dither = opts.dither.clamp(0.0, 1.0);
    if dither > 0.0 {
        map_dithered(rgba, w, h, &nn, dither, fixed > 0, &mut indices);
    } else {
        map_plain(rgba, &nn, &mut indices);
    }

    // Drop unused entries.
    let mut used = vec![false; palette.len()];
    indices.iter().for_each(|&i| used[i as usize] = true);
    let mut remap = vec![0u8; palette.len()];
    let mut out_pal = Vec::with_capacity(palette.len());
    for (i, c) in palette.iter().enumerate() {
        if used[i] {
            remap[i] = out_pal.len() as u8;
            out_pal.push(*c);
        }
    }
    indices.iter_mut().for_each(|i| *i = remap[*i as usize]);
    Ok(Quantized {
        palette: out_pal,
        indices,
        exact: false,
    })
}

fn map_plain(rgba: &[u8], nn: &Nearest, out: &mut Vec<u8>) {
    // A small direct-mapped cache catches repeated colours.
    let mut cache = vec![(0u32, 0u8); 4096]; // key 0 has alpha 0, never looked up
    let mut hint = 0usize;
    for p in rgba.chunks_exact(4) {
        if p[3] == 0 {
            out.push(0);
            continue;
        }
        let k = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
        let slot = (k.wrapping_mul(0x9E37_79B1) >> 20) as usize;
        if cache[slot].0 == k {
            out.push(cache[slot].1);
            continue;
        }
        let (i, _) = nn.find(&work([p[0], p[1], p[2], p[3]]), hint);
        hint = i;
        cache[slot] = (k, i as u8);
        out.push(i as u8);
    }
}

fn map_dithered(rgba: &[u8], w: usize, h: usize, nn: &Nearest, dither: f32, clear: bool, out: &mut Vec<u8>) {
    const DAMP: f32 = 0.85;
    const MAX_ERR: f32 = 40.0;
    let accept = dither_map(rgba, w, h);
    out.resize(w * h, 0);
    // Error rows with one pixel of margin on each side.
    let mut cur = vec![[0.0f32; 4]; w + 2];
    let mut next = vec![[0.0f32; 4]; w + 2];
    let limits: V4 = std::array::from_fn(|i| 255.0 * W[i]);
    let mut hint = 0usize;
    for y in 0..h {
        let ltr = y % 2 == 0;
        for step in 0..w {
            let x = if ltr { step } else { w - 1 - step };
            let o = (y * w + x) * 4;
            let c = [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]];
            let e_in = std::mem::take(&mut cur[x + 1]);
            if c[3] == 0 && clear {
                out[y * w + x] = 0;
                continue;
            }
            let s = f32::from(accept[y * w + x]) / 255.0;
            let mut v = work(c);
            if s > 0.0 {
                for i in 0..4 {
                    v[i] = (v[i] + e_in[i] * s).clamp(0.0, limits[i]);
                }
                // Keep premultiplied colour within what the alpha allows.
                let a = v[3] / W[3];
                for i in 0..3 {
                    v[i] = v[i].min(a * W[i]);
                }
            }
            let (idx, _) = nn.find(&v, hint);
            hint = idx;
            out[y * w + x] = idx as u8;
            let Some(pc) = nn.cols.get(idx) else { continue };
            let k = dither * DAMP;
            let err: V4 = std::array::from_fn(|i| ((v[i] - pc[i]) * k).clamp(-MAX_ERR, MAX_ERR));
            // Floyd–Steinberg weights, mirrored on right-to-left rows.
            let (fwd, back) = if ltr { (x + 2, x) } else { (x, x + 2) };
            for i in 0..4 {
                cur[fwd][i] += err[i] * (7.0 / 16.0);
                next[back][i] += err[i] * (3.0 / 16.0);
                next[x + 1][i] += err[i] * (5.0 / 16.0);
                next[fwd][i] += err[i] * (1.0 / 16.0);
            }
        }
        std::mem::swap(&mut cur, &mut next);
        next.iter_mut().for_each(|e| *e = [0.0; 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn nearest_matches_brute_force() {
        let mut s = 99u64;
        for k in [1usize, 2, 7, 64, 256] {
            let cols: Vec<V4> = (0..k)
                .map(|_| {
                    work([
                        xorshift(&mut s) as u8,
                        xorshift(&mut s) as u8,
                        xorshift(&mut s) as u8,
                        xorshift(&mut s) as u8,
                    ])
                })
                .collect();
            let nn = Nearest::new(cols.clone());
            for t in 0..500 {
                let q = work([
                    xorshift(&mut s) as u8,
                    xorshift(&mut s) as u8,
                    xorshift(&mut s) as u8,
                    xorshift(&mut s) as u8,
                ]);
                let (_, d) = nn.find(&q, t % k);
                let want = cols.iter().map(|c| dist(&q, c)).fold(f32::INFINITY, f32::min);
                assert!((d - want).abs() <= want * 1e-6 + 1e-6, "k {k}: {d} vs {want}");
            }
        }
    }

    #[test]
    fn work_round_trips() {
        for c in [
            [0, 0, 0, 255],
            [255, 128, 3, 255],
            [10, 200, 30, 128],
            [255, 255, 255, 1],
            [0, 0, 0, 0],
        ] {
            let back = unwork(work(c));
            if c[3] == 255 || c[3] == 128 {
                assert_eq!(back, c);
            }
            assert_eq!(back[3], c[3]);
        }
    }

    #[test]
    fn exact_when_few_colours() {
        let rgba = [1, 2, 3, 255, 4, 5, 6, 255, 9, 9, 9, 0, 1, 2, 3, 255, 7, 7, 7, 0];
        let q = quantize(&rgba, 5, 1, &QuantizeOptions::default()).unwrap();
        assert!(q.exact);
        assert_eq!(q.palette, [[0, 0, 0, 0], [1, 2, 3, 255], [4, 5, 6, 255]]);
        assert_eq!(q.indices, [1, 2, 0, 1, 0]);
    }

    #[test]
    fn transparency_preserved_and_budget_kept() {
        let mut s = 5u64;
        let (w, h) = (40usize, 30usize);
        let mut rgba = Vec::new();
        for i in 0..w * h {
            let a = if i % 7 == 0 {
                0
            } else if i % 5 == 0 {
                128
            } else {
                255
            };
            rgba.extend([xorshift(&mut s) as u8, xorshift(&mut s) as u8, xorshift(&mut s) as u8, a]);
        }
        for dither in [0.0, 1.0] {
            for max in [2u16, 16, 64, 256] {
                let q = quantize(
                    &rgba,
                    w as u32,
                    h as u32,
                    &QuantizeOptions {
                        max_colors: max,
                        dither,
                        iterations: 4,
                    },
                )
                .unwrap();
                assert!(q.palette.len() <= max as usize);
                for (i, p) in rgba.chunks_exact(4).enumerate() {
                    let c = q.palette[q.indices[i] as usize];
                    if p[3] == 0 {
                        assert_eq!(c, [0, 0, 0, 0]);
                    }
                }
            }
        }
    }

    #[test]
    fn split_reduces_error() {
        let mut s = 7u64;
        let mut pts: Vec<Point> = (0..2000)
            .map(|_| Point {
                v: work([xorshift(&mut s) as u8, xorshift(&mut s) as u8, 0, 255]),
                w: 1.0,
            })
            .collect();
        let before = sse_of(&pts);
        let (c, a) = split(&mut pts, 16);
        assert_eq!(c.len(), 16);
        let after: f64 = pts.iter().zip(&a).map(|(p, &j)| f64::from(dist(&p.v, &c[j as usize]))).sum();
        assert!(after < before / 10.0);
    }
}
