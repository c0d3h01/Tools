//! Format JSON's engine. The page sends a file or text; this runs in a Web
//! Worker, so even a large file never freezes the page.
use tools_data::json::{format, Indent};

pub struct Options {
    pub minify: bool,
    pub indent: Indent,
    pub sort: bool,
}

#[derive(Debug)]
pub struct Output {
    pub text: String,
    pub values: usize,
    pub depth: usize,
}

/// `name` is the file's name, or None for pasted text. An error is a sentence
/// for the person.
pub fn run(text: &str, name: Option<&str>, options: Options) -> Result<Output, String> {
    // A byte-order mark is not part of the JSON.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Err("There is nothing here yet. Choose a JSON file or paste JSON.".into());
    }
    match format(text, options.sort, options.minify, options.indent) {
        Ok(f) => Ok(Output {
            text: f.text,
            values: f.values,
            depth: f.depth,
        }),
        Err(e) => {
            let name = name.map_or("The pasted text".into(), |n| format!("“{n}”"));
            let place = if e.line > 0 {
                format!(" on line {}, column {}", e.line, e.column)
            } else {
                String::new()
            };
            Err(format!(
                "{name} isn't valid JSON: {}{place}. Fix that spot and try again.",
                e.reason
            ))
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod worker {
    use super::*;
    use js_sys::{Array, Uint8Array};
    use wasm_bindgen::prelude::*;
    use web_sys::{DedicatedWorkerGlobalScope, File, FileReaderSync, MessageEvent};

    /// Request: [file or text, minify, indent, sort].
    /// Reply: [true, text, values, depth, bytes in, bytes out] or [false, message].
    fn answer(request: &Array) -> Array {
        let source = request.get(0);
        let indent = match request.get(2).as_string().as_deref() {
            Some("tab") => Indent::Tab,
            Some("4") => Indent::Spaces(4),
            _ => Indent::Spaces(2),
        };
        let options = Options {
            minify: request.get(1).is_truthy(),
            indent,
            sort: request.get(3).is_truthy(),
        };
        let (text, name) = match source.dyn_ref::<File>() {
            Some(file) => {
                let read = FileReaderSync::new().and_then(|r| r.read_as_array_buffer(file));
                let Ok(buffer) = read else {
                    return Array::of2(&false.into(), &"This file can't be read. Choose it again.".into());
                };
                (
                    String::from_utf8_lossy(&Uint8Array::new(&buffer).to_vec()).into_owned(),
                    Some(file.name()),
                )
            }
            None => (source.as_string().unwrap_or_default(), None),
        };
        match run(&text, name.as_deref(), options) {
            Ok(o) => [
                true.into(),
                JsValue::from_str(&o.text),
                (o.values as f64).into(),
                (o.depth as f64).into(),
                (text.len() as f64).into(),
                (o.text.len() as f64).into(),
            ]
            .into_iter()
            .collect(),
            Err(message) => Array::of2(&false.into(), &message.into()),
        }
    }

    #[wasm_bindgen(start)]
    pub fn start() -> Result<(), JsValue> {
        let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
        let reply = scope.clone();
        let on_message = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| {
            let _ = reply.post_message(&answer(&e.data().unchecked_into()));
        });
        scope.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();
        // Messages sent before this point are lost, so the page waits for it.
        scope.post_message(&"ready".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(text: &str, name: Option<&str>, minify: bool, sort: bool) -> Result<String, String> {
        run(
            text,
            name,
            Options {
                minify,
                indent: Indent::Spaces(2),
                sort,
            },
        )
        .map(|o| o.text)
    }

    #[test]
    fn formats_minifies_and_sorts() {
        assert_eq!(go(r#"{ "a" : 1 }"#, None, true, false).unwrap(), r#"{"a":1}"#);
        assert_eq!(go(r#"{"b":1,"a":2}"#, None, true, true).unwrap(), r#"{"a":2,"b":1}"#);
        assert_eq!(go("\u{feff}[1]", None, false, false).unwrap(), "[\n  1\n]\n");
    }

    #[test]
    fn errors_say_where_and_what_to_do() {
        let e = go(r#"{"a":}"#, Some("bad.json"), false, false).unwrap_err();
        assert!(e.starts_with("“bad.json” isn't valid JSON") && e.contains("line 1, column"), "{e}");
        assert!(go("  \n", None, false, false).unwrap_err().contains("Choose a JSON file"));
    }
}
