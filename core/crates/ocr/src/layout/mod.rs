//! Finding text on a page: binarisation, skew, connected components, text
//! lines, blocks and paragraphs; cutting out line images for the network and
//! mapping positions on them back to the page.
//!
//! Geometry works in a deskewed frame: with skew angle `a` (the slope of
//! the text lines, y down), `u = x cos a + y sin a` runs along the lines and
//! `v = -x sin a + y cos a` across them. Output boxes are in page pixels.
//!
//! Lines are chains of ink components that overlap vertically and sit close
//! together horizontally; punctuation, dots and accents join the nearest
//! line afterwards. Blocks come from a recursive cut of the lines at
//! whitespace: large horizontal gaps first, then column gaps, then a
//! horizontal gap that frees a column gap below or above it (a heading over
//! two columns). Paragraphs split a block at larger-than-usual line gaps,
//! first-line indents, and short lines in justified text.
//!
//! Vertical text is not handled.

mod components;
mod image;
mod threshold;

pub use components::{find_components, Component, Rect};
pub use image::{GrayImage, ImageRef, PixelFormat};
pub use threshold::{histogram, otsu, sauvola, uneven_background, Threshold};

use crate::error::Result;

/// Layout settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOptions {
    /// How to binarise.
    pub threshold: Threshold,
    /// Whether to estimate and follow the skew of the text lines.
    pub deskew: bool,
    /// Largest skew searched, in degrees.
    pub max_skew_degrees: f32,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions {
            threshold: Threshold::Auto,
            deskew: true,
            max_skew_degrees: 5.0,
        }
    }
}

/// One text line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Bounding box of its ink.
    pub bbox: Rect,
    /// The baseline from its left end to its right end: `(x0, y0, x1, y1)`.
    pub baseline: (f32, f32, f32, f32),
    /// Its ink components (indices into [`PageLayout::components`]).
    pub components: Vec<usize>,
    /// Typical letter height (mean height of its main components), pixels.
    pub letter_height: f32,
    body: Vec<usize>,
    u0: f32,
    u1: f32,
    v0: f32,
    v1: f32,
    base_v: f32,
}

/// Lines of one paragraph, in reading order.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    /// The lines.
    pub lines: Vec<TextLine>,
}

/// A block of text (a column, a heading, ...).
#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    /// Bounding box of its lines.
    pub bbox: Rect,
    /// Its paragraphs in reading order.
    pub paragraphs: Vec<Paragraph>,
}

/// The text layout of a page.
#[derive(Debug, Clone)]
pub struct PageLayout {
    /// Skew of the text lines in radians (positive: lines fall to the
    /// right).
    pub skew: f32,
    /// The binarisation used.
    pub threshold: Threshold,
    /// Whether the page was light text on a dark background (and was
    /// inverted).
    pub inverted: bool,
    /// Median letter height on the page, pixels.
    pub text_height: f32,
    /// Ink components kept as text.
    pub components: Vec<Component>,
    /// Blocks in reading order.
    pub blocks: Vec<TextBlock>,
    gray: GrayImage,
    cos: f32,
    sin: f32,
}

/// A line image for the network, with the mapping back to the page.
#[derive(Debug, Clone, PartialEq)]
pub struct LineImage {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Grey pixels, rows top to bottom.
    pub data: Vec<u8>,
    u_start: f32,
    scale: f32,
}

impl LineImage {
    /// Where column `x` of this image lies along the line, in page pixels
    /// from the deskewed origin.
    pub fn page_u(&self, x: f32) -> f32 {
        self.u_start + x / self.scale
    }

    /// Line image pixels per page pixel.
    pub fn scale(&self) -> f32 {
        self.scale
    }
}

/// A component in the deskewed frame.
#[derive(Clone, Copy)]
struct Placed {
    index: usize,
    u0: f32,
    u1: f32,
    v0: f32,
    v1: f32,
}

