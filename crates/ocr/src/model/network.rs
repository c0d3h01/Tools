//! The serialized recognition network.
//!
//! Every layer starts with the same header:
//!
//! ```text
//! i8   type            0, then the type as a string (current writers), or
//!                      the type number directly (older writers)
//! [string type name]   only when the byte above is 0
//! i8   training state  1 = training enabled (extra training data follows)
//! i8   needs backprop
//! i32  network flags   64 = per-layer learning rates, 128 = Adam
//! i32  ni, i32 no      input and output feature counts
//! i32  num weights
//! string name
//! ```
//!
//! A string is a u32 byte length followed by the bytes. The header is
//! followed by the layer's own fields, described on each [`Layer`] variant.

use super::reader::Reader;
use crate::error::{corrupt, Error, Result};

/// Deepest nesting of layers accepted.
const MAX_DEPTH: usize = 64;
/// Most layers inside one series or parallel layer.
const MAX_STACK: usize = 256;
/// Largest number of weights (all matrices together) accepted.
const MAX_WEIGHTS: usize = 256 << 20;
/// Largest feature count of a layer.
const MAX_FEATURES: usize = 65_535;
/// Largest convolution or pooling window half-size / factor.
const MAX_WINDOW: i32 = 64;

/// Network flag: the series and parallel layers carry learning rates.
const NF_LAYER_SPECIFIC_LR: i32 = 64;
/// Weight matrix mode: int8 weights.
const W_INT8: u8 = 1;
/// Weight matrix mode: Adam training data follows (training files only).
const W_ADAM: u8 = 4;
/// Weight matrix mode: the current (double-precision) layout.
const W_DOUBLE: u8 = 128;
/// Most unused scales a weight matrix may carry after its rows.
const MAX_SCALE_PADDING: usize = 64;

/// Layer types, numbered as in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum NetworkType {
    None,
    Input,
    Convolve,
    Maxpool,
    Parallel,
    Replicated,
    ParBidiLstm,
    DepParUdLstm,
    Par2dLstm,
    Series,
    Reconfig,
    XReversed,
    YReversed,
    XyTranspose,
    Lstm,
    LstmSummary,
    Logistic,
    PosClip,
    SymClip,
    Tanh,
    Relu,
    Linear,
    Softmax,
    SoftmaxNoCtc,
    LstmSoftmax,
    LstmSoftmaxEncoded,
    TensorFlow,
}

impl NetworkType {
    /// Every type, by number.
    pub const ALL: [NetworkType; 27] = [
        NetworkType::None,
        NetworkType::Input,
        NetworkType::Convolve,
        NetworkType::Maxpool,
        NetworkType::Parallel,
        NetworkType::Replicated,
        NetworkType::ParBidiLstm,
        NetworkType::DepParUdLstm,
        NetworkType::Par2dLstm,
        NetworkType::Series,
        NetworkType::Reconfig,
        NetworkType::XReversed,
        NetworkType::YReversed,
        NetworkType::XyTranspose,
        NetworkType::Lstm,
        NetworkType::LstmSummary,
        NetworkType::Logistic,
        NetworkType::PosClip,
        NetworkType::SymClip,
        NetworkType::Tanh,
        NetworkType::Relu,
        NetworkType::Linear,
        NetworkType::Softmax,
        NetworkType::SoftmaxNoCtc,
        NetworkType::LstmSoftmax,
        NetworkType::LstmSoftmaxEncoded,
        NetworkType::TensorFlow,
    ];

    /// The type names used in files, by number.
    pub const NAMES: [&'static str; 27] = [
        "Invalid",
        "Input",
        "Convolve",
        "Maxpool",
        "Parallel",
        "Replicated",
        "ParBidiLSTM",
        "DepParUDLSTM",
        "Par2dLSTM",
        "Series",
        "Reconfig",
        "RTLReversed",
        "TTBReversed",
        "XYTranspose",
        "LSTM",
        "SummLSTM",
        "Logistic",
        "LinLogistic",
        "LinTanh",
        "Tanh",
        "Relu",
        "Linear",
        "Softmax",
        "SoftmaxNoCTC",
        "LSTMSoftmax",
        "LSTMBinarySoftmax",
        "TensorFlow",
    ];

