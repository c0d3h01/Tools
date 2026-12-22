//! Lookup tests on hand-built tables: every GSUB and GPOS lookup type, the
//! lookup flags, nesting and the limits, on a real font whose layout tables
//! are replaced by small ones written here.

use super::{Direction, ShapeOptions, ShapedGlyph};
use crate::font::Font;
use crate::sfnt::Tag;
use crate::writer::build_sfnt;

const CALADEA: &[u8] = include_bytes!("../../tests/data/caladea-regular.ttf");

/// A field of a table being assembled.
enum F {
    /// A 16-bit value.
    U(u16),
    /// A signed 16-bit value.
    I(i16),
    /// A 16-bit offset to a child table, placed after this table.
    O(Vec<u8>),
    /// A 32-bit offset to a child table.
    O32(Vec<u8>),
}
use F::{I, O, O32, U};

/// Assembles a table: the fields, then each child table in order.
fn t(fields: Vec<F>) -> Vec<u8> {
    let head: usize = fields.iter().map(|f| if matches!(f, O32(_)) { 4 } else { 2 }).sum();
    let mut out = Vec::new();
    let mut tail: Vec<u8> = Vec::new();
    for f in fields {
        match f {
            U(v) => out.extend(v.to_be_bytes()),
            I(v) => out.extend(v.to_be_bytes()),
            O(child) => {
                out.extend(u16::try_from(head + tail.len()).unwrap().to_be_bytes());
                tail.extend(child);
            }
            O32(child) => {
                out.extend(u32::try_from(head + tail.len()).unwrap().to_be_bytes());
                tail.extend(child);
            }
        }
    }
    out.extend(tail);
    out
}

fn us(v: &[u16]) -> Vec<F> {
    v.iter().map(|&x| U(x)).collect()
}

/// Coverage format 1; `glyphs` must be sorted.
fn cov(glyphs: &[u16]) -> Vec<u8> {
    let mut f = vec![U(1), U(glyphs.len() as u16)];
    f.extend(us(glyphs));
    t(f)
}

/// Coverage format 2 with one range.
fn cov_range(first: u16, last: u16) -> Vec<u8> {
    t(vec![U(2), U(1), U(first), U(last), U(0)])
}

/// Class definition format 2, one range per glyph.
fn classes(pairs: &[(u16, u16)]) -> Vec<u8> {
    let mut p = pairs.to_vec();
    p.sort_unstable();
    let mut f = vec![U(2), U(p.len() as u16)];
    for (g, c) in p {
        f.extend([U(g), U(g), U(c)]);
    }
    t(f)
}

fn anchor(x: i16, y: i16) -> Vec<u8> {
    t(vec![U(1), I(x), I(y)])
}

struct Lookup {
    kind: u16,
    flag: u16,
    mark_set: Option<u16>,
    subtables: Vec<Vec<u8>>,
}

fn lk(kind: u16, flag: u16, subtables: Vec<Vec<u8>>) -> Lookup {
    Lookup {
        kind,
        flag,
        mark_set: None,
        subtables,
    }
}

/// A GSUB or GPOS table with one script (`DFLT`), whose default language
/// system enables `feature`, made of the lookups in `active`.
fn layout(feature: &[u8; 4], active: &[u16], lookups: Vec<Lookup>) -> Vec<u8> {
    let langsys = t(vec![U(0), U(0xFFFF), U(1), U(0)]);
    let script = t(vec![O(langsys), U(0)]);
    let scripts = t(vec![U(1), U(0x4446), U(0x4C54), O(script)]);
    let mut feat = vec![U(0), U(active.len() as u16)];
    feat.extend(us(active));
    let ft = |i: usize| u16::from_be_bytes([feature[i], feature[i + 1]]);
    let features = t(vec![U(1), U(ft(0)), U(ft(2)), O(t(feat))]);
    let mut list = vec![U(lookups.len() as u16)];
    for l in lookups {
        let flag = l.flag | if l.mark_set.is_some() { 0x10 } else { 0 };
        let mut f = vec![U(l.kind), U(flag), U(l.subtables.len() as u16)];
        f.extend(l.subtables.into_iter().map(O));
        if let Some(s) = l.mark_set {
            f.push(U(s));
        }
        list.push(O(t(f)));
    }
    t(vec![U(1), U(0), O(scripts), O(features), O(t(list))])
}

