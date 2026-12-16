//! Images (ISO 32000-1 §8.9): image XObjects and inline images, image
//! masks, colour-key masks, `/Mask` stencils, `/SMask` soft masks,
//! `/Decode` arrays, and the image filters (DCT and CCITT fax here; the
//! general filters in tools-pdf).

use std::rc::Rc;

use tools_pdf::filters::{Filter, FilterStep};
use tools_pdf::{Dict, Name, Object, Stream};
use tools_raster::{BitMask, Filter as Resample, Image, ImageDraw, ImageFormat, Matrix, Rect};

use crate::color::{device_for, to_u8, ColorSpace};
use crate::error::Result;
use crate::function::MAX_IO;
use crate::render::{Frame, Interp};
use crate::state::GState;
use crate::util::{device_bounds, obj_key, BitReader};

/// Most pixels in one image.
const MAX_IMAGE_PIXELS: u64 = 1 << 26;
/// Longest image side (the rasterizer's limit).
const MAX_SIDE: u64 = 1 << 16;

/// The pixels of a decoded image.
pub(crate) enum Pixels {
    /// RGB, 3 bytes a pixel.
    Rgb(Vec<u8>),
    /// RGB with straight alpha (colour-key masking).
    Rgba(Vec<u8>),
    /// A stencil mask: rows of `ceil(width / 8)` bytes.
    Mask { bits: Vec<u8>, paint_ones: bool },
}

/// A decoded image ready to draw.
pub(crate) struct Decoded {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
    /// Grey soft mask (from `/SMask` or a `/Mask` stencil) and its size.
    pub smask: Option<(u32, u32, Vec<u8>)>,
    pub interpolate: bool,
}

/// An image dictionary entry under its full or abbreviated (inline) key.
fn entry<'d>(d: &'d Dict, long: &[u8], short: &[u8]) -> Option<&'d Object> {
    d.get(long).or_else(|| d.get(short))
}

impl<'a> Interp<'a> {
    /// Draws an image XObject.
    pub(crate) fn image_xobject(&mut self, entry_obj: &'a Object, stream: &'a Stream, gs: &GState<'a>, frame: &Frame<'a>) -> Result<()> {
        let key = obj_key(self.doc, entry_obj);
        let decoded = match self.images.get(&key) {
            Some(d) => d.clone(),
            None => {
                let d = match self.decode_image(&stream.dict, stream, frame.resources, Some(&stream.dict)) {
                    Ok(d) => Some(Rc::new(d)),
                    Err(msg) => {
                        self.warn(msg);
                        None
                    }
                };
                self.images.insert(key, d.clone());
                d
            }
        };
        if let Some(d) = decoded {
            self.draw_decoded(&d, gs, frame);
        }
        Ok(())
    }

    /// Draws an inline image (`BI ... ID ... EI`).
    pub(crate) fn inline_image(&mut self, dict: &Dict, data: &[u8], gs: &GState<'a>, frame: &Frame<'a>) -> Result<()> {
        // Expand the abbreviated filter keys so the document's filter
        // chain reader understands them.
        let mut d = dict.clone();
        if let Some(f) = d.remove(b"F") {
            d.set("Filter", expand_filters(&f));
        }
        if let Some(p) = d.remove(b"DP") {
            d.set("DecodeParms", p);
        }
        let stream = Stream::new(d.clone(), data.to_vec());
        match self.decode_image(&d, &stream, frame.resources, None) {
            Ok(img) => self.draw_decoded(&img, gs, frame),
            Err(msg) => self.warn(msg),
        }
        Ok(())
    }

