//! JPEG-compressed pages (compression 7, TIFF Technical Note 2, and the
//! common layouts of old-style compression 6), decoded with the workspace's
//! `tools-jpeg` crate.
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

/// The colour rule for old-style JPEG (compression 6). Writers often
/// labelled YCbCr data as RGB, so for RGB the JPEG's own markers decide.
fn old_color_rule(info: &PageInfo, comps: usize) -> ColorRule {
    match (info.photometric, comps) {
        (Photometric::Rgb, 3) => ColorRule {
            transform: None,
            uninvert_cmyk: false,
        },
        _ => color_rule(info, comps),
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

/// Turns a `tools-jpeg` error into one of this crate's.
fn jpeg_err(e: tools_jpeg::Error) -> Error {
    match e {
        tools_jpeg::Error::Unsupported(m) => unsupported(format!("JPEG data that uses {m}")),
        e => corrupt(format!("its JPEG data cannot be read ({e})")),
    }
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

/// The most bytes handed to the JPEG decoder for one page. Strips that
/// overlap, or tables repeated for every strip, could otherwise make a small
/// file take very long to decode.
fn input_budget(file_len: usize) -> usize {
    file_len.saturating_mul(8).saturating_add(64 << 20)
}

/// One page being decoded.
struct Page<'a> {
    data: &'a [u8],
    info: &'a PageInfo,
    limits: &'a Limits,
    rule: ColorRule,
    /// Planes (1, or samples per pixel for planar pages).
    planes: usize,
    /// Channels in each decoded strip or tile.
    comps: usize,
    /// Bytes left of [`input_budget`].
    budget: usize,
}

impl<'a> Page<'a> {
    fn new(data: &'a [u8], info: &'a PageInfo, limits: &'a Limits, rule: fn(&PageInfo, usize) -> ColorRule) -> Result<Self> {
        let spp = usize::from(info.samples_per_pixel);
        if info.bits_per_sample != 8 || info.sample_format != SampleFormat::Uint {
            return Err(unsupported(format!(
                "JPEG-compressed images with {}-bit samples",
                info.bits_per_sample
            )));
        }
        let (planes, comps) = if info.planar {
            if info.photometric == Photometric::YCbCr && info.ycbcr_subsampling != (1, 1) {
                return Err(unsupported(
                    "JPEG-compressed YCbCr images stored in separate planes with chroma subsampling",
                ));
            }
            (spp, 1)
        } else if matches!(spp, 1 | 3 | 4) {
            (1, spp)
        } else {
            return Err(unsupported(format!("JPEG-compressed images with {spp} samples per pixel")));
        };
        Ok(Page {
            data,
            info,
            limits,
            rule: rule(info, comps),
            planes,
            comps,
            budget: input_budget(data.len()),
        })
    }

    /// Bytes in one plane of the output.
    fn plane_size(&self) -> Result<usize> {
        let size = (self.info.width as usize)
            .checked_mul(self.info.height as usize)
            .and_then(|v| v.checked_mul(self.comps))
            .ok_or(Error::LimitExceeded("decoded size"))?;
        match size.checked_mul(self.planes) {
            Some(total) if total <= self.limits.max_bytes => Ok(size),
            _ => Err(Error::LimitExceeded("decoded size")),
        }
    }

    /// The stored bytes at `off`, at most `count` of them, cut at the end of
    /// the file.
    fn bytes(&self, off: u64, count: u64) -> Result<&'a [u8]> {
        if off >= self.data.len() as u64 {
            return Err(Error::Truncated("image data"));
        }
        let end = off.saturating_add(count).min(self.data.len() as u64) as usize;
        Ok(&self.data[off as usize..end])
    }

    /// Decodes one JPEG stream whose frame may be at most `max_w` x `max_h`
    /// pixels. `strict` turns any damage the JPEG decoder works around into
    /// an error.
    fn decode(&mut self, stream: &[u8], max_w: u32, max_h: u32, strict: bool) -> Result<Decoded> {
        self.budget = self
            .budget
            .checked_sub(stream.len())
            .ok_or(Error::LimitExceeded("JPEG data read for one page"))?;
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
        if pixels > self.limits.max_pixels || pixels.saturating_mul(4) > self.limits.max_bytes as u64 {
            return Err(Error::LimitExceeded("JPEG strip or tile size"));
        }
        let opts = tools_jpeg::DecodeOptions {
            max_pixels: pixels,
            strict,
            color_transform: self.rule.transform,
        };
        let img = tools_jpeg::decode_with(stream, &opts).map_err(jpeg_err)?;
        if img.components() != self.comps {
            return Err(corrupt(format!(
                "a JPEG strip or tile has {} colour components where the page needs {}",
                img.components(),
                self.comps
            )));
        }
        let inverted = self.rule.uninvert_cmyk && img.cmyk_inverted();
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

    /// Decodes every strip or tile as a JPEG stream of its own, joined with
    /// `tables` when given.
    fn decode_chunks(&mut self, tables: Option<&[u8]>) -> Result<Vec<u8>> {
        let (width, height) = (self.info.width, self.info.height);
        let plane_size = self.plane_size()?;
        let (cw, ch, across, down) = match self.info.layout {
            Layout::Strips { rows_per_strip } => (width, rows_per_strip, 1u32, height.div_ceil(rows_per_strip)),
            Layout::Tiles { width: tw, height: th } => (tw, th, width.div_ceil(tw), height.div_ceil(th)),
        };
        let mut buf = vec![0u8; plane_size * self.planes];
        let mut joined = Vec::new();
        let mut index = 0usize;
        for p in 0..self.planes {
            for cy in 0..down {
                for cx in 0..across {
                    let (off, count) = self.info.chunks.get(index).copied().unwrap_or((0, 0));
                    index += 1;
                    if count == 0 {
                        continue;
                    }
                    let raw = self.bytes(off, count)?;
                    let stream = match tables {
                        Some(t) => {
                            join_tables(t, raw, &mut joined)?;
                            &joined[..]
                        }
                        None => raw,
                    };
                    let d = self.decode(stream, cw, ch, false)?;
                    let plane = &mut buf[p * plane_size..(p + 1) * plane_size];
                    place(plane, width, height, self.comps, &d, cw, ch, cx * cw, cy * ch);
                }
            }
        }
        Ok(buf)
    }

    /// Places one image decoded for the whole page (cropped or padded with
    /// zeros to the page size).
    fn whole(&self, d: &Decoded) -> Result<RawImage> {
        let (width, height) = (self.info.width, self.info.height);
        let mut buf = vec![0u8; self.plane_size()?];
        place(&mut buf, width, height, self.comps, d, width, height, 0, 0);
        Ok(self.finish(buf))
    }

    /// Wraps the decoded samples as a [`RawImage`].
    fn finish(&self, buf: Vec<u8>) -> RawImage {
        let info = self.info;
        let (width, height) = (info.width, info.height);
        let spp = info.samples_per_pixel;
        let row_bytes = usize::from(spp) * width as usize;
        let data = if self.planes > 1 {
            interleave(&buf, self.planes, width as usize, row_bytes, width, height, 8)
        } else {
            buf
        };
        // Chunky YCbCr comes back from the JPEG decoder as RGB.
        let converted = self.planes == 1 && info.photometric == Photometric::YCbCr;
        RawImage {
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
            row_bytes,
            data,
        }
    }
}

/// Decodes a compression 7 page.
pub(crate) fn decode_page(data: &[u8], info: &PageInfo, limits: &Limits) -> Result<RawImage> {
    let mut page = Page::new(data, info, limits, color_rule)?;
    let buf = page.decode_chunks(info.jpeg_tables.as_deref())?;
    Ok(page.finish(buf))
}

/// True when the bytes start with a JPEG start-of-image marker.
fn is_soi(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8])
}

