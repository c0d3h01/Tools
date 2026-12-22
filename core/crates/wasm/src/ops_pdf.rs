//! Drawing PDF pages with `tools-pdf-render`.
//!
//! A document is opened once and drawn page by page, so the file is parsed
//! once however many pages a tool needs:
//!
//! - `pdf.open` takes `{ bytes, password? }` and returns
//!   `{ handle, pages, repaired }`.
//! - `pdf.pageSize` takes `{ handle, page }` (0-based) and returns the page's
//!   displayed `{ width, height }` in points, rotation and crop applied.
//! - `pdf.render` takes `{ handle, page, scale?, background?, annotations?,
//!   maxPixels? }` and returns `{ width, height, data, warnings }`, `data`
//!   being straight-alpha RGBA rows from the top, as a canvas's ImageData
//!   wants. `scale` is pixels per point (1 = 72 dpi); `background` is
//!   `[r, g, b, a]` (opaque white by default).
//!   `missingFonts` lists the fallback classes (as in `pdf.fontsNeeded`) whose
//!   text was not drawn because no program was set for them.
//! - `pdf.fontsNeeded` takes `{ handle, pages?, annotations? }` and returns the
//!   fallback fonts those pages (all when `pages` is absent) need, found
//!   without drawing: a list of `{ family, bold, italic }`. Fetch those
//!   programs and pass them to `pdf.fonts` before rendering.
//! - `pdf.close` takes `{ handle }` and frees the document.
//! - `pdf.fonts` takes `{ fonts: [{ family, bold?, italic?, bytes }] }` and
//!   sets the programs used for fonts a PDF names but does not embed;
//!   `family` is `serif`, `sans`, `mono`, `symbol` or `dingbats`. It applies
//!   to every later render; an empty list clears them.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::ops::CoreError;
use crate::value::Value;
use tools_pdf::{Document, Error as PdfError, LoadOptions};
use tools_pdf_render::{fallbacks_needed, Error as RenderError, Fallbacks, Family, FontClass, RenderOptions, Renderer};

type Result<T> = std::result::Result<T, CoreError>;

/// Open documents by handle. The module runs on one thread, so a
/// thread-local table is the whole of the state.
struct State {
    next: u32,
    docs: BTreeMap<u32, Document>,
    fallbacks: Fallbacks,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        next: 1,
        docs: BTreeMap::new(),
        fallbacks: Fallbacks::new(),
    });
}

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn whole(args: &Value, key: &str) -> Result<u64> {
    let n = args
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| bad(&format!("`{key}` must be a number.")))?;
    if !(0.0..=u32::MAX as f64).contains(&n) || n.fract() != 0.0 {
        return Err(bad(&format!("`{key}` must be a whole number.")));
    }
    Ok(n as u64)
}

fn pdf_error(e: &PdfError) -> CoreError {
    match e {
        PdfError::NotPdf => CoreError::new("pdf_not_pdf", "The file is not a PDF."),
        PdfError::NeedsPassword { wrong } => CoreError::new("pdf_needs_password", &e.to_string()).with("wrong", Value::Bool(*wrong)),
        PdfError::Encrypted => CoreError::new("pdf_encrypted", &e.to_string()),
        _ => CoreError::new("pdf_damaged", &e.to_string()),
    }
}

fn render_error(e: &RenderError) -> CoreError {
    match e {
        RenderError::Pdf(p) => pdf_error(p),
        RenderError::TooLarge { width, height, limit } => CoreError::new("pdf_too_large", &e.to_string())
            .with("width", Value::Num(*width as f64))
            .with("height", Value::Num(*height as f64))
            .with("limit", Value::Num(*limit as f64)),
        RenderError::TooComplex { .. } => CoreError::new("pdf_too_complex", &e.to_string()),
        RenderError::Options(m) => bad(m),
        _ => CoreError::new("pdf_render_failed", &e.to_string()),
    }
}

fn open(args: &Value) -> Result<Value<'static>> {
    let bytes = args
        .get("bytes")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`bytes` must be bytes."))?;
    let opts = LoadOptions {
        password: args
            .get("password")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(String::from),
        ..LoadOptions::default()
    };
    let doc = Document::load_with(bytes.to_vec(), &opts).map_err(|e| pdf_error(&e))?;
    let pages = doc.page_count().map_err(|e| pdf_error(&e))?;
    let repaired = doc.was_repaired();
    let handle = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let h = s.next;
        s.next = s.next.wrapping_add(1).max(1);
        s.docs.insert(h, doc);
        h
    });
    Ok(Value::map([
        ("handle", Value::Num(handle as f64)),
        ("pages", pages.into()),
        ("repaired", repaired.into()),
    ]))
}