    fn draw_decoded(&mut self, img: &Decoded, gs: &GState<'a>, frame: &Frame<'a>) {
        let (w, h) = (img.width as f64, img.height as f64);
        let matrix = Matrix::new(1.0 / w, 0.0, 0.0, -1.0 / h, 0.0, 1.0).concat(&gs.ctm);
        if !matrix.is_finite() || gs.ctm.determinant() == 0.0 {
            return;
        }
        let filter = if img.interpolate {
            Resample::Smooth
        } else {
            self.opts.image_filter
        };
        let state = gs.draw_state(false);
        let r = match &img.pixels {
            Pixels::Mask { bits, paint_ones } => {
                if gs.fill.invisible() {
                    return;
                }
                let area = device_bounds(&Rect::new(0.0, 0.0, 1.0, 1.0), &gs.ctm).intersect(&gs.clip.bounds());
                if area.is_empty() {
                    return;
                }
                let Some(paint) = self.paint_for(gs, false, area) else { return };
                let mask = BitMask {
                    width: img.width,
                    height: img.height,
                    data: bits,
                    paint_ones: *paint_ones,
                };
                self.canvas.draw_image_mask(&mask, &matrix, filter, &paint.paint(), &state)
            }
            Pixels::Rgb(data) | Pixels::Rgba(data) => {
                if frame.locked {
                    // Uncoloured patterns and Type 3 `d1` glyphs draw shapes only.
                    return;
                }
                let format = if matches!(img.pixels, Pixels::Rgb(_)) {
                    ImageFormat::Rgb8
                } else {
                    ImageFormat::Rgba8
                };
                let image = Image {
                    width: img.width,
                    height: img.height,
                    format,
                    data,
                };
                let soft_mask = img.smask.as_ref().map(|(sw, sh, m)| Image {
                    width: *sw,
                    height: *sh,
                    format: ImageFormat::Gray8,
                    data: m,
                });
                self.canvas.draw_image(
                    &ImageDraw {
                        image,
                        matrix,
                        filter,
                        soft_mask,
                    },
                    &state,
                )
            }
        };
        if let Err(e) = r {
            self.warn(format!("An image was not drawn: {e}"));
        }
    }

    /// Decodes an image; the error is a warning to show.
    pub(crate) fn decode_image(
        &mut self,
        dict: &Dict,
        stream: &Stream,
        resources: Option<&'a Dict>,
        held: Option<&'a Dict>,
    ) -> std::result::Result<Decoded, String> {
        let doc = self.doc;
        let get = |long: &[u8], short: &[u8]| entry(dict, long, short).map(|o| doc.resolve(o));
        let int = |long: &[u8], short: &[u8]| get(long, short).and_then(Object::as_int);
        let mut width = int(b"Width", b"W").unwrap_or(0);
        let mut height = int(b"Height", b"H").unwrap_or(0);
        let is_mask = get(b"ImageMask", b"IM").and_then(Object::as_bool).unwrap_or(false);
        let mut bpc = if is_mask {
            1
        } else {
            int(b"BitsPerComponent", b"BPC").unwrap_or(8)
        };
        let interpolate = get(b"Interpolate", b"I").and_then(Object::as_bool).unwrap_or(false);
        let decode_arr: Option<Vec<f64>> = get(b"Decode", b"D")
            .and_then(Object::as_array)
            .map(|a| a.iter().map(|v| doc.resolve(v).as_f64().unwrap_or(0.0)).collect());

        let partial = doc
            .decode_stream_partial(stream)
            .map_err(|e| format!("An image could not be read: {e}"))?;
        let mut data = partial.data;
        let mut jpeg_comps = None;
        if let Some(step) = partial.remaining.first() {
            match step.filter {
                Filter::Dct => {
                    let ct = step
                        .params
                        .as_ref()
                        .and_then(|p| p.get(b"ColorTransform"))
                        .and_then(Object::as_int)
                        .map(|v| v != 0);
                    let opts = tools_jpeg::DecodeOptions {
                        max_pixels: MAX_IMAGE_PIXELS,
                        strict: false,
                        color_transform: ct,
                    };
                    let img = tools_jpeg::decode_with(&data, &opts).map_err(|e| format!("A JPEG image could not be decoded: {e}"))?;
                    width = img.width as i64;
                    height = img.height as i64;
                    bpc = 8;
                    jpeg_comps = Some(img.components());
                    data = img.pixels;
                }
                Filter::CcittFax => {
                    let bits = ccitt(&data, step)?;
                    width = bits.0 as i64;
                    height = bits.1 as i64;
                    bpc = 1;
                    data = bits.2;
                }
                Filter::Jpx => return Err("A JPEG 2000 image was not drawn: that format is not supported yet.".into()),
                Filter::Jbig2 => return Err("A JBIG2 image was not drawn: that format is not supported yet.".into()),
                _ => return Err("An image uses a filter that is not supported and was not drawn.".into()),
            }
        }
        if width <= 0 || height <= 0 {
            return Err("An image has no size and was not drawn.".into());
        }
        let (w, h) = (width as u64, height as u64);
        if w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_IMAGE_PIXELS {
            return Err(format!("An image of {w} by {h} pixels is too large to draw."));
        }
        let (w, h) = (w as usize, h as usize);
        if !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
            return Err(format!("An image with {bpc} bits per component was not drawn."));
        }
        let bpc = bpc as u32;

