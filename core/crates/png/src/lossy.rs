//! Lossy PNG (palette quantization) and whole-file optimization.

use crate::{
    decode, encode, quantize, strip_metadata, DecodeOptions, EncodeOptions, Error, FilterStrategy, ImageRef, Metadata, Output, Pixels,
    PixelsRef, QuantizeOptions, StripOptions,
};

/// The palette size for a quality setting from 0 to 1, as the image tools
/// use it: 0.95 and above stays lossless (`None`), 0.8 and above gives 256
/// colours, 0.6 and above 128, anything lower 64.
pub fn colors_for_quality(quality: f32) -> Option<u16> {
    if quality.is_nan() || quality >= 0.95 {
        None
    } else if quality >= 0.8 {
        Some(256)
    } else if quality >= 0.6 {
        Some(128)
    } else {
        Some(64)
    }
}

/// Options for [`encode_lossy`].
#[derive(Debug, Clone, Copy)]
pub struct LossyOptions<'a> {
    /// Most palette colours, 2 to 256.
    pub max_colors: u16,
    /// Dithering strength, 0 to 1.
    pub dither: f32,
    /// k-means refinement passes.
    pub iterations: u8,
    /// zlib level, 0 to 9.
    pub level: u8,
    /// Row filter choice; `BruteForce` gives the smallest file.
    pub filter: FilterStrategy,
    /// Metadata chunks to write.
    pub metadata: Option<&'a Metadata>,
    /// Also encode the pixels losslessly and keep that when it is no
    /// bigger (images with few colours or smooth gradients sometimes are).
    pub prefer_lossless: bool,
}

impl Default for LossyOptions<'_> {
    fn default() -> Self {
        LossyOptions {
            max_colors: 256,
            dither: 0.5,
            iterations: 6,
            level: 9,
            filter: FilterStrategy::BruteForce,
            metadata: None,
            prefer_lossless: true,
        }
    }
}

/// Quantizes RGBA8 pixels to a palette and writes the smallest PNG for it.
/// Transparency and fully transparent pixels are kept. With
/// `prefer_lossless`, a lossless encoding is returned instead when it is no
/// bigger (searched with `filter` up to 1 megapixel, the quick filter choice
/// above that).
pub fn encode_lossy(rgba: &[u8], width: u32, height: u32, opts: &LossyOptions<'_>) -> Result<Vec<u8>, Error> {
    let q = quantize(
        rgba,
        width,
        height,
        &QuantizeOptions {
            max_colors: opts.max_colors,
            dither: opts.dither,
            iterations: opts.iterations,
        },
    )?;
    let eopts = EncodeOptions {
        level: opts.level,
        filter: opts.filter,
        reduce: true,
        clear_transparent: true,
        interlace: false,
        physical: None,
        metadata: opts.metadata,
    };
    let lossy = encode(
        &ImageRef {
            width,
            height,
            pixels: PixelsRef::Indexed {
                indices: &q.indices,
                palette: &q.palette,
            },
        },
        &eopts,
    )?;
    if q.exact || !opts.prefer_lossless {
        return Ok(lossy);
    }
    let image = ImageRef {
        width,
        height,
        pixels: PixelsRef::Rgba8(rgba),
    };
    // Most photos are several times larger without a palette. A quick try
    // shows that, and saves the slow search for images where it is close.
    if rgba.len() > 256 << 10 {
        let quick = encode(
            &image,
            &EncodeOptions {
                level: opts.level.min(3),
                filter: FilterStrategy::Auto,
                ..eopts
            },
        )?;
        if quick.len() / 2 > lossy.len() {
            return Ok(lossy);
        }
    }
    let lossless = encode(
        &image,
        // Full search for small images; the quick filter choice for big ones.
        &EncodeOptions {
            filter: if rgba.len() <= 4 << 20 { opts.filter } else { FilterStrategy::Auto },
            ..eopts
        },
    )?;
    Ok(if lossless.len() <= lossy.len() { lossless } else { lossy })
}

