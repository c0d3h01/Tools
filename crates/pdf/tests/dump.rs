//! Writes edited files for the raster comparison in
//! `tests/oracle/compare_rasters.py`, when `TOOLS_PDF_DUMP` names a
//! directory. Without it this test only checks that every case runs and
//! that the page counts match `tests/oracle/raster_digests.txt`, which the
//! script wrote after comparing the rasters.

mod common;

use std::collections::BTreeMap;

use common::*;
use tools_pdf::{content, Document, Importer, Matrix, Object, PixelFormat, Rect, SaveOptions};

/// Each case: output name, the file, and how the script should check it
/// (`same:<src>`, `rotate:<src>:<deg>`, `pages:<src>:<i,j,...>` or `new`).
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
    out
}

#[test]
fn dump_for_raster_comparison() {
    let cases = cases();
    let counts: BTreeMap<String, usize> = cases
        .iter()
        .map(|(name, data, _)| (name.clone(), Document::load(data.clone()).unwrap().page_count().unwrap()))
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
