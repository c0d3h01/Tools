# tools-pdf-font design

Fonts inside PDF files (ISO 32000-1 §9, ISO 32000-2 §9) and text extraction.
This crate sits between `tools-pdf` (objects, streams, content operators) and
`tools-font` (TrueType and OpenType programs). It answers two questions:

1. For a font resource and the bytes of a string operand: which glyphs are
   shown, what Unicode text they stand for, how far each advances, and what
   outline each one draws (for the page renderer).
2. For a page: which text is on it, where, in which font and size (for the
   converters, the AI tools, search and redaction), in the shape the site's
   reading-order code (`src/engine/text/structure.ts`) already consumes.

## What the site needs

The site's `pageText` function (in `src/engine/pdf/`) is the only text
entry point; the converters, the AI tools and OCR, redaction and compare all
go through it. Per page it needs the displayed page size and, per text item:
the string, the item's text matrix in page user space (`transform`, from
which it takes the origin and the font size as `hypot(c, d)`), the advance
`width` in page units, and a font name plus family (used to guess bold and
italic). Items come in content order; reading order is rebuilt by
`structure.ts`. This crate supplies exactly that ([`TextItem`]), plus the
display-space runs that `pageText` computes from it ([`PageText`],
[`TextRun`]), so the TypeScript side can either keep its own conversion or
take the runs directly.

## What it does

* **Font dictionaries** (§9.5 to §9.7): `Type0` with `CIDFontType0` or
  `CIDFontType2` descendants, `TrueType`, `Type1`, `MMType1`, `Type3`. Font
  descriptors (flags, metrics, `MissingWidth`, `FontWeight`, `ItalicAngle`),
  widths (`/Widths` with `/FirstChar`, `/W`, `/DW`, `/W2`, `/DW2`),
  `/ToUnicode`, `/Encoding` (names, dictionaries with `/BaseEncoding` and
  `/Differences`, CMaps by name or stream with `/UseCMap`), `/CIDToGIDMap`,
  Type 3 `/CharProcs`, `/FontMatrix` and `/Resources`.
* **Embedded programs**: `FontFile` (Type 1, plain or PFB-segmented, binary
  or hex eexec part), `FontFile2` (TrueType), `FontFile3` with `/Type1C`,
  `/CIDFontType0C` (bare CFF) or `/OpenType`. The declared kind is only a
  hint: the bytes are sniffed (sfnt version, `OTTO`, `%!` or the PFB
  marker, CFF header) and the readers are tried in the order that suggests,
  then the others, because files often label a CFF program `FontFile` or a
  TrueType program `/Type1`.
* **Type 1 programs** (module [`type1`]), written here: cleartext part
  (`FontName`, `FontMatrix`, `FontBBox`, `Encoding` as `StandardEncoding` or
  a `dup code /name put` array, `WeightVector`), eexec decryption
  (r = 55665, hex or binary), charstring decryption (r = 4330, `lenIV`, -1
  meaning none), `Subrs` and `CharStrings`, and a charstring interpreter:
  `hsbw`, `sbw`, all path operators, `closepath`, `callsubr`/`return`,
  `callothersubr` with flex (0, 1, 2), hint replacement (3) and the
  multiple-master blend subroutines (14 to 18, blended with the font's
  `/WeightVector`), `pop`, `setcurrentpoint`, `seac` and `div`; hint
  operators are read and ignored.
* **Bare CFF** (module `cff`): header, INDEXes, Top DICT, charset (formats 0
  to 2), built-in encoding (formats 0 and 1 with supplements; the predefined
  Standard encoding), FDArray and FDSelect (formats 0 and 3) for font
  matrices, and glyph names (391 standard strings plus the String INDEX).
  Outlines are drawn by `tools-font` after wrapping the CFF in a minimal
  `OTTO` font (`head`, `hhea`, `maxp`, `hmtx`, `CFF `), so the renderer
  sees one CFF interpreter for every CFF glyph.
