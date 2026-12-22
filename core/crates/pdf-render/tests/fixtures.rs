//! End-to-end: real files from the repository's fixtures, drawn whole and
//! compared by hash. The hashes were recorded after looking at the images
//! (written to the temp directory under `pdf-render/`).

mod common;

use common::*;
use tools_pdf::Document;
use tools_pdf_render::{Family, FontClass, RenderOptions, Renderer};

/// DejaVu Sans standing in for every sans-serif standard font.
fn sans_fallback() -> RenderOptions {
    let mut opts = RenderOptions::default();
    let ttf = font_data("dejavu-sans-subset.ttf");
    for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
        opts.fonts.fallbacks.set(FontClass::new(Family::Sans, bold, italic), ttf.clone());
    }
    opts
}

fn fixture(path: &str) -> Document {
    let data = std::fs::read(format!("{}/../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Document::load(data).unwrap()
}

fn hex(b: [u8; 16]) -> String {
    b.iter().map(|v| format!("{v:02x}")).collect()
}

/// Draws every page at 72 dpi and returns one hash per page.
fn hashes(path: &str, opts: RenderOptions) -> Vec<String> {
    let doc = fixture(path);
    let mut r = Renderer::new(&doc, opts);
    let n = doc.page_count().unwrap();
    (0..n)
        .map(|i| {
            let img = r.render(i).unwrap();
            let name = format!("{}-{i}.png", path.rsplit('/').next().unwrap().trim_end_matches(".pdf"));
            save_png(&img, &name);
            hex(tools_pdf::hash128(&img.data))
        })
        .collect()
}

#[test]
fn fixture_pages_draw_without_errors() {
    for path in [
        "pdf/tests/data/classic.pdf",
        "pdf/tests/data/filters.pdf",
        "pdf/tests/data/form.pdf",
        "pdf/tests/data/hybrid.pdf",
        "pdf-font/tests/data/gen-standard.pdf",
        "pdf-font/tests/data/gen-cjk.pdf",
        "pdf-font/tests/data/site-form.pdf",
    ] {
        let h = hashes(path, RenderOptions::default());
        println!("{path}: {h:?}");
        assert!(!h.is_empty());
    }
}

#[test]
fn site_sample_matches_recorded_hash() {
    // Page 1: title, body text and a gradient picture; pages 2 to 4: text.
    let h = hashes("pdf-font/tests/data/site-sample.pdf", sans_fallback());
    assert_eq!(
        h,
        [
            "24ffd578b3f95ce0939b3f4f28d82fbd",
            "43d56da9ae9b1865d503cc8b2869383c",
            "a73b0cbb69493fdb958d037c420e37a0",
            "4bfcd2e57d29619488bf9e820f15d483"
        ]
    );
}

#[test]
fn truetype_sample_matches_recorded_hash() {
    // Latin and Greek text, and one line turned by 90 degrees.
    let h = hashes("pdf-font/tests/data/gen-truetype.pdf", RenderOptions::default().dpi(144.0));
    assert_eq!(h, ["fc459393f9403856fdce5979e9318117"]);
}

#[test]
fn type1_sample_matches_recorded_hash() {
    // Two lines in an embedded Type 1 font, accents built from seac.
    let h = hashes("pdf-font/tests/data/gen-type1.pdf", RenderOptions::default());
    assert_eq!(h, ["61d7def031379f04d19849ddbbca0488"]);
}
