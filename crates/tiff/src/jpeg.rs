//! JPEG-compressed pages (compression 7, TIFF Technical Note 2), decoded with
//! the workspace's `tools-jpeg` crate.
//!
//! Each strip or tile is a JPEG stream of its own. When the page has a
//! JPEGTables tag, the strips are abbreviated streams (no quantisation or
//! Huffman tables) and the tables come from that tag: the two are joined into
//! one stream (the tables without their EOI, then the strip without its SOI)
//! before decoding.

use crate::decode::{interleave, RawImage};
use crate::error::{corrupt, unsupported, Error, Result};
use crate::page::{Layout, PageInfo, Photometric, SampleFormat};
use crate::Limits;

/// How the JPEG decoder should treat the colour components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ColorRule {
    /// `tools_jpeg::DecodeOptions::color_transform`.
    transform: Option<bool>,
    /// Turn CMYK that the JPEG stores in Adobe's inverted form back into
    /// TIFF's convention (0 = no ink).
    uninvert_cmyk: bool,
}

/// The colour rule for compression 7: the TIFF's photometric interpretation
/// says what the components are, whatever markers the JPEG carries.
fn color_rule(info: &PageInfo, comps: usize) -> ColorRule {
    match (info.photometric, comps) {
        (Photometric::YCbCr, 3) => ColorRule {
            transform: Some(true),
            uninvert_cmyk: false,
        },
        // CMYK, or YCCK when an Adobe marker says so; both come back from
        // the JPEG decoder inverted when the marker is there.
        (Photometric::Separated, 4) => ColorRule {
            transform: None,
            uninvert_cmyk: true,
        },
        _ => ColorRule {
            transform: Some(false),
            uninvert_cmyk: false,
        },
    }
}

/// Builds a JPEG stream from the tables of tag 347 and one strip or tile.
fn join_tables(tables: &[u8], chunk: &[u8], out: &mut Vec<u8>) -> Result<()> {
    if tables.get(..2) != Some(&[0xFF, 0xD8]) {
        return Err(corrupt("the JPEG tables (tag 347) do not start with a JPEG start-of-image marker"));
    }
    let tables = match tables.len().checked_sub(2) {
        Some(n) if tables[n..] == [0xFF, 0xD9] => &tables[..n],
        _ => tables,
    };
    let body = match chunk.get(..2) {
        Some([0xFF, 0xD8]) => &chunk[2..],
        _ => return Err(corrupt("a JPEG strip or tile does not start with a JPEG start-of-image marker")),
    };
    out.clear();
    out.extend_from_slice(tables);
    out.extend_from_slice(body);
    Ok(())
}