impl Placed {
    fn height(&self) -> f32 {
        self.v1 - self.v0
    }
    fn cu(&self) -> f32 {
        (self.u0 + self.u1) / 2.0
    }
    fn cv(&self) -> f32 {
        (self.v0 + self.v1) / 2.0
    }
}

struct Builder {
    body: Vec<usize>,
    all: Vec<usize>,
    u0: f32,
    u1: f32,
    core0: f32,
    core1: f32,
}

impl Builder {
    fn core_height(&self) -> f32 {
        (self.core1 - self.core0) / self.body.len() as f32
    }
    fn core_centre(&self) -> f32 {
        (self.core0 + self.core1) / (2.0 * self.body.len() as f32)
    }
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

impl PageLayout {
    /// Finds the text on a greyscale page.
    pub fn analyze(gray: GrayImage, opts: &LayoutOptions) -> Result<PageLayout> {
        let mut gray = gray;
        // Light text on a dark background: most of the page falls on the
        // dark side of the global threshold.
        let t = otsu(&histogram(&gray));
        let dark = gray.data.iter().filter(|&&p| p < t).count();
        let inverted = dark * 2 > gray.data.len();
        if inverted {
            gray.data.iter_mut().for_each(|p| *p = 255 - *p);
        }
        let method = match opts.threshold {
            Threshold::Auto if uneven_background(&gray) => Threshold::Sauvola,
            Threshold::Auto => Threshold::Otsu,
            m => m,
        };
        let mask = match method {
            Threshold::Sauvola => {
                let window = (gray.width.min(gray.height) / 30).clamp(15, 101) | 1;
                sauvola(&gray, window, 0.2)
            }
            _ => threshold::global(&gray, otsu(&histogram(&gray))),
        };
        let all = find_components(&mask, gray.width, gray.height)?;
        drop(mask);
        let mut layout = PageLayout {
            skew: 0.0,
            threshold: method,
            inverted,
            text_height: 0.0,
            components: Vec::new(),
            blocks: Vec::new(),
            gray,
            cos: 1.0,
            sin: 0.0,
        };
        layout.build(all, opts);
        Ok(layout)
    }

    /// The greyscale page used (inverted if the page was light on dark).
    pub fn gray(&self) -> &GrayImage {
        &self.gray
    }

    /// All lines in reading order.
    pub fn lines(&self) -> impl Iterator<Item = &TextLine> {
        self.blocks.iter().flat_map(|b| b.paragraphs.iter().flat_map(|p| p.lines.iter()))
    }

    fn to_page(&self, u: f32, v: f32) -> (f32, f32) {
        (u * self.cos - v * self.sin, u * self.sin + v * self.cos)
    }

