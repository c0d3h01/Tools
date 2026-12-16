//! Activations between layers: a 2-D grid of feature vectors.

/// Quantises an activation in [-1, 1] to int8 the way the integer path
/// does: `round(x * 127)`, clipped to ±127.
#[inline]
pub fn quantise(x: f32) -> i8 {
    let v = (x * 127.0).round();
    if v >= 127.0 {
        127
    } else if v <= -127.0 {
        -127
    } else {
        v as i8
    }
}

/// Activation values: int8 (quantised by 127) or float.
#[derive(Debug, Clone, PartialEq)]
pub enum TensorData {
    /// int8 activations.
    Int(Vec<i8>),
    /// float activations.
    Float(Vec<f32>),
}

/// A `width` by `height` grid of `depth` features. Timestep `t = y * width
/// + x` holds features `t * depth .. (t + 1) * depth`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor {
    /// Number of columns (timesteps along the line).
    pub width: usize,
    /// Number of rows.
    pub height: usize,
    /// Features per position.
    pub depth: usize,
    /// The values.
    pub data: TensorData,
}

impl Tensor {
    /// A zeroed tensor.
    pub fn zeros(width: usize, height: usize, depth: usize, int: bool) -> Tensor {
        let n = width * height * depth;
        let data = if int {
            TensorData::Int(vec![0; n])
        } else {
            TensorData::Float(vec![0.0; n])
        };
        Tensor {
            width,
            height,
            depth,
            data,
        }
    }

    /// Whether the values are int8.
    pub fn is_int(&self) -> bool {
        matches!(self.data, TensorData::Int(_))
    }

    /// Number of positions.
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    /// Whether there are no positions.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The features at timestep `t` as floats (int8 values divided by 127).
    pub fn read(&self, t: usize, out: &mut [f32]) {
        let d = self.depth;
        match &self.data {
            TensorData::Float(v) => out[..d].copy_from_slice(&v[t * d..(t + 1) * d]),
            TensorData::Int(v) => {
                for (o, &i) in out[..d].iter_mut().zip(&v[t * d..(t + 1) * d]) {
                    *o = i as f32 / 127.0;
                }
            }
        }
    }

    /// The features at timestep `t` as int8 (float values quantised).
    pub fn read_int(&self, t: usize, out: &mut [i8]) {
        let d = self.depth;
        match &self.data {
            TensorData::Int(v) => out[..d].copy_from_slice(&v[t * d..(t + 1) * d]),
            TensorData::Float(v) => {
                for (o, &f) in out[..d].iter_mut().zip(&v[t * d..(t + 1) * d]) {
                    *o = quantise(f);
                }
            }
        }
    }

    /// Writes float features at timestep `t`, quantising for an int tensor.
    pub fn write(&mut self, t: usize, values: &[f32]) {
        let d = self.depth;
        match &mut self.data {
            TensorData::Float(v) => v[t * d..(t + 1) * d].copy_from_slice(&values[..d]),
            TensorData::Int(v) => {
                for (o, &f) in v[t * d..(t + 1) * d].iter_mut().zip(values) {
                    *o = quantise(f);
                }
            }
        }
    }

    /// Copies `n` features from `src` timestep `st` (starting at feature 0)
    /// into this tensor's timestep `t` at feature offset `at`.
    pub fn copy_from(&mut self, t: usize, at: usize, src: &Tensor, st: usize, n: usize) {
        let (d, sd) = (self.depth, src.depth);
        let dst = t * d + at;
        let s = st * sd;
        match (&mut self.data, &src.data) {
            (TensorData::Int(a), TensorData::Int(b)) => a[dst..dst + n].copy_from_slice(&b[s..s + n]),
            (TensorData::Float(a), TensorData::Float(b)) => a[dst..dst + n].copy_from_slice(&b[s..s + n]),
            (TensorData::Float(a), TensorData::Int(b)) => {
                for (o, &i) in a[dst..dst + n].iter_mut().zip(&b[s..s + n]) {
                    *o = i as f32 / 127.0;
                }
            }
            (TensorData::Int(a), TensorData::Float(b)) => {
                for (o, &f) in a[dst..dst + n].iter_mut().zip(&b[s..s + n]) {
                    *o = quantise(f);
                }
            }
        }
    }

    /// All values as floats.
    pub fn to_floats(&self) -> Vec<f32> {
        match &self.data {
            TensorData::Float(v) => v.clone(),
            TensorData::Int(v) => v.iter().map(|&i| i as f32 / 127.0).collect(),
        }
    }

    /// The tensor with x reversed in every row.
    pub fn x_reversed(&self) -> Tensor {
        self.remap(self.width, self.height, |x, y| y * self.width + (self.width - 1 - x))
    }

    /// The tensor with the rows in reverse order.
    pub fn y_reversed(&self) -> Tensor {
        self.remap(self.width, self.height, |x, y| (self.height - 1 - y) * self.width + x)
    }

    /// The tensor with x and y swapped.
    pub fn transposed(&self) -> Tensor {
        self.remap(self.height, self.width, |x, y| x * self.width + y)
    }

    /// A tensor of the given size whose position (x, y) is this tensor's
    /// timestep `src(x, y)`.
    fn remap(&self, width: usize, height: usize, src: impl Fn(usize, usize) -> usize) -> Tensor {
        let mut out = Tensor::zeros(width, height, self.depth, self.is_int());
        for y in 0..height {
            for x in 0..width {
                out.copy_from(y * width + x, 0, self, src(x, y), self.depth);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantises_like_the_integer_path() {
        assert_eq!(quantise(1.0), 127);
        assert_eq!(quantise(-2.0), -127);
        assert_eq!(quantise(0.5), 64); // 63.5 rounds away from zero
        assert_eq!(quantise(-0.5), -64);
        assert_eq!(quantise(0.0), 0);
        assert_eq!(quantise(f32::NAN), 0);
    }

    #[test]
    fn reversals_and_transpose() {
        let t = Tensor {
            width: 3,
            height: 2,
            depth: 1,
            data: TensorData::Int(vec![1, 2, 3, 4, 5, 6]),
        };
        assert_eq!(t.x_reversed().data, TensorData::Int(vec![3, 2, 1, 6, 5, 4]));
        assert_eq!(t.y_reversed().data, TensorData::Int(vec![4, 5, 6, 1, 2, 3]));
        let tr = t.transposed();
        assert_eq!((tr.width, tr.height), (2, 3));
        assert_eq!(tr.data, TensorData::Int(vec![1, 4, 2, 5, 3, 6]));
        assert_eq!(tr.transposed(), t);
    }
}
