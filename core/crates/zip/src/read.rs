//! Reading archives.

use std::collections::BTreeMap;

use crate::{cp437, safe_path, DateTime, Error, Method};

pub(crate) const LOCAL_SIG: u32 = 0x0403_4B50;
pub(crate) const CENTRAL_SIG: u32 = 0x0201_4B50;
pub(crate) const EOCD_SIG: u32 = 0x0605_4B50;
pub(crate) const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;
pub(crate) const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
const DIGITAL_SIGNATURE_SIG: u32 = 0x0505_4B50;
const EXTRA_ZIP64: u16 = 0x0001;
const EXTRA_UNICODE_PATH: u16 = 0x7075;
const CENTRAL_LEN: usize = 46;
const LOCAL_LEN: usize = 30;
const EOCD_LEN: usize = 22;
const LOCATOR_LEN: usize = 20;
const ZIP64_EOCD_LEN: usize = 56;
/// DEFLATE cannot expand more than this (two bits per 258-byte match).
const MAX_DEFLATE_RATIO: u64 = 1032;

const MALFORMED_HEADER: Error = Error::Malformed("a header runs past the end of the data");

/// Little-endian reads that fail instead of panicking.
struct Cursor<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Cursor<'a> {
    fn at(d: &'a [u8], p: usize) -> Self {
        Cursor { d, p }
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.p.checked_add(n).ok_or(MALFORMED_HEADER)?;
        let s = self.d.get(self.p..end).ok_or(MALFORMED_HEADER)?;
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        let b = self.bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        let b = self.bytes(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }
}

fn sig_at(d: &[u8], p: usize) -> Option<u32> {
    Cursor::at(d, p).u32().ok()
}

fn to_usize(v: u64) -> Result<usize, Error> {
    usize::try_from(v).map_err(|_| Error::LimitExceeded("an offset or size is too large for this device"))
}

/// Safety limits applied when an archive is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most entries (files and folders) accepted.
    pub max_entries: usize,
    /// Most total bytes the entries may declare when decompressed.
    pub max_total_size: u64,
}

impl Default for Limits {
    /// 100 000 entries and 4 GiB in total.
    fn default() -> Self {
        Limits {
            max_entries: 100_000,
            max_total_size: 4 << 30,
        }
    }
}

/// One file or folder in an archive, as listed in the central directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name decoded to text (UTF-8, or CP437 for older archives). Folders
    /// end with `/`. Not sanitized: use [`Entry::safe_path`] before using it
    /// as a file path.
    pub name: String,
    /// The name exactly as stored.
    pub raw_name: Vec<u8>,
    /// Size after decompression, in bytes.
    pub size: u64,
    /// Size of the stored (compressed) data, in bytes.
    pub compressed_size: u64,
    /// Compression method.
    pub method: Method,
    /// CRC-32 of the decompressed data.
    pub crc32: u32,
    /// True for a folder entry.
    pub is_dir: bool,
    /// True if the entry is encrypted; it cannot be read.
    pub encrypted: bool,
    /// Last-modified time (DOS precision).
    pub modified: DateTime,
    /// Unix permission and type bits, when the archive was made on Unix.
    pub unix_mode: Option<u32>,
    /// The entry's comment (often empty).
    pub comment: String,
    /// Offset of the local header within the data given to [`ZipArchive::new`].
    header_offset: usize,
    /// Offset of the compressed data within the data.
    data_start: usize,
}

impl Entry {
    /// The name as a safe relative path (see [`safe_path`]).
    pub fn safe_path(&self) -> Option<String> {
        safe_path(&self.name)
    }

    /// Offset of the entry's local header within the archive bytes.
    pub fn header_offset(&self) -> usize {
        self.header_offset
    }
}

/// An archive opened from bytes in memory. The central directory is parsed
/// and checked up front; file data is decompressed on demand.
#[derive(Debug, Clone)]
pub struct ZipArchive<'a> {
    data: &'a [u8],
    entries: Vec<Entry>,
    by_name: BTreeMap<String, usize>,
    comment: &'a [u8],
}

/// Where the central directory is and what the end record says.
struct Directory {
    /// Absolute offset of the first central header.
    start: usize,
    size: usize,
    /// Entry count from the end record.
    count: u64,
    /// True if the count came from a ZIP64 record (so it did not wrap).
    zip64: bool,
    /// Added to every stored offset (non-zero when data was prepended).
    shift: usize,
    comment_start: usize,
    comment_len: usize,
}

impl<'a> ZipArchive<'a> {
    /// Opens an archive with the default [`Limits`].
    pub fn new(data: &'a [u8]) -> Result<Self, Error> {
        Self::with_limits(data, Limits::default())
    }

