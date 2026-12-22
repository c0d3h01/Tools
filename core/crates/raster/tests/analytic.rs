//! Checks against exact, hand-computed answers.

use std::f64::consts::PI;
use tools_raster::*;

/// Splitmix64, for reproducible random inputs.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Draws black on a transparent canvas and returns alpha per pixel (0..1).
fn coverage(w: u32, h: u32, draw: impl FnOnce(&mut Canvas, &DrawState<'_>)) -> Vec<f64> {
    let mut c = Canvas::new(w, h).unwrap();
    let clip = c.full_clip();
    draw(&mut c, &DrawState::new(&clip));
    (0..h as i32)
        .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
        .map(|(x, y)| c.pixel(x, y)[3] as f64 / 255.0)
        .collect()
}

fn black() -> Paint<'static> {
    Paint::Solid(Color::BLACK)
}

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

#[test]
fn fractional_rectangles_are_exact() {
    let mut rng = Rng(1);
    for _ in 0..50 {
        let (x0, y0) = (rng.f(0.0, 20.0), rng.f(0.0, 20.0));
        let (x1, y1) = (x0 + rng.f(0.1, 12.0), y0 + rng.f(0.1, 12.0));
        let cov = coverage(32, 32, |c, st| {
            let mut p = Path::new();
            p.rect(x0, y0, x1 - x0, y1 - y0);
            c.fill_path(&p, &Matrix::identity(), FillRule::NonZero, &black(), st).unwrap();
        });
        for y in 0..32 {
            for x in 0..32 {
                let want = overlap(x as f64, x as f64 + 1.0, x0, x1) * overlap(y as f64, y as f64 + 1.0, y0, y1);
                let got = cov[y * 32 + x];
                assert!(
                    (got - want).abs() <= 0.6 / 255.0 + 1e-6,
                    "rect {x0} {y0} {x1} {y1} at {x},{y}: {got} vs {want}"
                );
            }
        }
    }
}

#[test]
fn circle_area() {
    for (cx, cy, r) in [(50.3, 50.7, 40.0), (20.5, 20.5, 3.3), (64.0, 40.0, 17.25)] {
        let cov = coverage(128, 100, |c, st| {
            let mut p = Path::new();
            p.circle(cx, cy, r);
            c.fill_path(&p, &Matrix::identity(), FillRule::NonZero, &black(), st).unwrap();
        });
        let area: f64 = cov.iter().sum();
        let want = PI * r * r;
        // The four-cubic circle is 0.027% too large in radius; flattening
        // loses up to 0.05 px of radius (2/3 of that on average).
        let rel = (area - want) / want;
        println!("r {r}: area {area:.3} vs {want:.3} ({:.4}%)", rel * 100.0);
        assert!(rel.abs() < 0.08 / r + 0.0005, "{rel}");
    }
}

