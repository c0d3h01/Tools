//! Streams made by another DEFLATE implementation (python3's zlib module, see
//! tests/data), with their expected output.

mod common;
use common::fixture;
use tools_flate::*;

#[test]
fn raw_streams() {
    let text = fixture("sample.txt");
    let bin = fixture("sample.bin");
    for name in [
        "py_text_l9.deflate",
        "py_text_l1.deflate",
        "py_text_fixed.deflate",
        "py_text_huffman.deflate",
        "py_text_sync.deflate",
    ] {
        assert_eq!(inflate(&fixture(name)).unwrap(), text, "{name}");
    }
    assert_eq!(inflate(&fixture("py_bin_rle.deflate")).unwrap(), bin);
}

#[test]
fn zlib_streams() {
    let bin = fixture("sample.bin");
    assert_eq!(zlib_decompress(&fixture("py_bin_l6.zlib")).unwrap(), bin);
    // Window size 2^9: CINFO = 1.
    assert_eq!(zlib_decompress(&fixture("py_bin_w9.zlib")).unwrap(), bin);
}

#[test]
fn gzip_streams() {
    let text = fixture("sample.txt");
    assert_eq!(gzip_decompress(&fixture("py_text_allflags.gz")).unwrap(), text);
    assert_eq!(gzip_decompress(&fixture("py_multi.gz")).unwrap(), fixture("multi_expected.bin"));
}

#[test]
fn gzip_header_crc_checked() {
    let mut g = fixture("py_text_allflags.gz");
    // Flip a byte of the file name; the header CRC must catch it.
    let at = g.windows(10).position(|w| w == b"sample.txt").unwrap();
    g[at] ^= 1;
    assert_eq!(gzip_decompress(&g), Err(Error::Checksum));
}

#[test]
fn checksums_checked() {
    let mut z = fixture("py_bin_l6.zlib");
    let n = z.len();
    z[n - 1] ^= 1;
    assert_eq!(zlib_decompress(&z), Err(Error::Checksum));
    // Lenient mode skips the check.
    let lenient = InflateOptions {
        lenient: true,
        ..Default::default()
    };
    assert_eq!(zlib_decompress_with(&z, lenient).unwrap(), fixture("sample.bin"));

    let mut g = fixture("py_multi.gz");
    let n = g.len();
    g[n - 5] ^= 1; // CRC of the last member
    assert_eq!(gzip_decompress(&g), Err(Error::Checksum));
    let mut g = fixture("py_multi.gz");
    g[n - 1] ^= 1; // ISIZE of the last member
    assert_eq!(gzip_decompress(&g), Err(Error::Checksum));
}

#[test]
fn ours_is_deterministic() {
    // Same input and level always give the same bytes (ZIP and PNG output
    // must be reproducible).
    let text = fixture("sample.txt");
    for level in 0..=9 {
        assert_eq!(deflate(&text, level), deflate(&text, level));
    }
}
