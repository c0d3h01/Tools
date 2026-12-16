//! Recognising a page: layout, then each line through the network and the
//! decoder, with words placed back on the page.

use crate::decode::{self, DecodeOptions, DecodedWord};
use crate::layout::{GrayImage, ImageRef, LayoutOptions, PageLayout, Rect, TextLine};
use crate::{net, Error, Model, Result};

/// The default limit on `width * height`: 50 million pixels, a little over
/// an A3 page at 300 dpi.
pub const DEFAULT_MAX_PIXELS: u64 = 50_000_000;

/// Longest line image given to the network at once, in columns; longer
/// lines are read in pieces cut at word gaps.
const MAX_LINE_COLUMNS: f32 = 8192.0;

/// Lines thinner than this (pixels across) are too small to read.
const MIN_LINE_HEIGHT: i32 = 6;

/// Settings for [`recognize`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// Binarisation and skew.
    pub layout: LayoutOptions,
    /// The decoder's beam search.
    pub decode: DecodeOptions,
    /// Images with more pixels than this are refused with
    /// [`Error::ImageTooLarge`].
    pub max_pixels: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            layout: LayoutOptions::default(),
            decode: DecodeOptions::default(),
            max_pixels: DEFAULT_MAX_PIXELS,
        }
    }
}

/// A recognised word.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Its text, in logical (reading) order.
    pub text: String,
    /// Its box on the page, in pixels (right and bottom edges excluded).
    pub bbox: Rect,
    /// 0 to 100.
    pub confidence: f32,
    /// Whether it reads right to left.
    pub rtl: bool,
}

/// A recognised line.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Its words joined by spaces, in reading order.
    pub text: String,
    /// The box of its ink.
    pub bbox: Rect,
    /// Its baseline, `(x0, y0, x1, y1)` from the left end to the right end.
    pub baseline: (f32, f32, f32, f32),
    /// Mean confidence of its words (0 when it has none).
    pub confidence: f32,
    /// Whether it reads right to left.
    pub rtl: bool,
    /// Its words in reading order.
    pub words: Vec<Word>,
}

/// A paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    /// Its lines, each ended by a newline.
    pub text: String,
    /// The box of its lines.
    pub bbox: Rect,
    /// Mean confidence of its words.
    pub confidence: f32,
    /// Its lines.
    pub lines: Vec<Line>,
}

/// A block of text, such as a column or a heading.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Its paragraphs separated by blank lines.
    pub text: String,
    /// The box of its lines.
    pub bbox: Rect,
    /// Mean confidence of its words.
    pub confidence: f32,
    /// Its paragraphs.
    pub paragraphs: Vec<Paragraph>,
}

/// A recognised page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// Image width.
    pub width: u32,
    /// Image height.
    pub height: u32,
    /// Skew of the text lines in radians (positive: falling to the right).
    pub skew: f32,
    /// Whether the page was light text on a dark background.
    pub inverted: bool,
    /// All the text: lines end in a newline and a blank line separates
    /// paragraphs and blocks.
    pub text: String,
    /// Mean confidence of its words.
    pub confidence: f32,
    /// Blocks in reading order.
    pub blocks: Vec<Block>,
}

impl Page {
    /// Every word on the page in reading order.
    pub fn words(&self) -> impl Iterator<Item = &Word> {
        self.lines().flat_map(|l| l.words.iter())
    }

    /// Every line on the page in reading order.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.blocks.iter().flat_map(|b| b.paragraphs.iter().flat_map(|p| p.lines.iter()))
    }
}

/// Recognises the text in a page image.
///
/// `progress` is called with the fraction done (0 to 1) before each line
/// and at the end; returning `false` stops the work with
/// [`Error::Cancelled`]. Pass `&mut |_| true` to run to the end.
///
/// The image may have any of the [`PixelFormat`](crate::layout::PixelFormat)s;
/// one with more than [`Options::max_pixels`] pixels is refused before any
/// work is done.
pub fn recognize(model: &Model, image: ImageRef<'_>, opts: &Options, progress: &mut dyn FnMut(f32) -> bool) -> Result<Page> {
    let pixels = image.width as u64 * image.height as u64;
    if pixels > opts.max_pixels {
        return Err(Error::ImageTooLarge {
            width: image.width,
            height: image.height,
            max_pixels: opts.max_pixels,
        });
    }
    if !progress(0.0) {
        return Err(Error::Cancelled);
    }
    let gray = GrayImage::from_image(&image)?;
    let layout = PageLayout::analyze(gray, &opts.layout)?;
    let total = layout.lines().count().max(1) as f32;
    let mut done = 0usize;
    let mut blocks = Vec::with_capacity(layout.blocks.len());
    for b in &layout.blocks {
        let mut paragraphs = Vec::with_capacity(b.paragraphs.len());
        for p in &b.paragraphs {
            let mut lines = Vec::with_capacity(p.lines.len());
            let mut bbox = Rect::default();
            for l in &p.lines {
                if !progress(0.05 + 0.95 * done as f32 / total) {
                    return Err(Error::Cancelled);
                }
                done += 1;
                bbox = bbox.union(&l.bbox);
                let line = read_line(model, &layout, l, &opts.decode)?;
                if !line.words.is_empty() {
                    lines.push(line);
                }
            }
            if !lines.is_empty() {
                let text = lines.iter().map(|l| format!("{}\n", l.text)).collect();
                let confidence = mean(lines.iter().flat_map(|l| l.words.iter().map(|w| w.confidence)));
                paragraphs.push(Paragraph {
                    text,
                    bbox,
                    confidence,
                    lines,
                });
            }
        }
        if !paragraphs.is_empty() {
            let text = paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
            let confidence = mean(
                paragraphs
                    .iter()
                    .flat_map(|p| p.lines.iter().flat_map(|l| l.words.iter().map(|w| w.confidence))),
            );
            blocks.push(Block {
                text,
                bbox: b.bbox,
                confidence,
                paragraphs,
            });
        }
    }
    if !progress(1.0) {
        return Err(Error::Cancelled);
    }
    let text = blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
    let confidence = mean(blocks.iter().flat_map(|b| {
        b.paragraphs
            .iter()
            .flat_map(|p| p.lines.iter().flat_map(|l| l.words.iter().map(|w| w.confidence)))
    }));
    Ok(Page {
        width: image.width,
        height: image.height,
        skew: layout.skew,
        inverted: layout.inverted,
        text,
        confidence,
        blocks,
    })
}

