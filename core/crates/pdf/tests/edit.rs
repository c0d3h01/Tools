//! Page editing, merging, splitting, images and forms. Each edit is saved and
//! loaded again before it is checked.

mod common;

use common::*;
use tools_pdf::{content, Document, Error, Importer, Matrix, Object, PageBox, PixelFormat, Rect, SaveOptions};

/// First line of each page's content: the fixtures start pages with
/// `%page N`.
fn markers(doc: &Document) -> Vec<String> {
    (0..doc.page_count().unwrap())
        .map(|i| {
            let c = doc.page_content(i).unwrap();
            let line = c.split(|&b| b == b'\n').find(|l| l.starts_with(b"%page")).unwrap_or(b"?");
            String::from_utf8_lossy(line).into_owned()
        })
        .collect()
}

fn reload(doc: &Document) -> Document {
    let back = Document::load(doc.save(&SaveOptions::default()).unwrap()).unwrap();
    assert!(!back.was_repaired(), "{:?}", back.warnings());
    back
}

fn three_pages() -> Document {
    load("bad_offsets.pdf") // pages 8, 9, 10 with widths 300, 310, 320
}

#[test]
fn reorder_delete_duplicate_move() {
    let mut doc = three_pages();
    doc.set_page_order(&[2, 0, 1]).unwrap();
    assert_eq!(markers(&reload(&doc)), ["%page 10", "%page 8", "%page 9"]);

    doc.delete_pages(&[1]).unwrap();
    assert_eq!(markers(&reload(&doc)), ["%page 10", "%page 9"]);

    let at = doc.duplicate_page(0).unwrap();
    assert_eq!(at, 1);
    let back = reload(&doc);
    assert_eq!(markers(&back), ["%page 10", "%page 10", "%page 9"]);
    let pages = back.pages().unwrap();
    assert_ne!(pages[0], pages[1], "a duplicate is its own page object");

    doc.move_page(2, 0).unwrap();
    assert_eq!(markers(&reload(&doc)), ["%page 9", "%page 10", "%page 10"]);

    // Repeats and omissions in one order.
    let mut doc = three_pages();
    doc.set_page_order(&[1, 1, 1]).unwrap();
    assert_eq!(markers(&reload(&doc)), ["%page 9", "%page 9", "%page 9"]);

    assert!(matches!(doc.delete_pages(&[7]), Err(Error::PageIndex { index: 7, count: 3 })));
    assert!(doc.set_page_order(&[0, 5]).is_err());
}

#[test]
fn deleting_every_page_is_refused_or_empty() {
    let mut doc = three_pages();
    match doc.delete_pages(&[0, 1, 2]) {
        Ok(()) => assert_eq!(reload(&doc).page_count().unwrap(), 0),
        Err(e) => assert!(!e.to_string().is_empty()),
    }
}

#[test]
fn rotation() {
    let mut doc = load("inherit.pdf");
    // Inherited 90 on page 0, own -90 (270) on page 1.
    doc.rotate_pages(&[0, 1, 2], 90).unwrap();
    let back = reload(&doc);
    let r: Vec<i32> = back.page_infos().unwrap().iter().map(|p| p.rotate).collect();
    assert_eq!(r, [180, 0, 90, 180]);
    doc.set_rotation(3, -450).unwrap();
    assert_eq!(reload(&doc).page_info(3).unwrap().rotate, 270);
    assert!(doc.rotate_pages(&[0], 45).is_err(), "only multiples of 90");
    // Rotation does not lose the inherited boxes.
    let p0 = reload(&doc).page_info(0).unwrap();
    assert_eq!(p0.media_box, Rect::new(0.0, 0.0, 500.0, 700.0));
    assert_eq!(p0.crop_box, Rect::new(50.0, 50.0, 500.0, 600.0));
}

#[test]
fn page_boxes() {
    let mut doc = three_pages();
    doc.set_page_box(1, PageBox::Crop, Rect::new(10.0, 20.0, 110.0, 220.0)).unwrap();
    let back = reload(&doc);
    assert_eq!(back.page_info(1).unwrap().crop_box, Rect::new(10.0, 20.0, 110.0, 220.0));
    assert_eq!(back.page_info(0).unwrap().crop_box, back.page_info(0).unwrap().media_box);
    doc.remove_page_box(1, PageBox::Crop).unwrap();
    let back = reload(&doc);
    assert_eq!(back.page_info(1).unwrap().crop_box, Rect::new(0.0, 0.0, 310.0, 300.0));
    assert!(doc.remove_page_box(1, PageBox::Media).is_err());
}

