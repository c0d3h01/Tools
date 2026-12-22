//! Test-only writer of synthetic `.traineddata` files in the on-disk format.
//!
//! Self-contained (it uses no crate types) so integration tests can include
//! it with `#[path]`. It writes exactly the layout the reader documents:
//! little-endian fields, length-prefixed strings, the current weight matrix
//! layout (mode byte with bit 128, doubles) and the component table.
#![allow(dead_code)]

/// A little-endian byte buffer.
#[derive(Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn i8(&mut self, v: i8) -> &mut Self {
        self.0.push(v as u8);
        self
    }
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn f64(&mut self, v: f64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn str(&mut self, s: &str) -> &mut Self {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
        self
    }
    pub fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend_from_slice(b);
        self
    }
}

/// A weight matrix: `rows` outputs by `cols` = inputs + 1 (bias last).
#[derive(Clone, Debug)]
pub enum Mat {
    Float {
        rows: usize,
        cols: usize,
        w: Vec<f64>,
    },
    /// int8 weights and the stored per-row scale (max |weight| / 127).
    Int {
        rows: usize,
        cols: usize,
        w: Vec<i8>,
        scales: Vec<f64>,
    },
}

impl Mat {
    pub fn float(rows: usize, cols: usize, w: &[f64]) -> Mat {
        assert_eq!(w.len(), rows * cols);
        Mat::Float { rows, cols, w: w.to_vec() }
    }

    /// Quantises float weights per row the way int conversion does.
    pub fn quantise(rows: usize, cols: usize, w: &[f64]) -> Mat {
        assert_eq!(w.len(), rows * cols);
        let mut q = Vec::with_capacity(w.len());
        let mut scales = Vec::with_capacity(rows);
        for r in 0..rows {
            let row = &w[r * cols..(r + 1) * cols];
            let max = row.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let scale = max / 127.0;
            scales.push(scale);
            let s = if scale == 0.0 { 1.0 } else { scale };
            q.extend(row.iter().map(|v| (v / s).round() as i8));
        }
        Mat::Int { rows, cols, w: q, scales }
    }

    pub fn rows(&self) -> usize {
        match self {
            Mat::Float { rows, .. } | Mat::Int { rows, .. } => *rows,
        }
    }

    pub fn cols(&self) -> usize {
        match self {
            Mat::Float { cols, .. } | Mat::Int { cols, .. } => *cols,
        }
    }

    /// The real-valued weights this matrix stands for.
    pub fn values(&self) -> Vec<f64> {
        match self {
            Mat::Float { w, .. } => w.clone(),
            Mat::Int { cols, w, scales, .. } => w.iter().enumerate().map(|(i, &v)| v as f64 * scales[i / cols]).collect(),
        }
    }

    pub fn write(&self, b: &mut Bytes) {
        match self {
            Mat::Float { rows, cols, w } => {
                b.u8(128).i32(*rows as i32).i32(*cols as i32).f64(0.0);
                for v in w {
                    b.f64(*v);
                }
            }
            Mat::Int { rows, cols, w, scales } => {
                b.u8(128 | 1).i32(*rows as i32).i32(*cols as i32).i8(0);
                for v in w {
                    b.i8(*v);
                }
                b.u32(scales.len() as u32);
                for s in scales {
                    b.f64(*s);
                }
            }
        }
    }
}

/// A network layer description.
#[derive(Clone, Debug)]
pub enum Net {
    Input {
        h: i32,
        w: i32,
        d: i32,
    },
    /// Series, Parallel, ParBidiLSTM, RTLReversed, TTBReversed, XYTranspose ...
    Plumb {
        ty: &'static str,
        children: Vec<Net>,
    },
    Convolve {
        ni: usize,
        hx: i32,
        hy: i32,
    },
    Maxpool {
        ni: usize,
        x: i32,
        y: i32,
    },
    Reconfig {
        ni: usize,
        x: i32,
        y: i32,
    },
    /// Tanh, Logistic, Relu, Linear, Softmax ...
    Fc {
        ty: &'static str,
        ni: usize,
        no: usize,
        w: Mat,
    },
    /// LSTM, SummLSTM, LSTMSoftmax, LSTMBinarySoftmax. Gates in file order.
    Lstm {
        ty: &'static str,
        ni: usize,
        no: usize,
        na: usize,
        gates: Vec<Mat>,
        softmax: Option<Box<Net>>,
    },
}

impl Net {
    pub fn series(children: Vec<Net>) -> Net {
        Net::Plumb { ty: "Series", children }
    }

    pub fn ni(&self) -> usize {
        match self {
            Net::Input { h, d, .. } => {
                if *h == 1 {
                    *d as usize
                } else {
                    *h as usize
                }
            }
            Net::Plumb { children, .. } => children[0].ni(),
            Net::Convolve { ni, .. } | Net::Maxpool { ni, .. } | Net::Reconfig { ni, .. } | Net::Fc { ni, .. } | Net::Lstm { ni, .. } => {
                *ni
            }
        }
    }