    fn place(&self, index: usize) -> Placed {
        let b = self.components[index].bbox;
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for (x, y) in [(b.x0, b.y0), (b.x1, b.y0), (b.x0, b.y1), (b.x1, b.y1)] {
            let (x, y) = (x as f32, y as f32);
            let (u, v) = (x * self.cos + y * self.sin, -x * self.sin + y * self.cos);
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        Placed { index, u0, u1, v0, v1 }
    }

    fn build(&mut self, all: Vec<Component>, opts: &LayoutOptions) {
        let w = self.gray.width as i32;
        let mut heights: Vec<f32> = all
            .iter()
            .filter(|c| {
                let b = c.bbox;
                b.height() >= 3 && b.width() <= 4 * b.height() && c.pixels >= 4
            })
            .map(|c| c.bbox.height() as f32)
            .collect();
        if heights.is_empty() {
            return;
        }
        let hm = median(&mut heights);
        self.text_height = hm;
        // Drop specks, rules and pictures.
        self.components = all
            .into_iter()
            .filter(|c| {
                let (bw, bh) = (c.bbox.width() as f32, c.bbox.height() as f32);
                let speck = bw.max(bh) < (0.15 * hm).max(2.0) || c.pixels < 3;
                let huge = bh > 8.0 * hm || bw > (w as f32).max(1.0) * 0.9 && bh > 2.0 * hm;
                let rule = (bw > 15.0 * hm && bh < 0.5 * hm) || (bh > 3.0 * hm && bw < 0.3 * hm);
                !speck && !huge && !rule
            })
            .collect();
        let body: Vec<bool> = self.components.iter().map(|c| c.bbox.height() as f32 >= 0.4 * hm).collect();
        let placed: Vec<Placed> = (0..self.components.len()).map(|i| self.place(i)).collect();
        let mut lines = self.find_lines(&placed, &body);
        if opts.deskew {
            self.skew = self.estimate_skew(&lines, opts.max_skew_degrees.to_radians());
            if self.skew != 0.0 {
                self.cos = self.skew.cos();
                self.sin = self.skew.sin();
                let placed: Vec<Placed> = (0..self.components.len()).map(|i| self.place(i)).collect();
                lines = self.find_lines(&placed, &body);
            }
        }
        let groups = cut_blocks(&lines, (0..lines.len()).collect());
        self.blocks = groups.into_iter().map(|g| make_block(&lines, g)).collect();
    }

    /// The skew of the text: lines are found without turning (short
    /// stretches of a line are nearly level at the skews searched), a
    /// straight baseline is fitted to the bottoms of each line's letters
    /// (dropping descenders), and the slopes of the longer lines are
    /// combined in a median weighted by length.
    fn estimate_skew(&self, lines: &[TextLine], max: f32) -> f32 {
        let mut slopes: Vec<(f32, f32)> = Vec::new();
        for l in lines {
            let mut pts: Vec<(f32, f32)> = l
                .body
                .iter()
                .map(|&i| {
                    let b = self.components[i].bbox;
                    ((b.x0 + b.x1) as f32 / 2.0, b.y1 as f32)
                })
                .collect();
            let lh = l.letter_height.max(1.0);
            let mut fit = None;
            for _ in 0..3 {
                if pts.len() < 4 {
                    fit = None;
                    break;
                }
                let n = pts.len() as f32;
                let mx = pts.iter().map(|p| p.0).sum::<f32>() / n;
                let my = pts.iter().map(|p| p.1).sum::<f32>() / n;
                let sxx: f32 = pts.iter().map(|p| (p.0 - mx) * (p.0 - mx)).sum();
                let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
                if sxx <= 0.0 {
                    fit = None;
                    break;
                }
                let k = sxy / sxx;
                fit = Some(k);
                // Keep the points near the line; descenders sit well below.
                let keep = 0.12 * lh;
                let before = pts.len();
                pts.retain(|p| (p.1 - (my + k * (p.0 - mx))).abs() <= keep);
                if pts.len() == before {
                    break;
                }
            }
            let span = pts.last().map_or(0.0, |p| p.0) - pts.first().map_or(0.0, |p| p.0);
            if let Some(k) = fit {
                if span > 6.0 * lh {
                    slopes.push((k.atan(), span));
                }
            }
        }
        if slopes.is_empty() {
            return 0.0;
        }
        slopes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = slopes.iter().map(|s| s.1).sum::<f32>() / 2.0;
        let mut acc = 0.0;
        let mut angle = 0.0;
        for (a, w) in slopes {
            acc += w;
            if acc >= half {
                angle = a;
                break;
            }
        }
        // Below this a turn moves a long line by well under a pixel.
        if angle.abs() < 0.03f32.to_radians() || angle.abs() > max {
            0.0
        } else {
            angle
        }
    }

    fn find_lines(&self, placed: &[Placed], body: &[bool]) -> Vec<TextLine> {
        let mut order: Vec<usize> = (0..placed.len()).filter(|&i| body[i]).collect();
        order.sort_by(|&a, &b| placed[a].u0.total_cmp(&placed[b].u0));
        let mut lines: Vec<Builder> = Vec::new();
        for &i in &order {
            let c = &placed[i];
            let mut best: Option<(usize, f32)> = None;
            for (li, l) in lines.iter().enumerate() {
                let ch = l.core_height();
                if c.u0 - l.u1 > 2.0 * ch {
                    continue;
                }
                // Compare with the last few letters, so that a line that is
                // not quite level is still followed.
                let recent = &l.body[l.body.len().saturating_sub(4)..];
                let n = recent.len() as f32;
                let c0 = recent.iter().map(|&k| placed[k].v0).sum::<f32>() / n;
                let c1 = recent.iter().map(|&k| placed[k].v1).sum::<f32>() / n;
                let overlap = c.v1.min(c1) - c.v0.max(c0);
                if overlap < 0.5 * c.height().min(c1 - c0) {
                    continue;
                }
                let d = (c.cv() - (c0 + c1) / 2.0).abs();
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((li, d));
                }
            }
            match best {
                Some((li, _)) => {
                    let l = &mut lines[li];
                    l.body.push(i);
                    l.all.push(i);
                    l.u1 = l.u1.max(c.u1);
                    l.core0 += c.v0;
                    l.core1 += c.v1;
                }
                None => lines.push(Builder {
                    body: vec![i],
                    all: vec![i],
                    u0: c.u0,
                    u1: c.u1,
                    core0: c.v0,
                    core1: c.v1,
                }),
            }
        }
        fold_fragments(&mut lines, placed);
        // Punctuation, dots and accents join the nearest line.
        for i in (0..placed.len()).filter(|&i| !body[i]) {
            let c = &placed[i];
            let mut best: Option<(usize, f32)> = None;
            for (li, l) in lines.iter().enumerate() {
                let ch = l.core_height();
                let (c0, c1) = (l.core0 / l.body.len() as f32, l.core1 / l.body.len() as f32);
                if c.cu() < l.u0 - ch || c.cu() > l.u1 + ch || c.cv() < c0 - 1.2 * ch || c.cv() > c1 + 1.2 * ch {
                    continue;
                }
                let d = (c.cv() - l.core_centre()).abs();
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((li, d));
                }
            }
            if let Some((li, _)) = best {
                lines[li].all.push(i);
            }
        }
        lines
            .into_iter()
            .map(|l| {
                let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                let mut bbox = Rect::default();
                let mut comps = l.all.clone();
                comps.sort_by(|&a, &b| placed[a].u0.total_cmp(&placed[b].u0));
                for &i in &comps {
                    let p = &placed[i];
                    u0 = u0.min(p.u0);
                    u1 = u1.max(p.u1);
                    v0 = v0.min(p.v0);
                    v1 = v1.max(p.v1);
                    bbox = bbox.union(&self.components[i].bbox);
                }
                let mut bottoms: Vec<f32> = l.body.iter().map(|&i| placed[i].v1).collect();
                let base_v = median(&mut bottoms);
                let (a, b) = (self.to_page(u0, base_v), self.to_page(u1, base_v));
                TextLine {
                    bbox,
                    baseline: (a.0, a.1, b.0, b.1),
                    components: comps.iter().map(|&i| placed[i].index).collect(),
                    letter_height: l.core_height(),
                    body: l.body.iter().map(|&i| placed[i].index).collect(),
                    u0,
                    u1,
                    v0,
                    v1,
                    base_v,
                }
            })
            .collect()
    }

