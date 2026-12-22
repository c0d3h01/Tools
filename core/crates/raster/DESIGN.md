# tools-raster design

A 2D graphics engine for the PDF page renderer. It turns vector paths,
strokes, gradients, shadings and images into anti-aliased pixels on a
premultiplied RGBA8 canvas, with the clipping, blend modes, transparency
groups and soft masks that PDF drawing needs (ISO 32000-1 §8 and §11).

It knows nothing about PDF syntax. A content-stream interpreter built on top
of it keeps the graphics state, turns operators into calls here and evaluates
PDF functions and colour spaces (it hands this crate RGBA colours and
closures).

## What it does not do

- Colour management. Colours are device RGB(A) in 0..1; the caller converts
  from PDF colour spaces first.
- Text. Glyphs reach this crate as paths (or as 1-bit stencil masks).
- Mesh shadings (types 4 to 7) and function-based shadings (type 1) are not
  built in. The [`Shader`] trait lets the renderer evaluate them per pixel.
- Overprint and spot colours. The canvas is RGBA8 only (no gray8 canvas:
  a grey page costs four times the memory it needs).
- Tiling patterns: render the tile to its own `Canvas` and paint with a
  [`Shader`] that samples it.
- Exact non-isolated group semantics for every case: non-isolated groups use
  the backdrop-removal formula of §11.4.8, knockout groups use the "shape
  replaces" rule against the group's initial backdrop (see Groups). Groups
  nested inside knockout groups are treated as plain objects.

## Public API

```rust
// Geometry
pub struct Point { pub x: f64, pub y: f64 }
pub struct Matrix { pub a, b, c, d, e, f: f64 }   // x' = a·x + c·y + e, y' = b·x + d·y + f (PDF order)
Matrix::identity / translate / scale / rotate / new
m.concat(&n)        // m first, then n: PDF `cm` is `ctm = m.concat(&ctm)`
m.invert() -> Option<Matrix>, m.transform_point(p), m.transform_vector(v)
m.max_scale(), m.min_scale(), m.is_finite(), m.is_axis_aligned()
pub struct Rect { x0, y0, x1, y1: f64 }
pub struct IRect { x0, y0, x1, y1: i32 }           // half-open pixel rectangle

pub struct Path;   // move_to, line_to, quad_to, cubic_to, close, rect, ellipse, circle, elements(), bounds()
pub enum PathEl { MoveTo(Point), LineTo(Point), QuadTo(Point, Point), CubicTo(Point, Point, Point), Close }
pub enum FillRule { NonZero, EvenOdd }

// Strokes
pub struct StrokeStyle { width, cap: LineCap, join: LineJoin, miter_limit, dash: Option<Dash> }
pub struct Dash { array: Vec<f64>, phase: f64 }
pub struct StrokeOptions { stroke_adjust: bool, thin_line_px: f64 }
pub fn stroke_outline(path, ctm, style, opts) -> Result<Path, Error>   // device-space outline, fill NonZero

// Paint
pub struct Color { r, g, b, a: f32 }                // not premultiplied, 0..1
pub struct Gradient;                                 // Gradient::new(|t| [r, g, b, a]) builds a 1024-entry table
pub struct AxialGradient { p0, p1, extend: [bool; 2], matrix, gradient }
pub struct RadialGradient { c0, r0, c1, r1, extend: [bool; 2], matrix, gradient }
pub trait Shader { fn color_at(&self, x: f64, y: f64) -> Option<[f32; 4]>; fn shade_row(...) }
pub enum Paint<'a> { Solid(Color), Axial(&'a AxialGradient), Radial(&'a RadialGradient), Shader(&'a dyn Shader) }

// Images
pub enum ImageFormat { Gray8, Rgb8, Rgba8, RgbaPremul8 }
pub struct Image<'a> { width, height, format, data: &'a [u8] }
pub struct BitMask<'a> { width, height, data: &'a [u8], paint_ones: bool }   // 1 bpp, rows padded to bytes
pub enum Filter { Nearest, Bilinear, Smooth }
pub struct ImageDraw<'a> { image, matrix, filter, soft_mask: Option<Image<'a>> }

// Clipping and masks
pub struct Mask { rect: IRect, data: Vec<u8>, outside: u8 }           // 8-bit coverage
pub struct Clip;   // Clip::new(w, h), clip.intersect_path(path, ctm, rule, aa), clip.intersect_rect(rect)

// Compositing
pub enum BlendMode { Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn,
                     HardLight, SoftLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity }
pub struct DrawState<'a> { clip: &'a Clip, blend: BlendMode, alpha: f32, soft_mask: Option<&'a Mask>, anti_alias: bool }
pub struct GroupOptions { isolated: bool, knockout: bool, bounds: Option<IRect> }
pub enum MaskKind { Alpha, Luminosity { backdrop: [f32; 3] } }

pub struct Canvas;
Canvas::new(width, height) -> Result<Canvas, Error>
canvas.fill_all(color)
canvas.fill_path(path, ctm, rule, paint, state) -> Result<(), Error>
canvas.stroke_path(path, ctm, style, opts, paint, state) -> Result<(), Error>
canvas.paint(paint, state)                                     // the `sh` operator: fill the whole clip
canvas.draw_image(&ImageDraw, state) -> Result<(), Error>
canvas.draw_image_mask(mask: &BitMask, matrix, filter, paint, state) -> Result<(), Error>
canvas.push_group(&GroupOptions) -> Result<(), Error>
canvas.pop_group(state) -> Result<(), Error>                   // composite with state's blend, alpha, soft mask, clip
canvas.pop_group_to_mask(kind, transfer: Option<&dyn Fn(f32) -> f32>) -> Result<Mask, Error>
canvas.data() -> &[u8]   (premultiplied RGBA)   canvas.to_rgba8() (straight alpha)
```

