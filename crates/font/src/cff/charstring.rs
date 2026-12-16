//! Type 2 charstring interpreter (Adobe TN 5177).

use super::index::Index;
use super::Cff;
use crate::error::{Error, Result};
use crate::outline::OutlineBuilder;

/// Operand stack size. Type 2 allows 48 entries; a larger stack costs
/// nothing and accepts fonts that slightly exceed the limit.
const MAX_STACK: usize = 513;
/// Subroutine nesting limit from the Type 2 specification.
const MAX_CALL_DEPTH: usize = 10;
/// Operators executed per glyph before giving up.
const MAX_OPS: u32 = 1_000_000;
/// Largest charstring produced when inlining subroutines.
const MAX_FLAT_LEN: usize = 1 << 20;

/// Which subroutines a glyph used.
pub(crate) struct SubrUsage<'u> {
    pub global: &'u mut [bool],
    pub local: &'u mut [bool],
}

/// Accent composition requested by `endchar` with four arguments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seac {
    pub adx: f64,
    pub ady: f64,
    pub base: u8,
    pub accent: u8,
}

/// What a charstring run produced besides the path.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Outcome {
    /// The width operand, if the charstring had one (not yet added to
    /// nominalWidthX).
    pub width: Option<f64>,
    pub seac: Option<Seac>,
}

/// Options for a run.
pub(crate) struct Run<'r, 'u> {
    pub builder: &'r mut dyn OutlineBuilder,
    pub usage: Option<SubrUsage<'u>>,
    /// When set, the charstring is re-emitted here with every subroutine
    /// call inlined.
    pub flatten: Option<&'r mut Vec<u8>>,
    /// Offset added to every point (used for accents).
    pub dx: f64,
    pub dy: f64,
}

fn bias(n: usize) -> i64 {
    if n < 1240 {
        107
    } else if n < 33900 {
        1131
    } else {
        32768
    }
}

struct State<'r, 'u, 'a> {
    run: Run<'r, 'u>,
    gsubrs: Index<'a>,
    lsubrs: Index<'a>,
    stack: [f64; MAX_STACK],
    sp: usize,
    x: f64,
    y: f64,
    nstems: usize,
    seen_width: bool,
    width: Option<f64>,
    open: bool,
    transient: [f64; 32],
    ops: u32,
    /// Output position of the last literal number when it is the top of
    /// the stack (for removing subroutine numbers while flattening).
    last_lit: Option<usize>,
    seed: u32,
    seac: Option<Seac>,
}

enum Flow {
    Return,
    End,
}

fn underflow() -> Error {
    Error::Malformed("a charstring operator has too few operands")
}

