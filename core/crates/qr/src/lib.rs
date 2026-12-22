//! QR Code (model 2) encoder following ISO/IEC 18004.
//!
//! Turns text or bytes into a module matrix with the smallest version that
//! fits, an optimal mix of numeric, alphanumeric and byte segments, Reed-Solomon
//! error correction and the best of the eight masks. The matrix can be drawn as
//! a compact SVG string or as greyscale/RGBA pixels.
//!
//! ```
//! use tools_qr::{EcLevel, Options, QrCode, SvgOptions};
//!
//! let opts = Options { ec_level: EcLevel::M, ..Options::default() };
//! let qr = QrCode::encode_text("https://example.com", &opts).unwrap();
//! assert_eq!(qr.version(), 2);
//! assert_eq!(qr.size(), 25);
//! let svg = qr.to_svg(&SvgOptions::default());
//! assert!(svg.starts_with("<svg"));
//! ```

mod gf;
mod mask;
mod matrix;
pub mod raw;
mod render;
mod segment;
mod tables;

use std::fmt;

pub use render::{Bitmap, Color, PixelFormat, RenderOptions, SvgOptions};
pub use segment::{optimal_segments, optimal_segments_bytes, Mode, Segment, MAX_ECI};

use matrix::Matrix;
use segment::{total_bits, MAX_UNITS};

/// Smallest QR version.
pub const MIN_VERSION: u8 = 1;
/// Largest QR version.
pub const MAX_VERSION: u8 = 40;

/// Error correction level: how much of the symbol can be damaged and still read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum EcLevel {
    /// About 7 % of codewords can be restored.
    L,
    /// About 15 %.
    #[default]
    M,
    /// About 25 %.
    Q,
    /// About 30 %.
    H,
}

impl EcLevel {
    /// All levels from lowest to highest.
    pub const ALL: [EcLevel; 4] = [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H];

    /// Index 0..4 in the order L, M, Q, H.
    pub fn index(self) -> usize {
        self as usize
    }

    /// The two bits written in the format information (L=01, M=00, Q=11, H=10).
    pub fn format_bits(self) -> u32 {
        match self {
            EcLevel::L => 0b01,
            EcLevel::M => 0b00,
            EcLevel::Q => 0b11,
            EcLevel::H => 0b10,
        }
    }

    /// Parses "L", "M", "Q" or "H" (any case).
    pub fn parse(s: &str) -> Option<EcLevel> {
        match s.trim() {
            "L" | "l" => Some(EcLevel::L),
            "M" | "m" => Some(EcLevel::M),
            "Q" | "q" => Some(EcLevel::Q),
            "H" | "h" => Some(EcLevel::H),
            _ => None,
        }
    }

    fn letter(self) -> char {
        match self {
            EcLevel::L => 'L',
            EcLevel::M => 'M',
            EcLevel::Q => 'Q',
            EcLevel::H => 'H',
        }
    }
}

/// Errors from encoding or rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data does not fit the largest allowed version at the chosen level.
    DataTooLong {
        /// The level that was asked for.
        ec_level: EcLevel,
        /// The largest version that was allowed.
        max_version: u8,
    },
    /// An option is out of range; the text says which.
    InvalidOption(&'static str),
    /// A segment's content does not suit its mode; the text says how.
    InvalidSegment(&'static str),
    /// A colour string is not `#rgb`, `#rrggbb` or `#rrggbbaa`.
    InvalidColor,
    /// The requested image would be too large to hold in memory.
    ImageTooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::DataTooLong {
                ec_level,
                max_version,
            } => write!(
                f,
                "This is too long for one QR code at error correction level {} (up to version {}). Shorten the text or choose a lower error correction level.",
                ec_level.letter(),
                max_version
            ),
            Error::InvalidOption(msg) | Error::InvalidSegment(msg) => f.write_str(msg),
            Error::InvalidColor => f.write_str(
                "The colour is not a hex colour. Use a value like #000000 or #fff.",
            ),
            Error::ImageTooLarge => f.write_str(
                "The image would be too large. Choose a smaller size or quiet zone.",
            ),
        }
    }
}

impl std::error::Error for Error {}

/// Encoding options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Error correction level (the lowest one used; see `boost_ec_level`).
    pub ec_level: EcLevel,
    /// Smallest version to use (1..=40).
    pub min_version: u8,
    /// Largest version to use (1..=40, at least `min_version`).
    pub max_version: u8,
    /// Raise the level as far as it goes without needing a larger version.
    pub boost_ec_level: bool,
    /// Use this mask (0..=7) instead of the one with the lowest penalty.
    pub mask: Option<u8>,
    /// Put an ECI segment for UTF-8 (assignment 26) in front when the text
    /// has characters outside ASCII. Off by default: most phone readers
    /// already treat byte data as UTF-8, and the ECI costs 12 bits.
    pub utf8_eci: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            ec_level: EcLevel::M,
            min_version: MIN_VERSION,
            max_version: MAX_VERSION,
            boost_ec_level: false,
            mask: None,
            utf8_eci: false,
        }
    }
}

impl Options {
    fn validate(&self) -> Result<(), Error> {
        if !(MIN_VERSION..=MAX_VERSION).contains(&self.min_version) || !(MIN_VERSION..=MAX_VERSION).contains(&self.max_version) {
            return Err(Error::InvalidOption("The QR version must be between 1 and 40."));
        }
        if self.min_version > self.max_version {
            return Err(Error::InvalidOption("The smallest QR version must not be larger than the largest."));
        }
        if matches!(self.mask, Some(m) if m > 7) {
            return Err(Error::InvalidOption("The mask must be between 0 and 7."));
        }
        Ok(())
    }
}

