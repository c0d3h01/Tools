//! Turns a page's strips or tiles into one buffer of samples.

use crate::ccitt::{self, CcittParams};
use crate::error::{corrupt, unsupported, Error, Result};
use crate::page::{row_bytes, Compression, ExtraSample, Layout, PageInfo, Photometric, SampleFormat};
use crate::{jpeg, lzw, packbits, predictor, Limits};

/// A decoded page in the crate's canonical layout: chunky (interleaved)
/// samples, each row padded to a whole byte, multi-byte samples big-endian,
/// sub-byte samples packed most significant bit first. Subsampled YCbCr is
/// expanded to one Y, Cb, Cr triple per pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct RawImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bits per sample.
    pub bits_per_sample: u16,
    /// Samples per pixel, extra samples included.
    pub samples_per_pixel: u16,
    /// How the sample bits are interpreted.
    pub sample_format: SampleFormat,
    /// Colour interpretation.
    pub photometric: Photometric,
    /// Meanings of the extra samples.
    pub extra_samples: Vec<ExtraSample>,
    /// Palette for [`Photometric::Palette`] (reds, greens, blues).
    pub color_map: Option<Vec<u16>>,
    /// YCbCr luma coefficients.
    pub ycbcr_coefficients: [f64; 3],
    /// ReferenceBlackWhite, if the file has it.
    pub reference_black_white: Option<[f64; 6]>,
    /// Orientation tag value (1–8).
    pub orientation: u16,
    /// Bytes per row.
    pub row_bytes: usize,
    /// The samples, `row_bytes * height` bytes.
    pub data: Vec<u8>,
}

/// Bits reversed in a byte (for fill order 2).
fn reverse_bits(b: u8) -> u8 {
    b.reverse_bits()
}

/// Reads `n` (at most 57) bits starting at bit `off`, MSB first.
fn get_bits(buf: &[u8], off: usize, n: u32) -> u64 {
    let mut v = 0u64;
    let first = off / 8;
    let shift = (off % 8) as u32;
    let total = shift + n;
    let bytes = total.div_ceil(8) as usize;
    for i in 0..bytes {
        v = (v << 8) | u64::from(buf.get(first + i).copied().unwrap_or(0));
    }
    let extra = bytes as u32 * 8 - total;
    (v >> extra) & ((1u64 << n) - 1)
}

/// Writes the low `n` (at most 57) bits of `v` at bit `off`, MSB first.
fn set_bits(buf: &mut [u8], off: usize, n: u32, v: u64) {
    for i in 0..n as usize {
        let bit = (v >> (n as usize - 1 - i)) & 1;
        let p = off + i;
        if let Some(b) = buf.get_mut(p / 8) {
            let mask = 0x80u8 >> (p % 8);
            if bit == 1 {
                *b |= mask;
            } else {
                *b &= !mask;
            }
        }
    }
}

/// Copies `nbits` bits from `src` (from bit 0) to `dst` at bit `dst_off`.
fn copy_bits(src: &[u8], dst: &mut [u8], dst_off: usize, nbits: usize) {
    let mut done = 0;
    while done < nbits {
        let n = (nbits - done).min(32) as u32;
        let v = get_bits(src, done, n);
        set_bits(dst, dst_off + done, n, v);
        done += n as usize;
    }
}

/// Where the decoded chunk goes.
struct Target<'a> {
    buf: &'a mut [u8],
    row_bytes: usize,
    width: u32,
    height: u32,
    /// Bits per pixel in this buffer.
    bpp: usize,
}

impl Target<'_> {
    /// Copies a chunk of `cw` x `rows` pixels whose rows are `src_row_bytes`
    /// long to (x0, y0), cropping at the right and bottom edges.
    fn put(&mut self, src: &[u8], src_row_bytes: usize, cw: u32, rows: u32, x0: u32, y0: u32) {
        if x0 >= self.width || y0 >= self.height {
            return;
        }
        let ncols = cw.min(self.width - x0) as usize;
        let nrows = rows.min(self.height - y0) as usize;
        let bit_off = x0 as usize * self.bpp;
        let nbits = ncols * self.bpp;
        let at_right = x0 as usize + ncols == self.width as usize;
        let aligned = bit_off.is_multiple_of(8) && (nbits.is_multiple_of(8) || at_right);
        for r in 0..nrows {
            let Some(s) = src.get(r * src_row_bytes..) else {
                break;
            };
            let d_start = (y0 as usize + r) * self.row_bytes;
            let Some(d) = self.buf.get_mut(d_start..d_start + self.row_bytes) else {
                break;
            };
            if aligned {
                let n = nbits.div_ceil(8).min(s.len()).min(d.len() - bit_off / 8);
                d[bit_off / 8..bit_off / 8 + n].copy_from_slice(&s[..n]);
            } else {
                copy_bits(s, d, bit_off, nbits);
            }
        }
    }
}

