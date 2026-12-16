//! Binarisation: a global Otsu threshold for evenly lit pages and Sauvola's
//! local threshold for uneven lighting.

use super::image::GrayImage;

/// How to separate ink from paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Threshold {
    /// Otsu when the paper is evenly lit, Sauvola otherwise.
    #[default]
    Auto,
    /// One threshold for the whole page (Otsu's method).
    Otsu,
    /// A threshold per pixel from the mean and spread around it (Sauvola).
    Sauvola,
}

/// Otsu's threshold of a histogram: pixels `< t` are ink.
pub fn otsu(hist: &[u64; 256]) -> u8 {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return 128;
    }
    let sum_all: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut w0, mut sum0) = (0.0f64, 0.0f64);
    let (mut best, mut best_t) = (-1.0f64, 128usize);
    for (t, &count) in hist.iter().enumerate().take(255) {
        w0 += count as f64;
        sum0 += t as f64 * count as f64;
        let w1 = total as f64 - w0;
        if w0 == 0.0 || w1 == 0.0 {
            continue;
        }
        let m0 = sum0 / w0;
        let m1 = (sum_all - sum0) / w1;
        let between = w0 * w1 * (m0 - m1) * (m0 - m1);
        if between > best {
            best = between;
            best_t = t + 1;
        }
    }
    best_t as u8
}

/// A histogram of the image.
pub fn histogram(img: &GrayImage) -> [u64; 256] {
    let mut h = [0u64; 256];
    for &p in &img.data {
        h[p as usize] += 1;
    }
    h
}

/// Whether the paper brightness varies a lot across the page: the spread
/// between the darkest and brightest 10% of 64-pixel tiles' paper level
/// (each tile's 90th-percentile grey).
pub fn uneven_background(img: &GrayImage) -> bool {
    const TILE: usize = 64;
    let (tw, th) = (img.width.div_ceil(TILE), img.height.div_ceil(TILE));
    if tw * th < 4 {
        return false;
    }
    let mut levels = Vec::with_capacity(tw * th);
    let mut hist = [0u32; 256];
    for ty in 0..th {
        for tx in 0..tw {
            hist.iter_mut().for_each(|h| *h = 0);
            let mut n = 0u32;
            for y in ty * TILE..((ty + 1) * TILE).min(img.height) {
                let row = &img.data[y * img.width..(y + 1) * img.width];
                for &p in &row[tx * TILE..((tx + 1) * TILE).min(img.width)] {
                    hist[p as usize] += 1;
                    n += 1;
                }
            }
            let target = n - n / 10;
            let mut acc = 0;
            for (v, &c) in hist.iter().enumerate() {
                acc += c;
                if acc >= target {
                    levels.push(v as u8);
                    break;
                }
            }
        }
    }
    levels.sort_unstable();
    let lo = levels[levels.len() / 10];
    let hi = levels[levels.len() - 1 - levels.len() / 10];
    hi.saturating_sub(lo) > 40
}

/// Sauvola's threshold, `mean * (1 + k (sd / 128 - 1))` over a square
/// window, computed with running column sums (memory O(width)). Returns the
/// ink mask (1 = ink).
pub fn sauvola(img: &GrayImage, window: usize, k: f32) -> Vec<u8> {
    let (w, h) = (img.width, img.height);
    let r = window / 2;
    let mut col_sum = vec![0u64; w];
    let mut col_sq = vec![0u64; w];
    let mut mask = vec![0u8; w * h];
    let add_row = |y: usize, sign: i64, cs: &mut [u64], cq: &mut [u64]| {
        let row = &img.data[y * w..(y + 1) * w];
        for x in 0..w {
            let v = row[x] as u64;
            if sign > 0 {
                cs[x] += v;
                cq[x] += v * v;
            } else {
                cs[x] -= v;
                cq[x] -= v * v;
            }
        }
    };
    for y in 0..r.min(h) {
        add_row(y, 1, &mut col_sum, &mut col_sq);
    }
    for y in 0..h {
        if y + r < h {
            add_row(y + r, 1, &mut col_sum, &mut col_sq);
        }
        if y > r {
            add_row(y - r - 1, -1, &mut col_sum, &mut col_sq);
        }
        let rows = ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as u64;
        let (mut s, mut q) = (0u64, 0u64);
        for x in 0..r.min(w) {
            s += col_sum[x];
            q += col_sq[x];
        }
        for x in 0..w {
            if x + r < w {
                s += col_sum[x + r];
                q += col_sq[x + r];
            }
            if x > r {
                s -= col_sum[x - r - 1];
                q -= col_sq[x - r - 1];
            }
            let cols = ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as u64;
            let n = (rows * cols) as f64;
            let mean = s as f64 / n;
            let var = (q as f64 / n - mean * mean).max(0.0);
            let t = mean * (1.0 + k as f64 * (var.sqrt() / 128.0 - 1.0));
            mask[y * w + x] = u8::from((img.data[y * w + x] as f64) < t);
        }
    }
    mask
}

/// The ink mask with a global threshold.
pub fn global(img: &GrayImage, t: u8) -> Vec<u8> {
    img.data.iter().map(|&p| u8::from(p < t)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otsu_splits_two_levels() {
        let mut h = [0u64; 256];
        h[30] = 100;
        h[220] = 900;
        let t = otsu(&h);
        assert!(t > 30 && t <= 220);
        assert_eq!(otsu(&[0; 256]), 128);
    }

    #[test]
    fn sauvola_follows_a_gradient() {
        // Paper from 90 to 250 left to right with dark marks 60 below it.
        let (w, h) = (200, 40);
        let mut data = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let paper = 90 + (x * 160 / w) as u8;
                let ink = (x % 20 < 3) && (10..30).contains(&y);
                data[y * w + x] = if ink { paper - 60 } else { paper };
            }
        }
        let img = GrayImage { width: w, height: h, data };
        assert!(uneven_background(&GrayImage {
            width: 300,
            height: 300,
            data: (0..90_000).map(|i| (i % 300) as u8 / 2 + 100).collect()
        }));
        let mask = sauvola(&img, 31, 0.2);
        for y in 12..28 {
            for x in 0..w {
                let ink = x % 20 < 3;
                assert_eq!(mask[y * w + x] == 1, ink, "at {x},{y}");
            }
        }
        // A single global threshold cannot get both ends right.
        let g = global(&img, otsu(&histogram(&img)));
        assert!((0..w).any(|x| g[20 * w + x] != mask[20 * w + x]));
    }
}
