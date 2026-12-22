//! Sizes and rectangles for the image tools: fitting inside a box, Resize's
//! target size, aspect-ratio crops, trim padding and quarter-turn sizes.
//!
//! These are exact ports of the geometry helpers in the site's
//! `src/engine/tools/photo.ts`. All arithmetic is done in `f64`, as in
//! JavaScript, and every `Math.round` is reproduced with [`js_round`], which
//! rounds halves up toward positive infinity (`js_round(-2.5) == -2.0`), unlike
//! Rust's [`f64::round`], which rounds halves away from zero.

use std::fmt;

/// A width and height in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// Makes a size.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// A rectangle in pixels, measured from the image's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// Makes a rectangle.
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    /// The rectangle's size.
    pub const fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}

/// Why a size or crop could not be worked out. The messages are the ones the
/// site shows, so they can be passed to the page as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryError {
    /// Pixel mode with neither a width nor a height.
    NoTargetSize,
    /// An aspect ratio name that is not in the list.
    UnknownRatio,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoTargetSize => "Enter a width, a height or both.",
            Self::UnknownRatio => "Choose an aspect ratio.",
        })
    }
}

impl std::error::Error for GeometryError {}

/// JavaScript's `Math.round`: the nearest integer, with halves rounded up
/// toward positive infinity. NaN and infinities come back unchanged.
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// Converts a non-negative JS number to a pixel count. Values beyond `u32`
/// saturate and NaN becomes 0.
fn dim(x: f64) -> u32 {
    x as u32
}

/// `Math.max(1, Math.round(x))` as a pixel count.
fn at_least_one(x: f64) -> u32 {
    dim(js_round(x).max(1.0))
}

/// Scales `w`×`h` to fit inside `max_w`×`max_h` (0 = unbounded). Never
/// enlarges, and never returns a side below 1.
pub fn fit_within(w: u32, h: u32, max_w: u32, max_h: u32) -> Size {
    let (w, h) = (f64::from(w), f64::from(h));
    let sx = if max_w > 0 { f64::from(max_w) / w } else { f64::INFINITY };
    let sy = if max_h > 0 { f64::from(max_h) / h } else { f64::INFINITY };
    let s = 1f64.min(sx).min(sy);
    Size::new(at_least_one(w * s), at_least_one(h * s))
}

/// Resize's options, taken from the tool form.
///
/// Mapping from the option names in `photo.ts`:
///
/// - `mode`: missing or `"percent"` gives [`ResizeOptions::Percent`]; any
///   other value gives [`ResizeOptions::Pixels`].
/// - `percent` → `Percent::percent`, passed as `Number(options.percent)`.
///   0 or NaN means 50 (the TS `|| 50`); the value is then clamped to 1..=400.
/// - `width`, `height` → `Pixels::width`, `Pixels::height`, passed as
///   `Number(...)`. NaN means 0 (the TS `|| 0`); each is rounded and negative
///   values become 0, and 0 means "fill in from the aspect ratio".
/// - `keepAspect` → `Pixels::keep_aspect`. Only an explicit `false` turns it
///   off in the TS (`options.keepAspect === false`), so a missing value is `true`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResizeOptions {
    /// Scale both sides by a percentage. May enlarge, up to 400%.
    Percent { percent: f64 },
    /// Aim for a pixel size, filling a missing side from the aspect ratio.
    Pixels { width: f64, height: f64, keep_aspect: bool },
}

impl Default for ResizeOptions {
    /// The form's defaults: 50 percent.
    fn default() -> Self {
        Self::Percent { percent: 50.0 }
    }
}

