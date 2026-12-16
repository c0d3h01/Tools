//! Every font kind, built into PDFs here: glyph selection, text, widths and
//! outlines, with outlines checked against the program read directly by
//! `tools-font` (or the Type 1 reference dump).

mod common;

use common::*;
use tools_font::{Font, Outline};
use tools_pdf::{Document, Object};
use tools_pdf_font::{FontKind, GlyphSource, LoadOptions, PdfFont, ProgramKind, TextExtractor};

fn load(doc: &Document, r: tools_pdf::ObjRef) -> PdfFont {
    PdfFont::load(doc, &Object::Ref(r), &LoadOptions::default()).unwrap()
}

fn text_of(font: &PdfFont, bytes: &[u8]) -> String {
    font.glyphs(bytes).map(|g| g.text.into_owned()).collect()
}

fn outline(font: &PdfFont, bytes: &[u8]) -> Outline {
    let g = font.glyphs(bytes).next().unwrap();
    let mut o = Outline::new();
    assert!(font.outline(&g, &mut o).unwrap(), "{g:?}");
    o
}

/// A Type 0 font over DejaVu Sans with Identity-H codes (glyph ids).
fn dejavu_type0(doc: &mut Document, to_unicode: Option<&str>, vertical: bool) -> tools_pdf::ObjRef {
    let ttf = data("dejavu-sans-subset.ttf");
    let file = stream(doc, dict([]), &ttf);
    let desc = doc.add(Object::Dict(dict([
        ("Type", name("FontDescriptor")),
        ("FontName", name("ABCDEF+DejaVuSans")),
        ("Flags", Object::Int(32)),
        ("FontBBox", Object::numbers(&[-1021.0, -463.0, 1793.0, 1232.0])),
        ("ItalicAngle", Object::Int(0)),
        ("Ascent", Object::Int(928)),
        ("Descent", Object::Int(-236)),
        ("CapHeight", Object::Int(729)),
        ("StemV", Object::Int(80)),
        ("FontFile2", Object::Ref(file)),
    ])));
    let mut cid = dict([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("BaseFont", name("ABCDEF+DejaVuSans")),
        (
            "CIDSystemInfo",
            Object::Dict(dict([
                ("Registry", Object::string("Adobe")),
                ("Ordering", Object::string("Identity")),
                ("Supplement", Object::Int(0)),
            ])),
        ),
        ("FontDescriptor", Object::Ref(desc)),
        ("DW", Object::Int(600)),
        ("CIDToGIDMap", name("Identity")),
    ]);
    // Widths from the font's own advances for the glyphs used.
    let f = Font::parse(&ttf).unwrap();
    let upem = f.units_per_em() as f64;
    let mut w = Vec::new();
    for c in "Hello, world! ÀÉαβγ".chars() {
        let g = f.glyph_index(c).unwrap();
        w.push(Object::Int(g as i64));
        w.push(Object::Array(vec![Object::Real(
            (f.advance_width(g) as f64 * 1000.0 / upem).round(),
        )]));
    }
    cid.set("W", Object::Array(w));
    if vertical {
        cid.set("W2", Object::Array(vec![Object::Int(1), Object::numbers(&[-900.0, 300.0, 800.0])]));
    }
    let cid = doc.add(Object::Dict(cid));
    let mut t0 = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        (
            "BaseFont",
            name(if vertical {
                "ABCDEF+DejaVuSans-Identity-V"
            } else {
                "ABCDEF+DejaVuSans-Identity-H"
            }),
        ),
        ("Encoding", name(if vertical { "Identity-V" } else { "Identity-H" })),
        ("DescendantFonts", Object::Array(vec![Object::Ref(cid)])),
    ]);
    if let Some(tu) = to_unicode {
        let s = stream(doc, dict([]), tu.as_bytes());
        t0.set("ToUnicode", Object::Ref(s));
    }
    doc.add(Object::Dict(t0))
}

fn gids(s: &str) -> Vec<u8> {
    let ttf = data("dejavu-sans-subset.ttf");
    let f = Font::parse(&ttf).unwrap();
    s.chars().flat_map(|c| f.glyph_index(c).unwrap().to_be_bytes()).collect()
}

