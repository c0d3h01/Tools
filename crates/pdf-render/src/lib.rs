//! Draws PDF pages to pixels, written from scratch with no outside crates.
//!
//! [`render_page`] turns one page of a [`tools_pdf::Document`] into an
//! [`RgbaImage`]. It runs the page's content stream (ISO 32000-1 §8 and §9):
//! paths, clipping, colour spaces, text with embedded fonts, images,
//! shadings, patterns, Form XObjects, transparency and annotation
//! appearances, onto a [`tools_raster::Canvas`].
//!
//! A page that is damaged in places still draws: broken operators, images
//! and fonts are skipped and listed as warnings (see [`Renderer`]). The page
//! fails only when it cannot be read at all, would be larger than allowed,
//! or needs more work than [`RenderOptions::max_operations`].
//!
//! ```
//! use tools_pdf::{Dict, Document, Rect};
//! use tools_pdf_render::{render_page, RenderOptions};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // A 100 × 50 point page with a red square.
//! let mut doc = Document::new();
//! doc.add_page_with(Rect::new(0.0, 0.0, 100.0, 50.0), Dict::new(), Some(b"1 0 0 rg 10 10 20 20 re f"))?;
//!
//! // 144 dpi: two pixels per point.
//! let opts = RenderOptions::default().dpi(144.0);
//! let image = render_page(&doc, 0, &opts)?;
//! assert_eq!((image.width, image.height), (200, 100));
//! // Inside the square (pixel rows count from the top).
//! assert_eq!(image.pixel(40, 60), [255, 0, 0, 255]);
//! // Outside it, the white background.
//! assert_eq!(image.pixel(150, 20), [255, 255, 255, 255]);
//! # Ok(())
//! # }
//! ```
//!
//! Fonts that are not embedded draw nothing unless fallback programs are
//! given in [`RenderOptions::fonts`]; see `DESIGN.md` for what is supported.
//! [`fallbacks_needed`] finds the [`FontClass`]es a document's pages need
//! without drawing them, so a caller can fetch only those programs;
//! [`Renderer::missing_fallbacks`] lists the classes whose text a render
//! dropped for want of one, and each such font gets a warning.

mod annot;
mod color;
mod error;
mod function;
mod image;
mod render;
mod scan;
mod shading;
mod state;
mod text;
mod util;

use tools_pdf::{Dict, Document, Object};
use tools_raster::{Canvas, Color, Filter, Matrix};

pub use error::{Error, Result};
pub use scan::fallbacks_needed;
pub use tools_pdf_font::{Fallbacks, Family, FontClass, LoadOptions};

use render::{Caches, Frame, Interp};

/// How a page is drawn.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Pixels per point (1/72 inch). 1.0 draws at 72 dpi.
    pub scale: f64,
    /// The colour under the page, straight RGBA. Opaque white by default;
    /// a transparent background keeps the page's own transparency.
    pub background: [u8; 4],
    /// The most pixels the image may have. Larger pages fail with
    /// [`Error::TooLarge`]. The drawing surface never exceeds 2^26 pixels.
    pub max_pixels: Option<u64>,
    /// Whether to draw annotation appearances (form fields, stamps,
    /// comments). Annotations flagged Hidden or NoView are never drawn.
    pub annotations: bool,
    /// How fonts are loaded, including fallback programs for fonts that are
    /// not embedded.
    pub fonts: LoadOptions,
    /// The most drawing operations (content operators and glyphs) one page
    /// may need before it fails with [`Error::TooComplex`].
    pub max_operations: usize,
    /// How images are resampled when they do not ask for smoothing.
    pub image_filter: Filter,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            scale: 1.0,
            background: [255, 255, 255, 255],
            max_pixels: None,
            annotations: true,
            fonts: LoadOptions::default(),
            max_operations: 5_000_000,
            image_filter: Filter::Smooth,
        }
    }
}

impl RenderOptions {
    /// Sets the scale from a resolution in dots per inch.
    pub fn dpi(mut self, dpi: f64) -> Self {
        self.scale = dpi / 72.0;
        self
    }
}

/// A drawn page: straight (not premultiplied) RGBA, 4 bytes per pixel, rows
/// from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub data: Vec<u8>,
}

impl RgbaImage {
    /// The pixel at `(x, y)`, or transparent black outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }
}

/// Draws one page with the given options.
///
/// Use a [`Renderer`] to draw several pages of one document (fonts are
/// loaded once) or to read the warnings.
pub fn render_page(doc: &Document, page_index: usize, opts: &RenderOptions) -> Result<RgbaImage> {
    Renderer::new(doc, opts.clone()).render(page_index)
}

/// Draws pages of one document, keeping loaded fonts between pages and
/// collecting warnings about parts that could not be drawn.
pub struct Renderer<'d> {
    doc: &'d Document,
    opts: RenderOptions,
    cache: Caches,
    warnings: Vec<String>,
    missing: Vec<FontClass>,
}

impl<'d> Renderer<'d> {
    /// A renderer for `doc`.
    pub fn new(doc: &'d Document, opts: RenderOptions) -> Self {
        Renderer {
            doc,
            opts,
            cache: Caches::default(),
            warnings: Vec::new(),
            missing: Vec::new(),
        }
    }

    /// The options in use.
    pub fn options(&self) -> &RenderOptions {
        &self.opts
    }

    /// The pixel size page `page_index` would have.
    pub fn page_size(&self, page_index: usize) -> Result<(u32, u32)> {
        let g = Geometry::new(self.doc, page_index, &self.opts)?;
        Ok((g.width, g.height))
    }

