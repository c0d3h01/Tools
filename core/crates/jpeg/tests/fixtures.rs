//! Decodes every fixture in `tests/data` and compares the pixels with the
//! reference decoder's output (`NAME.ref`, made by `tests/gen/make_fixtures.py`).
//!
//! Exact equality is not expected (upsampling and IDCT rounding differ
//! between decoders), so the check is PSNR > 40 dB. A checksum of our own
//! output (`expected.txt`) catches unintended changes; regenerate it with
//! `JPEG_BLESS=1 cargo test -p tools-jpeg --test fixtures`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use tools_jpeg::{decode, decode_with, ColorSpace, DecodeOptions, Error};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn read(name: &str) -> Vec<u8> {
    fs::read(data_dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Max and mean absolute difference and PSNR.
pub fn stats(a: &[u8], b: &[u8]) -> (u8, f64, f64) {
    assert_eq!(a.len(), b.len());
    let mut max = 0u8;
    let mut sum = 0u64;
    let mut sq = 0u64;
    for (&x, &y) in a.iter().zip(b) {
        let d = x.abs_diff(y);
        max = max.max(d);
        sum += u64::from(d);
        sq += u64::from(d) * u64::from(d);
    }
    let n = a.len() as f64;
    let mse = sq as f64 / n;
    let psnr = if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    };
    (max, sum as f64 / n, psnr)
}

struct Entry {
    name: String,
    width: u32,
    height: u32,
    channels: usize,
}

fn manifest() -> Vec<Entry> {
    let text = String::from_utf8(read("manifest.txt")).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            Entry {
                name: f[0].to_string(),
                width: f[1].parse().unwrap(),
                height: f[2].parse().unwrap(),
                channels: f[3].parse().unwrap(),
            }
        })
        .collect()
}

fn expected() -> BTreeMap<String, u64> {
    let Ok(text) = fs::read_to_string(data_dir().join("expected.txt")) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            Some((f.next()?.to_string(), u64::from_str_radix(f.next()?, 16).ok()?))
        })
        .collect()
}

