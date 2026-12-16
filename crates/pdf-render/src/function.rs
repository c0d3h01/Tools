//! PDF functions (ISO 32000-1 §7.10): sampled (type 0), exponential
//! interpolation (type 2), stitching (type 3) and the PostScript calculator
//! (type 4). Used by colour spaces (tint transforms), shadings and soft
//! mask transfer functions.

use tools_pdf::{Dict, Document, Object};

use crate::util::{dict_num, interp, numbers, BitReader};

/// Most inputs or outputs of one function.
pub(crate) const MAX_IO: usize = 32;
/// Most samples a sampled function may hold.
const MAX_SAMPLES: usize = 1 << 22;
/// Deepest nesting of stitching functions and PostScript blocks.
const MAX_DEPTH: u32 = 16;
/// Most operators one PostScript evaluation may run.
const MAX_STEPS: usize = 100_000;
/// PostScript operand stack size (the limit §7.10.5 sets).
const PS_STACK: usize = 100;

/// A parsed function.
#[derive(Debug, Clone)]
pub(crate) enum Function {
    /// Type 0.
    Sampled(Box<Sampled>),
    /// Type 2: `c0 + x^n (c1 - c0)`.
    Exponential {
        domain: [f64; 2],
        c0: Vec<f64>,
        c1: Vec<f64>,
        n: f64,
        range: Option<Vec<f64>>,
    },
    /// Type 3: one of several functions by subdomain.
    Stitching {
        domain: [f64; 2],
        functions: Vec<Function>,
        bounds: Vec<f64>,
        encode: Vec<f64>,
        range: Option<Vec<f64>>,
    },
    /// Type 4.
    PostScript {
        domain: Vec<f64>,
        range: Vec<f64>,
        code: Vec<PsNode>,
    },
    /// An array of one-output functions, one per output.
    Array(Vec<Function>),
}

#[derive(Debug, Clone)]
pub(crate) struct Sampled {
    domain: Vec<f64>,
    range: Vec<f64>,
    size: Vec<usize>,
    encode: Vec<f64>,
    decode: Vec<f64>,
    /// Samples normalised to 0..1, `outputs` per grid point.
    samples: Vec<f32>,
    outputs: usize,
}

impl Function {
    /// Reads a function (dictionary, stream or array of functions).
    pub fn parse(doc: &Document, o: &Object) -> Option<Function> {
        parse(doc, o, 0)
    }

    /// Evaluates the function; returns the number of outputs written to
    /// `out`. Bad input gives zeros, never a panic.
    pub fn eval(&self, input: &[f64], out: &mut [f64; MAX_IO]) -> usize {
        self.eval_depth(input, out, 0)
    }

    /// Evaluates a one-input function and returns its first output.
    pub fn eval1(&self, x: f64) -> f64 {
        let mut out = [0.0; MAX_IO];
        self.eval(&[x], &mut out);
        out[0]
    }

    fn eval_depth(&self, input: &[f64], out: &mut [f64; MAX_IO], depth: u32) -> usize {
        if depth > MAX_DEPTH {
            return 0;
        }
        match self {
            Function::Sampled(s) => s.eval(input, out),
            Function::Exponential { domain, c0, c1, n, range } => {
                let x = clamp(input.first().copied().unwrap_or(0.0), domain[0], domain[1]);
                let p = if x < 0.0 && n.fract() != 0.0 { 0.0 } else { x.powf(*n) };
                let p = if p.is_finite() { p } else { 0.0 };
                let k = c0.len().min(c1.len()).min(MAX_IO);
                for i in 0..k {
                    out[i] = c0[i] + p * (c1[i] - c0[i]);
                }
                clamp_range(out, k, range.as_deref());
                k
            }
            Function::Stitching {
                domain,
                functions,
                bounds,
                encode,
                range,
            } => {
                let x = clamp(input.first().copied().unwrap_or(0.0), domain[0], domain[1]);
                let k = functions.len();
                let mut i = 0;
                while i < bounds.len() && x >= bounds[i] {
                    i += 1;
                }
                let i = i.min(k.saturating_sub(1));
                let lo = if i == 0 {
                    domain[0]
                } else {
                    bounds.get(i - 1).copied().unwrap_or(domain[0])
                };
                let hi = bounds.get(i).copied().unwrap_or(domain[1]);
                let e0 = encode.get(2 * i).copied().unwrap_or(0.0);
                let e1 = encode.get(2 * i + 1).copied().unwrap_or(1.0);
                let e = interp(x, lo, hi, e0, e1);
                let Some(f) = functions.get(i) else { return 0 };
                let n = f.eval_depth(&[e], out, depth + 1);
                clamp_range(out, n, range.as_deref());
                n
            }
            Function::PostScript { domain, range, code } => ps_eval(code, domain, range, input, out),
            Function::Array(fs) => {
                let mut tmp = [0.0; MAX_IO];
                let mut n = 0;
                for f in fs.iter().take(MAX_IO) {
                    let k = f.eval_depth(input, &mut tmp, depth + 1);
                    out[n] = if k > 0 { tmp[0] } else { 0.0 };
                    n += 1;
                }
                n
            }
        }
    }
}

fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if !x.is_finite() {
        return lo;
    }
    if lo <= hi {
        x.max(lo).min(hi)
    } else {
        x
    }
}

fn clamp_range(out: &mut [f64; MAX_IO], n: usize, range: Option<&[f64]>) {
    for (i, v) in out.iter_mut().enumerate().take(n) {
        if !v.is_finite() {
            *v = 0.0;
        }
        if let Some(r) = range {
            if let (Some(&lo), Some(&hi)) = (r.get(2 * i), r.get(2 * i + 1)) {
                *v = clamp(*v, lo, hi);
            }
        }
    }
}

fn parse(doc: &Document, o: &Object, depth: u32) -> Option<Function> {
    if depth > MAX_DEPTH {
        return None;
    }
    let o = doc.resolve(o);
    if let Some(a) = o.as_array() {
        let fs: Option<Vec<Function>> = a.iter().take(MAX_IO).map(|f| parse(doc, f, depth + 1)).collect();
        return fs.map(Function::Array);
    }
    let (dict, stream) = match o {
        Object::Dict(d) => (d, None),
        Object::Stream(s) => (&s.dict, Some(s)),
        _ => return None,
    };
    let domain = numbers(doc, dict.get(b"Domain")).unwrap_or_else(|| vec![0.0, 1.0]);
    let range = numbers(doc, dict.get(b"Range"));
    match dict.get(b"FunctionType").map(|t| doc.resolve(t)).and_then(Object::as_int)? {
        0 => {
            let data = doc.decode_stream(stream?).ok()?;
            Sampled::parse(doc, dict, domain, range?, &data).map(|s| Function::Sampled(Box::new(s)))
        }
        2 => {
            let c0 = numbers(doc, dict.get(b"C0")).unwrap_or_else(|| vec![0.0]);
            let c1 = numbers(doc, dict.get(b"C1")).unwrap_or_else(|| vec![1.0]);
            let n = dict_num(doc, dict, b"N")?;
            Some(Function::Exponential {
                domain: [domain.first().copied().unwrap_or(0.0), domain.get(1).copied().unwrap_or(1.0)],
                c0,
                c1,
                n,
                range,
            })
        }
        3 => {
            let fa = doc.resolve(dict.get(b"Functions")?).as_array()?;
            let functions: Option<Vec<Function>> = fa.iter().take(256).map(|f| parse(doc, f, depth + 1)).collect();
            let functions = functions?;
            if functions.is_empty() {
                return None;
            }
            Some(Function::Stitching {
                domain: [domain.first().copied().unwrap_or(0.0), domain.get(1).copied().unwrap_or(1.0)],
                functions,
                bounds: numbers(doc, dict.get(b"Bounds")).unwrap_or_default(),
                encode: numbers(doc, dict.get(b"Encode")).unwrap_or_default(),
                range,
            })
        }
        4 => {
            let data = doc.decode_stream(stream?).ok()?;
            let code = ps_parse(&data)?;
            Some(Function::PostScript {
                domain,
                range: range?,
                code,
            })
        }
        _ => None,
    }
}

