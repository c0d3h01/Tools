//! The encoder.

use crate::chunk::write_chunk;
use crate::filter::{filter_row, FilterType, Pass, ADAM7};
use crate::meta::write_physical;
use crate::reduce::{candidates8, target16, Target};
use crate::{ColorType, Error, Metadata, PhysicalDims, Transparency, SIGNATURE};

/// Pixels to encode. Each variant holds `width × height` pixels row by row
/// with no padding; the slice length must match exactly.
#[derive(Debug, Clone, Copy)]
pub enum PixelsRef<'a> {
    /// Red, green, blue, alpha, 8 bits each.
    Rgba8(&'a [u8]),
    /// Red, green, blue, 8 bits each.
    Rgb8(&'a [u8]),
    /// Grey, 8 bits.
    Gray8(&'a [u8]),
    /// Grey and alpha, 8 bits each.
    GrayAlpha8(&'a [u8]),
    /// Red, green, blue, alpha, 16 bits each.
    Rgba16(&'a [u16]),
    /// Red, green, blue, 16 bits each.
    Rgb16(&'a [u16]),
    /// Grey, 16 bits.
    Gray16(&'a [u16]),
    /// Grey and alpha, 16 bits each.
    GrayAlpha16(&'a [u16]),
    /// Palette indices with an RGBA palette of 1 to 256 entries.
    Indexed {
        /// One index per pixel.
        indices: &'a [u8],
        /// The colours.
        palette: &'a [[u8; 4]],
    },
}

/// An image to encode.
#[derive(Debug, Clone, Copy)]
pub struct ImageRef<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: PixelsRef<'a>,
}

/// How rows are filtered before compression.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FilterStrategy {
    /// No filter for palette and sub-byte images, [`FilterStrategy::MinSumAbs`]
    /// otherwise. Fast and usually close to the best.
    #[default]
    Auto,
    /// The same filter on every row.
    Fixed(FilterType),
    /// Per row, the filter whose output has the smallest sum of absolute
    /// values (bytes read as signed).
    MinSumAbs,
    /// Per row, the filter whose output has the lowest byte entropy.
    Entropy,
    /// Compress with every strategy and the two best colour layouts and keep
    /// the smallest file. About 14 times slower than `Auto`.
    BruteForce,
}

/// Options for [`encode`].
#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions<'a> {
    /// zlib level, 0 (store) to 9 (smallest).
    pub level: u8,
    /// Row filter choice.
    pub filter: FilterStrategy,
    /// Pick the smallest lossless layout (drop unused alpha, grey, palette,
    /// lower bit depth, 16 to 8 bits). Off writes the input layout as is.
    pub reduce: bool,
    /// Set the colour of fully transparent pixels to black first. Invisible,
    /// and often smaller, but the stored colour under transparency changes.
    pub clear_transparent: bool,
    /// Write with the Adam7 interlace (bigger; lets viewers show a preview).
    pub interlace: bool,
    /// Pixel density to record; overrides `metadata.physical`.
    pub physical: Option<PhysicalDims>,
    /// Metadata chunks to write.
    pub metadata: Option<&'a Metadata>,
}

impl Default for EncodeOptions<'_> {
    fn default() -> Self {
        EncodeOptions {
            level: 6,
            filter: FilterStrategy::Auto,
            reduce: true,
            clear_transparent: false,
            interlace: false,
            physical: None,
            metadata: None,
        }
    }
}

fn check_len(len: usize, w: u32, h: u32, ch: usize) -> Result<usize, Error> {
    if w == 0 || h == 0 || w > 0x7FFF_FFFF || h > 0x7FFF_FFFF {
        return Err(Error::BadInput("the width and height must be at least 1"));
    }
    let n = (w as usize).checked_mul(h as usize).ok_or(Error::TooLarge)?;
    if n.checked_mul(ch) != Some(len) {
        return Err(Error::BadInput("the pixel buffer does not match the width and height"));
    }
    Ok(n)
}

/// RGBA8 view of 8-bit or indexed input.
fn to_rgba8(px: PixelsRef<'_>, n: usize) -> Result<Vec<u8>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(n * 4).map_err(|_| Error::TooLarge)?;
    match px {
        PixelsRef::Rgba8(d) => v.extend_from_slice(d),
        PixelsRef::Rgb8(d) => d.chunks_exact(3).for_each(|p| v.extend_from_slice(&[p[0], p[1], p[2], 255])),
        PixelsRef::Gray8(d) => d.iter().for_each(|&g| v.extend_from_slice(&[g, g, g, 255])),
        PixelsRef::GrayAlpha8(d) => d.chunks_exact(2).for_each(|p| v.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
        PixelsRef::Indexed { indices, palette } => {
            for &i in indices {
                let c = palette
                    .get(i as usize)
                    .ok_or(Error::BadInput("an index is past the end of the palette"))?;
                v.extend_from_slice(c);
            }
        }
        _ => return Err(Error::BadInput("not 8-bit pixels")),
    }
    Ok(v)
}

fn to_rgba16(px: PixelsRef<'_>, n: usize) -> Result<Vec<[u16; 4]>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::TooLarge)?;
    match px {
        PixelsRef::Rgba16(d) => v.extend(d.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]])),
        PixelsRef::Rgb16(d) => v.extend(d.chunks_exact(3).map(|p| [p[0], p[1], p[2], 65535])),
        PixelsRef::Gray16(d) => v.extend(d.iter().map(|&g| [g, g, g, 65535])),
        PixelsRef::GrayAlpha16(d) => v.extend(d.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]])),
        _ => return Err(Error::BadInput("not 16-bit pixels")),
    }
    Ok(v)
}

