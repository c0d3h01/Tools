# tools-tiff — design

A from-scratch TIFF reader and writer, plus the CCITT fax codec (T.4 / T.6)
that the PDF renderer reuses for its `CCITTFaxDecode` filter. It replaces the
JavaScript TIFF library the site used to turn TIFF files (often multipage
scans) into RGBA pixels for "Image to PDF" and "Convert image".

## What it does

**Reader**

- Byte order `II` and `MM`; classic TIFF (42) and BigTIFF (43).
- Walks the IFD chain with loop detection (a set of visited offsets) and
  limits on pages and total directory entries. SubIFDs are ignored; every IFD
  in the main chain is a page (`PageInfo::subfile_type` lets callers skip
  reduced-resolution thumbnails).
- All field types (BYTE … IFD8). Entries of unknown type are skipped, as
  TIFF 6 asks. Values
  are decoded lazily, so a hostile file cannot make many IFDs expand the same
  large value again and again.
- Per page: width, height, bits per sample (1, 2, 4, 8, 16, 32, 64 for float;
  other depths up to 32 as unsigned integers), samples per pixel, extra samples
  (unspecified, associated alpha, unassociated alpha), photometric
  (WhiteIsZero, BlackIsZero, RGB, Palette, Separated/CMYK, YCbCr with
  subsampling 1/2/4 and positioning, CIELab and ICCLab at 8 bits), planar
  configuration 1 and 2, strips and tiles (edge tiles cropped), fill order 2,
  sample formats (unsigned, signed, IEEE float 16/24/32/64), resolution and
  orientation.
- Compression: none (1), CCITT modified Huffman RLE (2), CCITT T.4 with
  `T4Options` 1-D/2-D/fill bits (3), CCITT T.6 (4), LZW (5, both the standard
  MSB-first "early change" form and the old LSB-first form, detected from the
  first two bytes), Deflate (8 and 32946, through `tools-flate`), PackBits
  (32773), JPEG (7, TIFF Technical Note 2, through `tools-jpeg`) and the
  common layouts of old-style JPEG (6).
- Predictors: horizontal differencing (2) for 8/16/32/64-bit samples and the
  floating-point predictor (3).

**JPEG (compression 7)**

- Each strip or tile is a JPEG stream decoded by `tools-jpeg` (baseline,
  extended and progressive Huffman, any sampling factors). With a
  JPEGTables tag (347) the strips are abbreviated streams: the tables
  without their EOI and the strip without its SOI are joined into one stream.
  A strip that ends up with no DQT or DHT is an error, not a grey strip.
