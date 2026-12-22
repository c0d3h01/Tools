//! Shaping tests on real fonts. `tests/data/shaping-expected.txt` holds the
//! glyphs, clusters and positions an independent shaping implementation
//! produced for each case; this crate must produce exactly the same.

mod common;

use common::{parse_options, parse_shaping_cases};
use tools_font::{script_direction, script_runs, Direction, Error, Font, ShapeOptions, ShapedGlyph, Tag};

fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn row(g: &ShapedGlyph) -> [i64; 6] {
    [
        i64::from(g.glyph),
        g.cluster as i64,
        i64::from(g.x_advance),
        i64::from(g.y_advance),
        i64::from(g.x_offset),
        i64::from(g.y_offset),
    ]
}

#[test]
fn matches_reference_results() {
    let cases = parse_shaping_cases(&String::from_utf8(data("shaping-expected.txt")).unwrap());
    assert!(cases.len() > 200);
    let fonts: Vec<(String, Vec<u8>)> = ["caladea-regular.ttf", "dejavu-sans-shaping.ttf", "noto-sans-devanagari.ttf"]
        .iter()
        .map(|n| (n.to_string(), data(n)))
        .collect();
    let mut failures = Vec::new();
    for case in &cases {
        let bytes = &fonts.iter().find(|(n, _)| *n == case.font).expect("known font").1;
        let font = Font::parse(bytes).unwrap();
        let opts = parse_options(&case.options);
        let got: Vec<[i64; 6]> = font.shape(&case.text, &opts.options()).unwrap().iter().map(row).collect();
        if got != case.expected {
            failures.push(format!(
                "{} {} {:?}\n  expected {:?}\n  got      {:?}",
                case.font, case.options, case.text, case.expected, got
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

fn glyphs(font: &Font, text: &str, opts: &ShapeOptions) -> Vec<u16> {
    font.shape(text, opts).unwrap().iter().map(|g| g.glyph).collect()
}

#[test]
fn named_cases() {
    let d = data("dejavu-sans-shaping.ttf");
    let dejavu = Font::parse(&d).unwrap();
    let none = ShapeOptions::default();
    // The ffi ligature, and turning ligatures off.
    let ffi = dejavu.shape("ffi", &none).unwrap();
    assert_eq!(ffi.len(), 1);
    assert_eq!(ffi[0].cluster, 0);
    let off = [(Tag::new(b"liga"), false)];
    assert_eq!(dejavu.shape("ffi", &ShapeOptions { features: &off, ..none }).unwrap().len(), 3);
    // Arabic comes out in visual order: the last letter first, with
    // clusters counting down.
    let salam = dejavu.shape("سلام", &none).unwrap();
    assert_eq!(salam.iter().map(|g| g.cluster).collect::<Vec<_>>(), vec![6, 2, 0]);
    // Lam-alef forms one glyph.
    assert_eq!(dejavu.shape("لا", &none).unwrap().len(), 1);

    let f = data("noto-sans-devanagari.ttf");
    let noto = Font::parse(&f).unwrap();
    // The short i matra is drawn before the consonant it follows. The font
    // has several i-matra glyphs and picks the one whose hook reaches over
    // the consonant: a wide one for ka, a narrower one for tta.
    let i_matra = noto.glyph_index('\u{093F}').unwrap();
    let ka = noto.glyph_index('क').unwrap();
    let ki = glyphs(&noto, "कि", &none);
    assert_eq!(ki.len(), 2);
    assert_eq!(ki[1], ka);
    assert_ne!(ki[0], i_matra);
    let tti = glyphs(&noto, "टि", &none);
    assert_eq!(tti[1], noto.glyph_index('ट').unwrap());
    assert!(![i_matra, ki[0]].contains(&tti[0]));
    // A broken cluster gets a dotted circle for the matra to go before.
    assert_eq!(
        glyphs(&noto, "\u{093F}", &none),
        vec![i_matra, noto.glyph_index('\u{25CC}').unwrap()]
    );
    // Reph: the ra and virama become one glyph after the consonant.
    let rka = noto.shape("र्क", &none).unwrap();
    assert_eq!(rka.len(), 2);
    assert_eq!(rka[0].glyph, ka);
    assert_eq!(rka[1].x_advance, 0);
}

#[test]
fn runs_and_directions() {
    let runs = script_runs("Hello, мир! مرحبا (123) नमस्ते");
    let tags: Vec<String> = runs.iter().map(|(_, t)| t.as_string()).collect();
    assert_eq!(tags, vec!["latn", "cyrl", "arab", "deva"]);
    let mut end = 0;
    for (r, _) in &runs {
        assert_eq!(r.start, end);
        end = r.end;
    }
    assert_eq!(end, "Hello, мир! مرحبا (123) नमस्ते".len());
    assert!(script_runs("").is_empty());
    assert_eq!(script_runs("123 ...")[0].1, Tag::new(b"DFLT"));
    assert_eq!(script_direction(Tag::new(b"arab")), Direction::Rtl);
    assert_eq!(script_direction(Tag::new(b"Hebr")), Direction::Rtl);
    assert_eq!(script_direction(Tag::new(b"deva")), Direction::Ltr);
}

#[test]
fn fonts_without_layout_tables() {
    // The renumbered subset has no GSUB or GPOS but a kern table, which is
    // applied instead.
    let d = data("dejavu-sans-subset.ttf");
    let font = Font::parse(&d).unwrap();
    let shaped = font.shape("AV", &ShapeOptions::default()).unwrap();
    let a = font.glyph_index('A').unwrap();
    let v = font.glyph_index('V').unwrap();
    assert_eq!(shaped.iter().map(|g| g.glyph).collect::<Vec<_>>(), vec![a, v]);
    let kern = i32::from(font.kerning(a, v));
    assert_ne!(kern, 0);
    assert_eq!(
        shaped[0].x_advance + shaped[1].x_advance,
        i32::from(font.advance_width(a)) + i32::from(font.advance_width(v)) + kern
    );
    // CFF fonts shape the same way.
    for name in ["inter-subset.otf", "inter-subset-cid.otf"] {
        let d = data(name);
        let font = Font::parse(&d).unwrap();
        let shaped = font.shape("Hello", &ShapeOptions::default()).unwrap();
        assert_eq!(shaped.len(), 5);
        assert_eq!(shaped[0].glyph, font.glyph_index('H').unwrap());
    }
    // Text in a script the font does not cover maps to glyph 0.
    let shaped = font.shape("अ", &ShapeOptions::default()).unwrap();
    assert_eq!(shaped[0].glyph, 0);
}

#[test]
fn empty_and_oversized_text() {
    let d = data("caladea-regular.ttf");
    let font = Font::parse(&d).unwrap();
    assert!(font.shape("", &ShapeOptions::default()).unwrap().is_empty());
    let huge = "a".repeat(16 * 1024 * 1024 + 1);
    assert!(matches!(font.shape(&huge, &ShapeOptions::default()), Err(Error::Limit(_))));
}

/// A small random number generator for the stress tests.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_text_never_fails() {
    let pools: [&[(u32, u32)]; 3] = [
        &[
            (0x20, 0x7e),
            (0xa0, 0x17f),
            (0x300, 0x36f),
            (0x200b, 0x200f),
            (0xfe00, 0xfe0f),
            (0x1f1e6, 0x1f1ff),
        ],
        &[
            (0x600, 0x6ff),
            (0x750, 0x77f),
            (0x200c, 0x200d),
            (0x20, 0x40),
            (0x34f, 0x34f),
            (0x700, 0x74f),
        ],
        &[
            (0x900, 0x97f),
            (0xa8e0, 0xa8ff),
            (0x1cd0, 0x1cff),
            (0x200c, 0x200d),
            (0x25cc, 0x25cc),
            (0x980, 0x9ff),
        ],
    ];
    let fonts: Vec<Vec<u8>> = [
        "caladea-regular.ttf",
        "dejavu-sans-shaping.ttf",
        "noto-sans-devanagari.ttf",
        "inter-subset.otf",
    ]
    .iter()
    .map(|n| data(n))
    .collect();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let tags = [
        None,
        Some(Tag::new(b"latn")),
        Some(Tag::new(b"arab")),
        Some(Tag::new(b"deva")),
        Some(Tag::new(b"dev2")),
        Some(Tag::new(b"syrc")),
    ];
    for round in 0..600 {
        let pool = pools[round % 3];
        let len = 1 + rng.below(40);
        let text: String = (0..len)
            .filter_map(|_| {
                let (a, b) = pool[rng.below(pool.len())];
                char::from_u32(a + rng.below((b - a + 1) as usize) as u32)
            })
            .collect();
        let font = Font::parse(&fonts[rng.below(fonts.len())]).unwrap();
        let direction = [None, Some(Direction::Ltr), Some(Direction::Rtl)][rng.below(3)];
        let opts = ShapeOptions {
            script: tags[rng.below(tags.len())],
            direction,
            ..ShapeOptions::default()
        };
        let shaped = font.shape(&text, &opts).unwrap();
        for g in &shaped {
            assert!(g.cluster < text.len(), "{text:?}");
            assert!(text.is_char_boundary(g.cluster));
        }
    }
}