#[test]
fn type0_truetype_identity() {
    let mut doc = Document::new();
    let r = dejavu_type0(&mut doc, None, false);
    let font = load(&doc, r);
    assert_eq!(font.kind(), FontKind::CidType2);
    assert_eq!(font.program_kind(), ProgramKind::TrueType);
    assert_eq!(font.base_font(), "DejaVuSans");
    assert!(!font.is_vertical());
    // No ToUnicode: the text comes from the program's own cmap.
    assert_eq!(text_of(&font, &gids("Hello, world! ÀÉαβγ")), "Hello, world! ÀÉαβγ");
    let ttf = data("dejavu-sans-subset.ttf");
    let f = Font::parse(&ttf).unwrap();
    let upem = f.units_per_em() as f32;
    for c in "HeÀαβ".chars() {
        let g = f.glyph_index(c).unwrap();
        let glyph = font.glyphs(&g.to_be_bytes()).next().unwrap();
        assert_eq!(glyph.source, GlyphSource::Program(g));
        assert_eq!(glyph.cid, g as u32);
        assert!((glyph.width - (f.advance_width(g) as f64 / upem as f64)).abs() < 0.001, "{c}");
        let ours = outline(&font, &g.to_be_bytes());
        let theirs = f.glyph_outline(g).unwrap();
        assert!(same_outline(&ours, &theirs, 1.0 / upem, 1e-5), "{c}");
    }
    // A code not in /W takes /DW.
    let space = font.glyphs(&[0, 0]).next().unwrap();
    assert_eq!(space.width, 0.6);
    assert!(!space.is_space);
}

#[test]
fn to_unicode_ranges_arrays_and_chars() {
    let g = |c: char| u16::from_be_bytes(gids(&c.to_string())[..2].try_into().unwrap());
    let (h, e, l, o) = (g('H'), g('e'), g('l'), g('o'));
    let body = format!(
        "2 beginbfchar <{h:04X}> <0048> <{e:04X}> <D835DC9C> endbfchar\n\
         1 beginbfrange <{l:04X}> <{l:04X}> [<00660066>] endbfrange\n\
         1 beginbfrange <{o:04X}> <{o:04X}> <004F> endbfrange"
    );
    let mut doc = Document::new();
    let r = dejavu_type0(&mut doc, Some(&to_unicode(2, &body)), false);
    let font = load(&doc, r);
    // ToUnicode wins over the program; surrogate pairs and ligature
    // arrays decode; unmapped codes fall back to the program's cmap.
    assert_eq!(text_of(&font, &gids("Hello!")), "H\u{1D49C}ffffO!");
}

#[test]
fn vertical_writing() {
    let mut doc = Document::new();
    let r = dejavu_type0(&mut doc, None, true);
    let font = load(&doc, r);
    assert!(font.is_vertical());
    let gl: Vec<_> = font.glyphs(&[0, 1, 0, 2]).collect();
    let v1 = gl[0].vertical.unwrap();
    assert_eq!((v1.advance, v1.origin), (-0.9, (0.3, 0.8)));
    let v2 = gl[1].vertical.unwrap();
    assert_eq!(v2.advance, -1.0);
    assert_eq!(v2.origin.1, 0.88);
    assert!((v2.origin.0 - gl[1].width / 2.0).abs() < 1e-12);

    let content = format!(
        "BT /F1 10 Tf 200 250 Td <{}> Tj ET",
        gids("Hello").iter().map(|b| format!("{b:02X}")).collect::<String>()
    );
    page(&[r], dict([]), &content, &mut doc);
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].text, "Hello");
    assert_eq!(items[0].dir.as_str(), "ttb");
    assert!((items[0].height - 50.0).abs() < 1e-9, "{}", items[0].height);
}

