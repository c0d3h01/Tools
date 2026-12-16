//! Text with embedded and standard fonts: the font objects, subsets,
//! widths and `ToUnicode` maps are checked here offline; rendering and text
//! extraction by the renderer are checked by `tests/oracle/compare_rasters.py`
//! over the files `tests/dump.rs` writes.

mod common;

use std::collections::HashMap;

use common::*;
use tools_font::Font;
use tools_pdf::{content, Color, Document, Glyph, Matrix, Object, RenderMode, SaveOptions, StandardFont, TextRun};

/// Regenerates the small Devanagari and CJK font subsets in `tests/data`
/// from fonts installed on a development machine.
#[test]
#[ignore]
fn make_text_fonts() {
    use tools_font::{subset, Hinting, SubsetOptions};
    let out = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    // Noto Sans Devanagari 2.006, the unhinted static Regular; set
    // NOTO_SANS_DEVANAGARI to its path if it is not installed there.
    let noto = std::env::var("NOTO_SANS_DEVANAGARI")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf".to_string());
    for (src, index, dst, text) in [
        (noto.as_str(), 0, "noto-sans-devanagari-subset.ttf", "नमस्ते दुनिया हिन्दी "),
        (
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            0,
            "wqy-zenhei-subset.ttf",
            "你好，世界 こんにちは 文字",
        ),
    ] {
        let data = std::fs::read(src).unwrap();
        let font = Font::parse_index(&data, index).unwrap();
        let mut glyphs: Vec<u16> = text.chars().filter_map(|c| font.glyph_index(c)).collect();
        glyphs.sort_unstable();
        glyphs.dedup();
        let mut opts = SubsetOptions::new(&glyphs);
        opts.keep_glyph_ids = false;
        opts.hinting = Hinting::Drop;
        let s = subset(&font, &opts).unwrap();
        std::fs::write(format!("{out}/{dst}"), &s.font).unwrap();
    }
}

/// What a reader sees of one text run: the text through `ToUnicode` (or
/// WinAnsi), the codes, and where each code is drawn in text-space units of
/// 1/1000 em, from `/W` (or `/Widths`) and the `TJ` adjustments.
struct Seen {
    text: String,
    codes: Vec<u16>,
    pens: Vec<f64>,
    actual_text: Option<String>,
}

/// How to read a font's codes: two-byte or not, code to text, code to
/// width, and the default width.
type Decoder = (bool, HashMap<u16, String>, HashMap<u16, f64>, f64);

fn parse_hex(s: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = s.iter().filter(|c| c.is_ascii_hexdigit()).copied().collect();
    digits
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
        .collect()
}

/// Reads the `bfchar` entries of a ToUnicode CMap.
fn read_cmap(data: &[u8]) -> HashMap<u16, String> {
    let text = String::from_utf8_lossy(data);
    let mut out = HashMap::new();
    let mut in_bfchar = false;
    for line in text.lines() {
        if line.ends_with("beginbfchar") {
            in_bfchar = true;
        } else if line == "endbfchar" {
            in_bfchar = false;
        } else if in_bfchar {
            let parts: Vec<&str> = line.split(['<', '>', ' ']).filter(|s| !s.is_empty()).collect();
            let code = u16::from_str_radix(parts[0], 16).unwrap();
            let dst = parse_hex(parts[1].as_bytes());
            let units: Vec<u16> = dst.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            out.insert(code, String::from_utf16(&units).unwrap());
        }
    }
    out
}

/// `/W` as a map from CID to width.
fn read_w(doc: &Document, cid_font: &tools_pdf::Dict) -> (HashMap<u16, f64>, f64) {
    let dw = cid_font.get(b"DW").and_then(Object::as_f64).unwrap_or(1000.0);
    assert!(cid_font.get(b"DW").is_none_or(|d| d.as_int().is_some()), "DW must be an integer");
    let mut out = HashMap::new();
    let w = cid_font
        .get(b"W")
        .map(|w| doc.resolve(w).as_array().unwrap().clone())
        .unwrap_or_default();
    let mut i = 0;
    while i < w.len() {
        let first = w[i].as_int().unwrap() as u16;
        match &w[i + 1] {
            Object::Array(list) => {
                for (k, v) in list.iter().enumerate() {
                    out.insert(first + k as u16, v.as_f64().unwrap());
                }
                i += 2;
            }
            last => {
                let last = last.as_int().unwrap() as u16;
                let v = w[i + 2].as_f64().unwrap();
                for c in first..=last {
                    out.insert(c, v);
                }
                i += 3;
            }
        }
    }
    (out, dw)
}