/// GDEF with glyph classes, mark attachment classes and mark glyph sets.
fn gdef(glyph_classes: &[(u16, u16)], attach_classes: &[(u16, u16)], sets: &[&[u16]]) -> Vec<u8> {
    let attach = if attach_classes.is_empty() {
        U(0)
    } else {
        O(classes(attach_classes))
    };
    let mark_sets = if sets.is_empty() {
        U(0)
    } else {
        let mut f = vec![U(1), U(sets.len() as u16)];
        f.extend(sets.iter().map(|s| O32(cov(s))));
        O(t(f))
    };
    t(vec![U(1), U(2), O(classes(glyph_classes)), U(0), U(0), attach, mark_sets])
}

/// Caladea with its layout tables replaced.
fn font_with(gsub: Option<Vec<u8>>, gpos: Option<Vec<u8>>, gdef: Option<Vec<u8>>) -> Vec<u8> {
    let font = Font::parse(CALADEA).unwrap();
    let skip = [Tag::new(b"GSUB"), Tag::new(b"GPOS"), Tag::new(b"GDEF")];
    let mut tables: Vec<(Tag, Vec<u8>)> = font
        .table_records()
        .iter()
        .filter(|r| !skip.contains(&r.tag))
        .map(|r| (r.tag, font.table(r.tag).unwrap().to_vec()))
        .collect();
    for (tag, data) in [(b"GSUB", gsub), (b"GPOS", gpos), (b"GDEF", gdef)] {
        if let Some(d) = data {
            tables.push((Tag::new(tag), d));
        }
    }
    build_sfnt(0x0001_0000, tables).unwrap()
}

fn g(c: char) -> u16 {
    Font::parse(CALADEA).unwrap().glyph_index(c).unwrap()
}

fn adv(glyph: u16) -> i32 {
    i32::from(Font::parse(CALADEA).unwrap().advance_width(glyph))
}

fn shape_dir(data: &[u8], text: &str, direction: Option<Direction>) -> Vec<ShapedGlyph> {
    let font = Font::parse(data).unwrap();
    font.shape(
        text,
        &ShapeOptions {
            direction,
            ..ShapeOptions::default()
        },
    )
    .unwrap()
}

fn shape(data: &[u8], text: &str) -> Vec<ShapedGlyph> {
    shape_dir(data, text, None)
}

fn ids(s: &[ShapedGlyph]) -> Vec<u16> {
    s.iter().map(|x| x.glyph).collect()
}

fn clusters(s: &[ShapedGlyph]) -> Vec<usize> {
    s.iter().map(|x| x.cluster).collect()
}

/// The glyphs a font without layout tables gives the text.
fn plain(text: &str) -> Vec<u16> {
    ids(&shape(&font_with(None, None, None), text))
}

fn gsub(lookups: Vec<Lookup>) -> Vec<u8> {
    let active: Vec<u16> = (0..lookups.len() as u16).collect();
    layout(b"ccmp", &active, lookups)
}

fn letter_classes() -> Vec<(u16, u16)> {
    let mut c: Vec<(u16, u16)> = ('a'..='z').map(|ch| (g(ch), 1)).collect();
    c.push((g('\u{0300}'), 3));
    c.push((g('\u{0301}'), 3));
    c
}

/// Letters are bases and the two combining accents are marks.
fn basic_gdef() -> Vec<u8> {
    gdef(&letter_classes(), &[], &[])
}

