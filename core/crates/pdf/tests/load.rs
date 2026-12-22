//! Loading every fixture: page counts, boxes, rotation, repair, filters.

mod common;

use common::*;
use tools_pdf::{Document, Error, LoadOptions, Rect, RepairMode};

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn sizes(doc: &Document) -> Vec<(f64, f64, i32)> {
    doc.page_infos()
        .unwrap()
        .iter()
        .map(|p| (p.media_box.width(), p.media_box.height(), p.rotate))
        .collect()
}

#[test]
fn classic_table() {
    let doc = load("classic.pdf");
    assert!(!doc.was_repaired(), "{:?}", doc.warnings());
    assert_eq!(doc.version(), (1, 4));
    assert_eq!(sizes(&doc), vec![(300.0, 400.0, 0), (400.0, 300.0, 90)]);
    assert_eq!(doc.info("Title").as_deref(), Some("Classic (fixture)"));
    assert_eq!(doc.info("Author").as_deref(), Some("Élène"));
    assert_eq!(text(&doc.page_content(0).unwrap()), text(&page_content(0)));
    assert_eq!(text(&doc.page_content(1).unwrap()), text(&page_content(1)));
    assert_eq!(doc.page_infos().unwrap()[1].display_size(), (300.0, 400.0));
}

#[test]
fn xref_stream_and_object_stream() {
    let doc = load("xrefstream.pdf");
    assert!(!doc.was_repaired(), "{:?}", doc.warnings());
    assert_eq!(sizes(&doc), vec![(200.0, 200.0, 0), (250.0, 250.0, 0)]);
    assert_eq!(text(&doc.page_content(0).unwrap()), text(&page_content(2)));
    assert_eq!(text(&doc.page_content(1).unwrap()), text(&page_content(3)));
}

#[test]
fn incremental_update() {
    let doc = load("incremental.pdf");
    assert!(!doc.was_repaired(), "{:?}", doc.warnings());
    assert_eq!(doc.page_count().unwrap(), 2);
    // Object 4 was replaced by the update; object 5 was freed.
    assert_eq!(text(&doc.page_content(0).unwrap()), text(&page_content(5)));
    assert_eq!(text(&doc.page_content(1).unwrap()), text(&page_content(6)));
    assert!(doc.get(tools_pdf::ObjRef::new(5, 0)).map(|o| o.is_null()).unwrap_or(true));
}

#[test]
fn hybrid_files() {
    for name in ["hybrid.pdf", "hybrid_free.pdf"] {
        let doc = load(name);
        assert!(!doc.was_repaired(), "{name}: {:?}", doc.warnings());
        assert_eq!(sizes(&doc), vec![(210.0, 297.0, 0), (297.0, 210.0, 0)], "{name}");
        assert_eq!(text(&doc.page_content(1).unwrap()), text(&page_content(7)));
    }
}

#[test]
fn repaired_files() {
    for name in ["bad_offsets.pdf", "no_xref.pdf", "xref_from_one.pdf", "leading_garbage.pdf"] {
        let doc = load(name);
        assert_eq!(sizes(&doc), vec![(300.0, 300.0, 0), (310.0, 300.0, 0), (320.0, 300.0, 0)], "{name}");
        for i in 0..3 {
            assert_eq!(text(&doc.page_content(i).unwrap()), text(&page_content(8 + i)), "{name} page {i}");
        }
    }
    assert!(load("no_xref.pdf").was_repaired());
}

#[test]
fn never_repair_fails_cleanly() {
    let opts = LoadOptions {
        repair: RepairMode::Never,
        ..Default::default()
    };
    assert!(Document::load_with(fixture("no_xref.pdf"), &opts).is_err());
    let doc = Document::load_with(fixture("classic.pdf"), &opts).unwrap();
    assert_eq!(doc.page_count().unwrap(), 2);
    let always = LoadOptions {
        repair: RepairMode::Always,
        ..Default::default()
    };
    let doc = Document::load_with(fixture("incremental.pdf"), &always).unwrap();
    assert_eq!(doc.page_count().unwrap(), 2);
    assert_eq!(
        text(&doc.page_content(0).unwrap()),
        text(&page_content(5)),
        "the scan keeps the newest copy"
    );
}

#[test]
fn loose_pages_are_collected() {
    let doc = load("loose_pages.pdf");
    assert!(doc.was_repaired());
    assert_eq!(doc.page_count().unwrap(), 3);
    let mut widths: Vec<f64> = doc.page_infos().unwrap().iter().map(|p| p.media_box.width()).collect();
    widths.sort_by(f64::total_cmp);
    assert_eq!(widths, vec![300.0, 310.0, 320.0]);
}

#[test]
fn wrong_stream_lengths() {
    let doc = load("wrong_length.pdf");
    assert_eq!(doc.page_count().unwrap(), 3);
    for i in 0..3 {
        assert_eq!(text(&doc.page_content(i).unwrap()), text(&page_content(11 + i)), "page {i}");
    }
}

