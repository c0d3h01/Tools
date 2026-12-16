//! SVG and pixel output.

use std::fmt::Write as _;

use crate::{Error, QrCode};

/// An sRGB colour with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red, 0..=255.
    pub r: u8,
    /// Green, 0..=255.
    pub g: u8,
    /// Blue, 0..=255.
    pub b: u8,
    /// Alpha, 0 (transparent) ..= 255 (opaque).
    pub a: u8,
}

impl Color {
    /// Opaque black.
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    /// Fully transparent.
    pub const TRANSPARENT: Color = Color { r: 0, g: 0, b: 0, a: 0 };

    /// An opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    /// Parses `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the `#` is optional).
    pub fn from_hex(s: &str) -> Result<Color, Error> {
        let s = s.trim();
        let h = s.strip_prefix('#').unwrap_or(s);
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidColor);
        }
        let digit = |i: usize| -> u8 { h.as_bytes().get(i).and_then(|&b| (b as char).to_digit(16)).unwrap_or(0) as u8 };
        let pair = |i: usize| digit(i) * 16 + digit(i + 1);
        let short = |i: usize| digit(i) * 17;
        match h.len() {
            3 => Ok(Color::rgb(short(0), short(1), short(2))),
            4 => Ok(Color {
                r: short(0),
                g: short(1),
                b: short(2),
                a: short(3),
            }),
            6 => Ok(Color::rgb(pair(0), pair(2), pair(4))),
            8 => Ok(Color {
                r: pair(0),
                g: pair(2),
                b: pair(4),
                a: pair(6),
            }),
            _ => Err(Error::InvalidColor),
        }
    }

    /// `#rrggbb`, lower case, ignoring alpha.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    fn fill_attrs(self, out: &mut String) {
        let _ = write!(out, " fill=\"{}\"", self.to_hex());
        if self.a < 255 {
            let _ = write!(out, " fill-opacity=\"{}\"", opacity(self.a));
        }
    }
}

/// Alpha as a short decimal (3 places at most, no trailing zeros).
fn opacity(a: u8) -> String {
    let milli = (u32::from(a) * 1000 + 127) / 255;
    let mut s = format!("0.{milli:03}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// Options for [`QrCode::to_svg`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SvgOptions {
    /// Quiet zone in modules on every side (capped at 64).
    pub margin: u32,
    /// Pixels per module for the `width` and `height` attributes; 0 leaves
    /// them out so the SVG scales to its container.
    pub module_size: u32,
    /// Colour of dark modules.
    pub dark: Color,
    /// Background colour; fully transparent draws no background.
    pub light: Color,
}

impl Default for SvgOptions {
    fn default() -> Self {
        SvgOptions {
            margin: 4,
            module_size: 10,
            dark: Color::BLACK,
            light: Color::WHITE,
        }
    }
}

/// How [`QrCode::render`] writes pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// One byte per pixel.
    Gray {
        /// Value for dark modules.
        dark: u8,
        /// Value for light modules and the quiet zone.
        light: u8,
    },
    /// Four bytes per pixel: red, green, blue, alpha.
    Rgba {
        /// Colour of dark modules.
        dark: Color,
        /// Colour of light modules and the quiet zone.
        light: Color,
    },
}

/// Options for [`QrCode::render`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions {
    /// Pixels per module, 1..=256.
    pub scale: u32,
    /// Quiet zone in modules on every side, 0..=64.
    pub margin: u32,
    /// Pixel layout and colours.
    pub format: PixelFormat,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            scale: 8,
            margin: 4,
            format: PixelFormat::Gray { dark: 0, light: 255 },
        }
    }
}

/// A rendered image: rows top to bottom, no padding between rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bytes per pixel: 1 (grey) or 4 (RGBA).
    pub channels: u8,
    /// `width * height * channels` bytes.
    pub pixels: Vec<u8>,
}

/// Largest rendered side in pixels.
pub const MAX_SIDE: u64 = 16384;
/// Largest rendered buffer in bytes.
pub const MAX_BYTES: u64 = 256 << 20;

