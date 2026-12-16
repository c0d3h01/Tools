//! Fonts that are not embedded: which fallback classes a page needs, before
//! and after drawing it.

mod common;

use common::*;
use tools_pdf::{Document, Object};
use tools_pdf_render::{Family, FontClass, RenderOptions, Renderer};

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
