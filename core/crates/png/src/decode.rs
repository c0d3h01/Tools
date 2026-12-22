//! The decoder.

use crate::chunk::Chunks;
use crate::filter::{unfilter_row, FilterType, Pass, ADAM7};
use crate::{ColorType, Error, Header, Metadata, Transparency};
use tools_flate::InflateOptions;

/// The pixel format [`decode`] returns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Output {
    /// The samples as stored, one per element: depth 1-8 in `Pixels::U8`
    /// (palette indices and grey levels unscaled), depth 16 in `Pixels::U16`.
    Native,
    /// Red, green, blue, alpha, 8 bits each.
    #[default]
    Rgba8,
    /// Red, green, blue, alpha, 16 bits each.
    Rgba16,
}

/// Options for [`decode`] and [`read_info`].
#[derive(Debug, Clone, Copy)]
pub struct DecodeOptions {
    /// The pixel format to return.
    pub output: Output,
    /// Skip CRC checks, accept misplaced or missing chunks and decode as much
    /// of a truncated or damaged image as possible (missing rows are zero).
    pub lenient: bool,
    /// Largest width accepted.
    pub max_width: u32,
    /// Largest height accepted.
    pub max_height: u32,
    /// Largest width × height accepted.
    pub max_pixels: u64,
    /// Most bytes that compressed metadata (ICC profile, text) may inflate
    /// to, in total. Chunks past the limit are skipped.
    pub max_metadata_bytes: usize,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        DecodeOptions {
            output: Output::Rgba8,
            lenient: false,
            max_width: 0x7FFF_FFFF,
            max_height: 0x7FFF_FFFF,
            max_pixels: 268_435_456,
            max_metadata_bytes: 16 << 20,
        }
    }
}

/// Header and metadata, without pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// The image header.
    pub header: Header,
    /// Metadata chunks.
    pub metadata: Metadata,
    /// The palette as RGBA (alpha from `tRNS`), for indexed images.
    pub palette: Option<Vec<[u8; 4]>>,
    /// The `tRNS` chunk, if any.
    pub transparency: Option<Transparency>,
}

/// What the elements of [`Decoded::pixels`] mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Native samples of this colour type and bit depth.
    Native(ColorType, u8),
    /// RGBA, 8 bits per sample.
    Rgba8,
    /// RGBA, 16 bits per sample.
    Rgba16,
}

impl Layout {
    /// Elements per pixel.
    pub fn channels(self) -> usize {
        match self {
            Layout::Native(c, _) => c.channels(),
            Layout::Rgba8 | Layout::Rgba16 => 4,
        }
    }
}

/// Decoded samples, row by row from the top, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    /// One byte per sample.
    U8(Vec<u8>),
    /// One `u16` per sample.
    U16(Vec<u16>),
}

impl Pixels {
    /// The samples if they are bytes.
    pub fn as_u8(&self) -> Option<&[u8]> {
        match self {
            Pixels::U8(v) => Some(v),
            Pixels::U16(_) => None,
        }
    }

    /// The samples if they are 16-bit.
    pub fn as_u16(&self) -> Option<&[u16]> {
        match self {
            Pixels::U16(v) => Some(v),
            Pixels::U8(_) => None,
        }
    }

    /// Number of samples.
    pub fn len(&self) -> usize {
        match self {
            Pixels::U8(v) => v.len(),
            Pixels::U16(v) => v.len(),
        }
    }

    /// Whether there are no samples.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A decoded image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The image header as stored in the file.
    pub header: Header,
    /// Metadata chunks.
    pub metadata: Metadata,
    /// The palette as RGBA (alpha from `tRNS`), for indexed images.
    pub palette: Option<Vec<[u8; 4]>>,
    /// The `tRNS` chunk, if any.
    pub transparency: Option<Transparency>,
    /// What `pixels` holds.
    pub layout: Layout,
    /// The samples: `width × height × layout.channels()` of them.
    pub pixels: Pixels,
}

struct Parsed {
    info: Info,
    idat: Vec<u8>,
}