impl QrCode {
    /// Draws the symbol as SVG: a background `<rect>` and one `<path>` whose
    /// rectangles merge horizontal runs of dark modules, and stack identical
    /// runs of following rows.
    pub fn to_svg(&self, opts: &SvgOptions) -> String {
        let margin = opts.margin.min(64) as usize;
        let n = self.size();
        let full = n + 2 * margin;
        let mut out = String::with_capacity(256 + n * n);
        let _ = write!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {full} {full}\"");
        if opts.module_size > 0 {
            let px = full as u64 * u64::from(opts.module_size);
            let _ = write!(out, " width=\"{px}\" height=\"{px}\"");
        }
        out.push_str(" shape-rendering=\"crispEdges\">");
        if opts.light.a > 0 {
            let _ = write!(out, "<rect width=\"{full}\" height=\"{full}\"");
            opts.light.fill_attrs(&mut out);
            out.push_str("/>");
        }
        out.push_str("<path");
        opts.dark.fill_attrs(&mut out);
        out.push_str(" d=\"");
        out.push_str(&self.svg_path(margin));
        out.push_str("\"/></svg>\n");
        out
    }

    /// Path data covering exactly the dark modules, offset by `margin`.
    pub(crate) fn svg_path(&self, margin: usize) -> String {
        let n = self.size();
        // Maximal dark runs per row as (start, end).
        let runs: Vec<Vec<(usize, usize)>> = (0..n)
            .map(|y| {
                let mut v = Vec::new();
                let mut x = 0;
                while x < n {
                    if self.get(x, y) {
                        let s = x;
                        while x < n && self.get(x, y) {
                            x += 1;
                        }
                        v.push((s, x));
                    } else {
                        x += 1;
                    }
                }
                v
            })
            .collect();
        let mut used: Vec<Vec<bool>> = runs.iter().map(|r| vec![false; r.len()]).collect();
        let mut d = String::new();
        let mut pen: Option<(i64, i64)> = None;
        for y in 0..n {
            for (k, &(s, e)) in runs[y].iter().enumerate() {
                if used[y][k] {
                    continue;
                }
                used[y][k] = true;
                let mut h = 1;
                while y + h < n {
                    match runs[y + h].binary_search(&(s, e)) {
                        Ok(idx) if !used[y + h][idx] => {
                            used[y + h][idx] = true;
                            h += 1;
                        }
                        _ => break,
                    }
                }
                let px = (s + margin) as i64;
                let py = (y + margin) as i64;
                match pen {
                    None => {
                        let _ = write!(d, "M{px} {py}");
                    }
                    Some((ox, oy)) => {
                        let _ = write!(d, "m{} {}", px - ox, py - oy);
                    }
                }
                let w = e - s;
                let _ = write!(d, "h{w}v{h}h-{w}z");
                pen = Some((px, py));
            }
        }
        d
    }

    /// Draws the symbol as pixels: `(size + 2 * margin) * scale` square.
    pub fn render(&self, opts: &RenderOptions) -> Result<Bitmap, Error> {
        if opts.scale == 0 || opts.scale > 256 {
            return Err(Error::InvalidOption("The scale must be between 1 and 256 pixels per module."));
        }
        if opts.margin > 64 {
            return Err(Error::InvalidOption("The quiet zone must be between 0 and 64 modules."));
        }
        let (channels, dark, light): (usize, [u8; 4], [u8; 4]) = match opts.format {
            PixelFormat::Gray { dark, light } => (1, [dark, 0, 0, 0], [light, 0, 0, 0]),
            PixelFormat::Rgba { dark, light } => (4, [dark.r, dark.g, dark.b, dark.a], [light.r, light.g, light.b, light.a]),
        };
        let modules = self.size() as u64 + 2 * u64::from(opts.margin);
        let side = modules * u64::from(opts.scale);
        let bytes = side * side * channels as u64;
        if side > MAX_SIDE || bytes > MAX_BYTES {
            return Err(Error::ImageTooLarge);
        }
        let side_us = side as usize;
        let scale = opts.scale as usize;
        let margin = opts.margin as usize;
        let row_len = side_us * channels;
        let mut pixels = Vec::with_capacity(bytes as usize);
        let mut row = vec![0u8; row_len];
        for my in 0..modules as usize {
            for mx in 0..modules as usize {
                let on = mx >= margin && my >= margin && self.get(mx - margin, my - margin);
                let px = if on { &dark } else { &light };
                let base = mx * scale * channels;
                for p in 0..scale {
                    let at = base + p * channels;
                    if let Some(dst) = row.get_mut(at..at + channels) {
                        dst.copy_from_slice(&px[..channels]);
                    }
                }
            }
            for _ in 0..scale {
                pixels.extend_from_slice(&row);
            }
        }
        Ok(Bitmap {
            width: side as u32,
            height: side as u32,
            channels: channels as u8,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours() {
        assert_eq!(Color::from_hex("#000000").unwrap(), Color::BLACK);
        assert_eq!(Color::from_hex("#FFF").unwrap(), Color::WHITE);
        assert_eq!(
            Color::from_hex("12345680").unwrap(),
            Color {
                r: 0x12,
                g: 0x34,
                b: 0x56,
                a: 0x80
            }
        );
        assert_eq!(Color::from_hex("#f008").unwrap().a, 0x88);
        for bad in ["", "#", "#12", "#12345", "#gggggg", "red", "#1234567", "#ééé", "#\"/><x"] {
            assert_eq!(Color::from_hex(bad), Err(Error::InvalidColor), "{bad}");
        }
        assert_eq!(Color::rgb(1, 2, 255).to_hex(), "#0102ff");
    }

    #[test]
    fn opacity_text() {
        assert_eq!(opacity(0), "0");
        assert_eq!(opacity(128), "0.502");
        assert_eq!(opacity(51), "0.2");
        assert_eq!(opacity(254), "0.996");
    }
}
