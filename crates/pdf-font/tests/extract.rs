//! Text extraction: text state, items, forms, marked content and display
//! space, on PDFs built here.

mod common;

use common::*;
use tools_pdf::{Document, Object, Rect};
use tools_pdf_font::{ExtractOptions, TextExtractor};

fn helvetica(doc: &mut Document) -> tools_pdf::ObjRef {
    doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ])))
}

fn one_page(content: &str) -> Document {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    page(&[f], dict([]), content, &mut doc);
    doc
}

fn texts(doc: &Document) -> Vec<String> {
    TextExtractor::new(doc)
        .items(0)
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.text)
        .collect()
}

#[test]
fn spaces_from_positions_and_kerning() {
    // Word gaps made by TJ offsets, by Td moves and by word spacing; small
    // kerning does not split words.
    let doc = one_page(
        "BT /F1 10 Tf 10 200 Td [(Hel) 30 (lo) -300 (world)] TJ ET \
         BT /F1 10 Tf 10 180 Td (two) Tj 20 0 Td (words) Tj ET \
         BT /F1 10 Tf 10 160 Td 5 Tw (a b) Tj ET",
    );
    let mut ex = TextExtractor::new(&doc);
    assert_eq!(ex.plain_text(0).unwrap(), "Hello world\ntwo words\na b\n");
}

#[test]
fn lines_columns_and_rise() {
    let doc = one_page(
        "BT /F1 10 Tf 12 TL 10 200 Td (first line) Tj T* (second) Tj ET \
         BT /F1 10 Tf 10 100 Td (left) Tj 200 0 Td (far right) Tj ET \
         BT /F1 10 Tf 10 50 Td (x) Tj 3 Ts (2) Tj 0 Ts ( = y) Tj ET",
    );
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    let t: Vec<(&str, bool)> = items.iter().map(|i| (i.text.as_str(), i.has_eol)).collect();
    assert_eq!(
        t,
        vec![
            ("first line", true),
            ("second", true),
            ("left", false),
            ("far right", true),
            ("x2 = y", false)
        ]
    );
    assert_eq!(items[1].transform, [10.0, 0.0, 0.0, 10.0, 10.0, 188.0]);
}

#[test]
fn horizontal_scaling_and_char_spacing_move_glyphs() {
    let doc = one_page("BT /F1 10 Tf 10 200 Td 50 Tz 2 Tc (ab) Tj ET");
    let it = &TextExtractor::new(&doc).items(0).unwrap().items[0];
    // a 556, b 556 at 10 points, plus 2 of spacing each, all at 50%.
    assert!((it.width - (5.56 + 2.0) * 2.0 * 0.5).abs() < 1e-9, "{}", it.width);
    assert_eq!(it.transform, [5.0, 0.0, 0.0, 10.0, 10.0, 200.0]);
}

#[test]
fn invisible_text_is_extracted() {
    let doc = one_page("BT 3 Tr /F1 10 Tf 10 200 Td (hidden OCR text) Tj ET");
    assert_eq!(texts(&doc), vec!["hidden OCR text"]);
}

#[test]
fn actual_text_replaces_glyphs() {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    let props = dict([(
        "Properties",
        Object::Dict(dict([("P0", Object::Dict(dict([("ActualText", Object::string("fi"))])))])),
    )]);
    page(
        &[f],
        props,
        "BT /F1 10 Tf 10 200 Td (Pro) Tj /Span <</ActualText (\\376\\377\\0\\352)>> BDC (e^) Tj EMC (t) Tj ET \
         BT /F1 10 Tf 10 180 Td /Span /P0 BDC (\\223) Tj EMC (ne) Tj ET \
         BT /F1 10 Tf 10 160 Td /Span <</ActualText ()>> BDC (dropped) Tj EMC ET",
        &mut doc,
    );
    assert_eq!(texts(&doc), vec!["Proêt", "fine"]);
}

#[test]
fn forms_nest_with_their_matrix_and_resources() {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    let inner = stream(
        &mut doc,
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Form")),
            ("BBox", Object::numbers(&[0.0, 0.0, 100.0, 100.0])),
            ("Matrix", Object::numbers(&[2.0, 0.0, 0.0, 2.0, 0.0, 0.0])),
        ]),
        b"BT /F1 5 Tf 1 2 Td (inner) Tj ET",
    );
    let fonts = Object::Dict(dict([("F1", Object::Ref(f))]));
    let outer = stream(
        &mut doc,
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Form")),
            ("BBox", Object::numbers(&[0.0, 0.0, 100.0, 100.0])),
            (
                "Resources",
                Object::Dict(dict([
                    ("Font", fonts),
                    ("XObject", Object::Dict(dict([("In", Object::Ref(inner))]))),
                ])),
            ),
        ]),
        b"BT /F1 8 Tf 0 0 Td (outer) Tj ET q 1 0 0 1 10 10 cm /In Do Q",
    );
    let xo = dict([("XObject", Object::Dict(dict([("Out", Object::Ref(outer))])))]);
    page(&[], xo, "q 1 0 0 1 100 50 cm /Out Do Q", &mut doc);
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    assert_eq!(items[0].text, "outer");
    assert_eq!(items[0].transform, [8.0, 0.0, 0.0, 8.0, 100.0, 50.0]);
    assert_eq!(items[1].text, "inner");
    assert_eq!(items[1].transform, [10.0, 0.0, 0.0, 10.0, 112.0, 64.0]);
}

