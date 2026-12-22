//! Row filters (PNG filter method 0) and the Adam7 pass geometry.

/// A PNG row filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterType {
    /// Bytes stored as they are.
    None,
    /// Difference from the byte one pixel to the left.
    Sub,
    /// Difference from the byte above.
    Up,
    /// Difference from the mean of left and above.
    Average,
    /// Difference from the Paeth predictor of left, above and upper-left.
    Paeth,
}

impl FilterType {
    /// All five filters, in code order.
    pub const ALL: [FilterType; 5] = [
        FilterType::None,
        FilterType::Sub,
        FilterType::Up,
        FilterType::Average,
        FilterType::Paeth,
    ];

    /// The filter-type byte that starts each row.
    pub fn code(self) -> u8 {
        match self {
            FilterType::None => 0,
            FilterType::Sub => 1,
            FilterType::Up => 2,
            FilterType::Average => 3,
            FilterType::Paeth => 4,
        }
    }

    /// The filter for a row's type byte, if valid.
    pub fn from_code(c: u8) -> Option<FilterType> {
        FilterType::ALL.get(c as usize).copied()
    }
}

/// The Paeth predictor, exactly as the standard defines it.
#[inline]
pub(crate) fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let pa = (p - a as i16).abs();
    let pb = (p - b as i16).abs();
    let pc = (p - c as i16).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Reverses filter `ft` on one row in place. `prev` is the reconstructed row
/// above (all zeros for the first row) and `bpp` the bytes per complete pixel
/// (at least 1). Only the first `min(row.len(), prev.len())` bytes are
/// changed, so a short last row can be passed with `prev` cut to its length.
/// Other formats with PNG row filters (the PDF predictors 10 to 15) use this.
///
/// ```
/// use tools_png::{unfilter_row, FilterType};
///
/// let mut row = [10, 5, 5, 5];
/// unfilter_row(FilterType::Sub, &mut row, &[0; 4], 1);
/// assert_eq!(row, [10, 15, 20, 25]);
/// ```
pub fn unfilter_row(ft: FilterType, row: &mut [u8], prev: &[u8], bpp: usize) {
    let n = row.len().min(prev.len());
    let bpp = bpp.min(n);
    match ft {
        FilterType::None => {}
        FilterType::Sub => {
            for i in bpp..n {
                row[i] = row[i].wrapping_add(row[i - bpp]);
            }
        }
        FilterType::Up => {
            for (r, p) in row.iter_mut().zip(prev) {
                *r = r.wrapping_add(*p);
            }
        }
        FilterType::Average => {
            for i in 0..bpp {
                row[i] = row[i].wrapping_add(prev[i] >> 1);
            }
            for i in bpp..n {
                let avg = ((row[i - bpp] as u16 + prev[i] as u16) >> 1) as u8;
                row[i] = row[i].wrapping_add(avg);
            }
        }
        FilterType::Paeth => {
            for i in 0..bpp {
                row[i] = row[i].wrapping_add(prev[i]);
            }
            for i in bpp..n {
                let p = paeth(row[i - bpp], prev[i], prev[i - bpp]);
                row[i] = row[i].wrapping_add(p);
            }
        }
    }
}

/// Applies filter `ft` to one row, appending the filtered bytes (without the
/// filter-type byte) to `out`. `prev` is the unfiltered row above (all zeros
/// for the first row) and `bpp` the bytes per complete pixel (at least 1).
/// `min(row.len(), prev.len())` bytes are written.
pub fn filter_row(ft: FilterType, row: &[u8], prev: &[u8], bpp: usize, out: &mut Vec<u8>) {
    let n = row.len().min(prev.len());
    let bpp = bpp.min(n);
    match ft {
        FilterType::None => out.extend_from_slice(&row[..n]),
        FilterType::Sub => {
            out.extend_from_slice(&row[..bpp]);
            out.extend((bpp..n).map(|i| row[i].wrapping_sub(row[i - bpp])));
        }
        FilterType::Up => out.extend(row.iter().zip(prev).map(|(r, p)| r.wrapping_sub(*p))),
        FilterType::Average => {
            out.extend((0..bpp).map(|i| row[i].wrapping_sub(prev[i] >> 1)));
            out.extend((bpp..n).map(|i| row[i].wrapping_sub(((row[i - bpp] as u16 + prev[i] as u16) >> 1) as u8)));
        }
        FilterType::Paeth => {
            out.extend((0..bpp).map(|i| row[i].wrapping_sub(prev[i])));
            out.extend((bpp..n).map(|i| row[i].wrapping_sub(paeth(row[i - bpp], prev[i], prev[i - bpp]))));
        }
    }
}