/// A decoded strip, tile or whole image: `width * height * comps` bytes.
struct Decoded {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Decodes one JPEG stream whose frame may be at most `max_w` x `max_h`
/// pixels and must have `comps` channels once decoded.
fn decode_stream(stream: &[u8], rule: ColorRule, comps: usize, max_w: u32, max_h: u32, limits: &Limits) -> Result<Decoded> {
    let jpeg_err = |e: tools_jpeg::Error| match e {
        tools_jpeg::Error::Unsupported(m) => unsupported(format!("JPEG data that uses {m}")),
        e => corrupt(format!("a JPEG strip or tile cannot be read ({e})")),
    };
    let header = tools_jpeg::read_header(stream).map_err(jpeg_err)?;
    // The JPEG decoder would draw a strip without tables as flat grey; a
    // missing JPEGTables tag deserves a clear error instead.
    if let Ok(layout) = tools_jpeg::meta::segments(stream) {
        let has = |m: u8| layout.segments.iter().any(|s| s.marker == m);
        if !has(0xDB) || !has(0xC4) {
            return Err(corrupt(
                "a JPEG strip or tile has no quantisation or Huffman tables (the JPEGTables tag may be missing)",
            ));
        }
    }
    if header.width > max_w || header.height > max_h {
        return Err(corrupt(format!(
            "a JPEG strip or tile is {} by {} pixels, larger than the {max_w} by {max_h} the page allows",
            header.width, header.height
        )));
    }
    let pixels = u64::from(header.width) * u64::from(header.height);
    if pixels > limits.max_pixels {
        return Err(Error::LimitExceeded("JPEG strip or tile size"));
    }
    if pixels.saturating_mul(4) > limits.max_bytes as u64 {
        return Err(Error::LimitExceeded("JPEG strip or tile size"));
    }
    let opts = tools_jpeg::DecodeOptions {
        max_pixels: pixels,
        strict: false,
        color_transform: rule.transform,
    };
    let img = tools_jpeg::decode_with(stream, &opts).map_err(jpeg_err)?;
    if img.components() != comps {
        return Err(corrupt(format!(
            "a JPEG strip or tile has {} colour components where the page needs {comps}",
            img.components()
        )));
    }
    let inverted = rule.uninvert_cmyk && img.cmyk_inverted();
    let mut pixels = img.pixels;
    if inverted {
        for v in &mut pixels {
            *v = 255 - *v;
        }
    }
    Ok(Decoded {
        width: img.width,
        height: img.height,
        pixels,
    })
}

/// Copies a decoded chunk to (x0, y0) of a plane `width` x `height` pixels
/// with `comps` bytes per pixel, cropping at the edges of the chunk
/// (`cw` x `ch`) and of the plane.
#[allow(clippy::too_many_arguments)]
fn place(plane: &mut [u8], width: u32, height: u32, comps: usize, d: &Decoded, cw: u32, ch: u32, x0: u32, y0: u32) {
    if x0 >= width || y0 >= height {
        return;
    }
    let ncols = d.width.min(cw).min(width - x0) as usize;
    let nrows = d.height.min(ch).min(height - y0) as usize;
    let src_row = d.width as usize * comps;
    let dst_row = width as usize * comps;
    let n = ncols * comps;
    for r in 0..nrows {
        let s = r * src_row;
        let o = (y0 as usize + r) * dst_row + x0 as usize * comps;
        if let (Some(src), Some(dst)) = (d.pixels.get(s..s + n), plane.get_mut(o..o + n)) {
            dst.copy_from_slice(src);
        }
    }
}

/// Checks what every JPEG page needs and returns (planes, components per
/// chunk).
fn check(info: &PageInfo) -> Result<(usize, usize)> {
    let spp = usize::from(info.samples_per_pixel);
    if info.bits_per_sample != 8 || info.sample_format != SampleFormat::Uint {
        return Err(unsupported(format!(
            "JPEG-compressed images with {}-bit samples",
            info.bits_per_sample
        )));
    }
    if info.planar {
        if info.photometric == Photometric::YCbCr && info.ycbcr_subsampling != (1, 1) {
            return Err(unsupported(
                "JPEG-compressed YCbCr images stored in separate planes with chroma subsampling",
            ));
        }
        return Ok((spp, 1));
    }
    if !matches!(spp, 1 | 3 | 4) {
        return Err(unsupported(format!("JPEG-compressed images with {spp} samples per pixel")));
    }
    Ok((1, spp))
}

/// The most bytes handed to the JPEG decoder for one page. Strips that
/// overlap, or tables repeated for every strip, could otherwise make a small
/// file take very long to decode.
fn input_budget(file_len: usize) -> usize {
    file_len.saturating_mul(8).saturating_add(64 << 20)
}

/// The decoded page: `width * height * samples_per_pixel` bytes, chunky.
pub(crate) fn decode_page(data: &[u8], info: &PageInfo, limits: &Limits) -> Result<RawImage> {
    let (planes, comps) = check(info)?;
    let (width, height) = (info.width, info.height);
    let plane_size = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(comps))
        .ok_or(Error::LimitExceeded("decoded size"))?;
    let total = plane_size.checked_mul(planes).ok_or(Error::LimitExceeded("decoded size"))?;
    if total > limits.max_bytes {
        return Err(Error::LimitExceeded("decoded size"));
    }
    let rule = color_rule(info, comps);
    let tables = info.jpeg_tables.as_deref();
    let (cw, ch, across, down) = match info.layout {
        Layout::Strips { rows_per_strip } => (width, rows_per_strip, 1u32, height.div_ceil(rows_per_strip)),
        Layout::Tiles { width: tw, height: th } => (tw, th, width.div_ceil(tw), height.div_ceil(th)),
    };
    let mut budget = input_budget(data.len());
    let mut buf = vec![0u8; total];
    let mut joined = Vec::new();
    let mut index = 0usize;
    for p in 0..planes {
        let plane = &mut buf[p * plane_size..(p + 1) * plane_size];
        for cy in 0..down {
            for cx in 0..across {
                let (off, count) = info.chunks.get(index).copied().unwrap_or((0, 0));
                index += 1;
                if count == 0 {
                    continue;
                }
                if off >= data.len() as u64 {
                    return Err(Error::Truncated("image data"));
                }
                let end = off.saturating_add(count).min(data.len() as u64) as usize;
                let raw = &data[off as usize..end];
                let stream = match tables {
                    Some(t) => {
                        join_tables(t, raw, &mut joined)?;
                        &joined[..]
                    }
                    None => raw,
                };
                budget = budget
                    .checked_sub(stream.len())
                    .ok_or(Error::LimitExceeded("JPEG data read for one page"))?;
                let d = decode_stream(stream, rule, comps, cw, ch, limits)?;
                place(plane, width, height, comps, &d, cw, ch, cx * cw, cy * ch);
            }
        }
    }
    let spp = info.samples_per_pixel;
    let data = if planes > 1 {
        interleave(&buf, planes, width as usize, usize::from(spp) * width as usize, width, height, 8)
    } else {
        buf
    };
    // Chunky YCbCr comes back from the JPEG decoder as RGB.
    let converted = rule.transform == Some(true);
    Ok(RawImage {
        width,
        height,
        bits_per_sample: 8,
        samples_per_pixel: spp,
        sample_format: SampleFormat::Uint,
        photometric: if converted { Photometric::Rgb } else { info.photometric },
        extra_samples: info.extra_samples.clone(),
        color_map: info.color_map.clone(),
        ycbcr_coefficients: info.ycbcr_coefficients,
        reference_black_white: if converted { None } else { info.reference_black_white },
        orientation: info.orientation,
        row_bytes: usize::from(spp) * width as usize,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_tables_and_strip() {
        let mut out = Vec::new();
        join_tables(&[0xFF, 0xD8, 0xFF, 0xDB, 0xFF, 0xD9], &[0xFF, 0xD8, 0xFF, 0xC0, 1], &mut out).unwrap();
        assert_eq!(out, [0xFF, 0xD8, 0xFF, 0xDB, 0xFF, 0xC0, 1]);
        // Tables without an EOI are used as they are.
        join_tables(&[0xFF, 0xD8, 0xFF, 0xDB], &[0xFF, 0xD8, 7], &mut out).unwrap();
        assert_eq!(out, [0xFF, 0xD8, 0xFF, 0xDB, 7]);
        assert!(join_tables(&[0xFF, 0xD9], &[0xFF, 0xD8], &mut out).is_err());
        assert!(join_tables(&[0xFF, 0xD8], &[0xFF], &mut out).is_err());
        assert!(join_tables(&[0xFF, 0xD8], &[], &mut out).is_err());
    }
}
