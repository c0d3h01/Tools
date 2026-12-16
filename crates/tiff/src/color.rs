//! Conversion of decoded samples to 8-bit RGBA.

use crate::decode::RawImage;
use crate::error::{corrupt, unsupported, Result};
use crate::page::{ExtraSample, Photometric, SampleFormat};

/// An 8-bit RGBA image, rows top to bottom, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes: red, green, blue, alpha.
    pub data: Vec<u8>,
}

impl RgbaImage {
    /// Returns the image turned upright according to a TIFF/EXIF
    /// orientation value (1–8). Other values return a copy unchanged.
    pub fn oriented(&self, orientation: u16) -> RgbaImage {
        let (w, h) = (self.width as usize, self.height as usize);
        let swap = matches!(orientation, 5..=8);
        let (ow, oh) = if swap { (h, w) } else { (w, h) };
        let mut out = vec![0u8; self.data.len()];
        for y in 0..h {
            for x in 0..w {
                // Where the stored pixel (x, y) lands in the upright image.
                let (nx, ny) = match orientation {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (h - 1 - y, x),
                    7 => (h - 1 - y, w - 1 - x),
                    8 => (y, w - 1 - x),
                    _ => (x, y),
                };
                let s = (y * w + x) * 4;
                let d = (ny * ow + nx) * 4;
                if let (Some(src), Some(dst)) = (self.data.get(s..s + 4), out.get_mut(d..d + 4)) {
                    dst.copy_from_slice(src);
                }
            }
        }
        RgbaImage {
            width: ow as u32,
            height: oh as u32,
            data: out,
        }
    }
}

/// Converts one CMYK pixel to RGB the simple way, without a colour profile:
/// each channel is `(255 - ink) * (255 - black) / 255`, rounded.
pub fn cmyk_to_rgb(c: u8, m: u8, y: u8, k: u8) -> [u8; 3] {
    let kk = 255 - u32::from(k);
    [
        mul255(255 - u32::from(c), kk),
        mul255(255 - u32::from(m), kk),
        mul255(255 - u32::from(y), kk),
    ]
}

/// `a * b / 255`, rounded, for a and b up to 255.
fn mul255(a: u32, b: u32) -> u8 {
    let t = a * b + 128;
    ((t + (t >> 8)) >> 8) as u8
}

/// 16-bit normalised value to 8 bits, rounded.
fn to8(v: u16) -> u8 {
    ((u32::from(v) * 255 + 32767) / 65535) as u8
}

/// IEEE half precision to f64.
fn f16_to_f64(h: u16) -> f64 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let man = f64::from(h & 0x3FF);
    match exp {
        0 => sign * man * 2f64.powi(-24),
        31 => {
            if man == 0.0 {
                sign * f64::INFINITY
            } else {
                f64::NAN
            }
        }
        e => sign * (1.0 + man / 1024.0) * 2f64.powi(e - 15),
    }
}

/// The 24-bit float used by TIFF (1 sign, 7 exponent, 16 mantissa bits).
fn f24_to_f64(v: u32) -> f64 {
    let sign = if v & 0x80_0000 != 0 { -1.0 } else { 1.0 };
    let exp = ((v >> 16) & 0x7F) as i32;
    let man = f64::from(v & 0xFFFF);
    match exp {
        0 => sign * man * 2f64.powi(-16 - 62),
        127 => {
            if man == 0.0 {
                sign * f64::INFINITY
            } else {
                f64::NAN
            }
        }
        e => sign * (1.0 + man / 65536.0) * 2f64.powi(e - 63),
    }
}

fn float_to16(f: f64) -> u16 {
    if f.is_nan() || f <= 0.0 {
        0
    } else if f >= 1.0 {
        65535
    } else {
        (f * 65535.0).round() as u16
    }
}

/// Reads `n` raw sample values of `bits` bits from a row.
fn raw_samples(row: &[u8], n: usize, bits: u16, out: &mut Vec<u64>) {
    out.clear();
    match bits {
        8 => out.extend(row.iter().take(n).map(|&b| u64::from(b))),
        16 => out.extend(row.chunks_exact(2).take(n).map(|c| u64::from(u16::from_be_bytes([c[0], c[1]])))),
        32 => out.extend(
            row.chunks_exact(4)
                .take(n)
                .map(|c| u64::from(u32::from_be_bytes([c[0], c[1], c[2], c[3]]))),
        ),
        b => {
            let b = usize::from(b);
            for i in 0..n {
                let mut v = 0u64;
                for k in 0..b {
                    let p = i * b + k;
                    let bit = row.get(p / 8).map_or(0, |byte| (byte >> (7 - p % 8)) & 1);
                    v = (v << 1) | u64::from(bit);
                }
                out.push(v);
            }
        }
    }
    out.resize(n, 0);
}