    /// Cuts out a line image `target_height` pixels high (at least
    /// `min_width` wide), straightened along the skew, with a margin of a
    /// tenth of the line height; downscaling averages over each output
    /// pixel's area.
    pub fn line_image(&self, line: &TextLine, target_height: usize, min_width: usize) -> LineImage {
        self.line_image_span(line, line.u0, line.u1, target_height, min_width)
    }

    /// Line image pixels per page pixel for a line image `target_height`
    /// high.
    pub fn line_scale(&self, line: &TextLine, target_height: usize) -> f32 {
        target_height.max(1) as f32 / (line.v1 - line.v0 + 2.0 * line_pad(line)).max(1.0)
    }

    /// Like [`PageLayout::line_image`] for the part of the line from `u0`
    /// to `u1` along it (for cutting very long lines into pieces).
    pub fn line_image_span(&self, line: &TextLine, u0: f32, u1: f32, target_height: usize, min_width: usize) -> LineImage {
        let pad = line_pad(line);
        let (us, vs) = (u0 - pad, line.v0 - pad);
        let span_u = (u1 - u0).max(0.0) + 2.0 * pad;
        let target_height = target_height.max(1);
        let scale = self.line_scale(line, target_height);
        let width = ((span_u * scale).round() as usize).max(min_width).max(1);
        let n = ((1.0 / scale).ceil() as usize).clamp(1, 4);
        let mut data = vec![255u8; width * target_height];
        for j in 0..target_height {
            for i in 0..width {
                let mut acc = 0.0;
                for sj in 0..n {
                    for si in 0..n {
                        let u = us + (i as f32 + (si as f32 + 0.5) / n as f32) / scale;
                        let v = vs + (j as f32 + (sj as f32 + 0.5) / n as f32) / scale;
                        let (x, y) = self.to_page(u, v);
                        acc += self.gray.sample(x, y);
                    }
                }
                data[j * width + i] = (acc / (n * n) as f32).round().clamp(0.0, 255.0) as u8;
            }
        }
        LineImage {
            width,
            height: target_height,
            data,
            u_start: us,
            scale,
        }
    }