    /// Opens an archive with the given limits.
    pub fn with_limits(data: &'a [u8], limits: Limits) -> Result<Self, Error> {
        let dir = locate_directory(data)?;
        if dir.count > limits.max_entries as u64 {
            return Err(Error::LimitExceeded("it holds more files than allowed"));
        }
        let cd = data.get(dir.start..dir.start + dir.size).ok_or(MALFORMED_HEADER)?;
        let mut entries: Vec<Entry> = Vec::with_capacity((dir.count as usize).min(dir.size / CENTRAL_LEN + 1));
        let mut p = 0;
        while p < cd.len() {
            match sig_at(cd, p) {
                Some(CENTRAL_SIG) => {}
                Some(DIGITAL_SIGNATURE_SIG) => break,
                _ => return Err(Error::Malformed("the central directory has a bad record")),
            }
            if entries.len() >= limits.max_entries {
                return Err(Error::LimitExceeded("it holds more files than allowed"));
            }
            let (entry, len) = parse_central(cd, p, data, &dir)?;
            entries.push(entry);
            p += len;
        }
        let count_ok = if dir.zip64 {
            entries.len() as u64 == dir.count
        } else {
            entries.len() as u64 & 0xFFFF == dir.count & 0xFFFF
        };
        if !count_ok {
            return Err(Error::Malformed("the file count does not match the central directory"));
        }

        // Data ranges must not overlap each other or the directory.
        let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(entries.len());
        let mut total: u64 = 0;
        for e in &entries {
            let end = e.data_start.checked_add(to_usize(e.compressed_size)?).ok_or(MALFORMED_HEADER)?;
            if end > dir.start {
                return Err(Error::Malformed("a file's data runs into the central directory"));
            }
            ranges.push((e.header_offset, end));
            total = total.saturating_add(e.size);
        }
        if total > limits.max_total_size {
            return Err(Error::LimitExceeded("its files unpack to more than the allowed total size"));
        }
        ranges.sort_unstable();
        for w in ranges.windows(2) {
            if w[1].0 < w[0].1 {
                return Err(Error::Malformed("two files overlap"));
            }
        }

        let mut by_name = BTreeMap::new();
        for (i, e) in entries.iter().enumerate() {
            by_name.entry(e.name.clone()).or_insert(i);
        }
        let comment = data.get(dir.comment_start..dir.comment_start + dir.comment_len).unwrap_or(&[]);
        Ok(ZipArchive {
            data,
            entries,
            by_name,
            comment,
        })
    }

    /// All entries in central-directory order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True if the archive has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The archive comment, as stored.
    pub fn comment(&self) -> &'a [u8] {
        self.comment
    }

    /// The entry with this exact name (the first one if the name repeats).
    pub fn by_name(&self, name: &str) -> Option<&Entry> {
        self.by_name.get(name).and_then(|&i| self.entries.get(i))
    }

    /// The entry's stored bytes, still compressed.
    pub fn raw(&self, e: &Entry) -> Result<&'a [u8], Error> {
        let end = e.data_start.checked_add(to_usize(e.compressed_size)?).ok_or(MALFORMED_HEADER)?;
        self.data.get(e.data_start..end).ok_or(MALFORMED_HEADER)
    }

    /// Decompresses an entry and checks its size and CRC-32.
    pub fn read(&self, e: &Entry) -> Result<Vec<u8>, Error> {
        if e.encrypted || e.method == Method::Other(99) {
            return Err(Error::Encrypted);
        }
        let raw = self.raw(e)?;
        let size = to_usize(e.size)?;
        let out = match e.method {
            Method::Stored => raw.to_vec(),
            Method::Deflate => {
                let opts = tools_flate::InflateOptions {
                    max_output: Some(size),
                    lenient: false,
                };
                tools_flate::inflate_with(raw, opts).map_err(|err| match err {
                    tools_flate::Error::TooLarge => Error::Malformed("a file is larger than its recorded size"),
                    other => Error::Compressed(other),
                })?
            }
            Method::Other(_) => return Err(Error::Unsupported(e.method.name())),
        };
        if out.len() != size {
            return Err(Error::Malformed("a file is smaller than its recorded size"));
        }
        if tools_flate::crc32(&out) != e.crc32 {
            return Err(Error::Checksum);
        }
        Ok(out)
    }

    /// Decompresses the entry with this exact name.
    pub fn read_by_name(&self, name: &str) -> Result<Vec<u8>, Error> {
        let e = self.by_name(name).ok_or(Error::NotFound)?;
        self.read(e)
    }
}

