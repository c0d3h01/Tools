//! The forward pass of the line recognition network.
//!
//! A line image becomes a `width x height x 1` tensor; each layer maps a
//! tensor to the next, and the last one gives a probability for every output
//! code at every timestep. In int mode (the `best_int` files) activations
//! between layers are int8 values quantised by 127, weights are int8 with a
//! per-row scale, and products are summed in 32-bit integers, as the format
//! expects; the softmax outputs stay float.

mod math;
mod tensor;

pub use math::{logistic, softmax_in_place, tanh};
pub use tensor::{quantise, Tensor, TensorData};

use crate::error::{corrupt, Result};
use crate::model::{InputShape, Layer, LstmLayer, Model, Network, NetworkType, WeightMatrix};
use math::{mat_vec, Convert, Vector};

/// Largest absolute LSTM cell state.
const STATE_CLIP: f32 = 100.0;

/// Builds the network input from a greyscale line image already scaled to
/// the network's input height: pixel values are mapped so the line's black
/// level is -1 and its white level is +1, then quantised in int mode.
///
/// The black and white levels come from the middle row: the 25th percentile
/// of its local minima and the 75th percentile of its local maxima.
pub fn prepare_input(grey: &[u8], width: usize, height: usize, shape: InputShape, int: bool) -> Tensor {
    let depth = shape.depth.max(1) as usize;
    let (black, white) = if depth == 3 {
        (0.0, 255.0)
    } else {
        black_white(grey, width, height)
    };
    let mut contrast = (white - black) / 2.0;
    if contrast <= 0.0 {
        contrast = 1.0;
    }
    let mut t = Tensor::zeros(width, height, depth, int);
    let mut px = vec![0.0f32; depth];
    for i in 0..width * height {
        let v = (grey[i] as f32 - black) / contrast - 1.0;
        px.iter_mut().for_each(|p| *p = v);
        match &mut t.data {
            TensorData::Int(d) => {
                for (k, &p) in px.iter().enumerate() {
                    // Pixels are scaled by 128, not 127, before clipping.
                    d[i * depth + k] = ((p * 128.0).round()).clamp(-127.0, 127.0) as i8;
                }
            }
            TensorData::Float(d) => d[i * depth..(i + 1) * depth].copy_from_slice(&px),
        }
    }
    t
}

/// The black and white levels of a line image (see [`prepare_input`]).
pub fn black_white(grey: &[u8], width: usize, height: usize) -> (f32, f32) {
    let mut mins = [0u32; 256];
    let mut maxes = [0u32; 256];
    if width >= 3 && height > 0 {
        let row = &grey[(height / 2) * width..(height / 2 + 1) * width];
        for w in row.windows(3) {
            let (prev, curr, next) = (w[0], w[1], w[2]);
            if (curr < prev && curr <= next) || (curr <= prev && curr < next) {
                mins[curr as usize] += 1;
            }
            if (curr > prev && curr >= next) || (curr >= prev && curr > next) {
                maxes[curr as usize] += 1;
            }
        }
    }
    if mins.iter().all(|&c| c == 0) {
        mins[0] = 1;
    }
    if maxes.iter().all(|&c| c == 0) {
        maxes[255] = 1;
    }
    (percentile(&mins, 0.25), percentile(&maxes, 0.75))
}

/// The interpolated percentile of a 256-bucket histogram.
fn percentile(hist: &[u32; 256], frac: f64) -> f32 {
    let total: u32 = hist.iter().sum();
    let target = ((frac * total as f64).round() as i64).clamp(1, total as i64);
    let mut sum = 0i64;
    let mut index = 0usize;
    while index < 256 && sum < target {
        sum += hist[index] as i64;
        index += 1;
    }
    if index == 0 {
        return 0.0;
    }
    (index as f64 - (sum - target) as f64 / hist[index - 1].max(1) as f64) as f32
}

/// Runs the model's network on a prepared input; returns `width / x_scale`
/// timesteps of probabilities (one row, `num_outputs` features).
pub fn forward(model: &Model, input: &Tensor) -> Result<Tensor> {
    let mut conv = Convert::default();
    let out = run(model.network(), input, &mut conv)?;
    if out.height != 1 || out.depth != model.num_outputs() {
        return Err(corrupt("the network's output is not one row of probabilities"));
    }
    Ok(out)
}