    /// Page boxes for words on a line, given each word's extent along the
    /// line (`u` from [`LineImage::page_u`]): every component of the line
    /// goes to the nearest word, and a word's box is the union of its
    /// components (or its extent across the line's height if it got none).
    pub fn word_boxes(&self, line: &TextLine, extents: &[(f32, f32)]) -> Vec<Rect> {
        let mut boxes = vec![Rect::default(); extents.len()];
        let reach = 0.6 * line.letter_height.max(1.0);
        for &ci in &line.components {
            let p = self.place(ci);
            let cu = p.cu();
            let mut best: Option<(usize, f32)> = None;
            for (k, &(a, b)) in extents.iter().enumerate() {
                let d = if cu < a {
                    a - cu
                } else if cu > b {
                    cu - b
                } else {
                    0.0
                };
                if d <= reach && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((k, d));
                }
            }
            if let Some((k, _)) = best {
                boxes[k] = boxes[k].union(&self.components[ci].bbox);
            }
        }
        for (b, &(a, e)) in boxes.iter_mut().zip(extents) {
            if b.is_empty() {
                *b = self.frame_rect(a, e, line.v0, line.v1);
            }
        }
        boxes
    }

    /// The page bounding box of a rectangle in the deskewed frame.
    fn frame_rect(&self, u0: f32, u1: f32, v0: f32, v1: f32) -> Rect {
        let pts = [
            self.to_page(u0, v0),
            self.to_page(u1, v0),
            self.to_page(u0, v1),
            self.to_page(u1, v1),
        ];
        let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        Rect {
            x0: x0.floor() as i32,
            y0: y0.floor() as i32,
            x1: x1.ceil() as i32,
            y1: y1.ceil() as i32,
        }
    }

    /// Words found from whitespace alone: groups of the line's components
    /// separated by gaps wider than a third of the letter height. Returns
    /// extents along the line, usable with [`PageLayout::word_boxes`].
    pub fn gap_words(&self, line: &TextLine) -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = line.components.iter().map(|&c| self.place(c)).map(|p| (p.u0, p.u1)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gap = line.letter_height / 3.0;
        let mut out: Vec<(f32, f32)> = Vec::new();
        for (a, b) in spans {
            match out.last_mut() {
                Some(last) if a - last.1 <= gap => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// Where the line starts and ends along the text direction (the `u`
    /// of [`LineImage::page_u`]).
    pub fn span(&self, line: &TextLine) -> (f32, f32) {
        (line.u0, line.u1)
    }

    /// The point on the line's baseline at `u` along it.
    pub fn baseline_at(&self, line: &TextLine, u: f32) -> (f32, f32) {
        self.to_page(u, line.base_v)
    }
}

/// Folds tiny lines back into the line they sit inside. A small piece that
/// only grazes its line, such as a comma hanging below the baseline, can
/// fail the overlap test and start a line of its own, which then reads as a
/// stray letter. A line of at most two pieces, each shorter than three
/// quarters of a bigger line's letters, whose ink lies within that line's
/// band (half a letter above or below) and span (a letter either side),
/// joins it as punctuation.
fn fold_fragments(lines: &mut Vec<Builder>, placed: &[Placed]) {
    let mut gone = vec![false; lines.len()];
    for s in 0..lines.len() {
        let small = &lines[s];
        if small.body.len() > 2 {
            continue;
        }
        let v0 = small.body.iter().map(|&k| placed[k].v0).fold(f32::MAX, f32::min);
        let v1 = small.body.iter().map(|&k| placed[k].v1).fold(f32::MIN, f32::max);
        let mut best: Option<(usize, f32)> = None;
        for (li, l) in lines.iter().enumerate() {
            if li == s || gone[li] || l.body.len() <= small.body.len() {
                continue;
            }
            let ch = l.core_height();
            let n = l.body.len() as f32;
            let (c0, c1) = (l.core0 / n, l.core1 / n);
            let inside =
                v1 - v0 <= 0.75 * ch && v0 >= c0 - 0.5 * ch && v1 <= c1 + 0.5 * ch && small.u0 >= l.u0 - ch && small.u1 <= l.u1 + ch;
            if !inside {
                continue;
            }
            let d = ((v0 + v1) / 2.0 - l.core_centre()).abs();
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((li, d));
            }
        }
        if let Some((li, _)) = best {
            gone[s] = true;
            let pieces = std::mem::take(&mut lines[s].all);
            lines[li].all.extend(pieces);
        }
    }
    let mut keep = gone.iter().map(|g| !g);
    lines.retain(|_| keep.next().unwrap_or(true));
}

/// The margin around a line in its image.
fn line_pad(line: &TextLine) -> f32 {
    (0.1 * (line.v1 - line.v0)).max(2.0)
}

/// Recursive whitespace cut of lines into blocks, in reading order.
fn cut_blocks(lines: &[TextLine], idx: Vec<usize>) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    if idx.is_empty() {
        return out;
    }
    let mut lh: Vec<f32> = idx.iter().map(|&i| lines[i].v1 - lines[i].v0).collect();
    let lh = median(&mut lh).max(1.0);
    let mut ch: Vec<f32> = idx.iter().map(|&i| lines[i].letter_height).collect();
    let ch = median(&mut ch).max(1.0);
    cut(lines, idx, lh, ch, &mut out);
    out
}