#[test]
fn bare_cff_cid_keyed() {
    let otf = data("inter-subset-cid.otf");
    let cff = cff_of(&otf);
    let mut doc = Document::new();
    let file = stream(&mut doc, dict([("Subtype", name("CIDFontType0C"))]), &cff);
    let desc = doc.add(Object::Dict(dict([
        ("Type", name("FontDescriptor")),
        ("Flags", Object::Int(4)),
        ("FontFile3", Object::Ref(file)),
    ])));
    let cid = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType0")),
        ("BaseFont", name("Inter-Regular")),
        ("FontDescriptor", Object::Ref(desc)),
    ])));
    let r = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("BaseFont", name("Inter-Regular")),
        ("Encoding", name("Identity-H")),
        ("DescendantFonts", Object::Array(vec![Object::Ref(cid)])),
    ])));
    let font = load(&doc, r);
    assert_eq!(font.kind(), FontKind::CidType0);
    assert_eq!(font.program_kind(), ProgramKind::Cff);
    let f = Font::parse(&otf).unwrap();
    assert!(f.is_cid_keyed());
    let upem = f.units_per_em() as f32;
    // The fixture's CIDs: read them back through the font's cmap and the
    // charset (CID = glyph id in a subset made by renumbering).
    for c in "Hello0ÀÉ".chars() {
        let g = f.glyph_index(c).unwrap();
        let mut found = None;
        for cid in 0..2000u32 {
            let gl = font.glyphs(&(cid as u16).to_be_bytes()).next().unwrap();
            if gl.source == GlyphSource::Program(g) {
                found = Some(cid);
                break;
            }
        }
        let cid = found.unwrap_or_else(|| panic!("no CID draws glyph {g} ({c})"));
        let ours = outline(&font, &(cid as u16).to_be_bytes());
        let theirs = f.glyph_outline(g).unwrap();
        assert!(same_outline(&ours, &theirs, 1.0 / upem, 1e-5), "{c}");
    }
    // A CID the font lacks draws glyph 0.
    assert_eq!(font.glyphs(&[0xFF, 0xF0]).next().unwrap().source, GlyphSource::Program(0));
}

fn simple_font(
    doc: &mut Document,
    subtype: &str,
    base: &str,
    file_key: &str,
    file_subtype: Option<&str>,
    program: &[u8],
    encoding: Object,
) -> tools_pdf::ObjRef {
    let sd = match file_subtype {
        Some(s) => dict([("Subtype", name(s))]),
        None => dict([]),
    };
    let file = stream(doc, sd, program);
    let desc = doc.add(Object::Dict(dict([
        ("Type", name("FontDescriptor")),
        ("Flags", Object::Int(32)),
        (file_key, Object::Ref(file)),
    ])));
    let mut d = dict([
        ("Type", name("Font")),
        ("Subtype", name(subtype)),
        ("BaseFont", name(base)),
        ("FontDescriptor", Object::Ref(desc)),
    ]);
    if !encoding.is_null() {
        d.set("Encoding", encoding);
    }
    doc.add(Object::Dict(d))
}

#[test]
fn type1c_and_opentype_simple_fonts() {
    let otf = data("inter-subset.otf");
    let f = Font::parse(&otf).unwrap();
    let upem = f.units_per_em() as f32;
    let mut doc = Document::new();
    let cff = cff_of(&otf);
    let a = simple_font(
        &mut doc,
        "Type1",
        "ABCDEF+Inter-Regular",
        "FontFile3",
        Some("Type1C"),
        &cff,
        name("WinAnsiEncoding"),
    );
    let b = simple_font(
        &mut doc,
        "Type1",
        "Inter-Regular",
        "FontFile3",
        Some("OpenType"),
        &otf,
        name("WinAnsiEncoding"),
    );
    // Mislabelled: a CFF program under FontFile.
    let c = simple_font(&mut doc, "Type1", "Inter-Regular", "FontFile", None, &cff, name("WinAnsiEncoding"));
    for (r, kind) in [(a, ProgramKind::Cff), (b, ProgramKind::OpenTypeCff), (c, ProgramKind::Cff)] {
        let font = load(&doc, r);
        assert_eq!(font.program_kind(), kind);
        assert_eq!(text_of(&font, b"Hello, world! \xC0\xE9\x80"), "Hello, world! Àé€");
        for (code, ch) in [(b'H', 'H'), (0xE9, 'é'), (b'g', 'g')] {
            let g = f.glyph_index(ch).unwrap();
            let glyph = font.glyphs(&[code]).next().unwrap();
            assert_eq!(glyph.source, GlyphSource::Program(g), "{kind:?} {ch}");
            // No /Widths: the program's advance.
            assert!(
                (glyph.width - f.advance_width(g) as f64 / upem as f64).abs() < 1e-3,
                "{kind:?} {ch} {}",
                glyph.width
            );
            let ours = outline(&font, &[code]);
            let theirs = f.glyph_outline(g).unwrap();
            assert!(same_outline(&ours, &theirs, 1.0 / upem, 1e-5), "{kind:?} {ch}");
        }
    }
}

