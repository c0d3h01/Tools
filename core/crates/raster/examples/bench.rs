//! Throughput of the main drawing paths. Run with
//! `cargo run --release -p tools-raster --example bench`.

use std::time::Instant;
use tools_raster::*;

fn report(name: &str, pixels: f64, secs: f64) {
    println!("{name:<38} {:>8.1} MP/s  ({:.1} ms)", pixels / secs / 1e6, secs * 1e3);
}

fn main() -> Result<(), Error> {
    let (w, h) = (2000u32, 2000u32);
    let mut c = Canvas::new(w, h)?;
    c.fill_all(Color::WHITE);
    let clip = c.full_clip();
    let st = DrawState::new(&clip);
    let id = Matrix::identity();

    // 1. Large anti-aliased shapes: a circle covering most of the canvas, 20 times.
    let mut circle = Path::new();
    circle.circle(1000.3, 1000.7, 950.0);
    let t = Instant::now();
    for i in 0..20 {
        let paint = Paint::Solid(Color::rgba(0.1 * (i % 10) as f32, 0.4, 0.6, 0.8));
        c.fill_path(&circle, &id, FillRule::NonZero, &paint, &st)?;
    }
    report(
        "fill: big circle, alpha 0.8",
        20.0 * std::f64::consts::PI * 950.0 * 950.0,
        t.elapsed().as_secs_f64(),
    );

    // 2. Opaque big polygon with even-odd.
    let mut star = Path::new();
    for k in 0..5 {
        let a = k as f64 * 4.0 * std::f64::consts::PI / 5.0;
        let (x, y) = (1000.0 + 990.0 * a.sin(), 1000.0 - 990.0 * a.cos());
        if k == 0 {
            star.move_to(x, y)
        } else {
            star.line_to(x, y)
        }
    }
    star.close();
    let t = Instant::now();
    for _ in 0..20 {
        c.fill_path(&star, &id, FillRule::EvenOdd, &Paint::Solid(Color::BLACK), &st)?;
    }
    let bbox = 1980.0 * 1790.0;
    report("fill: star bbox, even-odd, opaque", 20.0 * bbox, t.elapsed().as_secs_f64());

    // 3. Many small glyph-sized shapes (text-like workload).
    let mut glyph = Path::new();
    glyph.move_to(0.0, 0.0);
    glyph.cubic_to(4.0, 9.0, 8.0, 9.0, 10.0, 0.0);
    glyph.line_to(8.0, 0.0);
    glyph.cubic_to(6.0, 6.0, 4.0, 6.0, 2.0, 0.0);
    glyph.close();
    glyph.circle(5.0, 12.0, 2.0);
    let t = Instant::now();
    let mut n = 0;
    for y in 0..150 {
        for x in 0..180 {
            let m = Matrix::new(1.0, 0.0, 0.0, -1.0, x as f64 * 11.0 + 0.3, y as f64 * 13.0 + 12.6);
            c.fill_path(&glyph, &m, FillRule::NonZero, &Paint::Solid(Color::BLACK), &st)?;
            n += 1;
        }
    }
    let el = t.elapsed().as_secs_f64();
    report("fill: 27000 glyph-sized paths (bbox px)", n as f64 * 11.0 * 15.0, el);
    println!("{:<38} {:>8.0} glyphs/s", "", n as f64 / el);

    // 4. Strokes: a long dashed curve with round joins.
    let mut wave = Path::new();
    wave.move_to(0.0, 1000.0);
    for i in 0..100 {
        let x = i as f64 * 20.0;
        wave.cubic_to(x + 5.0, 900.0, x + 15.0, 1100.0, x + 20.0, 1000.0);
    }
    let style = StrokeStyle {
        width: 6.0,
        join: LineJoin::Round,
        cap: LineCap::Round,
        dash: Some(Dash {
            array: vec![30.0, 10.0],
            phase: 0.0,
        }),
        ..Default::default()
    };
    let t = Instant::now();
    for _ in 0..20 {
        c.stroke_path(&wave, &id, &style, &StrokeOptions::default(), &Paint::Solid(Color::BLACK), &st)?;
    }
    report(
        "stroke: dashed wave, 6 px (bbox px)",
        20.0 * 2000.0 * 120.0,
        t.elapsed().as_secs_f64(),
    );

    // 5. A scanned page: 2550×3300 grey image reduced to 2000×2000 area.
    let scan: Vec<u8> = (0..2550 * 3300).map(|i| ((i * 7) % 251) as u8).collect();
    let image = Image::new(2550, 3300, ImageFormat::Gray8, &scan)?;
    let t = Instant::now();
    let draw = ImageDraw {
        image,
        matrix: Matrix::scale(2000.0 / 2550.0, 2000.0 / 3300.0),
        filter: Filter::Smooth,
        soft_mask: None,
    };
    c.draw_image(&draw, &st)?;
    report("image: smooth downscale (output px)", 4e6, t.elapsed().as_secs_f64());
    let t = Instant::now();
    let draw = ImageDraw {
        filter: Filter::Bilinear,
        ..draw
    };
    c.draw_image(&draw, &st)?;
    report("image: bilinear (output px)", 4e6, t.elapsed().as_secs_f64());

    // 6. Radial gradient over the whole canvas.
    let g = RadialGradient {
        c0: Point::new(800.0, 800.0),
        r0: 10.0,
        c1: Point::new(1000.0, 1000.0),
        r1: 1000.0,
        extend: [true, true],
        matrix: id,
        gradient: Gradient::two_colors(Color::WHITE, Color::rgb(0.0, 0.2, 0.5)),
    };
    let t = Instant::now();
    c.paint(&Paint::Radial(&g), &st)?;
    report("shading: radial, full canvas", 4e6, t.elapsed().as_secs_f64());

    // 7. Multiply blend over the full canvas.
    let mut all = Path::new();
    all.rect(0.0, 0.0, 2000.0, 2000.0);
    let t = Instant::now();
    c.fill_path(
        &all,
        &id,
        FillRule::NonZero,
        &Paint::Solid(Color::rgb(0.9, 0.5, 0.2)),
        &DrawState {
            blend: BlendMode::Multiply,
            ..st
        },
    )?;
    report("fill: full canvas, Multiply", 4e6, t.elapsed().as_secs_f64());
    Ok(())
}
