//! Shared test helpers: reading reference dumps and comparing outlines.
#![allow(dead_code)]

use tools_font::{Font, Outline, PathCommand};

/// A reference glyph from a dump.
pub struct RefGlyph {
    pub gid: u16,
    pub advance: i64,
    pub bearing_x: i64,
    pub cbox: [i64; 4],
    pub ops: Vec<(char, Vec<f32>)>,
}

/// A parsed reference dump.
pub struct Dump {
    pub num_glyphs: usize,
    pub units_per_em: u16,
    pub ascender: i64,
    pub descender: i64,
    pub ps_name: String,
    pub glyphs: Vec<RefGlyph>,
    pub cmap: Vec<(u32, u16)>,
    /// Kerning pairs `(left, right, value)` in font units.
    pub kern: Vec<(u16, u16, i64)>,
    /// Font bounding box from `head`.
    pub bbox: [i64; 4],
}

pub fn parse_dump(text: &str) -> Dump {
    let mut d = Dump {
        num_glyphs: 0,
        units_per_em: 0,
        ascender: 0,
        descender: 0,
        ps_name: String::new(),
        glyphs: Vec::new(),
        cmap: Vec::new(),
        kern: Vec::new(),
        bbox: [0; 4],
    };
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("F") => {
                let v: Vec<&str> = parts.collect();
                d.num_glyphs = v[0].parse().unwrap();
                d.units_per_em = v[1].parse().unwrap();
                d.ascender = v[2].parse().unwrap();
                d.descender = v[3].parse().unwrap();
                d.ps_name = v[4].to_string();
            }
            Some("G") => {
                let (head, ops) = line.split_once('|').unwrap_or((line, ""));
                let h: Vec<&str> = head.split_whitespace().collect();
                if h.get(2) == Some(&"ERR") {
                    continue;
                }
                let n = |i: usize| h[i].parse::<i64>().unwrap();
                let mut list = Vec::new();
                let toks: Vec<&str> = ops.split_whitespace().collect();
                let mut i = 0;
                while i < toks.len() {
                    let c = toks[i].chars().next().unwrap();
                    let k = match c {
                        'M' | 'L' => 2,
                        'Q' => 4,
                        'C' => 6,
                        _ => panic!("bad op {c}"),
                    };
                    let args = toks[i + 1..i + 1 + k].iter().map(|t| t.parse::<f32>().unwrap()).collect();
                    list.push((c, args));
                    i += 1 + k;
                }
                d.glyphs.push(RefGlyph {
                    gid: n(1) as u16,
                    advance: n(2),
                    bearing_x: n(3),
                    cbox: [n(4), n(5), n(6), n(7)],
                    ops: list,
                });
            }
            Some("K") => {
                let v: Vec<&str> = parts.collect();
                d.kern.push((v[0].parse().unwrap(), v[1].parse().unwrap(), v[2].parse().unwrap()));
            }
            Some("B") => {
                let v: Vec<i64> = parts.map(|t| t.parse().unwrap()).collect();
                d.bbox = [v[0], v[1], v[2], v[3]];
            }
            Some("U") => {
                let v: Vec<&str> = parts.collect();
                d.cmap.push((v[0].parse().unwrap(), v[1].parse().unwrap()));
            }
            _ => {}
        }
    }
    d
}

/// Contours as (start, segments) where a segment is (op, end-point args).
pub type Contours = Vec<((f32, f32), Vec<(char, Vec<f32>)>)>;

