//! Fonts that are not embedded: which fallback classes a page needs, before
//! and after drawing it.

mod common;

use common::*;
use tools_pdf::{Document, Object};
use tools_pdf_render::{fallbacks_needed, Error, Family, FontClass, RenderOptions, Renderer};

/// A standard font that is not embedded.
fn std_font(name: &str) -> String {
    format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} >>")
}

fn class(family: Family, bold: bool, italic: bool) -> FontClass {
    FontClass::new(family, bold, italic)
}

/// A page that shows text in a non-embedded standard font in every place
/// text can be: on the page, in a form inside a form, in a Type 3 glyph, in
/// a tiling pattern, in a soft mask and in an annotation appearance. It also
/// has text that needs no fallback: invisible (mode 3), hidden by optional
/// content, and in a font that is listed but never chosen.
fn mixed_doc() -> Document {
    let mut doc = Document::new();
    let inner = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Form /BBox [0 0 200 200] /Resources << /Font << /TB {} >> >> >>",
            std_font("Times-Bold")
        ),
        b"BT /TB 10 Tf 20 90 Td (deep) Tj ET",
    );
    let outer = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Form /BBox [0 0 200 200] /Resources << /XObject << /In {} >> >> >>",
            r(inner)
        ),
        b"/In Do",
    );
    let glyph = stream(&mut doc, "<<>>", b"1000 0 d0 BT /S 800 Tf (a) Tj ET");
    let t3 = format!(
        "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0]
            /CharProcs << /a {} >> /Encoding << /Type /Encoding /Differences [97 /a] >>
            /FirstChar 97 /LastChar 97 /Widths [1000] /Resources << /Font << /S {} >> >> >>",
        r(glyph),
        std_font("Symbol")
    );
    let tile = stream(
        &mut doc,
        &format!(
            "<< /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 50 50] /XStep 50 /YStep 50
                /Resources << /Font << /Z {} >> >> >>",
            std_font("ZapfDingbats")
        ),
        b"BT /Z 20 Tf 5 5 Td (a) Tj ET",
    );
    let mask = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Form /BBox [0 0 200 200] /Group << /S /Transparency /CS /DeviceGray >>
                /Resources << /Font << /CBO {} >> >> >>",
            std_font("Courier-BoldOblique")
        ),
        b"1 g BT /CBO 10 Tf 5 5 Td (m) Tj ET",
    );
    let ap = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Form /BBox [0 0 50 20] /Resources << /Font << /C {} >> >> >>",
            std_font("Courier")
        ),
        b"BT /C 10 Tf 2 2 Td (note) Tj ET",
    );
    let ocg = doc.add(obj("<< /Type /OCG /Name (Off) >>"));
    let res = format!(
        "<< /Font << /H {h} /HB {hb} /TI {ti} /TR {tr} /T3 {t3} >>
            /XObject << /Out {outer} >>
            /Pattern << /P {tile} >>
            /ExtGState << /M << /SMask << /S /Luminosity /G {mask} >> >> >>
            /Properties << /Off {ocg} >> >>",
        h = std_font("Helvetica"),
        hb = std_font("Helvetica-Bold"),
        ti = std_font("Times-Italic"),
        tr = std_font("Times-Roman"),
        outer = r(outer),
        tile = r(tile),
        mask = r(mask),
        ocg = r(ocg),
    );
    let i = add_page(
        &mut doc,
        200.0,
        200.0,
        &res,
        b"BT /H 12 Tf 10 10 Td (Hello) Tj (again) Tj ET\n\
          q BT /HB 12 Tf 3 Tr 10 30 Td (invisible) Tj ET Q\n\
          /OC /Off BDC BT /TI 12 Tf 10 50 Td (hidden) Tj ET EMC\n\
          /Out Do\n\
          BT /T3 12 Tf 10 70 Td (a) Tj ET\n\
          q /Pattern cs /P scn 100 0 50 50 re f Q\n\
          q /M gs 0 0 1 rg 0 150 50 50 re f Q",
    );
    let annots = obj(&format!(
        "[<< /Type /Annot /Subtype /FreeText /Rect [100 100 150 120] /AP << /N {} >> >>]",
        r(ap)
    ));
    let pr = doc.page_ref(i).unwrap();
    let mut page = doc.get(pr).unwrap().clone();
    if let Object::Dict(d) = &mut page {
        d.set("Annots", annots);
    }
    doc.set(pr, page);
    let cat = doc.catalog_ref().unwrap();
    let mut catalog = doc.get(cat).unwrap().clone();
    if let Object::Dict(d) = &mut catalog {
        d.set("OCProperties", obj(&format!("<< /OCGs [{0}] /D << /OFF [{0}] >> >>", r(ocg))));
    }
    doc.set(cat, catalog);
    doc
}