/// Runs `f` on the open document named by `args.handle` and the page index
/// in `args.page`, checked against the page count.
fn with_page<T>(args: &Value, f: impl FnOnce(&Document, usize, &Fallbacks) -> Result<T>) -> Result<T> {
    let handle = whole(args, "handle")? as u32;
    let page = whole(args, "page")? as usize;
    STATE.with(|s| {
        let s = s.borrow();
        let doc = s
            .docs
            .get(&handle)
            .ok_or_else(|| CoreError::new("pdf_closed", "That document is not open."))?;
        let count = doc.page_count().map_err(|e| pdf_error(&e))?;
        if page >= count {
            return Err(CoreError::new("pdf_no_page", &format!("The document has {count} pages.")).with("pages", count.into()));
        }
        f(doc, page, &s.fallbacks)
    })
}

fn page_size(args: &Value) -> Result<Value<'static>> {
    with_page(args, |doc, page, _| {
        let info = doc.page_info(page).map_err(|e| pdf_error(&e))?;
        let unit = if info.user_unit.is_finite() && info.user_unit > 0.0 {
            info.user_unit
        } else {
            1.0
        };
        let (w, h) = info.display_size();
        Ok(Value::map([
            ("width", Value::Num(w.abs() * unit)),
            ("height", Value::Num(h.abs() * unit)),
        ]))
    })
}

fn background(args: &Value) -> Result<[u8; 4]> {
    let Some(v) = args.get("background") else {
        return Ok([255, 255, 255, 255]);
    };
    let list = v
        .as_list()
        .filter(|l| l.len() == 4)
        .ok_or_else(|| bad("`background` must be [r, g, b, a]."))?;
    let mut out = [0u8; 4];
    for (o, c) in out.iter_mut().zip(list) {
        let n = c.as_f64().ok_or_else(|| bad("`background` must hold numbers."))?;
        *o = n.clamp(0.0, 255.0).round() as u8;
    }
    Ok(out)
}

fn render(args: &Value) -> Result<Value<'static>> {
    let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    let background = background(args)?;
    let annotations = args.get("annotations").and_then(Value::as_bool).unwrap_or(true);
    let max_pixels = match args.get("maxPixels") {
        Some(_) => Some(whole(args, "maxPixels")?),
        None => None,
    };
    with_page(args, |doc, page, fallbacks| {
        let mut opts = RenderOptions {
            scale,
            background,
            annotations,
            max_pixels,
            ..RenderOptions::default()
        };
        opts.fonts.fallbacks = fallbacks.clone();
        let mut r = Renderer::new(doc, opts);
        let image = r.render(page).map_err(|e| render_error(&e))?;
        let warnings = r.take_warnings().into_iter().map(Value::str).collect();
        let missing = r.take_missing_fallbacks().into_iter().map(class_value).collect();
        Ok(Value::map([
            ("width", Value::Num(image.width as f64)),
            ("height", Value::Num(image.height as f64)),
            ("data", Value::bytes(image.data)),
            ("warnings", Value::List(warnings)),
            ("missingFonts", Value::List(missing)),
        ]))
    })
}

fn family_name(f: Family) -> &'static str {
    match f {
        Family::Serif => "serif",
        Family::Sans => "sans",
        Family::Mono => "mono",
        Family::Symbol => "symbol",
        Family::Dingbats => "dingbats",
    }
}

fn class_value(c: FontClass) -> Value<'static> {
    Value::map([
        ("family", Value::str(family_name(c.family))),
        ("bold", c.bold.into()),
        ("italic", c.italic.into()),
    ])
}

