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
  `GPOS`.
- Shapes text (`Font::shape`): `GSUB` substitution and `GPOS` positioning
  with a default engine (Latin, Greek, Cyrillic, CJK and every other script
  without its own engine), an Arabic engine (joining forms, also used for
  Syriac) and an Indic engine for Devanagari (Hindi, Marathi, Sanskrit,
  Nepali). See "Shaping".
- Splits text into script runs (`script_runs`).
- Produces glyph outlines in font units through the `OutlineBuilder` trait
  (move, line, quadratic, cubic, close). An `Outline` type that records the
  commands is provided for callers that want a list.
- Computes the values a PDF `FontDescriptor` needs (`Font::pdf_metrics`).
- Maps text to glyphs through the cmap, with advances and `kern` pair
  kerning, and measures text width (`map_text`, `text_width`). These two
  do not apply kerning that exists only in `GPOS` (common in newer fonts);
  `shape` does.
- Subsets fonts: TrueType and CFF, keeping original glyph ids or renumbering.

## What it does not do (this stage)

- WOFF/WOFF2, CFF2 and variable fonts (`fvar`, `gvar`), bitmap and colour
  glyph tables (`CBDT`, `sbix`, `COLR`, `SVG `).
- TrueType hinting (the bytecode is copied or dropped, never run) and CFF
  hint application (hints are parsed only to skip them correctly).
- The Unicode bidirectional algorithm. `shape` shapes one run in one
  direction; splitting a mixed line into directional runs and ordering them
  is the caller's job.
- Indic scripts other than Devanagari (Bengali, Tamil and the rest go
  through the default engine, which forms many conjuncts but does not
  reorder), the Universal Shaping Engine scripts, Thai/Lao, Hangul jamo
  composition, Myanmar and Khmer.
