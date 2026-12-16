//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;

use tools_pdf::{Dict, Document, ObjRef, Object};

/// Path of a fixture in `tests/data`.
pub fn data_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(name)
}

/// Bytes of a fixture.
pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(data_path(name)).unwrap_or_else(|e| panic!("reading {name}: {e}"))
}

/// Loads a fixture, panicking with the error text on failure.
pub fn load(name: &str) -> Document {
    Document::load(fixture(name)).unwrap_or_else(|e| panic!("loading {name}: {e}"))
}

/// Every fixture that should load.
pub const LOADABLE: &[&str] = &[
    "classic.pdf",
    "xrefstream.pdf",
    "incremental.pdf",
    "hybrid.pdf",
    "hybrid_free.pdf",
    "bad_offsets.pdf",
    "no_xref.pdf",
    "xref_from_one.pdf",
    "leading_garbage.pdf",
    "loose_pages.pdf",
    "wrong_length.pdf",
    "filters.pdf",
    "inherit.pdf",
    "tree_cycle.pdf",
    "pil.pdf",
    "magick.pdf",
    "sample.pdf",
    "form.pdf",
];

/// The content the fixture script writes for page `i` (see
/// `tests/oracle/make_fixtures.py`, `page_content`).
pub fn page_content(i: usize) -> Vec<u8> {
    let mut s = format!("%page {i}\n0 0 0.5 rg\n");
    for k in 0..30 {
        let x = (k * 7 + i * 13) % 500;
        let y = (k * 11 + i * 5) % 700;
        s.push_str(&format!("{x} {y} 20 20 re f\n"));
    }
    s.into_bytes()
}

/// Whether to compare stream data decoded (the writer may change filters)
/// or exactly as stored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StreamCmp {
    Raw,
    Decoded,
}

/// Checks that the object graphs reachable from the two trailers' `/Root`
/// and `/Info` are isomorphic. Integers equal integral reals, dictionary
/// entries whose value is (or resolves to) null are ignored, and references
/// map one to one.
pub fn assert_same_graph(a: &Document, b: &Document, cmp: StreamCmp) {
    let mut g = Graph {
        a,
        b,
        map: HashMap::new(),
        back: HashMap::new(),
        work: Vec::new(),
        cmp,
    };
    for key in [&b"Root"[..], b"Info"] {
        let (x, y) = (a.trailer().get(key).cloned(), b.trailer().get(key).cloned());
        g.eq(
            &x.unwrap_or(Object::Null),
            &y.unwrap_or(Object::Null),
            &format!("trailer/{}", String::from_utf8_lossy(key)),
        );
    }
    while let Some((ra, rb, path)) = g.work.pop() {
        let oa = a.get(ra).cloned().unwrap_or(Object::Null);
        let ob = b.get(rb).cloned().unwrap_or(Object::Null);
        g.eq_direct(&oa, &ob, &path);
    }
}

struct Graph<'d> {
    a: &'d Document,
    b: &'d Document,
    map: HashMap<ObjRef, ObjRef>,
    back: HashMap<ObjRef, ObjRef>,
    work: Vec<(ObjRef, ObjRef, String)>,
    cmp: StreamCmp,
}

fn is_nullish(doc: &Document, o: &Object) -> bool {
    match o {
        Object::Null => true,
        Object::Ref(r) => doc.get(*r).map(|o| o.is_null()).unwrap_or(true),
        _ => false,
    }
}

