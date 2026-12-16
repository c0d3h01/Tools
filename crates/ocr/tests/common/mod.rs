//! Renders test pages with the workspace font and raster crates.

#![allow(dead_code)]

use tools_font::{Font, OutlineBuilder};
use tools_raster::{Canvas, Color, DrawState, FillRule, Matrix, Paint, Path};

/// The DejaVu Sans subset from the font crate's test data.
pub const FONT: &[u8] = include_bytes!("../../../font/tests/data/dejavu-sans-subset.ttf");

/// A drawn word: its text and the page box of its ink (exclusive right and
/// bottom edges).
#[derive(Debug, Clone)]
pub struct DrawnWord {
    pub text: String,
    pub bbox: (i32, i32, i32, i32),
}

/// A drawn line: its words and baseline ends.
#[derive(Debug, Clone)]
pub struct DrawnLine {
    pub words: Vec<DrawnWord>,
    pub baseline: (f32, f32, f32, f32),
}

/// A white page to draw text on.
pub struct Page {
    pub canvas: Canvas,
    font: Font<'static>,
}

struct Pen<'p> {
    path: &'p mut Path,
    map: &'p dyn Fn(f32, f32) -> (f64, f64),
    bounds: &'p mut (f64, f64, f64, f64),
}

impl Pen<'_> {
    fn note(&mut self, x: f32, y: f32) -> (f64, f64) {
        let p = (self.map)(x, y);
        self.bounds.0 = self.bounds.0.min(p.0);
        self.bounds.1 = self.bounds.1.min(p.1);
        self.bounds.2 = self.bounds.2.max(p.0);
        self.bounds.3 = self.bounds.3.max(p.1);
        p
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.note(x, y);
        self.path.move_to(p.0, p.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.note(x, y);
        self.path.line_to(p.0, p.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let c = (self.map)(x1, y1);
        let p = self.note(x, y);
        self.path.quad_to(c.0, c.1, p.0, p.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = (self.map)(x1, y1);
        let c2 = (self.map)(x2, y2);
        let p = self.note(x, y);
        self.path.cubic_to(c1.0, c1.1, c2.0, c2.1, p.0, p.1);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

impl Page {
    pub fn new(width: u32, height: u32) -> Page {
        let mut canvas = Canvas::new(width, height).unwrap();
        canvas.fill_all(Color::WHITE);
        Page {
            canvas,
            font: Font::parse(FONT).unwrap(),
        }
    }

    /// Width of `text` at `size` pixels per em.
    pub fn text_width(&self, text: &str, size: f32) -> f32 {
        self.font.text_width(text, size)
    }

    /// Draws `text` with its baseline starting at `(x, y)`, `size` pixels per
    /// em, the baseline turned by `angle` radians (positive: falling to the
    /// right), in grey level `ink` (0 black, 1 white).
    pub fn text(&mut self, x: f32, y: f32, size: f32, angle: f32, ink: f32, text: &str) -> DrawnLine {
        let s = size / self.font.units_per_em() as f32;
        let (sin, cos) = angle.sin_cos();
        let glyphs = self.font.map_text(text);
        let mut pen = 0.0f32;
        let mut path = Path::new();
        let mut words: Vec<DrawnWord> = Vec::new();
        let mut current: Option<(String, (f64, f64, f64, f64))> = None;
        for g in &glyphs {
            if g.ch == ' ' {
                if let Some((t, b)) = current.take() {
                    words.push(word(t, b));
                }
            } else {
                let origin = pen;
                let map = move |gx: f32, gy: f32| {
                    let dx = origin + gx * s;
                    let dy = -gy * s;
                    ((x + dx * cos - dy * sin) as f64, (y + dx * sin + dy * cos) as f64)
                };
                let entry = current.get_or_insert_with(|| (String::new(), (f64::MAX, f64::MAX, f64::MIN, f64::MIN)));
                entry.0.push(g.ch);
                let mut b = Pen {
                    path: &mut path,
                    map: &map,
                    bounds: &mut entry.1,
                };
                self.font.outline(g.glyph, &mut b).unwrap();
            }
            pen += (g.advance as f32 + g.kern as f32) * s;
        }
        if let Some((t, b)) = current.take() {
            words.push(word(t, b));
        }
        let clip = self.canvas.full_clip();
        let state = DrawState::new(&clip);
        let paint = Paint::Solid(Color::gray(ink));
        self.canvas
            .fill_path(&path, &Matrix::identity(), FillRule::NonZero, &paint, &state)
            .unwrap();
        DrawnLine {
            words,
            baseline: (x, y, x + pen * cos, y + pen * sin),
        }
    }

    /// Fills a rectangle.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, grey: f32) {
        let mut path = Path::new();
        path.rect(x, y, w, h);
        let clip = self.canvas.full_clip();
        let state = DrawState::new(&clip);
        self.canvas
            .fill_path(
                &path,
                &Matrix::identity(),
                FillRule::NonZero,
                &Paint::Solid(Color::gray(grey)),
                &state,
            )
            .unwrap();
    }

    /// The page as greyscale bytes.
    pub fn gray(&self) -> Vec<u8> {
        self.canvas.to_rgb8_on_white().chunks(3).map(|p| p[1]).collect()
    }

    pub fn width(&self) -> u32 {
        self.canvas.width()
    }

    pub fn height(&self) -> u32 {
        self.canvas.height()
    }
}

fn word(text: String, b: (f64, f64, f64, f64)) -> DrawnWord {
    DrawnWord {
        text,
        bbox: (b.0.floor() as i32, b.1.floor() as i32, b.2.ceil() as i32, b.3.ceil() as i32),
    }
}

/// Where and how a column of text is set.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// Left edge.
    pub x: f32,
    /// Width to wrap to.
    pub width: f32,
    /// Font size, pixels per em.
    pub size: f32,
    /// Distance between baselines.
    pub leading: f32,
}

/// Draws a paragraph of words wrapped to the column, starting at baseline
/// `y` (moved past the paragraph), returning the lines.
pub fn paragraph(page: &mut Page, col: Column, y: &mut f32, indent: f32, words: &[&str]) -> Vec<DrawnLine> {
    let Column { x, width, size, leading } = col;
    let mut lines = Vec::new();
    let mut i = 0;
    let mut first = true;
    while i < words.len() {
        let start = if first { x + indent } else { x };
        let avail = width - (start - x);
        let mut text = String::from(words[i]);
        i += 1;
        while i < words.len() {
            let next = format!("{text} {}", words[i]);
            if page.text_width(&next, size) > avail {
                break;
            }
            text = next;
            i += 1;
        }
        lines.push(page.text(start, *y, size, 0.0, 0.0, &text));
        *y += leading;
        first = false;
    }
    lines
}

/// Small deterministic random numbers.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

pub const WORDS: &[&str] = &[
    "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "while", "seven", "wizards", "hex", "every", "jolly", "box", "pack",
    "my", "with", "five", "dozen", "liquor", "jugs", "sphinx", "of", "black", "quartz", "judge", "vow", "how", "vexingly",
];

/// `n` words chosen deterministically.
pub fn words(rng: &mut Rng, n: usize) -> Vec<&'static str> {
    (0..n).map(|_| WORDS[rng.below(WORDS.len() as u64) as usize]).collect()
}
