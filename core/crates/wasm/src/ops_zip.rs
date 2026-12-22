//! ZIP operations: building an archive and unpacking one.
//!
//! `zip.build` takes `{ entries: [{ name, bytes, level }], time? }`, `level`
//! being 0 (store) to 9, and returns the archive's bytes. `time` is
//! `[year, month, day, hour, minute, second]`; without it entries carry the
//! ZIP epoch, 1980-01-01.
//!
//! `zip.extract` takes `{ bytes, maxFiles, maxTotal, skipJunk }` and returns
//! `[{ path, bytes }]` for every file, folders left out. `skipJunk` drops the
//! `__MACOSX` folder and `.DS_Store` files that macOS adds. Limits count only
//! the files returned and are checked before anything is decompressed.

use crate::ops::CoreError;
use crate::value::Value;
use tools_zip::{DateTime, Error, FileOptions, Limits, ZipArchive, ZipWriter};

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn zip_error(e: Error) -> CoreError {
    let kind = match &e {
        Error::NotZip => "zip_not_zip",
        Error::Encrypted => "zip_encrypted",
        Error::Unsupported(_) => "zip_unsupported",
        Error::LimitExceeded(_) => "zip_too_large",
        Error::InvalidName(_) | Error::DuplicateName(_) => "zip_name",
        Error::Malformed(_) | Error::Checksum | Error::Compressed(_) | Error::NotFound => "zip_damaged",
    };
    CoreError::new(kind, &e.to_string())
}

fn time_arg(args: &Value) -> Result<DateTime> {
    let Some(list) = args.get("time").and_then(Value::as_list) else {
        return Ok(DateTime::default());
    };
    let n: Vec<f64> = list.iter().filter_map(Value::as_f64).collect();
    if n.len() != 6 {
        return Err(bad("`time` must be [year, month, day, hour, minute, second]."));
    }
    // Years outside what ZIP can store fall back to the epoch rather than fail.
    if !(1980.0..=2107.0).contains(&n[0]) {
        return Ok(DateTime::default());
    }
    Ok(DateTime {
        year: n[0] as u16,
        month: (n[1] as u8).clamp(1, 12),
        day: (n[2] as u8).clamp(1, 31),
        hour: (n[3] as u8).min(23),
        minute: (n[4] as u8).min(59),
        second: (n[5] as u8).min(59) & !1,
    })
}

fn build(args: &Value) -> Result<Value<'static>> {
    let list = args
        .get("entries")
        .and_then(Value::as_list)
        .ok_or_else(|| bad("`entries` must be a list."))?;
    let modified = time_arg(args)?;
    let mut w = ZipWriter::new();
    for item in list {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("Each entry needs a `name`."))?;
        let bytes = item
            .get("bytes")
            .and_then(Value::as_bytes)
            .ok_or_else(|| bad("Each entry needs `bytes`."))?;
        let level = item.get("level").and_then(Value::as_f64).unwrap_or(6.0).clamp(0.0, 9.0) as u8;
        let mut opts = if level == 0 {
            FileOptions::stored()
        } else {
            FileOptions::deflate(level)
        };
        opts.modified = modified;
        w.add_file(name, bytes, opts).map_err(zip_error)?;
    }
    Ok(Value::bytes(w.finish()))
}

fn is_junk(path: &str) -> bool {
    path.split('/').any(|p| p == "__MACOSX") || path.rsplit('/').next() == Some(".DS_Store")
}

fn extract(args: &Value) -> Result<Value<'static>> {
    let bytes = args
        .get("bytes")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`bytes` must be bytes."))?;
    let max_files = args.get("maxFiles").and_then(Value::as_f64).unwrap_or(100_000.0).max(0.0) as usize;
    let max_total = args
        .get("maxTotal")
        .and_then(Value::as_f64)
        .unwrap_or(4.0 * 1024.0 * 1024.0 * 1024.0)
        .max(0.0) as u64;
    let skip_junk = args.get("skipJunk").and_then(Value::as_bool).unwrap_or(false);

    // The archive's own limits are wide; the caller's apply to the files kept.
    let zip = ZipArchive::with_limits(bytes, Limits::default()).map_err(zip_error)?;
    let keep: Vec<_> = zip
        .entries()
        .iter()
        .filter(|e| !e.is_dir && !(skip_junk && is_junk(&e.name)))
        .collect();
    if keep.len() > max_files {
        return Err(CoreError::new("zip_too_many", "The archive holds more files than allowed.").with("limit", max_files.into()));
    }
    let total: u64 = keep.iter().map(|e| e.size).sum();
    if total > max_total {
        return Err(CoreError::new("zip_too_large", "The archive unpacks to more than allowed."));
    }
    let mut out = Vec::with_capacity(keep.len());
    for e in keep {
        if e.encrypted {
            return Err(zip_error(Error::Encrypted));
        }
        let data = zip.read(e).map_err(zip_error)?;
        out.push(Value::map([("path", Value::str(e.name.clone())), ("bytes", Value::bytes(data))]));
    }
    Ok(Value::List(out))
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "zip.build" => build(args),
        "zip.extract" => extract(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
