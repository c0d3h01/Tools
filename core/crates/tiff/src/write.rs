//! TIFF writer: little-endian classic TIFF, one IFD per page.

use crate::ccitt::{encode_g4, Bilevel};
use crate::error::{Error, Result};
use crate::page::{Resolution, ResolutionUnit};
use crate::{lzw, packbits, predictor, tags};

/// Pixels of one page to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelData<'a> {
    /// Red, green, blue, straight alpha; 4 bytes per pixel.
    Rgba8(&'a [u8]),
    /// Red, green, blue; 3 bytes per pixel.
    Rgb8(&'a [u8]),
    /// Gray, 0 black; 1 byte per pixel.
    Gray8(&'a [u8]),
    /// 1 bit per pixel, 1 = black, rows packed MSB first and padded to a
    /// whole byte.
    Bilevel(&'a [u8]),
}

/// One page for [`write_tiff`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageToWrite<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: PixelData<'a>,
    /// Resolution to record, if any.
    pub resolution: Option<Resolution>,
}

/// Compression for written pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteCompression {
    /// No compression.
    None,
    /// PackBits, each row separately.
    PackBits,
    /// LZW.
    Lzw,
    /// Deflate (zlib) at the given level, 0 to 9.
    Deflate(u8),
    /// CCITT Group 4 for bilevel pages; other pages use Deflate level 6.
    Group4,
}

/// Options for [`write_tiff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions {
    /// Compression scheme.
    pub compression: WriteCompression,
    /// Use the horizontal predictor for 8-bit pages compressed with LZW or
    /// Deflate (usually smaller for photos and gradients).
    pub predictor: bool,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            compression: WriteCompression::Deflate(6),
            predictor: true,
        }
    }
}

/// Target size of an uncompressed strip.
const STRIP_BYTES: usize = 64 * 1024;

/// A directory entry to write.
struct OutEntry {
    tag: u16,
    ty: u16,
    count: u32,
    bytes: Vec<u8>,
}

fn short(tag: u16, values: &[u16]) -> OutEntry {
    OutEntry {
        tag,
        ty: 3,
        count: values.len() as u32,
        bytes: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
    }
}

fn long(tag: u16, values: &[u32]) -> OutEntry {
    OutEntry {
        tag,
        ty: 4,
        count: values.len() as u32,
        bytes: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
    }
}

fn rational(tag: u16, v: f64) -> OutEntry {
    let den = 10_000u32;
    let num = (v * f64::from(den)).round().clamp(1.0, f64::from(u32::MAX)) as u32;
    // Simplify when the value is a whole number.
    let (num, den) = if num.is_multiple_of(den) { (num / den, 1) } else { (num, den) };
    let mut bytes = num.to_le_bytes().to_vec();
    bytes.extend_from_slice(&den.to_le_bytes());
    OutEntry {
        tag,
        ty: 5,
        count: 1,
        bytes,
    }
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::InvalidInput(msg.into())
}

/// Compresses one strip.
fn compress_strip(data: &[u8], row_bytes: usize, samples: usize, compression: WriteCompression, use_predictor: bool) -> Vec<u8> {
    let predicted;
    let data = if use_predictor {
        let mut v = data.to_vec();
        predictor::apply_horizontal_8(&mut v, row_bytes, samples);
        predicted = v;
        &predicted[..]
    } else {
        data
    };
    match compression {
        WriteCompression::None => data.to_vec(),
        WriteCompression::PackBits => {
            let mut out = Vec::with_capacity(data.len() + data.len() / 64 + 8);
            for row in data.chunks(row_bytes.max(1)) {
                packbits::encode_into(row, &mut out);
            }
            out
        }
        WriteCompression::Lzw => lzw::encode(data),
        WriteCompression::Deflate(level) => tools_flate::zlib_compress(data, level.min(9)),
        // Only reached for non-bilevel pages.
        WriteCompression::Group4 => tools_flate::zlib_compress(data, 6),
    }
}