impl State<'_, '_, '_> {
    fn push(&mut self, v: f64) -> Result<()> {
        if self.sp >= MAX_STACK {
            return Err(Error::Malformed("the charstring stack overflows"));
        }
        self.stack[self.sp] = v;
        self.sp += 1;
        Ok(())
    }

    fn pop(&mut self) -> Result<f64> {
        if self.sp == 0 {
            return Err(underflow());
        }
        self.sp -= 1;
        Ok(self.stack[self.sp])
    }

    fn pt(&mut self) -> (f32, f32) {
        ((self.x + self.run.dx) as f32, (self.y + self.run.dy) as f32)
    }

    fn ensure_open(&mut self) {
        if !self.open {
            let (x, y) = self.pt();
            self.run.builder.move_to(x, y);
            self.open = true;
        }
    }

    fn move_to(&mut self, dx: f64, dy: f64) {
        if self.open {
            self.run.builder.close();
        }
        self.x += dx;
        self.y += dy;
        let (x, y) = self.pt();
        self.run.builder.move_to(x, y);
        self.open = true;
    }

    fn line_to(&mut self, dx: f64, dy: f64) {
        self.ensure_open();
        self.x += dx;
        self.y += dy;
        let (x, y) = self.pt();
        self.run.builder.line_to(x, y);
    }

    #[allow(clippy::too_many_arguments)]
    fn curve_to(&mut self, dx1: f64, dy1: f64, dx2: f64, dy2: f64, dx3: f64, dy3: f64) {
        self.ensure_open();
        let x1 = self.x + dx1;
        let y1 = self.y + dy1;
        let x2 = x1 + dx2;
        let y2 = y1 + dy2;
        self.x = x2 + dx3;
        self.y = y2 + dy3;
        let (ox, oy) = (self.run.dx, self.run.dy);
        self.run.builder.curve_to(
            (x1 + ox) as f32,
            (y1 + oy) as f32,
            (x2 + ox) as f32,
            (y2 + oy) as f32,
            (self.x + ox) as f32,
            (self.y + oy) as f32,
        );
    }

    /// Takes the width from the bottom of the stack on the first
    /// stack-clearing operator. Returns the index of the first argument.
    fn width(&mut self, has_extra: bool) -> usize {
        if self.seen_width {
            return 0;
        }
        self.seen_width = true;
        if has_extra && self.sp > 0 {
            self.width = Some(self.stack[0]);
            1
        } else {
            0
        }
    }

    fn stems(&mut self) -> usize {
        let start = self.width(self.sp % 2 == 1);
        self.nstems += (self.sp - start) / 2;
        self.sp = 0;
        start
    }

    fn emit(&mut self, bytes: &[u8]) -> Result<()> {
        if let Some(out) = self.run.flatten.as_mut() {
            out.extend_from_slice(bytes);
            if out.len() > MAX_FLAT_LEN {
                return Err(Error::Limit("an inlined charstring is too long"));
            }
        }
        Ok(())
    }

    fn exec(&mut self, code: &[u8], depth: usize) -> Result<Flow> {
        let mut i = 0usize;
        while i < code.len() {
            self.ops += 1;
            if self.ops > MAX_OPS {
                return Err(Error::Limit("a charstring runs too long"));
            }
            let tok = i;
            let b = code[i];
            i += 1;
            // Numbers.
            let num = match b {
                28 => {
                    let v = code.get(i..i + 2).ok_or(Error::Truncated("charstring number"))?;
                    i += 2;
                    Some(i16::from_be_bytes([v[0], v[1]]) as f64)
                }
                32..=246 => Some(b as f64 - 139.0),
                247..=250 => {
                    let b1 = *code.get(i).ok_or(Error::Truncated("charstring number"))? as f64;
                    i += 1;
                    Some((b as f64 - 247.0) * 256.0 + b1 + 108.0)
                }
                251..=254 => {
                    let b1 = *code.get(i).ok_or(Error::Truncated("charstring number"))? as f64;
                    i += 1;
                    Some(-(b as f64 - 251.0) * 256.0 - b1 - 108.0)
                }
                255 => {
                    let v = code.get(i..i + 4).ok_or(Error::Truncated("charstring number"))?;
                    i += 4;
                    Some(i32::from_be_bytes([v[0], v[1], v[2], v[3]]) as f64 / 65536.0)
                }
                _ => None,
            };
            if let Some(v) = num {
                self.push(v)?;
                let pos = self.run.flatten.as_ref().map(|o| o.len());
                self.emit(&code[tok..i])?;
                self.last_lit = pos;
                continue;
            }
            let lit = self.last_lit.take();
            match b {
                1 | 3 | 18 | 23 => {
                    self.stems();
                    self.emit(&code[tok..i])?;
                }
                19 | 20 => {
                    // An implied vstem may precede the mask.
                    self.stems();
                    let n = self.nstems.div_ceil(8);
                    let end = i.checked_add(n).ok_or(Error::Truncated("hintmask"))?;
                    if end > code.len() {
                        return Err(Error::Truncated("hintmask"));
                    }
                    i = end;
                    self.emit(&code[tok..i])?;
                }
                21 => {
                    let s = self.width(self.sp > 2);
                    if self.sp < s + 2 {
                        return Err(underflow());
                    }
                    let (dx, dy) = (self.stack[s], self.stack[s + 1]);
                    self.move_to(dx, dy);
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                22 | 4 => {
                    let s = self.width(self.sp > 1);
                    if self.sp < s + 1 {
                        return Err(underflow());
                    }
                    let d = self.stack[s];
                    if b == 22 {
                        self.move_to(d, 0.0);
                    } else {
                        self.move_to(0.0, d);
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                5 => {
                    self.seen_width = true;
                    let mut k = 0;
                    while k + 2 <= self.sp {
                        let (dx, dy) = (self.stack[k], self.stack[k + 1]);
                        self.line_to(dx, dy);
                        k += 2;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                6 | 7 => {
                    self.seen_width = true;
                    let mut horizontal = b == 6;
                    for k in 0..self.sp {
                        let d = self.stack[k];
                        if horizontal {
                            self.line_to(d, 0.0);
                        } else {
                            self.line_to(0.0, d);
                        }
                        horizontal = !horizontal;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                8 => {
                    self.seen_width = true;
                    let mut k = 0;
                    while k + 6 <= self.sp {
                        let s = &self.stack;
                        let a = [s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]];
                        self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                        k += 6;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                24 => {
                    // rcurveline: curves, then a line.
                    self.seen_width = true;
                    if self.sp < 8 {
                        return Err(underflow());
                    }
                    let mut k = 0;
                    while k + 6 <= self.sp - 2 {
                        let s = &self.stack;
                        let a = [s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]];
                        self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                        k += 6;
                    }
                    let (dx, dy) = (self.stack[k], self.stack[k + 1]);
                    self.line_to(dx, dy);
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                25 => {
                    // rlinecurve: lines, then a curve.
                    self.seen_width = true;
                    if self.sp < 8 {
                        return Err(underflow());
                    }
                    let mut k = 0;
                    while k + 2 <= self.sp - 6 {
                        let (dx, dy) = (self.stack[k], self.stack[k + 1]);
                        self.line_to(dx, dy);
                        k += 2;
                    }
                    let s = &self.stack;
                    let a = [s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]];
                    self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                26 | 27 => {
                    // vvcurveto / hhcurveto
                    self.seen_width = true;
                    let mut k = 0;
                    let mut first = 0.0;
                    if self.sp % 4 == 1 {
                        first = self.stack[0];
                        k = 1;
                    }
                    while k + 4 <= self.sp {
                        let s = &self.stack;
                        let (a, bb, c, d) = (s[k], s[k + 1], s[k + 2], s[k + 3]);
                        if b == 26 {
                            self.curve_to(first, a, bb, c, 0.0, d);
                        } else {
                            self.curve_to(a, first, bb, c, d, 0.0);
                        }
                        first = 0.0;
                        k += 4;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                30 | 31 => {
                    // vhcurveto / hvcurveto
                    self.seen_width = true;
                    let mut horizontal = b == 31;
                    let mut k = 0;
                    while k + 4 <= self.sp {
                        let s = &self.stack;
                        let last = if self.sp - k == 5 { s[k + 4] } else { 0.0 };
                        let (a, bb, c, d) = (s[k], s[k + 1], s[k + 2], s[k + 3]);
                        if horizontal {
                            self.curve_to(a, 0.0, bb, c, last, d);
                        } else {
                            self.curve_to(0.0, a, bb, c, d, last);
                        }
                        horizontal = !horizontal;
                        k += 4;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                }
                10 | 29 => {
                    if depth >= MAX_CALL_DEPTH {
                        return Err(Error::Limit("charstring subroutines nest too deeply"));
                    }
                    let n = self.pop()?;
                    let global = b == 29;
                    let subrs = if global { self.gsubrs } else { self.lsubrs };
                    let idx = n as i64 + bias(subrs.len());
                    if idx < 0 || idx as usize >= subrs.len() {
                        return Err(Error::Malformed("a charstring calls a subroutine that does not exist"));
                    }
                    let idx = idx as usize;
                    if let Some(u) = self.run.usage.as_mut() {
                        let set = if global { &mut *u.global } else { &mut *u.local };
                        if let Some(slot) = set.get_mut(idx) {
                            *slot = true;
                        }
                    }
                    if let Some(out) = self.run.flatten.as_mut() {
                        match lit {
                            Some(p) => out.truncate(p),
                            None => {
                                return Err(Error::Unsupported("a computed subroutine number cannot be inlined"));
                            }
                        }
                    }
                    let sub = subrs.get(idx)?;
                    if let Flow::End = self.exec(sub, depth + 1)? {
                        return Ok(Flow::End);
                    }
                }
                11 => {
                    if depth == 0 {
                        return Err(Error::Malformed("a charstring returns outside a subroutine"));
                    }
                    return Ok(Flow::Return);
                }
                14 => {
                    let s = self.width(self.sp == 1 || self.sp == 5);
                    if self.sp - s >= 4 {
                        let st = &self.stack;
                        self.seac = Some(Seac {
                            adx: st[s],
                            ady: st[s + 1],
                            base: st[s + 2].clamp(0.0, 255.0) as u8,
                            accent: st[s + 3].clamp(0.0, 255.0) as u8,
                        });
                    }
                    if self.open {
                        self.run.builder.close();
                        self.open = false;
                    }
                    self.sp = 0;
                    self.emit(&code[tok..i])?;
                    return Ok(Flow::End);
                }
                12 => {
                    let b2 = *code.get(i).ok_or(Error::Truncated("charstring operator"))?;
                    i += 1;
                    self.escape(b2)?;
                    self.emit(&code[tok..i])?;
                }
                _ => return Err(Error::Malformed("a charstring uses a reserved operator")),
            }
        }
        // Running off the end is treated as the end of the subroutine or glyph.
        Ok(if depth == 0 { Flow::End } else { Flow::Return })
    }

    fn escape(&mut self, b: u8) -> Result<()> {
        match b {
            0 => self.sp = 0, // dotsection (deprecated)
            3 | 4 => {
                let (bb, a) = (self.pop()?, self.pop()?);
                let r = if b == 3 { a != 0.0 && bb != 0.0 } else { a != 0.0 || bb != 0.0 };
                self.push(r as u8 as f64)?;
            }
            5 => {
                let a = self.pop()?;
                self.push((a == 0.0) as u8 as f64)?;
            }
            9 => {
                let a = self.pop()?;
                self.push(a.abs())?;
            }
            10 | 11 | 12 | 24 => {
                let (bb, a) = (self.pop()?, self.pop()?);
                let r = match b {
                    10 => a + bb,
                    11 => a - bb,
                    12 => {
                        if bb == 0.0 {
                            0.0
                        } else {
                            a / bb
                        }
                    }
                    _ => a * bb,
                };
                self.push(if r.is_finite() { r } else { 0.0 })?;
            }
            14 => {
                let a = self.pop()?;
                self.push(-a)?;
            }
            15 => {
                let (bb, a) = (self.pop()?, self.pop()?);
                self.push((a == bb) as u8 as f64)?;
            }
            18 => {
                self.pop()?;
            }
            20 => {
                let (idx, val) = (self.pop()?, self.pop()?);
                if idx >= 0.0 && (idx as usize) < self.transient.len() {
                    self.transient[idx as usize] = val;
                }
            }
            21 => {
                let idx = self.pop()?;
                let v = if idx >= 0.0 {
                    self.transient.get(idx as usize).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
                self.push(v)?;
            }
            22 => {
                let (v2, v1, s2, s1) = (self.pop()?, self.pop()?, self.pop()?, self.pop()?);
                self.push(if v1 <= v2 { s1 } else { s2 })?;
            }
            23 => {
                // Deterministic pseudo-random number in (0, 1].
                self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let v = ((self.seed >> 8) & 0xFFFF) as f64 / 65536.0;
                self.push(if v == 0.0 { 1.0 } else { v })?;
            }
            26 => {
                let a = self.pop()?;
                self.push(if a > 0.0 { a.sqrt() } else { 0.0 })?;
            }
            27 => {
                let a = self.pop()?;
                self.push(a)?;
                self.push(a)?;
            }
            28 => {
                let (bb, a) = (self.pop()?, self.pop()?);
                self.push(bb)?;
                self.push(a)?;
            }
            29 => {
                let idx = self.pop()?;
                if self.sp == 0 {
                    return Err(underflow());
                }
                let k = if idx < 0.0 { 0 } else { (idx as usize).min(self.sp - 1) };
                let v = self.stack[self.sp - 1 - k];
                self.push(v)?;
            }
            30 => {
                let (j, n) = (self.pop()?, self.pop()?);
                if n < 0.0 || n as usize > self.sp {
                    return Err(underflow());
                }
                let n = n as usize;
                if n > 0 {
                    let base = self.sp - n;
                    let j = (j as i64).rem_euclid(n as i64) as usize;
                    self.stack[base..self.sp].rotate_right(j);
                }
            }
            34..=37 => {
                self.seen_width = true;
                let need = [7, 13, 9, 11][(b - 34) as usize];
                if self.sp < need {
                    return Err(underflow());
                }
                let a = self.stack;
                let (x0, y0) = (self.x, self.y);
                match b {
                    34 => {
                        self.curve_to(a[0], 0.0, a[1], a[2], a[3], 0.0);
                        self.curve_to(a[4], 0.0, a[5], -a[2], a[6], 0.0);
                    }
                    35 => {
                        self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                        self.curve_to(a[6], a[7], a[8], a[9], a[10], a[11]);
                    }
                    36 => {
                        self.curve_to(a[0], a[1], a[2], a[3], a[4], 0.0);
                        let dy6 = y0 - (self.y + a[7]);
                        self.curve_to(a[5], 0.0, a[6], a[7], a[8], dy6);
                    }
                    _ => {
                        let dx: f64 = (0..5).map(|k| a[k * 2]).sum();
                        let dy: f64 = (0..5).map(|k| a[k * 2 + 1]).sum();
                        self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                        let (cx, cy) = (self.x + a[6] + a[8], self.y + a[7] + a[9]);
                        let (dx6, dy6) = if dx.abs() > dy.abs() { (a[10], y0 - cy) } else { (x0 - cx, a[10]) };
                        self.curve_to(a[6], a[7], a[8], a[9], dx6, dy6);
                    }
                }
                self.sp = 0;
            }
            _ => return Err(Error::Malformed("a charstring uses a reserved operator")),
        }
        Ok(())
    }
}

/// Runs the charstring of `gid`.
pub(crate) fn interpret(cff: &Cff, gid: u16, run: Run<'_, '_>) -> Result<Outcome> {
    let code = cff.charstrings.get(gid as usize)?;
    let private = cff.private_for(gid)?;
    let mut st = State {
        run,
        gsubrs: cff.gsubrs,
        lsubrs: private.subrs,
        stack: [0.0; MAX_STACK],
        sp: 0,
        x: 0.0,
        y: 0.0,
        nstems: 0,
        seen_width: false,
        width: None,
        open: false,
        transient: [0.0; 32],
        ops: 0,
        last_lit: None,
        seed: gid as u32,
        seac: None,
    };
    st.exec(code, 0)?;
    if st.open {
        st.run.builder.close();
    }
    Ok(Outcome {
        width: st.width,
        seac: st.seac,
    })
}

/// Draws a glyph, composing standard-encoding accents.
pub(crate) fn outline(cff: &Cff, gid: u16, b: &mut dyn OutlineBuilder) -> Result<Outcome> {
    let out = interpret(
        cff,
        gid,
        Run {
            builder: b,
            usage: None,
            flatten: None,
            dx: 0.0,
            dy: 0.0,
        },
    )?;
    if let Some(seac) = out.seac {
        let (base, accent) = seac_glyphs(cff, &seac)?;
        let r = interpret(
            cff,
            base,
            Run {
                builder: b,
                usage: None,
                flatten: None,
                dx: 0.0,
                dy: 0.0,
            },
        )?;
        if r.seac.is_some() {
            return Err(Error::Malformed("an accented glyph nests another accented glyph"));
        }
        let r = interpret(
            cff,
            accent,
            Run {
                builder: b,
                usage: None,
                flatten: None,
                dx: seac.adx,
                dy: seac.ady,
            },
        )?;
        if r.seac.is_some() {
            return Err(Error::Malformed("an accented glyph nests another accented glyph"));
        }
    }
    Ok(out)
}

/// The base and accent glyphs of an accented glyph.
pub(crate) fn seac_glyphs(cff: &Cff, seac: &Seac) -> Result<(u16, u16)> {
    let find = |code: u8| -> Result<u16> {
        let sid = super::standard::STANDARD_ENCODING[code as usize];
        if sid == 0 {
            return Err(Error::Malformed("an accent code is not in the standard encoding"));
        }
        cff.glyph_for_sid(sid as u16)?
            .ok_or(Error::Malformed("an accent glyph is missing from the font"))
    };
    Ok((find(seac.base)?, find(seac.accent)?))
}

/// Inlines every subroutine call of a glyph's charstring.
pub(crate) fn flatten(cff: &Cff, gid: u16) -> Result<Vec<u8>> {
    struct Null;
    impl OutlineBuilder for Null {
        fn move_to(&mut self, _: f32, _: f32) {}
        fn line_to(&mut self, _: f32, _: f32) {}
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        fn close(&mut self) {}
    }
    let mut out = Vec::new();
    let mut null = Null;
    interpret(
        cff,
        gid,
        Run {
            builder: &mut null,
            usage: None,
            flatten: Some(&mut out),
            dx: 0.0,
            dy: 0.0,
        },
    )?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cff::dict::{op, push_int, push_op};
    use crate::cff::index::write_index;
    use crate::outline::{Outline, PathCommand};

    /// Builds a minimal name-keyed CFF font with the given charstrings and
    /// local and global subroutines.
    pub(crate) fn tiny_cff(glyphs: &[Vec<u8>], lsubrs: &[Vec<u8>], gsubrs: &[Vec<u8>]) -> Vec<u8> {
        use crate::cff::dict::push_int5;
        let mut private = Vec::new();
        push_int(0, &mut private);
        push_op(op::NOMINAL_WIDTH_X, &mut private);
        if !lsubrs.is_empty() {
            push_int5(private.len() as i32 + 6, &mut private);
            push_op(op::SUBRS, &mut private);
        }
        let mut out = vec![1, 0, 4, 4];
        write_index(&[b"Tiny".to_vec()], &mut out).unwrap();
        let mut tail = Vec::new();
        write_index::<Vec<u8>>(&[], &mut tail).unwrap(); // strings
        write_index(gsubrs, &mut tail).unwrap();
        // Top DICT: CharStrings and Private with 5-byte offsets (17 bytes),
        // stored in an INDEX of 5 + 17 bytes.
        let cs_off = out.len() + 22 + tail.len();
        let mut cs = Vec::new();
        write_index(glyphs, &mut cs).unwrap();
        let priv_off = cs_off + cs.len();
        let mut top = Vec::new();
        push_int5(cs_off as i32, &mut top);
        push_op(op::CHAR_STRINGS, &mut top);
        push_int5(private.len() as i32, &mut top);
        push_int5(priv_off as i32, &mut top);
        push_op(op::PRIVATE, &mut top);
        assert_eq!(top.len(), 17);
        write_index(&[top], &mut out).unwrap();
        out.extend_from_slice(&tail);
        assert_eq!(out.len(), cs_off);
        out.extend_from_slice(&cs);
        out.extend_from_slice(&private);
        if !lsubrs.is_empty() {
            write_index(lsubrs, &mut out).unwrap();
        }
        out
    }

    fn run(cff_data: &[u8], gid: u16) -> Result<(Outline, Outcome)> {
        let cff = Cff::parse(cff_data)?;
        let mut o = Outline::new();
        let r = outline(&cff, gid, &mut o)?;
        Ok((o, r))
    }

    fn n(v: i32) -> Vec<u8> {
        let mut out = Vec::new();
        if (-107..=107).contains(&v) {
            out.push((v + 139) as u8);
        } else {
            out.push(28);
            out.extend_from_slice(&(v as i16).to_be_bytes());
        }
        out
    }

    fn cs(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    #[test]
    fn basic_path_and_width() {
        let g0 = cs(&[&n(500), &[14]]);
        // width 300, rmoveto 10 20, rlineto 50 0, hvcurveto 10 10 10 10, endchar
        let g1 = cs(&[
            &n(300),
            &n(10),
            &n(20),
            &[21],
            &n(50),
            &n(0),
            &[5],
            &n(10),
            &n(10),
            &n(10),
            &n(10),
            &[31],
            &[14],
        ]);
        let f = tiny_cff(&[g0, g1], &[], &[]);
        let (o, r) = run(&f, 1).unwrap();
        assert_eq!(r.width, Some(300.0));
        assert_eq!(
            o.commands,
            vec![
                PathCommand::MoveTo(10.0, 20.0),
                PathCommand::LineTo(60.0, 20.0),
                PathCommand::CurveTo(70.0, 20.0, 80.0, 30.0, 80.0, 40.0),
                PathCommand::Close
            ]
        );
        let (o, r) = run(&f, 0).unwrap();
        assert!(o.is_empty());
        assert_eq!(r.width, Some(500.0));
    }

    #[test]
    fn hintmask_with_implied_vstem_and_subrs() {
        // hstemhm 0 10, then "vstem" args 20 10 30 10 implied by hintmask
        // (3 stems => 1 mask byte), then a subroutine draws a line.
        let sub = cs(&[&n(100), &n(0), &[5], &[11]]);
        let g = cs(&[
            &n(0),
            &n(10),
            &[18],
            &n(20),
            &n(10),
            &n(30),
            &n(10),
            &[19, 0xE0],
            &n(0),
            &n(0),
            &[21],
            &n(-107),
            &[10],
            &[14],
        ]);
        let f = tiny_cff(&[vec![14], g], std::slice::from_ref(&sub), &[]);
        let (o, r) = run(&f, 1).unwrap();
        assert_eq!(r.width, None);
        assert_eq!(o.commands[1], PathCommand::LineTo(100.0, 0.0));
        // Global subroutine through callgsubr.
        let g = cs(&[&n(0), &n(0), &[21], &n(-107), &[29], &[14]]);
        let f = tiny_cff(&[vec![14], g], &[], &[sub]);
        let (o, _) = run(&f, 1).unwrap();
        assert_eq!(o.commands[1], PathCommand::LineTo(100.0, 0.0));
        let cff = Cff::parse(&f).unwrap();
        let flat = flatten(&cff, 1).unwrap();
        assert_eq!(flat, cs(&[&n(0), &n(0), &[21], &n(100), &n(0), &[5], &[14]]));
    }

    #[test]
    fn flex_forms() {
        let flex = cs(&[
            &n(0),
            &n(0),
            &[21],
            &n(10),
            &n(0),
            &n(10),
            &n(5),
            &n(10),
            &n(0),
            &n(10),
            &n(0),
            &n(10),
            &n(-5),
            &n(10),
            &n(0),
            &n(50),
            &[12, 35],
            &[14],
        ]);
        let hflex = cs(&[
            &n(0),
            &n(0),
            &[21],
            &n(10),
            &n(10),
            &n(5),
            &n(10),
            &n(10),
            &n(10),
            &n(10),
            &[12, 34],
            &[14],
        ]);
        let hflex1 = cs(&[
            &n(0),
            &n(0),
            &[21],
            &n(10),
            &n(1),
            &n(10),
            &n(5),
            &n(10),
            &n(10),
            &n(10),
            &n(-3),
            &n(10),
            &[12, 36],
            &[14],
        ]);
        let flex1 = cs(&[
            &n(0),
            &n(0),
            &[21],
            &n(10),
            &n(1),
            &n(10),
            &n(5),
            &n(10),
            &n(0),
            &n(10),
            &n(0),
            &n(10),
            &n(-5),
            &n(10),
            &[12, 37],
            &[14],
        ]);
        let f = tiny_cff(&[vec![14], flex, hflex, hflex1, flex1], &[], &[]);
        let (o, _) = run(&f, 1).unwrap();
        assert_eq!(o.commands[2], PathCommand::CurveTo(40.0, 5.0, 50.0, 0.0, 60.0, 0.0));
        let (o, _) = run(&f, 2).unwrap();
        assert_eq!(o.commands[1], PathCommand::CurveTo(10.0, 0.0, 20.0, 5.0, 30.0, 5.0));
        assert_eq!(o.commands[2], PathCommand::CurveTo(40.0, 5.0, 50.0, 0.0, 60.0, 0.0));
        let (o, _) = run(&f, 3).unwrap();
        assert_eq!(o.commands[2], PathCommand::CurveTo(40.0, 6.0, 50.0, 3.0, 60.0, 0.0));
        let (o, _) = run(&f, 4).unwrap();
        // dx = 50 > dy = 1, so the last point returns to y = 0 with dx6 = 10.
        assert_eq!(o.commands[2], PathCommand::CurveTo(40.0, 6.0, 50.0, 1.0, 60.0, 0.0));
    }

    #[test]
    fn arithmetic() {
        // rmoveto (3*4) (10-4); rlineto (abs -7) (ifelse 1 2 3 4 = 1); endchar
        let g = cs(&[
            &n(3),
            &n(4),
            &[12, 24],
            &n(10),
            &n(4),
            &[12, 11],
            &[21],
            &n(-7),
            &[12, 9],
            &n(1),
            &n(2),
            &n(3),
            &n(4),
            &[12, 22],
            &[5],
            &[14],
        ]);
        // put/get, dup, exch, index, roll, neg, div, eq, sqrt, and, or, not, drop, random
        let g2 = cs(&[
            &n(5),
            &n(0),
            &[12, 20],
            &n(0),
            &[12, 21],
            &[12, 27],
            &[12, 24], // 25
            &n(9),
            &[12, 26],
            &[12, 28],
            &[12, 11], // 25 - 3 = 22 ... exch: 3 25 -> 25 3? sub = 3 - 25 = -22
            &n(1),
            &n(2),
            &n(3),
            &n(3),
            &n(1),
            &[12, 30],
            &[12, 18],
            &[12, 18],
            &[12, 18],
            &n(8),
            &n(2),
            &[12, 12],
            &[12, 14],
            &n(-4),
            &[12, 15],
            &n(1),
            &[12, 3],
            &n(0),
            &[12, 4],
            &[12, 5],
            &[12, 18],
            &n(0),
            &[12, 29],
            &[12, 23],
            &[12, 18],
            &[21],
            &[14],
        ]);
        let f = tiny_cff(&[vec![14], g, g2], &[], &[]);
        let (o, _) = run(&f, 1).unwrap();
        assert_eq!(o.commands[0], PathCommand::MoveTo(12.0, 6.0));
        assert_eq!(o.commands[1], PathCommand::LineTo(19.0, 7.0));
        let (o, _) = run(&f, 2).unwrap();
        assert_eq!(o.commands[0], PathCommand::MoveTo(-22.0, -22.0));
    }

    #[test]
    fn limits() {
        // A subroutine that calls itself.
        let sub = cs(&[&n(-107), &[10], &[11]]);
        let g = cs(&[&n(0), &n(0), &[21], &n(-107), &[10], &[14]]);
        let f = tiny_cff(&[vec![14], g], std::slice::from_ref(&sub), &[]);
        assert!(matches!(run(&f, 1), Err(Error::Limit(_))));
        // A wide call tree: each subroutine calls the next one 40 times.
        let mut subs = Vec::new();
        for k in 0..9i32 {
            let mut s = Vec::new();
            for _ in 0..40 {
                s.extend_from_slice(&n(k + 1 - 107));
                s.push(10);
            }
            s.push(11);
            subs.push(s);
        }
        subs.push(vec![11]);
        let g = cs(&[&n(-107), &[10], &[14]]);
        let f = tiny_cff(&[vec![14], g], &subs, &[]);
        assert!(matches!(run(&f, 1), Err(Error::Limit(_))));
        // Stack underflow, missing subroutine, reserved operator, bad return.
        let f = tiny_cff(
            &[vec![14], vec![21], cs(&[&n(5), &[10]]), vec![2], vec![11], cs(&[&n(0), &[19]])],
            &[],
            &[],
        );
        assert!(run(&f, 1).is_err());
        assert!(run(&f, 2).is_err());
        assert!(run(&f, 3).is_err());
        assert!(run(&f, 4).is_err());
        let (o, _) = run(&f, 5).unwrap(); // hintmask with no stems: zero mask bytes
        assert!(o.is_empty());
        // Stack overflow.
        let big = vec![139u8; 600];
        let f = tiny_cff(&[vec![14], big], &[], &[]);
        assert!(run(&f, 1).is_err());
    }

    /// 125 glyphs under the default ISOAdobe charset, so glyph `i` has
    /// SID `i`: 'A' (code 65, SID 34) is glyph 34 and 'grave' (code 193,
    /// SID 124) is glyph 124. Glyph 1 is 'A' with a grave accent placed
    /// at (100, 200), glyph 2 nests an accented glyph as its base.
    pub(crate) fn seac_font() -> Vec<u8> {
        let mut glyphs = vec![vec![14u8]; 125];
        glyphs[1] = cs(&[&n(600), &n(100), &n(200), &n(65), &n(193), &[14]]);
        glyphs[2] = cs(&[&n(100), &n(200), &n(65), &n(65), &[14]]);
        glyphs[34] = cs(&[&n(0), &n(0), &[21], &n(500), &[6], &n(700), &[7], &[14]]);
        glyphs[124] = cs(&[&n(10), &n(20), &[21], &n(30), &[6], &[14]]);
        tiny_cff(&glyphs, &[], &[])
    }

    #[test]
    fn seac() {
        let f = seac_font();
        let (o, r) = run(&f, 1).unwrap();
        assert_eq!(r.width, Some(600.0));
        assert_eq!(
            o.commands,
            vec![
                PathCommand::MoveTo(0.0, 0.0),
                PathCommand::LineTo(500.0, 0.0),
                PathCommand::LineTo(500.0, 700.0),
                PathCommand::Close,
                PathCommand::MoveTo(110.0, 220.0),
                PathCommand::LineTo(140.0, 220.0),
                PathCommand::Close,
            ]
        );
        let cff = Cff::parse(&f).unwrap();
        let seac = r.seac.unwrap();
        assert_eq!(seac_glyphs(&cff, &seac).unwrap(), (34, 124));
        // 'A' as the accent of 'A': fine. A code outside the standard
        // encoding is an error.
        assert!(run(&f, 2).is_ok());
        let mut glyphs = vec![vec![14u8]; 3];
        glyphs[1] = cs(&[&n(0), &n(0), &n(1), &n(2), &[14]]);
        let f = tiny_cff(&glyphs, &[], &[]);
        assert!(run(&f, 1).is_err());
    }
}
