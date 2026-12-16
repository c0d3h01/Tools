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
