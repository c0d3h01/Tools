use super::writer::{container, lstm_component, recoder_bytes, unicharset_text, Bytes, Mat, Net, Rng};
use super::*;

pub(crate) const CHARS: [(&str, u32, &str, u32); 6] = [
    (" ", 0, "Common", 10),
    ("Joined", 7, "Latin", 0),
    ("|Broken|0|1", 0xf, "Common", 0),
    ("a", 3, "Latin", 0),
    ("b", 3, "Latin", 0),
    ("1", 8, "Common", 2),
];

/// A small network shaped like the real ones: convolution, pooling, a
/// summarising LSTM over y, forward and reversed LSTMs over x and a softmax.
pub(crate) fn small_net(rng: &mut Rng, int: bool, classes: usize) -> Net {
    let m = |rng: &mut Rng, rows: usize, cols: usize| {
        let v = rng.vec(rows * cols, 0.8);
        if int {
            Mat::quantise(rows, cols, &v)
        } else {
            Mat::float(rows, cols, &v)
        }
    };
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
        Net::Input { h: 6, w: 0, d: 1 },
        Net::series(vec![
            Net::Convolve { ni: 1, hx: 1, hy: 1 },
            Net::Fc {
                ty: "Tanh",
                ni: 9,
                no: 4,
                w: m(rng, 4, 10),
            },
        ]),
        Net::Maxpool { ni: 4, x: 2, y: 2 },
        Net::Plumb {
            ty: "XYTranspose",
            children: vec![lstm(rng, "SummLSTM", 4, 5)],
        },
        lstm(rng, "LSTM", 5, 6),
        Net::Plumb {
            ty: "RTLReversed",
            children: vec![lstm(rng, "LSTM", 6, 3)],
        },
        Net::Fc {
            ty: "Softmax",
            ni: 3,
            no: classes,
            w: m(rng, classes, 4),
        },
    ])
}

pub(crate) fn inline_file(int: bool, seed: u64) -> (Vec<u8>, Net) {
    let mut rng = Rng(seed);
    let net = small_net(&mut rng, int, CHARS.len());
    let set = unicharset_text(&CHARS);
    let lstm = lstm_component(
        &net,
        "[1,6,0,1 Ct3,3,4 Mp2,2 Lfys5 Lfx6 Lrx3 O1c6]",
        if int { 1 } else { 0 },
        2,
        Some((&set, None)),
    );
    (container(&[(17, lstm), (23, b"4.00.00alpha:test".to_vec())]), net)
}

fn matrices(n: &Network, out: &mut Vec<WeightMatrix>) {
    match &n.layer {
        Layer::FullyConnected(w) => out.push(w.clone()),
        Layer::Lstm(l) => {
            out.extend(l.gates.iter().cloned());
            if let Some(s) = &l.softmax {
                matrices(s, out);
            }
        }
        Layer::Plumbing(s) => s.iter().for_each(|c| matrices(c, out)),
        _ => {}
    }
}

fn spec_matrices(n: &Net, out: &mut Vec<Mat>) {
    match n {
        Net::Fc { w, .. } => out.push(w.clone()),
        Net::Lstm { gates, softmax, .. } => {
            out.extend(gates.iter().cloned());
            if let Some(s) = softmax {
                spec_matrices(s, out);
            }
        }
        Net::Plumb { children, .. } => children.iter().for_each(|c| spec_matrices(c, out)),
        _ => {}
    }
}

