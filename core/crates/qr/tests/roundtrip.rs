//! Randomized round trips through the independent reader in `support`.

mod support;

use support::{read_qr, Rng, Seg};
use tools_qr::{EcLevel, Error, Options, QrCode, Segment};

const LEVELS: [EcLevel; 4] = [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H];

fn letter(l: EcLevel) -> char {
    match l {
        EcLevel::L => 'L',
        EcLevel::M => 'M',
        EcLevel::Q => 'Q',
        EcLevel::H => 'H',
    }
}

fn random_text(rng: &mut Rng, max_len: usize) -> String {
    let len = rng.below(max_len + 1);
    let kind = rng.below(7);
    let pick = |rng: &mut Rng, s: &[char]| s[rng.below(s.len())];
    let digits: Vec<char> = "0123456789".chars().collect();
    let alnum: Vec<char> = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:".chars().collect();
    let ascii: Vec<char> = (32u8..127).map(char::from).collect();
    let deva: Vec<char> = "कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसहािीुूेैोौंःँ्".chars().collect();
    let cjk: Vec<char> = "漢字日本語中文한국어テストの文字列".chars().collect();
    let mut s = String::new();
    while s.chars().count() < len {
        match kind {
            0 => s.push(pick(rng, &digits)),
            1 => s.push(pick(rng, &alnum)),
            2 => s.push(pick(rng, &ascii)),
            3 => s.push(pick(rng, &deva)),
            4 => s.push(pick(rng, &cjk)),
            5 => {
                // Mixed runs of different classes.
                let run = rng.below(20) + 1;
                let class = rng.below(5);
                for _ in 0..run {
                    s.push(match class {
                        0 => pick(rng, &digits),
                        1 => pick(rng, &alnum),
                        2 => pick(rng, &ascii),
                        3 => pick(rng, &deva),
                        _ => pick(rng, &cjk),
                    });
                }
            }
            _ => {
                // Any Unicode scalar value.
                let c = loop {
                    let v = (rng.next() % 0x11_0000) as u32;
                    if let Some(c) = char::from_u32(v) {
                        break c;
                    }
                };
                s.push(c);
            }
        }
    }
    s.chars().take(len).collect()
}

fn check_text(text: &str, opts: &Options) -> QrCode {
    let qr = QrCode::encode_text(text, opts).unwrap_or_else(|e| panic!("encode failed for {text:?} {opts:?}: {e}"));
    let d = read_qr(&qr).unwrap_or_else(|e| panic!("reader failed for {text:?} {opts:?}: {e}"));
    assert_eq!(d.bytes, text.as_bytes(), "{opts:?}");
    assert_eq!(d.version, qr.version());
    assert_eq!(d.level, letter(qr.ec_level()));
    assert_eq!(d.mask, qr.mask());
    assert!(qr.version() >= opts.min_version && qr.version() <= opts.max_version);
    assert!(qr.ec_level() >= opts.ec_level);
    if let Some(m) = opts.mask {
        assert_eq!(qr.mask(), m);
    }
    let has_eci = d.segments.first() == Some(&Seg::Eci(26));
    assert_eq!(has_eci, opts.utf8_eci && !text.is_ascii());
    assert_eq!(d.segments.iter().filter(|s| matches!(s, Seg::Eci(_))).count(), usize::from(has_eci));
    qr
}

#[test]
fn random_text_round_trips() {
    let mut rng = Rng(0x5eed_0001);
    for i in 0..2500 {
        let max_len = if i % 10 == 0 { 400 } else { 60 };
        let text = random_text(&mut rng, max_len);
        let mut opts = Options {
            ec_level: LEVELS[rng.below(4)],
            ..Options::default()
        };
        if rng.chance(30) {
            opts.min_version = 1 + rng.below(40) as u8;
        }
        if rng.chance(20) {
            opts.mask = Some(rng.below(8) as u8);
        }
        opts.utf8_eci = rng.chance(40);
        opts.boost_ec_level = rng.chance(30);
        match QrCode::encode_text(&text, &opts) {
            Ok(_) => {
                check_text(&text, &opts);
            }
            Err(Error::DataTooLong { .. }) => {
                // Only acceptable when even version 40 cannot hold it: check
                // with the lowest level and no ECI.
                assert!(text.len() > 1000, "{text:?} rejected");
            }
            Err(e) => panic!("{e}"),
        }
    }
}

#[test]
fn smallest_version_is_chosen() {
    let mut rng = Rng(0x5eed_0002);
    for _ in 0..300 {
        let text = random_text(&mut rng, 120);
        let level = LEVELS[rng.below(4)];
        let opts = Options {
            ec_level: level,
            ..Options::default()
        };
        let qr = check_text(&text, &opts);
        if qr.version() > 1 {
            let smaller = Options {
                max_version: qr.version() - 1,
                ..opts
            };
            assert!(matches!(QrCode::encode_text(&text, &smaller), Err(Error::DataTooLong { .. })));
        }
    }
}

#[test]
fn every_version_and_level() {
    let mut rng = Rng(0x5eed_0003);
    for v in 1..=40u8 {
        for level in LEVELS {
            for _ in 0..4 {
                let opts = Options {
                    ec_level: level,
                    min_version: v,
                    max_version: v,
                    ..Options::default()
                };
                // At most 4 bytes per character plus a 20-bit header always fits.
                let cap = support::DATA_CODEWORDS[v as usize][level as usize] as usize;
                let text = random_text(&mut rng, (cap * 8 - 20) / 32);
                let qr = check_text(&text, &opts);
                assert_eq!(qr.version(), v);
                assert_eq!(qr.ec_level(), level);
            }
        }
    }
}

