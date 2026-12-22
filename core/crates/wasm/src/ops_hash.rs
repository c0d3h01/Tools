//! Checksum operations.
//!
//! `hash.digest` takes `{ algo, bytes }` and returns the digest as lowercase
//! hex. `algo` is any name `HashAlgorithm::from_name` accepts: `md5`,
//! `sha1`, `sha224`, `sha256`, `sha384`, `sha512`, `sha512/256` or `crc32`
//! (case and dashes don't matter, so `SHA-256` works too).

use crate::ops::CoreError;
use crate::value::Value;
use tools_crypto::{to_hex, HashAlgorithm};

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn digest(args: &Value) -> Result<Value<'static>> {
    let name = args
        .get("algo")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("`algo` must be a string."))?;
    let algo = HashAlgorithm::from_name(name).ok_or_else(|| bad("`algo` must be MD5, SHA-1, SHA-2 or CRC32."))?;
    let bytes = args
        .get("bytes")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`bytes` must be bytes."))?;
    Ok(Value::str(to_hex(&algo.digest(bytes))))
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "hash.digest" => digest(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