fn parse(png: &[u8], opts: &DecodeOptions, want_pixels: bool) -> Result<Parsed, Error> {
    let lenient = opts.lenient;
    let mut header: Option<Header> = None;
    let mut metadata = Metadata::default();
    let mut palette: Option<Vec<[u8; 3]>> = None;
    let mut trns: Option<Transparency> = None;
    let mut idat = Vec::new();
    // 0: before IDAT, 1: in IDAT run, 2: after IDAT run.
    let mut idat_state = 0u8;
    let mut seen_end = false;
    let mut budget = opts.max_metadata_bytes;
    let strict = |e: Error| if lenient { Ok(()) } else { Err(e) };

    for c in Chunks::new(png, lenient)? {
        let c = c?;
        let Some(h) = header else {
            if &c.ty != b"IHDR" {
                return Err(Error::Malformed("the header chunk is not first"));
            }
            let h = Header::parse(c.data)?;
            if want_pixels {
                let pixels = u64::from(h.width) * u64::from(h.height);
                if h.width > opts.max_width || h.height > opts.max_height || pixels > opts.max_pixels {
                    return Err(Error::TooLarge);
                }
                h.raw_size().ok_or(Error::TooLarge)?;
            }
            header = Some(h);
            continue;
        };
        if idat_state == 1 && &c.ty != b"IDAT" {
            idat_state = 2;
        }
        match &c.ty {
            b"IHDR" => strict(Error::Malformed("there are two header chunks"))?,
            b"PLTE" => {
                if idat_state != 0 || palette.is_some() {
                    strict(Error::Malformed("the palette is in the wrong place"))?;
                    continue;
                }
                let n = c.data.len() / 3;
                let valid = c.data.len() % 3 == 0 && (1..=256).contains(&n);
                if h.color_type == ColorType::Indexed {
                    if !valid {
                        // Keep whatever whole entries there are in lenient mode.
                        strict(Error::Malformed("the palette has a bad length"))?;
                        if n == 0 {
                            continue;
                        }
                    }
                    let n = n.min(256);
                    palette = Some(c.data.chunks_exact(3).take(n).map(|e| [e[0], e[1], e[2]]).collect());
                }
                // A palette in an RGB image is only a suggestion; grey must not have one.
            }
            b"tRNS" => {
                if idat_state != 0 {
                    continue;
                }
                let d = c.data;
                trns = match h.color_type {
                    ColorType::Gray if d.len() == 2 => Some(Transparency::Gray(be16(d, 0))),
                    ColorType::Rgb if d.len() == 6 => Some(Transparency::Rgb(be16(d, 0), be16(d, 2), be16(d, 4))),
                    ColorType::Indexed => palette
                        .as_ref()
                        .map(|p| Transparency::Palette(d.iter().take(p.len()).copied().collect())),
                    _ => None,
                };
            }
            b"IDAT" => {
                if idat_state == 2 {
                    strict(Error::Malformed("the image data is split by other chunks"))?;
                }
                if h.color_type == ColorType::Indexed && palette.is_none() {
                    return Err(Error::Malformed("the palette is missing"));
                }
                idat_state = 1;
                if want_pixels {
                    idat.try_reserve(c.data.len()).map_err(|_| Error::TooLarge)?;
                    idat.extend_from_slice(c.data);
                }
            }
            b"IEND" => {
                seen_end = true;
                break;
            }
            _ if c.is_critical() => return Err(Error::UnknownCritical(c.ty)),
            ty => {
                if idat_state == 0 || !matches!(ty, b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM") {
                    metadata.read_chunk(ty, c.data, &mut budget);
                }
            }
        }
    }
    let header = header.ok_or(Error::Malformed("the header chunk is missing"))?;
    if idat_state == 0 {
        if header.color_type == ColorType::Indexed && palette.is_none() {
            return Err(Error::Malformed("the palette is missing"));
        }
        if want_pixels && !lenient {
            return Err(Error::Malformed("there is no image data"));
        }
    }
    if !seen_end && want_pixels && !lenient {
        return Err(Error::Truncated);
    }
    let alpha = |i: usize| match &trns {
        Some(Transparency::Palette(a)) => a.get(i).copied().unwrap_or(255),
        _ => 255,
    };
    let palette = palette.map(|p| p.iter().enumerate().map(|(i, e)| [e[0], e[1], e[2], alpha(i)]).collect::<Vec<_>>());
    Ok(Parsed {
        info: Info {
            header,
            metadata,
            palette,
            transparency: trns,
        },
        idat,
    })
}

fn be16(d: &[u8], at: usize) -> u16 {
    match d.get(at..at + 2) {
        Some(s) => u16::from_be_bytes([s[0], s[1]]),
        None => 0,
    }
}

/// Reads the header, palette and metadata without decoding pixels. Size
/// limits are not applied; CRCs are checked unless `opts.lenient` is set.
pub fn read_info(png: &[u8], opts: &DecodeOptions) -> Result<Info, Error> {
    parse(png, opts, false).map(|p| p.info)
}

