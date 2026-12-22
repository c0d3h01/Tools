//! Pins the exact output of the stream filters and the JPEG header reader:
//! LZWDecode (both `/EarlyChange` values, truncated and damaged data, the
//! size limit), every predictor, RunLengthDecode and `jpeg_info` on every
//! JPEG fixture in the repository and on every prefix of them.
//!
//! The expected lines are in `tests/data/codec_pins.txt`. A failing test
//! prints the lines it produced.

use std::fs;
use std::path::PathBuf;

use tools_pdf::filters::predictor::{self, Predictor};
use tools_pdf::filters::{self, ascii, lzw, Filter};
use tools_pdf::{hash128, jpeg_info, Dict};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn digest(b: &[u8]) -> String {
    format!("{} {}", b.len(), hex(&hash128(b)))
}

fn show(r: &tools_pdf::Result<Vec<u8>>) -> String {
    match r {
        Ok(v) => format!("ok {}", digest(v)),
        Err(e) => format!("err {e}"),
    }
}

/// Folds many results into one pinned line.
#[derive(Default)]
struct Fold(Vec<u8>);

impl Fold {
    fn add(&mut self, line: String) {
        self.0.extend_from_slice(line.as_bytes());
        self.0.push(b'\n');
    }

    fn line(&self, tag: &str) -> String {
        format!("{tag} folded {}", digest(&self.0))
    }
}

/// Compares `lines` with the pinned lines that start with `section`.
fn check(section: &str, lines: &[String]) {
    let pins = include_str!("data/codec_pins.txt");
    let want: Vec<&str> = pins.lines().filter(|l| l.starts_with(section)).collect();
    let got: Vec<&str> = lines.iter().map(String::as_str).collect();
    if want != got {
        println!("---- {section} pins ----");
        for l in &got {
            println!("{l}");
        }
        let first = want.iter().zip(&got).position(|(a, b)| a != b).unwrap_or(want.len().min(got.len()));
        panic!(
            "{section}: output changed at line {first} (pinned {}, got {}): {:?} vs {:?}",
            want.len(),
            got.len(),
            want.get(first),
            got.get(first)
        );
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, n: usize, alphabet: u64) -> Vec<u8> {
        (0..n).map(|_| (self.next() % alphabet) as u8).collect()
    }
}

/// A reference LZW encoder (MSB first) for either `/EarlyChange` value,
/// kept here so the decoder's input does not depend on the crate's own
/// encoder.
fn lzw_encode(data: &[u8], early: bool) -> Vec<u8> {
    let early = u32::from(early);
    let mut out = Vec::new();
    let (mut acc, mut nbits) = (0u64, 0u32);
    let mut emit = |code: u32, width: u32, out: &mut Vec<u8>| {
        acc = (acc << width) | u64::from(code);
        nbits += width;
        while nbits >= 8 {
            out.push((acc >> (nbits - 8)) as u8);
            nbits -= 8;
        }
    };
    let mut dict = std::collections::HashMap::new();
    let (mut next, mut width) = (258u32, 9u32);
    emit(256, width, &mut out);
    let mut cur: Option<u32> = None;
    for &b in data {
        let Some(c) = cur else {
            cur = Some(u32::from(b));
            continue;
        };
        if let Some(&code) = dict.get(&(c, b)) {
            cur = Some(code);
            continue;
        }
        emit(c, width, &mut out);
        dict.insert((c, b), next);
        next += 1;
        if next + early > (1 << width) && width < 12 {
            width += 1;
        }
        if next >= 4094 {
            emit(256, width, &mut out);
            dict.clear();
            next = 258;
            width = 9;
        }
        cur = Some(u32::from(b));
    }
    if let Some(c) = cur {
        emit(c, width, &mut out);
        next += 1;
        if next + early > (1 << width) && width < 12 {
            width += 1;
        }
    }
    emit(257, width, &mut out);
    if nbits > 0 {
        out.push((acc << (8 - nbits)) as u8);
    }
    out
}

fn params(pairs: &[(&str, i64)]) -> Dict {
    let mut d = Dict::new();
    for &(k, v) in pairs {
        d.set(k, v);
    }
    d
}

