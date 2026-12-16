//! Image operations: sizes, pixel work on RGBA buffers and metadata removal.
//!
//! Pixel operations take and return `{ width, height, data }` maps, `data`
//! being straight-alpha RGBA bytes, the layout of a canvas's ImageData.

use crate::ops::CoreError;
use crate::value::Value;
use tools_image::geometry::{self, Anchor, Rect, ResizeOptions, Size};
use tools_image::{metadata, pixels};

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}
fn num(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}
fn dim(args: &Value, key: &str) -> Result<u32> {
    let n = num(args, key).ok_or_else(|| bad(&format!("`{key}` must be a number.")))?;
    if !(0.0..=u32::MAX as f64).contains(&n) || n.fract() != 0.0 {
        return Err(bad(&format!("`{key}` must be a whole number of pixels.")));
    }
    Ok(n as u32)
}

fn image(args: &Value) -> Result<pixels::Rgba> {
    let data = args
        .get("data")
        .and_then(Value::as_bytes)
        .ok_or_else(|| bad("`data` must be bytes."))?;
    pixels::Rgba::new(dim(args, "width")?, dim(args, "height")?, data.to_vec()).map_err(|e| bad(&e.to_string()))
}

fn image_value(img: pixels::Rgba) -> Value {
    Value::map([
        ("width", Value::Num(img.width.into())),
        ("height", Value::Num(img.height.into())),
        ("data", Value::Bytes(img.data)),
    ])
}

fn size_value(s: Size) -> Value {
    Value::map([("width", Value::Num(s.width.into())), ("height", Value::Num(s.height.into()))])
}

fn rect_value(r: Rect) -> Value {
    Value::map([
        ("x", Value::Num(r.x.into())),
        ("y", Value::Num(r.y.into())),
        ("width", Value::Num(r.width.into())),
        ("height", Value::Num(r.height.into())),
    ])
}

/// "#rrggbb" to bytes.
fn colour(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn geometry_error(e: geometry::GeometryError) -> CoreError {
    let kind = match e {
        geometry::GeometryError::NoTargetSize => "no_target_size",
        geometry::GeometryError::UnknownRatio => "unknown_ratio",
    };
    CoreError::new(kind, &e.to_string())
}

pub fn call(op: &str, args: &Value) -> Result<Value> {
    match op {
        "image.fitWithin" => Ok(size_value(geometry::fit_within(
            dim(args, "width")?,
            dim(args, "height")?,
            dim(args, "maxWidth")?,
            dim(args, "maxHeight")?,
        ))),
        "image.resizeTarget" => {
            let options = match args.get("mode").and_then(Value::as_str) {
                None | Some("percent") => ResizeOptions::Percent {
                    percent: num(args, "percent").unwrap_or(f64::NAN),
                },
                Some(_) => ResizeOptions::Pixels {
                    width: num(args, "toWidth").unwrap_or(f64::NAN),
                    height: num(args, "toHeight").unwrap_or(f64::NAN),
                    keep_aspect: args.get("keepAspect").and_then(Value::as_bool) != Some(false),
                },
            };
            geometry::resize_target(dim(args, "width")?, dim(args, "height")?, options)
                .map(size_value)
                .map_err(geometry_error)
        }
        "image.cropToRatio" => {
            let ratio = args.get("ratio").and_then(Value::as_str).unwrap_or("");
            let anchor = Anchor::parse(args.get("anchor").and_then(Value::as_str).unwrap_or("center"));
            geometry::crop_to_ratio(dim(args, "width")?, dim(args, "height")?, ratio, anchor)
                .map(rect_value)
                .map_err(geometry_error)
        }
        "image.rotatedSize" => Ok(size_value(geometry::rotated_size(
            dim(args, "width")?,
            dim(args, "height")?,
            num(args, "degrees").unwrap_or(0.0),
        ))),

        "image.trimBox" => {
            let tolerance = num(args, "tolerance").map_or(pixels::TRIM_TOLERANCE, |t| t.clamp(0.0, 255.0) as u8);
            Ok(pixels::trim_box(&image(args)?, tolerance).map_or(Value::Null, rect_value))
        }
        "image.hasAlpha" => Ok(Value::Bool(pixels::has_alpha(&image(args)?))),
        "image.flatten" => {
            let bg = args
                .get("background")
                .and_then(Value::as_str)
                .and_then(colour)
                .unwrap_or([255, 255, 255]);
            Ok(image_value(pixels::flatten(&image(args)?, bg)))
        }
        "image.crop" => {
            let rect = Rect::new(dim(args, "x")?, dim(args, "y")?, dim(args, "cropWidth")?, dim(args, "cropHeight")?);
            Ok(image_value(pixels::crop(&image(args)?, rect)))
        }
        "image.resize" => {
            let (w, h) = (dim(args, "toWidth")?.max(1), dim(args, "toHeight")?.max(1));
            Ok(image_value(pixels::resize(&image(args)?, w, h)))
        }
        "image.transform" => {
            let flag = |k: &str| args.get(k).and_then(Value::as_bool).unwrap_or(false);
            let bg = args
                .get("background")
                .and_then(Value::as_str)
                .and_then(colour)
                .map(|[r, g, b]| [r, g, b, 255]);
            Ok(image_value(pixels::transform(
                &image(args)?,
                num(args, "degrees").unwrap_or(0.0),
                flag("flipH"),
                flag("flipV"),
                bg,
            )))
        }
        "image.quantize" => {
            let colours = num(args, "colors").unwrap_or(256.0).clamp(1.0, 256.0) as usize;
            let q = pixels::quantize(&image(args)?, colours);
            Ok(Value::map([
                ("palette", Value::Bytes(q.palette.concat())),
                ("indices", Value::Bytes(q.indices)),
                ("width", Value::Num(q.width.into())),
                ("height", Value::Num(q.height.into())),
            ]))
        }
        "image.pngColors" => Ok(Value::Num(
            pixels::png_colors_for_quality(num(args, "quality").unwrap_or(0.8)).into(),
        )),

        "image.stripMetadata" => {
            let bytes = args
                .get("bytes")
                .and_then(Value::as_bytes)
                .ok_or_else(|| bad("`bytes` must be bytes."))?;
            let r = metadata::strip(bytes).map_err(|e| match e {
                metadata::StripError::NotJpeg | metadata::StripError::Damaged => CoreError::new("damaged", &e.to_string()),
                metadata::StripError::Unsupported => CoreError::new("unsupported", &e.to_string()),
            })?;
            let f = r.found;
            Ok(Value::map([
                ("bytes", Value::Bytes(r.bytes)),
                (
                    "found",
                    Value::map([
                        ("exif", Value::Bool(f.exif)),
                        ("gps", Value::Bool(f.gps)),
                        ("xmp", Value::Bool(f.xmp)),
                        ("iptc", Value::Bool(f.iptc)),
                        ("comments", Value::Bool(f.comments)),
                        ("orientation", Value::Num(f.orientation.into())),
                    ]),
                ),
            ]))
        }
        "image.readExif" => {
            let bytes = args
                .get("bytes")
                .and_then(Value::as_bytes)
                .ok_or_else(|| bad("`bytes` must be bytes."))?;
            let e = metadata::read_exif(bytes);
            Ok(Value::map([
                ("orientation", Value::Num(e.orientation.into())),
                ("gps", Value::Bool(e.gps)),
            ]))
        }
        "image.orientationSegment" => Ok(Value::Bytes(metadata::orientation_segment(
            num(args, "orientation").unwrap_or(1.0) as u16
        ))),

        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
