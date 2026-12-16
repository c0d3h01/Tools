//! TrueType outlines: `loca` and `glyf`.

use crate::error::{Error, Result};
use crate::outline::{OutlineBuilder, Transform, TransformBuilder};
use crate::reader::{u16_at, u32_at, Reader};

const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POS: u8 = 0x10;
const Y_SAME_OR_POS: u8 = 0x20;

pub(crate) const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
pub(crate) const ARGS_ARE_XY_VALUES: u16 = 0x0002;
pub(crate) const WE_HAVE_A_SCALE: u16 = 0x0008;
pub(crate) const MORE_COMPONENTS: u16 = 0x0020;
pub(crate) const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
pub(crate) const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;
pub(crate) const WE_HAVE_INSTRUCTIONS: u16 = 0x0100;
pub(crate) const SCALED_COMPONENT_OFFSET: u16 = 0x0800;
pub(crate) const UNSCALED_COMPONENT_OFFSET: u16 = 0x1000;

/// Deepest composite nesting followed.
pub(crate) const MAX_DEPTH: usize = 16;
/// Largest point count collected for point-matched composites.
const MAX_POINTS: usize = 65535;

/// The `loca` and `glyf` tables together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyf<'a> {
    loca: &'a [u8],
    glyf: &'a [u8],
    long: bool,
    num_glyphs: u16,
}

/// One component of a composite glyph.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Component {
    pub flags: u16,
    pub glyph: u16,
    /// Byte offset of the glyph index inside the glyph data.
    pub glyph_pos: usize,
    pub arg1: i32,
    pub arg2: i32,
    pub transform: Transform,
}

/// Iterates the components of composite glyph data.
pub(crate) struct Components<'a> {
    r: Reader<'a>,
    done: bool,
    /// Byte offset just after the last component (where instructions start).
    pub end: usize,
    /// Whether the last component had WE_HAVE_INSTRUCTIONS.
    pub has_instructions: bool,
}

impl<'a> Components<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        let mut r = Reader::new(data, "composite glyph");
        r.skip(10)?;
        Ok(Components {
            r,
            done: false,
            end: 10,
            has_instructions: false,
        })
    }
}

impl Iterator for Components<'_> {
    type Item = Result<Component>;
    fn next(&mut self) -> Option<Result<Component>> {
        if self.done {
            return None;
        }
        let res = (|| -> Result<Component> {
            let r = &mut self.r;
            let flags = r.u16()?;
            let glyph_pos = r.pos();
            let glyph = r.u16()?;
            let (arg1, arg2) = match (flags & ARG_1_AND_2_ARE_WORDS != 0, flags & ARGS_ARE_XY_VALUES != 0) {
                (true, true) => (r.i16()? as i32, r.i16()? as i32),
                (true, false) => (r.u16()? as i32, r.u16()? as i32),
                (false, true) => (r.i8()? as i32, r.i8()? as i32),
                (false, false) => (r.u8()? as i32, r.u8()? as i32),
            };
            let mut t = Transform::IDENTITY;
            if flags & WE_HAVE_A_SCALE != 0 {
                let s = r.f2dot14()?;
                t.a = s;
                t.d = s;
            } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
                t.a = r.f2dot14()?;
                t.d = r.f2dot14()?;
            } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
                t.a = r.f2dot14()?;
                t.b = r.f2dot14()?;
                t.c = r.f2dot14()?;
                t.d = r.f2dot14()?;
            }
            Ok(Component {
                flags,
                glyph,
                glyph_pos,
                arg1,
                arg2,
                transform: t,
            })
        })();
        match res {
            Ok(c) => {
                if c.flags & MORE_COMPONENTS == 0 {
                    self.done = true;
                    self.end = self.r.pos();
                    self.has_instructions = c.flags & WE_HAVE_INSTRUCTIONS != 0;
                }
                Some(Ok(c))
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

/// Offset of a component placed by x/y values, as a reference rasterizer
/// computes it in font units.
fn component_offset(c: &Component) -> (f32, f32) {
    let (mut x, mut y) = (c.arg1 as f32, c.arg2 as f32);
    if c.flags & SCALED_COMPONENT_OFFSET != 0 && c.flags & UNSCALED_COMPONENT_OFFSET == 0 {
        let t = &c.transform;
        x *= (t.a * t.a + t.c * t.c).sqrt();
        y *= (t.d * t.d + t.b * t.b).sqrt();
    }
    (x, y)
}

/// A decoding cursor over the points of a simple glyph.
#[derive(Clone)]
struct Points<'a> {
    flags: Reader<'a>,
    xs: Reader<'a>,
    ys: Reader<'a>,
    flag: u8,
    repeat: u8,
    x: i32,
    y: i32,
}

impl<'a> Points<'a> {
    fn next_point(&mut self) -> Result<(f32, f32, bool)> {
        if self.repeat > 0 {
            self.repeat -= 1;
        } else {
            self.flag = self.flags.u8()?;
            if self.flag & REPEAT != 0 {
                self.repeat = self.flags.u8()?;
            }
        }
        let f = self.flag;
        let dx = if f & X_SHORT != 0 {
            let v = self.xs.u8()? as i32;
            if f & X_SAME_OR_POS != 0 {
                v
            } else {
                -v
            }
        } else if f & X_SAME_OR_POS != 0 {
            0
        } else {
            self.xs.i16()? as i32
        };
        let dy = if f & Y_SHORT != 0 {
            let v = self.ys.u8()? as i32;
            if f & Y_SAME_OR_POS != 0 {
                v
            } else {
                -v
            }
        } else if f & Y_SAME_OR_POS != 0 {
            0
        } else {
            self.ys.i16()? as i32
        };
        self.x = self.x.wrapping_add(dx);
        self.y = self.y.wrapping_add(dy);
        Ok((self.x as f32, self.y as f32, f & ON_CURVE != 0))
    }
}

/// A parsed simple glyph: contour ends and a point cursor.
struct Simple<'a> {
    ends: &'a [u8],
    num_contours: usize,
    num_points: usize,
    points: Points<'a>,
}

