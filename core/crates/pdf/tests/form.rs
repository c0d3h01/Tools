//! Form fields: listing and flattening. `tests/dump.rs` sends flattened
//! files to the renderer, which must render them as it renders the forms.

mod common;

use common::*;
use tools_pdf::{Document, FieldKind, Object, SaveOptions};

#[test]
fn lists_fields() {
    let doc = load("form.pdf");
    let fields = doc.form_fields().unwrap();
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["fullname", "email", "notes", "agree"]);
    assert_eq!(fields[0].kind, FieldKind::Text);
    assert_eq!(fields[3].kind, FieldKind::Button);
    assert_eq!(fields[3].value.as_deref(), Some("Off"));
    assert!(fields.iter().all(|f| f.widgets.len() == 1 && f.widgets[0].0 == Some(0)));
    assert!(load("sample.pdf").form_fields().unwrap().is_empty());

    let doc = filled_form_doc();
    let fields = doc.form_fields().unwrap();
    let got: Vec<(&str, FieldKind, Option<&str>, usize)> = fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.value.as_deref(), f.widgets.len()))
        .collect();
    assert_eq!(
        got,
        [
            ("person.name", FieldKind::Text, Some("Ada Lovelace"), 1),
            ("agree", FieldKind::Button, Some("Yes"), 1),
            ("choice", FieldKind::Button, Some("b"), 2),
            ("turned", FieldKind::Text, None, 1),
            ("hidden", FieldKind::Text, None, 1),
        ]
    );
    assert_eq!(fields[2].flags, 49152);
}

#[test]
fn flattening() {
    for mut doc in [load("form.pdf"), filled_form_doc()] {
        let before = doc.page_count().unwrap();
        let drawn = doc.flatten_form().unwrap();
        assert!(drawn >= 4, "{drawn}");
        let back = Document::load(doc.save(&SaveOptions::default()).unwrap()).unwrap();
        assert_eq!(back.page_count().unwrap(), before);
        assert!(back.catalog().unwrap().get(b"AcroForm").is_none());
        assert!(back.form_fields().unwrap().is_empty());
        let page = back.page_dict(0).unwrap();
        let annots = page
            .get(b"Annots")
            .map(|a| back.resolve(a).as_array().unwrap().clone())
            .unwrap_or_default();
        for a in &annots {
            assert_ne!(back.resolve_dict(Some(a)).unwrap().get_name(b"Subtype"), Some(&b"Widget"[..]));
        }
        let content = String::from_utf8(back.page_content(0).unwrap()).unwrap();
        assert_eq!(content.matches(" Do").count(), drawn);
    }
    // The filled form: five widgets drawn (the hidden one is not), the link
    // stays, and the turned appearance is fitted to its rectangle.
    let mut doc = filled_form_doc();
    assert_eq!(doc.flatten_form().unwrap(), 5);
    let page = doc.page_dict(0).unwrap();
    assert_eq!(doc.resolve(page.get(b"Annots").unwrap()).as_array().unwrap().len(), 1);
    let content = String::from_utf8(doc.page_content(0).unwrap()).unwrap();
    assert!(content.contains("1 0 0 1 20 250 cm"), "{content}");
    // Matrix [0 1 -1 0 0 0] turns the 40x20 box into x -20..0, y 0..40;
    // fitted to 150,100 - 170,140 with no scaling: shift by 170, 100.
    assert!(content.contains("1 0 0 1 170 100 cm"), "{content}");
    // Flattening twice does nothing more.
    assert_eq!(doc.flatten_form().unwrap(), 0);
}

#[test]
fn damaged_forms() {
    let mut doc = filled_form_doc();
    // Fields that loop and point at nothing.
    let acro = doc.catalog().unwrap().get(b"AcroForm").cloned().unwrap();
    let mut acro = acro.as_dict().unwrap().clone();
    let loop_ref = doc.add(Object::Null);
    doc.set(
        loop_ref,
        Object::Dict(tools_pdf::Dict::from_pairs([
            ("T", Object::string("loop")),
            ("Kids", Object::Array(vec![Object::Ref(loop_ref), Object::Int(7)])),
        ])),
    );
    let mut fields = acro.get(b"Fields").unwrap().as_array().unwrap().clone();
    fields.push(Object::Ref(loop_ref));
    fields.push(Object::Ref(tools_pdf::ObjRef::new(9999, 0)));
    acro.set("Fields", Object::Array(fields));
    doc.catalog_mut().unwrap().set("AcroForm", Object::Dict(acro));
    let fields = doc.form_fields().unwrap();
    assert!(fields.len() >= 5);
    // Widgets without appearances or with empty boxes are removed, not
    // drawn.
    let page = doc.page_ref(0).unwrap();
    let w = doc.add(Object::Dict(tools_pdf::Dict::from_pairs([
        ("Subtype", Object::name("Widget")),
        ("Rect", Object::numbers(&[0.0, 0.0, 0.0, 0.0])),
    ])));
    let annots = doc.page_dict(0).unwrap().get(b"Annots").unwrap().as_array().unwrap().clone();
    let mut annots = annots;
    annots.push(Object::Ref(w));
    annots.push(Object::Int(3));
    doc.get_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Annots", Object::Array(annots));
    assert_eq!(doc.flatten_form().unwrap(), 5);
    assert!(Document::load(doc.save(&SaveOptions::default()).unwrap()).is_ok());
}
