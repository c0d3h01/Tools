//! Every operation the site can call, by name.
//!
//! Each takes a map of arguments and returns a value or a `CoreError`. The
//! error's `kind` is stable for the site to match on; its `message` is for
//! developers. The site writes the words people read.

use crate::value::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct CoreError {
    pub kind: String,
    pub message: String,
    pub details: Vec<(String, Value<'static>)>,
}

impl CoreError {
    pub fn new(kind: &str, message: &str) -> Self {
        CoreError {
            kind: kind.into(),
            message: message.into(),
            details: Vec::new(),
        }
    }
    pub fn with(mut self, key: &str, v: Value<'static>) -> Self {
        self.details.push((key.into(), v));
        self
    }
    pub fn into_value(self) -> Value<'static> {
        let mut entries = vec![("kind".into(), Value::str(self.kind)), ("message".into(), Value::str(self.message))];
        entries.extend(self.details.into_iter().map(|(k, v)| (k.into(), v)));
        Value::Map(entries)
    }
}

type Result<T> = std::result::Result<T, CoreError>;

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "version" => Ok(Value::str(env!("CARGO_PKG_VERSION"))),

        #[cfg(feature = "basic")]
        "base64.encode" | "base64.decode" | "sniff" | "json.format" | "json.toCsv" | "csv.toJson" | "ico.build" => {
            crate::ops_data::call(op, args)
        }
        #[cfg(feature = "basic")]
        _ if op.starts_with("editor.") => crate::ops_editor::call(op, args),
        #[cfg(feature = "basic")]
        _ if op.starts_with("hash.") => crate::ops_hash::call(op, args),
        #[cfg(feature = "basic")]
        _ if op.starts_with("image.") => crate::ops_image::call(op, args),
        #[cfg(feature = "ocr")]
        _ if op.starts_with("ocr.") => crate::ops_ocr::call(op, args),
        #[cfg(feature = "pdf")]
        _ if op.starts_with("pdf.") => crate::ops_pdf::call(op, args),
        #[cfg(feature = "basic")]
        _ if op.starts_with("png.") || op.starts_with("tiff.") => crate::ops_codec::call(op, args),
        #[cfg(feature = "basic")]
        _ if op.starts_with("qr.") => crate::ops_qr::call(op, args),
        #[cfg(feature = "basic")]
        _ if op.starts_with("zip.") => crate::ops_zip::call(op, args),

        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
