//! Tag numbers this crate reads or writes (TIFF 6.0 and common extensions).

/// Kind of image in this directory (bit 0: reduced resolution, bit 1: page of
/// a multipage image, bit 2: transparency mask).
pub const NEW_SUBFILE_TYPE: u16 = 254;
/// Older form of [`NEW_SUBFILE_TYPE`].
pub const SUBFILE_TYPE: u16 = 255;
/// Image width in pixels.
pub const IMAGE_WIDTH: u16 = 256;
/// Image height in pixels.
pub const IMAGE_LENGTH: u16 = 257;
/// Bits per sample, one value per sample.
pub const BITS_PER_SAMPLE: u16 = 258;
/// Compression scheme.
pub const COMPRESSION: u16 = 259;
/// Colour space of the image data.
pub const PHOTOMETRIC_INTERPRETATION: u16 = 262;
/// Bit order within a byte (1 = MSB first, 2 = LSB first).
pub const FILL_ORDER: u16 = 266;
/// Byte offsets of the strips.
pub const STRIP_OFFSETS: u16 = 273;
/// Orientation of the image (1–8).
pub const ORIENTATION: u16 = 274;
/// Samples per pixel.
pub const SAMPLES_PER_PIXEL: u16 = 277;
/// Rows in each strip.
pub const ROWS_PER_STRIP: u16 = 278;
/// Compressed byte count of each strip.
pub const STRIP_BYTE_COUNTS: u16 = 279;
/// Horizontal resolution.
pub const X_RESOLUTION: u16 = 282;
/// Vertical resolution.
pub const Y_RESOLUTION: u16 = 283;
/// 1 = chunky, 2 = planar.
pub const PLANAR_CONFIGURATION: u16 = 284;
/// Group 3 options.
pub const T4_OPTIONS: u16 = 292;
/// Group 4 options.
pub const T6_OPTIONS: u16 = 293;
/// 1 = none, 2 = inch, 3 = centimetre.
pub const RESOLUTION_UNIT: u16 = 296;
/// Name and version of the writing software.
pub const SOFTWARE: u16 = 305;
/// Differencing predictor.
pub const PREDICTOR: u16 = 317;
/// Palette: all red, then all green, then all blue values.
pub const COLOR_MAP: u16 = 320;
/// Tile width in pixels.
pub const TILE_WIDTH: u16 = 322;
/// Tile height in pixels.
pub const TILE_LENGTH: u16 = 323;
/// Byte offsets of the tiles.
pub const TILE_OFFSETS: u16 = 324;
/// Compressed byte count of each tile.
pub const TILE_BYTE_COUNTS: u16 = 325;
/// Offsets of child IFDs (ignored by the reader).
pub const SUB_IFDS: u16 = 330;
/// Ink set for separated images (1 = CMYK).
pub const INK_SET: u16 = 332;
/// Meaning of the extra samples.
pub const EXTRA_SAMPLES: u16 = 338;
/// Sample format (1 = unsigned, 2 = signed, 3 = IEEE float).
pub const SAMPLE_FORMAT: u16 = 339;
/// JPEG tables for compression 7: an abbreviated JPEG stream holding the
/// quantisation and Huffman tables that the strips or tiles leave out.
pub const JPEG_TABLES: u16 = 347;
/// Old-style JPEG (compression 6): offset of a JPEG interchange stream.
pub const JPEG_INTERCHANGE_FORMAT: u16 = 513;
/// Old-style JPEG: length of that stream.
pub const JPEG_INTERCHANGE_FORMAT_LENGTH: u16 = 514;
/// Luma coefficients for YCbCr.
pub const YCBCR_COEFFICIENTS: u16 = 529;
/// Chroma subsampling factors (horizontal, vertical).
pub const YCBCR_SUB_SAMPLING: u16 = 530;
/// Chroma positioning (1 = centred, 2 = cosited).
pub const YCBCR_POSITIONING: u16 = 531;
/// Reference black and white codes.
pub const REFERENCE_BLACK_WHITE: u16 = 532;
