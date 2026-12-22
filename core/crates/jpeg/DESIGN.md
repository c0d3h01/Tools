# tools-jpeg design

A JPEG (ITU-T T.81 | ISO/IEC 10918-1) decoder, a baseline encoder, and
lossless metadata helpers, written from scratch for the Tools site. It is
compiled to WebAssembly and is used by:

- the PDF crate and the PDF page renderer, for `DCTDecode` streams (which are
  often CMYK or YCCK);
- the image tools (compress, convert, resize, rotate), for decoding and
  re-encoding photos;
- the "remove metadata" tool, which rewrites segments without touching pixels.

## Scope

Does:

- Decode baseline (SOF0), extended sequential 8-bit Huffman (SOF1) and
  progressive Huffman (SOF2) JPEGs: 1, 3 or 4 components, any sampling
  factors 1 to 4 (including odd ones such as 3x1 or 4:4:0), 8- and 16-bit
  quantisation tables, restart intervals, interleaved and non-interleaved
  scans, spectral selection and successive approximation (DC and AC, first
  and refinement scans, EOB runs).
- Read metadata: JFIF density, EXIF (raw TIFF bytes and the orientation tag),
  ICC profile chunks reassembled in sequence order, Adobe APP14 transform
  flag, COM comments.
- Colour: YCbCr to RGB, grayscale, RGB without transform, CMYK and YCCK.
  CMYK is returned as stored (Adobe files store it inverted); a helper turns
  CMYK into RGB.
- Be lenient with damaged files: a bad Huffman code, a missing restart marker
  or a truncated file never aborts the decode. The damaged restart interval
  is abandoned, the decoder resynchronises on the next RSTn marker, blocks
  that were never decoded stay at zero (mid-grey), and the image comes back
  with warnings. A strict option turns warnings into errors.
- Encode baseline sequential JPEG from gray, RGB or RGBA (alpha composited on
  a background colour), quality 1 to 100 scaling of the Annex K tables, 4:4:4,
  4:2:2 or 4:2:0 subsampling, optional two-pass optimised Huffman tables,
  optional restart interval, JFIF APP0 with density, optional EXIF and ICC
  passthrough. A helper searches for the highest quality that fits a byte
  budget (the "target size" option of the compress tool).
- Lossless helpers: read the header and EXIF orientation without decoding,
  strip metadata segments (EXIF, XMP, IPTC, comments, unknown APPn) while
  keeping JFIF, ICC and Adobe, and set or remove the orientation tag. The
  entropy-coded data is copied byte for byte.

Doesn't:

- 12-bit precision, lossless (SOF3), hierarchical (SOF5-7) and arithmetic
  coded (SOF9-11, SOF13-15) JPEGs: these return `Error::Unsupported` with a
  sentence saying which.
- DNL-defined heights (a frame height of 0): `Error::Unsupported`.
- Colour management. ICC bytes are returned; applying them is the caller's job.
- Rotating pixels for EXIF orientation. The orientation value is reported; the
  image tools rotate.
- Progressive or arithmetic encoding.

## Public API

