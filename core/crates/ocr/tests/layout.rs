//! Layout on pages rendered with a real font.

mod common;

use common::{paragraph, words, Column, DrawnLine, Page, Rng};
use tools_ocr::layout::{GrayImage, ImageRef, LayoutOptions, PageLayout, Rect, TextLine, Threshold};

fn analyze(page: &Page, opts: &LayoutOptions) -> PageLayout {
    let gray = page.gray();
    let img = GrayImage::from_image(&ImageRef::gray(page.width(), page.height(), &gray)).unwrap();
    PageLayout::analyze(img, opts).unwrap()
}

fn close(a: (i32, i32, i32, i32), b: Rect, tol: i32) -> bool {
    (a.0 - b.x0).abs() <= tol && (a.1 - b.y0).abs() <= tol && (a.2 - b.x1).abs() <= tol && (a.3 - b.y1).abs() <= tol
}

/// Checks a found line against the drawn one: baseline within `tol`
/// pixels at both ends and one word box per drawn word, each within `tol`.
fn check_line(page: &PageLayout, found: &TextLine, drawn: &DrawnLine, tol: f32) {
    let (x0, y0, x1, y1) = found.baseline;
    let (dx0, dy0, dx1, dy1) = drawn.baseline;
    // Compare the baseline heights where the found baseline starts and ends.
    let slope = (dy1 - dy0) / (dx1 - dx0);
    assert!(
        (y0 - (dy0 + slope * (x0 - dx0))).abs() <= tol,
        "{:?} vs {:?}",
        found.baseline,
        drawn.baseline
    );
    assert!(
        (y1 - (dy0 + slope * (x1 - dx0))).abs() <= tol,
        "{:?} vs {:?}",
        found.baseline,
        drawn.baseline
    );
    let extents = page.gap_words(found);
    let boxes = page.word_boxes(found, &extents);
    assert_eq!(boxes.len(), drawn.words.len(), "{boxes:?} vs {:?}", drawn.words);
    for (b, w) in boxes.iter().zip(&drawn.words) {
        assert!(
            close(w.bbox, *b, tol.ceil() as i32 + 1),
            "{} drawn at {:?}, found {b:?}",
            w.text,
            w.bbox
        );
    }
}

#[test]
fn one_column_of_text() {
    let mut page = Page::new(1200, 700);
    let mut rng = Rng(7);
    let mut y = 80.0;
    let drawn = paragraph(
        &mut page,
        Column {
            x: 60.0,
            width: 1080.0,
            size: 40.0,
            leading: 56.0,
        },
        &mut y,
        0.0,
        &words(&mut rng, 60),
    );
    let layout = analyze(&page, &LayoutOptions::default());
    assert_eq!(layout.skew, 0.0);
    assert_eq!(layout.threshold, Threshold::Otsu);
    let lines: Vec<&TextLine> = layout.lines().collect();
    assert_eq!(lines.len(), drawn.len());
    for (f, d) in lines.iter().zip(&drawn) {
        check_line(&layout, f, d, 1.0);
    }
    assert_eq!(layout.blocks.len(), 1);
    assert_eq!(layout.blocks[0].paragraphs.len(), 1);
}

#[test]
fn two_columns_under_a_heading() {
    let mut page = Page::new(1400, 900);
    let mut rng = Rng(11);
    let heading = page.text(60.0, 80.0, 56.0, 0.0, 0.0, "Pack my box with five dozen jugs");
    let (mut yl, mut yr) = (180.0, 180.0);
    let left = paragraph(
        &mut page,
        Column {
            x: 60.0,
            width: 560.0,
            size: 32.0,
            leading: 46.0,
        },
        &mut yl,
        0.0,
        &words(&mut rng, 50),
    );
    let right = paragraph(
        &mut page,
        Column {
            x: 760.0,
            width: 560.0,
            size: 32.0,
            leading: 46.0,
        },
        &mut yr,
        0.0,
        &words(&mut rng, 50),
    );
    let layout = analyze(&page, &LayoutOptions::default());
    assert_eq!(
        layout.blocks.len(),
        3,
        "{:?}",
        layout.blocks.iter().map(|b| b.bbox).collect::<Vec<_>>()
    );
    let lines: Vec<&TextLine> = layout.lines().collect();
    let drawn: Vec<&DrawnLine> = std::iter::once(&heading).chain(&left).chain(&right).collect();
    assert_eq!(lines.len(), drawn.len());
    for (f, d) in lines.iter().zip(drawn) {
        check_line(&layout, f, d, 1.0);
    }
}

#[test]
fn skewed_text() {
    for degrees in [-2.0f32, 0.5, 1.3, 3.0, -4.5] {
        let a = degrees.to_radians();
        let mut page = Page::new(1300, 800);
        let mut rng = Rng(3);
        let mut drawn = Vec::new();
        for k in 0..8 {
            let x = 80.0 - 60.0 * k as f32 * a.sin();
            let y = 150.0 + 60.0 * k as f32 * a.cos();
            let text = words(&mut rng, 7).join(" ");
            drawn.push(page.text(x, y, 36.0, a, 0.0, &text));
        }
        let layout = analyze(&page, &LayoutOptions::default());
        assert!(
            (layout.skew - a).abs() < 0.1f32.to_radians(),
            "{} vs {degrees}",
            layout.skew.to_degrees()
        );
        let lines: Vec<&TextLine> = layout.lines().collect();
        assert_eq!(lines.len(), drawn.len(), "{degrees}");
        for (f, d) in lines.iter().zip(&drawn) {
            check_line(&layout, f, d, 2.0);
        }
        // Without deskewing the lines are still found, only not straight.
        let flat = analyze(
            &page,
            &LayoutOptions {
                deskew: false,
                ..LayoutOptions::default()
            },
        );
        assert_eq!(flat.skew, 0.0);
    }
}