/// Target size for Resize. Percent mode may enlarge; pixel mode fills blanks
/// from the aspect ratio, and with both sides given and `keep_aspect` on,
/// fits inside them.
pub fn resize_target(w: u32, h: u32, options: ResizeOptions) -> Result<Size, GeometryError> {
    let (w, h) = (f64::from(w), f64::from(h));
    match options {
        ResizeOptions::Percent { percent } => {
            let p = if percent == 0.0 || percent.is_nan() { 50.0 } else { percent };
            let p = 400f64.min(1f64.max(p)) / 100.0;
            Ok(Size::new(at_least_one(w * p), at_least_one(h * p)))
        }
        ResizeOptions::Pixels {
            width,
            height,
            keep_aspect,
        } => {
            let or0 = |v: f64| if v.is_nan() { 0.0 } else { v };
            let tw = 0f64.max(js_round(or0(width)));
            let th = 0f64.max(js_round(or0(height)));
            match (tw > 0.0, th > 0.0) {
                (false, false) => Err(GeometryError::NoTargetSize),
                (true, true) if !keep_aspect => Ok(Size::new(dim(tw), dim(th))),
                (true, true) => {
                    let s = (tw / w).min(th / h);
                    Ok(Size::new(at_least_one(w * s), at_least_one(h * s)))
                }
                (true, false) => Ok(Size::new(dim(tw), at_least_one((h * tw) / w))),
                (false, true) => Ok(Size::new(at_least_one((w * th) / h), dim(th))),
            }
        }
    }
}

/// The aspect ratios Crop offers, by the names the form uses.
pub const RATIOS: [(&str, f64); 8] = [
    ("1:1", 1.0),
    ("4:5", 4.0 / 5.0),
    ("3:4", 3.0 / 4.0),
    ("2:3", 2.0 / 3.0),
    ("3:2", 3.0 / 2.0),
    ("4:3", 4.0 / 3.0),
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
];

/// The width-to-height ratio for a name in [`RATIOS`], such as `"16:9"`.
pub fn aspect_ratio(name: &str) -> Option<f64> {
    RATIOS.iter().find(|(n, _)| *n == name).map(|&(_, r)| r)
}

/// Where a ratio crop sits inside the image. The TS takes a string:
/// `"left"`, `"right"`, `"top"` and `"bottom"` pin one side, and anything else
/// centres the crop; see [`Anchor::parse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

impl Anchor {
    /// Reads the form's anchor value. Unknown values centre, as in the TS.
    pub fn parse(name: &str) -> Self {
        match name {
            "left" => Self::Left,
            "right" => Self::Right,
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            _ => Self::Center,
        }
    }
}

/// The largest rectangle of the named aspect ratio inside the image, placed by
/// `anchor`. The axis the anchor does not name is centred.
pub fn crop_to_ratio(w: u32, h: u32, ratio: &str, anchor: Anchor) -> Result<Rect, GeometryError> {
    let r = aspect_ratio(ratio).ok_or(GeometryError::UnknownRatio)?;
    let (wf, hf) = (f64::from(w), f64::from(h));
    let mut cw = wf;
    let mut ch = js_round(wf / r);
    if ch > hf {
        ch = hf;
        cw = js_round(hf * r);
    }
    let free_x = wf - cw;
    let free_y = hf - ch;
    let x = match anchor {
        Anchor::Left => 0.0,
        Anchor::Right => free_x,
        _ => js_round(free_x / 2.0),
    };
    let y = match anchor {
        Anchor::Top => 0.0,
        Anchor::Bottom => free_y,
        _ => js_round(free_y / 2.0),
    };
    Ok(Rect::new(dim(x), dim(y), dim(cw), dim(ch)))
}

/// Grows a trim box by `pad` pixels on every side, kept inside a `w`×`h`
/// image. This is the padding step of Crop's trim mode.
pub fn pad_within(rect: Rect, pad: u32, w: u32, h: u32) -> Rect {
    let pad = i64::from(pad);
    let x0 = 0.max(i64::from(rect.x) - pad);
    let y0 = 0.max(i64::from(rect.y) - pad);
    let x1 = i64::from(w).min(i64::from(rect.x) + i64::from(rect.width) + pad);
    let y1 = i64::from(h).min(i64::from(rect.y) + i64::from(rect.height) + pad);
    let span = |a: i64, b: i64| u32::try_from((b - a).max(0)).unwrap_or(u32::MAX);
    let at = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
    Rect::new(at(x0), at(y0), span(x0, x1), span(y0, y1))
}

/// Number of quarter turns, 0 to 3, that `degrees` rounds to, as the TS works
/// it out: `((Math.round(degrees / 90) % 4) + 4) % 4`. `None` for NaN or an
/// infinite angle, where the TS falls through to "no swap".
pub fn quarter_turns(degrees: f64) -> Option<u8> {
    let q = js_round(degrees / 90.0);
    if !q.is_finite() {
        return None;
    }
    Some(q.rem_euclid(4.0) as u8)
}