#[test]
fn lzw_decode_is_pinned() {
    let mut lines = Vec::new();
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let iso = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
    for early in [true, false] {
        lines.push(format!("lzw iso early={early} {}", show(&lzw::decode(&iso, early, 1 << 20))));
    }
    let payloads: Vec<(String, Vec<u8>)> = [
        (0usize, 2u64),
        (1, 256),
        (2, 256),
        (100, 3),
        (5000, 4),
        (5000, 256),
        (70_000, 5),
        (300_000, 2),
    ]
    .iter()
    .map(|&(n, a)| (format!("{n}x{a}"), rng.bytes(n, a)))
    .chain([("runs".to_string(), vec![b'x'; 100_000])])
    .collect();
    for (name, src) in &payloads {
        for early in [true, false] {
            let enc = lzw_encode(src, early);
            let tag = format!("lzw {name} early={early}");
            let full = lzw::decode(&enc, early, 1 << 24);
            assert_eq!(full.as_deref().ok(), Some(&src[..]), "{tag}");
            lines.push(format!("{tag} enc {} dec {}", digest(&enc), show(&full)));
            // Read with the other EarlyChange value: damaged, decoded as far as it goes.
            lines.push(format!("{tag} other {}", show(&lzw::decode(&enc, !early, 1 << 24))));
            // Without the end-of-data code (the last byte or two dropped).
            for cut in [1usize, 2] {
                if enc.len() > cut {
                    let d = lzw::decode(&enc[..enc.len() - cut], early, 1 << 24);
                    lines.push(format!("{tag} drop{cut} {}", show(&d)));
                }
            }
            // Truncated at a few points.
            for k in [1usize, 2, 3, 7] {
                let cut = enc.len() * k / 8;
                lines.push(format!("{tag} cut{k}/8 {}", show(&lzw::decode(&enc[..cut], early, 1 << 24))));
            }
            // The size limit, just below, at and above the decoded size.
            for max in [src.len().saturating_sub(1), src.len(), src.len() + 1, 1000] {
                lines.push(format!("{tag} max{max} {}", show(&lzw::decode(&enc, early, max))));
            }
            // A flipped byte in the middle.
            if enc.len() > 4 {
                let mut bad = enc.clone();
                let mid = bad.len() / 2;
                bad[mid] ^= 0x5A;
                lines.push(format!("{tag} flip {}", show(&lzw::decode(&bad, early, 1 << 24))));
            }
        }
    }
    // Garbage.
    let mut folds = [Fold::default(), Fold::default()];
    for i in 0..200 {
        let n = (rng.next() % 600) as usize;
        let g = rng.bytes(n, 256);
        for (fold, early) in folds.iter_mut().zip([true, false]) {
            fold.add(format!("{i} {}", show(&lzw::decode(&g, early, 1 << 20))));
        }
    }
    lines.push(folds[0].line("lzw garbage early=true"));
    lines.push(folds[1].line("lzw garbage early=false"));
    // Short streams and special codes in odd places (9-bit codes, MSB first).
    let odd: [(&str, &[u8]); 8] = [
        ("empty", &[]),
        ("one byte", &[0x80]),
        ("clear clear", &[0x80, 0x40, 0x00]),
        ("clear end", &[0x80, 0x40, 0x40]),
        ("clear 258", &[0x80, 0x40, 0x80]),
        ("literal then 259", &[0x20, 0xC0, 0xC0]),
        ("literal zeros", &[0x00, 0x00, 0x00, 0x00]),
        ("literals", &[0x40, 0x10, 0x04, 0x01, 0x00]),
    ];
    for (name, d) in odd {
        for early in [true, false] {
            lines.push(format!("lzw odd {name} early={early} {}", show(&lzw::decode(d, early, 1 << 20))));
        }
    }
    // Through the filter, with /EarlyChange and a predictor.
    let src = rng.bytes(6 * 40, 7);
    let pred = predictor::png_up(&src, 6);
    for early in [1i64, 0] {
        let enc = lzw_encode(&pred, early == 1);
        let p = params(&[("EarlyChange", early), ("Predictor", 12), ("Columns", 6)]);
        let out = filters::decode_one(&enc, &Filter::Lzw, Some(&p), 1 << 20);
        assert_eq!(out.as_deref().ok(), Some(&src[..]));
        lines.push(format!("lzw filter early={early} {}", show(&out)));
        let p = params(&[("EarlyChange", early)]);
        lines.push(format!(
            "lzw filter noparms early={early} {}",
            show(&filters::decode_one(&enc, &Filter::Lzw, Some(&p), 1 << 20))
        ));
        lines.push(format!(
            "lzw filter small early={early} {}",
            show(&filters::decode_one(&enc, &Filter::Lzw, Some(&p), 100))
        ));
    }
    let enc = lzw_encode(&src, true);
    lines.push(format!(
        "lzw filter default {}",
        show(&filters::decode_one(&enc, &Filter::Lzw, None, 1 << 20))
    ));
    // The crate's own encoder round-trips (its bytes are not pinned).
    for (name, src) in &payloads {
        assert_eq!(lzw::decode(&lzw::encode(src), true, 1 << 24).unwrap(), *src, "encode {name}");
    }
    check("lzw ", &lines);
}