    pub fn no(&self) -> usize {
        match self {
            Net::Input { d, .. } => *d as usize,
            Net::Plumb { ty, children } => match *ty {
                "Series" => children.last().unwrap().no(),
                "RTLReversed" | "TTBReversed" | "XYTranspose" => children[0].no(),
                _ => children.iter().map(Net::no).sum(),
            },
            Net::Convolve { ni, hx, hy } => ni * (2 * *hx as usize + 1) * (2 * *hy as usize + 1),
            Net::Maxpool { ni, .. } => *ni,
            Net::Reconfig { ni, x, y } => ni * (*x * *y) as usize,
            Net::Fc { no, .. } | Net::Lstm { no, .. } => *no,
        }
    }

    fn ty(&self) -> &'static str {
        match self {
            Net::Input { .. } => "Input",
            Net::Plumb { ty, .. } | Net::Fc { ty, .. } | Net::Lstm { ty, .. } => ty,
            Net::Convolve { .. } => "Convolve",
            Net::Maxpool { .. } => "Maxpool",
            Net::Reconfig { .. } => "Reconfig",
        }
    }

    pub fn write(&self, b: &mut Bytes) {
        b.i8(0)
            .str(self.ty())
            .i8(0)
            .i8(0)
            .i32(0)
            .i32(self.ni() as i32)
            .i32(self.no() as i32)
            .i32(0)
            .str("layer");
        match self {
            Net::Input { h, w, d } => {
                b.i32(1).i32(*h).i32(*w).i32(*d).i32(0);
            }
            Net::Plumb { children, .. } => {
                b.u32(children.len() as u32);
                for c in children {
                    c.write(b);
                }
            }
            Net::Convolve { hx, hy, .. } => {
                b.i32(*hx).i32(*hy);
            }
            Net::Maxpool { x, y, .. } | Net::Reconfig { x, y, .. } => {
                b.i32(*x).i32(*y);
            }
            Net::Fc { w, .. } => w.write(b),
            Net::Lstm { na, gates, softmax, .. } => {
                b.i32(*na as i32);
                for g in gates {
                    g.write(b);
                }
                if let Some(s) = softmax {
                    s.write(b);
                }
            }
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut b = Bytes::default();
        self.write(&mut b);
        b.0
    }
}

/// One character set line: text, property bits, script, direction.
pub fn unicharset_text(chars: &[(&str, u32, &str, u32)]) -> String {
    let mut s = format!("{}\n", chars.len());
    for (i, (text, props, script, dir)) in chars.iter().enumerate() {
        let t = if *text == " " { "NULL" } else { text };
        s.push_str(&format!(
            "{t} {props:x} 0,255,0,255,0,0,0,0,0,0 {script} {i} {dir} {i} {t}\t# {t}\n"
        ));
    }
    s
}

/// The serialized recoder: one code sequence per character.
pub fn recoder_bytes(codes: &[Vec<i32>]) -> Vec<u8> {
    let mut b = Bytes::default();
    b.u32(codes.len() as u32);
    for c in codes {
        b.i8(1).i32(c.len() as i32);
        for v in c {
            b.i32(*v);
        }
    }
    b.0
}

/// The network component. With `inline`, the character set text and (when
/// recoding) the recoder are stored inside it.
pub fn lstm_component(net: &Net, spec: &str, flags: i32, null_char: i32, inline: Option<(&str, Option<&[u8]>)>) -> Vec<u8> {
    let mut b = Bytes::default();
    net.write(&mut b);
    if let Some((set, _)) = inline {
        b.raw(set.as_bytes());
    }
    b.str(spec)
        .i32(flags)
        .i32(100)
        .i32(100)
        .i32(null_char)
        .f32(0.999)
        .f32(0.001)
        .f32(0.5);
    if let Some((_, Some(rec))) = inline {
        b.raw(rec);
    }
    b.0
}

/// A container with the given `(component index, bytes)` entries; every
/// other slot of the 24 is -1.
pub fn container(entries: &[(usize, Vec<u8>)]) -> Vec<u8> {
    let n = 24usize;
    let mut offsets = vec![-1i64; n];
    let mut body = Vec::new();
    let header = 4 + 8 * n;
    let mut sorted: Vec<&(usize, Vec<u8>)> = entries.iter().collect();
    sorted.sort_by_key(|e| e.0);
    for (i, data) in sorted {
        offsets[*i] = (header + body.len()) as i64;
        body.extend_from_slice(data);
    }
    let mut b = Bytes::default();
    b.u32(n as u32);
    for o in offsets {
        b.i64(o);
    }
    b.raw(&body);
    b.0
}

/// A small deterministic PRNG (xorshift64*).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [-1, 1).
    pub fn sym(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub fn vec(&mut self, n: usize, amp: f64) -> Vec<f64> {
        (0..n).map(|_| self.sym() * amp).collect()
    }
}
