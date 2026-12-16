//! Glyph outlines: the builder trait, a recorded outline and bounding boxes.

/// Receives a glyph outline as path commands in font units (y up).
///
/// A rasterizer implements this to draw a glyph without the font crate
/// allocating anything for simple TrueType glyphs, CFF glyphs and composite
/// glyphs placed by offset.
pub trait OutlineBuilder {
    /// Starts a new contour at `(x, y)`.
    fn move_to(&mut self, x: f32, y: f32);
    /// Draws a straight line to `(x, y)`.
    fn line_to(&mut self, x: f32, y: f32);
    /// Draws a quadratic Bézier curve with control point `(x1, y1)`.
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32);
    /// Draws a cubic Bézier curve with control points `(x1, y1)` and `(x2, y2)`.
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32);
    /// Closes the current contour back to its start point.
    fn close(&mut self);
}

/// One path command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCommand {
    /// Start a contour.
    MoveTo(f32, f32),
    /// Straight line.
    LineTo(f32, f32),
    /// Quadratic curve: control point, end point.
    QuadTo(f32, f32, f32, f32),
    /// Cubic curve: two control points, end point.
    CurveTo(f32, f32, f32, f32, f32, f32),
    /// Close the contour.
    Close,
}

/// An axis-aligned rectangle in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x_min: f32,
    /// Bottom edge.
    pub y_min: f32,
    /// Right edge.
    pub x_max: f32,
    /// Top edge.
    pub y_max: f32,
}

impl Rect {
    /// The rectangle that also covers `(x, y)`.
    fn include(&mut self, x: f32, y: f32) {
        self.x_min = self.x_min.min(x);
        self.y_min = self.y_min.min(y);
        self.x_max = self.x_max.max(x);
        self.y_max = self.y_max.max(y);
    }

    /// Width of the rectangle.
    pub fn width(&self) -> f32 {
        self.x_max - self.x_min
    }

    /// Height of the rectangle.
    pub fn height(&self) -> f32 {
        self.y_max - self.y_min
    }
}

/// A recorded outline: the list of path commands of a glyph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// The commands in drawing order.
    pub commands: Vec<PathCommand>,
}

impl Outline {
    /// An empty outline.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the outline has no commands.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// The control box: the bounds of every point, on-curve and control.
    pub fn control_box(&self) -> Option<Rect> {
        let mut b = BoundsBuilder::default();
        self.replay(&mut b);
        b.rect()
    }

    /// The exact bounds of the curves (curve extremes, not control points).
    pub fn bounds(&self) -> Option<Rect> {
        let mut r: Option<Rect> = None;
        let mut add = |x: f32, y: f32| match r.as_mut() {
            Some(r) => r.include(x, y),
            None => {
                r = Some(Rect {
                    x_min: x,
                    y_min: y,
                    x_max: x,
                    y_max: y,
                })
            }
        };
        let (mut cx, mut cy) = (0.0f32, 0.0f32);
        for c in &self.commands {
            match *c {
                PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => {
                    add(x, y);
                    cx = x;
                    cy = y;
                }
                PathCommand::QuadTo(x1, y1, x, y) => {
                    add(x, y);
                    for (p0, p1, p2) in [(cx, x1, x), (cy, y1, y)] {
                        let d = p0 - 2.0 * p1 + p2;
                        if d != 0.0 {
                            let t = (p0 - p1) / d;
                            if t > 0.0 && t < 1.0 {
                                let (px, py) = quad_point(cx, cy, x1, y1, x, y, t);
                                add(px, py);
                            }
                        }
                    }
                    cx = x;
                    cy = y;
                }
                PathCommand::CurveTo(x1, y1, x2, y2, x, y) => {
                    add(x, y);
                    for (p0, p1, p2, p3) in [(cx, x1, x2, x), (cy, y1, y2, y)] {
                        for t in cubic_extrema(p0, p1, p2, p3).into_iter().flatten() {
                            let (px, py) = cubic_point(cx, cy, x1, y1, x2, y2, x, y, t);
                            add(px, py);
                        }
                    }
                    cx = x;
                    cy = y;
                }
                PathCommand::Close => {}
            }
        }
        r
    }

    /// Sends the commands to another builder.
    pub fn replay(&self, b: &mut impl OutlineBuilder) {
        for c in &self.commands {
            match *c {
                PathCommand::MoveTo(x, y) => b.move_to(x, y),
                PathCommand::LineTo(x, y) => b.line_to(x, y),
                PathCommand::QuadTo(a, c2, x, y) => b.quad_to(a, c2, x, y),
                PathCommand::CurveTo(a, c2, d, e, x, y) => b.curve_to(a, c2, d, e, x, y),
                PathCommand::Close => b.close(),
            }
        }
    }
}

