//! Text: fonts, positioning and render modes.

mod common;

use common::*;
use tools_pdf::Document;
use tools_pdf_render::{render_page, Family, FontClass, RenderOptions};

/// Options with DejaVu Sans as the fallback for sans-serif fonts.
fn with_fallback() -> RenderOptions {
    let mut opts = RenderOptions::default();
    opts.fonts
        .fallbacks
        .set(FontClass::new(Family::Sans, false, false), font_data("dejavu-sans-subset.ttf"));
    opts
}

const HELVETICA: &str = "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >>";

/// A Type 3 font whose glyph `a` is a filled square one em wide, coloured
/// by the text state (`d0`), and whose glyph `b` is a red square (`d1`
/// ignores colour, so it takes the text colour too).
fn type3(doc: &mut Document) -> String {
    let sq = stream(doc, "<<>>", b"1000 0 d0 0 0 1000 1000 re f");
    let red = stream(doc, "<<>>", b"1000 0 0 0 1000 1000 d1 1 0 0 rg 0 0 1000 1000 re f");
    format!(
        "<< /Font << /T3 << /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0]
            /CharProcs << /sq {} /red {} >> /Encoding << /Type /Encoding /Differences [97 /sq /red] >>
            /FirstChar 97 /LastChar 98 /Widths [1000 1000] >> >> >>",
        r(sq),
        r(red)
    )
}

/// Columns (x at y = row) that hold non-white pixels.
fn inked_columns(img: &tools_pdf_render::RgbaImage, row: u32) -> Vec<u32> {
    (0..img.width).filter(|&x| at(img, x, row) != WHITE).collect()
}

#[test]
fn standard_font_with_fallback_program() {
    let doc = page(200.0, 60.0, HELVETICA, b"BT /F1 36 Tf 10 15 Td (AWAW) Tj ET");
    let img = render_page(&doc, 0, &with_fallback()).unwrap();
    save_png(&img, "text-fallback.png");
    let dark = dark_pixels(&img);
    assert!(dark > 300, "{dark} dark pixels");
    // Text stays in its line.
    for y in 0..10 {
        assert!(inked_columns(&img, y).is_empty());
    }
}

#[test]
fn standard_font_without_fallback_draws_nothing() {
    let doc = page(200.0, 60.0, HELVETICA, b"BT /F1 36 Tf 10 15 Td (AWAW) Tj ET 1 0 0 rg 0 0 5 5 re f");
    let img = draw(&doc);
    assert_eq!(dark_pixels(&img), 0);
    assert_eq!(at(&img, 2, 2), RED);
}

#[test]
fn render_modes() {
    let opts = with_fallback();
    let text = |mode: u8| format!("BT /F1 40 Tf {mode} Tr 1 w 10 10 Td (WW) Tj ET");
    let draw_mode = |mode: u8| render_page(&page(120.0, 60.0, HELVETICA, text(mode).as_bytes()), 0, &opts).unwrap();
    let fill = dark_pixels(&draw_mode(0));
    let stroke = dark_pixels(&draw_mode(1));
    let both = dark_pixels(&draw_mode(2));
    assert!(fill > 200);
    assert!(stroke > 50 && stroke < both, "{stroke} {both}");
    assert!(both >= fill);
    assert_eq!(dark_pixels(&draw_mode(3)), 0);

    // Clip mode: a red fill afterwards shows only inside the glyphs.
    let content = format!("{} 1 0 0 rg 0 0 120 60 re f", text(7));
    let img = render_page(&page(120.0, 60.0, HELVETICA, content.as_bytes()), 0, &opts).unwrap();
    let red = img.data.chunks_exact(4).filter(|p| p[0] > 200 && p[1] < 60).count();
    assert!(red > 200 && red < 120 * 60 / 2, "{red} red pixels");
    assert_eq!(dark_pixels(&img), 0);
}

#[test]
fn type3_glyphs_and_positioning() {
    let mut doc = Document::new();
    let res = type3(&mut doc);
    add_page(
        &mut doc,
        200.0,
        100.0,
        &res,
        b"0 0 1 rg BT /T3 10 Tf\n\
          10 10 Td (a) Tj\n\
          5 Tc 0 20 Td (aa) Tj 0 Tc\n\
          0 20 Td [(a) -500 (a)] TJ\n\
          50 Tz 0 20 Td (aa) Tj 100 Tz\n\
          10 TL T* 3 Ts (b) Tj\n\
          ET",
    );
    let img = draw(&doc);
    save_png(&img, "text-type3.png");
    // One square from x = 10 to 20 on the first line.
    assert_eq!(inked_columns(&img, 15), (10..20).collect::<Vec<_>>());
    assert_eq!(at(&img, 15, 15), BLUE);
    // Character spacing 5: squares at 10..20 and 25..35.
    assert_eq!(inked_columns(&img, 35), (10..20).chain(25..35).collect::<Vec<_>>());
    // A TJ adjustment of -500 moves the second glyph right by 5.
    assert_eq!(inked_columns(&img, 55), (10..20).chain(25..35).collect::<Vec<_>>());
    // Horizontal scaling 50%: squares 5 wide, advancing 5.
    assert_eq!(inked_columns(&img, 75), (10..20).collect::<Vec<_>>());
    // T* moved down 10 (line at y = 60) and the rise lifts the glyph by 3.
    // d1 ignores the glyph's own colour.
    assert_eq!(at(&img, 15, 63), BLUE);
    assert_eq!(at(&img, 15, 62), WHITE);
}

#[test]
fn quote_operators_and_word_spacing() {
    let mut doc = Document::new();
    let res = type3(&mut doc);
    // Word spacing only applies to code 32, which this font lacks; ' and "
    // move to the next line first.
    add_page(&mut doc, 100.0, 100.0, &res, b"BT /T3 10 Tf 12 TL 10 80 Td (a) ' 2 4 (aa) \" ET");
    let img = draw(&doc);
    // ' drew at y = 68, " at y = 56 with 4 units of character spacing.
    assert_eq!(inked_columns(&img, 72), (10..20).collect::<Vec<_>>());
    assert_eq!(inked_columns(&img, 60), (10..20).chain(24..34).collect::<Vec<_>>());
    assert!(inked_columns(&img, 85).is_empty());
}

#[test]
fn embedded_truetype_fixture() {
    let doc = Document::load(font_data("gen-truetype.pdf")).unwrap();
    let img = render_page(&doc, 0, &RenderOptions::default()).unwrap();
    save_png(&img, "gen-truetype.png");
    assert!(dark_pixels(&img) > 500);
}