/// What `mixed_doc` needs, sorted.
fn mixed_needs(annotations: bool) -> Vec<FontClass> {
    let mut v = vec![
        class(Family::Serif, true, false),
        class(Family::Sans, false, false),
        class(Family::Mono, true, true),
        class(Family::Symbol, false, false),
        class(Family::Dingbats, false, false),
    ];
    if annotations {
        v.insert(2, class(Family::Mono, false, false));
    }
    v
}

/// Options with DejaVu Sans as the fallback for one class.
fn with_fallback(c: FontClass, program: Vec<u8>) -> RenderOptions {
    let mut opts = RenderOptions::default();
    opts.fonts.fallbacks.set(c, program);
    opts
}

fn dropped(warnings: &[String]) -> Vec<&String> {
    warnings
        .iter()
        .filter(|w| w.contains("was not drawn because the font isn't embedded"))
        .collect()
}

const HELVETICA_WARNING: &str =
    "Text in the font Helvetica was not drawn because the font isn't embedded and no fallback was given for sans-serif regular.";

#[test]
fn render_reports_missing_fallbacks_everywhere_text_occurs() {
    let doc = mixed_doc();
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), mixed_needs(true), "{:?}", r.warnings());
    // One warning per font, though Helvetica shows two strings.
    let w = r.warnings().to_vec();
    assert_eq!(w.iter().filter(|s| *s == HELVETICA_WARNING).count(), 1, "{w:?}");
    assert_eq!(dropped(&w).len(), 6, "{w:?}");
    assert!(w.iter().any(|s| s
        == "Text in the font Courier-BoldOblique was not drawn because the font isn't embedded and no fallback was given for monospace bold italic."));
    assert!(!w
        .iter()
        .any(|s| s.contains("Helvetica-Bold") || s.contains("Times-Italic") || s.contains("Times-Roman")));

    // Drawing again repeats nothing.
    r.render(0).unwrap();
    assert_eq!(r.warnings(), &w[..]);
    assert_eq!(r.missing_fallbacks(), mixed_needs(true));
}

#[test]
fn render_report_skips_annotations_when_they_are_off() {
    let doc = mixed_doc();
    let opts = RenderOptions {
        annotations: false,
        ..RenderOptions::default()
    };
    let mut r = Renderer::new(&doc, opts);
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), mixed_needs(false));
}

#[test]
fn take_missing_fallbacks_clears_only_the_report() {
    let doc = mixed_doc();
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(0).unwrap();
    let w = r.take_warnings();
    assert_eq!(dropped(&w).len(), 6);
    assert_eq!(r.missing_fallbacks(), mixed_needs(true));
    assert_eq!(r.take_missing_fallbacks(), mixed_needs(true));
    assert!(r.missing_fallbacks().is_empty());
    // The next page (here the same one) reports again.
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), mixed_needs(true));
    assert_eq!(dropped(r.warnings()).len(), 6);
}

#[test]
fn a_fallback_removes_the_entry_and_the_warning() {
    let helvetica = format!("<< /Font << /F1 {} >> >>", std_font("Helvetica"));
    let doc = page(200.0, 60.0, &helvetica, b"BT /F1 36 Tf 10 15 Td (AWAW) Tj ET");
    let (img, w) = draw_warn(&doc, RenderOptions::default());
    assert_eq!(dark_pixels(&img), 0);
    assert_eq!(w, [HELVETICA_WARNING]);

    let sans = class(Family::Sans, false, false);
    let mut r = Renderer::new(&doc, with_fallback(sans, font_data("dejavu-sans-subset.ttf")));
    let img = r.render(0).unwrap();
    assert!(dark_pixels(&img) > 300);
    assert!(r.missing_fallbacks().is_empty());
    assert!(r.warnings().is_empty(), "{:?}", r.warnings());

    // Any fallback that stands in counts: the sans-serif program covers
    // every class of the mixed page.
    let doc = mixed_doc();
    let mut r = Renderer::new(&doc, with_fallback(sans, font_data("dejavu-sans-subset.ttf")));
    r.render(0).unwrap();
    assert!(r.missing_fallbacks().is_empty());
    assert!(dropped(r.warnings()).is_empty(), "{:?}", r.warnings());
}

#[test]
fn an_unreadable_fallback_is_reported() {
    let helvetica = format!("<< /Font << /F1 {} >> >>", std_font("Helvetica"));
    let doc = page(200.0, 60.0, &helvetica, b"BT /F1 36 Tf 10 15 Td (AWAW) Tj ET");
    let sans = class(Family::Sans, false, false);
    let mut r = Renderer::new(&doc, with_fallback(sans, vec![0; 64]));
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), [sans]);
    assert_eq!(
        dropped(r.warnings()),
        ["Text in the font Helvetica was not drawn because the font isn't embedded and its fallback font could not be read."]
    );
}

