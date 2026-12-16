//! Upsampling of subsampled components and colour conversion.

use crate::decoder::{Component, Transform};
use crate::error::Error;

/// How one component is brought to full resolution.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Up {
    /// Same size as the image.
    Full,
    /// Triangle filter, 2:1 horizontally.
    H2V1,
    /// Triangle filter, 2:1 both ways.
    H2V2,
    /// Triangle filter, 2:1 vertically.
    H1V2,
    /// Sample replication for any other ratio.
    Replicate,
}

fn method(c: &Component, hmax: usize, vmax: usize) -> Up {
    let (h1, h2) = (hmax == c.h, hmax == 2 * c.h);
    let (v1, v2) = (vmax == c.v, vmax == 2 * c.v);
    // The triangle filter needs a few samples to work with; very narrow
    // components are replicated, which is what other decoders do too.
    let wide = c.cw > 2;
    match (h1, h2, v1, v2) {
        (true, _, true, _) => Up::Full,
        (_, true, true, _) if wide => Up::H2V1,
        (_, true, _, true) if wide => Up::H2V2,
        (true, _, _, true) => Up::H1V2,
        _ => Up::Replicate,
    }
}

/// Fills `out` (the image width) with row `y` of component `c` at full
/// resolution. `sums` is scratch space.
fn row(c: &Component, up: Up, hmax: usize, vmax: usize, y: usize, out: &mut [u8], sums: &mut Vec<i32>) {
    let stride = c.bw * 8;
    let last_row = c.ch.saturating_sub(1);
    let line = |r: usize| -> &[u8] {
        let r = r.min(last_row);
        c.plane.get(r * stride..r * stride + c.cw).unwrap_or(&[])
    };
    match up {
        Up::Full => {
            let src = line(y);
            let n = out.len().min(src.len());
            out[..n].copy_from_slice(&src[..n]);
        }
        Up::H2V1 => h2_fancy(line(y), out),
        Up::H1V2 | Up::H2V2 => {
            let r = y / 2;
            let (near, far, bias) = if y.is_multiple_of(2) {
                (line(r), line(r.saturating_sub(1)), 1)
            } else {
                (line(r), line(r + 1), 2)
            };
            sums.clear();
            sums.extend(near.iter().zip(far.iter()).map(|(&a, &b)| 3 * i32::from(a) + i32::from(b)));
            if up == Up::H1V2 {
                for (o, &s) in out.iter_mut().zip(sums.iter()) {
                    *o = ((s + bias) >> 2) as u8;
                }
            } else {
                h2_fancy_sums(sums, out);
            }
        }
        Up::Replicate => {
            let src = line(y * c.v / vmax);
            for (x, o) in out.iter_mut().enumerate() {
                *o = src.get(x * c.h / hmax).copied().unwrap_or(128);
            }
        }
    }
}

/// Horizontal 2:1 triangle filter on one row of samples.
fn h2_fancy(src: &[u8], out: &mut [u8]) {
    let n = src.len();
    let mut put = |i: usize, v: i32| {
        if let Some(o) = out.get_mut(i) {
            *o = v as u8;
        }
    };
    if n == 0 {
        return;
    }
    let s = |i: usize| i32::from(src[i]);
    put(0, s(0));
    if n == 1 {
        put(1, s(0));
        return;
    }
    put(1, (s(0) * 3 + s(1) + 2) >> 2);
    for i in 1..n - 1 {
        let v = s(i) * 3;
        put(2 * i, (v + s(i - 1) + 1) >> 2);
        put(2 * i + 1, (v + s(i + 1) + 2) >> 2);
    }
    let l = n - 1;
    put(2 * l, (s(l) * 3 + s(l - 1) + 1) >> 2);
    put(2 * l + 1, s(l));
}

/// Horizontal 2:1 triangle filter on vertical column sums (3*near + far),
/// completing the 2-D filter.
fn h2_fancy_sums(sums: &[i32], out: &mut [u8]) {
    let n = sums.len();
    let mut put = |i: usize, v: i32| {
        if let Some(o) = out.get_mut(i) {
            *o = v as u8;
        }
    };
    if n == 0 {
        return;
    }
    if n == 1 {
        put(0, (sums[0] * 4 + 8) >> 4);
        put(1, (sums[0] * 4 + 7) >> 4);
        return;
    }
    put(0, (sums[0] * 4 + 8) >> 4);
    put(1, (sums[0] * 3 + sums[1] + 7) >> 4);
    for i in 1..n - 1 {
        put(2 * i, (sums[i] * 3 + sums[i - 1] + 8) >> 4);
        put(2 * i + 1, (sums[i] * 3 + sums[i + 1] + 7) >> 4);
    }
    let l = n - 1;
    put(2 * l, (sums[l] * 3 + sums[l - 1] + 8) >> 4);
    put(2 * l + 1, (sums[l] * 4 + 7) >> 4);
}

