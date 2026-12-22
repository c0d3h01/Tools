//! Writes encoder outputs for cross-checking with another decoder:
//! `cargo run --example dump -- OUT_DIR`, then
//! `python3 tests/gen/check_encoder.py OUT_DIR`.
//!
//! Each NAME.jpg comes with NAME.rgb (the RGB source, alpha composited on
//! white) so the checker can compute PSNR.

use std::path::PathBuf;

use tools_jpeg::{encode, EncodeOptions, PixelFormat, RawImage, Subsampling};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(std::env::args().nth(1).ok_or("usage: dump OUT_DIR")?);
    std::fs::create_dir_all(&out)?;
    let src = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/enc_src.rgb"))?;
    let (w, h) = (256u32, 192u32);
    let mut cases: Vec<(String, Vec<u8>, u32, u32, PixelFormat, EncodeOptions)> = Vec::new();
    for q in [1u8, 10, 50, 75, 90, 100] {
        for (sub, sname) in [(Subsampling::S420, "420"), (Subsampling::S422, "422"), (Subsampling::S444, "444")] {
            for opt in [false, true] {
                let o = EncodeOptions {
                    quality: q,
                    subsampling: sub,
                    optimize_huffman: opt,
                    restart_interval: if q == 50 { 5 } else { 0 },
                    ..EncodeOptions::default()
                };
                cases.push((format!("q{q}_{sname}_{}", u8::from(opt)), src.clone(), w, h, PixelFormat::Rgb, o));
            }
        }
    }
    // Odd sizes, gray, alpha.
    for (sw, sh) in [(1u32, 1u32), (17, 9), (1001, 3), (3, 1001), (33, 17)] {
        let px: Vec<u8> = (0..sw * sh)
            .flat_map(|i| [(i * 7 % 256) as u8, (i * 3 % 256) as u8, (i % 256) as u8])
            .collect();
        cases.push((
            format!("odd{sw}x{sh}"),
            px,
            sw,
            sh,
            PixelFormat::Rgb,
            EncodeOptions {
                optimize_huffman: true,
                ..EncodeOptions::default()
            },
        ));
    }
    let gray: Vec<u8> = src.chunks(3).map(|p| p[1]).collect();
    cases.push(("gray".into(), gray, w, h, PixelFormat::Gray, EncodeOptions::default()));
    let rgba: Vec<u8> = src
        .chunks(3)
        .enumerate()
        .flat_map(|(i, p)| [p[0], p[1], p[2], (i % 256) as u8])
        .collect();
    cases.push(("rgba".into(), rgba, w, h, PixelFormat::Rgba, EncodeOptions::default()));
    let solid = vec![255u8; (w * h * 3) as usize];
    cases.push((
        "white_opt".into(),
        solid,
        w,
        h,
        PixelFormat::Rgb,
        EncodeOptions {
            optimize_huffman: true,
            ..EncodeOptions::default()
        },
    ));

    for (name, px, cw, ch, fmt, o) in cases {
        let img = RawImage {
            pixels: &px,
            width: cw,
            height: ch,
            format: fmt,
        };
        let jpeg = encode(&img, &o)?;
        std::fs::write(out.join(format!("{name}.jpg")), &jpeg)?;
        let rgb: Vec<u8> = match fmt {
            PixelFormat::Rgb => px.clone(),
            PixelFormat::Gray => px.iter().flat_map(|&g| [g, g, g]).collect(),
            PixelFormat::Rgba => px
                .chunks(4)
                .flat_map(|p| {
                    let a = u32::from(p[3]);
                    let m = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
                    [m(p[0]), m(p[1]), m(p[2])]
                })
                .collect(),
        };
        std::fs::write(out.join(format!("{name}.rgb")), &rgb)?;
        std::fs::write(out.join(format!("{name}.size")), format!("{cw} {ch}"))?;
    }
    Ok(())
}