- Vertical text (`vert`/`vrt2`, vertical origins and advances).
- Fallbacks for fonts without the needed `GSUB`/`GPOS` data: Arabic shaping
  through presentation-form characters (a font with no Arabic joining
  features keeps the nominal letters) and positioning marks from glyph
  bounding boxes (marks stay where the font's own offsets put them).
- Automatic fractions (`frac`/`numr`/`dnom` around U+2044); a caller can
  turn `frac` on, which then applies to the whole run.
- Glyph variants from `cmap` format 14 variation sequences: a base and its
  variation selector are shaped as the nominal glyph plus the selector,
  which the font's own lookups may handle.
- Device tables and variation deltas in `GPOS` (output is in font units at
  no particular size, where they do not apply).
- `map_text`/`text_width` stay one-character-per-glyph with `kern`-table
  kerning; they do not shape.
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
// Shaping
pub enum Direction { Ltr, Rtl }
pub struct ShapeOptions<'a> { script: Option<Tag>, language: Option<Tag>,
                              direction: Option<Direction>, features: &'a [(Tag, bool)] } // Default
pub struct ShapedGlyph { glyph: GlyphId, cluster: usize, x_advance: i32, y_advance: i32,
                         x_offset: i32, y_offset: i32 }   // font units
impl Font<'_> { pub fn shape(&self, text: &str, opts: &ShapeOptions) -> Result<Vec<ShapedGlyph>>; }
pub fn script_runs(text: &str) -> Vec<(Range<usize>, Tag)>;
pub fn script_direction(script: Tag) -> Direction;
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

## Shaping

`Font::shape(text, opts)` turns one run of text (one script, one direction)
into positioned glyphs. The model is the OpenType one: characters are mapped
to glyphs, a script engine prepares them, `GSUB` lookups substitute and
`GPOS` lookups position, all selected through the script, language system
and features of the font. Code lives in `src/shape/`.

### Input and output

- `script`: an OpenType script tag (`latn`, `arab`, `deva`, `dev2`, `hani`,
  `kana`, `hang`, `DFLT`, ...) or an ISO 15924 code (`Latn`, `Deva`, `Hira`).
  `None` takes the script of the first character that has one. Devanagari
  tries `dev2` then `deva` in the font; every script falls back to `DFLT`,
  `dflt` and `latn` like the OpenType specification describes.
- `language`: an OpenType language-system tag (`MAR `, `HIN `, `URD `), or an
  ISO 639 code written lower case and padded with spaces (`mr  `, `hi  `),
  which is mapped for the languages the site writes. Unknown languages use
  the script's default language system.
- `direction`: `None` takes the script's own direction (right to left for
  Arabic, Hebrew, Syriac, Thaana, N'Ko; left to right otherwise). A
  direction against the script's own direction is honoured the way shaping
  engines usually do it: graphemes are reversed and the run is shaped in the
  script's direction.
- `features`: turn features on or off for the whole run (`(liga, false)`,
  `(smcp, true)`). They are applied after the engine's own features.
- Output, in visual order for the direction (a right-to-left run comes out
  right to left, reversed from logical order): glyph id, cluster (byte offset
  of the first character of the cluster in `text`), advances and offsets in
  font units. Clusters are graphemes (a base and its marks share the
  cluster of the base) merged further wherever glyphs ligate, split or move
  (a Devanagari syllable whose matra moved is one cluster). In logical order
  clusters never decrease; after a right-to-left reversal they never
  increase. A PDF writer maps each cluster's glyphs to the text from its
  offset to the next cluster's offset (`ActualText`/`ToUnicode`).

### Pipeline

1. **Characters.** Decode UTF-8 with byte offsets. Each character gets
   Unicode properties from generated tables: general category, combining
   class, default-ignorable, joining type, Indic category and position.
   Graphemes (a character plus following marks and joiners) are merged into
   one cluster.
2. **Mirroring.** In a right-to-left run, mirrored characters (`(` and `)`,
   `<`, `«` ...) are replaced by their mirror when the font has it; the
   others get the `rtlm` feature.
3. **Normalization.** A character the font lacks is decomposed (canonical
   decomposition, recursively) when the font has all the parts; runs of
   marks are put in canonical order by combining class (with the Arabic
   shadda placed first and Arabic modifier marks moved to the front, as fonts
   expect); a base and a following mark are recomposed when the font has the
   composed character and Unicode allows the composition. A character
   followed by marks is always decomposed, so the marks can be ordered and
   recomposed with it. The Indic engine decomposes even characters the font
   has (so `क़` U+0958, a composition exclusion, is shaped as `क` + nukta,
   the way fonts are built). A space character the font lacks (en, em,
   thin, hair, figure, punctuation, narrow no-break, ideographic space)
   is drawn with the font's space glyph and gets its width when positioning
   starts: a fraction of the em, the width of a digit or a period, or half
   a space.
4. **Glyphs.** cmap lookup; `GDEF` glyph classes (or, without them, marks
   from the general category) and mark attachment classes.
5. **Plan.** Features are collected in stages: common ones (`ccmp`, `locl`,
   `rlig`, `calt`, `clig`, `liga`, `rclt`, `kern`, `mark`, `mkmk`, `curs`,
   `dist`, `abvm`, `blwm`), the engine's own, then the caller's. Features of
   the same stage are merged and their lookups are applied in lookup-list
   order, once each, which is what fonts are designed for. Each feature gets
   a mask bit (global features share one); a lookup applies only to glyphs
   whose mask has its bit. Between stages an engine can run a pause step
   (Arabic: none needed; Indic: syllables, initial and final reordering).
6. **`GSUB`** (below), then default ignorables are hidden later.
7. **Positioning.** Advances from `hmtx`; `GPOS` lookups for the positioning
   features. When the chosen `GPOS` language system has no `kern` feature
   (or there is no `GPOS`), the `kern` table is applied (the pair value
   split between the two glyphs' advances as other engines do). Mark advances are zeroed (default and Arabic engines, after
   `GPOS`; with no `GPOS` the zeroing shifts the mark back over its base).
   Attachments are resolved last: a mark's offset adds its base's offset and
   the advances between them; cursive chains add the parent's cross-stream
   offset.
8. **Default ignorables** (ZWJ, ZWNJ, variation selectors, bidi controls,
   soft hyphen ...) that no lookup consumed become the space glyph with zero
   advance (or are removed when the font has no space glyph), keeping their
   cluster.
9. **Order.** Right-to-left runs are reversed.

### `GSUB` and `GPOS`

Tables are read in place from the font bytes, nothing is pre-decoded: a
lookup is located by index (with extension subtables resolved to the type
they wrap), Coverage (formats 1 and 2) and ClassDef (formats 1 and 2) are
binary searches or direct indexes, so applying a subtable to a glyph is
O(log n) in the coverage size.

The glyph buffer keeps, per glyph: glyph id, original character, cluster,
mask, glyph properties (GDEF class, mark attachment class, substituted /
ligated / multiplied flags), ligature properties (ligature id, component
index or component count), Unicode properties and engine data (Arabic
action, Indic category, position and syllable). Positions are a parallel
array with advance, offset and an attachment link (type and relative index
of the glyph it hangs on).

`GSUB` lookups run left to right with an input array and an output array:
a substitution writes to the output and advances the input, so a lookup over
the whole run is O(n) apart from matching. Backtrack context is matched
against the output (already substituted glyphs), input and lookahead against
the input. Reverse chaining single substitution runs right to left in place.
Supported: single (1, 2), multiple, alternate (the first alternate),
ligature, context (formats 1 to 3), chaining context (1 to 3), extension,
reverse chaining. `GPOS`: single (1, 2), pair (format 1 glyph pairs, format
2 class pairs), cursive, mark-to-base, mark-to-ligature, mark-to-mark,
context, chaining context, extension. Value records apply placement and
advance; anchors use their design coordinates (formats 1 to 3; contour
points and device tables do not apply at no size).

Matching follows the specification's rules for skipping glyphs: the lookup
flags ignore base glyphs, ligatures or marks, marks of another attachment
class, or marks outside a `GDEF` mark filtering set. Default ignorables are
skipped in context, and ZWJ in input unless the feature asks for manual
joiners (Indic features do). Contexts of per-syllable features stay inside
one syllable. Ligatures record which component each following mark belongs
to, so mark-to-ligature attaches a mark to the right component, and marks
are not ligated across components of different ligatures. Mark-to-base finds
the previous non-mark glyph (remembering the last base found, so a long run
of marks is O(n), not O(n²)), and does not attach to the second and later
glyphs of a multiple substitution.

Nested lookups (from context rules) are applied at the matched positions;
the positions are kept in sync when a nested lookup changes the glyph count,
as the specification requires.

### Engines

**Default.** Features `rvrn` (own stage), then `ltra`/`ltrm` or
`rtla`/`rtlm`, `ccmp`, `locl`,
`rlig`, `calt`, `clig`, `liga`, `rclt`, and for `GPOS` `abvm`, `blwm`,
`mark`, `mkmk`, `curs`, `dist`, `kern`. Used for Latin, Greek, Cyrillic,
Hebrew, CJK (Han, kana, Hangul syllables) and every script without its own
engine.

**Arabic** (also Syriac). Joining analysis runs a 7-state machine over
joining types (U, L, R, D with C treated as D, transparent T skipped, and
the Syriac Alaph and Dalath-Rish groups) and assigns each letter one of
`isol`, `fina`, `fin2`, `fin3`, `medi`, `med2`, `init`; each of those is its
own feature with its own mask bit and stage, applied in that order after
`ccmp`/`locl`, followed by `rlig`, `rclt`, `calt` (one stage) and the common
features. Joining types come from Unicode data (Arabic, Arabic Supplement,
Arabic Extended-A/B, Syriac, N'Ko, Mongolian and the joiners); characters
not listed are transparent when they are marks or format characters and
non-joining otherwise. Marks are zero-width after `GPOS`.

**Indic (Devanagari).** Characters get an Indic category (consonant, Ra,
independent vowel, nukta, virama, matra, syllable modifier, cantillation
mark, placeholder, dotted circle, ZWJ, ZWNJ, symbol, other) and a position
(from the Unicode positional category: a left matra is pre-base, other
matras come after subjoined forms). Steps:

1. Syllables: a longest-match scanner over categories recognises consonant
   syllables, vowel syllables, standalone clusters, symbol clusters and
   broken clusters (a mark with no base). The patterns are small regular
   expressions (`src/shape/indic_patterns.rs`, compiled only in tests)
   turned into one DFA of 153 states that is committed as a table
   (`indic_machine.rs`); a test checks that the table matches the patterns.
   Longest match can scan far ahead before settling for a shorter match,
   so the scanner remembers which (state, position) pairs lead nowhere and
   never scans one twice: O(n · states) in the worst case, about O(n) in
   practice, with a bit per state and character of memory.
2. `locl`, `ccmp` (per syllable), then initial reordering:
   consonant positions are refined by asking the font (a consonant whose
   halant form the `blwf`/`vatu` lookups would substitute is below-base, one
   `pstf`/`pref` would substitute is post-base); a dotted circle (U+25CC) is
   inserted at the start of each broken cluster when the font has it; then
   per syllable: the base consonant is the last consonant that has no
   below-base or post-base form, skipping a leading Ra + halant that the
   `rphf` lookups would turn into a reph (the reph then sits at the start,
   marked to become a reph); pre-base consonants, the pre-base matra, base,
   below and post forms are sorted by position (stable), nuktas, halants and
   joiners travel with the character before them; masks are set (`rphf` on
   the reph, `half` (and `blwf`) before the base, `blwf`/`abvf`/`pstf` after
   it, `pref` on a halant + Ra pair that would form one, ZWNJ removes `half`).
   With the old `deva` tag the first post-base halant moves after the last
   consonant.
3. Basic features, each in its own stage and per syllable: `nukt`, `akhn`,
   `rphf`, `rkrf`, `pref`, `blwf`, `abvf`, `half`, `pstf`, `vatu`, `cjct`.
4. Final reordering per syllable: find the base again; move the pre-base
   matra to just before the base, after the last standalone halant (the one
   that did not ligate into a half form); move the reph after the first
   standalone halant or else to the end of the syllable before syllable
   modifiers; move a formed pre-base Ra; apply `init` to a word-initial
   pre-base matra.
5. `init`, `pres`, `abvs`, `blws`, `psts`, `haln` with the common features
   (`liga` is off for Indic), then `GPOS`. Marks keep their advances (fonts
   for Indic scripts zero them themselves).

Cluster merging follows every move: a reordered pre-base matra or reph
merges the clusters it crosses, so a syllable that reorders ends up as one
cluster.

### Script runs

`script_runs(text)` splits text by Unicode script (generated table of all
scripts). Common characters (spaces, digits, punctuation) and inherited
ones (combining marks) join the run before them; Common at the start of
the text joins the first run with a real script. Tags are OpenType script
tags (`latn`, `arab`, `deva`, `hani`, `kana` for both kana scripts, `hang`);
text with no script at all is one `DFLT` run. Runs are not bidi runs:
digits and Latin inside Arabic are separate runs whose direction and order
the caller decides.

### Unicode data

`src/shape/unicode_tables.rs` is generated by
`scripts/gen_unicode_tables.py` from the Unicode Character Database as
shipped with the system's Python (general category, combining class,
decompositions, composition) and Perl (`Unicode::UCD`: script, joining type
and group, Indic syllabic and positional categories, bidi mirroring glyph,
default-ignorable). Ranges are stored as inversion maps packed into `u32`
(code point << 8 | value) and found by binary search; decompositions and
compositions are sorted triples. About 40 KB of data in all. The Indic
categories follow the syllabic categories with a few documented overrides
(characters that behave like bindus, tone marks, consonants or standalone
symbols in practice). The script is run by hand when Unicode is updated;
the generated file is committed.

### Bad input and limits

Every table read is bounds-checked; a subtable that does not parse is
skipped as if it did not match, so a damaged lookup cannot stop the rest of
the run from shaping. Limits: nested lookups 64 deep, context sequences 64
glyphs, the buffer may grow to 64 glyphs per input character (at least
16384 glyphs; past 4 Mi glyphs only to four times the input), and an
operation budget of 1024 per input character (at least 16384) counts every
subtable tried, every glyph a context match steps over and every nested
call; when it is used up, shaping stops applying lookups and returns what
it has. Real fonts use a few dozen operations per character. Attachment
chains are followed at most 64 deep and cyclic links are broken; the
advances between a mark and its base come from running totals, so long
runs of marks stay linear. Position arithmetic wraps instead of
overflowing. Input text over 16 MB returns `Error::Limit`. `shape` never
panics.

### Test plan (shaping)

- Unit tests for each lookup type on hand-built `GSUB`/`GPOS` tables:
  single (both formats), multiple (including deletion), alternate,
  ligature (with marks between components and mark component tracking),
  context and chaining context in all three formats with nested lookups
  that grow and shrink the buffer, reverse chaining, extension; single and
  pair positioning (glyph pairs and class pairs), cursive, mark-to-base,
  mark-to-ligature, mark-to-mark; lookup flags (ignore marks, attachment
  type, mark filtering sets).
- Unit tests for the Unicode tables, normalization, Arabic joining states,
  the Indic syllable scanner, script runs.
- Real fonts (`tests/data`: Caladea as it is, and subsets of DejaVu Sans
  and Noto Sans Devanagari made by this crate's subsetter with glyph ids
  unchanged and `GSUB`, `GPOS` and `GDEF` copied in): 225 cases of Latin ligatures and
  kerning, Arabic words, Devanagari words (reph, i-matra, conjuncts, half
  forms, nukta, Marathi eyelash Ra, ZWJ/ZWNJ, broken clusters), feature,
  language and direction options, and a fixed batch of random strings,
  compared glyph by glyph (id, cluster, advances and offsets) with results
  recorded from an independent shaping implementation at development time
  (`tests/data/shaping-expected.txt`), so the tests run with only Rust.
  During development the same comparison ran over about 19,000 more runs
  (words, random and structured strings, every Indic category in several
  contexts, long texts) on ten installed fonts with exact agreement; an
  eleventh font, with no Arabic data in `GSUB`, differs only where the
  missing presentation-form fallback would apply. On the full Noto Sans
  Devanagari font, 5,000 more random Devanagari strings (with Vedic and
  extended characters, ZWJ/ZWNJ and feature and language options) agreed
  exactly as well.
- Random tests: random bytes in place of `GDEF`, random lookups of every
  type in `GSUB` and `GPOS`, every truncation of a small table, and random
  text in every engine (and every script tag, either direction) must return
  without panicking, with clusters that are character boundaries of the
  text.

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

Current counts: 72 unit tests, 29 integration tests, 5 doc tests, and 6
ignored development tests (fixture generation, the Indic machine
generator, long random run, system fonts).
