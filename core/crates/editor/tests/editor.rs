//! Known positions for each handle, then randomized drags.

use tools_editor::{Area, Handle, Stage};

const HANDLES: [&str; 9] = ["move", "n", "ne", "e", "se", "s", "sw", "w", "nw"];

fn stage() -> Stage {
    Stage::new(400.0, 300.0).unwrap()
}
fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
    Area { x, y, width, height }
}

#[test]
fn a_stage_needs_real_sides() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(Stage::new(bad, 10.0).is_none());
        assert!(Stage::new(10.0, bad).is_none());
    }
}

#[test]
fn names_round_trip() {
    for name in HANDLES {
        assert_eq!(Handle::parse(name).unwrap().name(), name);
    }
    assert_eq!(Handle::parse("up"), None);
}

#[test]
fn starts_centred() {
    assert_eq!(stage().start(None), area(40.0, 30.0, 320.0, 240.0));
    assert_eq!(stage().start(Some(1.0)), area(50.0, 0.0, 300.0, 300.0));
    assert_eq!(stage().start(Some(4.0)), area(0.0, 100.0, 400.0, 100.0));
}

#[test]
fn finds_handles_and_the_top_area() {
    let one = [area(100.0, 100.0, 100.0, 100.0)];
    let at = |x, y| stage().hit(&one, x, y, 10.0).map(|(_, h)| h.name());
    assert_eq!(at(150.0, 150.0), Some("move"));
    assert_eq!(at(95.0, 95.0), Some("nw"));
    assert_eq!(at(205.0, 195.0), Some("se"));
    assert_eq!(at(150.0, 92.0), Some("n"));
    assert_eq!(at(108.0, 150.0), Some("w"));
    assert_eq!(at(89.0, 150.0), None);

    let two = [one[0], area(150.0, 150.0, 100.0, 100.0)];
    assert_eq!(stage().hit(&two, 175.0, 175.0, 5.0), Some((1, Handle::Move)));
    assert_eq!(stage().hit(&two, 120.0, 120.0, 5.0), Some((0, Handle::Move)));
}

#[test]
fn a_small_area_can_still_be_moved() {
    let small = [area(100.0, 100.0, 12.0, 12.0)];
    assert_eq!(stage().hit(&small, 101.0, 101.0, 20.0), Some((0, Handle::Move)));
    assert_eq!(stage().hit(&small, 95.0, 106.0, 20.0), Some((0, Handle::West)));
}

#[test]
fn moving_stops_at_the_edge() {
    let a = area(100.0, 100.0, 100.0, 50.0);
    assert_eq!(
        stage().drag(a, Handle::Move, 10.0, -20.0, None, 1.0),
        area(110.0, 80.0, 100.0, 50.0)
    );
    assert_eq!(
        stage().drag(a, Handle::Move, 999.0, 999.0, None, 1.0),
        area(300.0, 250.0, 100.0, 50.0)
    );
}

#[test]
fn free_sizing_moves_only_the_held_sides() {
    let a = area(100.0, 100.0, 100.0, 50.0);
    let drag = |name, dx, dy| stage().drag(a, Handle::parse(name).unwrap(), dx, dy, None, 10.0);
    assert_eq!(drag("e", 20.0, 99.0), area(100.0, 100.0, 120.0, 50.0));
    assert_eq!(drag("n", 99.0, -20.0), area(100.0, 80.0, 100.0, 70.0));
    assert_eq!(drag("nw", -20.0, -30.0), area(80.0, 70.0, 120.0, 80.0));
    // Past the opposite side it stops at the smallest size, and at the edge it stops growing.
    assert_eq!(drag("w", 500.0, 0.0), area(190.0, 100.0, 10.0, 50.0));
    assert_eq!(drag("se", 999.0, 999.0), area(100.0, 100.0, 300.0, 200.0));
}