/// Finds the end record (and ZIP64 record) and the central directory.
fn locate_directory(d: &[u8]) -> Result<Directory, Error> {
    let last = d.len().checked_sub(EOCD_LEN).ok_or(Error::NotZip)?;
    let first = last.saturating_sub(0xFFFF);
    let mut found = None;
    for p in (first..=last).rev() {
        if d.get(p..p + 4) != Some(&[0x50, 0x4B, 0x05, 0x06][..]) {
            continue;
        }
        let clen = Cursor::at(d, p + 20).u16()? as usize;
        let end = p + EOCD_LEN + clen;
        if end == d.len() {
            found = Some(p);
            break;
        }
        if end <= d.len() && found.is_none() {
            found = Some(p);
        }
    }
    let eocd = found.ok_or(Error::NotZip)?;
    let mut c = Cursor::at(d, eocd + 4);
    let disk = c.u16()?;
    let cd_disk = c.u16()?;
    let n_disk = c.u16()?;
    let n_total = c.u16()?;
    let cd_size32 = c.u32()?;
    let cd_off32 = c.u32()?;
    let clen = c.u16()? as usize;

    let mut count = n_total as u64;
    let mut cd_size = cd_size32 as u64;
    let mut cd_off = cd_off32 as u64;
    let mut zip64 = false;
    // The directory ends where the ZIP64 record or the end record starts.
    let mut dir_end = eocd;

    let locator = eocd.checked_sub(LOCATOR_LEN).filter(|&p| sig_at(d, p) == Some(ZIP64_LOCATOR_SIG));
    if let Some(loc) = locator {
        let mut c = Cursor::at(d, loc + 4);
        let z_disk = c.u32()?;
        let z_off = c.u64()?;
        let disks = c.u32()?;
        if z_disk != 0 || disks > 1 {
            return Err(Error::Unsupported("an archive split across several files".into()));
        }
        // The record is where the locator says, or (with prepended data)
        // right before the locator.
        let at_off = usize::try_from(z_off).ok().filter(|&p| sig_at(d, p) == Some(ZIP64_EOCD_SIG));
        let before = loc.checked_sub(ZIP64_EOCD_LEN).filter(|&p| sig_at(d, p) == Some(ZIP64_EOCD_SIG));
        let rec = at_off.or(before).ok_or(Error::Malformed("the ZIP64 end record is missing"))?;
        let mut c = Cursor::at(d, rec + 4);
        let _size = c.u64()?;
        let _made = c.u16()?;
        let _need = c.u16()?;
        let disk = c.u32()?;
        let cd_disk = c.u32()?;
        let n_disk = c.u64()?;
        count = c.u64()?;
        cd_size = c.u64()?;
        cd_off = c.u64()?;
        if disk != 0 || cd_disk != 0 || n_disk != count {
            return Err(Error::Unsupported("an archive split across several files".into()));
        }
        zip64 = true;
        dir_end = rec;
    } else if disk != 0 || cd_disk != 0 || n_disk != n_total {
        return Err(Error::Unsupported("an archive split across several files".into()));
    }

    let size = to_usize(cd_size)?;
    let start_claimed = to_usize(cd_off)?;
    let at_claim =
        start_claimed.checked_add(size).is_some_and(|e| e <= dir_end) && (size == 0 || sig_at(d, start_claimed) == Some(CENTRAL_SIG));
    let (start, shift) = if at_claim {
        (start_claimed, 0)
    } else {
        // Data may have been put in front of the archive: the directory then
        // sits right before its end record.
        let actual = dir_end
            .checked_sub(size)
            .ok_or(Error::Malformed("the central directory is larger than the archive"))?;
        if actual < start_claimed || (size > 0 && sig_at(d, actual) != Some(CENTRAL_SIG)) {
            return Err(Error::Malformed("the central directory is not where the archive says"));
        }
        (actual, actual - start_claimed)
    };
    Ok(Directory {
        start,
        size,
        count,
        zip64,
        shift,
        comment_start: eocd + EOCD_LEN,
        comment_len: clen,
    })
}

