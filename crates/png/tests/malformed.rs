//! Damaged, hostile and truncated files must give an error (or, in lenient
//! mode, an image), never a panic, a hang or a huge allocation.

use std::path::PathBuf;
use tools_png::{decode, read_info, strip_metadata, DecodeOptions, Error, Output, StripOptions};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/suite").join(name)).unwrap()
}

fn chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let mut c = ty.to_vec();
    c.extend_from_slice(data);
    out.extend_from_slice(&tools_flate::crc32(&c).to_be_bytes());
    out
}

fn ihdr(w: u32, h: u32, depth: u8, ct: u8, interlace: u8) -> Vec<u8> {
    let mut d = w.to_be_bytes().to_vec();
    d.extend(h.to_be_bytes());
    d.extend([depth, ct, 0, 0, interlace]);
    chunk(b"IHDR", &d)
}

fn png(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = tools_png::SIGNATURE.to_vec();
    for c in chunks {
        out.extend_from_slice(c);
    }
    out
}

fn strict() -> DecodeOptions {
    DecodeOptions::default()
}

fn lenient() -> DecodeOptions {
    DecodeOptions {
        lenient: true,
        ..DecodeOptions::default()
    }
}

const NAMES: [&str; 6] = [
    "ct6_d8_n_13x11.png",
    "ct3_d4_i_13x11_t.png",
    "ct0_d1_n_13x11.png",
    "ct2_d16_i_13x11.png",
    "ct4_d8_i_3x17.png",
    "ct0_d16_n_33x5.png",
];

#[test]
fn bad_crc_is_an_error_unless_lenient() {
    let mut b = fixture("ct6_d8_n_13x11.png");
    let n = b.len();
    b[n - 20] ^= 0x40; // inside the last IDAT's data or CRC
    assert!(decode(&b, &strict()).is_err());
    let mut h = fixture("ct6_d8_n_13x11.png");
    h[29] ^= 1; // the IHDR CRC
    assert_eq!(decode(&h, &strict()), Err(Error::BadCrc));
    assert!(decode(&h, &lenient()).is_ok());
    assert_eq!(strip_metadata(&h, &StripOptions::default()), Err(Error::BadCrc));
}

#[test]
fn every_truncation_fails_cleanly() {
    for name in NAMES {
        let b = fixture(name);
        for cut in 0..b.len() {
            let t = &b[..cut];
            assert!(decode(t, &strict()).is_err(), "{name} cut at {cut}");
            let _ = decode(t, &lenient());
            let _ = read_info(t, &strict());
            let _ = strip_metadata(t, &StripOptions::default());
            let _ = strip_metadata(t, &StripOptions { lenient: true });
        }
    }
}

#[test]
fn lenient_recovers_a_truncated_image() {
    let b = fixture("ct2_d16_i_13x11.png");
    let img = decode(&b[..b.len() - 40], &lenient()).unwrap();
    assert_eq!(img.pixels.len(), 13 * 11 * 4);
}

#[test]
fn absurd_headers_are_rejected_before_allocating() {
    let idat = chunk(b"IDAT", &tools_flate::zlib_compress(&[0, 0, 0, 0], 6));
    let end = chunk(b"IEND", &[]);
    for (w, h) in [(0x7FFF_FFFF, 0x7FFF_FFFF), (0x7FFF_FFFF, 1), (1, 0x7FFF_FFFF), (100_000, 100_000)] {
        let b = png(&[ihdr(w, h, 16, 6, 0), idat.clone(), end.clone()]);
        assert_eq!(decode(&b, &strict()), Err(Error::TooLarge), "{w}x{h}");
        // Even with the pixel limit lifted, the short data stops it early.
        let open = DecodeOptions {
            max_pixels: u64::MAX,
            ..strict()
        };
        assert!(decode(&b, &open).is_err());
        assert!(decode(&b, &DecodeOptions { lenient: true, ..open }).is_err() || w * h < 1 << 24);
        // The header alone is still readable.
        assert_eq!(read_info(&b, &strict()).unwrap().header.width, w);
    }
    let small = DecodeOptions { max_width: 10, ..strict() };
    let b = png(&[ihdr(11, 1, 8, 0, 0), idat.clone(), end.clone()]);
    assert_eq!(decode(&b, &small), Err(Error::TooLarge));
    for bad in [
        ihdr(0, 1, 8, 0, 0),
        ihdr(1, 1, 3, 0, 0),
        ihdr(1, 1, 8, 1, 0),
        ihdr(1, 1, 16, 3, 0),
        ihdr(1, 1, 8, 0, 2),
        ihdr(0x8000_0000, 1, 8, 0, 0),
    ] {
        assert!(matches!(
            decode(&png(&[bad, idat.clone(), end.clone()]), &strict()),
            Err(Error::BadHeader(_))
        ));
    }
}

