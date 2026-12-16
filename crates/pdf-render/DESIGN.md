# tools-pdf-render design

Draws one PDF page to an RGBA image. It interprets the page's content stream
(ISO 32000-1 §8 graphics, §9 text, §11 transparency, §12.5 annotation
appearances) and drives `tools-raster`, which does the pixel work. Fonts come
from `tools-pdf-font`, objects and filters from `tools-pdf`, JPEG from
`tools-jpeg` and CCITT fax from `tools-tiff`.

## What it does not do

- No colour management. ICC-based spaces use their `/Alternate` (or the
  device space with the same number of components). CMYK goes to RGB with
  the multiplicative formula `(1 - c)(1 - k)`. Lab is scaled to D65 and
  converted with the sRGB matrix.
  Overprint and rendering intents are ignored.
- JPX (JPEG 2000) and JBIG2 images are not decoded: they are skipped with a
  warning.
- Fonts that are not embedded draw nothing unless the caller passes fallback
  programs in `RenderOptions::fonts` (no crate in the workspace ships the
  standard 14 outlines). What was dropped is reported (see Fallback fonts
  below).
- Knockout groups use the rasterizer's approximation (see its design note).
- Soft-mask `/Matte` (pre-blended image data) is not undone.
- Mesh shadings are approximated: patches are split into a grid of small
  Gouraud triangles, coloured by bilinear interpolation of the corner
  colours, without anti-aliasing on their outer edges.
- No hinting, no subpixel text, no thin-line widening beyond what
  `tools-raster` does with stroke adjustment.

## Public API

```rust
pub fn render_page(doc: &Document, page_index: usize, opts: &RenderOptions) -> Result<RgbaImage>;

pub struct RenderOptions {
    pub scale: f64,                // pixels per point; .dpi(dpi) sets it
    pub background: [u8; 4],       // straight RGBA, white by default
    pub max_pixels: Option<u64>,   // refuse larger pages (Error::TooLarge)
    pub annotations: bool,         // draw /AP /N appearances (true)
    pub fonts: LoadOptions,        // fallback font programs, CMaps
    pub max_operations: usize,     // operators + glyphs per page (5 000 000)
    pub image_filter: Filter,      // resampling when /Interpolate is absent
}

pub struct RgbaImage { pub width: u32, pub height: u32, pub data: Vec<u8> }  // straight RGBA, rows from the top

pub struct Renderer<'d>;           // new(doc, opts), render(i), page_size(i), warnings(), take_warnings(),
                                   // missing_fallbacks(), take_missing_fallbacks()

pub enum Error { Pdf(..), TooLarge { width, height, limit }, TooComplex { limit }, Options(&str), Canvas(..) }
```

`Renderer` keeps loaded fonts, glyph outlines and parsed colour spaces
between pages of one document, and collects warnings: plain sentences about
parts that could not be drawn (a broken image, a font that failed to load).

### Fallback fonts

`Renderer::missing_fallbacks() -> &[FontClass]` lists the classes of fonts
whose text was not drawn because the font is not embedded and no fallback
could stand in: none was given (any program `Fallbacks::get` picks counts,
so one sans-serif fallback covers every class) or the one given could not
be read. The list is sorted by `FontClass`'s order and has no repeats. It
is kept apart from the warnings: `take_warnings` leaves it and
`take_missing_fallbacks` returns and clears it, so a caller can read
warnings per page and the report per document, or the other way round.

The check runs in the text showing operators, so it covers text wherever a
content stream runs: the page, Form XObjects at any depth, Type 3 glyph
procedures, tiling pattern cells, soft-mask groups and annotation
appearances (only when `annotations` is on). Only text that would mark the
page counts: render mode 3 (invisible, the text layer of most scans) and
text in optional content that is off need no fallback; clipping modes (4
to 7) do. An empty string counts for nothing.

Each such font also gets one warning, under the usual rules (no repeats,
at most 200), naming the font and the class, for example: "Text in the
font Helvetica was not drawn because the font isn't embedded and no
fallback was given for sans-serif regular." When a fallback was given but
could not be read, the sentence ends "and its fallback font could not be
read."

## Structure

| Module | Role |
| --- | --- |
| `lib.rs` | Options, page geometry (crop box, `/Rotate`, `/UserUnit`, scale), the `Renderer`. |
| `render.rs` | The interpreter: graphics state stack, paths, clipping, colour operators, `gs`, soft masks, Form XObjects, optional content, fonts cache. |
| `text.rs` | Text state and showing operators, glyph outlines, render modes, Type 3 glyphs. |
| `image.rs` | Image XObjects and inline images: decoding, `/Decode`, colour-key and stencil masks, `/SMask`. |
| `shading.rs` | Shadings (types 1 to 7), shading and tiling patterns. |
| `annot.rs` | Annotation appearance streams. |
| `color.rs` | Colour spaces and conversion to RGB. |
| `function.rs` | PDF functions: sampled, exponential, stitching, PostScript calculator. |
| `state.rs`, `util.rs` | Graphics state types and small helpers. |

### Page geometry

The display matrix of `tools-pdf` maps the rotated crop box to user space;
its inverse followed by `[s 0 0 -s 0 h·s]` (with `s = scale × UserUnit`)
gives the base CTM from user space to pixels. The image is
`ceil(w·s) × ceil(h·s)` pixels; the size is checked against `max_pixels`
and the rasterizer's own limit (2^26 pixels, 32768 per side) before any
allocation.

### Interpreter

Content is parsed by `tools_pdf::content::parse` into operations and run
one by one. Each content stream (page, form, pattern cell, Type 3 glyph,
soft-mask group, appearance) runs in a `Frame` that holds its resources,
path under construction, text matrices and `q` stack; the graphics state
(`GState`) is cloned on `q` (the clip is reference-counted, so this is
cheap). Unbalanced `q` are restored at the end of each stream; extra `Q`
are ignored.

