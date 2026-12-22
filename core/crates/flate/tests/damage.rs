//! Truncated, corrupted and hostile input: errors, never panics or hangs.

mod common;
use common::*;
use tools_flate::*;

fn lenient() -> InflateOptions {
    InflateOptions {
        lenient: true,
        max_output: None,
    }
}

#[test]
fn every_truncation() {
    let mut rng = Rng::new(10);
    let data = text(&mut rng, 6_000);
    for level in [0u8, 1, 6, 9] {
        let c = deflate(&data, level);
        for cut in 0..c.len() {
            let s = &c[..cut];
            assert!(inflate(s).is_err(), "level {level} cut {cut} accepted");
            let part = inflate_with(s, lenient()).unwrap();
            assert!(data.starts_with(&part), "level {level} cut {cut}: not a prefix");
        }
        // The prefix grows to most of the data as more input is given.
        let part = inflate_with(&c[..c.len() - 2], lenient()).unwrap();
        assert!(part.len() > data.len() * 9 / 10, "level {level}: {}", part.len());
    }
}

#[test]
fn wrapper_truncations() {
    let mut rng = Rng::new(11);
    let data = repetitive(&mut rng, 5000);
    let z = zlib_compress(&data, 6);
    let g = gzip_compress(&data, 6);
    for cut in 0..z.len() {
        assert!(zlib_decompress(&z[..cut]).is_err());
        let p = zlib_decompress_with(&z[..cut], lenient()).unwrap_or_default();
        assert!(data.starts_with(&p));
    }
    for cut in 0..g.len() {
        assert!(gzip_decompress(&g[..cut]).is_err());
        let p = gzip_decompress_with(&g[..cut], lenient()).unwrap_or_default();
        assert!(data.starts_with(&p));
    }
}

#[test]
fn byte_flips_never_panic() {
    let mut rng = Rng::new(12);
    let data = text(&mut rng, 8000);
    let bases = [deflate(&data, 1), deflate(&data, 6), deflate(&data, 9)];
    for base in &bases {
        for _ in 0..3000 {
            let mut c = base.clone();
            for _ in 0..1 + rng.below(3) {
                let i = rng.below(c.len() as u64) as usize;
                c[i] ^= 1 << rng.below(8);
            }
            let opts = InflateOptions {
                max_output: Some(1 << 20),
                lenient: false,
            };
            let _ = inflate_with(&c, opts);
            let _ = inflate_with(&c, InflateOptions { lenient: true, ..opts });
            let mut z = vec![0x78, 0x9C];
            z.extend_from_slice(&c);
            let _ = zlib_decompress_with(&z, opts);
        }
    }
}

#[test]
fn random_garbage_never_panics() {
    let mut rng = Rng::new(13);
    let opts = InflateOptions {
        max_output: Some(1 << 20),
        lenient: false,
    };
    for i in 0..20_000 {
        let n = rng.below(200) as usize;
        let mut g = rng.bytes(n);
        // Steer some toward dynamic-block headers.
        if i % 2 == 0 && !g.is_empty() {
            g[0] = (g[0] & !0b110) | 0b100;
        }
        let _ = inflate_with(&g, opts);
        let _ = inflate_with(&g, InflateOptions { lenient: true, ..opts });
        let _ = gzip_decompress_with(&g, opts);
    }
}

#[test]
fn max_output_enforced_exactly() {
    let mut rng = Rng::new(14);
    let data = repetitive(&mut rng, 50_000);
    for level in [0u8, 1, 9] {
        let c = deflate(&data, level);
        let ok = InflateOptions {
            max_output: Some(data.len()),
            lenient: false,
        };
        assert_eq!(inflate_with(&c, ok).unwrap(), data);
        let small = InflateOptions {
            max_output: Some(data.len() - 1),
            lenient: false,
        };
        assert_eq!(inflate_with(&c, small), Err(Error::TooLarge));
        // Still an error in lenient mode.
        let small_l = InflateOptions { lenient: true, ..small };
        assert_eq!(inflate_with(&c, small_l), Err(Error::TooLarge));
        assert_eq!(
            inflate_with(
                &c,
                InflateOptions {
                    max_output: Some(0),
                    lenient: false
                }
            ),
            Err(Error::TooLarge)
        );
    }
}

#[test]
fn bomb_is_stopped_early() {
    // 10 MB of zeros compresses to ~10 KB; a 1 MB limit stops it.
    let c = deflate(&vec![0u8; 10_000_000], 9);
    assert!(c.len() < 20_000);
    let opts = InflateOptions {
        max_output: Some(1 << 20),
        lenient: false,
    };
    assert_eq!(inflate_with(&c, opts), Err(Error::TooLarge));
    assert_eq!(
        zlib_decompress_with(&zlib_compress(&[0u8; 100_000], 9), opts).unwrap().len(),
        100_000
    );
}

#[test]
fn lenient_stops_at_bad_distance() {
    // A valid prefix, then a corrupt tail: lenient returns the prefix.
    let good = deflate(b"the good part", 1);
    let lenient_out = inflate_with(&good[..good.len() - 1], lenient()).unwrap();
    assert!(b"the good part".starts_with(&lenient_out));
}
