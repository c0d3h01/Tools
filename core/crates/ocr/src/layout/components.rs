//! Connected components of the ink mask (8-connected), found from
//! horizontal runs with a union-find.

use crate::error::{Error, Result};

/// Most runs accepted (a page of fine noise has millions; text has far
/// fewer). Beyond this the image is refused as too noisy.
const MAX_RUNS: usize = 24 << 20;

/// A rectangle in page pixels; `x1` and `y1` are one past the last pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub x0: i32,
    /// Top edge.
    pub y0: i32,
    /// One past the right edge.
    pub x1: i32,
    /// One past the bottom edge.
    pub y1: i32,
}

impl Rect {
    /// Width.
    pub fn width(&self) -> i32 {
        self.x1 - self.x0
    }

    /// Height.
    pub fn height(&self) -> i32 {
        self.y1 - self.y0
    }

    /// Whether the rectangle covers nothing.
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// The smallest rectangle covering both (an empty one is ignored).
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
}

/// One connected blob of ink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    /// Its bounding box.
    pub bbox: Rect,
    /// Number of ink pixels.
    pub pixels: u32,
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        let p = parent[i as usize];
        parent[i as usize] = parent[p as usize];
        i = p;
    }
    i
}

/// The 8-connected components of a mask (non-zero = ink), in order of their
/// top-left-most run.
pub fn find_components(mask: &[u8], width: usize, height: usize) -> Result<Vec<Component>> {
    // Runs as (x0, x1 inclusive); row r's runs are runs[starts[r]..starts[r+1]].
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut starts = Vec::with_capacity(height + 1);
    let mut parent: Vec<u32> = Vec::new();
    for y in 0..height {
        starts.push(runs.len());
        let row = &mask[y * width..(y + 1) * width];
        let mut x = 0;
        while x < width {
            if row[x] == 0 {
                x += 1;
                continue;
            }
            let x0 = x;
            while x < width && row[x] != 0 {
                x += 1;
            }
            if runs.len() >= MAX_RUNS {
                return Err(Error::InvalidImage("it is too noisy to find text in"));
            }
            let id = runs.len() as u32;
            runs.push((x0 as u32, x as u32 - 1));
            parent.push(id);
        }
        if y > 0 {
            let (prev, cur) = (starts[y - 1]..starts[y], starts[y]..runs.len());
            let mut p = prev.start;
            for c in cur {
                let (cx0, cx1) = runs[c];
                while p < prev.end && runs[p].1 + 1 < cx0 {
                    p += 1;
                }
                let mut q = p;
                while q < prev.end && runs[q].0 <= cx1 + 1 {
                    let (a, b) = (find(&mut parent, c as u32), find(&mut parent, q as u32));
                    if a != b {
                        parent[a.max(b) as usize] = a.min(b);
                    }
                    q += 1;
                }
            }
        }
    }
    starts.push(runs.len());
    let mut index: Vec<u32> = vec![u32::MAX; runs.len()];
    let mut out: Vec<Component> = Vec::new();
    for y in 0..height {
        for (r, &(x0, x1)) in runs.iter().enumerate().take(starts[y + 1]).skip(starts[y]) {
            let root = find(&mut parent, r as u32) as usize;
            let rect = Rect {
                x0: x0 as i32,
                y0: y as i32,
                x1: x1 as i32 + 1,
                y1: y as i32 + 1,
            };
            if index[root] == u32::MAX {
                index[root] = out.len() as u32;
                out.push(Component { bbox: rect, pixels: 0 });
            }
            let c = &mut out[index[root] as usize];
            c.bbox = c.bbox.union(&rect);
            c.pixels += x1 - x0 + 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_connected_blobs() {
        #[rustfmt::skip]
        let m = [
            1, 1, 0, 0, 0, 1,
            0, 0, 1, 0, 0, 1,
            0, 0, 0, 0, 0, 0,
            1, 0, 1, 0, 1, 1,
            1, 1, 1, 0, 0, 1,
        ];
        let c = find_components(&m, 6, 5).unwrap();
        let boxes: Vec<(i32, i32, i32, i32, u32)> = c.iter().map(|c| (c.bbox.x0, c.bbox.y0, c.bbox.x1, c.bbox.y1, c.pixels)).collect();
        // The diagonal joins the first two pixels to (2, 1); the U shape is one blob.
        assert_eq!(boxes, [(0, 0, 3, 2, 3), (5, 0, 6, 2, 2), (0, 3, 3, 5, 5), (4, 3, 6, 5, 3)]);
        assert!(find_components(&[], 0, 0).unwrap().is_empty());
    }
}
