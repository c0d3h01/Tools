//! Drives operations through the same request/answer path JavaScript uses.

use tools_wasm::abi::handle;
use tools_wasm::value::{encode, Value};

fn call(op: &str, args: Value) -> (u32, Value<'static>) {
    handle(&encode(&Value::List(vec![Value::str(op), args])))
}

fn ok(op: &str, args: Value) -> Value<'static> {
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
    let v = ok("base64.encode", Value::map([("bytes", Value::bytes(b"hello".to_vec()))]));
    assert_eq!(v, Value::str("aGVsbG8="));
    let v = ok(
        "base64.decode",
        Value::map([("text", Value::str("data:text/plain;base64,aGVsbG8="))]),
    );
    assert_eq!(v.get("bytes"), Some(&Value::bytes(b"hello".to_vec())));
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
            ("data", Value::bytes(data)),
        ]
    };
    // 2x1: red, blue. Turn a quarter: 1x2, red on top.
    let mut args = px(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    args.push(("degrees", Value::Num(90.0)));
    let v = ok("image.transform", Value::map(args));
    assert_eq!(v.get("width"), Some(&Value::Num(1.0)));
    assert_eq!(v.get("data"), Some(&Value::bytes(vec![255, 0, 0, 255, 0, 0, 255, 255])));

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
        err_kind("image.stripMetadata", Value::map([("bytes", Value::bytes(b"GIF89a".to_vec()))])),
        "unsupported"
    );

    // Little-endian TIFF, one entry: orientation 6.
    let tiff = vec![
        0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];
    let v = ok("image.readExif", Value::map([("bytes", Value::bytes(tiff))]));
    assert_eq!(v.get("orientation"), Some(&Value::Num(6.0)));
    assert_eq!(v.get("gps"), Some(&Value::Bool(false)));
}

fn zip_entry(name: &'static str, bytes: &[u8], level: f64) -> Value<'static> {
    Value::map([
        ("name", Value::str(name)),
        ("bytes", Value::bytes(bytes.to_vec())),
        ("level", Value::Num(level)),
    ])
}

#[test]
fn builds_and_extracts_zip_archives() {
    let text = b"hello hello hello hello hello hello".to_vec();
    let zip = ok(
        "zip.build",
        Value::map([
            (
                "entries",
                Value::List(vec![
                    zip_entry("a.txt", &text, 6.0),
                    zip_entry("dir/b.bin", &[1, 2, 3], 0.0),
                    zip_entry("__MACOSX/._a.txt", &[0], 0.0),
                ]),
            ),
            (
                "time",
                Value::List([2026.0, 12.0, 16.0, 12.0, 30.0, 15.0].into_iter().map(Value::Num).collect()),
            ),
        ]),
    );
    let bytes = zip.as_bytes().unwrap().to_vec();
    assert_eq!(&bytes[..2], b"PK");

    let files = ok(
        "zip.extract",
        Value::map([("bytes", Value::bytes(bytes.clone())), ("skipJunk", Value::Bool(true))]),
    );
    let files = files.as_list().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].get("path").and_then(Value::as_str), Some("a.txt"));
    assert_eq!(files[0].get("bytes").and_then(Value::as_bytes), Some(&text[..]));
    assert_eq!(files[1].get("path").and_then(Value::as_str), Some("dir/b.bin"));

    let too_many = Value::map([("bytes", Value::bytes(bytes.clone())), ("maxFiles", Value::Num(1.0))]);
    assert_eq!(err_kind("zip.extract", too_many), "zip_too_many");
    let too_big = Value::map([("bytes", Value::bytes(bytes)), ("maxTotal", Value::Num(10.0))]);
    assert_eq!(err_kind("zip.extract", too_big), "zip_too_large");
    assert_eq!(
        err_kind("zip.extract", Value::map([("bytes", Value::bytes(b"not a zip".to_vec()))])),
        "zip_not_zip"
    );

    let dup = Value::map([("entries", Value::List(vec![zip_entry("x", b"1", 6.0), zip_entry("x", b"2", 6.0)]))]);
    assert_eq!(err_kind("zip.build", dup), "zip_name");
}

