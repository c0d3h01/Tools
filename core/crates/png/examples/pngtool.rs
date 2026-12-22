//! A small command-line front end used while developing (cross-checks with
//! other decoders and size/quality comparisons). Not part of the library.
//!
//! ```text
//! pngtool decode   IN.png OUT.rgba            # RGBA8, prints "width height"
//! pngtool encode   IN.rgba W H OUT.png [auto|brute|none|sub|up|avg|paeth|msad|entropy] [interlace]
//! pngtool lossy    IN.png COLORS DITHER OUT.png
//! pngtool quant    IN.png COLORS DITHER OUT.rgba [ITERATIONS]  # quantized pixels as RGBA8
//! pngtool optimize IN.png OUT.png [COLORS]
//! pngtool strip    IN.png OUT.png
//! ```

use std::time::Instant;
use tools_png::*;

fn rgba_of(path: &str) -> (Vec<u8>, u32, u32) {
    let bytes = std::fs::read(path).expect("read input");
    let img = decode(&bytes, &DecodeOptions::default()).expect("decode");
    let Pixels::U8(px) = img.pixels else { panic!("expected 8-bit") };
    (px, img.header.width, img.header.height)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    match a.get(1).map(String::as_str) {
        Some("decode") => {
            let (px, w, h) = rgba_of(&a[2]);
            std::fs::write(&a[3], px).unwrap();
            println!("{w} {h}");
        }
        Some("encode") => {
            let px = std::fs::read(&a[2]).unwrap();
            let (w, h): (u32, u32) = (a[3].parse().unwrap(), a[4].parse().unwrap());
            let filter = match a.get(6).map(String::as_str).unwrap_or("auto") {
                "brute" => FilterStrategy::BruteForce,
                "none" => FilterStrategy::Fixed(FilterType::None),
                "sub" => FilterStrategy::Fixed(FilterType::Sub),
                "up" => FilterStrategy::Fixed(FilterType::Up),
                "avg" => FilterStrategy::Fixed(FilterType::Average),
                "paeth" => FilterStrategy::Fixed(FilterType::Paeth),
                "msad" => FilterStrategy::MinSumAbs,
                "entropy" => FilterStrategy::Entropy,
                _ => FilterStrategy::Auto,
            };
            let interlace = a.get(7).is_some_and(|s| s == "interlace");
            let out = encode(
                &ImageRef {
                    width: w,
                    height: h,
                    pixels: PixelsRef::Rgba8(&px),
                },
                &EncodeOptions {
                    level: 9,
                    filter,
                    interlace,
                    ..EncodeOptions::default()
                },
            )
            .unwrap();
            std::fs::write(&a[5], &out).unwrap();
            println!("{}", out.len());
        }
        Some("lossy") | Some("quant") => {
            let (px, w, h) = rgba_of(&a[2]);
            let colors: u16 = a[3].parse().unwrap();
            let dither: f32 = a[4].parse().unwrap();
            if a[1] == "lossy" {
                let out = encode_lossy(
                    &px,
                    w,
                    h,
                    &LossyOptions {
                        max_colors: colors,
                        dither,
                        ..LossyOptions::default()
                    },
                )
                .unwrap();
                std::fs::write(&a[5], &out).unwrap();
                println!("{}", out.len());
            } else {
                let iterations = a.get(6).map_or(6, |i| i.parse().unwrap());
                let q = quantize(
                    &px,
                    w,
                    h,
                    &QuantizeOptions {
                        max_colors: colors,
                        dither,
                        iterations,
                    },
                )
                .unwrap();
                let rgba: Vec<u8> = q.indices.iter().flat_map(|&i| q.palette[i as usize]).collect();
                std::fs::write(&a[5], rgba).unwrap();
                println!("{}", q.palette.len());
            }
        }
        Some("optimize") => {
            let bytes = std::fs::read(&a[2]).unwrap();
            let max_colors = a.get(4).map(|c| c.parse().unwrap());
            let o = optimize(
                &bytes,
                &OptimizeOptions {
                    max_colors,
                    ..OptimizeOptions::default()
                },
            )
            .unwrap();
            std::fs::write(&a[3], &o.bytes).unwrap();
            println!("{} {}", o.bytes.len(), o.kept_original);
        }
        Some("strip") => {
            let bytes = std::fs::read(&a[2]).unwrap();
            let s = strip_metadata(&bytes, &StripOptions::default()).unwrap();
            std::fs::write(&a[3], &s.bytes).unwrap();
            println!("{:?}", s.found);
        }
        _ => eprintln!("usage: see the source"),
    }
    eprintln!("time {:?}", t.elapsed());
}
