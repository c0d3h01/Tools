//! Encoder tests: round trips through our decoder, comparison with numbers
//! recorded from the reference encoder (`tests/data/encoder.txt`), options.

use std::fs;
use std::path::PathBuf;

use tools_jpeg::{decode, encode, encode_to_size, meta, ColorSpace, Density, EncodeOptions, PixelFormat, RawImage, Subsampling};

fn data(name: &str) -> Vec<u8> {
    fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sq: u64 = a.iter().zip(b).map(|(&x, &y)| u64::from(x.abs_diff(y)).pow(2)).sum();
    let mse = sq as f64 / a.len() as f64;
    if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn source() -> (Vec<u8>, u32, u32) {
    (data("enc_src.rgb"), 256, 192)
}

#[test]
fn quality_and_size_match_reference_encoder() {
    let (px, w, h) = source();
    let img = RawImage {
        pixels: &px,
        width: w,
        height: h,
        format: PixelFormat::Rgb,
    };
    let text = String::from_utf8(data("encoder.txt")).unwrap();
    let mut report = String::new();
    let mut failures = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let q: u8 = f[0].parse().unwrap();
        let sub = match f[1] {
            "420" => Subsampling::S420,
            "422" => Subsampling::S422,
            _ => Subsampling::S444,
        };
        let opt = f[2] == "1";
        let ref_bytes: usize = f[3].parse().unwrap();
        let ref_psnr: f64 = f[4].parse().unwrap();
        let jpeg = encode(
            &img,
            &EncodeOptions {
                quality: q,
                subsampling: sub,
                optimize_huffman: opt,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        let back = decode(&jpeg).unwrap();
        assert!(back.warnings.is_empty());
        let p = psnr(&back.pixels, &px);
        let ratio = jpeg.len() as f64 / ref_bytes as f64;
        report.push_str(&format!(
            "q{q} {} opt={opt}: {} bytes (reference {ref_bytes}, ratio {ratio:.3}), PSNR {p:.2} (reference {ref_psnr:.2})\n",
            f[1],
            jpeg.len()
        ));
        if p < ref_psnr - 0.3 {
            failures.push(format!("q{q} {} opt={opt}: PSNR {p:.2} < {ref_psnr:.2}", f[1]));
        }
        if !(0.9..=1.1).contains(&ratio) {
            failures.push(format!("q{q} {} opt={opt}: size ratio {ratio:.3}", f[1]));
        }
    }
    println!("{report}");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn optimized_tables_are_smaller() {
    let (px, w, h) = source();
    let img = RawImage {
        pixels: &px,
        width: w,
        height: h,
        format: PixelFormat::Rgb,
    };
    for q in [10, 50, 95] {
        let std = encode(
            &img,
            &EncodeOptions {
                quality: q,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        let opt = encode(
            &img,
            &EncodeOptions {
                quality: q,
                optimize_huffman: true,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        assert!(opt.len() < std.len(), "q{q}: {} vs {}", opt.len(), std.len());
        // Same coefficients, so the same pixels.
        assert_eq!(decode(&opt).unwrap().pixels, decode(&std).unwrap().pixels);
    }
}

#[test]
fn random_round_trips() {
    let mut rng = Rng(7);
    for case in 0..60 {
        let w = (rng.next() % 40 + 1) as u32;
        let h = (rng.next() % 40 + 1) as u32;
        let format = [PixelFormat::Gray, PixelFormat::Rgb, PixelFormat::Rgba][case % 3];
        let bpp = [1, 3, 4][case % 3];
        // Smooth content so quality 95 reproduces it closely.
        let (a, b) = ((rng.next() % 6) as u32 + 1, (rng.next() % 6) as u32 + 1);
        let mut px = Vec::with_capacity((w * h) as usize * bpp);
        for y in 0..h {
            for x in 0..w {
                for c in 0..bpp as u32 {
                    let t = (x * a + y * b + c * 40) % 512;
                    let v = if c == 3 {
                        255
                    } else if t > 255 {
                        511 - t
                    } else {
                        t
                    };
                    px.push(v as u8);
                }
            }
        }
        let sub = [Subsampling::S444, Subsampling::S422, Subsampling::S420][(case / 3) % 3];
        let opts = EncodeOptions {
            quality: 95,
            subsampling: sub,
            optimize_huffman: case % 2 == 0,
            restart_interval: (case % 4) as u16,
            ..EncodeOptions::default()
        };
        let img = RawImage {
            pixels: &px,
            width: w,
            height: h,
            format,
        };
        let jpeg = encode(&img, &opts).unwrap();
        let back = decode(&jpeg).unwrap();
        assert!(back.warnings.is_empty(), "case {case}: {:?}", back.warnings);
        assert_eq!((back.width, back.height), (w, h));
        let expect: Vec<u8> = match format {
            PixelFormat::Rgba => px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect(),
            _ => px.clone(),
        };
        let p = psnr(&back.pixels, &expect);
        assert!(p > 35.0, "case {case} {w}x{h} {format:?} {sub:?}: {p:.2}");
    }
}

#[test]
fn alpha_is_composited_on_background() {
    let px = [10u8, 200, 30, 0].repeat(64);
    let img = RawImage {
        pixels: &px,
        width: 8,
        height: 8,
        format: PixelFormat::Rgba,
    };
    let jpeg = encode(
        &img,
        &EncodeOptions {
            quality: 100,
            subsampling: Subsampling::S444,
            background: [0, 0, 255],
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let back = decode(&jpeg).unwrap();
    for p in back.pixels.chunks(3) {
        assert!(p[0] <= 2 && p[1] <= 2 && p[2] >= 253, "{p:?}");
    }
}

#[test]
fn grayscale_option_and_gray_input() {
    let (px, w, h) = source();
    let img = RawImage {
        pixels: &px,
        width: w,
        height: h,
        format: PixelFormat::Rgb,
    };
    let jpeg = encode(
        &img,
        &EncodeOptions {
            grayscale: true,
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let back = decode(&jpeg).unwrap();
    assert_eq!(back.color, ColorSpace::Gray);
    let luma: Vec<u8> = px
        .chunks(3)
        .map(|p| ((19595 * u32::from(p[0]) + 38470 * u32::from(p[1]) + 7471 * u32::from(p[2]) + 32768) >> 16) as u8)
        .collect();
    assert!(psnr(&back.pixels, &luma) > 30.0);
    let gray = RawImage {
        pixels: &luma,
        width: w,
        height: h,
        format: PixelFormat::Gray,
    };
    let jpeg2 = encode(&gray, &EncodeOptions::default()).unwrap();
    assert_eq!(decode(&jpeg2).unwrap().pixels, back.pixels);
}

#[test]
fn restart_markers_do_not_change_pixels() {
    let (px, w, h) = source();
    let img = RawImage {
        pixels: &px,
        width: w,
        height: h,
        format: PixelFormat::Rgb,
    };
    let plain = encode(&img, &EncodeOptions::default()).unwrap();
    let rst = encode(
        &img,
        &EncodeOptions {
            restart_interval: 3,
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    assert!(rst.windows(2).filter(|w| w[0] == 0xFF && (0xD0..=0xD7).contains(&w[1])).count() > 10);
    assert_eq!(decode(&plain).unwrap().pixels, decode(&rst).unwrap().pixels);
}

#[test]
fn metadata_passthrough() {
    let px = vec![128u8; 16 * 16 * 3];
    let img = RawImage {
        pixels: &px,
        width: 16,
        height: 16,
        format: PixelFormat::Rgb,
    };
    let icc: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    let exif = meta::orientation_segment(6)[4..].to_vec(); // "Exif\0\0" + TIFF
    let jpeg = encode(
        &img,
        &EncodeOptions {
            icc_profile: Some(icc.clone()),
            exif: Some(exif),
            density: Density { units: 1, x: 72, y: 96 },
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let back = decode(&jpeg).unwrap();
    assert_eq!(back.metadata.icc_profile.as_deref(), Some(&icc[..]));
    assert_eq!(back.metadata.orientation, Some(6));
    let j = back.metadata.jfif.unwrap();
    assert_eq!((j.units, j.x_density, j.y_density), (1, 72, 96));
    // The same EXIF given without its prefix.
    let tiff = meta::orientation_segment(3)[10..].to_vec();
    let jpeg = encode(
        &img,
        &EncodeOptions {
            exif: Some(tiff),
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    assert_eq!(decode(&jpeg).unwrap().metadata.orientation, Some(3));
    // Lossless orientation edit keeps the scan bytes.
    let edited = meta::set_orientation(&jpeg, 8).unwrap();
    assert_eq!(decode(&edited).unwrap().metadata.orientation, Some(8));
    assert_eq!(decode(&edited).unwrap().pixels, decode(&jpeg).unwrap().pixels);
    let stripped = meta::strip_metadata(&edited, false).unwrap();
    assert!(decode(&stripped.bytes).unwrap().metadata.exif.is_none());
    assert_eq!(stripped.found.orientation, 8);
}

#[test]
fn target_size_search() {
    let (px, w, h) = source();
    let img = RawImage {
        pixels: &px,
        width: w,
        height: h,
        format: PixelFormat::Rgb,
    };
    let opts = EncodeOptions {
        quality: 95,
        optimize_huffman: true,
        ..EncodeOptions::default()
    };
    let full = encode(&img, &opts).unwrap().len();
    let target = full / 3;
    let r = encode_to_size(&img, &opts, target).unwrap();
    assert!(r.fits && r.bytes.len() <= target && r.quality < 95);
    // One step up would not fit.
    let up = encode(
        &img,
        &EncodeOptions {
            quality: r.quality + 1,
            ..opts.clone()
        },
    )
    .unwrap();
    assert!(up.len() > target);
    let r = encode_to_size(&img, &opts, 10).unwrap();
    assert!(!r.fits && r.quality == 1);
    let r = encode_to_size(&img, &opts, full).unwrap();
    assert!(r.fits && r.quality == 95);
}

#[test]
fn stripping_real_files() {
    for o in 1..=8u16 {
        let jpeg = data(&format!("exif{o}.jpg"));
        let s = meta::strip_metadata(&jpeg, true).unwrap();
        assert!(s.found.exif);
        let after = meta::scan_metadata(&s.bytes).unwrap();
        assert_eq!(after.orientation, o);
        assert!(s.bytes.len() < jpeg.len());
        assert_eq!(decode(&s.bytes).unwrap().pixels, decode(&jpeg).unwrap().pixels);
    }
    let icc = data("icc.jpg");
    let s = meta::strip_metadata(&icc, true).unwrap();
    assert!(s.found.icc);
    assert!(decode(&s.bytes).unwrap().metadata.icc_profile.is_some());
    let dpi = data("dpi.jpg");
    let s = meta::strip_metadata(&dpi, true).unwrap();
    assert!(s.found.comments);
    assert!(decode(&s.bytes).unwrap().metadata.comments.is_empty());
    let ycck = data("cmyk_im.jpg");
    let s = meta::strip_metadata(&ycck, true).unwrap();
    assert_eq!(decode(&s.bytes).unwrap().pixels, decode(&ycck).unwrap().pixels);
}
