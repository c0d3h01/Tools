//! Forward-pass tests against plainly written reference arithmetic.

use super::*;
use crate::model::writer::{Mat, Net, Rng};

fn parse(net: &Net) -> Network {
    Network::parse(&net.bytes(), false).unwrap().0
}

fn floats(width: usize, height: usize, depth: usize, v: Vec<f32>) -> Tensor {
    assert_eq!(v.len(), width * height * depth);
    Tensor {
        width,
        height,
        depth,
        data: TensorData::Float(v),
    }
}

fn ints(width: usize, height: usize, depth: usize, v: Vec<i8>) -> Tensor {
    Tensor {
        width,
        height,
        depth,
        data: TensorData::Int(v),
    }
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn q(x: f64) -> f64 {
    quantise(x as f32) as f64 / 127.0
}

/// `W x + b` with real-valued weights (rows of `x.len() + 1`).
fn affine(w: &[f64], rows: usize, x: &[f64]) -> Vec<f64> {
    let cols = x.len() + 1;
    (0..rows)
        .map(|r| w[r * cols..r * cols + x.len()].iter().zip(x).map(|(a, b)| a * b).sum::<f64>() + w[r * cols + x.len()])
        .collect()
}

/// A plain LSTM over one sequence; `quant` quantises the gate inputs and the
/// outputs as the integer path does.
fn reference_lstm(gates: &[Mat], ns: usize, seq: &[Vec<f64>], quant: bool) -> Vec<Vec<f64>> {
    let w: Vec<Vec<f64>> = gates.iter().map(Mat::values).collect();
    let mut c = vec![0.0; ns];
    let mut h = vec![0.0; ns];
    let mut outs = Vec::new();
    for x in seq {
        let mut src: Vec<f64> = x.clone();
        src.extend(&h);
        if quant {
            src.iter_mut().for_each(|v| *v = q(*v));
        }
        let ci: Vec<f64> = affine(&w[0], ns, &src).into_iter().map(f64::tanh).collect();
        let gi: Vec<f64> = affine(&w[1], ns, &src).into_iter().map(sigmoid).collect();
        let gf: Vec<f64> = affine(&w[2], ns, &src).into_iter().map(sigmoid).collect();
        let go: Vec<f64> = affine(&w[3], ns, &src).into_iter().map(sigmoid).collect();
        for i in 0..ns {
            c[i] = (c[i] * gf[i] + ci[i] * gi[i]).clamp(-100.0, 100.0);
            h[i] = c[i].tanh() * go[i];
        }
        outs.push(if quant { h.iter().map(|&v| q(v)).collect() } else { h.clone() });
    }
    outs
}

fn close(a: &[f32], b: &[f64], tol: f64) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!((*x as f64 - y).abs() <= tol, "{a:?} vs {b:?}");
    }
}

fn lstm_spec(rng: &mut Rng, ty: &'static str, ni: usize, ns: usize, int: bool) -> Net {
    let na = ni + ns;
    let gates = (0..4)
        .map(|_| {
            let v = rng.vec(ns * (na + 1), 1.0);
            if int {
                Mat::quantise(ns, na + 1, &v)
            } else {
                Mat::float(ns, na + 1, &v)
            }
        })
        .collect();
    Net::Lstm {
        ty,
        ni,
        no: ns,
        na,
        gates,
        softmax: None,
    }
}

fn gates_of(n: &Net) -> Vec<Mat> {
    match n {
        Net::Lstm { gates, .. } => gates.clone(),
        _ => unreachable!(),
    }
}

#[test]
fn softmax_layer_by_hand() {
    // Two inputs, three classes: logits [1, -1, 0.5] + ... computed by hand.
    let w = [0.5, -1.0, 0.25, 2.0, 0.0, -1.0, 0.0, 1.0, 0.5];
    let net = parse(&Net::Fc {
        ty: "Softmax",
        ni: 2,
        no: 3,
        w: Mat::float(3, 3, &w),
    });
    let out = run(&net, &floats(1, 1, 2, vec![1.0, 0.5]), &mut Convert::default()).unwrap();
    // logits: 0.5 - 0.5 + 0.25 = 0.25; 2 + 0 - 1 = 1; 0 + 0.5 + 0.5 = 1
    let e = [0.25f64.exp(), 1f64.exp(), 1f64.exp()];
    let s: f64 = e.iter().sum();
    close(&out.to_floats(), &[e[0] / s, e[1] / s, e[2] / s], 1e-6);
    assert!(!out.is_int());
}

