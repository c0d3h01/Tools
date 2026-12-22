//! Page geometry, paths, clipping, colour and transparency.

mod common;

use common::*;
use tools_pdf::{Document, Object, Rect};
use tools_pdf_render::{render_page, Error, RenderOptions, Renderer};

#[test]
fn red_rectangle() {
    let doc = page(100.0, 100.0, "<<>>", b"1 0 0 rg 10 10 30 30 re f");
    let img = draw(&doc);
    assert_eq!((img.width, img.height), (100, 100));
    assert_eq!(at(&img, 20, 20), RED);
    assert_eq!(at(&img, 60, 60), WHITE);
    // Edges fall on pixel boundaries: no blending.
    assert_eq!(at(&img, 10, 10), RED);
    assert_eq!(at(&img, 9, 10), WHITE);
    assert_eq!(at(&img, 39, 39), RED);
    assert_eq!(at(&img, 40, 39), WHITE);
}

#[test]
fn scale_and_dpi() {
    let doc = page(100.0, 50.0, "<<>>", b"0 0 1 rg 0 0 50 50 re f");
    let img = render_page(&doc, 0, &RenderOptions::default().dpi(144.0)).unwrap();
    assert_eq!((img.width, img.height), (200, 100));
    assert_eq!(img.pixel(99, 50), BLUE);
    assert_eq!(img.pixel(100, 50), WHITE);
    let r = Renderer::new(
        &doc,
        RenderOptions {
            scale: 0.5,
            ..RenderOptions::default()
        },
    );
    assert_eq!(r.page_size(0).unwrap(), (50, 25));
}

#[test]
fn background_colour() {
    let doc = page(10.0, 10.0, "<<>>", b"");
    let opts = RenderOptions {
        background: [0, 0, 0, 0],
        ..RenderOptions::default()
    };
    let img = render_page(&doc, 0, &opts).unwrap();
    assert!(img.data.iter().all(|&v| v == 0));
}

#[test]
fn rotated_pages() {
    // A red square at the page's lower-left corner.
    let content = b"1 0 0 rg 0 0 20 20 re f";
    for (rotate, w, h, corner) in [
        (90, 100, 200, (5, 5)),
        (180, 200, 100, (195, 5)),
        (270, 100, 200, (95, 195)),
        (0, 200, 100, (5, 95)),
    ] {
        let mut doc = page(200.0, 100.0, "<<>>", content);
        doc.set_rotation(0, rotate).unwrap();
        let img = draw(&doc);
        assert_eq!((img.width, img.height), (w, h), "rotate {rotate}");
        assert_eq!(img.pixel(corner.0, corner.1), RED, "rotate {rotate}");
        // The opposite corner is white.
        assert_eq!(img.pixel(w - 1 - corner.0, h - 1 - corner.1), WHITE, "rotate {rotate}");
    }
}

#[test]
fn crop_box() {
    let mut doc = page(200.0, 200.0, "<<>>", b"1 0 0 rg 100 100 20 20 re f 0 0 1 rg 0 0 50 50 re f");
    doc.set_page_box(0, tools_pdf::PageBox::Crop, Rect::new(100.0, 100.0, 200.0, 200.0))
        .unwrap();
    let img = draw(&doc);
    assert_eq!((img.width, img.height), (100, 100));
    assert_eq!(at(&img, 5, 5), RED);
    // The blue square is outside the crop box.
    assert!(img.data.chunks_exact(4).all(|p| p != BLUE));
}

#[test]
fn size_limit() {
    let doc = page(1000.0, 1000.0, "<<>>", b"");
    let opts = RenderOptions {
        max_pixels: Some(500_000),
        ..RenderOptions::default()
    };
    match render_page(&doc, 0, &opts) {
        Err(Error::TooLarge { width, height, limit }) => assert_eq!((width, height, limit), (1000, 1000, 500_000)),
        other => panic!("{other:?}"),
    }
    // Far past what the rasterizer can hold.
    let err = render_page(&doc, 0, &RenderOptions::default().dpi(7200.0)).unwrap_err();
    assert!(matches!(err, Error::TooLarge { .. }));
    assert!(err.to_string().contains("lower resolution"));
    let err = render_page(
        &doc,
        0,
        &RenderOptions {
            scale: f64::NAN,
            ..RenderOptions::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, Error::Options(_)));
    assert!(render_page(&doc, 3, &RenderOptions::default()).is_err());
}

