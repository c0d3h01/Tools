//! Damaged fonts: truncated, corrupted and with absurd counts. Every call
//! must return (an error or a value) without panicking or hanging.

use tools_font::{collection_len, subset, CffOutput, Font, Hinting, SubsetOptions};

const FIXTURES: [&[u8]; 4] = [
    include_bytes!("data/caladea-regular.ttf"),
    include_bytes!("data/dejavu-sans-subset.ttf"),
    include_bytes!("data/inter-subset.otf"),
    include_bytes!("data/inter-subset-cid.otf"),
];

/// A small deterministic random number generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Calls every public reading API on the data, and subsets it. `glyph_step`
/// limits how many glyphs are drawn to keep the debug build fast.
fn exercise(data: &[u8], glyph_step: usize) {
    let _ = collection_len(data);
    let Ok(font) = Font::parse(data) else { return };
    let n = font.glyph_count();
    let _ = font.names();
    let _ = font.name(1);
    let _ = font.pdf_metrics();
    let _ = font.table_checksums();
    let _ = font.table_records();
    let info = font.layout_tables();
    for t in [&info.gsub, &info.gpos].into_iter().flatten() {
        let _ = t.features_for(tools_font::Tag::new(b"latn"), None);
    }
    let _ = font.map_text("Hello, AVATAR ÀÉ \u{1F600}");
    let _ = font.text_width("Wave", 12.0);
    if let Some(c) = font.cmap() {
        let _ = c.mappings();
        let _ = c.reverse_map();
    }
    for g in (0..n).step_by(glyph_step.max(1)).chain([n.saturating_sub(1), n, u16::MAX]) {
        let _ = font.glyph_outline(g);
        let _ = font.glyph_bbox(g);
        let _ = font.advance_width(g);
        let _ = font.left_side_bearing(g);
        let _ = font.cff_width(g);
        let _ = font.kerning(g, 1);
    }
    let glyphs: Vec<u16> = (1..n.min(12)).collect();
    for (keep, cff_output, desub, hinting) in [
        (true, CffOutput::CidKeyed, false, Hinting::Keep),
        (false, CffOutput::NameKeyed, true, Hinting::Drop),
    ] {
        let mut opts = SubsetOptions::new(&glyphs);
        opts.keep_glyph_ids = keep;
        opts.cff_output = cff_output;
        opts.desubroutinize = desub;
        opts.hinting = hinting;
        opts.keep_kern = true;
        if let Ok(s) = subset(&font, &opts) {
            // Whatever we write must read back.
            let sub = Font::parse(&s.font).expect("a subset of a damaged font does not parse");
            for g in 0..sub.glyph_count() {
                let _ = sub.glyph_outline(g);
            }
        }
    }
}

#[test]
fn undamaged_fixtures_exercise_cleanly() {
    for data in FIXTURES {
        exercise(data, 1);
    }
}

#[test]
fn truncated_fonts() {
    for data in FIXTURES {
        let step = (data.len() / 300).max(1);
        let mut len = 0;
        while len < data.len() {
            exercise(&data[..len], 16);
            len += step;
        }
        // Every length in the first kilobyte (headers and directory).
        for len in 0..data.len().min(1024) {
            let _ = Font::parse(&data[..len]);
        }
    }
}

#[test]
fn randomly_corrupted_fonts() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for data in FIXTURES {
        for _ in 0..150 {
            let mut d = data.to_vec();
            let edits = 1 + rng.below(8);
            for _ in 0..edits {
                let pos = rng.below(d.len());
                match rng.below(4) {
                    0 => d[pos] = rng.next() as u8,
                    1 => d[pos] ^= 1 << rng.below(8),
                    2 => d[pos] = 0xFF,
                    _ => d[pos] = 0,
                }
            }
            exercise(&d, 8);
        }
    }
}

/// Positions of a table in a single font.
fn table(data: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    let n = u16::from_be_bytes([data[4], data[5]]) as usize;
    (0..n).find_map(|i| {
        let r = 12 + 16 * i;
        let be32 = |o: usize| u32::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
        (&data[r..r + 4] == tag).then(|| (be32(r + 8), be32(r + 12)))
    })
}