Also: `Canvas::full_clip`, `pixel`, `to_rgb8_on_white`, `group_depth`;
`Mask::new`, `from_data`, `value`; `Path::as_rect`, `transform`, `extend`;
`BlendMode::from_name` for PDF names.

Every drawing call returns `Err` for non-finite numbers in the path or
matrices and for paths too complex to draw within the work limits; the
renderer may skip the object and carry on with the page.

## Geometry and flattening

Paths are stored as verbs plus points in user space. Filling transforms the
points to device space first (curves are affine-invariant) and flattens
there with a fixed tolerance of 0.05 device pixels. Stroking flattens in user
space with tolerance `0.05 / ctm.max_scale()`, so the device error is the
same whatever the transform. (Chords lie inside convex curves, so a
flattened curve loses on average about 2/3 of the tolerance in weight: 0.05
keeps that under one coverage level on text-sized curves; 0.1 was visibly
thin on small glyphs, 0.025 cost a third of the glyph throughput.)

Flattening uses Wang's formula: a degree-n Bézier is split into
`ceil(sqrt(n(n−1)/8 · M / tol))` uniform parameter steps, with `M` the largest
second difference of its control points. The count adapts to each curve's
curvature and size and is clamped to 1..=512 so a hostile curve can't make
millions of segments. A curve whose control box lies entirely outside the
drawing rectangle is replaced by its chord: outside the canvas only the net
vertical crossing matters (see clipping), and the chord has the same one.

## Scan conversion: exact-area coverage with an accumulation buffer

Edges are line segments in device pixel units. For each pixel row the
rasterizer walks every edge's piece inside the row from cell to cell. In a
cell (one pixel) a piece that enters at local `x0` and leaves at `x1`, with
signed height `dy` (positive downward edges, negative upward), adds

    acc[c]   += dy · (1 − (x0 + x1) / 2)
    acc[c+1] += dy · (x0 + x1) / 2

to a one-row f32 accumulation buffer. A running prefix sum across the row
then gives, for every pixel, the integral over the pixel of the signed
winding number: exact area, not samples. Rows are processed one at a time,
so the buffer is one row wide (`width + 2` floats), and cleared during the
sweep it is read in.