#[test]
fn edits_flatten_inherited_attributes() {
    let mut doc = load("inherit.pdf");
    let before = doc.page_infos().unwrap();
    doc.move_page(0, 3).unwrap();
    let back = reload(&doc);
    let after = back.page_infos().unwrap();
    for (b, a) in before[1..].iter().zip(&after) {
        assert_eq!((b.media_box, b.crop_box, b.rotate), (a.media_box, a.crop_box, a.rotate));
    }
    let a = &after[3];
    assert_eq!(
        (before[0].media_box, before[0].crop_box, before[0].rotate),
        (a.media_box, a.crop_box, a.rotate)
    );
    for (i, p) in after.iter().enumerate() {
        let d = back.page_dict(i).unwrap();
        assert!(
            d.get(b"Resources").is_some() && d.get(b"MediaBox").is_some(),
            "page {i} has its own attributes"
        );
        let res = back.resolve_dict(p.resources.as_ref()).unwrap();
        assert!(res.get(b"XObject").is_some());
    }
}

#[test]
fn merge_documents() {
    let a = load("classic.pdf");
    let b = load("xrefstream.pdf");
    let c = load("sample.pdf");
    let merged = Document::merge(&[&a, &b, &c, &a]).unwrap();
    let back = reload(&merged);
    assert_eq!(back.page_count().unwrap(), 2 + 2 + 4 + 2);
    let m = markers(&back);
    assert_eq!(&m[..4], ["%page 0", "%page 1", "%page 2", "%page 3"]);
    assert_eq!(&m[8..], ["%page 0", "%page 1"]);
    // Each page keeps its content, boxes and rotation.
    let mut want = Vec::new();
    for src in [&a, &b, &c, &a] {
        for i in 0..src.page_count().unwrap() {
            let p = src.page_info(i).unwrap();
            want.push((p.media_box, p.rotate, src.page_content(i).unwrap()));
        }
    }
    for (i, w) in want.iter().enumerate() {
        let p = back.page_info(i).unwrap();
        assert_eq!((p.media_box, p.rotate), (w.0, w.1), "page {i}");
        assert_eq!(back.page_content(i).unwrap(), w.2, "page {i}");
    }
    // Sources stay untouched.
    assert_eq!(a.page_count().unwrap(), 2);
    // The sample's fonts came along.
    let info = back.page_info(4).unwrap();
    let res = back.resolve_dict(info.resources.as_ref()).unwrap();
    assert!(back.resolve_dict(res.get(b"Font")).is_some_and(|f| !f.is_empty()));
}

#[test]
fn merge_keeps_shared_objects_shared() {
    // inherit.pdf's four pages share one content stream and one image.
    let src = load("inherit.pdf");
    let merged = Document::merge(&[&src]).unwrap();
    let back = reload(&merged);
    let contents: Vec<Object> = (0..4)
        .map(|i| back.page_dict(i).unwrap().get(b"Contents").cloned().unwrap())
        .collect();
    assert!(contents.iter().all(|c| c == &contents[0]), "one shared content stream");
    assert_eq!(back.images_on_pages(&[0, 1, 2, 3]).unwrap().len(), 1);
}

#[test]
fn split_and_extract() {
    let src = load("sample.pdf");
    for i in 0..4 {
        let one = src.extract_pages(&[i]).unwrap();
        let back = reload(&one);
        assert_eq!(back.page_count().unwrap(), 1);
        assert_eq!(back.page_content(0).unwrap(), src.page_content(i).unwrap());
        assert_eq!(back.info("Title").as_deref(), Some("Quarterly Field Report"));
        // Splitting must not drag the whole file along.
        assert!(one.save(&SaveOptions::default()).unwrap().len() < 9374 * 2);
    }
    let pick = src.extract_pages(&[3, 0, 3]).unwrap();
    let back = reload(&pick);
    let got: Vec<Vec<u8>> = (0..3).map(|i| back.page_content(i).unwrap()).collect();
    assert_eq!(
        got,
        [
            src.page_content(3).unwrap(),
            src.page_content(0).unwrap(),
            src.page_content(3).unwrap()
        ]
    );
    assert!(src.extract_pages(&[4]).is_err());
}

#[test]
fn extract_drops_links_to_other_pages() {
    // A page with a link annotation pointing at another page.
    let mut doc = three_pages();
    let target = doc.page_ref(2).unwrap();
    let link = doc.add(Object::Dict(tools_pdf::Dict::from_pairs([
        ("Type", Object::name("Annot")),
        ("Subtype", Object::name("Link")),
        ("Rect", Object::numbers(&[0.0, 0.0, 10.0, 10.0])),
        ("Dest", Object::Array(vec![Object::Ref(target), Object::name("Fit")])),
    ])));
    let p0 = doc.page_ref(0).unwrap();
    doc.get_mut(p0)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Annots", Object::Array(vec![Object::Ref(link)]));
    let one = doc.extract_pages(&[0]).unwrap();
    let out = one.save(&SaveOptions::plain()).unwrap();
    let back = Document::load(out.clone()).unwrap();
    assert_eq!(back.page_count().unwrap(), 1);
    // Page 10's content must not be in the output.
    assert!(!out.windows(8).any(|w| w == b"%page 10"));
}

