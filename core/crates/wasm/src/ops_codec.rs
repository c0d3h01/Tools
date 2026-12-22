//! Image file formats the browser can't handle well on its own.
//!
//! `png.encode` takes `{ width, height, data, colors }`, `data` being
//! straight-alpha RGBA bytes as in a canvas's ImageData, and returns PNG
//! bytes. `colors` 0 (the default) writes a lossless PNG in its smallest
//! layout; 2 to 256 reduces the image to a palette of at most that many
//! colours first ("lossy PNG"), keeping transparency.
//!
//! `tiff.decode` takes `{ bytes }` and returns the first full-size page as
//! `{ width, height, data }` RGBA.

use crate::ops::CoreError;
use crate::value::Value;
use tools_png::{encode, encode_lossy, EncodeOptions, FilterStrategy, ImageRef, LossyOptions, PixelsRef};
use tools_tiff::Decoder;

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn dim(args: &Value, key: &str) -> Result<u32> {
    let n = args
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| bad(&format!("`{key}` must be a number.")))?;
    if !(1.0..=u32::MAX as f64).contains(&n) || n.fract() != 0.0 {
        return Err(bad(&format!("`{key}` must be a whole number of pixels.")));
    }
    Ok(n as u32)
}

fn png_encode(args: &Value) -> Result<Value<'static>> {
    let width = dim(args, "width")?;
    let height = dim(args, "height")?;
    let data = args
        .get("data")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`data` must be bytes."))?;
    let colors = args.get("colors").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 256.0) as u16;
    let out = if colors == 0 {
        encode(
            &ImageRef {
                width,
                height,
                pixels: PixelsRef::Rgba8(data),
            },
            &EncodeOptions::default(),
        )
    } else {
        encode_lossy(
            data,
            width,
            height,
            &LossyOptions {
                max_colors: colors.max(2),
                // The full filter search is slow on large images; the quick
                // choice is nearly as small there.
                filter: if data.len() <= 4 << 20 {
                    FilterStrategy::BruteForce
                } else {
                    FilterStrategy::Auto
                },
                ..LossyOptions::default()
            },
        )
    };
    out.map(Value::bytes).map_err(|e| bad(&e.to_string()))
}

fn tiff_decode(args: &Value) -> Result<Value<'static>> {
    let bytes = args
        .get("bytes")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`bytes` must be bytes."))?;
    let unsupported = |e: tools_tiff::Error| CoreError::new("unsupported", &e.to_string());
    let d = Decoder::new(bytes).map_err(unsupported)?;
    // The first page that isn't a reduced-size preview of another.
    let mut page = 0;
    for i in 0..d.page_count() {
        if d.page_info(i).map_err(unsupported)?.subfile_type & 1 == 0 {
            page = i;
            break;
        }
    }
    let img = d.decode_rgba8(page).map_err(unsupported)?;
    Ok(Value::map([
        ("width", Value::Num(img.width.into())),
        ("height", Value::Num(img.height.into())),
        ("data", Value::bytes(img.data)),
    ]))
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    match op {
        "png.encode" => png_encode(args),
        "tiff.decode" => tiff_decode(args),
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