fn ligature_subst(first: u16, rest: &[u16], lig: u16) -> Vec<u8> {
    let mut l = vec![U(lig), U(rest.len() as u16 + 1)];
    l.extend(us(rest));
    t(vec![U(1), O(cov(&[first])), U(1), O(t(vec![U(1), O(t(l))]))])
}

fn single_subst(from: u16, to: u16) -> Vec<u8> {
    t(vec![U(2), O(cov(&[from])), U(1), U(to)])
}

#[test]
fn single_substitution() {
    let (a, b, c) = (g('a'), g('b'), g('c'));
    // Format 1 adds a delta, format 2 lists the substitutes.
    let f1 = t(vec![U(1), O(cov(&[a])), I((b as i16) - (a as i16))]);
    let f2 = t(vec![U(2), O(cov(&[b, c])), U(2), U(c), U(a)]);
    let font = font_with(Some(gsub(vec![lk(1, 0, vec![f1])])), None, None);
    assert_eq!(ids(&shape(&font, "abc")), vec![b, b, c]);
    let font = font_with(Some(gsub(vec![lk(1, 0, vec![f2])])), None, None);
    assert_eq!(ids(&shape(&font, "abc")), vec![a, c, a]);
    // The delta wraps around.
    let wrap = t(vec![U(1), O(cov(&[a])), I(-(a as i16) - 1)]);
    let font = font_with(Some(gsub(vec![lk(1, 0, vec![wrap])])), None, None);
    assert_eq!(ids(&shape(&font, "a")), vec![0xFFFF]);
    // The first subtable that applies wins.
    let font = font_with(Some(gsub(vec![lk(1, 0, vec![single_subst(a, c), single_subst(a, b)])])), None, None);
    assert_eq!(ids(&shape(&font, "a")), vec![c]);
}

#[test]
fn multiple_and_alternate_substitution() {
    let (a, b, c, x) = (g('a'), g('b'), g('c'), g('x'));
    let seq = |glyphs: &[u16]| {
        let mut f = vec![U(glyphs.len() as u16)];
        f.extend(us(glyphs));
        t(f)
    };
    // a -> x b c; b -> nothing.
    let multi = t(vec![U(1), O(cov(&[a, b])), U(2), O(seq(&[x, b, c])), O(seq(&[]))]);
    let font = font_with(Some(gsub(vec![lk(2, 0, vec![multi])])), None, None);
    let s = shape(&font, "ab");
    assert_eq!(ids(&s), vec![x, b, c]);
    assert_eq!(clusters(&s), vec![0, 0, 0]);
    // Alternates: the first one is used.
    let alt = t(vec![U(1), O(cov(&[a])), U(1), O(seq(&[c, x]))]);
    let font = font_with(Some(gsub(vec![lk(3, 0, vec![alt])])), None, None);
    assert_eq!(ids(&shape(&font, "aa")), vec![c, c]);
}

#[test]
fn ligature_substitution() {
    let (f, i, l, z) = (g('f'), g('i'), g('l'), g('z'));
    let acute = g('\u{0301}');
    let font = font_with(
        Some(gsub(vec![lk(4, 0, vec![ligature_subst(f, &[f, i], z)])])),
        None,
        Some(basic_gdef()),
    );
    let s = shape(&font, "affib");
    assert_eq!(ids(&s), vec![g('a'), z, g('b')]);
    assert_eq!(clusters(&s), vec![0, 1, 4]);
    // An incomplete sequence is left alone.
    assert_eq!(ids(&shape(&font, "ffl")), vec![f, f, l]);
    // A mark in between blocks the ligature unless the lookup ignores marks.
    assert_eq!(ids(&shape(&font, "ff\u{0301}i")), vec![f, f, acute, i]);
    let font = font_with(
        Some(gsub(vec![lk(4, 8, vec![ligature_subst(f, &[f, i], z)])])),
        None,
        Some(basic_gdef()),
    );
    let s = shape(&font, "ff\u{0301}i");
    assert_eq!(ids(&s), vec![z, acute]);
    assert_eq!(clusters(&s), vec![0, 0]);
}

