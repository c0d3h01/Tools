//! Recognising text with `tools-ocr`.
//!
//! A language file is read once and kept by handle, so a document of many
//! pages pays for it once:
//!
//! - `ocr.load` takes `{ bytes }`, a `<lang>.traineddata` file (gzipped or
//!   not), and returns `{ handle }`.
//! - `ocr.recognize` takes `{ handle, width, height, data, maxPixels? }`,
//!   `data` being RGBA rows from the top as a canvas gives them, and returns
//!   the page: `{ width, height, skew, inverted, text, confidence, blocks }`.
//!   Each block has `{ text, bbox, confidence, paragraphs }`, each paragraph
//!   `{ text, bbox, confidence, lines }`, each line `{ text, bbox, baseline,
//!   confidence, rtl, words }` and each word `{ text, bbox, confidence, rtl }`.
//!   A `bbox` is `{ x0, y0, x1, y1 }` in pixels with the right and bottom
//!   edges excluded; a `baseline` is `{ x0, y0, x1, y1 }` from its left end to
//!   its right end. Confidences run from 0 to 100.
//! - `ocr.close` takes `{ handle }` and frees the language file.
//!
//! A call runs to the end: the module can't be interrupted mid-page, so the
//! site reports progress and checks for cancelling between pages.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::ops::CoreError;
use crate::value::Value;
use tools_ocr::{recognize, Error as OcrError, ImageRef, Model, Options, Rect};

type Result<T> = std::result::Result<T, CoreError>;

/// Loaded language files by handle. The module runs on one thread, so a
/// thread-local table is the whole of the state.
struct State {
    next: u32,
    models: BTreeMap<u32, Model>,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { next: 1, models: BTreeMap::new() }) };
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

fn ocr_error(e: &OcrError) -> CoreError {
    match e {
        OcrError::Unsupported(_) => CoreError::new("ocr_unsupported_language", &e.to_string()),
        OcrError::ImageTooLarge { width, height, max_pixels } => CoreError::new("ocr_too_large", &e.to_string())
            .with("width", Value::Num(*width as f64))
            .with("height", Value::Num(*height as f64))
            .with("limit", Value::Num(*max_pixels as f64)),
        OcrError::InvalidImage(m) => bad(m),
        OcrError::Cancelled => CoreError::new("ocr_cancelled", &e.to_string()),
        // Truncated, Corrupt, Decompress: the file is not a usable language file.
        _ => CoreError::new("ocr_bad_language", &e.to_string()),
    }
}

fn load(args: &Value) -> Result<Value<'static>> {
    let bytes = args
        .get("bytes")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`bytes` must be bytes."))?;
    let model = Model::load(bytes).map_err(|e| ocr_error(&e))?;
    let handle = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let h = s.next;
        s.next = s.next.wrapping_add(1).max(1);
        s.models.insert(h, model);
        h
    });
    Ok(Value::map([("handle", Value::Num(handle as f64))]))
}

fn rect(r: Rect) -> Value<'static> {
    Value::map([
        ("x0", Value::Num(r.x0 as f64)),
        ("y0", Value::Num(r.y0 as f64)),
        ("x1", Value::Num(r.x1 as f64)),
        ("y1", Value::Num(r.y1 as f64)),
    ])
}

/// Rounds to two decimals so answers stay small and stable.
fn num(n: f32) -> Value<'static> {
    Value::Num((n as f64 * 100.0).round() / 100.0)
}

