use crate::Error;

/// How the samples of a pixel are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorType {
    /// One grey sample (bit depths 1, 2, 4, 8, 16).
    Gray,
    /// Red, green, blue (8 or 16).
    Rgb,
    /// One palette index (1, 2, 4, 8).
    Indexed,
    /// Grey and alpha (8 or 16).
    GrayAlpha,
    /// Red, green, blue and alpha (8 or 16).
    Rgba,
}

impl ColorType {
    /// The colour type code stored in `IHDR`.
    pub fn code(self) -> u8 {
        match self {
            ColorType::Gray => 0,
            ColorType::Rgb => 2,
            ColorType::Indexed => 3,
            ColorType::GrayAlpha => 4,
            ColorType::Rgba => 6,
        }
    }

    /// The colour type for an `IHDR` code, if it is a valid one.
    pub fn from_code(code: u8) -> Option<ColorType> {
        Some(match code {
            0 => ColorType::Gray,
            2 => ColorType::Rgb,
            3 => ColorType::Indexed,
            4 => ColorType::GrayAlpha,
            6 => ColorType::Rgba,
            _ => return None,
        })
    }

    /// Samples per pixel.
    pub fn channels(self) -> usize {
        match self {
            ColorType::Gray | ColorType::Indexed => 1,
            ColorType::GrayAlpha => 2,
            ColorType::Rgb => 3,
            ColorType::Rgba => 4,
        }
    }

    /// Whether `depth` is allowed for this colour type.
    pub fn allows_depth(self, depth: u8) -> bool {
        match self {
            ColorType::Gray => matches!(depth, 1 | 2 | 4 | 8 | 16),
            ColorType::Indexed => matches!(depth, 1 | 2 | 4 | 8),
            ColorType::Rgb | ColorType::GrayAlpha | ColorType::Rgba => matches!(depth, 8 | 16),
        }
    }
}

/// The image header (`IHDR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Width in pixels (at least 1).
    pub width: u32,
    /// Height in pixels (at least 1).
    pub height: u32,
    /// Bits per sample: 1, 2, 4, 8 or 16.
    pub bit_depth: u8,
    /// Sample layout.
    pub color_type: ColorType,
    /// Whether the rows are stored with the Adam7 interlace.
    pub interlaced: bool,
}

impl Header {
    /// Bits per pixel.
    pub fn bits_per_pixel(&self) -> usize {
        self.color_type.channels() * self.bit_depth as usize
    }

    /// Bytes per complete pixel, at least 1 (the filter "bpp").
    pub fn filter_bpp(&self) -> usize {
        (self.bits_per_pixel() / 8).max(1)
    }

    /// Bytes in one packed row of `width` pixels, without the filter byte.
    pub fn row_bytes(&self, width: u32) -> Option<usize> {
        (width as usize).checked_mul(self.bits_per_pixel())?.checked_add(7).map(|b| b / 8)
    }

    /// Size of the decompressed image data (filter bytes included).
    pub fn raw_size(&self) -> Option<usize> {
        if self.interlaced {
            let mut total = 0usize;
            for p in crate::filter::ADAM7 {
                let (w, h) = p.size(self.width, self.height);
                if w == 0 || h == 0 {
                    continue;
                }
                let row = self.row_bytes(w)?.checked_add(1)?;
                total = total.checked_add(row.checked_mul(h as usize)?)?;
            }
            Some(total)
        } else {
            self.row_bytes(self.width)?.checked_add(1)?.checked_mul(self.height as usize)
        }
    }

    pub(crate) fn parse(d: &[u8]) -> Result<Header, Error> {
        if d.len() != 13 {
            return Err(Error::BadHeader("the header chunk has the wrong length"));
        }
        let width = u32::from_be_bytes([d[0], d[1], d[2], d[3]]);
        let height = u32::from_be_bytes([d[4], d[5], d[6], d[7]]);
        if width == 0 || height == 0 || width > 0x7FFF_FFFF || height > 0x7FFF_FFFF {
            return Err(Error::BadHeader("the width or height is zero or out of range"));
        }
        let bit_depth = d[8];
        let color_type = ColorType::from_code(d[9]).ok_or(Error::BadHeader("unknown colour type"))?;
        if !color_type.allows_depth(bit_depth) {
            return Err(Error::BadHeader("bit depth not allowed for this colour type"));
        }
        if d[10] != 0 {
            return Err(Error::BadHeader("unknown compression method"));
        }
        if d[11] != 0 {
            return Err(Error::BadHeader("unknown filter method"));
        }
        let interlaced = match d[12] {
            0 => false,
            1 => true,
            _ => return Err(Error::BadHeader("unknown interlace method")),
        };
        Ok(Header {
            width,
            height,
            bit_depth,
            color_type,
            interlaced,
        })
    }

    pub(crate) fn to_bytes(self) -> [u8; 13] {
        let mut b = [0u8; 13];
        b[0..4].copy_from_slice(&self.width.to_be_bytes());
        b[4..8].copy_from_slice(&self.height.to_be_bytes());
        b[8] = self.bit_depth;
        b[9] = self.color_type.code();
        b[12] = u8::from(self.interlaced);
        b
    }
}

/// The `tRNS` chunk: simple transparency without an alpha channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transparency {
    /// This grey level (at the image's bit depth) is fully transparent.
    Gray(u16),
    /// This colour (samples at the image's bit depth) is fully transparent.
    Rgb(u16, u16, u16),
    /// Alpha for the first palette entries; the rest are opaque.
    Palette(Vec<u8>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip_and_sizes() {
        let h = Header {
            width: 3,
            height: 2,
            bit_depth: 1,
            color_type: ColorType::Gray,
            interlaced: false,
        };
        assert_eq!(Header::parse(&h.to_bytes()), Ok(h));
        assert_eq!(h.row_bytes(3), Some(1));
        assert_eq!(h.raw_size(), Some(4));
        let h16 = Header {
            bit_depth: 16,
            color_type: ColorType::Rgba,
            ..h
        };
        assert_eq!(h16.filter_bpp(), 8);
        assert_eq!(h16.raw_size(), Some(2 * (1 + 24)));
    }

    #[test]
    fn header_rejects_bad_values() {
        let mut b = Header {
            width: 1,
            height: 1,
            bit_depth: 8,
            color_type: ColorType::Rgb,
            interlaced: false,
        }
        .to_bytes();
        b[8] = 4;
        assert!(Header::parse(&b).is_err());
        b[8] = 8;
        b[9] = 5;
        assert!(Header::parse(&b).is_err());
        b[9] = 2;
        b[12] = 2;
        assert!(Header::parse(&b).is_err());
        b[12] = 0;
        b[0] = 0x80;
        assert!(Header::parse(&b).is_err());
        assert!(Header::parse(&b[..12]).is_err());
    }
}