#[test]
fn lookup_flags() {
    let (a, b, c, d, x, y) = (g('a'), g('b'), g('c'), g('d'), g('x'), g('y'));
    let (grave, acute) = (g('\u{0300}'), g('\u{0301}'));
    // The grave is in mark attachment class 1 and the only member of mark
    // set 0; the acute is in attachment class 2.
    let gd = gdef(&letter_classes(), &[(grave, 1), (acute, 2)], &[&[grave]]);
    // The lookup joins b and c (no precomposed b with an accent exists, so
    // the accents stay separate characters).
    let run = |flag: u16, mark_set: Option<u16>, text: &str| {
        let l = Lookup {
            kind: 4,
            flag,
            mark_set,
            subtables: vec![ligature_subst(b, &[c], x)],
        };
        ids(&shape(&font_with(Some(gsub(vec![l])), None, Some(gd.clone())), text))
    };
    assert_eq!(run(0, None, "b\u{0300}c"), vec![b, grave, c]);
    // Ignore marks.
    assert_eq!(run(0x8, None, "b\u{0300}c"), vec![x, grave]);
    // A mark attachment type skips the marks of other classes.
    assert_eq!(run(0x100, None, "b\u{0301}c"), vec![x, acute]);
    assert_eq!(run(0x100, None, "b\u{0300}c"), vec![b, grave, c]);
    // A mark filtering set skips the marks outside the set.
    assert_eq!(run(0, Some(0), "b\u{0301}c"), vec![x, acute]);
    assert_eq!(run(0, Some(0), "b\u{0300}c"), vec![b, grave, c]);
    // Ignoring base glyphs: the lookup does not even start on b.
    assert_eq!(run(0x2, None, "bc"), vec![b, c]);
    // Ignoring ligatures: lookup 0 makes "bc" into y; lookup 1 joins a and
    // d, skipping y only when GDEF calls it a ligature.
    let lookups = || {
        vec![
            lk(4, 0, vec![ligature_subst(b, &[c], y)]),
            lk(4, 0x4, vec![ligature_subst(a, &[d], x)]),
        ]
    };
    let font = font_with(Some(gsub(lookups())), None, Some(basic_gdef()));
    assert_eq!(ids(&shape(&font, "abcd")), vec![a, y, d]);
    let mut cl: Vec<(u16, u16)> = letter_classes().into_iter().filter(|&(gl, _)| gl != y).collect();
    cl.push((y, 2));
    let font = font_with(Some(gsub(lookups())), None, Some(gdef(&cl, &[], &[])));
    let s = shape(&font, "abcd");
    assert_eq!(ids(&s), vec![x, y]);
    assert_eq!(clusters(&s), vec![0, 0]);
}

#[test]
fn context_substitution_formats() {
    let (a, b, c, x, y) = (g('a'), g('b'), g('c'), g('x'), g('y'));
    // Lookup 0 applies lookup 1 (a -> x) at position 0 and lookup 2
    // (b -> y) at position 1 of the context "a b c".
    let f1 = {
        let rule = t(vec![U(3), U(2), U(b), U(c), U(0), U(1), U(1), U(2)]);
        t(vec![U(1), O(cov(&[a])), U(1), O(t(vec![U(1), O(rule)]))])
    };
    let f2 = {
        // Classes: a 1, b 2, c 3.
        let rule = t(vec![U(3), U(2), U(2), U(3), U(0), U(1), U(1), U(2)]);
        t(vec![
            U(2),
            O(cov(&[a])),
            O(classes(&[(a, 1), (b, 2), (c, 3)])),
            U(2),
            U(0),
            O(t(vec![U(1), O(rule)])),
        ])
    };
    let f3 = t(vec![
        U(3),
        U(3),
        U(2),
        O(cov(&[a])),
        O(cov(&[b])),
        O(cov(&[c])),
        U(0),
        U(1),
        U(1),
        U(2),
    ]);
    for sub in [f1, f2, f3] {
        let lookups = vec![
            lk(5, 0, vec![sub]),
            lk(1, 0, vec![single_subst(a, x)]),
            lk(1, 0, vec![single_subst(b, y)]),
        ];
        let font = font_with(Some(layout(b"ccmp", &[0], lookups)), None, None);
        assert_eq!(ids(&shape(&font, "abcab")), vec![x, y, c, a, b]);
    }
}