#[test]
fn int_tanh_layer_matches_quantised_arithmetic() {
    let mut rng = Rng(1);
    let wv = rng.vec(4 * 6, 0.9);
    let m = Mat::quantise(4, 6, &wv);
    let net = parse(&Net::Fc {
        ty: "Tanh",
        ni: 5,
        no: 4,
        w: m.clone(),
    });
    let x: Vec<i8> = vec![127, -64, 3, 0, -127];
    let out = run(&net, &ints(1, 1, 5, x.clone()), &mut Convert::default()).unwrap();
    assert!(out.is_int());
    let xf: Vec<f64> = x.iter().map(|&v| v as f64 / 127.0).collect();
    let want: Vec<f64> = affine(&m.values(), 4, &xf).into_iter().map(|v| q(v.tanh())).collect();
    close(&out.to_floats(), &want, 1e-6);
}

#[test]
fn two_unit_lstm_float() {
    let mut rng = Rng(2);
    let spec = lstm_spec(&mut rng, "LSTM", 3, 2, false);
    let net = parse(&spec);
    let seq: Vec<Vec<f64>> = (0..5).map(|_| rng.vec(3, 1.0)).collect();
    let input = floats(5, 1, 3, seq.iter().flatten().map(|&v| v as f32).collect());
    let out = run(&net, &input, &mut Convert::default()).unwrap();
    let want = reference_lstm(&gates_of(&spec), 2, &seq, false);
    close(&out.to_floats(), &want.concat(), 1e-4);
}

#[test]
fn int_lstm_matches_quantised_reference() {
    let mut rng = Rng(3);
    let spec = lstm_spec(&mut rng, "LSTM", 4, 3, true);
    let net = parse(&spec);
    let raw: Vec<i8> = (0..6 * 4).map(|_| (rng.sym() * 127.0) as i8).collect();
    let seq: Vec<Vec<f64>> = raw.chunks(4).map(|c| c.iter().map(|&v| v as f64 / 127.0).collect()).collect();
    let out = run(&net, &ints(6, 1, 4, raw), &mut Convert::default()).unwrap();
    let want = reference_lstm(&gates_of(&spec), 3, &seq, true);
    // Lookup tables may move a value across a rounding boundary: one step.
    close(&out.to_floats(), &want.concat(), 1.01 / 127.0);
}

#[test]
fn rows_restart_and_summary_keeps_last() {
    let mut rng = Rng(4);
    let spec = lstm_spec(&mut rng, "SummLSTM", 2, 2, false);
    let net = parse(&Net::Plumb {
        ty: "XYTranspose",
        children: vec![spec.clone()],
    });
    // 3 columns of 4 rows: the transposed summary LSTM reads each column top
    // to bottom and keeps its last output.
    let vals: Vec<f64> = rng.vec(3 * 4 * 2, 1.0);
    let input = floats(3, 4, 2, vals.iter().map(|&v| v as f32).collect());
    let out = run(&net, &input, &mut Convert::default()).unwrap();
    assert_eq!((out.width, out.height, out.depth), (3, 1, 2));
    for x in 0..3 {
        let col: Vec<Vec<f64>> = (0..4).map(|y| vals[(y * 3 + x) * 2..(y * 3 + x) * 2 + 2].to_vec()).collect();
        let want = reference_lstm(&gates_of(&spec), 2, &col, false);
        close(&out.to_floats()[x * 2..x * 2 + 2], want.last().unwrap(), 1e-4);
    }
}

#[test]
fn reversed_and_parallel_lstms() {
    let mut rng = Rng(5);
    let fwd = lstm_spec(&mut rng, "LSTM", 2, 2, false);
    let bwd = lstm_spec(&mut rng, "LSTM", 2, 3, false);
    let net = parse(&Net::Plumb {
        ty: "ParBidiLSTM",
        children: vec![
            fwd.clone(),
            Net::Plumb {
                ty: "RTLReversed",
                children: vec![bwd.clone()],
            },
        ],
    });
    let seq: Vec<Vec<f64>> = (0..4).map(|_| rng.vec(2, 1.0)).collect();
    let input = floats(4, 1, 2, seq.iter().flatten().map(|&v| v as f32).collect());
    let out = run(&net, &input, &mut Convert::default()).unwrap();
    assert_eq!(out.depth, 5);
    let f = reference_lstm(&gates_of(&fwd), 2, &seq, false);
    let rev: Vec<Vec<f64>> = seq.iter().rev().cloned().collect();
    let mut b = reference_lstm(&gates_of(&bwd), 3, &rev, false);
    b.reverse();
    let got = out.to_floats();
    for t in 0..4 {
        close(&got[t * 5..t * 5 + 2], &f[t], 1e-4);
        close(&got[t * 5 + 2..t * 5 + 5], &b[t], 1e-4);
    }
}

