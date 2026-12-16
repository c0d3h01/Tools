use super::*;
use crate::layout::PixelFormat;
use crate::model::tests::{inline_file, CHARS};
use crate::model::writer::{container, lstm_component, unicharset_text, Mat, Net, Rng};

/// A model that reads every dark stroke as "a": the 16 pixels of each
/// column are summed, paper favours the blank and ink favours "a". The
/// weights are large so that a letter's columns are certain: with a single
/// letter shape, a little blank inside every letter would make the string
/// with an extra "a" the most likely one overall.
fn stroke_model() -> Model {
    let mut w = vec![0.0f64; 6 * 17];
    for (class, row) in w.chunks_mut(17).enumerate() {
        match class {
            2 => row[..16].iter_mut().for_each(|v| *v = 3.0),
            3 => row[..16].iter_mut().for_each(|v| *v = -3.0),
            _ => row[16] = -20.0,
        }
    }
    let net = Net::series(vec![
        Net::Input { h: 16, w: 0, d: 1 },
        Net::Reconfig { ni: 1, x: 1, y: 16 },
        Net::Fc {
            ty: "Softmax",
            ni: 16,
            no: 6,
            w: Mat::float(6, 17, &w),
        },
    ]);
    let set = unicharset_text(&CHARS);
    let lstm = lstm_component(&net, "[1,16,0,1 S1,16 O1c6]", 0, 2, Some((&set, None)));
    Model::load(&container(&[(17, lstm), (23, b"4.00.00alpha:test".to_vec())])).unwrap()
}

/// A white page with black boxes for letters; `lines` gives, per line,
/// its baseline and the letter counts of its words.
fn sheet(w: usize, h: usize, lines: &[(usize, &[usize])]) -> Vec<u8> {
    let mut data = vec![255u8; w * h];
    for &(base, words) in lines {
        let mut x = 20;
        for &n in words {
            for i in 0..n {
                let top = if i % 3 == 1 { base - 17 } else { base - 12 };
                for y in top..base {
                    data[y * w + x..y * w + x + 8].fill(0);
                }
                x += 11;
            }
            x += 7;
        }
    }
    data
}

#[test]
fn reads_strokes_and_places_words() {
    let model = stroke_model();
    let data = sheet(300, 150, &[(40, &[4, 3]), (62, &[2])]);
    let page = recognize(&model, ImageRef::gray(300, 150, &data), &Options::default(), &mut |_| true).unwrap();
    assert_eq!(page.text, "aaaaaaa\naa\n");
    let lines: Vec<&Line> = page.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].words.len(), 1);
    // The word covers all the ink of its line.
    assert_eq!(
        lines[0].words[0].bbox,
        Rect {
            x0: 20,
            y0: 23,
            x1: 101,
            y1: 40
        }
    );
    assert_eq!(
        lines[1].words[0].bbox,
        Rect {
            x0: 20,
            y0: 45,
            x1: 39,
            y1: 62
        }
    );
    assert!(lines[0].confidence > 90.0, "{}", lines[0].confidence);
    assert_eq!(lines[0].baseline, (20.0, 40.0, 101.0, 40.0));
    assert!(!lines[0].rtl);
    assert_eq!(page.words().count(), 2);
}

#[test]
fn reports_progress_and_stops_when_asked() {
    let model = stroke_model();
    let data = sheet(300, 200, &[(40, &[4]), (80, &[2]), (120, &[3])]);
    let image = ImageRef::gray(300, 200, &data);
    let mut seen = Vec::new();
    recognize(&model, image, &Options::default(), &mut |p| {
        seen.push(p);
        true
    })
    .unwrap();
    assert_eq!(seen.first(), Some(&0.0));
    assert_eq!(seen.last(), Some(&1.0));
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    assert_eq!(seen.len(), 5);
    for stop in 0..seen.len() {
        let mut calls = 0;
        let r = recognize(&model, image, &Options::default(), &mut |_| {
            calls += 1;
            calls <= stop
        });
        assert_eq!(r, Err(Error::Cancelled));
        assert_eq!(calls, stop + 1);
    }
}

#[test]
fn refuses_large_and_malformed_images() {
    let model = stroke_model();
    let opts = Options {
        max_pixels: 1000,
        ..Options::default()
    };
    let data = vec![255u8; 40 * 30];
    let mut called = false;
    let r = recognize(&model, ImageRef::gray(40, 30, &data), &opts, &mut |_| {
        called = true;
        true
    });
    assert_eq!(
        r,
        Err(Error::ImageTooLarge {
            width: 40,
            height: 30,
            max_pixels: 1000
        })
    );
    assert!(!called);
    assert!(r.unwrap_err().to_string().contains("too large"));
    let huge = ImageRef::gray(u32::MAX, u32::MAX, &data);
    assert!(matches!(
        recognize(&model, huge, &Options::default(), &mut |_| true),
        Err(Error::ImageTooLarge { .. })
    ));
    let short = ImageRef::rgba(40, 30, &data);
    assert!(matches!(
        recognize(&model, short, &Options::default(), &mut |_| true),
        Err(Error::InvalidImage(_))
    ));
    assert!(matches!(
        read_line_image(&model, &data, 7, &DecodeOptions::default()),
        Err(Error::InvalidImage(_))
    ));
}

#[test]
fn random_images_never_panic() {
    let models = [
        stroke_model(),
        Model::load(&inline_file(true, 3).0).unwrap(),
        Model::load(&inline_file(false, 4).0).unwrap(),
    ];
    let mut rng = Rng(99);
    for round in 0..120 {
        let model = &models[round % models.len()];
        let w = rng.below(160) as u32;
        let h = rng.below(120) as u32;
        let format = [PixelFormat::Gray8, PixelFormat::Rgb8, PixelFormat::Rgba8][rng.below(3) as usize];
        let n = (w * h) as usize * format.bytes_per_pixel();
        let data: Vec<u8> = match round % 4 {
            0 => (0..n).map(|_| rng.below(256) as u8).collect(),
            1 => vec![rng.below(256) as u8; n],
            2 => (0..n).map(|i| if (i / 7) % 3 == 0 { 0 } else { 255 }).collect(),
            _ => {
                let mut d = vec![255u8; n];
                for _ in 0..rng.below(30) {
                    let i = rng.below(n.max(1) as u64) as usize;
                    let len = rng.below(200) as usize;
                    d[i.min(n)..(i + len).min(n)].fill(rng.below(80) as u8);
                }
                d
            }
        };
        let image = ImageRef {
            width: w,
            height: h,
            format,
            data: &data,
        };
        let page = recognize(model, image, &Options::default(), &mut |_| true).unwrap();
        for word in page.words() {
            assert!((0.0..=100.0).contains(&word.confidence));
            assert!(!word.text.is_empty());
        }
    }
}

#[test]
fn very_long_lines_are_read_in_pieces() {
    let model = stroke_model();
    let words: Vec<usize> = vec![5; 180];
    let data = sheet(12_000, 60, &[(40, &words)]);
    let page = recognize(&model, ImageRef::gray(12_000, 60, &data), &Options::default(), &mut |_| true).unwrap();
    let line = page.lines().next().unwrap();
    assert!(line.words.len() >= 2, "{}", line.words.len());
    assert_eq!(line.text.chars().filter(|&c| c == 'a').count(), 900);
    // The pieces' words tile the line from left to right.
    assert!(line.words.windows(2).all(|w| w[0].bbox.x1 <= w[1].bbox.x0));
    assert_eq!(line.words[0].bbox.x0, 20);
}