Colours are converted to RGB when set, so filling never touches colour
spaces. A pattern colour keeps a reference to the pattern object and the
CTM of the stream that set it (the pattern matrix is relative to that, not
to the CTM at fill time).

Paths are built in user space and drawn with the CTM; `W`/`W*` intersect
the clip after the painting operator, as §8.5.4 requires. Text clipping
(render modes 4 to 7) accumulates glyph outlines in device space and
intersects the clip at `ET`.

### Text

`tools-pdf-font` decodes codes to glyphs with widths and gives outlines in
text space (1 unit = 1 em). Each glyph is drawn with the matrix
`[size·Th 0 0 size 0 rise] × Tm × CTM`; advances follow §9.4.4 (character
and word spacing, horizontal scaling, `TJ` adjustments, vertical writing).
Outlines are cached per (font, glyph) as raster paths. Type 3 glyphs run
their content stream with `FontMatrix × text matrix`; `d1` glyphs ignore
their own colour operators.

### Images

Filters are applied by `tools-pdf` up to the first image codec, which is
decoded here (DCT, CCITT). Samples of 1 to 16 bits are unpacked, run
through `/Decode` and converted to RGB (a lookup table for 1-component
images of 8 bits or fewer, fast paths for 8-bit RGB and CMYK). Colour-key
masks, stencil `/Mask` images and `/SMask` images become a grey alpha plane
handed to the rasterizer with the image. Image masks (`/ImageMask true`)
are painted with the current fill paint through the rasterizer's 1-bit
mask path. Decoded images are cached per page by object.

### Shadings and patterns

Axial and radial shadings become the rasterizer's gradients (a 1024-entry
table sampled from the function over `/Domain`). Function-based shadings
are evaluated per pixel. Mesh shadings are decoded (bit-packed vertices,
flags for shared edges), Coons patches are turned into tensor patches
(§8.7.4.5.7), patches are split into an `n × n` grid sized to their
device extent (at most 40 × 40), and triangles are filled with
barycentric interpolation into a buffer covering the area being painted,
which then serves as a `Shader`. For function meshes the parameter `t` is
interpolated and mapped through a 256-entry table.

Tiling patterns render one cell (`XStep × YStep`, resolution from the
device size of the step vectors, at most 4096 per side and 2^22 pixels)
into a separate canvas, including copies of the cell content offset by
whole steps where the `/BBox` exceeds the step. A shader samples the cell
with wrap-around. Cells are cached per page by pattern, matrix and (for
uncoloured patterns) colour.

### Transparency

`CA`/`ca`, blend modes and soft masks from `gs` go into the rasterizer's
draw state. Transparency group forms push a group (isolated and knockout
flags passed through) and composite it with the form's own alpha, blend
mode and soft mask. A soft mask's group is run in a fresh state at the CTM
in force at `gs`, then turned into a mask (luminosity with the `/BC`
backdrop converted through the group's colour space, or alpha), with an
optional `/TR` transfer function.

### Annotations

For each annotation not flagged Hidden or NoView and visible under optional
content, the normal appearance (`/AP /N`, picked by `/AS` when it is a
dictionary) is drawn as a form with the matrix of Algorithm 8.1 (§12.5.5):
its transformed `/BBox` is mapped onto `/Rect`.

### Functions

Sampled functions use multilinear interpolation over up to 8 inputs.
PostScript calculator functions are parsed into a tree once (`if`/`ifelse`
as nodes) and run on a fixed 100-entry stack with typed values; evaluation
stops after 100 000 steps.

## Bad input

Nothing in the page fails the render except reading the page itself, the
size check and the operation limit. Anything else (a missing resource, an
operator with wrong operands, an unreadable image or font, a broken
shading) is skipped and recorded once as a warning (at most 200).

Limits, all checked before allocating:

| What | Limit |
| --- | --- |
| Operators and glyphs per page | `max_operations`, 5 000 000 by default → `Error::TooComplex` |
| Page pixels | `max_pixels`, and 2^26 always → `Error::TooLarge` |
| Nesting of forms, patterns, Type 3 glyphs, soft masks | 28 levels; a form that draws itself is skipped |
| `q` depth per stream | 4096 |
| Transparency groups | 64 (the rasterizer's limit) |
| Image size | 2^26 samples, 65536 per side |
| Mesh triangles | 2^20 per shading |
| Pattern cell | 4096 per side, 2^22 pixels; 32 cells cached |
| Colour space nesting | 8 levels, loops refused |
| PostScript function | 100-entry stack, 100 000 steps |
| Sampled function | 8 inputs, 2^22 samples |
| Glyph outline cache | 65 536 entries, then cleared |

## Performance

Inner loops (image conversion, mesh filling, pattern sampling) do not
allocate per pixel. A page of text at 300 dpi (2481 × 3508) draws in about
80 ms on a desktop machine in a release build; the same page with a large
picture in about 170 ms. Paints through a `Shader` (tiling patterns,
function shadings, meshes) cost about four times a solid fill per pixel.

## Tests

- Unit tests per module: functions, colour spaces, bit reading, image
  sample conversion, mesh triangle filling, Coons interior points,
  annotation fitting.
- Integration tests build small PDFs in code and check pixels: paths, fill
  rules, strokes and dashes, clipping, transformations, rotation and crop
  box, colour spaces, transparency, soft masks, blend modes, optional
  content, forms, annotations, images with masks and filters, text in
  every render mode with Type 3 and fallback fonts, every shading type and
  tiling patterns, plus damaged content and a stream of random operators.
- End-to-end tests draw fixtures from `tools-pdf-font` and compare a hash of
  the pixels, recorded after checking the images by eye.
