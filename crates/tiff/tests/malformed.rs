//! Damaged and hostile input must give an error or an image, never a panic
//! or a hang.

use std::path::PathBuf;

use tools_tiff::{Decoder, Error, Limits};

fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Tries everything a caller would do with a file.
fn exercise(data: &[u8]) {
    let Ok(d) = Decoder::new(data) else { return };
    for i in 0..d.page_count().min(5) {
        if let Ok(info) = d.page_info(i) {
            for c in 0..info.chunks.len().min(4) {
                let _ = d.raw_chunk(&info, c);
            }
        }
        let _ = d.decode_rgba8(i);
    }
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data");
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            (p.extension().and_then(|x| x.to_str()) == Some("tif"))
                .then(|| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        })
        .collect();
    v.sort();
    v
}

#[test]
fn truncated_files() {
    for (_, data) in fixtures() {
        let step = (data.len() / 150).max(1);
        let mut n = 0;
        while n < data.len() {
            exercise(&data[..n]);
            n += if n < 64 { 1 } else { step };
        }
    }
}

#[test]
fn corrupted_bytes() {
    let files = fixtures();
    let mut s = 0xDEAD_BEEFu64;
    for round in 0..3000 {
        let (_, data) = &files[round % files.len()];
        let mut d = data.clone();
        let flips = 1 + rng(&mut s) % 8;
        for _ in 0..flips {
            let i = (rng(&mut s) as usize) % d.len();
            // Bias towards the header and directories at the start and end.
            let i = match rng(&mut s) % 3 {
                0 => i % 64.min(d.len()),
                1 => d.len() - 1 - i % 256.min(d.len()),
                _ => i,
            };
            d[i] = rng(&mut s) as u8;
        }
        exercise(&d);
    }
}

/// A little-endian classic TIFF with one IFD at offset 8 built from
/// (tag, type, values) and a data blob placed after the IFD.
fn build(entries: &[(u16, u16, Vec<u32>)], blob: &[u8], next_ifd: u32) -> Vec<u8> {
    let mut entries: Vec<_> = entries.to_vec();
    entries.sort_by_key(|e| e.0);
    let ifd_len = 2 + entries.len() * 12 + 4;
    let mut out = b"II*\0".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes());
    let mut extra = Vec::new();
    let extra_start = 8 + ifd_len;
    let mut table = (entries.len() as u16).to_le_bytes().to_vec();
    for (tag, ty, vals) in &entries {
        let raw: Vec<u8> = match ty {
            3 => vals.iter().flat_map(|&v| (v as u16).to_le_bytes()).collect(),
            _ => vals.iter().flat_map(|&v| v.to_le_bytes()).collect(),
        };
        table.extend_from_slice(&tag.to_le_bytes());
        table.extend_from_slice(&ty.to_le_bytes());
        table.extend_from_slice(&(vals.len() as u32).to_le_bytes());
        if raw.len() <= 4 {
            let mut r = raw.clone();
            r.resize(4, 0);
            table.extend_from_slice(&r);
        } else {
            table.extend_from_slice(&((extra_start + extra.len()) as u32).to_le_bytes());
            extra.extend_from_slice(&raw);
        }
    }
    table.extend_from_slice(&next_ifd.to_le_bytes());
    out.extend_from_slice(&table);
    out.extend_from_slice(&extra);
    out.extend_from_slice(blob);
    out
}

fn gray_page(w: u32, h: u32, offset: u32, count: u32, compression: u32) -> Vec<(u16, u16, Vec<u32>)> {
    vec![
        (256, 4, vec![w]),
        (257, 4, vec![h]),
        (258, 3, vec![if (2..=4).contains(&compression) { 1 } else { 8 }]),
        (259, 3, vec![compression]),
        (262, 3, vec![if (2..=4).contains(&compression) { 0 } else { 1 }]),
        (273, 4, vec![offset]),
        (277, 3, vec![1]),
        (278, 4, vec![h]),
        (279, 4, vec![count]),
    ]
}

#[test]
fn ifd_that_points_to_itself() {
    let data_at = build(&gray_page(2, 2, 0, 4, 1), &[], 8).len() as u32;
    let f = build(&gray_page(2, 2, data_at, 4, 1), &[1, 2, 3, 4], 8);
    let d = Decoder::new(&f).unwrap();
    assert_eq!(d.page_count(), 1);
    assert_eq!(d.decode_raw(0).unwrap().data, [1, 2, 3, 4]);
}

#[test]
fn huge_dimensions_are_refused() {
    for (w, h) in [(100_000u32, 100_000u32), (u32::MAX, 2), (1, u32::MAX)] {
        let f = build(&gray_page(w, h, 0, 0, 1), &[], 0);
        let d = Decoder::new(&f).unwrap();
        assert!(
            matches!(d.page_info(0), Err(Error::LimitExceeded(_)) | Err(Error::Corrupt(_))),
            "{w}x{h}"
        );
        assert!(d.decode_rgba8(0).is_err());
    }
    // Small limits apply too.
    let f = build(&gray_page(100, 100, 0, 0, 1), &[], 0);
    let limits = Limits {
        max_pixels: 5000,
        ..Limits::default()
    };
    let d = Decoder::with_limits(&f, limits).unwrap();
    assert!(matches!(d.page_info(0), Err(Error::LimitExceeded(_))));
}