/// Writes pages as one TIFF file (little-endian, classic TIFF).
///
/// Bilevel pages are written as 1-bit WhiteIsZero; Group 4 compresses only
/// bilevel pages. Strips hold about 64 KB of uncompressed data.
pub fn write_tiff(pages: &[PageToWrite<'_>], options: &WriteOptions) -> Result<Vec<u8>> {
    if pages.is_empty() {
        return Err(invalid("there are no pages to write"));
    }
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    // Where the offset of the next IFD must be patched in.
    let mut link_at = 4usize;
    let n_pages = pages.len();
    for (index, page) in pages.iter().enumerate() {
        let (w, h) = (page.width as usize, page.height as usize);
        if w == 0 || h == 0 {
            return Err(invalid("a page has a width or height of zero"));
        }
        let (samples, bits, row_bytes, photometric): (usize, u16, usize, u16) = match page.pixels {
            PixelData::Rgba8(_) => (4, 8, w * 4, 2),
            PixelData::Rgb8(_) => (3, 8, w * 3, 2),
            PixelData::Gray8(_) => (1, 8, w, 1),
            PixelData::Bilevel(_) => (1, 1, w.div_ceil(8), 0),
        };
        let pixels = match page.pixels {
            PixelData::Rgba8(d) | PixelData::Rgb8(d) | PixelData::Gray8(d) | PixelData::Bilevel(d) => d,
        };
        let need = row_bytes.checked_mul(h).ok_or_else(|| invalid("the page is too large"))?;
        if pixels.len() < need {
            return Err(invalid(format!(
                "page {} needs {need} bytes of pixels but has {}",
                index + 1,
                pixels.len()
            )));
        }
        let pixels = &pixels[..need];
        let bilevel = bits == 1;
        let g4 = bilevel && options.compression == WriteCompression::Group4;
        let compression = match options.compression {
            WriteCompression::Group4 if !bilevel => WriteCompression::Deflate(6),
            c => c,
        };
        let comp_code: u16 = if g4 {
            4
        } else {
            match compression {
                WriteCompression::None => 1,
                WriteCompression::PackBits => 32773,
                WriteCompression::Lzw => 5,
                WriteCompression::Deflate(_) | WriteCompression::Group4 => 8,
            }
        };
        let use_predictor = options.predictor && !bilevel && matches!(compression, WriteCompression::Lzw | WriteCompression::Deflate(_));

        let rows_per_strip = (STRIP_BYTES / row_bytes).clamp(1, h);
        let mut offsets = Vec::new();
        let mut counts = Vec::new();
        for strip in pixels.chunks(rows_per_strip * row_bytes) {
            let rows = strip.len() / row_bytes;
            let encoded = if g4 {
                let img = Bilevel {
                    width: page.width,
                    height: rows as u32,
                    row_bytes,
                    data: strip.to_vec(),
                    black_is_1: true,
                };
                encode_g4(&img)
            } else {
                compress_strip(strip, row_bytes, samples, compression, use_predictor)
            };
            offsets.push(u32::try_from(out.len()).map_err(|_| Error::LimitExceeded("file size over 4 GB"))?);
            counts.push(encoded.len() as u32);
            out.extend_from_slice(&encoded);
        }
        if out.len() % 2 == 1 {
            out.push(0);
        }

        let mut entries = vec![
            long(tags::NEW_SUBFILE_TYPE, &[if n_pages > 1 { 2 } else { 0 }]),
            long(tags::IMAGE_WIDTH, &[page.width]),
            long(tags::IMAGE_LENGTH, &[page.height]),
            short(tags::BITS_PER_SAMPLE, &vec![bits; samples]),
            short(tags::COMPRESSION, &[comp_code]),
            short(tags::PHOTOMETRIC_INTERPRETATION, &[photometric]),
            long(tags::STRIP_OFFSETS, &offsets),
            short(tags::SAMPLES_PER_PIXEL, &[samples as u16]),
            long(tags::ROWS_PER_STRIP, &[rows_per_strip as u32]),
            long(tags::STRIP_BYTE_COUNTS, &counts),
            short(tags::PLANAR_CONFIGURATION, &[1]),
        ];
        if let Some(res) = page.resolution {
            entries.push(rational(tags::X_RESOLUTION, res.x));
            entries.push(rational(tags::Y_RESOLUTION, res.y));
            let unit = match res.unit {
                ResolutionUnit::None => 1,
                ResolutionUnit::Inch => 2,
                ResolutionUnit::Centimeter => 3,
            };
            entries.push(short(tags::RESOLUTION_UNIT, &[unit]));
        }
        if g4 {
            entries.push(long(tags::T6_OPTIONS, &[0]));
        }
        if n_pages > 1 {
            entries.push(short(297, &[index as u16, n_pages.min(usize::from(u16::MAX)) as u16]));
        }
        if use_predictor {
            entries.push(short(tags::PREDICTOR, &[2]));
        }
        if samples == 4 {
            entries.push(short(tags::EXTRA_SAMPLES, &[2]));
        }
        entries.sort_by_key(|e| e.tag);

        // The IFD, then the values that do not fit in an entry.
        let ifd_at = out.len();
        let table_len = 2 + entries.len() * 12 + 4;
        let mut extra_at = ifd_at + table_len;
        let mut table = Vec::with_capacity(table_len);
        let mut extra = Vec::new();
        table.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for e in &entries {
            table.extend_from_slice(&e.tag.to_le_bytes());
            table.extend_from_slice(&e.ty.to_le_bytes());
            table.extend_from_slice(&e.count.to_le_bytes());
            if e.bytes.len() <= 4 {
                let mut v = e.bytes.clone();
                v.resize(4, 0);
                table.extend_from_slice(&v);
            } else {
                let at = u32::try_from(extra_at).map_err(|_| Error::LimitExceeded("file size over 4 GB"))?;
                table.extend_from_slice(&at.to_le_bytes());
                extra.extend_from_slice(&e.bytes);
                if extra.len() % 2 == 1 {
                    extra.push(0);
                }
                extra_at = ifd_at + table_len + extra.len();
            }
        }
        let next_link = ifd_at + 2 + entries.len() * 12;
        table.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&table);
        out.extend_from_slice(&extra);
        let ifd_off = u32::try_from(ifd_at).map_err(|_| Error::LimitExceeded("file size over 4 GB"))?;
        out[link_at..link_at + 4].copy_from_slice(&ifd_off.to_le_bytes());
        link_at = next_link;
    }
    if u32::try_from(out.len()).is_err() {
        return Err(Error::LimitExceeded("file size over 4 GB"));
    }
    Ok(out)
}