#[inline]
fn clamp(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// YCbCr to RGB with 16-bit fixed-point coefficients (T.871).
#[inline]
pub(crate) fn ycc_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let y = i32::from(y);
    let cb = i32::from(cb) - 128;
    let cr = i32::from(cr) - 128;
    let r = y + ((91881 * cr + 32768) >> 16);
    let g = y + ((-22554 * cb - 46802 * cr + 32768) >> 16);
    let b = y + ((116130 * cb + 32768) >> 16);
    [clamp(r), clamp(g), clamp(b)]
}

/// Builds the interleaved output image from the component planes.
pub(crate) fn convert(comps: &[Component], width: usize, height: usize, hmax: usize, vmax: usize, t: Transform) -> Result<Vec<u8>, Error> {
    let channels = match t {
        Transform::Gray => 1,
        Transform::Rgb | Transform::YCbCr => 3,
        Transform::Cmyk | Transform::Ycck => 4,
    };
    let size = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(channels))
        .ok_or_else(|| Error::TooLarge("the output doesn't fit in memory".into()))?;
    let mut out = vec![0u8; size];
    let methods: Vec<Up> = comps.iter().map(|c| method(c, hmax, vmax)).collect();
    let mut rows: Vec<Vec<u8>> = comps.iter().map(|_| vec![128u8; width]).collect();
    let mut sums = Vec::new();
    for (y, dst) in out.chunks_exact_mut(width * channels).enumerate() {
        for ((c, &up), buf) in comps.iter().zip(methods.iter()).zip(rows.iter_mut()) {
            row(c, up, hmax, vmax, y, buf, &mut sums);
        }
        match t {
            Transform::Gray => dst.copy_from_slice(&rows[0]),
            Transform::Rgb => {
                for (x, px) in dst.chunks_exact_mut(3).enumerate() {
                    px[0] = rows[0][x];
                    px[1] = rows[1][x];
                    px[2] = rows[2][x];
                }
            }
            Transform::YCbCr => {
                let (r0, r1, r2) = (&rows[0], &rows[1], &rows[2]);
                for (((px, &y), &cb), &cr) in dst.chunks_exact_mut(3).zip(r0.iter()).zip(r1.iter()).zip(r2.iter()) {
                    px.copy_from_slice(&ycc_to_rgb(y, cb, cr));
                }
            }
            Transform::Cmyk => {
                for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                    px[0] = rows[0][x];
                    px[1] = rows[1][x];
                    px[2] = rows[2][x];
                    px[3] = rows[3][x];
                }
            }
            Transform::Ycck => {
                for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                    let [r, g, b] = ycc_to_rgb(rows[0][x], rows[1][x], rows[2][x]);
                    px[0] = 255 - r;
                    px[1] = 255 - g;
                    px[2] = 255 - b;
                    px[3] = rows[3][x];
                }
            }
        }
    }
    Ok(out)
}

/// Converts CMYK pixels (4 bytes each) to RGB (3 bytes each) with the
/// simple `(255 - C) * (255 - K) / 255` rule. Set `inverted` for data in
/// Adobe's convention, where 255 means no ink (what [`crate::Image`] holds
/// when the file has an Adobe marker).
pub fn cmyk_to_rgb(cmyk: &[u8], inverted: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(cmyk.len() / 4 * 3);
    for px in cmyk.chunks_exact(4) {
        let ink = |v: u8| {
            if inverted {
                u32::from(v)
            } else {
                255 - u32::from(v)
            }
        };
        let k = ink(px[3]);
        for &c in &px[..3] {
            out.push(((ink(c) * k + 127) / 255) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ycc_known_values() {
        assert_eq!(ycc_to_rgb(128, 128, 128), [128, 128, 128]);
        assert_eq!(ycc_to_rgb(255, 128, 128), [255, 255, 255]);
        // Pure red in JFIF YCbCr is about (76, 85, 255).
        let [r, g, b] = ycc_to_rgb(76, 85, 255);
        assert!(r >= 253 && g <= 2 && b <= 2, "{r} {g} {b}");
    }

    #[test]
    fn cmyk_conversion() {
        assert_eq!(cmyk_to_rgb(&[0, 0, 0, 0], false), vec![255, 255, 255]);
        assert_eq!(cmyk_to_rgb(&[255, 255, 255, 255], true), vec![255, 255, 255]);
        assert_eq!(cmyk_to_rgb(&[0, 0, 0, 255], false), vec![0, 0, 0]);
        assert_eq!(cmyk_to_rgb(&[255, 0, 0, 0], false), vec![0, 255, 255]);
    }

    #[test]
    fn fancy_upsampling_edges() {
        let mut out = [0u8; 6];
        h2_fancy(&[0, 100, 200], &mut out);
        assert_eq!(out, [0, 25, 75, 125, 175, 200]);
        let mut out = [0u8; 2];
        h2_fancy_sums(&[400], &mut out);
        assert_eq!(out, [100, 100]);
    }
}