/// Splits `idx` at gaps along one axis wider than `min_gap`; `lo`/`hi` give
/// each line's extent on that axis. Groups come out in axis order.
fn split(idx: &[usize], lo: impl Fn(usize) -> f32, hi: impl Fn(usize) -> f32, min_gap: f32) -> Vec<Vec<usize>> {
    let mut sorted = idx.to_vec();
    sorted.sort_by(|&a, &b| lo(a).total_cmp(&lo(b)));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut end = f32::MIN;
    for i in sorted {
        if groups.is_empty() || lo(i) - end > min_gap {
            groups.push(Vec::new());
            end = f32::MIN;
        }
        if let Some(g) = groups.last_mut() {
            g.push(i);
        }
        end = end.max(hi(i));
    }
    groups
}

fn cut(lines: &[TextLine], idx: Vec<usize>, lh: f32, ch: f32, out: &mut Vec<Vec<usize>>) {
    if idx.len() <= 1 {
        out.push(idx);
        return;
    }
    let rows = |set: &[usize], gap: f32| split(set, |i| lines[i].v0, |i| lines[i].v1, gap);
    let cols = |set: &[usize]| split(set, |i| lines[i].u0, |i| lines[i].u1, ch);
    let wide = rows(&idx, 0.8 * lh);
    if wide.len() > 1 {
        for g in wide {
            cut(lines, g, lh, ch, out);
        }
        return;
    }
    let columns = cols(&idx);
    if columns.len() > 1 {
        for g in columns {
            cut(lines, g, lh, ch, out);
        }
        return;
    }
    // A heading over columns: the first line gap below which (or above
    // which) the lines split into columns.
    let narrow = rows(&idx, 0.0);
    for k in 1..narrow.len() {
        let top: Vec<usize> = narrow[..k].concat();
        let bottom: Vec<usize> = narrow[k..].concat();
        if cols(&top).len() > 1 || cols(&bottom).len() > 1 {
            cut(lines, top, lh, ch, out);
            cut(lines, bottom, lh, ch, out);
            return;
        }
    }
    out.push(idx);
}

