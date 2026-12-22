//! Image XObjects, inline images, masks and filters.

mod common;

use common::*;
use tools_pdf::{Dict, Document, Object, Stream};
use tools_pdf_render::{render_page, RenderOptions};
use tools_raster::Filter;

fn nearest() -> RenderOptions {
    RenderOptions {
        image_filter: Filter::Nearest,
        ..RenderOptions::default()
    }
}

/// A page that draws image `Im` over the whole 100 × 100 page.
fn image_page(doc: &mut Document, im: tools_pdf::ObjRef) {
    add_page(
        doc,
        100.0,
        100.0,
        &format!("<< /XObject << /Im {} >> >>", r(im)),
        b"q 100 0 0 100 0 0 cm /Im Do Q",
    );
}

#[test]
fn rgb_image_with_soft_mask() {
    let mut doc = Document::new();
    let sm = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 >>",
        &[255, 0],
    );
    let im = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /SMask {} >>",
            r(sm)
        ),
        &[255, 0, 0, 0, 255, 0],
    );
    image_page(&mut doc, im);
    let img = draw(&doc);
    save_png(&img, "image-smask.png");
    // Smooth resampling blends a little across the two samples.
    assert_near(at(&img, 25, 50), RED, 8);
    assert_near(at(&img, 75, 50), WHITE, 8);
    let img = render_page(&doc, 0, &nearest()).unwrap();
    assert_eq!(at(&img, 25, 50), RED);
    assert_eq!(at(&img, 75, 50), WHITE);
}

#[test]
fn image_rows_run_from_the_top() {
    let mut doc = Document::new();
    let im = stream(
        &mut doc,
        "<< /Subtype /Image /Width 1 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode >>",
        &[],
    );
    let data = [255, 0, 0, 0, 0, 255];
    doc.set(
        im,
        Object::Stream(Stream::flate(
            dict("<< /Subtype /Image /Width 1 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 >>"),
            &data,
        )),
    );
    image_page(&mut doc, im);
    let img = render_page(&doc, 0, &nearest()).unwrap();
    assert_eq!(at(&img, 50, 75), RED);
    assert_eq!(at(&img, 50, 25), BLUE);
}

#[test]
fn inline_images() {
    let mut content = b"q 100 0 0 100 0 0 cm BI /W 2 /H 1 /CS /RGB /BPC 8 ID ".to_vec();
    content.extend_from_slice(&[0, 0, 255, 255, 0, 0]);
    content.extend_from_slice(b"\nEI Q q 10 0 0 10 0 0 cm BI /W 8 /H 1 /IM true /D [1 0] ID \x0f\nEI Q");
    let doc = page(100.0, 100.0, "<<>>", &content);
    let img = render_page(&doc, 0, &nearest()).unwrap();
    assert_eq!(at(&img, 25, 50), BLUE);
    assert_eq!(at(&img, 75, 50), RED);
    // The inverted stencil (Decode [1 0]) paints where bits are 1: the
    // right half, in the black fill colour.
    assert_eq!(at(&img, 2, 5), BLUE);
    assert_eq!(at(&img, 8, 5), BLACK);
}

#[test]
fn image_masks_paint_with_the_fill_colour() {
    let mut doc = Document::new();
    let im = stream(&mut doc, "<< /Subtype /Image /Width 8 /Height 1 /ImageMask true >>", &[0xF0]);
    add_page(
        &mut doc,
        100.0,
        100.0,
        &format!("<< /XObject << /Im {} >> >>", r(im)),
        b"0 1 0 rg q 100 0 0 100 0 0 cm /Im Do Q",
    );
    let img = draw(&doc);
    // 0 bits paint by default.
    assert_eq!(at(&img, 25, 50), WHITE);
    assert_eq!(at(&img, 75, 50), GREEN);
}

#[test]
fn gray_indexed_cmyk_and_16_bit_images() {
    let mut doc = Document::new();
    // 1-bit grey with an inverted decode: bit 1 is black.
    let gray = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 1 /Decode [1 0] >>",
        &[0b1000_0000],
    );
    // 2-bit indexed.
    let indexed = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace [/Indexed /DeviceRGB 3 <ff0000 00ff00 0000ff ffffff>] /BitsPerComponent 2 >>",
        &[0b0110_0000],
    );
    let cmyk = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceCMYK /BitsPerComponent 8 >>",
        &[0, 255, 255, 0, 0, 0, 0, 255],
    );
    let deep = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 16 >>",
        &[0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0],
    );
    add_page(
        &mut doc,
        40.0,
        10.0,
        &format!(
            "<< /XObject << /G {} /I {} /C {} /D {} >> >>",
            r(gray),
            r(indexed),
            r(cmyk),
            r(deep)
        ),
        b"q 10 0 0 10 0 0 cm /G Do Q q 10 0 0 10 10 0 cm /I Do Q q 10 0 0 10 20 0 cm /C Do Q q 10 0 0 10 30 0 cm /D Do Q",
    );
    let img = render_page(&doc, 0, &nearest()).unwrap();
    assert_eq!(at(&img, 2, 5), BLACK);
    assert_eq!(at(&img, 7, 5), WHITE);
    assert_eq!(at(&img, 12, 5), GREEN);
    assert_eq!(at(&img, 17, 5), BLUE);
    assert_near(at(&img, 22, 5), RED, 2);
    assert_near(at(&img, 27, 5), BLACK, 2);
    assert_eq!(at(&img, 32, 5), BLACK);
    assert_eq!(at(&img, 37, 5), [255, 0, 0, 255]);
}