/// Reads every text run of page `page` back.
fn read_runs(doc: &Document, page: usize) -> Vec<Seen> {
    let res = doc.resolve_dict(doc.page_dict(page).unwrap().get(b"Resources")).unwrap().clone();
    let fonts = doc.resolve_dict(res.get(b"Font")).unwrap().clone();
    let ops = content::parse(&doc.page_content(page).unwrap()).unwrap();
    let mut runs = Vec::new();
    let mut cur: Option<Seen> = None;
    let mut pen = 0.0;
    let mut decoder: Option<Decoder> = None;
    let mut actual = None;
    for op in ops {
        match op.operator.as_slice() {
            b"BDC" => {
                let props = op.operands[1].as_dict().unwrap();
                let b = props.get(b"ActualText").unwrap().as_str_bytes().unwrap();
                let units: Vec<u16> = b[2..].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                actual = Some(String::from_utf16(&units).unwrap());
            }
            b"BT" => {
                pen = 0.0;
                cur = Some(Seen {
                    text: String::new(),
                    codes: Vec::new(),
                    pens: Vec::new(),
                    actual_text: actual.take(),
                })
            }
            b"Tf" => {
                let name = op.operands[0].as_name().unwrap();
                let font = doc.resolve_dict(fonts.get(name)).unwrap();
                decoder = None;
                if font.get_name(b"Subtype") != Some(b"Type0") && !font.contains(b"Widths") {
                    // Another program's font: not read here.
                    continue;
                }
                decoder = Some(match font.get_name(b"Subtype").unwrap() {
                    b"Type0" => {
                        let descendant = doc.resolve(&font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]).clone();
                        let (w, dw) = read_w(doc, descendant.as_dict().unwrap());
                        let tu = doc.resolve(font.get(b"ToUnicode").unwrap()).as_stream().unwrap().clone();
                        (true, read_cmap(&doc.decode_stream(&tu).unwrap()), w, dw)
                    }
                    _ => {
                        let widths = doc.resolve(font.get(b"Widths").unwrap()).as_array().unwrap().clone();
                        let first = font.get_int(b"FirstChar").unwrap() as u16;
                        let w = widths
                            .iter()
                            .enumerate()
                            .map(|(i, v)| (first + i as u16, v.as_f64().unwrap()))
                            .collect();
                        let names = (0u16..=255)
                            .filter_map(|c| StandardFont::decode(c as u8).map(|ch| (c, ch.to_string())))
                            .collect();
                        (false, names, w, 0.0)
                    }
                });
            }
            b"TJ" => {
                let Some((two, map, w, dw)) = decoder.as_ref() else { continue };
                let run = cur.as_mut().unwrap();
                for item in op.operands[0].as_array().unwrap() {
                    match item {
                        Object::String(s) => {
                            let bytes = &s.bytes;
                            let codes: Vec<u16> = if *two {
                                bytes.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect()
                            } else {
                                bytes.iter().map(|&b| u16::from(b)).collect()
                            };
                            for c in codes {
                                run.text.push_str(map.get(&c).map_or("", String::as_str));
                                run.codes.push(c);
                                run.pens.push(pen);
                                pen += w.get(&c).copied().unwrap_or(*dw);
                            }
                        }
                        n => pen -= n.as_f64().unwrap(),
                    }
                }
            }
            b"ET" => runs.push(cur.take().unwrap()),
            _ => {}
        }
    }
    runs
}

fn saved(doc: &Document) -> Document {
    Document::load(doc.save(&SaveOptions::default()).unwrap()).unwrap()
}

fn case_font(case: &TextCase) -> Option<Vec<u8>> {
    (!case.font.starts_with("std:")).then(|| std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(case.font)).unwrap())
}