fn make_block(lines: &[TextLine], idx: Vec<usize>) -> TextBlock {
    // Reading order: rows by vertical centre, left to right within a row.
    let mut sorted = idx;
    sorted.sort_by(|&a, &b| (lines[a].v0 + lines[a].v1).total_cmp(&(lines[b].v0 + lines[b].v1)));
    let mut ordered: Vec<usize> = Vec::with_capacity(sorted.len());
    let mut row: Vec<usize> = Vec::new();
    for i in sorted {
        if let Some(&first) = row.first() {
            let l = &lines[first];
            let c = (lines[i].v0 + lines[i].v1) / 2.0;
            if c > l.v1 || c - (l.v0 + l.v1) / 2.0 > 0.5 * (l.v1 - l.v0) {
                row.sort_by(|&a, &b| lines[a].u0.total_cmp(&lines[b].u0));
                ordered.append(&mut row);
            }
        }
        row.push(i);
    }
    row.sort_by(|&a, &b| lines[a].u0.total_cmp(&lines[b].u0));
    ordered.append(&mut row);
    let left = ordered.iter().map(|&i| lines[i].u0).fold(f32::MAX, f32::min);
    let right = ordered.iter().map(|&i| lines[i].u1).fold(f32::MIN, f32::max);
    let mut ch: Vec<f32> = ordered.iter().map(|&i| lines[i].letter_height).collect();
    let ch = median(&mut ch).max(1.0);
    let mut gaps: Vec<f32> = ordered
        .windows(2)
        .map(|w| lines[w[1]].v0 - lines[w[0]].v1)
        .filter(|&g| g > -ch)
        .collect();
    let gap = median(&mut gaps);
    let justified = ordered.len() >= 3 && ordered.iter().filter(|&&i| right - lines[i].u1 < ch).count() * 10 >= ordered.len() * 7;
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut bbox = Rect::default();
    for (k, &i) in ordered.iter().enumerate() {
        let l = &lines[i];
        bbox = bbox.union(&l.bbox);
        let new = match k.checked_sub(1).map(|p| &lines[ordered[p]]) {
            None => true,
            Some(prev) => {
                let g = l.v0 - prev.v1;
                let spaced = g > (1.5 * gap).max(gap + 0.4 * ch);
                let indented = l.u0 - left > 1.2 * ch && prev.u0 - left < 0.5 * ch;
                let short = justified && right - prev.u1 > 3.0 * ch && l.u0 - left < 0.5 * ch;
                spaced || indented || short
            }
        };
        if new {
            paragraphs.push(Paragraph { lines: Vec::new() });
        }
        if let Some(p) = paragraphs.last_mut() {
            p.lines.push(l.clone());
        }
    }
    TextBlock { bbox, paragraphs }
}

#[cfg(test)]
mod tests;
