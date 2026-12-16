//! Image XObjects (ISO 32000-1, 8.9.5): embedding JPEG and raw pixels,
//! drawing them, and finding the images pages use.

use std::collections::{HashMap, HashSet};

use crate::content;
use crate::error::{Error, Result};
use crate::filters;
use crate::geometry::Rect;
use crate::object::{Dict, ObjRef, Object, Stream};
use crate::Document;

/// What a JPEG's frame header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegInfo {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Colour components: 1, 3 or 4.
    pub components: u8,
    /// Bits per sample (8 or 12).
    pub bits: u8,
    /// An Adobe APP14 marker is present (CMYK data is then stored inverted).
    pub adobe: bool,
}

/// Reads the size and colour layout of a JPEG from its SOFn marker.
pub fn jpeg_info(data: &[u8]) -> Result<JpegInfo> {
    let bad = |m: &str| Error::Invalid(format!("this JPEG could not be read: {m}"));
    if data.get(..2) != Some(&[0xFF, 0xD8]) {
        return Err(bad("it does not start with a JPEG marker"));
    }
    let mut i = 2usize;
    let mut adobe = false;
    loop {
        // Find the next marker, skipping fill bytes.
        while data.get(i).is_some_and(|&b| b != 0xFF) {
            i += 1;
        }
        while data.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&m) = data.get(i) else {
            return Err(bad("no frame header was found"));
        };
        i += 1;
        if m == 0x01 || (0xD0..=0xD7).contains(&m) {
            continue;
        }
        if m == 0xD9 || m == 0xDA {
            return Err(bad("no frame header before the image data"));
        }
        let len = match data.get(i..i + 2) {
            Some(b) => u16::from_be_bytes([b[0], b[1]]) as usize,
            None => return Err(bad("a segment is cut short")),
        };
        if len < 2 {
            return Err(bad("a segment has an invalid length"));
        }
        let seg = data.get(i + 2..i + len).ok_or_else(|| bad("a segment is cut short"))?;
        if m == 0xEE && seg.starts_with(b"Adobe") {
            adobe = true;
        }
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            if seg.len() < 6 {
                return Err(bad("the frame header is too short"));
            }
            let bits = seg[0];
            let height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
            let width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
            let components = seg[5];
            if width == 0 || height == 0 {
                return Err(bad("the image has no size"));
            }
            if !matches!(components, 1 | 3 | 4) {
                return Err(bad("unsupported number of colour components"));
            }
            // An APP14 marker may also follow the frame header.
            let mut j = i + len;
            while !adobe && j + 4 < data.len() && data[j] == 0xFF && data[j + 1] != 0xDA {
                let l = u16::from_be_bytes([data[j + 2], data[j + 3]]) as usize;
                if data[j + 1] == 0xEE && data.get(j + 4..j + 9) == Some(b"Adobe") {
                    adobe = true;
                }
                if l < 2 {
                    break;
                }
                j += 2 + l;
            }
            return Ok(JpegInfo {
                width,
                height,
                components,
                bits,
                adobe,
            });
        }
        i += len;
    }
}

/// Layout of raw pixels passed to [`Document::embed_pixels`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 8-bit grey.
    Gray,
    /// 8-bit grey then alpha.
    GrayAlpha,
    /// 8-bit red, green, blue.
    Rgb,
    /// 8-bit red, green, blue, alpha.
    Rgba,
}

impl PixelFormat {
    fn channels(self) -> usize {
        match self {
            PixelFormat::Gray => 1,
            PixelFormat::GrayAlpha => 2,
            PixelFormat::Rgb => 3,
            PixelFormat::Rgba => 4,
        }
    }
}

/// An image placed in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedImage {
    /// The image XObject.
    pub r: ObjRef,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// An image found on pages.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundImage {
    /// The image XObject.
    pub r: ObjRef,
    /// Indexes of the pages that use it (directly or through forms).
    pub pages: Vec<usize>,
    /// `/Width`.
    pub width: i64,
    /// `/Height`.
    pub height: i64,
}

impl Document {
    fn check_pixels(&self, w: u32, h: u32) -> Result<()> {
        if w == 0 || h == 0 {
            return Err(Error::Invalid("an image must be at least one pixel wide and high".into()));
        }
        if w as u64 * h as u64 > self.limits.max_image_pixels {
            return Err(Error::TooLarge("the image"));
        }
        Ok(())
    }