#[test]
fn round_trips_an_int_model_with_inline_charset() {
    let (file, spec) = inline_file(true, 7);
    let model = Model::load(&file).unwrap();
    assert_eq!(model.version(), "4.00.00alpha:test");
    assert_eq!(model.network_spec(), "[1,6,0,1 Ct3,3,4 Mp2,2 Lfys5 Lfx6 Lrx3 O1c6]");
    assert!(model.is_int_mode());
    assert!(!model.is_recoding());
    assert_eq!(model.null_char(), 2);
    assert_eq!(model.unicharset().len(), 6);
    assert_eq!(model.unicharset().text(0), " ");
    assert_eq!(model.recoder().decode(&[4]), Some(4));
    assert_eq!(model.input_shape().height, 6);
    assert_eq!(model.input_height(), 6);
    assert_eq!(model.num_outputs(), 6);
    assert_eq!(model.x_scale(), 2);
    let net = model.network();
    assert_eq!(net.kind, NetworkType::Series);
    assert_eq!((net.ni, net.no), (6, 6));
    assert!(net.is_int());
    let kinds: Vec<NetworkType> = net.children().iter().map(|c| c.kind).collect();
    use NetworkType as T;
    assert_eq!(
        kinds,
        [T::Input, T::Series, T::Maxpool, T::XyTranspose, T::Lstm, T::XReversed, T::Softmax]
    );
    match &net.children()[3].children()[0].layer {
        Layer::Lstm(l) => assert_eq!((l.ns, l.na, l.nf, l.is_2d), (5, 9, 0, false)),
        other => panic!("{other:?}"),
    }
    let mut got = Vec::new();
    matrices(net, &mut got);
    let mut want = Vec::new();
    spec_matrices(&spec, &mut want);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        let (
            Weights::Int { w: gw, scales },
            Mat::Int {
                rows,
                cols,
                w: ww,
                scales: ws,
            },
        ) = (&g.weights, w)
        else {
            panic!("expected int weights");
        };
        assert_eq!((g.rows, g.cols), (*rows, *cols));
        assert_eq!(gw, ww);
        for (a, b) in scales.iter().zip(ws) {
            assert!((*a as f64 - b / 127.0).abs() < 1e-9);
        }
    }
    assert_eq!(net.weight_count(), want.iter().map(|m| m.rows() * m.cols()).sum::<usize>());
}

#[test]
fn round_trips_a_float_model() {
    let (file, spec) = inline_file(false, 9);
    let model = Model::load(&file).unwrap();
    assert!(!model.is_int_mode());
    assert!(!model.network().is_int());
    let mut got = Vec::new();
    matrices(model.network(), &mut got);
    let mut want = Vec::new();
    spec_matrices(&spec, &mut want);
    for (g, w) in got.iter().zip(&want) {
        let Weights::Float(gw) = &g.weights else {
            panic!("expected float weights")
        };
        for (a, b) in gw.iter().zip(w.values()) {
            assert_eq!(*a, b as f32);
        }
    }
}

#[test]
fn reads_separate_charset_and_recoder_from_gzip() {
    // Characters spelled with two codes, as large alphabets are.
    let chars = [
        (" ", 0, "Common", 10),
        ("Joined", 7, "Han", 0),
        ("|Broken|0|1", 0xf, "Common", 0),
        ("\u{4e00}", 1, "Han", 0),
        ("\u{4e01}", 1, "Han", 0),
    ];
    let codes = vec![vec![0], vec![1], vec![2], vec![3, 5], vec![3, 4]];
    let mut rng = Rng(3);
    let net = small_net(&mut rng, true, 6);
    let lstm = lstm_component(&net, "[spec]", 1 | 64, 2, None);
    let file = container(&[
        (0, b"lstm_use_matrix 1\n".to_vec()),
        (17, lstm),
        (21, unicharset_text(&chars).into_bytes()),
        (22, recoder_bytes(&codes)),
    ]);
    let gz = tools_flate::gzip_compress(&file, 6);
    let model = Model::load(&gz).unwrap();
    assert!(model.is_recoding());
    assert_eq!(model.version(), "Pre-4.0.0");
    assert_eq!(model.config(), "lstm_use_matrix 1\n");
    assert_eq!(model.recoder().code_range(), 6);
    assert_eq!(model.recoder().decode(&[3, 4]), Some(4));
    assert_eq!(model.recoder().decode(&[3, 5]), Some(3));
    assert_eq!(model.unicharset().text(4), "\u{4e01}");
    assert_eq!(model.unicharset().get(3).unwrap().script, "Han");
}

