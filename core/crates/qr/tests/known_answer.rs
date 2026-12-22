//! Known-answer tests from ISO/IEC 18004 and the standard's capacity tables.

mod support;

use support::{gmul, Rng};
use tools_qr::raw::{block_layout, data_codewords, interleave, reed_solomon};
use tools_qr::{optimal_segments, EcLevel, Error, Options, QrCode, Segment};

const LEVELS: [EcLevel; 4] = [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H];

#[test]
fn annex_example_01234567_1m() {
    let segs = optimal_segments("01234567", 1);
    assert_eq!(segs, vec![Segment::Numeric(b"01234567".to_vec())]);
    let data = data_codewords(&segs, 1, EcLevel::M).unwrap();
    assert_eq!(
        data,
        [
            0b0001_0000,
            0b0010_0000,
            0b0000_1100,
            0b0101_0110,
            0b0110_0001,
            0b1000_0000,
            0xEC,
            0x11,
            0xEC,
            0x11,
            0xEC,
            0x11,
            0xEC,
            0x11,
            0xEC,
            0x11
        ]
    );
    let ecc = reed_solomon(&data, 10);
    assert_eq!(ecc, [165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
    // One block: interleaving is data then ECC.
    let all = interleave(&data, 1, EcLevel::M).unwrap();
    assert_eq!(&all[..16], &data[..]);
    assert_eq!(&all[16..], &ecc[..]);
    let qr = QrCode::encode_text(
        "01234567",
        &Options {
            ec_level: EcLevel::M,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!((qr.version(), qr.size()), (1, 21));
    assert_eq!(support::read_qr(&qr).unwrap().bytes, b"01234567");
}

#[test]
fn hello_world_1q_and_1m() {
    let segs = vec![Segment::alphanumeric("HELLO WORLD").unwrap()];
    let q = data_codewords(&segs, 1, EcLevel::Q).unwrap();
    assert_eq!(q, [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236]);
    assert_eq!(reed_solomon(&q, 13), [168, 72, 22, 82, 217, 54, 156, 0, 46, 15, 180, 122, 16]);
    let m = data_codewords(&segs, 1, EcLevel::M).unwrap();
    assert_eq!(m, [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17]);
    assert_eq!(reed_solomon(&m, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
}

/// Polynomial long division in GF(256) without tables, one coefficient at a
/// time: (data * x^n) mod g(x) where g = prod (x - a^i).
fn slow_rs(data: &[u8], n: usize) -> Vec<u8> {
    // Generator, highest degree first, including the leading 1.
    let mut g = vec![1u8];
    let mut root = 1u8;
    for _ in 0..n {
        let mut next = vec![0u8; g.len() + 1];
        for (i, &c) in g.iter().enumerate() {
            next[i] ^= c; // * x
            next[i + 1] ^= gmul(c, root); // * root (minus = plus)
        }
        g = next;
        root = gmul(root, 2);
    }
    let mut work: Vec<u8> = data.to_vec();
    work.extend(std::iter::repeat_n(0, n));
    for i in 0..data.len() {
        let coef = work[i];
        if coef != 0 {
            for (j, &gc) in g.iter().enumerate() {
                work[i + j] ^= gmul(gc, coef);
            }
        }
    }
    work[data.len()..].to_vec()
}

#[test]
fn reed_solomon_matches_long_division() {
    let mut rng = Rng(42);
    let mut lens: Vec<usize> = Vec::new();
    for v in 1..=40u8 {
        for l in LEVELS {
            let b = block_layout(v, l).unwrap();
            if !lens.contains(&b.ecc_per_block) {
                lens.push(b.ecc_per_block);
            }
        }
    }
    lens.sort_unstable();
    assert_eq!(lens, [7, 10, 13, 15, 16, 17, 18, 20, 22, 24, 26, 28, 30]);
    for &n in &lens {
        for _ in 0..20 {
            let k = 1 + rng.below(150);
            let data: Vec<u8> = (0..k).map(|_| rng.next() as u8).collect();
            assert_eq!(reed_solomon(&data, n), slow_rs(&data, n), "n={n} k={k}");
        }
        assert_eq!(reed_solomon(&[], n), vec![0; n]);
        assert_eq!(reed_solomon(&[0; 10], n), vec![0; n]);
    }
}

#[test]
fn data_capacity_matches_standard_table() {
    for v in 1..=40u8 {
        for (li, l) in LEVELS.iter().enumerate() {
            let b = block_layout(v, *l).unwrap();
            assert_eq!(
                b.data_codewords,
                support::DATA_CODEWORDS[v as usize][li] as usize,
                "version {v} level {l:?}"
            );
            let blocks = b.short_blocks + b.long_blocks;
            assert_eq!(b.total_codewords, b.data_codewords + blocks * b.ecc_per_block);
            assert_eq!(
                b.short_blocks * b.short_block_data + b.long_blocks * (b.short_block_data + 1),
                b.data_codewords
            );
        }
    }
    // Totals and remainder bits from the standard for a few versions.
    let t = |v| block_layout(v, EcLevel::L).unwrap();
    assert_eq!((t(1).total_codewords, t(1).remainder_bits), (26, 0));
    assert_eq!((t(2).total_codewords, t(2).remainder_bits), (44, 7));
    assert_eq!((t(7).total_codewords, t(7).remainder_bits), (196, 0));
    assert_eq!((t(14).total_codewords, t(14).remainder_bits), (581, 3));
    assert_eq!((t(21).total_codewords, t(21).remainder_bits), (1156, 4));
    assert_eq!((t(40).total_codewords, t(40).remainder_bits), (3706, 0));
    // 5-Q: 2 blocks of 15 and 2 blocks of 16 data codewords, 18 ECC each.
    let b = block_layout(5, EcLevel::Q).unwrap();
    assert_eq!((b.short_blocks, b.short_block_data, b.long_blocks, b.ecc_per_block), (2, 15, 2, 18));
}

fn fits(text: &str, v: u8, level: EcLevel) -> bool {
    QrCode::encode_text(
        text,
        &Options {
            ec_level: level,
            min_version: v,
            max_version: v,
            ..Options::default()
        },
    )
    .is_ok()
}

#[test]
fn character_capacities() {
    // (version, level, numeric, alphanumeric, bytes) from the standard.
    let table = [
        (1, EcLevel::L, 41, 25, 17),
        (1, EcLevel::M, 34, 20, 14),
        (1, EcLevel::Q, 27, 16, 11),
        (1, EcLevel::H, 17, 10, 7),
        (10, EcLevel::M, 513, 311, 213),
        (40, EcLevel::L, 7089, 4296, 2953),
        (40, EcLevel::H, 3057, 1852, 1273),
    ];
    for (v, l, num, alnum, bytes) in table {
        let d = "7".repeat(num);
        assert!(fits(&d, v, l));
        assert!(!fits(&format!("{d}7"), v, l));
        let a = "A".repeat(alnum);
        assert!(fits(&a, v, l));
        assert!(!fits(&format!("{a}A"), v, l));
        let b = "a".repeat(bytes);
        assert!(fits(&b, v, l));
        assert!(!fits(&format!("{b}a"), v, l));
    }
}

/// The character count fields never overflow for data that fits: in each
/// class the largest capacity is below the field's limit. So treating an
/// overflow as "does not fit" never rejects data that fits.
#[test]
fn count_fields_never_limit_fitting_data() {
    for (v, num_bits, alnum_bits, byte_bits) in [(9u8, 10, 9, 8), (26, 12, 11, 16), (40, 14, 13, 16)] {
        let cap = block_layout(v, EcLevel::L).unwrap().data_codewords * 8;
        assert!((cap - 4 - num_bits) * 3 / 10 < 1 << num_bits);
        assert!((cap - 4 - alnum_bits) * 2 / 11 < 1 << alnum_bits);
        assert!((cap - 4 - byte_bits) / 8 < 1 << byte_bits);
    }
}

#[test]
fn errors_are_plain() {
    let long = "x".repeat(2954);
    let e = QrCode::encode_text(
        &long,
        &Options {
            ec_level: EcLevel::L,
            ..Options::default()
        },
    )
    .unwrap_err();
    assert!(matches!(e, Error::DataTooLong { .. }));
    assert!(e.to_string().contains("too long"));
    // Huge input is refused quickly, before segmentation.
    let huge = "1".repeat(5_000_000);
    assert!(QrCode::encode_text(&huge, &Options::default()).is_err());
    assert!(QrCode::encode_bytes(&vec![0u8; 5_000_000], &Options::default()).is_err());

    let bad = |o: Options| QrCode::encode_text("x", &o).unwrap_err();
    assert!(matches!(
        bad(Options {
            min_version: 0,
            ..Options::default()
        }),
        Error::InvalidOption(_)
    ));
    assert!(matches!(
        bad(Options {
            max_version: 41,
            ..Options::default()
        }),
        Error::InvalidOption(_)
    ));
    assert!(matches!(
        bad(Options {
            min_version: 5,
            max_version: 4,
            ..Options::default()
        }),
        Error::InvalidOption(_)
    ));
    assert!(matches!(
        bad(Options {
            mask: Some(8),
            ..Options::default()
        }),
        Error::InvalidOption(_)
    ));
    assert!(matches!(
        QrCode::encode_segments(&[Segment::Numeric(b"12x".to_vec())], &Options::default()),
        Err(Error::InvalidSegment(_))
    ));
    assert!(matches!(
        QrCode::encode_segments(&[Segment::Eci(1_000_000)], &Options::default()),
        Err(Error::InvalidSegment(_))
    ));
    assert!(matches!(data_codewords(&[], 0, EcLevel::M), Err(Error::InvalidOption(_))));
    assert!(interleave(&[0; 5], 1, EcLevel::M).is_err());
    for e in [Error::InvalidColor, Error::ImageTooLarge, Error::InvalidOption("x")] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn empty_text_is_a_valid_code() {
    let qr = QrCode::encode_text("", &Options::default()).unwrap();
    assert_eq!(qr.version(), 1);
    let d = support::read_qr(&qr).unwrap();
    assert!(d.bytes.is_empty());
}

#[test]
fn site_default_example() {
    // The site's default: level M, quiet zone 4.
    let qr = QrCode::encode_text("https://example.com", &Options::default()).unwrap();
    assert_eq!(qr.version(), 2);
    assert_eq!(qr.to_matrix(4).len(), 25 + 8);
    assert_eq!(support::read_qr(&qr).unwrap().bytes, b"https://example.com");
}