/// Normalises raw samples to 0..=65535.
fn normalise(raw: &[u64], bits: u16, fmt: SampleFormat, out: &mut Vec<u16>) {
    out.clear();
    match fmt {
        SampleFormat::Float => {
            out.extend(raw.iter().map(|&v| {
                let f = match bits {
                    16 => f16_to_f64(v as u16),
                    24 => f24_to_f64(v as u32),
                    32 => f64::from(f32::from_bits(v as u32)),
                    _ => f64::from_bits(v),
                };
                float_to16(f)
            }));
        }
        SampleFormat::Uint | SampleFormat::Int => {
            let signed = fmt == SampleFormat::Int;
            let half = 1u64 << (bits - 1);
            let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
            out.extend(raw.iter().map(|&v| {
                // Signed values are offset so the most negative is 0.
                let v = if signed { (v ^ half) & mask } else { v };
                if bits <= 16 {
                    let max = mask;
                    ((v * 65535 + max / 2) / max) as u16
                } else {
                    (v >> (bits - 16)) as u16
                }
            }));
        }
    }
}

/// Raw samples of a row for 64-bit floats (which `raw_samples` cannot hold
/// in its bit loop efficiently).
fn raw_samples_64(row: &[u8], n: usize, out: &mut Vec<u64>) {
    out.clear();
    out.extend(row.chunks_exact(8).take(n).map(|c| {
        let mut a = [0u8; 8];
        a.copy_from_slice(c);
        u64::from_be_bytes(a)
    }));
    out.resize(n, 0);
}

/// CIE L*a*b* (D50) to sRGB.
fn lab_to_rgb(l: f64, a: f64, b: f64) -> [u8; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let finv = |t: f64| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0)
        }
    };
    // D50 white point.
    let x = 0.964_22 * finv(fx);
    let y = finv(fy);
    let z = 0.825_21 * finv(fz);
    // XYZ (D50) to linear sRGB (D65), Bradford-adapted matrix.
    let r = 3.133_856 * x - 1.616_867 * y - 0.490_615 * z;
    let g = -0.978_768 * x + 1.916_142 * y + 0.033_454 * z;
    let bl = 0.071_945 * x - 0.228_991 * y + 1.405_243 * z;
    let gamma = |c: f64| {
        let c = c.clamp(0.0, 1.0);
        let v = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [gamma(r), gamma(g), gamma(bl)]
}

/// YCbCr to RGB conversion constants (TIFF 6, section 21).
struct YccParams {
    luma: [f64; 3],
    rbw: [f64; 6],
}

impl YccParams {
    fn convert(&self, y: u8, cb: u8, cr: u8) -> [u8; 3] {
        let code = |v: u8, black: f64, white: f64, range: f64| {
            let d = white - black;
            (f64::from(v) - black) * range / if d == 0.0 { 1.0 } else { d }
        };
        let [lr, lg, lb] = self.luma;
        let yv = code(y, self.rbw[0], self.rbw[1], 255.0);
        let cbv = code(cb, self.rbw[2], self.rbw[3], 127.0);
        let crv = code(cr, self.rbw[4], self.rbw[5], 127.0);
        let r = crv * (2.0 - 2.0 * lr) + yv;
        let b = cbv * (2.0 - 2.0 * lb) + yv;
        let g = (yv - lb * b - lr * r) / lg;
        let c = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        [c(r), c(g), c(b)]
    }
}

