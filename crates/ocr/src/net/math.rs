//! Activation functions and matrix-vector products.

use crate::model::{WeightMatrix, Weights};
use std::sync::OnceLock;

/// Entries in the tanh and logistic lookup tables.
const TABLE_SIZE: usize = 4096;
/// Table entries per unit of input.
const TABLE_SCALE: f32 = 256.0;
/// The most negative input to `exp` in a softmax, so no output is zero.
const MAX_SOFTMAX_ACTIVATION: f32 = 86.0;

struct Tables {
    tanh: Vec<f32>,
    logistic: Vec<f32>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| Tables {
        tanh: (0..TABLE_SIZE).map(|i| (i as f64 / TABLE_SCALE as f64).tanh() as f32).collect(),
        logistic: (0..TABLE_SIZE)
            .map(|i| (1.0 / (1.0 + (-(i as f64) / TABLE_SCALE as f64).exp())) as f32)
            .collect(),
    })
}

#[inline]
fn lookup(table: &[f32], x: f32) -> f32 {
    let x = x * TABLE_SCALE;
    // A NaN becomes index 0; large values saturate.
    let index = x as usize;
    if index >= TABLE_SIZE - 1 {
        return 1.0;
    }
    let (a, b) = (table[index], table[index + 1]);
    a + (b - a) * (x - index as f32)
}

/// tanh by table lookup with linear interpolation, saturating at 16.
#[inline]
pub fn tanh(x: f32) -> f32 {
    if x < 0.0 {
        -lookup(&tables().tanh, -x)
    } else {
        lookup(&tables().tanh, x)
    }
}

/// The logistic function by table lookup with linear interpolation.
#[inline]
pub fn logistic(x: f32) -> f32 {
    if x < 0.0 {
        1.0 - lookup(&tables().logistic, -x)
    } else {
        lookup(&tables().logistic, x)
    }
}

/// Applies tanh to every value.
pub fn tanh_in_place(v: &mut [f32]) {
    let t = &tables().tanh;
    for x in v {
        *x = if *x < 0.0 { -lookup(t, -*x) } else { lookup(t, *x) };
    }
}

/// Applies the logistic function to every value.
pub fn logistic_in_place(v: &mut [f32]) {
    let t = &tables().logistic;
    for x in v {
        *x = if *x < 0.0 { 1.0 - lookup(t, -*x) } else { lookup(t, *x) };
    }
}

/// Normalises values into probabilities (in place).
pub fn softmax_in_place(v: &mut [f32]) {
    let Some(&first) = v.first() else { return };
    let max = v.iter().fold(first, |m, &x| if x > m { x } else { m });
    let mut total = 0.0f32;
    for x in v.iter_mut() {
        let p = (*x - max).clamp(-MAX_SOFTMAX_ACTIVATION, 0.0).exp();
        total += p;
        *x = p;
    }
    if total > 0.0 {
        for x in v.iter_mut() {
            *x /= total;
        }
    }
}

/// Sum of products of two int8 slices of equal length.
#[inline]
pub fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    // Sixteen independent integer lanes vectorise well on every target;
    // integer sums are exact in any order.
    let mut acc = [0i32; 16];
    let mut ca = a.chunks_exact(16);
    let mut cb = b.chunks_exact(16);
    for (x, y) in (&mut ca).zip(&mut cb) {
        for k in 0..16 {
            acc[k] += i32::from(x[k]) * i32::from(y[k]);
        }
    }
    let mut total: i32 = acc.iter().sum();
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        total += i32::from(*x) * i32::from(*y);
    }
    total
}

/// Sum of products of two float slices of equal length.
#[inline]
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let mut ca = a.chunks_exact(8);
    let mut cb = b.chunks_exact(8);
    for (x, y) in (&mut ca).zip(&mut cb) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let mut total = acc.iter().sum::<f32>();
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        total += x * y;
    }
    total
}