#[test]
fn chain_context_substitution_formats() {
    let (a, b, c, x) = (g('a'), g('b'), g('c'), g('x'));
    // "b" becomes x only after "a" and before "c".
    let f1 = {
        let rule = t(vec![U(1), U(a), U(1), U(1), U(c), U(1), U(0), U(1)]);
        t(vec![U(1), O(cov(&[b])), U(1), O(t(vec![U(1), O(rule)]))])
    };
    let f2 = {
        let cd = || classes(&[(a, 1), (b, 2), (c, 3)]);
        let rule = t(vec![U(1), U(1), U(1), U(1), U(3), U(1), U(0), U(1)]);
        t(vec![
            U(2),
            O(cov(&[b])),
            O(cd()),
            O(cd()),
            O(cd()),
            U(3),
            U(0),
            U(0),
            O(t(vec![U(1), O(rule)])),
        ])
    };
    let f3 = t(vec![
        U(3),
        U(1),
        O(cov(&[a])),
        U(1),
        O(cov(&[b])),
        U(1),
        O(cov(&[c])),
        U(1),
        U(0),
        U(1),
    ]);
    for sub in [f1, f2, f3] {
        let font = font_with(
            Some(layout(b"ccmp", &[0], vec![lk(6, 0, vec![sub]), lk(1, 0, vec![single_subst(b, x)])])),
            None,
            None,
        );
        assert_eq!(ids(&shape(&font, "abc bc ab abcb")), plain("axc bc ab axcb"));
    }
}

#[test]
fn extension_and_reverse_chaining() {
    let (a, b, c, x) = (g('a'), g('b'), g('c'), g('x'));
    let ext = t(vec![U(1), U(1), O32(single_subst(a, x))]);
    let font = font_with(Some(gsub(vec![lk(7, 0, vec![ext])])), None, None);
    assert_eq!(ids(&shape(&font, "ab")), vec![x, b]);
    // Reverse chaining runs from the end: each a before a c becomes c, so a
    // run of a's before a c all change.
    let rev = t(vec![U(1), O(cov(&[a])), U(0), U(1), O(cov(&[c])), U(1), U(c)]);
    let font = font_with(Some(gsub(vec![lk(8, 0, vec![rev])])), None, None);
    assert_eq!(ids(&shape(&font, "aaac ab")), plain("cccc ab"));
}

#[test]
fn nesting_and_growth_are_bounded() {
    let a = g('a');
    // A context lookup that calls itself.
    let me = t(vec![U(3), U(1), U(1), O(cov(&[a])), U(0), U(0)]);
    let font = font_with(Some(gsub(vec![lk(5, 0, vec![me])])), None, None);
    assert_eq!(ids(&shape(&font, "aaa")), vec![a, a, a]);
    // Each a becomes two, forty times over at each position: the buffer
    // would grow without end, so it stops at its cap.
    let double = t(vec![U(1), O(cov(&[a])), U(1), O(t(vec![U(2), U(a), U(a)]))]);
    let mut fields = vec![U(3), U(1), U(40), O(cov(&[a]))];
    for _ in 0..40 {
        fields.extend([U(0), U(1)]);
    }
    let font = font_with(
        Some(layout(b"ccmp", &[0], vec![lk(5, 0, vec![t(fields)]), lk(2, 0, vec![double])])),
        None,
        None,
    );
    let s = shape(&font, &"a".repeat(64));
    assert!(s.len() > 64 && s.len() <= 8192);
    assert!(s.iter().all(|x| x.glyph == a));
}