impl<'a> Simple<'a> {
    fn parse(data: &'a [u8], num_contours: usize) -> Result<Self> {
        let mut r = Reader::new(data, "simple glyph");
        r.skip(10)?;
        let ends = r.bytes(num_contours * 2)?;
        let num_points = if num_contours == 0 {
            0
        } else {
            u16_at(ends, (num_contours - 1) * 2)? as usize + 1
        };
        let ilen = r.u16()? as usize;
        r.skip(ilen)?;
        let flags_start = r.pos();
        // Pre-scan flags to find where the x and y arrays begin.
        let (mut x_len, mut y_len, mut n) = (0usize, 0usize, 0usize);
        while n < num_points {
            let f = r.u8()?;
            let count = if f & REPEAT != 0 { r.u8()? as usize + 1 } else { 1 };
            let x_size = if f & X_SHORT != 0 {
                1
            } else if f & X_SAME_OR_POS != 0 {
                0
            } else {
                2
            };
            let y_size = if f & Y_SHORT != 0 {
                1
            } else if f & Y_SAME_OR_POS != 0 {
                0
            } else {
                2
            };
            x_len += x_size * count;
            y_len += y_size * count;
            n += count;
        }
        let x_start = r.pos();
        let y_start = x_start + x_len;
        if y_start + y_len > data.len() {
            return Err(Error::Truncated("glyph coordinates"));
        }
        let points = Points {
            flags: Reader::at(data, flags_start, "glyph flags")?,
            xs: Reader::at(data, x_start, "glyph coordinates")?,
            ys: Reader::at(data, y_start, "glyph coordinates")?,
            flag: 0,
            repeat: 0,
            x: 0,
            y: 0,
        };
        Ok(Simple {
            ends,
            num_contours,
            num_points,
            points,
        })
    }

    fn end(&self, i: usize) -> Result<usize> {
        Ok(u16_at(self.ends, i * 2)? as usize)
    }
}

