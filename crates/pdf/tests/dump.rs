//! Writes edited files for the raster comparison in
//! `tests/oracle/compare_rasters.py`, when `TOOLS_PDF_DUMP` names a
//! directory. Without it this test only checks that every case runs and
//! that the page counts match `tests/oracle/raster_digests.txt`, which the
//! script wrote after comparing the rasters.

mod common;

use std::collections::BTreeMap;

use common::*;
use tools_pdf::{
    content, Color, Document, Encryption, EncryptionAlgorithm, Glyph, Importer, LoadOptions, Matrix, Object, Permissions, PixelFormat,
    Rect, RenderMode, SaveOptions, StandardFont, TextRun,
};

/// Each case: output name, the file, and how the script should check it
/// (`same:<src>`, `rotate:<src>:<deg>`, `pages:<src>:<i,j,...>` or `new`),
/// optionally followed by `upw=<hex>` and `opw=<hex>` passwords.
fn cases() -> Vec<(String, Vec<u8>, String)> {
    let mut out = Vec::new();
    for name in LOADABLE {
        let doc = load(name);
        let stem = name.trim_end_matches(".pdf");
        // Files the renderer cannot read itself are compared with an intact
        // equivalent.
        let check = match *name {
            "bad_offsets.pdf" | "no_xref.pdf" | "xref_from_one.pdf" | "leading_garbage.pdf" | "loose_pages.pdf" => {
                "same:repair_reference.pdf".to_string()
            }
            "hybrid_free.pdf" => "same:hybrid.pdf".to_string(),
            "wrong_length.pdf" => "same:wrong_length_reference.pdf".to_string(),
            "tree_cycle.pdf" => "new".to_string(),
            _ => format!("same:{name}"),
        };
        out.push((format!("rt_{stem}.pdf"), doc.save(&SaveOptions::default()).unwrap(), check.clone()));
        out.push((format!("rtrepair_{stem}.pdf"), doc.save(&SaveOptions::repair()).unwrap(), check));
    }
    let sample = load("sample.pdf");
    let n = sample.page_count().unwrap();

    let mut d = load("sample.pdf");
    d.rotate_pages(&(0..n).collect::<Vec<_>>(), 90).unwrap();
    out.push((
        "rotate90_sample.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "rotate:sample.pdf:90".into(),
    ));

    let mut d = load("inherit.pdf");
    d.rotate_pages(&[0, 1, 2, 3], 270).unwrap();
    out.push((
        "rotate270_inherit.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "rotate:inherit.pdf:270".into(),
    ));

    let mut d = load("sample.pdf");
    d.set_page_order(&[3, 1, 1, 0]).unwrap();
    out.push((
        "reorder_sample.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "pages:sample.pdf:3,1,1,0".into(),
    ));

    let mut d = load("inherit.pdf");
    d.delete_pages(&[1]).unwrap();
    d.duplicate_page(0).unwrap();
    out.push((
        "deldup_inherit.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "pages:inherit.pdf:0,0,2,3".into(),
    ));

    let d = sample.extract_pages(&[2]).unwrap();
    out.push((
        "extract_sample_3.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "pages:sample.pdf:2".into(),
    ));

    let a = load("classic.pdf");
    let f = load("filters.pdf");
    let d = Document::merge(&[&a, &sample, &f]).unwrap();
    out.push((
        "merge.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "concat:classic.pdf,sample.pdf,filters.pdf".into(),
    ));

    // Additions: drawn on top, checked by eye and by digest.
    let mut d = load("sample.pdf");
    let jpg = d.embed_jpeg(&fixture("rgb.jpg")).unwrap();
    d.draw_image(0, &jpg, Rect::from_xywh(50.0, 600.0, 140.0, 90.0)).unwrap();
    let cmyk = d.embed_jpeg(&fixture("cmyk.jpg")).unwrap();
    d.draw_image(0, &cmyk, Rect::from_xywh(250.0, 600.0, 160.0, 90.0)).unwrap();
    let (w, h) = (40u32, 30u32);
    let px: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i % w * 6) as u8, (i / w * 8) as u8, 120, if (i % w) < 20 { 255 } else { 90 }])
        .collect();
    let img = d.embed_pixels(w, h, PixelFormat::Rgba, &px).unwrap();
    d.draw_image(0, &img, Rect::from_xywh(50.0, 450.0, 200.0, 150.0)).unwrap();
    d.add_content(1, b"0 0 1 RG 4 w 20 20 m 500 800 l S", true).unwrap();
    out.push(("draw_sample.pdf".into(), d.save(&Default::default()).unwrap(), "new".into()));

    // Four sample pages on one landscape A4 sheet.
    let mut d = Document::new();
    d.add_page(841.89, 595.28).unwrap();
    let mut imp = Importer::new(&sample).unwrap();
    let mut ops = Vec::new();
    for i in 0..4 {
        let form = imp.page_as_form(&mut d, i).unwrap();
        let name = d.add_resource(0, "XObject", "P", Object::Ref(form.r)).unwrap();
        let (cx, cy) = ((i % 2) as f64 * 420.945, if i < 2 { 297.64 } else { 0.0 });
        let s = 297.64 / form.bbox.height();
        let m = Matrix::translate(-form.bbox.llx, -form.bbox.lly)
            .then(&Matrix::scale(s, s))
            .then(&Matrix::translate(cx + 100.0, cy));
        ops.extend(content::xobject_op(&name, &m));
    }
    d.add_content(0, &ops, true).unwrap();
    out.push(("nup_sample.pdf".into(), d.save(&Default::default()).unwrap(), "new".into()));

    // Encryption: written files open in the renderer with either password,
    // and not with a wrong one; unlocked fixtures render as the plain file.
    let hexed = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let random: Vec<u8> = (0..32u8).collect();
    for (algorithm, label) in [(EncryptionAlgorithm::Aes256, "aes256"), (EncryptionAlgorithm::Aes128, "aes128")] {
        for (src, user, owner) in [("sample.pdf", "user pw", "owner pw"), ("enc_plain.pdf", "", "owner")] {
            let e = Encryption {
                algorithm,
                permissions: Permissions {
                    print: false,
                    ..Permissions::all()
                },
                ..Encryption::aes256(user, owner, &random)
            };
            let data = load(src)
                .save(&SaveOptions {
                    encryption: Some(e),
                    ..Default::default()
                })
                .unwrap();
            let stem = src.trim_end_matches(".pdf");
            out.push((
                format!("{label}_{stem}.pdf"),
                data,
                format!("same:{src} upw={} opw={}", hexed(user), hexed(owner)),
            ));
        }
    }
    // Text: each sample is compared with the same line drawn by an
    // independent rasterizer, and the extracted text must match.
    for case in TEXT_CASES {
        let data = text_case_doc(case).0.save(&Default::default()).unwrap();
        out.push((
            format!("text_{}.pdf", case.label),
            data,
            format!("text:{}:{} t={}", case.font, case.index, hexed(case.text)),
        ));
    }
    let (data, text) = text_features_doc();
    out.push(("text_features.pdf".into(), data, format!("new t={}", hexed(&text))));

    // Forms: flattened files render like the forms.
    let mut d = load("form.pdf");
    d.flatten_form().unwrap();
    out.push((
        "flatten_form.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "same:form.pdf".into(),
    ));
    let mut d = filled_form_doc();
    out.push(("form_filled.pdf".into(), d.save(&Default::default()).unwrap(), "new".into()));
    d.flatten_form().unwrap();
    out.push((
        "flatten_filled.pdf".into(),
        d.save(&Default::default()).unwrap(),
        "same:form_filled.pdf".into(),
    ));

    // Outlines carried by extract and merge (the pages; the outline itself
    // is compared in tests/outline.rs).
    let o = load("outline.pdf");
    out.push((
        "extract_outline.pdf".into(),
        o.extract_pages(&[3, 1, 1]).unwrap().save(&Default::default()).unwrap(),
        "pages:outline.pdf:3,1,1".into(),
    ));

    for name in [
        "enc_rc4_40.pdf",
        "enc_aes256_r6.pdf",
        "enc_aes256_objstm.pdf",
        "enc_crypt_filter.pdf",
    ] {
        let opts = LoadOptions {
            password: Some("owner".into()),
            ..Default::default()
        };
        let doc = Document::load_with(fixture(name), &opts).unwrap();
        let stem = name.trim_end_matches(".pdf");
        out.push((
            format!("unlock_{stem}.pdf"),
            doc.save(&Default::default()).unwrap(),
            "same:enc_plain.pdf".into(),
        ));
    }
    out
}