impl Sampled {
    fn parse(doc: &Document, dict: &Dict, domain: Vec<f64>, range: Vec<f64>, data: &[u8]) -> Option<Sampled> {
        let m = domain.len() / 2;
        let n = range.len() / 2;
        if m == 0 || n == 0 || m > 8 || n > MAX_IO {
            return None;
        }
        let size: Vec<usize> = numbers(doc, dict.get(b"Size"))?
            .iter()
            .map(|&v| if (1.0..1e7).contains(&v) { v as usize } else { 0 })
            .collect();
        if size.len() < m || size.iter().take(m).any(|&s| s == 0) {
            return None;
        }
        let bps = dict_num(doc, dict, b"BitsPerSample")? as u32;
        if ![1, 2, 4, 8, 12, 16, 24, 32].contains(&bps) {
            return None;
        }
        let mut total = n;
        for &s in size.iter().take(m) {
            total = total.checked_mul(s).filter(|&t| t <= MAX_SAMPLES)?;
        }
        let encode = numbers(doc, dict.get(b"Encode"))
            .filter(|e| e.len() >= 2 * m)
            .unwrap_or_else(|| size.iter().take(m).flat_map(|&s| [0.0, (s - 1) as f64]).collect());
        let decode = numbers(doc, dict.get(b"Decode"))
            .filter(|d| d.len() >= 2 * n)
            .unwrap_or_else(|| range.clone());
        let max = ((1u64 << bps) - 1) as f64;
        let mut r = BitReader::new(data);
        let mut samples = Vec::with_capacity(total);
        for _ in 0..total {
            // Missing data reads as 0.
            samples.push((r.read(bps).unwrap_or(0) as f64 / max) as f32);
        }
        Some(Sampled {
            domain,
            range,
            size: size[..m].to_vec(),
            encode,
            decode,
            samples,
            outputs: n,
        })
    }

    fn eval(&self, input: &[f64], out: &mut [f64; MAX_IO]) -> usize {
        let m = self.size.len();
        let n = self.outputs;
        let mut idx = [0usize; 8];
        let mut frac = [0.0f64; 8];
        for i in 0..m {
            let x = clamp(input.get(i).copied().unwrap_or(0.0), self.domain[2 * i], self.domain[2 * i + 1]);
            let e = interp(
                x,
                self.domain[2 * i],
                self.domain[2 * i + 1],
                self.encode[2 * i],
                self.encode[2 * i + 1],
            );
            let top = (self.size[i] - 1) as f64;
            let e = if e.is_finite() { e.clamp(0.0, top) } else { 0.0 };
            let base = (e.floor() as usize).min(self.size[i].saturating_sub(2));
            idx[i] = base;
            frac[i] = if self.size[i] > 1 { e - base as f64 } else { 0.0 };
        }
        let mut acc = [0.0f64; MAX_IO];
        for corner in 0..(1usize << m) {
            let mut weight = 1.0;
            let mut offset = 0usize;
            let mut stride = 1usize;
            for i in 0..m {
                let hi = corner >> i & 1 == 1;
                let w = if hi { frac[i] } else { 1.0 - frac[i] };
                if w == 0.0 {
                    weight = 0.0;
                    break;
                }
                weight *= w;
                let k = (idx[i] + hi as usize).min(self.size[i] - 1);
                offset += k * stride;
                stride *= self.size[i];
            }
            if weight == 0.0 {
                continue;
            }
            for (j, a) in acc.iter_mut().enumerate().take(n) {
                *a += weight * self.samples.get(offset * n + j).copied().unwrap_or(0.0) as f64;
            }
        }
        for j in 0..n {
            out[j] = interp(acc[j], 0.0, 1.0, self.decode[2 * j], self.decode[2 * j + 1]);
        }
        clamp_range(out, n, Some(&self.range));
        n
    }
}

// ------------------------------------------------------------ PostScript