    /// Embeds a JPEG unchanged (`/DCTDecode`).
    pub fn embed_jpeg(&mut self, data: &[u8]) -> Result<EmbeddedImage> {
        let info = jpeg_info(data)?;
        self.check_pixels(info.width, info.height)?;
        let mut d = Dict::new();
        d.set("Type", Object::name("XObject"));
        d.set("Subtype", Object::name("Image"));
        d.set("Width", info.width);
        d.set("Height", info.height);
        d.set(
            "ColorSpace",
            Object::name(match info.components {
                1 => "DeviceGray",
                4 => "DeviceCMYK",
                _ => "DeviceRGB",
            }),
        );
        d.set("BitsPerComponent", 8);
        if info.components == 4 && info.adobe {
            d.set("Decode", Object::numbers(&[1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0]));
        }
        d.set("Filter", Object::name("DCTDecode"));
        let r = self.add(Object::Stream(Stream::new(d, data.to_vec())));
        Ok(EmbeddedImage {
            r,
            width: info.width,
            height: info.height,
        })
    }

    /// Embeds 8-bit pixels, Flate-compressed with the PNG Up predictor. Alpha
    /// becomes a soft mask (`/SMask`), left out when every pixel is opaque.
    pub fn embed_pixels(&mut self, width: u32, height: u32, format: PixelFormat, pixels: &[u8]) -> Result<EmbeddedImage> {
        self.check_pixels(width, height)?;
        let ch = format.channels();
        let n = (width as usize).checked_mul(height as usize).ok_or(Error::TooLarge("the image"))?;
        if pixels.len() != n.checked_mul(ch).ok_or(Error::TooLarge("the image"))? {
            return Err(Error::Invalid(format!(
                "expected {} bytes of pixels for a {width} by {height} image, got {}",
                n * ch,
                pixels.len()
            )));
        }
        let (colors, has_alpha) = match format {
            PixelFormat::Gray => (1, false),
            PixelFormat::GrayAlpha => (1, true),
            PixelFormat::Rgb => (3, false),
            PixelFormat::Rgba => (3, true),
        };
        let (color, alpha): (Vec<u8>, Option<Vec<u8>>) = if has_alpha {
            let mut c = Vec::with_capacity(n * colors);
            let mut a = Vec::with_capacity(n);
            for px in pixels.chunks_exact(ch) {
                c.extend_from_slice(&px[..colors]);
                a.push(px[colors]);
            }
            let opaque = a.iter().all(|&v| v == 255);
            (c, (!opaque).then_some(a))
        } else {
            (pixels.to_vec(), None)
        };
        let level = 6;
        let smask = match alpha {
            Some(a) => {
                let (z, parms) = filters::flate_encode_png_up(&a, 1, 8, width as usize, level)?;
                let mut d = image_dict(width, height, "DeviceGray");
                d.set("Filter", Object::name("FlateDecode"));
                d.set("DecodeParms", Object::Dict(parms));
                Some(self.add(Object::Stream(Stream::new(d, z))))
            }
            None => None,
        };
        let (z, parms) = filters::flate_encode_png_up(&color, colors, 8, width as usize, level)?;
        let mut d = image_dict(width, height, if colors == 1 { "DeviceGray" } else { "DeviceRGB" });
        d.set("Filter", Object::name("FlateDecode"));
        d.set("DecodeParms", Object::Dict(parms));
        if let Some(s) = smask {
            d.set("SMask", s);
        }
        let r = self.add(Object::Stream(Stream::new(d, z)));
        Ok(EmbeddedImage { r, width, height })
    }

    /// Draws an image on page `i`, filling `rect` (in the page's user space),
    /// above the existing content.
    pub fn draw_image(&mut self, i: usize, image: &EmbeddedImage, rect: Rect) -> Result<()> {
        let name = self.add_resource(i, "XObject", "Im", Object::Ref(image.r))?;
        self.add_content(i, &content::image_op(&name, rect), true)
    }

