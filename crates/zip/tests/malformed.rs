//! Damaged and hostile archives return errors, never panic.

use tools_zip::*;

fn sample() -> Vec<u8> {
    let mut w = ZipWriter::new();
    w.add_file("a.txt", &b"alpha beta gamma ".repeat(200), FileOptions::default())
        .unwrap();
    w.add_file("b.txt", b"stored bytes", FileOptions::stored()).unwrap();
    w.finish()
}

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    hay.windows(needle.len())
        .enumerate()
        .filter(|(_, w)| *w == needle)
        .map(|(i, _)| i)
        .collect()
}

fn central(z: &[u8]) -> Vec<usize> {
    find_all(z, b"PK\x01\x02")
}

fn eocd(z: &[u8]) -> usize {
    *find_all(z, b"PK\x05\x06").last().unwrap()
}

fn put16(z: &mut [u8], at: usize, v: u16) {
    z[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(z: &mut [u8], at: usize, v: u32) {
    z[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn get32(z: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(z[at..at + 4].try_into().unwrap())
}

/// (name bytes, flags, central extra field, data) of a hand-made entry.
type RawEntry<'a> = (&'a [u8], u16, &'a [u8], &'a [u8]);

/// Hand-assembles an archive of stored entries.
fn assemble(entries: &[RawEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, flags, extra, data) in entries {
        let off = out.len() as u32;
        let crc = tools_flate::crc32(data);
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[10, 0]);
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0x21, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&[20, 0, 10, 0]);
        cd.extend_from_slice(&flags.to_le_bytes());
        cd.extend_from_slice(&[0, 0, 0, 0, 0x21, 0]);
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        cd.extend_from_slice(&[0; 10]);
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(name);
        cd.extend_from_slice(extra);
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[test]
fn not_zip() {
    assert_eq!(ZipArchive::new(b"").err(), Some(Error::NotZip));
    assert_eq!(ZipArchive::new(b"hello world, definitely not a zip").err(), Some(Error::NotZip));
    assert_eq!(ZipArchive::new(&[0u8; 1000]).err(), Some(Error::NotZip));
}

#[test]
fn every_truncation_fails() {
    let z = sample();
    for cut in 0..z.len() {
        assert!(ZipArchive::new(&z[..cut]).is_err(), "cut {cut}");
    }
}

#[test]
fn trailing_junk_is_tolerated() {
    let mut z = sample();
    z.extend_from_slice(b"junk after the archive");
    let zip = ZipArchive::new(&z).unwrap();
    assert_eq!(zip.read_by_name("b.txt").unwrap(), b"stored bytes");
}

#[test]
fn bad_directory_offset() {
    let z = sample();
    let e = eocd(&z);
    let off = get32(&z, e + 16);
    for delta in [1i64, -1, 1000, -(off as i64)] {
        let mut bad = z.clone();
        put32(&mut bad, e + 16, (off as i64 + delta) as u32);
        assert!(ZipArchive::new(&bad).is_err(), "delta {delta}");
    }
    let mut bad = z.clone();
    put32(&mut bad, e + 12, 0x7FFF_FFFF); // directory size
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
}

#[test]
fn bad_local_header_offset() {
    let z = sample();
    for at in central(&z) {
        for v in [1u32, 5, 0xFFFF_FFF0] {
            let mut bad = z.clone();
            put32(&mut bad, at + 42, v);
            assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))), "{v}");
        }
    }
}

#[test]
fn overlapping_entries() {
    // Duplicate the first central record: two entries share one local header.
    let z = sample();
    let c = central(&z);
    let e = eocd(&z);
    let first = z[c[0]..c[1]].to_vec();
    let mut bad = z[..e].to_vec();
    bad.extend_from_slice(&first);
    let mut tail = z[e..].to_vec();
    put16(&mut tail, 8, 3);
    put16(&mut tail, 10, 3);
    let size = get32(&tail, 12) + first.len() as u32;
    put32(&mut tail, 12, size);
    bad.extend_from_slice(&tail);
    assert_eq!(ZipArchive::new(&bad).err(), Some(Error::Malformed("two files overlap")));

    // Entry data running into the next local header.
    let mut bad = z.clone();
    let c = central(&bad);
    let csize = get32(&bad, c[0] + 20);
    put32(&mut bad, c[0] + 20, csize + 10);
    assert!(ZipArchive::new(&bad).is_err());
}

