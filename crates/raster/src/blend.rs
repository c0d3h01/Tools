//! Blend modes and compositing (ISO 32000 §11.3.5, §11.3.6).

use crate::clip::mul255;

/// How a source colour combines with the backdrop (`BM`, §11.3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    /// The source replaces the backdrop.
    #[default]
    Normal,
    /// Product of the colours.
    Multiply,
    /// Inverse of the product of the inverses.
    Screen,
    /// Multiply or screen depending on the backdrop.
    Overlay,
    /// The darker colour.
    Darken,
    /// The lighter colour.
    Lighten,
    /// Brightens the backdrop to reflect the source.
    ColorDodge,
    /// Darkens the backdrop to reflect the source.
    ColorBurn,
    /// Multiply or screen depending on the source.
    HardLight,
    /// A softer hard light.
    SoftLight,
    /// Absolute difference.
    Difference,
    /// Like difference with lower contrast.
    Exclusion,
    /// Source hue with backdrop saturation and luminosity.
    Hue,
    /// Source saturation with backdrop hue and luminosity.
    Saturation,
    /// Source hue and saturation with backdrop luminosity.
    Color,
    /// Source luminosity with backdrop hue and saturation.
    Luminosity,
}

impl BlendMode {
    /// The mode for a PDF blend mode name (`Normal`, `Multiply`, …, also
    /// `Compatible`), or `None` if unknown.
    pub fn from_name(name: &str) -> Option<BlendMode> {
        Some(match name {
            "Normal" | "Compatible" => BlendMode::Normal,
            "Multiply" => BlendMode::Multiply,
            "Screen" => BlendMode::Screen,
            "Overlay" => BlendMode::Overlay,
            "Darken" => BlendMode::Darken,
            "Lighten" => BlendMode::Lighten,
            "ColorDodge" => BlendMode::ColorDodge,
            "ColorBurn" => BlendMode::ColorBurn,
            "HardLight" => BlendMode::HardLight,
            "SoftLight" => BlendMode::SoftLight,
            "Difference" => BlendMode::Difference,
            "Exclusion" => BlendMode::Exclusion,
            "Hue" => BlendMode::Hue,
            "Saturation" => BlendMode::Saturation,
            "Color" => BlendMode::Color,
            "Luminosity" => BlendMode::Luminosity,
            _ => return None,
        })
    }
}

fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb * 2.0 * cs
    } else {
        let s = 2.0 * cs - 1.0;
        cb + s - cb * s
    }
}

