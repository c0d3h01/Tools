//! Damaged input: every call returns, nothing panics, work stays bounded.

mod common;

use common::*;
use tools_font::Outline;
use tools_pdf::{Document, Object};
use tools_pdf_font::type1::Type1Font;
use tools_pdf_font::{CMap, LoadOptions, PdfFont, TextExtractor};

/// Rounds per input: `TOOLS_FUZZ_ROUNDS` times `n` (default 1), for longer
/// runs by hand.
fn rounds(n: usize) -> usize {
    n * std::env::var("TOOLS_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

/// Flips, overwrites or cuts bytes.
fn corrupt(rng: &mut Rng, data: &[u8]) -> Vec<u8> {
    let mut d = data.to_vec();
    match rng.below(4) {
        0 => d.truncate(rng.below(d.len())),
        1 => {
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(d.len());
                d[i] ^= 1 << rng.below(8);
            }
        }
        2 => {
            let at = rng.below(d.len());
            let n = rng.below(64).min(d.len() - at);
            for b in &mut d[at..at + n] {
                *b = rng.next() as u8;
            }
        }
        _ => {
            let at = rng.below(d.len());
            let n = rng.below(256).min(d.len() - at);
            d.drain(at..at + n);
        }
    }
    d
}

/// Decodes and draws every one- and two-byte code.
fn exercise(font: &PdfFont) {
    let mut codes: Vec<u8> = (0..=255).collect();
    codes.extend([0x00, 0x01, 0xFF, 0xFF, 0x81, 0x40]);
    for g in font.glyphs(&codes) {
        let mut o = Outline::new();
        let _ = font.outline(&g, &mut o);
        let _ = font.type3_glyph(&g);
    }
}

fn exercise_doc(doc: &Document) {
    let Ok(n) = doc.page_count() else { return };
    let mut ex = TextExtractor::new(doc);
    for i in 0..n.min(4) {
        let _ = ex.items(i);
        let _ = ex.page_text(i);
        let _ = ex.plain_text(i);
        let Ok(info) = doc.page_info(i) else { continue };
        let Some(fonts) = doc
            .resolve_dict(info.resources.as_ref())
            .and_then(|r| doc.resolve_dict(r.get(b"Font")))
        else {
            continue;
        };
        for (_, f) in fonts.iter() {
            if let Ok(font) = PdfFont::load(doc, f, &LoadOptions::default()) {
                exercise(&font);
            }
        }
    }
}

#[test]
fn corrupted_pdfs() {
    let mut rng = Rng(0x5EED_1234_ABCD_0001);
    for name in [
        "gen-type1.pdf",
        "gen-truetype.pdf",
        "gen-cjk.pdf",
        "gen-standard.pdf",
        "site-sample.pdf",
        "site-form.pdf",
    ] {
        let pdf = data(name);
        for _ in 0..rounds(40) {
            if let Ok(doc) = Document::load(corrupt(&mut rng, &pdf)) {
                exercise_doc(&doc);
            }
        }
    }
}

/// Builds a one-page document whose font has the given program.
fn with_program(subtype: &str, key: &str, file_subtype: Option<&str>, program: &[u8], type0: bool) -> Document {
    let mut doc = Document::new();
    let sd = match file_subtype {
        Some(s) => dict([("Subtype", name(s))]),
        None => dict([]),
    };
    let file = stream(&mut doc, sd, program);
    let desc = doc.add(Object::Dict(dict([
        ("Type", name("FontDescriptor")),
        ("Flags", Object::Int(4)),
        (key, Object::Ref(file)),
    ])));
    let font = if type0 {
        let cid = doc.add(Object::Dict(dict([
            ("Type", name("Font")),
            ("Subtype", name(subtype)),
            ("FontDescriptor", Object::Ref(desc)),
        ])));
        doc.add(Object::Dict(dict([
            ("Type", name("Font")),
            ("Subtype", name("Type0")),
            ("Encoding", name("Identity-H")),
            ("DescendantFonts", Object::Array(vec![Object::Ref(cid)])),
        ])))
    } else {
        doc.add(Object::Dict(dict([
            ("Type", name("Font")),
            ("Subtype", name(subtype)),
            ("FontDescriptor", Object::Ref(desc)),
        ])))
    };
    page(
        &[font],
        dict([]),
        "BT /F1 10 Tf 10 10 Td (ABC\\000\\001xyz) Tj <00410042> Tj ET",
        &mut doc,
    );
    doc
}

/// Font subtype, descriptor key, file subtype, program, Type 0 or not.
type Case<'a> = (&'a str, &'a str, Option<&'a str>, Vec<u8>, bool);

#[test]
fn corrupted_font_programs() {
    let mut rng = Rng(0x0BAD_F00D_0000_0002);
    let otf = data("inter-subset.otf");
    let cid_otf = data("inter-subset-cid.otf");
    let cases: Vec<Case> = vec![
        ("Type1", "FontFile", None, data("charter-regular.pfb"), false),
        ("Type1", "FontFile3", Some("Type1C"), cff_of(&otf), false),
        ("CIDFontType0", "FontFile3", Some("CIDFontType0C"), cff_of(&cid_otf), true),
        ("Type1", "FontFile3", Some("OpenType"), cid_otf.clone(), false),
        ("TrueType", "FontFile2", None, data("dejavu-sans-subset.ttf"), false),
        ("CIDFontType2", "FontFile2", None, data("dejavu-sans-subset.ttf"), true),
    ];
    for (subtype, key, fs, program, type0) in &cases {
        for _ in 0..rounds(30) {
            let bad = corrupt(&mut rng, program);
            let doc = with_program(subtype, key, *fs, &bad, *type0);
            exercise_doc(&doc);
        }
    }
}