/// Decompresses one strip or tile to exactly `expected` bytes (zero-padded
/// when the data is short). `cw` x `rows` is the chunk size in pixels.
fn decompress(raw: &[u8], info: &PageInfo, expected: usize, cap: usize, cw: u32, rows: u32) -> Result<Vec<u8>> {
    let reversed: Vec<u8>;
    let bit_level = matches!(
        info.compression,
        Compression::None | Compression::CcittRle | Compression::CcittT4 | Compression::CcittT6
    );
    let raw = if info.fill_order == 2 && bit_level {
        reversed = raw.iter().map(|&b| reverse_bits(b)).collect();
        &reversed[..]
    } else {
        raw
    };
    let mut out = match info.compression {
        Compression::None => raw[..raw.len().min(expected)].to_vec(),
        Compression::PackBits => packbits::decode(raw, expected),
        Compression::Lzw => lzw::decode_tiff(raw, expected),
        Compression::Deflate => {
            let opts = tools_flate::InflateOptions {
                max_output: Some(cap.max(expected)),
                lenient: true,
            };
            tools_flate::zlib_decompress_with(raw, opts).map_err(|e| corrupt(format!("the compressed image data is damaged ({e})")))?
        }
        Compression::CcittRle | Compression::CcittT4 | Compression::CcittT6 => {
            if info.bits_per_sample != 1 || (info.samples_per_pixel != 1 && !info.planar) {
                return Err(corrupt("fax-compressed images must have one 1-bit sample per pixel"));
            }
            let mut params = CcittParams {
                columns: cw,
                rows,
                black_is_1: true,
                damaged_rows_before_error: u32::MAX,
                lenient: true,
                max_output_bytes: expected.max(1),
                ..CcittParams::default()
            };
            match info.compression {
                Compression::CcittRle => {
                    params.k = 0;
                    params.encoded_byte_align = true;
                }
                Compression::CcittT4 => {
                    params.k = if info.t4_options & 1 != 0 { 1 } else { 0 };
                    params.end_of_line = true;
                    params.encoded_byte_align = info.t4_options & 4 != 0;
                }
                _ => params.k = -1,
            }
            ccitt::decode(raw, &params)?.data
        }
        // Handled by the `jpeg` module before any chunk is decompressed.
        Compression::OldJpeg | Compression::Jpeg => {
            return Err(unsupported("JPEG data in this layout"));
        }
        Compression::Other(c) => {
            let name = match c {
                34925 => "LZMA",
                50000 => "Zstandard",
                50001 => "WebP",
                34661 | 34676 => "JBIG",
                32809 => "ThunderScan",
                32766 => "NeXT",
                _ => "an unknown scheme",
            };
            return Err(unsupported(format!("compression {c} ({name})")));
        }
    };
    out.resize(expected, 0);
    Ok(out)
}

/// Swaps multi-byte samples from little-endian to big-endian.
fn swap_samples(buf: &mut [u8], bytes: usize) {
    if bytes > 1 {
        for s in buf.chunks_exact_mut(bytes) {
            s.reverse();
        }
    }
}

fn check_supported(info: &PageInfo) -> Result<()> {
    let bps = info.bits_per_sample;
    match info.sample_format {
        SampleFormat::Float if !matches!(bps, 16 | 24 | 32 | 64) => {
            return Err(unsupported(format!("{bps}-bit floating-point samples")));
        }
        SampleFormat::Uint | SampleFormat::Int if bps > 32 => {
            return Err(unsupported(format!("{bps}-bit integer samples")));
        }
        _ => {}
    }
    match info.predictor {
        1 => {}
        2 if matches!(bps, 8 | 16 | 32 | 64) => {}
        3 if info.sample_format == SampleFormat::Float => {}
        p => {
            return Err(unsupported(format!("predictor {p} with {bps}-bit samples")));
        }
    }
    Ok(())
}

