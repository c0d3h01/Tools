//! Scenes drawn with this crate against references from an independent PDF
//! rasterizer (see scripts/make_refs.py). The reference anti-aliases with a
//! 4×4 supersampling grid, so edge pixels differ by up to a few coverage
//! steps; the checks bound the mean error and the share of pixels that
//! differ visibly.

mod common;
use common::*;

/// Per-scene limits: (mean absolute error per channel, share of pixels off by more than 48).
fn limits(name: &str) -> (f64, f64) {
    match name {
        // The reference snaps strokes to pixels and draws its own dash and join geometry.
        "joins" | "caps" | "dashes" | "transformed" => (2.5, 0.03),
        // The reference resamples images with its own filters and rounds image edges.
        "images" => (3.0, 0.03),
        // The reference evaluates shadings at pixel corners, this crate at pixel
        // centres: a half-pixel shift of every colour and shading edge.
        "gradients" | "cone" | "softmask" => (2.0, 0.015),
        _ => (1.5, 0.01),
    }
}

#[test]
fn golden_scenes() {
    let dump = std::env::var("RASTER_DUMP").ok();
    let mut failures = Vec::new();
    for s in scenes() {
        let ours = render_scene(&s);
        let path = format!("{}/tests/data/{}.png", env!("CARGO_MANIFEST_DIR"), s.name);
        let bytes = std::fs::read(&path).unwrap();
        let (w, h, reference) = read_png_rgb(&bytes);
        assert_eq!((w, h), (s.width, s.height), "{}", s.name);
        let d = compare_rgb(&ours, &reference);
        let (mean_lim, bad_lim) = limits(&s.name);
        println!("{:<12} mean {:.3}  max {:3}  >48: {:.4}%", s.name, d.mean, d.max, d.bad * 100.0);
        if let Some(dir) = &dump {
            write_png_rgb(&format!("{dir}/{}.png", s.name), w, h, &ours);
        }
        if d.mean > mean_lim || d.bad > bad_lim {
            failures.push(format!(
                "{}: mean {:.3} (limit {mean_lim}), share > 48: {:.4} (limit {bad_lim})",
                s.name, d.mean, d.bad
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
