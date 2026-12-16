//! Writing archives.

use std::collections::BTreeSet;

use crate::read::{CENTRAL_SIG, EOCD_SIG, LOCAL_SIG, ZIP64_EOCD_SIG, ZIP64_LOCATOR_SIG};
use crate::{DateTime, Error, Method};

const U32_LIMIT: u64 = 0xFFFF_FFFF;
const UTF8_FLAG: u16 = 1 << 11;
/// "Made by" host: Unix.
const HOST_UNIX: u16 = 3;

/// How to store one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileOptions {
    /// [`Method::Stored`] or [`Method::Deflate`]; other methods are refused.
    pub method: Method,
    /// Deflate level 1 (fast) to 9 (small); 0 stores.
    pub level: u8,
    /// Last-modified time. Defaults to 1980-01-01 00:00:00 so output is
    /// reproducible.
    pub modified: DateTime,
    /// Store the file instead when deflating does not make it smaller.
    pub store_if_larger: bool,
    /// Unix mode bits (default `0o100644`, a regular file).
    pub unix_mode: Option<u32>,
    /// Write ZIP64 fields even when the sizes do not need them.
    pub force_zip64: bool,
}

impl Default for FileOptions {
    /// Deflate level 6, store if that does not help, default time.
    fn default() -> Self {
        FileOptions {
            method: Method::Deflate,
            level: 6,
            modified: DateTime::default(),
            store_if_larger: true,
            unix_mode: None,
            force_zip64: false,
        }
    }
}

impl FileOptions {
    /// Store without compression (for JPEG, PNG, PDF, ZIP and other
    /// already-compressed data).
    pub fn stored() -> Self {
        FileOptions {
            method: Method::Stored,
            level: 0,
            ..Self::default()
        }
    }

    /// Deflate at `level` (0 stores, 9 is smallest).
    pub fn deflate(level: u8) -> Self {
        FileOptions {
            method: Method::Deflate,
            level: level.min(9),
            ..Self::default()
        }
    }
}

/// One central-directory record, kept until [`ZipWriter::finish`].
struct Record {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    need: u16,
    dos: (u16, u16),
    crc: u32,
    csize: u64,
    usize: u64,
    offset: u64,
    external: u32,
    zip64: bool,
    force: bool,
}

/// Builds an archive in memory.
///
/// ```
/// let mut w = tools_zip::ZipWriter::new();
/// w.add_file("a.txt", b"aaaaaaaaaaaaaaaa", Default::default()).unwrap();
/// w.set_comment(b"made in a browser").unwrap();
/// let zip = w.finish();
/// assert_eq!(&zip[..4], b"PK\x03\x04");
/// ```
#[derive(Default)]
pub struct ZipWriter {
    buf: Vec<u8>,
    records: Vec<Record>,
    names: BTreeSet<String>,
    comment: Vec<u8>,
}

impl ZipWriter {
    /// An empty archive.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of entries added so far.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True if nothing has been added.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Adds a file. Names use `/` between folders; a name may appear once.
    pub fn add_file(&mut self, name: &str, data: &[u8], opts: FileOptions) -> Result<(), Error> {
        check_name(name)?;
        if name.ends_with('/') {
            return Err(Error::InvalidName("a file name cannot end with /"));
        }
        let crc = tools_flate::crc32(data);
        let level = opts.level.min(9);
        let compressed;
        let (method, body): (u16, &[u8]) = match opts.method {
            Method::Stored => (0, data),
            Method::Deflate if level == 0 => (0, data),
            Method::Deflate => {
                compressed = tools_flate::deflate(data, level);
                if opts.store_if_larger && compressed.len() >= data.len() {
                    (0, data)
                } else {
                    (8, &compressed)
                }
            }
            Method::Other(_) => return Err(Error::Unsupported(opts.method.name())),
        };
        let mode = opts.unix_mode.unwrap_or(0o100_644);
        self.push(
            name,
            method,
            crc,
            data.len() as u64,
            body,
            opts.modified,
            mode << 16,
            opts.force_zip64,
        )
    }

    /// Adds a folder entry; a trailing `/` is added if missing.
    pub fn add_dir(&mut self, name: &str) -> Result<(), Error> {
        let mut n = name.to_string();
        if !n.ends_with('/') {
            n.push('/');
        }
        check_name(&n)?;
        self.push(&n, 0, 0, 0, &[], DateTime::default(), (0o40_755 << 16) | 0x10, false)
    }