    /// Every image XObject used by the given pages, including images inside
    /// form XObjects, in the order they are first found.
    pub fn images_on_pages(&self, pages: &[usize]) -> Result<Vec<FoundImage>> {
        let infos = self.page_infos()?;
        let mut found: Vec<FoundImage> = Vec::new();
        let mut index: HashMap<u32, usize> = HashMap::new();
        for &p in pages {
            let info = infos.get(p).ok_or(Error::PageIndex {
                index: p,
                count: infos.len(),
            })?;
            let mut stack: Vec<Object> = info.resources.iter().cloned().collect();
            let mut seen: HashSet<u32> = HashSet::new();
            while let Some(res) = stack.pop() {
                let Some(res) = self.resolve(&res).as_dict() else {
                    continue;
                };
                let Some(xo) = res.get(b"XObject").map(|x| self.resolve(x)).and_then(Object::as_dict) else {
                    continue;
                };
                for (_, v) in xo.iter() {
                    let Object::Ref(r) = v else { continue };
                    if !seen.insert(r.num) {
                        continue;
                    }
                    let Ok(Object::Stream(s)) = self.get(*r) else {
                        continue;
                    };
                    match s.dict.get(b"Subtype").map(|o| self.resolve(o)).and_then(Object::as_name) {
                        Some(b"Image") => {
                            let n = *index.entry(r.num).or_insert_with(|| {
                                found.push(FoundImage {
                                    r: *r,
                                    pages: Vec::new(),
                                    width: s.dict.get(b"Width").and_then(|o| self.resolve(o).as_int()).unwrap_or(0),
                                    height: s.dict.get(b"Height").and_then(|o| self.resolve(o).as_int()).unwrap_or(0),
                                });
                                found.len() - 1
                            });
                            if let Some(f) = found.get_mut(n) {
                                if !f.pages.contains(&p) {
                                    f.pages.push(p);
                                }
                            }
                        }
                        Some(b"Form") => {
                            if let Some(r) = s.dict.get(b"Resources") {
                                stack.push(r.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(found)
    }
}

fn image_dict(w: u32, h: u32, cs: &str) -> Dict {
    let mut d = Dict::new();
    d.set("Type", Object::name("XObject"));
    d.set("Subtype", Object::name("Image"));
    d.set("Width", w);
    d.set("Height", h);
    d.set("ColorSpace", Object::name(cs));
    d.set("BitsPerComponent", 8);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_jpeg(w: u16, h: u16, comps: u8, adobe: bool) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.extend_from_slice(&[0xFF, 0xE0, 0, 4, 0, 0]);
        if adobe {
            v.extend_from_slice(&[0xFF, 0xEE, 0, 14]);
            v.extend_from_slice(b"Adobe\0d\0\0\0\0\0");
        }
        let len = 8 + 3 * comps as u16;
        v.extend_from_slice(&[0xFF, 0xC0]);
        v.extend_from_slice(&len.to_be_bytes());
        v.push(8);
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&w.to_be_bytes());
        v.push(comps);
        for c in 0..comps {
            v.extend_from_slice(&[c + 1, 0x11, 0]);
        }
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    #[test]
    fn reads_frame_header() {
        let j = tiny_jpeg(640, 480, 3, false);
        assert_eq!(
            jpeg_info(&j).unwrap(),
            JpegInfo {
                width: 640,
                height: 480,
                components: 3,
                bits: 8,
                adobe: false
            }
        );
        let j = tiny_jpeg(1, 2, 4, true);
        assert!(jpeg_info(&j).unwrap().adobe);
        assert!(jpeg_info(b"\xFF\xD8\xFF\xD9").is_err());
        assert!(jpeg_info(b"GIF89a").is_err());
        assert!(jpeg_info(&tiny_jpeg(0, 5, 3, false)).is_err());
        let mut cut = tiny_jpeg(5, 5, 3, false);
        cut.truncate(12);
        assert!(jpeg_info(&cut).is_err());
    }

    #[test]
    fn embeds() {
        let mut d = Document::new();
        d.add_page(200.0, 200.0).unwrap();
        let j = d.embed_jpeg(&tiny_jpeg(10, 20, 4, true)).unwrap();
        let s = d.get(j.r).unwrap().as_stream().unwrap();
        assert!(s.dict.get(b"Decode").is_some());
        let px: Vec<u8> = (0..4 * 3 * 4).map(|i| if i % 4 == 3 { 128 } else { i as u8 }).collect();
        let img = d.embed_pixels(3, 4, PixelFormat::Rgba, &px).unwrap();
        let s = d.get(img.r).unwrap().as_stream().unwrap().clone();
        assert_eq!(d.decode_stream(&s).unwrap().len(), 36);
        let mask = s.dict.get(b"SMask").and_then(Object::as_ref).unwrap();
        let m = d.get(mask).unwrap().as_stream().unwrap();
        assert_eq!(d.decode_stream(m).unwrap(), vec![128; 12]);
        let opaque = d.embed_pixels(2, 1, PixelFormat::GrayAlpha, &[1, 255, 2, 255]).unwrap();
        assert!(d.get(opaque.r).unwrap().as_dict().unwrap().get(b"SMask").is_none());
        assert!(d.embed_pixels(2, 2, PixelFormat::Rgb, &[0; 5]).is_err());
        assert!(d.embed_pixels(0, 2, PixelFormat::Rgb, &[]).is_err());
        d.draw_image(0, &img, Rect::from_xywh(0.0, 0.0, 30.0, 40.0)).unwrap();
        let found = d.images_on_pages(&[0]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].r, img.r);
        assert_eq!(found[0].width, 3);
    }
}