/// Decodes a PNG (the default image of an animated PNG).
///
/// ```no_run
/// # let bytes: Vec<u8> = Vec::new();
/// let img = tools_png::decode(&bytes, &tools_png::DecodeOptions::default())?;
/// assert_eq!(img.pixels.len(), img.header.width as usize * img.header.height as usize * 4);
/// # Ok::<(), tools_png::Error>(())
/// ```
pub fn decode(png: &[u8], opts: &DecodeOptions) -> Result<Decoded, Error> {
    let Parsed { info, idat } = parse(png, opts, true)?;
    let h = info.header;
    let raw_size = h.raw_size().ok_or(Error::TooLarge)?;
    // Lenient mode zero-fills missing data, so a tiny file could claim a
    // huge image. DEFLATE never expands more than about 1032:1, so a size
    // beyond that ratio to the whole file cannot be honest.
    if opts.lenient && raw_size > png.len().saturating_mul(1032).max(1 << 20) {
        return Err(Error::TooLarge);
    }
    let inflate_opts = InflateOptions {
        max_output: Some(raw_size.saturating_add(4096)),
        lenient: opts.lenient,
    };
    let mut raw = match tools_flate::zlib_decompress_with(&idat, inflate_opts) {
        Ok(r) => r,
        Err(_) if opts.lenient => Vec::new(),
        Err(tools_flate::Error::TooLarge) => return Err(Error::Malformed("there is more image data than the size allows")),
        Err(tools_flate::Error::UnexpectedEof) => return Err(Error::Truncated),
        Err(e) => return Err(Error::Compression(e)),
    };
    drop(idat);
    if raw.len() < raw_size {
        if !opts.lenient {
            return Err(Error::Truncated);
        }
        raw.try_reserve_exact(raw_size - raw.len()).map_err(|_| Error::TooLarge)?;
        raw.resize(raw_size, 0);
    }
    raw.truncate(raw_size);

    let layout = match opts.output {
        Output::Native => Layout::Native(h.color_type, h.bit_depth),
        Output::Rgba8 => Layout::Rgba8,
        Output::Rgba16 => Layout::Rgba16,
    };
    let samples = (h.width as usize)
        .checked_mul(h.height as usize)
        .and_then(|n| n.checked_mul(layout.channels()))
        .ok_or(Error::TooLarge)?;
    let wide = match layout {
        Layout::Native(_, d) => d == 16,
        Layout::Rgba8 => false,
        Layout::Rgba16 => true,
    };
    let mut sink = Sink {
        h,
        layout,
        palette: info.palette.as_deref().unwrap_or(&[]),
        trns: info.transparency.as_ref(),
        out8: Vec::new(),
        out16: Vec::new(),
        scratch: Vec::new(),
    };
    if wide {
        sink.out16.try_reserve_exact(samples).map_err(|_| Error::TooLarge)?;
        sink.out16.resize(samples, 0);
    } else {
        sink.out8.try_reserve_exact(samples).map_err(|_| Error::TooLarge)?;
        sink.out8.resize(samples, 0);
    }

    let bpp = h.filter_bpp();
    let mut pos = 0usize;
    let full = Pass {
        x0: 0,
        y0: 0,
        dx: 1,
        dy: 1,
    };
    let passes: &[Pass] = if h.interlaced { &ADAM7 } else { std::slice::from_ref(&full) };
    for p in passes {
        let (pw, ph) = p.size(h.width, h.height);
        if pw == 0 || ph == 0 {
            continue;
        }
        let rb = h.row_bytes(pw).ok_or(Error::TooLarge)?;
        let mut prev = vec![0u8; rb];
        for py in 0..ph {
            // raw has exactly raw_size bytes, which covers every pass row.
            let Some(chunk) = raw.get_mut(pos..pos + 1 + rb) else {
                return Err(Error::Truncated);
            };
            pos += 1 + rb;
            let (ft, row) = chunk.split_at_mut(1);
            let ft = match FilterType::from_code(ft[0]) {
                Some(f) => f,
                None if opts.lenient => FilterType::None,
                None => return Err(Error::Malformed("a row has an unknown filter type")),
            };
            unfilter_row(ft, row, &prev, bpp);
            sink.row(row, p, pw, p.y0 + py * p.dy);
            prev.copy_from_slice(row);
        }
    }
    let pixels = if wide { Pixels::U16(sink.out16) } else { Pixels::U8(sink.out8) };
    Ok(Decoded {
        header: h,
        metadata: info.metadata,
        palette: info.palette,
        transparency: info.transparency,
        layout,
        pixels,
    })
}

struct Sink<'a> {
    h: Header,
    layout: Layout,
    palette: &'a [[u8; 4]],
    trns: Option<&'a Transparency>,
    out8: Vec<u8>,
    out16: Vec<u16>,
    scratch: Vec<u16>,
}

