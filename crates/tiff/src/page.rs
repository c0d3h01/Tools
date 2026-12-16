//! Page descriptions read from an IFD.

use crate::error::{corrupt, unsupported, Error, Result};
use crate::ifd::{read_value, Ifd, Reader, Value};
use crate::tags;
use crate::Limits;

/// How pixel values map to colours (tag 262).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Photometric {
    /// Gray, 0 is white.
    WhiteIsZero,
    /// Gray, 0 is black.
    BlackIsZero,
    /// Red, green, blue.
    Rgb,
    /// Indexes into the colour map.
    Palette,
    /// A transparency mask.
    TransparencyMask,
    /// Separated inks, usually CMYK.
    Separated,
    /// Luma and chroma.
    YCbCr,
    /// CIE L*a*b* with signed a* and b*.
    CieLab,
    /// ICC L*a*b* with a* and b* offset by 128.
    IccLab,
    /// ITU L*a*b*.
    ItuLab,
    /// Any other value.
    Other(u16),
}

impl Photometric {
    fn from_code(v: u16) -> Photometric {
        match v {
            0 => Photometric::WhiteIsZero,
            1 => Photometric::BlackIsZero,
            2 => Photometric::Rgb,
            3 => Photometric::Palette,
            4 => Photometric::TransparencyMask,
            5 => Photometric::Separated,
            6 => Photometric::YCbCr,
            8 => Photometric::CieLab,
            9 => Photometric::IccLab,
            10 => Photometric::ItuLab,
            o => Photometric::Other(o),
        }
    }
}

/// Compression scheme (tag 259).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// 1: no compression.
    None,
    /// 2: CCITT modified Huffman run length.
    CcittRle,
    /// 3: CCITT T.4 (Group 3).
    CcittT4,
    /// 4: CCITT T.6 (Group 4).
    CcittT6,
    /// 5: LZW.
    Lzw,
    /// 6: old-style JPEG.
    OldJpeg,
    /// 7: JPEG.
    Jpeg,
    /// 8 or 32946: Deflate (zlib).
    Deflate,
    /// 32773: PackBits.
    PackBits,
    /// Any other value.
    Other(u16),
}

impl Compression {
    fn from_code(v: u16) -> Compression {
        match v {
            1 => Compression::None,
            2 => Compression::CcittRle,
            3 => Compression::CcittT4,
            4 => Compression::CcittT6,
            5 => Compression::Lzw,
            6 => Compression::OldJpeg,
            7 => Compression::Jpeg,
            8 | 32946 => Compression::Deflate,
            32773 => Compression::PackBits,
            o => Compression::Other(o),
        }
    }
}

/// Meaning of an extra sample (tag 338).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraSample {
    /// 0: unspecified data, ignored when converting to RGBA.
    Unspecified,
    /// 1: alpha premultiplied into the colour samples.
    AssociatedAlpha,
    /// 2: straight alpha.
    UnassociatedAlpha,
    /// Any other value.
    Other(u16),
}

/// How sample bits are interpreted (tag 339).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    /// Unsigned integers (also used for "undefined").
    Uint,
    /// Two's complement signed integers.
    Int,
    /// IEEE floating point.
    Float,
}

/// Resolution unit (tag 296).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionUnit {
    /// No absolute unit (only the aspect ratio is meaningful).
    None,
    /// Pixels per inch.
    Inch,
    /// Pixels per centimetre.
    Centimeter,
}

/// Image resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolution {
    /// Horizontal pixels per unit.
    pub x: f64,
    /// Vertical pixels per unit.
    pub y: f64,
    /// The unit.
    pub unit: ResolutionUnit,
}

impl Resolution {
    /// Pixels per inch in each direction, if the unit is absolute.
    pub fn dpi(&self) -> Option<(f64, f64)> {
        match self.unit {
            ResolutionUnit::Inch => Some((self.x, self.y)),
            ResolutionUnit::Centimeter => Some((self.x * 2.54, self.y * 2.54)),
            ResolutionUnit::None => None,
        }
    }
}

