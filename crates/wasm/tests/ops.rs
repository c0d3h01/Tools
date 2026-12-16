//! Drives operations through the same request/answer path JavaScript uses.

use tools_wasm::abi::handle;
use tools_wasm::value::{encode, Value};

fn call(op: &str, args: Value) -> (u32, Value) {
    handle(&encode(&Value::List(vec![Value::str(op), args])))
}

fn ok(op: &str, args: Value) -> Value {
    let (status, v) = call(op, args);
    assert_eq!(status, 0, "{op} failed: {v:?}");
    v
}

fn err_kind(op: &str, args: Value) -> String {
    let (status, v) = call(op, args);
    assert_eq!(status, 1, "{op} should fail");
    v.get("kind").and_then(Value::as_str).unwrap().to_string()
}

#[test]
fn rejects_unreadable_requests() {
    let (status, v) = handle(&[42]);
    assert_eq!(status, 1);
    assert_eq!(v.get("kind").and_then(Value::as_str), Some("bad_request"));
    assert_eq!(err_kind("nope", Value::map::<&str>([])), "unknown_operation");
}

#[test]
fn base64_both_ways() {
    let v = ok("base64.encode", Value::map([("bytes", Value::Bytes(b"hello".to_vec()))]));
    assert_eq!(v, Value::str("aGVsbG8="));
    let v = ok(
        "base64.decode",
        Value::map([("text", Value::str("data:text/plain;base64,aGVsbG8="))]),
    );
    assert_eq!(v.get("bytes"), Some(&Value::Bytes(b"hello".to_vec())));
    assert_eq!(v.get("mime"), Some(&Value::str("text/plain")));
    let (_, e) = call("base64.decode", Value::map([("text", Value::str("ab!d"))]));
    assert_eq!(e.get("kind"), Some(&Value::str("base64_character")));
    assert_eq!(e.get("position"), Some(&Value::Num(3.0)));
}

#[test]
fn json_and_csv() {
    let v = ok(
        "json.format",
        Value::map([("text", Value::str(r#"{"b":1,"a":[1,2]}"#)), ("sortKeys", Value::Bool(true))]),
    );
    assert_eq!(
        v.get("text"),
        Some(&Value::str("{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": 1\n}\n"))
    );
    let (_, e) = call("json.format", Value::map([("text", Value::str("{\"a\":}"))]));
    assert_eq!(e.get("kind"), Some(&Value::str("json_syntax")));
    assert_eq!(e.get("line"), Some(&Value::Num(1.0)));
    assert_eq!(e.get("column"), Some(&Value::Num(6.0)));

    let v = ok("csv.toJson", Value::map([("text", Value::str("name,age\nAda,36\n"))]));
    assert_eq!(
        v.get("json"),
        Some(&Value::str("[\n  {\n    \"name\": \"Ada\",\n    \"age\": 36\n  }\n]\n"))
    );
    let v = ok(
        "json.toCsv",
        Value::map([("text", Value::str(r#"[{"name":"Ada","age":36}]"#)), ("bom", Value::Bool(false))]),
    );
    assert_eq!(v.get("csv"), Some(&Value::str("name,age\r\nAda,36\r\n")));
    assert_eq!(err_kind("json.toCsv", Value::map([("text", Value::str("[]"))])), "json_no_records");
}

#[test]
fn image_operations() {
    let px = |w: u32, h: u32, data: Vec<u8>| {
        vec![
            ("width", Value::Num(w.into())),
            ("height", Value::Num(h.into())),
            ("data", Value::Bytes(data)),
        ]
    };
    // 2x1: red, blue. Turn a quarter: 1x2, red on top.
    let mut args = px(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    args.push(("degrees", Value::Num(90.0)));
    let v = ok("image.transform", Value::map(args));
    assert_eq!(v.get("width"), Some(&Value::Num(1.0)));
    assert_eq!(v.get("data"), Some(&Value::Bytes(vec![255, 0, 0, 255, 0, 0, 255, 255])));

    let v = ok("image.hasAlpha", Value::map(px(1, 1, vec![0, 0, 0, 10])));
    assert_eq!(v, Value::Bool(true));
    assert_eq!(err_kind("image.hasAlpha", Value::map(px(2, 2, vec![0; 4]))), "bad_request");

    let v = ok(
        "image.rotatedSize",
        Value::map([
            ("width", Value::Num(40.0)),
            ("height", Value::Num(10.0)),
            ("degrees", Value::Num(90.0)),
        ]),
    );
    assert_eq!(v.get("width"), Some(&Value::Num(10.0)));
    assert_eq!(
        err_kind("image.stripMetadata", Value::map([("bytes", Value::Bytes(b"GIF89a".to_vec()))])),
        "unsupported"
    );

    // Little-endian TIFF, one entry: orientation 6.
    let tiff = vec![
        0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];
    let v = ok("image.readExif", Value::map([("bytes", Value::Bytes(tiff))]));
    assert_eq!(v.get("orientation"), Some(&Value::Num(6.0)));
    assert_eq!(v.get("gps"), Some(&Value::Bool(false)));
}