#[test]
fn colour_key_and_stencil_masks() {
    let mut doc = Document::new();
    // Black pixels are keyed out.
    let keyed = stream(
        &mut doc,
        "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Mask [0 0 0 0 0 0] >>",
        &[255, 0, 0, 0, 0, 0],
    );
    // A stencil mask: 1 bits hide the image.
    let stencil = stream(&mut doc, "<< /Subtype /Image /Width 2 /Height 1 /ImageMask true >>", &[0b0100_0000]);
    let masked = stream(
        &mut doc,
        &format!(
            "<< /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Mask {} >>",
            r(stencil)
        ),
        &[0, 0, 255, 0, 0, 255],
    );
    add_page(
        &mut doc,
        20.0,
        20.0,
        &format!("<< /XObject << /K {} /M {} >> >>", r(keyed), r(masked)),
        b"q 20 0 0 10 0 10 cm /K Do Q q 20 0 0 10 0 0 cm /M Do Q",
    );
    let img = render_page(&doc, 0, &nearest()).unwrap();
    assert_eq!(at(&img, 5, 15), RED);
    assert_eq!(at(&img, 15, 15), WHITE);
    assert_eq!(at(&img, 5, 5), BLUE);
    assert_eq!(at(&img, 15, 5), WHITE);
}

#[test]
fn jpeg_images() {
    let jpeg = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../jpeg/tests/data/b420.jpg")).unwrap();
    let decoded = tools_jpeg::decode(&jpeg).unwrap();
    let (w, h) = (decoded.width, decoded.height);
    let mut doc = Document::new();
    let mut d = Dict::new();
    d.set("Subtype", Object::name("Image"));
    d.set("Width", w);
    d.set("Height", h);
    d.set("ColorSpace", Object::name("DeviceRGB"));
    d.set("BitsPerComponent", 8);
    d.set("Filter", Object::name("DCTDecode"));
    let im = doc.add(Object::Stream(Stream::new(d, jpeg)));
    add_page(
        &mut doc,
        w as f64,
        h as f64,
        &format!("<< /XObject << /Im {} >> >>", r(im)),
        format!("q {w} 0 0 {h} 0 0 cm /Im Do Q").as_bytes(),
    );
    let img = render_page(&doc, 0, &nearest()).unwrap();
    save_png(&img, "image-jpeg.png");
    for (x, y) in [(0, 0), (w / 2, h / 3), (w - 1, h - 1), (w / 3, h / 2)] {
        let i = (y * w + x) as usize * 3;
        let want = [decoded.pixels[i], decoded.pixels[i + 1], decoded.pixels[i + 2], 255];
        assert_eq!(img.pixel(x, y), want, "pixel {x},{y}");
    }
}

#[test]
fn broken_images_are_skipped() {
    let mut doc = Document::new();
    let short = stream(
        &mut doc,
        "<< /Subtype /Image /Width 4 /Height 4 /ColorSpace /DeviceRGB /BitsPerComponent 8 >>",
        &[1, 2, 3],
    );
    let huge = stream(
        &mut doc,
        "<< /Subtype /Image /Width 1000000 /Height 1000000 /ColorSpace /DeviceRGB /BitsPerComponent 8 >>",
        &[0; 16],
    );
    let bad_jpeg = stream(
        &mut doc,
        "<< /Subtype /Image /Width 4 /Height 4 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode >>",
        b"not a jpeg",
    );
    let jpx = stream(
        &mut doc,
        "<< /Subtype /Image /Width 4 /Height 4 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /JPXDecode >>",
        b"\0\0\0\x0cjP  ",
    );
    let no_size = stream(
        &mut doc,
        "<< /Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8 >>",
        &[0; 12],
    );
    let bad_cs = stream(
        &mut doc,
        "<< /Subtype /Image /Width 1 /Height 1 /ColorSpace /Nope /BitsPerComponent 8 >>",
        &[0; 3],
    );
    add_page(
        &mut doc,
        10.0,
        10.0,
        &format!(
            "<< /XObject << /A {} /B {} /C {} /D {} /E {} /F {} >> >>",
            r(short),
            r(huge),
            r(bad_jpeg),
            r(jpx),
            r(no_size),
            r(bad_cs)
        ),
        b"q 10 0 0 10 0 0 cm /A Do /B Do /C Do /D Do /E Do /F Do Q 1 0 0 rg 0 0 2 2 re f",
    );
    let (img, warnings) = draw_warn(&doc, RenderOptions::default());
    assert_eq!(at(&img, 1, 1), RED);
    assert!(warnings.len() >= 4, "{warnings:?}");
}