/// A page of text features: a ligature glyph standing for two letters, the
/// same glyph with two different texts (so the run carries `ActualText`),
/// render modes, colours, opacity, rotation, scaling and a raised glyph.
/// Returns the file and the text that extraction should find.
fn text_features_doc() -> (Vec<u8>, String) {
    let mut doc = Document::new();
    doc.add_page(400.0, 300.0).unwrap();
    let caladea = fixture("../../../font/tests/data/caladea-regular.ttf");
    let font = tools_font::Font::parse(&caladea).unwrap();
    let fi = font.glyph_index('\u{FB01}').unwrap();
    let adv = f32::from(font.advance_width(fi));
    let f = doc.add_font(caladea.clone()).unwrap();
    let mut glyphs = doc.layout_text(f, "ofce").unwrap();
    glyphs.insert(
        2,
        Glyph {
            id: fi,
            advance: adv,
            x_offset: 0.0,
            y_offset: 0.0,
            text: "fi".into(),
        },
    );
    doc.draw_text(0, &TextRun::new(f, 30.0, glyphs, 20.0, 250.0)).unwrap();
    let mut run = TextRun::new(f, 20.0, doc.layout_text(f, "Outlined red").unwrap(), 20.0, 200.0);
    run.render_mode = RenderMode::FillStroke;
    run.fill = Some(Color::Rgb(1.0, 0.0, 0.0));
    run.stroke = Some(Color::Cmyk(0.0, 0.0, 0.0, 1.0));
    run.line_width = Some(0.5);
    doc.draw_text(0, &run).unwrap();
    let mut run = TextRun::new(f, 20.0, doc.layout_text(f, "Half seen").unwrap(), 20.0, 160.0);
    run.opacity = Some(0.5);
    run.horizontal_scaling = 150.0;
    doc.draw_text(0, &run).unwrap();
    let mut run = TextRun::new(f, 18.0, doc.layout_text(f, "Turned").unwrap(), 300.0, 40.0);
    run.matrix = Some(Matrix::rotate(30.0));
    run.fill = Some(Color::Gray(0.3));
    doc.draw_text(0, &run).unwrap();
    let mut glyphs = doc.layout_text(f, "x2 y").unwrap();
    glyphs[1].y_offset = 400.0;
    glyphs[2].x_offset = 200.0;
    doc.draw_text(0, &TextRun::new(f, 20.0, glyphs, 20.0, 120.0)).unwrap();
    let h = doc.add_standard_font(StandardFont::Helvetica).unwrap();
    let mut run = TextRun::new(h, 14.0, doc.layout_text(h, "Invisible layer").unwrap(), 20.0, 80.0);
    run.render_mode = RenderMode::Invisible;
    doc.draw_text(0, &run).unwrap();
    // The same glyph as "fi" earlier, now standing for "ﬁ": ActualText.
    let mut glyphs = doc.layout_text(f, "dene").unwrap();
    glyphs.insert(
        1,
        Glyph {
            id: fi,
            advance: adv,
            x_offset: 0.0,
            y_offset: 0.0,
            text: "FI".into(),
        },
    );
    doc.draw_text(0, &TextRun::new(f, 20.0, glyphs, 20.0, 40.0)).unwrap();
    // The turned word is left out: extraction orders rotated text by position.
    let text = "office Outlined red Half seen x2 y Invisible layer dFIene".to_string();
    (doc.save(&Default::default()).unwrap(), text)
}

