//! Tests with real language files. They are ignored by default because the
//! files are not in the repository (each is several megabytes). To run
//! them, put `eng.traineddata.gz` (or `eng.traineddata`), and any other
//! languages, from the `@tesseract.js-data/<lang>` packages (`4.0.0_best_int`)
//! in a folder and run:
//!
//! ```text
//! TOOLS_OCR_TESSDATA=/path/to/folder cargo test -p tools-ocr --release --test real_model -- --ignored --nocapture
//! ```

mod common;

use std::path::PathBuf;
use std::time::Instant;

use common::{paragraph, Column, Page};
use tools_ocr::{recognize, ImageRef, Model, Options};

fn folder() -> PathBuf {
    match std::env::var_os("TOOLS_OCR_TESSDATA") {
        Some(dir) => PathBuf::from(dir),
        None => panic!("set TOOLS_OCR_TESSDATA to a folder holding eng.traineddata.gz (see the top of this file)"),
    }
}

fn load(lang: &str) -> Model {
    let dir = folder();
    for name in [format!("{lang}.traineddata.gz"), format!("{lang}.traineddata")] {
        if let Ok(bytes) = std::fs::read(dir.join(&name)) {
            let t = Instant::now();
            let model = Model::load(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            eprintln!("{name}: loaded in {:?}", t.elapsed());
            return model;
        }
    }
    panic!("no {lang}.traineddata(.gz) in {}", dir.display());
}

/// Edit distance between two strings, in characters.
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

#[test]
#[ignore = "needs real language files; see the top of this file"]
fn every_language_file_loads() {
    let dir = folder();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".traineddata") || n.ends_with(".traineddata.gz"))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no language files in {}", dir.display());
    for name in names {
        let bytes = std::fs::read(dir.join(&name)).unwrap();
        let model = Model::load(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        eprintln!(
            "{name}: version {}, {} characters, {} outputs, int {}, recoding {}, input height {}, spec {}",
            model.version(),
            model.unicharset().len(),
            model.num_outputs(),
            model.is_int_mode(),
            model.is_recoding(),
            model.input_height(),
            model.network_spec()
        );
    }
}

#[test]
#[ignore = "needs real language files; see the top of this file"]
fn reads_a_rendered_english_page() {
    let model = load("eng");
    // 12 pt text at 300 dpi is 50 pixels per em.
    let mut page = Page::new(2000, 700);
    let mut y = 120.0;
    let text = "The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs, \
                then judge how vexingly quick daft zebras jump in 2024.";
    let words: Vec<&str> = text.split(' ').collect();
    let drawn = paragraph(
        &mut page,
        Column {
            x: 100.0,
            width: 1800.0,
            size: 50.0,
            leading: 75.0,
        },
        &mut y,
        0.0,
        &words,
    );
    let expected: String = drawn
        .iter()
        .map(|l| l.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") + "\n")
        .collect();
    let grey = page.gray();
    let t = Instant::now();
    let result = recognize(
        &model,
        ImageRef::gray(page.width(), page.height(), &grey),
        &Options::default(),
        &mut |_| true,
    )
    .unwrap();
    eprintln!("recognised {} lines in {:?}", drawn.len(), t.elapsed());
    eprintln!("expected:\n{expected}got:\n{}", result.text);
    let cer = levenshtein(&expected, &result.text) as f32 / expected.chars().count() as f32;
    eprintln!("character error rate {:.3}, mean confidence {:.1}", cer, result.confidence);
    assert!(cer < 0.03, "character error rate {cer}");
    // Words land on the drawn ink.
    for (line, d) in result.lines().zip(&drawn) {
        if line.words.len() != d.words.len() {
            continue;
        }
        for (w, dw) in line.words.iter().zip(&d.words) {
            let b = w.bbox;
            let (x0, y0, x1, y1) = dw.bbox;
            assert!(
                (b.x0 - x0).abs() <= 4 && (b.y0 - y0).abs() <= 4 && (b.x1 - x1).abs() <= 4 && (b.y1 - y1).abs() <= 4,
                "{} drawn at {:?}, found {b:?}",
                dw.text,
                dw.bbox
            );
        }
    }
}