fn mid(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

/// Emits one contour given its first and last points and a source of all
/// its points in order. Off-curve starts follow the usual rule: start at the
/// last point if it is on-curve, else at the midpoint of first and last.
fn emit_contour(
    first: (f32, f32, bool),
    last: (f32, f32, bool),
    count: usize,
    mut next: impl FnMut() -> Result<(f32, f32, bool)>,
    b: &mut dyn OutlineBuilder,
) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let p0 = (first.0, first.1);
    let pl = (last.0, last.1);
    let mut skip_last = false;
    let (start, mut remaining, mut control) = if first.2 {
        next()?; // consume the first point
        (p0, count - 1, None)
    } else if last.2 && count > 1 {
        // Start at the last point; it is not drawn again at the end.
        next()?;
        skip_last = true;
        (pl, count - 2, Some(p0))
    } else {
        next()?;
        (mid(p0, pl), count - 1, Some(p0))
    };
    b.move_to(start.0, start.1);
    if !first.2 && count == 1 {
        b.close();
        return Ok(());
    }
    while remaining > 0 {
        remaining -= 1;
        let (x, y, on) = next()?;
        match (on, control) {
            (true, Some(c)) => {
                b.quad_to(c.0, c.1, x, y);
                control = None;
            }
            (true, None) => b.line_to(x, y),
            (false, Some(c)) => {
                let m = mid(c, (x, y));
                b.quad_to(c.0, c.1, m.0, m.1);
                control = Some((x, y));
            }
            (false, None) => control = Some((x, y)),
        }
    }
    if skip_last {
        next()?;
    }
    if let Some(c) = control {
        b.quad_to(c.0, c.1, start.0, start.1);
    }
    b.close();
    Ok(())
}

impl<'a> Glyf<'a> {
    pub fn new(loca: &'a [u8], glyf: &'a [u8], index_to_loc_format: i16, num_glyphs: u16) -> Result<Self> {
        let long = match index_to_loc_format {
            0 => false,
            1 => true,
            _ => return Err(Error::Malformed("head.indexToLocFormat is not 0 or 1")),
        };
        let need = (num_glyphs as usize + 1) * if long { 4 } else { 2 };
        if loca.len() < need {
            return Err(Error::Truncated("loca table"));
        }
        Ok(Glyf {
            loca,
            glyf,
            long,
            num_glyphs,
        })
    }