    /// Sets the archive comment (at most 65535 bytes).
    pub fn set_comment(&mut self, comment: &[u8]) -> Result<(), Error> {
        if comment.len() > 0xFFFF {
            return Err(Error::LimitExceeded("the comment is longer than 65535 bytes"));
        }
        self.comment = comment.to_vec();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        name: &str,
        method: u16,
        crc: u32,
        usize: u64,
        body: &[u8],
        modified: DateTime,
        external: u32,
        force: bool,
    ) -> Result<(), Error> {
        if !self.names.insert(name.to_string()) {
            return Err(Error::DuplicateName(name.to_string()));
        }
        let csize = body.len() as u64;
        let offset = self.buf.len() as u64;
        let zip64 = force || usize >= U32_LIMIT || csize >= U32_LIMIT || offset >= U32_LIMIT;
        let is_dir = name.ends_with('/');
        let need = if zip64 {
            45
        } else if method == 8 || is_dir {
            20
        } else {
            10
        };
        let flags = if name.is_ascii() { 0 } else { UTF8_FLAG };
        let dos = modified.to_dos();
        let nb = name.as_bytes();

        let b = &mut self.buf;
        b.reserve(30 + nb.len() + 20 + body.len());
        put32(b, LOCAL_SIG);
        put16(b, need);
        put16(b, flags);
        put16(b, method);
        put16(b, dos.1);
        put16(b, dos.0);
        put32(b, crc);
        if zip64 {
            put32(b, u32::MAX);
            put32(b, u32::MAX);
        } else {
            put32(b, csize as u32);
            put32(b, usize as u32);
        }
        put16(b, nb.len() as u16);
        put16(b, if zip64 { 20 } else { 0 });
        b.extend_from_slice(nb);
        if zip64 {
            put16(b, 0x0001);
            put16(b, 16);
            put64(b, usize);
            put64(b, csize);
        }
        b.extend_from_slice(body);

        self.records.push(Record {
            name: nb.to_vec(),
            flags,
            method,
            need,
            dos,
            crc,
            csize,
            usize,
            offset,
            external,
            zip64,
            force,
        });
        Ok(())
    }

    /// Writes the central directory and end records and returns the archive.
    pub fn finish(self) -> Vec<u8> {
        let mut b = self.buf;
        let cd_off = b.len() as u64;
        let mut any64 = false;
        for r in &self.records {
            let big_sizes = r.zip64;
            let big_off = r.offset >= U32_LIMIT || r.force;
            let mut extra = Vec::new();
            if big_sizes {
                put64(&mut extra, r.usize);
                put64(&mut extra, r.csize);
            }
            if big_off {
                put64(&mut extra, r.offset);
            }
            any64 |= big_sizes || big_off;
            let made_by = (HOST_UNIX << 8) | if big_sizes || big_off { 45 } else { 20 };
            put32(&mut b, CENTRAL_SIG);
            put16(&mut b, made_by);
            put16(&mut b, if big_off { 45 } else { r.need });
            put16(&mut b, r.flags);
            put16(&mut b, r.method);
            put16(&mut b, r.dos.1);
            put16(&mut b, r.dos.0);
            put32(&mut b, r.crc);
            put32(&mut b, if big_sizes { u32::MAX } else { r.csize as u32 });
            put32(&mut b, if big_sizes { u32::MAX } else { r.usize as u32 });
            put16(&mut b, r.name.len() as u16);
            put16(&mut b, if extra.is_empty() { 0 } else { extra.len() as u16 + 4 });
            put16(&mut b, 0); // comment
            put16(&mut b, 0); // disk
            put16(&mut b, 0); // internal attributes
            put32(&mut b, r.external);
            put32(&mut b, if big_off { u32::MAX } else { r.offset as u32 });
            b.extend_from_slice(&r.name);
            if !extra.is_empty() {
                put16(&mut b, 0x0001);
                put16(&mut b, extra.len() as u16);
                b.extend_from_slice(&extra);
            }
        }
        let cd_size = b.len() as u64 - cd_off;
        let count = self.records.len() as u64;
        if any64 || count >= 0xFFFF || cd_off >= U32_LIMIT || cd_size >= U32_LIMIT {
            let z_off = b.len() as u64;
            put32(&mut b, ZIP64_EOCD_SIG);
            put64(&mut b, 44);
            put16(&mut b, (HOST_UNIX << 8) | 45);
            put16(&mut b, 45);
            put32(&mut b, 0);
            put32(&mut b, 0);
            put64(&mut b, count);
            put64(&mut b, count);
            put64(&mut b, cd_size);
            put64(&mut b, cd_off);
            put32(&mut b, ZIP64_LOCATOR_SIG);
            put32(&mut b, 0);
            put64(&mut b, z_off);
            put32(&mut b, 1);
        }
        put32(&mut b, EOCD_SIG);
        put16(&mut b, 0);
        put16(&mut b, 0);
        put16(&mut b, count.min(0xFFFF) as u16);
        put16(&mut b, count.min(0xFFFF) as u16);
        put32(&mut b, cd_size.min(U32_LIMIT) as u32);
        put32(&mut b, cd_off.min(U32_LIMIT) as u32);
        put16(&mut b, self.comment.len() as u16);
        b.extend_from_slice(&self.comment);
        b
    }
}

fn check_name(name: &str) -> Result<(), Error> {
    if name.is_empty() || name == "/" {
        return Err(Error::InvalidName("the name is empty"));
    }
    if name.len() > 0xFFFF {
        return Err(Error::InvalidName("the name is longer than 65535 bytes"));
    }
    if name.contains('\0') {
        return Err(Error::InvalidName("the name contains a NUL character"));
    }
    Ok(())
}

fn put16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}
