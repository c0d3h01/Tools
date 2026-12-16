# tools-qr design

QR Code (model 2) encoder written from ISO/IEC 18004. It turns text or bytes
into a module matrix and renders that matrix as a compact SVG string or as raw
pixels. It replaces the JavaScript QR library behind the "Make a QR code" tool.

## Scope

Does:

- Numeric, alphanumeric and byte modes, plus an optional ECI segment
  (assignment 26, UTF-8) in front of the data.
- Optimal segmentation of mixed text by dynamic programming (exact bit costs).
- Versions 1 to 40, error correction levels L, M, Q and H, automatic choice of
  the smallest version in a caller-given range, optional "boost" of the level
  when that does not grow the version.
- Reed-Solomon error correction over GF(256), block split and interleaving.
- All function patterns, format and version information, all eight masks with
  the four penalty rules, or a forced mask.
- SVG output (one `<path>`, runs merged) and greyscale or RGBA pixel output.

Does not:

- Decode QR codes (the tests contain an independent reader used as proof).
- Kanji mode, structured append, FNC1, Micro QR or rectangular codes.
- PNG encoding (the `tools-png` crate does that from the pixel buffer).

## Public API

```rust
pub enum EcLevel { L, M, Q, H }
pub struct Options { ec_level, min_version, max_version, boost_ec_level, mask: Option<u8>, utf8_eci }
pub enum Segment { Numeric(Vec<u8>), Alphanumeric(Vec<u8>), Byte(Vec<u8>), Eci(u32) }
pub enum Mode { Numeric, Alphanumeric, Byte }

QrCode::encode_text(&str, &Options) -> Result<QrCode, Error>
QrCode::encode_bytes(&[u8], &Options) -> Result<QrCode, Error>
QrCode::encode_segments(&[Segment], &Options) -> Result<QrCode, Error>
qr.version() / ec_level() / mask() / size() / get(x, y) / modules() / to_matrix(margin)
qr.to_svg(&SvgOptions) -> String
qr.render(&RenderOptions) -> Result<Bitmap, Error>
QrCode::scale_for(target_px, margin) -> u32

optimal_segments(&str, version) -> Vec<Segment>
optimal_segments_bytes(&[u8], version) -> Vec<Segment>
Color::from_hex("#rrggbb" | "#rgb" | "#rgba" | "#rrggbbaa")
EcLevel::parse("L" | "M" | "Q" | "H")

raw::reed_solomon(data, ecc_len) -> Vec<u8>          // low level, for tests and tooling
raw::data_codewords(&[Segment], version, level) -> Result<Vec<u8>, Error>
raw::interleave(&data, version, level) -> Result<Vec<u8>, Error>
raw::block_layout(version, level) -> Result<BlockLayout, Error>
```

`Error` covers: data too long, bad version range, bad mask, bad segment
content, bad colour string, image too large / bad render option. Every message
is a plain sentence that says what to do.

## Data structures and algorithms

- **GF(256)**: `EXP[0..512]` and `LOG[0..256]` tables for the primitive
  polynomial x^8+x^4+x^3+x^2+1 (0x11D), built by a `const fn` at compile time.
  Multiplication is two lookups and an add.
- **Reed-Solomon**: generator polynomial prod (x - a^i), i in 0..n, built per
  call (n <= 30, O(n^2)); remainder by the usual shift-register division,
  O(k * n) per block.
