# tools-png design

PNG (ISO/IEC 15948, W3C PNG Third Edition) decoder and encoder, a lossless
metadata stripper, and a colour quantizer for "lossy PNG". It replaces the
outside PNG library and the browser's PNG path in the image tools:

- **Compress image** with PNG output maps the quality slider to a palette
  size, quantizes while keeping transparency and sharp edges, and never hands
  back a file bigger than the input.
- **Clean image** drops text, EXIF and timestamp chunks while copying the
  image data byte for byte.
- Everything else that reads PNG (PDF embedding, resize, crop) needs a
  correct decoder for every colour type, bit depth and interlace mode.

Compression itself (zlib, CRC-32) comes from `tools-flate`.

## What it does not do

- APNG animation: the default image is decoded; `acTL`/`fcTL`/`fdAT` are
  skipped and `Metadata::animated` says that they were there. The encoder
  writes still images only.
- Colour management: `gAMA`, `cHRM`, `sRGB` and `iCCP` are read and can be
  written back, but pixels are never transformed by them.
- `sBIT`, `bKGD`, `hIST`, `sPLT` are skipped (they depend on the colour type,
  so they cannot be copied safely after the encoder changes it).
- Progressive (row by row) decoding: the whole file is in memory.

## Public API

```rust
// Decoding
pub fn decode(png: &[u8], opts: &DecodeOptions) -> Result<Decoded, Error>;
pub fn read_info(png: &[u8], opts: &DecodeOptions) -> Result<Info, Error>; // header + metadata, no pixels
pub struct DecodeOptions { output: Output, lenient: bool, max_width: u32, max_height: u32,
                           max_pixels: u64, max_metadata_bytes: usize }
pub enum Output { Native, Rgba8, Rgba16 }
pub struct Decoded { header: Header, metadata: Metadata, palette: Option<Vec<[u8; 4]>>,
                     transparency: Option<Transparency>, layout: Layout, pixels: Pixels }
pub enum Pixels { U8(Vec<u8>), U16(Vec<u16>) }

// Encoding
pub fn encode(img: &ImageRef, opts: &EncodeOptions) -> Result<Vec<u8>, Error>;
pub struct ImageRef<'a> { width: u32, height: u32, pixels: PixelsRef<'a> }
pub enum PixelsRef<'a> { Rgba8(&[u8]), Rgb8, Gray8, GrayAlpha8, Rgba16(&[u16]), Rgb16, Gray16,
                         GrayAlpha16, Indexed { indices: &[u8], palette: &[[u8; 4]] } }
pub struct EncodeOptions<'a> { level: u8, filter: FilterStrategy, reduce: bool,
                               clear_transparent: bool, interlace: bool,
                               physical: Option<PhysicalDims>, metadata: Option<&'a Metadata> }
pub enum FilterStrategy { Auto, Fixed(FilterType), MinSumAbs, Entropy, BruteForce }
pub fn filter_row(ft, row, prev, bpp, out: &mut Vec<u8>);  // one row, for other formats with PNG filters (PDF)
pub fn unfilter_row(ft, row: &mut [u8], prev, bpp);

// Metadata
pub fn strip_metadata(png: &[u8], opts: &StripOptions) -> Result<Stripped, Error>;
pub struct Metadata { gamma, chromaticities, srgb_intent, icc_profile, physical, text, exif,
                      modified, animated }   // Metadata::colour_only()

// Quantizer and lossy PNG
pub fn quantize(rgba: &[u8], width: u32, height: u32, opts: &QuantizeOptions) -> Result<Quantized, Error>;
pub fn colors_for_quality(quality: f32) -> Option<u16>;
pub fn encode_lossy(rgba: &[u8], width: u32, height: u32, opts: &LossyOptions) -> Result<Vec<u8>, Error>;
pub fn optimize(png: &[u8], opts: &OptimizeOptions) -> Result<Optimized, Error>;
pub struct QuantizeOptions { max_colors: u16, dither: f32, iterations: u8 }   // 256, 0.5, 6
pub struct Quantized { palette: Vec<[u8; 4]>, indices: Vec<u8>, exact: bool }
```

`Pixels` in `Output::Native` hold one sample per element, unpacked: depths
1, 2, 4 and 8 give raw sample values (palette indices, unscaled grey levels)
in `U8`; depth 16 gives `U16`. Channels follow the colour type (1 grey, 2 grey
+ alpha, 3 RGB, 1 index, 4 RGBA). This is lossless and the easiest form for
callers to index. `Rgba8` and `Rgba16` expand palettes and `tRNS`, scale
grey levels (`v * 255 / (2^d - 1)`, exact for d = 1, 2, 4), and convert 16 to 8
bits with correct rounding (`(v * 255 + 32767) / 65535`) or 8 to 16 by `v * 257`.