/// The input written exactly as given (no reduction).
fn as_is(px: PixelsRef<'_>) -> Result<Target, Error> {
    let t = |color_type, bit_depth, px: Vec<u8>| Target {
        color_type,
        bit_depth,
        palette: None,
        trns: None,
        px,
    };
    let be = |d: &[u16]| d.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    Ok(match px {
        PixelsRef::Rgba8(d) => t(ColorType::Rgba, 8, d.to_vec()),
        PixelsRef::Rgb8(d) => t(ColorType::Rgb, 8, d.to_vec()),
        PixelsRef::Gray8(d) => t(ColorType::Gray, 8, d.to_vec()),
        PixelsRef::GrayAlpha8(d) => t(ColorType::GrayAlpha, 8, d.to_vec()),
        PixelsRef::Rgba16(d) => t(ColorType::Rgba, 16, be(d)),
        PixelsRef::Rgb16(d) => t(ColorType::Rgb, 16, be(d)),
        PixelsRef::Gray16(d) => t(ColorType::Gray, 16, be(d)),
        PixelsRef::GrayAlpha16(d) => t(ColorType::GrayAlpha, 16, be(d)),
        PixelsRef::Indexed { indices, palette } => {
            if palette.is_empty() || palette.len() > 256 {
                return Err(Error::BadInput("a palette needs 1 to 256 colours"));
            }
            if indices.iter().any(|&i| i as usize >= palette.len()) {
                return Err(Error::BadInput("an index is past the end of the palette"));
            }
            let last = palette.iter().rposition(|c| c[3] < 255);
            let trns = last.map(|l| Transparency::Palette(palette[..=l].iter().map(|c| c[3]).collect()));
            Target {
                color_type: ColorType::Indexed,
                bit_depth: 8,
                palette: Some(palette.to_vec()),
                trns,
                px: indices.to_vec(),
            }
        }
    })
}