fn fonts_needed(args: &Value) -> Result<Value<'static>> {
    let handle = whole(args, "handle")? as u32;
    let pages: Option<Vec<usize>> = match args.get("pages") {
        None => None,
        Some(v) => {
            let list = v.as_list().ok_or_else(|| bad("`pages` must be a list of page numbers."))?;
            let mut out = Vec::with_capacity(list.len());
            for p in list {
                let n = p.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0);
                out.push(n.ok_or_else(|| bad("`pages` must hold whole numbers."))? as usize);
            }
            Some(out)
        }
    };
    let opts = RenderOptions {
        annotations: args.get("annotations").and_then(Value::as_bool).unwrap_or(true),
        ..RenderOptions::default()
    };
    STATE.with(|s| {
        let s = s.borrow();
        let doc = s
            .docs
            .get(&handle)
            .ok_or_else(|| CoreError::new("pdf_closed", "That document is not open."))?;
        if let Some(pages) = &pages {
            let count = doc.page_count().map_err(|e| pdf_error(&e))?;
            if pages.iter().any(|p| *p >= count) {
                return Err(CoreError::new("pdf_no_page", &format!("The document has {count} pages.")).with("pages", count.into()));
            }
        }
        let classes = fallbacks_needed(doc, pages.as_deref(), &opts).map_err(|e| render_error(&e))?;
        Ok(Value::List(classes.into_iter().map(class_value).collect()))
    })
}

fn close(args: &Value) -> Result<Value<'static>> {
    let handle = whole(args, "handle")? as u32;
    let found = STATE.with(|s| s.borrow_mut().docs.remove(&handle).is_some());
    Ok(Value::Bool(found))
}

