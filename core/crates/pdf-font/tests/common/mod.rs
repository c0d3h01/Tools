//! Helpers shared by the integration tests: fixtures and a small PDF
//! builder on top of `tools-pdf`.

#![allow(dead_code)]

use std::path::PathBuf;

use tools_font::{Font, Outline, PathCommand, Tag};
use tools_pdf::{Dict, Document, ObjRef, Object, Rect, Stream};

pub fn data(name: &str) -> Vec<u8> {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "data", name].iter().collect();
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn dict<const N: usize>(pairs: [(&str, Object); N]) -> Dict {
    Dict::from_pairs(pairs)
}

pub fn name(n: &str) -> Object {
    Object::name(n)
}

pub fn stream(doc: &mut Document, d: Dict, data: &[u8]) -> ObjRef {
    doc.add(Object::Stream(Stream::new(d, data.to_vec())))
}

/// A document with one 400 x 300 page drawing `content` with the given
/// fonts (`/F1`, `/F2`, ...) and extra resources.
pub fn page(fonts: &[ObjRef], extra: Dict, content: &str, doc: &mut Document) -> usize {
    let mut f = Dict::new();
    for (i, r) in fonts.iter().enumerate() {
        f.set(format!("F{}", i + 1).as_str(), Object::Ref(*r));
    }
    let mut res = extra;
    res.set("Font", Object::Dict(f));
    doc.add_page_with(Rect::new(0.0, 0.0, 400.0, 300.0), res, Some(content.as_bytes()))
        .unwrap()
}

/// The `CFF ` table of an OpenType fixture.
pub fn cff_of(otf: &[u8]) -> Vec<u8> {
    Font::parse(otf).unwrap().table(Tag::new(b"CFF ")).unwrap().to_vec()
}

/// A ToUnicode CMap stream body for code length `bytes`.
pub fn to_unicode(bytes: usize, body: &str) -> String {
    let range = if bytes == 1 { "<00> <FF>" } else { "<0000> <FFFF>" };
    format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /T def /CMapType 2 def\n\
         1 begincodespacerange {range} endcodespacerange\n{body}\nendcmap CMapName currentdict /CMap defineresource pop end end"
    )
}

/// Outline commands with every coordinate multiplied by `s` and rounded to
/// 1/1000.
pub fn scaled(o: &Outline, s: f32) -> Vec<String> {
    let r = |v: f32| format!("{:.3}", (v * s * 1000.0).round() / 1000.0 + 0.0);
    o.commands
        .iter()
        .map(|c| match *c {
            PathCommand::MoveTo(x, y) => format!("M {} {}", r(x), r(y)),
            PathCommand::LineTo(x, y) => format!("L {} {}", r(x), r(y)),
            PathCommand::QuadTo(a, b, x, y) => format!("Q {} {} {} {}", r(a), r(b), r(x), r(y)),
            PathCommand::CurveTo(a, b, c, d, x, y) => format!("C {} {} {} {} {} {}", r(a), r(b), r(c), r(d), r(x), r(y)),
            PathCommand::Close => "Z".to_string(),
        })
        .collect()
}

/// A small fixed-seed generator for corruption tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// True when `ours` is `theirs` scaled by `s`, within `tol`.
pub fn same_outline(ours: &Outline, theirs: &Outline, s: f32, tol: f32) -> bool {
    fn pts(c: &PathCommand) -> (u8, Vec<f32>) {
        match *c {
            PathCommand::MoveTo(x, y) => (0, vec![x, y]),
            PathCommand::LineTo(x, y) => (1, vec![x, y]),
            PathCommand::QuadTo(a, b, x, y) => (2, vec![a, b, x, y]),
            PathCommand::CurveTo(a, b, c, d, x, y) => (3, vec![a, b, c, d, x, y]),
            PathCommand::Close => (4, vec![]),
        }
    }
    ours.commands.len() == theirs.commands.len()
        && ours.commands.iter().zip(&theirs.commands).all(|(a, b)| {
            let (ka, va) = pts(a);
            let (kb, vb) = pts(b);
            ka == kb && va.iter().zip(&vb).all(|(x, y)| (x - y * s).abs() <= tol)
        })
}
