//! Hostile input must return (Ok or Err) quickly and never panic.

use std::time::{Duration, Instant};
use tools_raster::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// A coordinate that is usually on the canvas and sometimes extreme.
    fn coord(&mut self) -> f64 {
        match self.below(12) {
            0 => 1e300 * if self.below(2) == 0 { 1.0 } else { -1.0 },
            1 => 1e15 * (self.unit() - 0.5),
            2 => 1e-300,
            3 => 0.0,
            4 => -50.0 + self.unit() * 10.0,
            _ => -20.0 + self.unit() * 240.0,
        }
    }
    fn small(&mut self) -> f64 {
        match self.below(8) {
            0 => 0.0,
            1 => 1e-12,
            2 => 1e12,
            3 => 1e300,
            _ => self.unit() * 20.0,
        }
    }
}

fn random_path(rng: &mut Rng) -> Path {
    let mut p = Path::new();
    for _ in 0..rng.below(30) {
        match rng.below(6) {
            0 => p.move_to(rng.coord(), rng.coord()),
            1 | 2 => p.line_to(rng.coord(), rng.coord()),
            3 => p.quad_to(rng.coord(), rng.coord(), rng.coord(), rng.coord()),
            4 => p.cubic_to(rng.coord(), rng.coord(), rng.coord(), rng.coord(), rng.coord(), rng.coord()),
            _ => p.close(),
        }
    }
    p
}

fn random_matrix(rng: &mut Rng) -> Matrix {
    match rng.below(6) {
        0 => Matrix::identity(),
        1 => Matrix::scale(0.0, 1.0),
        2 => Matrix::scale(1e-9, 1e9),
        3 => Matrix::new(1e200, 0.0, 0.0, 1e200, 0.0, 0.0),
        _ => Matrix::new(
            rng.unit() * 4.0 - 2.0,
            rng.unit() - 0.5,
            rng.unit() - 0.5,
            rng.unit() * 4.0 - 2.0,
            rng.unit() * 200.0,
            rng.unit() * 200.0,
        ),
    }
}

fn random_style(rng: &mut Rng) -> StrokeStyle {
    let dash = match rng.below(4) {
        0 => None,
        1 => Some(Dash {
            array: (0..rng.below(6)).map(|_| rng.small()).collect(),
            phase: rng.small(),
        }),
        2 => Some(Dash {
            array: vec![1e-9; 1000],
            phase: 0.0,
        }),
        _ => Some(Dash {
            array: vec![rng.small(), rng.small()],
            phase: -rng.small(),
        }),
    };
    StrokeStyle {
        width: rng.small(),
        cap: [LineCap::Butt, LineCap::Round, LineCap::Square][rng.below(3) as usize],
        join: [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel][rng.below(3) as usize],
        miter_limit: [0.0, 1.0, 10.0, 1e300][rng.below(4) as usize],
        dash,
    }
}

#[test]
fn random_paths_never_panic() {
    let mut rng = Rng(7);
    let mut c = Canvas::new(200, 200).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let start = Instant::now();
    let mut worst = Duration::ZERO;
    for i in 0..800 {
        let t = Instant::now();
        let p = random_path(&mut rng);
        let m = random_matrix(&mut rng);
        let rule = if i % 2 == 0 { FillRule::NonZero } else { FillRule::EvenOdd };
        let _ = c.fill_path(&p, &m, rule, &Paint::Solid(Color::rgba(0.2, 0.3, 0.4, 0.5)), &st);
        let style = random_style(&mut rng);
        let opts = StrokeOptions {
            stroke_adjust: rng.below(2) == 0,
            thin_line_px: [0.0, 1.0][rng.below(2) as usize],
        };
        let _ = c.stroke_path(&p, &m, &style, &opts, &Paint::Solid(Color::BLACK), &st);
        let _ = clip.intersect_path(&p, &m, rule, true);
        worst = worst.max(t.elapsed());
    }
    println!("800 random cases in {:?}, slowest {:?}", start.elapsed(), worst);
    assert!(worst < Duration::from_secs(5));
}