/// How the image data is cut up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Horizontal strips of this many rows (the last may be shorter).
    Strips {
        /// Rows in each strip.
        rows_per_strip: u32,
    },
    /// Rectangular tiles; tiles past the right and bottom edges are cropped.
    Tiles {
        /// Tile width in pixels.
        width: u32,
        /// Tile height in pixels.
        height: u32,
    },
}

/// Everything needed to decode one page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageInfo {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bits in each sample (all samples share one depth).
    pub bits_per_sample: u16,
    /// Samples per pixel, extra samples included.
    pub samples_per_pixel: u16,
    /// Meanings of the samples after the colour samples.
    pub extra_samples: Vec<ExtraSample>,
    /// Colour interpretation.
    pub photometric: Photometric,
    /// Compression scheme.
    pub compression: Compression,
    /// The raw compression code.
    pub compression_code: u16,
    /// True for planar configuration 2 (each sample in its own plane).
    pub planar: bool,
    /// Sample interpretation.
    pub sample_format: SampleFormat,
    /// Predictor: 1 none, 2 horizontal, 3 floating point.
    pub predictor: u16,
    /// Fill order: 1 MSB first, 2 LSB first.
    pub fill_order: u16,
    /// Strips or tiles.
    pub layout: Layout,
    /// Resolution, when both XResolution and YResolution are present.
    pub resolution: Option<Resolution>,
    /// Orientation 1–8 (1 = rows top to bottom, columns left to right).
    pub orientation: u16,
    /// NewSubfileType bits (bit 0 marks a reduced-resolution copy).
    pub subfile_type: u32,
    /// Colour map (palette images): 3 × 2^bits values, reds, greens, blues.
    pub color_map: Option<Vec<u16>>,
    /// YCbCr chroma subsampling (horizontal, vertical).
    pub ycbcr_subsampling: (u16, u16),
    /// YCbCr positioning: 1 centred, 2 cosited.
    pub ycbcr_positioning: u16,
    /// YCbCr luma coefficients (red, green, blue).
    pub ycbcr_coefficients: [f64; 3],
    /// ReferenceBlackWhite, if present.
    pub reference_black_white: Option<[f64; 6]>,
    /// T4Options (bit 0: 2-D coding, bit 2: fill bits before EOL).
    pub t4_options: u32,
    /// InkSet for separated images (1 = CMYK).
    pub ink_set: u16,
    /// (offset, byte count) of every strip or tile, plane by plane.
    pub chunks: Vec<(u64, u64)>,
    /// JPEGTables (tag 347) of a compression 7 page: quantisation and
    /// Huffman tables shared by all its strips or tiles.
    pub jpeg_tables: Option<Vec<u8>>,
    /// JPEGInterchangeFormat and its length (tags 513 and 514) of an
    /// old-style JPEG page: where a JPEG stream for the page starts and how
    /// long it is (to the end of the file when the length is missing).
    pub jpeg_interchange: Option<(u64, u64)>,
}

impl PageInfo {
    /// Number of colour samples (samples per pixel minus extra samples).
    pub fn color_samples(&self) -> u16 {
        self.samples_per_pixel.saturating_sub(self.extra_samples.len() as u16)
    }

    /// Bytes per row of the canonical (chunky) layout.
    pub(crate) fn row_bytes(&self) -> Result<usize> {
        row_bytes(self.width, u32::from(self.samples_per_pixel), self.bits_per_sample)
    }
}

/// Bytes for `width` pixels of `spp` samples of `bits` bits, rounded up.
pub(crate) fn row_bytes(width: u32, spp: u32, bits: u16) -> Result<usize> {
    let b = u64::from(width)
        .checked_mul(u64::from(spp))
        .and_then(|v| v.checked_mul(u64::from(bits)))
        .ok_or(Error::LimitExceeded("row size"))?;
    usize::try_from(b.div_ceil(8)).map_err(|_| Error::LimitExceeded("row size"))
}

