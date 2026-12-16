//! Decodes every fixture in tests/data/suite (every colour type, bit depth
//! and interlace mode, written by an independent writer and checked against
//! two other decoders when generated) and compares hashes of the pixels.

use std::path::PathBuf;
use tools_png::{decode, read_info, DecodeOptions, Output, Pixels};

fn fnv1a(data: impl IntoIterator<Item = u8>) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn hash(p: &Pixels) -> u64 {
    match p {
        Pixels::U8(v) => fnv1a(v.iter().copied()),
        Pixels::U16(v) => fnv1a(v.iter().flat_map(|s| s.to_be_bytes())),
    }
}

fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/suite")
}

struct Case {
    name: String,
    w: u32,
    h: u32,
    ct: u8,
    depth: u8,
    interlace: bool,
    native: u64,
    rgba8: u64,
    rgba16: u64,
}

fn cases() -> Vec<Case> {
    let manifest = std::fs::read_to_string(suite_dir().join("manifest.txt")).unwrap();
    manifest
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            Case {
                name: f[0].to_string(),
                w: f[1].parse().unwrap(),
                h: f[2].parse().unwrap(),
                ct: f[3].parse().unwrap(),
                depth: f[4].parse().unwrap(),
                interlace: f[5] == "1",
                native: u64::from_str_radix(f[6], 16).unwrap(),
                rgba8: u64::from_str_radix(f[7], 16).unwrap(),
                rgba16: u64::from_str_radix(f[8], 16).unwrap(),
            }
        })
        .collect()
}

#[test]
fn suite_decodes_exactly() {
    let cases = cases();
    assert!(cases.len() > 100);
    let mut seen = std::collections::HashSet::new();
    for c in &cases {
        let bytes = std::fs::read(suite_dir().join(&c.name)).unwrap();
        for (output, want) in [(Output::Native, c.native), (Output::Rgba8, c.rgba8), (Output::Rgba16, c.rgba16)] {
            for lenient in [false, true] {
                let img = decode(
                    &bytes,
                    &DecodeOptions {
                        output,
                        lenient,
                        ..DecodeOptions::default()
                    },
                )
                .unwrap_or_else(|e| panic!("{}: {e}", c.name));
                assert_eq!((img.header.width, img.header.height), (c.w, c.h));
                assert_eq!(img.header.color_type.code(), c.ct);
                assert_eq!(img.header.bit_depth, c.depth);
                assert_eq!(img.header.interlaced, c.interlace);
                assert_eq!(img.pixels.len(), (c.w * c.h) as usize * img.layout.channels());
                assert_eq!(hash(&img.pixels), want, "{} {output:?}", c.name);
            }
        }
        let info = read_info(&bytes, &DecodeOptions::default()).unwrap();
        assert_eq!(info.header.width, c.w);
        seen.insert((c.ct, c.depth, c.interlace));
    }
    // Every colour type x allowed depth x interlace combination is covered.
    assert_eq!(seen.len(), 15 * 2);
}

#[test]
fn suite_metadata_is_read() {
    let mut text = 0;
    let mut gamma = 0;
    for c in cases() {
        let bytes = std::fs::read(suite_dir().join(&c.name)).unwrap();
        let info = read_info(&bytes, &DecodeOptions::default()).unwrap();
        if let Some(t) = info.metadata.text.first() {
            assert_eq!(t.keyword, "Comment");
            assert!(t.text.starts_with("fixture "));
            text += 1;
        }
        if info.metadata.gamma == Some(45455) {
            gamma += 1;
        }
    }
    assert!(text > 10 && gamma > 10);
}