#[test]
fn computes_checksums() {
    let hex = |algo: &str, data: &[u8]| {
        ok(
            "hash.digest",
            Value::map([("algo", Value::str(algo)), ("bytes", Value::bytes(data.to_vec()))]),
        )
        .as_str()
        .unwrap()
        .to_string()
    };
    assert_eq!(hex("crc32", b"123456789"), "cbf43926");
    assert_eq!(hex("md5", b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(hex("SHA-1", b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        hex("sha256", b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        err_kind(
            "hash.digest",
            Value::map([("algo", Value::str("sha3")), ("bytes", Value::bytes(vec![]))])
        ),
        "bad_request"
    );
}

#[test]
fn encodes_qr_codes() {
    let v = ok(
        "qr.encode",
        Value::map([
            ("text", Value::str("HELLO WORLD")),
            ("ecc", Value::str("M")),
            ("margin", Value::Num(4.0)),
        ]),
    );
    assert_eq!(v.get("version"), Some(&Value::Num(1.0)));
    assert_eq!(v.get("size"), Some(&Value::Num(29.0)));
    let modules = v.get("modules").and_then(Value::as_bytes).unwrap();
    assert_eq!(modules.len(), 29 * 29);
    // Quiet zone is light; the finder pattern's corner starts after it.
    assert_eq!(modules[0], 0);
    assert_eq!(modules[4 * 29 + 4], 1);

    let long = "a".repeat(3000);
    assert_eq!(
        err_kind("qr.encode", Value::map([("text", Value::str(&long)), ("ecc", Value::str("H"))])),
        "qr_too_long"
    );
    assert_eq!(
        err_kind("qr.encode", Value::map([("text", Value::str("x")), ("ecc", Value::str("Z"))])),
        "bad_request"
    );
}

fn rgba_args(width: u32, height: u32, data: &[u8]) -> Vec<(&'static str, Value<'static>)> {
    vec![
        ("width", Value::Num(width.into())),
        ("height", Value::Num(height.into())),
        ("data", Value::bytes(data.to_vec())),
    ]
}

#[test]
fn encodes_png_and_decodes_tiff() {
    // A 16×16 gradient with a transparent bottom half.
    let (w, h) = (16u32, 16u32);
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&[(x * 16) as u8, (y * 16) as u8, 128, if y < 8 { 255 } else { 0 }]);
        }
    }
    let decode = |png: &[u8]| {
        let d = tools_png::decode(png, &tools_png::DecodeOptions::default()).unwrap();
        d.pixels.as_u8().unwrap().to_vec()
    };

    let lossless = ok("png.encode", Value::map(rgba_args(w, h, &px)));
    let back = decode(lossless.as_bytes().unwrap());
    // Fully transparent pixels may lose their colour; visible ones must match.
    for (a, b) in px.chunks_exact(4).zip(back.chunks_exact(4)) {
        assert_eq!(a[3], b[3]);
        if a[3] == 255 {
            assert_eq!(a, b);
        }
    }

    let mut args = rgba_args(w, h, &px);
    args.push(("colors", Value::Num(4.0)));
    let lossy = ok("png.encode", Value::map(args));
    let back = decode(lossy.as_bytes().unwrap());
    let mut colours: Vec<&[u8]> = back.chunks_exact(4).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() <= 4, "{} colours", colours.len());
    assert!(back.chunks_exact(4).skip(8 * 16).all(|p| p[3] == 0));

    assert_eq!(err_kind("png.encode", Value::map(rgba_args(2, 2, &[0; 3]))), "bad_request");

    let tiff = tools_tiff::write_tiff(
        &[tools_tiff::PageToWrite {
            width: w,
            height: h,
            pixels: tools_tiff::PixelData::Rgba8(&px),
            resolution: None,
        }],
        &tools_tiff::WriteOptions::default(),
    )
    .unwrap();
    let img = ok("tiff.decode", Value::map([("bytes", Value::bytes(tiff))]));
    assert_eq!(img.get("width"), Some(&Value::Num(16.0)));
    assert_eq!(img.get("data").and_then(Value::as_bytes), Some(px.as_slice()));
    assert_eq!(
        err_kind("tiff.decode", Value::map([("bytes", Value::bytes(b"II*\0junk".to_vec()))])),
        "unsupported"
    );
}