#[test]
fn invisible_text_needs_no_fallback_but_clipping_text_does() {
    let res = format!("<< /Font << /F1 {} /F2 {} >> >>", std_font("Helvetica"), std_font("Times-Roman"));
    let doc = page(
        100.0,
        60.0,
        &res,
        b"BT /F1 12 Tf 3 Tr 5 5 Td (scan text) Tj ET BT /F2 12 Tf 7 Tr 5 25 Td (clip) Tj ET",
    );
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), [class(Family::Serif, false, false)]);
    // An empty string shows nothing.
    let doc = page(100.0, 60.0, &res, b"BT /F1 12 Tf 5 5 Td () Tj ET");
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(0).unwrap();
    assert!(r.missing_fallbacks().is_empty());
}

// ------------------------------------------------------------------ scan

#[test]
fn scan_finds_fonts_everywhere_text_occurs() {
    let doc = mixed_doc();
    let opts = RenderOptions::default();
    assert_eq!(fallbacks_needed(&doc, None, &opts).unwrap(), mixed_needs(true));
    assert_eq!(fallbacks_needed(&doc, Some(&[0]), &opts).unwrap(), mixed_needs(true));
    let off = RenderOptions {
        annotations: false,
        ..RenderOptions::default()
    };
    assert_eq!(fallbacks_needed(&doc, None, &off).unwrap(), mixed_needs(false));
    // The renderer's method uses its options.
    assert_eq!(Renderer::new(&doc, off).fallbacks_needed(None).unwrap(), mixed_needs(false));
}

#[test]
fn scan_ignores_the_fallbacks_given() {
    let doc = mixed_doc();
    let sans = class(Family::Sans, false, false);
    let mut r = Renderer::new(&doc, with_fallback(sans, font_data("dejavu-sans-subset.ttf")));
    assert_eq!(r.fallbacks_needed(None).unwrap(), mixed_needs(true));
    r.render(0).unwrap();
    assert!(r.missing_fallbacks().is_empty());
}

#[test]
fn scan_reads_only_the_pages_asked_for() {
    let mut doc = page(
        50.0,
        50.0,
        &format!("<< /Font << /F {} >> >>", std_font("Helvetica")),
        b"BT /F 9 Tf (a) Tj ET",
    );
    add_page(
        &mut doc,
        50.0,
        50.0,
        &format!("<< /Font << /F {} >> >>", std_font("Courier-Oblique")),
        b"BT /F 9 Tf (a) Tj ET",
    );
    add_page(&mut doc, 50.0, 50.0, "<<>>", b"0 0 10 10 re f");
    let opts = RenderOptions::default();
    let sans = class(Family::Sans, false, false);
    let mono = class(Family::Mono, false, true);
    assert_eq!(fallbacks_needed(&doc, None, &opts).unwrap(), [sans, mono]);
    assert_eq!(fallbacks_needed(&doc, Some(&[1]), &opts).unwrap(), [mono]);
    assert_eq!(fallbacks_needed(&doc, Some(&[2, 0]), &opts).unwrap(), [sans]);
    assert!(fallbacks_needed(&doc, Some(&[]), &opts).unwrap().is_empty());
    assert!(fallbacks_needed(&doc, Some(&[3]), &opts).is_err());
}

#[test]
fn scan_follows_the_text_state() {
    let res = format!(
        "<< /Font << /H {} /T {} /C {} >> /ExtGState << /G << /Font [{} 10] >> >> >>",
        std_font("Helvetica"),
        std_font("Times-Roman"),
        std_font("Courier"),
        std_font("Symbol"),
    );
    let needs = |content: &[u8]| fallbacks_needed(&page(50.0, 50.0, &res, content), None, &RenderOptions::default()).unwrap();
    // Chosen but not shown, or chosen then restored away.
    assert!(needs(b"BT /H 9 Tf ET").is_empty());
    assert!(needs(b"q BT /H 9 Tf ET Q BT (a) Tj ET").is_empty());
    // Text state outlives BT/ET.
    assert_eq!(needs(b"BT /T 9 Tf ET BT (a) Tj ET"), [class(Family::Serif, false, false)]);
    // An empty string or an empty TJ shows nothing.
    assert!(needs(b"BT /H 9 Tf () Tj [() 50] TJ ET").is_empty());
    assert_eq!(needs(b"BT /H 9 Tf [() 50 (a)] TJ ET"), [class(Family::Sans, false, false)]);
    // ' and " show strings too.
    assert_eq!(needs(b"BT /C 9 Tf (a) ' ET"), [class(Family::Mono, false, false)]);
    assert_eq!(needs(b"BT /C 9 Tf 1 2 (a) \" ET"), [class(Family::Mono, false, false)]);
    // Invisible text needs nothing; clipping text does.
    assert!(needs(b"BT /H 9 Tf 3 Tr (a) Tj ET").is_empty());
    assert_eq!(needs(b"BT /H 9 Tf 7 Tr (a) Tj ET"), [class(Family::Sans, false, false)]);
    // A font set by gs.
    assert_eq!(needs(b"/G gs BT (a) Tj ET"), [class(Family::Symbol, false, false)]);
    // A font that is missing from the resources.
    assert!(needs(b"BT /Nope 9 Tf (a) Tj ET").is_empty());
}