#[test]
fn operation_limit() {
    let content = "0 0 1 1 re f\n".repeat(50);
    let doc = page(10.0, 10.0, "<<>>", content.as_bytes());
    let opts = RenderOptions {
        max_operations: 40,
        ..RenderOptions::default()
    };
    assert!(matches!(render_page(&doc, 0, &opts), Err(Error::TooComplex { limit: 40 })));
    assert!(render_page(&doc, 0, &RenderOptions::default()).is_ok());
}

#[test]
fn strokes_and_dashes() {
    let doc = page(
        100.0,
        100.0,
        "<<>>",
        b"0 0 1 RG 10 w 10 50 m 90 50 l S\n\
          1 0 0 RG 4 w [10 10] 0 d 0 20 m 100 20 l S\n\
          0 G 1 J 6 w [] 0 d 50 80 m 50 80 l S 2 J 20 80 m 20 80 l S",
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 50), BLUE);
    assert_eq!(at(&img, 50, 56), WHITE);
    // Dashes: on from 0 to 10, off from 10 to 20.
    assert_eq!(at(&img, 5, 20), RED);
    assert_eq!(at(&img, 15, 20), WHITE);
    assert_eq!(at(&img, 25, 20), RED);
    // A zero-length line draws a dot with round caps, nothing with square
    // caps (§8.5.3.2).
    assert_eq!(at(&img, 50, 80), BLACK);
    assert_eq!(at(&img, 20, 80), WHITE);
}

#[test]
fn fill_rules_and_curves() {
    // Two nested squares: nonzero fills the hole, even-odd leaves it.
    let squares = "10 10 80 80 re 30 30 40 40 re";
    let doc = page(100.0, 100.0, "<<>>", format!("0 0 1 rg {squares} f").as_bytes());
    assert_eq!(at(&draw(&doc), 50, 50), BLUE);
    let doc = page(100.0, 100.0, "<<>>", format!("0 0 1 rg {squares} f*").as_bytes());
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 50), WHITE);
    assert_eq!(at(&img, 20, 20), BLUE);
    // A curve with v and y, closed and filled and stroked.
    let doc = page(100.0, 100.0, "<<>>", b"1 0 0 rg 0 0 1 RG 10 10 m 50 90 90 10 v 50 30 10 10 y b");
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 40), RED);
    assert_eq!(at(&img, 50, 80), WHITE);
}

#[test]
fn clipping() {
    // A circle clip, then a blue fill over everything.
    let circle = "50 90 m 72 90 90 72 90 50 c 90 28 72 10 50 10 c 28 10 10 28 10 50 c 10 72 28 90 50 90 c h";
    let doc = page(
        100.0,
        100.0,
        "<<>>",
        format!("q {circle} W n 0 0 1 rg 0 0 100 100 re f Q 1 0 0 rg 0 0 5 5 re f").as_bytes(),
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 50), BLUE);
    assert_eq!(at(&img, 85, 85), WHITE);
    // Q restored the clip.
    assert_eq!(at(&img, 2, 2), RED);
    // Even-odd clip with a hole.
    let doc = page(
        100.0,
        100.0,
        "<<>>",
        b"10 10 80 80 re 30 30 40 40 re W* n 0 1 0 rg 0 0 100 100 re f",
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 50), WHITE);
    assert_eq!(at(&img, 20, 20), GREEN);
}

#[test]
fn transformations() {
    // cm scales and moves; q/Q restores.
    let doc = page(
        100.0,
        100.0,
        "<<>>",
        b"q 2 0 0 2 50 50 cm 1 0 0 rg 0 0 10 10 re f Q 0 0 1 rg 0 0 10 10 re f",
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 65, 65), RED);
    assert_eq!(at(&img, 71, 71), WHITE);
    assert_eq!(at(&img, 5, 5), BLUE);
}