```rust
// Decoding
pub fn decode(data: &[u8]) -> Result<Image, Error>;
pub fn decode_with(data: &[u8], opts: &DecodeOptions) -> Result<Image, Error>;
pub fn read_header(data: &[u8]) -> Result<Header, Error>; // no pixel limits applied
pub fn read_header_lenient(data: &[u8]) -> Result<Header, Error>; // segments cut short after SOF end the read

pub struct DecodeOptions {
    pub max_pixels: u64,               // default 1 << 27 (134 M pixels)
    pub strict: bool,                  // damaged data is Error::Damaged instead of a warning
    pub color_transform: Option<bool>, // override Adobe/JFIF detection (PDF /ColorTransform)
}
pub struct Image {
    pub width: u32, pub height: u32,
    pub color: ColorSpace,             // Gray, Rgb or Cmyk
    pub pixels: Vec<u8>,               // interleaved, width * height * channels
    pub coding: Coding,                // Baseline, ExtendedSequential, Progressive
    pub metadata: Metadata,
    pub warnings: Vec<String>,         // non-fatal damage, empty for a clean file
}
impl Image {
    pub fn components(&self) -> usize;
    pub fn cmyk_inverted(&self) -> bool; // CMYK with an Adobe marker
    pub fn to_rgb(&self) -> Vec<u8>;
}
pub struct Metadata {
    pub jfif: Option<Jfif>, pub exif: Option<Vec<u8>>, pub orientation: Option<u16>,
    pub icc_profile: Option<Vec<u8>>, pub adobe: Option<Adobe>, pub comments: Vec<Vec<u8>>,
}
pub struct Header { width, height, components, precision, coding, sampling, color, metadata }
pub fn cmyk_to_rgb(cmyk: &[u8], inverted: bool) -> Vec<u8>;

// Encoding
pub fn encode(img: &RawImage, opts: &EncodeOptions) -> Result<Vec<u8>, Error>;
pub fn encode_to_size(img: &RawImage, opts: &EncodeOptions, max_bytes: usize)
    -> Result<SizedEncoding, Error>;   // { bytes, quality, fits }
pub struct RawImage<'a> { pub pixels: &'a [u8], pub width: u32, pub height: u32, pub format: PixelFormat }
pub enum PixelFormat { Gray, Rgb, Rgba }
pub struct EncodeOptions {
    pub quality: u8, pub subsampling: Subsampling, pub optimize_huffman: bool,
    pub restart_interval: u16, pub density: Density, pub background: [u8; 3],
    pub grayscale: bool, pub icc_profile: Option<Vec<u8>>, pub exif: Option<Vec<u8>>,
}

// Lossless metadata helpers (module `meta`)
pub fn segments(data: &[u8]) -> Result<Layout, Error>;          // segments before the first SOS
pub fn scan_metadata(data: &[u8]) -> Result<MetadataScan, Error>; // exif, gps, xmp, iptc, comments, icc, orientation
pub fn strip_metadata(data: &[u8], keep_orientation: bool) -> Result<Stripped, Error>;
pub fn set_orientation(data: &[u8], orientation: u16) -> Result<Vec<u8>, Error>;
pub fn exif_orientation(tiff: &[u8]) -> Option<u16>;
pub fn orientation_segment(orientation: u16) -> Vec<u8>;
```

## Data structures and algorithms

**Markers** (`markers.rs`). A cursor walks the segments, skipping fill bytes
(`FF FF`) and, leniently, stray bytes between segments. Tables are stored
per slot (4 quantisation tables in natural order as `u16`, 4 + 4 Huffman
tables). Segments may redefine tables between scans, as progressive files do.

**Entropy decoding** (`bits.rs`, `huffman.rs`). A 64-bit bit buffer is
refilled a byte at a time; `FF 00` becomes `FF`, and when a marker is reached
the reader stops consuming and feeds zero bits, remembering that it ran into
a marker (this is how truncation and missing data are detected). Huffman
tables are canonical (Annex C); decoding first looks up the next 9 bits in a
512-entry table that gives the symbol and code length directly (O(1) for
almost every code), and falls back to the per-length `maxcode` walk of
Annex F.2.2.3 for longer codes. A code that matches nothing is damage.

**Scans** (`decoder.rs`). Interleaved scans walk the MCU grid; a
single-component scan walks that component's own block grid
(`ceil(width * Hi / Hmax / 8)` by the same for height), as F.2 requires.
Sequential scans decode one block at a time and run the IDCT immediately into
the component plane, so baseline images never hold a coefficient array.
Progressive scans accumulate into an `i16` coefficient array per component
(64 per block) and the IDCT runs once after the last scan. Progressive
procedures follow G.1.2: DC first (`diff << Al`), DC refinement (one bit), AC
first with EOB runs, and AC refinement with the correction-bit walk over
already non-zero coefficients.

**Restart intervals and resync.** After each interval the bit buffer is
dropped and the next marker is read. If decoding an interval fails (bad
code), the rest of that interval is abandoned and the reader scans forward
for the next RSTn. Its number tells how many intervals were lost (mod 8);
those MCUs are skipped and stay at zero. A non-RST marker ends the scan.
Every loop is bounded by the block count, so damaged data cannot hang it.

