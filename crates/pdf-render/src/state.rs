//! The graphics state (ISO 32000-1 §8.4) as the renderer keeps it.

use std::rc::Rc;

use tools_pdf::Object;
use tools_pdf_font::PdfFont;
use tools_raster::{BlendMode, Clip, Color, DrawState, Mask, Matrix, StrokeStyle};

use crate::color::ColorSpace;

/// A pattern chosen as the current colour, with the matrix of the content
/// stream it was chosen in (pattern space is that stream's default space).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PatternRef<'a> {
    pub obj: &'a Object,
    pub base: Matrix,
}

/// A fill or stroke colour.
#[derive(Debug, Clone)]
pub(crate) struct Ink<'a> {
    pub cs: Rc<ColorSpace>,
    /// The colour as RGB (for patterns: the colour of uncoloured patterns).
    pub rgb: [f32; 3],
    pub pattern: Option<PatternRef<'a>>,
}

impl Ink<'_> {
    /// Black in DeviceGray.
    pub fn black(gray: Rc<ColorSpace>) -> Self {
        Ink {
            cs: gray,
            rgb: [0.0; 3],
            pattern: None,
        }
    }

    /// The colour as a solid paint colour.
    pub fn color(&self) -> Color {
        Color::rgb(self.rgb[0], self.rgb[1], self.rgb[2])
    }

    /// Whether this colour never marks the page.
    pub fn invisible(&self) -> bool {
        self.cs.is_none() || (matches!(*self.cs, ColorSpace::Pattern(_)) && self.pattern.is_none())
    }
}

/// Text state parameters (§9.3).
#[derive(Debug, Clone)]
pub(crate) struct TextState {
    pub font: Option<Rc<PdfFont>>,
    pub size: f64,
    pub char_space: f64,
    pub word_space: f64,
    /// Horizontal scaling as a fraction (`Tz` / 100).
    pub hscale: f64,
    pub leading: f64,
    pub rise: f64,
    pub render: u8,
}

impl Default for TextState {
    fn default() -> Self {
        TextState {
            font: None,
            size: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            hscale: 1.0,
            leading: 0.0,
            rise: 0.0,
            render: 0,
        }
    }
}

/// Everything `q` saves and `Q` restores.
#[derive(Debug, Clone)]
pub(crate) struct GState<'a> {
    pub ctm: Matrix,
    pub clip: Clip,
    pub fill: Ink<'a>,
    pub stroke: Ink<'a>,
    pub style: StrokeStyle,
    pub stroke_adjust: bool,
    pub fill_alpha: f32,
    pub stroke_alpha: f32,
    pub blend: BlendMode,
    pub soft_mask: Option<Rc<Mask>>,
    pub text: TextState,
}

impl<'a> GState<'a> {
    /// The initial state for a page or a fresh group.
    pub fn new(ctm: Matrix, clip: Clip, gray: Rc<ColorSpace>) -> GState<'a> {
        GState {
            ctm,
            clip,
            fill: Ink::black(gray.clone()),
            stroke: Ink::black(gray),
            style: StrokeStyle::default(),
            stroke_adjust: false,
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend: BlendMode::Normal,
            soft_mask: None,
            text: TextState::default(),
        }
    }

    /// Drawing parameters for a fill (`stroke` false) or a stroke.
    pub fn draw_state(&self, stroke: bool) -> DrawState<'_> {
        DrawState {
            clip: &self.clip,
            blend: self.blend,
            alpha: if stroke { self.stroke_alpha } else { self.fill_alpha },
            soft_mask: self.soft_mask.as_deref(),
            anti_alias: true,
        }
    }

    /// The colour for a fill or a stroke.
    pub fn ink(&self, stroke: bool) -> &Ink<'a> {
        if stroke {
            &self.stroke
        } else {
            &self.fill
        }
    }
}