impl RawImage {
    /// Direct conversion for the common 1-bit and 8-bit gray, RGB and RGBA
    /// layouts. `None` for everything else.
    fn fast_rgba8(&self) -> Option<RgbaImage> {
        let w = self.width as usize;
        let h = self.height as usize;
        let spp = usize::from(self.samples_per_pixel);
        if self.sample_format != SampleFormat::Uint {
            return None;
        }
        let gray = matches!(self.photometric, Photometric::WhiteIsZero | Photometric::BlackIsZero);
        let invert = self.photometric == Photometric::WhiteIsZero;
        let alpha_ok = |extra: &[ExtraSample]| match extra {
            [] => Some(false),
            [ExtraSample::UnassociatedAlpha] => Some(true),
            _ => None,
        };
        let mut out = vec![0u8; w * h * 4];
        match (self.bits_per_sample, spp) {
            (1, 1) if gray => {
                let (zero, one) = if invert { (255u8, 0u8) } else { (0, 255) };
                for y in 0..h {
                    let row = self.data.get(y * self.row_bytes..(y + 1) * self.row_bytes)?;
                    let orow = &mut out[y * w * 4..(y + 1) * w * 4];
                    for (x, px) in orow.chunks_exact_mut(4).enumerate() {
                        let g = if (row[x / 8] >> (7 - x % 8)) & 1 == 1 { one } else { zero };
                        px.copy_from_slice(&[g, g, g, 255]);
                    }
                }
            }
            (8, 1 | 2) if gray => {
                let has_alpha = if spp == 2 { alpha_ok(&self.extra_samples)? } else { false };
                for y in 0..h {
                    let row = self.data.get(y * self.row_bytes..(y + 1) * self.row_bytes)?;
                    let orow = &mut out[y * w * 4..(y + 1) * w * 4];
                    for (px, s) in orow.chunks_exact_mut(4).zip(row.chunks_exact(spp)) {
                        let g = if invert { 255 - s[0] } else { s[0] };
                        let a = if has_alpha { s[1] } else { 255 };
                        px.copy_from_slice(&[g, g, g, a]);
                    }
                }
            }
            (8, 3 | 4) if self.photometric == Photometric::Rgb => {
                let has_alpha = if spp == 4 { alpha_ok(&self.extra_samples)? } else { false };
                for y in 0..h {
                    let row = self.data.get(y * self.row_bytes..(y + 1) * self.row_bytes)?;
                    let orow = &mut out[y * w * 4..(y + 1) * w * 4];
                    for (px, s) in orow.chunks_exact_mut(4).zip(row.chunks_exact(spp)) {
                        let a = if has_alpha { s[3] } else { 255 };
                        px.copy_from_slice(&[s[0], s[1], s[2], a]);
                    }
                }
            }
            _ => return None,
        }
        Some(RgbaImage {
            width: self.width,
            height: self.height,
            data: out,
        })
    }

