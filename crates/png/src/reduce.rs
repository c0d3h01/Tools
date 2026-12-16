//! Picks the smallest lossless colour layout for the encoder.

use crate::{ColorType, Error, Header, Transparency};
use std::collections::HashMap;

/// Pixels converted to the layout that will be written. `px` holds, per
/// pixel: one byte per sample for depth 8, two big-endian bytes per sample
/// for depth 16, and one byte holding the sample value for depths 1, 2, 4.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    pub color_type: ColorType,
    pub bit_depth: u8,
    pub palette: Option<Vec<[u8; 4]>>,
    pub trns: Option<Transparency>,
    pub px: Vec<u8>,
}

impl Target {
    /// Bytes per pixel in `px`.
    pub fn stride(&self) -> usize {
        if self.bit_depth == 16 {
            self.color_type.channels() * 2
        } else if self.bit_depth == 8 {
            self.color_type.channels()
        } else {
            1
        }
    }

    pub fn header(&self, width: u32, height: u32, interlaced: bool) -> Header {
        Header {
            width,
            height,
            bit_depth: self.bit_depth,
            color_type: self.color_type,
            interlaced,
        }
    }

    /// Rough size of the raw data plus extra chunks, used to rank layouts.
    fn cost(&self, pixels: usize) -> usize {
        let bits = pixels * self.color_type.channels() * self.bit_depth as usize;
        let mut c = bits / 8;
        if let Some(p) = &self.palette {
            c += 12 + 3 * p.len();
        }
        c += match &self.trns {
            Some(Transparency::Palette(a)) => 12 + a.len(),
            Some(_) => 18,
            None => 0,
        };
        c
    }
}

fn alloc(n: usize) -> Result<Vec<u8>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::TooLarge)?;
    Ok(v)
}

/// Smallest grey depth (1, 2, 4, 8) at which every 8-bit level is exact.
fn gray_depth(levels: &[bool; 256]) -> u8 {
    for (d, step) in [(1u8, 255usize), (2, 85), (4, 17)] {
        if levels.iter().enumerate().all(|(v, &used)| !used || v % step == 0) {
            return d;
        }
    }
    8
}

fn luma(c: [u8; 4]) -> u32 {
    299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2])
}

/// Builds a palette for at most 256 colours: translucent entries first so
/// `tRNS` stays short, then by luma.
fn palette_order(colours: &HashMap<u32, u32>) -> Vec<[u8; 4]> {
    let mut p: Vec<[u8; 4]> = colours.keys().map(|&k| k.to_be_bytes()).collect();
    p.sort_by_key(|c| (c[3] == 255, c[3], luma(*c), u32::from_be_bytes(*c)));
    p
}