#[test]
fn device_colours() {
    let doc = page(
        40.0,
        10.0,
        "<<>>",
        b"0.5 g 0 0 10 10 re f 0 1 1 0 k 10 0 10 10 re f /DeviceRGB cs 0 1 0 sc 20 0 10 10 re f /DeviceGray cs 0 scn 30 0 10 10 re f",
    );
    let img = draw(&doc);
    assert_near(at(&img, 5, 5), [128, 128, 128, 255], 1);
    assert_near(at(&img, 15, 5), RED, 2);
    assert_eq!(at(&img, 25, 5), GREEN);
    assert_eq!(at(&img, 35, 5), BLACK);
}

#[test]
fn special_colour_spaces() {
    // Streams cannot be written inline, so build the DeviceN function as an object.
    let mut doc = Document::new();
    let ps = stream(&mut doc, "<< /FunctionType 4 /Domain [0 1 0 1] /Range [0 1 0 1 0 1] >>", b"{ 0 }");
    let res = format!(
        "<< /ColorSpace <<
            /Ix [/Indexed /DeviceRGB 2 <ff000000ff000000ff>]
            /Sep [/Separation /Spot /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 1 1 0] /N 1 >>]
            /DN [/DeviceN [/A /B] /DeviceRGB {}]
            /Icc [/ICCBased {}]
            /Lab [/Lab << /WhitePoint [0.9505 1 1.089] /Range [-100 100 -100 100] >>]
            /None [/Separation /None /DeviceGray << /FunctionType 2 /Domain [0 1] /C0 [1] /C1 [0] /N 1 >>]
        >> >>",
        r(ps),
        r(stream(&mut doc, "<< /N 3 /Alternate /DeviceRGB >>", b"")),
    );
    add_page(
        &mut doc,
        70.0,
        10.0,
        &res,
        b"/Ix cs 1 sc 0 0 10 10 re f\n\
          /Sep cs 1 scn 10 0 10 10 re f\n\
          /DN cs 0 1 scn 20 0 10 10 re f\n\
          /Icc cs 0 0 1 sc 30 0 10 10 re f\n\
          /Lab cs 100 0 0 sc 40 0 10 10 re f\n\
          /Lab cs 0 0 0 sc 50 0 10 10 re f\n\
          /None cs 1 sc 60 0 10 10 re f",
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 5, 5), GREEN);
    assert_near(at(&img, 15, 5), RED, 2);
    assert_eq!(at(&img, 25, 5), GREEN);
    assert_eq!(at(&img, 35, 5), BLUE);
    assert_near(at(&img, 45, 5), WHITE, 3);
    assert_near(at(&img, 55, 5), BLACK, 3);
    // The None colorant never marks the page.
    assert_eq!(at(&img, 65, 5), WHITE);
}

#[test]
fn constant_alpha_and_blend_modes() {
    let res = "<< /ExtGState << /Half << /ca 0.5 /CA 0.5 >> /Mul << /BM /Multiply >> >> >>";
    let doc = page(
        40.0,
        10.0,
        res,
        b"q /Half gs 1 0 0 rg 0 0 10 10 re f Q\n\
          1 1 0 rg 10 0 10 10 re f q /Mul gs 0 1 1 rg 10 0 10 10 re f Q\n\
          0 0 1 rg 20 0 10 10 re f",
    );
    let img = draw(&doc);
    assert_near(at(&img, 5, 5), [255, 128, 128, 255], 2);
    assert_near(at(&img, 15, 5), GREEN, 1);
    // The state was restored by Q.
    assert_eq!(at(&img, 25, 5), BLUE);
}

#[test]
fn ext_gstate_line_settings() {
    let res = "<< /ExtGState << /G << /LW 10 /LC 0 /D [[] 0] >> >> >>";
    let doc = page(100.0, 100.0, res, b"/G gs 1 0 0 RG 10 50 m 90 50 l S");
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 54), RED);
    assert_eq!(at(&img, 50, 56), WHITE);
}

#[test]
fn forms_with_matrix_and_bbox() {
    let mut doc = Document::new();
    let form = stream(
        &mut doc,
        "<< /Type /XObject /Subtype /Form /BBox [0 0 10 10] /Matrix [1 0 0 1 50 50] >>",
        b"1 0 0 rg -100 -100 300 300 re f",
    );
    add_page(&mut doc, 100.0, 100.0, &format!("<< /XObject << /Fm {} >> >>", r(form)), b"/Fm Do");
    let img = draw(&doc);
    assert_eq!(at(&img, 55, 55), RED);
    assert_eq!(at(&img, 45, 45), WHITE);
    assert_eq!(at(&img, 61, 55), WHITE);
}