struct Fields<'a, 'b> {
    r: &'b Reader<'a>,
    ifd: &'b Ifd,
}

impl Fields<'_, '_> {
    fn value(&self, tag: u16) -> Result<Option<Value>> {
        match self.ifd.entry(tag) {
            Some(e) => Ok(Some(read_value(self.r, e)?)),
            None => Ok(None),
        }
    }

    fn uints(&self, tag: u16) -> Result<Option<Vec<u64>>> {
        match self.value(tag)? {
            Some(v) => v
                .to_u64s()
                .map(Some)
                .ok_or_else(|| corrupt(format!("tag {tag} has the wrong type"))),
            None => Ok(None),
        }
    }

    fn uint(&self, tag: u16) -> Result<Option<u64>> {
        Ok(self.uints(tag)?.and_then(|v| v.first().copied()))
    }

    fn u16_or(&self, tag: u16, default: u16) -> Result<u16> {
        match self.uint(tag)? {
            Some(v) => u16::try_from(v).map_err(|_| corrupt(format!("tag {tag} is out of range"))),
            None => Ok(default),
        }
    }

    fn floats(&self, tag: u16) -> Result<Option<Vec<f64>>> {
        Ok(self.value(tag)?.and_then(|v| v.to_f64s()))
    }
}

/// Reads and checks the description of a page.
pub(crate) fn page_info(r: &Reader<'_>, ifd: &Ifd, limits: &Limits) -> Result<PageInfo> {
    let f = Fields { r, ifd };
    let width = f.uint(tags::IMAGE_WIDTH)?.ok_or_else(|| corrupt("the page has no width"))?;
    let height = f.uint(tags::IMAGE_LENGTH)?.ok_or_else(|| corrupt("the page has no height"))?;
    if width == 0 || height == 0 {
        return Err(corrupt("the page has a width or height of zero"));
    }
    let width = u32::try_from(width).map_err(|_| Error::LimitExceeded("image width"))?;
    let height = u32::try_from(height).map_err(|_| Error::LimitExceeded("image height"))?;
    if u64::from(width) * u64::from(height) > limits.max_pixels {
        return Err(Error::LimitExceeded("number of pixels"));
    }

    let compression_code = f.u16_or(tags::COMPRESSION, 1)?;
    let compression = Compression::from_code(compression_code);
    let samples_per_pixel = f.u16_or(tags::SAMPLES_PER_PIXEL, 1)?;
    if samples_per_pixel == 0 || samples_per_pixel > 64 {
        return Err(corrupt(format!("the page has {samples_per_pixel} samples per pixel")));
    }
    let bits = f.uints(tags::BITS_PER_SAMPLE)?.unwrap_or_else(|| vec![1]);
    let bits_per_sample = match bits.first() {
        Some(&b) => b,
        None => 1,
    };
    if bits.iter().take(usize::from(samples_per_pixel)).any(|&b| b != bits_per_sample) {
        return Err(unsupported("samples with different bit depths"));
    }
    if bits_per_sample == 0 || bits_per_sample > 64 {
        return Err(corrupt(format!("the page has {bits_per_sample} bits per sample")));
    }
    let bits_per_sample = bits_per_sample as u16;

    let photometric = match f.uint(tags::PHOTOMETRIC_INTERPRETATION)? {
        Some(v) => Photometric::from_code(u16::try_from(v).unwrap_or(u16::MAX)),
        None => match compression {
            Compression::CcittRle | Compression::CcittT4 | Compression::CcittT6 => Photometric::WhiteIsZero,
            _ if samples_per_pixel >= 3 => Photometric::Rgb,
            _ => Photometric::BlackIsZero,
        },
    };

    let extra_samples: Vec<ExtraSample> = f
        .uints(tags::EXTRA_SAMPLES)?
        .unwrap_or_default()
        .into_iter()
        .take(usize::from(samples_per_pixel))
        .map(|v| match v {
            0 => ExtraSample::Unspecified,
            1 => ExtraSample::AssociatedAlpha,
            2 => ExtraSample::UnassociatedAlpha,
            o => ExtraSample::Other(o.min(u64::from(u16::MAX)) as u16),
        })
        .collect();

    let planar = f.u16_or(tags::PLANAR_CONFIGURATION, 1)? == 2 && samples_per_pixel > 1;
    let sample_format = match f.u16_or(tags::SAMPLE_FORMAT, 1)? {
        2 => SampleFormat::Int,
        3 => SampleFormat::Float,
        _ => SampleFormat::Uint,
    };
    let predictor = f.u16_or(tags::PREDICTOR, 1)?;
    let fill_order = f.u16_or(tags::FILL_ORDER, 1)?;
    let orientation = f.u16_or(tags::ORIENTATION, 1)?;
    let subfile_type = f.uint(tags::NEW_SUBFILE_TYPE)?.unwrap_or(0) as u32;
    let t4_options = f.uint(tags::T4_OPTIONS)?.unwrap_or(0) as u32;
    let ink_set = f.u16_or(tags::INK_SET, 1)?;

    let resolution = match (f.floats(tags::X_RESOLUTION)?, f.floats(tags::Y_RESOLUTION)?) {
        (Some(x), Some(y)) => match (x.first(), y.first()) {
            (Some(&x), Some(&y)) if x.is_finite() && y.is_finite() && x > 0.0 && y > 0.0 => Some(Resolution {
                x,
                y,
                unit: match f.u16_or(tags::RESOLUTION_UNIT, 2)? {
                    1 => ResolutionUnit::None,
                    3 => ResolutionUnit::Centimeter,
                    _ => ResolutionUnit::Inch,
                },
            }),
            _ => None,
        },
        _ => None,
    };

    let color_map = if photometric == Photometric::Palette {
        let map = f
            .uints(tags::COLOR_MAP)?
            .ok_or_else(|| corrupt("a palette image has no colour map"))?;
        if bits_per_sample > 16 {
            return Err(unsupported(format!("palette images with {bits_per_sample} bits per sample")));
        }
        let need = 3usize << bits_per_sample;
        if map.len() < need {
            return Err(corrupt("the colour map is too short"));
        }
        Some(map.into_iter().take(need).map(|v| v as u16).collect())
    } else {
        None
    };

    let ycbcr_subsampling = match f.uints(tags::YCBCR_SUB_SAMPLING)? {
        Some(v) if v.len() >= 2 => (v[0] as u16, v[1] as u16),
        _ => (2, 2),
    };
    let ycbcr_positioning = f.u16_or(tags::YCBCR_POSITIONING, 1)?;
    let ycbcr_coefficients = match f.floats(tags::YCBCR_COEFFICIENTS)? {
        Some(v) if v.len() >= 3 && v[1] != 0.0 => [v[0], v[1], v[2]],
        _ => [0.299, 0.587, 0.114],
    };
    let reference_black_white = match f.floats(tags::REFERENCE_BLACK_WHITE)? {
        Some(v) if v.len() >= 6 => Some([v[0], v[1], v[2], v[3], v[4], v[5]]),
        _ => None,
    };

    // Layout and chunk table.
    let tiled = ifd.entry(tags::TILE_WIDTH).is_some() && ifd.entry(tags::TILE_OFFSETS).is_some();
    let (layout, across, down) = if tiled {
        let tw = f.uint(tags::TILE_WIDTH)?.unwrap_or(0);
        let th = f.uint(tags::TILE_LENGTH)?.unwrap_or(0);
        if tw == 0 || th == 0 || tw > u64::from(u32::MAX) || th > u64::from(u32::MAX) {
            return Err(corrupt("the tile size is invalid"));
        }
        if tw * th > limits.max_pixels {
            return Err(Error::LimitExceeded("tile size"));
        }
        let across = u64::from(width).div_ceil(tw);
        let down = u64::from(height).div_ceil(th);
        (
            Layout::Tiles {
                width: tw as u32,
                height: th as u32,
            },
            across,
            down,
        )
    } else {
        let rps = f.uint(tags::ROWS_PER_STRIP)?.unwrap_or(u64::from(u32::MAX));
        let rps = if rps == 0 || rps > u64::from(height) {
            u64::from(height)
        } else {
            rps
        };
        (
            Layout::Strips {
                rows_per_strip: rps as u32,
            },
            1,
            u64::from(height).div_ceil(rps),
        )
    };
    let planes = if planar { u64::from(samples_per_pixel) } else { 1 };
    let expected = across
        .checked_mul(down)
        .and_then(|v| v.checked_mul(planes))
        .ok_or(Error::LimitExceeded("number of strips or tiles"))?;
    let (off_tag, count_tag) = if tiled {
        (tags::TILE_OFFSETS, tags::TILE_BYTE_COUNTS)
    } else {
        (tags::STRIP_OFFSETS, tags::STRIP_BYTE_COUNTS)
    };
    // The offset table must be in the file, so `expected` is bounded by the
    // file size once this check passes.
    let jpeg_interchange = match compression {
        Compression::OldJpeg => match f.uint(tags::JPEG_INTERCHANGE_FORMAT)? {
            Some(off) if off > 0 => {
                let len = match f.uint(tags::JPEG_INTERCHANGE_FORMAT_LENGTH)? {
                    Some(l) if l > 0 => l,
                    _ => (r.data.len() as u64).saturating_sub(off),
                };
                Some((off, len))
            }
            _ => None,
        },
        _ => None,
    };
    let offsets = match f.uints(off_tag)? {
        Some(o) => o,
        // An old-style JPEG page may keep its whole stream in tag 513.
        None if jpeg_interchange.is_some() => Vec::new(),
        None => return Err(corrupt("the page has no strip or tile offsets")),
    };
    // Old-style JPEG writers were careless with the strip table; the stream
    // of tag 513 does not need it.
    let expected = if jpeg_interchange.is_some() {
        expected.min(offsets.len() as u64)
    } else {
        expected
    };
    if (offsets.len() as u64) < expected {
        return Err(corrupt(format!(
            "the page needs {expected} strips or tiles but lists {}",
            offsets.len()
        )));
    }
    let counts = f.uints(count_tag)?;
    let file_len = r.data.len() as u64;
    let mut chunks = Vec::with_capacity(expected as usize);
    for (i, &off) in offsets.iter().enumerate().take(expected as usize) {
        let count = match &counts {
            Some(c) => c.get(i).copied().unwrap_or(0),
            // Missing byte counts: assume the data runs to the end of the
            // file (decoders stop when they have what they need).
            None => file_len.saturating_sub(off),
        };
        chunks.push((off, count));
    }

    let jpeg_tables = match compression {
        Compression::Jpeg => match f.value(tags::JPEG_TABLES)? {
            Some(Value::Undefined(b) | Value::Byte(b)) => Some(b),
            Some(_) => return Err(corrupt("the JPEG tables (tag 347) have the wrong type")),
            None => None,
        },
        _ => None,
    };

    let info = PageInfo {
        width,
        height,
        bits_per_sample,
        samples_per_pixel,
        extra_samples,
        photometric,
        compression,
        compression_code,
        planar,
        sample_format,
        predictor,
        fill_order,
        layout,
        resolution,
        orientation,
        subfile_type,
        color_map,
        ycbcr_subsampling,
        ycbcr_positioning,
        ycbcr_coefficients,
        reference_black_white,
        t4_options,
        ink_set,
        chunks,
        jpeg_tables,
        jpeg_interchange,
    };
    // The decoded page must fit the byte limit.
    let bytes = info
        .row_bytes()?
        .checked_mul(height as usize)
        .ok_or(Error::LimitExceeded("decoded size"))?;
    if bytes > limits.max_bytes {
        return Err(Error::LimitExceeded("decoded size"));
    }
    Ok(info)
}
