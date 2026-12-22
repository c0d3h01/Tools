//! The interactive editors: what the pointer is on, and where an area goes.
//!
//! Areas are `{ x, y, width, height }` maps in the units of `stageWidth` and
//! `stageHeight`. `shape` is "free", "original" or a ratio such as "16:9".

use crate::ops::CoreError;
use crate::value::Value;
use tools_editor::{Area, Handle, Stage};
use tools_image::geometry::aspect_ratio;

type Result<T> = std::result::Result<T, CoreError>;

fn bad(message: &str) -> CoreError {
    CoreError::new("bad_request", message)
}

fn num(args: &Value, key: &str) -> Result<f64> {
    args.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| bad(&format!("`{key}` must be a number.")))
}

fn area(v: &Value) -> Result<Area> {
    Ok(Area {
        x: num(v, "x")?,
        y: num(v, "y")?,
        width: num(v, "width")?,
        height: num(v, "height")?,
    })
}

fn area_arg(args: &Value) -> Result<Area> {
    area(args.get("area").ok_or_else(|| bad("`area` is missing."))?)
}

fn area_value(a: Area) -> Value<'static> {
    Value::map([
        ("x", Value::Num(a.x)),
        ("y", Value::Num(a.y)),
        ("width", Value::Num(a.width)),
        ("height", Value::Num(a.height)),
    ])
}

fn shape(args: &Value, stage: &Stage) -> Result<Option<f64>> {
    match args.get("shape").and_then(Value::as_str).unwrap_or("free") {
        "free" => Ok(None),
        "original" => Ok(Some(stage.ratio())),
        name => aspect_ratio(name)
            .map(Some)
            .ok_or_else(|| CoreError::new("unknown_ratio", "Choose an aspect ratio.")),
    }
}

pub fn call(op: &str, args: &Value) -> Result<Value<'static>> {
    let stage = Stage::new(num(args, "stageWidth")?, num(args, "stageHeight")?).ok_or_else(|| bad("The stage must have a size."))?;
    let ratio = shape(args, &stage)?;
    match op {
        "editor.start" => Ok(area_value(stage.start(ratio))),
        "editor.reshape" => Ok(area_value(stage.reshape(area_arg(args)?, ratio))),
        "editor.hit" => {
            let areas = args
                .get("areas")
                .and_then(Value::as_list)
                .ok_or_else(|| bad("`areas` must be a list."))?;
            let areas = areas.iter().map(area).collect::<Result<Vec<_>>>()?;
            let hit = stage.hit(&areas, num(args, "x")?, num(args, "y")?, num(args, "reach")?);
            Ok(hit.map_or(Value::Null, |(index, handle)| {
                Value::map([("index", Value::Num(index as f64)), ("handle", Value::str(handle.name()))])
            }))
        }
        "editor.drag" => {
            let handle = args
                .get("handle")
                .and_then(Value::as_str)
                .and_then(Handle::parse)
                .ok_or_else(|| bad("`handle` must name a handle."))?;
            let min = num(args, "min")?;
            Ok(area_value(stage.drag(
                area_arg(args)?,
                handle,
                num(args, "dx")?,
                num(args, "dy")?,
                ratio,
                min,
            )))
        }
        "editor.draw" => Ok(area_value(stage.draw(
            num(args, "x0")?,
            num(args, "y0")?,
            num(args, "x1")?,
            num(args, "y1")?,
            ratio,
        ))),
        "editor.pixels" => {
            let (x, y, width, height) = stage.pixels(area_arg(args)?);
            Ok(area_value(Area {
                x: x.into(),
                y: y.into(),
                width: width.into(),
                height: height.into(),
            }))
        }
        _ => Err(CoreError::new("unknown_operation", &format!("No operation named `{op}`."))),
    }
}