fn pred(predictor: i64, colors: usize, bpc: usize, columns: usize) -> Predictor {
    Predictor {
        predictor,
        colors,
        bpc,
        columns,
    }
}

#[test]
fn predictors_are_pinned() {
    let mut lines = Vec::new();
    let mut rng = Rng(0xfeed_beef_1234_5678);
    for p in [2i64, 10, 11, 12, 13, 14, 15] {
        for colors in [1usize, 3, 4] {
            for bpc in [1usize, 2, 4, 8, 16] {
                let mut fold = Fold::default();
                for columns in [1usize, 5, 7] {
                    let pr = pred(p, colors, bpc, columns);
                    let row = pr.row_bytes().unwrap();
                    let stride = if p == 2 { row } else { row + 1 };
                    let rows = 5;
                    let mut data = rng.bytes(stride * rows, 256);
                    if p >= 10 {
                        // Row tags 0 to 4, plus invalid 5 and 255 now and then.
                        for r in 0..rows {
                            let t = rng.next() % 9;
                            data[r * stride] = match t {
                                0..=4 => t as u8,
                                5 | 6 => (p - 10).min(4) as u8,
                                7 => 5,
                                _ => 255,
                            };
                        }
                    }
                    fold.add(format!("{columns} full {}", show(&predictor::undo(&data, &pr))));
                    // A short final row, and one with only part of a row.
                    let mut cuts = vec![1usize, stride / 2 + 1, stride - 1];
                    cuts.sort_unstable();
                    cuts.dedup();
                    for cut in cuts.into_iter().filter(|&c| c > 0 && c < data.len()) {
                        let d = &data[..data.len() - cut];
                        fold.add(format!("{columns} short{cut} {}", show(&predictor::undo(d, &pr))));
                    }
                    fold.add(format!("{columns} tiny {}", show(&predictor::undo(&data[..1], &pr))));
                }
                lines.push(fold.line(&format!("pred p={p} colors={colors} bpc={bpc}")));
            }
        }
    }
    // Rows that only differ in their filter, on known data.
    let src: Vec<u8> = (0..3 * 5 * 7).map(|i| (i * 37 % 251) as u8).collect();
    lines.push(format!("pred up {}", digest(&predictor::png_up(&src, 15))));
    for row in [1usize, 2, 7, 15, 16, 200] {
        lines.push(format!("pred png_up row={row} {}", digest(&predictor::png_up(&src, row))));
    }
    lines.push(format!("pred png_up empty {}", digest(&predictor::png_up(&[], 4))));
    for (colors, bpc, columns) in [(1usize, 8usize, 7usize), (3, 8, 5), (1, 16, 3), (1, 1, 11)] {
        let r = filters::flate_encode_png_up(&src, colors, bpc, columns, 6).map(|(z, d)| {
            let mut v = z;
            v.extend_from_slice(format!("{d:?}").as_bytes());
            v
        });
        lines.push(format!("pred flate_png_up {colors} {bpc} {columns} {}", show(&r)));
    }
    // Parameters that are refused or ignored.
    let data = [2u8, 1, 2, 3, 2, 1, 9, 9];
    for (p, colors, bpc, columns) in [
        (0i64, 1usize, 8usize, 3usize),
        (1, 1, 8, 3),
        (2, 1, 7, 3),
        (2, 0, 8, 3),
        (12, 1, 7, 3),
        (12, 0, 8, 3),
        (12, 1, 8, 0),
        (12, 257, 8, 3),
        (12, 200, 16, usize::MAX / 2),
        (2, 1, 32, 3),
        (3, 1, 8, 3),
        (5, 1, 8, 3),
        (9, 1, 8, 3),
        (16, 1, 8, 3),
        (-1, 1, 8, 3),
    ] {
        lines.push(format!(
            "pred params p={p} colors={colors} bpc={bpc} columns={columns} {}",
            show(&predictor::undo(&data, &pred(p, colors, bpc, columns)))
        ));
    }
    // Through the filters, from /DecodeParms.
    let rows: Vec<u8> = rng.bytes(3 * 9 * 6, 256);
    for (p, colors, bpc, columns) in [(15i64, 3i64, 8i64, 9i64), (2, 3, 8, 9), (12, 1, 16, 9), (2, 1, 1, 9), (2, 3, 16, 3)] {
        let z = filters::flate_encode(&rows, 6);
        let d = params(&[
            ("Predictor", p),
            ("Colors", colors),
            ("BitsPerComponent", bpc),
            ("Columns", columns),
        ]);
        lines.push(format!(
            "pred flate p={p} colors={colors} bpc={bpc} columns={columns} {}",
            show(&filters::decode_one(&z, &Filter::Flate, Some(&d), 1 << 20))
        ));
    }
    let z = filters::flate_encode(&rows, 6);
    let d = params(&[("Predictor", 12), ("Colors", -1)]);
    lines.push(format!(
        "pred flate negative {}",
        show(&filters::decode_one(&z, &Filter::Flate, Some(&d), 1 << 20))
    ));
    check("pred ", &lines);
}