#[test]
fn add_content_wraps_once() {
    let mut doc = load("classic.pdf");
    let before = doc.page_content(0).unwrap();
    doc.add_content(0, b"1 0 0 rg 0 0 10 10 re f", true).unwrap();
    doc.add_content(0, b"0 1 0 rg 5 5 10 10 re f", true).unwrap();
    doc.add_content(0, b"0 0 0 RG", false).unwrap();
    let back = reload(&doc);
    let ops = content::parse(&back.page_content(0).unwrap()).unwrap();
    let names: Vec<String> = ops.iter().map(|o| String::from_utf8_lossy(&o.operator).into_owned()).collect();
    // Under, then q old Q, then the two additions.
    let q_count = names.iter().filter(|n| *n == "q").count();
    let big_q = names.iter().filter(|n| *n == "Q").count();
    assert_eq!(q_count, big_q, "balanced");
    assert_eq!(names.first().map(String::as_str), Some("q"), "{names:?}");
    let old_ops = content::parse(&before).unwrap().len();
    // q under Q q old Q over over (added content is not wrapped again).
    assert_eq!(ops.len(), 3 + 1 + old_ops + 1 + 3 + 3, "{names:?}");
    let s = String::from_utf8_lossy(&back.page_content(0).unwrap()).into_owned();
    assert!(s.find("0 0 0 RG").unwrap() < s.find("%page 0").unwrap());
    assert!(s.find("%page 0").unwrap() < s.find("1 0 0 rg").unwrap());
    assert!(s.find("1 0 0 rg").unwrap() < s.find("0 1 0 rg").unwrap());
}

#[test]
fn images() {
    let mut doc = Document::new();
    doc.add_page(400.0, 300.0).unwrap();
    for (name, cs) in [("rgb.jpg", "DeviceRGB"), ("gray.jpg", "DeviceGray"), ("cmyk.jpg", "DeviceCMYK")] {
        let data = fixture(name);
        let img = doc.embed_jpeg(&data).unwrap();
        doc.draw_image(0, &img, Rect::from_xywh(10.0, 10.0, img.width as f64, img.height as f64))
            .unwrap();
        let s = doc.get(img.r).unwrap().as_stream().unwrap();
        assert_eq!(s.dict.get_name(b"ColorSpace"), Some(cs.as_bytes()), "{name}");
        assert_eq!(&s.data[..], &data[..], "JPEG bytes are kept");
        assert_eq!(s.dict.get(b"Decode").is_some(), cs == "DeviceCMYK", "{name}");
    }
    // RGBA with partial transparency gets a soft mask; opaque RGBA does not.
    let (w, h) = (7u32, 5u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| [i as u8 * 3, 100, 200, if i % 2 == 0 { 255 } else { 64 }])
        .collect();
    let img = doc.embed_pixels(w, h, PixelFormat::Rgba, &rgba).unwrap();
    doc.draw_image(0, &img, Rect::from_xywh(200.0, 10.0, 70.0, 50.0)).unwrap();
    let opaque: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    let img2 = doc.embed_pixels(w, h, PixelFormat::Rgba, &opaque).unwrap();
    let gray = doc.embed_pixels(w, h, PixelFormat::Gray, &vec![128; (w * h) as usize]).unwrap();
    assert!(doc.embed_pixels(w, h, PixelFormat::Rgb, &[0; 3]).is_err());
    assert!(doc.embed_pixels(0, h, PixelFormat::Rgb, &[]).is_err());
    assert!(doc.embed_jpeg(b"not a jpeg").is_err());

    let back = reload(&doc);
    let found = back.images_on_pages(&[0]).unwrap();
    assert_eq!(found.len(), 4, "three JPEGs and one RGBA");
    let rgba_found = found.iter().find(|f| f.width == 7).unwrap();
    let s = back.get(rgba_found.r).unwrap().as_stream().unwrap().clone();
    let color = back.decode_stream(&s).unwrap();
    let want: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(color, want);
    let mask = back.resolve(s.dict.get(b"SMask").unwrap()).as_stream().unwrap();
    assert_eq!(back.decode_stream(mask).unwrap(), rgba.chunks(4).map(|p| p[3]).collect::<Vec<_>>());

    let d2 = doc.get(img2.r).unwrap().as_stream().unwrap();
    assert!(d2.dict.get(b"SMask").is_none());
    let g = doc.get(gray.r).unwrap().as_stream().unwrap();
    assert_eq!(doc.decode_stream(g).unwrap(), vec![128; 35]);
    // The drawing operators place each image where asked.
    let c = String::from_utf8_lossy(&back.page_content(0).unwrap()).into_owned();
    assert!(c.contains("70 0 0 50 200 10 cm"), "{c}");
}

