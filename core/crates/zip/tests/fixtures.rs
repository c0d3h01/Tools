//! Archives made by python3's zipfile module and the site's own DOCX/PPTX
//! samples (see tests/data/listings.tsv for the expected listings).

use tools_zip::*;

fn data(name: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

struct Expect {
    archive: String,
    name: String,
    size: u64,
    compressed: u64,
    method: u16,
    crc: u32,
    dir: bool,
    modified: DateTime,
}

fn listings() -> Vec<Expect> {
    let text = String::from_utf8(data("listings.tsv")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let d: Vec<u16> = f[7].split(['-', ' ', ':']).map(|x| x.parse().unwrap()).collect();
            Expect {
                archive: f[0].into(),
                name: f[1].into(),
                size: f[2].parse().unwrap(),
                compressed: f[3].parse().unwrap(),
                method: f[4].parse().unwrap(),
                crc: f[5].parse().unwrap(),
                dir: f[6] == "1",
                modified: DateTime {
                    year: d[0],
                    month: d[1] as u8,
                    day: d[2] as u8,
                    hour: d[3] as u8,
                    minute: d[4] as u8,
                    second: d[5] as u8,
                },
            }
        })
        .collect()
}

#[test]
fn python_archives_list_and_read() {
    let all = listings();
    let mut archives: Vec<&str> = all.iter().map(|e| e.archive.as_str()).collect();
    archives.dedup();
    assert_eq!(archives.len(), 6);
    for arc in archives {
        let bytes = data(arc);
        let zip = ZipArchive::new(&bytes).unwrap_or_else(|e| panic!("{arc}: {e}"));
        let want: Vec<&Expect> = all.iter().filter(|e| e.archive == arc).collect();
        assert_eq!(zip.len(), want.len(), "{arc}");
        for (e, w) in zip.entries().iter().zip(&want) {
            assert_eq!(e.name, w.name, "{arc}");
            assert_eq!(e.size, w.size, "{arc} {}", w.name);
            assert_eq!(e.compressed_size, w.compressed, "{arc} {}", w.name);
            assert_eq!(e.method.code(), w.method, "{arc} {}", w.name);
            assert_eq!(e.crc32, w.crc, "{arc} {}", w.name);
            assert_eq!(e.is_dir, w.dir, "{arc} {}", w.name);
            assert_eq!(e.modified, w.modified, "{arc} {}", w.name);
            let content = zip.read(e).unwrap_or_else(|err| panic!("{arc} {}: {err}", w.name));
            assert_eq!(content.len() as u64, w.size);
        }
    }
}

#[test]
fn python_contents() {
    let text = data("text.txt");
    let bin = data("binary.bin");
    for arc in ["py_mixed.zip", "py_prefixed.zip"] {
        let bytes = data(arc);
        let zip = ZipArchive::new(&bytes).unwrap();
        assert_eq!(zip.read_by_name("docs/text.txt").unwrap(), text);
        assert_eq!(zip.read_by_name("binary.bin").unwrap(), bin);
        assert_eq!(zip.read_by_name("empty.txt").unwrap(), b"");
        assert_eq!(zip.comment(), b"python archive comment");
        assert_eq!(zip.read_by_name("missing"), Err(Error::NotFound));
    }
    let bytes = data("py_descriptor.zip");
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.read_by_name("a.txt").unwrap(), text);
    assert_eq!(zip.read_by_name("b.bin").unwrap(), bin);

    let bytes = data("py_zip64.zip");
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.read_by_name("forced.bin").unwrap(), bin);
    assert_eq!(zip.read_by_name("file3.txt").unwrap(), &text[..450]);

    let bytes = data("py_utf8.zip");
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.read_by_name("naïve café/résumé.txt").unwrap(), "résumé".as_bytes());
    assert_eq!(zip.read_by_name("日本語.txt").unwrap(), "こんにちは".as_bytes());

    let bytes = data("py_cp437.zip");
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.entries()[0].raw_name, b"caf\x82.txt");
    assert_eq!(zip.read_by_name("café.txt").unwrap(), b"coffee");
}

#[test]
fn office_packages() {
    let bytes = data("sample.docx");
    let zip = ZipArchive::new(&bytes).unwrap();
    let names: Vec<&str> = zip.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "[Content_Types].xml",
            "_rels/.rels",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/styles.xml",
            "docProps/core.xml"
        ]
    );
    let doc = zip.read_by_name("word/document.xml").unwrap();
    assert_eq!(doc.len(), 1312);
    assert!(doc.starts_with(b"<?xml"));
    for e in zip.entries() {
        assert_eq!(e.method, Method::Deflate);
        zip.read(e).unwrap();
    }

    let bytes = data("sample.pptx");
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.len(), 13);
    let total: usize = zip.entries().iter().map(|e| zip.read(e).unwrap().len()).sum();
    assert_eq!(total, 10857);
    assert!(zip.by_name("ppt/slides/slide2.xml").is_some());
    let ct = zip.read_by_name("[Content_Types].xml").unwrap();
    assert!(String::from_utf8(ct).unwrap().contains("presentationml"));
}

#[test]
fn rewrite_office_package() {
    // Read every part and write a new package, as the site's DOCX writer does.
    let bytes = data("sample.docx");
    let zip = ZipArchive::new(&bytes).unwrap();
    let mut w = ZipWriter::new();
    for e in zip.entries() {
        w.add_file(&e.name, &zip.read(e).unwrap(), FileOptions::default()).unwrap();
    }
    let out = w.finish();
    let again = ZipArchive::new(&out).unwrap();
    assert_eq!(again.len(), zip.len());
    for (a, b) in zip.entries().iter().zip(again.entries()) {
        assert_eq!(a.name, b.name);
        assert_eq!(zip.read(a).unwrap(), again.read(b).unwrap());
    }
}