        if is_mask {
            let paint_ones = decode_arr.as_ref().is_some_and(|d| d.first().copied().unwrap_or(0.0) > 0.5);
            let stride = w.div_ceil(8);
            data.resize(stride * h, 0);
            return Ok(Decoded {
                width: w as u32,
                height: h as u32,
                pixels: Pixels::Mask { bits: data, paint_ones },
                smask: None,
                interpolate,
            });
        }

        // Colour space.
        let cs_obj = entry(dict, b"ColorSpace", b"CS");
        let mut cs: Rc<ColorSpace> = match cs_obj {
            Some(o) => {
                // Colour spaces of document images are cached by object.
                let cs = match held.and_then(|h| entry(h, b"ColorSpace", b"CS")) {
                    Some(o) => self.color_space_obj(resources, o),
                    None => self.color_space(resources, o),
                };
                cs.ok_or_else(|| "An image's colour space could not be read; the image was not drawn.".to_string())?
            }
            None => Rc::new(device_for(jpeg_comps.unwrap_or(1))),
        };
        if let Some(n) = jpeg_comps {
            if cs.n() != n {
                cs = Rc::new(device_for(n));
            }
        }
        let n = cs.n();
        if n == 0 || n > MAX_IO {
            return Err("An image's colour space has no components; the image was not drawn.".into());
        }

        // Colour-key masking (§8.9.6.4) and soft masks.
        let mask_obj = entry(dict, b"Mask", b"Mask").map(|o| doc.resolve(o));
        let color_key: Option<Vec<(u32, u32)>> = mask_obj.and_then(Object::as_array).map(|a| {
            a.chunks(2)
                .map(|p| {
                    let v = |i: usize| p.get(i).and_then(|x| doc.resolve(x).as_f64()).unwrap_or(-1.0).max(0.0) as u32;
                    (v(0), v(1))
                })
                .collect()
        });
        let mut smask = None;
        if let Some(sm) = entry(dict, b"SMask", b"SMask").map(|o| doc.resolve(o)).and_then(Object::as_stream) {
            smask = self.decode_soft_mask(sm);
        } else if let Some(ms) = mask_obj.and_then(Object::as_stream) {
            smask = self.decode_stencil_mask(ms);
        }

        let rgb = convert(&data, w, h, bpc, &cs, decode_arr.as_deref(), color_key.as_deref());
        Ok(Decoded {
            width: w as u32,
            height: h as u32,
            pixels: rgb,
            smask,
            interpolate,
        })
    }

    /// A `/SMask` image as grey levels.
    fn decode_soft_mask(&mut self, sm: &Stream) -> Option<(u32, u32, Vec<u8>)> {
        let mut d = sm.dict.clone();
        d.set("ColorSpace", Object::name("DeviceGray"));
        d.remove(b"SMask");
        d.remove(b"Mask");
        d.set("ImageMask", Object::Bool(false));
        match self.decode_image(&d, sm, None, None) {
            Ok(Decoded {
                width,
                height,
                pixels: Pixels::Rgb(rgb),
                ..
            }) => Some((width, height, rgb.chunks_exact(3).map(|p| p[0]).collect())),
            Ok(_) => None,
            Err(msg) => {
                self.warn(format!("{msg} (soft mask; the image was drawn without it)"));
                None
            }
        }
    }

    /// A `/Mask` stencil as grey levels (255 where the image shows).
    fn decode_stencil_mask(&mut self, ms: &Stream) -> Option<(u32, u32, Vec<u8>)> {
        let mut d = ms.dict.clone();
        d.set("ImageMask", Object::Bool(true));
        match self.decode_image(&d, ms, None, None) {
            Ok(Decoded {
                width,
                height,
                pixels: Pixels::Mask { bits, paint_ones },
                ..
            }) => {
                let stride = (width as usize).div_ceil(8);
                let mut out = Vec::with_capacity(width as usize * height as usize);
                for y in 0..height as usize {
                    for x in 0..width as usize {
                        let bit = bits.get(y * stride + x / 8).map_or(0, |b| (b >> (7 - x % 8)) & 1);
                        out.push(if (bit == 1) == paint_ones { 255 } else { 0 });
                    }
                }
                Some((width, height, out))
            }
            Ok(_) => None,
            Err(msg) => {
                self.warn(format!("{msg} (mask; the image was drawn without it)"));
                None
            }
        }
    }
}