- The photometric interpretation decides the colour handling, not the JPEG's
  own markers: YCbCr is converted to RGB (the `RawImage` then says `Rgb`;
  the JPEG's own sampling factors are used, YCbCrSubSampling is only a hint),
  Separated keeps CMYK, turning Adobe-inverted CMYK (and YCCK) back into
  TIFF's 0 = no ink, and everything else (gray, RGB, RGB plus alpha) takes
  the components as stored.
- 8-bit samples only; chunky with 1, 3 or 4 samples, or planar with one
  single-component JPEG per strip or tile. A strip's frame may be smaller
  than the strip (the last strip is usually shorter) but not larger than
  RowsPerStrip by the image width, or the tile size; tile padding past the
  image edges is cropped. Predictor and FillOrder are ignored.
- Damage inside the JPEG data is handled the way `tools-jpeg` handles it:
  data cut inside a scan is decoded as far as it goes; damage in the headers
  is `Error::Corrupt`. Each JPEG frame is checked against `Limits` before it
  is decoded, and one page may hand at most 8 times the file size plus
  64 MiB to the JPEG decoder, so overlapping strips or huge repeated tables
  cannot make a small file run for a long time.

**Old-style JPEG (compression 6)**

- JPEGInterchangeFormat (513) and its length (514, or to the end of the
  file) pointing at a complete JPEG stream for the whole page; the strips,
  which usually point into that stream, are then ignored, and StripOffsets
  may be missing.
- JPEGInterchangeFormat pointing at the headers only, with the rest of the
  stream in the strips: the headers and the strips are joined in order.
  Layouts are tried with the JPEG decoder in strict mode first, so headers
  without image data never pass for a grey page, then the likelier one
  leniently, so damaged files still open.
- Strips or tiles that are each a complete JPEG stream (decoded like
  compression 7 without tables).
- Colour as for compression 7, except that a page labelled RGB lets the
  JPEG's own markers decide (writers often labelled YCbCr data RGB).
- Anything else, chiefly tables in JPEGQTables/JPEGDCTables/JPEGACTables
  (519-521) with raw scan data in the strips, and planar pages, is
  `Error::Unsupported`.

**Output**

- `RawImage`: the decoded samples in one canonical layout — chunky
  (interleaved) samples, rows padded to a whole byte, multi-byte samples in
  big-endian order, sub-byte samples packed MSB-first, YCbCr chroma expanded to
  one sample per pixel. 1-bit images stay packed, which is what PDF output
  wants.
- `RgbaImage`: 8-bit RGBA (direct fast paths for 1-bit and 8-bit gray, RGB
  and RGBA). Conversion rules otherwise: samples are first normalised to
  16 bits (`v * 65535 / (2^bits - 1)`; signed values are offset by half the
  range; floats are clamped to 0..1), then rounded to 8 bits. Palette entries
  use their high byte. CMYK uses the naive `(255 - c)(255 - k) / 255`
  per channel, rounded (`cmyk_to_rgb`). YCbCr uses `YCbCrCoefficients` and
  `ReferenceBlackWhite` (TIFF 6, section 21). L*a*b* is taken as D50 and
  converted to sRGB through a Bradford-adapted matrix. Associated alpha is
  un-premultiplied (truncating division). Extra samples marked unspecified
  are ignored.
- `RgbaImage::oriented` applies the `Orientation` tag (1–8).

**CCITT (`ccitt` module, public)**

- `decode(data, &CcittParams)` with the PDF parameters: `k`,
  `encoded_byte_align`, `columns`, `rows`, `end_of_block`, `black_is_1`,
  `end_of_line`, `damaged_rows_before_error`, plus `max_output_bytes` and
  `lenient` (keep rows decoded before an unrecoverable error; PDF viewers
  will want it on).
- Modified Huffman (K = 0), mixed T.4 2-D (K > 0, a tag bit before each row,
  after its EOL when there is one),
  T.6 (K < 0). All mode codes (pass, horizontal, V0, VR1–3, VL1–3), makeup,
  terminating and extended makeup codes, EOL, RTC and EOFB.
- Output is 1-bit packed rows (`Bilevel`), with `Bilevel::to_gray8`.
- `encode_g4(&Bilevel)`: a T.6 encoder for compact bilevel output.

**Writer**

- `write_tiff(&[PageToWrite], &WriteOptions)` for single and multipage files
  from RGBA8, RGB8, Gray8 or bilevel input. Compression none, PackBits, LZW,
  Deflate (optionally with the horizontal predictor for 8-bit data), and
  Group 4 for bilevel pages (other pages in a Group 4 file use Deflate).
  Resolution tags, strips of about 64 KB, PageNumber on multipage files.
  Output is little-endian classic TIFF; bilevel pages are WhiteIsZero.

## What it does not do

- Old-style JPEG (6) with its tables in tags 519-521 and only raw scan
  data in the strips, or in planar configuration 2.
- JPEG with 12-bit samples, or subsampled YCbCr in planar configuration 2.
- Warnings from the JPEG decoder (damaged data it worked around) are not
  reported.
- Other codecs (LZMA, Zstandard, WebP, JBIG, ThunderScan, NeXT): `Unsupported`.
- CCITT uncompressed mode (the extension code) is treated as a damaged row.
- ICC profiles are not applied; CMYK and Lab conversions are naive.
- YCbCr chroma is replicated for both positionings (no interpolation).
- Fill order 2 is honoured for uncompressed and CCITT data only (the only
  places it occurs in practice).
- YCbCr subsampling combined with planar configuration 2, and YCbCr at depths
  other than 8 bits, return `Unsupported`.
- Writing BigTIFF, tiles, CMYK or 16-bit images.

## Public API (summary)

```rust
pub struct Decoder<'a>;                // parses the header and IFD chain
Decoder::new(&[u8]) / with_limits(&[u8], Limits)
decoder.header() -> Header;  decoder.page_count()
decoder.page_info(i) -> Result<PageInfo>      // size, depth, photometric, layout, resolution, orientation, chunks, jpeg_tables, jpeg_interchange...
decoder.decode_raw(i) -> Result<RawImage>     // canonical samples
decoder.decode_rgba8(i) -> Result<RgbaImage>
decoder.raw_chunk(&info, n) -> Result<&[u8]>  // stored strip/tile bytes (copy G4 into a PDF as is)
decoder.ifd(i) -> Option<&Ifd>;  ifd.entry(tag) -> Option<&Entry>;  decoder.value(entry) -> Result<Value>
RawImage::to_rgba8();  RgbaImage::oriented(orientation)
pub fn decode_rgba8_pages(&[u8]) -> Result<Vec<RgbaImage>>   // skips reduced-resolution pages
pub fn is_tiff(&[u8]) -> bool
pub fn cmyk_to_rgb(c, m, y, k) -> [u8; 3]
pub fn write_tiff(&[PageToWrite], &WriteOptions) -> Result<Vec<u8>>
pub mod ccitt { CcittParams, Bilevel, decode(&[u8], &CcittParams), encode_g4(&Bilevel) }
pub mod lzw   { decode(data, early_change, max_out), decode_tiff(data, max_out), encode(data) }
pub mod packbits { decode(data, max_out), decode_with(data, max_out, eod_128), encode(data), encode_into }
pub mod predictor { undo_horizontal_rows(buf, row_bytes, width, samples, bits) }  // also 1/2/4-bit, for PDF /Predictor 2
pub mod tags  { tag number constants }
```

## Data structures and algorithms

- **IFD**: `Vec<Entry>` sorted by tag; each entry records tag, type, count and
  where its value lives (inline bytes or an offset). Values are read on demand
  after a bounds check (`count * size` with checked arithmetic, must fit in
  the file).
- **Strip/tile assembly**: each chunk is decompressed into a buffer of exactly
  its expected size (decoders get that size as their output cap, so a
  decompression bomb stops early), the predictor is undone per row, then rows
  are copied into the page buffer (bit-level copy only when a tile edge is not
  byte aligned). Planar pages are assembled plane by plane and interleaved.
  O(pixels).
- **LZW**: a 4096-entry table of (prefix, first byte, last byte, length);
  strings are written backwards into the output. O(output). The encoder uses
  an open-addressing hash of (prefix, byte) → code.
- **PackBits**: straightforward, O(output).
- **CCITT**: three direct lookup tables built once (`OnceLock`): white and
  black run codes indexed by the next 13 bits, mode codes by the next 7 bits.
  Each row is kept as a list of changing elements (strictly increasing, merged
  so zero-length runs vanish), which is both the coding line and the next
  reference line. Finding b1 restarts one element back from the previous b1,
  so a row costs O(columns + codes). Every loop consumes at least one bit or
  stops, and runs are bounded by `columns`, so hostile input cannot hang it.
- **Colour**: rows are normalised to `u16` samples, then mapped to RGBA8 by
  photometric interpretation; fast paths for 1-bit and 8-bit gray/RGB(A).

## Bad input

- Every offset, count and size uses checked arithmetic; out-of-range reads
  return `Error::Truncated` or `Error::Corrupt`.
- `Limits` (defaults: 10 000 pages, 1 000 000 directory entries in total,
  2^28 pixels per page, 1 GiB per decoded buffer) are checked before any
  large allocation.
- A strip that starts past the end of the file is an error; one that runs
  past the end is decoded as far as it goes and the rest of the page stays
  zero. Short decompressed strips are zero-filled.
- CCITT: damaged rows are replaced by the previous row when the stream has
  EOLs to resynchronise on, up to `damaged_rows_before_error`; otherwise an
  error (or, with `lenient`, the rows so far plus white).
- No `unsafe`, no panics on input: indexing that depends on input goes
  through `get`/checked helpers.

## Test plan

- Unit tests per module: code tables are prefix-free and complete (Kraft
  sum), LZW/PackBits/G4 round trips on random data (xorshift PRNG), the PDF
  LZW example, the TIFF PackBits example, predictor round trips,
  float16/24 conversions, CMYK reference values, IFD parsing of hand-built
  files in both byte orders, mixed 1-D/2-D without EOLs, byte-aligned rows,
  damaged-row recovery.
- Fixtures in `tests/data/` (60 files, about 120 KB) are produced by
  `tests/gen/generate.py` with the reference tools on the development
  machine: every compression (none, PackBits, LZW with and without
  predictor, both Deflate codes, CCITT RLE, Group 3 1-D, 2-D and with fill
  bits, Group 4), strips vs tiles (edge tiles), planar 2, 2/4/8/16/32-bit
  integer, 16/32-bit float with predictor 3, signed 8-bit, palette 4/8-bit,
  CMYK, associated and unassociated alpha, YCbCr 2x2/2x1/4x2 (hand
  subsampled), CIE L*a*b*, big-endian, BigTIFF in both byte orders,
  multipage with orientation and resolution, fill order 2, old-style LZW
  (hand-built). JPEG pages are built in code by `tests/jpeg.rs`, which
  encodes pixels with `tools-jpeg` and writes the IFDs itself: one strip,
  several strips (the last shorter, or coded at full height), tiles with
  edge padding, with and without JPEGTables, gray, YCbCr 4:4:4, 4:2:2 and
  4:2:0, RGB, planar, CMYK and YCCK (the `tools-jpeg` fixtures), and a
  JPEG page next to an LZW page; old-style pages with a whole stream in tag
  513 (strips pointing into it, or none), headers in tag 513 and data in
  the strips, and complete streams per strip. Output must equal `tools-jpeg` decoding
  the same streams exactly and the source pixels within JPEG tolerance.
  `tests/data/expected.txt` holds FNV-1a 64 hashes of the
  reference decoder's RGBA8 or raw output (or a reference RGBA file and a
  tolerance where colour maths may round differently: YCbCr ±2, Lab ±1), so
  `cargo test` needs only Rust.
- Writer: every pixel kind x compression x predictor setting round-trips
  through the reader in tests; `dump_for_external_check` (ignored) writes the
  same files for checking with another reader — all 40 matched pixel for
  pixel during development.
- Malformed input: truncation of every fixture at many lengths, 3000 random
  byte corruptions, IFD loops, huge dimensions, strip offsets past the end,
  endless and garbage CCITT data, absurd BigTIFF counts, page and entry
  limits — `Err` or a valid image, never a panic or hang. JPEG pages:
  streams cut in the headers or in the scan, strips without their tables,
  tables or strips that are not JPEG, frames larger than the strip, the
  wrong component count, 1500 random corruptions and truncations, and
  overlapping strips that exceed the input budget.
- `tests/perf.rs` (ignored) times a 2550x3300 page: in release, Group 4
  decode plus RGBA about 25 ms, RGB LZW about 110 ms.