/// Runs one layer (and its children).
pub(crate) fn run(net: &Network, input: &Tensor, conv: &mut Convert) -> Result<Tensor> {
    let functional = !matches!(net.layer, Layer::Input(_) | Layer::Plumbing(_));
    if functional && input.depth != net.ni {
        return Err(corrupt(format!(
            "the layer {} expects {} features but got {}",
            net.name, net.ni, input.depth
        )));
    }
    use NetworkType as T;
    match &net.layer {
        Layer::Input(_) => Ok(input.clone()),
        Layer::Plumbing(stack) => match net.kind {
            T::Series => {
                let mut cur = run(&stack[0], input, conv)?;
                for layer in &stack[1..] {
                    cur = run(layer, &cur, conv)?;
                }
                Ok(cur)
            }
            T::XReversed => Ok(run(&stack[0], &input.x_reversed(), conv)?.x_reversed()),
            T::YReversed => Ok(run(&stack[0], &input.y_reversed(), conv)?.y_reversed()),
            T::XyTranspose => Ok(run(&stack[0], &input.transposed(), conv)?.transposed()),
            _ => parallel(net, stack, input, conv),
        },
        Layer::Convolve { half_x, half_y } => Ok(convolve(input, *half_x, *half_y)),
        Layer::Reconfig { x_scale, y_scale } => Ok(if net.kind == T::Maxpool {
            maxpool(input, *x_scale, *y_scale)
        } else {
            reconfig(input, *x_scale, *y_scale)
        }),
        Layer::FullyConnected(w) => Ok(fully_connected(net.kind, w, input, conv)),
        Layer::Lstm(l) => lstm(net, l, input, conv),
    }
}

fn parallel(net: &Network, stack: &[Network], input: &Tensor, conv: &mut Convert) -> Result<Tensor> {
    let outs = stack.iter().map(|l| run(l, input, conv)).collect::<Result<Vec<_>>>()?;
    let first = &outs[0];
    if outs.iter().any(|o| o.width != first.width || o.height != first.height) {
        return Err(corrupt(format!("the parallel layers of {} produce different sizes", net.name)));
    }
    let int = outs.iter().all(Tensor::is_int);
    let mut out = Tensor::zeros(first.width, first.height, net.no, int);
    for t in 0..first.len() {
        let mut at = 0;
        for o in &outs {
            out.copy_from(t, at, o, t, o.depth);
            at += o.depth;
        }
    }
    Ok(out)
}

/// Stacks each (2hx+1) x (2hy+1) neighbourhood: x outer, y inner, zeros
/// outside the image.
fn convolve(input: &Tensor, hx: usize, hy: usize) -> Tensor {
    let ni = input.depth;
    let (w, h) = (input.width as isize, input.height as isize);
    let mut out = Tensor::zeros(input.width, input.height, ni * (2 * hx + 1) * (2 * hy + 1), input.is_int());
    for y in 0..h {
        for x in 0..w {
            let t = (y * w + x) as usize;
            let mut at = 0;
            for dx in -(hx as isize)..=hx as isize {
                for dy in -(hy as isize)..=hy as isize {
                    let (sx, sy) = (x + dx, y + dy);
                    if sx >= 0 && sx < w && sy >= 0 && sy < h {
                        out.copy_from(t, at, input, (sy * w + sx) as usize, ni);
                    }
                    at += ni;
                }
            }
        }
    }
    out
}