/// The input to a matrix product, in whichever form is at hand.
pub enum Vector<'a> {
    /// Quantised by 127.
    Int(&'a [i8]),
    /// Float.
    Float(&'a [f32]),
}

/// Scratch space for converting between the two input forms.
#[derive(Default)]
pub struct Convert {
    ints: Vec<i8>,
    floats: Vec<f32>,
}

/// `out = W x` (with the bias), for any mix of int and float weights and
/// inputs. The common case, int weights and int inputs, is the integer path:
/// `(sum(w * x) + bias * 127) * scale`.
pub fn mat_vec(w: &WeightMatrix, x: Vector<'_>, out: &mut [f32], conv: &mut Convert) {
    let n = w.cols - 1;
    match &w.weights {
        Weights::Int { w: wi, scales } => {
            let xi: &[i8] = match x {
                Vector::Int(v) => v,
                Vector::Float(v) => {
                    conv.ints.clear();
                    conv.ints.extend(v[..n].iter().map(|&f| super::tensor::quantise(f)));
                    &conv.ints
                }
            };
            let xi = &xi[..n];
            for ((row, o), &s) in wi.chunks_exact(w.cols).zip(out.iter_mut()).zip(scales) {
                let total = dot_i8(&row[..n], xi);
                *o = (total as f32 + f32::from(row[n]) * 127.0) * s;
            }
        }
        Weights::Float(wf) => {
            let xf: &[f32] = match x {
                Vector::Float(v) => v,
                Vector::Int(v) => {
                    conv.floats.clear();
                    conv.floats.extend(v[..n].iter().map(|&i| f32::from(i) / 127.0));
                    &conv.floats
                }
            };
            let xf = &xf[..n];
            for (row, o) in wf.chunks_exact(w.cols).zip(out.iter_mut()) {
                *o = dot_f32(&row[..n], xf) + row[n];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_track_the_real_functions() {
        let mut x = -20.0f32;
        while x < 20.0 {
            assert!((tanh(x) - x.tanh()).abs() < 2e-5, "tanh({x})");
            assert!((logistic(x) - 1.0 / (1.0 + (-x).exp())).abs() < 2e-5, "logistic({x})");
            x += 0.0137;
        }
        assert_eq!(tanh(100.0), 1.0);
        assert_eq!(logistic(-100.0), 0.0);
    }

    #[test]
    fn softmax_sums_to_one() {
        let mut v = [1.0, 2.0, 3.0, -1000.0];
        softmax_in_place(&mut v);
        let e = [(-2.0f32).exp(), (-1.0f32).exp(), 1.0];
        let s: f32 = e.iter().sum();
        assert!((v[0] - e[0] / s).abs() < 1e-6 && (v[2] - 1.0 / s).abs() < 1e-6);
        assert!(v[3] > 0.0 && v[3] < 1e-30);
        softmax_in_place(&mut []);
    }

    #[test]
    fn integer_product_matches_formula() {
        let w = WeightMatrix {
            rows: 2,
            cols: 3,
            weights: Weights::Int {
                w: vec![10, -20, 5, 127, 0, -127],
                scales: vec![0.5 / 127.0, 0.25 / 127.0],
            },
        };
        let mut out = [0.0; 2];
        mat_vec(&w, Vector::Int(&[100, 50]), &mut out, &mut Convert::default());
        assert!((out[0] - (1000.0 - 1000.0 + 5.0 * 127.0) * 0.5 / 127.0).abs() < 1e-5);
        assert!((out[1] - (12700.0 - 127.0 * 127.0) * 0.25 / 127.0).abs() < 1e-4);
        let f = WeightMatrix {
            rows: 1,
            cols: 3,
            weights: Weights::Float(vec![0.5, -1.0, 0.25]),
        };
        let mut o = [0.0];
        mat_vec(&f, Vector::Int(&[127, -127]), &mut o, &mut Convert::default());
        assert!((o[0] - 1.75).abs() < 1e-6);
        let long: Vec<f32> = (0..21).map(|i| i as f32).collect();
        assert_eq!(dot_f32(&long, &long), (0..21).map(|i| (i * i) as f32).sum::<f32>());
    }
}