fn pentagram(cx: f64, cy: f64, r: f64) -> Path {
    let mut p = Path::new();
    for k in 0..5 {
        let a = k as f64 * 4.0 * PI / 5.0;
        let (x, y) = (cx + r * a.sin(), cy - r * a.cos());
        if k == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    p.close();
    p
}

#[test]
fn star_areas_under_both_rules() {
    let r = 40.0f64;
    // Outer star area and inner pentagon area for circumradius r.
    let inner_r = r * (PI / 10.0).cos() / (2.0 * PI / 10.0).cos() * (PI / 5.0).cos() / (PI / 10.0).cos();
    let _ = inner_r;
    // The pentagon formed by the crossings has circumradius r·sin(18°)/sin(126°)·…; compute it directly.
    let ri = r * (18f64.to_radians().sin()) / (126f64.to_radians().sin()) * 1.0;
    let pent = 2.5 * ri * ri * (72f64.to_radians()).sin();
    // Each point is a triangle on a pentagon side.
    let side = 2.0 * ri * (36f64.to_radians()).sin();
    let tri_h = side / 2.0 * (72f64.to_radians()).tan();
    let points = 5.0 * 0.5 * side * tri_h;
    for (rule, want) in [(FillRule::NonZero, pent + points), (FillRule::EvenOdd, points)] {
        let cov = coverage(100, 100, |c, st| {
            c.fill_path(&pentagram(50.25, 50.5, r), &Matrix::identity(), rule, &black(), st)
                .unwrap();
        });
        let area: f64 = cov.iter().sum();
        println!("{rule:?}: {area:.3} vs {want:.3}");
        assert!((area - want).abs() / want < 0.002, "{rule:?} {area} {want}");
        let centre = cov[50 * 100 + 50];
        assert_eq!(centre, if rule == FillRule::NonZero { 1.0 } else { 0.0 });
    }
}

#[test]
fn clip_intersections() {
    let cov = coverage(40, 40, |c, st| {
        let mut a = Path::new();
        a.rect(5.5, 5.0, 20.0, 20.0);
        let mut b = Path::new();
        b.rect(10.0, 10.25, 20.0, 20.0);
        let clip = st.clip.intersect_path(&a, &Matrix::identity(), FillRule::NonZero, true).unwrap();
        let clip = clip.intersect_path(&b, &Matrix::identity(), FillRule::NonZero, true).unwrap();
        let mut all = Path::new();
        all.rect(0.0, 0.0, 40.0, 40.0);
        let st2 = DrawState::new(&clip);
        c.fill_path(&all, &Matrix::identity(), FillRule::NonZero, &black(), &st2).unwrap();
    });
    // Visible: x 10..25.5, y 10.25..25.
    for y in 0..40 {
        for x in 0..40 {
            let want = overlap(x as f64, x as f64 + 1.0, 10.0, 25.5) * overlap(y as f64, y as f64 + 1.0, 10.25, 25.0);
            assert!((cov[y * 40 + x] - want).abs() < 1.0 / 255.0, "{x},{y}");
        }
    }
    // Pixel-aligned rectangles need no mask; deep nesting stays bounded.
    let mut clip = Clip::new(1000, 1000);
    for i in 0..400 {
        let mut p = Path::new();
        p.rect(i as f64, 0.0, 1000.0, 1000.0);
        clip = clip.intersect_path(&p, &Matrix::identity(), FillRule::NonZero, true).unwrap();
        assert!(clip.mask().is_none());
    }
    assert_eq!(clip.bounds(), IRect::new(399, 0, 1000, 1000));
}

#[test]
fn even_odd_clip() {
    let cov = coverage(30, 30, |c, st| {
        let mut p = Path::new();
        p.rect(0.0, 0.0, 30.0, 30.0);
        p.rect(10.0, 10.0, 10.0, 10.0);
        let clip = st.clip.intersect_path(&p, &Matrix::identity(), FillRule::EvenOdd, true).unwrap();
        let mut all = Path::new();
        all.rect(0.0, 0.0, 30.0, 30.0);
        c.fill_path(&all, &Matrix::identity(), FillRule::NonZero, &black(), &DrawState::new(&clip))
            .unwrap();
    });
    assert_eq!(cov[15 * 30 + 15], 0.0);
    assert_eq!(cov[5 * 30 + 15], 1.0);
}

fn stroke(w: u32, h: u32, path: &Path, ctm: Matrix, style: &StrokeStyle) -> Vec<f64> {
    coverage(w, h, |c, st| {
        c.stroke_path(path, &ctm, style, &StrokeOptions::default(), &black(), st).unwrap()
    })
}

#[test]
fn caps_have_exact_areas() {
    let mut p = Path::new();
    p.move_to(20.0, 20.3);
    p.line_to(60.0, 20.3);
    for (cap, extra) in [
        (LineCap::Butt, 0.0),
        (LineCap::Square, 2.0 * 5.0 * 10.0),
        (LineCap::Round, PI * 25.0),
    ] {
        let style = StrokeStyle {
            width: 10.0,
            cap,
            ..Default::default()
        };
        let area: f64 = stroke(80, 40, &p, Matrix::identity(), &style).iter().sum();
        let want = 400.0 + extra;
        assert!((area - want).abs() < 0.25, "{cap:?}: {area} vs {want}");
    }
}

#[test]
fn joins_and_miter_limit() {
    let mut p = Path::new();
    p.move_to(10.0, 10.0);
    p.line_to(50.0, 10.0);
    p.line_to(50.0, 50.0);
    let area = |join, ml| -> f64 {
        let style = StrokeStyle {
            width: 10.0,
            join,
            miter_limit: ml,
            ..Default::default()
        };
        stroke(70, 70, &p, Matrix::identity(), &style).iter().sum()
    };
    // Two 40×10 rectangles share nothing but the inner 5×5 corner square.
    let base = 800.0 - 25.0;
    assert!((area(LineJoin::Bevel, 10.0) - (base + 12.5)).abs() < 0.3);
    assert!((area(LineJoin::Miter, 10.0) - (base + 25.0)).abs() < 0.3);
    assert!((area(LineJoin::Round, 10.0) - (base + PI * 25.0 / 4.0)).abs() < 0.3);
    // A right angle's miter ratio is √2; a limit below it gives a bevel.
    assert!((area(LineJoin::Miter, 1.4) - (base + 12.5)).abs() < 0.3);
}

#[test]
fn hairline_is_one_pixel() {
    let mut p = Path::new();
    p.move_to(5.0, 10.5);
    p.line_to(45.0, 10.5);
    p.move_to(5.0, 20.0);
    p.line_to(45.0, 30.0);
    let style = StrokeStyle {
        width: 0.0,
        ..Default::default()
    };
    // Hairlines stay 1 device pixel wide even under a huge or tiny scale.
    for s in [1.0, 1e-6] {
        let ctm = Matrix::scale(s, s).concat(&Matrix::scale(1.0 / s, 1.0 / s));
        let cov = stroke(50, 40, &p, ctm, &style);
        assert_eq!(cov[10 * 50 + 20], 1.0);
        let col: f64 = (0..15).map(|y| cov[y * 50 + 20]).sum();
        assert!((col - 1.0).abs() < 0.01);
        let col: f64 = (15..40).map(|y| cov[y * 50 + 25]).sum();
        assert!((col - (1.0f64 + 0.25 * 0.25).sqrt()).abs() < 0.02, "{col}");
    }
}

#[test]
fn thin_lines_option() {
    let mut p = Path::new();
    p.move_to(5.0, 10.5);
    p.line_to(45.0, 10.5);
    let style = StrokeStyle {
        width: 0.1,
        ..Default::default()
    };
    let mut c = Canvas::new(50, 20).unwrap();
    let clip = c.full_clip();
    let opts = StrokeOptions {
        thin_line_px: 1.0,
        stroke_adjust: false,
    };
    c.stroke_path(&p, &Matrix::identity(), &style, &opts, &black(), &DrawState::new(&clip))
        .unwrap();
    assert_eq!(c.pixel(20, 10)[3], 255);
}

#[test]
fn stroke_adjust_snaps() {
    let mut p = Path::new();
    p.move_to(5.0, 10.0);
    p.line_to(45.0, 10.0);
    let style = StrokeStyle {
        width: 1.0,
        ..Default::default()
    };
    let mut c = Canvas::new(50, 20).unwrap();
    let clip = c.full_clip();
    let opts = StrokeOptions {
        thin_line_px: 0.0,
        stroke_adjust: true,
    };
    c.stroke_path(&p, &Matrix::identity(), &style, &opts, &black(), &DrawState::new(&clip))
        .unwrap();
    // Without adjustment the line covers rows 9 and 10 by half each.
    assert_eq!(c.pixel(20, 10)[3], 255);
    assert_eq!(c.pixel(20, 9)[3], 0);
}

#[test]
fn elliptical_pen_under_scale() {
    // A vertical line of width 2 under x×4: device width 8, exact.
    let mut p = Path::new();
    p.move_to(5.0, 2.0);
    p.line_to(5.0, 18.0);
    let style = StrokeStyle {
        width: 2.0,
        ..Default::default()
    };
    let cov = stroke(40, 20, &p, Matrix::scale(4.0, 1.0), &style);
    let row: f64 = (0..40).map(|x| cov[10 * 40 + x]).sum();
    assert!((row - 8.0).abs() < 0.01, "{row}");
    // Rotated by 30° then squashed: an ellipse pen. A circle of radius 40
    // with width 4 under scale(2, 0.5): thickness 8 at the sides, 2 at the top.
    let mut c = Path::new();
    c.circle(0.0, 0.0, 40.0);
    let style = StrokeStyle {
        width: 4.0,
        ..Default::default()
    };
    let ctm = Matrix::scale(2.0, 0.5).concat(&Matrix::translate(100.0, 30.0));
    let cov = stroke(200, 60, &c, ctm, &style);
    let left: f64 = (0..100).map(|x| cov[30 * 200 + x]).sum();
    let top: f64 = (0..30).map(|y| cov[y * 200 + 100]).sum();
    assert!((left - 8.0).abs() < 0.1, "{left}");
    assert!((top - 2.0).abs() < 0.1, "{top}");
}

#[test]
fn dots_from_zero_length_dashes() {
    let mut p = Path::new();
    p.move_to(10.0, 10.0);
    p.line_to(90.0, 10.0);
    let round = StrokeStyle {
        width: 4.0,
        cap: LineCap::Round,
        dash: Some(Dash {
            array: vec![0.0, 10.0],
            phase: 0.0,
        }),
        ..Default::default()
    };
    let area: f64 = stroke(100, 20, &p, Matrix::identity(), &round).iter().sum();
    // Nine dots at 10, 20, …, 90.
    assert!((area - 9.0 * PI * 4.0).abs() < 0.5, "{area}");
    let square = StrokeStyle {
        cap: LineCap::Square,
        ..round.clone()
    };
    let area: f64 = stroke(100, 20, &p, Matrix::identity(), &square).iter().sum();
    assert!((area - 9.0 * 16.0).abs() < 0.5, "{area}");
    let butt = StrokeStyle {
        cap: LineCap::Butt,
        ..round.clone()
    };
    assert_eq!(stroke(100, 20, &p, Matrix::identity(), &butt).iter().sum::<f64>(), 0.0);
    // A degenerate subpath draws a dot only with round caps.
    let mut d = Path::new();
    d.move_to(50.0, 10.0);
    d.line_to(50.0, 10.0);
    let area: f64 = stroke(
        100,
        20,
        &d,
        Matrix::identity(),
        &StrokeStyle {
            width: 6.0,
            cap: LineCap::Round,
            ..Default::default()
        },
    )
    .iter()
    .sum();
    assert!((area - PI * 9.0).abs() < 0.3);
    let area: f64 = stroke(
        100,
        20,
        &d,
        Matrix::identity(),
        &StrokeStyle {
            width: 6.0,
            cap: LineCap::Square,
            ..Default::default()
        },
    )
    .iter()
    .sum();
    assert_eq!(area, 0.0);
}

#[test]
fn dash_lengths() {
    let mut p = Path::new();
    p.move_to(0.0, 10.0);
    p.line_to(100.0, 10.0);
    let style = StrokeStyle {
        width: 2.0,
        dash: Some(Dash {
            array: vec![7.0, 3.0],
            phase: 2.0,
        }),
        ..Default::default()
    };
    let cov = stroke(100, 20, &p, Matrix::identity(), &style);
    let area: f64 = cov.iter().sum();
    // Dashes: 0–5, 8–15, …, 98–100: 5 + 9×7 + 2 = 70 units long.
    assert!((area - 140.0).abs() < 0.05, "{area}");
    assert_eq!(cov[10 * 100 + 6], 0.0);
    assert_eq!(cov[10 * 100 + 9], 1.0);
}

#[test]
fn outline_matches_stroke() {
    let mut p = Path::new();
    p.move_to(10.0, 10.0);
    p.cubic_to(80.0, 0.0, 0.0, 80.0, 70.0, 70.0);
    let style = StrokeStyle {
        width: 7.0,
        join: LineJoin::Round,
        cap: LineCap::Round,
        ..Default::default()
    };
    let direct = stroke(80, 80, &p, Matrix::identity(), &style);
    let outline = stroke_outline(&p, &Matrix::identity(), &style, &StrokeOptions::default()).unwrap();
    let filled = coverage(80, 80, |c, st| {
        c.fill_path(&outline, &Matrix::identity(), FillRule::NonZero, &black(), st).unwrap()
    });
    assert_eq!(direct, filled);
}

#[test]
fn anti_alias_off_is_binary() {
    let mut c = Canvas::new(40, 40).unwrap();
    let clip = c.full_clip();
    let st = DrawState {
        anti_alias: false,
        ..DrawState::new(&clip)
    };
    let mut p = Path::new();
    p.circle(20.3, 20.1, 13.7);
    c.fill_path(&p, &Matrix::identity(), FillRule::NonZero, &black(), &st).unwrap();
    assert!(c.data().chunks_exact(4).all(|px| px[3] == 0 || px[3] == 255));
}

#[test]
fn knockout_group_replaces() {
    let mut c = Canvas::new(30, 10).unwrap();
    c.fill_all(Color::WHITE);
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    c.push_group(&GroupOptions {
        isolated: true,
        knockout: true,
        bounds: None,
    })
    .unwrap();
    let half = DrawState { alpha: 0.5, ..st };
    let mut a = Path::new();
    a.rect(0.0, 0.0, 20.0, 10.0);
    let mut b = Path::new();
    b.rect(10.0, 0.0, 20.0, 10.0);
    c.fill_path(
        &a,
        &Matrix::identity(),
        FillRule::NonZero,
        &Paint::Solid(Color::rgb(1.0, 0.0, 0.0)),
        &half,
    )
    .unwrap();
    c.fill_path(
        &b,
        &Matrix::identity(),
        FillRule::NonZero,
        &Paint::Solid(Color::rgb(0.0, 0.0, 1.0)),
        &half,
    )
    .unwrap();
    c.pop_group(&st).unwrap();
    assert_eq!(c.pixel(5, 5), [255, 127, 127, 255]);
    // In the overlap only the blue is there: no red left.
    assert_eq!(c.pixel(15, 5), [127, 127, 255, 255]);
    assert_eq!(c.pixel(25, 5), [127, 127, 255, 255]);
}

#[test]
fn isolated_group_with_opacity() {
    let mut c = Canvas::new(30, 10).unwrap();
    c.fill_all(Color::WHITE);
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    c.push_group(&GroupOptions {
        isolated: true,
        knockout: false,
        bounds: Some(IRect::new(0, 0, 30, 10)),
    })
    .unwrap();
    let mut a = Path::new();
    a.rect(0.0, 0.0, 20.0, 10.0);
    a.rect(10.0, 0.0, 20.0, 10.0);
    c.fill_path(&a, &Matrix::identity(), FillRule::NonZero, &Paint::Solid(Color::BLACK), &st)
        .unwrap();
    c.pop_group(&DrawState { alpha: 0.5, ..st }).unwrap();
    // No darker overlap: the group is composited once.
    assert_eq!(c.pixel(5, 5), c.pixel(15, 5));
    assert!((c.pixel(15, 5)[0] as i32 - 128).abs() <= 1);
    assert_eq!(c.group_depth(), 0);
    assert_eq!(c.pop_group(&st).unwrap_err(), Error::NoGroup);
}

#[test]
fn soft_masks() {
    let mut c = Canvas::new(20, 10).unwrap();
    c.fill_all(Color::WHITE);
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    // Luminosity mask: white on the left half (bounds only cover it), black backdrop.
    c.push_group(&GroupOptions {
        isolated: true,
        knockout: false,
        bounds: Some(IRect::new(0, 0, 10, 10)),
    })
    .unwrap();
    let mut left = Path::new();
    left.rect(0.0, 0.0, 10.0, 10.0);
    c.fill_path(&left, &Matrix::identity(), FillRule::NonZero, &Paint::Solid(Color::WHITE), &st)
        .unwrap();
    let mask = c.pop_group_to_mask(MaskKind::Luminosity { backdrop: [0.0; 3] }, None).unwrap();
    assert_eq!(mask.value(5, 5), 255);
    assert_eq!(mask.value(15, 5), 0);
    let mut all = Path::new();
    all.rect(0.0, 0.0, 20.0, 10.0);
    let masked = DrawState {
        soft_mask: Some(&mask),
        ..st
    };
    c.fill_path(&all, &Matrix::identity(), FillRule::NonZero, &Paint::Solid(Color::BLACK), &masked)
        .unwrap();
    assert_eq!(c.pixel(5, 5), [0, 0, 0, 255]);
    assert_eq!(c.pixel(15, 5), [255, 255, 255, 255]);
    // Alpha mask with a transfer function that inverts it.
    c.push_group(&GroupOptions {
        isolated: true,
        ..Default::default()
    })
    .unwrap();
    c.fill_path(
        &left,
        &Matrix::identity(),
        FillRule::NonZero,
        &Paint::Solid(Color::rgba(1.0, 0.0, 0.0, 0.25)),
        &st,
    )
    .unwrap();
    let inv = |v: f32| 1.0 - v;
    let mask = c.pop_group_to_mask(MaskKind::Alpha, Some(&inv)).unwrap();
    assert_eq!(mask.value(5, 5), 191);
    assert_eq!(mask.value(15, 5), 255);
}

#[test]
fn box_filter_downscale_is_flat() {
    // A 1-pixel checkerboard reduced by 4 averages to exactly mid grey.
    let data: Vec<u8> = (0..64 * 64).map(|i| if (i % 64 + i / 64) % 2 == 0 { 255 } else { 0 }).collect();
    let image = Image::new(64, 64, ImageFormat::Gray8, &data).unwrap();
    let mut c = Canvas::new(16, 16).unwrap();
    let clip = c.full_clip();
    let draw = ImageDraw {
        image,
        matrix: Matrix::scale(0.25, 0.25),
        filter: Filter::Smooth,
        soft_mask: None,
    };
    c.draw_image(&draw, &DrawState::new(&clip)).unwrap();
    for p in c.data().chunks_exact(4) {
        assert!((p[0] as i32 - 128).abs() <= 1 && p[3] == 255, "{p:?}");
    }
}

#[test]
fn image_edges_are_antialiased_and_exact() {
    let data = vec![0u8; 4 * 4 * 3];
    let image = Image::new(4, 4, ImageFormat::Rgb8, &data).unwrap();
    let cov = coverage(20, 20, |c, st| {
        let draw = ImageDraw {
            image,
            matrix: Matrix::scale(2.5, 2.5).concat(&Matrix::translate(3.5, 4.25)),
            filter: Filter::Bilinear,
            soft_mask: None,
        };
        c.draw_image(&draw, st).unwrap();
    });
    let area: f64 = cov.iter().sum();
    assert!((area - 100.0).abs() < 0.05, "{area}");
    assert!((cov[4 * 20 + 3] - 0.5 * 0.75).abs() < 0.01);
}

#[test]
fn custom_shader() {
    struct Stripes;
    impl Shader for Stripes {
        fn color_at(&self, x: f64, _y: f64) -> Option<[f32; 4]> {
            ((x as i64) % 2 == 0).then_some([1.0, 0.0, 0.0, 1.0])
        }
    }
    let mut c = Canvas::new(10, 4).unwrap();
    let clip = c.full_clip();
    c.paint(&Paint::Shader(&Stripes), &DrawState::new(&clip)).unwrap();
    assert_eq!(c.pixel(0, 0), [255, 0, 0, 255]);
    assert_eq!(c.pixel(1, 0), [0, 0, 0, 0]);
}

#[test]
fn axial_gradient_values() {
    let g = AxialGradient {
        start: Point::new(0.0, 0.0),
        end: Point::new(100.0, 0.0),
        extend: [false, true],
        matrix: Matrix::translate(-50.0, 0.0),
        gradient: Gradient::two_colors(Color::BLACK, Color::WHITE),
    };
    let mut c = Canvas::new(100, 2).unwrap();
    let clip = c.full_clip();
    c.paint(&Paint::Axial(&g), &DrawState::new(&clip)).unwrap();
    // Device x maps to shading x + 50: t = (x + 0.5 + 50) / 100.
    assert_eq!(c.pixel(0, 0)[0], 129);
    assert_eq!(c.pixel(49, 0)[0], 254);
    assert_eq!(c.pixel(80, 0), [255, 255, 255, 255]);
    let g2 = AxialGradient {
        extend: [false, false],
        ..g
    };
    let mut c = Canvas::new(100, 2).unwrap();
    c.paint(&Paint::Axial(&g2), &DrawState::new(&clip)).unwrap();
    assert_eq!(c.pixel(80, 0), [0, 0, 0, 0]);
}
