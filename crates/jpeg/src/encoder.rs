//! Baseline sequential JPEG encoder (T.81 Annex F, JFIF T.871).

use crate::dct::fdct_block;
use crate::error::Error;
use crate::huffman::{optimal_table, Encoder as Huffman};
use crate::tables::*;

/// Layout of the input pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// One byte per pixel.
    Gray,
    /// Three bytes per pixel: red, green, blue.
    Rgb,
    /// Four bytes per pixel: red, green, blue, alpha (not premultiplied).
    Rgba,
}

impl PixelFormat {
    fn bytes(self) -> usize {
        match self {
            PixelFormat::Gray => 1,
            PixelFormat::Rgb => 3,
            PixelFormat::Rgba => 4,
        }
    }
}

/// Pixels to encode.
#[derive(Debug, Clone, Copy)]
pub struct RawImage<'a> {
    /// Interleaved samples, row by row, no padding.
    pub pixels: &'a [u8],
    /// Width in pixels (1 to 65535).
    pub width: u32,
    /// Height in pixels (1 to 65535).
    pub height: u32,
    /// Sample layout.
    pub format: PixelFormat,
}

/// Chroma subsampling for colour images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subsampling {
    /// Full-resolution chroma.
    S444,
    /// Half horizontal chroma resolution.
    S422,
    /// Half horizontal and vertical chroma resolution (the usual choice).
    S420,
}

/// Pixel density written to the JFIF header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Density {
    /// 0 = aspect ratio only, 1 = dots per inch, 2 = dots per centimetre.
    pub units: u8,
    /// Horizontal density.
    pub x: u16,
    /// Vertical density.
    pub y: u16,
}

/// Encoder settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeOptions {
    /// 1 (smallest) to 100 (best). Default 75.
    pub quality: u8,
    /// Chroma subsampling. Default 4:2:0.
    pub subsampling: Subsampling,
    /// Build Huffman tables for this image (two passes, smaller file).
    pub optimize_huffman: bool,
    /// Insert a restart marker every this many MCUs (0 = none).
    pub restart_interval: u16,
    /// JFIF density. Default 1:1 aspect ratio.
    pub density: Density,
    /// Colour that transparent pixels are composited onto.
    pub background: [u8; 3],
    /// Write a one-component grayscale file even for colour input.
    pub grayscale: bool,
    /// ICC profile to embed (split into APP2 chunks).
    pub icc_profile: Option<Vec<u8>>,
    /// EXIF data to embed: a TIFF structure, with or without the leading
    /// `Exif\0\0`.
    pub exif: Option<Vec<u8>>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        EncodeOptions {
            quality: 75,
            subsampling: Subsampling::S420,
            optimize_huffman: false,
            restart_interval: 0,
            density: Density { units: 0, x: 1, y: 1 },
            background: [255, 255, 255],
            grayscale: false,
            icc_profile: None,
            exif: None,
        }
    }
}

/// Writes bits most significant first, with byte stuffing.
pub(crate) struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    pub fn new() -> Self {
        BitWriter {
            out: Vec::new(),
            acc: 0,
            n: 0,
        }
    }

    /// Appends the low `size` bits of `code` (size <= 24).
    #[inline]
    pub fn put(&mut self, code: u32, size: u32) {
        if size == 0 {
            return;
        }
        let code = u64::from(code) & ((1u64 << size) - 1);
        self.acc = (self.acc << size) | code;
        self.n += size;
        while self.n >= 8 {
            let b = (self.acc >> (self.n - 8)) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0);
            }
            self.n -= 8;
        }
        self.acc &= (1u64 << self.n) - 1;
    }

    /// Pads the last byte with one bits.
    pub fn pad(&mut self) {
        if self.n > 0 {
            let fill = 8 - self.n;
            self.put((1 << fill) - 1, fill);
        }
    }

    /// Appends a marker (no stuffing); the writer must be byte aligned.
    pub fn marker(&mut self, m: u8) {
        self.out.push(0xFF);
        self.out.push(m);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.pad();
        self.out
    }
}

/// Planes ready for the DCT: padded to whole MCUs, chroma already
/// downsampled.
struct Prepared {
    width: u16,
    height: u16,
    mcux: usize,
    mcuy: usize,
    /// (plane, plane width in samples, h, v) per component.
    planes: Vec<(Vec<u8>, usize, usize, usize)>,
}