fn quad_point(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> (f32, f32) {
    let mt = 1.0 - t;
    (
        mt * mt * x0 + 2.0 * mt * t * x1 + t * t * x2,
        mt * mt * y0 + 2.0 * mt * t * y1 + t * t * y2,
    )
}

#[allow(clippy::too_many_arguments)]
fn cubic_point(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, t: f32) -> (f32, f32) {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let b = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    (a * x0 + b * x1 + c * x2 + d * x3, a * y0 + b * y1 + c * y2 + d * y3)
}

/// Parameters in (0, 1) where a cubic's derivative is zero.
fn cubic_extrema(p0: f32, p1: f32, p2: f32, p3: f32) -> [Option<f32>; 2] {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let inside = |t: f32| if t > 0.0 && t < 1.0 { Some(t) } else { None };
    if a.abs() < 1e-6 {
        if b.abs() < 1e-6 {
            return [None, None];
        }
        return [inside(-c / b), None];
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return [None, None];
    }
    let s = disc.sqrt();
    [inside((-b + s) / (2.0 * a)), inside((-b - s) / (2.0 * a))]
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(PathCommand::MoveTo(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(PathCommand::LineTo(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.commands.push(PathCommand::QuadTo(x1, y1, x, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.commands.push(PathCommand::CurveTo(x1, y1, x2, y2, x, y));
    }
    fn close(&mut self) {
        self.commands.push(PathCommand::Close);
    }
}

/// A builder that only tracks the control box of what it is given.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BoundsBuilder {
    rect: Option<Rect>,
}

impl BoundsBuilder {
    fn add(&mut self, x: f32, y: f32) {
        match self.rect.as_mut() {
            Some(r) => r.include(x, y),
            None => {
                self.rect = Some(Rect {
                    x_min: x,
                    y_min: y,
                    x_max: x,
                    y_max: y,
                })
            }
        }
    }

    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }
}

impl OutlineBuilder for BoundsBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add(x1, y1);
        self.add(x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add(x1, y1);
        self.add(x2, y2);
        self.add(x, y);
    }
    fn close(&mut self) {}
}

/// Forwards to another builder while tracking the control box.
pub(crate) struct Tee<'b, B: OutlineBuilder + ?Sized> {
    pub inner: &'b mut B,
    pub bounds: BoundsBuilder,
}

impl<B: OutlineBuilder + ?Sized> OutlineBuilder for Tee<'_, B> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.bounds.move_to(x, y);
        self.inner.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.bounds.line_to(x, y);
        self.inner.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.bounds.quad_to(x1, y1, x, y);
        self.inner.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.bounds.curve_to(x1, y1, x2, y2, x, y);
        self.inner.curve_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

/// An affine transform `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Transform {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    /// `self` followed by `outer`.
    #[cfg(test)]
    pub fn then(&self, outer: &Transform) -> Transform {
        Transform {
            a: outer.a * self.a + outer.c * self.b,
            b: outer.b * self.a + outer.d * self.b,
            c: outer.a * self.c + outer.c * self.d,
            d: outer.b * self.c + outer.d * self.d,
            e: outer.a * self.e + outer.c * self.f + outer.e,
            f: outer.b * self.e + outer.d * self.f + outer.f,
        }
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }
}

/// Applies a transform to everything passed through.
pub(crate) struct TransformBuilder<'b, B: OutlineBuilder + ?Sized> {
    pub inner: &'b mut B,
    pub t: Transform,
}

impl<B: OutlineBuilder + ?Sized> OutlineBuilder for TransformBuilder<'_, B> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.t.apply(x, y);
        self.inner.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.t.apply(x, y);
        self.inner.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.t.apply(x1, y1);
        let (x, y) = self.t.apply(x, y);
        self.inner.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.t.apply(x1, y1);
        let (x2, y2) = self.t.apply(x2, y2);
        let (x, y) = self.t.apply(x, y);
        self.inner.curve_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_of_curves() {
        let mut o = Outline::new();
        o.move_to(0.0, 0.0);
        o.quad_to(50.0, 100.0, 100.0, 0.0);
        o.curve_to(100.0, -40.0, 0.0, -40.0, 0.0, 0.0);
        o.close();
        let cb = o.control_box().unwrap();
        assert_eq!((cb.y_min, cb.y_max), (-40.0, 100.0));
        let b = o.bounds().unwrap();
        assert!((b.y_max - 50.0).abs() < 1e-3);
        assert!((b.y_min + 30.0).abs() < 1e-3);
        assert_eq!(b.width(), 100.0);
        assert!(Outline::new().control_box().is_none());
    }

    #[test]
    fn transforms_compose() {
        let s = Transform {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 3.0,
            e: 1.0,
            f: 1.0,
        };
        let t = Transform {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 10.0,
            f: 20.0,
        };
        let st = s.then(&t);
        assert_eq!(st.apply(1.0, 1.0), t.apply(s.apply(1.0, 1.0).0, s.apply(1.0, 1.0).1));
        let mut o = Outline::new();
        let mut tb = TransformBuilder { inner: &mut o, t: s };
        tb.move_to(1.0, 1.0);
        tb.curve_to(0.0, 0.0, 0.0, 0.0, 1.0, 0.0);
        assert_eq!(o.commands[0], PathCommand::MoveTo(3.0, 4.0));
        assert!(Transform::IDENTITY.is_identity());
    }
}
