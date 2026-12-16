//! Writer round trips through the reader. (During development the same
//! files were also opened with an independent TIFF reader and compared pixel for
//! pixel; see
//! `dump_for_external_check`.)

use tools_tiff::{write_tiff, Decoder, PageToWrite, PixelData, Resolution, ResolutionUnit, WriteCompression, WriteOptions};

fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

struct Sample {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    rgb: Vec<u8>,
    gray: Vec<u8>,
    bilevel: Vec<u8>,
}

fn sample(width: u32, height: u32, seed: u64) -> Sample {
    let mut s = seed;
    let (w, h) = (width as usize, height as usize);
    let mut rgba = Vec::with_capacity(w * h * 4);
    let mut gray = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let noise = if (y / 7) % 3 == 0 { rng(&mut s) as u8 } else { 0 };
            rgba.extend_from_slice(&[(x * 3) as u8 ^ noise, (y * 5) as u8, (x + y) as u8, (x * 7 + y) as u8]);
            gray.push(((x * 2 + y) as u8).wrapping_add(noise));
        }
    }
    let rgb = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let rb = w.div_ceil(8);
    let mut bilevel = vec![0u8; rb * h];
    for y in 0..h {
        for x in 0..w {
            if (x / 5 + y / 3) % 2 == 0 || (x * x + y * y) % 17 == 0 {
                bilevel[y * rb + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    Sample {
        width,
        height,
        rgba,
        rgb,
        gray,
        bilevel,
    }
}

const COMPRESSIONS: [WriteCompression; 5] = [
    WriteCompression::None,
    WriteCompression::PackBits,
    WriteCompression::Lzw,
    WriteCompression::Deflate(6),
    WriteCompression::Group4,
];

fn expect_rgba(pixels: &PixelData<'_>, w: u32, h: u32) -> Vec<u8> {
    match *pixels {
        PixelData::Rgba8(d) => d.to_vec(),
        PixelData::Rgb8(d) => d.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        PixelData::Gray8(d) => d.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        PixelData::Bilevel(d) => {
            let rb = (w as usize).div_ceil(8);
            let mut out = Vec::new();
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let black = d[y * rb + x / 8] & (0x80 >> (x % 8)) != 0;
                    let g = if black { 0 } else { 255 };
                    out.extend_from_slice(&[g, g, g, 255]);
                }
            }
            out
        }
    }
}

#[test]
fn every_kind_and_compression_round_trips() {
    for &(w, h) in &[(1u32, 1u32), (13, 7), (300, 260), (1001, 3)] {
        let s = sample(w, h, u64::from(w * 31 + h));
        let kinds = [
            PixelData::Rgba8(&s.rgba),
            PixelData::Rgb8(&s.rgb),
            PixelData::Gray8(&s.gray),
            PixelData::Bilevel(&s.bilevel),
        ];
        for kind in kinds {
            for compression in COMPRESSIONS {
                for predictor in [false, true] {
                    let page = PageToWrite {
                        width: s.width,
                        height: s.height,
                        pixels: kind,
                        resolution: None,
                    };
                    let opts = WriteOptions { compression, predictor };
                    let file = write_tiff(&[page], &opts).unwrap();
                    let d = Decoder::new(&file).unwrap();
                    let img = d.decode_rgba8(0).unwrap();
                    assert_eq!(img.data, expect_rgba(&kind, w, h), "{w}x{h} {compression:?} {predictor}");
                    if let PixelData::Bilevel(b) = kind {
                        assert_eq!(d.decode_raw(0).unwrap().data, b);
                    }
                }
            }
        }
    }
}

#[test]
fn multipage_and_resolution() {
    let a = sample(40, 30, 1);
    let b = sample(1728, 100, 2);
    let res = Resolution {
        x: 300.0,
        y: 150.5,
        unit: ResolutionUnit::Inch,
    };
    let pages = [
        PageToWrite {
            width: 40,
            height: 30,
            pixels: PixelData::Rgb8(&a.rgb),
            resolution: Some(res),
        },
        PageToWrite {
            width: 1728,
            height: 100,
            pixels: PixelData::Bilevel(&b.bilevel),
            resolution: None,
        },
        PageToWrite {
            width: 40,
            height: 30,
            pixels: PixelData::Gray8(&a.gray),
            resolution: Some(Resolution {
                x: 118.11,
                y: 118.11,
                unit: ResolutionUnit::Centimeter,
            }),
        },
    ];
    let file = write_tiff(
        &pages,
        &WriteOptions {
            compression: WriteCompression::Group4,
            predictor: true,
        },
    )
    .unwrap();
    let d = Decoder::new(&file).unwrap();
    assert_eq!(d.page_count(), 3);
    let info = d.page_info(0).unwrap();
    assert_eq!(info.resolution, Some(res));
    let info = d.page_info(1).unwrap();
    assert_eq!(info.compression, tools_tiff::Compression::CcittT6);
    assert_eq!(info.resolution, None);
    let info = d.page_info(2).unwrap();
    let (dx, _) = info.resolution.unwrap().dpi().unwrap();
    assert!((dx - 300.0).abs() < 0.01);
    for (i, p) in pages.iter().enumerate() {
        let img = d.decode_rgba8(i).unwrap();
        assert_eq!(img.data, expect_rgba(&p.pixels, p.width, p.height), "page {i}");
    }
    assert_eq!(tools_tiff::decode_rgba8_pages(&file).unwrap().len(), 3);
}

#[test]
fn bad_writer_input_is_an_error() {
    let opts = WriteOptions::default();
    assert!(write_tiff(&[], &opts).is_err());
    let p = PageToWrite {
        width: 4,
        height: 4,
        pixels: PixelData::Rgb8(&[0; 47]),
        resolution: None,
    };
    assert!(write_tiff(&[p], &opts).is_err());
    let p = PageToWrite {
        width: 0,
        height: 4,
        pixels: PixelData::Gray8(&[]),
        resolution: None,
    };
    assert!(write_tiff(&[p], &opts).is_err());
}

#[test]
fn strips_are_about_64_kb() {
    let s = sample(1000, 200, 3);
    let page = PageToWrite {
        width: 1000,
        height: 200,
        pixels: PixelData::Rgb8(&s.rgb),
        resolution: None,
    };
    let file = write_tiff(
        &[page],
        &WriteOptions {
            compression: WriteCompression::None,
            predictor: false,
        },
    )
    .unwrap();
    let info = Decoder::new(&file).unwrap().page_info(0).unwrap();
    assert_eq!(info.layout, tools_tiff::Layout::Strips { rows_per_strip: 21 });
    assert_eq!(info.chunks.len(), 10);
}

/// Writes one file per combination to `/tmp/tools-tiff-writer` for checking
/// with other software. Run with `cargo test -- --ignored`.
#[test]
#[ignore]
fn dump_for_external_check() {
    let dir = std::path::Path::new("/tmp/tools-tiff-writer");
    std::fs::create_dir_all(dir).unwrap();
    let s = sample(301, 77, 9);
    let kinds = [
        ("rgba", PixelData::Rgba8(&s.rgba)),
        ("rgb", PixelData::Rgb8(&s.rgb)),
        ("gray", PixelData::Gray8(&s.gray)),
        ("bilevel", PixelData::Bilevel(&s.bilevel)),
    ];
    for (name, kind) in kinds {
        for (ci, compression) in COMPRESSIONS.iter().enumerate() {
            for predictor in [false, true] {
                let page = PageToWrite {
                    width: s.width,
                    height: s.height,
                    pixels: kind,
                    resolution: None,
                };
                let file = write_tiff(
                    &[page],
                    &WriteOptions {
                        compression: *compression,
                        predictor,
                    },
                )
                .unwrap();
                let rgba = Decoder::new(&file).unwrap().decode_rgba8(0).unwrap();
                let stem = format!("{name}_{ci}_{}", u8::from(predictor));
                std::fs::write(dir.join(format!("{stem}.tif")), &file).unwrap();
                std::fs::write(dir.join(format!("{stem}.rgba")), &rgba.data).unwrap();
            }
        }
    }
    let a = sample(40, 30, 1);
    let pages = [
        PageToWrite {
            width: 40,
            height: 30,
            pixels: PixelData::Rgb8(&a.rgb),
            resolution: None,
        },
        PageToWrite {
            width: 40,
            height: 30,
            pixels: PixelData::Bilevel(&a.bilevel),
            resolution: None,
        },
    ];
    let file = write_tiff(
        &pages,
        &WriteOptions {
            compression: WriteCompression::Group4,
            predictor: true,
        },
    )
    .unwrap();
    std::fs::write(dir.join("multi.tif"), file).unwrap();
}