#[test]
fn non_finite_input_is_an_error() {
    let mut c = Canvas::new(50, 50).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let mut p = Path::new();
    p.move_to(0.0, 0.0);
    p.line_to(f64::NAN, 10.0);
    p.line_to(10.0, 10.0);
    let black = Paint::Solid(Color::BLACK);
    assert_eq!(
        c.fill_path(&p, &Matrix::identity(), FillRule::NonZero, &black, &st).unwrap_err(),
        Error::NonFinite
    );
    let style = StrokeStyle::default();
    assert_eq!(
        c.stroke_path(&p, &Matrix::identity(), &style, &StrokeOptions::default(), &black, &st)
            .unwrap_err(),
        Error::NonFinite
    );
    let mut ok = Path::new();
    ok.rect(0.0, 0.0, 10.0, 10.0);
    let inf = Matrix::new(f64::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0);
    assert_eq!(
        c.fill_path(&ok, &inf, FillRule::NonZero, &black, &st).unwrap_err(),
        Error::NonFinite
    );
    let nan_width = StrokeStyle {
        width: f64::NAN,
        ..Default::default()
    };
    assert!(c
        .stroke_path(&ok, &Matrix::identity(), &nan_width, &StrokeOptions::default(), &black, &st)
        .is_err());
    let nan_dash = StrokeStyle {
        dash: Some(Dash {
            array: vec![1.0, f64::INFINITY],
            phase: 0.0,
        }),
        ..Default::default()
    };
    assert!(c
        .stroke_path(&ok, &Matrix::identity(), &nan_dash, &StrokeOptions::default(), &black, &st)
        .is_err());
    assert!(c
        .fill_path(
            &ok,
            &Matrix::identity(),
            FillRule::NonZero,
            &Paint::Solid(Color::rgba(f32::NAN, 0.0, 0.0, 1.0)),
            &st
        )
        .is_err());
    let bad_alpha = DrawState { alpha: f32::NAN, ..st };
    assert!(c
        .fill_path(&ok, &Matrix::identity(), FillRule::NonZero, &black, &bad_alpha)
        .is_err());
    assert!(clip.intersect_path(&p, &Matrix::identity(), FillRule::NonZero, true).is_err());
    // Nothing was drawn by the failed calls.
    assert!(c.data().iter().all(|&v| v == 0));
}

#[test]
fn huge_and_tiny_dashes_are_bounded() {
    let mut c = Canvas::new(300, 100).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let mut p = Path::new();
    p.move_to(-1e6, 50.0);
    p.line_to(1e6, 50.0);
    let black = Paint::Solid(Color::BLACK);
    for dash in [
        Dash {
            array: vec![1e-12, 1e-12],
            phase: 0.0,
        },
        Dash {
            array: vec![0.0, 1e-9],
            phase: 1e300,
        },
        Dash {
            array: vec![1e-3; 65536],
            phase: 3.0,
        },
        Dash {
            array: vec![1e300, 1.0],
            phase: 1e299,
        },
        Dash {
            array: vec![0.0; 100],
            phase: 0.0,
        },
        Dash {
            array: vec![0.0, 0.0, 0.0, 1e-300],
            phase: 0.0,
        },
    ] {
        let t = Instant::now();
        let style = StrokeStyle {
            width: 2.0,
            cap: LineCap::Round,
            dash: Some(dash),
            ..Default::default()
        };
        let r = c.stroke_path(&p, &Matrix::identity(), &style, &StrokeOptions::default(), &black, &st);
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        let _ = r;
    }
}

#[test]
fn huge_widths_and_coordinates() {
    let mut c = Canvas::new(100, 100).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let mut p = Path::new();
    p.move_to(50.0, 50.0);
    p.line_to(60.0, 50.0);
    let style = StrokeStyle {
        width: 1e30,
        cap: LineCap::Round,
        join: LineJoin::Round,
        ..Default::default()
    };
    c.stroke_path(
        &p,
        &Matrix::identity(),
        &style,
        &StrokeOptions::default(),
        &Paint::Solid(Color::BLACK),
        &st,
    )
    .unwrap();
    assert!(c.data().chunks_exact(4).all(|px| px[3] == 255));
    // A triangle with vertices far outside still covers what it should.
    let mut q = Path::new();
    q.move_to(-1e300, -1e300);
    q.line_to(1e300, -1e300);
    q.line_to(0.0, 1e300);
    q.close();
    let mut c = Canvas::new(100, 100).unwrap();
    c.fill_path(&q, &Matrix::identity(), FillRule::NonZero, &Paint::Solid(Color::BLACK), &st)
        .unwrap();
    assert!(c.data().chunks_exact(4).all(|px| px[3] == 255));
}