/// Canvas size for a rotation: the sides swap when the angle rounds to an odd
/// number of quarter turns. Arbitrary angles are not given a bigger canvas
/// (45° rounds to one quarter turn, 30° to none), so their corners are clipped,
/// exactly as on the site.
pub fn rotated_size(w: u32, h: u32, degrees: f64) -> Size {
    match quarter_turns(degrees) {
        Some(1 | 3) => Size::new(h, w),
        _ => Size::new(w, h),
    }
}

/// The longest side for each "Max size" choice in Compress (0 = keep).
pub const MAX_SIDES: [(&str, u32); 6] = [("keep", 0), ("4k", 3840), ("2k", 2560), ("hd", 1920), ("web", 1280), ("small", 800)];

/// The longest side for a Compress "Max size" choice; unknown names keep the size.
pub fn max_side(name: &str) -> u32 {
    MAX_SIDES.iter().find(|(n, _)| *n == name).map_or(0, |&(_, s)| s)
}

/// One step of Compress's "still too big" loop: 85% of each side, at least 1.
pub fn shrink_step(size: Size) -> Size {
    Size::new(
        at_least_one(f64::from(size.width) * 0.85),
        at_least_one(f64::from(size.height) * 0.85),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(width: f64, height: f64) -> ResizeOptions {
        ResizeOptions::Pixels {
            width,
            height,
            keep_aspect: true,
        }
    }

    #[test]
    fn js_round_matches_math_round() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.6), -3.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
        assert_eq!(js_round(-0.5), 0.0);
        assert_eq!(js_round(1.4), 1.0);
        assert!(js_round(f64::NAN).is_nan());
    }

    #[test]
    fn fits_inside_a_box_without_enlarging() {
        assert_eq!(fit_within(4000, 3000, 1920, 1920), Size::new(1920, 1440));
        assert_eq!(fit_within(800, 600, 1920, 1920), Size::new(800, 600));
        assert_eq!(fit_within(800, 600, 0, 0), Size::new(800, 600));
        // Only the width is bounded: 4000 * 1280 / 3000 = 1706.67.
        assert_eq!(fit_within(3000, 4000, 1280, 0), Size::new(1280, 1707));
        assert_eq!(fit_within(10000, 1, 100, 100), Size::new(100, 1));
    }

    #[test]
    fn resizes_by_percent_or_pixels() {
        assert_eq!(
            resize_target(1000, 500, ResizeOptions::Percent { percent: 50.0 }),
            Ok(Size::new(500, 250))
        );
        assert_eq!(resize_target(1000, 500, pixels(400.0, 0.0)), Ok(Size::new(400, 200)));
        assert_eq!(resize_target(1000, 500, pixels(0.0, 100.0)), Ok(Size::new(200, 100)));
        assert_eq!(resize_target(1000, 500, pixels(400.0, 400.0)), Ok(Size::new(400, 200)));
        assert_eq!(
            resize_target(
                1000,
                500,
                ResizeOptions::Pixels {
                    width: 400.0,
                    height: 400.0,
                    keep_aspect: false
                }
            ),
            Ok(Size::new(400, 400))
        );
        let err = resize_target(1000, 500, pixels(0.0, 0.0)).unwrap_err();
        assert!(err.to_string().contains("width"));
    }

    #[test]
    fn percent_defaults_and_clamps_like_the_form() {
        let pct = |percent| resize_target(1000, 500, ResizeOptions::Percent { percent }).unwrap();
        assert_eq!(pct(0.0), Size::new(500, 250));
        assert_eq!(pct(f64::NAN), Size::new(500, 250));
        assert_eq!(pct(1000.0), Size::new(4000, 2000));
        assert_eq!(pct(-5.0), Size::new(10, 5));
        assert_eq!(
            resize_target(3, 3, ResizeOptions::Percent { percent: 1.0 }).unwrap(),
            Size::new(1, 1)
        );
        // 333 * 0.5 = 166.5 rounds up.
        assert_eq!(resize_target(333, 333, ResizeOptions::default()).unwrap(), Size::new(167, 167));
    }

    #[test]
    fn pixel_mode_rounds_and_ignores_negatives() {
        assert_eq!(resize_target(1000, 500, pixels(399.5, f64::NAN)), Ok(Size::new(400, 200)));
        assert_eq!(resize_target(1000, 500, pixels(-20.0, 100.0)), Ok(Size::new(200, 100)));
        assert_eq!(resize_target(1000, 500, pixels(0.4, -3.0)), Err(GeometryError::NoTargetSize));
        assert_eq!(resize_target(1000, 1, pixels(10.0, 0.0)), Ok(Size::new(10, 1)));
    }

    #[test]
    fn crops_the_largest_box_of_a_ratio() {
        assert_eq!(crop_to_ratio(4000, 3000, "1:1", Anchor::Center), Ok(Rect::new(500, 0, 3000, 3000)));
        assert_eq!(crop_to_ratio(4000, 3000, "16:9", Anchor::Top), Ok(Rect::new(0, 0, 4000, 2250)));
        assert_eq!(crop_to_ratio(4000, 3000, "16:9", Anchor::Bottom).unwrap().y, 750);
        assert_eq!(crop_to_ratio(1080, 1920, "1:1", Anchor::Left), Ok(Rect::new(0, 420, 1080, 1080)));
        assert_eq!(crop_to_ratio(1080, 1920, "1:1", Anchor::Right), Ok(Rect::new(0, 420, 1080, 1080)));
        assert_eq!(crop_to_ratio(4000, 3000, "1:1", Anchor::Right), Ok(Rect::new(1000, 0, 3000, 3000)));
        assert_eq!(crop_to_ratio(4000, 3000, "5:7", Anchor::Center), Err(GeometryError::UnknownRatio));
    }

    #[test]
    fn crop_centring_rounds_halves_up() {
        // Free x = 101 - 100 = 1; half of it, 0.5, rounds up to 1.
        assert_eq!(crop_to_ratio(101, 100, "1:1", Anchor::Center), Ok(Rect::new(1, 0, 100, 100)));
    }

    #[test]
    fn anchors_parse_like_the_ts() {
        assert_eq!(Anchor::parse("left"), Anchor::Left);
        assert_eq!(Anchor::parse("bottom"), Anchor::Bottom);
        assert_eq!(Anchor::parse("center"), Anchor::Center);
        assert_eq!(Anchor::parse("middle"), Anchor::Center);
    }

    #[test]
    fn pads_a_trim_box_inside_the_image() {
        assert_eq!(pad_within(Rect::new(7, 5, 20, 12), 3, 50, 40), Rect::new(4, 2, 26, 18));
        assert_eq!(pad_within(Rect::new(1, 1, 10, 10), 5, 12, 12), Rect::new(0, 0, 12, 12));
        assert_eq!(pad_within(Rect::new(1, 1, 10, 10), 0, 12, 12), Rect::new(1, 1, 10, 10));
    }

    #[test]
    fn swaps_sides_for_quarter_turns() {
        assert_eq!(rotated_size(400, 300, 90.0), Size::new(300, 400));
        assert_eq!(rotated_size(400, 300, 180.0), Size::new(400, 300));
        assert_eq!(rotated_size(400, 300, -90.0), Size::new(300, 400));
        assert_eq!(rotated_size(400, 300, 270.0), Size::new(300, 400));
        assert_eq!(rotated_size(400, 300, 45.0), Size::new(300, 400));
        assert_eq!(rotated_size(400, 300, -45.0), Size::new(400, 300));
        assert_eq!(rotated_size(400, 300, 30.0), Size::new(400, 300));
        assert_eq!(rotated_size(400, 300, f64::NAN), Size::new(400, 300));
        assert_eq!(quarter_turns(-450.0), Some(3));
    }

    #[test]
    fn compress_size_steps() {
        assert_eq!(max_side("hd"), 1920);
        assert_eq!(max_side("keep"), 0);
        assert_eq!(max_side("huge"), 0);
        assert_eq!(shrink_step(Size::new(1000, 10)), Size::new(850, 9));
        assert_eq!(shrink_step(Size::new(1, 1)), Size::new(1, 1));
    }
}