impl Graph<'_> {
    fn eq(&mut self, x: &Object, y: &Object, path: &str) {
        match (x, y) {
            (Object::Ref(ra), Object::Ref(rb)) => {
                let na = is_nullish(self.a, x);
                let nb = is_nullish(self.b, y);
                if na || nb {
                    assert_eq!(na, nb, "{path}: null on one side only");
                    return;
                }
                match (self.map.get(ra), self.back.get(rb)) {
                    (Some(m), _) => assert_eq!(m, rb, "{path}: {ra:?} maps to {m:?}, found {rb:?}"),
                    (None, Some(m)) => {
                        panic!("{path}: {rb:?} already mapped from {m:?}, found {ra:?}")
                    }
                    (None, None) => {
                        self.map.insert(*ra, *rb);
                        self.back.insert(*rb, *ra);
                        self.work.push((*ra, *rb, path.to_string()));
                    }
                }
            }
            (Object::Ref(_), other) => {
                let r = self.a.resolve(x).clone();
                self.eq_direct(&r, other, path)
            }
            (other, Object::Ref(_)) => {
                let r = self.b.resolve(y).clone();
                self.eq_direct(other, &r, path)
            }
            _ => self.eq_direct(x, y, path),
        }
    }

    fn eq_dict(&mut self, x: &Dict, y: &Dict, path: &str, skip: &[&[u8]]) {
        let keys = |d: &Dict, doc: &Document| -> Vec<Vec<u8>> {
            let mut k: Vec<Vec<u8>> = d
                .iter()
                .filter(|(k, v)| !skip.contains(&k.as_bytes()) && !is_nullish(doc, v))
                .map(|(k, _)| k.as_bytes().to_vec())
                .collect();
            k.sort();
            k
        };
        let (kx, ky) = (keys(x, self.a), keys(y, self.b));
        assert_eq!(
            kx.iter().map(|k| String::from_utf8_lossy(k).into_owned()).collect::<Vec<_>>(),
            ky.iter().map(|k| String::from_utf8_lossy(k).into_owned()).collect::<Vec<_>>(),
            "{path}: keys differ"
        );
        for k in kx {
            let p = format!("{path}/{}", String::from_utf8_lossy(&k));
            self.eq(x.get(&k).unwrap(), y.get(&k).unwrap(), &p);
        }
    }

    fn eq_direct(&mut self, x: &Object, y: &Object, path: &str) {
        match (x, y) {
            (Object::Int(a), Object::Real(b)) | (Object::Real(b), Object::Int(a)) => {
                assert!((*a as f64 - b).abs() < 1e-9, "{path}: {a} != {b}")
            }
            (Object::Real(a), Object::Real(b)) => {
                assert!((a - b).abs() < 1e-6, "{path}: {a} != {b}")
            }
            (Object::String(a), Object::String(b)) => assert_eq!(a.bytes, b.bytes, "{path}"),
            (Object::Array(a), Object::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{path}: array lengths");
                for (i, (p, q)) in a.iter().zip(b).enumerate() {
                    self.eq(p, q, &format!("{path}[{i}]"));
                }
            }
            (Object::Dict(a), Object::Dict(b)) => self.eq_dict(a, b, path, &[]),
            (Object::Stream(a), Object::Stream(b)) => match self.cmp {
                StreamCmp::Raw => {
                    self.eq_dict(&a.dict, &b.dict, path, &[b"Length"]);
                    assert_eq!(&a.data[..], &b.data[..], "{path}: stream data");
                }
                StreamCmp::Decoded => {
                    self.eq_dict(&a.dict, &b.dict, path, &[b"Length", b"Filter", b"DecodeParms"]);
                    let (da, db) = (self.a.decode_stream_partial(a), self.b.decode_stream_partial(b));
                    match (da, db) {
                        (Ok(da), Ok(db)) => {
                            assert_eq!(da.data, db.data, "{path}: decoded data");
                        }
                        (Err(_), Err(_)) => {}
                        (da, db) => {
                            panic!("{path}: decode differs: {:?} vs {:?}", da.err(), db.err())
                        }
                    }
                }
            },
            (a, b) => assert_eq!(a, b, "{path}"),
        }
    }
}

/// A small deterministic generator (xorshift64*), for fuzzing.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// A text sample for the text tests and the raster comparison: a label,
/// the font (a path relative to the crate, or `std:<name>` for a standard
/// font), the collection index and the text.
pub struct TextCase {
    pub label: &'static str,
    pub font: &'static str,
    pub index: u32,
    pub text: &'static str,
}

/// Font size, left margin and baseline of the text cases' one line.
pub const TEXT_SIZE: f64 = 24.0;
pub const TEXT_X: f64 = 10.0;
pub const TEXT_Y: f64 = 16.0;

