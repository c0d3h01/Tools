//! Colour spaces (ISO 32000-1 §8.6) and their conversion to RGB.
//!
//! Device spaces convert with the simple formulas of §10.4 (no colour
//! management). ICC-based spaces use their alternate space or the device
//! space with the same number of components. Special spaces (Indexed,
//! Separation, DeviceN) go through their base or alternate space.

use std::rc::Rc;

use tools_pdf::{Dict, Document, Object};

use crate::function::{Function, MAX_IO};
use crate::util::numbers;

/// Deepest nesting of colour spaces (Indexed over ICC over ...).
const MAX_DEPTH: u32 = 8;

/// A colour space.
#[derive(Debug, Clone)]
pub(crate) enum ColorSpace {
    /// DeviceGray, CalGray, ICC with one component.
    Gray,
    /// DeviceRGB, CalRGB, ICC with three components.
    Rgb,
    /// DeviceCMYK, ICC with four components.
    Cmyk,
    /// CIE L*a*b*.
    Lab { white: [f64; 3], range: [f64; 4] },
    /// A colour table over a base space; entries already converted.
    Indexed { palette: Vec<[f32; 3]> },
    /// One colorant through a tint transform. `none` never marks the page.
    Separation { alt: Rc<ColorSpace>, func: Function, none: bool },
    /// Several colorants through a tint transform.
    DeviceN {
        n: usize,
        alt: Rc<ColorSpace>,
        func: Function,
        none: bool,
    },
    /// Pattern, with the base space for uncoloured patterns.
    Pattern(Option<Rc<ColorSpace>>),
}

impl ColorSpace {
    /// Number of colour components.
    pub fn n(&self) -> usize {
        match self {
            ColorSpace::Gray | ColorSpace::Indexed { .. } | ColorSpace::Separation { .. } => 1,
            ColorSpace::Rgb | ColorSpace::Lab { .. } => 3,
            ColorSpace::Cmyk => 4,
            ColorSpace::DeviceN { n, .. } => *n,
            ColorSpace::Pattern(base) => base.as_ref().map_or(0, |b| b.n()),
        }
    }

    /// Whether painting in this space never marks the page (`/None`).
    pub fn is_none(&self) -> bool {
        matches!(
            self,
            ColorSpace::Separation { none: true, .. } | ColorSpace::DeviceN { none: true, .. }
        )
    }

    /// The initial colour after `cs` (§8.6.8, table 74).
    pub fn initial(&self, out: &mut [f64; MAX_IO]) -> usize {
        let n = self.n().min(MAX_IO);
        match self {
            ColorSpace::Cmyk => {
                out[..4].copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
            }
            ColorSpace::Separation { .. } | ColorSpace::DeviceN { .. } => out[..n].fill(1.0),
            ColorSpace::Lab { range, .. } => {
                out[0] = 0.0;
                out[1] = 0.0f64.clamp(range[0], range[1].max(range[0]));
                out[2] = 0.0f64.clamp(range[2], range[3].max(range[2]));
            }
            _ => out[..n].fill(0.0),
        }
        n
    }

    /// The default `/Decode` range of component `i` for images with `bpc`
    /// bits per component.
    pub fn decode_range(&self, i: usize, bpc: u32) -> (f64, f64) {
        match self {
            ColorSpace::Indexed { .. } => (0.0, ((1u64 << bpc.min(16)) - 1) as f64),
            ColorSpace::Lab { range, .. } => match i {
                0 => (0.0, 100.0),
                1 => (range[0], range[1]),
                _ => (range[2], range[3]),
            },
            _ => (0.0, 1.0),
        }
    }

    /// Converts a colour to RGB, components 0..1.
    pub fn to_rgb(&self, c: &[f64]) -> [f32; 3] {
        self.to_rgb_depth(c, 0)
    }