* **TrueType lookups** (module `sfnt`): `cmap` subtables picked by platform
  and encoding (formats 0, 4, 6, 12) as §9.6.6.4 requires, which
  `tools-font` (which picks one best subtable) does not offer; `post` glyph
  names (formats 1, 2 and 2.5, with the 258 standard Macintosh names).
* **Encodings**: StandardEncoding, WinAnsiEncoding, MacRomanEncoding,
  MacExpertEncoding, the Symbol and ZapfDingbats built-in encodings, and
  `/Differences`. Glyph names become Unicode through the Adobe Glyph List
  (4,281 names), the ZapfDingbats names (`a1` to `a191`, through their
  codes), `uniXXXX` (several code points allowed), `uXXXX` to `uXXXXXX`,
  suffixes after a period (`a.sc`) and ligatures with underscores (`f_f_i`).
* **CMaps** (module [`cmap`]): embedded CMaps and `/ToUnicode` streams:
  `codespacerange`, `cidchar`, `cidrange`, `notdefchar`, `notdefrange`,
  `bfchar`, `bfrange` (incrementing destination and destination arrays),
  `usecmap` (resolved through a caller-supplied lookup with a cycle guard and
  a depth limit) and `/WMode`. `Identity-H` and `Identity-V` are built in.
  Codes are split by the codespace ranges with the rule of §9.7.6.2 (match
  the shortest prefix that fits a range of that length; an unmatched byte
  run takes the shortest range length and maps to CID 0).
* **Glyph access** ([`PdfFont::glyphs`]): for each character code of a
  string, a [`Glyph`] with the code and its byte length, the CID, the
  Unicode text, the glyph source (glyph index in the embedded or fallback
  program, or the Type 3 glyph procedure), the horizontal advance in text
  space (`w0 / 1000`, or through the Type 3 `FontMatrix`), the vertical
  metrics for vertical writing (`w1`, `v`), and whether word spacing applies
  (single-byte code 32). [`PdfFont::outline`] draws a glyph through
  `tools_font::OutlineBuilder` in text-space units (one em is 1.0; the
  program's font matrix, or 1/unitsPerEm for TrueType, applied), so the
  renderer only multiplies by the text rendering matrix. Type 3 glyphs come
  back as the decoded glyph procedure, the font matrix and the font's
  resources for the renderer to run.
* **Fonts that are not embedded**: the 14 standard names and their common
  aliases (Arial→Helvetica, TimesNewRoman→Times-Roman, CourierNew→Courier,
  with `,Bold`, `-BoldMT`, `PSMT` and similar suffixes) map to a
  [`FontClass`] (serif, sans or mono; bold; italic; or Symbol/ZapfDingbats).
  Other names are classified from their words and the descriptor flags
  (FixedPitch, Serif, Italic, ForceBold, `FontWeight`, `ItalicAngle`).
  Callers hand over fallback font programs per class ([`Fallbacks`], e.g. the
  OFL fonts the site ships); glyphs are found in them by Unicode, and a
  fallback glyph is stretched horizontally to the width the PDF gives it
  (by a factor clamped to 0.25 to 4). Standard-14 width metrics (from the
  Core 14 AFM files) are built in and used when `/Widths` is missing, as
  readers are expected to.
* **Text extraction** ([`TextExtractor`]): runs a page's content stream and
  Form XObjects (recursively, with a cycle guard and depth and work limits)
  with the text state of §9.3 (`Tc`, `Tw`, `Tz`, `TL`, `Tf`, `Ts`, saved
  by `q`/`Q`; `Tm`/`Tlm`, `BT`, `Td`, `TD`, `T*`, `Tj`, `TJ` with kerning,
  `'`, `"`, fonts set through `gs`), the CTM (`cm`, form `/Matrix`), and
  marked content (`/ActualText` spans, inline or through `/Properties`,
  replace the text of the glyphs inside them). Glyphs are grouped into items
  as described below. Invisible text (`Tr 3`, as written by OCR) is
  extracted like any other; text drawn through a singular matrix (zero
  size) is not. Fonts are loaded once per document and cached by object.

## What it does not do

* **Predefined CJK CMaps** (`UniJIS-UCS2-H`, `90ms-RKSJ-H`, `GBK-EUC-H`,
  `UniGB-UTF16-H`, ... and the Adobe-Japan1/GB1/CNS1/Korea1 CID-to-Unicode
  tables) are not bundled; they are several megabytes. What happens instead:
  the CMap name picks code lengths (`UCS2`/`UTF16` names: two bytes, or
  UTF-16 surrogate pairs; `UTF32`: four bytes; `UTF8`: UTF-8 sequences;
  `RKSJ`: Shift-JIS lead bytes; `EUC`, `GBK`, `GBpc`, `B5`, `KSC`, `UHC`,
  `ETen`, `HKscs`: two bytes after a lead byte of 0x81 or more; otherwise
  two bytes); `UCS2`/`UTF16`/`UTF32`/`UTF8` CMaps give the text directly;
  otherwise text comes from `/ToUnicode`, and with neither the text is left
  empty (never invented). CIDs cannot be known without the CMap file: for
  the Unicode-based CMaps over an embedded TrueType or OpenType program the
  glyph is found through the program's own `cmap` (and for fonts that are
  not embedded, in the fallback program by the text); otherwise the CID is
  0 and the `.notdef` glyph is drawn rather than a guess. Callers that bundle
  CMap files can pass them through [`LoadOptions::cmap_provider`]; they are
  parsed by the same CMap parser (the same lookup serves `usecmap` and
  `/UseCMap`).