/// Decodes a page into a [`RawImage`].
pub(crate) fn decode_page(data: &[u8], little_endian: bool, info: &PageInfo, limits: &Limits) -> Result<RawImage> {
    match info.compression {
        Compression::Jpeg => return jpeg::decode_page(data, info, limits),
        Compression::OldJpeg => return jpeg::decode_old_page(data, info, limits),
        _ => {}
    }
    check_supported(info)?;
    let width = info.width;
    let height = info.height;
    let spp = u32::from(info.samples_per_pixel);
    let bps = info.bits_per_sample;
    let (sh, sv) = info.ycbcr_subsampling;
    let subsampled = info.photometric == Photometric::YCbCr && (sh, sv) != (1, 1);
    if subsampled {
        if !matches!(sh, 1 | 2 | 4) || !matches!(sv, 1 | 2 | 4) {
            return Err(corrupt(format!("YCbCr subsampling {sh}x{sv} is not valid")));
        }
        if bps != 8 || spp != 3 || info.planar {
            return Err(unsupported("subsampled YCbCr other than 8-bit chunky with three samples"));
        }
        if info.predictor != 1 {
            return Err(unsupported("a predictor with subsampled YCbCr"));
        }
    }
    let plane_spp = if info.planar { 1 } else { spp };
    let planes = if info.planar { spp as usize } else { 1 };
    let (cw, ch, across, down) = match info.layout {
        Layout::Strips { rows_per_strip } => (width, rows_per_strip, 1u32, height.div_ceil(rows_per_strip)),
        Layout::Tiles { width: tw, height: th } => (tw, th, width.div_ceil(tw), height.div_ceil(th)),
    };
    let plane_row = row_bytes(width, plane_spp, bps)?;
    let plane_size = plane_row.checked_mul(height as usize).ok_or(Error::LimitExceeded("decoded size"))?;
    let total = plane_size.checked_mul(planes).ok_or(Error::LimitExceeded("decoded size"))?;
    if total > limits.max_bytes {
        return Err(Error::LimitExceeded("decoded size"));
    }
    let mut buf = vec![0u8; total];
    let chunk_row = row_bytes(cw, plane_spp, bps)?;
    let sample_bytes = if bps.is_multiple_of(8) { usize::from(bps / 8) } else { 0 };
    let mut chunk_index = 0usize;
    for p in 0..planes {
        let plane = &mut buf[p * plane_size..(p + 1) * plane_size];
        let mut target = Target {
            buf: plane,
            row_bytes: plane_row,
            width,
            height,
            bpp: plane_spp as usize * usize::from(bps),
        };
        for cy in 0..down {
            for cx in 0..across {
                let (off, count) = info.chunks.get(chunk_index).copied().unwrap_or((0, 0));
                chunk_index += 1;
                let x0 = cx * cw;
                let y0 = cy * ch;
                let rows = match info.layout {
                    Layout::Strips { .. } => ch.min(height - y0),
                    Layout::Tiles { .. } => ch,
                };
                if count == 0 {
                    continue;
                }
                if off >= data.len() as u64 {
                    return Err(Error::Truncated("image data"));
                }
                let start = off as usize;
                let end = off.saturating_add(count).min(data.len() as u64) as usize;
                let raw = &data[start..end];
                if subsampled {
                    let bw = cw.div_ceil(u32::from(sh)) as usize;
                    let bh = rows.div_ceil(u32::from(sv)) as usize;
                    let unit = usize::from(sh) * usize::from(sv) + 2;
                    let expected = bw
                        .checked_mul(bh)
                        .and_then(|v| v.checked_mul(unit))
                        .ok_or(Error::LimitExceeded("strip size"))?;
                    if expected > limits.max_bytes {
                        return Err(Error::LimitExceeded("strip size"));
                    }
                    let full_rows = ch.div_ceil(u32::from(sv)) as usize;
                    let cap = bw.saturating_mul(full_rows).saturating_mul(unit);
                    let dec = decompress(raw, info, expected, cap, cw, rows)?;
                    expand_ycbcr(&dec, &mut target, (sh, sv), bw, bh, cw, rows, x0, y0);
                    continue;
                }
                let expected = chunk_row.checked_mul(rows as usize).ok_or(Error::LimitExceeded("strip size"))?;
                if expected > limits.max_bytes {
                    return Err(Error::LimitExceeded("strip size"));
                }
                let cap = chunk_row.saturating_mul(ch as usize);
                let mut dec = decompress(raw, info, expected, cap, cw, rows)?;
                if little_endian && sample_bytes > 1 && info.predictor != 3 {
                    swap_samples(&mut dec, sample_bytes);
                }
                match info.predictor {
                    2 => predictor::undo_horizontal(&mut dec, chunk_row, plane_spp as usize, bps)?,
                    3 => predictor::undo_float(&mut dec, chunk_row, plane_spp as usize, bps)?,
                    _ => {}
                }
                target.put(&dec, chunk_row, cw, rows, x0, y0);
            }
        }
    }
    let row_bytes_out = info.row_bytes()?;
    let data = if planes > 1 {
        interleave(&buf, planes, plane_row, row_bytes_out, width, height, bps)
    } else {
        buf
    };
    Ok(RawImage {
        width,
        height,
        bits_per_sample: bps,
        samples_per_pixel: info.samples_per_pixel,
        sample_format: info.sample_format,
        photometric: info.photometric,
        extra_samples: info.extra_samples.clone(),
        color_map: info.color_map.clone(),
        ycbcr_coefficients: info.ycbcr_coefficients,
        reference_black_white: info.reference_black_white,
        orientation: info.orientation,
        row_bytes: row_bytes_out,
        data,
    })
}

