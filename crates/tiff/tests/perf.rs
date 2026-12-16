//! Rough speed check on page-sized images. Run with
//! `cargo test --release -p tools-tiff --test perf -- --ignored --nocapture`.

use std::time::Instant;

use tools_tiff::{write_tiff, Decoder, PageToWrite, PixelData, WriteCompression, WriteOptions};

#[test]
#[ignore]
fn page_sized_images() {
    // A 300 dpi letter-size scan: 2550 x 3300, bilevel, text-like stripes.
    let (w, h) = (2550u32, 3300u32);
    let rb = (w as usize).div_ceil(8);
    let mut bits = vec![0u8; rb * h as usize];
    for y in 0..h as usize {
        if (y / 12) % 3 == 0 {
            for x in 100..2400usize {
                if (x / 9 + y / 4) % 5 < 2 {
                    bits[y * rb + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
    }
    let rgb: Vec<u8> = (0..(w as usize * h as usize * 3)).map(|i| ((i % 251) ^ (i / 7000)) as u8).collect();
    for (name, pixels, comp) in [
        ("bilevel G4", PixelData::Bilevel(&bits), WriteCompression::Group4),
        ("bilevel LZW", PixelData::Bilevel(&bits), WriteCompression::Lzw),
        ("RGB LZW", PixelData::Rgb8(&rgb), WriteCompression::Lzw),
        ("RGB Deflate", PixelData::Rgb8(&rgb), WriteCompression::Deflate(6)),
        ("RGB PackBits", PixelData::Rgb8(&rgb), WriteCompression::PackBits),
    ] {
        let t = Instant::now();
        let file = write_tiff(
            &[PageToWrite {
                width: w,
                height: h,
                pixels,
                resolution: None,
            }],
            &WriteOptions {
                compression: comp,
                predictor: true,
            },
        )
        .unwrap();
        let enc = t.elapsed();
        let t = Instant::now();
        let img = Decoder::new(&file).unwrap().decode_rgba8(0).unwrap();
        let dec = t.elapsed();
        assert_eq!(img.width, w);
        println!("{name}: {} bytes, encode {enc:?}, decode+RGBA {dec:?}", file.len());
    }
}