#[test]
fn type1_programs_cut_anywhere() {
    let pfb = data("charter-regular.pfb");
    let mut rng = Rng(7);
    for _ in 0..rounds(60) {
        let cut = rng.below(pfb.len());
        if let Ok(f) = Type1Font::parse(&pfb[..cut]) {
            for i in 0..f.glyph_count() {
                let _ = f.outline(i, &mut Outline::new());
            }
        }
    }
}

#[test]
fn cmaps_from_noise() {
    let mut rng = Rng(99);
    let base = to_unicode(
        2,
        "2 beginbfrange <0000> <FFFF> <0041> <0100> <01FF> [<0041> <0042>] endbfrange 1 beginbfchar <0001> <D800> endbfchar",
    );
    let provider = |n: &str| (n == "Self").then(|| b"/Self usecmap 1 begincidrange <00> <FF> 0 endcidrange".to_vec());
    for _ in 0..rounds(300) {
        let bad = corrupt(&mut rng, base.as_bytes());
        if let Ok(c) = CMap::parse(&bad, &provider) {
            let bytes: Vec<u8> = (0..64).map(|_| rng.next() as u8).collect();
            let mut pos = 0;
            while pos < bytes.len() {
                let (code, len) = c.next_code(&bytes, pos);
                assert!(len > 0);
                let _ = (c.cid(code, len), c.unicode(code, len));
                pos += len;
            }
        }
    }
    // A CMap that uses itself.
    let c = CMap::parse(b"/Self usecmap 1 begincidrange <00> <FF> 7 endcidrange", &provider).unwrap();
    assert_eq!(c.cid(3, 1), Some(10));
}

#[test]
fn huge_width_ranges_and_cid_maps() {
    let mut doc = Document::new();
    let w = Object::Array(vec![
        Object::Int(0),
        Object::Real(4_294_967_295.0),
        Object::Int(500),
        Object::Int(-5),
        Object::Int(3),
        Object::Int(1),
    ]);
    let cmap = "1 begincodespacerange <00000000> <FFFFFFFF> endcodespacerange 1 begincidrange <00000000> <FFFFFFFF> 0 endcidrange";
    let cm = stream(&mut doc, dict([]), cmap.as_bytes());
    let cid = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("W", w),
    ])));
    let r = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("Encoding", Object::Ref(cm)),
        ("DescendantFonts", Object::Array(vec![Object::Ref(cid)])),
    ])));
    let font = PdfFont::load(&doc, &Object::Ref(r), &LoadOptions::default()).unwrap();
    let g: Vec<_> = font.glyphs(&[0xFF, 0xFF, 0xFF, 0xFE, 1]).collect();
    assert_eq!(g[0].cid, 0xFFFF_FFFE);
    assert_eq!(g[0].width, 0.5);
    assert_eq!(g.len(), 2);
}

#[test]
fn nested_type0_and_odd_dictionaries() {
    let mut doc = Document::new();
    let inner = doc.add(Object::Dict(dict([("Type", name("Font")), ("Subtype", name("Type0"))])));
    let outer = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("DescendantFonts", Object::Array(vec![Object::Ref(inner)])),
    ])));
    assert!(PdfFont::load(&doc, &Object::Ref(outer), &LoadOptions::default()).is_err());
    assert!(PdfFont::load(&doc, &Object::Int(3), &LoadOptions::default()).is_err());
    // Everything optional missing or of the wrong type.
    let odd = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("TrueType")),
        ("Widths", Object::Int(5)),
        ("FirstChar", Object::Real(-1e300)),
        ("Encoding", Object::Array(vec![])),
        ("FontDescriptor", Object::Int(1)),
        ("ToUnicode", name("Identity-H")),
    ])));
    let font = PdfFont::load(&doc, &Object::Ref(odd), &LoadOptions::default()).unwrap();
    exercise(&font);
    // A Type 3 font whose glyph uses the font itself: loading and decoding
    // do not run glyph procedures, so nothing recurses.
    let me = doc.add(Object::Null);
    let proc_ = stream(&mut doc, dict([]), b"0 0 d0 BT /Me 1 Tf (a) Tj ET");
    doc.set(
        me,
        Object::Dict(dict([
            ("Type", name("Font")),
            ("Subtype", name("Type3")),
            ("FontMatrix", Object::numbers(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0])),
            ("CharProcs", Object::Dict(dict([("a", Object::Ref(proc_))]))),
            (
                "Encoding",
                Object::Dict(dict([("Differences", Object::Array(vec![Object::Int(97), name("a")]))])),
            ),
            (
                "Resources",
                Object::Dict(dict([("Font", Object::Dict(dict([("Me", Object::Ref(me))])))])),
            ),
        ])),
    );
    let font = PdfFont::load(&doc, &Object::Ref(me), &LoadOptions::default()).unwrap();
    exercise(&font);
    page(&[me], dict([]), "BT /F1 10 Tf (aaa) Tj ET", &mut doc);
    assert_eq!(TextExtractor::new(&doc).plain_text(0).unwrap(), "aaa\n");
}