**Fill rules.** The prefix sum `w` is the pixel's average winding number.
Nonzero coverage is `min(|w|, 1)`. Even-odd coverage folds `w` into a
triangle wave: `t = |w| mod 2`, coverage `t` if `t ≤ 1` else `2 − t`.

Why this and not sorted crossings or sub-scanlines: both rules are piecewise
linear in the winding number with breaks only at integers. When every point
of a pixel has a winding number in `{k, k+1}` (which holds everywhere except
in the pixels that contain a vertex where three or more regions of different
winding meet, such as the tips of a self-intersecting star), applying the
rule to the average is exactly the area of the inside part. So the result is
exact-area for edges and interiors under both rules, with a bounded error in
those rare vertex pixels; the cost is one pass with no sorting and no
per-span winding lists. Interior spans have integer `w`, so the rule is exact
there by construction.

Work: O(E + C + P) per fill, E = edge-row crossings, C = cells walked
(≈ perimeter in pixels), P = pixels in the path's bounding box (the sweep).
The inner loops use f32; edges are set up in f64 and converted after
clipping, when all coordinates lie within the canvas (≤ 32768, so f32 keeps
1/256 pixel).

**Clipping before rasterizing.** Every segment is clipped in f64 to the
target rectangle (clip bounds ∩ layer ∩ canvas): the part above or below is
dropped, the part to the right is dropped (it cannot change pixels to its
left), and the part to the left is projected onto the left border as a
vertical segment (it still changes the winding of everything to its right).
Segments are split where they cross the left and right borders. So a
coordinate of 1e30 costs the same as one inside the page, and the rasterizer
never sees a cell outside its buffer. NaN or infinite coordinates make the
call return `Err`.

**Anti-aliasing off** (`DrawState::anti_alias = false`, for PDF shadings
with `AntiAlias false` or a renderer option) thresholds coverage at one half.

## Stroking

A stroke is converted to a fill outline that is filled with the nonzero rule:
the union of one convex polygon per segment (a rectangle of the line
width), one polygon per join and one per cap, each emitted with the same
orientation. Overlaps add winding, the nonzero rule clamps it, so the union
is exact, with no self-intersection repair or offset-curve loops to handle.
Anti-aliasing error appears only in pixels that contain a join vertex where
three windings meet (inner corners), and it is under one coverage level for
smooth curves.

- **Joins.** Miter (falls back to bevel when `1/sin(φ/2)` exceeds the miter
  limit, φ the angle between the segments, §8.4.3.5), round (a pie wedge on
  the outer side) and bevel (a triangle).
- **Arcs** (round joins and caps) use half the flattening tolerance, and
  their inner vertices sit at the radius `r·sqrt(θ / sin θ)` where each
  polygon sector has the area of the circle sector, so round caps weigh
  exactly πr²/2.
- **Caps.** Butt, round (a half disc), projecting square.
- **Degenerate subpaths** (one point, or all points equal) draw a dot only
  with round caps, as §8.5.3.2 says.
- **Dashes.** Applied to the flattened user-space polyline with the phase
  taken modulo the period. A zero-length dash draws its cap oriented along
  the path (dots with round caps, small squares with square caps). The dash
  of a closed subpath that runs through the start point is joined, not
  capped. Odd-length arrays repeat; negative entries or an all-zero array mean
  a solid line. If a dash pattern would produce more than 2^20 dashes the
  line is drawn solid (it is far below pixel scale anyway).
- **Transforms.** The outline is built in user space and then transformed,
  so a non-uniform CTM gives the correct elliptical pen.
- **Hairlines.** Width 0 draws a 1-device-pixel line: the dashed polyline is
  transformed to device space and stroked there with width 1. With
  `StrokeOptions::thin_line_px > 0`, any stroke whose thinnest device width
  is below it is drawn the same way at that width (what viewers do so thin
  rules stay visible).
