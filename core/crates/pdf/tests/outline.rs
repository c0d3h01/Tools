//! Outlines: reading every kind of destination, writing, and carrying
//! outlines through page extraction and merging.

mod common;

use common::*;
use tools_pdf::{remap_outline, Document, Object, OutlineItem, SaveOptions};

/// Title, page, open and depth of every item, depth first.
fn flat(items: &[OutlineItem]) -> Vec<(String, Option<usize>, bool, usize)> {
    fn walk(items: &[OutlineItem], depth: usize, out: &mut Vec<(String, Option<usize>, bool, usize)>) {
        for i in items {
            out.push((i.title.clone(), i.page, i.open, depth));
            walk(&i.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(items, 0, &mut out);
    out
}

fn row(title: &str, page: Option<usize>, open: bool, depth: usize) -> (String, Option<usize>, bool, usize) {
    (title.to_string(), page, open, depth)
}

fn expected_fixture() -> Vec<(String, Option<usize>, bool, usize)> {
    vec![
        row("Chapter 1", Some(0), true, 0),
        row("Section 1.1", Some(1), false, 1),
        row("Section 1.2 é", Some(2), false, 1),
        row("Chapter 2", Some(3), false, 0),
        row("Section 2.1", Some(4), true, 1),
        row("Deep", Some(1), false, 2),
        row("Website", None, false, 0),
        row("Lost", None, false, 0),
    ]
}

#[test]
fn reads_every_kind_of_destination() {
    let doc = load("outline.pdf");
    let items = doc.outline().unwrap();
    // The renderer's outline dump reads the same tree and the pages of the
    // explicit and catalog-named destinations; see make_outline.py.
    assert_eq!(flat(&items), expected_fixture());
    let ch1 = &items[0];
    assert_eq!(ch1.view, vec![Object::name("XYZ"), Object::Int(0), Object::Int(700), Object::Null]);
    assert_eq!(ch1.color, Some([1.0, 0.0, 0.0]));
    assert!(ch1.bold && !ch1.italic);
    assert!(ch1.children[0].view.is_empty(), "XYZ null null null is the default");
    assert_eq!(ch1.children[1].view, vec![Object::name("FitB")]);
    let ch2 = &items[1];
    assert_eq!(ch2.view, vec![Object::name("Fit")]);
    assert!(ch2.italic && !ch2.bold);
    assert_eq!(
        ch2.children[0].view,
        vec![Object::name("XYZ"), Object::Int(10), Object::Int(20), Object::Int(2)]
    );
    assert_eq!(ch2.children[0].children[0].view, vec![Object::name("FitH"), Object::Int(500)]);
    assert_eq!(items[2].uri.as_deref(), Some("https://example.com/docs"));
}

#[test]
fn writing_round_trips() {
    let doc = load("outline.pdf");
    let items = doc.outline().unwrap();
    let mut copy = load("sample.pdf");
    let n = copy.page_count().unwrap();
    // Point everything inside the sample's page range.
    let items = remap_outline(&items, |p| Some(p % n));
    copy.set_outline(&items).unwrap();
    let back = Document::load(copy.save(&SaveOptions::default()).unwrap()).unwrap();
    let read = back.outline().unwrap();
    // "Lost" had no page and no address: dropped by remap.
    assert_eq!(read.len(), 3);
    assert_eq!(read, items);
    let cat = back.catalog().unwrap();
    assert_eq!(cat.get_name(b"PageMode"), Some(&b"UseOutlines"[..]));
    // /Count: Chapter 1 open with 2 children, Chapter 2 closed with one
    // child that is open with one child: root shows 3 + 2 = 5.
    let root = back.resolve_dict(cat.get(b"Outlines")).unwrap();
    assert_eq!(root.get_int(b"Count"), Some(5));
    let ch2 = back
        .resolve_dict(root.get(b"First"))
        .and_then(|c1| back.resolve_dict(c1.get(b"Next")))
        .unwrap();
    assert_eq!(ch2.get_int(b"Count"), Some(-2));

    // Removing it.
    let mut d = back;
    d.set_outline(&[]).unwrap();
    assert!(d.outline().unwrap().is_empty());
    assert!(d.catalog().unwrap().get(b"PageMode").is_none());
    assert!(d.catalog().unwrap().get(b"Outlines").is_none());
}

#[test]
fn unicode_titles_and_odd_values() {
    let mut doc = Document::new();
    for _ in 0..3 {
        doc.add_page(100.0, 100.0).unwrap();
    }
    let mut a = OutlineItem::new("Résumé – 日本語 😀", Some(2));
    a.view = vec![Object::name("XYZ"), Object::Real(f64::NAN), Object::string("x"), Object::Int(1)];
    a.color = Some([2.0, -1.0, 0.5]);
    let b = OutlineItem::new("Out of range", Some(99));
    let mut c = OutlineItem::new("", None);
    c.uri = Some("mailto:someone@example.com".into());
    doc.set_outline(&[a, b, c]).unwrap();
    let back = Document::load(doc.save(&SaveOptions::default()).unwrap()).unwrap();
    let read = back.outline().unwrap();
    assert_eq!(read[0].title, "Résumé – 日本語 😀");
    assert_eq!(read[0].page, Some(2));
    assert_eq!(read[0].view, vec![Object::name("XYZ"), Object::Null, Object::Null, Object::Int(1)]);
    assert_eq!(read[0].color, Some([1.0, 0.0, 0.5]));
    assert_eq!(read[1].page, None);
    assert_eq!(read[2].uri.as_deref(), Some("mailto:someone@example.com"));

    // Too deep is an error, not a stack overflow.
    let mut deep = OutlineItem::new("leaf", Some(0));
    for i in 0..100 {
        let mut parent = OutlineItem::new(&format!("level {i}"), Some(0));
        parent.children.push(deep);
        deep = parent;
    }
    assert!(doc.set_outline(&[deep]).is_err());
}

#[test]
fn remap_rules() {
    let mut group = OutlineItem::new("Group", Some(0));
    group.children = vec![OutlineItem::new("a", Some(1)), OutlineItem::new("b", Some(2))];
    let mut heading = OutlineItem::new("Heading", None);
    heading.children = vec![OutlineItem::new("c", Some(0))];
    let mut web = OutlineItem::new("Web", None);
    web.uri = Some("https://example.com/".into());
    let items = vec![group, heading, web, OutlineItem::new("Empty heading", None)];

    // Keep pages 1 and 2 only (as 0 and 1).
    let out = remap_outline(&items, |p| [None, Some(0), Some(1)].get(p).copied().flatten());
    assert_eq!(
        flat(&out),
        vec![
            row("Group", Some(0), false, 0),
            row("a", Some(0), false, 1),
            row("b", Some(1), false, 1),
            row("Web", None, false, 0)
        ]
    );
    assert_eq!(out[1].uri.as_deref(), Some("https://example.com/"));
    // Keep everything, shifted.
    let out = remap_outline(&items, |p| Some(p + 10));
    assert_eq!(out[0].page, Some(10));
    assert_eq!(out[1].page, Some(10), "a heading points at its first child");
    assert_eq!(out.len(), 3);
}

#[test]
fn extract_and_merge_carry_outlines() {
    let doc = load("outline.pdf");
    // Pages 4, 2 and 2 again: Chapter 1 (page 1) is gone but keeps its
    // child Section 1.1 (page 2 -> the first copy, 1); Section 1.2 (page 3)
    // is gone; Section 2.1's page (5) is gone, so it points at its child.
    let ex = doc.extract_pages(&[3, 1, 1]).unwrap();
    let ex = Document::load(ex.save(&SaveOptions::default()).unwrap()).unwrap();
    assert_eq!(
        flat(&ex.outline().unwrap()),
        vec![
            row("Chapter 1", Some(1), true, 0),
            row("Section 1.1", Some(1), false, 1),
            row("Chapter 2", Some(0), false, 0),
            row("Section 2.1", Some(1), true, 1),
            row("Deep", Some(1), false, 2),
            row("Website", None, false, 0),
        ]
    );
    let sample = load("sample.pdf");
    let n = sample.page_count().unwrap();
    let m = Document::merge(&[&sample, &doc, &doc]).unwrap();
    let m = Document::load(m.save(&SaveOptions::default()).unwrap()).unwrap();
    let read = m.outline().unwrap();
    assert_eq!(read.len(), 6);
    assert_eq!(read[0].page, Some(n));
    assert_eq!(read[3].page, Some(n + 5));
    assert_eq!(read[4].children[0].children[0].page, Some(n + 5 + 1));
    // Files without outlines merge without one.
    let m = Document::merge(&[&sample, &sample]).unwrap();
    assert!(m.outline().unwrap().is_empty());
    assert!(m.catalog().unwrap().get(b"Outlines").is_none());
}

#[test]
fn damaged_outlines() {
    let base = fixture("outline.pdf");
    // Corrupt pieces of the outline and the name tree; reading must give
    // what it can and never fail or loop.
    let swaps: &[(&[u8], &[u8])] = &[
        (b"/First 5 0 R", b"/First 4 0 R"),
        (b"/Next 7 0 R", b"/Next 3 0 R"),
        (b"/Kids [32 0 R 33 0 R]", b"/Kids [31 0 R 31 0 R]"),
        (b"/Dests 30 0 R", b"/Dests 1 0 R"),
        (b"/D [12 0 R /FitB]", b"/D 34 0 R    "),
        (b"/Outlines 3 0 R", b"/Outlines 4 0 R"),
        (b"/Title (Chapter 1)", b"/Title 12345678 "),
        (b"/Count 2", b"/Count x"),
    ];
    for (from, to) in swaps {
        let pos = base.windows(from.len()).position(|w| w == *from).unwrap();
        let mut d = base.clone();
        d.splice(pos..pos + from.len(), to.iter().copied());
        let doc = Document::load(d).unwrap();
        let items = doc.outline().unwrap();
        let _ = doc.extract_pages(&[0]).unwrap();
        assert!(flat(&items).len() <= 20, "{}", String::from_utf8_lossy(from));
    }
    // A long chain and a deep chain.
    let mut body = String::from("%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines 3 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n3 0 obj\n<< /First 10 0 R >>\nendobj\n");
    for i in 10..3000 {
        body.push_str(&format!(
            "{i} 0 obj\n<< /Title (x) /First {} 0 R /Next {} 0 R >>\nendobj\n",
            i + 1,
            i + 2
        ));
    }
    body.push_str("trailer\n<< /Root 1 0 R >>\n%%EOF\n");
    let doc = Document::load(body.into_bytes()).unwrap();
    let items = doc.outline().unwrap();
    assert!(!items.is_empty());
}