#[test]
fn text_reads_back() {
    for case in TEXT_CASES {
        let (doc, font) = text_case_doc(case);
        let glyphs = doc.layout_text(font, case.text).unwrap();
        let back = saved(&doc);
        let runs = read_runs(&back, 0);
        assert_eq!(runs.len(), 1, "{}", case.label);
        assert_eq!(runs[0].text, case.text, "{}", case.label);
        assert!(runs[0].actual_text.is_none());
        // Pen positions match the layout's advances.
        let upem = f64::from(doc.font_metrics(font).unwrap().units_per_em);
        let mut want = 0.0;
        assert_eq!(glyphs.len(), runs[0].pens.len());
        for (g, pen) in glyphs.iter().zip(&runs[0].pens) {
            assert!((want - pen).abs() < 0.01, "{}: {want} vs {pen}", case.label);
            want += f64::from(g.advance) * 1000.0 / upem;
        }
    }
}

fn caladea() -> Vec<u8> {
    fixture("../../../font/tests/data/caladea-regular.ttf")
}

/// The Type0 font, its CIDFont and its descriptor.
fn font_parts(doc: &Document, page: usize) -> Vec<(tools_pdf::Dict, tools_pdf::Dict, tools_pdf::Dict)> {
    let res = doc.resolve_dict(doc.page_dict(page).unwrap().get(b"Resources")).unwrap();
    let fonts = doc.resolve_dict(res.get(b"Font")).unwrap();
    let mut out = Vec::new();
    for (_, f) in fonts.iter() {
        let t0 = doc.resolve_dict(Some(f)).unwrap().clone();
        if t0.get_name(b"Subtype") != Some(b"Type0") {
            continue;
        }
        let cid = doc
            .resolve(&t0.get(b"DescendantFonts").unwrap().as_array().unwrap()[0])
            .as_dict()
            .unwrap()
            .clone();
        let fd = doc.resolve_dict(cid.get(b"FontDescriptor")).unwrap().clone();
        out.push((t0, cid, fd));
    }
    out
}

#[test]
fn embedded_fonts_are_subsets() {
    for case in TEXT_CASES {
        let Some(original) = case_font(case) else { continue };
        let original = Font::parse_index(&original, case.index).unwrap();
        let (doc, font) = text_case_doc(case);
        let back = saved(&doc);
        let parts = font_parts(&back, 0);
        assert_eq!(parts.len(), 1, "{}", case.label);
        let (t0, cid, fd) = &parts[0];
        assert_eq!(t0.get_name(b"Encoding"), Some(&b"Identity-H"[..]));
        let base = t0.get_name(b"BaseFont").unwrap();
        assert_eq!(base, cid.get_name(b"BaseFont").unwrap());
        assert_eq!(base, fd.get_name(b"FontName").unwrap());
        assert!(
            base.len() > 7 && base[6] == b'+' && base[..6].iter().all(u8::is_ascii_uppercase),
            "{}",
            case.label
        );
        assert_eq!(&base[7..], original.pdf_metrics().postscript_name.as_bytes(), "{}", case.label);
        let flags = fd.get_int(b"Flags").unwrap();
        assert_eq!(flags & 4, 4, "symbolic");
        assert_eq!(flags & 32, 0, "not nonsymbolic");
        let (w, dw) = read_w(&back, cid);
        let used: Vec<u16> = doc.layout_text(font, case.text).unwrap().iter().map(|g| g.id).collect();
        let upem = f64::from(original.units_per_em());
        for &g in &used {
            let want = f64::from(original.advance_width(g)) * 1000.0 / upem;
            let got = w.get(&g).copied().unwrap_or(dw);
            assert!((want - got).abs() < 0.001, "{} glyph {g}: {want} vs {got}", case.label);
        }
        match cid.get_name(b"Subtype").unwrap() {
            b"CIDFontType2" => {
                let file = back.resolve(fd.get(b"FontFile2").unwrap()).as_stream().unwrap().clone();
                let data = back.decode_stream(&file).unwrap();
                assert_eq!(file.dict.get_int(b"Length1"), Some(data.len() as i64));
                let sub = Font::parse(&data).unwrap();
                assert!(
                    sub.glyph_count() <= used.len() as u16 + 1 + 64,
                    "{}: {} glyphs",
                    case.label,
                    sub.glyph_count()
                );
                let map = back.resolve(cid.get(b"CIDToGIDMap").unwrap()).as_stream().unwrap().clone();
                let map = back.decode_stream(&map).unwrap();
                for &g in &used {
                    let at = usize::from(g) * 2;
                    let new = u16::from_be_bytes([map[at], map[at + 1]]);
                    assert_eq!(
                        u32::from(sub.advance_width(new)) * u32::from(original.units_per_em()),
                        u32::from(original.advance_width(g)) * u32::from(sub.units_per_em()),
                        "{} glyph {g} -> {new}",
                        case.label
                    );
                    if g != 0 {
                        assert_ne!(new, 0, "{} glyph {g}", case.label);
                    }
                }
            }
            b"CIDFontType0" => {
                let file = back.resolve(fd.get(b"FontFile3").unwrap()).as_stream().unwrap().clone();
                assert_eq!(file.dict.get_name(b"Subtype"), Some(&b"CIDFontType0C"[..]));
                let data = back.decode_stream(&file).unwrap();
                // A bare CFF font: major version 1.
                assert_eq!(data[0], 1, "{}", case.label);
                assert!(cid.get(b"CIDToGIDMap").is_none());
            }
            other => panic!("{}: {}", case.label, String::from_utf8_lossy(other)),
        }
    }
    // Subsetting shrinks a whole font.
    let mut doc = Document::new();
    doc.add_page(200.0, 100.0).unwrap();
    let f = doc.add_font(caladea()).unwrap();
    let g = doc.layout_text(f, "Hi").unwrap();
    doc.draw_text(0, &TextRun::new(f, 12.0, g, 10.0, 10.0)).unwrap();
    let out = doc.save(&SaveOptions::default()).unwrap();
    assert!(out.len() < caladea().len() / 4, "{} bytes", out.len());
}