#[test]
fn transparency_group_takes_the_alpha_as_a_whole() {
    // Two overlapping opaque squares inside a group drawn at 50%: the
    // overlap is not darker than the rest.
    let mut doc = Document::new();
    let form = stream(
        &mut doc,
        "<< /Subtype /Form /BBox [0 0 100 100] /Group << /S /Transparency /I true >> >>",
        b"0 0 1 rg 0 0 60 60 re f 40 40 60 60 re f",
    );
    add_page(
        &mut doc,
        100.0,
        100.0,
        &format!("<< /XObject << /Fm {} >> /ExtGState << /H << /ca 0.5 >> >> >>", r(form)),
        b"/H gs /Fm Do",
    );
    let img = draw(&doc);
    let a = at(&img, 20, 20);
    let b = at(&img, 50, 50);
    assert_near(a, [128, 128, 255, 255], 2);
    assert_eq!(a, b);
}

#[test]
fn luminosity_soft_mask() {
    let mut doc = Document::new();
    // The mask: white on the left half, black on the right.
    let g = stream(
        &mut doc,
        "<< /Subtype /Form /BBox [0 0 100 100] /Group << /S /Transparency /CS /DeviceRGB >> >>",
        b"1 g 0 0 50 100 re f 0 g 50 0 50 100 re f",
    );
    let res = format!(
        "<< /ExtGState << /M << /SMask << /Type /Mask /S /Luminosity /G {} >> >> /Off << /SMask /None >> >> >>",
        r(g)
    );
    add_page(
        &mut doc,
        100.0,
        100.0,
        &res,
        b"/M gs 1 0 0 rg 0 0 100 100 re f /Off gs 0 0 1 rg 0 0 10 10 re f",
    );
    let img = draw(&doc);
    assert_eq!(at(&img, 25, 50), RED);
    assert_eq!(at(&img, 75, 50), WHITE);
    // /SMask /None turned it off again.
    assert_eq!(at(&img, 5, 5), BLUE);
    // An alpha mask from a form that only covers the bottom half.
    let mut doc = Document::new();
    let g = stream(
        &mut doc,
        "<< /Subtype /Form /BBox [0 0 100 100] /Group << /S /Transparency >> >>",
        b"0 g 0 0 100 50 re f",
    );
    let res = format!("<< /ExtGState << /M << /SMask << /S /Alpha /G {} >> >> >> >>", r(g));
    add_page(&mut doc, 100.0, 100.0, &res, b"/M gs 0 1 0 rg 0 0 100 100 re f");
    let img = draw(&doc);
    assert_eq!(at(&img, 50, 25), GREEN);
    assert_eq!(at(&img, 50, 75), WHITE);
}

#[test]
fn optional_content() {
    let mut doc = Document::new();
    let on = doc.add(obj("<< /Type /OCG /Name (On) >>"));
    let off = doc.add(obj("<< /Type /OCG /Name (Off) >>"));
    let props = obj(&format!("<< /OCGs [{0} {1}] /D << /OFF [{1}] >> >>", r(on), r(off)));
    let res = format!("<< /Properties << /A {} /B {} >> >>", r(on), r(off));
    add_page(
        &mut doc,
        20.0,
        10.0,
        &res,
        b"/OC /A BDC 1 0 0 rg 0 0 10 10 re f EMC /OC /B BDC 0 0 1 rg 10 0 10 10 re f EMC",
    );
    let cat = doc.catalog_ref().unwrap();
    let mut catalog = doc.get(cat).unwrap().clone();
    if let Object::Dict(d) = &mut catalog {
        d.set("OCProperties", props);
    }
    doc.set(cat, catalog);
    let img = draw(&doc);
    assert_eq!(at(&img, 5, 5), RED);
    assert_eq!(at(&img, 15, 5), WHITE);
}