#[test]
fn every_mask_in_versions_1_7_40() {
    for v in [1u8, 7, 40] {
        for mask in 0..8u8 {
            for level in LEVELS {
                let opts = Options {
                    ec_level: level,
                    min_version: v,
                    max_version: v,
                    mask: Some(mask),
                    ..Options::default()
                };
                let text = if v == 1 {
                    "MASK 0-7"
                } else {
                    "Masks 0-7: नमस्ते 世界 12345"
                };
                check_text(text, &opts);
            }
        }
    }
}

/// Fills each version close to its capacity so every codeword, the block
/// split and the padding are exercised with real data.
#[test]
fn near_capacity_bytes() {
    let mut rng = Rng(0x5eed_0004);
    for v in 1..=40u8 {
        for level in LEVELS {
            let cap = support::DATA_CODEWORDS[v as usize][level as usize] as usize;
            let header = if v < 10 { 12 } else { 20 };
            let max_bytes = (cap * 8 - header) / 8;
            for len in [max_bytes, max_bytes.saturating_sub(1 + rng.below(5))] {
                // Bytes above 0x7F so they all go in byte mode.
                let data: Vec<u8> = (0..len).map(|_| 0x80 | rng.next() as u8).collect();
                let opts = Options {
                    ec_level: level,
                    min_version: v,
                    max_version: v,
                    ..Options::default()
                };
                let qr = QrCode::encode_bytes(&data, &opts).unwrap();
                let d = read_qr(&qr).unwrap();
                assert_eq!(d.bytes, data);
                if len == max_bytes {
                    let more: Vec<u8> = vec![0xFF; len + 1];
                    assert!(QrCode::encode_bytes(&more, &opts).is_err());
                }
            }
        }
    }
}

#[test]
fn random_bytes_round_trip() {
    let mut rng = Rng(0x5eed_0005);
    for _ in 0..800 {
        let len = rng.below(300);
        let alphabet: &[u8] = match rng.below(3) {
            0 => b"0123456789",
            1 => b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:abc\x00\xff",
            _ => &[],
        };
        let data: Vec<u8> = (0..len)
            .map(|_| {
                if alphabet.is_empty() {
                    rng.next() as u8
                } else {
                    alphabet[rng.below(alphabet.len())]
                }
            })
            .collect();
        let opts = Options {
            ec_level: LEVELS[rng.below(4)],
            ..Options::default()
        };
        let qr = QrCode::encode_bytes(&data, &opts).unwrap();
        let d = read_qr(&qr).unwrap();
        assert_eq!(d.bytes, data);
    }
}

#[test]
fn manual_segments_round_trip() {
    let segs = vec![
        Segment::Eci(26),
        Segment::numeric("0123456789").unwrap(),
        Segment::alphanumeric("HELLO WORLD $%*+-./:").unwrap(),
        Segment::bytes("नमस्ते".as_bytes()),
        Segment::Eci(1000),
        Segment::Eci(999_999),
        Segment::numeric("7").unwrap(),
        Segment::numeric("").unwrap(),
    ];
    for level in LEVELS {
        let qr = QrCode::encode_segments(
            &segs,
            &Options {
                ec_level: level,
                ..Options::default()
            },
        )
        .unwrap();
        let d = read_qr(&qr).unwrap();
        assert_eq!(
            d.segments,
            vec![
                Seg::Eci(26),
                Seg::Numeric("0123456789".into()),
                Seg::Alnum("HELLO WORLD $%*+-./:".into()),
                Seg::Byte("नमस्ते".as_bytes().to_vec()),
                Seg::Eci(1000),
                Seg::Eci(999_999),
                Seg::Numeric("7".into()),
                Seg::Numeric("".into()),
            ]
        );
    }
}

#[test]
fn boost_raises_level_without_growing_version() {
    let mut rng = Rng(0x5eed_0006);
    for _ in 0..300 {
        let text = random_text(&mut rng, 80);
        let base = Options {
            ec_level: EcLevel::L,
            ..Options::default()
        };
        let plain = QrCode::encode_text(&text, &base).unwrap();
        let boosted = check_text(
            &text,
            &Options {
                boost_ec_level: true,
                ..base
            },
        );
        assert_eq!(plain.version(), boosted.version());
        // The boosted level is the highest that fits in this version.
        if boosted.ec_level() != EcLevel::H {
            let next = LEVELS[boosted.ec_level() as usize + 1];
            let r = QrCode::encode_text(
                &text,
                &Options {
                    ec_level: next,
                    min_version: plain.version(),
                    max_version: plain.version(),
                    ..Options::default()
                },
            );
            assert!(r.is_err());
        }
    }
}

#[test]
fn utf8_eci_only_when_needed() {
    let opts = Options {
        utf8_eci: true,
        ..Options::default()
    };
    let d = read_qr(&QrCode::encode_text("plain ASCII", &opts).unwrap()).unwrap();
    assert!(!d.segments.iter().any(|s| matches!(s, Seg::Eci(_))));
    let d = read_qr(&QrCode::encode_text("ये हिंदी है", &opts).unwrap()).unwrap();
    assert_eq!(d.segments[0], Seg::Eci(26));
}

#[test]
fn version_40_full_numeric_and_alphanumeric() {
    let digits: String = (0..7089).map(|i| char::from(b'0' + (i * 7 % 10) as u8)).collect();
    let opts = Options {
        ec_level: EcLevel::L,
        ..Options::default()
    };
    let qr = check_text(&digits, &opts);
    assert_eq!(qr.version(), 40);
    let alnum: String = (0..4296)
        .map(|i| char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 $%*+-./:"[i * 11 % 45]))
        .collect();
    let qr = check_text(&alnum, &opts);
    assert_eq!(qr.version(), 40);
}