#[test]
fn n_up_with_forms() {
    let src = load("sample.pdf");
    let mut out = Document::new();
    out.add_page(842.0, 595.0).unwrap();
    let mut imp = Importer::new(&src).unwrap();
    let mut ops = Vec::new();
    for i in 0..2 {
        let form = imp.page_as_form(&mut out, i).unwrap();
        assert_eq!(form.rotate, 0);
        let name = out.add_resource(0, "XObject", "P", Object::Ref(form.r)).unwrap();
        let s = 0.5;
        let m = Matrix::translate(-form.bbox.llx, -form.bbox.lly)
            .then(&Matrix::scale(s, s))
            .then(&Matrix::translate(421.0 * i as f64, 0.0));
        ops.extend(content::xobject_op(&name, &m));
    }
    out.add_content(0, &ops, true).unwrap();
    let back = reload(&out);
    assert_eq!(back.page_count().unwrap(), 1);
    // Both forms decode to the source pages' content.
    let info = back.page_info(0).unwrap();
    let res = back.resolve_dict(info.resources.as_ref()).unwrap();
    let xo = back.resolve_dict(res.get(b"XObject")).unwrap();
    let mut bodies: Vec<Vec<u8>> = xo
        .iter()
        .map(|(_, v)| {
            let s = back.resolve(v).as_stream().unwrap();
            assert_eq!(s.dict.get_name(b"Subtype"), Some(&b"Form"[..]));
            back.decode_stream(s).unwrap()
        })
        .collect();
    bodies.sort();
    let mut want = vec![src.page_content(0).unwrap(), src.page_content(1).unwrap()];
    want.sort();
    assert_eq!(bodies, want);

    // Within one document too.
    let mut doc = load("classic.pdf");
    let form = doc.page_as_form(1).unwrap();
    assert_eq!(form.rotate, 90);
    let name = doc.add_resource(0, "XObject", "Pg", Object::Ref(form.r)).unwrap();
    doc.add_content(0, &content::xobject_op(&name, &Matrix::scale(0.25, 0.25)), true)
        .unwrap();
    let back = reload(&doc);
    assert_eq!(back.page_count().unwrap(), 2);
}

#[test]
fn info_dictionary() {
    let mut doc = load("sample.pdf");
    doc.set_info("Title", Some("Nouveau titre – ü")).unwrap();
    doc.set_info("Author", None).unwrap();
    doc.set_info("Keywords", Some("a, b")).unwrap();
    let back = reload(&doc);
    assert_eq!(back.info("Title").as_deref(), Some("Nouveau titre – ü"));
    assert_eq!(back.info("Author"), None);
    assert_eq!(back.info("Keywords").as_deref(), Some("a, b"));
    doc.clear_info();
    let back = reload(&doc);
    assert_eq!(back.info("Title"), None);
}

#[test]
fn blank_pages_and_insert() {
    let mut doc = three_pages();
    let i = doc.add_page(100.0, 50.0).unwrap();
    assert_eq!(i, 3);
    let other = load("classic.pdf");
    let mut imp = Importer::new(&other).unwrap();
    let refs = imp.import_pages(&mut doc, &[1]).unwrap();
    doc.insert_pages(0, &refs).unwrap();
    let back = reload(&doc);
    assert_eq!(back.page_count().unwrap(), 5);
    let m = markers(&back);
    assert_eq!(m, ["%page 1", "%page 8", "%page 9", "%page 10", "?"]);
    assert_eq!(back.page_info(0).unwrap().rotate, 90);
    assert_eq!(back.page_info(4).unwrap().media_box, Rect::new(0.0, 0.0, 100.0, 50.0));
}

#[test]
fn dedupe_identical_streams() {
    let a = load("classic.pdf");
    let mut merged = Document::merge(&[&a, &a]).unwrap();
    let before = merged.save(&SaveOptions::plain()).unwrap().len();
    let n = merged.dedupe_streams().unwrap();
    assert_eq!(n, 2, "the second copy's two content streams");
    let after = merged.save(&SaveOptions::plain()).unwrap();
    assert!(after.len() < before);
    let back = Document::load(after).unwrap();
    assert_eq!(markers(&back), ["%page 0", "%page 1", "%page 0", "%page 1"]);
}
