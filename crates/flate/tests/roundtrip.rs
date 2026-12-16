//! Randomized round trips at every level.

mod common;
use common::*;
use tools_flate::*;

fn check(data: &[u8], level: u8) {
    let c = deflate(data, level);
    let d = inflate(&c).unwrap_or_else(|e| panic!("level {level} len {}: {e}", data.len()));
    assert!(d == data, "level {level} len {} mismatch", data.len());
    // Stored blocks bound the size: 5 bytes per block of 16384 or more bytes.
    let bound = data.len() + 5 * (data.len() / 16384 + 1) + 8;
    assert!(c.len() <= bound, "level {level}: {} > {bound}", c.len());
}

#[test]
fn small_sizes_every_level() {
    let mut rng = Rng::new(1);
    for level in 0..=9u8 {
        for n in 0..300usize {
            let kind = n % 3;
            let data = match kind {
                0 => random(&mut rng, n),
                1 => repetitive(&mut rng, n),
                _ => text(&mut rng, n),
            };
            check(&data, level);
        }
    }
}

#[test]
fn medium_sizes_every_level() {
    let mut rng = Rng::new(2);
    let sizes = [1000usize, 4096, 32767, 32768, 32769, 65535, 65536, 70000, 140_000];
    for level in 0..=9u8 {
        for (i, &n) in sizes.iter().enumerate() {
            let data = match (i + level as usize) % 3 {
                0 => random(&mut rng, n),
                1 => repetitive(&mut rng, n),
                _ => text(&mut rng, n),
            };
            check(&data, level);
        }
    }
}

#[test]
fn large_inputs() {
    let mut rng = Rng::new(3);
    let n = 1 << 20;
    let mut mixed = text(&mut rng, n / 2);
    mixed.extend(random(&mut rng, n / 4));
    mixed.extend(repetitive(&mut rng, n / 4));
    for level in 0..=9u8 {
        check(&mixed, level);
    }
    check(&text(&mut rng, n), 6);
    check(&repetitive(&mut rng, n), 9);
    check(&random(&mut rng, n), 6);
}

#[test]
fn degenerate_inputs() {
    for level in 0..=9u8 {
        check(&[], level);
        check(&[0], level);
        check(&[0xFF; 1], level);
        check(&vec![0u8; 100_000], level);
        check(&vec![b'a'; 259], level);
        check(&b"ab".repeat(50_000), level);
        let ramp: Vec<u8> = (0..70_000u32).map(|i| i as u8).collect();
        check(&ramp, level);
    }
}

#[test]
fn matches_at_window_distance() {
    // A random 32768-byte block repeated: the best match is exactly 32768 back.
    let mut rng = Rng::new(4);
    let block = random(&mut rng, 32768);
    let mut data = block.clone();
    data.extend_from_slice(&block);
    data.extend_from_slice(&block[..1000]);
    for level in [1u8, 6, 9] {
        let c = deflate(&data, level);
        assert_eq!(inflate(&c).unwrap(), data);
        // The second copy must have been found by the matcher.
        assert!(c.len() < 32768 + 2000, "level {level}: {}", c.len());
    }
}

#[test]
fn wrappers_round_trip() {
    let mut rng = Rng::new(5);
    for level in 0..=9u8 {
        let data = text(&mut rng, 5000 + level as usize * 100);
        assert_eq!(zlib_decompress(&zlib_compress(&data, level)).unwrap(), data);
        assert_eq!(gzip_decompress(&gzip_compress(&data, level)).unwrap(), data);
    }
}

#[test]
fn multi_member_gzip() {
    let mut g = gzip_compress(b"first ", 6);
    g.extend(gzip_compress(b"second ", 1));
    g.extend(gzip_compress(b"", 9));
    g.extend(gzip_compress(b"third", 0));
    assert_eq!(gzip_decompress(&g).unwrap(), b"first second third");
    // Zero padding after the last member is fine; other junk is not.
    let mut padded = g.clone();
    padded.extend([0u8; 10]);
    assert_eq!(gzip_decompress(&padded).unwrap(), b"first second third");
    let mut junk = g.clone();
    junk.extend(b"junk");
    assert!(gzip_decompress(&junk).is_err());
    // max_output applies to the total.
    let opts = InflateOptions {
        max_output: Some(10),
        lenient: false,
    };
    assert_eq!(gzip_decompress_with(&g, opts), Err(Error::TooLarge));
}

#[test]
fn compression_is_effective() {
    let mut rng = Rng::new(6);
    let t = text(&mut rng, 200_000);
    let c1 = deflate(&t, 1).len();
    let c6 = deflate(&t, 6).len();
    let c9 = deflate(&t, 9).len();
    assert!(c6 <= c1, "{c6} > {c1}");
    assert!(c9 <= c6 + c6 / 100, "{c9} > {c6}");
    assert!(c6 < t.len() / 2);
}