pub const TEXT_CASES: &[TextCase] = &[
    TextCase {
        label: "dejavu",
        font: "../font/tests/data/dejavu-sans-subset.ttf",
        index: 0,
        text: "Hello, World! AVAWAY Tä ÿ Δж",
    },
    TextCase {
        label: "caladea",
        font: "../font/tests/data/caladea-regular.ttf",
        index: 0,
        text: "Typography: Caladea, 1.5 × 2 = 3",
    },
    TextCase {
        label: "inter_cff",
        font: "../font/tests/data/inter-subset.otf",
        index: 0,
        text: "Inter CFF text ÀÉÎ ŁŚ",
    },
    TextCase {
        label: "inter_cid",
        font: "../font/tests/data/inter-subset-cid.otf",
        index: 0,
        text: "Hello, world! 0123456789",
    },
    TextCase {
        label: "devanagari",
        font: "tests/data/noto-sans-devanagari-subset.ttf",
        index: 0,
        text: "नमस्ते दुनिया",
    },
    TextCase {
        label: "cjk",
        font: "tests/data/wqy-zenhei-subset.ttf",
        index: 0,
        text: "你好，世界 こんにちは",
    },
    TextCase {
        label: "helvetica",
        font: "std:Helvetica",
        index: 0,
        text: "Helvetica: café – €5 «ok»",
    },
    TextCase {
        label: "times",
        font: "std:Times-Roman",
        index: 0,
        text: "Times: naïve “quotes” ½",
    },
    TextCase {
        label: "courier",
        font: "std:Courier",
        index: 0,
        text: "Courier: 0O1lI {}",
    },
];

/// One page as wide as the case's text, with the text drawn on it, and
/// the font.
pub fn text_case_doc(case: &TextCase) -> (Document, tools_pdf::FontHandle) {
    let mut doc = Document::new();
    let font = match case.font.strip_prefix("std:") {
        Some(name) => doc.add_standard_font(tools_pdf::StandardFont::from_name(name).unwrap()).unwrap(),
        None => {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(case.font);
            let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            doc.add_font_index(data, case.index).unwrap()
        }
    };
    let glyphs = doc.layout_text(font, case.text).unwrap();
    let width = doc.text_width(font, &glyphs, TEXT_SIZE).unwrap();
    doc.add_page((width + 2.0 * TEXT_X).ceil(), 50.0).unwrap();
    doc.draw_text(0, &tools_pdf::TextRun::new(font, TEXT_SIZE, glyphs, TEXT_X, TEXT_Y))
        .unwrap();
    (doc, font)
}