fn gpos(feature: &[u8; 4], lookups: Vec<Lookup>) -> Vec<u8> {
    let active: Vec<u16> = (0..lookups.len() as u16).collect();
    layout(feature, &active, lookups)
}

#[test]
fn single_and_pair_positioning() {
    let (a, b, c, v) = (g('a'), g('b'), g('c'), g('v'));
    // Format 1: one value for all; format 2: one per glyph. Value format 5
    // is x placement and x advance.
    let f1 = t(vec![U(1), O(cov(&[a])), U(5), I(10), I(20)]);
    let f2 = t(vec![U(2), O(cov(&[b, c])), U(5), U(2), I(-5), I(0), I(0), I(-30)]);
    let font = font_with(None, Some(gpos(b"dist", vec![lk(1, 0, vec![f1, f2])])), None);
    let s = shape(&font, "abc");
    let got: Vec<(i32, i32)> = s.iter().map(|x| (x.x_offset, x.x_advance)).collect();
    assert_eq!(got, vec![(10, adv(a) + 20), (-5, adv(b)), (0, adv(c) - 30)]);
    // Pair format 1: a then v; format 2 by classes: b or c then v, with a
    // value for the second glyph too.
    let p1 = t(vec![U(1), O(cov(&[a])), U(4), U(0), U(1), O(t(vec![U(1), U(v), I(-50)]))]);
    let mut p2 = vec![
        U(2),
        O(cov(&[b, c])),
        U(4),
        U(1),
        O(classes(&[(b, 1), (c, 1)])),
        O(classes(&[(v, 1)])),
        U(2),
        U(2),
    ];
    // Records [class1][class2] = (advance of first, placement of second).
    p2.extend([I(0), I(0), I(0), I(0), I(0), I(0), I(-40), I(7)]);
    let font = font_with(None, Some(gpos(b"kern", vec![lk(2, 0, vec![p1, t(p2)])])), None);
    let s = shape(&font, "avcvva");
    let got: Vec<(i32, i32)> = s.iter().map(|x| (x.x_offset, x.x_advance)).collect();
    assert_eq!(
        got,
        vec![
            (0, adv(a) - 50),
            (0, adv(v)),
            (0, adv(c) - 40),
            (7, adv(v)),
            (0, adv(v)),
            (0, adv(a))
        ]
    );
}

#[test]
fn cursive_attachment() {
    let (a, b) = (g('a'), g('b'));
    // Each glyph enters at (0, 0) and exits at (advance, 100): each glyph
    // is raised to the previous one's exit.
    let exit = |gl: u16| anchor(adv(gl) as i16, 100);
    let sub = t(vec![
        U(1),
        O(cov(&[a, b])),
        U(2),
        O(anchor(0, 0)),
        O(exit(a)),
        O(anchor(0, 0)),
        O(exit(b)),
    ]);
    let font = font_with(None, Some(gpos(b"curs", vec![lk(3, 0, vec![sub])])), None);
    let s = shape(&font, "ab");
    let got: Vec<(i32, i32)> = s.iter().map(|x| (x.x_advance, x.y_offset)).collect();
    assert_eq!(got, vec![(adv(a), 0), (adv(b), 100)]);
    let s = shape(&font, "aba");
    assert_eq!(s.iter().map(|x| x.y_offset).collect::<Vec<_>>(), vec![0, 100, 200]);
    // Right to left the glyphs come out reversed, and the chain is the same
    // in visual order.
    let s = shape_dir(&font, "abb", Some(Direction::Rtl));
    assert_eq!(ids(&s), vec![b, b, a]);
    assert_eq!(clusters(&s), vec![2, 1, 0]);
    assert_eq!(s.iter().map(|x| x.y_offset).collect::<Vec<_>>(), vec![0, 100, 200]);
}