    /// The raw data of a glyph (empty for glyphs with no outline).
    pub fn glyph_data(&self, g: u16) -> Result<&'a [u8]> {
        if g >= self.num_glyphs {
            return Err(Error::GlyphOutOfRange(g));
        }
        let i = g as usize;
        let (start, end) = if self.long {
            (u32_at(self.loca, i * 4)? as usize, u32_at(self.loca, i * 4 + 4)? as usize)
        } else {
            (u16_at(self.loca, i * 2)? as usize * 2, u16_at(self.loca, i * 2 + 2)? as usize * 2)
        };
        if start == end {
            return Ok(&[]);
        }
        if end < start {
            return Err(Error::Malformed("loca offsets go backwards"));
        }
        let end = end.min(self.glyf.len());
        self.glyf.get(start..end).ok_or(Error::Truncated("glyf table"))
    }

    /// The bounding box stored in the glyph header.
    pub fn header_bbox(&self, g: u16) -> Result<Option<[i16; 4]>> {
        let d = self.glyph_data(g)?;
        if d.is_empty() {
            return Ok(None);
        }
        let mut r = Reader::new(d, "glyph header");
        r.skip(2)?;
        Ok(Some([r.i16()?, r.i16()?, r.i16()?, r.i16()?]))
    }

    /// Draws a glyph into `b`.
    pub fn outline(&self, g: u16, b: &mut dyn OutlineBuilder) -> Result<()> {
        let mut stack = [0u16; MAX_DEPTH];
        self.outline_rec(g, b, &mut stack, 0)
    }

    fn outline_rec(&self, g: u16, b: &mut dyn OutlineBuilder, stack: &mut [u16; MAX_DEPTH], depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(Error::Limit("composite glyphs nest too deeply"));
        }
        if stack[..depth].contains(&g) {
            return Err(Error::Malformed("a composite glyph contains itself"));
        }
        stack[depth] = g;
        let data = self.glyph_data(g)?;
        if data.is_empty() {
            return Ok(());
        }
        let nc = u16_at(data, 0)? as i16;
        if nc >= 0 {
            return draw_simple(data, nc as usize, b);
        }
        // Point matching needs the points, so such glyphs are collected first.
        let mut needs_points = false;
        for c in Components::new(data)? {
            if c?.flags & ARGS_ARE_XY_VALUES == 0 {
                needs_points = true;
            }
        }
        if needs_points {
            let mut pts = Vec::new();
            let mut ends = Vec::new();
            self.collect_rec(g, &mut pts, &mut ends, stack, depth)?;
            let mut start = 0usize;
            for &end in &ends {
                let Some(contour) = pts.get(start..end) else {
                    break;
                };
                if let (Some(&f), Some(&l)) = (contour.first(), contour.last()) {
                    let mut it = contour.iter();
                    emit_contour(
                        f,
                        l,
                        contour.len(),
                        || it.next().copied().ok_or(Error::Truncated("glyph points")),
                        b,
                    )?;
                }
                start = end;
            }
            return Ok(());
        }
        for c in Components::new(data)? {
            let c = c?;
            let (dx, dy) = component_offset(&c);
            let mut t = c.transform;
            t.e = dx;
            t.f = dy;
            if t.is_identity() {
                self.outline_rec(c.glyph, b, stack, depth + 1)?;
            } else {
                let mut tb = TransformBuilder { inner: b, t };
                self.outline_rec(c.glyph, &mut tb, stack, depth + 1)?;
            }
        }
        Ok(())
    }

    /// Collects the points of a glyph (with transforms applied) and the end
    /// index (exclusive) of each contour.
    fn collect_rec(
        &self,
        g: u16,
        pts: &mut Vec<(f32, f32, bool)>,
        ends: &mut Vec<usize>,
        stack: &mut [u16; MAX_DEPTH],
        depth: usize,
    ) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(Error::Limit("composite glyphs nest too deeply"));
        }
        if stack[..depth].contains(&g) {
            return Err(Error::Malformed("a composite glyph contains itself"));
        }
        stack[depth] = g;
        let data = self.glyph_data(g)?;
        if data.is_empty() {
            return Ok(());
        }
        let nc = u16_at(data, 0)? as i16;
        if nc >= 0 {
            let mut s = Simple::parse(data, nc as usize)?;
            if pts.len() + s.num_points > MAX_POINTS {
                return Err(Error::Limit("too many points in a composite glyph"));
            }
            let base = pts.len();
            for _ in 0..s.num_points {
                pts.push(s.points.next_point()?);
            }
            for i in 0..s.num_contours {
                let e = s.end(i)? + 1;
                ends.push(base + e.min(s.num_points));
            }
            return Ok(());
        }
        for c in Components::new(data)? {
            let c = c?;
            let mut child = Vec::new();
            let mut child_ends = Vec::new();
            self.collect_rec(c.glyph, &mut child, &mut child_ends, stack, depth + 1)?;
            let t = c.transform;
            for p in child.iter_mut() {
                let (x, y) = t.apply(p.0, p.1);
                p.0 = x;
                p.1 = y;
            }
            let (dx, dy) = if c.flags & ARGS_ARE_XY_VALUES != 0 {
                component_offset(&c)
            } else {
                let parent = pts
                    .get(c.arg1 as usize)
                    .ok_or(Error::Malformed("a component matches a point that does not exist"))?;
                let own = child
                    .get(c.arg2 as usize)
                    .ok_or(Error::Malformed("a component matches a point that does not exist"))?;
                (parent.0 - own.0, parent.1 - own.1)
            };
            if pts.len() + child.len() > MAX_POINTS {
                return Err(Error::Limit("too many points in a composite glyph"));
            }
            let base = pts.len();
            pts.extend(child.into_iter().map(|(x, y, on)| (x + dx, y + dy, on)));
            ends.extend(child_ends.into_iter().map(|e| e + base));
        }
        Ok(())
    }
}

fn draw_simple(data: &[u8], num_contours: usize, b: &mut dyn OutlineBuilder) -> Result<()> {
    let s = Simple::parse(data, num_contours)?;
    let mut cursor = s.points.clone();
    let mut start = 0usize;
    for i in 0..s.num_contours {
        let end = s.end(i)?;
        if end < start || end >= s.num_points {
            return Err(Error::Malformed("glyph contour ends are out of order"));
        }
        let count = end - start + 1;
        // Look ahead to the last point of this contour without allocating.
        let mut look = cursor.clone();
        let first = look.next_point()?;
        let mut last = first;
        for _ in 1..count {
            last = look.next_point()?;
        }
        emit_contour(first, last, count, || cursor.next_point(), b)?;
        start = end + 1;
    }
    Ok(())
}