#[test]
fn reads_inline_recoder() {
    let codes = vec![vec![0], vec![1], vec![2], vec![3], vec![5, 4], vec![3, 4]];
    let mut rng = Rng(4);
    let net = small_net(&mut rng, true, 6);
    let set = unicharset_text(&CHARS);
    let rec = recoder_bytes(&codes);
    let lstm = lstm_component(&net, "s", 1 | 64, 2, Some((&set, Some(&rec))));
    let model = Model::load(&container(&[(17, lstm)])).unwrap();
    assert_eq!(model.recoder().decode(&[5, 4]), Some(4));
    assert_eq!(model.recoder().decode(&[3]), Some(3));
    assert_eq!(model.recoder().decode(&[3, 4]), Some(5));
}

#[test]
fn reads_training_and_old_weight_layouts() {
    // A float softmax layer stored with training data (updates and Adam sums)
    // and one in the older single-precision layout.
    let header = |b: &mut Bytes, training: i8| {
        b.i8(0).str("Softmax").i8(training).i8(1).i32(128).i32(1).i32(2).i32(4).str("out");
    };
    let mut b = Bytes::default();
    header(&mut b, 1);
    b.u8(128 | 4);
    for _ in 0..3 {
        b.i32(2).i32(2).f64(0.0).f64(1.0).f64(2.0).f64(3.0).f64(4.0);
    }
    let (net, used) = Network::parse(&b.0, false).unwrap();
    assert_eq!(used, b.0.len());
    assert_eq!(
        net.layer,
        Layer::FullyConnected(WeightMatrix {
            rows: 2,
            cols: 2,
            weights: Weights::Float(vec![1.0, 2.0, 3.0, 4.0])
        })
    );
    let mut b = Bytes::default();
    header(&mut b, 0);
    b.u8(1).i32(2).i32(2).i8(0).i8(1).i8(-2).i8(3).i8(-4).u32(2).f32(0.5).f32(0.25);
    let (net, _) = Network::parse(&b.0, false).unwrap();
    assert_eq!(
        net.layer,
        Layer::FullyConnected(WeightMatrix {
            rows: 2,
            cols: 2,
            weights: Weights::Int {
                w: vec![1, -2, 3, -4],
                scales: vec![0.5 / 127.0, 0.25 / 127.0]
            }
        })
    );
}

#[test]
fn reads_int_weights_with_padded_scales() {
    // Real language files round the scale list up to a whole block of
    // outputs: here 2 rows carry 4 scales, and the last 2 are unused.
    let header = |b: &mut Bytes| {
        b.i8(0).str("Softmax").i8(0).i8(1).i32(128).i32(1).i32(2).i32(4).str("out");
    };
    let mut b = Bytes::default();
    header(&mut b);
    b.u8(128 | 1).i32(2).i32(2).i8(0).i8(1).i8(-2).i8(3).i8(-4);
    b.u32(4).f64(0.5).f64(0.25).f64(9.0).f64(9.0);
    let (net, used) = Network::parse(&b.0, false).unwrap();
    assert_eq!(used, b.0.len());
    assert_eq!(
        net.layer,
        Layer::FullyConnected(WeightMatrix {
            rows: 2,
            cols: 2,
            weights: Weights::Int {
                w: vec![1, -2, 3, -4],
                scales: vec![0.5 / 127.0, 0.25 / 127.0]
            }
        })
    );
    // Fewer scales than rows, or far more, is still damage.
    for n in [1u32, 2 + 65] {
        let mut b = Bytes::default();
        header(&mut b);
        b.u8(128 | 1).i32(2).i32(2).i8(0).i8(1).i8(-2).i8(3).i8(-4).u32(n);
        for _ in 0..n {
            b.f64(0.5);
        }
        assert!(Network::parse(&b.0, false).is_err(), "{n} scales");
    }
}

