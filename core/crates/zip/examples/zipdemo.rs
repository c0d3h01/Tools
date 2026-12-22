//! Development helper: writes sample archives into a folder so other ZIP
//! readers can check them, or lists an archive.
//!
//! ```text
//! zipdemo write OUT_DIR
//! zipdemo list FILE.zip
//! ```

use tools_zip::{DateTime, FileOptions, ZipArchive, ZipWriter};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("write"), Some(dir)) => write(dir),
        (Some("list"), Some(file)) => list(file),
        _ => eprintln!("usage: zipdemo write OUT_DIR | list FILE.zip"),
    }
}

fn list(file: &str) {
    let data = std::fs::read(file).expect("read");
    let zip = match ZipArchive::new(&data) {
        Ok(z) => z,
        Err(e) => {
            println!("error: {e}");
            return;
        }
    };
    for e in zip.entries() {
        let status = match zip.read(e) {
            Ok(d) => format!("ok {}", d.len()),
            Err(err) => format!("error: {err}"),
        };
        println!("{}\t{}\t{}\t{:?}\t{}", e.name, e.size, e.compressed_size, e.method, status);
    }
}

fn write(dir: &str) {
    let text = b"Plain words, sentence case, active verbs. ".repeat(500);
    let save = |name: &str, w: ZipWriter| std::fs::write(format!("{dir}/{name}"), w.finish()).expect("write");

    let mut w = ZipWriter::new();
    w.add_dir("folder").unwrap();
    let t = DateTime {
        year: 2024,
        month: 2,
        day: 29,
        hour: 23,
        minute: 59,
        second: 58,
    };
    w.add_file(
        "folder/text.txt",
        &text,
        FileOptions {
            modified: t,
            ..Default::default()
        },
    )
    .unwrap();
    for level in 0..=9u8 {
        w.add_file(
            &format!("level{level}.txt"),
            &text[..1000 + level as usize * 700],
            FileOptions::deflate(level),
        )
        .unwrap();
    }
    w.add_file("stored.bin", &[1, 2, 3, 4, 5], FileOptions::stored()).unwrap();
    w.add_file("empty", b"", FileOptions::default()).unwrap();
    w.add_file("naïve résumé/日本語.txt", "こんにちは".as_bytes(), FileOptions::default())
        .unwrap();
    w.set_comment(b"tools-zip sample").unwrap();
    save("mixed.zip", w);

    let mut w = ZipWriter::new();
    w.add_file(
        "forced.txt",
        &text,
        FileOptions {
            force_zip64: true,
            ..Default::default()
        },
    )
    .unwrap();
    w.add_file(
        "forced-stored.txt",
        &text[..100],
        FileOptions {
            force_zip64: true,
            ..FileOptions::stored()
        },
    )
    .unwrap();
    w.add_file("plain.txt", &text[..50], FileOptions::default()).unwrap();
    save("zip64-forced.zip", w);

    let mut w = ZipWriter::new();
    for i in 0..65_600u32 {
        w.add_file(&format!("f{i}"), &i.to_le_bytes(), FileOptions::stored()).unwrap();
    }
    save("many.zip", w);
}