#[test]
fn two_dimensional_lstm() {
    let mut rng = Rng(6);
    let (ni, ns) = (2, 2);
    let na = ni + 2 * ns;
    let gates: Vec<Mat> = (0..5).map(|_| Mat::float(ns, na + 1, &rng.vec(ns * (na + 1), 1.0))).collect();
    let net = parse(&Net::Lstm {
        ty: "LSTM",
        ni,
        no: ns,
        na,
        gates: gates.clone(),
        softmax: None,
    });
    match &net.layer {
        Layer::Lstm(l) => assert!(l.is_2d),
        _ => unreachable!(),
    }
    let (w, h) = (3, 2);
    let vals = rng.vec(w * h * ni, 1.0);
    let out = run(
        &net,
        &floats(w, h, ni, vals.iter().map(|&v| v as f32).collect()),
        &mut Convert::default(),
    )
    .unwrap();
    // Reference: rows left to right; the row above supplies a second
    // recurrent input and a second forget gate, max-pooled with the first.
    let wv: Vec<Vec<f64>> = gates.iter().map(Mat::values).collect();
    let mut above_c = vec![vec![0.0; ns]; w];
    let mut above_h = vec![vec![0.0; ns]; w];
    let mut want = Vec::new();
    for y in 0..h {
        let (mut c, mut hh) = (vec![0.0; ns], vec![0.0; ns]);
        for x in 0..w {
            let mut src = vals[(y * w + x) * ni..(y * w + x + 1) * ni].to_vec();
            src.extend(&hh);
            src.extend(&above_h[x]);
            let g: Vec<Vec<f64>> = wv.iter().map(|m| affine(m, ns, &src)).collect();
            for i in 0..ns {
                let (ci, gi, gf, go, gfs) = (
                    g[0][i].tanh(),
                    sigmoid(g[1][i]),
                    sigmoid(g[2][i]),
                    sigmoid(g[3][i]),
                    sigmoid(g[4][i]),
                );
                c[i] *= gf;
                if y > 0 && gf < gfs {
                    c[i] = gfs * above_c[x][i];
                }
                c[i] += ci * gi;
                hh[i] = c[i].tanh() * go;
            }
            want.extend(hh.clone());
            above_c[x] = c.clone();
            above_h[x] = hh.clone();
        }
    }
    close(&out.to_floats(), &want, 1e-4);
}

#[test]
fn softmax_lstm_feeds_back_its_output() {
    let mut rng = Rng(7);
    let (ni, ns, no) = (2, 3, 4);
    for (ty, nf) in [("LSTMSoftmax", 4), ("LSTMBinarySoftmax", 2)] {
        let na = ni + nf + ns;
        let gates: Vec<Mat> = (0..4).map(|_| Mat::float(ns, na + 1, &rng.vec(ns * (na + 1), 1.0))).collect();
        let sw = Mat::float(no, ns + 1, &rng.vec(no * (ns + 1), 2.0));
        let spec = Net::Lstm {
            ty,
            ni,
            no,
            na,
            gates: gates.clone(),
            softmax: Some(Box::new(Net::Fc {
                ty: "Softmax",
                ni: ns,
                no,
                w: sw.clone(),
            })),
        };
        let net = parse(&spec);
        let seq: Vec<Vec<f64>> = (0..5).map(|_| rng.vec(ni, 1.0)).collect();
        let out = run(
            &net,
            &floats(5, 1, ni, seq.iter().flatten().map(|&v| v as f32).collect()),
            &mut Convert::default(),
        )
        .unwrap();
        let wv: Vec<Vec<f64>> = gates.iter().map(Mat::values).collect();
        let (mut c, mut h, mut fb) = (vec![0.0; ns], vec![0.0; ns], vec![0.0; nf]);
        let mut want = Vec::new();
        for x in &seq {
            let mut src = x.clone();
            src.extend(&fb);
            src.extend(&h);
            let g: Vec<Vec<f64>> = wv.iter().map(|m| affine(m, ns, &src)).collect();
            for i in 0..ns {
                c[i] = c[i] * sigmoid(g[2][i]) + g[0][i].tanh() * sigmoid(g[1][i]);
                h[i] = c[i].tanh() * sigmoid(g[3][i]);
            }
            let logits = affine(&sw.values(), no, &h);
            let m = logits.iter().cloned().fold(f64::MIN, f64::max);
            let e: Vec<f64> = logits.iter().map(|v| (v - m).exp()).collect();
            let s: f64 = e.iter().sum();
            let p: Vec<f64> = e.iter().map(|v| v / s).collect();
            want.extend(p.clone());
            fb = if nf == no {
                p
            } else {
                let best = (0..no).fold(0, |b, i| if p[i] > p[b] { i } else { b });
                (0..nf).map(|k| if best & (1 << k) != 0 { 1.0 } else { 0.0 }).collect()
            };
        }
        close(&out.to_floats(), &want, 1e-4);
    }
}