/// Expands one chunk of subsampled 8-bit YCbCr into full-resolution triples.
#[allow(clippy::too_many_arguments)]
fn expand_ycbcr(dec: &[u8], target: &mut Target<'_>, (sh, sv): (u16, u16), bw: usize, bh: usize, cw: u32, rows: u32, x0: u32, y0: u32) {
    let (sh, sv) = (usize::from(sh), usize::from(sv));
    let unit = sh * sv + 2;
    for by in 0..bh {
        for bx in 0..bw {
            let base = (by * bw + bx) * unit;
            let Some(block) = dec.get(base..base + unit) else {
                return;
            };
            let cb = block[sh * sv];
            let cr = block[sh * sv + 1];
            for dy in 0..sv {
                for dx in 0..sh {
                    let lx = bx * sh + dx;
                    let ly = by * sv + dy;
                    if lx >= cw as usize || ly >= rows as usize {
                        continue;
                    }
                    let x = x0 as usize + lx;
                    let y = y0 as usize + ly;
                    if x >= target.width as usize || y >= target.height as usize {
                        continue;
                    }
                    let i = y * target.row_bytes + x * 3;
                    if let Some(px) = target.buf.get_mut(i..i + 3) {
                        px.copy_from_slice(&[block[dy * sh + dx], cb, cr]);
                    }
                }
            }
        }
    }
}

/// Interleaves planes into chunky rows.
pub(crate) fn interleave(buf: &[u8], planes: usize, plane_row: usize, out_row: usize, width: u32, height: u32, bps: u16) -> Vec<u8> {
    let plane_size = plane_row * height as usize;
    let mut out = vec![0u8; out_row * height as usize];
    if bps.is_multiple_of(8) {
        let sb = usize::from(bps / 8);
        for y in 0..height as usize {
            let orow = &mut out[y * out_row..(y + 1) * out_row];
            for p in 0..planes {
                let prow = &buf[p * plane_size + y * plane_row..p * plane_size + (y + 1) * plane_row];
                for x in 0..width as usize {
                    let d = (x * planes + p) * sb;
                    orow[d..d + sb].copy_from_slice(&prow[x * sb..x * sb + sb]);
                }
            }
        }
    } else {
        let b = usize::from(bps);
        for y in 0..height as usize {
            for p in 0..planes {
                let prow = &buf[p * plane_size + y * plane_row..p * plane_size + (y + 1) * plane_row];
                let orow = &mut out[y * out_row..(y + 1) * out_row];
                for x in 0..width as usize {
                    let v = get_bits(prow, x * b, u32::from(bps));
                    set_bits(orow, (x * planes + p) * b, u32::from(bps), v);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_helpers() {
        let src = [0b1011_0011, 0b1100_0000];
        assert_eq!(get_bits(&src, 0, 3), 0b101);
        assert_eq!(get_bits(&src, 6, 4), 0b1111);
        let mut dst = [0u8; 2];
        copy_bits(&src, &mut dst, 3, 10);
        assert_eq!(dst, [0b0001_0110, 0b0111_1000]);
    }
}