#[test]
fn damaged_content_draws_what_it_can() {
    let doc = page(
        30.0,
        10.0,
        "<<>>",
        b"1 0 0 rg 0 0 10 10 re f\n\
          /Nope gs /Missing Do /X cs 1 sc 5 Tf (abc) Tj 1 2 3 cm Q Q Q 99 0 0 rg zz 0 0 m l c re ] >> {\n\
          0 0 1 rg 20 0 10 10 re f",
    );
    let (img, warnings) = draw_warn(&doc, RenderOptions::default());
    assert_eq!(at(&img, 5, 5), RED);
    assert!(!warnings.is_empty());
}

#[test]
fn nesting_and_cycles_are_bounded() {
    // A form that draws itself.
    let mut doc = Document::new();
    let me = doc.add(Object::Null);
    let form = tools_pdf::Stream::new(
        dict(&format!(
            "<< /Subtype /Form /BBox [0 0 10 10] /Resources << /XObject << /Me {} >> >> >>",
            r(me)
        )),
        b"1 0 0 rg 0 0 10 10 re f /Me Do".to_vec(),
    );
    doc.set(me, Object::Stream(form));
    add_page(&mut doc, 10.0, 10.0, &format!("<< /XObject << /Me {} >> >>", r(me)), b"/Me Do");
    let (img, warnings) = draw_warn(&doc, RenderOptions::default());
    assert_eq!(at(&img, 5, 5), RED);
    assert!(!warnings.is_empty());

    // Deep q nesting and many unbalanced Q.
    let content = format!("{} 0 0 1 rg 0 0 10 10 re f {}", "q ".repeat(10_000), "Q ".repeat(20_000));
    let doc = page(10.0, 10.0, "<<>>", content.as_bytes());
    assert_eq!(at(&draw(&doc), 5, 5), BLUE);
}

#[test]
fn renderer_keeps_fonts_between_pages() {
    let mut doc = page(10.0, 10.0, "<<>>", b"1 0 0 rg 0 0 10 10 re f");
    add_page(&mut doc, 20.0, 10.0, "<<>>", b"0 0 1 rg 0 0 10 10 re f");
    let mut r = Renderer::new(&doc, RenderOptions::default());
    let a = r.render(0).unwrap();
    let b = r.render(1).unwrap();
    assert_eq!(at(&a, 5, 5), RED);
    assert_eq!((b.width, at(&b, 5, 5)), (20, BLUE));
    assert!(r.warnings().is_empty());
}

