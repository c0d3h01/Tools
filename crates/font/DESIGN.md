# tools-font design

`tools-font` reads OpenType fonts (TrueType `glyf` outlines and CFF
outlines), answers the questions a PDF writer and a page renderer ask of a
font, and writes subset fonts that a PDF can embed. It has no dependencies
and runs in WebAssembly.

## What it does

- Parses the sfnt container: single fonts (`0x00010000`, `true`, `OTTO`) and
  TrueType Collections (`ttcf`, a font picked by index). Table lookup is a
  linear scan of the directory (directories hold about 10 to 30 entries, so a
  scan beats a hash map). Checksums can be computed and compared with
  `Font::table_checksums`, but a mismatch never fails a parse: many real fonts
  carry stale checksums.
- Parses `head`, `hhea`, `hmtx`, `maxp`, `OS/2` (versions 0 to 5, including
  the short version 0 layout), `post` (header only), `name` (UTF-16BE for
  platforms 0 and 3, Mac Roman for platform 1 encoding 0), `cmap` (formats 0,
  4, 6, 12 and 13), `loca`/`glyf` (simple and composite glyphs with every
  transform flag and point matching), `kern` (format 0 in both the version 0
  and version 1 headers) and `CFF ` (Top DICT, Private DICT, INDEX, charsets
  0/1/2, FDSelect 0/3, CID-keyed and name-keyed fonts, Type 2 charstrings).
- Lists scripts, language systems, features and lookup types of `GSUB` and
  `GPOS`. No shaping yet (see "Shaping later").
- Produces glyph outlines in font units through the `OutlineBuilder` trait
  (move, line, quadratic, cubic, close). An `Outline` type that records the
  commands is provided for callers that want a list.
- Computes the values a PDF `FontDescriptor` needs (`Font::pdf_metrics`).
- Maps text to glyphs through the cmap, with advances and `kern` pair
  kerning, and measures text width. Kerning that exists only in `GPOS`
  (common in newer fonts) is not applied yet.
- Subsets fonts: TrueType and CFF, keeping original glyph ids or renumbering.

## What it does not do (this stage)

- WOFF/WOFF2, CFF2 and variable fonts (`fvar`, `gvar`), bitmap and colour
  glyph tables (`CBDT`, `sbix`, `COLR`, `SVG `).
- TrueType hinting (the bytecode is copied or dropped, never run) and CFF
  hint application (hints are parsed only to skip them correctly).
- Shaping (GSUB substitution, GPOS positioning, mark attachment, Arabic
  joining, Indic reordering). Kerning comes from the `kern` table only.
- Vertical metrics (`vhea`/`vmtx`); subsets drop them.
- Glyph names (post format 2 and CFF charset names are not exposed).
- CFF fonts with the Expert or ExpertSubset predefined charsets (Type 1
  conversions from the 1990s): parsing works, but anything that needs the
  charset (accented `endchar` glyphs, name-keyed subsets) returns
  `Error::Unsupported`.

## Public API (summary)