#[test]
fn strip_offsets_past_the_end() {
    let f = build(&gray_page(4, 4, 1_000_000, 16, 1), &[], 0);
    let d = Decoder::new(&f).unwrap();
    assert!(matches!(d.decode_raw(0), Err(Error::Truncated(_))));
    // A strip that runs past the end decodes as far as it goes.
    let base_len = build(&gray_page(4, 4, 0, 16, 1), &[], 0).len() as u32;
    let f = build(&gray_page(4, 4, base_len, 1_000_000, 1), &[9, 9, 9, 9, 9], 0);
    let img = Decoder::new(&f).unwrap().decode_raw(0).unwrap();
    assert_eq!(&img.data[..6], &[9, 9, 9, 9, 9, 0]);
}

#[test]
fn endless_fax_data_is_bounded() {
    // All-ones G4 data is an endless run of V0 codes: every row white.
    let base_len = build(&gray_page(1728, 2000, 0, 5000, 4), &[], 0).len() as u32;
    let f = build(&gray_page(1728, 2000, base_len, 5000, 4), &vec![0xFF; 5000], 0);
    let img = Decoder::new(&f).unwrap().decode_raw(0).unwrap();
    assert!(img.data.iter().all(|&b| b == 0));
    // Garbage G3 data with a huge declared height stops at the limits.
    let f = build(&gray_page(1728, 1_000_000, base_len, 5000, 3), &vec![0x5A; 5000], 0);
    let d = Decoder::with_limits(
        &f,
        Limits {
            max_bytes: 10 << 20,
            ..Limits::default()
        },
    )
    .unwrap();
    assert!(d.decode_raw(0).is_err());
    let f = build(&gray_page(1728, 3000, base_len, 5000, 3), &vec![0x5A; 5000], 0);
    let _ = Decoder::new(&f).unwrap().decode_raw(0);
}

#[test]
fn too_many_pages_and_entries() {
    // A chain of 30 IFDs, each pointing to the next.
    let mut f = b"II*\0".to_vec();
    f.extend_from_slice(&8u32.to_le_bytes());
    for i in 0..30u32 {
        let at = f.len() as u32;
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&256u16.to_le_bytes());
        f.extend_from_slice(&3u16.to_le_bytes());
        f.extend_from_slice(&1u32.to_le_bytes());
        f.extend_from_slice(&1u32.to_le_bytes());
        let next = if i == 29 { 0 } else { at + 18 };
        f.extend_from_slice(&next.to_le_bytes());
    }
    assert_eq!(Decoder::new(&f).unwrap().page_count(), 30);
    let limits = Limits {
        max_pages: 10,
        ..Limits::default()
    };
    assert!(matches!(Decoder::with_limits(&f, limits), Err(Error::LimitExceeded(_))));
    let limits = Limits {
        max_directory_entries: 5,
        ..Limits::default()
    };
    assert!(matches!(Decoder::with_limits(&f, limits), Err(Error::LimitExceeded(_))));
    // Pages without image data give errors, not panics.
    assert!(Decoder::new(&f).unwrap().decode_rgba8(0).is_err());
}

#[test]
fn bigtiff_with_absurd_counts() {
    let mut f = b"II+\0\x08\0\0\0".to_vec();
    f.extend_from_slice(&16u64.to_le_bytes());
    f.extend_from_slice(&(1u64 << 60).to_le_bytes());
    assert!(Decoder::new(&f).is_err());
    // An entry whose value count overflows.
    let mut f = b"MM\0+\0\x08\0\0".to_vec();
    f.extend_from_slice(&16u64.to_be_bytes());
    f.extend_from_slice(&1u64.to_be_bytes());
    f.extend_from_slice(&256u16.to_be_bytes());
    f.extend_from_slice(&16u16.to_be_bytes());
    f.extend_from_slice(&u64::MAX.to_be_bytes());
    f.extend_from_slice(&64u64.to_be_bytes());
    f.extend_from_slice(&0u64.to_be_bytes());
    let d = Decoder::new(&f).unwrap();
    assert!(d.page_info(0).is_err());
}

#[test]
fn not_tiff() {
    assert_eq!(Decoder::new(b"").unwrap_err(), Error::NotTiff);
    assert_eq!(Decoder::new(b"\x89PNG\r\n\x1a\n").unwrap_err(), Error::NotTiff);
    assert!(!tools_tiff::is_tiff(b"II*"));
    assert!(tools_tiff::is_tiff(b"II*\0\0\0\0\0"));
    assert!(Decoder::new(b"II*\0\0\0\0\0").is_err());
    assert!(Decoder::new(b"II*\0\xff\xff\xff\x7f").is_err());
}