fn check(img: &RawImage) -> Result<(usize, usize), Error> {
    if img.width == 0 || img.height == 0 || img.width > 65535 || img.height > 65535 {
        return Err(Error::BadInput(
            "JPEG images must be between 1 and 65,535 pixels on each side.".into(),
        ));
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let need = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(img.format.bytes()))
        .ok_or_else(|| Error::BadInput("The image is too large.".into()))?;
    if img.pixels.len() < need {
        return Err(Error::BadInput(format!(
            "The pixel buffer holds {} bytes but a {w} by {h} image needs {need}.",
            img.pixels.len()
        )));
    }
    Ok((w, h))
}

fn prepare(img: &RawImage, opts: &EncodeOptions) -> Result<Prepared, Error> {
    let (w, h) = check(img)?;
    let gray = opts.grayscale || img.format == PixelFormat::Gray;
    let (hmax, vmax) = if gray {
        (1, 1)
    } else {
        match opts.subsampling {
            Subsampling::S444 => (1, 1),
            Subsampling::S422 => (2, 1),
            Subsampling::S420 => (2, 2),
        }
    };
    let mcux = w.div_ceil(8 * hmax);
    let mcuy = h.div_ceil(8 * vmax);
    let pw = mcux * 8 * hmax;
    let ph = mcuy * 8 * vmax;
    let ncomp = if gray { 1 } else { 3 };
    let mut full: Vec<Vec<u8>> = (0..ncomp).map(|_| vec![0u8; pw * ph]).collect();
    let bpp = img.format.bytes();
    let bg = opts.background.map(u32::from);
    // Colour conversion of the real pixels, edge replication for padding.
    for y in 0..ph {
        let sy = y.min(h - 1);
        let src_row = &img.pixels[sy * w * bpp..(sy + 1) * w * bpp];
        for x in 0..pw {
            let sx = x.min(w - 1);
            let px = &src_row[sx * bpp..sx * bpp + bpp];
            let (r, g, b) = match img.format {
                PixelFormat::Gray => (px[0], px[0], px[0]),
                PixelFormat::Rgb => (px[0], px[1], px[2]),
                PixelFormat::Rgba => {
                    let a = u32::from(px[3]);
                    let mix = |c: u8, k: u32| ((u32::from(c) * a + k * (255 - a) + 127) / 255) as u8;
                    (mix(px[0], bg[0]), mix(px[1], bg[1]), mix(px[2], bg[2]))
                }
            };
            let at = y * pw + x;
            let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
            if img.format == PixelFormat::Gray {
                full[0][at] = r as u8;
            } else {
                full[0][at] = ((19595 * r + 38470 * g + 7471 * b + 32768) >> 16) as u8;
                if !gray {
                    full[1][at] = ((-11059 * r - 21709 * g + 32768 * b + (128 << 16) + 32767) >> 16) as u8;
                    full[2][at] = ((32768 * r - 27439 * g - 5329 * b + (128 << 16) + 32767) >> 16) as u8;
                }
            }
        }
    }
    let mut planes = Vec::with_capacity(ncomp);
    let mut it = full.into_iter();
    if let Some(y) = it.next() {
        planes.push((y, pw, hmax, vmax));
    }
    for c in it {
        planes.push((downsample(&c, pw, ph, hmax, vmax), pw / hmax, 1, 1));
    }
    Ok(Prepared {
        width: w as u16,
        height: h as u16,
        mcux,
        mcuy,
        planes,
    })
}

/// Box-filter downsampling with alternating rounding bias, so the average
/// rounding error is zero.
fn downsample(src: &[u8], pw: usize, ph: usize, hs: usize, vs: usize) -> Vec<u8> {
    if hs == 1 && vs == 1 {
        return src.to_vec();
    }
    let ow = pw / hs;
    let oh = ph / vs;
    let mut out = vec![0u8; ow * oh];
    for y in 0..oh {
        let mut bias = if vs == 2 { 1 } else { 0 };
        for x in 0..ow {
            let mut sum = 0u32;
            for dy in 0..vs {
                for dx in 0..hs {
                    sum += u32::from(src[(y * vs + dy) * pw + x * hs + dx]);
                }
            }
            out[y * ow + x] = if vs == 2 {
                ((sum + bias) >> 2) as u8
            } else {
                ((sum + bias) >> 1) as u8
            };
            bias ^= if vs == 2 { 3 } else { 1 };
        }
    }
    out
}