/// A finished QR code symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    version: u8,
    ec_level: EcLevel,
    mask: u8,
    size: usize,
    modules: Vec<bool>,
}

impl QrCode {
    /// Encodes text with optimal segmentation. Byte segments hold UTF-8.
    pub fn encode_text(text: &str, opts: &Options) -> Result<QrCode, Error> {
        opts.validate()?;
        if text.chars().count() > MAX_UNITS {
            return Err(too_long(opts));
        }
        let eci = opts.utf8_eci && !text.is_ascii();
        Self::encode_with(opts, |v| {
            let mut segs = Vec::new();
            if eci {
                segs.push(Segment::Eci(26));
            }
            segs.extend(optimal_segments(text, v));
            segs
        })
    }

    /// Encodes raw bytes with optimal segmentation (bytes that are digits or
    /// alphanumeric characters may use those modes). `utf8_eci` is ignored.
    pub fn encode_bytes(data: &[u8], opts: &Options) -> Result<QrCode, Error> {
        opts.validate()?;
        if data.len() > MAX_UNITS {
            return Err(too_long(opts));
        }
        Self::encode_with(opts, |v| optimal_segments_bytes(data, v))
    }

    /// Encodes the given segments as they are. `utf8_eci` is ignored.
    pub fn encode_segments(segments: &[Segment], opts: &Options) -> Result<QrCode, Error> {
        opts.validate()?;
        for s in segments {
            s.validate()?;
            if s.char_count() > MAX_UNITS {
                return Err(too_long(opts));
            }
        }
        Self::encode_with(opts, |_| segments.to_vec())
    }

    fn encode_with(opts: &Options, mut segments_for: impl FnMut(u8) -> Vec<Segment>) -> Result<QrCode, Error> {
        let mut cache: [Option<Vec<Segment>>; 3] = [None, None, None];
        let mut found = None;
        for v in opts.min_version..=opts.max_version {
            let class = segment::version_class(v);
            let segs = cache[class].get_or_insert_with(|| segments_for(v));
            if let Some(bits) = total_bits(segs, v) {
                if bits <= tables::data_codewords(v as usize, opts.ec_level.index()) * 8 {
                    found = Some((v, bits, class));
                    break;
                }
            }
        }
        let (version, bits, class) = found.ok_or_else(|| too_long(opts))?;
        let mut level = opts.ec_level;
        if opts.boost_ec_level {
            for l in EcLevel::ALL {
                if l > level && bits <= tables::data_codewords(version as usize, l.index()) * 8 {
                    level = l;
                }
            }
        }
        let segs = cache[class].take().unwrap_or_default();
        let data = raw::data_codewords(&segs, version, level)?;
        let codewords = raw::interleave(&data, version, level)?;
        Ok(Self::from_codewords(version, level, &codewords, opts.mask))
    }

    /// Builds the symbol from interleaved codewords and picks the mask.
    fn from_codewords(version: u8, level: EcLevel, codewords: &[u8], mask: Option<u8>) -> QrCode {
        let mut m = Matrix::new(version);
        m.place_codewords(codewords);
        let chosen = match mask {
            Some(k) => k & 7,
            None => {
                let mut best = (u32::MAX, 0u8);
                let mut trial = m.clone();
                for k in 0..8u8 {
                    trial.dark.copy_from_slice(&m.dark);
                    trial.apply_mask(k);
                    trial.draw_format(level.format_bits(), k);
                    let score = mask::penalty(&trial.dark, trial.size);
                    if score < best.0 {
                        best = (score, k);
                    }
                }
                best.1
            }
        };
        m.apply_mask(chosen);
        m.draw_format(level.format_bits(), chosen);
        QrCode {
            version,
            ec_level: level,
            mask: chosen,
            size: m.size,
            modules: m.dark,
        }
    }

    /// Version 1..=40.
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The error correction level used (may be above the requested one when boosted).
    pub fn ec_level(&self) -> EcLevel {
        self.ec_level
    }

    /// The mask pattern used, 0..=7.
    pub fn mask(&self) -> u8 {
        self.mask
    }

    /// Modules per side, without quiet zone (21..=177).
    pub fn size(&self) -> usize {
        self.size
    }

    /// Whether module (x = column, y = row) is dark; false outside the symbol.
    pub fn get(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.modules.get(y * self.size + x).copied().unwrap_or(false)
    }

    /// All modules row by row, `true` for dark.
    pub fn modules(&self) -> &[bool] {
        &self.modules
    }

    /// The modules as rows with a light quiet zone of `margin` modules on
    /// every side (`margin` is capped at 64).
    pub fn to_matrix(&self, margin: usize) -> Vec<Vec<bool>> {
        let margin = margin.min(64);
        let n = self.size + 2 * margin;
        (0..n)
            .map(|y| {
                (0..n)
                    .map(|x| x >= margin && y >= margin && self.get(x - margin, y - margin))
                    .collect()
            })
            .collect()
    }

    /// Largest whole number of pixels per module so that the symbol with
    /// `margin` modules of quiet zone fits in `target` pixels (at least 1).
    pub fn scale_for(&self, target: u32, margin: u32) -> u32 {
        let n = (self.size as u64) + 2 * u64::from(margin);
        (u64::from(target) / n.max(1)).clamp(1, u64::from(u32::MAX)) as u32
    }
}

fn too_long(opts: &Options) -> Error {
    Error::DataTooLong {
        ec_level: opts.ec_level,
        max_version: opts.max_version,
    }
}
