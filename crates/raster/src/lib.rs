//! A 2D graphics engine for rendering PDF pages, written from scratch.
//!
//! It fills and strokes paths with exact-area anti-aliasing under the
//! nonzero and even-odd rules, clips with 8-bit masks, paints solid colours,
//! axial and radial gradients (PDF shading types 2 and 3) and caller-defined
//! shaders, draws images with quality resampling and 1-bit stencil masks,
//! and composites onto a premultiplied RGBA8 canvas with every PDF blend
//! mode, constant alpha, transparency groups and soft masks.
//!
//! Coordinates follow PDF conventions: a [`Matrix`] is `[a b c d e f]`, paths
//! are given in user space with a current transformation matrix (CTM) that
//! maps them to device pixels (`(0, 0)` is the top-left corner of the canvas,
//! y grows downward).
//!
//! ```
//! use tools_raster::*;
//! # fn main() -> Result<(), Error> {
//! // A 200×100 page at 72 dpi: PDF y grows upward, so flip it.
//! let mut canvas = Canvas::new(200, 100)?;
//! canvas.fill_all(Color::WHITE);
//! let ctm = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 100.0);
//! let clip = canvas.full_clip();
//! let state = DrawState::new(&clip);
//!
//! let mut path = Path::new();
//! path.move_to(20.0, 20.0);
//! path.cubic_to(60.0, 90.0, 140.0, 90.0, 180.0, 20.0);
//! let style = StrokeStyle { width: 6.0, cap: LineCap::Round, ..StrokeStyle::default() };
//! canvas.stroke_path(&path, &ctm, &style, &StrokeOptions::default(), &Paint::Solid(Color::rgb(0.8, 0.1, 0.1)), &state)?;
//!
//! let rgba = canvas.to_rgba8();
//! assert_eq!(rgba.len(), 200 * 100 * 4);
//! # Ok(())
//! # }
//! ```

mod blend;
mod canvas;
mod clip;
mod error;
mod geom;
mod image;
mod paint;
mod path;
mod raster;
mod stroke;

pub use blend::BlendMode;
pub use canvas::{Canvas, DrawState, GroupOptions, MaskKind};
pub use clip::{Clip, Mask};
pub use error::Error;
pub use geom::{IRect, Matrix, Point, Rect};
pub use image::{BitMask, Filter, Image, ImageDraw, ImageFormat};
pub use paint::{AxialGradient, Color, Gradient, Paint, RadialGradient, Shader};
pub use path::{FillRule, Path, PathEl};
pub use stroke::{stroke_outline, Dash, LineCap, LineJoin, StrokeOptions, StrokeStyle};