- **Stroke adjustment** (`StrokeOptions::stroke_adjust`, §10.7.5): when the CTM
  has no rotation or skew, the line is stroked in device space with its
  width rounded to whole pixels (at least 1) and its path vertices snapped so
  the edges land on pixel boundaries. Curve interior points are not snapped.

Work is O(segments + dashes + arc segments); arcs use the same tolerance.

## Clipping

A `Clip` is an integer rectangle plus an optional shared 8-bit mask covering
that rectangle (`Rc<Mask>`, cheap to clone into a saved graphics state).
`intersect_path` rasterizes the path inside the current rectangle and
multiplies it into a new mask limited to the path's bounds, so nested clips
shrink. Fast paths: a path that is a device-axis-aligned rectangle whose
edges are within 1/256 pixel of integers only shrinks the rectangle (no mask);
a path whose bounds cover the current rectangle and is a rectangle leaves the
clip as is. Memory per level is the size of its bounds; the renderer should
cap its `q` nesting (the PDF limit of 28 for `q` is a reasonable choice).

## Paint

- **Solid** colours composite with integer arithmetic.
- **Gradients** sample the caller's function once into a 1024-entry
  premultiplied table (PDF functions can be slow; 1024 steps is finer than
  8-bit output). Axial: `t` is the projection on p0→p1, linear across the
  row. Radial (shading type 3): for each pixel, solve
  `|p − c(s)| = r(s)` with `c(s) = c0 + s(c1 − c0)`, `r(s) = r0 + s(r1 − r0)`,
  take the larger root with `r(s) ≥ 0` that lies in `[0, 1]` or in an
  extended range, else the smaller, else paint nothing. This is the exact
  §8.7.4.5.4 definition, including the cone cases where one circle is not
  inside the other and `a = 0` (linear equation).
- **Shader** is a trait with `color_at(x, y)` at device pixel centres
  (non-premultiplied RGBA or `None` for "not painted") and an overridable
  row method, for shading types 1 and 4 to 7.

## Images

An image maps from its pixel space (0..w × 0..h, row 0 at the top) to device
space through the caller's matrix (for PDF: `[1/w 0 0 −1/h 0 1] × CTM`). The
image's parallelogram is filled as a path, so its edges are anti-aliased and
clipped like any shape; each covered pixel samples the image at its centre
through the inverse matrix.

- `Nearest`: the source pixel under the centre.
- `Bilinear`: four pixels, clamped at the edges.
- `Smooth`: when the matrix is axis-aligned (the usual case for scans), an
  exact box filter: each device pixel averages the source area it covers,
  with fractional weights at the borders and a footprint at least one source
  pixel wide (so magnification degrades to bilinear). Unrotated images run
  it separably: per device row, the source rows under it are summed with
  their vertical weights into a column buffer (tight per-format loops), then
  each pixel sums its columns. Images turned by 90° use the per-pixel form.
  Otherwise a mipmap pyramid of 2×2 box-filtered levels is built (grey
  images keep one channel) and sampled trilinearly at the level matching the
  larger footprint axis. Cost is about one to two reads per source pixel.

Averaging is done in premultiplied space. A soft mask (a gray image of any
size over the same unit square) is sampled with the same filter and becomes
alpha. A `BitMask` (PDF image mask, 1 bit per pixel) is sampled as coverage
and multiplies the current paint, so stencilled text stays smooth.

## Compositing

The canvas stores premultiplied RGBA8. For each pixel the effective source
is `paint × coverage`, where coverage is anti-aliasing × clip × soft mask ×
constant alpha. Normal is `d = s + d·(1 − αs)` in integer arithmetic.
Other modes use the general §11.3.6 formula in f32 on premultiplied values:

    r = (1 − αs)·cb + (1 − αb)·cs + αs·αb·B(cb/αb, cs/αs),  αr = αs + αb − αs·αb

with B the separable or non-separable (Hue, Saturation, Color, Luminosity,
with SetLum/SetSat/ClipColor of §11.3.5.3) blend function.