    /// Parts that could not be drawn so far, in plain words, without
    /// repeats.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Returns the warnings and clears them.
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// The classes of fonts whose text was not drawn so far because the
    /// font is not embedded and no fallback program could stand in for it:
    /// none was given in [`RenderOptions::fonts`] (any fallback that
    /// [`Fallbacks::get`] picks counts), or the one given could not be read.
    /// Sorted, without repeats.
    ///
    /// Only text that would have marked the page counts: invisible text
    /// (render mode 3, such as the text layer of a scan) and text hidden by
    /// optional content do not, but text used as a clipping path does. Text
    /// in Form XObjects, patterns, soft masks, Type 3 glyphs and annotation
    /// appearances counts like text on the page. Each such font also gets
    /// one warning. To learn what pages need before drawing them, use
    /// [`Renderer::fallbacks_needed`].
    pub fn missing_fallbacks(&self) -> &[FontClass] {
        &self.missing
    }

    /// Returns [`Renderer::missing_fallbacks`] and clears it. It is kept
    /// apart from the warnings, so [`Renderer::take_warnings`] leaves it.
    pub fn take_missing_fallbacks(&mut self) -> Vec<FontClass> {
        std::mem::take(&mut self.missing)
    }

    /// The classes of fallback fonts the given pages (all when `None`) would
    /// need, found without drawing: [`fallbacks_needed`] with this
    /// renderer's options.
    pub fn fallbacks_needed(&self, pages: Option<&[usize]>) -> Result<Vec<FontClass>> {
        fallbacks_needed(self.doc, pages, &self.opts)
    }

    /// Draws page `page_index` (0-based).
    pub fn render(&mut self, page_index: usize) -> Result<RgbaImage> {
        let doc = self.doc;
        let g = Geometry::new(doc, page_index, &self.opts)?;
        let page = doc.page_dict(page_index)?;
        let mut canvas = Canvas::new(g.width, g.height)?;
        let [r, gr, b, a] = self.opts.background.map(|v| v as f32 / 255.0);
        canvas.fill_all(Color::rgba(r, gr, b, a));
        let content = match doc.page_content(page_index) {
            Ok(c) => c,
            Err(e) => {
                self.warnings.push(format!("The page content could not be read: {e}"));
                Vec::new()
            }
        };
        let resources = page_resources(doc, page);
        let mut interp = Interp::new(doc, &self.opts, &mut self.cache, &mut self.warnings, &mut self.missing, canvas);
        let clip = interp.canvas.full_clip();
        let mut gs = interp.new_state(g.ctm, clip);
        let base = gs.clone();
        let mut frame = Frame::new(resources, g.ctm, false);
        interp.run_bytes(&content, &mut gs, &mut frame)?;
        if self.opts.annotations {
            interp.annotations(page, &base)?;
        }
        let canvas = std::mem::replace(&mut interp.canvas, Canvas::new(1, 1)?);
        Ok(RgbaImage {
            width: g.width,
            height: g.height,
            data: canvas.to_rgba8(),
        })
    }
}

/// Where a page lands on the canvas.
struct Geometry {
    width: u32,
    height: u32,
    /// User space to device pixels.
    ctm: Matrix,
}

/// The largest canvas the rasterizer makes.
const CANVAS_LIMIT: u64 = 1 << 26;
const SIDE_LIMIT: u64 = 32768;

impl Geometry {
    fn new(doc: &Document, page_index: usize, opts: &RenderOptions) -> Result<Geometry> {
        if !(opts.scale.is_finite() && opts.scale > 0.0) {
            return Err(Error::Options("the scale must be a number above zero"));
        }
        let info = doc.page_info(page_index)?;
        let s = opts.scale
            * if info.user_unit.is_finite() && info.user_unit > 0.0 {
                info.user_unit
            } else {
                1.0
            };
        let (w, h) = info.display_size();
        let (w, h) = (w.abs(), h.abs());
        let px = |v: f64| -> u64 {
            let p = (v * s - 1e-6).ceil();
            if p.is_finite() {
                p.clamp(1.0, 1e12) as u64
            } else {
                1
            }
        };
        let (width, height) = (px(w), px(h));
        let limit = opts.max_pixels.unwrap_or(CANVAS_LIMIT).min(CANVAS_LIMIT);
        if width.saturating_mul(height) > limit || width > SIDE_LIMIT || height > SIDE_LIMIT {
            return Err(Error::TooLarge { width, height, limit });
        }
        let d = info.display_matrix().0;
        let display = Matrix::new(d[0], d[1], d[2], d[3], d[4], d[5]);
        let to_display = display.invert().ok_or(Error::Options("the page has no area"))?;
        let ctm = to_display.concat(&Matrix::new(s, 0.0, 0.0, -s, 0.0, h * s));
        Ok(Geometry {
            width: width as u32,
            height: height as u32,
            ctm,
        })
    }
}

/// A page's resources, inherited from its ancestors when absent.
pub(crate) fn page_resources<'a>(doc: &'a Document, page: &'a Dict) -> Option<&'a Dict> {
    let mut node = page;
    for _ in 0..64 {
        if let Some(r) = doc.resolve_dict(node.get(b"Resources")) {
            return Some(r);
        }
        node = match node.get(b"Parent").map(|p| doc.resolve(p)) {
            Some(Object::Dict(d)) => d,
            _ => return None,
        };
    }
    None
}
