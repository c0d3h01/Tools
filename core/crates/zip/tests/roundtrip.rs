//! Archives written by this crate read back identically.

use tools_zip::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize, entropy: u64) -> Vec<u8> {
        (0..n).map(|_| (self.next() % entropy) as u8).collect()
    }
}

#[test]
fn files_every_level_and_method() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let mut w = ZipWriter::new();
    let mut want = Vec::new();
    for i in 0..60usize {
        let n = (rng.next() % 20_000) as usize * (i % 3);
        let entropy = [2u64, 16, 256][i % 3];
        let data = rng.bytes(n, entropy);
        let opts = match i % 4 {
            0 => FileOptions::stored(),
            1 => FileOptions::deflate((i % 10) as u8),
            2 => FileOptions {
                store_if_larger: false,
                ..FileOptions::deflate(9)
            },
            _ => FileOptions::default(),
        };
        let name = format!("dir{}/file-{i}.bin", i % 5);
        w.add_file(&name, &data, opts).unwrap();
        want.push((name, data));
    }
    let bytes = w.finish();
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.len(), want.len());
    for (e, (name, data)) in zip.entries().iter().zip(&want) {
        assert_eq!(&e.name, name);
        assert_eq!(e.size, data.len() as u64);
        assert_eq!(e.crc32, tools_flate::crc32(data));
        assert_eq!(&zip.read(e).unwrap(), data);
        assert_eq!(e.unix_mode, Some(0o100_644));
    }
}

#[test]
fn store_if_larger() {
    let mut rng = Rng(77);
    let noise = rng.bytes(4000, 256);
    let mut w = ZipWriter::new();
    w.add_file("noise", &noise, FileOptions::default()).unwrap();
    w.add_file(
        "noise-forced",
        &noise,
        FileOptions {
            store_if_larger: false,
            ..Default::default()
        },
    )
    .unwrap();
    w.add_file("zeros", &[0u8; 4000], FileOptions::default()).unwrap();
    let bytes = w.finish();
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.entries()[0].method, Method::Stored);
    assert_eq!(zip.entries()[1].method, Method::Deflate);
    assert_eq!(zip.entries()[2].method, Method::Deflate);
    assert!(zip.entries()[2].compressed_size < 100);
}

#[test]
fn directories_names_times_comment() {
    let t = DateTime {
        year: 2026,
        month: 12,
        day: 16,
        hour: 9,
        minute: 5,
        second: 30,
    };
    let mut w = ZipWriter::new();
    w.add_dir("folder").unwrap();
    w.add_dir("folder/sub/").unwrap();
    w.add_file(
        "folder/sub/naïve résumé.txt",
        b"x",
        FileOptions {
            modified: t,
            ..Default::default()
        },
    )
    .unwrap();
    w.add_file("日本語/ファイル.txt", b"y", FileOptions::stored()).unwrap();
    w.add_file(
        "plain.txt",
        b"",
        FileOptions {
            unix_mode: Some(0o100_755),
            ..Default::default()
        },
    )
    .unwrap();
    w.set_comment("archive comment ✓".as_bytes()).unwrap();
    let bytes = w.finish();
    let zip = ZipArchive::new(&bytes).unwrap();
    let names: Vec<&str> = zip.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "folder/",
            "folder/sub/",
            "folder/sub/naïve résumé.txt",
            "日本語/ファイル.txt",
            "plain.txt"
        ]
    );
    assert!(zip.entries()[0].is_dir && zip.entries()[1].is_dir && !zip.entries()[2].is_dir);
    assert_eq!(zip.entries()[2].modified, t);
    assert_eq!(zip.entries()[0].modified, DateTime::default());
    assert_eq!(zip.entries()[4].unix_mode, Some(0o100_755));
    assert_eq!(zip.read_by_name("plain.txt").unwrap(), b"");
    assert_eq!(zip.read_by_name("folder/").unwrap(), b"");
    assert_eq!(zip.comment(), "archive comment ✓".as_bytes());
}

#[test]
fn empty_archive() {
    let bytes = ZipWriter::new().finish();
    assert_eq!(bytes.len(), 22);
    let zip = ZipArchive::new(&bytes).unwrap();
    assert!(zip.is_empty());
}

#[test]
fn deterministic_output() {
    let build = || {
        let mut w = ZipWriter::new();
        w.add_file("a.txt", &b"abc".repeat(1000), Default::default()).unwrap();
        w.add_dir("d").unwrap();
        w.finish()
    };
    assert_eq!(build(), build());
}

#[test]
fn writer_rejects_bad_names() {
    let mut w = ZipWriter::new();
    assert!(matches!(w.add_file("", b"", Default::default()), Err(Error::InvalidName(_))));
    assert!(matches!(w.add_file("a\0b", b"", Default::default()), Err(Error::InvalidName(_))));
    assert!(matches!(w.add_file("dir/", b"", Default::default()), Err(Error::InvalidName(_))));
    assert!(matches!(
        w.add_file(&"x".repeat(70_000), b"", Default::default()),
        Err(Error::InvalidName(_))
    ));
    w.add_file("a", b"1", Default::default()).unwrap();
    assert_eq!(w.add_file("a", b"2", Default::default()), Err(Error::DuplicateName("a".into())));
    assert!(matches!(
        w.add_file(
            "b",
            b"",
            FileOptions {
                method: Method::Other(14),
                ..Default::default()
            }
        ),
        Err(Error::Unsupported(_))
    ));
    assert!(w.set_comment(&vec![b'c'; 70_000]).is_err());
    assert_eq!(w.len(), 1);
}

#[test]
fn forced_zip64_entries() {
    let mut w = ZipWriter::new();
    let data = b"zip64 zip64 zip64 zip64".repeat(100);
    w.add_file(
        "a.txt",
        &data,
        FileOptions {
            force_zip64: true,
            ..Default::default()
        },
    )
    .unwrap();
    w.add_file("b.txt", b"small", FileOptions::default()).unwrap();
    let bytes = w.finish();
    assert!(bytes.windows(4).any(|x| x == b"PK\x06\x06"));
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.read_by_name("a.txt").unwrap(), data);
    assert_eq!(zip.read_by_name("b.txt").unwrap(), b"small");
}

#[test]
fn more_than_65535_entries_uses_zip64_end_records() {
    let mut w = ZipWriter::new();
    let n = 65_600;
    for i in 0..n {
        w.add_file(&format!("{i}"), b"", FileOptions::stored()).unwrap();
    }
    let bytes = w.finish();
    let zip = ZipArchive::new(&bytes).unwrap();
    assert_eq!(zip.len(), n);
    assert_eq!(zip.entries()[n - 1].name, format!("{}", n - 1));
    // The default limit is 100 000; a tighter one is enforced.
    let tight = Limits {
        max_entries: 1000,
        ..Default::default()
    };
    assert!(matches!(ZipArchive::with_limits(&bytes, tight), Err(Error::LimitExceeded(_))));
}