#[test]
fn truetype_simple_fonts() {
    let ttf = data("dejavu-sans-subset.ttf");
    let f = Font::parse(&ttf).unwrap();
    let mut doc = Document::new();
    let diffs = Object::Dict(dict([
        ("Type", name("Encoding")),
        ("BaseEncoding", name("WinAnsiEncoding")),
        (
            "Differences",
            Object::Array(vec![Object::Int(1), name("alpha"), name("uni03B2"), name("Aring")]),
        ),
    ]));
    let a = simple_font(&mut doc, "TrueType", "DejaVuSans", "FontFile2", None, &ttf, diffs);
    let font = load(&doc, a);
    assert_eq!(font.kind(), FontKind::TrueType);
    assert_eq!(text_of(&font, b"A\x01\x02\x03z\xE9"), "Aαβ\u{C5}zé");
    for (code, ch) in [(b'A', 'A'), (1, 'α'), (2, 'β'), (3, 'Å'), (0xE9, 'é')] {
        assert_eq!(
            font.glyphs(&[code]).next().unwrap().source,
            GlyphSource::Program(f.glyph_index(ch).unwrap()),
            "{ch}"
        );
    }
    // Symbolic, no encoding: codes are looked up directly (here through
    // the Unicode subtable).
    let b = simple_font(&mut doc, "TrueType", "DejaVuSans", "FontFile2", None, &ttf, Object::Null);
    let mut d = doc.get(b).unwrap().as_dict().unwrap().clone();
    let desc = doc.resolve_dict(d.get(b"FontDescriptor")).unwrap().clone();
    let mut desc2 = desc.clone();
    desc2.set("Flags", Object::Int(4));
    let dr = doc.add(Object::Dict(desc2));
    d.set("FontDescriptor", Object::Ref(dr));
    let b = doc.add(Object::Dict(d));
    let font = load(&doc, b);
    assert_eq!(
        font.glyphs(b"A").next().unwrap().source,
        GlyphSource::Program(f.glyph_index('A').unwrap())
    );
    assert_eq!(text_of(&font, b"Az"), "Az");
}

#[test]
fn embedded_type1_with_differences() {
    let pfb = data("charter-regular.pfb");
    let mut doc = Document::new();
    let enc = Object::Dict(dict([(
        "Differences",
        Object::Array(vec![Object::Int(65), name("eacute"), name("fi"), name("nosuchglyph")]),
    )]));
    let r = simple_font(&mut doc, "Type1", "CharterBT-Roman", "FontFile", None, &pfb, enc);
    let font = load(&doc, r);
    assert_eq!(font.program_kind(), ProgramKind::Type1);
    // Base encoding: the program's own (StandardEncoding here).
    assert_eq!(text_of(&font, b"ABCa'"), "\u{E9}\u{FB01}Ca\u{2019}");
    let t1 = tools_pdf_font::type1::Type1Font::parse(&pfb).unwrap();
    let g = font.glyphs(b"A").next().unwrap();
    assert_eq!(g.source, GlyphSource::Program(t1.glyph_index("eacute").unwrap() as u16));
    // No /Widths: the hsbw width.
    assert!((g.width - t1.advance(t1.glyph_index("eacute").unwrap()).unwrap() / 1000.0).abs() < 1e-9);
    // A name the program lacks: the program's own encoding decides, and a
    // code with no glyph at all draws .notdef.
    assert_eq!(
        font.glyphs(b"C").next().unwrap().source,
        GlyphSource::Program(t1.glyph_index("C").unwrap() as u16)
    );
    assert_eq!(
        font.glyphs(b"\x01").next().unwrap().source,
        GlyphSource::Program(t1.notdef() as u16)
    );
    // The outline is the reference dump's, in ems.
    let dump = String::from_utf8(data("charter-regular.dump.txt")).unwrap();
    let line = dump.lines().find(|l| l.starts_with("G fi ")).unwrap();
    let first_move = line
        .split(" | ")
        .nth(1)
        .unwrap()
        .split(" M ")
        .next()
        .unwrap()
        .trim_start_matches("M ")
        .to_string();
    let o = outline(&font, b"B");
    let tools_font::PathCommand::MoveTo(x, y) = o.commands[0] else {
        panic!()
    };
    let want: Vec<f32> = first_move.split(' ').take(2).map(|v| v.parse::<f32>().unwrap() / 1000.0).collect();
    assert!((x - want[0]).abs() < 0.001 && (y - want[1]).abs() < 0.001, "{x} {y} {want:?}");
}