- **Tables**: ECC codewords per block and number of blocks for all 160
  version/level pairs (from the standard's Table 9), alignment pattern centre
  table (Annex E). Raw module count per version is computed by formula
  ((16v + 128)v + 64 minus alignment and version areas) and cross-checked in
  tests against a count of the actual non-function modules.
- **Blocks**: total codewords T, blocks B, ECC per block E. `B - T % B` short
  blocks of `T / B` codewords, the rest one longer. Data is interleaved column
  by column (short blocks skip the last column), then ECC column by column,
  then the 0 to 7 remainder bits are left light before masking.
- **Segmentation**: input is split into units (chars for text, bytes for
  binary). A DP over units with six states - numeric with count mod 3,
  alphanumeric with count mod 2, byte - uses exact integer bit costs:
  numeric adds 4, 3, 3 bits per digit (10 bits per 3 digits, 4 or 7 for the
  tail), alphanumeric 6, 5, byte 8 per byte, and a new segment pays
  4 + character-count bits for the version class (1-9, 10-26, 27-40). This
  is exact, not the usual fractional approximation. O(n * 6 * 6) time and
  O(n * 6) memory. Inputs over 7089 units (the largest possible numeric
  payload) are rejected before the DP. A segment whose count exceeds its count
  field is reported as "does not fit"; the tests show this can only happen to
  data that cannot fit that version anyway.
- **Version choice**: segment once per version class, walk versions from
  `min_version` to `max_version`, take the first whose data capacity holds the
  bits. With `boost_ec_level`, raise the level while the same version still
  holds the data.
- **Matrix**: `Vec<bool>` modules plus a `Vec<bool>` "function" map, size
  21..177. Finders, separators, timing, alignment, dark module, format and
  version areas are drawn first; data bits are placed in the two-column zigzag
  from the bottom right, skipping the vertical timing column.
- **Format info**: BCH(15,5) with generator 0x537, XOR mask 0x5412.
  **Version info**: BCH(18,6) with generator 0x1F25.
- **Masks**: the eight conditions of Table 10 on (row i, column j). Unless a
  mask is forced, each mask is applied with its format bits drawn and scored:
  - N1: each run of k >= 5 same-colour modules in a row or column scores
    3 + (k - 5).
  - N2: each 2x2 block of one colour scores 3 (blocks may overlap).
  - N3: each 1:1:3:1:1 dark-light-dark-light-dark pattern (1011101) in a row
    or column with 4 light modules before it or after it scores 40, once per
    occurrence. Modules outside the symbol count as light (they are the quiet
    zone).
  - N4: with k = floor(|20 * dark - 10 * total| / total), i.e. every full 5 %
    the dark share is away from 50 %, scores 10k.
  Lowest score wins, ties go to the lower mask number. Each trial copies the
  unmasked grid, applies the mask and draws its format bits. Scoring is
  O(size^2) per mask: rows are scored in place, columns from one reused
  buffer, and N3 uses a 15-bit sliding window over the line padded with four
  light modules a side (checked against a direct transcription in the unit
  tests). A version 40 symbol takes about 3.5 ms natively in release mode.
- **SVG**: one `<path>` with the dark modules as rectangles. Each horizontal
  run is extended downward over the following rows that have exactly the same
  run (greedy), and drawn as `h w v h h -w z` with relative `m` moves between
  rectangles, so the path is short. A background `<rect>` is drawn unless the
  light colour is fully transparent. Colours are written as `#rrggbb` with
  `fill-opacity` for partial alpha, so no caller text reaches the markup.
- **Pixels**: (size + 2 * margin) * scale square, 1 byte (grey) or 4 bytes
  (RGBA) per pixel, rows written once and copied `scale` times.

## Bad input

- Text or bytes too long: `Error::DataTooLong`, also checked up front (more
  than 7089 characters, bytes or segment characters) so a huge input never
  reaches the DP or gets copied.
- Version range outside 1..=40 or min > max, mask > 7: `Error::InvalidOption`.
- Segment content not valid for its mode, ECI value over 999999:
  `Error::InvalidSegment`.
- Colour strings that are not hex: `Error::InvalidColor`.
- Render: scale 0, scale over 256, margin over 64, or an image over
  16384 px a side / 256 MiB: `Error::InvalidOption` or `Error::ImageTooLarge`.
- No indexing on caller-derived values without a bound check; no panics.

## Tests

- Known answers: the standard's Annex I example "01234567" 1-M data and ECC
  codewords; "HELLO WORLD" 1-Q and 1-M codewords; format info strings for
  several level/mask pairs; version info for version 7.
- Reed-Solomon against a slow polynomial long division written in the test
  (bitwise GF multiply, no tables) for every ECC length in the tables and
  random data.
- Data capacity per version/level checked against the standard's table of
  data codewords and the byte/numeric/alphanumeric capacities of 40-L and 1-H.
- Alignment positions: table checked against the spacing formula.
- An independent reader in `tests/support`: finds the format info (checks the
  BCH code and that both copies agree), version info for v >= 7, builds its own
  function map, unmasks, reads the zigzag, de-interleaves with its own block
  table, checks every RS syndrome is zero, and decodes numeric, alphanumeric,
  byte and ECI segments back to bytes. Thousands of random inputs (digits,
  alphanumeric, bytes, mixed, UTF-8 with Devanagari and CJK) across all levels
  and versions including 7 and 40, forced masks, and boosted levels round-trip
  through it.
- Penalty rules on hand-made matrices; segmentation choices (digit runs switch
  to numeric only when it saves bits) and the claim that DP cost equals the
  encoded bit length.
- Errors: too long input, bad options, bad colours, huge images.
- SVG: one path, viewBox, the path covers exactly the dark modules (parsed
  back in the test). Pixels: every module's block has the right value.