/// The feature-wise maximum over `xs` by `ys` rectangles.
fn maxpool(input: &Tensor, xs: usize, ys: usize) -> Tensor {
    let (ow, oh, d) = (input.width / xs, input.height / ys, input.depth);
    let mut out = Tensor::zeros(ow, oh, d, input.is_int());
    for oy in 0..oh {
        for ox in 0..ow {
            let t = oy * ow + ox;
            let src = |dx: usize, dy: usize| ((oy * ys + dy) * input.width + ox * xs + dx) * d;
            match (&mut out.data, &input.data) {
                (TensorData::Int(o), TensorData::Int(i)) => {
                    let o = &mut o[t * d..(t + 1) * d];
                    o.copy_from_slice(&i[src(0, 0)..src(0, 0) + d]);
                    for dx in 0..xs {
                        for dy in 0..ys {
                            let s = src(dx, dy);
                            for (a, &b) in o.iter_mut().zip(&i[s..s + d]) {
                                *a = (*a).max(b);
                            }
                        }
                    }
                }
                (TensorData::Float(o), TensorData::Float(i)) => {
                    let o = &mut o[t * d..(t + 1) * d];
                    o.copy_from_slice(&i[src(0, 0)..src(0, 0) + d]);
                    for dx in 0..xs {
                        for dy in 0..ys {
                            let s = src(dx, dy);
                            for (a, &b) in o.iter_mut().zip(&i[s..s + d]) {
                                if b > *a {
                                    *a = b;
                                }
                            }
                        }
                    }
                }
                _ => unreachable!("maxpool keeps the input's form"),
            }
        }
    }
    out
}

/// Stacks `xs` by `ys` rectangles into depth: x outer, y inner.
fn reconfig(input: &Tensor, xs: usize, ys: usize) -> Tensor {
    let (ow, oh, d) = (input.width / xs, input.height / ys, input.depth);
    let mut out = Tensor::zeros(ow, oh, d * xs * ys, input.is_int());
    for oy in 0..oh {
        for ox in 0..ow {
            for dx in 0..xs {
                for dy in 0..ys {
                    let s = (oy * ys + dy) * input.width + ox * xs + dx;
                    out.copy_from(oy * ow + ox, (dx * ys + dy) * d, input, s, d);
                }
            }
        }
    }
    out
}

/// Applies a fully connected layer's activation in place.
fn activate(kind: NetworkType, v: &mut [f32]) {
    match kind {
        NetworkType::Tanh => math::tanh_in_place(v),
        NetworkType::Logistic => math::logistic_in_place(v),
        NetworkType::PosClip => v.iter_mut().for_each(|x| *x = x.clamp(0.0, 1.0)),
        NetworkType::SymClip => v.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0)),
        NetworkType::Relu => v.iter_mut().for_each(|x| *x = x.max(0.0)),
        NetworkType::Softmax | NetworkType::SoftmaxNoCtc => softmax_in_place(v),
        _ => {}
    }
}

fn is_softmax(kind: NetworkType) -> bool {
    matches!(kind, NetworkType::Softmax | NetworkType::SoftmaxNoCtc)
}

fn fully_connected(kind: NetworkType, w: &WeightMatrix, input: &Tensor, conv: &mut Convert) -> Tensor {
    let mut out = Tensor::zeros(input.width, input.height, w.rows, input.is_int() && !is_softmax(kind));
    let mut line = vec![0.0f32; w.rows];
    let d = input.depth;
    for t in 0..input.len() {
        let x = match &input.data {
            TensorData::Int(v) => Vector::Int(&v[t * d..(t + 1) * d]),
            TensorData::Float(v) => Vector::Float(&v[t * d..(t + 1) * d]),
        };
        mat_vec(w, x, &mut line, conv);
        activate(kind, &mut line);
        out.write(t, &line);
    }
    out
}

/// The gate input vector of an LSTM in the form its weights want.
enum Source {
    Int(Vec<i8>),
    Float(Vec<f32>),
}

impl Source {
    fn put(&mut self, at: usize, v: &[f32]) {
        match self {
            Source::Int(s) => s[at..at + v.len()].iter_mut().zip(v).for_each(|(o, &f)| *o = quantise(f)),
            Source::Float(s) => s[at..at + v.len()].copy_from_slice(v),
        }
    }

    fn vector(&self) -> Vector<'_> {
        match self {
            Source::Int(s) => Vector::Int(s),
            Source::Float(s) => Vector::Float(s),
        }
    }
}