#[test]
fn noise_and_uneven_lighting() {
    let mut page = Page::new(1200, 600);
    // Paper going from white to mid grey left to right.
    for i in 0..40 {
        page.rect(i as f64 * 30.0, 0.0, 30.0, 600.0, 1.0 - 0.012 * i as f32);
    }
    let mut rng = Rng(5);
    let mut y = 100.0;
    let drawn = paragraph(
        &mut page,
        Column {
            x: 60.0,
            width: 1080.0,
            size: 36.0,
            leading: 54.0,
        },
        &mut y,
        0.0,
        &words(&mut rng, 40),
    );
    let gray = page.gray();
    let mut noisy = gray.clone();
    for p in noisy.iter_mut() {
        match rng.below(100) {
            0 => *p = 0,
            1 => *p = 255,
            _ => *p = (*p as i32 + rng.below(31) as i32 - 15).clamp(0, 255) as u8,
        }
    }
    let img = GrayImage::from_image(&ImageRef::gray(1200, 600, &noisy)).unwrap();
    let layout = PageLayout::analyze(img, &LayoutOptions::default()).unwrap();
    assert_eq!(layout.threshold, Threshold::Sauvola);
    let lines: Vec<&TextLine> = layout.lines().collect();
    assert_eq!(lines.len(), drawn.len());
    for (f, d) in lines.iter().zip(&drawn) {
        check_line(&layout, f, d, 2.0);
    }
}

#[test]
fn paragraphs_by_indent_and_spacing() {
    let mut page = Page::new(1200, 1000);
    let mut rng = Rng(9);
    let mut y = 80.0;
    let mut counts = Vec::new();
    counts.push(
        paragraph(
            &mut page,
            Column {
                x: 60.0,
                width: 1080.0,
                size: 32.0,
                leading: 46.0,
            },
            &mut y,
            60.0,
            &words(&mut rng, 30),
        )
        .len(),
    );
    counts.push(
        paragraph(
            &mut page,
            Column {
                x: 60.0,
                width: 1080.0,
                size: 32.0,
                leading: 46.0,
            },
            &mut y,
            60.0,
            &words(&mut rng, 25),
        )
        .len(),
    );
    y += 40.0;
    counts.push(
        paragraph(
            &mut page,
            Column {
                x: 60.0,
                width: 1080.0,
                size: 32.0,
                leading: 46.0,
            },
            &mut y,
            0.0,
            &words(&mut rng, 35),
        )
        .len(),
    );
    let layout = analyze(&page, &LayoutOptions::default());
    let found: Vec<usize> = layout
        .blocks
        .iter()
        .flat_map(|b| b.paragraphs.iter().map(|p| p.lines.len()))
        .collect();
    assert_eq!(found, counts);
}

#[test]
fn white_text_on_black() {
    let mut page = Page::new(900, 300);
    page.rect(0.0, 0.0, 900.0, 300.0, 0.0);
    let a = page.text(40.0, 100.0, 40.0, 0.0, 1.0, "the quick brown fox");
    let b = page.text(40.0, 170.0, 40.0, 0.0, 1.0, "jumps over a lazy dog");
    let layout = analyze(&page, &LayoutOptions::default());
    assert!(layout.inverted);
    let lines: Vec<&TextLine> = layout.lines().collect();
    assert_eq!(lines.len(), 2);
    check_line(&layout, lines[0], &a, 1.0);
    check_line(&layout, lines[1], &b, 1.0);
}

#[test]
#[ignore = "timing; run with --release --nocapture"]
fn speed_of_a_full_page() {
    // A letter-size page at 300 dpi with about 60 lines of 11 pt text.
    let mut page = Page::new(2550, 3300);
    let mut rng = Rng(1);
    let mut y = 200.0;
    for _ in 0..6 {
        paragraph(
            &mut page,
            Column {
                x: 200.0,
                width: 2150.0,
                size: 46.0,
                leading: 62.0,
            },
            &mut y,
            60.0,
            &words(&mut rng, 150),
        );
        y += 30.0;
    }
    let gray = page.gray();
    let t = std::time::Instant::now();
    let img = GrayImage::from_image(&ImageRef::gray(2550, 3300, &gray)).unwrap();
    let layout = PageLayout::analyze(img, &LayoutOptions::default()).unwrap();
    let analyse = t.elapsed();
    let t = std::time::Instant::now();
    let mut columns = 0;
    for line in layout.lines() {
        columns += layout.line_image(line, 36, 8).width;
    }
    eprintln!(
        "{} lines: layout {analyse:?}, line images {:?} ({columns} columns at height 36)",
        layout.lines().count(),
        t.elapsed()
    );
}