/// `/F` values of inline images use abbreviated filter names.
fn expand_filters(f: &Object) -> Object {
    let one = |o: &Object| match o.as_name() {
        Some(n) => Object::Name(Name::new(Filter::from_name(n).name())),
        None => o.clone(),
    };
    match f {
        Object::Array(a) => Object::Array(a.iter().map(one).collect()),
        o => one(o),
    }
}

/// Decodes CCITT fax data into 1-bit rows in PDF sample order (0 = black
/// unless `BlackIs1`). Returns width, height and the rows.
fn ccitt(data: &[u8], step: &FilterStep) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let p = step.params.as_ref();
    let int = |k: &[u8], d: i64| p.and_then(|p| p.get(k)).and_then(Object::as_int).unwrap_or(d);
    let flag = |k: &[u8], d: bool| p.and_then(|p| p.get(k)).and_then(Object::as_bool).unwrap_or(d);
    let params = tools_tiff::ccitt::CcittParams {
        k: int(b"K", 0).clamp(-1, 1_000_000) as i32,
        end_of_line: flag(b"EndOfLine", false),
        encoded_byte_align: flag(b"EncodedByteAlign", false),
        columns: int(b"Columns", 1728).clamp(1, MAX_SIDE as i64) as u32,
        rows: int(b"Rows", 0).clamp(0, MAX_SIDE as i64) as u32,
        end_of_block: flag(b"EndOfBlock", true),
        black_is_1: flag(b"BlackIs1", false),
        damaged_rows_before_error: int(b"DamagedRowsBeforeError", 0).clamp(0, 1 << 20) as u32,
        lenient: true,
        max_output_bytes: (MAX_IMAGE_PIXELS / 8) as usize,
    };
    let bl = tools_tiff::ccitt::decode(data, &params).map_err(|e| format!("A fax image could not be decoded: {e}"))?;
    let mut rows = bl.data;
    if bl.black_is_1 != params.black_is_1 {
        rows.iter_mut().for_each(|b| *b = !*b);
    }
    Ok((bl.width, bl.height, rows))
}

