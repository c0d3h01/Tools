//! Chunk reading and writing, and the lossless metadata stripper.

use crate::{Error, SIGNATURE};

/// One chunk as it sits in the file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Chunk<'a> {
    /// The four-letter type.
    pub ty: [u8; 4],
    /// The chunk's data (cut short in lenient mode if the file is truncated).
    pub data: &'a [u8],
    /// The whole chunk: length, type, data and CRC.
    pub raw: &'a [u8],
}

impl Chunk<'_> {
    /// Critical chunks have an upper-case first letter.
    pub fn is_critical(&self) -> bool {
        self.ty[0] & 0x20 == 0
    }
}

/// Walks the chunks after the signature.
pub(crate) struct Chunks<'a> {
    buf: &'a [u8],
    pos: usize,
    lenient: bool,
    done: bool,
}

impl<'a> Chunks<'a> {
    /// Checks the signature and starts after it.
    pub fn new(buf: &'a [u8], lenient: bool) -> Result<Chunks<'a>, Error> {
        if buf.len() < 8 || buf[..8] != SIGNATURE {
            return Err(Error::NotPng);
        }
        Ok(Chunks {
            buf,
            pos: 8,
            lenient,
            done: false,
        })
    }

    fn fail(&mut self, e: Error) -> Option<Result<Chunk<'a>, Error>> {
        self.done = true;
        if self.lenient {
            None
        } else {
            Some(Err(e))
        }
    }
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

impl<'a> Iterator for Chunks<'a> {
    type Item = Result<Chunk<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.pos >= self.buf.len() {
            self.done = true;
            return None;
        }
        let start = self.pos;
        let Some(len) = be32(self.buf, start) else {
            return self.fail(Error::Truncated);
        };
        if len > 0x7FFF_FFFF {
            return self.fail(Error::Malformed("a chunk length is out of range"));
        }
        let Some(ty) = self.buf.get(start + 4..start + 8) else {
            return self.fail(Error::Truncated);
        };
        let ty = [ty[0], ty[1], ty[2], ty[3]];
        if !ty.iter().all(|c| c.is_ascii_alphabetic()) {
            return self.fail(Error::Malformed("a chunk has an invalid name"));
        }
        let data_start = start + 8;
        let data_end = data_start.saturating_add(len as usize);
        let end = data_end.saturating_add(4);
        if end > self.buf.len() {
            self.done = true;
            if self.lenient {
                // Hand back what is there; the caller uses it as far as it goes.
                let data = self.buf.get(data_start..data_end.min(self.buf.len())).unwrap_or(&[]);
                return Some(Ok(Chunk {
                    ty,
                    data,
                    raw: &self.buf[start..],
                }));
            }
            return Some(Err(Error::Truncated));
        }
        let data = &self.buf[data_start..data_end];
        if !self.lenient {
            let stored = be32(self.buf, data_end).unwrap_or(0);
            let crc = tools_flate::Crc32::new().update(&ty).update(data).finish();
            if crc != stored {
                return self.fail(Error::BadCrc);
            }
        }
        self.pos = end;
        Some(Ok(Chunk {
            ty,
            data,
            raw: &self.buf[start..end],
        }))
    }
}

/// Appends a chunk with its length and CRC.
pub(crate) fn write_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    // Chunk data handed in by this crate is always far below 2^31 bytes.
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = tools_flate::Crc32::new().update(ty).update(data).finish();
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Options for [`strip_metadata`].
#[derive(Debug, Clone, Copy, Default)]
pub struct StripOptions {
    /// Skip CRC checks and keep whatever chunks are complete in a damaged file.
    pub lenient: bool,
}

/// What [`strip_metadata`] found and removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripFound {
    /// An `eXIf` chunk (camera details, dates, software).
    pub exif: bool,
    /// The EXIF block points to GPS coordinates.
    pub gps: bool,
    /// XMP (an `iTXt` chunk with the keyword `XML:com.adobe.xmp`).
    pub xmp: bool,
    /// Text comments (`tEXt`, `zTXt`, other `iTXt`).
    pub comments: bool,
    /// A last-modified time (`tIME`).
    pub timestamp: bool,
}

/// The result of [`strip_metadata`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stripped {
    /// The PNG without its metadata chunks.
    pub bytes: Vec<u8>,
    /// What was removed.
    pub found: StripFound,
}

/// Removes text, EXIF and timestamp chunks (`tEXt`, `zTXt`, `iTXt`, `eXIf`,
/// `tIME`) from a PNG. Every other chunk, image data included, is copied
/// byte for byte, so the pixels are untouched. Colour chunks (`gAMA`,
/// `cHRM`, `sRGB`, `iCCP`) and transparency stay, because the image would
/// look different without them. Bytes after `IEND` are dropped.
///
/// ```no_run
/// # let png: Vec<u8> = Vec::new();
/// let clean = tools_png::strip_metadata(&png, &tools_png::StripOptions::default())?;
/// if clean.found.gps { /* tell the person their location was removed */ }
/// # Ok::<(), tools_png::Error>(())
/// ```
pub fn strip_metadata(png: &[u8], opts: &StripOptions) -> Result<Stripped, Error> {
    let mut out = Vec::with_capacity(png.len());
    out.extend_from_slice(&SIGNATURE);
    let mut found = StripFound::default();
    let mut seen_header = false;
    let mut seen_end = false;
    for c in Chunks::new(png, opts.lenient)? {
        let c = c?;
        if !seen_header {
            if &c.ty != b"IHDR" {
                return Err(Error::Malformed("the header chunk is not first"));
            }
            seen_header = true;
        }
        let drop = match &c.ty {
            b"eXIf" => {
                found.exif = true;
                found.gps |= crate::meta::exif_has_gps(c.data);
                true
            }
            b"iTXt" => {
                if c.data.starts_with(b"XML:com.adobe.xmp\0") {
                    found.xmp = true;
                } else {
                    found.comments = true;
                }
                true
            }
            b"tEXt" | b"zTXt" => {
                found.comments = true;
                true
            }
            b"tIME" => {
                found.timestamp = true;
                true
            }
            _ => false,
        };
        if !drop {
            out.extend_from_slice(c.raw);
        }
        if &c.ty == b"IEND" {
            seen_end = true;
            break;
        }
    }
    if !seen_header {
        return Err(Error::Malformed("the header chunk is missing"));
    }
    if !seen_end && !opts.lenient {
        return Err(Error::Truncated);
    }
    Ok(Stripped { bytes: out, found })
}