/// The user password a case's check names (`upw=<hex>`), if any.
fn user_password(check: &str) -> Option<String> {
    let hex = check.split_whitespace().find_map(|f| f.strip_prefix("upw="))?;
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    Some(String::from_utf8(bytes).unwrap())
}

#[test]
fn dump_for_raster_comparison() {
    let cases = cases();
    let counts: BTreeMap<String, usize> = cases
        .iter()
        .map(|(name, data, check)| {
            let opts = LoadOptions {
                password: user_password(check),
                ..Default::default()
            };
            (
                name.clone(),
                Document::load_with(data.clone(), &opts).unwrap().page_count().unwrap(),
            )
        })
        .collect();
    if let Ok(dir) = std::env::var("TOOLS_PDF_DUMP") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut manifest = String::new();
        for (name, data, check) in &cases {
            std::fs::write(dir.join(name), data).unwrap();
            manifest.push_str(&format!("{name} {check}\n"));
        }
        std::fs::write(dir.join("manifest.txt"), manifest).unwrap();
    }
    // The committed digests list page counts the script saw.
    let digests = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/oracle/raster_digests.txt"))
        .unwrap_or_default();
    let mut checked = 0;
    for line in digests.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 3 {
            continue;
        }
        let want: usize = f[1].parse().unwrap();
        assert_eq!(counts.get(f[0]), Some(&want), "{}", f[0]);
        checked += 1;
    }
    if !digests.is_empty() {
        assert_eq!(checked, counts.len(), "every case has a committed digest");
    }
}