#[test]
fn deep_clip_and_group_stacks() {
    let mut c = Canvas::new(300, 300).unwrap();
    let mut clip = c.full_clip();
    let t = Instant::now();
    for i in 0..300 {
        let mut p = Path::new();
        p.circle(150.0 + (i % 7) as f64, 150.0, 140.0 - i as f64 * 0.3);
        clip = clip.intersect_path(&p, &Matrix::identity(), FillRule::NonZero, true).unwrap();
    }
    let mut all = Path::new();
    all.rect(0.0, 0.0, 300.0, 300.0);
    c.fill_path(
        &all,
        &Matrix::identity(),
        FillRule::NonZero,
        &Paint::Solid(Color::BLACK),
        &DrawState::new(&clip),
    )
    .unwrap();
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(c.pixel(150, 150)[3], 255);
    assert_eq!(c.pixel(5, 5)[3], 0);

    let full = c.full_clip();
    let st = DrawState::new(&full);
    let mut pushed = 0;
    let err = loop {
        match c.push_group(&GroupOptions {
            isolated: pushed % 2 == 0,
            knockout: pushed % 3 == 0,
            bounds: Some(IRect::new(0, 0, 50, 50)),
        }) {
            Ok(()) => pushed += 1,
            Err(e) => break e,
        }
    };
    assert_eq!(err, Error::TooDeep);
    assert_eq!(c.group_depth(), pushed);
    for _ in 0..pushed {
        c.pop_group(&st).unwrap();
    }
    assert_eq!(c.pop_group(&st).unwrap_err(), Error::NoGroup);
    assert!(c.pop_group_to_mask(MaskKind::Alpha, None).is_err());
}

#[test]
fn bad_images() {
    let mut c = Canvas::new(50, 50).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let data = [0u8; 10];
    let bad = Image {
        width: 4,
        height: 4,
        format: ImageFormat::Rgba8,
        data: &data,
    };
    let draw = ImageDraw {
        image: bad,
        matrix: Matrix::scale(10.0, 10.0),
        filter: Filter::Smooth,
        soft_mask: None,
    };
    assert_eq!(c.draw_image(&draw, &st).unwrap_err(), Error::BadImage);
    let ok = Image::new(2, 5, ImageFormat::Gray8, &data).unwrap();
    // Singular and absurd matrices draw nothing or something, never panic.
    for m in [
        Matrix::scale(0.0, 0.0),
        Matrix::scale(1e300, 1e-300),
        Matrix::new(1e-300, 0.0, 0.0, 1e-300, 25.0, 25.0),
        Matrix::scale(1e9, 1e9),
    ] {
        for filter in [Filter::Nearest, Filter::Bilinear, Filter::Smooth] {
            let draw = ImageDraw {
                image: ok,
                matrix: m,
                filter,
                soft_mask: Some(ok),
            };
            let _ = c.draw_image(&draw, &st);
        }
    }
    let bits = [0u8; 3];
    let mask = BitMask {
        width: 9,
        height: 2,
        data: &bits,
        paint_ones: false,
    };
    assert_eq!(
        c.draw_image_mask(&mask, &Matrix::identity(), Filter::Smooth, &Paint::Solid(Color::BLACK), &st)
            .unwrap_err(),
        Error::BadImage
    );
    // A huge image drawn into one pixel reads each source pixel about once.
    let big = vec![200u8; 2000 * 2000];
    let img = Image::new(2000, 2000, ImageFormat::Gray8, &big).unwrap();
    let t = Instant::now();
    let draw = ImageDraw {
        image: img,
        matrix: Matrix::scale(0.01, 0.01),
        filter: Filter::Smooth,
        soft_mask: None,
    };
    c.draw_image(&draw, &st).unwrap();
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(c.pixel(10, 10), [200, 200, 200, 255]);
    let rot = ImageDraw {
        matrix: Matrix::scale(0.01, 0.01)
            .concat(&Matrix::rotate(0.5))
            .concat(&Matrix::translate(25.0, 5.0)),
        ..draw
    };
    c.draw_image(&rot, &st).unwrap();
}

#[test]
fn radial_edge_cases() {
    let mut c = Canvas::new(40, 40).unwrap();
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let g = Gradient::two_colors(Color::BLACK, Color::WHITE);
    for (c0, r0, c1, r1) in [
        ((20.0, 20.0), 0.0, (20.0, 20.0), 0.0),
        ((20.0, 20.0), 5.0, (20.0, 20.0), 5.0),
        ((0.0, 0.0), 0.0, (40.0, 40.0), 0.0),
        ((10.0, 10.0), 1e300, (20.0, 20.0), 0.0),
        ((10.0, 10.0), -5.0, (20.0, 20.0), 3.0),
    ] {
        for extend in [[false, false], [true, true]] {
            let rg = RadialGradient {
                c0: Point::new(c0.0, c0.1),
                r0,
                c1: Point::new(c1.0, c1.1),
                r1,
                extend,
                matrix: Matrix::identity(),
                gradient: g.clone(),
            };
            c.paint(&Paint::Radial(&rg), &st).unwrap();
        }
    }
    let ax = AxialGradient {
        start: Point::new(5.0, 5.0),
        end: Point::new(5.0, 5.0),
        extend: [true, true],
        matrix: Matrix::identity(),
        gradient: g,
    };
    c.paint(&Paint::Axial(&ax), &st).unwrap();
}