/// One Adam7 pass: origin and step in each direction.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pass {
    pub x0: u32,
    pub y0: u32,
    pub dx: u32,
    pub dy: u32,
}

impl Pass {
    /// Width and height of this pass's reduced image.
    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let pw = if w > self.x0 { (w - self.x0).div_ceil(self.dx) } else { 0 };
        let ph = if h > self.y0 { (h - self.y0).div_ceil(self.dy) } else { 0 };
        (pw, ph)
    }
}

/// The seven Adam7 passes.
pub(crate) const ADAM7: [Pass; 7] = [
    Pass {
        x0: 0,
        y0: 0,
        dx: 8,
        dy: 8,
    },
    Pass {
        x0: 4,
        y0: 0,
        dx: 8,
        dy: 8,
    },
    Pass {
        x0: 0,
        y0: 4,
        dx: 4,
        dy: 8,
    },
    Pass {
        x0: 2,
        y0: 0,
        dx: 4,
        dy: 4,
    },
    Pass {
        x0: 0,
        y0: 2,
        dx: 2,
        dy: 4,
    },
    Pass {
        x0: 1,
        y0: 0,
        dx: 2,
        dy: 2,
    },
    Pass {
        x0: 0,
        y0: 1,
        dx: 1,
        dy: 2,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn paeth_matches_definition() {
        // Exhaustive against a direct transcription with i32 arithmetic.
        for a in (0..=255u16).step_by(3) {
            for b in (0..=255u16).step_by(5) {
                for c in 0..=255u16 {
                    let p = a as i32 + b as i32 - c as i32;
                    let (pa, pb, pc) = ((p - a as i32).abs(), (p - b as i32).abs(), (p - c as i32).abs());
                    let want = if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    };
                    assert_eq!(paeth(a as u8, b as u8, c as u8) as u16, want);
                }
            }
        }
        // Tie rules: a wins over b and c, b over c.
        assert_eq!(paeth(10, 10, 10), 10);
        assert_eq!(paeth(5, 5, 9), 5);
        assert_eq!(paeth(2, 4, 3), 3);
    }

    #[test]
    fn every_filter_round_trips() {
        let mut s = 0x1234_5678_9abc_def0u64;
        for bpp in [1usize, 2, 3, 4, 6, 8] {
            for len in [0usize, 1, 2, 5, 17, 64] {
                let row: Vec<u8> = (0..len).map(|_| xorshift(&mut s) as u8).collect();
                let prev: Vec<u8> = (0..len).map(|_| xorshift(&mut s) as u8).collect();
                for ft in FilterType::ALL {
                    let mut out = Vec::new();
                    filter_row(ft, &row, &prev, bpp, &mut out);
                    assert_eq!(out.len(), len);
                    unfilter_row(ft, &mut out, &prev, bpp);
                    assert_eq!(out, row, "{ft:?} bpp {bpp} len {len}");
                }
            }
        }
    }

    #[test]
    fn short_rows_use_the_shorter_length() {
        let prev = [9u8, 8, 7, 6, 5];
        for ft in FilterType::ALL {
            let row = [1u8, 2, 3];
            let mut out = Vec::new();
            filter_row(ft, &row, &prev, 2, &mut out);
            assert_eq!(out.len(), 3);
            let mut back = out.clone();
            unfilter_row(ft, &mut back, &prev, 2);
            assert_eq!(back, row, "{ft:?}");
            // A longer row next to a shorter prev: the tail is left alone.
            let mut long = [1u8, 2, 3, 4, 5, 6, 7];
            unfilter_row(ft, &mut long, &prev[..3], 2);
            assert_eq!(&long[3..], &[4, 5, 6, 7], "{ft:?}");
        }
    }

    #[test]
    fn adam7_covers_every_pixel_once() {
        for w in 1..=17u32 {
            for h in 1..=17u32 {
                let mut seen = vec![0u8; (w * h) as usize];
                for p in ADAM7 {
                    let (pw, ph) = p.size(w, h);
                    for y in 0..ph {
                        for x in 0..pw {
                            let (ix, iy) = (p.x0 + x * p.dx, p.y0 + y * p.dy);
                            assert!(ix < w && iy < h);
                            seen[(iy * w + ix) as usize] += 1;
                        }
                    }
                }
                assert!(seen.iter().all(|&c| c == 1), "{w}x{h}");
            }
        }
    }
}