* Glyph shaping beyond what the PDF states: PDF positions every glyph, so
  none is needed for drawing. Right-to-left items get a simple reordering
  (see Items) rather than the full bidirectional algorithm, and glyphs that
  a file draws one by one from right to left become separate items.
* Hinting: hints in Type 1 and CFF charstrings are skipped; TrueType
  instructions are never run.
* Type 1 multiple-master fonts are drawn at the instance their own
  `/WeightVector` describes; `MMType1` font names that carry other axis
  values are not re-interpolated. Coordinates are blended in floating point,
  so they can differ from a fixed-point implementation by rounding.
* CID-keyed Type 1 programs (a `FontFile` under `CIDFontType0`) are not
  read as such; a name-keyed Type 1 program there is indexed by CID.
* The CFF Expert and ExpertSubset predefined charsets (1990s expert sets):
  glyph names for those fonts fall back to the PDF encoding; the glyphs are
  still drawn by index.
* Text inside Type 3 glyph procedures, annotations and form-field
  appearances is not extracted (only page content and its Form XObjects).

## Public API (summary)

```rust
// Fonts
pub type CMapProvider = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;
pub struct LoadOptions { pub fallbacks: Fallbacks, pub cmap_provider: Option<CMapProvider> }
pub struct Fallbacks;               // set(FontClass, bytes), get(FontClass): best match by family, weight, slant
pub struct PdfFont;                 // owns everything it needs; no borrows of the document
impl PdfFont {
    pub fn load(doc: &Document, font: &Object, opts: &LoadOptions) -> Result<PdfFont>;
    pub fn kind(&self) -> FontKind;              // Type1, MMType1, TrueType, Type3, CidType0, CidType2
    pub fn program_kind(&self) -> ProgramKind;   // None, Type1, Cff, TrueType, OpenTypeCff
    pub fn base_font(&self) -> &str;             // subset tag removed
    pub fn class(&self) -> FontClass;            // family, bold, italic
    pub fn is_vertical(&self) -> bool;
    pub fn is_embedded(&self) -> bool;
    pub fn uses_fallback(&self) -> bool;
    pub fn metrics(&self) -> &FontMetrics;       // ascent, descent, cap height, bbox, italic angle, flags, ...
    pub fn font_matrix(&self) -> [f64; 6];
    pub fn warnings(&self) -> &[String];
    pub fn glyphs<'f, 'b>(&'f self, bytes: &'b [u8]) -> Glyphs<'f, 'b>;   // iterator of Glyph<'f>
    pub fn outline(&self, g: &Glyph, b: &mut dyn OutlineBuilder) -> Result<bool>;
    pub fn type3_glyph(&self, g: &Glyph) -> Option<Type3Glyph<'_>>;     // content, matrix, resources
}
pub struct Glyph<'f> { code, code_len, cid, text: Cow<'f, str>, source: GlyphSource, width, vertical: Option<VerticalMetrics>, is_space }
pub enum GlyphSource { Missing, Program(u16), Fallback(u16), Type3(u16) }
// Pieces, usable on their own
pub mod type1;      // Type1Font::parse(bytes), glyph names and indexes, outline(index, builder), advance; decrypt, encrypt
pub mod cmap;       // CMap::parse(bytes, provider), identity(vertical), predefined(name), next_code, cid, unicode
pub mod encoding;   // BaseEncoding, Encoding with differences
pub mod glyphlist;  // glyph name -> Unicode
pub mod standard14; // Standard14 names, widths, metrics; FontClass; descriptor flags
// Text
pub struct TextExtractor<'d>;       // one per document; caches fonts by object
impl TextExtractor<'_> {
    pub fn new(doc: &Document) -> Self;
    pub fn with_options(doc: &Document, opts: ExtractOptions) -> Self;  // load options and limits
    pub fn items(&mut self, page: usize) -> Result<TextContent>;       // TextItem list + warnings, page user space
    pub fn page_text(&mut self, page: usize) -> Result<PageText>;      // display-space runs
    pub fn plain_text(&mut self, page: usize) -> Result<String>;
}
pub struct TextItem { text, transform: [f64; 6], width, height, font_name, family, bold, italic, dir: Direction, has_eol }
pub struct PageText { width, height, runs: Vec<TextRun> }
pub struct TextRun { text, x, y, w, size, font, bold, italic }   // as the site's pageText
```