/// Packs the pixels of one Adam7 pass (or the whole image) into rows.
fn pack(t: &Target, w: u32, p: &Pass, pw: u32, ph: u32, out: &mut Vec<u8>, rb: usize) {
    let stride = t.stride();
    let d = t.bit_depth as usize;
    for py in 0..ph {
        let y = (p.y0 + py * p.dy) as usize;
        let base = y * w as usize;
        if d >= 8 {
            for i in 0..pw as usize {
                let x = p.x0 as usize + i * p.dx as usize;
                let at = (base + x) * stride;
                out.extend_from_slice(t.px.get(at..at + stride).unwrap_or(&[]));
            }
        } else {
            let per = 8 / d;
            let start = out.len();
            let mut byte = 0u8;
            let mut k = 0;
            for i in 0..pw as usize {
                let x = p.x0 as usize + i * p.dx as usize;
                let v = t.px.get(base + x).copied().unwrap_or(0);
                byte |= v << (8 - d * (k + 1));
                k += 1;
                if k == per {
                    out.push(byte);
                    byte = 0;
                    k = 0;
                }
            }
            if k > 0 {
                out.push(byte);
            }
            debug_assert_eq!(out.len() - start, rb);
        }
    }
}

#[derive(Clone, Copy)]
enum RowPick {
    Fixed(FilterType),
    MinSumAbs,
    Entropy,
}

fn sum_abs(b: &[u8]) -> u64 {
    b.iter().map(|&v| u64::from((v as i8).unsigned_abs())).sum()
}

fn entropy(b: &[u8]) -> f64 {
    let mut h = [0u32; 256];
    for &v in b {
        h[v as usize] += 1;
    }
    let n = b.len() as f64;
    h.iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let c = f64::from(c);
            -c * (c / n).log2()
        })
        .sum()
}

/// Filters packed rows (`rb` bytes each) into `out` with a filter byte per row.
fn filter_rows(rows: &[u8], rb: usize, bpp: usize, pick: RowPick, out: &mut Vec<u8>) {
    if rb == 0 {
        return;
    }
    let zero = vec![0u8; rb];
    let mut trial = Vec::with_capacity(rb);
    let mut best = Vec::with_capacity(rb);
    for (i, row) in rows.chunks_exact(rb).enumerate() {
        let prev = if i == 0 { &zero[..] } else { &rows[(i - 1) * rb..i * rb] };
        match pick {
            RowPick::Fixed(ft) => {
                out.push(ft.code());
                filter_row(ft, row, prev, bpp, out);
            }
            RowPick::MinSumAbs | RowPick::Entropy => {
                let mut best_ft = FilterType::None;
                let mut best_score = f64::INFINITY;
                for ft in FilterType::ALL {
                    trial.clear();
                    filter_row(ft, row, prev, bpp, &mut trial);
                    let s = match pick {
                        RowPick::MinSumAbs => sum_abs(&trial) as f64,
                        _ => entropy(&trial),
                    };
                    if s < best_score {
                        best_score = s;
                        best_ft = ft;
                        std::mem::swap(&mut best, &mut trial);
                    }
                }
                out.push(best_ft.code());
                out.extend_from_slice(&best);
            }
        }
    }
}

/// The filtered, uncompressed image data for a target.
fn raw_data(t: &Target, w: u32, h: u32, interlace: bool, pick: RowPick) -> Result<Vec<u8>, Error> {
    let header = t.header(w, h, interlace);
    let size = header.raw_size().ok_or(Error::TooLarge)?;
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| Error::TooLarge)?;
    let bpp = header.filter_bpp();
    let full = Pass {
        x0: 0,
        y0: 0,
        dx: 1,
        dy: 1,
    };
    let passes: &[Pass] = if interlace { &ADAM7 } else { std::slice::from_ref(&full) };
    let mut rows = Vec::new();
    for p in passes {
        let (pw, ph) = p.size(w, h);
        if pw == 0 || ph == 0 {
            continue;
        }
        let rb = header.row_bytes(pw).ok_or(Error::TooLarge)?;
        rows.clear();
        rows.try_reserve(rb * ph as usize).map_err(|_| Error::TooLarge)?;
        pack(t, w, p, pw, ph, &mut rows, rb);
        filter_rows(&rows, rb, bpp, pick, &mut out);
    }
    Ok(out)
}