#[test]
fn standard_fonts_without_programs() {
    let mut doc = Document::new();
    let mk = |doc: &mut Document, base: &str| {
        doc.add(Object::Dict(dict([
            ("Type", name("Font")),
            ("Subtype", name("Type1")),
            ("BaseFont", name(base)),
        ])))
    };
    let sym = mk(&mut doc, "Symbol");
    let zapf = mk(&mut doc, "ZapfDingbats");
    let arial = mk(&mut doc, "Arial,BoldItalic");
    let font = load(&doc, sym);
    assert_eq!(text_of(&font, b"abg\xA5"), "αβγ∞");
    assert_eq!(font.glyphs(b"a").next().unwrap().width, 0.631);
    assert_eq!(font.glyphs(b"a").next().unwrap().source, GlyphSource::Missing);
    let font = load(&doc, zapf);
    assert_eq!(text_of(&font, b"4n\x80"), "✔■❨");
    let font = load(&doc, arial);
    let class = font.class();
    assert!(class.bold && class.italic && class.css_family() == "sans-serif");
    assert_eq!(font.glyphs(b"W").next().unwrap().width, 0.944);
}

#[test]
fn fallback_programs() {
    let ttf = data("dejavu-sans-subset.ttf");
    let f = Font::parse(&ttf).unwrap();
    let mut opts = LoadOptions::default();
    opts.fallbacks.set(
        tools_pdf_font::FontClass::new(tools_pdf_font::Family::Sans, false, false),
        ttf.clone(),
    );
    let mut doc = Document::new();
    let r = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ])));
    let font = PdfFont::load(&doc, &Object::Ref(r), &opts).unwrap();
    assert!(font.uses_fallback() && !font.is_embedded());
    let g = font.glyphs(b"A").next().unwrap();
    let gid = f.glyph_index('A').unwrap();
    assert_eq!(g.source, GlyphSource::Fallback(gid));
    // The fallback glyph is stretched to Helvetica's width of A.
    let mut o = Outline::new();
    assert!(font.outline(&g, &mut o).unwrap());
    let theirs = f.glyph_outline(gid).unwrap();
    let upem = f.units_per_em() as f32;
    let sx = (0.667 / (f.advance_width(gid) as f64 / upem as f64)) as f32;
    let first = |o: &Outline| match o.commands[0] {
        tools_font::PathCommand::MoveTo(x, y) => (x, y),
        _ => panic!(),
    };
    let (x, y) = first(&o);
    let (tx, ty) = first(&theirs);
    assert!((x - tx / upem * sx).abs() < 1e-5 && (y - ty / upem).abs() < 1e-5);
}