#[test]
fn standard_fonts() {
    let mut doc = Document::new();
    doc.add_page(300.0, 300.0).unwrap();
    for (i, f) in StandardFont::all().into_iter().enumerate() {
        let h = doc.add_standard_font(f).unwrap();
        assert_eq!(doc.add_standard_font(f).unwrap(), h, "added once");
        let g = doc.layout_text(h, "Ab €").unwrap();
        assert_eq!(g.iter().map(|g| g.id).collect::<Vec<_>>(), vec![65, 98, 32, 128]);
        assert_eq!(g[0].advance, f32::from(f.width(65)));
        doc.draw_text(0, &TextRun::new(h, 10.0, g, 10.0, 10.0 + 20.0 * i as f64)).unwrap();
        let d = doc.get(h.r).unwrap().as_dict().unwrap();
        assert_eq!(d.get_name(b"BaseFont"), Some(f.name().as_bytes()));
        assert_eq!(d.get(b"Widths").unwrap().as_array().unwrap().len(), 224);
        assert!(doc.layout_text(h, "日本").is_err());
    }
    let back = saved(&doc);
    let runs = read_runs(&back, 0);
    assert_eq!(runs.len(), 12);
    assert!(runs.iter().all(|r| r.text == "Ab €"));
    assert_eq!(StandardFont::from_name("Arial"), Some(StandardFont::Helvetica));
    assert!(StandardFont::can_encode("café – “€”") && !StandardFont::can_encode("Ω"));
}

#[test]
fn ligatures_and_actual_text() {
    let mut doc = Document::new();
    doc.add_page(300.0, 200.0).unwrap();
    let data = caladea();
    let font = Font::parse(&data).unwrap();
    let fi = font.glyph_index('\u{FB01}').unwrap();
    let f = doc.add_font(data.clone()).unwrap();
    let mut g = doc.layout_text(f, "ofce").unwrap();
    g.insert(
        2,
        Glyph {
            id: fi,
            advance: f32::from(font.advance_width(fi)),
            x_offset: 0.0,
            y_offset: 0.0,
            text: "fi".into(),
        },
    );
    doc.draw_text(0, &TextRun::new(f, 20.0, g.clone(), 10.0, 150.0)).unwrap();
    // A cluster drawn by two glyphs: the text goes on the first.
    let mut two = doc.layout_text(f, "ab").unwrap();
    two[1].text.clear();
    two[0].text = "x".into();
    doc.draw_text(0, &TextRun::new(f, 20.0, two, 10.0, 100.0)).unwrap();
    // The ligature glyph again, standing for other text.
    let mut g2 = doc.layout_text(f, "d").unwrap();
    g2.push(Glyph {
        text: "FI".into(),
        ..g[2].clone()
    });
    doc.draw_text(0, &TextRun::new(f, 20.0, g2, 10.0, 50.0)).unwrap();
    let back = saved(&doc);
    let runs = read_runs(&back, 0);
    assert_eq!(runs[0].text, "office");
    assert!(runs[0].actual_text.is_none());
    assert_eq!(runs[1].text, "x");
    // The CMap keeps the first meaning; the run says what it really is.
    assert_eq!(runs[2].text, "dfi");
    assert_eq!(runs[2].actual_text.as_deref(), Some("dFI"));
}