fn fonts(args: &Value) -> Result<Value<'static>> {
    let list = args
        .get("fonts")
        .and_then(Value::as_list)
        .ok_or_else(|| bad("`fonts` must be a list."))?;
    let mut fallbacks = Fallbacks::new();
    for item in list {
        let family = match item.get("family").and_then(Value::as_str) {
            Some("serif") => Family::Serif,
            Some("sans") => Family::Sans,
            Some("mono") => Family::Mono,
            Some("symbol") => Family::Symbol,
            Some("dingbats") => Family::Dingbats,
            _ => return Err(bad("`family` must be serif, sans, mono, symbol or dingbats.")),
        };
        let class = FontClass {
            family,
            bold: item.get("bold").and_then(Value::as_bool).unwrap_or(false),
            italic: item.get("italic").and_then(Value::as_bool).unwrap_or(false),
        };
        let bytes = item
            .get("bytes")
            .and_then(Value::as_bytes)
            .ok_or_else(|| bad("Each font needs `bytes`."))?;
        fallbacks.set(class, bytes.to_vec());
    }
    let count = list.len();
    STATE.with(|s| s.borrow_mut().fallbacks = fallbacks);
    Ok(count.into())
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "pdf.open" => open(args),
        "pdf.pageSize" => page_size(args),
        "pdf.render" => render(args),
        "pdf.fontsNeeded" => fonts_needed(args),
        "pdf.close" => close(args),
        "pdf.fonts" => fonts(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tools_pdf::{Dict, Rect};

    fn red_square_pdf() -> Vec<u8> {
        let mut doc = Document::new();
        doc.add_page_with(Rect::new(0.0, 0.0, 100.0, 50.0), Dict::new(), Some(b"1 0 0 rg 10 10 20 20 re f"))
            .unwrap();
        doc.save(&tools_pdf::SaveOptions::default()).unwrap()
    }

    fn handle_of(v: &Value) -> f64 {
        v.get("handle").and_then(Value::as_f64).unwrap()
    }

    #[test]
    fn opens_measures_draws_and_closes() {
        let opened = call("pdf.open", &Value::map([("bytes", Value::bytes(red_square_pdf()))])).unwrap();
        assert_eq!(opened.get("pages").and_then(Value::as_f64), Some(1.0));
        let h = handle_of(&opened);

        let size = call("pdf.pageSize", &Value::map([("handle", Value::Num(h)), ("page", Value::Num(0.0))])).unwrap();
        assert_eq!(size.get("width").and_then(Value::as_f64), Some(100.0));
        assert_eq!(size.get("height").and_then(Value::as_f64), Some(50.0));

        let img = call(
            "pdf.render",
            &Value::map([("handle", Value::Num(h)), ("page", Value::Num(0.0)), ("scale", Value::Num(2.0))]),
        )
        .unwrap();
        assert_eq!(img.get("width").and_then(Value::as_f64), Some(200.0));
        assert_eq!(img.get("height").and_then(Value::as_f64), Some(100.0));
        let data = img.get("data").and_then(Value::as_bytes).unwrap();
        let px = |x: usize, y: usize| &data[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4];
        assert_eq!(px(40, 60), [255, 0, 0, 255]);
        assert_eq!(px(150, 20), [255, 255, 255, 255]);

        let closed = call("pdf.close", &Value::map([("handle", Value::Num(h))])).unwrap();
        assert_eq!(closed, Value::Bool(true));
        let err = call("pdf.render", &Value::map([("handle", Value::Num(h)), ("page", Value::Num(0.0))])).unwrap_err();
        assert_eq!(err.kind, "pdf_closed");
    }

    #[test]
    fn reports_a_page_past_the_end() {
        let opened = call("pdf.open", &Value::map([("bytes", Value::bytes(red_square_pdf()))])).unwrap();
        let h = handle_of(&opened);
        let err = call("pdf.render", &Value::map([("handle", Value::Num(h)), ("page", Value::Num(3.0))])).unwrap_err();
        assert_eq!(err.kind, "pdf_no_page");
        call("pdf.close", &Value::map([("handle", Value::Num(h))])).unwrap();
    }

    #[test]
    fn refuses_a_file_that_is_not_a_pdf() {
        let err = call("pdf.open", &Value::map([("bytes", Value::bytes(b"hello".to_vec()))])).unwrap_err();
        assert_eq!(err.kind, "pdf_not_pdf");
    }

    #[test]
    fn refuses_a_page_too_large() {
        let opened = call("pdf.open", &Value::map([("bytes", Value::bytes(red_square_pdf()))])).unwrap();
        let h = handle_of(&opened);
        let err = call(
            "pdf.render",
            &Value::map([
                ("handle", Value::Num(h)),
                ("page", Value::Num(0.0)),
                ("scale", Value::Num(10.0)),
                ("maxPixels", Value::Num(1000.0)),
            ]),
        )
        .unwrap_err();
        assert_eq!(err.kind, "pdf_too_large");
        call("pdf.close", &Value::map([("handle", Value::Num(h))])).unwrap();
    }

    fn helvetica_pdf() -> Vec<u8> {
        let mut doc = Document::new();
        let font = doc.add(tools_pdf::Object::Dict(Dict::from_pairs([
            ("Type", tools_pdf::Object::name("Font")),
            ("Subtype", tools_pdf::Object::name("Type1")),
            ("BaseFont", tools_pdf::Object::name("Helvetica-Bold")),
        ])));
        let fonts = Dict::from_pairs([("F1", tools_pdf::Object::Ref(font))]);
        let resources = Dict::from_pairs([("Font", tools_pdf::Object::Dict(fonts))]);
        doc.add_page_with(
            Rect::new(0.0, 0.0, 200.0, 50.0),
            resources,
            Some(b"BT /F1 24 Tf 10 15 Td (Hi) Tj ET"),
        )
        .unwrap();
        doc.save(&tools_pdf::SaveOptions::default()).unwrap()
    }

    #[test]
    fn names_the_fallback_fonts_a_page_needs() {
        let opened = call("pdf.open", &Value::map([("bytes", Value::bytes(helvetica_pdf()))])).unwrap();
        let h = handle_of(&opened);
        let needed = call("pdf.fontsNeeded", &Value::map([("handle", Value::Num(h))])).unwrap();
        let bold_sans = Value::map([
            ("family", Value::str("sans")),
            ("bold", Value::Bool(true)),
            ("italic", Value::Bool(false)),
        ]);
        assert_eq!(needed, Value::List(vec![bold_sans.clone()]));
        let img = call("pdf.render", &Value::map([("handle", Value::Num(h)), ("page", Value::Num(0.0))])).unwrap();
        assert_eq!(img.get("missingFonts"), Some(&Value::List(vec![bold_sans])));
        let err = call(
            "pdf.fontsNeeded",
            &Value::map([("handle", Value::Num(h)), ("pages", Value::List(vec![Value::Num(5.0)]))]),
        )
        .unwrap_err();
        assert_eq!(err.kind, "pdf_no_page");
        call("pdf.close", &Value::map([("handle", Value::Num(h))])).unwrap();
    }

    #[test]
    fn checks_font_families() {
        let err = call(
            "pdf.fonts",
            &Value::map([(
                "fonts",
                Value::List(vec![Value::map([
                    ("family", Value::str("comic")),
                    ("bytes", Value::bytes(vec![0])),
                ])]),
            )]),
        )
        .unwrap_err();
        assert_eq!(err.kind, "bad_request");
        assert_eq!(
            call("pdf.fonts", &Value::map([("fonts", Value::List(vec![]))])).unwrap(),
            Value::Num(0.0)
        );
    }
}