/// Parses the central header at `cd[p..]` and cross-checks its local header.
/// Returns the entry and the header's length.
fn parse_central(cd: &[u8], p: usize, data: &[u8], dir: &Directory) -> Result<(Entry, usize), Error> {
    let mut c = Cursor::at(cd, p + 4);
    let made_by = c.u16()?;
    let _need = c.u16()?;
    let flags = c.u16()?;
    let method = Method::from_code(c.u16()?);
    let time = c.u16()?;
    let date = c.u16()?;
    let crc32 = c.u32()?;
    let csize32 = c.u32()?;
    let usize32 = c.u32()?;
    let n = c.u16()? as usize;
    let m = c.u16()? as usize;
    let k = c.u16()? as usize;
    let disk_start = c.u16()?;
    let _internal = c.u16()?;
    let external = c.u32()?;
    let offset32 = c.u32()?;
    let raw_name = c.bytes(n)?;
    let extra = c.bytes(m)?;
    let comment = c.bytes(k)?;

    let mut size = usize32 as u64;
    let mut compressed_size = csize32 as u64;
    let mut offset = offset32 as u64;
    let mut disk = disk_start as u32;
    let mut unicode_name: Option<String> = None;
    for (id, body) in extra_fields(extra) {
        match id {
            EXTRA_ZIP64 => {
                let mut z = Cursor::at(body, 0);
                let bad = Error::Malformed("a ZIP64 field is too short");
                if usize32 == u32::MAX {
                    size = z.u64().map_err(|_| bad.clone())?;
                }
                if csize32 == u32::MAX {
                    compressed_size = z.u64().map_err(|_| bad.clone())?;
                }
                if offset32 == u32::MAX {
                    offset = z.u64().map_err(|_| bad.clone())?;
                }
                if disk_start == u16::MAX {
                    disk = z.u32().map_err(|_| bad)?;
                }
            }
            EXTRA_UNICODE_PATH => {
                let mut z = Cursor::at(body, 0);
                if let (Ok(1), Ok(crc)) = (z.u8(), z.u32()) {
                    if crc == tools_flate::crc32(raw_name) {
                        if let Ok(s) = std::str::from_utf8(body.get(5..).unwrap_or(&[])) {
                            unicode_name = Some(s.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if disk != 0 {
        return Err(Error::Unsupported("an archive split across several files".into()));
    }

    let utf8 = flags & (1 << 11) != 0;
    let name = if utf8 {
        String::from_utf8_lossy(raw_name).into_owned()
    } else if let Some(u) = unicode_name {
        u
    } else {
        decode_name(raw_name)
    };
    let comment = if utf8 {
        String::from_utf8_lossy(comment).into_owned()
    } else {
        decode_name(comment)
    };
    let encrypted = flags & 1 != 0;
    let is_dir = raw_name.last().is_some_and(|&b| b == b'/' || b == b'\\');
    let host = made_by >> 8;
    let unix_mode = if (host == 3 || host == 19) && external >> 16 != 0 {
        Some(external >> 16)
    } else {
        None
    };

    // Plausibility of sizes before anything is decompressed.
    if !encrypted {
        match method {
            Method::Stored if size != compressed_size => {
                return Err(Error::Malformed("a stored file's two sizes differ"));
            }
            Method::Deflate if size > compressed_size.saturating_mul(MAX_DEFLATE_RATIO).saturating_add(64) => {
                return Err(Error::Malformed("a file's recorded size is impossible for its compressed size"));
            }
            _ => {}
        }
    }

    // Local header.
    let header_offset = to_usize(offset)?.checked_add(dir.shift).ok_or(MALFORMED_HEADER)?;
    if header_offset >= dir.start {
        return Err(Error::Malformed("a file's header points into the central directory"));
    }
    let mut l = Cursor::at(data, header_offset);
    if l.u32()? != LOCAL_SIG {
        return Err(Error::Malformed("a file's local header is missing"));
    }
    let mut l = Cursor::at(data, header_offset + 8);
    let local_method = l.u16()?;
    let mut l = Cursor::at(data, header_offset + 26);
    let ln = l.u16()? as usize;
    let lm = l.u16()? as usize;
    let local_name = l.bytes(ln)?;
    if local_name != raw_name {
        return Err(Error::Malformed("a file's name differs between its two headers"));
    }
    if local_method != method.code() {
        return Err(Error::Malformed("a file's method differs between its two headers"));
    }
    let data_start = header_offset.checked_add(LOCAL_LEN + ln + lm).ok_or(MALFORMED_HEADER)?;

    let entry = Entry {
        name,
        raw_name: raw_name.to_vec(),
        size,
        compressed_size,
        method,
        crc32,
        is_dir,
        encrypted,
        modified: DateTime::from_dos(date, time),
        unix_mode,
        comment,
        header_offset,
        data_start,
    };
    Ok((entry, CENTRAL_LEN + n + m + k))
}

/// Iterates `(id, body)` over an extra-field block, stopping at a truncated
/// field (some writers pad the block).
fn extra_fields(mut extra: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let mut c = Cursor::at(extra, 0);
        let id = c.u16().ok()?;
        let len = c.u16().ok()? as usize;
        let body = c.bytes(len).ok()?;
        extra = extra.get(4 + len..).unwrap_or(&[]);
        Some((id, body))
    })
}

/// Decodes a name without the UTF-8 flag: ASCII as is, valid UTF-8 as UTF-8,
/// anything else as CP437.
fn decode_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => cp437::decode(raw),
    }
}