#[test]
fn run_options_in_content() {
    let mut doc = Document::new();
    doc.add_page(300.0, 200.0).unwrap();
    let f = doc.add_font(caladea()).unwrap();
    let mut run = TextRun::new(f, 12.0, doc.layout_text(f, "x2").unwrap(), 10.0, 20.0);
    run.glyphs[1].y_offset = 500.0;
    run.glyphs[1].x_offset = 100.0;
    run.fill = Some(Color::Rgb(1.0, 0.0, 0.5));
    run.stroke = Some(Color::Gray(0.25));
    run.line_width = Some(0.75);
    run.render_mode = RenderMode::Invisible;
    run.horizontal_scaling = 80.0;
    run.opacity = Some(0.5);
    run.matrix = Some(Matrix::rotate(90.0));
    let ops = doc.text_ops(0, &run).unwrap();
    let s = String::from_utf8(ops.clone()).unwrap();
    for want in [
        "/GS1 gs",
        "1 0 0.5 rg",
        "0.25 G",
        "0.75 w",
        "3 Tr",
        "80 Tz",
        "Ts",
        "/F1 12 Tf",
        " Tm\n",
    ] {
        assert!(s.contains(want), "{want} in {s}");
    }
    assert!(s.starts_with("q\n") && s.ends_with("ET\nQ\n"));
    // Drawing the same run again reuses the resources.
    doc.add_content(0, &ops, true).unwrap();
    let again = doc.text_ops(0, &run).unwrap();
    assert_eq!(again, ops);
    let res = doc.resolve_dict(doc.page_dict(0).unwrap().get(b"Resources")).unwrap();
    assert_eq!(doc.resolve_dict(res.get(b"Font")).unwrap().len(), 1);
    assert_eq!(doc.resolve_dict(res.get(b"ExtGState")).unwrap().len(), 1);
}

#[test]
fn bad_input_is_an_error() {
    let mut doc = Document::new();
    doc.add_page(100.0, 100.0).unwrap();
    assert!(doc.add_font(b"not a font".to_vec()).is_err());
    assert!(doc.add_font(Vec::new()).is_err());
    let mut d = caladea();
    d.truncate(300);
    assert!(doc.add_font(d).is_err());
    assert!(doc.add_font_index(caladea(), 3).is_err());
    let f = doc.add_font(caladea()).unwrap();
    let ok = doc.layout_text(f, "a").unwrap();
    let mut bad = ok.clone();
    bad[0].id = u16::MAX;
    assert!(doc.text_ops(0, &TextRun::new(f, 10.0, bad, 0.0, 0.0)).is_err());
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(doc.text_ops(0, &TextRun::new(f, size, ok.clone(), 0.0, 0.0)).is_err());
    }
    assert!(doc.text_ops(5, &TextRun::new(f, 10.0, ok.clone(), 0.0, 0.0)).is_err());
    // A handle from another document.
    let mut other = Document::new();
    other.add_page(10.0, 10.0).unwrap();
    let h = other.add_standard_font(StandardFont::Courier).unwrap();
    let _ = other.add_font(caladea()).unwrap();
    assert!(doc.text_ops(0, &TextRun::new(h, 10.0, ok.clone(), 0.0, 0.0)).is_err());
    let s = doc.add_standard_font(StandardFont::Courier).unwrap();
    let mut code = doc.layout_text(s, "a").unwrap();
    code[0].id = 300;
    assert!(doc.text_ops(0, &TextRun::new(s, 10.0, code, 0.0, 0.0)).is_err());
    // Missing characters become glyph 0, which maps to no text.
    let g = doc.layout_text(f, "a\u{10FFFF}").unwrap();
    assert_eq!(g[1].id, 0);
    // Odd values are clamped or ignored rather than written raw.
    let mut run = TextRun::new(f, 10.0, ok, 0.0, 0.0);
    run.fill = Some(Color::Gray(f64::NAN));
    run.opacity = Some(-3.0);
    run.horizontal_scaling = f64::NAN;
    let s = String::from_utf8(doc.text_ops(0, &run).unwrap()).unwrap();
    assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
    assert!(Document::load(doc.save(&SaveOptions::default()).unwrap()).is_ok());
}