/// Options for [`optimize`].
#[derive(Debug, Clone, Copy)]
pub struct OptimizeOptions {
    /// Quantize to at most this many colours; `None` keeps every pixel exact.
    pub max_colors: Option<u16>,
    /// Dithering strength when quantizing, 0 to 1.
    pub dither: f32,
    /// zlib level, 0 to 9.
    pub level: u8,
    /// Try every filter strategy and colour layout and keep the smallest.
    pub brute_force: bool,
    /// Keep text, EXIF and the timestamp. Colour chunks (gamma, ICC
    /// profile, sRGB, chromaticities) and pixel density are always kept.
    pub keep_metadata: bool,
    /// Set the colour under fully transparent pixels to black (invisible).
    pub clear_transparent: bool,
    /// Read damaged files as far as possible.
    pub lenient: bool,
}

impl Default for OptimizeOptions {
    fn default() -> Self {
        OptimizeOptions {
            max_colors: None,
            dither: 0.5,
            level: 9,
            brute_force: true,
            keep_metadata: false,
            clear_transparent: true,
            lenient: false,
        }
    }
}

/// The result of [`optimize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Optimized {
    /// The new file (or the original, possibly without metadata).
    pub bytes: Vec<u8>,
    /// Re-encoding did not help, so the original image data was kept.
    pub kept_original: bool,
}

/// Re-encodes a PNG as small as possible, optionally quantizing it. Never
/// returns a bigger file than it was given: when re-encoding does not help,
/// the original comes back (without metadata chunks unless
/// `keep_metadata`). Animated PNGs are never re-encoded.
pub fn optimize(png: &[u8], opts: &OptimizeOptions) -> Result<Optimized, Error> {
    let fallback = || -> Vec<u8> {
        if opts.keep_metadata {
            return png.to_vec();
        }
        match strip_metadata(png, &StripOptions { lenient: opts.lenient }) {
            Ok(s) if s.bytes.len() <= png.len() => s.bytes,
            _ => png.to_vec(),
        }
    };
    let lossy = opts.max_colors.is_some();
    let dopts = DecodeOptions {
        output: if lossy { Output::Rgba8 } else { Output::Rgba16 },
        lenient: opts.lenient,
        ..DecodeOptions::default()
    };
    let img = decode(png, &dopts)?;
    if img.metadata.animated {
        return Ok(Optimized {
            bytes: fallback(),
            kept_original: true,
        });
    }
    let meta = if opts.keep_metadata {
        img.metadata.clone()
    } else {
        img.metadata.colour_only()
    };
    let meta_ref = (meta != Metadata::default()).then_some(&meta);
    let filter = if opts.brute_force {
        FilterStrategy::BruteForce
    } else {
        FilterStrategy::Auto
    };
    let (w, h) = (img.header.width, img.header.height);
    let bytes = match (&img.pixels, opts.max_colors) {
        (Pixels::U8(rgba), Some(colors)) => encode_lossy(
            rgba,
            w,
            h,
            &LossyOptions {
                max_colors: colors,
                dither: opts.dither,
                iterations: 6,
                level: opts.level,
                filter,
                metadata: meta_ref,
                prefer_lossless: true,
            },
        )?,
        (Pixels::U16(rgba), None) => encode(
            &ImageRef {
                width: w,
                height: h,
                pixels: PixelsRef::Rgba16(rgba),
            },
            &EncodeOptions {
                level: opts.level,
                filter,
                reduce: true,
                clear_transparent: opts.clear_transparent,
                interlace: false,
                physical: None,
                metadata: meta_ref,
            },
        )?,
        _ => return Err(Error::BadInput("unexpected pixel layout")),
    };
    let fb = fallback();
    if bytes.len() < fb.len() {
        Ok(Optimized {
            bytes,
            kept_original: false,
        })
    } else {
        Ok(Optimized {
            bytes: fb,
            kept_original: true,
        })
    }
}