#[test]
fn corrupted_tables() {
    // Random damage concentrated inside each table, where it reaches the
    // table parsers instead of the directory.
    let mut rng = Rng(42);
    let tags: [&[u8; 4]; 12] = [
        b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"loca", b"glyf", b"CFF ", b"kern", b"GSUB", b"GPOS", b"name",
    ];
    for data in FIXTURES {
        for tag in tags {
            let Some((off, len)) = table(data, tag) else {
                continue;
            };
            if len == 0 {
                continue;
            }
            for _ in 0..40 {
                let mut d = data.to_vec();
                for _ in 0..1 + rng.below(4) {
                    let pos = off + rng.below(len.min(4096));
                    d[pos] = rng.next() as u8;
                }
                exercise(&d, 8);
            }
        }
    }
}

#[test]
fn absurd_counts() {
    let set16 = |d: &mut Vec<u8>, o: usize, v: u16| d[o..o + 2].copy_from_slice(&v.to_be_bytes());
    for data in FIXTURES {
        // A huge table count.
        let mut d = data.to_vec();
        set16(&mut d, 4, 0xFFFF);
        exercise(&d, 8);
        // maxp claims every glyph id exists.
        let (maxp, _) = table(data, b"maxp").unwrap();
        let mut d = data.to_vec();
        set16(&mut d, maxp + 4, 0xFFFF);
        exercise(&d, 997);
        // hhea claims every glyph has a full metric.
        let (hhea, _) = table(data, b"hhea").unwrap();
        let mut d = data.to_vec();
        set16(&mut d, hhea + 34, 0xFFFF);
        exercise(&d, 8);
        // Table offsets and lengths far beyond the file.
        let n = u16::from_be_bytes([data[4], data[5]]) as usize;
        for i in 0..n {
            let mut d = data.to_vec();
            d[12 + 16 * i + 8..12 + 16 * i + 16].copy_from_slice(&[0xFF; 8]);
            exercise(&d, 8);
            let mut d = data.to_vec();
            d[12 + 16 * i + 12..12 + 16 * i + 16].copy_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
            exercise(&d, 8);
        }
    }
    // CFF INDEX counts of 0xFFFF at the start of the CFF table.
    let data = FIXTURES[2];
    let (cff, _) = table(data, b"CFF ").unwrap();
    let hdr = data[cff + 2] as usize;
    let mut d = data.to_vec();
    set16(&mut d, cff + hdr, 0xFFFF);
    exercise(&d, 8);
    // A collection that claims four billion fonts, and one whose only
    // offset points past the end.
    let mut ttc = b"ttcf\x00\x01\x00\x00\xFF\xFF\xFF\xFF".to_vec();
    ttc.extend_from_slice(&[0; 64]);
    assert!(collection_len(&ttc).is_err() || Font::parse(&ttc).is_err());
    let ttc = b"ttcf\x00\x01\x00\x00\x00\x00\x00\x01\x7F\xFF\xFF\xFF".to_vec();
    assert!(Font::parse(&ttc).is_err());
    // Not a font at all.
    for junk in [&b""[..], b"wOFF\x00\x01\x00\x00", b"%PDF-1.7", &[0u8; 64]] {
        assert!(Font::parse(junk).is_err());
    }
}

#[test]
fn errors_read_as_sentences() {
    let e = Font::parse(b"wOFF\x00\x01\x00\x00\x00\x00").unwrap_err();
    let text = e.to_string();
    assert!(text.chars().next().unwrap().is_uppercase(), "{text}");
    assert!(text.ends_with('.'), "{text}");
    let e: &dyn std::error::Error = &e;
    assert!(!e.to_string().is_empty());
}

/// A longer run of the random corruption test, for use before releases:
/// `cargo test -p tools-font --release --test malformed -- --ignored`.
#[test]
#[ignore]
fn long_random_corruption() {
    let mut rng = Rng(7);
    for round in 0..100_000 {
        let data = FIXTURES[round % FIXTURES.len()];
        let mut d = data.to_vec();
        for _ in 0..1 + rng.below(16) {
            let pos = rng.below(d.len());
            d[pos] = rng.next() as u8;
        }
        let cut = if rng.below(8) == 0 { rng.below(d.len()) } else { d.len() };
        exercise(&d[..cut], 4);
    }
}