#[test]
fn type3_fonts() {
    let mut doc = Document::new();
    let square = stream(&mut doc, dict([]), b"100 0 0 0 0 0 d1 0 0 100 100 re f");
    let tri = stream(&mut doc, dict([]), b"50 0 0 0 0 0 d1 0 0 m 50 100 l 0 100 l f");
    let r = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type3")),
        ("FontBBox", Object::numbers(&[0.0, 0.0, 100.0, 100.0])),
        ("FontMatrix", Object::numbers(&[0.01, 0.0, 0.0, 0.01, 0.0, 0.0])),
        (
            "CharProcs",
            Object::Dict(dict([("bullet", Object::Ref(square)), ("A", Object::Ref(tri))])),
        ),
        (
            "Encoding",
            Object::Dict(dict([
                ("Type", name("Encoding")),
                ("Differences", Object::Array(vec![Object::Int(65), name("A"), name("bullet")])),
            ])),
        ),
        ("FirstChar", Object::Int(65)),
        ("LastChar", Object::Int(66)),
        ("Widths", Object::numbers(&[50.0, 100.0])),
        ("Resources", Object::Dict(dict([]))),
    ])));
    let font = load(&doc, r);
    assert_eq!(font.kind(), FontKind::Type3);
    let gl: Vec<_> = font.glyphs(b"ABC").collect();
    assert_eq!(gl[0].text, "A");
    assert_eq!(gl[1].text, "\u{2022}");
    assert_eq!((gl[0].width, gl[1].width), (0.5, 1.0));
    assert_eq!(gl[2].source, GlyphSource::Missing);
    let t3 = font.type3_glyph(&gl[1]).unwrap();
    assert_eq!(t3.content, b"100 0 0 0 0 0 d1 0 0 100 100 re f");
    assert_eq!(t3.matrix, [0.01, 0.0, 0.0, 0.01, 0.0, 0.0]);
    assert!(t3.resources.is_some());
    assert!(!font.outline(&gl[1], &mut Outline::new()).unwrap());

    // Extraction: the item's size is the real em size (glyph space 1000
    // units through the font matrix, times the font size).
    page(&[r], dict([]), "BT /F1 2 Tf 10 20 Td (AB) Tj ET", &mut doc);
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    assert_eq!(items[0].text, "A\u{2022}");
    assert_eq!(items[0].transform, [20.0, 0.0, 0.0, 20.0, 10.0, 20.0]);
    assert!((items[0].width - 3.0).abs() < 1e-9, "{}", items[0].width);
}

#[test]
fn composite_with_embedded_cmap_and_usecmap() {
    let mut doc = Document::new();
    let parent = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Parent def\n\
        1 begincodespacerange <00> <7F> endcodespacerange\n\
        1 begincidrange <20> <7F> 100 endcidrange endcmap CMapName currentdict /CMap defineresource pop end end";
    let child = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Child def /Parent usecmap\n\
        1 begincodespacerange <8140> <9FFC> endcodespacerange\n\
        1 begincidchar <8140> 5 endcidchar endcmap CMapName currentdict /CMap defineresource pop end end";
    let mut opts = LoadOptions::default();
    let p = parent.to_string();
    opts.cmap_provider = Some(std::sync::Arc::new(move |n: &str| (n == "Parent").then(|| p.clone().into_bytes())));
    let cm = stream(
        &mut doc,
        dict([("Type", name("CMap")), ("CMapName", name("Child"))]),
        child.as_bytes(),
    );
    let cid = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType0")),
        ("BaseFont", name("Mincho")),
        ("W", Object::Array(vec![Object::Int(100), Object::Int(200), Object::Int(500)])),
    ])));
    let r = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("BaseFont", name("Mincho")),
        ("Encoding", Object::Ref(cm)),
        ("DescendantFonts", Object::Array(vec![Object::Ref(cid)])),
    ])));
    let font = PdfFont::load(&doc, &Object::Ref(r), &opts).unwrap();
    let gl: Vec<_> = font.glyphs(b"\x20\x81\x40\x21\xFF").collect();
    let cids: Vec<(u32, u8, u32)> = gl.iter().map(|g| (g.code, g.code_len, g.cid)).collect();
    assert_eq!(cids, vec![(0x20, 1, 100), (0x8140, 2, 5), (0x21, 1, 101), (0xFF, 1, 0)]);
    assert!(gl[0].is_space);
    assert_eq!((gl[0].width, gl[1].width), (0.5, 1.0));
    assert_eq!(font.class().family, tools_pdf_font::Family::Serif);
}