#[test]
fn fonts_follow_pages_into_other_documents() {
    // Text drawn but not yet saved is carried by extract and merge.
    let mut doc = load("sample.pdf");
    let f = doc.add_font(caladea()).unwrap();
    for i in 0..doc.page_count().unwrap() {
        let g = doc.layout_text(f, &format!("Stamp {i}")).unwrap();
        doc.draw_text(i, &TextRun::new(f, 30.0, g, 50.0, 50.0)).unwrap();
    }
    let one = saved(&doc.extract_pages(&[2]).unwrap());
    let runs = read_runs(&one, 0);
    assert_eq!(runs.last().unwrap().text, "Stamp 2");
    let merged = saved(&Document::merge(&[&doc, &doc]).unwrap());
    let runs = read_runs(&merged, 5);
    assert_eq!(runs.last().unwrap().text, "Stamp 1");
    // finish_fonts writes the same objects saving would.
    let a = doc.save(&SaveOptions::default()).unwrap();
    doc.finish_fonts().unwrap();
    assert_eq!(doc.save(&SaveOptions::default()).unwrap(), a);
    // Text added after finish_fonts updates the font at the next save.
    let g = doc.layout_text(f, "Zebra quiz").unwrap();
    doc.draw_text(0, &TextRun::new(f, 30.0, g, 50.0, 100.0)).unwrap();
    let back = saved(&doc);
    assert_eq!(read_runs(&back, 0).last().unwrap().text, "Zebra quiz");
    // And in an encrypted file.
    let out = doc
        .save(&SaveOptions {
            encryption: Some(tools_pdf::Encryption::aes256("", "o", &[3; 32])),
            ..Default::default()
        })
        .unwrap();
    let back = Document::load(out).unwrap();
    assert_eq!(read_runs(&back, 0).last().unwrap().text, "Zebra quiz");
}

#[test]
fn metrics_and_widths() {
    let mut doc = Document::new();
    let f = doc.add_font_index(caladea(), 0).unwrap();
    let m = doc.font_metrics(f).unwrap();
    assert_eq!(m.units_per_em, 1000);
    assert!(m.ascent > 0.0 && m.descent < 0.0 && m.cap_height > 0.0);
    let g = doc.layout_text(f, "AV").unwrap();
    let w = doc.text_width(f, &g, 10.0).unwrap();
    let sum: f32 = g.iter().map(|g| g.advance).sum();
    assert!((w - f64::from(sum) * 10.0 / 1000.0).abs() < 1e-9);
    let s = doc.add_standard_font(StandardFont::TimesRoman).unwrap();
    let g = doc.layout_text(s, "Hello").unwrap();
    assert!(
        (doc.text_width(s, &g, 1000.0).unwrap() - 2222.0).abs() < 1e-6,
        "Hello is 2222 units in Times"
    );
}

#[test]
fn damaged_fonts_never_panic() {
    let sources = [caladea(), fixture("../../../font/tests/data/inter-subset.otf")];
    let mut rng = Rng(77);
    for round in 0..120 {
        let mut data = sources[round % 2].clone();
        for _ in 0..1 + rng.below(8) {
            let at = rng.below(data.len());
            data[at] = rng.next() as u8;
        }
        if round % 10 == 0 {
            data.truncate(rng.below(data.len()));
        }
        let mut doc = Document::new();
        doc.add_page(100.0, 100.0).unwrap();
        let Ok(f) = doc.add_font(data) else { continue };
        if let Ok(g) = doc.layout_text(f, "Hello ÀÉ") {
            let _ = doc.draw_text(0, &TextRun::new(f, 12.0, g, 5.0, 5.0));
        }
        let _ = doc.font_metrics(f);
        if let Ok(out) = doc.save(&SaveOptions::default()) {
            assert!(Document::load(out).is_ok());
        }
    }
}