## Decoder

1. Signature, then a chunk walker: big-endian length (at most 2^31 - 1), four
   ASCII letters, data, CRC-32 over type + data. A bad CRC is an error unless
   `lenient` is set (lenient mode does not compute CRCs at all).
2. `IHDR` must come first and be valid: width and height 1..2^31-1 and within
   the caller's limits, bit depth allowed for the colour type (grey 1/2/4/8/16,
   RGB 8/16, indexed 1/2/4/8, grey-alpha and RGBA 8/16), compression, filter
   and interlace methods known.
3. An unknown critical chunk (first letter upper case) is an error, because
   it may change how pixels are read. Unknown ancillary chunks are skipped.
   A malformed ancillary chunk (bad `tRNS` length, bad `pHYs`) is ignored, as
   the standard allows; it never fails the image.
4. `IDAT` data is concatenated (in lenient mode `IDAT`s that are not
   consecutive are still collected). The exact decompressed size is computed
   from `IHDR` with checked arithmetic (per pass for Adam7) and handed to
   `InflateOptions::max_output`, so a "zip bomb" stops at the size the
   header promises (plus 4 KiB of tolerated trailing data). Fewer bytes
   than that is an error ("ends too early"); in lenient mode missing rows
   are zero. Because lenient mode zero-fills, it also refuses a declared
   size more than 1032 times the whole file (DEFLATE's maximum ratio), so a
   100-byte file cannot ask for gigabytes.
5. Reconstruct rows: filter types 0-4, `bpp = max(1, bits_per_pixel / 8)`,
   Paeth exactly as the standard (ties go a, then b, then c).
6. Adam7: seven passes with origins and steps (0,0,8,8) (4,0,8,8) (0,4,4,8)
   (2,0,4,4) (0,2,2,4) (1,0,2,2) (0,1,1,2). Empty passes have no rows and no
   filter bytes. Each reduced image is unfiltered then scattered.
7. Unpack samples (MSB first for sub-byte depths, big-endian for 16) then
   convert to the requested output.

Out-of-range palette indices decode as opaque black rather than failing
(the colour is undefined, the rest of the image is fine). `tRNS` longer
than the palette is cut to the palette.

Metadata read: `gAMA`, `cHRM`, `sRGB`, `iCCP` (inflated, size-limited),
`pHYs`, `tEXt` (Latin-1), `zTXt`, `iTXt` (UTF-8, optionally compressed),
`eXIf`, `tIME`. The sum of all inflated metadata is capped by
`max_metadata_bytes` (default 16 MiB); past that, chunks are skipped.

**Limits**: default `max_pixels` is 268,435,456 (the canvas limit the
image tools already use), width/height up to 2^31-1 unless set lower. The
pixel buffer is allocated (with `try_reserve`, so a failed allocation is
`TooLarge`, not an abort) only after the data has inflated to the declared
size. Complexity is O(file size + pixels).

## Encoder

1. Input is any of the `PixelsRef` layouts. With `reduce` on (the default)
   pixels are analysed in one pass over an RGBA view:
   - 16-bit input where every sample is `v * 257` becomes 8-bit.
   - Alpha all opaque: drop alpha. Only alpha 0 and 255 present and every
     transparent pixel the same colour that no opaque pixel uses: keep RGB
     or grey and add a single-colour `tRNS`.
   - All `r = g = b`: grey. Grey at depth 1/2/4 when every level is an
     exact multiple of `255 / (2^d - 1)`.
   - At most 256 distinct RGBA colours: palette, at depth 1/2/4/8 for at
     most 2/4/16/256 colours. Entries with alpha < 255 go first (so `tRNS`
     is as short as possible), the rest sorted by luma (neighbouring indices
     then have neighbouring colours, which helps the filters).
   - Candidates are ranked by raw size plus `PLTE`/`tRNS` overhead; ties go
     to grey (no `PLTE`). Only layouts within 1.5x of the best are kept.
   - When several layouts are tried (`BruteForce`), the palette is also
     tried in first-appearance order: images drawn from an ordered palette
     compress much better that way (a 16-colour test image: 307 → 249
     bytes).
   `clear_transparent` (off by default, on in the lossy path) sets the
   colour of fully transparent pixels to 0 first, which is invisible and
   often makes the palette and the data smaller.
2. Filters: `Auto` uses filter 0 for palette and sub-byte images and the
   minimum-sum-of-absolute-differences heuristic otherwise (each row tries
   the five filters, bytes read as signed, smallest sum wins). `BruteForce`
   compresses with every strategy (five fixed filters, MinSumAbs, and an
   entropy-of-row heuristic) for each candidate layout (at most two,
   plus the second palette order) and keeps the smallest file: 7 to 21
   deflate runs, used for "never bigger". When the raw data is over 2 MiB
   the trials run at level 3 and only the winner is compressed at the
   requested level.
3. zlib at `level` (0-9) from `tools-flate`, split into `IDAT`s of at most
   1 MiB. Optional `pHYs`, and metadata chunks (`gAMA`, `cHRM`, `sRGB`,
   `iCCP`, `pHYs`, text, `eXIf`, `tIME`) from `metadata` when given.
   `Metadata::colour_only` keeps only colour and density chunks.

## Metadata strip

`strip_metadata` walks the chunks (checking CRCs unless lenient), drops
`tEXt`, `zTXt`, `iTXt`, `eXIf` and `tIME`, copies every other chunk
(colour, transparency, density, APNG and unknown chunks) byte for byte, and stops at
`IEND` (trailing bytes are dropped). It reports what it found: text
comments, XMP (`iTXt` keyword `XML:com.adobe.xmp`), EXIF and whether that
EXIF has a GPS pointer (read from the TIFF IFD0 with bounds checks), and a
timestamp. IDAT bytes are never re-encoded.

## Quantizer

Goal: N ≤ 256 RGBA colours, smallest visible error, transparency kept,
text and screenshots kept sharp.

**Working space.** Each colour is a 4-vector `(r·a, g·a, b·a, a)` with
premultiplied alpha (so two nearly invisible pixels are close whatever
their RGB) and channel weights `(0.8, 1.0, 0.6, 1.0)` applied as square-root
scale factors, so squared Euclidean distance in working space is a weighted
squared error that tracks perceived difference better than plain RGB
(green errors show most, blue least). Fully transparent pixels are taken
out: they always map to a reserved entry `(0, 0, 0, 0)`, exactly.

**Histogram.** Distinct colours with counts in a hash map. If there are no
more distinct colours than the budget, the palette is exact and nothing is
lost (common for screenshots and flat graphics). If there are more than
262,144 distinct colours, they are merged into buckets of 7, then 6, then 5
bits per channel, keeping the true weighted mean of each bucket, so the
following steps work on a bounded number of points. Cost O(P). Points are sorted by
colour key, so results never depend on hash order (output is
deterministic).

**Initial palette: variance-minimizing binary splits.** Start with one box
holding every histogram point. Repeatedly take the box with the largest
total squared error, find its principal axis (power iteration on the 4×4
weighted covariance), sort its points by projection on that axis, and cut
at the position that minimizes the sum of the two halves' squared errors
(found in one sweep with prefix sums of weight, sum and sum of squares).
This is the optimal cut along that axis, better than median cut (which
splits counts, not error) and axis-aligned cuts. O(U log U) per level,
O(U log U log K) in total for U histogram points and K colours.

**Refinement: weighted k-means (Lloyd).** Up to `iterations` passes (default
6, stopping early when the error improves less than 0.1%). Each pass assigns
every histogram point to its nearest palette colour and moves each colour
to the weighted mean of its points. Empty colours are re-seeded at the
point with the largest weighted error. The reserved transparent entry
never moves.

**Nearest-colour search.** The palette is sorted by projection on its
principal axis. A query projects, binary-searches its place, and walks
outwards in both directions while the squared projection gap is below the
best distance found (a projection onto a unit vector never exceeds the full
distance, so the pruning is exact). A warm start from the previous answer
(last iteration's assignment, or the left neighbour while mapping) makes
the bound tight from the first step. Worst case O(K), typically a few
candidates.

**Mapping and dithering.** Optional Floyd–Steinberg (7/16, 3/16, 5/16, 1/16)
in working space, serpentine scan, with three dampers:
- the error carried is scaled by `dither` (0..1) times 0.85 and clamped per
  channel, so errors never pile up into streaks;
- each pixel accepts incoming error scaled by an edge factor: zero across
  strong local contrast (max neighbour distance above a threshold) so text
  edges stay crisp, full in smooth gradients;
- pixels in exactly flat 3×3 areas accept none, so flat UI colours stay
  solid instead of turning into a pattern.
Fully transparent pixels neither take nor pass error. Without dithering
each pixel uses its histogram point's assignment, O(P).

**Trade-offs.** Splits plus k-means converge to a good local minimum of
the weighted error; more iterations give slowly diminishing returns.
Dithering lowers banding in photos at the cost of slightly higher MSE and
larger files (noise compresses worse), so the lossy PNG default is a
moderate 0.5. Memory is O(P) for indices plus O(U) for the histogram.

`colors_for_quality` follows the image tool: quality ≥ 0.95 is lossless
(`None`), ≥ 0.8 → 256, ≥ 0.6 → 128, else 64.

`encode_lossy` quantizes, encodes the indexed result (with reduction, so
16 colours become 4-bit) and, with `prefer_lossless` (default), also
encodes the original losslessly and keeps that when it is no bigger
(smooth-gradient graphics sometimes are). `optimize(png, opts)` decodes a
PNG, optionally quantizes it, re-encodes with `BruteForce`, keeps colour
chunks (and text/EXIF only if asked) and returns the original (metadata
stripped unless kept) when the result would not be smaller. Animated PNGs
are never re-encoded.

Speed (release build, x86-64, 2400×1600 photo): decode 0.14 s; quantize
to 256 colours 1.0 s (1.1 s dithered); `encode_lossy` with `BruteForce`
4.8 s, most of it deflate trials; `encode` with `Auto` 1.1 s.

## Errors

`Error` is an enum with plain-words `Display` text: not a PNG, damaged chunk
(CRC), missing or bad header, unsupported/invalid parameter, image too large
for the limits, image data ends early, compressed data damaged, bad input to
the encoder (buffer length does not match). Nothing input-derived is
indexed without a check; all size arithmetic is checked.

## Tests

- Unit: filters (each type round-trips, Paeth tie rules against the formula),
  Adam7 pass geometry for 1..17 pixel sizes, sample packing, quantizer
  pieces (exact palette when few colours, transparent preserved, nearest
  search equals brute force on random palettes), reduction decisions.
- Fixtures (`tests/data/suite`, 127 files, generated by `scripts/gen_fixtures.py`, written by
  an independent Python writer with random filter choices per row and
  checked with Pillow and ImageMagick at generation): every colour type ×
  allowed bit depth × interlace, with and without `tRNS`, odd sizes.
  Expected native samples and RGBA8 output are stored as FNV-1a 64-bit
  hashes.
- Malformed input: bad CRC, truncated anywhere, absurd IHDR, wrong order,
  oversized declared sizes, random byte corruption (thousands of cases with
  a fixed-seed xorshift) must return `Err` or an image, never panic or hang.
- Encoder: round trip through the decoder for every input layout and
  strategy; outputs were checked against Pillow while developing
  (`scripts/check_encoder.py`); sizes compared with Pillow `optimize=True`.
- Quantizer: PSNR on photo-like, screenshot-like, icon and the sample
  image at 256, 64, 16 colours compared with Pillow's `quantize()`
  (`scripts/check_quant.py` writes `tests/data/quant_floors.txt`; the test
  requires beating the reference and staying within 0.3 dB of the floor).
  Flat areas must stay solid under full dithering; transparent pixels must
  stay transparent; output must be deterministic.

## Measured results

Quantizer PSNR over RGBA (dB), no dithering, versus Pillow `quantize()`
(median cut; fast octree for RGBA):

| image | 256 ours / ref | 64 ours / ref | 16 ours / ref |
| --- | --- | --- | --- |
| photo (240×160) | 44.53 / 41.28 | 40.58 / 37.40 | 35.50 / 32.84 |
| screenshot (320×200) | 51.23 / 45.77 | 43.53 / 35.09 | 33.17 / 23.50 |
| icon, soft alpha (128×128) | 47.10 / 36.86 | 37.43 / 36.65 | 30.44 / 25.86 |
| sample-image (640×400) | 50.99 / 49.03 | 44.98 / 42.63 | 38.34 / 34.38 |

With dither 0.5 PSNR drops by 0.1–0.5 dB. Lossy files are also smaller
than Pillow's quantized output saved with `optimize=True` (photo at 256
colours: 24.3 KB vs 32.5 KB; screenshot at 64: 6.7 KB vs 6.9 KB).
k-means adds 0.1–0.4 dB over the split palette; more than 6 passes adds
under 0.05 dB.

Lossless encoder (`BruteForce`, level 9) versus Pillow `optimize=True`:
icon 6097 vs 6212 bytes, screenshot 29429 vs 29656, sample-image 1574
vs 1579, grey gradient 474 vs 564, 1-bit checker 118 vs 227, 16-colour
palette 249 vs 250, RGBA with a key colour 3216 vs 11185. The exception
is the noisy photo: 63038 vs 57690. On that data zlib's default strategy
also gives 64683; the gap comes from zlib's "filtered"/Huffman-only
strategies (57340), which `tools-flate` does not offer yet. Adding a
strategy option there would let `BruteForce` try it.
