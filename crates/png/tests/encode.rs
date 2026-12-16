//! Encoder round trips, layout reduction, metadata, stripping and the
//! "never bigger" optimizer.

use std::path::PathBuf;
use tools_png::*;

fn image(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/images").join(name)).unwrap()
}

fn rgba8(png: &[u8]) -> (Vec<u8>, u32, u32) {
    let d = decode(png, &DecodeOptions::default()).unwrap();
    (d.pixels.as_u8().unwrap().to_vec(), d.header.width, d.header.height)
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

const STRATEGIES: [FilterStrategy; 9] = [
    FilterStrategy::Auto,
    FilterStrategy::MinSumAbs,
    FilterStrategy::Entropy,
    FilterStrategy::BruteForce,
    FilterStrategy::Fixed(FilterType::None),
    FilterStrategy::Fixed(FilterType::Sub),
    FilterStrategy::Fixed(FilterType::Up),
    FilterStrategy::Fixed(FilterType::Average),
    FilterStrategy::Fixed(FilterType::Paeth),
];

/// Expected RGBA16 for any input layout.
fn expand(px: &PixelsRef<'_>) -> Vec<u16> {
    let e8 = |v: u8| u16::from(v) * 257;
    match *px {
        PixelsRef::Rgba8(d) => d.iter().map(|&v| e8(v)).collect(),
        PixelsRef::Rgb8(d) => d.chunks(3).flat_map(|p| [e8(p[0]), e8(p[1]), e8(p[2]), 65535]).collect(),
        PixelsRef::Gray8(d) => d.iter().flat_map(|&g| [e8(g), e8(g), e8(g), 65535]).collect(),
        PixelsRef::GrayAlpha8(d) => d.chunks(2).flat_map(|p| [e8(p[0]), e8(p[0]), e8(p[0]), e8(p[1])]).collect(),
        PixelsRef::Rgba16(d) => d.to_vec(),
        PixelsRef::Rgb16(d) => d.chunks(3).flat_map(|p| [p[0], p[1], p[2], 65535]).collect(),
        PixelsRef::Gray16(d) => d.iter().flat_map(|&g| [g, g, g, 65535]).collect(),
        PixelsRef::GrayAlpha16(d) => d.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        PixelsRef::Indexed { indices, palette } => indices.iter().flat_map(|&i| palette[i as usize].map(e8)).collect(),
    }
}

fn check_round_trip(w: u32, h: u32, px: PixelsRef<'_>, label: &str) {
    let want = expand(&px);
    for filter in STRATEGIES {
        for interlace in [false, true] {
            for reduce in [true, false] {
                let png = encode(
                    &ImageRef {
                        width: w,
                        height: h,
                        pixels: px,
                    },
                    &EncodeOptions {
                        filter,
                        interlace,
                        reduce,
                        level: 6,
                        ..EncodeOptions::default()
                    },
                )
                .unwrap();
                let d = decode(
                    &png,
                    &DecodeOptions {
                        output: Output::Rgba16,
                        ..DecodeOptions::default()
                    },
                )
                .unwrap();
                assert_eq!(
                    d.pixels.as_u16().unwrap(),
                    &want[..],
                    "{label} {filter:?} interlace {interlace} reduce {reduce}"
                );
                assert_eq!(d.header.interlaced, interlace);
            }
        }
    }
}

#[test]
fn every_layout_round_trips() {
    let mut s = 0xDEAD_BEEFu64;
    for (w, h) in [(1u32, 1u32), (7, 3), (16, 9), (33, 17)] {
        let n = (w * h) as usize;
        let rnd8 = |s: &mut u64, k: usize| -> Vec<u8> { (0..k).map(|_| xorshift(s) as u8).collect() };
        let few8 = |s: &mut u64, k: usize| -> Vec<u8> { (0..k).map(|_| [0u8, 85, 170, 255][(xorshift(s) % 4) as usize]).collect() };
        let rnd16 = |s: &mut u64, k: usize| -> Vec<u16> { (0..k).map(|_| xorshift(s) as u16).collect() };
        let wide16 = |s: &mut u64, k: usize| -> Vec<u16> { (0..k).map(|_| (xorshift(s) as u8) as u16 * 257).collect() };
        let a = rnd8(&mut s, n * 4);
        check_round_trip(w, h, PixelsRef::Rgba8(&a), "rgba8");
        let a = few8(&mut s, n * 4);
        check_round_trip(w, h, PixelsRef::Rgba8(&a), "rgba8 few");
        let a = rnd8(&mut s, n * 3);
        check_round_trip(w, h, PixelsRef::Rgb8(&a), "rgb8");
        let a = few8(&mut s, n);
        check_round_trip(w, h, PixelsRef::Gray8(&a), "gray8 few");
        let a = rnd8(&mut s, n);
        check_round_trip(w, h, PixelsRef::Gray8(&a), "gray8");
        let a = rnd8(&mut s, n * 2);
        check_round_trip(w, h, PixelsRef::GrayAlpha8(&a), "ga8");
        let a = rnd16(&mut s, n * 4);
        check_round_trip(w, h, PixelsRef::Rgba16(&a), "rgba16");
        let a = wide16(&mut s, n * 4);
        check_round_trip(w, h, PixelsRef::Rgba16(&a), "rgba16 from 8");
        let a = rnd16(&mut s, n * 3);
        check_round_trip(w, h, PixelsRef::Rgb16(&a), "rgb16");
        let a = rnd16(&mut s, n);
        check_round_trip(w, h, PixelsRef::Gray16(&a), "gray16");
        let a = rnd16(&mut s, n * 2);
        check_round_trip(w, h, PixelsRef::GrayAlpha16(&a), "ga16");
        let palette: Vec<[u8; 4]> = (0..5)
            .map(|_| {
                [
                    xorshift(&mut s) as u8,
                    xorshift(&mut s) as u8,
                    9,
                    if xorshift(&mut s).is_multiple_of(2) { 255 } else { 40 },
                ]
            })
            .collect();
        let indices: Vec<u8> = (0..n).map(|_| (xorshift(&mut s) % 5) as u8).collect();
        check_round_trip(
            w,
            h,
            PixelsRef::Indexed {
                indices: &indices,
                palette: &palette,
            },
            "indexed",
        );
    }
}

fn layout(png: &[u8]) -> (ColorType, u8, bool) {
    let i = read_info(png, &DecodeOptions::default()).unwrap();
    (i.header.color_type, i.header.bit_depth, i.transparency.is_some())
}

fn enc8(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    encode(
        &ImageRef {
            width: w,
            height: h,
            pixels: PixelsRef::Rgba8(rgba),
        },
        &EncodeOptions::default(),
    )
    .unwrap()
}

#[test]
fn reduction_picks_the_smallest_layout() {
    let n = 64 * 64;
    let bw: Vec<u8> = (0..n).flat_map(|i| if i % 3 == 0 { [0, 0, 0, 255] } else { [255; 4] }).collect();
    assert_eq!(layout(&enc8(64, 64, &bw)), (ColorType::Gray, 1, false));
    let gray: Vec<u8> = (0..n)
        .flat_map(|i| {
            let g = (i % 251) as u8;
            [g, g, g, 255]
        })
        .collect();
    assert_eq!(layout(&enc8(64, 64, &gray)), (ColorType::Gray, 8, false));
    let pal: Vec<u8> = (0..n)
        .flat_map(|i| [[200, 10, 10, 255], [10, 200, 10, 255], [10, 10, 200, 128]][i % 3])
        .collect();
    assert_eq!(layout(&enc8(64, 64, &pal)), (ColorType::Indexed, 2, true));
    let rgb: Vec<u8> = (0..n)
        .flat_map(|i| [(i % 256) as u8, (i / 256) as u8, (i % 7) as u8, 255])
        .collect();
    assert_eq!(layout(&enc8(64, 64, &rgb)), (ColorType::Rgb, 8, false));
    let mut keyed = rgb.clone();
    keyed[..8].copy_from_slice(&[1, 1, 1, 0, 1, 1, 1, 0]);
    assert_eq!(layout(&enc8(64, 64, &keyed)), (ColorType::Rgb, 8, true));
    let mut alpha = rgb.clone();
    alpha[3] = 7;
    assert_eq!(layout(&enc8(64, 64, &alpha)), (ColorType::Rgba, 8, false));
    let ga: Vec<u8> = (0..n)
        .flat_map(|i| {
            let g = (i % 256) as u8;
            [g, g, g, (i / 16) as u8]
        })
        .collect();
    assert_eq!(layout(&enc8(64, 64, &ga)), (ColorType::GrayAlpha, 8, false));
    // 16-bit data that is really 8-bit is written as 8-bit.
    let w16: Vec<u16> = rgb.iter().map(|&v| u16::from(v) * 257).collect();
    let png = encode(
        &ImageRef {
            width: 64,
            height: 64,
            pixels: PixelsRef::Rgba16(&w16),
        },
        &EncodeOptions::default(),
    )
    .unwrap();
    assert_eq!(layout(&png), (ColorType::Rgb, 8, false));
    // Without reduction the input layout is kept.
    let png = encode(
        &ImageRef {
            width: 64,
            height: 64,
            pixels: PixelsRef::Rgba8(&bw),
        },
        &EncodeOptions {
            reduce: false,
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    assert_eq!(layout(&png), (ColorType::Rgba, 8, false));
}

#[test]
fn clear_transparent_only_changes_invisible_pixels() {
    let mut s = 3u64;
    let rgba: Vec<u8> = (0..400)
        .flat_map(|i| [xorshift(&mut s) as u8, 5, 9, if i % 3 == 0 { 0 } else { 255 }])
        .collect();
    let png = encode(
        &ImageRef {
            width: 20,
            height: 20,
            pixels: PixelsRef::Rgba8(&rgba),
        },
        &EncodeOptions {
            clear_transparent: true,
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let (back, _, _) = rgba8(&png);
    for (a, b) in rgba.chunks(4).zip(back.chunks(4)) {
        if a[3] == 0 {
            assert_eq!(b[3], 0);
        } else {
            assert_eq!(a, b);
        }
    }
    // A single transparent colour then fits in tRNS.
    assert!(layout(&png).2);
}

#[test]
fn bad_encoder_input_is_an_error() {
    let px = [0u8; 12];
    let e = |w, h, p| {
        encode(
            &ImageRef {
                width: w,
                height: h,
                pixels: p,
            },
            &EncodeOptions::default(),
        )
    };
    assert!(e(2, 2, PixelsRef::Rgba8(&px)).is_err());
    assert!(e(0, 3, PixelsRef::Rgba8(&px)).is_err());
    assert!(e(3, 1, PixelsRef::Rgb8(&px[..8])).is_err());
    assert!(e(
        2,
        1,
        PixelsRef::Indexed {
            indices: &[0, 3],
            palette: &[[0; 4]; 2]
        }
    )
    .is_err());
    assert!(e(
        1,
        1,
        PixelsRef::Indexed {
            indices: &[0],
            palette: &[]
        }
    )
    .is_err());
    assert!(e(
        1,
        1,
        PixelsRef::Indexed {
            indices: &[0],
            palette: &[[0; 4]; 257]
        }
    )
    .is_err());
    assert!(e(1, 1, PixelsRef::Gray16(&[1, 2])).is_err());
    assert!(e(3, 1, PixelsRef::Rgb8(&px[..9])).is_ok());
}

fn sample_metadata() -> Metadata {
    Metadata {
        gamma: Some(45455),
        chromaticities: Some(Chromaticities {
            white: (31270, 32900),
            red: (64000, 33000),
            green: (30000, 60000),
            blue: (15000, 6000),
        }),
        srgb_intent: None,
        icc_profile: Some(IccProfile {
            name: "Test profile".into(),
            data: (0..3000u32).map(|i| (i % 251) as u8).collect(),
        }),
        physical: Some(PhysicalDims::from_dpi(300.0)),
        text: vec![
            TextChunk {
                keyword: "Title".into(),
                text: "Café menu".into(),
                kind: TextKind::Plain,
            },
            TextChunk {
                keyword: "Description".into(),
                text: "long ".repeat(50),
                kind: TextKind::Compressed,
            },
            TextChunk {
                keyword: "Author".into(),
                text: "Jürgen 世界".into(),
                kind: TextKind::International {
                    language: "de".into(),
                    translated_keyword: "Autor".into(),
                    compressed: true,
                },
            },
            TextChunk {
                keyword: "XML:com.adobe.xmp".into(),
                text: "<x:xmpmeta/>".into(),
                kind: TextKind::International {
                    language: String::new(),
                    translated_keyword: String::new(),
                    compressed: false,
                },
            },
        ],
        exif: Some({
            let mut t = b"II*\0\x08\0\0\0\x01\0".to_vec();
            t.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0]);
            t
        }),
        modified: Some(Timestamp {
            year: 2026,
            month: 12,
            day: 16,
            hour: 9,
            minute: 5,
            second: 0,
        }),
        animated: false,
    }
}

#[test]
fn metadata_round_trips() {
    let meta = sample_metadata();
    let rgba = vec![100u8; 4 * 9];
    let png = encode(
        &ImageRef {
            width: 3,
            height: 3,
            pixels: PixelsRef::Rgba8(&rgba),
        },
        &EncodeOptions {
            metadata: Some(&meta),
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let info = read_info(&png, &DecodeOptions::default()).unwrap();
    assert_eq!(info.metadata, meta);
    // pHYs from the options wins over the metadata's.
    let png = encode(
        &ImageRef {
            width: 3,
            height: 3,
            pixels: PixelsRef::Rgba8(&rgba),
        },
        &EncodeOptions {
            metadata: Some(&meta),
            physical: Some(PhysicalDims::from_dpi(72.0)),
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let info = read_info(&png, &DecodeOptions::default()).unwrap();
    assert_eq!(info.metadata.physical, Some(PhysicalDims::from_dpi(72.0)));
    assert_eq!(meta.colour_only().text.len(), 0);
    assert!(meta.colour_only().icc_profile.is_some());
}

fn chunk_types(png: &[u8]) -> Vec<String> {
    let mut i = 8;
    let mut out = Vec::new();
    while i + 8 <= png.len() {
        let n = u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as usize;
        out.push(String::from_utf8_lossy(&png[i + 4..i + 8]).into_owned());
        i += 12 + n;
    }
    out
}

fn idat_bytes(png: &[u8]) -> Vec<u8> {
    let mut i = 8;
    let mut out = Vec::new();
    while i + 8 <= png.len() {
        let n = u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as usize;
        if &png[i + 4..i + 8] == b"IDAT" {
            out.extend_from_slice(&png[i + 8..i + 8 + n]);
        }
        i += 12 + n;
    }
    out
}

#[test]
fn strip_keeps_image_data_byte_for_byte() {
    let meta = sample_metadata();
    let (rgba, w, h) = rgba8(&image("screenshot.png"));
    let png = encode(
        &ImageRef {
            width: w,
            height: h,
            pixels: PixelsRef::Rgba8(&rgba),
        },
        &EncodeOptions {
            metadata: Some(&meta),
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let s = strip_metadata(&png, &StripOptions::default()).unwrap();
    assert_eq!(
        s.found,
        StripFound {
            exif: true,
            gps: true,
            xmp: true,
            comments: true,
            timestamp: true
        }
    );
    assert_eq!(idat_bytes(&s.bytes), idat_bytes(&png));
    assert!(s.bytes.len() < png.len());
    let kinds = chunk_types(&s.bytes);
    for gone in ["tEXt", "zTXt", "iTXt", "eXIf", "tIME"] {
        assert!(!kinds.iter().any(|k| k == gone), "{gone} left in");
    }
    for kept in ["iCCP", "gAMA", "cHRM", "pHYs"] {
        assert!(kinds.iter().any(|k| k == kept), "{kept} dropped");
    }
    assert_eq!(rgba8(&s.bytes).0, rgba);
    // Stripping a clean file changes nothing; trailing junk is dropped.
    let mut junk = s.bytes.clone();
    junk.extend_from_slice(b"trailing");
    let again = strip_metadata(&junk, &StripOptions::default()).unwrap();
    assert_eq!(again.bytes, s.bytes);
    assert_eq!(again.found, StripFound::default());
}

#[test]
fn brute_force_is_never_worse_and_beats_reference_sizes() {
    // Pillow optimize=True sizes for the same images (scripts/check_encoder.py).
    // The photo is the exception: Pillow's zlib uses a filtered strategy that
    // the deflate crate does not offer yet (see DESIGN.md).
    for (name, pillow, slack) in [
        ("icon.png", 6212, 1.0),
        ("screenshot.png", 29656, 1.0),
        ("sample-image.png", 1579, 1.0),
        ("photo.png", 57690, 1.12),
    ] {
        let (rgba, w, h) = rgba8(&image(name));
        let img = ImageRef {
            width: w,
            height: h,
            pixels: PixelsRef::Rgba8(&rgba),
        };
        let auto = encode(
            &img,
            &EncodeOptions {
                level: 9,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        let brute = encode(
            &img,
            &EncodeOptions {
                level: 9,
                filter: FilterStrategy::BruteForce,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        assert!(brute.len() <= auto.len(), "{name}");
        assert!((brute.len() as f64) <= pillow as f64 * slack, "{name}: {} vs {pillow}", brute.len());
        assert_eq!(rgba8(&brute).0, rgba);
    }
}

#[test]
fn optimize_never_grows_a_file() {
    for name in ["icon.png", "photo.png", "screenshot.png", "sample-image.png"] {
        let png = image(name);
        let (rgba, _, _) = rgba8(&png);
        let o = optimize(&png, &OptimizeOptions::default()).unwrap();
        assert!(o.bytes.len() <= png.len(), "{name}");
        assert_eq!(rgba8(&o.bytes).0, rgba, "{name} lossless");
        // Optimizing the result again keeps it.
        let again = optimize(&o.bytes, &OptimizeOptions::default()).unwrap();
        assert!(again.bytes.len() <= o.bytes.len());
        let lossy = optimize(
            &png,
            &OptimizeOptions {
                max_colors: Some(64),
                ..OptimizeOptions::default()
            },
        )
        .unwrap();
        assert!(
            lossy.bytes.len() <= o.bytes.len(),
            "{name} lossy {} vs {}",
            lossy.bytes.len(),
            o.bytes.len()
        );
    }
    // An already minimal file comes back unchanged.
    let tiny = enc8(1, 1, &[1, 2, 3, 255]);
    let o = optimize(
        &tiny,
        &OptimizeOptions {
            level: 0,
            brute_force: false,
            ..OptimizeOptions::default()
        },
    )
    .unwrap();
    assert!(o.kept_original);
    assert_eq!(o.bytes, tiny);
}

#[test]
fn quality_to_colours() {
    assert_eq!(colors_for_quality(0.95), None);
    assert_eq!(colors_for_quality(1.0), None);
    assert_eq!(colors_for_quality(0.8), Some(256));
    assert_eq!(colors_for_quality(0.75), Some(128));
    assert_eq!(colors_for_quality(0.6), Some(128));
    assert_eq!(colors_for_quality(0.3), Some(64));
}