fn run(args: &Value) -> Result<Value<'static>> {
    let handle = whole(args, "handle")? as u32;
    let width = whole(args, "width")? as u32;
    let height = whole(args, "height")? as u32;
    let data = args
        .get("data")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`data` must be bytes."))?;
    let mut opts = Options::default();
    if args.get("maxPixels").is_some() {
        opts.max_pixels = whole(args, "maxPixels")?;
    }
    let page = STATE.with(|s| {
        let s = s.borrow();
        let model = s
            .models
            .get(&handle)
            .ok_or_else(|| CoreError::new("ocr_closed", "That language file is not loaded."))?;
        recognize(model, ImageRef::rgba(width, height, data), &opts, &mut |_| true).map_err(|e| ocr_error(&e))
    })?;

    let blocks = page
        .blocks
        .iter()
        .map(|b| {
            let paragraphs = b
                .paragraphs
                .iter()
                .map(|p| {
                    let lines = p
                        .lines
                        .iter()
                        .map(|l| {
                            let words = l
                                .words
                                .iter()
                                .map(|w| {
                                    Value::map([
                                        ("text", Value::str(w.text.clone())),
                                        ("bbox", rect(w.bbox)),
                                        ("confidence", num(w.confidence)),
                                        ("rtl", w.rtl.into()),
                                    ])
                                })
                                .collect();
                            let (x0, y0, x1, y1) = l.baseline;
                            Value::map([
                                ("text", Value::str(l.text.clone())),
                                ("bbox", rect(l.bbox)),
                                (
                                    "baseline",
                                    Value::map([("x0", num(x0)), ("y0", num(y0)), ("x1", num(x1)), ("y1", num(y1))]),
                                ),
                                ("confidence", num(l.confidence)),
                                ("rtl", l.rtl.into()),
                                ("words", Value::List(words)),
                            ])
                        })
                        .collect();
                    Value::map([
                        ("text", Value::str(p.text.clone())),
                        ("bbox", rect(p.bbox)),
                        ("confidence", num(p.confidence)),
                        ("lines", Value::List(lines)),
                    ])
                })
                .collect();
            Value::map([
                ("text", Value::str(b.text.clone())),
                ("bbox", rect(b.bbox)),
                ("confidence", num(b.confidence)),
                ("paragraphs", Value::List(paragraphs)),
            ])
        })
        .collect();
    Ok(Value::map([
        ("width", Value::Num(page.width as f64)),
        ("height", Value::Num(page.height as f64)),
        ("skew", Value::Num(page.skew as f64)),
        ("inverted", page.inverted.into()),
        ("text", Value::str(page.text)),
        ("confidence", num(page.confidence)),
        ("blocks", Value::List(blocks)),
    ]))
}

fn close(args: &Value) -> Result<Value<'static>> {
    let handle = whole(args, "handle")? as u32;
    let found = STATE.with(|s| s.borrow_mut().models.remove(&handle).is_some());
    Ok(Value::Bool(found))
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "ocr.load" => load(args),
        "ocr.recognize" => run(args),
        "ocr.close" => close(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_file_that_is_not_a_language_file() {
        let err = call("ocr.load", &Value::map([("bytes", Value::bytes(b"not a language file".to_vec()))])).unwrap_err();
        assert_eq!(err.kind, "ocr_bad_language");
        // A gzip header with nothing behind it is damaged, not a crash.
        let err = call("ocr.load", &Value::map([("bytes", Value::bytes(vec![0x1f, 0x8b, 8, 0]))])).unwrap_err();
        assert_eq!(err.kind, "ocr_bad_language");
    }

    #[test]
    fn needs_bytes() {
        let err = call("ocr.load", &Value::map([("bytes", Value::str("eng"))])).unwrap_err();
        assert_eq!(err.kind, "bad_request");
    }

    #[test]
    fn reports_a_handle_that_is_not_loaded() {
        let err = call(
            "ocr.recognize",
            &Value::map([
                ("handle", Value::Num(999.0)),
                ("width", Value::Num(1.0)),
                ("height", Value::Num(1.0)),
                ("data", Value::bytes(vec![255; 4])),
            ]),
        )
        .unwrap_err();
        assert_eq!(err.kind, "ocr_closed");
        assert_eq!(
            call("ocr.close", &Value::map([("handle", Value::Num(999.0))])).unwrap(),
            Value::Bool(false)
        );
    }

    #[test]
    fn names_each_kind_of_failure() {
        let too_large = OcrError::ImageTooLarge {
            width: 10,
            height: 10,
            max_pixels: 50,
        };
        let e = ocr_error(&too_large);
        assert_eq!(e.kind, "ocr_too_large");
        assert!(e.details.iter().any(|(k, v)| k == "limit" && *v == Value::Num(50.0)));
        assert_eq!(ocr_error(&OcrError::InvalidImage("short")).kind, "bad_request");
        assert_eq!(ocr_error(&OcrError::Unsupported("x".into())).kind, "ocr_unsupported_language");
        assert_eq!(ocr_error(&OcrError::Truncated("header")).kind, "ocr_bad_language");
    }
}