fn separable(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    match mode {
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb <= 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 {
                    ((16.0 * cb - 12.0) * cb + 4.0) * cb
                } else {
                    cb.sqrt()
                };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
        _ => cs,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 && l - n > 0.0 {
        for v in &mut c {
            *v = l + (*v - l) * l / (l - n);
        }
    }
    if x > 1.0 && x - l > 0.0 {
        for v in &mut c {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    c
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    if mx > mn {
        let k = s / (mx - mn);
        [(c[0] - mn) * k, (c[1] - mn) * k, (c[2] - mn) * k]
    } else {
        [0.0; 3]
    }
}

/// The blend function B(cb, cs) on straight colours.
pub(crate) fn blend_color(mode: BlendMode, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
        m => [separable(m, cb[0], cs[0]), separable(m, cb[1], cs[1]), separable(m, cb[2], cs[2])],
    }
}

/// Composites premultiplied `s` over premultiplied `b` with a blend mode,
/// all values 0..1.
#[inline]
pub(crate) fn composite_f(mode: BlendMode, b: [f32; 4], s: [f32; 4]) -> [f32; 4] {
    let (ab, as_) = (b[3], s[3]);
    if as_ <= 0.0 {
        return b;
    }
    if ab <= 0.0 || mode == BlendMode::Normal {
        let k = 1.0 - as_;
        return [s[0] + b[0] * k, s[1] + b[1] * k, s[2] + b[2] * k, as_ + ab * k];
    }
    let cb = [b[0] / ab, b[1] / ab, b[2] / ab].map(|v| v.min(1.0));
    let cs = [s[0] / as_, s[1] / as_, s[2] / as_].map(|v| v.min(1.0));
    let bl = blend_color(mode, cb, cs);
    let k = as_ * ab;
    let mut r = [0.0; 4];
    for i in 0..3 {
        r[i] = (1.0 - as_) * b[i] + (1.0 - ab) * s[i] + k * bl[i];
    }
    r[3] = as_ + ab - as_ * ab;
    r
}

pub(crate) fn to_f(p: [u8; 4]) -> [f32; 4] {
    const K: f32 = 1.0 / 255.0;
    [p[0] as f32 * K, p[1] as f32 * K, p[2] as f32 * K, p[3] as f32 * K]
}

pub(crate) fn from_f(p: [f32; 4]) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let a = q(p[3]);
    [q(p[0]).min(a), q(p[1]).min(a), q(p[2]).min(a), a]
}

/// Normal source-over of a premultiplied colour scaled by coverage `c`.
#[inline]
pub(crate) fn over_u8(d: &mut [u8], s: [u8; 4], c: u8) {
    let s = if c == 255 {
        s
    } else {
        [mul255(s[0], c), mul255(s[1], c), mul255(s[2], c), mul255(s[3], c)]
    };
    if s[3] == 255 {
        d.copy_from_slice(&s);
        return;
    }
    if s[3] == 0 && s[0] == 0 && s[1] == 0 && s[2] == 0 {
        return;
    }
    let k = 255 - s[3];
    for (dv, sv) in d.iter_mut().zip(s) {
        *dv = sv.saturating_add(mul255(*dv, k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separable_values() {
        let cb = [0.2, 0.5, 0.8];
        let cs = [0.6, 0.6, 0.1];
        let m = blend_color(BlendMode::Multiply, cb, cs);
        assert!((m[0] - 0.12).abs() < 1e-6);
        let s = blend_color(BlendMode::Screen, cb, cs);
        assert!((s[0] - (0.2 + 0.6 - 0.12)).abs() < 1e-6);
        assert_eq!(blend_color(BlendMode::Darken, cb, cs), [0.2, 0.5, 0.1]);
        assert_eq!(blend_color(BlendMode::Difference, cb, cs)[2], 0.7);
        assert!((separable(BlendMode::ColorDodge, 0.5, 0.5) - 1.0).abs() < 1e-6);
        assert!((separable(BlendMode::ColorBurn, 0.5, 0.5) - 0.0).abs() < 1e-6);
        assert!((separable(BlendMode::SoftLight, 0.25, 1.0) - 0.5).abs() < 1e-6);
        assert!((separable(BlendMode::Overlay, 0.25, 0.9) - 0.45).abs() < 1e-6);
    }

    #[test]
    fn non_separable_keep_luminosity() {
        let cb = [0.2, 0.5, 0.8];
        let cs = [0.9, 0.1, 0.3];
        for m in [BlendMode::Hue, BlendMode::Saturation, BlendMode::Color] {
            let r = blend_color(m, cb, cs);
            assert!((lum(r) - lum(cb)).abs() < 1e-5, "{m:?}");
        }
        let r = blend_color(BlendMode::Luminosity, cb, cs);
        assert!((lum(r) - lum(cs)).abs() < 1e-5);
    }

    #[test]
    fn composite_formula() {
        // Opaque backdrop, opaque source: plain blend result.
        let r = composite_f(BlendMode::Multiply, [0.5, 0.5, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]);
        assert!((r[0] - 0.25).abs() < 1e-6 && r[1].abs() < 1e-6 && (r[2] - 0.5).abs() < 1e-6);
        // Transparent backdrop: the source.
        let r = composite_f(BlendMode::Multiply, [0.0; 4], [0.2, 0.1, 0.0, 0.5]);
        assert_eq!(r, [0.2, 0.1, 0.0, 0.5]);
        let mut d = [10, 20, 30, 255];
        over_u8(&mut d, [255, 0, 0, 255], 128);
        assert_eq!(d, [133, 10, 15, 255]);
        assert_eq!(BlendMode::from_name("Compatible"), Some(BlendMode::Normal));
    }
}