```rust
// Container
pub fn collection_len(data: &[u8]) -> Result<u32>;     // 1 for a plain font
pub fn checksum(data: &[u8]) -> u32;
pub struct Font<'a>;
impl<'a> Font<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Font<'a>>;  // first font of a collection
    pub fn parse_index(data: &'a [u8], index: u32) -> Result<Font<'a>>;
    pub fn data(&self) -> &'a [u8];
    pub fn table(&self, tag: Tag) -> Option<&'a [u8]>;
    pub fn table_records(&self) -> Vec<TableRecord>;
    pub fn table_checksums(&self) -> Vec<TableChecksum>;
    pub fn kind(&self) -> OutlineKind;                 // TrueType, Cff or None
    pub fn is_cid_keyed(&self) -> bool;
    pub fn glyph_count(&self) -> u16;
    pub fn units_per_em(&self) -> u16;
    pub fn head(&self) -> &Head; hhea(); maxp(); os2() -> Option<&Os2>; post();
    pub fn names(&self) -> Names;                      // family, full, PostScript...
    pub fn name(&self, id: u16) -> Option<String>;
    pub fn glyph_index(&self, c: char) -> Option<GlyphId>;
    pub fn cmap(&self) -> Option<&Cmap<'a>>;           // all mappings, reverse map
    pub fn advance_width(&self, g: GlyphId) -> u16;
    pub fn left_side_bearing(&self, g: GlyphId) -> i16;
    pub fn cff_width(&self, g: GlyphId) -> Result<Option<f64>>; // charstring width
    pub fn outline(&self, g: GlyphId, b: &mut dyn OutlineBuilder) -> Result<Option<Rect>>;
    pub fn glyph_outline(&self, g: GlyphId) -> Result<Outline>;
    pub fn glyph_bbox(&self, g: GlyphId) -> Result<Option<Rect>>;
    pub fn kerning(&self, left: GlyphId, right: GlyphId) -> i16;
    pub fn has_kerning(&self) -> bool;
    pub fn map_text(&self, text: &str) -> Vec<PositionedGlyph>;
    pub fn text_width(&self, text: &str, size: f32) -> f32;
    pub fn pdf_width(&self, g: GlyphId) -> f32;          // advance in 1/1000 em
    pub fn pdf_metrics(&self) -> PdfMetrics;            // flags bits in `pdf_flags`
    pub fn layout_tables(&self) -> LayoutInfo;          // GSUB/GPOS scripts, features
}
pub fn sanitize_postscript_name(name: &str) -> String;
// Subsetting
pub fn subset(font: &Font, opts: &SubsetOptions) -> Result<Subset>;
pub struct SubsetOptions { glyphs, keep_glyph_ids, hinting, cff_output, desubroutinize, keep_kern }
pub struct Subset { font: Vec<u8>, cff: Option<Vec<u8>>, glyph_map: GlyphMap, keep_glyph_ids: bool }
impl Subset { pub fn cid(&self, original: GlyphId) -> Option<u16>; }
pub fn subset_tag(glyphs: &[GlyphId]) -> String;       // "ABCDEF" for PDF names
```

Exact signatures are in the rustdoc.

## Data structures and algorithms

**Reader.** `Reader<'a>` is a cursor over `&'a [u8]` with checked big-endian
reads (`u8`, `i16`, `u24`, `u32`, `Fixed`, `F2Dot14`, slices). Every read
returns `Result`; offsets are added with `checked_add`. Tables are kept as
borrowed slices and decoded on demand, so parsing a 16 MB CJK font touches
only the directory and the fixed-size headers (O(number of tables)).

**cmap.** At parse time the best subtable is chosen in this order: full
Unicode ((3,10), (0,4), (0,6)), other platform 0 encodings, (3,1), (3,0)
symbol, (1,0) Mac Roman; a subtable whose declared length does not fit is
skipped. Lookups are binary searches over the subtable in place: format 4 is
O(log segments), format 12/13 O(log groups), formats 0/6 O(1). A symbol cmap
also answers U+0020..U+00FF through U+F020..U+F0FF. `Cmap::for_each` walks
all mappings (used by subsetting and by reverse maps for `ToUnicode`).

**TrueType outlines.** Coordinates are the glyph's own, in font units. They
are not shifted when a font's `hmtx` left side bearing differs from the
glyph's `xMin` (some renderers do shift; PDF and this crate's callers use
the glyph coordinates as stored). `glyph_bbox` is the box stored in the
glyph header for TrueType and the exact curve bounds for CFF; `outline`
returns the control box of the drawn points. A simple glyph is decoded with a cursor over the flag,
x and y arrays (computed in one pre-scan, no allocation). Contours are turned
into path commands with the same rule a reference rasterizer uses: a contour
that starts off-curve starts at its last point if that is on-curve, otherwise
at the midpoint of the first and last points; two consecutive off-curve points
imply an on-curve midpoint. Composite glyphs recurse through a transforming
builder (2x2 matrix plus offset; `SCALED_COMPONENT_OFFSET` honoured, default
unscaled) with a depth limit of 16 and a stack of visited glyph ids to reject
cycles. Point-matched components (`ARGS_ARE_XY_VALUES` clear) need the points
already emitted, so only those glyphs are decoded into a temporary point list.

**CFF.** The Top DICT, Private DICT(s), CharStrings INDEX, global and local
subroutine INDEXes, charset and FDSelect are located at parse time (bounded
work). A Type 2 charstring interpreter runs per glyph with a fixed-size
operand stack (513 entries), a 32-entry transient array, a call stack limited
to 10 subroutine levels (the Type 2 limit) and an operation budget of
1,000,000 operators per glyph, so a file that calls subroutines in a wide
tree cannot hang. All operators are handled: path operators, the four flex
forms, hint operators (counted so that `hintmask`/`cntrmask` skip the right
number of mask bytes, including the implied `vstem`), arithmetic and storage
operators, and `endchar` with four arguments (standard-encoding accented
characters: the base and accent glyphs are found through the charset and
drawn with the accent offset). The interpreter emits cubic curves directly
into the builder.