#[test]
fn decompression_bomb_stops_at_the_declared_size() {
    // A 1x1 grey image whose data inflates to 10 MB.
    let bomb = tools_flate::zlib_compress(&vec![0u8; 10 << 20], 9);
    let b = png(&[ihdr(1, 1, 8, 0, 0), chunk(b"IDAT", &bomb), chunk(b"IEND", &[])]);
    assert!(decode(&b, &strict()).is_err());
    let img = decode(&b, &lenient());
    assert!(img.map_or(true, |i| i.pixels.len() == 4));
}

#[test]
fn structure_errors() {
    let idat = chunk(b"IDAT", &tools_flate::zlib_compress(&[0, 7], 6));
    let end = chunk(b"IEND", &[]);
    // Fine as a baseline.
    let ok = png(&[ihdr(1, 1, 8, 0, 0), idat.clone(), end.clone()]);
    assert_eq!(
        decode(
            &ok,
            &DecodeOptions {
                output: Output::Native,
                ..strict()
            }
        )
        .unwrap()
        .pixels
        .as_u8(),
        Some(&[7u8][..])
    );
    // No header first.
    assert!(decode(&png(&[idat.clone(), end.clone()]), &strict()).is_err());
    // Unknown critical chunk.
    let b = png(&[ihdr(1, 1, 8, 0, 0), chunk(b"ABCD", &[]), idat.clone(), end.clone()]);
    assert_eq!(decode(&b, &strict()), Err(Error::UnknownCritical(*b"ABCD")));
    // Unknown ancillary chunk is skipped.
    let b = png(&[ihdr(1, 1, 8, 0, 0), chunk(b"abCD", &[1, 2]), idat.clone(), end.clone()]);
    assert!(decode(&b, &strict()).is_ok());
    // Indexed without a palette.
    let b = png(&[ihdr(1, 1, 8, 3, 0), idat.clone(), end.clone()]);
    assert!(decode(&b, &strict()).is_err());
    // Missing IEND.
    let b = png(&[ihdr(1, 1, 8, 0, 0), idat.clone()]);
    assert_eq!(decode(&b, &strict()), Err(Error::Truncated));
    assert!(decode(&b, &lenient()).is_ok());
    // No image data.
    assert!(decode(&png(&[ihdr(1, 1, 8, 0, 0), end.clone()]), &strict()).is_err());
    // Bad filter type.
    let b = png(&[
        ihdr(1, 1, 8, 0, 0),
        chunk(b"IDAT", &tools_flate::zlib_compress(&[5, 7], 6)),
        end.clone(),
    ]);
    assert!(decode(&b, &strict()).is_err());
    assert!(decode(&b, &lenient()).is_ok());
    // Not a PNG at all.
    assert_eq!(decode(b"GIF89a", &strict()), Err(Error::NotPng));
    // Palette index past the end decodes as opaque black.
    let b = png(&[
        ihdr(2, 1, 8, 3, 0),
        chunk(b"PLTE", &[10, 20, 30]),
        chunk(b"IDAT", &tools_flate::zlib_compress(&[0, 0, 9], 6)),
        end.clone(),
    ]);
    let img = decode(&b, &strict()).unwrap();
    assert_eq!(img.pixels.as_u8(), Some(&[10, 20, 30, 255, 0, 0, 0, 255][..]));
    // A huge declared chunk length.
    let mut b = png(&[ihdr(1, 1, 8, 0, 0)]);
    b.extend([0x7F, 0xFF, 0xFF, 0xF0]);
    b.extend(b"IDAT");
    b.extend([0u8; 8]);
    assert!(decode(&b, &strict()).is_err());
    // Lenient mode gives a blank 1x1 image rather than nothing.
    assert!(decode(&b, &lenient()).map_or(true, |i| i.pixels.len() == 4));
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn random_corruption_never_panics() {
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    let files: Vec<Vec<u8>> = NAMES.iter().map(|n| fixture(n)).collect();
    for round in 0..4000 {
        let mut b = files[round % files.len()].clone();
        let flips = 1 + (xorshift(&mut s) % 6) as usize;
        for _ in 0..flips {
            let i = (xorshift(&mut s) % b.len() as u64) as usize;
            match xorshift(&mut s) % 3 {
                0 => b[i] ^= 1 << (xorshift(&mut s) % 8),
                1 => b[i] = xorshift(&mut s) as u8,
                _ => b.truncate(i.max(8)),
            }
            if b.is_empty() {
                break;
            }
        }
        for opts in [
            strict(),
            lenient(),
            DecodeOptions {
                output: Output::Native,
                lenient: true,
                ..strict()
            },
        ] {
            if let Ok(img) = decode(&b, &opts) {
                assert_eq!(
                    img.pixels.len(),
                    (img.header.width * img.header.height) as usize * img.layout.channels()
                );
            }
        }
        let _ = strip_metadata(&b, &StripOptions { lenient: true });
        let _ = read_info(&b, &lenient());
    }
}