#[test]
fn mark_positioning() {
    let (b, f, z) = (g('b'), g('f'), g('z'));
    let (grave, acute) = (g('\u{0300}'), g('\u{0301}'));
    let mut marks = vec![grave, acute];
    marks.sort_unstable();
    // Both accents are mark class 0, anchored at (0, 500).
    let mark_array = || t(vec![U(2), U(0), O(anchor(0, 500)), U(0), O(anchor(0, 500))]);
    let mark_base = || {
        t(vec![
            U(1),
            O(cov(&marks)),
            O(cov(&[b])),
            U(1),
            O(mark_array()),
            O(t(vec![U(1), O(anchor(200, 700))])),
        ])
    };
    let font = font_with(None, Some(gpos(b"mark", vec![lk(4, 0, vec![mark_base()])])), Some(basic_gdef()));
    let s = shape(&font, "b\u{0300}");
    assert_eq!(ids(&s), vec![b, grave]);
    assert_eq!((s[1].x_advance, s[1].x_offset, s[1].y_offset), (0, 200 - adv(b), 200));
    // Mark to mark: the acute stacks on the grave.
    let mark2_array = t(vec![U(1), O(anchor(0, 900))]);
    let mark_mark = t(vec![
        U(1),
        O(cov(&[acute])),
        O(cov(&[grave])),
        U(1),
        O(t(vec![U(1), U(0), O(anchor(0, 500))])),
        O(mark2_array),
    ]);
    let lookups = vec![lk(4, 0, vec![mark_base()]), lk(6, 0, vec![mark_mark])];
    let font = font_with(None, Some(gpos(b"mark", lookups)), Some(basic_gdef()));
    let s = shape(&font, "b\u{0300}\u{0301}");
    let got: Vec<(i32, i32)> = s.iter().map(|x| (x.x_offset, x.y_offset)).collect();
    assert_eq!(got, vec![(0, 0), (200 - adv(b), 200), (200 - adv(b), 600)]);
    // Mark to ligature: "ff" becomes z with two components; an accent after
    // it goes on the second component.
    let mut cl: Vec<(u16, u16)> = letter_classes().into_iter().filter(|&(gl, _)| gl != z).collect();
    cl.push((z, 2));
    let lig_attach = t(vec![U(2), O(anchor(100, 700)), O(anchor(400, 700))]);
    let mark_lig = t(vec![
        U(1),
        O(cov(&marks)),
        O(cov(&[z])),
        U(1),
        O(mark_array()),
        O(t(vec![U(1), O(lig_attach)])),
    ]);
    let font = font_with(
        Some(gsub(vec![lk(4, 0, vec![ligature_subst(f, &[f], z)])])),
        Some(gpos(b"mark", vec![lk(5, 0, vec![mark_lig])])),
        Some(gdef(&cl, &[], &[])),
    );
    let s = shape(&font, "ff\u{0300}");
    assert_eq!(ids(&s), vec![z, grave]);
    assert_eq!((s[1].x_offset, s[1].y_offset), (400 - adv(z), 200));
}

