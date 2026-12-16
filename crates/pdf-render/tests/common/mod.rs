//! Helpers for building small PDFs in code and checking pixels.

#![allow(dead_code)]

use tools_pdf::{Dict, Document, ObjRef, Object, Rect, Stream};
use tools_pdf_render::{render_page, RenderOptions, Renderer, RgbaImage};

/// Parses an object written in PDF syntax.
pub fn obj(s: &str) -> Object {
    tools_pdf::parse_object(s.as_bytes()).unwrap_or_else(|e| panic!("{s}: {e}"))
}

/// A dictionary written in PDF syntax.
pub fn dict(s: &str) -> Dict {
    match obj(s) {
        Object::Dict(d) => d,
        o => panic!("not a dictionary: {o:?}"),
    }
}

/// `n g R` for a reference.
pub fn r(x: ObjRef) -> String {
    format!("{} {} R", x.num, x.gen)
}

/// Adds a stream with a dictionary written in PDF syntax.
pub fn stream(doc: &mut Document, d: &str, data: &[u8]) -> ObjRef {
    doc.add(Object::Stream(Stream::new(dict(d), data.to_vec())))
}

/// A one-page document of `w` by `h` points.
pub fn page(w: f64, h: f64, resources: &str, content: &[u8]) -> Document {
    let mut doc = Document::new();
    add_page(&mut doc, w, h, resources, content);
    doc
}

/// Adds a page and returns its index.
pub fn add_page(doc: &mut Document, w: f64, h: f64, resources: &str, content: &[u8]) -> usize {
    doc.add_page_with(Rect::new(0.0, 0.0, w, h), dict(resources), Some(content))
        .unwrap()
}

/// Draws page 0 at 72 dpi.
pub fn draw(doc: &Document) -> RgbaImage {
    render_page(doc, 0, &RenderOptions::default()).unwrap()
}

/// Draws page 0 and returns the warnings too.
pub fn draw_warn(doc: &Document, opts: RenderOptions) -> (RgbaImage, Vec<String>) {
    let mut r = Renderer::new(doc, opts);
    let img = r.render(0).unwrap();
    (img, r.take_warnings())
}

/// The pixel at `(x, y)` in PDF coordinates (y up from the bottom) at 72 dpi.
pub fn at(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.pixel(x, img.height - 1 - y)
}

/// Asserts a pixel is within `tol` of a colour in every channel.
#[track_caller]
pub fn assert_near(got: [u8; 4], want: [u8; 4], tol: u8) {
    let ok = got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= tol);
    assert!(ok, "got {got:?}, want {want:?} (±{tol})");
}

pub const WHITE: [u8; 4] = [255, 255, 255, 255];
pub const RED: [u8; 4] = [255, 0, 0, 255];
pub const GREEN: [u8; 4] = [0, 255, 0, 255];
pub const BLUE: [u8; 4] = [0, 0, 255, 255];
pub const BLACK: [u8; 4] = [0, 0, 0, 255];

/// Grey or black pixels darker than mid grey (no colour channel above it).
pub fn dark_pixels(img: &RgbaImage) -> usize {
    img.data.chunks_exact(4).filter(|p| p[0] < 128 && p[1] < 128 && p[2] < 128).count()
}

/// A test font file from the font crate's fixtures.
pub fn font_data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../pdf-font/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Writes a PNG for looking at by eye.
pub fn save_png(img: &RgbaImage, name: &str) {
    let png = tools_png::encode(
        &tools_png::ImageRef {
            width: img.width,
            height: img.height,
            pixels: tools_png::PixelsRef::Rgba8(&img.data),
        },
        &tools_png::EncodeOptions::default(),
    )
    .unwrap();
    let dir = std::env::temp_dir().join("pdf-render");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(name), png);
}