/// One instruction of a type 4 function.
#[derive(Debug, Clone)]
pub(crate) enum PsNode {
    Int(i64),
    Real(f64),
    Bool(bool),
    Op(PsOp),
    If(Vec<PsNode>),
    IfElse(Vec<PsNode>, Vec<PsNode>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsOp {
    Abs,
    Add,
    Atan,
    Ceiling,
    Cos,
    Cvi,
    Cvr,
    Div,
    Exp,
    Floor,
    Idiv,
    Ln,
    Log,
    Mod,
    Mul,
    Neg,
    Round,
    Sin,
    Sqrt,
    Sub,
    Truncate,
    And,
    Bitshift,
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
    Not,
    Or,
    Xor,
    Copy,
    Dup,
    Exch,
    Index,
    Pop,
    Roll,
}

fn ps_op(name: &[u8]) -> Option<PsOp> {
    use PsOp::*;
    Some(match name {
        b"abs" => Abs,
        b"add" => Add,
        b"atan" => Atan,
        b"ceiling" => Ceiling,
        b"cos" => Cos,
        b"cvi" => Cvi,
        b"cvr" => Cvr,
        b"div" => Div,
        b"exp" => Exp,
        b"floor" => Floor,
        b"idiv" => Idiv,
        b"ln" => Ln,
        b"log" => Log,
        b"mod" => Mod,
        b"mul" => Mul,
        b"neg" => Neg,
        b"round" => Round,
        b"sin" => Sin,
        b"sqrt" => Sqrt,
        b"sub" => Sub,
        b"truncate" => Truncate,
        b"and" => And,
        b"bitshift" => Bitshift,
        b"eq" => Eq,
        b"ge" => Ge,
        b"gt" => Gt,
        b"le" => Le,
        b"lt" => Lt,
        b"ne" => Ne,
        b"not" => Not,
        b"or" => Or,
        b"xor" => Xor,
        b"copy" => Copy,
        b"dup" => Dup,
        b"exch" => Exch,
        b"index" => Index,
        b"pop" => Pop,
        b"roll" => Roll,
        _ => return None,
    })
}

enum PsTok<'a> {
    Open,
    Close,
    Word(&'a [u8]),
}

fn ps_tokens(data: &[u8]) -> Vec<PsTok<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        if c == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
        } else if c == b'{' {
            out.push(PsTok::Open);
            i += 1;
        } else if c == b'}' {
            out.push(PsTok::Close);
            i += 1;
        } else if c.is_ascii_whitespace() || c == 0 {
            i += 1;
        } else {
            let start = i;
            while i < data.len() && !data[i].is_ascii_whitespace() && data[i] != b'{' && data[i] != b'}' && data[i] != b'%' {
                i += 1;
            }
            out.push(PsTok::Word(&data[start..i]));
        }
    }
    out
}

/// Parses the program `{ ... }`.
pub(crate) fn ps_parse(data: &[u8]) -> Option<Vec<PsNode>> {
    let toks = ps_tokens(data);
    let mut pos = 0;
    match toks.first() {
        Some(PsTok::Open) => pos += 1,
        _ => return None,
    }
    ps_block(&toks, &mut pos, 0)
}