    /// The name used in files.
    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// The type with this file name.
    pub fn from_name(name: &str) -> Option<NetworkType> {
        Self::NAMES.iter().position(|&n| n == name).map(|i| Self::ALL[i])
    }
}

/// The input image shape a network expects (`[batch, height, width, depth]`;
/// 0 means "any").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputShape {
    /// Batch size (1 in practice).
    pub batch: i32,
    /// Line image height in pixels.
    pub height: i32,
    /// Line image width (0: any).
    pub width: i32,
    /// Channels: 1 for grey, 3 for colour.
    pub depth: i32,
    /// Loss type used in training (not used for recognition).
    pub loss_type: i32,
}

/// The weights of a layer, as `rows` outputs by `cols` inputs where the last
/// column is the bias.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightMatrix {
    /// Number of outputs.
    pub rows: usize,
    /// Number of inputs plus one for the bias.
    pub cols: usize,
    /// The values.
    pub weights: Weights,
}

/// Weight values.
#[derive(Debug, Clone, PartialEq)]
pub enum Weights {
    /// 32-bit floats, row-major (stored as doubles in current files).
    Float(Vec<f32>),
    /// 8-bit integers, row-major, with one scale per row. A row's real
    /// weights are `w * scale * 127`, so a dot product with inputs quantised
    /// by 127 is `(sum(w * x) + bias * 127) * scale`.
    Int {
        /// The int8 weights.
        w: Vec<i8>,
        /// Per-row scale, already divided by 127 (`max |weight| / 127^2`).
        scales: Vec<f32>,
    },
}

impl WeightMatrix {
    /// Whether the weights are int8.
    pub fn is_int(&self) -> bool {
        matches!(self.weights, Weights::Int { .. })
    }

    /// Number of inputs (excluding the bias).
    pub fn inputs(&self) -> usize {
        self.cols - 1
    }
}

/// The weights and sizes of an LSTM layer.
#[derive(Debug, Clone, PartialEq)]
pub struct LstmLayer {
    /// Number of cells (state size).
    pub ns: usize,
    /// Gate input size: inputs, softmax feedback, recurrent outputs (and the
    /// row above's outputs in 2-D).
    pub na: usize,
    /// Softmax feedback size (0 unless the layer has a built-in softmax).
    pub nf: usize,
    /// Whether the layer runs in two dimensions (with a second forget gate).
    pub is_2d: bool,
    /// Gate weights in file order: cell input, input gate, forget gate,
    /// output gate, and the second forget gate in 2-D.
    pub gates: Vec<WeightMatrix>,
    /// The built-in output layer of softmax LSTMs.
    pub softmax: Option<Box<Network>>,
}

/// What a layer does, with its own fields.
#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    /// The input image (`5 x i32`: batch, height, width, depth, loss type).
    Input(InputShape),
    /// Series, parallel and reversed layers: `u32 count` and that many
    /// layers, then (with flag 64) the learning rates as `u32 count, f32[]`.
    Plumbing(Vec<Network>),
    /// A sliding window that stacks each neighbourhood's features
    /// (`i32 half_x, i32 half_y`); no weights.
    Convolve {
        /// Half window width.
        half_x: usize,
        /// Half window height.
        half_y: usize,
    },
    /// Max pooling or stacking of `x_scale` by `y_scale` rectangles
    /// (`i32 x_scale, i32 y_scale`).
    Reconfig {
        /// Horizontal reduction.
        x_scale: usize,
        /// Vertical reduction.
        y_scale: usize,
    },
    /// A fully connected layer: one weight matrix.
    FullyConnected(WeightMatrix),
    /// An LSTM: `i32 na`, then the gate matrices, then the built-in softmax
    /// layer for softmax LSTMs.
    Lstm(Box<LstmLayer>),
}