/// Removes hinting instructions from glyph data, returning new data.
pub(crate) fn strip_instructions(data: &[u8]) -> Result<Vec<u8>> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let nc = u16_at(data, 0)? as i16;
    if nc >= 0 {
        let ends_end = 10 + nc as usize * 2;
        let ilen = u16_at(data, ends_end)? as usize;
        let rest = ends_end + 2 + ilen;
        if rest > data.len() {
            return Err(Error::Truncated("glyph instructions"));
        }
        let mut out = Vec::with_capacity(data.len() - ilen);
        out.extend_from_slice(&data[..ends_end]);
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&data[rest..]);
        Ok(out)
    } else {
        let mut comps = Components::new(data)?;
        let mut flag_positions = Vec::new();
        for c in comps.by_ref() {
            let c = c?;
            flag_positions.push(c.glyph_pos - 2);
        }
        let mut out = data.get(..comps.end).ok_or(Error::Truncated("composite glyph"))?.to_vec();
        for p in flag_positions {
            let f = u16_at(&out, p)? & !WE_HAVE_INSTRUCTIONS;
            out[p..p + 2].copy_from_slice(&f.to_be_bytes());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{Outline, PathCommand};

    /// Builds a simple glyph from contours of (x, y, on) points, using long
    /// coordinates throughout.
    pub(crate) fn simple_glyph(contours: &[&[(i16, i16, bool)]]) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&(contours.len() as i16).to_be_bytes());
        d.extend_from_slice(&[0; 8]);
        let mut n = 0u16;
        for c in contours {
            n += c.len() as u16;
            d.extend_from_slice(&(n - 1).to_be_bytes());
        }
        d.extend_from_slice(&[0, 1, 0xB0]); // one instruction byte
        let all: Vec<_> = contours.iter().flat_map(|c| c.iter().copied()).collect();
        for p in &all {
            d.push(if p.2 { ON_CURVE } else { 0 });
        }
        let (mut px, mut py) = (0i16, 0i16);
        for p in &all {
            d.extend_from_slice(&(p.0 - px).to_be_bytes());
            px = p.0;
        }
        for p in &all {
            d.extend_from_slice(&(p.1 - py).to_be_bytes());
            py = p.1;
        }
        d
    }

    fn font_of(glyphs: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>) {
        let mut loca = Vec::new();
        let mut glyf = Vec::new();
        for g in glyphs {
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            glyf.extend_from_slice(g);
        }
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        (loca, glyf)
    }

    #[test]
    fn simple_contours() {
        let tri = simple_glyph(&[&[(0, 0, true), (100, 0, true), (50, 100, false)]]);
        let (loca, glyf) = font_of(&[Vec::new(), tri]);
        let g = Glyf::new(&loca, &glyf, 1, 2).unwrap();
        let mut o = Outline::new();
        g.outline(1, &mut o).unwrap();
        assert_eq!(
            o.commands,
            vec![
                PathCommand::MoveTo(0.0, 0.0),
                PathCommand::LineTo(100.0, 0.0),
                PathCommand::QuadTo(50.0, 100.0, 0.0, 0.0),
                PathCommand::Close
            ]
        );
        let mut o = Outline::new();
        g.outline(0, &mut o).unwrap();
        assert!(o.is_empty());
        assert!(g.outline(2, &mut o).is_err());
    }

    #[test]
    fn all_off_curve_circle() {
        let c = simple_glyph(&[&[(0, 100, false), (100, 0, false), (0, -100, false), (-100, 0, false)]]);
        let (loca, glyf) = font_of(&[c]);
        let g = Glyf::new(&loca, &glyf, 1, 1).unwrap();
        let mut o = Outline::new();
        g.outline(0, &mut o).unwrap();
        assert_eq!(o.commands[0], PathCommand::MoveTo(-50.0, 50.0));
        assert_eq!(o.commands.len(), 6);
        assert_eq!(o.commands[4], PathCommand::QuadTo(-100.0, 0.0, -50.0, 50.0));
        // Off-curve first point, on-curve last: starts at the last point.
        let c = simple_glyph(&[&[(50, 100, false), (100, 0, true), (0, 0, true)]]);
        let (loca, glyf) = font_of(&[c]);
        let g = Glyf::new(&loca, &glyf, 1, 1).unwrap();
        let mut o = Outline::new();
        g.outline(0, &mut o).unwrap();
        assert_eq!(
            o.commands,
            vec![
                PathCommand::MoveTo(0.0, 0.0),
                PathCommand::QuadTo(50.0, 100.0, 100.0, 0.0),
                PathCommand::Close
            ]
        );
    }

    fn composite(parts: &[(u16, u16, &[u8])]) -> Vec<u8> {
        let mut d = vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0];
        for (i, (flags, glyph, args)) in parts.iter().enumerate() {
            let more = if i + 1 < parts.len() { MORE_COMPONENTS } else { 0 };
            d.extend_from_slice(&(flags | more).to_be_bytes());
            d.extend_from_slice(&glyph.to_be_bytes());
            d.extend_from_slice(args);
        }
        d
    }

    #[test]
    fn composites_transform_and_match_points() {
        let sq = simple_glyph(&[&[(0, 0, true), (10, 0, true), (10, 10, true), (0, 10, true)]]);
        // Component 1: offset (100, 50) words, scale 1.5.
        let c1 = composite(&[(
            ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES | WE_HAVE_A_SCALE,
            0,
            &[0, 100, 0, 50, 0x60, 0],
        )]);
        // Two-by-two rotation by 90 degrees, byte offsets.
        let c2 = composite(&[(
            ARGS_ARE_XY_VALUES | WE_HAVE_A_TWO_BY_TWO,
            0,
            &[5, 0xfb, 0, 0, 0x40, 0, 0xC0, 0, 0, 0],
        )]);
        // Point matching: square, then a square whose point 0 lands on point 2.
        let c3 = composite(&[(ARGS_ARE_XY_VALUES, 0, &[0, 0]), (0, 0, &[2, 0])]);
        // Cycle and self reference.
        let c4 = composite(&[(ARGS_ARE_XY_VALUES, 5, &[0, 0])]);
        let c5 = composite(&[(ARGS_ARE_XY_VALUES, 4, &[0, 0])]);
        let (loca, glyf) = font_of(&[sq, c1, c2, c3, c4, c5]);
        let g = Glyf::new(&loca, &glyf, 1, 6).unwrap();
        let mut o = Outline::new();
        g.outline(1, &mut o).unwrap();
        assert_eq!(o.commands[0], PathCommand::MoveTo(100.0, 50.0));
        assert_eq!(o.commands[2], PathCommand::LineTo(115.0, 65.0));
        let mut o = Outline::new();
        g.outline(2, &mut o).unwrap();
        assert_eq!(o.commands[1], PathCommand::LineTo(5.0, 5.0));
        let mut o = Outline::new();
        g.outline(3, &mut o).unwrap();
        assert_eq!(o.commands[5], PathCommand::MoveTo(10.0, 10.0));
        assert_eq!(o.commands.len(), 10);
        let mut o = Outline::new();
        assert!(g.outline(4, &mut o).is_err());
        assert!(g.outline(5, &mut o).is_err());
    }

    #[test]
    fn strip() {
        let sq = simple_glyph(&[&[(0, 0, true), (10, 0, true), (10, 10, true)]]);
        let s = strip_instructions(&sq).unwrap();
        assert_eq!(s.len(), sq.len() - 1);
        let (loca, glyf) = font_of(&[sq.clone(), s]);
        let g = Glyf::new(&loca, &glyf, 1, 2).unwrap();
        let (mut a, mut b) = (Outline::new(), Outline::new());
        g.outline(0, &mut a).unwrap();
        g.outline(1, &mut b).unwrap();
        assert_eq!(a, b);
        let mut c = composite(&[(ARGS_ARE_XY_VALUES | WE_HAVE_INSTRUCTIONS, 0, &[0, 0])]);
        c.extend_from_slice(&[0, 1, 0xB0]);
        let s = strip_instructions(&c).unwrap();
        assert_eq!(s.len(), c.len() - 3);
        assert_eq!(u16_at(&s, 10).unwrap() & WE_HAVE_INSTRUCTIONS, 0);
    }

    #[test]
    fn truncated_glyphs_fail() {
        let sq = simple_glyph(&[&[(0, 0, true), (10, 0, true), (10, 10, true)]]);
        for cut in 1..sq.len() {
            let (loca, glyf) = font_of(&[sq[..cut].to_vec()]);
            let g = Glyf::new(&loca, &glyf, 1, 1).unwrap();
            let mut o = Outline::new();
            assert!(g.outline(0, &mut o).is_err(), "cut {cut}");
        }
        assert!(Glyf::new(&[0; 3], &[], 0, 1).is_err());
        assert!(Glyf::new(&[0; 8], &[], 2, 1).is_err());
    }
}