**IDCT** (`idct.rs`). The separable Loeffler-Ligtenberg-Moschytz 8-point
IDCT in fixed point: 13 fractional bits for the constants (CONST_BITS = 13),
two extra bits kept between the column and row passes (PASS1_BITS = 2),
round-to-nearest descaling, then +128 and clamping to 0..255. Arithmetic is
`i64` so hostile coefficients cannot overflow (`i64` is native in wasm32).
Its error against a float IDCT is within one level for real data, and it
matches the reference integer IDCT used by common decoders, so outputs are
usually bit-identical for 4:4:4 files. A column whose AC terms are all zero
takes a shortcut with the same result. Cost: 80 multiplies per block.

**Upsampling** (`color.rs`). For 2:1 horizontal, 2:1 vertical or both, a
triangle ("fancy") filter: each output sample is 3/4 of the nearest input
sample plus 1/4 of the next one, in each direction, with edge samples
replicated and the same rounding biases as the reference implementation. Any
other ratio (3:1, 4:1, 3:2, ...) uses replication: output x takes input
`x * Hi / Hmax`. Planes are cropped to the component's true size first, so
padding blocks never leak into the picture. Components 2 samples wide or
less are replicated rather than filtered, as the reference decoder does.

**Colour.** YCbCr to RGB uses 16-bit fixed point (1.402, 0.34414, 0.71414,
1.772, rounded), computed without lookup tables. Three components are RGB
when an Adobe marker says transform 0 or the component ids spell `R G B`,
otherwise YCbCr. Four components are YCCK when Adobe transform is 2, else
CMYK. YCCK becomes CMYK with `C = 255 - R(Y,Cb,Cr)` etc. and K untouched, so
both come back in the stored (Adobe: inverted) convention.
`cmyk_to_rgb(.., inverted)` multiplies `(255 - C)(255 - K) / 255` per channel
(or `C * K / 255` for inverted data).

**Encoder** (`encoder.rs`). RGB to YCbCr with the same fixed point as the
reference (`ONE_HALF - 1` on chroma so it never reaches 256). The image is
padded to whole MCUs by repeating the last column and row. Chroma is
box-filtered (2x1 or 2x2 average with alternating rounding bias). Forward
DCT: the matching LLM integer FDCT, output scaled by 8, quantised by
`round(coef / (8 * q))`. Quantisation tables are the Annex K.1 tables scaled
by `q < 50 ? 5000 / q : 200 - 2q` percent, clamped to 1..255 (baseline).
Huffman: either the Annex K.3 tables or, with `optimize_huffman`, a first pass
that counts symbols, then Annex K.2: build code lengths by repeatedly merging
the two least frequent symbols (a reserved symbol 256 with count 1 makes sure
no real code is all ones), limit lengths to 16 with the BITS adjustment
procedure, and drop the reserved code. That is O(257^2) per table, which is
negligible. Coefficients are kept in a block buffer between the passes so the
DCT runs once.

**Target size** (`encode_to_size`). Colour conversion and downsampling run
once. The requested quality is tried first, then quality 1, then bisection
between them (at most about 9 encodes in all), returning the highest quality
whose output fits, or the quality-1 output with `fits: false` when even that
is too big (the caller then scales the image down, as the compress tool does).

**Lossless helpers** (`meta.rs`). Walk the segments up to the first SOS, then
copy the rest verbatim. EXIF orientation is read from IFD0 of the TIFF
structure (either byte order, bounds-checked). Stripping keeps APP0, APP2
(ICC) and APP14 (Adobe) and re-inserts a 26-byte orientation-only EXIF
segment when the photo was rotated.

## Bad input

- Every read is bounds-checked; there is no indexing on input-derived values
  that can panic and no `unwrap`.
- Sizes use checked arithmetic. `max_pixels` (default 2^27) caps the frame.
  A frame whose block count is more than 64 times the remaining file bytes
  (a valid file needs at least one bit per block) is rejected before any
  allocation, so a 200-byte file cannot claim a 100-megapixel frame.
- Huffman tables with more than 256 codes or an over-subscribed code space are
  rejected. Quantisation tables with a zero entry are treated as 1.
- Coefficients and DC predictors saturate instead of overflowing.
- Damage after the first scan header is a warning, not an error (unless
  `strict`): bad entropy data, missing restart markers, truncation, and
  damaged table segments between progressive scans. Damage in the headers
  before any scan is an error.
- At most 512 scans are decoded; an empty scan costs almost nothing because
  the reader notices immediately that it has run out of data.