#[test]
fn run_length_is_pinned() {
    let mut lines = Vec::new();
    let mut rng = Rng(42);
    let mut folds = [Fold::default(), Fold::default()];
    for i in 0..300 {
        let n = (rng.next() % 400) as usize;
        let mut g = rng.bytes(n, 256);
        // Fewer end-of-data bytes than chance would give in some cases.
        if i % 2 == 0 {
            for b in g.iter_mut() {
                if *b == 128 {
                    *b = 127;
                }
            }
        }
        for (fold, max) in folds.iter_mut().zip([1usize << 20, 100]) {
            fold.add(format!("{i} {}", show(&ascii::rl_decode(&g, max))));
        }
    }
    lines.push(folds[0].line("rl garbage max=1048576"));
    lines.push(folds[1].line("rl garbage max=100"));
    let fixed: [&[u8]; 8] = [
        &[],
        &[128],
        &[2, b'a', b'b', b'c', 254, b'z', 128, 0, b'q'],
        &[5, b'a'],
        &[129],
        &[129, 0, 129, 0, 129, 0],
        &[0, 1, 255, 2, 128],
        &[127],
    ];
    for (i, d) in fixed.iter().enumerate() {
        for max in [1usize << 20, 0, 1, 3, 4, 254, 255, 256, 257, 258] {
            lines.push(format!("rl fixed{i} max{max} {}", show(&ascii::rl_decode(d, max))));
        }
    }
    let src = rng.bytes(5000, 3);
    let enc = ascii::rl_encode(&src);
    assert_eq!(ascii::rl_decode(&enc, 1 << 20).unwrap(), src);
    lines.push(format!("rl encode {}", digest(&enc)));
    for max in [4999usize, 5000, 5001] {
        lines.push(format!("rl roundtrip max{max} {}", show(&ascii::rl_decode(&enc, max))));
        lines.push(format!(
            "rl filter max{max} {}",
            show(&filters::decode_one(&enc, &Filter::RunLength, None, max))
        ));
    }
    check("rl ", &lines);
}