fn close_enough(a: (f32, f32), b: (f32, f32), tol: f32) -> bool {
    (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
}

/// Splits into contours, removes zero-length lines and lines back to the
/// start just before the contour closes, and drops empty contours.
pub fn normalize(ops: &[(char, Vec<f32>)]) -> Contours {
    let mut out: Contours = Vec::new();
    let mut cur = (0.0, 0.0);
    for (c, a) in ops {
        match c {
            'M' => {
                cur = (a[0], a[1]);
                out.push((cur, Vec::new()));
            }
            'Z' => {}
            _ => {
                let end = (a[a.len() - 2], a[a.len() - 1]);
                if *c == 'L' && close_enough(end, cur, 0.0) {
                    continue;
                }
                if out.is_empty() {
                    out.push((cur, Vec::new()));
                }
                out.last_mut().unwrap().1.push((*c, a.clone()));
                cur = end;
            }
        }
    }
    for (start, segs) in out.iter_mut() {
        while let Some((c, a)) = segs.last() {
            if *c == 'L' && close_enough((a[0], a[1]), *start, 0.0) {
                segs.pop();
            } else {
                break;
            }
        }
    }
    out.retain(|c| !c.1.is_empty());
    out
}

pub fn to_ops(o: &Outline) -> Vec<(char, Vec<f32>)> {
    o.commands
        .iter()
        .map(|c| match *c {
            PathCommand::MoveTo(x, y) => ('M', vec![x, y]),
            PathCommand::LineTo(x, y) => ('L', vec![x, y]),
            PathCommand::QuadTo(a, b, x, y) => ('Q', vec![a, b, x, y]),
            PathCommand::CurveTo(a, b, c2, d, x, y) => ('C', vec![a, b, c2, d, x, y]),
            PathCommand::Close => ('Z', vec![]),
        })
        .collect()
}

/// Compares two normalized outlines; returns a description of the first
/// difference.
pub fn compare(mine: &Contours, theirs: &Contours, tol: f32) -> Result<(), String> {
    if mine.len() != theirs.len() {
        return Err(format!("contour count {} vs {}", mine.len(), theirs.len()));
    }
    for (i, (a, b)) in mine.iter().zip(theirs).enumerate() {
        if !close_enough(a.0, b.0, tol) {
            return Err(format!("contour {i} start {:?} vs {:?}", a.0, b.0));
        }
        if a.1.len() != b.1.len() {
            return Err(format!(
                "contour {i} segment count {} vs {}: {:?} vs {:?}",
                a.1.len(),
                b.1.len(),
                a.1,
                b.1
            ));
        }
        for (j, (s, t)) in a.1.iter().zip(&b.1).enumerate() {
            if s.0 != t.0 || s.1.iter().zip(&t.1).any(|(x, y)| (x - y).abs() > tol) {
                return Err(format!("contour {i} segment {j}: {:?} vs {:?}", s, t));
            }
        }
    }
    Ok(())
}

/// Compares every glyph of a font against a dump. Returns the number of
/// glyphs compared.
pub fn check_against_dump(font: &Font, dump: &Dump, tol: f32) -> usize {
    assert_eq!(font.glyph_count() as usize, dump.num_glyphs);
    assert_eq!(font.units_per_em(), dump.units_per_em);
    let mut failures = Vec::new();
    for g in &dump.glyphs {
        let adv = font.advance_width(g.gid) as i64;
        if adv != g.advance {
            failures.push(format!("glyph {} advance {} vs {}", g.gid, adv, g.advance));
        }
        let o = match font.glyph_outline(g.gid) {
            Ok(o) => o,
            Err(e) => {
                failures.push(format!("glyph {} failed: {e}", g.gid));
                continue;
            }
        };
        // The reference rasterizer places a TrueType glyph so that its
        // xMin lands on the hmtx left side bearing; shift to match.
        let mut ops = to_ops(&o);
        if font.kind() == tools_font::OutlineKind::TrueType {
            if let Ok(Some(bb)) = font.glyph_bbox(g.gid) {
                let dx = font.left_side_bearing(g.gid) as f32 - bb.x_min;
                for (c, a) in ops.iter_mut() {
                    if *c != 'Z' {
                        for k in (0..a.len()).step_by(2) {
                            a[k] += dx;
                        }
                    }
                }
            }
        }
        // The reference works in whole font units.
        for (_, a) in ops.iter_mut() {
            for v in a.iter_mut() {
                *v = v.round();
            }
        }
        let o = {
            let mut moved = Outline::new();
            for (c, a) in &ops {
                moved.commands.push(match c {
                    'M' => PathCommand::MoveTo(a[0], a[1]),
                    'L' => PathCommand::LineTo(a[0], a[1]),
                    'Q' => PathCommand::QuadTo(a[0], a[1], a[2], a[3]),
                    'C' => PathCommand::CurveTo(a[0], a[1], a[2], a[3], a[4], a[5]),
                    _ => PathCommand::Close,
                });
            }
            moved
        };
        if let Err(e) = compare(&normalize(&ops), &normalize(&g.ops), tol) {
            failures.push(format!("glyph {}: {e}", g.gid));
        }
        if !g.ops.is_empty() {
            if let Some(cb) = o.control_box() {
                let mine = [cb.x_min, cb.y_min, cb.x_max, cb.y_max];
                if mine.iter().zip(g.cbox).any(|(a, b)| (a - b as f32).abs() > tol + 0.5) {
                    failures.push(format!("glyph {} cbox {:?} vs {:?}", g.gid, mine, g.cbox));
                }
            }
        }
    }
    if let Some(c) = font.cmap() {
        let mine: Vec<(u32, u16)> = c.mappings().into_iter().map(|(ch, g)| (ch as u32, g)).collect();
        let theirs: Vec<(u32, u16)> = dump.cmap.iter().copied().filter(|&(_, g)| (g as usize) < dump.num_glyphs).collect();
        if !c.is_symbol() && mine != theirs {
            let diff: Vec<_> = theirs.iter().filter(|p| !mine.contains(p)).take(5).collect();
            let extra: Vec<_> = mine.iter().filter(|p| !theirs.contains(p)).take(5).collect();
            failures.push(format!(
                "cmap differs: {} vs {} entries, missing {:?} extra {:?}",
                mine.len(),
                theirs.len(),
                diff,
                extra
            ));
        }
    }
    if !failures.is_empty() {
        panic!(
            "{} problems, first ones:\n{}",
            failures.len(),
            failures.iter().take(15).cloned().collect::<Vec<_>>().join("\n")
        );
    }
    dump.glyphs.len()
}

/// One line of `shaping-expected.txt`: a font, options, text and the
/// expected glyphs.
pub struct ShapingCase {
    pub font: String,
    pub options: String,
    pub text: String,
    /// `(glyph, cluster, x_advance, y_advance, x_offset, y_offset)` for each glyph.
    pub expected: Vec<[i64; 6]>,
}

/// Turns `\u{XXXX}` escapes into characters.
pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\\u{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 3..];
        let end = after.find('}').expect("closing brace");
        let cp = u32::from_str_radix(&after[..end], 16).expect("hex code point");
        out.push(char::from_u32(cp).expect("valid character"));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Reads the shaping cases; lines starting with `#` are comments.
pub fn parse_shaping_cases(text: &str) -> Vec<ShapingCase> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        let expected = cols
            .get(3)
            .map(|r| {
                r.split(' ')
                    .filter(|g| !g.is_empty())
                    .map(|g| {
                        let v: Vec<i64> = g.split(',').map(|n| n.parse().expect("number")).collect();
                        [v[0], v[1], v[2], v[3], v[4], v[5]]
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(ShapingCase {
            font: cols[0].to_string(),
            options: cols[1].to_string(),
            text: unescape(cols[2]),
            expected,
        });
    }
    out
}

/// Shaping options written as `dir=rtl,script=deva,lang=mr,feat=-liga`.
pub struct ParsedOptions {
    pub direction: Option<tools_font::Direction>,
    pub script: Option<tools_font::Tag>,
    pub language: Option<tools_font::Tag>,
    pub features: Vec<(tools_font::Tag, bool)>,
}

fn tag_of(s: &str) -> tools_font::Tag {
    let mut b = [b' '; 4];
    for (d, s) in b.iter_mut().zip(s.bytes()) {
        *d = s;
    }
    tools_font::Tag(b)
}

pub fn parse_options(s: &str) -> ParsedOptions {
    let mut p = ParsedOptions {
        direction: None,
        script: None,
        language: None,
        features: Vec::new(),
    };
    for opt in s.split(',').filter(|o| !o.is_empty() && *o != "-") {
        let (k, v) = opt.split_once('=').expect("key=value");
        match k {
            "dir" => {
                p.direction = Some(if v == "rtl" {
                    tools_font::Direction::Rtl
                } else {
                    tools_font::Direction::Ltr
                })
            }
            "script" => p.script = Some(tag_of(v)),
            "lang" => p.language = Some(tag_of(v)),
            "feat" => p.features.push((tag_of(v.trim_start_matches(['+', '-'])), !v.starts_with('-'))),
            _ => panic!("unknown option {k}"),
        }
    }
    p
}

impl ParsedOptions {
    pub fn options(&self) -> tools_font::ShapeOptions<'_> {
        tools_font::ShapeOptions {
            script: self.script,
            language: self.language,
            direction: self.direction,
            features: &self.features,
        }
    }
}