/// A one-page form with filled-in appearances: a text field under a parent
/// ("person.name"), a check box that is on, a radio group with two
/// buttons, a hidden widget and a link annotation that is not part of the
/// form.
pub fn filled_form_doc() -> Document {
    use tools_pdf::Stream;
    let mut doc = Document::new();
    doc.add_page(300.0, 300.0).unwrap();
    let helv = doc.add(Object::Dict(Dict::from_pairs([
        ("Type", Object::name("Font")),
        ("Subtype", Object::name("Type1")),
        ("BaseFont", Object::name("Helvetica")),
    ])));
    let res = || {
        Object::Dict(Dict::from_pairs([(
            "Font",
            Object::Dict(Dict::from_pairs([("Helv", Object::Ref(helv))])),
        )]))
    };
    let form = |doc: &mut Document, bbox: [f64; 4], matrix: Option<[f64; 6]>, ops: &str| {
        let mut d = Dict::from_pairs([
            ("Subtype", Object::name("Form")),
            ("BBox", Object::numbers(&bbox)),
            ("Resources", res()),
        ]);
        if let Some(m) = matrix {
            d.set("Matrix", Object::numbers(&m));
        }
        doc.add(Object::Stream(Stream::new(d, ops.as_bytes().to_vec())))
    };
    let text_ap = form(
        &mut doc,
        [0.0, 0.0, 150.0, 20.0],
        None,
        "0 0 1 RG 0 0 150 20 re S BT /Helv 12 Tf 4 5 Td (Ada Lovelace) Tj ET",
    );
    let on = form(&mut doc, [0.0, 0.0, 20.0, 20.0], None, "0 0 20 20 re S 0 g 4 4 12 12 re f");
    let off = form(&mut doc, [0.0, 0.0, 20.0, 20.0], None, "0 0 20 20 re S");
    // Turned a quarter: the box is 20 wide and 40 high on the page.
    let turned = form(
        &mut doc,
        [0.0, 0.0, 40.0, 20.0],
        Some([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        "1 0 0 rg 0 0 40 20 re f",
    );
    let hidden_ap = form(&mut doc, [0.0, 0.0, 50.0, 50.0], None, "0 g 0 0 50 50 re f");
    let page = doc.page_ref(0).unwrap();
    let widget = |extra: Vec<(&str, Object)>| {
        let mut d = Dict::from_pairs([
            ("Type", Object::name("Annot")),
            ("Subtype", Object::name("Widget")),
            ("P", Object::Ref(page)),
        ]);
        for (k, v) in extra {
            d.set(k, v);
        }
        Object::Dict(d)
    };
    let person = doc.add(Object::Null);
    let name = doc.add(widget(vec![
        ("T", Object::string("name")),
        ("FT", Object::name("Tx")),
        ("V", Object::string("Ada Lovelace")),
        ("Parent", Object::Ref(person)),
        ("Rect", Object::numbers(&[20.0, 250.0, 170.0, 270.0])),
        ("AP", Object::Dict(Dict::from_pairs([("N", Object::Ref(text_ap))]))),
    ]));
    doc.set(
        person,
        Object::Dict(Dict::from_pairs([
            ("T", Object::string("person")),
            ("Kids", Object::Array(vec![Object::Ref(name)])),
        ])),
    );
    let states = |on_name: &str| {
        Object::Dict(Dict::from_pairs([(
            "N",
            Object::Dict(Dict::from_pairs([(on_name, Object::Ref(on)), ("Off", Object::Ref(off))])),
        )]))
    };
    let agree = doc.add(widget(vec![
        ("T", Object::string("agree")),
        ("FT", Object::name("Btn")),
        ("V", Object::name("Yes")),
        ("AS", Object::name("Yes")),
        ("Rect", Object::numbers(&[20.0, 200.0, 40.0, 220.0])),
        ("AP", states("Yes")),
    ]));
    let radio = doc.add(Object::Null);
    let r1 = doc.add(widget(vec![
        ("Parent", Object::Ref(radio)),
        ("AS", Object::name("Off")),
        ("Rect", Object::numbers(&[60.0, 200.0, 80.0, 220.0])),
        ("AP", states("a")),
    ]));
    let r2 = doc.add(widget(vec![
        ("Parent", Object::Ref(radio)),
        ("AS", Object::name("b")),
        ("Rect", Object::numbers(&[90.0, 200.0, 110.0, 220.0])),
        ("AP", states("b")),
    ]));
    doc.set(
        radio,
        Object::Dict(Dict::from_pairs([
            ("T", Object::string("choice")),
            ("FT", Object::name("Btn")),
            ("Ff", Object::Int(49152)),
            ("V", Object::name("b")),
            ("Kids", Object::Array(vec![Object::Ref(r1), Object::Ref(r2)])),
        ])),
    );
    let turned_w = doc.add(widget(vec![
        ("T", Object::string("turned")),
        ("FT", Object::name("Tx")),
        ("Rect", Object::numbers(&[150.0, 100.0, 170.0, 140.0])),
        ("AP", Object::Dict(Dict::from_pairs([("N", Object::Ref(turned))]))),
    ]));
    let hidden = doc.add(widget(vec![
        ("T", Object::string("hidden")),
        ("FT", Object::name("Tx")),
        ("F", Object::Int(2)),
        ("Rect", Object::numbers(&[200.0, 20.0, 250.0, 70.0])),
        ("AP", Object::Dict(Dict::from_pairs([("N", Object::Ref(hidden_ap))]))),
    ]));
    let link = doc.add(Object::Dict(Dict::from_pairs([
        ("Type", Object::name("Annot")),
        ("Subtype", Object::name("Link")),
        ("Rect", Object::numbers(&[20.0, 20.0, 60.0, 40.0])),
        ("Border", Object::numbers(&[0.0, 0.0, 0.0])),
    ])));
    let annots = vec![name, agree, r1, r2, turned_w, hidden, link]
        .into_iter()
        .map(Object::Ref)
        .collect();
    doc.get_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Annots", Object::Array(annots));
    let fields = vec![person, agree, radio, turned_w, hidden].into_iter().map(Object::Ref).collect();
    let acro = Object::Dict(Dict::from_pairs([("Fields", Object::Array(fields)), ("DR", res())]));
    doc.catalog_mut().unwrap().set("AcroForm", acro);
    doc
}