#[test]
fn scan_passes_the_font_into_forms_and_survives_loops() {
    let mut doc = Document::new();
    // A form that shows text in the caller's font and draws itself.
    let me = doc.add(Object::Null);
    let looping = Object::Stream(tools_pdf::Stream::new(
        dict(&format!(
            "<< /Subtype /Form /BBox [0 0 50 50] /Resources << /XObject << /Me {} >> >> >>",
            r(me)
        )),
        b"BT (a) Tj ET /Me Do".to_vec(),
    ));
    doc.set(me, looping);
    let res = format!("<< /Font << /T {} >> /XObject << /Me {} >> >>", std_font("Times-BoldItalic"), r(me));
    add_page(&mut doc, 50.0, 50.0, &res, b"BT /T 9 Tf ET /Me Do");
    let serif = class(Family::Serif, true, true);
    assert_eq!(fallbacks_needed(&doc, None, &RenderOptions::default()).unwrap(), [serif]);
    // The renderer agrees.
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(0).unwrap();
    assert_eq!(r.missing_fallbacks(), [serif]);
}

#[test]
fn scan_skips_hidden_forms_and_invisible_type3_text() {
    let mut doc = mixed_doc();
    // The same page, with everything after the Helvetica line invisible or
    // hidden.
    let pr = doc.page_ref(0).unwrap();
    let page_dict = doc.get(pr).unwrap().as_dict().unwrap().clone();
    let res = doc.resolve_dict(page_dict.get(b"Resources")).unwrap().clone();
    let i = doc
        .add_page_with(
            tools_pdf::Rect::new(0.0, 0.0, 200.0, 200.0),
            res,
            Some(b"/OC /Off BDC /Out Do EMC 3 Tr BT /T3 12 Tf (a) Tj ET"),
        )
        .unwrap();
    assert!(fallbacks_needed(&doc, Some(&[i]), &RenderOptions::default()).unwrap().is_empty());
    let mut r = Renderer::new(&doc, RenderOptions::default());
    r.render(i).unwrap();
    assert!(r.missing_fallbacks().is_empty(), "{:?}", r.warnings());
}

#[test]
fn scan_stops_at_the_operation_limit() {
    let res = format!("<< /Font << /H {} >> >>", std_font("Helvetica"));
    let content = "0 0 1 1 re f ".repeat(100);
    let doc = page(50.0, 50.0, &res, content.as_bytes());
    let opts = RenderOptions {
        max_operations: 50,
        ..RenderOptions::default()
    };
    assert!(matches!(fallbacks_needed(&doc, None, &opts), Err(Error::TooComplex { limit: 50 })));
    assert!(fallbacks_needed(&doc, None, &RenderOptions::default()).unwrap().is_empty());
}

#[test]
fn scan_agrees_with_rendering_on_fixtures() {
    for path in [
        "pdf/tests/data/classic.pdf",
        "pdf/tests/data/form.pdf",
        "pdf/tests/data/hybrid.pdf",
        "pdf-font/tests/data/gen-standard.pdf",
        "pdf-font/tests/data/gen-truetype.pdf",
        "pdf-font/tests/data/gen-type1.pdf",
        "pdf-font/tests/data/gen-cjk.pdf",
        "pdf-font/tests/data/site-form.pdf",
        "pdf-font/tests/data/site-sample.pdf",
    ] {
        let data = std::fs::read(format!("{}/../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let doc = Document::load(data).unwrap();
        let mut r = Renderer::new(&doc, RenderOptions::default());
        let scanned = r.fallbacks_needed(None).unwrap();
        for i in 0..doc.page_count().unwrap() {
            r.render(i).unwrap();
        }
        println!("{path}: {scanned:?}");
        assert_eq!(r.missing_fallbacks(), &scanned[..], "{path}");
    }
}
