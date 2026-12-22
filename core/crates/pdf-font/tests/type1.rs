//! The Type 1 interpreter against outlines dumped by an independent
//! rasterizer library (`tests/oracle/t1dump.c`).

use tools_font::{Outline, PathCommand};
use tools_pdf_font::type1::Type1Font;

const PFB: &[u8] = include_bytes!("data/charter-regular.pfb");
const DUMP: &str = include_str!("data/charter-regular.dump.txt");

/// The outline as the dump writes it: contours closed by an explicit
/// segment back to their start, coordinates rounded to font units.
fn normalise(o: &Outline) -> Vec<(char, Vec<i64>)> {
    let mut out = Vec::new();
    let mut start = (0.0f32, 0.0f32);
    let mut last = (0.0f32, 0.0f32);
    let mut open = false;
    let r = |v: f32| v.round() as i64;
    let close = |out: &mut Vec<(char, Vec<i64>)>, start: (f32, f32), last: (f32, f32)| {
        if (r(start.0), r(start.1)) != (r(last.0), r(last.1)) {
            out.push(('L', vec![r(start.0), r(start.1)]));
        }
    };
    for c in &o.commands {
        match *c {
            PathCommand::MoveTo(x, y) => {
                if open {
                    close(&mut out, start, last);
                }
                out.push(('M', vec![r(x), r(y)]));
                start = (x, y);
                last = (x, y);
                open = true;
            }
            PathCommand::LineTo(x, y) => {
                out.push(('L', vec![r(x), r(y)]));
                last = (x, y);
            }
            PathCommand::QuadTo(a, b, x, y) => {
                out.push(('Q', vec![r(a), r(b), r(x), r(y)]));
                last = (x, y);
            }
            PathCommand::CurveTo(a, b, c2, d, x, y) => {
                out.push(('C', vec![r(a), r(b), r(c2), r(d), r(x), r(y)]));
                last = (x, y);
            }
            PathCommand::Close => {
                if open {
                    close(&mut out, start, last);
                }
                open = false;
            }
        }
    }
    if open {
        close(&mut out, start, last);
    }
    out
}

fn parse_path(s: &str) -> Vec<(char, Vec<i64>)> {
    let mut out = Vec::new();
    let mut it = s.split_whitespace().peekable();
    while let Some(op) = it.next() {
        let n = match op {
            "M" | "L" => 2,
            "Q" => 4,
            "C" => 6,
            _ => panic!("bad op {op}"),
        };
        let v: Vec<i64> = (0..n).map(|_| it.next().unwrap().parse().unwrap()).collect();
        out.push((op.chars().next().unwrap(), v));
    }
    out
}

#[test]
fn charter_matches_reference_outlines() {
    let font = Type1Font::parse(PFB).unwrap();
    assert_eq!(font.font_name(), Some("CharterBT-Roman"));
    assert_eq!(font.font_matrix(), [0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
    let mut lines = DUMP.lines();
    let head: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(head[1].parse::<usize>().unwrap(), font.glyph_count());
    let mut checked = 0;
    let mut mismatches = Vec::new();
    for line in lines {
        let (meta, path) = line.split_once('|').unwrap();
        let f: Vec<&str> = meta.split_whitespace().collect();
        let name = f[1];
        let advance: f64 = f[2].parse().unwrap();
        let g = font.glyph_index(name).unwrap_or_else(|| panic!("glyph {name} missing"));
        let mut o = Outline::new();
        let w = font.outline(g, &mut o).unwrap();
        assert!((w - advance).abs() <= 0.5, "{name}: advance {w} vs {advance}");
        let want = parse_path(path);
        let got = normalise(&o);
        let close = want.len() == got.len()
            && want
                .iter()
                .zip(&got)
                .all(|(a, b)| a.0 == b.0 && a.1.iter().zip(&b.1).all(|(x, y)| (x - y).abs() <= 1));
        if !close {
            mismatches.push(name.to_string());
        }
        checked += 1;
    }
    assert_eq!(checked, 229);
    assert!(mismatches.is_empty(), "{} glyphs differ: {:?}", mismatches.len(), mismatches);
}

/// Development check against every `.pfb` in `TOOLS_T1_DIR` with dumps
/// beside them (`name.dump`), made by `tests/oracle/t1dump.c`.
#[test]
#[ignore]
fn system_fonts_match_reference_outlines() {
    let Ok(dir) = std::env::var("TOOLS_T1_DIR") else { return };
    for entry in std::fs::read_dir(&dir).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().is_none_or(|e| e != "pfb") {
            continue;
        }
        let data = std::fs::read(&p).unwrap();
        let dump = std::fs::read_to_string(p.with_extension("dump")).unwrap();
        let font = match Type1Font::parse(&data) {
            Ok(f) => f,
            Err(e) => {
                println!("{}: {e}", p.display());
                continue;
            }
        };
        let (mut bad, mut n) = (Vec::new(), 0);
        for line in dump.lines().skip(1) {
            let (meta, path) = line.split_once('|').unwrap();
            let f: Vec<&str> = meta.split_whitespace().collect();
            let Some(g) = font.glyph_index(f[1]) else {
                bad.push(format!("{} missing", f[1]));
                continue;
            };
            let mut o = Outline::new();
            let w = font.outline(g, &mut o).unwrap();
            // The reference applies a slanted font matrix, scaled to units.
            let m = font.font_matrix();
            for c in o.commands.iter_mut() {
                let t = |x: &mut f32, y: &mut f32| *x += (m[2] / m[3]) as f32 * *y;
                match c {
                    PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => t(x, y),
                    PathCommand::CurveTo(a, b, c2, d, x, y) => {
                        t(a, b);
                        t(c2, d);
                        t(x, y)
                    }
                    _ => {}
                }
            }
            let want = parse_path(path);
            let got = normalise(&o);
            let ok = (w - f[2].parse::<f64>().unwrap()).abs() <= 0.5
                && want.len() == got.len()
                && want
                    .iter()
                    .zip(&got)
                    .all(|(a, b)| a.0 == b.0 && a.1.iter().zip(&b.1).all(|(x, y)| (x - y).abs() <= 1));
            if !ok {
                bad.push(f[1].to_string());
            }
            n += 1;
        }
        println!("{}: {n} glyphs, {} differ {:?}", p.display(), bad.len(), &bad[..bad.len().min(8)]);
    }
}
