//! The geometry behind the interactive editors: which area or handle a point
//! is on, and where an area ends up when it is moved, sized or drawn.
//!
//! ```
//! use tools_editor::{Handle, Stage};
//!
//! let stage = Stage::new(400.0, 300.0).unwrap();
//! let area = stage.start(Some(1.0));
//! assert_eq!((area.x, area.width, area.height), (50.0, 300.0, 300.0));
//! let moved = stage.drag(area, Handle::Move, 500.0, 0.0, Some(1.0), 1.0);
//! assert_eq!(moved.x, 100.0);
//! ```

/// A rectangle on the stage, measured from its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    /// Distance from the left edge.
    pub x: f64,
    /// Distance from the top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// The part of an area that a drag holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// The inside: the whole area moves.
    Move,
    /// The top edge.
    North,
    /// The top-right corner.
    NorthEast,
    /// The right edge.
    East,
    /// The bottom-right corner.
    SouthEast,
    /// The bottom edge.
    South,
    /// The bottom-left corner.
    SouthWest,
    /// The left edge.
    West,
    /// The top-left corner.
    NorthWest,
}

impl Handle {
    const ALL: [(Self, &'static str); 9] = [
        (Self::Move, "move"),
        (Self::North, "n"),
        (Self::NorthEast, "ne"),
        (Self::East, "e"),
        (Self::SouthEast, "se"),
        (Self::South, "s"),
        (Self::SouthWest, "sw"),
        (Self::West, "w"),
        (Self::NorthWest, "nw"),
    ];

    /// The name the page uses: "move", or a compass point such as "se".
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(h, _)| *h == self).map_or("move", |(_, n)| n)
    }

    /// Reads a name written by [`Handle::name`].
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(h, _)| *h)
    }

    /// Which way the handle faces: -1, 0 or 1 across and down.
    fn direction(self) -> (f64, f64) {
        match self {
            Self::Move => (0.0, 0.0),
            Self::North => (0.0, -1.0),
            Self::NorthEast => (1.0, -1.0),
            Self::East => (1.0, 0.0),
            Self::SouthEast => (1.0, 1.0),
            Self::South => (0.0, 1.0),
            Self::SouthWest => (-1.0, 1.0),
            Self::West => (-1.0, 0.0),
            Self::NorthWest => (-1.0, -1.0),
        }
    }

    fn facing(dx: i8, dy: i8) -> Self {
        match (dx, dy) {
            (0, -1) => Self::North,
            (1, -1) => Self::NorthEast,
            (1, 0) => Self::East,
            (1, 1) => Self::SouthEast,
            (0, 1) => Self::South,
            (-1, 1) => Self::SouthWest,
            (-1, 0) => Self::West,
            (-1, -1) => Self::NorthWest,
            _ => Self::Move,
        }
    }
}

/// The picture or page that areas are placed on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    width: f64,
    height: f64,
}

/// How much of the stage a free area covers at the start.
const START: f64 = 0.8;

fn finite(n: f64) -> f64 {
    if n.is_finite() {
        n
    } else {
        0.0
    }
}

/// `clamp` that never panics: `high` wins when the bounds cross.
fn within(n: f64, low: f64, high: f64) -> f64 {
    finite(n).max(low).min(high)
}

fn lock(ratio: Option<f64>) -> Option<f64> {
    ratio.filter(|r| r.is_finite() && *r > 0.0)
}

/// Places a side of length `size` so that it grows from `anchor` in `direction`.
/// With no direction the side is centred on `anchor`.
fn from_anchor(anchor: f64, direction: f64, size: f64) -> f64 {
    anchor + size * (direction - 1.0) / 2.0
}

impl Stage {
    /// A stage of the given size, or `None` when a side isn't above zero.
    pub fn new(width: f64, height: f64) -> Option<Self> {
        let good = |n: f64| n.is_finite() && n > 0.0;
        (good(width) && good(height)).then_some(Self { width, height })
    }

    /// Width divided by height.
    pub fn ratio(&self) -> f64 {
        self.width / self.height
    }

    /// The largest centred area of a locked shape, or most of the stage when free.
    pub fn start(&self, ratio: Option<f64>) -> Area {
        let (width, height) = match lock(ratio) {
            Some(r) => self.largest(r, self.width, self.height),
            None => (self.width * START, self.height * START),
        };
        Area {
            x: (self.width - width) / 2.0,
            y: (self.height - height) / 2.0,
            width,
            height,
        }
    }

    /// The largest size of shape `r` inside `width` by `height`.
    fn largest(&self, r: f64, width: f64, height: f64) -> (f64, f64) {
        let w = width.min(height * r);
        (w, (w / r).min(height))
    }

    /// Pulls an area inside the stage, shrinking it only when it is too big.
    pub fn contain(&self, area: Area) -> Area {
        let width = within(area.width, 0.0, self.width);
        let height = within(area.height, 0.0, self.height);
        Area {
            x: within(area.x, 0.0, self.width - width),
            y: within(area.y, 0.0, self.height - height),
            width,
            height,
        }
    }