fn mean(values: impl Iterator<Item = f32>) -> f32 {
    let (sum, n) = values.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    if n == 0 {
        0.0
    } else {
        sum / n as f32
    }
}

/// Reads a line image already at the model's input height: runs the
/// network and the decoder. Returns the words in reading order, with
/// timestep spans, and whether the line reads right to left.
pub fn read_line_image(model: &Model, grey: &[u8], width: usize, opts: &DecodeOptions) -> Result<(Vec<DecodedWord>, bool)> {
    let height = model.input_height();
    if width == 0 || grey.len() != width * height {
        return Err(Error::InvalidImage("the line image is not the model's height"));
    }
    let input = net::prepare_input(grey, width, height, model.input_shape(), model.is_int_mode());
    let out = net::forward(model, &input)?;
    let probs = out.to_floats();
    let chars = decode::decode(model, &probs, model.num_outputs(), opts);
    Ok(decode::words(model, &chars))
}

/// A word found on a line: decoded word and its extent along the line.
struct Found {
    word: DecodedWord,
    u0: f32,
    u1: f32,
}

fn read_line(model: &Model, layout: &PageLayout, line: &TextLine, opts: &DecodeOptions) -> Result<Line> {
    let mut found: Vec<Found> = Vec::new();
    let mut rtl_votes = 0i32;
    if line.bbox.height() >= MIN_LINE_HEIGHT {
        let height = model.input_height();
        let xs = model.x_scale();
        let scale = layout.line_scale(line, height);
        let pieces = pieces(layout, line, scale);
        let mut per_piece: Vec<(Vec<Found>, bool)> = Vec::with_capacity(pieces.len());
        for (u0, u1) in pieces {
            let img = layout.line_image_span(line, u0, u1, height, 2 * xs);
            let (words, rtl) = read_line_image(model, &img.data, img.width, opts)?;
            rtl_votes += if rtl { 1 } else { -1 };
            let words = words
                .into_iter()
                .filter(|w| !w.text.trim().is_empty())
                .map(|w| {
                    let (a, b) = ((w.start * xs) as f32, (w.end * xs) as f32);
                    Found {
                        u0: img.page_u(a),
                        u1: img.page_u(b),
                        word: w,
                    }
                })
                .collect();
            per_piece.push((words, rtl));
        }
        if rtl_votes > 0 {
            per_piece.reverse();
        }
        found = per_piece.into_iter().flat_map(|p| p.0).collect();
    }
    // Each word claims the stretch of line up to halfway to its neighbours,
    // so every blob of ink goes to one word.
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|&a, &b| found[a].u0.total_cmp(&found[b].u0));
    let (start, end) = layout.span(line);
    let mut extents = vec![(0.0, 0.0); found.len()];
    for (k, &i) in order.iter().enumerate() {
        let lo = match k.checked_sub(1) {
            Some(p) => (found[order[p]].u1 + found[i].u0) / 2.0,
            None => start.min(found[i].u0),
        };
        let hi = match order.get(k + 1) {
            Some(&n) => (found[i].u1 + found[n].u0) / 2.0,
            None => end.max(found[i].u1),
        };
        extents[i] = (lo, hi.max(lo));
    }
    let boxes = layout.word_boxes(line, &extents);
    let words: Vec<Word> = found
        .into_iter()
        .zip(boxes)
        .map(|(f, bbox)| Word {
            text: f.word.text,
            bbox,
            confidence: f.word.confidence,
            rtl: f.word.rtl,
        })
        .collect();
    let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let confidence = mean(words.iter().map(|w| w.confidence));
    Ok(Line {
        text,
        bbox: line.bbox,
        baseline: line.baseline,
        confidence,
        rtl: rtl_votes > 0,
        words,
    })
}

/// Cuts a line into stretches whose images stay under the column limit,
/// at gaps between words where possible.
fn pieces(layout: &PageLayout, line: &TextLine, scale: f32) -> Vec<(f32, f32)> {
    let (start, end) = layout.span(line);
    let max_u = MAX_LINE_COLUMNS / scale.max(1e-6) * 0.9;
    if end - start <= max_u {
        return vec![(start, end)];
    }
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (mut a, b) in layout.gap_words(line) {
        // A single word longer than the limit is cut anywhere.
        while b - a > max_u {
            out.push((a, a + max_u));
            a += max_u;
        }
        match out.last_mut() {
            Some(last) if b - last.0 <= max_u => last.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}

#[cfg(test)]
mod tests;