#[test]
fn fixtures_match_reference_decoder() {
    let bless = std::env::var_os("JPEG_BLESS").is_some();
    let want = expected();
    let mut got = BTreeMap::new();
    let mut report = String::new();
    let mut failures = Vec::new();
    for e in manifest() {
        let jpeg = read(&format!("{}.jpg", e.name));
        let reference = read(&format!("{}.ref", e.name));
        let img = match decode(&jpeg) {
            Ok(i) => i,
            Err(err) => {
                failures.push(format!("{}: {err}", e.name));
                continue;
            }
        };
        assert_eq!(
            (img.width, img.height, img.components()),
            (e.width, e.height, e.channels),
            "{}",
            e.name
        );
        // The reference decoder hands back non-inverted CMYK.
        let ours: Vec<u8> = if img.cmyk_inverted() {
            img.pixels.iter().map(|&v| 255 - v).collect()
        } else {
            img.pixels.clone()
        };
        let (max, mean, psnr) = stats(&ours, &reference);
        report.push_str(&format!(
            "{:<12} {:>4}x{:<4} {:?} max {:>3} mean {:.4} psnr {:>6.2} warnings {:?}\n",
            e.name, e.width, e.height, img.color, max, mean, psnr, img.warnings
        ));
        if psnr <= 40.0 {
            failures.push(format!("{}: PSNR {psnr:.2} dB", e.name));
        }
        if !img.warnings.is_empty() {
            failures.push(format!("{}: unexpected warnings {:?}", e.name, img.warnings));
        }
        let h = fnv(&img.pixels);
        if !bless {
            if let Some(&w) = want.get(&e.name) {
                if w != h {
                    failures.push(format!("{}: checksum {h:016x}, expected {w:016x}", e.name));
                }
            } else {
                failures.push(format!("{}: no expected checksum", e.name));
            }
        }
        got.insert(e.name, h);
    }
    println!("{report}");
    if bless {
        let mut text = String::from("# FNV-1a 64 of our decoded pixels; regenerate with JPEG_BLESS=1\n");
        for (k, v) in &got {
            text.push_str(&format!("{k} {v:016x}\n"));
        }
        fs::write(data_dir().join("expected.txt"), text).unwrap();
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn metadata_is_read() {
    for o in 1..=8u16 {
        let img = decode(&read(&format!("exif{o}.jpg"))).unwrap();
        assert_eq!(img.metadata.orientation, Some(o));
        let exif = img.metadata.exif.as_ref().unwrap();
        assert!(&exif[..2] == b"MM" || &exif[..2] == b"II");
        assert_eq!(tools_jpeg::meta::exif_orientation(exif), Some(o));
        let h = tools_jpeg::read_header(&read(&format!("exif{o}.jpg"))).unwrap();
        assert_eq!(h.metadata.orientation, Some(o));
    }
    let img = decode(&read("icc.jpg")).unwrap();
    let icc: Vec<u8> = (0..70000u32).map(|i| ((i * 7 + 3) % 256) as u8).collect();
    assert_eq!(img.metadata.icc_profile.as_deref(), Some(&icc[..]));

    let img = decode(&read("dpi.jpg")).unwrap();
    let j = img.metadata.jfif.unwrap();
    assert_eq!((j.units, j.x_density, j.y_density), (1, 300, 150));
    assert_eq!(img.metadata.comments, vec![b"hello comment".to_vec()]);

    let img = decode(&read("cmyk.jpg")).unwrap();
    assert_eq!(img.color, ColorSpace::Cmyk);
    assert_eq!(img.metadata.adobe.unwrap().transform, 0);
    let img = decode(&read("ycck.jpg")).unwrap();
    assert_eq!(img.metadata.adobe.unwrap().transform, 2);
    assert!(img.cmyk_inverted());

    let h = tools_jpeg::read_header(&read("prog420.jpg")).unwrap();
    assert_eq!(h.coding, tools_jpeg::Coding::Progressive);
    assert_eq!(h.sampling, vec![(2, 2), (1, 1), (1, 1)]);
    let h = tools_jpeg::read_header(&read("qt16.jpg")).unwrap();
    assert_eq!(h.coding, tools_jpeg::Coding::ExtendedSequential);
}

#[test]
fn cmyk_to_rgb_is_close_to_source() {
    // The CMYK fixtures were converted from the same RGB source as b444.
    let rgb_ref = read("b444.ref");
    for name in ["cmyk.jpg", "ycck.jpg"] {
        let img = decode(&read(name)).unwrap();
        let rgb = img.to_rgb();
        let (_, mean, psnr) = stats(&rgb, &rgb_ref);
        println!("{name} vs RGB source: mean {mean:.2} psnr {psnr:.2}");
        assert!(psnr > 25.0, "{name}: {psnr}");
    }
}

#[test]
fn truncated_files_decode_with_warnings() {
    for (name, full) in [("trunc420.jpg", "b420.ref"), ("trunc_prog.jpg", "prog420.ref")] {
        let img = decode(&read(name)).unwrap();
        assert!(!img.warnings.is_empty(), "{name}");
        let reference = read(full);
        if name == "trunc420.jpg" {
            // Sequential: the top of the picture must be exact.
            let rows = 16 * img.width as usize * 3;
            let (max, _, _) = stats(&img.pixels[..rows], &reference[..rows]);
            assert_eq!(max, 0, "{name}");
        } else {
            // Progressive: every pixel has its coarse scans, only refinement is lost.
            let (_, _, psnr) = stats(&img.pixels, &reference);
            println!("{name}: psnr {psnr:.2}, warnings {:?}", img.warnings);
            assert!(psnr > 25.0, "{name}: {psnr}");
        }
        let strict = DecodeOptions {
            strict: true,
            ..DecodeOptions::default()
        };
        assert!(matches!(decode_with(&read(name), &strict), Err(Error::Damaged(_))));
    }
}

#[test]
fn damaged_restart_intervals_resync() {
    let img = decode(&read("rst_damaged.jpg")).unwrap();
    assert!(!img.warnings.is_empty());
    let reference = read("rst420.ref");
    let (_, mean, psnr) = stats(&img.pixels, &reference);
    println!("rst_damaged: mean {mean:.3} psnr {psnr:.2} warnings {:?}", img.warnings);
    // Only a few MCUs are lost; the rest of the image is intact.
    assert!(psnr > 18.0, "{psnr}");
    let diff_px = img
        .pixels
        .chunks(3)
        .zip(reference.chunks(3))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    let total = (img.width * img.height) as usize;
    println!("rst_damaged: {diff_px} of {total} pixels differ");
    assert!(diff_px * 5 < total);
}

#[test]
fn unsupported_variants_are_reported() {
    let base = read("b420.jpg");
    let sof = base.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    for (byte, what) in [
        (0xC3u8, "lossless"),
        (0xC9, "arithmetic"),
        (0xCA, "arithmetic"),
        (0xC5, "hierarchical"),
    ] {
        let mut d = base.clone();
        d[sof + 1] = byte;
        let err = decode(&d).unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err}");
        assert!(err.to_string().contains(what), "{err}");
    }
    let mut d = base.clone();
    d[sof + 4] = 12; // precision
    let err = decode(&d).unwrap_err();
    assert!(err.to_string().contains("12-bit"), "{err}");
}

#[test]
fn color_transform_override() {
    let jpeg = read("b444.jpg");
    let opts = DecodeOptions {
        color_transform: Some(false),
        ..DecodeOptions::default()
    };
    let raw = decode_with(&jpeg, &opts).unwrap();
    let normal = decode(&jpeg).unwrap();
    assert_eq!(raw.color, ColorSpace::Rgb);
    assert_ne!(raw.pixels, normal.pixels);
    let ycck_raw = decode_with(&read("ycck.jpg"), &opts).unwrap();
    assert_eq!(ycck_raw.color, ColorSpace::Cmyk);
}