#[test]
fn looping_forms_stop() {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    // Form A draws itself and B; B draws A.
    let a = doc.add(Object::Null);
    let b = doc.add(Object::Null);
    let res = |me: &str, r| Object::Dict(dict([("XObject", Object::Dict(dict([(me, Object::Ref(r))])))]));
    let form = |res: Object, body: &[u8]| {
        Object::Stream(tools_pdf::Stream::new(
            dict([
                ("Type", name("XObject")),
                ("Subtype", name("Form")),
                ("BBox", Object::numbers(&[0.0, 0.0, 9.0, 9.0])),
                ("Resources", res),
            ]),
            body.to_vec(),
        ))
    };
    let mut a_res = dict([]);
    a_res.set("XObject", Object::Dict(dict([("A", Object::Ref(a)), ("B", Object::Ref(b))])));
    a_res.set("Font", Object::Dict(dict([("F1", Object::Ref(f))])));
    doc.set(a, form(Object::Dict(a_res), b"BT /F1 10 Tf 0 0 Td (a) Tj ET /A Do /B Do"));
    doc.set(b, form(res("A", a), b"/A Do"));
    let xo = dict([("XObject", Object::Dict(dict([("A", Object::Ref(a))])))]);
    page(&[f], xo, "/A Do /A Do", &mut doc);
    let content = TextExtractor::new(&doc).items(0).unwrap();
    // Once per call from the page: inside A, both A and B (which draws A)
    // are skipped as loops.
    assert_eq!(content.items.iter().map(|i| i.text.as_str()).collect::<String>(), "aa");

    // A small form budget stops early with a warning.
    let opts = ExtractOptions {
        max_forms: 1,
        ..ExtractOptions::default()
    };
    let content = TextExtractor::with_options(&doc, opts).items(0).unwrap();
    assert_eq!(content.items.len(), 1);
    assert!(!content.warnings.is_empty());
}

#[test]
fn glyph_budget() {
    let doc = one_page("BT /F1 10 Tf 10 200 Td (abcdefgh) Tj ET");
    let opts = ExtractOptions {
        max_glyphs: 3,
        ..ExtractOptions::default()
    };
    let content = TextExtractor::with_options(&doc, opts).items(0).unwrap();
    assert_eq!(content.items[0].text, "abc");
    assert_eq!(content.warnings.len(), 1);
}

#[test]
fn fonts_from_graphics_state() {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    let gs = dict([(
        "ExtGState",
        Object::Dict(dict([(
            "G",
            Object::Dict(dict([("Font", Object::Array(vec![Object::Ref(f), Object::Int(9)]))])),
        )])),
    )]);
    page(&[], gs, "BT /G gs 10 200 Td (via gs) Tj ET", &mut doc);
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    assert_eq!(items[0].text, "via gs");
    assert_eq!(items[0].transform[0], 9.0);
}

#[test]
fn rotated_pages_in_display_space() {
    let mut doc = Document::new();
    let f = helvetica(&mut doc);
    let mut res = dict([]);
    res.set("Font", Object::Dict(dict([("F1", Object::Ref(f))])));
    doc.add_page_with(
        Rect::new(0.0, 0.0, 400.0, 300.0),
        res,
        Some(b"BT /F1 10 Tf 0 1 -1 0 290 20 Tm (Up the page) Tj ET"),
    )
    .unwrap();
    doc.set_rotation(0, 90).unwrap();
    let page = TextExtractor::new(&doc).page_text(0).unwrap();
    assert_eq!((page.width, page.height), (300.0, 400.0));
    let r = &page.runs[0];
    assert_eq!(r.text, "Up the page");
    // Turned upright: the page's left edge is now its top, so the run
    // starts 20 points from the left with its baseline 290 points down.
    assert!((r.x - 20.0).abs() < 1e-9 && (r.y - 290.0).abs() < 1e-9, "{r:?}");
    assert_eq!(r.size, 10.0);
}

#[test]
fn right_to_left_items_are_in_logical_order() {
    // A ToUnicode map gives Hebrew letters to three codes drawn left to
    // right (visual order).
    let mut doc = Document::new();
    let tu = to_unicode(1, "3 beginbfchar <61> <05E9> <62> <05DC> <63> <05D5> endbfchar");
    let tu = stream(&mut doc, dict([]), tu.as_bytes());
    let f = doc.add(Object::Dict(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("ToUnicode", Object::Ref(tu)),
    ])));
    page(&[f], dict([]), "BT /F1 10 Tf 10 200 Td (cba) Tj ET", &mut doc);
    let it = &TextExtractor::new(&doc).items(0).unwrap().items[0];
    assert_eq!(it.dir.as_str(), "rtl");
    assert_eq!(it.text, "שלו");
}

#[test]
fn broken_content_and_missing_fonts() {
    // Unknown font names, string operands of the wrong type, unbalanced Q
    // and ET: nothing panics, text in a known font still comes out.
    let doc = one_page("Q Q ET BT /F9 10 Tf (lost) Tj /F1 (x) Tf /F1 10 Tf 10 200 Td 5 Tj [1 2] TJ (kept) Tj ET EMC EMC");
    assert_eq!(texts(&doc), vec!["kept"]);
}

#[test]
fn text_under_a_singular_matrix_is_not_placed() {
    // Drawn at zero size: nothing visible, nothing extracted.
    let doc =
        one_page("q 0 0 0 0 0 0 cm BT /F1 10 Tf (gone) Tj ET Q BT /F1 10 Tf 0 0 0 0 5 5 Tm (gone) Tj ET BT /F1 10 Tf 1 1 Td (here) Tj ET");
    assert_eq!(texts(&doc), vec!["here"]);
}