/// One layer of the network, with its children.
#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    /// The layer type.
    pub kind: NetworkType,
    /// The layer name (informational).
    pub name: String,
    /// Number of input features.
    pub ni: usize,
    /// Number of output features.
    pub no: usize,
    /// The layer's own data.
    pub layer: Layer,
}

struct Budget {
    weights: usize,
}

impl Network {
    /// Reads a network (with all its children) from `data`; returns it and
    /// the number of bytes it took.
    pub fn parse(data: &[u8], swap: bool) -> Result<(Network, usize)> {
        let mut r = Reader::new(data, swap);
        let net = Self::read(&mut r)?;
        Ok((net, r.position()))
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Network> {
        let mut budget = Budget { weights: 0 };
        read_network(r, 0, &mut budget)
    }

    /// The children of a series, parallel or reversed layer.
    pub fn children(&self) -> &[Network] {
        match &self.layer {
            Layer::Plumbing(s) => s,
            _ => &[],
        }
    }

    /// The input shape, found in the first layer of the first series.
    pub fn input_shape(&self) -> Option<InputShape> {
        match &self.layer {
            Layer::Input(s) => Some(*s),
            Layer::Plumbing(s) => s.first().and_then(Network::input_shape),
            _ => None,
        }
    }

    /// How many input columns make one output timestep.
    pub fn x_scale(&self) -> usize {
        match &self.layer {
            Layer::Reconfig { x_scale, .. } => *x_scale,
            Layer::Plumbing(s) if self.kind == NetworkType::Series => s.iter().map(Network::x_scale).product(),
            Layer::Plumbing(s) => s.first().map_or(1, Network::x_scale),
            _ => 1,
        }
    }

    /// Whether the network's final output is a probability distribution.
    pub fn ends_in_softmax(&self) -> bool {
        match &self.layer {
            Layer::FullyConnected(_) => matches!(self.kind, NetworkType::Softmax | NetworkType::SoftmaxNoCtc),
            Layer::Lstm(l) => l.softmax.is_some(),
            Layer::Plumbing(s) if self.kind == NetworkType::Series => s.last().is_some_and(Network::ends_in_softmax),
            Layer::Plumbing(s)
                if matches!(
                    self.kind,
                    NetworkType::XReversed | NetworkType::YReversed | NetworkType::XyTranspose
                ) =>
            {
                s.first().is_some_and(Network::ends_in_softmax)
            }
            _ => false,
        }
    }

    /// Whether every weight matrix is int8.
    pub fn is_int(&self) -> bool {
        match &self.layer {
            Layer::FullyConnected(w) => w.is_int(),
            Layer::Lstm(l) => l.gates.iter().all(WeightMatrix::is_int) && l.softmax.as_ref().is_none_or(|s| s.is_int()),
            Layer::Plumbing(s) => s.iter().all(Network::is_int),
            _ => true,
        }
    }

    /// Total number of weights.
    pub fn weight_count(&self) -> usize {
        match &self.layer {
            Layer::FullyConnected(w) => w.rows * w.cols,
            Layer::Lstm(l) => l.gates.iter().map(|w| w.rows * w.cols).sum::<usize>() + l.softmax.as_ref().map_or(0, |s| s.weight_count()),
            Layer::Plumbing(s) => s.iter().map(Network::weight_count).sum(),
            _ => 0,
        }
    }
}

fn features(v: i32, what: &str) -> Result<usize> {
    if v < 0 || v as usize > MAX_FEATURES {
        return Err(corrupt(format!("a network layer has {v} {what}")));
    }
    Ok(v as usize)
}

fn read_network(r: &mut Reader<'_>, depth: usize, budget: &mut Budget) -> Result<Network> {
    if depth > MAX_DEPTH {
        return Err(corrupt("its network is nested too deeply"));
    }
    let code = r.i8("a network layer type")?;
    let kind = if code == 0 {
        let name = r.string("a network layer type")?;
        NetworkType::from_name(&name).ok_or_else(|| corrupt(format!("it has an unknown network layer type {name:?}")))?
    } else {
        *NetworkType::ALL
            .get(code as usize)
            .filter(|_| code > 0)
            .ok_or_else(|| corrupt(format!("it has an unknown network layer type {code}")))?
    };
    let training = r.i8("a network layer header")? == 1;
    let _needs_backprop = r.i8("a network layer header")?;
    let flags = r.i32("a network layer header")?;
    let ni = features(r.i32("a network layer header")?, "inputs")?;
    let no = features(r.i32("a network layer header")?, "outputs")?;
    let _num_weights = r.i32("a network layer header")?;
    let name = r.string("a network layer name")?;
    use NetworkType as T;
    let (layer, ni, no) = match kind {
        T::Input => {
            let mut v = [0i32; 5];
            for x in &mut v {
                *x = r.i32("the input shape")?;
            }
            let shape = InputShape {
                batch: v[0],
                height: v[1],
                width: v[2],
                depth: v[3],
                loss_type: v[4],
            };
            if !(0..=1024).contains(&shape.height) || !(0..=4).contains(&shape.depth) || shape.width < 0 {
                return Err(Error::Unsupported(format!(
                    "an input shape of height {} and depth {}",
                    shape.height, shape.depth
                )));
            }
            (Layer::Input(shape), ni, no)
        }
        T::Convolve => {
            let hx = r.i32("a convolution")?;
            let hy = r.i32("a convolution")?;
            if !(0..=MAX_WINDOW).contains(&hx) || !(0..=MAX_WINDOW).contains(&hy) {
                return Err(corrupt("a convolution has an impossible window"));
            }
            let (hx, hy) = (hx as usize, hy as usize);
            let no = ni * (2 * hx + 1) * (2 * hy + 1);
            if no > MAX_FEATURES {
                return Err(corrupt("a convolution has too many outputs"));
            }
            (Layer::Convolve { half_x: hx, half_y: hy }, ni, no)
        }
        T::Maxpool | T::Reconfig => {
            let x = r.i32("a pooling layer")?;
            let y = r.i32("a pooling layer")?;
            if !(1..=MAX_WINDOW).contains(&x) || !(1..=MAX_WINDOW).contains(&y) {
                return Err(corrupt("a pooling layer has an impossible window"));
            }
            let (x, y) = (x as usize, y as usize);
            let no = if kind == T::Maxpool { ni } else { ni * x * y };
            if no > MAX_FEATURES {
                return Err(corrupt("a pooling layer has too many outputs"));
            }
            (Layer::Reconfig { x_scale: x, y_scale: y }, ni, no)
        }
        T::Series
        | T::Parallel
        | T::Replicated
        | T::ParBidiLstm
        | T::DepParUdLstm
        | T::Par2dLstm
        | T::XReversed
        | T::YReversed
        | T::XyTranspose => {
            let n = r.count(MAX_STACK, "a layer list")?;
            let mut stack = Vec::with_capacity(n);
            for _ in 0..n {
                stack.push(read_network(r, depth + 1, budget)?);
            }
            if flags & NF_LAYER_SPECIFIC_LR != 0 {
                let k = r.count(MAX_STACK, "learning rates")?;
                r.skip(k * 4, "learning rates")?;
            }
            let (ni, no) = plumbing_sizes(kind, &stack)?;
            (Layer::Plumbing(stack), ni, no)
        }
        T::Logistic | T::PosClip | T::SymClip | T::Tanh | T::Relu | T::Linear | T::Softmax | T::SoftmaxNoCtc => {
            let w = read_weights(r, training, budget)?;
            if w.rows != no || w.cols != ni + 1 {
                return Err(corrupt("a fully connected layer's weights do not match its size"));
            }
            (Layer::FullyConnected(w), ni, no)
        }
        T::Lstm | T::LstmSummary | T::LstmSoftmax | T::LstmSoftmaxEncoded => {
            let lstm = read_lstm(r, kind, ni, no, training, depth, budget)?;
            (Layer::Lstm(Box::new(lstm)), ni, no)
        }
        T::None | T::TensorFlow => return Err(Error::Unsupported(format!("network layers of type {}", kind.name()))),
    };
    Ok(Network { kind, name, ni, no, layer })
}

fn plumbing_sizes(kind: NetworkType, stack: &[Network]) -> Result<(usize, usize)> {
    let first = stack.first().ok_or_else(|| corrupt("a layer list is empty"))?;
    match kind {
        NetworkType::Series => {
            for pair in stack.windows(2) {
                if pair[0].no != pair[1].ni {
                    return Err(corrupt(format!(
                        "the network's layers do not fit together ({} outputs {}, {} takes {})",
                        pair[0].name, pair[0].no, pair[1].name, pair[1].ni
                    )));
                }
            }
            Ok((first.ni, stack.last().map_or(0, |l| l.no)))
        }
        NetworkType::XReversed | NetworkType::YReversed | NetworkType::XyTranspose => {
            if stack.len() != 1 {
                return Err(corrupt("a reversing layer must hold exactly one layer"));
            }
            Ok((first.ni, first.no))
        }
        _ => {
            if stack.iter().any(|l| l.ni != first.ni) {
                return Err(corrupt("parallel layers take different inputs"));
            }
            let no: usize = stack.iter().map(|l| l.no).sum();
            if no > MAX_FEATURES {
                return Err(corrupt("parallel layers have too many outputs"));
            }
            Ok((first.ni, no))
        }
    }
}

fn read_lstm(
    r: &mut Reader<'_>,
    kind: NetworkType,
    ni: usize,
    no: usize,
    training: bool,
    depth: usize,
    budget: &mut Budget,
) -> Result<LstmLayer> {
    let na = features(r.i32("an LSTM layer")?, "gate inputs")?;
    let nf = match kind {
        NetworkType::LstmSoftmax => no,
        NetworkType::LstmSoftmaxEncoded => (no as f64).log2().ceil().max(0.0) as usize,
        _ => 0,
    };
    let ci = read_weights(r, training, budget)?;
    let ns = ci.rows;
    let is_2d = na >= nf && na - nf == ni + 2 * ns;
    if !is_2d && na != ni + nf + ns {
        return Err(corrupt("an LSTM layer's sizes do not add up"));
    }
    let mut gates = vec![ci];
    for _ in 0..if is_2d { 4 } else { 3 } {
        gates.push(read_weights(r, training, budget)?);
    }
    if gates.iter().any(|g| g.rows != ns || g.cols != na + 1) {
        return Err(corrupt("an LSTM layer's gate weights do not match its size"));
    }
    let softmax = if matches!(kind, NetworkType::LstmSoftmax | NetworkType::LstmSoftmaxEncoded) {
        let s = read_network(r, depth + 1, budget)?;
        if !matches!(s.layer, Layer::FullyConnected(_)) || s.ni != ns || s.no != no {
            return Err(corrupt("an LSTM layer's output layer does not fit"));
        }
        Some(Box::new(s))
    } else {
        if no != ns {
            return Err(corrupt("an LSTM layer's output size does not match its cells"));
        }
        None
    };
    Ok(LstmLayer {
        ns,
        na,
        nf,
        is_2d,
        gates,
        softmax,
    })
}

/// Reads a 2-D array header: `i32 dim1, i32 dim2`, then the "empty" fill
/// value of `empty` bytes.
fn read_dims(r: &mut Reader<'_>, empty: usize, budget: &mut Budget) -> Result<(usize, usize)> {
    let d1 = r.i32("a weight matrix")?;
    let d2 = r.i32("a weight matrix")?;
    if !(0..=65_535).contains(&d1) || !(0..=65_535).contains(&d2) {
        return Err(corrupt(format!("a weight matrix claims {d1} x {d2} entries")));
    }
    let n = d1 as usize * d2 as usize;
    budget.weights += n;
    if budget.weights > MAX_WEIGHTS {
        return Err(corrupt("its network has too many weights"));
    }
    r.skip(empty, "a weight matrix")?;
    Ok((d1 as usize, d2 as usize))
}

fn read_f64_array(r: &mut Reader<'_>, budget: &mut Budget) -> Result<(usize, usize, Vec<f32>)> {
    let (d1, d2) = read_dims(r, 8, budget)?;
    let n = d1 * d2;
    if n * 8 > r.remaining() {
        return Err(Error::Truncated("a weight matrix"));
    }
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(r.f64("a weight matrix")? as f32);
    }
    Ok((d1, d2, v))
}