**Metrics for PDF.** `pdf_metrics` returns values scaled to the 1000-unit PDF
glyph space: ascent, descent and leading (`hhea`; the `OS/2` typo metrics
when `USE_TYPO_METRICS` is set or `hhea` has zeros; the Windows metrics when
the typo metrics are zero too; the `head` box as a last resort),
cap height and x-height (`OS/2` v2+, else measured from `H` and `x`), font
bounding box (`head`), italic angle (`post`), flags (fixed pitch from `post`
or PANOSE, serif guessed from the IBM family class or PANOSE serif style,
italic from `post`/`OS/2`/`head`, symbolic unless the font has a Unicode cmap
covering basic Latin letters and digits), and StemV (the Private DICT `StdVW`
for CFF; otherwise the stem width of `l` or `I` measured by intersecting its
flattened outline with a horizontal line at mid height; otherwise an estimate
from the weight class). The PostScript name is sanitized for a PDF name:
only printable ASCII without delimiters, at most 63 bytes.

**Kerning.** `kern` format 0 pairs are found by binary search on the 32-bit
`(left << 16) | right` key. Horizontal, non-minimum, non-cross-stream
subtables are summed (override subtables replace the running value).

**Subsetting (TrueType).** The requested glyphs plus `.notdef` are closed over
composite components (iteratively, bounded by the glyph count). Two id modes:

- *Keep ids*: glyph `n` stays glyph `n`; unused glyphs become empty and the
  font is cut after the highest kept id. In a PDF this pairs with
  `CIDToGIDMap /Identity` and CID = original glyph id.
- *Renumber*: kept glyphs get dense ids in ascending original order and the
  component references inside composite glyphs are rewritten. The old-to-new
  map is returned.

`glyf`/`loca` are rebuilt (each glyph padded to an even length; short `loca`
when the last offset fits in 17 bits), `hmtx` is rebuilt with trailing equal
advances folded into `numberOfHMetrics`, `maxp.numGlyphs`, `hhea`,
`head.indexToLocFormat` and `head.checksumAdjustment` are updated, and a new
`cmap` (format 4 for the BMP, plus format 12 when needed, built from runs of
consecutive characters and glyph ids) and a `post` format 3 table are written.
`OS/2` first/last character indexes are updated. `name` is copied (it holds
the copyright and licence notices that the font licence asks to keep).
Hinting is kept by default (`fpgm`, `prep`, `cvt `, `gasp` copied intact and
glyph instructions kept, so the font program still works) or dropped
(instructions stripped from glyphs, hinting tables removed, `maxp` limits
zeroed). Glyph-indexed tables that would be wrong after subsetting (`hdmx`,
`LTSH`, `VDMX`, `DSIG`, `GSUB`, `GPOS`, `GDEF`, `vhea`, `vmtx`) are dropped;
`kern` format 0 is optionally kept with pairs filtered and renumbered.

**Subsetting (CFF).** The output is a bare CFF (for PDF `FontFile3` with
`/Subtype /CIDFontType0C`, or `/Type1C` for name-keyed output) and an `OTTO`
font that wraps it. Glyphs are always stored densely in the CFF; *keep ids*
for CFF means the output is CID-keyed with CID = original glyph id (the
charset maps new glyph index to CID), so a PDF uses the same CIDs for both
outline formats. Output kinds: CID-keyed (default; for a name-keyed source
one Font DICT holds the source Private DICT) or name-keyed (only for
name-keyed sources; glyph names kept). `seac`-style `endchar` glyphs pull
their base and accent glyphs into the subset; in CID-keyed output, where
glyph names are not available, such glyphs are re-encoded as plain outlines
and their parts are not added.

FontMatrix: DICT entries other than offsets are copied byte for byte, so a
non-default source FontMatrix (fonts with 2048 units per em) stays in the
Top DICT. For CID-keyed output from a name-keyed source the single Font DICT
carries no FontMatrix and inherits the Top DICT's. For a CID-keyed source
the Font DICTs are copied as they are.

