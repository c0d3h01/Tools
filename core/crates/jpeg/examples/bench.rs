//! Speed check: `cargo run --release --example bench [FILE.jpg ...]`.
//!
//! Builds a 12-megapixel picture by mirroring the encoder test source,
//! encodes it with a few settings and decodes the results, printing
//! megapixels per second. Extra JPEG files on the command line are decoded
//! too (for example a large progressive file).

use std::path::PathBuf;
use std::time::Instant;

use tools_jpeg::{decode, encode, EncodeOptions, PixelFormat, RawImage, Subsampling};

fn time<T>(runs: u32, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..runs {
        let t = Instant::now();
        let v = f();
        best = best.min(t.elapsed().as_secs_f64());
        out = Some(v);
    }
    (out.expect("at least one run"), best)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let src = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/enc_src.rgb"))?;
    let (sw, sh) = (256usize, 192usize);
    let (w, h) = (4000usize, 3000usize);
    let mut px = vec![0u8; w * h * 3];
    for y in 0..h {
        let ty = y / sh;
        let sy = if ty % 2 == 0 { y % sh } else { sh - 1 - y % sh };
        for x in 0..w {
            let tx = x / sw;
            let sx = if tx % 2 == 0 { x % sw } else { sw - 1 - x % sw };
            let s = (sy * sw + sx) * 3;
            px[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&src[s..s + 3]);
        }
    }
    let mp = (w * h) as f64 / 1e6;
    let img = RawImage {
        pixels: &px,
        width: w as u32,
        height: h as u32,
        format: PixelFormat::Rgb,
    };
    println!("{w}x{h} ({mp:.1} MP)");
    for (label, sub, opt) in [
        ("q90 4:2:0", Subsampling::S420, false),
        ("q90 4:2:0 optimized", Subsampling::S420, true),
        ("q90 4:4:4", Subsampling::S444, false),
    ] {
        let o = EncodeOptions {
            quality: 90,
            subsampling: sub,
            optimize_huffman: opt,
            ..EncodeOptions::default()
        };
        let (jpeg, te) = time(3, || encode(&img, &o));
        let jpeg = jpeg?;
        let (dec, td) = time(3, || decode(&jpeg));
        dec?;
        println!(
            "{label:<22} {:>9} bytes  encode {:6.1} MP/s  decode {:6.1} MP/s",
            jpeg.len(),
            mp / te,
            mp / td
        );
    }
    for path in std::env::args().skip(1) {
        let data = std::fs::read(&path)?;
        let (img, td) = time(3, || decode(&data));
        let img = img?;
        let mp = f64::from(img.width) * f64::from(img.height) / 1e6;
        println!("{path}: {}x{} {:?} decode {:6.1} MP/s", img.width, img.height, img.coding, mp / td);
    }
    Ok(())
}