/// Unpacks `count` samples of `depth` bits from a packed row.
fn unpack(row: &[u8], depth: u8, count: usize, out: &mut Vec<u16>) {
    out.clear();
    match depth {
        16 => out.extend(row.chunks_exact(2).take(count).map(|s| u16::from_be_bytes([s[0], s[1]]))),
        8 => out.extend(row.iter().take(count).map(|&b| u16::from(b))),
        d => {
            let per = 8 / d as usize;
            let mask = (1u16 << d) - 1;
            'outer: for &b in row {
                for k in 0..per {
                    if out.len() == count {
                        break 'outer;
                    }
                    let shift = 8 - d as usize * (k + 1);
                    out.push((u16::from(b) >> shift) & mask);
                }
            }
        }
    }
    out.resize(count, 0);
}

impl Sink<'_> {
    fn row(&mut self, row: &[u8], p: &Pass, pw: u32, y: u32) {
        let h = self.h;
        let ch = h.color_type.channels();
        let count = pw as usize * ch;
        let mut s = std::mem::take(&mut self.scratch);
        unpack(row, h.bit_depth, count, &mut s);
        let oc = self.layout.channels();
        let w = h.width as usize;
        let base = y as usize * w;
        for (i, px) in s.chunks_exact(ch).enumerate() {
            let x = p.x0 as usize + i * p.dx as usize;
            let at = (base + x) * oc;
            match self.layout {
                Layout::Native(..) => {
                    if h.bit_depth == 16 {
                        if let Some(d) = self.out16.get_mut(at..at + ch) {
                            d.copy_from_slice(px);
                        }
                    } else if let Some(d) = self.out8.get_mut(at..at + ch) {
                        for (o, v) in d.iter_mut().zip(px) {
                            *o = *v as u8;
                        }
                    }
                }
                Layout::Rgba8 => {
                    let c = self.rgba(px);
                    if let Some(d) = self.out8.get_mut(at..at + 4) {
                        for (o, v) in d.iter_mut().zip(c) {
                            *o = to8(v);
                        }
                    }
                }
                Layout::Rgba16 => {
                    let c = self.rgba(px);
                    if let Some(d) = self.out16.get_mut(at..at + 4) {
                        d.copy_from_slice(&c);
                    }
                }
            }
        }
        self.scratch = s;
    }

    /// One pixel as RGBA16.
    fn rgba(&self, px: &[u16]) -> [u16; 4] {
        let d = self.h.bit_depth;
        let mask = if d == 16 { 0xFFFF } else { (1u16 << d) - 1 };
        let up = |v: u16| -> u16 {
            match d {
                16 => v,
                8 => v * 257,
                _ => ((u32::from(v) * 65535) / u32::from(mask)) as u16,
            }
        };
        match (self.h.color_type, px) {
            (ColorType::Gray, [g]) => {
                let a = match self.trns {
                    Some(Transparency::Gray(t)) if t & mask == *g => 0,
                    _ => 65535,
                };
                let g = up(*g);
                [g, g, g, a]
            }
            (ColorType::Rgb, [r, g, b]) => {
                let a = match self.trns {
                    Some(Transparency::Rgb(tr, tg, tb)) if tr & mask == *r && tg & mask == *g && tb & mask == *b => 0,
                    _ => 65535,
                };
                [up(*r), up(*g), up(*b), a]
            }
            (ColorType::Indexed, [i]) => {
                let e = self.palette.get(*i as usize).copied().unwrap_or([0, 0, 0, 255]);
                e.map(|v| u16::from(v) * 257)
            }
            (ColorType::GrayAlpha, [g, a]) => {
                let g = up(*g);
                [g, g, g, up(*a)]
            }
            (ColorType::Rgba, [r, g, b, a]) => [up(*r), up(*g), up(*b), up(*a)],
            _ => [0, 0, 0, 0],
        }
    }
}

/// 16 to 8 bits with rounding.
#[inline]
fn to8(v: u16) -> u8 {
    ((u32::from(v) * 255 + 32767) / 65535) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpack_sub_byte() {
        let mut out = Vec::new();
        unpack(&[0b1011_0001], 1, 8, &mut out);
        assert_eq!(out, [1, 0, 1, 1, 0, 0, 0, 1]);
        unpack(&[0b1110_0100, 0b1100_0000], 2, 5, &mut out);
        assert_eq!(out, [3, 2, 1, 0, 3]);
        unpack(&[0xA5], 4, 2, &mut out);
        assert_eq!(out, [10, 5]);
        unpack(&[0x12, 0x34], 16, 1, &mut out);
        assert_eq!(out, [0x1234]);
    }

    #[test]
    fn rounding_to_8_bits() {
        for v in 0..=65535u16 {
            let want = (f64::from(v) * 255.0 / 65535.0).round() as u8;
            assert_eq!(to8(v), want);
        }
    }
}
