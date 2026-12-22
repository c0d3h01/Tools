//! Damaged and hostile input must give `Ok` or `Err`, never a panic or a
//! hang, and must not make the decoder allocate absurd amounts of memory.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use tools_jpeg::{decode, decode_with, meta, read_header, read_header_lenient, DecodeOptions, Error};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut v: Vec<(String, Vec<u8>)> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jpg"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&p).unwrap()))
        .collect();
    v.sort();
    v
}

fn exercise(data: &[u8]) {
    let _ = decode(data);
    let _ = read_header(data);
    let _ = meta::scan_metadata(data);
    let _ = meta::strip_metadata(data, true);
    let _ = meta::set_orientation(data, 6);
}

#[test]
fn byte_flips_never_panic() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let start = Instant::now();
    let mut cases = 0;
    // More rounds for a longer local run: JPEG_FUZZ_ROUNDS=5000.
    let rounds: usize = std::env::var("JPEG_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    for (name, orig) in fixtures() {
        for _ in 0..rounds {
            let mut d = orig.clone();
            let flips = 1 + rng.below(8);
            // Bias half the flips into the headers, where they do most harm.
            for _ in 0..flips {
                let limit = if rng.below(2) == 0 { d.len().min(700) } else { d.len() };
                let i = rng.below(limit);
                d[i] = match rng.below(4) {
                    0 => d[i] ^ (1 << rng.below(8)),
                    1 => 0xFF,
                    2 => 0x00,
                    _ => rng.next() as u8,
                };
            }
            let t = Instant::now();
            exercise(&d);
            assert!(t.elapsed().as_secs() < 5, "{name} took too long");
            cases += 1;
        }
    }
    println!("{cases} flipped files in {:?}", start.elapsed());
}

#[test]
fn truncations_never_panic() {
    let mut rng = Rng(12345);
    for (_, orig) in fixtures() {
        for _ in 0..25 {
            let cut = rng.below(orig.len());
            exercise(&orig[..cut]);
        }
        for cut in 0..orig.len().min(400) {
            let _ = read_header(&orig[..cut]);
            let _ = meta::strip_metadata(&orig[..cut], true);
        }
    }
}

#[test]
fn lenient_header_survives_cuts_after_the_frame() {
    for (name, orig) in fixtures() {
        let full = read_header(&orig).unwrap();
        let sof = orig.windows(2).position(|w| w[0] == 0xFF && matches!(w[1], 0xC0..=0xC2)).unwrap();
        let frame_end = sof + 2 + (usize::from(orig[sof + 2]) << 8 | usize::from(orig[sof + 3]));
        let mut cut_in_segment = false;
        for cut in 0..orig.len() {
            let data = &orig[..cut];
            let strict = read_header(data);
            let lenient = read_header_lenient(data);
            if let Ok(h) = &strict {
                assert_eq!(lenient.as_ref(), Ok(h), "{name} cut at {cut}");
            }
            if cut < frame_end {
                assert_eq!(lenient.is_ok(), strict.is_ok(), "{name} cut at {cut}");
                continue;
            }
            let h = lenient.unwrap_or_else(|e| panic!("{name} cut at {cut}: {e}"));
            assert_eq!(
                (h.width, h.height, h.components, h.coding, &h.sampling, h.color),
                (full.width, full.height, full.components, full.coding, &full.sampling, full.color),
                "{name} cut at {cut}"
            );
            cut_in_segment |= matches!(strict, Err(Error::Truncated(_)));
        }
        // b420.jpg has Huffman tables after its frame header.
        if name == "b420.jpg" {
            assert!(cut_in_segment);
        }
    }
    // An impossible segment length after the frame header.
    let orig = fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/b420.jpg")).unwrap();
    let sof = orig.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    let next = sof + 2 + (usize::from(orig[sof + 2]) << 8 | usize::from(orig[sof + 3]));
    let mut d = orig[..next].to_vec();
    d.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x01]);
    assert!(read_header(&d).is_err());
    assert_eq!(read_header_lenient(&d).unwrap().width, 100);
}

#[test]
fn garbage_scan_data_never_panics() {
    let mut rng = Rng(777);
    for (_, orig) in fixtures().into_iter().take(30) {
        let Some(sos) = orig.windows(2).position(|w| w == [0xFF, 0xDA]) else {
            continue;
        };
        let len = usize::from(orig[sos + 2]) << 8 | usize::from(orig[sos + 3]);
        let head = &orig[..sos + 2 + len];
        for _ in 0..10 {
            let mut d = head.to_vec();
            let n = rng.below(4000);
            d.extend((0..n).map(|_| rng.next() as u8));
            exercise(&d);
        }
    }
    // Pure noise and near-empty inputs.
    for n in 0..64 {
        let d: Vec<u8> = (0..n * 17).map(|_| rng.next() as u8).collect();
        exercise(&d);
        let mut d2 = vec![0xFF, 0xD8];
        d2.extend_from_slice(&d);
        exercise(&d2);
    }
    exercise(&[]);
    exercise(&[0xFF]);
    exercise(&[0xFF, 0xD8]);
    exercise(&[0xFF, 0xD8, 0xFF, 0xD9]);
}

fn set_dims(d: &mut [u8], w: u16, h: u16) {
    let sof = d.windows(2).position(|x| x[0] == 0xFF && (0xC0..=0xC2).contains(&x[1])).unwrap();
    d[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
    d[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
}

#[test]
fn huge_declared_sizes_are_refused() {
    let base = fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/b420.jpg")).unwrap();
    let mut d = base.clone();
    set_dims(&mut d, 65535, 65535);
    assert!(matches!(decode(&d), Err(Error::TooLarge(_))));
    // Under the pixel limit but far more blocks than a small file can hold.
    let mut d = base.clone();
    set_dims(&mut d, 8000, 8000);
    let t = Instant::now();
    assert!(matches!(decode(&d), Err(Error::TooLarge(_))));
    assert!(t.elapsed().as_secs() < 2);
    // A caller's own limit.
    let opts = DecodeOptions {
        max_pixels: 1000,
        ..DecodeOptions::default()
    };
    assert!(matches!(decode_with(&base, &opts), Err(Error::TooLarge(_))));
    // The header can still be read.
    let mut d = base.clone();
    set_dims(&mut d, 65535, 65535);
    let h = read_header(&d).unwrap();
    assert_eq!((h.width, h.height), (65535, 65535));
    // Slightly larger than the data: decodes with warnings.
    let mut d = base;
    set_dims(&mut d, 200, 150);
    let img = decode(&d).unwrap();
    assert!(!img.warnings.is_empty());
}

#[test]
fn many_empty_scans_finish_quickly() {
    // A progressive header followed by thousands of empty scans.
    let base = fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/prog420.jpg")).unwrap();
    let sos = base.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    let mut d = base[..sos].to_vec();
    for _ in 0..5000 {
        d.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x01, 0x3F, 0x00]);
    }
    d.extend_from_slice(&[0xFF, 0xD9]);
    let t = Instant::now();
    let r = decode(&d);
    assert!(t.elapsed().as_secs() < 3);
    assert!(r.is_ok());
}