#[test]
fn absurd_sizes() {
    let z = sample();
    let c = central(&z);
    // Deflate entry claiming 2 GB from a few hundred bytes.
    let mut bad = z.clone();
    put32(&mut bad, c[0] + 24, 0x7FFF_FFFF);
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
    // Stored entry with differing sizes.
    let mut bad = z.clone();
    put32(&mut bad, c[1] + 24, 13);
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
    // Plausible but wrong declared sizes are caught on read.
    for delta in [1i64, -1] {
        let mut bad = z.clone();
        let size = get32(&bad, c[0] + 24) as i64 + delta;
        put32(&mut bad, c[0] + 24, size as u32);
        let zip = ZipArchive::new(&bad).unwrap();
        assert!(matches!(zip.read(&zip.entries()[0]), Err(Error::Malformed(_))), "{delta}");
    }
}

#[test]
fn total_size_limit() {
    let z = sample();
    let limits = Limits {
        max_total_size: 100,
        ..Default::default()
    };
    assert!(matches!(ZipArchive::with_limits(&z, limits), Err(Error::LimitExceeded(_))));
}

#[test]
fn huge_entry_count() {
    let z = sample();
    let e = eocd(&z);
    let mut bad = z.clone();
    put16(&mut bad, e + 8, 0xFFFE);
    put16(&mut bad, e + 10, 0xFFFE);
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
}

#[test]
fn checksum_mismatch() {
    let z = sample();
    let c = central(&z);
    let mut bad = z.clone();
    let crc = get32(&bad, c[1] + 16);
    put32(&mut bad, c[1] + 16, crc ^ 1);
    let zip = ZipArchive::new(&bad).unwrap();
    assert_eq!(zip.read_by_name("b.txt"), Err(Error::Checksum));
    // Damaged data in a stored entry.
    let mut bad = z.clone();
    let at = find_all(&bad, b"stored bytes")[0];
    bad[at] ^= 0x20;
    let zip = ZipArchive::new(&bad).unwrap();
    assert_eq!(zip.read_by_name("b.txt"), Err(Error::Checksum));
}

#[test]
fn damaged_deflate_data() {
    let z = sample();
    let zip = ZipArchive::new(&z).unwrap();
    let e = zip.entries()[0].clone();
    let raw_at = zip.raw(&e).unwrap().as_ptr() as usize - z.as_ptr() as usize;
    let mut bad = z.clone();
    bad[raw_at] = 0xFF; // reserved block type 3
    let zip = ZipArchive::new(&bad).unwrap();
    assert!(matches!(zip.read_by_name("a.txt"), Err(Error::Compressed(_))));
}

#[test]
fn unsupported_method_and_encryption() {
    let z = sample();
    let c = central(&z);
    let l = find_all(&z, b"PK\x03\x04");
    let mut bad = z.clone();
    put16(&mut bad, c[0] + 10, 14);
    put16(&mut bad, l[0] + 8, 14);
    let zip = ZipArchive::new(&bad).unwrap();
    assert_eq!(zip.entries()[0].method, Method::Other(14));
    let err = zip.read_by_name("a.txt").unwrap_err();
    assert!(err.to_string().contains("LZMA"), "{err}");
    assert_eq!(zip.read_by_name("b.txt").unwrap(), b"stored bytes");

    let mut bad = z.clone();
    put16(&mut bad, c[1] + 8, 1);
    let zip = ZipArchive::new(&bad).unwrap();
    assert!(zip.entries()[1].encrypted);
    assert_eq!(zip.read_by_name("b.txt"), Err(Error::Encrypted));

    // Method mismatch between the two headers.
    let mut bad = z.clone();
    put16(&mut bad, c[0] + 10, 0);
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
}