fn ps_block(toks: &[PsTok<'_>], pos: &mut usize, depth: u32) -> Option<Vec<PsNode>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut out = Vec::new();
    // Blocks waiting for `if` or `ifelse`.
    let mut pending: Vec<Vec<PsNode>> = Vec::new();
    while let Some(t) = toks.get(*pos) {
        *pos += 1;
        match t {
            PsTok::Close => return Some(out),
            PsTok::Open => {
                let b = ps_block(toks, pos, depth + 1)?;
                pending.push(b);
            }
            PsTok::Word(w) => match *w {
                b"if" => {
                    let b = pending.pop()?;
                    out.push(PsNode::If(b));
                }
                b"ifelse" => {
                    let f = pending.pop()?;
                    let t = pending.pop()?;
                    out.push(PsNode::IfElse(t, f));
                }
                b"true" => out.push(PsNode::Bool(true)),
                b"false" => out.push(PsNode::Bool(false)),
                _ => {
                    if let Some(op) = ps_op(w) {
                        out.push(PsNode::Op(op));
                    } else {
                        let s = std::str::from_utf8(w).ok()?;
                        if let Ok(i) = s.parse::<i64>() {
                            out.push(PsNode::Int(i));
                        } else {
                            let v: f64 = s.parse().ok()?;
                            if !v.is_finite() {
                                return None;
                            }
                            out.push(PsNode::Real(v));
                        }
                    }
                }
            },
        }
    }
    // A missing final brace is accepted.
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Val {
    I(i64),
    R(f64),
    B(bool),
}

impl Val {
    fn f(self) -> Option<f64> {
        match self {
            Val::I(i) => Some(i as f64),
            Val::R(r) => Some(r),
            Val::B(_) => None,
        }
    }
}

struct Machine {
    stack: [Val; PS_STACK],
    len: usize,
    steps: usize,
}

impl Machine {
    fn push(&mut self, v: Val) -> Option<()> {
        if self.len >= PS_STACK {
            return None;
        }
        self.stack[self.len] = v;
        self.len += 1;
        Some(())
    }

    fn pop(&mut self) -> Option<Val> {
        self.len = self.len.checked_sub(1)?;
        Some(self.stack[self.len])
    }

    fn num(&mut self) -> Option<f64> {
        self.pop()?.f()
    }

    fn int(&mut self) -> Option<i64> {
        match self.pop()? {
            Val::I(i) => Some(i),
            Val::R(r) if r.fract() == 0.0 && r.abs() < 9e15 => Some(r as i64),
            _ => None,
        }
    }

    fn run(&mut self, code: &[PsNode], depth: u32) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        for node in code {
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return None;
            }
            match node {
                PsNode::Int(i) => self.push(Val::I(*i))?,
                PsNode::Real(r) => self.push(Val::R(*r))?,
                PsNode::Bool(b) => self.push(Val::B(*b))?,
                PsNode::If(b) => {
                    if let Val::B(c) = self.pop()? {
                        if c {
                            self.run(b, depth + 1)?;
                        }
                    } else {
                        return None;
                    }
                }
                PsNode::IfElse(t, f) => {
                    if let Val::B(c) = self.pop()? {
                        self.run(if c { t } else { f }, depth + 1)?;
                    } else {
                        return None;
                    }
                }
                PsNode::Op(op) => self.op(*op)?,
            }
        }
        Some(())
    }

    fn arith(&mut self, fi: fn(i64, i64) -> Option<i64>, fr: fn(f64, f64) -> f64) -> Option<()> {
        let b = self.pop()?;
        let a = self.pop()?;
        let v = match (a, b) {
            (Val::I(x), Val::I(y)) => match fi(x, y) {
                Some(v) => Val::I(v),
                None => Val::R(fr(x as f64, y as f64)),
            },
            _ => Val::R(fr(a.f()?, b.f()?)),
        };
        self.push(v)
    }

    fn compare(&mut self, f: fn(std::cmp::Ordering) -> bool) -> Option<()> {
        let b = self.pop()?;
        let a = self.pop()?;
        let ord = match (a, b) {
            (Val::B(x), Val::B(y)) => x.cmp(&y),
            _ => a.f()?.partial_cmp(&b.f()?)?,
        };
        self.push(Val::B(f(ord)))
    }

    fn logic(&mut self, fb: fn(bool, bool) -> bool, fi: fn(i64, i64) -> i64) -> Option<()> {
        let b = self.pop()?;
        let a = self.pop()?;
        let v = match (a, b) {
            (Val::B(x), Val::B(y)) => Val::B(fb(x, y)),
            (Val::I(x), Val::I(y)) => Val::I(fi(x, y)),
            _ => return None,
        };
        self.push(v)
    }

    fn real1(&mut self, f: fn(f64) -> f64) -> Option<()> {
        let a = self.num()?;
        self.push(Val::R(f(a)))
    }

    fn round1(&mut self, f: fn(f64) -> f64) -> Option<()> {
        match self.pop()? {
            Val::I(i) => self.push(Val::I(i)),
            Val::R(r) => self.push(Val::R(f(r))),
            Val::B(_) => None,
        }
    }

    fn op(&mut self, op: PsOp) -> Option<()> {
        use PsOp::*;
        match op {
            Add => self.arith(i64::checked_add, |a, b| a + b),
            Sub => self.arith(i64::checked_sub, |a, b| a - b),
            Mul => self.arith(i64::checked_mul, |a, b| a * b),
            Div => {
                let b = self.num()?;
                let a = self.num()?;
                if b == 0.0 {
                    return None;
                }
                self.push(Val::R(a / b))
            }
            Idiv => {
                let b = self.int()?;
                let a = self.int()?;
                self.push(Val::I(a.checked_div(b)?))
            }
            Mod => {
                let b = self.int()?;
                let a = self.int()?;
                self.push(Val::I(a.checked_rem(b)?))
            }
            Neg => match self.pop()? {
                Val::I(i) => self.push(i.checked_neg().map_or(Val::R(-(i as f64)), Val::I)),
                Val::R(r) => self.push(Val::R(-r)),
                Val::B(_) => None,
            },
            Abs => match self.pop()? {
                Val::I(i) => self.push(i.checked_abs().map_or(Val::R((i as f64).abs()), Val::I)),
                Val::R(r) => self.push(Val::R(r.abs())),
                Val::B(_) => None,
            },
            Ceiling => self.round1(f64::ceil),
            Floor => self.round1(f64::floor),
            Round => self.round1(|r| (r + 0.5).floor()),
            Truncate => self.round1(f64::trunc),
            Sqrt => self.real1(|a| a.max(0.0).sqrt()),
            Sin => self.real1(|a| a.to_radians().sin()),
            Cos => self.real1(|a| a.to_radians().cos()),
            Ln => self.real1(f64::ln),
            Log => self.real1(f64::log10),
            Atan => {
                let den = self.num()?;
                let num = self.num()?;
                let a = num.atan2(den).to_degrees();
                self.push(Val::R(if a < 0.0 { a + 360.0 } else { a }))
            }
            Exp => {
                let e = self.num()?;
                let b = self.num()?;
                self.push(Val::R(b.powf(e)))
            }
            Cvi => {
                let a = self.num()?.trunc();
                if !a.is_finite() || a.abs() > 9e18 {
                    return None;
                }
                self.push(Val::I(a as i64))
            }
            Cvr => {
                let a = self.num()?;
                self.push(Val::R(a))
            }
            Eq => self.compare(|o| o.is_eq()),
            Ne => self.compare(|o| o.is_ne()),
            Gt => self.compare(|o| o.is_gt()),
            Ge => self.compare(|o| o.is_ge()),
            Lt => self.compare(|o| o.is_lt()),
            Le => self.compare(|o| o.is_le()),
            And => self.logic(|a, b| a && b, |a, b| a & b),
            Or => self.logic(|a, b| a || b, |a, b| a | b),
            Xor => self.logic(|a, b| a ^ b, |a, b| a ^ b),
            Not => match self.pop()? {
                Val::B(b) => self.push(Val::B(!b)),
                Val::I(i) => self.push(Val::I(!i)),
                Val::R(_) => None,
            },
            Bitshift => {
                let s = self.int()?;
                let a = self.int()?;
                let v = if s >= 0 {
                    a.checked_shl(s.min(63) as u32).unwrap_or(0)
                } else {
                    a.checked_shr((-s).min(63) as u32).unwrap_or(0)
                };
                self.push(Val::I(v))
            }
            Dup => {
                let a = self.pop()?;
                self.push(a)?;
                self.push(a)
            }
            Exch => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.push(b)?;
                self.push(a)
            }
            Pop => self.pop().map(|_| ()),
            Copy => {
                let n = usize::try_from(self.int()?).ok()?;
                if n > self.len || self.len + n > PS_STACK {
                    return None;
                }
                let start = self.len - n;
                for k in 0..n {
                    let v = self.stack[start + k];
                    self.push(v)?;
                }
                Some(())
            }
            Index => {
                let n = usize::try_from(self.int()?).ok()?;
                let v = *self.stack.get(self.len.checked_sub(n + 1)?)?;
                self.push(v)
            }
            Roll => {
                let j = self.int()?;
                let n = usize::try_from(self.int()?).ok()?;
                if n > self.len {
                    return None;
                }
                if n > 0 {
                    let start = self.len - n;
                    let shift = j.rem_euclid(n as i64) as usize;
                    self.stack[start..self.len].rotate_right(shift);
                }
                Some(())
            }
        }
    }
}