fn read_f32_array(r: &mut Reader<'_>, budget: &mut Budget) -> Result<(usize, usize, Vec<f32>)> {
    let (d1, d2) = read_dims(r, 4, budget)?;
    let n = d1 * d2;
    if n * 4 > r.remaining() {
        return Err(Error::Truncated("a weight matrix"));
    }
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(r.f32("a weight matrix")?);
    }
    Ok((d1, d2, v))
}

fn read_i8_array(r: &mut Reader<'_>, budget: &mut Budget) -> Result<(usize, usize, Vec<i8>)> {
    let (d1, d2) = read_dims(r, 1, budget)?;
    let bytes = r.bytes(d1 * d2, "a weight matrix")?;
    Ok((d1, d2, bytes.iter().map(|&b| b as i8).collect()))
}

/// Reads a weight matrix: `u8 mode`, then int8 weights with per-row scales
/// or float weights, in the current or the older layout.
fn read_weights(r: &mut Reader<'_>, training: bool, budget: &mut Budget) -> Result<WeightMatrix> {
    let mode = r.u8("a weight matrix")?;
    let int = mode & W_INT8 != 0;
    let adam = mode & W_ADAM != 0;
    let current = mode & W_DOUBLE != 0;
    let (rows, cols, weights) = if int {
        let (rows, cols, w) = read_i8_array(r, budget)?;
        // Files written for SIMD padding round the scale list up to a
        // whole block of outputs; the extra scales are never used.
        let n = r.count(65_535, "weight scales")?;
        if n < rows || n > rows + MAX_SCALE_PADDING {
            return Err(corrupt("a weight matrix has the wrong number of scales"));
        }
        let mut scales = Vec::with_capacity(rows);
        for i in 0..n {
            // Stored as max |weight| / 127; kept divided once more by 127.
            let s = if current {
                r.f64("weight scales")?
            } else {
                r.f32("weight scales")? as f64
            };
            if !s.is_finite() {
                return Err(corrupt("a weight scale is not a number"));
            }
            if i < rows {
                scales.push((s / 127.0) as f32);
            }
        }
        (rows, cols, Weights::Int { w, scales })
    } else if current {
        let (rows, cols, w) = read_f64_array(r, budget)?;
        if training {
            read_f64_array(r, budget)?;
            if adam {
                read_f64_array(r, budget)?;
            }
        }
        (rows, cols, Weights::Float(w))
    } else {
        let (rows, cols, w) = read_f32_array(r, budget)?;
        if training {
            read_f32_array(r, budget)?;
            read_f32_array(r, budget)?;
        }
        (rows, cols, Weights::Float(w))
    };
    if cols == 0 {
        return Err(corrupt("a weight matrix has no bias column"));
    }
    if let Weights::Float(w) = &weights {
        if w.iter().any(|v| !v.is_finite()) {
            return Err(corrupt("a weight is not a number"));
        }
    }
    Ok(WeightMatrix { rows, cols, weights })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_round_trip() {
        for (i, t) in NetworkType::ALL.iter().enumerate() {
            assert_eq!(*t as usize, i);
            assert_eq!(NetworkType::from_name(t.name()), Some(*t));
        }
        assert_eq!(NetworkType::from_name("Nope"), None);
    }
}