#[test]
fn annotation_appearances() {
    let mut doc = Document::new();
    let red = stream(&mut doc, "<< /Subtype /Form /BBox [0 0 10 10] >>", b"1 0 0 rg 0 0 10 10 re f");
    let blue = stream(&mut doc, "<< /Subtype /Form /BBox [0 0 10 10] >>", b"0 0 1 rg 0 0 10 10 re f");
    let green = stream(&mut doc, "<< /Subtype /Form /BBox [0 0 10 10] >>", b"0 1 0 rg 0 0 10 10 re f");
    let i = add_page(&mut doc, 100.0, 100.0, "<<>>", b"");
    let annots = obj(&format!(
        "[<< /Type /Annot /Subtype /Square /Rect [10 10 30 30] /AP << /N {red} >> >>
          << /Type /Annot /Subtype /Square /Rect [50 50 70 70] /F 2 /AP << /N {blue} >> >>
          << /Type /Annot /Subtype /Square /Rect [70 10 90 30] /F 32 /AP << /N {blue} >> >>
          << /Type /Annot /Subtype /Widget /Rect [10 50 30 70] /AS /On /AP << /N << /On {green} /Off {blue} >> >> >>
          << /Type /Annot /Subtype /Widget /Rect [50 10 60 20] /AS /Off /AP << /N << /On {green} >> >> >>]",
        red = r(red),
        blue = r(blue),
        green = r(green)
    ));
    let pr = doc.page_ref(i).unwrap();
    let mut page = doc.get(pr).unwrap().clone();
    if let Object::Dict(d) = &mut page {
        d.set("Annots", annots);
    }
    doc.set(pr, page);
    let img = draw(&doc);
    // The 10-unit box is stretched over the 20-unit rectangle.
    assert_eq!(at(&img, 12, 12), RED);
    assert_eq!(at(&img, 28, 28), RED);
    // Hidden and NoView annotations are not drawn.
    assert_eq!(at(&img, 60, 60), WHITE);
    assert_eq!(at(&img, 80, 20), WHITE);
    // The appearance state picks the stream.
    assert_eq!(at(&img, 20, 60), GREEN);
    assert_eq!(at(&img, 55, 15), WHITE);
    // Off: no annotations at all.
    let img = render_page(
        &doc,
        0,
        &RenderOptions {
            annotations: false,
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert_eq!(at(&img, 20, 20), WHITE);
}

#[test]
fn random_operator_soup_never_panics() {
    // Resources of every kind, then random operators with random operands.
    let mut doc = Document::new();
    let form = stream(
        &mut doc,
        "<< /Subtype /Form /BBox [0 0 50 50] /Group << /S /Transparency /K true >> >>",
        b"0 0 1 rg 0 0 9 9 re f",
    );
    let im = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 4 >>",
        &[0x1f, 0xf1],
    );
    let tile = stream(
        &mut doc,
        "<< /PatternType 1 /PaintType 2 /TilingType 1 /BBox [0 0 4 4] /XStep 4 /YStep 4 /Resources << >> >>",
        b"0 0 2 2 re f",
    );
    let glyph = stream(&mut doc, "<<>>", b"500 0 d0 0 0 500 500 re f /Fm Do");
    let res = format!(
        "<< /XObject << /Fm {form} /Im {im} >> /Pattern << /T {tile} /S << /PatternType 2 /Shading << /ShadingType 3 /ColorSpace /DeviceRGB /Coords [5 5 0 5 5 9] /Function << /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [0 1 0] /N 1 >> >> >> >>
            /ColorSpace << /P [/Pattern /DeviceGray] /I [/Indexed /DeviceRGB 1 <ff000000ff00>] >>
            /ExtGState << /G << /ca 0.5 /BM /Screen /SMask << /S /Luminosity /G {form} >> >> >>
            /Font << /T << /Type /Font /Subtype /Type3 /FontBBox [0 0 1 1] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << /g {glyph} >>
                /Encoding << /Differences [0 /g] >> /FirstChar 0 /LastChar 255 /Resources << /XObject << /Fm {form} >> >> >> >> >>",
        form = r(form),
        im = r(im),
        tile = r(tile),
        glyph = r(glyph)
    );
    const OPS: &[&str] = &[
        "q", "Q", "cm", "w", "J", "j", "M", "d", "ri", "i", "gs", "m", "l", "c", "v", "y", "h", "re", "S", "s", "f", "F", "f*", "B", "B*",
        "b", "b*", "n", "W", "W*", "CS", "cs", "SC", "SCN", "sc", "scn", "G", "g", "RG", "rg", "K", "k", "sh", "Do", "BT", "ET", "Tc",
        "Tw", "Tz", "TL", "Tf", "Tr", "Ts", "Td", "TD", "Tm", "T*", "Tj", "TJ", "'", "\"", "d0", "d1", "BMC", "BDC", "EMC", "MP", "DP",
        "BX", "EX",
    ];
    let args: Vec<&str> =
        "0|1|-1|0.5|3|1e9|-1e9|NaN|100|/Fm|/Im|/T|/S|/P|/I|/G|/Pattern|(\\0\\0\\0)|<00ff>|[1 -500 (a)]|[]|[3 1]|<< /MCID 0 >>|/Nope|true"
            .split('|')
            .collect();
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..300 {
        let mut content = String::new();
        for _ in 0..40 {
            for _ in 0..next(7) {
                content.push_str(args[next(args.len())]);
                content.push(' ');
            }
            content.push_str(OPS[next(OPS.len())]);
            content.push('\n');
        }
        add_page(&mut doc, 20.0, 20.0, &res, content.as_bytes());
    }
    let opts = RenderOptions {
        max_operations: 100_000,
        ..RenderOptions::default()
    };
    let mut renderer = Renderer::new(&doc, opts);
    for n in 0..doc.page_count().unwrap() {
        if let Err(e) = renderer.render(n) {
            assert!(matches!(e, Error::TooComplex { .. }), "page {n}: {e}");
        }
    }
}