fn ps_eval(code: &[PsNode], domain: &[f64], range: &[f64], input: &[f64], out: &mut [f64; MAX_IO]) -> usize {
    let n = (range.len() / 2).min(MAX_IO);
    let mut m = Machine {
        stack: [Val::I(0); PS_STACK],
        len: 0,
        steps: 0,
    };
    for i in 0..domain.len() / 2 {
        let x = clamp(input.get(i).copied().unwrap_or(0.0), domain[2 * i], domain[2 * i + 1]);
        if m.push(Val::R(x)).is_none() {
            break;
        }
    }
    let ok = m.run(code, 0).is_some() && m.len >= n;
    for (i, slot) in out.iter_mut().enumerate().take(n) {
        *slot = if ok {
            m.stack[m.len - n + i].f().unwrap_or(match m.stack[m.len - n + i] {
                Val::B(true) => 1.0,
                _ => 0.0,
            })
        } else {
            0.0
        };
    }
    clamp_range(out, n, Some(range));
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use tools_pdf::{Dict, Stream};

    fn ps(src: &str, domain: &[f64], range: &[f64], input: &[f64]) -> Vec<f64> {
        let code = ps_parse(src.as_bytes()).expect("parses");
        let mut out = [0.0; MAX_IO];
        let n = ps_eval(&code, domain, range, input, &mut out);
        out[..n].to_vec()
    }

    #[test]
    fn postscript_arithmetic() {
        assert_eq!(ps("{ 2 mul 1 add }", &[0.0, 10.0], &[0.0, 100.0], &[3.0]), vec![7.0]);
        assert_eq!(
            ps("{ 7 2 idiv 7 2 mod }", &[0.0, 1.0], &[0.0, 10.0, 0.0, 10.0], &[0.0]),
            vec![3.0, 1.0]
        );
        let v = ps("{ 0 1 atan }", &[0.0, 1.0], &[0.0, 360.0], &[0.0]);
        assert!(v[0].abs() < 1e-9);
        let v = ps("{ 90 sin 0 cos }", &[0.0, 1.0], &[-1.0, 1.0, -1.0, 1.0], &[0.0]);
        assert!((v[0] - 1.0).abs() < 1e-12 && (v[1] - 1.0).abs() < 1e-12);
        assert_eq!(ps("{ 2 3 exp }", &[0.0, 1.0], &[0.0, 100.0], &[0.0]), vec![8.0]);
        assert_eq!(
            ps("{ 1 4 bitshift 16 -2 bitshift }", &[0.0, 1.0], &[0.0, 100.0, 0.0, 100.0], &[0.0]),
            vec![16.0, 4.0]
        );
    }

    #[test]
    fn postscript_stack_and_conditionals() {
        // Clamp to range and the classic "1 - x" tint transform for CMYK.
        assert_eq!(
            ps(
                "{ dup 0 exch 0 exch }",
                &[0.0, 1.0],
                &[0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
                &[0.25]
            ),
            vec![0.25, 0.0, 0.0, 0.25]
        );
        assert_eq!(
            ps("{ dup 0.5 gt { pop 1 } { pop 0 } ifelse }", &[0.0, 1.0], &[0.0, 1.0], &[0.7]),
            vec![1.0]
        );
        assert_eq!(
            ps("{ dup 0.5 gt { pop 1 } { pop 0 } ifelse }", &[0.0, 1.0], &[0.0, 1.0], &[0.2]),
            vec![0.0]
        );
        assert_eq!(ps("{ 1 2 3 3 1 roll }", &[0.0, 1.0], &[0.0; 6], &[0.0])[..], [0.0, 0.0, 0.0]);
        assert_eq!(
            ps("{ pop 1 2 3 3 1 roll }", &[0.0, 1.0], &[0.0, 9.0, 0.0, 9.0, 0.0, 9.0], &[0.0]),
            vec![3.0, 1.0, 2.0]
        );
        assert_eq!(
            ps("{ pop 1 2 2 copy 1 index }", &[0.0, 1.0], &[0.0, 9.0, 0.0, 9.0, 0.0, 9.0], &[0.0]),
            vec![1.0, 2.0, 1.0]
        );
        assert_eq!(ps("{ 3 4 lt true and { 5 } if }", &[0.0, 1.0], &[0.0, 9.0], &[0.0]), vec![5.0]);
        // Underflow and non-boolean conditions give zeros, not panics.
        assert_eq!(ps("{ pop pop pop }", &[0.0, 1.0], &[0.0, 9.0], &[1.0]), vec![0.0]);
        assert_eq!(ps("{ 1 { 2 } if }", &[0.0, 1.0], &[0.0, 9.0], &[1.0]), vec![0.0]);
        assert_eq!(ps("{ 0 div }", &[0.0, 1.0], &[0.0, 9.0], &[1.0]), vec![0.0]);
        assert!(ps_parse(b"1 2 add").is_none());
        assert!(ps_parse(b"{ 1 foo }").is_none());
    }

    #[test]
    fn exponential_and_stitching() {
        let doc = Document::new();
        let f = |pairs: Vec<(&str, Object)>| Function::parse(&doc, &Object::Dict(Dict::from_pairs(pairs))).unwrap();
        let exp = f(vec![
            ("FunctionType", Object::Int(2)),
            ("Domain", Object::numbers(&[0.0, 1.0])),
            ("C0", Object::numbers(&[1.0, 0.0])),
            ("C1", Object::numbers(&[0.0, 1.0])),
            ("N", Object::Int(1)),
        ]);
        let mut out = [0.0; MAX_IO];
        assert_eq!(exp.eval(&[0.25], &mut out), 2);
        assert_eq!(&out[..2], &[0.75, 0.25]);
        let piece = |a: f64, b: f64| {
            Object::Dict(Dict::from_pairs([
                ("FunctionType", Object::Int(2)),
                ("Domain", Object::numbers(&[0.0, 1.0])),
                ("C0", Object::numbers(&[a])),
                ("C1", Object::numbers(&[b])),
                ("N", Object::Int(1)),
            ]))
        };
        let st = f(vec![
            ("FunctionType", Object::Int(3)),
            ("Domain", Object::numbers(&[0.0, 1.0])),
            ("Functions", Object::Array(vec![piece(0.0, 1.0), piece(1.0, 0.0)])),
            ("Bounds", Object::numbers(&[0.5])),
            ("Encode", Object::numbers(&[0.0, 1.0, 0.0, 1.0])),
        ]);
        assert!((st.eval1(0.25) - 0.5).abs() < 1e-12);
        assert!((st.eval1(0.75) - 0.5).abs() < 1e-12);
        assert!((st.eval1(0.5) - 1.0).abs() < 1e-12);
        assert!((st.eval1(2.0) - 0.0).abs() < 1e-12);
    }

    #[test]
    fn sampled_interpolates() {
        let mut doc = Document::new();
        let dict = Dict::from_pairs([
            ("FunctionType", Object::Int(0)),
            ("Domain", Object::numbers(&[0.0, 1.0])),
            ("Range", Object::numbers(&[0.0, 1.0, 0.0, 1.0])),
            ("Size", Object::numbers(&[3.0])),
            ("BitsPerSample", Object::Int(8)),
        ]);
        let r = doc.add(Object::Stream(Stream::new(dict, vec![0u8, 255, 255, 0, 0, 255])));
        let f = Function::parse(&doc, &Object::Ref(r)).unwrap();
        let mut out = [0.0; MAX_IO];
        assert_eq!(f.eval(&[0.25], &mut out), 2);
        assert!((out[0] - 0.5).abs() < 1e-6 && (out[1] - 0.5).abs() < 1e-6, "{:?}", &out[..2]);
        f.eval(&[1.0], &mut out);
        assert!((out[0] - 0.0).abs() < 1e-6 && (out[1] - 1.0).abs() < 1e-6);

        // Two inputs, bilinear.
        let dict = Dict::from_pairs([
            ("FunctionType", Object::Int(0)),
            ("Domain", Object::numbers(&[0.0, 1.0, 0.0, 1.0])),
            ("Range", Object::numbers(&[0.0, 1.0])),
            ("Size", Object::numbers(&[2.0, 2.0])),
            ("BitsPerSample", Object::Int(8)),
        ]);
        let r = doc.add(Object::Stream(Stream::new(dict, vec![0u8, 255, 255, 255])));
        let f = Function::parse(&doc, &Object::Ref(r)).unwrap();
        f.eval(&[0.5, 0.5], &mut out);
        assert!((out[0] - 0.75).abs() < 1e-6);
    }
}