/// Quantised coefficients of every block, in zig-zag order, laid out MCU
/// by MCU in the order they are written.
fn transform(p: &Prepared, quant: &[[u16; 64]; 2]) -> Vec<[i16; 64]> {
    let blocks_per_mcu: usize = p.planes.iter().map(|c| c.2 * c.3).sum();
    let mut out = Vec::with_capacity(p.mcux * p.mcuy * blocks_per_mcu);
    let mut data = [0i32; 64];
    for my in 0..p.mcuy {
        for mx in 0..p.mcux {
            for (ci, (plane, stride, h, v)) in p.planes.iter().enumerate() {
                let q = &quant[ci.min(1)];
                for by in 0..*v {
                    for bx in 0..*h {
                        let x0 = (mx * h + bx) * 8;
                        let y0 = (my * v + by) * 8;
                        for r in 0..8 {
                            let row = &plane[(y0 + r) * stride + x0..(y0 + r) * stride + x0 + 8];
                            for (d, &s) in data[r * 8..r * 8 + 8].iter_mut().zip(row.iter()) {
                                *d = i32::from(s) - 128;
                            }
                        }
                        fdct_block(&mut data);
                        let mut zz = [0i16; 64];
                        for (k, &z) in ZIGZAG.iter().enumerate() {
                            let qv = i32::from(q[z]) << 3;
                            let c = data[z];
                            let v = if c < 0 { -((-c + (qv >> 1)) / qv) } else { (c + (qv >> 1)) / qv };
                            // Baseline limits: DC fits 11 bits, AC 10 bits.
                            let lim = if k == 0 { 2047 } else { 1023 };
                            zz[k] = v.clamp(-lim, lim) as i16;
                        }
                        out.push(zz);
                    }
                }
            }
        }
    }
    out
}

/// Number of bits needed for |v| (the magnitude category).
#[inline]
fn category(v: i32) -> u32 {
    32 - v.unsigned_abs().leading_zeros()
}

/// Receives the symbols and extra bits of the entropy-coded data.
trait Sink {
    fn symbol(&mut self, table: usize, sym: u8);
    fn bits(&mut self, value: u32, size: u32);
    fn restart(&mut self, n: u8);
}

/// Counts symbol frequencies for the optimised tables.
struct Counter {
    /// [luma DC, chroma DC, luma AC, chroma AC]
    freq: [[u32; 256]; 4],
}

impl Sink for Counter {
    fn symbol(&mut self, table: usize, sym: u8) {
        self.freq[table][usize::from(sym)] += 1;
    }
    fn bits(&mut self, _: u32, _: u32) {}
    fn restart(&mut self, _: u8) {}
}

struct Writer<'t> {
    w: BitWriter,
    tables: &'t [Huffman; 4],
}

impl Sink for Writer<'_> {
    #[inline]
    fn symbol(&mut self, table: usize, sym: u8) {
        let t = &self.tables[table];
        self.w.put(u32::from(t.code[usize::from(sym)]), u32::from(t.size[usize::from(sym)]));
    }
    #[inline]
    fn bits(&mut self, value: u32, size: u32) {
        self.w.put(value, size);
    }
    fn restart(&mut self, n: u8) {
        self.w.pad();
        self.w.marker(0xD0 + n);
    }
}

/// Walks every block producing Huffman symbols (F.1.2).
fn entropy<S: Sink>(p: &Prepared, blocks: &[[i16; 64]], restart: usize, sink: &mut S) {
    let per_mcu: Vec<usize> = p.planes.iter().map(|c| c.2 * c.3).collect();
    let mut pred = [0i32; 3];
    let mut it = blocks.iter();
    let total = p.mcux * p.mcuy;
    let mut rst = 0u8;
    for mcu in 0..total {
        if restart > 0 && mcu > 0 && mcu % restart == 0 {
            sink.restart(rst);
            rst = (rst + 1) % 8;
            pred = [0; 3];
        }
        for (ci, &n) in per_mcu.iter().enumerate() {
            let (dct, act) = if ci == 0 { (0, 2) } else { (1, 3) };
            for _ in 0..n {
                let Some(b) = it.next() else { return };
                let dc = i32::from(b[0]);
                let diff = dc - pred[ci];
                pred[ci] = dc;
                let s = category(diff);
                sink.symbol(dct, s as u8);
                if s > 0 {
                    let v = if diff < 0 { diff - 1 } else { diff };
                    sink.bits(v as u32, s);
                }
                let mut run = 0u32;
                for &c in &b[1..] {
                    if c == 0 {
                        run += 1;
                        continue;
                    }
                    while run > 15 {
                        sink.symbol(act, 0xF0);
                        run -= 16;
                    }
                    let c = i32::from(c);
                    let s = category(c);
                    sink.symbol(act, ((run << 4) | s) as u8);
                    let v = if c < 0 { c - 1 } else { c };
                    sink.bits(v as u32, s);
                    run = 0;
                }
                if run > 0 {
                    sink.symbol(act, 0x00);
                }
            }
        }
    }
}

