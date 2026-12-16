//! Greyscale images, conversion from colour, and resampling.

use crate::error::{Error, Result};

/// How the pixels of an [`ImageRef`] are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// One byte per pixel, 0 black to 255 white.
    Gray8,
    /// Three bytes per pixel: red, green, blue.
    Rgb8,
    /// Four bytes per pixel: red, green, blue, alpha (not premultiplied).
    Rgba8,
}

impl PixelFormat {
    /// Bytes per pixel.
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Gray8 => 1,
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 => 4,
        }
    }
}

/// A borrowed image: rows top to bottom, no padding between rows.
#[derive(Debug, Clone, Copy)]
pub struct ImageRef<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel layout.
    pub format: PixelFormat,
    /// `width * height * bytes_per_pixel` bytes.
    pub data: &'a [u8],
}

impl<'a> ImageRef<'a> {
    /// A greyscale image.
    pub fn gray(width: u32, height: u32, data: &'a [u8]) -> Self {
        ImageRef {
            width,
            height,
            format: PixelFormat::Gray8,
            data,
        }
    }

    /// An RGBA image, such as a canvas's pixels.
    pub fn rgba(width: u32, height: u32, data: &'a [u8]) -> Self {
        ImageRef {
            width,
            height,
            format: PixelFormat::Rgba8,
            data,
        }
    }
}

/// An owned 8-bit greyscale image.
#[derive(Debug, Clone, PartialEq)]
pub struct GrayImage {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height` bytes, rows top to bottom.
    pub data: Vec<u8>,
}

impl GrayImage {
    /// Converts any supported image to grey (ITU-R BT.601 luma; transparent
    /// pixels are composited over white).
    pub fn from_image(img: &ImageRef<'_>) -> Result<GrayImage> {
        let (w, h) = (img.width as usize, img.height as usize);
        let n = w.checked_mul(h).ok_or(Error::InvalidImage("its size overflows"))?;
        let bpp = img.format.bytes_per_pixel();
        if n.checked_mul(bpp) != Some(img.data.len()) {
            return Err(Error::InvalidImage("the pixel buffer does not match the width, height and format"));
        }
        let data = match img.format {
            PixelFormat::Gray8 => img.data.to_vec(),
            PixelFormat::Rgb8 => img.data.chunks_exact(3).map(|p| luma(p[0], p[1], p[2])).collect(),
            PixelFormat::Rgba8 => img
                .data
                .chunks_exact(4)
                .map(|p| {
                    let y = luma(p[0], p[1], p[2]) as u32;
                    let a = p[3] as u32;
                    ((y * a + 255 * (255 - a) + 127) / 255) as u8
                })
                .collect(),
        };
        Ok(GrayImage { width: w, height: h, data })
    }

    /// The pixel at `(x, y)`, or white outside the image.
    #[inline]
    pub fn get(&self, x: isize, y: isize) -> u8 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            255
        } else {
            self.data[y as usize * self.width + x as usize]
        }
    }

    /// Bilinear sample at a real position (pixel centres at `i + 0.5`),
    /// white outside.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        if !(fx > -2.0 && fy > -2.0 && fx < self.width as f32 + 1.0 && fy < self.height as f32 + 1.0) {
            return 255.0;
        }
        let (x0, y0) = (fx.floor(), fy.floor());
        let (ax, ay) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let p = |dx: isize, dy: isize| self.get(x0 + dx, y0 + dy) as f32;
        let top = p(0, 0) * (1.0 - ax) + p(1, 0) * ax;
        let bottom = p(0, 1) * (1.0 - ax) + p(1, 1) * ax;
        top * (1.0 - ay) + bottom * ay
    }
}

#[inline]
fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((299 * r as u32 + 587 * g as u32 + 114 * b as u32 + 500) / 1000) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_and_samples() {
        let rgba = [255, 0, 0, 255, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 128];
        let g = GrayImage::from_image(&ImageRef::rgba(2, 2, &rgba)).unwrap();
        assert_eq!(g.data, vec![76, 255, 255, 127]);
        assert!(GrayImage::from_image(&ImageRef::rgba(3, 2, &rgba)).is_err());
        assert!(GrayImage::from_image(&ImageRef::gray(u32::MAX, u32::MAX, &[])).is_err());
        let g = GrayImage {
            width: 2,
            height: 1,
            data: vec![0, 100],
        };
        assert_eq!(g.sample(0.5, 0.5), 0.0);
        assert_eq!(g.sample(1.0, 0.5), 50.0);
        assert_eq!(g.sample(-50.0, 0.5), 255.0);
        assert_eq!(g.get(5, 0), 255);
    }
}