#[test]
fn convolve_pool_and_reconfig_by_hand() {
    let input = ints(3, 2, 1, vec![1, 2, 3, 4, 5, 6]);
    let conv = run(&parse(&Net::Convolve { ni: 1, hx: 1, hy: 0 }), &input, &mut Convert::default()).unwrap();
    // x outer: left, centre, right neighbours; zeros outside.
    assert_eq!(
        conv.data,
        TensorData::Int(vec![0, 1, 2, 1, 2, 3, 2, 3, 0, 0, 4, 5, 4, 5, 6, 5, 6, 0])
    );
    let conv = run(&parse(&Net::Convolve { ni: 1, hx: 0, hy: 1 }), &input, &mut Convert::default()).unwrap();
    assert_eq!(
        conv.data,
        TensorData::Int(vec![0, 1, 4, 0, 2, 5, 0, 3, 6, 1, 4, 0, 2, 5, 0, 3, 6, 0])
    );
    let pool = run(&parse(&Net::Maxpool { ni: 1, x: 2, y: 2 }), &input, &mut Convert::default()).unwrap();
    assert_eq!((pool.width, pool.height, pool.data), (1, 1, TensorData::Int(vec![5])));
    let pool = run(
        &parse(&Net::Maxpool { ni: 1, x: 1, y: 2 }),
        &floats(2, 2, 1, vec![1.0, -2.0, 0.5, -3.0]),
        &mut Convert::default(),
    )
    .unwrap();
    assert_eq!(pool.data, TensorData::Float(vec![1.0, -2.0]));
    let rc = run(&parse(&Net::Reconfig { ni: 1, x: 2, y: 2 }), &input, &mut Convert::default()).unwrap();
    // (x, y) order: (0,0), (0,1), (1,0), (1,1).
    assert_eq!((rc.width, rc.depth, rc.data), (1, 4, TensorData::Int(vec![1, 4, 2, 5])));
}

#[test]
fn input_levels_and_scaling() {
    // Middle row: 10 200 20 220 30 240 (minima 20, 30; maxima 200, 220).
    let grey = [255, 255, 255, 255, 255, 255, 10, 200, 20, 220, 30, 240];
    let (black, white) = black_white(&grey, 6, 2);
    // 25th percentile of {20, 30}: target round(0.5) = 1, reached in bucket
    // 20, so 20 + 1 = 21; 75th of {200, 220}: target 2, so 221.
    assert_eq!((black, white), (21.0, 221.0));
    let shape = InputShape {
        batch: 1,
        height: 2,
        width: 0,
        depth: 1,
        loss_type: 0,
    };
    let t = prepare_input(&grey, 6, 2, shape, true);
    let contrast = (221.0 - 21.0) / 2.0;
    let px = |v: f32| (((v - 21.0) / contrast - 1.0) * 128.0).round().clamp(-127.0, 127.0) as i8;
    assert_eq!(t.data, TensorData::Int(grey.iter().map(|&g| px(g as f32)).collect()));
    // A flat row has no extremes: the levels default to buckets 0 and 255,
    // whose interpolated percentiles are their upper edges, 1 and 256.
    assert_eq!(black_white(&[0, 0, 0], 3, 1), (1.0, 256.0));
    let f = prepare_input(&[0, 0, 0], 3, 1, shape, false);
    let v = (0.0 - 1.0) / 127.5 - 1.0;
    assert_eq!(f.data, TensorData::Float(vec![v, v, v]));
}