#[test]
fn reads_numbered_layer_types_and_learning_rates() {
    let mut b = Bytes::default();
    // Series by number (9) with per-layer learning rates.
    b.i8(9).i8(0).i8(0).i32(64).i32(0).i32(0).i32(0).str("s");
    b.u32(1);
    b.i8(0)
        .str("Input")
        .i8(0)
        .i8(0)
        .i32(0)
        .i32(4)
        .i32(1)
        .i32(0)
        .str("in")
        .i32(1)
        .i32(4)
        .i32(0)
        .i32(1)
        .i32(0);
    b.u32(1).f32(0.1);
    let (net, used) = Network::parse(&b.0, false).unwrap();
    assert_eq!(used, b.0.len());
    assert_eq!((net.kind, net.ni, net.no), (NetworkType::Series, 4, 1));
}

#[test]
fn big_endian_container() {
    let mut b = Vec::new();
    b.extend(24u32.to_be_bytes());
    for i in 0..24 {
        b.extend(if i == 23 {
            (4 + 8 * 24i64).to_be_bytes()
        } else {
            (-1i64).to_be_bytes()
        });
    }
    b.extend_from_slice(b"v5");
    let td = TrainedData::parse(&b).unwrap();
    assert!(td.is_byte_swapped());
    assert_eq!(td.version(), "v5");
    assert_eq!(td.component(ComponentType::Lstm), None);
    assert!(matches!(Model::from_trained_data(&td), Err(Error::Unsupported(_))));
}

#[test]
fn every_truncation_fails_cleanly() {
    // The version string is the last component, so it may lose bytes and
    // still load; stop before it.
    let (file, _) = inline_file(true, 11);
    for len in 0..file.len() - b"4.00.00alpha:test".len() {
        assert!(Model::load(&file[..len]).is_err(), "prefix {len} loaded");
    }
}

#[test]
fn corrupted_files_never_panic() {
    let (file, _) = inline_file(true, 12);
    let mut rng = Rng(99);
    for _ in 0..3000 {
        let mut f = file.clone();
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(f.len() as u64) as usize;
            f[i] = rng.next() as u8;
        }
        let _ = Model::load(&f);
    }
    for _ in 0..500 {
        let n = rng.below(400) as usize;
        let f: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        assert!(Model::load(&f).is_err());
    }
    let mut gz = tools_flate::gzip_compress(&file, 6);
    gz.truncate(gz.len() / 2);
    assert!(matches!(Model::load(&gz), Err(Error::Decompress(_))));
}

#[test]
fn rejects_mismatched_layers() {
    let mut rng = Rng(5);
    let bad = Net::series(vec![
        Net::Input { h: 4, w: 0, d: 1 },
        Net::Fc {
            ty: "Softmax",
            ni: 2,
            no: 3,
            w: Mat::float(3, 3, &rng.vec(9, 1.0)),
        },
    ]);
    let lstm = lstm_component(&bad, "s", 0, 0, Some((&unicharset_text(&CHARS[..3]), None)));
    assert!(matches!(Model::load(&container(&[(17, lstm)])), Err(Error::Corrupt(_))));
    // A network that does not end in a softmax.
    let no_softmax = Net::series(vec![
        Net::Input { h: 4, w: 0, d: 1 },
        Net::Fc {
            ty: "Tanh",
            ni: 1,
            no: 3,
            w: Mat::float(3, 2, &rng.vec(6, 1.0)),
        },
    ]);
    let lstm = lstm_component(&no_softmax, "s", 0, 0, Some((&unicharset_text(&CHARS[..3]), None)));
    assert!(matches!(Model::load(&container(&[(17, lstm)])), Err(Error::Unsupported(_))));
}