    fn to_rgb_depth(&self, c: &[f64], depth: u32) -> [f32; 3] {
        let g = |i: usize| c.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
        if depth > MAX_DEPTH {
            return [0.0; 3];
        }
        match self {
            ColorSpace::Gray => {
                let v = g(0) as f32;
                [v, v, v]
            }
            ColorSpace::Rgb => [g(0) as f32, g(1) as f32, g(2) as f32],
            ColorSpace::Cmyk => cmyk(g(0), g(1), g(2), g(3)),
            ColorSpace::Lab { white, range } => lab_to_rgb(c, white, range),
            ColorSpace::Indexed { palette, .. } => {
                let i = c.first().copied().filter(|v| v.is_finite()).unwrap_or(0.0).round();
                let i = if i < 0.0 { 0 } else { i as usize };
                palette.get(i.min(palette.len().saturating_sub(1))).copied().unwrap_or([0.0; 3])
            }
            ColorSpace::Separation { alt, func, .. } | ColorSpace::DeviceN { alt, func, .. } => {
                let mut out = [0.0; MAX_IO];
                let n = self.n().min(c.len()).min(MAX_IO);
                let mut inp = [0.0; MAX_IO];
                for (k, slot) in inp.iter_mut().enumerate().take(n) {
                    *slot = g(k);
                }
                let k = func.eval(&inp[..self.n().min(MAX_IO)], &mut out);
                alt.to_rgb_depth(&out[..k], depth + 1)
            }
            ColorSpace::Pattern(base) => base.as_ref().map_or([0.0; 3], |b| b.to_rgb_depth(c, depth + 1)),
        }
    }

    /// For a one-component space, the RGB of every 8-bit-quantised value
    /// in `[lo, hi]` (for fast image conversion).
    pub fn lut8(&self, lo: f64, hi: f64, levels: usize) -> Vec<[u8; 3]> {
        let max = (levels.max(2) - 1) as f64;
        (0..levels.max(2))
            .map(|i| {
                let v = lo + (hi - lo) * i as f64 / max;
                to_u8(self.to_rgb(&[v]))
            })
            .collect()
    }
}

/// 0..1 RGB to bytes.
pub(crate) fn to_u8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

/// DeviceCMYK to RGB (§10.4.2.4 without undercolour removal).
pub(crate) fn cmyk(c: f64, m: f64, y: f64, k: f64) -> [f32; 3] {
    let kk = 1.0 - k;
    [((1.0 - c) * kk) as f32, ((1.0 - m) * kk) as f32, ((1.0 - y) * kk) as f32]
}

fn lab_to_rgb(c: &[f64], white: &[f64; 3], range: &[f64; 4]) -> [f32; 3] {
    let v = |i: usize| c.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    let l = v(0).clamp(0.0, 100.0);
    let a = v(1).clamp(range[0], range[1].max(range[0]));
    let b = v(2).clamp(range[2], range[3].max(range[2]));
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let g = |t: f64| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            108.0 / 841.0 * (t - 4.0 / 29.0)
        }
    };
    // Scale to D65 (a plain von Kries step) and use the sRGB matrix.
    let (x, y, z) = (
        g(fx) * white[0] / 0.9505 * 0.95047,
        g(fy) * white[1],
        g(fz) * white[2] / 1.089 * 1.08883,
    );
    let r = 3.2406 * x - 1.5372 * y - 0.4986 * z;
    let gr = -0.9689 * x + 1.8758 * y + 0.0415 * z;
    let bl = 0.0557 * x - 0.2040 * y + 1.0570 * z;
    let gamma = |u: f64| {
        let u = u.clamp(0.0, 1.0);
        if u <= 0.0031308 {
            12.92 * u
        } else {
            1.055 * u.powf(1.0 / 2.4) - 0.055
        }
    };
    [gamma(r) as f32, gamma(gr) as f32, gamma(bl) as f32]
}

/// Reads colour spaces, looking names up in the resources.
pub(crate) struct Parser<'d> {
    pub doc: &'d Document,
    pub resources: Option<&'d Dict>,
}