/// Every candidate layout for 8-bit RGBA pixels, best guess first.
pub(crate) fn candidates8(rgba: &[u8], max: usize) -> Result<Vec<Target>, Error> {
    let n = rgba.len() / 4;
    let mut opaque = true;
    let mut binary = true;
    let mut gray = true;
    let mut levels = [false; 256];
    let mut colours: HashMap<u32, u32> = HashMap::new();
    let mut many = false;
    let mut key: Option<[u8; 3]> = None;
    let mut one_key = true;
    for p in rgba.chunks_exact(4) {
        let a = p[3];
        opaque &= a == 255;
        binary &= a == 0 || a == 255;
        if p[0] != p[1] || p[1] != p[2] {
            gray = false;
        } else {
            levels[p[0] as usize] = true;
        }
        if a == 0 && one_key {
            match key {
                None => key = Some([p[0], p[1], p[2]]),
                Some(k) if k != [p[0], p[1], p[2]] => one_key = false,
                _ => {}
            }
        }
        if !many {
            let k = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
            let len = colours.len();
            let e = colours.entry(k);
            if len == 256 && matches!(e, std::collections::hash_map::Entry::Vacant(_)) {
                many = true;
                colours = HashMap::new();
            } else {
                *e.or_insert(0) += 1;
            }
        }
    }
    // A single-colour tRNS works only if no opaque pixel has the key colour.
    let key = match key {
        Some(k) if binary && one_key && !opaque => {
            let clash = rgba.chunks_exact(4).any(|p| p[3] == 255 && p[..3] == k);
            (!clash).then_some(k)
        }
        _ => None,
    };
    let simple_alpha = opaque || key.is_some();

    let mut out = Vec::new();
    // Grey.
    if gray {
        if simple_alpha {
            let d = gray_depth(&levels);
            let shift = 8 - d;
            let mut px = alloc(n)?;
            px.extend(rgba.chunks_exact(4).map(|p| if d == 8 { p[0] } else { p[0] >> shift }));
            let trns = key.map(|k| {
                let v = if d == 8 { k[0] } else { k[0] >> shift };
                Transparency::Gray(u16::from(v))
            });
            out.push(Target {
                color_type: ColorType::Gray,
                bit_depth: d,
                palette: None,
                trns,
                px,
            });
        } else {
            let mut px = alloc(n * 2)?;
            for p in rgba.chunks_exact(4) {
                px.extend_from_slice(&[p[0], p[3]]);
            }
            out.push(Target {
                color_type: ColorType::GrayAlpha,
                bit_depth: 8,
                palette: None,
                trns: None,
                px,
            });
        }
    }
    // Palette.
    if !many && !colours.is_empty() {
        out.push(palette_target(rgba, palette_order(&colours))?);
    }
    // Truecolour.
    if simple_alpha {
        let mut px = alloc(n * 3)?;
        for p in rgba.chunks_exact(4) {
            px.extend_from_slice(&p[..3]);
        }
        let trns = key.map(|k| Transparency::Rgb(k[0].into(), k[1].into(), k[2].into()));
        out.push(Target {
            color_type: ColorType::Rgb,
            bit_depth: 8,
            palette: None,
            trns,
            px,
        });
    } else {
        out.push(Target {
            color_type: ColorType::Rgba,
            bit_depth: 8,
            palette: None,
            trns: None,
            px: rgba.to_vec(),
        });
    }
    // Stable sort keeps grey ahead of palette ahead of truecolour on ties.
    out.sort_by_key(|t| t.cost(n));
    // Only layouts that could plausibly win are worth compressing.
    let best = out.first().map_or(0, |t| t.cost(n));
    out.retain(|t| t.cost(n) <= best + best / 2 + 64);
    out.truncate(max.max(1));
    // When trying several layouts, also try the palette in the order colours
    // first appear: images drawn from an ordered palette often compress
    // better that way.
    if max > 1 && out.iter().any(|t| t.palette.is_some()) {
        let mut seen: HashMap<u32, ()> = HashMap::new();
        let mut order = Vec::new();
        for p in rgba.chunks_exact(4) {
            let k = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
            if seen.insert(k, ()).is_none() {
                order.push([p[0], p[1], p[2], p[3]]);
            }
        }
        out.push(palette_target(rgba, order)?);
    }
    Ok(out)
}

/// Indexed pixels for a palette that holds every colour of the image.
fn palette_target(rgba: &[u8], pal: Vec<[u8; 4]>) -> Result<Target, Error> {
    let n = rgba.len() / 4;
    let index: HashMap<u32, u8> = pal.iter().enumerate().map(|(i, c)| (u32::from_be_bytes(*c), i as u8)).collect();
    let depth = match pal.len() {
        0..=2 => 1,
        3..=4 => 2,
        5..=16 => 4,
        _ => 8,
    };
    let mut px = alloc(n)?;
    // The last colour looked up; None at the start, since every u32 value is
    // a real colour (opaque white is u32::MAX).
    let mut last: Option<(u32, u8)> = None;
    for p in rgba.chunks_exact(4) {
        let k = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
        let i = match last {
            Some((lk, li)) if lk == k => li,
            _ => {
                let i = index.get(&k).copied().unwrap_or(0);
                last = Some((k, i));
                i
            }
        };
        px.push(i);
    }
    let alphas: Vec<u8> = pal.iter().map(|c| c[3]).collect();
    let end = alphas.iter().rposition(|&a| a < 255).map_or(0, |i| i + 1);
    let trns = (end > 0).then(|| Transparency::Palette(alphas[..end].to_vec()));
    Ok(Target {
        color_type: ColorType::Indexed,
        bit_depth: depth,
        palette: Some(pal),
        trns,
        px,
    })
}