#[test]
fn whole_model_outputs_probabilities() {
    for int in [true, false] {
        let (file, _) = crate::model::tests::inline_file(int, 21);
        let model = Model::load(&file).unwrap();
        let mut rng = Rng(8);
        let grey: Vec<u8> = (0..40 * 6).map(|_| rng.below(256) as u8).collect();
        let input = prepare_input(&grey, 40, 6, model.input_shape(), model.is_int_mode());
        let out = forward(&model, &input).unwrap();
        assert_eq!((out.width, out.height, out.depth), (20, 1, 6));
        for t in out.to_floats().chunks(6) {
            assert!((t.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }
    // The int and float forms of the same weights agree closely.
    let (fi, _) = crate::model::tests::inline_file(true, 22);
    let (ff, _) = crate::model::tests::inline_file(false, 22);
    let (mi, mf) = (Model::load(&fi).unwrap(), Model::load(&ff).unwrap());
    let grey: Vec<u8> = (0..30 * 6).map(|i| (i * 37 % 256) as u8).collect();
    let oi = forward(&mi, &prepare_input(&grey, 30, 6, mi.input_shape(), true))
        .unwrap()
        .to_floats();
    let of = forward(&mf, &prepare_input(&grey, 30, 6, mf.input_shape(), false))
        .unwrap()
        .to_floats();
    let worst = oi.iter().zip(&of).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 0.05, "int and float differ by {worst}");
}

#[test]
fn mismatched_input_depth_is_an_error() {
    let net = parse(&Net::Fc {
        ty: "Tanh",
        ni: 2,
        no: 1,
        w: Mat::float(1, 3, &[1.0, 1.0, 0.0]),
    });
    assert!(run(&net, &floats(1, 1, 3, vec![0.0; 3]), &mut Convert::default()).is_err());
}

/// The shape of the largest shipped networks ("best" models):
/// `[1,36,0,1 Ct3,3,16 Mp3,3 Lfys64 Lfx96 Lrx96 Lfx512 O1c111]`, int8.
pub(crate) fn best_sized_net(rng: &mut Rng, classes: usize) -> Net {
    let m = |rng: &mut Rng, rows: usize, cols: usize| Mat::quantise(rows, cols, &rng.vec(rows * cols, 0.3));
    let lstm = |rng: &mut Rng, ty: &'static str, ni: usize, ns: usize| {
        let na = ni + ns;
        Net::Lstm {
            ty,
            ni,
            no: ns,
            na,
            gates: (0..4).map(|_| m(rng, ns, na + 1)).collect(),
            softmax: None,
        }
    };
    Net::series(vec![
        Net::Input { h: 36, w: 0, d: 1 },
        Net::series(vec![
            Net::Convolve { ni: 1, hx: 1, hy: 1 },
            Net::Fc {
                ty: "Tanh",
                ni: 9,
                no: 16,
                w: m(rng, 16, 10),
            },
        ]),
        Net::Maxpool { ni: 16, x: 3, y: 3 },
        Net::Plumb {
            ty: "XYTranspose",
            children: vec![lstm(rng, "SummLSTM", 16, 64)],
        },
        lstm(rng, "LSTM", 64, 96),
        Net::Plumb {
            ty: "RTLReversed",
            children: vec![lstm(rng, "LSTM", 96, 96)],
        },
        lstm(rng, "LSTM", 96, 512),
        Net::Fc {
            ty: "Softmax",
            ni: 512,
            no: classes,
            w: m(rng, classes, 513),
        },
    ])
}

/// Run with `cargo test -p tools-ocr --release -- --ignored --nocapture speed`.
#[test]
#[ignore]
fn speed_of_a_best_sized_network() {
    let mut rng = Rng(42);
    let net = parse(&best_sized_net(&mut rng, 111));
    let width = 1200;
    let grey: Vec<u8> = (0..width * 36).map(|_| rng.below(256) as u8).collect();
    let shape = InputShape {
        batch: 1,
        height: 36,
        width: 0,
        depth: 1,
        loss_type: 0,
    };
    let input = prepare_input(&grey, width, 36, shape, true);
    let mut cur = input.clone();
    for layer in net.children() {
        let s = std::time::Instant::now();
        cur = run(layer, &cur, &mut Convert::default()).unwrap();
        println!("  {:?} {}: {:.1} ms", layer.kind, layer.name, s.elapsed().as_secs_f64() * 1e3);
    }
    let start = std::time::Instant::now();
    let out = run(&net, &input, &mut Convert::default()).unwrap();
    let secs = start.elapsed().as_secs_f64();
    println!(
        "{width} x 36 line, {} timesteps: {:.1} ms ({:.2} ms per timestep)",
        out.width,
        secs * 1e3,
        secs * 1e3 / out.width as f64
    );
}
