//! Development helper: compress or decompress stdin to stdout, or time a file.
//!
//! ```text
//! flatecli deflate|zlib|gzip LEVEL  < in > out
//! flatecli inflate|unzlib|gunzip    < in > out
//! flatecli bench FILE
//! ```

use std::io::{Read, Write};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let level: u8 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(6);
    if mode == "bench" {
        let path = args.get(2).expect("file");
        bench(&std::fs::read(path).expect("read"));
        return;
    }
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).expect("stdin");
    let out = match mode {
        "deflate" => tools_flate::deflate(&input, level),
        "zlib" => tools_flate::zlib_compress(&input, level),
        "gzip" => tools_flate::gzip_compress(&input, level),
        "inflate" => tools_flate::inflate(&input).unwrap_or_else(fail),
        "unzlib" => tools_flate::zlib_decompress(&input).unwrap_or_else(fail),
        "gunzip" => tools_flate::gzip_decompress(&input).unwrap_or_else(fail),
        _ => {
            eprintln!("usage: flatecli deflate|zlib|gzip LEVEL | inflate|unzlib|gunzip | bench FILE");
            std::process::exit(2);
        }
    };
    std::io::stdout().write_all(&out).expect("stdout");
}

fn fail(e: tools_flate::Error) -> Vec<u8> {
    eprintln!("error: {e}");
    std::process::exit(1);
}

fn bench(data: &[u8]) {
    let mb = data.len() as f64 / 1e6;
    for level in [0u8, 1, 3, 6, 9] {
        let t = Instant::now();
        let mut c = Vec::new();
        let mut reps = 0;
        while reps == 0 || t.elapsed().as_secs_f64() < 0.5 {
            c = tools_flate::deflate(data, level);
            reps += 1;
        }
        let ct = t.elapsed().as_secs_f64() / reps as f64;
        let t = Instant::now();
        let mut reps = 0;
        while reps == 0 || t.elapsed().as_secs_f64() < 0.5 {
            let d = tools_flate::inflate(&c).expect("inflate");
            assert_eq!(d.len(), data.len());
            reps += 1;
        }
        let dt = t.elapsed().as_secs_f64() / reps as f64;
        println!(
            "level {level}: {} -> {} ({:.2}%), deflate {:.1} MB/s, inflate {:.1} MB/s",
            data.len(),
            c.len(),
            100.0 * c.len() as f64 / data.len().max(1) as f64,
            mb / ct,
            mb / dt
        );
    }
}