    /// Converts the page to 8-bit RGBA.
    pub fn to_rgba8(&self) -> Result<RgbaImage> {
        if let Some(img) = self.fast_rgba8() {
            return Ok(img);
        }
        let w = self.width as usize;
        let h = self.height as usize;
        let spp = usize::from(self.samples_per_pixel);
        let bits = self.bits_per_sample;
        let color_samples = spp.saturating_sub(self.extra_samples.len());
        let mut alpha: Option<(usize, bool)> = None;
        for (i, e) in self.extra_samples.iter().enumerate() {
            match e {
                ExtraSample::AssociatedAlpha => {
                    alpha = Some((color_samples + i, true));
                    break;
                }
                ExtraSample::UnassociatedAlpha => {
                    alpha = Some((color_samples + i, false));
                    break;
                }
                _ => {}
            }
        }
        let needed = match self.photometric {
            Photometric::WhiteIsZero | Photometric::BlackIsZero | Photometric::Palette => 1,
            Photometric::TransparencyMask => 1,
            Photometric::Rgb | Photometric::YCbCr => 3,
            Photometric::CieLab | Photometric::IccLab => 3,
            Photometric::Separated => {
                if color_samples < 4 {
                    return Err(unsupported(format!("separated images with {color_samples} inks")));
                }
                4
            }
            Photometric::ItuLab => return Err(unsupported("ITU L*a*b* colour")),
            Photometric::Other(p) => return Err(unsupported(format!("photometric interpretation {p}"))),
        };
        if spp < needed {
            return Err(corrupt(format!(
                "the page has {spp} samples per pixel but its colour space needs {needed}"
            )));
        }
        if matches!(self.photometric, Photometric::YCbCr | Photometric::CieLab | Photometric::IccLab) && bits != 8 {
            return Err(unsupported(format!("{bits}-bit YCbCr or L*a*b* colour")));
        }
        let ycc = YccParams {
            luma: self.ycbcr_coefficients,
            rbw: self.reference_black_white.unwrap_or([0.0, 255.0, 128.0, 255.0, 128.0, 255.0]),
        };
        let n = w * spp;
        let mut out = vec![0u8; w * h * 4];
        let mut raw: Vec<u64> = Vec::with_capacity(n);
        let mut norm: Vec<u16> = Vec::with_capacity(n);
        for y in 0..h {
            let row = self.data.get(y * self.row_bytes..(y + 1) * self.row_bytes).unwrap_or(&[]);
            if bits == 64 {
                raw_samples_64(row, n, &mut raw);
            } else {
                raw_samples(row, n, bits, &mut raw);
            }
            normalise(&raw, bits, self.sample_format, &mut norm);
            let orow = &mut out[y * w * 4..(y + 1) * w * 4];
            for x in 0..w {
                let s = &norm[x * spp..x * spp + spp];
                let r = &raw[x * spp..x * spp + spp];
                let mut rgb = match self.photometric {
                    Photometric::WhiteIsZero => {
                        let g = to8(65535 - s[0]);
                        [g, g, g]
                    }
                    Photometric::BlackIsZero | Photometric::TransparencyMask => {
                        let g = to8(s[0]);
                        [g, g, g]
                    }
                    Photometric::Rgb => [to8(s[0]), to8(s[1]), to8(s[2])],
                    Photometric::Palette => {
                        let map = self.color_map.as_deref().unwrap_or(&[]);
                        let entries = map.len() / 3;
                        let i = (r[0] as usize).min(entries.saturating_sub(1));
                        let get = |k: usize| map.get(k).map_or(0, |&v| (v >> 8) as u8);
                        [get(i), get(entries + i), get(2 * entries + i)]
                    }
                    Photometric::Separated => cmyk_to_rgb(to8(s[0]), to8(s[1]), to8(s[2]), to8(s[3])),
                    Photometric::YCbCr => ycc.convert(r[0] as u8, r[1] as u8, r[2] as u8),
                    Photometric::CieLab => {
                        let l = r[0] as f64 * 100.0 / 255.0;
                        lab_to_rgb(l, f64::from(r[1] as u8 as i8), f64::from(r[2] as u8 as i8))
                    }
                    Photometric::IccLab => {
                        let l = r[0] as f64 * 100.0 / 255.0;
                        lab_to_rgb(l, r[1] as f64 - 128.0, r[2] as f64 - 128.0)
                    }
                    Photometric::ItuLab | Photometric::Other(_) => [0, 0, 0],
                };
                let a = match alpha {
                    Some((i, assoc)) => {
                        let a = to8(s[i]);
                        if assoc {
                            for c in &mut rgb {
                                *c = if a == 0 {
                                    0
                                } else {
                                    (u32::from(*c) * 255 / u32::from(a)).min(255) as u8
                                };
                            }
                        }
                        a
                    }
                    None => 255,
                };
                orow[x * 4..x * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            }
        }
        Ok(RgbaImage {
            width: self.width,
            height: self.height,
            data: out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmyk_matches_reference_values() {
        assert_eq!(cmyk_to_rgb(100, 50, 0, 60), [119, 157, 195]);
        assert_eq!(cmyk_to_rgb(200, 10, 30, 100), [33, 149, 137]);
        assert_eq!(cmyk_to_rgb(0, 0, 0, 255), [0, 0, 0]);
        assert_eq!(cmyk_to_rgb(10, 20, 30, 0), [245, 235, 225]);
    }

    #[test]
    fn half_and_24_bit_floats() {
        assert_eq!(f16_to_f64(0x3C00), 1.0);
        assert_eq!(f16_to_f64(0x3800), 0.5);
        assert_eq!(f16_to_f64(0xC000), -2.0);
        assert_eq!(f16_to_f64(0x0001), 2f64.powi(-24));
        // 24-bit: exponent bias 63; 1.0 = 0x3F0000.
        assert_eq!(f24_to_f64(0x3F_0000), 1.0);
        assert_eq!(f24_to_f64(0x3E_8000), 0.75);
    }

    #[test]
    fn eight_bit_round_trip_normalisation() {
        for v in 0..=255u64 {
            let mut out = Vec::new();
            normalise(&[v], 8, SampleFormat::Uint, &mut out);
            assert_eq!(to8(out[0]), v as u8);
        }
        let mut out = Vec::new();
        normalise(&[0, 1, 2, 3], 2, SampleFormat::Uint, &mut out);
        assert_eq!(out, [0, 21845, 43690, 65535]);
        normalise(&[0x80, 0x7F], 8, SampleFormat::Int, &mut out);
        assert_eq!(out, [0, 65535]);
    }

    #[test]
    fn lab_white_and_black() {
        assert_eq!(lab_to_rgb(100.0, 0.0, 0.0), [255, 255, 255]);
        assert_eq!(lab_to_rgb(0.0, 0.0, 0.0), [0, 0, 0]);
        let g = lab_to_rgb(50.0, 0.0, 0.0);
        assert!(g.iter().all(|&c| (118..=120).contains(&c)), "{g:?}");
    }

    #[test]
    fn orientation() {
        // 2x1 image: red, green.
        let img = RgbaImage {
            width: 2,
            height: 1,
            data: vec![255, 0, 0, 255, 0, 255, 0, 255],
        };
        let o = img.oriented(6);
        assert_eq!((o.width, o.height), (1, 2));
        assert_eq!(&o.data[0..4], &[255, 0, 0, 255]);
        let o = img.oriented(8);
        assert_eq!(&o.data[0..4], &[0, 255, 0, 255]);
        assert_eq!(img.oriented(2).data[0..4], [0, 255, 0, 255]);
        assert_eq!(img.oriented(1), img);
    }
}