Subroutines: by default they are kept with the same numbering, and every
subroutine that no kept glyph calls is replaced by a one-byte `return`. This
keeps the charstrings byte-identical (no re-encoding risk), keeps the size
win that subroutines give, and needs only one interpretation pass to find
the used subroutines. `desubroutinize: true` inlines every call instead
(output has no subroutines; larger, but simplest for consumers that mishandle
subroutines). Inlining removes the subroutine number operand before each call
and the `return` at the end of each subroutine; it fails with an error if a
subroutine number was computed by arithmetic rather than pushed as a literal.
For CID-keyed sources only the Font DICTs used by kept glyphs are kept and
FDSelect is renumbered. The String INDEX is rebuilt with only the strings
still referenced. DICT offsets are written as fixed-width 5-byte integers so
the layout is computed in one pass.

**Writing sfnt.** Tables are sorted by tag, padded to 4 bytes, with correct
`searchRange`/`entrySelector`/`rangeShift`, per-table checksums and
`head.checksumAdjustment = 0xB1B0AFBA - sum`.

## Bad input

Every parser takes untrusted bytes and returns `Result<_, Error>`; nothing
indexes slices with input-derived values without a check. Limits:

- Composite depth 16, cycle detection, at most 65,535 points per glyph for
  point matching.
- Charstrings: stack 513, subroutine depth 10, 1,000,000 operators per glyph,
  transient array 32 entries.
- INDEX counts and offsets are validated against the data length before use;
  an offset past the end returns `Err`.
- Subsetting refuses outputs over 256 MiB and glyph ids beyond the font.
- Counts drive loops only over data that is already bounds-checked, so a huge
  declared count fails fast at the first out-of-range read instead of
  allocating.

## Shaping later

Shaping will be a separate module driven by `GSUB`/`GPOS` lookups, built on
the script/feature lists parsed now (`LayoutTable` already resolves
extension lookups and records lookup types and flags). The first step, worth
doing on its own, is `GPOS` pair adjustment (lookup type 2, formats 1 and 2)
for the `kern` feature, so `map_text` kerns fonts that have no `kern` table.
Then:

1. Itemize text by script and direction (bidi runs for Arabic).
2. Map characters to glyphs (cmap), then run script-specific preprocessing:
   Arabic joining analysis (assign `isol`/`init`/`medi`/`fina` per character
   from Unicode joining types), Indic (Devanagari) syllable clustering and
   reordering (reph, pre-base matras, `nukt`/`akhn`/`rphf`/`blwf`/`half`/
   `pstf`/`pres`/`abvs`/`blws`/`psts`/`haln` features in order).
3. Apply GSUB lookups for the enabled features (single, multiple, alternate,
   ligature, contextual and chained contextual, extension), honouring lookup
   flags and mark filtering via `GDEF` classes.
4. Apply GPOS (pair kerning, cursive, mark-to-base, mark-to-ligature,
   mark-to-mark, contextual), replacing `kern`-table kerning.
5. Produce glyph ids with cluster indexes so the PDF writer can build an
   `ActualText` or `ToUnicode` mapping for ligatures.

## Test plan

- Unit tests per module: reader bounds, cmap formats built by hand, INDEX and
  DICT decoding, charstring operators on hand-made charstrings (flex forms,
  hintmask with implied vstem, arithmetic, subroutine bias, recursion limit),
  composite transforms.
- Fixtures (`tests/data`, licences in `tests/data/README.md`): a TrueType
  font with composite glyphs, a TrueType subset with a `kern` table, a CFF
  OpenType subset with subroutines, the same as CID-keyed CFF, and expected
  values dumped by an independent rasterizer library at development time
  (advances, bounding boxes, outlines, cmap). A TrueType Collection is built
  in the test from two fixtures.
- Subset round trips: every kept glyph's outline and advance must equal the
  original's, in both id modes, with hinting kept and dropped, CFF CID-keyed,
  name-keyed and desubroutinized; the subset must re-parse and its checksums
  must be valid.
- Malformed input: truncated files at every length of a header region and
  at 300 points over each file, random byte corruption with a fixed-seed
  PRNG over all fixtures and inside each table (every public call, including
  subsetting, must return without panicking, and any subset written must
  parse), cyclic composites, recursive subroutines, absurd counts. A longer
  random run of 100,000 damaged files is an ignored test for use before
  releases.
- Development-only checks (ignored tests, need fonts installed on the
  machine): every glyph of 16 system fonts (TrueType, CFF, CID-keyed CFF,
  a collection; about 165,000 glyphs) against reference dumps, and subsets
  of all of them re-checked glyph by glyph by this crate and by the
  independent rasterizer.

Current counts: 45 unit tests, 23 integration tests, 1 doc test, and 4
ignored development tests (fixture generation, long random run, system
fonts).