#[test]
fn every_filter_and_predictor() {
    let doc = load("filters.pdf");
    let n: usize = String::from_utf8(fixture("filters.txt")).unwrap().trim().parse().unwrap();
    assert_eq!(doc.page_count().unwrap(), n);
    for i in 0..n {
        let mut want = page_content(100 + i);
        want.extend_from_slice(b"q 160 0 0 120 400 600 cm /A Do Q q 160 0 0 120 400 450 cm /B Do Q\n");
        while !want.len().is_multiple_of(8) {
            want.push(b' ');
        }
        assert_eq!(text(&doc.page_content(i).unwrap()), text(&want), "page {i}");
    }
    // The two images use PNG predictor 15 and TIFF predictor 2 on RGB.
    let info = doc.page_info(0).unwrap();
    let res = doc.resolve_dict(info.resources.as_ref()).unwrap();
    let xo = doc.resolve_dict(res.get(b"XObject")).unwrap();
    let (w, h) = (16usize, 12usize);
    let want: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).flat_map(move |x| [((x * 16) & 255) as u8, ((y * 20) & 255) as u8, (((x + y) * 9) & 255) as u8]))
        .collect();
    for key in [&b"A"[..], b"B"] {
        let s = doc.resolve(xo.get(key).unwrap()).as_stream().unwrap();
        assert_eq!(doc.decode_stream(s).unwrap(), want, "image {}", key[0] as char);
    }
}

#[test]
fn inheritance() {
    let doc = load("inherit.pdf");
    let infos = doc.page_infos().unwrap();
    assert_eq!(infos.len(), 4);
    // Page 1: MediaBox from the root, Rotate and (clipped) CropBox from its parent.
    assert_eq!(infos[0].media_box, Rect::new(0.0, 0.0, 500.0, 700.0));
    assert_eq!(infos[0].rotate, 90);
    assert_eq!(infos[0].crop_box, Rect::new(50.0, 50.0, 500.0, 600.0));
    // Page 2 overrides both; -90 is normalised.
    assert_eq!(infos[1].rotate, 270);
    assert_eq!(infos[1].crop_box, Rect::new(10.0, 20.0, 210.0, 320.0));
    // Pages 3 and 4: MediaBox from the middle node or their own.
    assert_eq!(infos[2].media_box, Rect::new(0.0, 0.0, 300.0, 300.0));
    assert_eq!(infos[2].crop_box, infos[2].media_box);
    assert_eq!(infos[3].media_box, Rect::new(0.0, 0.0, 100.0, 150.0));
    assert_eq!(infos[3].rotate, 180);
    for p in &infos {
        let res = doc.resolve_dict(p.resources.as_ref()).expect("inherited resources");
        assert!(res.get(b"XObject").is_some());
    }
}

#[test]
fn page_tree_cycles() {
    let mut doc = load("tree_cycle.pdf");
    // The loops back to the root and to the node itself are skipped; the
    // page listed twice counts twice and becomes two objects when edited.
    assert_eq!(doc.page_count().unwrap(), 2);
    assert_eq!(doc.info("Title"), None);
    let pages = doc.normalize_pages().unwrap();
    assert_eq!(pages.len(), 2);
    assert_ne!(pages[0], pages[1]);
    let out = Document::load(doc.save(&Default::default()).unwrap()).unwrap();
    assert_eq!(out.page_count().unwrap(), 2);
}

#[test]
fn encrypted_is_reported() {
    match Document::load(fixture("encrypted.pdf")) {
        Err(e @ Error::Encrypted) => assert!(!e.to_string().is_empty()),
        other => panic!("expected Encrypted, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn not_a_pdf() {
    assert!(matches!(Document::load(b"hello".to_vec()), Err(Error::NotPdf)));
    assert!(matches!(Document::load(Vec::new()), Err(Error::NotPdf)));
}

#[test]
fn real_world_files() {
    let doc = load("sample.pdf");
    assert_eq!(doc.page_count().unwrap(), 4);
    assert_eq!(doc.info("Title").as_deref(), Some("Quarterly Field Report"));
    for p in doc.page_infos().unwrap() {
        assert!((p.media_box.width() - 595.28).abs() < 0.01);
        assert!((p.media_box.height() - 841.89).abs() < 0.01);
    }
    let doc = load("form.pdf");
    assert_eq!(doc.version(), (1, 7));
    assert_eq!(doc.page_count().unwrap(), 1);
    assert!(doc.catalog().unwrap().get(b"AcroForm").is_some());

    let doc = load("pil.pdf");
    assert_eq!(doc.page_count().unwrap(), 3);
    assert_eq!(doc.images_on_pages(&[0, 1, 2]).unwrap().len(), 3);
    let doc = load("magick.pdf");
    assert_eq!(sizes(&doc), vec![(64.0, 48.0, 0)]);
}

#[test]
fn all_pages_decode() {
    for name in LOADABLE {
        let doc = load(name);
        for i in 0..doc.page_count().unwrap() {
            let content = doc.page_content(i).unwrap_or_else(|e| panic!("{name} page {i}: {e}"));
            tools_pdf::content::parse(&content).unwrap_or_else(|e| panic!("{name} page {i}: {e}"));
        }
    }
}