fn jpeg_fixtures() -> Vec<(String, Vec<u8>)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for (label, dir) in [("pdf", root.join("tests/data")), ("jpeg", root.join("../jpeg/tests/data"))] {
        let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
            .collect();
        paths.sort();
        for p in paths {
            let name = format!("{label}/{}", p.file_name().unwrap().to_string_lossy());
            out.push((name, fs::read(&p).unwrap()));
        }
    }
    assert!(out.len() > 40);
    out
}

fn show_info(r: &tools_pdf::Result<tools_pdf::JpegInfo>) -> String {
    match r {
        Ok(i) => format!("{}x{} c{} b{} adobe={}", i.width, i.height, i.components, i.bits, i.adobe),
        Err(_) => "err".into(),
    }
}

/// A frame header with no tables or image data.
fn tiny_jpeg(w: u16, h: u16, comps: u8, before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8];
    v.extend_from_slice(&[0xFF, 0xE0, 0, 4, 0, 0]);
    v.extend_from_slice(before);
    v.extend_from_slice(&[0xFF, 0xC0]);
    v.extend_from_slice(&(8 + 3 * u16::from(comps)).to_be_bytes());
    v.push(8);
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&w.to_be_bytes());
    v.push(comps);
    for c in 0..comps {
        v.extend_from_slice(&[c + 1, 0x11, 0]);
    }
    v.extend_from_slice(after);
    v.extend_from_slice(&[0xFF, 0xD9]);
    v
}

#[test]
fn jpeg_info_is_pinned() {
    let mut lines = Vec::new();
    let adobe: &[u8] = b"\xFF\xEE\x00\x0EAdobe\x00\x64\x00\x00\x00\x00\x02";
    let com: &[u8] = b"\xFF\xFE\x00\x05hi!";
    let synthetic: Vec<(&str, Vec<u8>)> = vec![
        ("rgb", tiny_jpeg(640, 480, 3, &[], &[])),
        ("gray", tiny_jpeg(1, 1, 1, &[], &[])),
        ("cmyk", tiny_jpeg(10, 20, 4, &[], &[])),
        ("cmyk adobe before", tiny_jpeg(10, 20, 4, adobe, &[])),
        ("cmyk adobe after", tiny_jpeg(10, 20, 4, &[], adobe)),
        ("adobe after comment", tiny_jpeg(10, 20, 4, &[], &[com, adobe].concat())),
        ("max size", tiny_jpeg(65535, 65535, 3, &[], &[])),
        ("fill bytes", tiny_jpeg(3, 4, 3, b"\xFF\xFF\xFF", &[])),
        ("restart markers", tiny_jpeg(3, 4, 3, b"\xFF\xD0\xFF\xD7\xFF\x01", &[])),
        ("zero width", tiny_jpeg(0, 5, 3, &[], &[])),
        ("zero height", tiny_jpeg(5, 0, 3, &[], &[])),
        ("two components", tiny_jpeg(5, 5, 2, &[], &[])),
        ("scan first", tiny_jpeg(5, 5, 3, b"\xFF\xDA\x00\x02", &[])),
        ("end first", b"\xFF\xD8\xFF\xD9".to_vec()),
        ("soi only", b"\xFF\xD8".to_vec()),
        ("empty", Vec::new()),
        ("gif", b"GIF89a".to_vec()),
        ("bad length", b"\xFF\xD8\xFF\xE0\x00\x01\xFF\xD9".to_vec()),
    ];
    for (name, data) in &synthetic {
        lines.push(format!("jpeg synthetic {name} {}", show_info(&jpeg_info(data))));
    }
    for (name, data) in jpeg_fixtures() {
        lines.push(format!("jpeg {name} {}", show_info(&jpeg_info(&data))));
        // Every prefix, folded into one digest per file.
        let mut all = Vec::new();
        for cut in 0..data.len() {
            all.extend_from_slice(show_info(&jpeg_info(&data[..cut])).as_bytes());
            all.push(b'\n');
        }
        lines.push(format!("jpeg {name} prefixes {}", digest(&all)));
    }
    check("jpeg ", &lines);
}