fn assemble(t: &Target, w: u32, h: u32, opts: &EncodeOptions<'_>, zdata: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(zdata.len() + 1024);
    out.extend_from_slice(&SIGNATURE);
    write_chunk(&mut out, b"IHDR", &t.header(w, h, opts.interlace).to_bytes());
    if let Some(m) = opts.metadata {
        m.write_before_palette(&mut out, opts.level);
    }
    if let Some(p) = &t.palette {
        let rgb: Vec<u8> = p.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
        write_chunk(&mut out, b"PLTE", &rgb);
    }
    match &t.trns {
        Some(Transparency::Palette(a)) => {
            let end = a.iter().rposition(|&v| v < 255).map_or(0, |i| i + 1);
            if end > 0 {
                write_chunk(&mut out, b"tRNS", &a[..end]);
            }
        }
        Some(Transparency::Gray(g)) => write_chunk(&mut out, b"tRNS", &g.to_be_bytes()),
        Some(Transparency::Rgb(r, g, b)) => {
            let mut d = Vec::with_capacity(6);
            for v in [r, g, b] {
                d.extend(v.to_be_bytes());
            }
            write_chunk(&mut out, b"tRNS", &d);
        }
        None => {}
    }
    match (opts.physical, opts.metadata) {
        (Some(p), Some(m)) => {
            write_physical(&mut out, p);
            let m = Metadata {
                physical: None,
                ..m.clone()
            };
            m.write_after_palette(&mut out, opts.level);
        }
        (Some(p), None) => write_physical(&mut out, p),
        (None, Some(m)) => m.write_after_palette(&mut out, opts.level),
        (None, None) => {}
    }
    for part in zdata.chunks(1 << 20) {
        write_chunk(&mut out, b"IDAT", part);
    }
    if zdata.is_empty() {
        write_chunk(&mut out, b"IDAT", &[]);
    }
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn t_raw_size(targets: &[Target], w: u32, h: u32, interlace: bool) -> usize {
    targets.first().and_then(|t| t.header(w, h, interlace).raw_size()).unwrap_or(0)
}

/// Encodes pixels as a PNG.
///
/// ```no_run
/// use tools_png::{encode, EncodeOptions, ImageRef, PixelsRef};
/// let rgba = vec![255u8; 4 * 16 * 16];
/// let png = encode(
///     &ImageRef { width: 16, height: 16, pixels: PixelsRef::Rgba8(&rgba) },
///     &EncodeOptions::default(),
/// )?;
/// # Ok::<(), tools_png::Error>(())
/// ```
pub fn encode(img: &ImageRef<'_>, opts: &EncodeOptions<'_>) -> Result<Vec<u8>, Error> {
    let (w, h) = (img.width, img.height);
    let (len, ch) = match img.pixels {
        PixelsRef::Rgba8(d) => (d.len(), 4),
        PixelsRef::Rgb8(d) => (d.len(), 3),
        PixelsRef::Gray8(d) => (d.len(), 1),
        PixelsRef::GrayAlpha8(d) => (d.len(), 2),
        PixelsRef::Rgba16(d) => (d.len(), 4),
        PixelsRef::Rgb16(d) => (d.len(), 3),
        PixelsRef::Gray16(d) => (d.len(), 1),
        PixelsRef::GrayAlpha16(d) => (d.len(), 2),
        PixelsRef::Indexed { indices, .. } => (indices.len(), 1),
    };
    let n = check_len(len, w, h, ch)?;
    if let PixelsRef::Indexed { palette, .. } = img.pixels {
        if palette.is_empty() || palette.len() > 256 {
            return Err(Error::BadInput("a palette needs 1 to 256 colours"));
        }
    }
    let brute = opts.filter == FilterStrategy::BruteForce;
    let sixteen = matches!(
        img.pixels,
        PixelsRef::Rgba16(_) | PixelsRef::Rgb16(_) | PixelsRef::Gray16(_) | PixelsRef::GrayAlpha16(_)
    );
    let targets: Vec<Target> = if !opts.reduce && !opts.clear_transparent {
        vec![as_is(img.pixels)?]
    } else if sixteen {
        let mut px = to_rgba16(img.pixels, n)?;
        if opts.clear_transparent {
            px.iter_mut().filter(|p| p[3] == 0).for_each(|p| *p = [0; 4]);
        }
        if !opts.reduce {
            let px = px.iter().flat_map(|p| p.iter().flat_map(|v| v.to_be_bytes())).collect();
            vec![Target {
                color_type: ColorType::Rgba,
                bit_depth: 16,
                palette: None,
                trns: None,
                px,
            }]
        } else if px.iter().all(|p| p.iter().all(|v| v % 257 == 0)) {
            let px8: Vec<u8> = px.iter().flat_map(|p| p.map(|v| (v / 257) as u8)).collect();
            candidates8(&px8, if brute { 2 } else { 1 })?
        } else {
            vec![target16(&px)?]
        }
    } else {
        let mut px = to_rgba8(img.pixels, n)?;
        if opts.clear_transparent {
            px.chunks_exact_mut(4).filter(|p| p[3] == 0).for_each(|p| p.fill(0));
        }
        if opts.reduce {
            candidates8(&px, if brute { 2 } else { 1 })?
        } else {
            vec![Target {
                color_type: ColorType::Rgba,
                bit_depth: 8,
                palette: None,
                trns: None,
                px,
            }]
        }
    };

    let picks_for = |t: &Target| -> Vec<RowPick> {
        match opts.filter {
            FilterStrategy::Fixed(f) => vec![RowPick::Fixed(f)],
            FilterStrategy::MinSumAbs => vec![RowPick::MinSumAbs],
            FilterStrategy::Entropy => vec![RowPick::Entropy],
            FilterStrategy::Auto => {
                if t.palette.is_some() || t.bit_depth < 8 {
                    vec![RowPick::Fixed(FilterType::None)]
                } else {
                    vec![RowPick::MinSumAbs]
                }
            }
            FilterStrategy::BruteForce => {
                let mut v: Vec<RowPick> = FilterType::ALL.iter().map(|&f| RowPick::Fixed(f)).collect();
                v.push(RowPick::MinSumAbs);
                v.push(RowPick::Entropy);
                v
            }
        }
    };
    let level = opts.level.min(9);
    let raw_guess = t_raw_size(&targets, w, h, opts.interlace);
    let tries: usize = targets.iter().map(|t| picks_for(t).len()).sum();
    // Strategies rank the same at a fast level, so only the winner is
    // compressed in full. Icons are quick enough to try each one in full.
    let trial_level = if tries > 1 && raw_guess > (64 << 10) { level.min(3) } else { level };
    let mut best: Option<(usize, usize, Vec<u8>, Vec<u8>)> = None; // target, size, raw, zlib
    for (ti, t) in targets.iter().enumerate() {
        for pick in picks_for(t) {
            let raw = raw_data(t, w, h, opts.interlace, pick)?;
            let z = tools_flate::zlib_compress(&raw, trial_level);
            if best.as_ref().is_none_or(|b| z.len() < b.1) {
                let keep_raw = if trial_level == level { Vec::new() } else { raw };
                best = Some((ti, z.len(), keep_raw, z));
            }
        }
    }
    let Some((ti, _, raw, z)) = best else {
        return Err(Error::BadInput("nothing to encode"));
    };
    let zdata = if trial_level == level {
        z
    } else {
        tools_flate::zlib_compress(&raw, level)
    };
    let t = targets.get(ti).ok_or(Error::BadInput("nothing to encode"))?;
    Ok(assemble(t, w, h, opts, &zdata))
}