#[test]
fn context_positioning_and_extension() {
    let (a, b) = (g('a'), g('b'));
    // Lookup 1 moves b up by 300; lookup 0 calls it for a b after an a,
    // through an extension subtable.
    let raise = || t(vec![U(1), O(cov(&[b])), U(2), I(300)]);
    let chain = t(vec![U(3), U(1), O(cov(&[a])), U(1), O(cov(&[b])), U(0), U(1), U(0), U(1)]);
    let ext = t(vec![U(1), U(8), O32(chain)]);
    let font = font_with(
        None,
        Some(layout(b"dist", &[0], vec![lk(9, 0, vec![ext]), lk(1, 0, vec![raise()])])),
        None,
    );
    let s = shape(&font, "abb");
    assert_eq!(s.iter().map(|x| x.y_offset).collect::<Vec<_>>(), vec![0, 300, 0]);
    // A context rule (type 7, format 3) over "a b".
    let ctx = t(vec![U(3), U(2), U(1), O(cov(&[a])), O(cov(&[b])), U(1), U(1)]);
    let font = font_with(
        None,
        Some(layout(b"dist", &[0], vec![lk(7, 0, vec![ctx]), lk(1, 0, vec![raise()])])),
        None,
    );
    let s = shape(&font, "abb");
    assert_eq!(s.iter().map(|x| x.y_offset).collect::<Vec<_>>(), vec![0, 300, 0]);
}

#[test]
fn coverage_ranges() {
    let (a, z) = (g('a'), g('z'));
    let range = t(vec![U(1), O(cov_range(a, z)), I(1)]);
    let font = font_with(Some(gsub(vec![lk(1, 0, vec![range])])), None, None);
    assert_eq!(ids(&shape(&font, "ab")), vec![a + 1, g('b') + 1]);
}

/// A small random number generator for the stress tests.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Layout tables with a valid header and script list and random lookups,
/// so the lookup code sees garbage of every type.
fn random_layout(rng: &mut Rng, gpos: bool) -> Vec<u8> {
    let count = 1 + (rng.next() % 6) as usize;
    let lookups: Vec<Lookup> = (0..count)
        .map(|_| {
            let kind = 1 + (rng.next() % if gpos { 9 } else { 8 }) as u16;
            let flag = (rng.next() & 0xFF0F) as u16;
            let mark_set = rng.next().is_multiple_of(4).then(|| (rng.next() % 3) as u16);
            let subtables = (0..1 + rng.next() % 3)
                .map(|_| {
                    let n = (rng.next() % 64) as usize;
                    // Small values make offsets and counts point inside.
                    (0..n).flat_map(|_| ((rng.next() % 40) as u16).to_be_bytes()).collect()
                })
                .collect();
            Lookup {
                kind,
                flag,
                mark_set,
                subtables,
            }
        })
        .collect();
    let active: Vec<u16> = (0..count as u16).collect();
    layout(if gpos { b"kern" } else { b"ccmp" }, &active, lookups)
}

#[test]
fn random_tables_never_fail() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let texts = ["abc", "ffi a\u{0300}b", "سلام", "क्षत्रिय", "aaaaaaaaaaaaaaaaaaaa"];
    for round in 0..300 {
        let gs = random_layout(&mut rng, false);
        let gp = random_layout(&mut rng, true);
        let gd: Vec<u8> = (0..rng.next() % 48)
            .flat_map(|_| ((rng.next() % 30) as u16).to_be_bytes())
            .collect();
        let font = font_with(Some(gs), Some(gp), Some(gd));
        let text = texts[round % texts.len()];
        let s = shape(&font, text);
        assert!(s.iter().all(|x| x.cluster < text.len()));
    }
}

#[test]
fn truncated_tables_never_fail() {
    let (a, b, c) = (g('a'), g('b'), g('c'));
    let chain = t(vec![
        U(3),
        U(1),
        O(cov(&[a])),
        U(1),
        O(cov(&[b])),
        U(1),
        O(cov(&[c])),
        U(1),
        U(0),
        U(0),
    ]);
    let full = gsub(vec![lk(4, 8, vec![ligature_subst(a, &[b], c)]), lk(6, 0, vec![chain])]);
    let gd = basic_gdef();
    for cut in 0..full.len() {
        let font = font_with(
            Some(full[..cut].to_vec()),
            Some(full[..cut].to_vec()),
            Some(gd[..cut.min(gd.len())].to_vec()),
        );
        let _ = shape(&font, "abc a\u{0300}b");
    }
}