    /// The area and handle at a point. `reach` is how far from an edge still
    /// counts as on it. Later areas lie on top of earlier ones.
    pub fn hit(&self, areas: &[Area], x: f64, y: f64, reach: f64) -> Option<(usize, Handle)> {
        let reach = finite(reach).max(0.0);
        areas
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, a)| Self::handle_at(*a, finite(x), finite(y), reach).map(|h| (i, h)))
    }

    fn handle_at(a: Area, x: f64, y: f64, reach: f64) -> Option<Handle> {
        // -1 near the low edge, 1 near the high edge, 0 between, None outside.
        let side = |at: f64, low: f64, size: f64| -> Option<i8> {
            let high = low + size;
            if at < low - reach || at > high + reach {
                return None;
            }
            // A small area keeps its inside for moving.
            let inner = if size < reach * 3.0 { 0.0 } else { reach };
            Some(if at < low + inner {
                -1
            } else if at > high - inner {
                1
            } else {
                0
            })
        };
        Some(Handle::facing(side(x, a.x, a.width)?, side(y, a.y, a.height)?))
    }

    /// Where `area` ends up after `handle` was dragged by (`dx`, `dy`). `area`
    /// is as it was when the drag began. No side gets shorter than `min`,
    /// unless the stage itself is shorter.
    pub fn drag(&self, area: Area, handle: Handle, dx: f64, dy: f64, ratio: Option<f64>, min: f64) -> Area {
        let a = self.contain(area);
        let (dx, dy) = (finite(dx), finite(dy));
        if handle == Handle::Move {
            return self.contain(Area {
                x: a.x + dx,
                y: a.y + dy,
                ..a
            });
        }
        let (sx, sy) = handle.direction();
        // The point that stays still: the opposite corner, or the middle of the opposite edge.
        let anchor = (a.x + a.width * (1.0 - sx) / 2.0, a.y + a.height * (1.0 - sy) / 2.0);
        let want = (a.width + dx * sx, a.height + dy * sy);
        self.grow(anchor, (sx, sy), want, (a.width, a.height), lock(ratio), finite(min).max(0.0))
    }

    /// A new area between two points, whichever way it was drawn.
    pub fn draw(&self, x0: f64, y0: f64, x1: f64, y1: f64, ratio: Option<f64>) -> Area {
        let anchor = (within(x0, 0.0, self.width), within(y0, 0.0, self.height));
        let to = (within(x1, 0.0, self.width), within(y1, 0.0, self.height));
        let sign = |d: f64| if d < 0.0 { -1.0 } else { 1.0 };
        let direction = (sign(to.0 - anchor.0), sign(to.1 - anchor.1));
        let want = ((to.0 - anchor.0).abs(), (to.1 - anchor.1).abs());
        self.grow(anchor, direction, want, want, lock(ratio), 0.0)
    }

    /// Sizes an area away from `anchor`. `was` is the size to keep along an
    /// axis the drag doesn't change.
    fn grow(&self, anchor: (f64, f64), (sx, sy): (f64, f64), want: (f64, f64), was: (f64, f64), ratio: Option<f64>, min: f64) -> Area {
        let room = |at: f64, direction: f64, size: f64| {
            if direction > 0.0 {
                size - at
            } else if direction < 0.0 {
                at
            } else {
                2.0 * at.min(size - at)
            }
        };
        let room = (room(anchor.0, sx, self.width), room(anchor.1, sy, self.height));
        let (width, height) = match ratio {
            Some(r) => {
                let wanted = if sy == 0.0 {
                    want.0
                } else if sx == 0.0 {
                    want.1 * r
                } else {
                    want.0.max(want.1 * r)
                };
                let (largest, _) = self.largest(r, room.0, room.1);
                let w = within(wanted, min.max(min * r), largest);
                (w, w / r)
            }
            None => (
                if sx == 0.0 { was.0 } else { within(want.0, min, room.0) },
                if sy == 0.0 { was.1 } else { within(want.1, min, room.1) },
            ),
        };
        self.contain(Area {
            x: from_anchor(anchor.0, sx, width),
            y: from_anchor(anchor.1, sy, height),
            width,
            height,
        })
    }

    /// Refits an area to a newly locked shape: about the same middle and the
    /// same amount of picture, inside the stage. A free shape changes nothing.
    pub fn reshape(&self, area: Area, ratio: Option<f64>) -> Area {
        let a = self.contain(area);
        let Some(r) = lock(ratio) else { return a };
        let (largest, _) = self.largest(r, self.width, self.height);
        let width = (a.width * a.height * r).sqrt().min(largest);
        let height = width / r;
        self.contain(Area {
            x: a.x + (a.width - width) / 2.0,
            y: a.y + (a.height - height) / 2.0,
            width,
            height,
        })
    }

    /// The area in whole pixels, as x, y, width and height. Never empty.
    pub fn pixels(&self, area: Area) -> (u32, u32, u32, u32) {
        let a = self.contain(area);
        let axis = |low: f64, size: f64, stage: f64| {
            let last = stage.floor().max(1.0);
            let from = low.round().min(last - 1.0);
            let to = (low + size).round().min(last).max(from + 1.0);
            (from as u32, (to - from) as u32)
        };
        let (x, width) = axis(a.x, a.width, self.width);
        let (y, height) = axis(a.y, a.height, self.height);
        (x, y, width, height)
    }
}