/// The arg-max of `v` written in binary into its first `nf` entries.
fn code_in_binary(v: &mut [f32], nf: usize) {
    if nf == 0 || v.len() < nf {
        return;
    }
    let mut index = 0;
    for i in 1..v.len() {
        if v[i] > v[index] {
            index = i;
        }
    }
    for (i, x) in v[..nf].iter_mut().enumerate() {
        *x = if index & (1 << i) != 0 { 1.0 } else { 0.0 };
    }
}

fn lstm(net: &Network, l: &LstmLayer, input: &Tensor, conv: &mut Convert) -> Result<Tensor> {
    let (w, h) = (input.width, input.height);
    let (ni, ns, nf, no) = (net.ni, l.ns, l.nf, net.no);
    let summary = net.kind == NetworkType::LstmSummary;
    let int = input.is_int();
    let mut out = Tensor::zeros(if summary { 1 } else { w }, h, no, int && l.softmax.is_none());
    let mut gates: Vec<Vec<f32>> = vec![vec![0.0; ns]; l.gates.len()];
    let mut state = vec![0.0f32; ns];
    let mut output = vec![0.0f32; ns];
    let row_len = if l.is_2d { w * ns } else { 0 };
    let mut row_states = vec![0.0f32; row_len];
    let mut row_outputs = vec![0.0f32; row_len];
    let mut soft = vec![0.0f32; if l.softmax.is_some() { no } else { 0 }];
    let mut soft_in = vec![0i8; ns];
    let mut src = if int {
        Source::Int(vec![0; l.na])
    } else {
        Source::Float(vec![0.0; l.na])
    };
    let mut tmp = vec![0.0f32; ni];
    for y in 0..h {
        for x in 0..w {
            let t = y * w + x;
            match &mut src {
                Source::Int(s) => input.read_int(t, &mut s[..ni]),
                Source::Float(s) => {
                    input.read(t, &mut tmp);
                    s[..ni].copy_from_slice(&tmp);
                }
            }
            if nf > 0 {
                src.put(ni, &soft[..nf]);
            }
            src.put(ni + nf, &output);
            if l.is_2d {
                src.put(ni + nf + ns, &row_outputs[x * ns..(x + 1) * ns]);
            }
            for (g, line) in l.gates.iter().zip(gates.iter_mut()) {
                mat_vec(g, src.vector(), line, conv);
            }
            math::tanh_in_place(&mut gates[0]);
            for line in &mut gates[1..] {
                math::logistic_in_place(line);
            }
            let (ci, gi, gf, go) = (&gates[0], &gates[1], &gates[2], &gates[3]);
            for i in 0..ns {
                state[i] *= gf[i];
            }
            if l.is_2d && y > 0 {
                let gfs = &gates[4];
                for i in 0..ns {
                    if gf[i] < gfs[i] {
                        state[i] = gfs[i] * row_states[x * ns + i];
                    }
                }
            }
            for i in 0..ns {
                state[i] = (state[i] + ci[i] * gi[i]).clamp(-STATE_CLIP, STATE_CLIP);
                output[i] = tanh(state[i]) * go[i];
            }
            if let Some(sm) = &l.softmax {
                let Layer::FullyConnected(sw) = &sm.layer else {
                    return Err(corrupt("an LSTM's output layer is not fully connected"));
                };
                if int {
                    soft_in.iter_mut().zip(&output).for_each(|(o, &f)| *o = quantise(f));
                    mat_vec(sw, Vector::Int(&soft_in), &mut soft, conv);
                } else {
                    mat_vec(sw, Vector::Float(&output), &mut soft, conv);
                }
                activate(sm.kind, &mut soft);
                out.write(t, &soft);
                if net.kind == NetworkType::LstmSoftmaxEncoded {
                    code_in_binary(&mut soft, nf);
                }
            } else if summary {
                if x + 1 == w {
                    out.write(y, &output);
                }
            } else {
                out.write(t, &output);
            }
            if l.is_2d {
                row_states[x * ns..(x + 1) * ns].copy_from_slice(&state);
                row_outputs[x * ns..(x + 1) * ns].copy_from_slice(&output);
            }
            if x + 1 == w {
                state.iter_mut().for_each(|v| *v = 0.0);
                output.iter_mut().for_each(|v| *v = 0.0);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