- Error messages are plain sentences ("The JPEG ends before its first image
  scan.").

## Accuracy

The decoder was compared with the reference decoder (through PIL) on every fixture: exact equality is not required, because upsamplers and
IDCT rounding legitimately differ between decoders, and the requirement is
PSNR over 40 dB. In practice the integer IDCT, the triangle upsampler and the
colour conversion here use the same arithmetic as the reference, so all 41
fixtures (baseline, progressive, 4:4:4/4:2:2/4:2:0/4:4:0/4:1:1/3x1/3x2/mixed
sampling, grayscale, CMYK, YCCK, restart intervals, 16-bit tables, odd sizes)
decode bit-identically (max difference 0). The test still uses the PSNR
threshold so a harmless rounding change would not fail it; the checksums in
`tests/data/expected.txt` catch any change at all.

The encoder uses the same colour conversion, downsampling, FDCT, quantiser
rounding and K.2 table construction as the reference encoder, so its PSNR is
identical at every quality and subsampling tested and its files are 16 bytes
smaller (one DQT and one DHT segment instead of two and four).

Speed (x86-64, `--release`, scalar code, 12 MP): baseline decode about
95-145 MP/s, progressive decode about 90 MP/s, encode 30-47 MP/s. The
inverse DCT works in `i64`, which costs a little speed for guaranteed
overflow freedom.

## Test plan

- Unit tests per module: zig-zag table, quality scaling, Huffman canonical
  codes against Annex K.3, over-subscribed tables, decode of every code of
  the AC table, the K.2 length limiter (including Fibonacci counts that need
  far more than 16 bits, and a single symbol), IDCT against a floating-point
  reference on random blocks, FDCT then IDCT round trip, extreme
  coefficients, known colour conversion values, the triangle filter edges,
  EXIF parsing in both byte orders, strip and orientation editing, bit reader
  stuffing, fill bytes and markers.
- Fixtures (`tests/data`, generated by `tests/gen/make_fixtures.py` with PIL
  and ImageMagick, committed with the reference decoder's pixels as `.ref`):
  baseline 4:2:0, 4:4:4, 4:2:2, 4:4:0, 4:1:1, 3x1, 3x2, mixed chroma factors,
  quality 20 and 100, optimised tables, grayscale, progressive (several
  subsamplings and two different scan scripts), restart intervals (per block,
  per row, and progressive), odd sizes 1x1, 2x2, 17x9, 1001x3, 3x1001,
  16-bit quantisation tables (SOF1, and an 8-bit file rewritten with 16-bit
  DQT), CMYK, two YCCK files, EXIF with orientations 1 to 8, a two-chunk ICC
  profile, JFIF density and a comment. Each is checked for size, PSNR > 40 dB
  against the reference pixels and a checksum of our own output. Separate
  tests: two truncated files (decode with warnings; strict mode errors), a
  restart-interval file with corrupted bytes (resyncs; more than 80% of
  pixels unaffected), lossless/arithmetic/hierarchical/12-bit variants
  (clear `Unsupported` errors), the colour-transform override, CMYK to RGB.
- Encoder: PSNR and size at quality 50/75/90 for every subsampling, with and
  without optimised tables, against numbers recorded from the reference
  encoder on the same committed source (`encoder.txt`): PSNR must not be
  lower and size must be within 10%. Optimised tables must be smaller and
  decode to the same pixels; random round trips over sizes, formats,
  subsamplings and restart intervals; RGBA compositing; grayscale; restart
  markers don't change pixels; EXIF/ICC/density passthrough; the target-size
  search; stripping real files keeps pixels identical. During development
  the reference decoder also opened every encoder output
  (`cargo run --example dump -- DIR` then `tests/gen/check_encoder.py DIR`).
- Robustness: random byte flips (biased towards the headers), random
  truncations, garbage scan data and pure noise over every fixture
  (xorshift PRNG; `JPEG_FUZZ_ROUNDS` raises the count) must return `Ok` or
  `Err`, never panic, and finish quickly. Huge declared sizes, sizes that
  can't fit the file, and thousands of empty scans are covered.
- Speed: `cargo run --release --example bench [FILE.jpg ...]` reports decode
  and encode megapixels per second.