#[test]
fn name_mismatch() {
    let z = sample();
    let mut bad = z.clone();
    let l = find_all(&bad, b"PK\x03\x04")[0];
    bad[l + 30] = b'X';
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Malformed(_))));
}

#[test]
fn split_archive_unsupported() {
    let z = sample();
    let e = eocd(&z);
    let mut bad = z.clone();
    put16(&mut bad, e + 4, 1);
    assert!(matches!(ZipArchive::new(&bad), Err(Error::Unsupported(_))));
}

#[test]
fn unicode_path_extra_and_names() {
    let name = b"caf\x82.txt";
    let mut extra = vec![0x75, 0x70];
    let uni = "café-unicode.txt".as_bytes();
    extra.extend_from_slice(&((5 + uni.len()) as u16).to_le_bytes());
    extra.push(1);
    extra.extend_from_slice(&tools_flate::crc32(name).to_le_bytes());
    extra.extend_from_slice(uni);
    // Wrong CRC: ignored, CP437 used.
    let mut stale = extra.clone();
    stale[5] ^= 1;
    let z = assemble(&[
        (name, 0, &extra, b"one"),
        (name, 0, &stale, b"two"),
        ("ünï".as_bytes(), 0, &[], b"three"),
        ("ünï2".as_bytes(), 1 << 11, &[], b"four"),
        (b"bad\xff\xfe", 1 << 11, &[], b"five"),
        (b"../../etc/passwd", 0, &[], b"six"),
    ]);
    let zip = ZipArchive::new(&z).unwrap();
    let names: Vec<&str> = zip.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "café-unicode.txt",
            "café.txt",
            "ünï",
            "ünï2",
            "bad\u{FFFD}\u{FFFD}",
            "../../etc/passwd"
        ]
    );
    assert_eq!(zip.entries()[5].safe_path(), None);
    assert_eq!(zip.entries()[0].safe_path().as_deref(), Some("café-unicode.txt"));
    assert_eq!(zip.read(&zip.entries()[3]).unwrap(), b"four");
}

#[test]
fn truncated_extra_fields_are_ignored() {
    let z = assemble(&[(b"x", 0, &[0x0A, 0x00, 0x50, 0x00, 1, 2], b"data")]);
    let zip = ZipArchive::new(&z).unwrap();
    assert_eq!(zip.read_by_name("x").unwrap(), b"data");
}

#[test]
fn zip64_field_missing() {
    // Central sizes say 0xFFFFFFFF but there is no ZIP64 extra field.
    let mut z = assemble(&[(b"x", 0, &[], b"data")]);
    let c = central(&z)[0];
    put32(&mut z, c + 20, u32::MAX);
    put32(&mut z, c + 24, u32::MAX);
    assert!(ZipArchive::new(&z).is_err());
}

#[test]
fn random_damage_never_panics() {
    let mut seeds = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        seeds ^= seeds << 13;
        seeds ^= seeds >> 7;
        seeds ^= seeds << 17;
        seeds
    };
    let bases = [
        sample(),
        std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/py_zip64.zip")).unwrap(),
        std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/sample.docx")).unwrap(),
    ];
    for base in &bases {
        for _ in 0..4000 {
            let mut z = base.clone();
            for _ in 0..1 + next() % 4 {
                let i = (next() % z.len() as u64) as usize;
                z[i] = next() as u8;
            }
            if let Ok(zip) = ZipArchive::new(&z) {
                for e in zip.entries() {
                    let _ = zip.read(e);
                }
            }
        }
    }
    // Pure noise with a valid-looking end record.
    for n in 0..2000usize {
        let mut z: Vec<u8> = (0..n % 300).map(|_| next() as u8).collect();
        z.extend_from_slice(b"PK\x05\x06");
        z.extend((0..18).map(|_| (next() % 4) as u8));
        let _ = ZipArchive::new(&z);
    }
}
