//! parse → save → parse keeps the object graph, for every fixture and every
//! save mode; output is deterministic and loads without repair.

mod common;

use common::*;
use tools_pdf::{DecodeLevel, Document, ObjectStreams, SaveOptions};

fn modes() -> Vec<(&'static str, SaveOptions, StreamCmp)> {
    let preserve = SaveOptions {
        object_streams: ObjectStreams::Preserve,
        ..Default::default()
    };
    let table_compressed = SaveOptions {
        compress_streams: true,
        decode_level: DecodeLevel::Generalized,
        ..SaveOptions::plain()
    };
    vec![
        ("plain", SaveOptions::plain(), StreamCmp::Raw),
        ("default", SaveOptions::default(), StreamCmp::Decoded),
        ("preserve", preserve, StreamCmp::Decoded),
        ("table+generalized", table_compressed, StreamCmp::Decoded),
        ("repair", SaveOptions::repair(), StreamCmp::Decoded),
    ]
}

#[test]
fn every_fixture_every_mode() {
    for name in LOADABLE {
        let src = load(name);
        let pages = src.page_count().unwrap();
        for (mode, opts, cmp) in modes() {
            let what = format!("{name} ({mode})");
            let out = src.save(&opts).unwrap_or_else(|e| panic!("{what}: save: {e}"));
            assert!(out.starts_with(b"%PDF-1."), "{what}");
            assert_eq!(&out[8..10], b"\n%", "{what}: binary comment line");
            assert!(out[10..14].iter().all(|&b| b >= 128), "{what}: binary comment line");
            let back = Document::load(out.clone()).unwrap_or_else(|e| panic!("{what}: reload: {e}"));
            assert!(!back.was_repaired(), "{what}: reload needed repair: {:?}", back.warnings());
            assert_eq!(back.page_count().unwrap(), pages, "{what}");
            assert_same_graph(&src, &back, cmp);
            for i in 0..pages {
                assert_eq!(src.page_content(i).ok(), back.page_content(i).ok(), "{what} page {i}");
            }
            // Deterministic, and stable when saved again.
            assert_eq!(src.save(&opts).unwrap(), out, "{what}: not deterministic");
            if mode == "plain" || mode == "default" {
                assert_eq!(back.save(&opts).unwrap(), out, "{what}: second save differs");
            }
        }
    }
}

#[test]
fn object_stream_modes_shape_the_file() {
    let src = load("sample.pdf");
    let plain = src.save(&SaveOptions::plain()).unwrap();
    let packed = src.save(&SaveOptions::default()).unwrap();
    let has = |d: &[u8], needle: &[u8]| d.windows(needle.len()).any(|w| w == needle);
    assert!(has(&plain, b"\nxref\n") && has(&plain, b"trailer"));
    assert!(!has(&plain, b"/ObjStm"));
    assert!(has(&packed, b"/ObjStm") && has(&packed, b"/XRef"));
    assert!(!has(&packed, b"\nxref\n"));
    assert!(packed.starts_with(b"%PDF-1.5"), "object streams need 1.5");
    assert!(packed.len() < plain.len());

    // Preserve keeps a file without object streams free of them.
    let preserve = SaveOptions {
        object_streams: ObjectStreams::Preserve,
        ..Default::default()
    };
    let kept = src.save(&preserve).unwrap();
    assert!(!has(&kept, b"/ObjStm"));
    // ... and keeps them in a file that has them.
    let kept = load("xrefstream.pdf").save(&preserve).unwrap();
    assert!(has(&kept, b"/ObjStm"));
}

#[test]
fn unreachable_objects_are_dropped_and_renumbered() {
    let mut doc = load("classic.pdf");
    for _ in 0..5 {
        doc.add(tools_pdf::Object::string("orphan"));
    }
    let out = doc.save(&SaveOptions::plain()).unwrap();
    let back = Document::load(out.clone()).unwrap();
    let refs = back.object_refs();
    let nums: Vec<u32> = refs.iter().map(|r| r.num).collect();
    assert_eq!(nums, (1..=nums.len() as u32).collect::<Vec<_>>(), "compact numbering");
    assert!(!out.windows(6).any(|w| w == b"orphan"));
    assert_same_graph(&doc, &back, StreamCmp::Raw);
}

#[test]
fn document_id() {
    let src = load("form.pdf");
    let first = src.id().map(|(a, _)| a);
    let back = Document::load(src.save(&Default::default()).unwrap()).unwrap();
    let (a, b) = back.id().expect("an ID is written");
    if let Some(first) = first {
        assert_eq!(a, first, "the permanent part is kept");
    }
    assert_eq!(b.len(), 16);
    // A new document gets an ID from its content.
    let mut doc = Document::new();
    doc.add_page(100.0, 100.0).unwrap();
    let back = Document::load(doc.save(&Default::default()).unwrap()).unwrap();
    assert_eq!(back.id().unwrap().0.len(), 16);
}

#[test]
fn compression_options() {
    // filters.pdf has an unfiltered page; compress_streams flates it.
    let src = load("filters.pdf");
    let opts = SaveOptions {
        compress_streams: true,
        ..SaveOptions::plain()
    };
    let back = Document::load(src.save(&opts).unwrap()).unwrap();
    let first = back.page_dict(0).unwrap().get(b"Contents").cloned().unwrap();
    let s = back.resolve(&first).as_stream().unwrap().clone();
    assert_eq!(s.dict.get_name(b"Filter"), Some(&b"FlateDecode"[..]));

    // Generalized decoding leaves only Flate (or nothing) on content streams.
    let back = Document::load(src.save(&SaveOptions::repair()).unwrap()).unwrap();
    for i in 0..back.page_count().unwrap() {
        let c = back.page_dict(i).unwrap().get(b"Contents").cloned().unwrap();
        let s = back.resolve(&c).as_stream().unwrap();
        let f = s.dict.get(b"Filter").map(|f| back.resolve(f).clone());
        match f {
            None => {}
            Some(tools_pdf::Object::Name(n)) => {
                assert_eq!(n.as_bytes(), b"FlateDecode", "page {i}")
            }
            other => panic!("page {i}: unexpected filter {other:?}"),
        }
    }
}

#[test]
fn new_document_round_trip() {
    let mut doc = Document::new();
    doc.add_page(200.0, 300.0).unwrap();
    doc.add_content(0, b"0 0 1 rg 10 10 50 50 re f", true).unwrap();
    doc.set_info("Title", Some("Nouveau – test")).unwrap();
    for (mode, opts, cmp) in modes() {
        let back = Document::load(doc.save(&opts).unwrap()).unwrap_or_else(|e| panic!("{mode}: {e}"));
        assert_eq!(back.page_count().unwrap(), 1);
        assert_eq!(back.info("Title").as_deref(), Some("Nouveau – test"));
        assert_same_graph(&doc, &back, cmp);
    }
}
