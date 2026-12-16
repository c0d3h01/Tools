//! Every operation the site can call, by name.
//!
//! Each takes a map of arguments and returns a value or a `CoreError`. The
//! error's `kind` is stable for the site to match on; its `message` is for
//! developers. The site writes the words people read.

use crate::value::Value;
use tools_data::{base64, csv, ico, json, sniff};

#[derive(Debug, Clone, PartialEq)]
pub struct CoreError {
    pub kind: String,
    pub message: String,
    pub details: Vec<(String, Value)>,
}

impl CoreError {
    pub fn new(kind: &str, message: &str) -> Self {
        CoreError {
            kind: kind.into(),
            message: message.into(),
            details: Vec::new(),
        }
    }
    pub fn with(mut self, key: &str, v: Value) -> Self {
        self.details.push((key.into(), v));
        self
    }
    pub fn into_value(self) -> Value {
        let mut entries = vec![
            ("kind".to_string(), Value::Str(self.kind)),
            ("message".to_string(), Value::Str(self.message)),
        ];
        entries.extend(self.details);
        Value::Map(entries)
    }
}

type Result<T> = std::result::Result<T, CoreError>;

fn arg<'a>(args: &'a Value, key: &str) -> Result<&'a Value> {
    args.get(key)
        .ok_or_else(|| CoreError::new("bad_request", &format!("Missing argument `{key}`.")))
}
fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    arg(args, key)?
        .as_str()
        .ok_or_else(|| CoreError::new("bad_request", &format!("`{key}` must be a string.")))
}
fn bytes_arg<'a>(args: &'a Value, key: &str) -> Result<&'a [u8]> {
    arg(args, key)?
        .as_bytes()
        .ok_or_else(|| CoreError::new("bad_request", &format!("`{key}` must be bytes.")))
}
fn num_or(args: &Value, key: &str, default: f64) -> f64 {
    args.get(key).and_then(Value::as_f64).unwrap_or(default)
}
fn bool_or(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}
fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}
fn one_char(s: &str) -> Option<char> {
    let mut it = s.chars();
    let c = it.next()?;
    it.next().is_none().then_some(c)
}

fn indent_of(args: &Value) -> json::Indent {
    match opt_str(args, "indent") {
        Some("tab") => json::Indent::Tab,
        Some(n) => json::Indent::Spaces(n.parse().ok().filter(|n| *n > 0).unwrap_or(2).min(10)),
        None => json::Indent::Spaces(2),
    }
}

fn json_error(e: json::ParseError) -> CoreError {
    CoreError::new("json_syntax", &e.reason)
        .with("reason", Value::str(e.reason))
        .with("line", e.line.into())
        .with("column", e.column.into())
}

pub fn call(op: &str, args: &Value) -> Result<Value> {
    match op {
        "version" => Ok(Value::str(env!("CARGO_PKG_VERSION"))),

        "base64.encode" => {
            let wrap = num_or(args, "wrap", 0.0).max(0.0) as usize;
            Ok(Value::Str(base64::encode(bytes_arg(args, "bytes")?, wrap)))
        }
        "base64.decode" => match base64::decode(str_arg(args, "text")?) {
            Ok(d) => Ok(Value::map([
                ("bytes", Value::Bytes(d.bytes)),
                ("mime", d.mime.map(Value::Str).unwrap_or(Value::Null)),
            ])),
            Err(base64::DecodeError::Character(at)) => {
                Err(CoreError::new("base64_character", "A character is not allowed in Base64.").with("position", at.into()))
            }
            Err(_) => Err(CoreError::new("base64_short", "The Base64 text is empty or cut short.")),
        },

        "sniff" => {
            let (ext, mime) = sniff::sniff_file(bytes_arg(args, "bytes")?, opt_str(args, "declared"));
            Ok(Value::map([("ext", Value::Str(ext)), ("mime", Value::Str(mime))]))
        }

        "json.format" => {
            let f = json::format(
                str_arg(args, "text")?,
                bool_or(args, "sortKeys", false),
                bool_or(args, "minify", false),
                indent_of(args),
            )
            .map_err(json_error)?;
            Ok(Value::map([
                ("text", Value::Str(f.text)),
                ("values", f.values.into()),
                ("depth", f.depth.into()),
            ]))
        }

        "csv.toJson" => {
            let delimiter = match opt_str(args, "delimiter").unwrap_or("auto") {
                "auto" => None,
                "tab" => Some('\t'),
                d => one_char(d).or(Some(',')),
            };
            let r = csv::csv_to_json(
                str_arg(args, "text")?,
                delimiter,
                bool_or(args, "header", true),
                bool_or(args, "types", true),
            )
            .map_err(|_| CoreError::new("csv_empty", "There are no rows."))?;
            Ok(Value::map([
                ("json", Value::Str(r.json)),
                ("rows", r.rows.into()),
                ("columns", r.columns.into()),
                ("delimiter", Value::Str(r.delimiter.to_string())),
            ]))
        }
        "json.toCsv" => {
            let delimiter = match opt_str(args, "delimiter").unwrap_or(",") {
                "tab" => '\t',
                d => one_char(d).unwrap_or(','),
            };
            let r = csv::json_to_csv(str_arg(args, "text")?, delimiter, bool_or(args, "bom", true)).map_err(|e| match e {
                csv::JsonToCsvError::Parse(p) => json_error(p),
                csv::JsonToCsvError::NoRecords => CoreError::new("json_no_records", "There is no list of records."),
            })?;
            Ok(Value::map([
                ("csv", Value::Str(r.csv)),
                ("rows", r.rows.into()),
                ("columns", r.columns.into()),
            ]))
        }

        "ico.build" => {
            let list = arg(args, "images")?
                .as_list()
                .ok_or_else(|| CoreError::new("bad_request", "`images` must be a list."))?;
            let mut images = Vec::with_capacity(list.len());
            for item in list {
                let size = num_or(item, "size", 0.0) as u32;
                images.push((size, bytes_arg(item, "png")?));
            }
            Ok(Value::Bytes(ico::build(&images)))
        }

        _ if op.starts_with("hash.") => crate::ops_hash::call(op, args),
        _ if op.starts_with("image.") => crate::ops_image::call(op, args),
        _ if op.starts_with("pdf.") => crate::ops_pdf::call(op, args),
        _ if op.starts_with("png.") || op.starts_with("tiff.") => crate::ops_codec::call(op, args),
        _ if op.starts_with("qr.") => crate::ops_qr::call(op, args),
        _ if op.starts_with("zip.") => crate::ops_zip::call(op, args),

        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