/// Decodes an old-style JPEG page (compression 6) in its common layouts:
///
/// - JPEGInterchangeFormat (tag 513) points at a complete JPEG stream for
///   the whole image (the strips, if any, point into it);
/// - JPEGInterchangeFormat points at the headers only and the strips hold
///   the rest of the stream;
/// - every strip or tile is a complete JPEG stream.
///
/// Files that keep their tables in the JPEGQTables, JPEGDCTables and
/// JPEGACTables tags and only raw scan data in the strips are not decoded.
pub(crate) fn decode_old_page(data: &[u8], info: &PageInfo, limits: &Limits) -> Result<RawImage> {
    let mut page = Page::new(data, info, limits, old_color_rule)?;
    if page.planes > 1 {
        return Err(unsupported("old-style JPEG images stored in separate planes"));
    }
    let chunks: Vec<&[u8]> = info
        .chunks
        .iter()
        .filter(|c| c.1 > 0)
        .filter_map(|&(off, count)| page.bytes(off, count).ok())
        .collect();
    let mut failure = None;
    if let Some((off, len)) = info.jpeg_interchange {
        let jif = page.bytes(off, len)?;
        // Strips that lie inside the interchange stream are part of it.
        let inside = info
            .chunks
            .iter()
            .all(|&(o, c)| c == 0 || (o >= off && o.saturating_add(c) <= off.saturating_add(len)));
        let mut joined = Vec::new();
        if !inside {
            let head = match jif.len().checked_sub(2) {
                Some(n) if jif[n..] == [0xFF, 0xD9] => &jif[..n],
                _ => jif,
            };
            joined.extend_from_slice(head);
            for c in &chunks {
                joined.extend_from_slice(c);
            }
        }
        // Try the layouts strictly first, so that headers alone don't pass
        // for a (grey) image; then take the likelier one leniently.
        let candidates: &[&[u8]] = if inside { &[jif] } else { &[jif, &joined] };
        for (i, stream) in candidates.iter().enumerate() {
            let last = i + 1 == candidates.len();
            match page.decode(stream, u32::MAX, u32::MAX, true) {
                Ok(d) => return page.whole(&d),
                Err(e @ Error::LimitExceeded(_)) => return Err(e),
                Err(_) if last => failure = Some(stream.to_vec()),
                Err(_) => {}
            }
        }
    }
    if !chunks.is_empty() && chunks.iter().all(|c| is_soi(c)) {
        let buf = page.decode_chunks(None)?;
        return Ok(page.finish(buf));
    }
    match failure {
        Some(stream) => {
            let d = page.decode(&stream, u32::MAX, u32::MAX, false)?;
            page.whole(&d)
        }
        None => Err(unsupported(
            "old-style JPEG (compression 6) whose strips are not complete JPEG streams and which has no JPEGInterchangeFormat tag",
        )),
    }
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