### Groups and soft masks

`push_group` starts a layer over the given device bounds (default: the clip
of the whole canvas). Isolated layers start transparent; non-isolated ones
start as a copy of the backdrop and also keep the group's own alpha, and
`pop_group` removes the backdrop with §11.4.8's
`C = Cn + (Cn − C0)·(α0/αgn − α0)` before compositing. In a knockout layer
each object composites against the layer's initial backdrop and replaces
what is there in proportion to its shape. `pop_group` composites the layer
onto the one below with the state's blend mode, alpha, soft mask and clip.

`pop_group_to_mask` turns the layer into a soft mask instead: its alpha, or
the luminosity (0.30 R + 0.59 G + 0.11 B) of the layer composited over the
backdrop colour; outside the layer the mask has the value of the empty
group. An optional transfer function is sampled into a 256-entry table.
Masks are then passed in `DrawState::soft_mask`.

Layer depth is limited to 64.

## Limits and bad input

- Canvas: width and height 1..=32768 and at most 2^26 pixels, else `Err`.
- Non-finite path coordinates, matrices or widths: `Err(NonFinite)`.
- Paths: at most 2^22 elements after flattening and stroking, else
  `Err(TooComplex)`; curve subdivision is capped per curve; dash count is
  capped; arc segments are capped.
- Images: the data length must match the stated size, else `Err`; a singular
  image matrix draws nothing.
- Nothing panics: all indexing is bounds-checked by construction (pixel
  coordinates are clipped to the canvas before use) or uses `get`.

## Performance

Scanline processing with per-canvas scratch rows (accumulation, coverage,
paint), so there is no allocation per pixel (the separable image filter
allocates one column buffer per row). The accumulation buffer only grows
and is kept zeroed, so a small fill on a wide canvas costs only its own
rows and cells. Rasterizer and sampling loops are f32; compositing of solid
fills is integer, with the scaled colour cached per coverage value. Cost is
linear in edges plus covered pixels.

`cargo run --release -p tools-raster --example bench` on a 2000×2000 canvas
(workspace release profile, `opt-level = "s"`; one x86-64 core):

| case | throughput |
| --- | --- |
| big anti-aliased circle, alpha 0.8 | ~105 MP/s (240 MP/s at opt-level 3) |
| big even-odd star, opaque | ~560 MP/s |
| 27,000 glyph-sized curved paths | ~250,000 glyphs/s |
| dashed curve, round joins | ~35 MP/s of bounding box |
| 2550×3300 grey scan reduced to 2000×2000, `Smooth` | ~26 MP/s output (150 ms) |
| radial shading, full canvas | ~68 MP/s |
| full-canvas fill, Multiply blend | ~28 MP/s |

## Tests

- Unit tests next to each module (matrix algebra, flattening error bounds,
  fill rules on simple shapes, dash walking, blend functions, radial roots).
- `tests/analytic.rs`: rectangles at fractional coordinates against exact
  coverage, circle area against πr², even-odd and nonzero stars, clip
  intersections, rectangle fast path.
- `tests/golden.rs`: 14 scenes written in a tiny PDF-operator language
  (`tests/data/scenes.txt`, interpreted by `tests/common/mod.rs`). A
  developer script (`scripts/make_refs.py`) turned the same scenes into PDF
  files and rasterized them with a reference PDF renderer at 72 dpi; the
  references are committed as small PNGs in `tests/data/` and compared by
  mean error per channel and the share of pixels off by more than 48 levels
  (the reference uses 4×4 supersampling, snaps rectangles and strokes to
  pixels and samples shadings at pixel corners, so edges differ by a few
  levels). Mean errors are 0.03 to 1.9 levels out of 255. Knockout groups
  and zero-length dashes with square caps are checked analytically instead,
  because the reference does not implement them as ISO 32000 describes.
- `tests/robust.rs`: random paths with extreme coordinates, NaN, huge dash
  arrays, tiny dashes, deep clip stacks and group stacks must return without
  panicking within bounded time.