fn segment(out: &mut Vec<u8>, marker: u8, payload: &[u8]) -> Result<(), Error> {
    let len =
        u16::try_from(payload.len() + 2).map_err(|_| Error::BadInput("A metadata block is too large for one JPEG segment.".into()))?;
    out.extend_from_slice(&[0xFF, marker]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

fn encode_prepared(p: &Prepared, opts: &EncodeOptions) -> Result<Vec<u8>, Error> {
    let q = opts.quality.clamp(1, 100);
    let quant = [scale_quant(&STD_LUMA_QUANT, q), scale_quant(&STD_CHROMA_QUANT, q)];
    let blocks = transform(p, &quant);
    let restart = usize::from(opts.restart_interval);
    let ncomp = p.planes.len();
    // Huffman tables: [DC luma, DC chroma, AC luma, AC chroma] as (bits, values).
    let specs: Vec<([u8; 16], Vec<u8>)> = if opts.optimize_huffman {
        let mut c = Counter { freq: [[0; 256]; 4] };
        entropy(p, &blocks, restart, &mut c);
        c.freq.iter().map(optimal_table).collect()
    } else {
        vec![
            (DC_LUMA_BITS, DC_VALUES.to_vec()),
            (DC_CHROMA_BITS, DC_VALUES.to_vec()),
            (AC_LUMA_BITS, AC_LUMA_VALUES.to_vec()),
            (AC_CHROMA_BITS, AC_CHROMA_VALUES.to_vec()),
        ]
    };
    let tables = [
        Huffman::new(&specs[0].0, &specs[0].1)?,
        Huffman::new(&specs[1].0, &specs[1].1)?,
        Huffman::new(&specs[2].0, &specs[2].1)?,
        Huffman::new(&specs[3].0, &specs[3].1)?,
    ];

    let mut out = Vec::with_capacity(blocks.len() * 16 + 1024);
    out.extend_from_slice(&[0xFF, 0xD8]);
    // JFIF APP0.
    let d = opts.density;
    let mut app0 = b"JFIF\0\x01\x01".to_vec();
    app0.push(d.units);
    app0.extend_from_slice(&d.x.max(1).to_be_bytes());
    app0.extend_from_slice(&d.y.max(1).to_be_bytes());
    app0.extend_from_slice(&[0, 0]);
    segment(&mut out, 0xE0, &app0)?;
    if let Some(exif) = &opts.exif {
        let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
        let mut p1 = b"Exif\0\0".to_vec();
        p1.extend_from_slice(tiff);
        segment(&mut out, 0xE1, &p1)?;
    }
    if let Some(icc) = &opts.icc_profile {
        const CHUNK: usize = 65535 - 2 - 14;
        let chunks: Vec<&[u8]> = icc.chunks(CHUNK).collect();
        let count = u8::try_from(chunks.len()).map_err(|_| Error::BadInput("The ICC profile is too large to embed.".into()))?;
        for (i, c) in chunks.iter().enumerate() {
            let mut p2 = b"ICC_PROFILE\0".to_vec();
            p2.push(i as u8 + 1);
            p2.push(count);
            p2.extend_from_slice(c);
            segment(&mut out, 0xE2, &p2)?;
        }
    }
    // DQT: both tables, 8-bit, zig-zag order.
    let mut dqt = Vec::with_capacity(130);
    for (i, t) in quant.iter().enumerate().take(ncomp.min(2)) {
        dqt.push(i as u8);
        dqt.extend(ZIGZAG.iter().map(|&z| t[z] as u8));
    }
    segment(&mut out, 0xDB, &dqt)?;
    // SOF0.
    let mut sof = vec![8];
    sof.extend_from_slice(&p.height.to_be_bytes());
    sof.extend_from_slice(&p.width.to_be_bytes());
    sof.push(ncomp as u8);
    for (i, c) in p.planes.iter().enumerate() {
        sof.push(i as u8 + 1);
        sof.push(((c.2 as u8) << 4) | c.3 as u8);
        sof.push(i.min(1) as u8);
    }
    segment(&mut out, 0xC0, &sof)?;
    // DHT.
    let mut dht = Vec::new();
    let used: &[(usize, u8)] = if ncomp == 1 {
        &[(0, 0x00), (2, 0x10)]
    } else {
        &[(0, 0x00), (1, 0x01), (2, 0x10), (3, 0x11)]
    };
    for &(i, id) in used {
        dht.push(id);
        dht.extend_from_slice(&specs[i].0);
        dht.extend_from_slice(&specs[i].1);
    }
    segment(&mut out, 0xC4, &dht)?;
    if restart > 0 {
        segment(&mut out, 0xDD, &opts.restart_interval.to_be_bytes())?;
    }
    // SOS.
    let mut sos = vec![ncomp as u8];
    for i in 0..ncomp {
        sos.push(i as u8 + 1);
        sos.push(if i == 0 { 0x00 } else { 0x11 });
    }
    sos.extend_from_slice(&[0, 63, 0]);
    segment(&mut out, 0xDA, &sos)?;
    let mut wr = Writer {
        w: BitWriter::new(),
        tables: &tables,
    };
    wr.w.out = out;
    entropy(p, &blocks, restart, &mut wr);
    let mut out = wr.w.finish();
    out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(out)
}

/// Encodes an image as a baseline JPEG.
pub fn encode(img: &RawImage, opts: &EncodeOptions) -> Result<Vec<u8>, Error> {
    let p = prepare(img, opts)?;
    encode_prepared(&p, opts)
}

/// The result of [`encode_to_size`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizedEncoding {
    /// The encoded file.
    pub bytes: Vec<u8>,
    /// The quality it was encoded at.
    pub quality: u8,
    /// False when even quality 1 was larger than the budget; `bytes` is
    /// then the smallest encoding, so the caller can scale the image down.
    pub fits: bool,
}

/// Finds the highest quality (at most `opts.quality`) whose output is no
/// larger than `max_bytes`, by bisection: at most about 9 encodes. Colour
/// conversion and downsampling run once.
pub fn encode_to_size(img: &RawImage, opts: &EncodeOptions, max_bytes: usize) -> Result<SizedEncoding, Error> {
    let p = prepare(img, opts)?;
    let mut o = opts.clone();
    let top = opts.quality.clamp(1, 100);
    o.quality = top;
    let best = encode_prepared(&p, &o)?;
    if best.len() <= max_bytes {
        return Ok(SizedEncoding {
            bytes: best,
            quality: top,
            fits: true,
        });
    }
    o.quality = 1;
    let smallest = encode_prepared(&p, &o)?;
    if smallest.len() > max_bytes || top == 1 {
        return Ok(SizedEncoding {
            fits: smallest.len() <= max_bytes,
            bytes: smallest,
            quality: 1,
        });
    }
    // Invariant: `lo` fits, `hi` doesn't.
    let (mut lo, mut hi) = (1u8, top);
    let mut found = smallest;
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        o.quality = mid;
        let b = encode_prepared(&p, &o)?;
        if b.len() <= max_bytes {
            lo = mid;
            found = b;
        } else {
            hi = mid;
        }
    }
    Ok(SizedEncoding {
        bytes: found,
        quality: lo,
        fits: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_writer_stuffs_and_pads() {
        let mut w = BitWriter::new();
        w.put(0xFF, 8);
        w.put(0b101, 3);
        assert_eq!(w.finish(), vec![0xFF, 0x00, 0b1011_1111]);
    }

    #[test]
    fn categories() {
        assert_eq!(category(0), 0);
        assert_eq!(category(1), 1);
        assert_eq!(category(-1), 1);
        assert_eq!(category(-2047), 11);
        assert_eq!(category(1023), 10);
    }

    #[test]
    fn downsample_box() {
        let src = [10, 20, 30, 40, 10, 20, 30, 40];
        assert_eq!(downsample(&src, 4, 2, 2, 2), vec![15, 35]);
        assert_eq!(downsample(&src, 4, 2, 2, 1), vec![15, 35, 15, 35]);
    }

    #[test]
    fn rejects_bad_input() {
        let px = [0u8; 12];
        let img = RawImage {
            pixels: &px,
            width: 0,
            height: 1,
            format: PixelFormat::Rgb,
        };
        assert!(encode(&img, &EncodeOptions::default()).is_err());
        let img = RawImage {
            pixels: &px,
            width: 3,
            height: 2,
            format: PixelFormat::Rgb,
        };
        assert!(encode(&img, &EncodeOptions::default()).is_err());
    }
}
