//! QR code operations.
//!
//! `qr.encode` takes `{ text, ecc, margin }`, `ecc` being one of `L`, `M`,
//! `Q` or `H` (default `M`) and `margin` the quiet zone in modules (0 to 64,
//! default 4). It returns `{ version, size, modules }`: `size` is the width in
//! modules with the quiet zone, and `modules` holds `size * size` bytes, row
//! by row, 1 for a dark module and 0 for a light one.

use crate::ops::CoreError;
use crate::value::Value;
use tools_qr::{EcLevel, Error, Options, QrCode};

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn qr_error(e: Error) -> CoreError {
    let kind = match &e {
        Error::DataTooLong { .. } => "qr_too_long",
        _ => "bad_request",
    };
    CoreError::new(kind, &e.to_string())
}

fn encode(args: &Value) -> Result<Value<'static>> {
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("`text` must be a string."))?;
    let ecc = args.get("ecc").and_then(Value::as_str).unwrap_or("M");
    let ec_level = EcLevel::parse(ecc).ok_or_else(|| bad("`ecc` must be L, M, Q or H."))?;
    let margin = args.get("margin").and_then(Value::as_f64).unwrap_or(4.0).clamp(0.0, 64.0) as usize;

    let opts = Options {
        ec_level,
        ..Options::default()
    };
    let code = QrCode::encode_text(text, &opts).map_err(qr_error)?;
    let size = code.size() + 2 * margin;
    let mut modules = Vec::with_capacity(size * size);
    for row in code.to_matrix(margin) {
        modules.extend(row.into_iter().map(u8::from));
    }
    Ok(Value::map([
        ("version", Value::Num(f64::from(code.version()))),
        ("size", size.into()),
        ("modules", Value::bytes(modules)),
    ]))
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "qr.encode" => encode(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