/// Converts samples to RGB (or RGBA when a colour key masks pixels).
fn convert(data: &[u8], w: usize, h: usize, bpc: u32, cs: &ColorSpace, decode: Option<&[f64]>, key: Option<&[(u32, u32)]>) -> Pixels {
    let n = cs.n();
    let max = ((1u64 << bpc) - 1) as f64;
    let mut ranges = [(0.0f64, 1.0f64); MAX_IO];
    for (i, r) in ranges.iter_mut().enumerate().take(n) {
        *r = match decode {
            Some(d) if d.len() >= 2 * n => (d[2 * i], d[2 * i + 1]),
            _ => cs.decode_range(i, bpc),
        };
    }
    let default_decode = (0..n).all(|i| ranges[i] == cs.decode_range(i, bpc));
    let stride = (w * n * bpc as usize).div_ceil(8);
    let out_ch = if key.is_some() { 4 } else { 3 };
    let mut out = vec![0u8; w * h * out_ch];
    let mut samples = vec![0u32; w * n];
    // One-component spaces with few levels convert through a table.
    let lut = (n == 1 && bpc <= 8).then(|| cs.lut8(ranges[0].0, ranges[0].1, 1usize << bpc));
    let mut comps = [0.0f64; MAX_IO];
    // The last converted pixel, for runs of the same colour.
    let mut last_s = [u32::MAX; MAX_IO];
    let mut last_c = [0u8; 3];
    for y in 0..h {
        let row = data.get(y * stride..(y + 1) * stride).unwrap_or(&[]);
        unpack(row, bpc, &mut samples);
        let dst = &mut out[y * w * out_ch..(y + 1) * w * out_ch];
        for (x, px) in dst.chunks_exact_mut(out_ch).enumerate() {
            let s = &samples[x * n..x * n + n];
            let rgb = if let Some(l) = &lut {
                l.get(s[0] as usize).copied().unwrap_or([0; 3])
            } else if bpc == 8 && default_decode && matches!(cs, ColorSpace::Rgb) {
                [s[0] as u8, s[1] as u8, s[2] as u8]
            } else if bpc == 8 && default_decode && matches!(cs, ColorSpace::Cmyk) {
                let k = 255 - s[3];
                let f = |c: u32| (((255 - c) * k + 127) / 255) as u8;
                [f(s[0]), f(s[1]), f(s[2])]
            } else {
                if &last_s[..n] != s {
                    for i in 0..n {
                        comps[i] = ranges[i].0 + s[i] as f64 * (ranges[i].1 - ranges[i].0) / max;
                    }
                    last_c = to_u8(cs.to_rgb(&comps[..n]));
                    last_s[..n].copy_from_slice(s);
                }
                last_c
            };
            px[..3].copy_from_slice(&rgb);
            if let Some(k) = key {
                let masked = (0..n).all(|i| k.get(i).is_some_and(|&(lo, hi)| s[i] >= lo && s[i] <= hi));
                px[3] = if masked { 0 } else { 255 };
            }
        }
    }
    if key.is_some() {
        Pixels::Rgba(out)
    } else {
        Pixels::Rgb(out)
    }
}

/// Unpacks one row of `bpc`-bit samples (missing data reads as 0).
fn unpack(row: &[u8], bpc: u32, out: &mut [u32]) {
    match bpc {
        8 => {
            for (i, o) in out.iter_mut().enumerate() {
                *o = row.get(i).copied().unwrap_or(0) as u32;
            }
        }
        16 => {
            for (i, o) in out.iter_mut().enumerate() {
                let hi = row.get(2 * i).copied().unwrap_or(0) as u32;
                let lo = row.get(2 * i + 1).copied().unwrap_or(0) as u32;
                *o = hi << 8 | lo;
            }
        }
        _ => {
            let mut r = BitReader::new(row);
            for o in out.iter_mut() {
                *o = r.read(bpc).unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpack_bits() {
        let mut out = [0u32; 4];
        unpack(&[0b1101_0010], 2, &mut out);
        assert_eq!(out, [3, 1, 0, 2]);
        let mut out = [0u32; 3];
        unpack(&[0x12, 0x34], 16, &mut out);
        assert_eq!(out, [0x1234, 0, 0]);
    }

    #[test]
    fn convert_gray_decode_and_key() {
        // 2x1 gray, inverted decode.
        let p = convert(&[0, 255], 2, 1, 8, &ColorSpace::Gray, Some(&[1.0, 0.0]), None);
        let Pixels::Rgb(v) = p else { panic!() };
        assert_eq!(v, vec![255, 255, 255, 0, 0, 0]);
        // Colour key hides value 0.
        let p = convert(&[0, 200], 2, 1, 8, &ColorSpace::Gray, None, Some(&[(0, 0)]));
        let Pixels::Rgba(v) = p else { panic!() };
        assert_eq!(v, vec![0, 0, 0, 0, 200, 200, 200, 255]);
        // CMYK fast path.
        let p = convert(&[0, 255, 255, 0], 1, 1, 8, &ColorSpace::Cmyk, None, None);
        let Pixels::Rgb(v) = p else { panic!() };
        assert_eq!(v, vec![255, 0, 0]);
        // Short data reads as zeros.
        let p = convert(&[255], 2, 2, 8, &ColorSpace::Gray, None, None);
        let Pixels::Rgb(v) = p else { panic!() };
        assert_eq!(v.len(), 12);
        assert_eq!(&v[3..], &[0; 9]);
    }
}