/// The layout for 16-bit RGBA pixels that do not fit in 8 bits.
pub(crate) fn target16(rgba: &[[u16; 4]]) -> Result<Target, Error> {
    let opaque = rgba.iter().all(|p| p[3] == 65535);
    let binary = rgba.iter().all(|p| p[3] == 0 || p[3] == 65535);
    let gray = rgba.iter().all(|p| p[0] == p[1] && p[1] == p[2]);
    let mut key: Option<[u16; 3]> = None;
    if binary && !opaque {
        let mut keys = rgba.iter().filter(|p| p[3] == 0).map(|p| [p[0], p[1], p[2]]);
        let first = keys.next();
        if let Some(k) = first {
            if keys.all(|c| c == k) && !rgba.iter().any(|p| p[3] == 65535 && p[..3] == k) {
                key = Some(k);
            }
        }
    }
    let simple = opaque || key.is_some();
    let (color_type, chans): (ColorType, &[usize]) = match (gray, simple) {
        (true, true) => (ColorType::Gray, &[0]),
        (true, false) => (ColorType::GrayAlpha, &[0, 3]),
        (false, true) => (ColorType::Rgb, &[0, 1, 2]),
        (false, false) => (ColorType::Rgba, &[0, 1, 2, 3]),
    };
    let mut px = alloc(rgba.len() * chans.len() * 2)?;
    for p in rgba {
        for &c in chans {
            px.extend_from_slice(&p[c].to_be_bytes());
        }
    }
    let trns = key.map(|k| {
        if gray {
            Transparency::Gray(k[0])
        } else {
            Transparency::Rgb(k[0], k[1], k[2])
        }
    });
    Ok(Target {
        color_type,
        bit_depth: 16,
        palette: None,
        trns,
        px,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(rgba: &[u8]) -> Target {
        candidates8(rgba, 3).unwrap().remove(0)
    }

    #[test]
    fn picks_small_layouts() {
        // Black and white, opaque: 1-bit grey.
        let t = best(&[0, 0, 0, 255, 255, 255, 255, 255]);
        assert_eq!((t.color_type, t.bit_depth), (ColorType::Gray, 1));
        assert_eq!(t.px, [0, 1]);
        // Grey levels on multiples of 17: 4-bit grey.
        let t = best(&[17, 17, 17, 255, 34, 34, 34, 255]);
        assert_eq!((t.color_type, t.bit_depth), (ColorType::Gray, 4));
        // Three colours: 2-bit palette.
        let t = best(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255].repeat(50));
        assert_eq!((t.color_type, t.bit_depth), (ColorType::Indexed, 2));
        // Translucent entries come first in the palette.
        let t = best(&[255, 0, 0, 255, 0, 255, 0, 128].repeat(40));
        assert_eq!(t.palette.as_ref().unwrap()[0], [0, 255, 0, 128]);
        assert_eq!(t.trns, Some(Transparency::Palette(vec![128])));
    }

    #[test]
    fn palette_starting_with_opaque_white() {
        // Opaque white packs to u32::MAX; the first pixel must still get its
        // own palette index, not index 0.
        let mut rgba = [255, 255, 255, 255].repeat(20);
        for i in 0..30u8 {
            rgba.extend_from_slice(&[i * 8, 0, 128, 255]);
        }
        for t in candidates8(&rgba, 3).unwrap() {
            let Some(pal) = t.palette.as_ref() else { continue };
            let depth = usize::from(t.bit_depth);
            assert_eq!(depth, 8);
            for (j, p) in rgba.chunks_exact(4).enumerate() {
                assert_eq!(pal[usize::from(t.px[j])], [p[0], p[1], p[2], p[3]], "pixel {j}");
            }
        }
    }

    #[test]
    fn single_transparent_colour_uses_trns() {
        // Many colours, one fully transparent key colour: RGB + tRNS.
        let mut rgba = Vec::new();
        for i in 0..300u32 {
            rgba.extend_from_slice(&[(i % 256) as u8, (i / 2) as u8, 7, 255]);
        }
        rgba.extend_from_slice(&[1, 2, 3, 0]);
        let t = best(&rgba);
        assert_eq!(t.color_type, ColorType::Rgb);
        assert_eq!(t.trns, Some(Transparency::Rgb(1, 2, 3)));
        // The key colour also used opaque: needs a real alpha channel.
        rgba.extend_from_slice(&[1, 2, 3, 255]);
        assert_eq!(best(&rgba).color_type, ColorType::Rgba);
    }

    #[test]
    fn sixteen_bit_layouts() {
        let t = target16(&[[1, 1, 1, 65535], [300, 300, 300, 65535]]).unwrap();
        assert_eq!(t.color_type, ColorType::Gray);
        assert_eq!(t.px, [0, 1, 1, 44]);
        let t = target16(&[[1, 2, 3, 65535], [4, 5, 6, 0]]).unwrap();
        assert_eq!(t.trns, Some(Transparency::Rgb(4, 5, 6)));
        let t = target16(&[[1, 2, 3, 65535], [4, 5, 6, 7]]).unwrap();
        assert_eq!(t.color_type, ColorType::Rgba);
    }
}