## Data structures and algorithms

**Font model.** `PdfFont` is built once per font object and holds:
the kind, the base name, the descriptor values, a program (none, Type 1, or
an sfnt program: TrueType, OpenType, or a bare CFF wrapped as `OTTO`, with
its units per em, CFF font matrices and glyph names, `post` names and the
program's `cmap` both ways), an optional fallback program, and the
code-to-glyph data:

* simple fonts and Type 3 fonts: a 256-entry table, each entry holding the
  resolved glyph source, the Unicode text (computed once) and the width;
* composite fonts: the CMap (code ranges, CID ranges, sorted for binary
  search), `/W` as sorted CID ranges (binary search, O(log n); where ranges
  overlap, the one that starts first wins), `/W2` likewise, the
  CID-to-glyph map (`/CIDToGIDMap` stream, the CFF charset, or identity)
  and the ToUnicode CMap; each glyph is resolved when decoded.

All program bytes are owned, so a `PdfFont` outlives the `Document` borrow
and can be shared by a renderer (it is `Send + Sync`).

**Simple-font glyph selection** follows §9.6.6:
* Type 1 programs: code → glyph name (`/Differences`, else
  `/BaseEncoding`, else the program's built-in encoding; for fonts without a
  program, the standard font's built-in encoding or StandardEncoding) →
  glyph by name; a name the program lacks falls back to the program's own
  encoding for that code, then `.notdef`.
* Bare CFF programs: the same, through the charset's glyph names; CID-keyed
  CFF under a simple font is indexed by code.
* TrueType and OpenType programs (§9.6.6.4): non-symbolic fonts, or fonts
  with an `/Encoding`, map code → name → (CFF glyph name for OpenType CFF)
  → Unicode (glyph list) → (3,1) or (3,10) subtable; then the `post`
  names; then (1,0) through the Mac Roman code of the name. Symbolic fonts
  without an encoding try (3,0) with the code and with the code plus
  0xF000, 0xF100 and 0xF200, then (1,0) with the code, then (3,1). Each
  path falls back to the other before giving up, because the symbolic flag
  is often wrong; a program with no `cmap` at all is indexed by code;
  otherwise glyph 0.
* Not embedded: the Unicode text's first character is looked up in the
  fallback program for the font's class.

**Composite-font glyph selection**: code → CID through the CMap
(`notdefrange` for unmapped codes, else CID 0) → glyph: through
`/CIDToGIDMap` for TrueType programs, through the charset for CID-keyed CFF
programs, the CID itself for name-keyed ones; a glyph id past the
program's glyph count draws glyph 0.

**Unicode text** per code, in order. Simple fonts: `/ToUnicode`; the glyph
name through the glyph list; for TrueType and OpenType programs, the
program's own `cmap` read backwards (glyph → first character; private-use
codes 0xF020 to 0xF0FF of symbol fonts are read as 0x20 to 0xFF); a
printable ASCII code with no glyph name stands for itself; a glyph name
outside the glyph list falls back to the code read as WinAnsi. Composite
fonts: `/ToUnicode`; the code itself for Unicode-based predefined CMaps;
the program's `cmap` backwards; the CFF glyph name. Otherwise empty.
Control characters other than tab, newline and carriage return are dropped
from text.

**Widths** (§9.2.4, §9.7.4.3): `/Widths[code - FirstChar]`, else the
descriptor's `MissingWidth` for codes outside the array. With no `/Widths`
at all: the standard-14 metrics by glyph name when the base name is a
standard font, else the program's advance (Type 1 `hsbw`, CFF charstring
width, `hmtx`), else the fallback program's advance, else `MissingWidth`.
Type 3 widths go through the font matrix. Composite fonts: `/W`, else
`/DW` (1000). Vertical: `/W2`, else `/DW2` ([880 -1000]); `v` defaults to
half the horizontal width.