#[test]
fn a_locked_shape_holds() {
    let a = area(100.0, 100.0, 100.0, 50.0);
    let drag = |name, dx, dy| stage().drag(a, Handle::parse(name).unwrap(), dx, dy, Some(2.0), 10.0);
    assert_eq!(drag("se", 40.0, 0.0), area(100.0, 100.0, 140.0, 70.0));
    assert_eq!(drag("nw", 0.0, -20.0), area(60.0, 80.0, 140.0, 70.0));
    // An edge grows the other side both ways.
    assert_eq!(drag("e", 40.0, 0.0), area(100.0, 90.0, 140.0, 70.0));
    // It stops at the first bound it meets.
    assert_eq!(drag("se", 999.0, 999.0), area(100.0, 100.0, 300.0, 150.0));
}

#[test]
fn draws_in_any_direction() {
    let expected = area(50.0, 60.0, 100.0, 40.0);
    assert_eq!(stage().draw(50.0, 60.0, 150.0, 100.0, None), expected);
    assert_eq!(stage().draw(150.0, 100.0, 50.0, 60.0, None), expected);
    assert_eq!(stage().draw(-50.0, -50.0, 30.0, 20.0, None), area(0.0, 0.0, 30.0, 20.0));
    assert_eq!(stage().draw(100.0, 100.0, 40.0, 90.0, Some(1.0)), area(40.0, 40.0, 60.0, 60.0));
}

#[test]
fn reshaping_keeps_the_middle() {
    let a = area(100.0, 100.0, 100.0, 100.0);
    assert_eq!(stage().reshape(a, None), a);
    assert_eq!(stage().reshape(a, Some(4.0)), area(50.0, 125.0, 200.0, 50.0));
}

#[test]
fn whole_pixels_are_never_empty_or_outside() {
    assert_eq!(stage().pixels(area(10.4, 10.6, 20.2, 20.2)), (10, 11, 21, 20));
    assert_eq!(stage().pixels(area(400.0, 300.0, 0.0, 0.0)), (399, 299, 1, 1));
    assert_eq!(Stage::new(1.0, 1.0).unwrap().pixels(area(0.0, 0.0, 0.2, 0.2)), (0, 0, 1, 1));
}

#[test]
fn odd_numbers_are_harmless() {
    let nan = f64::NAN;
    let a = stage().drag(area(nan, nan, nan, nan), Handle::SouthEast, nan, f64::INFINITY, Some(nan), nan);
    assert!([a.x, a.y, a.width, a.height].iter().all(|n| n.is_finite()));
    assert_eq!(stage().hit(&[a], nan, nan, nan), Some((0, Handle::Move)));
}

/// xorshift, so failures repeat.
struct Rng(u64);
impl Rng {
    fn next(&mut self, low: f64, high: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + (self.0 >> 11) as f64 / (1u64 << 53) as f64 * (high - low)
    }
}

#[test]
fn random_drags_stay_inside_and_keep_their_shape() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..50_000 {
        let (w, h) = (rng.next(20.0, 5000.0), rng.next(20.0, 5000.0));
        let stage = Stage::new(w, h).unwrap();
        let ratio = (rng.next(0.0, 1.0) > 0.5).then(|| rng.next(0.3, 3.0));
        let min = 4.0;
        let from = stage.drag(
            stage.start(ratio),
            Handle::SouthEast,
            rng.next(-w, 0.0),
            rng.next(-h, 0.0),
            ratio,
            min,
        );
        let handle = Handle::parse(HANDLES[rng.next(0.0, 9.0) as usize]).unwrap();
        let a = stage.drag(from, handle, rng.next(-2.0 * w, 2.0 * w), rng.next(-2.0 * h, 2.0 * h), ratio, min);
        let slack = 1e-6;
        assert!(a.x >= 0.0 && a.y >= 0.0, "{a:?}");
        assert!(a.x + a.width <= w + slack && a.y + a.height <= h + slack, "{a:?} in {w}x{h}");
        assert!(a.width >= min - slack && a.height >= min - slack, "{a:?} is too small");
        if let Some(r) = ratio {
            assert!((a.width / a.height - r).abs() < 1e-6, "{a:?} is not {r}");
        }
        let (px, py, pw, ph) = stage.pixels(a);
        assert!(pw > 0 && ph > 0 && f64::from(px + pw) <= w.floor() && f64::from(py + ph) <= h.floor());
    }
}