impl Parser<'_> {
    /// A colour space by object (name, array or reference).
    pub fn parse(&self, o: &Object) -> Option<ColorSpace> {
        self.parse_depth(o, 0)
    }

    fn named(&self, name: &[u8], depth: u32) -> Option<ColorSpace> {
        match name {
            b"DeviceGray" | b"G" | b"CalGray" => Some(ColorSpace::Gray),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(ColorSpace::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(ColorSpace::Cmyk),
            b"Pattern" => Some(ColorSpace::Pattern(None)),
            _ => {
                let cs = self.doc.resolve_dict(self.resources?.get(b"ColorSpace"))?;
                let entry = cs.get(name)?;
                // A resource named like a device space must not loop.
                if self.doc.resolve(entry).as_name() == Some(name) {
                    return None;
                }
                self.parse_depth(entry, depth + 1)
            }
        }
    }

    fn parse_depth(&self, o: &Object, depth: u32) -> Option<ColorSpace> {
        if depth > MAX_DEPTH {
            return None;
        }
        let doc = self.doc;
        let o = doc.resolve(o);
        if let Some(n) = o.as_name() {
            return self.named(n, depth);
        }
        let a = o.as_array()?;
        let family = a.first().map(|f| doc.resolve(f)).and_then(Object::as_name)?;
        let arg = |i: usize| a.get(i).map(|v| doc.resolve(v));
        match family {
            b"DeviceGray" | b"G" | b"CalGray" => Some(ColorSpace::Gray),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(ColorSpace::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(ColorSpace::Cmyk),
            b"Lab" => {
                let d = arg(1).and_then(Object::as_dict);
                let white = d
                    .and_then(|d| numbers(doc, d.get(b"WhitePoint")))
                    .filter(|w| w.len() >= 3)
                    .map_or([0.9505, 1.0, 1.089], |w| [w[0], w[1], w[2]]);
                let range = d
                    .and_then(|d| numbers(doc, d.get(b"Range")))
                    .filter(|r| r.len() >= 4)
                    .map_or([-100.0, 100.0, -100.0, 100.0], |r| [r[0], r[1], r[2], r[3]]);
                Some(ColorSpace::Lab { white, range })
            }
            b"ICCBased" => {
                let s = arg(1).and_then(Object::as_stream)?;
                let n = s.dict.get(b"N").map(|v| doc.resolve(v)).and_then(Object::as_int);
                if let Some(alt) = s.dict.get(b"Alternate") {
                    if let Some(cs) = self.parse_depth(alt, depth + 1) {
                        if n.is_none_or(|n| n as usize == cs.n()) {
                            return Some(cs);
                        }
                    }
                }
                match n {
                    Some(1) => Some(ColorSpace::Gray),
                    Some(4) => Some(ColorSpace::Cmyk),
                    _ => Some(ColorSpace::Rgb),
                }
            }
            b"Indexed" | b"I" => {
                let base = self.parse_depth(a.get(1)?, depth + 1)?;
                let hival = arg(2).and_then(Object::as_int)?.clamp(0, 255) as usize;
                let lookup: Vec<u8> = match arg(3)? {
                    Object::String(s) => s.bytes.clone(),
                    Object::Stream(s) => doc.decode_stream(s).ok()?,
                    _ => return None,
                };
                let n = base.n().max(1);
                let mut palette = Vec::with_capacity(hival + 1);
                let mut comps = [0.0f64; MAX_IO];
                for i in 0..=hival {
                    for (k, c) in comps.iter_mut().enumerate().take(n.min(MAX_IO)) {
                        let byte = lookup.get(i * n + k).copied().unwrap_or(0) as f64 / 255.0;
                        let (lo, hi) = base.decode_range(k, 8);
                        *c = lo + byte * (hi - lo);
                    }
                    palette.push(base.to_rgb(&comps[..n.min(MAX_IO)]));
                }
                Some(ColorSpace::Indexed { palette })
            }
            b"Separation" => {
                let name = arg(1).and_then(Object::as_name);
                let alt = self.parse_depth(a.get(2)?, depth + 1)?;
                if name == Some(b"All") {
                    // All colorants: shown as a grey level (tint 1 = black).
                    let func = Function::parse(doc, a.get(3)?).unwrap_or_else(invert_gray);
                    return Some(ColorSpace::Separation {
                        alt: Rc::new(alt),
                        func,
                        none: false,
                    });
                }
                let func = Function::parse(doc, a.get(3)?)?;
                Some(ColorSpace::Separation {
                    alt: Rc::new(alt),
                    func,
                    none: name == Some(b"None"),
                })
            }
            b"DeviceN" => {
                let names = arg(1).and_then(Object::as_array)?;
                let n = names.len();
                if n == 0 || n > MAX_IO {
                    return None;
                }
                let none = names.iter().all(|v| doc.resolve(v).as_name() == Some(b"None"));
                let alt = self.parse_depth(a.get(2)?, depth + 1)?;
                let func = Function::parse(doc, a.get(3)?)?;
                Some(ColorSpace::DeviceN {
                    n,
                    alt: Rc::new(alt),
                    func,
                    none,
                })
            }
            b"Pattern" => {
                let base = a.get(1).and_then(|b| self.parse_depth(b, depth + 1)).map(Rc::new);
                Some(ColorSpace::Pattern(base))
            }
            _ => None,
        }
    }
}

fn invert_gray() -> Function {
    Function::Exponential {
        domain: [0.0, 1.0],
        c0: vec![1.0],
        c1: vec![0.0],
        n: 1.0,
        range: None,
    }
}

/// The number of components of a device colour space name, used where an
/// image's colour space cannot be read.
pub(crate) fn device_for(n: usize) -> ColorSpace {
    match n {
        1 => ColorSpace::Gray,
        4 => ColorSpace::Cmyk,
        _ => ColorSpace::Rgb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tools_pdf::PdfString;

    fn parse(doc: &Document, o: Object) -> ColorSpace {
        Parser { doc, resources: None }.parse(&o).expect("parses")
    }

    #[test]
    fn device_spaces() {
        let doc = Document::new();
        let cmyk = parse(&doc, Object::name("DeviceCMYK"));
        assert_eq!(cmyk.to_rgb(&[0.0, 1.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(cmyk.to_rgb(&[0.0, 0.0, 0.0, 1.0]), [0.0, 0.0, 0.0]);
        let mut out = [0.0; MAX_IO];
        assert_eq!(cmyk.initial(&mut out), 4);
        assert_eq!(&out[..4], &[0.0, 0.0, 0.0, 1.0]);
        let g = parse(&doc, Object::name("G"));
        assert_eq!(g.to_rgb(&[0.5]), [0.5, 0.5, 0.5]);
        assert_eq!(g.to_rgb(&[f64::NAN]), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn indexed_and_separation() {
        let doc = Document::new();
        let idx = parse(
            &doc,
            Object::Array(vec![
                Object::name("Indexed"),
                Object::name("DeviceRGB"),
                Object::Int(1),
                Object::String(PdfString::literal(vec![255u8, 0, 0, 0, 0, 255])),
            ]),
        );
        assert_eq!(idx.n(), 1);
        assert_eq!(idx.to_rgb(&[1.0]), [0.0, 0.0, 1.0]);
        assert_eq!(idx.to_rgb(&[7.0]), [0.0, 0.0, 1.0]);
        assert_eq!(idx.decode_range(0, 4), (0.0, 15.0));
        let tint = Object::Dict(Dict::from_pairs([
            ("FunctionType", Object::Int(2)),
            ("Domain", Object::numbers(&[0.0, 1.0])),
            ("C0", Object::numbers(&[0.0, 0.0, 0.0, 0.0])),
            ("C1", Object::numbers(&[1.0, 0.0, 0.0, 0.0])),
            ("N", Object::Int(1)),
        ]));
        let sep = parse(
            &doc,
            Object::Array(vec![
                Object::name("Separation"),
                Object::name("Cyan"),
                Object::name("DeviceCMYK"),
                tint.clone(),
            ]),
        );
        assert_eq!(sep.to_rgb(&[1.0]), [0.0, 1.0, 1.0]);
        assert_eq!(sep.to_rgb(&[0.0]), [1.0, 1.0, 1.0]);
        assert!(!sep.is_none());
        let none = parse(
            &doc,
            Object::Array(vec![
                Object::name("Separation"),
                Object::name("None"),
                Object::name("DeviceCMYK"),
                tint,
            ]),
        );
        assert!(none.is_none());
    }

    #[test]
    fn lab_white_and_black() {
        let doc = Document::new();
        let lab = parse(&doc, Object::Array(vec![Object::name("Lab"), Object::Dict(Dict::new())]));
        let w = lab.to_rgb(&[100.0, 0.0, 0.0]);
        assert!(w.iter().all(|&v| v > 0.97), "{w:?}");
        let b = lab.to_rgb(&[0.0, 0.0, 0.0]);
        assert!(b.iter().all(|&v| v < 0.02), "{b:?}");
    }

    #[test]
    fn loops_and_junk_are_refused() {
        let mut doc = Document::new();
        let r = doc.add(Object::Null);
        doc.set(
            r,
            Object::Array(vec![Object::name("Indexed"), Object::Ref(r), Object::Int(1), Object::string("ab")]),
        );
        assert!(Parser {
            doc: &doc,
            resources: None
        }
        .parse(&Object::Ref(r))
        .is_none());
        assert!(Parser {
            doc: &doc,
            resources: None
        }
        .parse(&Object::Int(3))
        .is_none());
        assert!(Parser {
            doc: &doc,
            resources: None
        }
        .parse(&Object::name("Nope"))
        .is_none());
    }
}