**Type 1 interpreter.** An operand stack of 48 entries (extra operands are
dropped), a PostScript stack for `callothersubr` results, a subroutine call
depth of 10, and a budget of 100,000 operators per glyph including `seac`
parts. A `moveto` is held until the next drawing operator, so a flex
sequence directly after it starts the contour at the right point; lines of
zero length are dropped. Flex: `1 callothersubr` starts collecting
`rmoveto` points; `0 callothersubr` turns the seven points into two curves
(the first point is the reference point) and leaves the end point for the
following `pop pop setcurrentpoint`, which is then ignored. Hint
replacement (`3`) returns its subroutine number. Blends (14 to 18) take k
values for the first master followed, for each value, by its deltas to
the other masters, and return `value + Σ weight[m] × delta[m]`. Unknown
othersubrs return their arguments. `seac` draws the StandardEncoding base
glyph, then the accent with its origin at `(adx - asb + sbx, ady)`, where
`sbx` is the composite glyph's own side bearing, matching how the accent's
`hsbw` places its side bearing. Coordinates are kept in glyph space (f64)
and the font matrix is applied on output.

**Type 1 file parsing.** PFB segments are joined first. The cleartext part
is tokenized with the `tools-pdf` lexer (PostScript and PDF share the
syntax); `eexec` is searched for, the following bytes are hex-decoded when
the first four are hex digits, then decrypted. In the private part, after
a number the raw bytes are checked for white space, a name and one space;
if the name is `RD`, `-|` or any name the font defines with `readstring`,
the following `n` bytes are taken raw as a charstring. The check works on
raw bytes because the lexer reads `-|` as a number. Linear in the font
size.

