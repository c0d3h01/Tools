//! Quantizer quality against recorded floors (and the reference numbers
//! measured with Pillow's quantize() by scripts/check_quant.py), plus
//! transparency, sharpness and determinism checks.

use std::path::PathBuf;
use tools_png::*;

fn data(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn load(name: &str) -> (Vec<u8>, u32, u32) {
    let png = std::fs::read(data("images").join(name)).unwrap();
    let d = decode(&png, &DecodeOptions::default()).unwrap();
    (d.pixels.as_u8().unwrap().to_vec(), d.header.width, d.header.height)
}

fn psnr(a: &[u8], q: &Quantized) -> f64 {
    let mut se = 0.0f64;
    for (p, &i) in a.chunks_exact(4).zip(&q.indices) {
        let c = q.palette[i as usize];
        for k in 0..4 {
            let d = f64::from(p[k]) - f64::from(c[k]);
            se += d * d;
        }
    }
    let mse = se / a.len() as f64;
    if mse == 0.0 {
        99.0
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

#[test]
fn quality_beats_the_reference_and_holds_its_floor() {
    let floors = std::fs::read_to_string(data("quant_floors.txt")).unwrap();
    let mut report = String::new();
    for line in floors.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (name, n) = (f[0], f[1].parse::<u16>().unwrap());
        let (pillow, ours, ours_dither): (f64, f64, f64) = (f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap());
        let (rgba, w, h) = load(name);
        for (dither, floor) in [(0.0, ours), (0.5, ours_dither)] {
            let q = quantize(
                &rgba,
                w,
                h,
                &QuantizeOptions {
                    max_colors: n,
                    dither,
                    ..QuantizeOptions::default()
                },
            )
            .unwrap();
            assert!(q.palette.len() <= n as usize);
            let p = psnr(&rgba, &q);
            report.push_str(&format!("{name} {n} dither {dither}: {p:.2} dB (reference {pillow:.2})\n"));
            assert!(p >= floor - 0.3, "{name} {n} dither {dither}: {p:.2} dB below floor {floor:.2}");
            assert!(p > pillow, "{name} {n} dither {dither}: {p:.2} dB not above reference {pillow:.2}");
        }
    }
    println!("{report}");
}

#[test]
fn transparent_pixels_stay_transparent() {
    let (rgba, w, h) = load("icon.png");
    for n in [2u16, 16, 256] {
        for dither in [0.0, 1.0] {
            let q = quantize(
                &rgba,
                w,
                h,
                &QuantizeOptions {
                    max_colors: n,
                    dither,
                    ..QuantizeOptions::default()
                },
            )
            .unwrap();
            for (p, &i) in rgba.chunks_exact(4).zip(&q.indices) {
                let c = q.palette[i as usize];
                if p[3] == 0 {
                    assert_eq!(c, [0, 0, 0, 0]);
                }
                if p[3] == 255 && n >= 16 {
                    assert!(c[3] >= 200, "opaque pixel became {c:?}");
                }
            }
        }
    }
}

#[test]
fn flat_areas_stay_solid_with_full_dithering() {
    let (rgba, w, h) = load("screenshot.png");
    let q = quantize(
        &rgba,
        w,
        h,
        &QuantizeOptions {
            max_colors: 16,
            dither: 1.0,
            ..QuantizeOptions::default()
        },
    )
    .unwrap();
    let (w, h) = (w as usize, h as usize);
    // Every pixel inside an exactly flat 3x3 area maps to the same entry as
    // the other pixels of that colour in flat areas.
    let mut by_colour: std::collections::HashMap<[u8; 4], u8> = std::collections::HashMap::new();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let o = (y * w + x) * 4;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    };
    let mut checked = 0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let c = px(x, y);
            let flat = (y - 1..=y + 1).all(|yy| (x - 1..=x + 1).all(|xx| px(xx, yy) == c));
            if flat {
                let i = q.indices[y * w + x];
                assert_eq!(*by_colour.entry(c).or_insert(i), i, "flat colour {c:?} dithered at {x},{y}");
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000);
}

#[test]
fn deterministic_and_exact_when_possible() {
    let (rgba, w, h) = load("photo.png");
    let o = QuantizeOptions {
        max_colors: 64,
        dither: 0.5,
        ..QuantizeOptions::default()
    };
    assert_eq!(quantize(&rgba, w, h, &o).unwrap(), quantize(&rgba, w, h, &o).unwrap());
    let (rgba, w, h) = load("sample-image.png");
    let q = quantize(
        &rgba,
        w,
        h,
        &QuantizeOptions {
            max_colors: 256,
            ..QuantizeOptions::default()
        },
    )
    .unwrap();
    // The sample image has more than 256 colours, so this is lossy...
    assert!(!q.exact);
    // ...but a 7-colour crop of flat areas is exact.
    let small: Vec<u8> = [[255u8, 0, 255, 255], [0, 0, 220, 255], [10, 240, 230, 255], [0, 0, 0, 0]]
        .iter()
        .cycle()
        .take(100)
        .flatten()
        .copied()
        .collect();
    let q = quantize(&small, 10, 10, &QuantizeOptions::default()).unwrap();
    assert!(q.exact);
    assert_eq!(q.palette.len(), 4);
}

#[test]
fn bad_quantizer_input_is_an_error() {
    assert!(quantize(&[0; 12], 2, 2, &QuantizeOptions::default()).is_err());
    assert!(quantize(&[], 0, 0, &QuantizeOptions::default()).is_err());
    // A budget of 0 or 1 is raised to 2.
    let q = quantize(
        &[1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255],
        3,
        1,
        &QuantizeOptions {
            max_colors: 0,
            ..QuantizeOptions::default()
        },
    )
    .unwrap();
    assert_eq!(q.palette.len(), 2);
}

#[test]
fn lossy_png_round_trips_and_shrinks() {
    for name in ["photo.png", "screenshot.png", "icon.png"] {
        let (rgba, w, h) = load(name);
        let original = std::fs::read(data("images").join(name)).unwrap();
        for colors in [256u16, 64] {
            let png = encode_lossy(
                &rgba,
                w,
                h,
                &LossyOptions {
                    max_colors: colors,
                    ..LossyOptions::default()
                },
            )
            .unwrap();
            assert!(png.len() < original.len(), "{name} {colors}: {} vs {}", png.len(), original.len());
            let d = decode(&png, &DecodeOptions::default()).unwrap();
            let back = d.pixels.as_u8().unwrap();
            let distinct: std::collections::HashSet<&[u8]> = back.chunks(4).collect();
            assert!(distinct.len() <= colors as usize);
        }
    }
}
