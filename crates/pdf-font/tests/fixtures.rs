//! Text from PDFs written by other software, checked against the text a
//! separate PDF reader extracted (`tests/data/*.txt`, see the README there).

use std::path::PathBuf;

use tools_pdf::Document;
use tools_pdf_font::{FontKind, PdfFont, ProgramKind, TextExtractor};

fn data(name: &str) -> Vec<u8> {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "data", name].iter().collect();
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn all_text(doc: &Document) -> String {
    let mut ex = TextExtractor::new(doc);
    let mut out = String::new();
    for i in 0..doc.page_count().unwrap() {
        out.push_str(&ex.plain_text(i).unwrap());
    }
    out
}

/// Words, sorted: reading order is the caller's business, the words must
/// match.
fn words(s: &str) -> Vec<String> {
    let mut w: Vec<String> = s.split_whitespace().map(str::to_string).collect();
    w.sort();
    w
}

fn check_against_reference(pdf: &str) -> String {
    let doc = Document::load(data(pdf)).unwrap();
    let ours = all_text(&doc);
    let reference = String::from_utf8(data(&pdf.replace(".pdf", ".txt"))).unwrap();
    assert_eq!(words(&ours), words(&reference), "{pdf}:\n{ours}");
    ours
}

#[test]
fn site_sample() {
    let text = check_against_reference("site-sample.pdf");
    assert!(text.starts_with("Quarterly Field Report\n"), "{text}");
    assert!(text.contains("- The pilot program reached twelve regional offices in the first quarter.\n"));
}

#[test]
fn site_form() {
    check_against_reference("site-form.pdf");
}

#[test]
fn site_sample_runs_match_the_page() {
    let doc = Document::load(data("site-sample.pdf")).unwrap();
    let mut ex = TextExtractor::new(&doc);
    let page = ex.page_text(0).unwrap();
    assert_eq!((page.width, page.height), (595.28, 841.89));
    let title = &page.runs[0];
    assert_eq!(title.text, "Quarterly Field Report");
    assert!(title.bold && title.font == "sans-serif", "{title:?}");
    assert!(title.y > 0.0 && title.y < 120.0, "{title:?}");
    // Every run lies on the page.
    for r in &page.runs {
        assert!(
            r.x >= 0.0 && r.x + r.w <= page.width + 1.0 && r.y > 0.0 && r.y < page.height,
            "{r:?}"
        );
        assert!(r.size > 4.0 && r.size < 40.0, "{r:?}");
    }
}

#[test]
fn embedded_type1() {
    let text = check_against_reference("gen-type1.pdf");
    assert_eq!(text, "Charter: Résumé, naïve café.\nQuick brown fox, 1234567890!\n");
    let doc = Document::load(data("gen-type1.pdf")).unwrap();
    let info = doc.page_info(0).unwrap();
    let fonts = doc
        .resolve_dict(doc.resolve_dict(info.resources.as_ref()).unwrap().get(b"Font"))
        .unwrap();
    let mut seen = false;
    for (_, f) in fonts.iter() {
        let font = PdfFont::load(&doc, f, &Default::default()).unwrap();
        if font.base_font() == "CharterBT-Roman" {
            seen = true;
            assert_eq!(font.program_kind(), ProgramKind::Type1);
            let mut glyphs = font.glyphs("é".as_bytes()).collect::<Vec<_>>();
            // UTF-8 bytes are two codes in this single-byte font: use the
            // WinAnsi code.
            glyphs.clear();
            glyphs.extend(font.glyphs(&[0xE9]));
            assert_eq!(glyphs[0].text, "é");
            let mut o = tools_font::Outline::new();
            assert!(font.outline(&glyphs[0], &mut o).unwrap());
            // Two contours from the base letter and one from the accent.
            let contours = o
                .commands
                .iter()
                .filter(|c| matches!(c, tools_font::PathCommand::MoveTo(..)))
                .count();
            assert_eq!(contours, 3);
        }
    }
    assert!(seen);
}

#[test]
fn embedded_truetype_subset() {
    let text = check_against_reference("gen-truetype.pdf");
    assert!(text.contains("TrueType: Ångström, ΑΒΓ αβγ.\n"), "{text}");
    assert!(text.contains("Rotated line\n"), "{text}");
    let doc = Document::load(data("gen-truetype.pdf")).unwrap();
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    let rotated = items.iter().find(|i| i.text == "Rotated line").unwrap();
    let [a, b, c, d, e, f] = rotated.transform;
    assert!((a - 0.0).abs() < 1e-9 && (b - 12.0).abs() < 1e-9 && (c + 12.0).abs() < 1e-9 && d.abs() < 1e-9);
    assert_eq!((e, f), (200.0, 150.0));
}

#[test]
fn standard_fonts() {
    let text = check_against_reference("gen-standard.pdf");
    let doc = Document::load(data("gen-standard.pdf")).unwrap();
    assert_eq!(
        text,
        "Helvetica plain text\nHelvetica bold text\nTimes italic text\nCourier fixed text\n"
    );
    let items = TextExtractor::new(&doc).items(0).unwrap().items;
    let styles: Vec<(&str, bool, bool)> = items.iter().map(|i| (i.family.as_str(), i.bold, i.italic)).collect();
    assert_eq!(
        &styles[..4],
        &[
            ("sans-serif", false, false),
            ("sans-serif", true, false),
            ("serif", false, true),
            ("monospace", false, false)
        ]
    );
    // Helvetica's built-in widths: "Helvetica plain text" at 12 points.
    assert!((items[0].width - 100.704).abs() < 1e-6, "{}", items[0].width);
}

#[test]
fn predefined_cjk_cmap_without_the_cmap_file() {
    let doc = Document::load(data("gen-cjk.pdf")).unwrap();
    assert_eq!(all_text(&doc), "日本語のテキスト\nABC 123\n");
    let info = doc.page_info(0).unwrap();
    let fonts = doc
        .resolve_dict(doc.resolve_dict(info.resources.as_ref()).unwrap().get(b"Font"))
        .unwrap();
    let cjk = fonts
        .iter()
        .map(|(_, f)| PdfFont::load(&doc, f, &Default::default()).unwrap())
        .find(|f| f.kind() == FontKind::CidType0)
        .unwrap();
    assert_eq!(cjk.base_font(), "HeiseiMin-W3");
    assert!(!cjk.is_embedded());
}

/// Development check over a directory of PDFs, each with the text a
/// separate reader extracted next to it (`name.txt`): reports how many words
/// differ. Run with `TOOLS_PDF_DIR=dir cargo test --test fixtures -- --ignored`.
#[test]
#[ignore]
fn directory_matches_reference_text() {
    let Ok(dir) = std::env::var("TOOLS_PDF_DIR") else { return };
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for p in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "pdf")) {
        let Ok(reference) = std::fs::read_to_string(p.with_extension("txt")) else {
            continue;
        };
        let Ok(doc) = Document::load(std::fs::read(p).unwrap()) else {
            println!("{}: does not load", p.display());
            continue;
        };
        let ours = words(&all_text(&doc));
        let theirs = words(&reference);
        let missing: Vec<_> = theirs.iter().filter(|w| !ours.contains(w)).take(10).collect();
        let extra: Vec<_> = ours.iter().filter(|w| !theirs.contains(w)).take(10).collect();
        println!(
            "{}: {} words, reference {}; missing {missing:?}; extra {extra:?}",
            p.display(),
            ours.len(),
            theirs.len()
        );
    }
}
