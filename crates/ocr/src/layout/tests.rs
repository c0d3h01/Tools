use super::*;

/// A white page with black boxes standing in for letters.
struct Sheet {
    img: GrayImage,
}

impl Sheet {
    fn new(w: usize, h: usize) -> Sheet {
        Sheet {
            img: GrayImage {
                width: w,
                height: h,
                data: vec![255; w * h],
            },
        }
    }

    fn fill(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        for y in y0..y1.min(self.img.height) {
            for x in x0..x1.min(self.img.width) {
                self.img.data[y * self.img.width + x] = 0;
            }
        }
    }

    /// A "word" of `n` letters 8×12 with 3 px spacing, baseline at `y`.
    /// Returns the end x.
    fn word(&mut self, x: usize, y: usize, n: usize) -> usize {
        let mut x = x;
        for i in 0..n {
            // Every third letter has an ascender.
            let top = if i % 3 == 1 { y - 17 } else { y - 12 };
            self.fill(x, top, x + 8, y);
            x += 11;
        }
        x - 3
    }

    /// A line of words separated by 10 px gaps; returns its right end.
    fn line(&mut self, x: usize, y: usize, words: &[usize]) -> usize {
        let mut x = x;
        let mut end = x;
        for &n in words {
            end = self.word(x, y, n);
            x = end + 10;
        }
        end
    }
}

fn analyze(sheet: Sheet) -> PageLayout {
    PageLayout::analyze(sheet.img, &LayoutOptions::default()).unwrap()
}

#[test]
fn finds_lines_in_reading_order() {
    let mut s = Sheet::new(400, 200);
    s.line(20, 40, &[4, 3, 5]);
    s.line(20, 70, &[2, 6]);
    s.line(20, 100, &[5, 5, 2]);
    let page = analyze(s);
    assert_eq!(page.skew, 0.0);
    let lines: Vec<&TextLine> = page.lines().collect();
    assert_eq!(lines.len(), 3);
    for (l, y) in lines.iter().zip([40, 70, 100]) {
        assert_eq!(l.bbox.y1, y);
        assert_eq!(l.bbox.x0, 20);
        assert!((l.baseline.1 - y as f32).abs() < 0.01, "{:?}", l.baseline);
        assert!((l.baseline.3 - y as f32).abs() < 0.01);
    }
    assert_eq!(page.blocks.len(), 1);
    assert_eq!(page.blocks[0].paragraphs.len(), 1);
    let words = page.gap_words(lines[0]);
    assert_eq!(words.len(), 3);
    let boxes = page.word_boxes(lines[0], &words);
    assert_eq!(
        boxes[0],
        Rect {
            x0: 20,
            y0: 23,
            x1: 61,
            y1: 40
        }
    );
    assert_eq!(boxes[1].x0, 71);
}

#[test]
fn reads_two_columns_one_after_the_other() {
    let mut s = Sheet::new(600, 300);
    // A heading across both columns.
    s.line(20, 40, &[6, 4, 7, 3]);
    for k in 0..5 {
        let y = 90 + 25 * k;
        s.line(20, y, &[4, 5, 4, 3]);
        s.line(320, y, &[5, 3, 4, 4]);
    }
    let page = analyze(s);
    assert_eq!(page.blocks.len(), 3, "{:?}", page.blocks.iter().map(|b| b.bbox).collect::<Vec<_>>());
    assert!(page.blocks[0].bbox.y1 <= 40);
    assert!(page.blocks[1].bbox.x1 < 300);
    assert!(page.blocks[2].bbox.x0 >= 320);
    assert_eq!(page.lines().count(), 11);
}

#[test]
fn splits_paragraphs_at_gaps_and_indents() {
    let mut s = Sheet::new(400, 400);
    let mut y = 40;
    for (indent, gap) in [(0, 22), (0, 22), (0, 40), (0, 22), (30, 22), (0, 22)] {
        s.line(20 + indent, y, &[5, 5, 5]);
        y += gap;
    }
    let page = analyze(s);
    let sizes: Vec<usize> = page
        .blocks
        .iter()
        .flat_map(|b| b.paragraphs.iter().map(|p| p.lines.len()))
        .collect();
    assert_eq!(sizes, vec![3, 1, 2]);
}

#[test]
fn line_image_maps_back_to_the_page() {
    let mut s = Sheet::new(300, 100);
    s.line(30, 50, &[4, 4]);
    let page = analyze(s);
    let line = page.lines().next().unwrap().clone();
    let img = page.line_image(&line, 36, 8);
    assert_eq!(img.height, 36);
    assert_eq!(img.data.len(), img.width * 36);
    // The first ink column of the line image lands on the first ink column
    // of the page.
    let first = (0..img.width)
        .find(|&x| (0..36).any(|y| img.data[y * img.width + x] < 128))
        .unwrap();
    let u = img.page_u(first as f32 + 0.5);
    assert!((u - 30.0).abs() < 1.5, "{u}");
    let (bx, by) = page.baseline_at(&line, u);
    assert!((bx - u).abs() < 0.01 && (by - 50.0).abs() < 0.01);
    // Minimum width is honoured.
    assert!(page.line_image(&line, 36, 2000).width >= 2000);
}

#[test]
fn ignores_specks_and_rules() {
    let mut s = Sheet::new(400, 200);
    s.line(20, 40, &[4, 3]);
    s.fill(10, 60, 390, 62); // a rule
    s.fill(200, 150, 201, 151); // a speck
    s.line(20, 100, &[4, 3]);
    let page = analyze(s);
    assert_eq!(page.lines().count(), 2);
}

#[test]
fn light_text_on_dark_is_inverted() {
    let mut s = Sheet::new(300, 120);
    s.line(20, 50, &[4, 4]);
    s.line(20, 80, &[4, 4]);
    s.img.data.iter_mut().for_each(|p| *p = 255 - *p);
    let page = analyze(s);
    assert!(page.inverted);
    assert_eq!(page.lines().count(), 2);
}

#[test]
fn blank_pages_have_no_lines() {
    for v in [0u8, 255, 128] {
        let img = GrayImage {
            width: 50,
            height: 40,
            data: vec![v; 2000],
        };
        let page = PageLayout::analyze(img, &LayoutOptions::default()).unwrap();
        assert_eq!(page.lines().count(), 0);
    }
    let img = GrayImage {
        width: 0,
        height: 0,
        data: vec![],
    };
    assert_eq!(PageLayout::analyze(img, &LayoutOptions::default()).unwrap().lines().count(), 0);
}

#[test]
fn a_hanging_comma_stays_on_its_line() {
    // A comma tall enough to count as a letter but hanging mostly below the
    // baseline only grazes its line; it must not become a line of its own.
    let mut s = Sheet::new(400, 120);
    let end = s.word(20, 40, 5);
    s.fill(end + 2, 38, end + 5, 45);
    s.line(end + 12, 40, &[4, 6]);
    let page = analyze(s);
    let lines: Vec<&TextLine> = page.lines().collect();
    assert_eq!(lines.len(), 1, "{:?}", lines.iter().map(|l| l.bbox).collect::<Vec<_>>());
    assert_eq!(lines[0].bbox.y1, 45);
    assert_eq!(lines[0].components.len(), 16);
    assert!((lines[0].baseline.1 - 40.0).abs() < 0.01, "{:?}", lines[0].baseline);
}