**CFF wrapping.** `tools-font` reads only sfnt containers. A bare CFF is
wrapped in an `OTTO` font with a 54-byte `head` (units per em 1000),
`hhea`, `maxp` version 0.5 with the CharStrings count, a one-metric `hmtx`
and the CFF itself, built once per font. Outlines come back in charstring
units and are multiplied by the CFF font matrix (the FD's for CID-keyed
fonts, combined with an explicit Top DICT matrix), not by units per em.

**Program parsing on demand.** `tools-font` borrows the font bytes, so the
sfnt program is parsed again for each outline or advance request (that
reads the table directory and fixed-size headers only); the `cmap` both
ways, the `post` names and the CFF data are read once at load. A renderer
that draws many glyphs should cache outlines per `(font, glyph source)`.

**CMaps.** A CMap is a list of codespace ranges (up to 4 bytes each) and,
per code length, sorted lists of mappings: code ranges to CID, code ranges
to Unicode (start string, incremented in its last code unit, or an
explicit array) and notdef ranges. Entries are stored as ranges, never
expanded, so `<0000> <FFFF> 0 cidrange` costs one entry. Lookups are binary
searches (O(log n)); the most recently defined entry wins where ranges
overlap (a later entry splits an earlier one), which is what `usecmap`
needs (the parent's entries go first). Limits: 1,000,000 entries per CMap,
8 levels of `usecmap`, names already being loaded are skipped (cycle), and
a code is at most 4 bytes.

**Items.** Each shown glyph has an origin in user space (text rendering
matrix `[Tfs·Th 0 0 Tfs 0 Trise] × Tm × CTM`; for Type 3 fonts the font
matrix scaled by 1000 is applied too, so sizes are real em sizes). Glyphs
are appended to the current item while they continue it: same font object,
same orientation and size (the 2×2 part of the matrix within 1%), and a
position that lies on the item's baseline. The glyph's position is mapped
into the item's own coordinates (the inverse of the item's start matrix),
in ems:

* across the baseline by more than 0.5 em: the item ends; when the glyph is
  further down (for vertical text: further left) the item is marked
  `has_eol`;
* along the baseline, the gap after the item's end: below -0.5 em (moving
  back) or above 1.5 em, the item ends (a column or table gap; the reader
  decides); above 0.15 em, a single space is inserted unless the item
  already ends with one or the glyph's text starts with one;
* glyphs whose text is empty or only white space never start an item;
  inside an item they advance it, and white space adds one space (if the
  item does not end with one).

An item's `width` is the distance from its start to the end of its last
glyph advance, times the matrix's horizontal scale; `height` is the size
along the vertical axis. `dir` is `ttb` for vertical fonts; an item whose
strong characters are mostly right-to-left gets `rtl`, and its text is
reversed to logical order while runs of left-to-right letters and digits
inside it keep their order. ActualText spans: the first glyph inside the
span carries the replacement text, the following glyphs only advance; a
span with no glyphs adds nothing. Items whose text is only white space are
dropped and trailing white space is trimmed.

**Plain text** joins items with a space on one baseline and a newline when
an item has `has_eol` or the next item is more than half an em off its
baseline.

**Display space** (`page_text`): the crop box with `/Rotate` applied, origin
at the top left, y downwards. Each item's origin goes through the inverse of
`PageInfo::display_matrix` and is flipped; the size is `hypot(c, d)` of the
item transform, falling back to `hypot(a, b)`, then 10; bold and italic come
from the font class (descriptor and name), not from a pattern on the name.

## Bad input

Every entry point takes untrusted data and returns `Result`; nothing panics.
Indexing uses `get` or checked bounds; sizes use checked or saturating
arithmetic. Limits:

* Type 1: 100,000 operators per glyph, subroutine depth 10, `seac` not
  nested, 65,536 subroutines and charstrings, charstring length at most the
  file length; eexec parsing stops at the data end.
* CFF: offsets checked against the data; INDEX counts bounded by the data
  length; at most 65,535 glyphs; FDArray at most 256 entries; DICT operand
  stacks of 48.
* CMaps: 1,000,000 entries, `usecmap` depth 8 with a visited set, code
  length 1 to 4, CID and Unicode ranges checked for order; a range of 2^32
  codes is one entry and costs nothing.
* Fonts: `/Widths` read at most 65,536 entries and `/W` and `/W2` at most
  262,144 ranges; `/Differences` codes outside 0 to 255 are skipped; at
  most 4,096 Type 3 glyph procedures; a Type 0 font whose descendant is
  itself a Type 0 font is rejected; non-finite and singular font matrices
  are replaced by the default.
* Extraction: Form XObjects nest at most 16 levels, a form that is already
  being run is skipped (cycle), at most 4,096 form invocations and 2,000,000
  glyphs per page, 1,024 saved graphics states and 256 open marked-content
  spans; past a limit extraction stops with a warning and returns what it
  has. Type 3 glyph procedures are never run here, so a Type 3 font that
  uses itself cannot recurse.
* A font that cannot be loaded (broken dictionary, unreadable program) never
  fails a page: its program is dropped with a warning (text still comes
  from `/ToUnicode` and the encoding), or, if the dictionary itself is
  unusable, its text is skipped with a warning.

## Complexity

Loading a simple font is O(program size) for Type 1 (decryption and token
scan) and O(table directory + cmap size) for sfnt programs, plus 256 glyph
lookups. CMaps are O(n log n) to build. Decoding a string is
O(bytes × log ranges). Extraction is O(content size + glyphs × log ranges).

## Test plan

* Unit tests per module: eexec and charstring decryption known answers
  (the Type 1 specification's example), charstring operators on hand-made
  charstrings (flex, hint replacement, `seac`, `div`, subroutines, budget),
  CMap parsing (every operator, `usecmap`, loops, overlapping ranges, code
  splitting with mixed lengths, huge ranges, garbage), glyph-list rules,
  encodings, standard-14 names and widths, `cmap` subtable formats 0, 4, 6
  and 12 and `post` formats, CFF DICT operands, `/W` parsing, fallback
  choice, right-to-left reordering.
* `tests/type1.rs`: Bitstream Charter Regular (`.pfb`) against an outline
  dump by an independent rasterizer library: every glyph's advance and full
  path, within one unit. An ignored test repeats this for any directory of
  fonts and dumps (`TOOLS_T1_DIR`); during development it covered 26 fonts.
* `tests/fixtures.rs`: PDFs made by a separate PDF writer (embedded Type 1,
  standard 14 fonts, a subset TrueType font with a rotated line, a
  predefined CJK CMap font) and the site's `testdata/sample.pdf` and
  `form.pdf`, each checked word for word against the text a separate PDF
  reader extracted, plus positions, sizes and styles.
* `tests/fonts.rs` builds PDFs with `tools-pdf` for each font kind (Type 0
  Identity-H with TrueType and with CID-keyed bare CFF, Type1C, OpenType,
  a CFF program mislabelled as `FontFile`, simple TrueType with
  `/Differences` and symbolic, embedded Type 1 with `/Differences`, the
  standard fonts including Symbol and ZapfDingbats, fallback programs,
  Type 3, vertical writing, ToUnicode with ranges, arrays and surrogate
  pairs, embedded CMaps with `usecmap`) and checks text, CIDs, widths and
  outlines against the program read directly with `tools-font`.
* `tests/extract.rs`: word spaces from positions, kerning and word spacing,
  lines, columns and rise, horizontal scaling, invisible text, ActualText,
  nested forms, looping forms, limits, fonts set by `gs`, rotated pages,
  right-to-left items, broken content, singular matrices.
* `tests/malformed.rs`: random corruption (fixed-seed generator) of every
  fixture PDF and of every kind of embedded program, Type 1 programs cut at
  random points, CMaps from noise, huge width and CID ranges, odd
  dictionaries and a Type 3 font that uses itself: every call returns,
  nothing panics. `TOOLS_FUZZ_ROUNDS` multiplies the rounds for longer runs
  by hand.
