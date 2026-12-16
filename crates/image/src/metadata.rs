//! Lossless metadata removal for JPEG, PNG and WebP.
//!
//! The pixel data is copied byte for byte; only the containers' metadata
//! blocks are dropped, so there is no generation loss. Every read is bounds
//! checked: truncated or hostile input never panics. Where the input is
//! malformed, the result is what the site's TypeScript engine produces for
//! the same bytes (a short read counts as zero, a block that runs past the
//! end is cut at the end, and bytes after the last whole block are dropped).

use std::fmt;

/// What a scan found in an image's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataScan {
    /// EXIF block present (camera, dates, software).
    pub exif: bool,
    /// GPS coordinates inside the EXIF block.
    pub gps: bool,
    /// XMP packet present.
    pub xmp: bool,
    /// IPTC / Photoshop resource block.
    pub iptc: bool,
    /// Text comments (JPEG COM, PNG tEXt/zTXt/iTXt).
    pub comments: bool,
    /// EXIF orientation, 1 when absent. Only JPEG sets it.
    pub orientation: u16,
}

impl Default for MetadataScan {
    /// Nothing found, orientation 1.
    fn default() -> Self {
        MetadataScan {
            exif: false,
            gps: false,
            xmp: false,
            iptc: false,
            comments: false,
            orientation: 1,
        }
    }
}

/// A stripped image and what was found in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripResult {
    /// The image with its metadata blocks removed.
    pub bytes: Vec<u8>,
    /// What the removed blocks held.
    pub found: MetadataScan,
}

/// What [`read_exif`] reads from a TIFF-structured EXIF payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExifInfo {
    /// Tag 0x0112 from IFD0 (the last one wins), 1 when absent.
    pub orientation: u16,
    /// IFD0 holds a non-zero GPS IFD pointer (tag 0x8825).
    pub gps: bool,
}

/// Why a file could not be stripped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripError {
    /// [`strip_jpeg`] was given bytes that do not start with a JPEG SOI marker.
    NotJpeg,
    /// [`strip`] or [`scan`] was given something other than JPEG, PNG or WebP.
    Unsupported,
}

impl fmt::Display for StripError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StripError::NotJpeg => f.write_str("not a JPEG"),
            StripError::Unsupported => f.write_str("not a JPEG, PNG or WebP image"),
        }
    }
}

impl std::error::Error for StripError {}

/// `b[start..end]`, clamped to the slice like `Uint8Array.subarray`: an end
/// before the start gives an empty slice, and both ends stop at the length.
fn sub(b: &[u8], start: usize, end: usize) -> &[u8] {
    let s = start.min(b.len());
    let e = end.min(b.len()).max(s);
    &b[s..e]
}

/// Reads orientation and the GPS pointer from a TIFF-structured EXIF payload
/// (the bytes after `Exif\0\0`). Byte order comes from the first byte: `I`
/// means little-endian, anything else big-endian.
pub fn read_exif(t: &[u8]) -> ExifInfo {
    let mut out = ExifInfo {
        orientation: 1,
        gps: false,
    };
    if t.len() < 8 {
        return out;
    }
    let le = t[0] == 0x49;
    let at = |o: usize| t.get(o).copied().unwrap_or(0);
    let u16_at = |o: usize| {
        let bytes = [at(o), at(o.saturating_add(1))];
        if le {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let u32_at = |o: usize| {
        let bytes = [at(o), at(o.saturating_add(1)), at(o.saturating_add(2)), at(o.saturating_add(3))];
        if le {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    let len = t.len() as u64;
    let ifd = u64::from(u32_at(4));
    if ifd + 2 > len {
        return out;
    }
    // ifd + 2 <= len, so it fits in usize.
    let ifd = ifd as usize;
    let count = u16_at(ifd);
    for k in 0..usize::from(count) {
        let e = ifd + 2 + k * 12;
        if e as u64 + 12 > len {
            break;
        }
        let tag = u16_at(e);
        if tag == 0x0112 {
            out.orientation = u16_at(e + 8);
        }
        if tag == 0x8825 && u32_at(e + 8) > 0 {
            out.gps = true;
        }
    }
    out
}

/// A minimal APP1 EXIF segment (marker included, 36 bytes) that carries only
/// the orientation tag. Only the low byte of `orientation` is written.
pub fn orientation_segment(orientation: u16) -> Vec<u8> {
    let mut out = vec![0xff, 0xe1, 0x00, 0x22];
    out.extend_from_slice(b"Exif\0\0");
    // Little-endian TIFF header, IFD0 at 8 with one entry, no next IFD.
    out.extend_from_slice(&[0x49, 0x49, 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00]);
    out.extend_from_slice(&[
        0x12,
        0x01,
        0x03,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        (orientation & 0xff) as u8,
        0x00,
        0x00,
        0x00,
    ]);
    out.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    out
}

/// Drops APP1 (EXIF/XMP), APP13 (IPTC), COM and unknown APPn segments. Keeps
/// APP0 (JFIF), APP2 ICC profiles (colour would shift without them) and
/// APP14 Adobe (needed to decode CMYK/YCCK correctly). Everything from the
/// start of scan on is copied untouched. A rotated photo (orientation 2 to 8)
/// gets a tiny orientation-only EXIF right after SOI so it still displays the
/// right way up.
///
/// Fill bytes (`FF FF`) are dropped. Scanning stops at a byte that is not a
/// marker or when fewer than 4 bytes remain; what follows is dropped. A
/// segment whose length runs past the end is cut at the end.
pub fn strip_jpeg(b: &[u8]) -> Result<StripResult, StripError> {
    if b.len() < 2 || b[0] != 0xff || b[1] != 0xd8 {
        return Err(StripError::NotJpeg);
    }
    let mut found = MetadataScan::default();
    let mut keep: Vec<&[u8]> = vec![&b[..2]];
    let mut i = 2usize;
    while i.saturating_add(4) <= b.len() {
        if b[i] != 0xff {
            break;
        }
        let marker = b[i + 1];
        if marker == 0xff {
            i += 1;
            continue;
        }
        // Start of scan: the rest is entropy-coded data, copied untouched.
        if marker == 0xda {
            keep.push(&b[i..]);
            break;
        }
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        let end = i.saturating_add(2).saturating_add(len);
        let seg = sub(b, i, end);
        let is_app = (0xe0..=0xef).contains(&marker);
        let mut drop = false;
        if marker == 0xe1 {
            drop = true;
            if sub(b, i + 4, i + 8) == b"Exif" {
                found.exif = true;
                let info = read_exif(sub(b, i + 10, end));
                found.gps |= info.gps;
                found.orientation = info.orientation;
            } else if sub(b, i + 4, i + 32).starts_with(b"http://ns.adobe.com/") {
                found.xmp = true;
            }
        } else if marker == 0xed {
            drop = true;
            found.iptc = true;
        } else if marker == 0xfe {
            drop = true;
            found.comments = true;
        } else if is_app && marker != 0xe0 && marker != 0xe2 && marker != 0xee {
            drop = true;
        }
        if !drop {
            keep.push(seg);
        }
        i = end;
    }
    let rotated = (found.orientation > 1 && found.orientation <= 8).then(|| orientation_segment(found.orientation));
    let total = keep.iter().map(|p| p.len()).sum::<usize>() + rotated.as_ref().map_or(0, Vec::len);
    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(keep[0]);
    if let Some(seg) = &rotated {
        bytes.extend_from_slice(seg);
    }
    for part in &keep[1..] {
        bytes.extend_from_slice(part);
    }
    Ok(StripResult { bytes, found })
}

/// PNG chunks that [`strip_png`] removes.
const PNG_DROP: [&[u8; 4]; 5] = [b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"tIME"];

fn png_drops(ty: &[u8]) -> bool {
    PNG_DROP.iter().any(|d| ty == &d[..])
}

/// Drops PNG text (tEXt, zTXt, iTXt), EXIF (eXIf) and timestamp (tIME)
/// chunks; colour, transparency and image chunks stay, copied untouched with
/// their CRCs. An iTXt chunk keyed `XML:com.adobe.xmp` counts as XMP, other
/// text chunks as comments. The PNG eXIf chunk sets `exif` and `gps` but not
/// `orientation`.
///
/// The 8-byte signature is copied without being checked. Scanning stops after
/// IEND or when fewer than 12 bytes remain; what follows is dropped. A chunk
/// whose length runs past the end is cut at the end.
pub fn strip_png(b: &[u8]) -> StripResult {
    let mut found = MetadataScan::default();
    let mut keep: Vec<&[u8]> = vec![sub(b, 0, 8)];
    let mut i = 8usize;
    while i.saturating_add(12) <= b.len() {
        let len = usize::try_from(u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])).unwrap_or(usize::MAX);
        let ty = &b[i + 4..i + 8];
        let end = i.saturating_add(12).saturating_add(len);
        if ty == b"eXIf" {
            found.exif = true;
            let info = read_exif(sub(b, i + 8, (i + 8).saturating_add(len)));
            found.gps |= info.gps;
        } else if ty == b"iTXt" && sub(b, i + 8, i + 25) == b"XML:com.adobe.xmp" {
            found.xmp = true;
        } else if png_drops(ty) && ty != b"tIME" {
            found.comments = true;
        }
        if !png_drops(ty) {
            keep.push(sub(b, i, end));
        }
        i = end;
        if ty == b"IEND" {
            break;
        }
    }
    StripResult {
        bytes: keep.concat(),
        found,
    }
}

/// Drops WebP EXIF and XMP chunks, clears the EXIF and XMP flags (0x08 and
/// 0x04) in the VP8X header and rewrites the RIFF size to fit. Every other
/// chunk, padding byte included, is copied untouched.
///
/// The 12-byte RIFF header is copied without being checked (zero-filled if
/// the input is shorter). Scanning stops when fewer than 8 bytes remain;
/// what follows is dropped. A chunk whose length runs past the end is cut at
/// the end.
pub fn strip_webp(b: &[u8]) -> StripResult {
    let mut found = MetadataScan::default();
    let mut bytes = vec![0u8; 12];
    let head = sub(b, 0, 12);
    bytes[..head.len()].copy_from_slice(head);
    // Where the last VP8X chunk starts in `bytes`, and its length.
    let mut vp8x: Option<(usize, usize)> = None;
    let mut i = 12usize;
    while i.saturating_add(8) <= b.len() {
        let ty = &b[i..i + 4];
        let len = usize::try_from(u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]])).unwrap_or(usize::MAX);
        let end = i.saturating_add(8).saturating_add(len).saturating_add(len & 1);
        let chunk = sub(b, i, end);
        if ty == b"EXIF" {
            found.exif = true;
            let payload = sub(chunk, 8, 8usize.saturating_add(len));
            let tiff = if sub(payload, 0, 4) == b"Exif" {
                sub(payload, 6, payload.len())
            } else {
                payload
            };
            found.gps |= read_exif(tiff).gps;
        } else if ty == b"XMP " {
            found.xmp = true;
        } else {
            if ty == b"VP8X" {
                vp8x = Some((bytes.len(), chunk.len()));
            }
            bytes.extend_from_slice(chunk);
        }
        i = end;
    }
    if let Some((at, len)) = vp8x {
        if len > 8 {
            bytes[at + 8] &= !0x0c;
        }
    }
    let size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    StripResult { bytes, found }
}

/// The container kinds this module can strip losslessly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// Starts with `FF D8`.
    Jpeg,
    /// Starts with `89 50 4E 47`.
    Png,
    /// `RIFF` at 0 and `WEBP` at 8.
    Webp,
}

/// Picks the container from its magic bytes, with the same checks and order
/// as the site's image sniffing. Returns `None` for anything else (GIF, BMP,
/// TIFF, AVIF...), which has no lossless path here.
pub fn container(b: &[u8]) -> Option<Container> {
    if b.starts_with(&[0xff, 0xd8]) {
        Some(Container::Jpeg)
    } else if b.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        Some(Container::Png)
    } else if b.starts_with(b"RIFF") && sub(b, 8, 12) == b"WEBP" {
        Some(Container::Webp)
    } else {
        None
    }
}

/// Strips a JPEG, PNG or WebP, picked by [`container`], the way the clean
/// image tool does.
pub fn strip(b: &[u8]) -> Result<StripResult, StripError> {
    match container(b) {
        Some(Container::Jpeg) => strip_jpeg(b),
        Some(Container::Png) => Ok(strip_png(b)),
        Some(Container::Webp) => Ok(strip_webp(b)),
        None => Err(StripError::Unsupported),
    }
}

/// Reports what [`strip`] would remove, without keeping the stripped bytes.
pub fn scan(b: &[u8]) -> Result<MetadataScan, StripError> {
    strip(b).map(|r| r.found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /* ------------------------------------------------------- fixtures */

    /// TIFF block with orientation and an optional GPS IFD pointer.
    fn tiff(orientation: u16, gps: bool, le: bool) -> Vec<u8> {
        let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut out = if le { b"II".to_vec() } else { b"MM".to_vec() };
        out.extend(w16(0x2a));
        out.extend(w32(8));
        out.extend(w16(if gps { 2 } else { 1 }));
        // Orientation: SHORT, count 1, value left-justified in the 4-byte field.
        out.extend(w16(0x0112));
        out.extend(w16(3));
        out.extend(w32(1));
        out.extend(w16(orientation));
        out.extend([0, 0]);
        if gps {
            out.extend(w16(0x8825));
            out.extend(w16(4));
            out.extend(w32(1));
            out.extend(w32(0x40));
        }
        out.extend([0, 0, 0, 0]);
        out
    }

    fn seg(marker: u8, payload: &[u8]) -> Vec<u8> {
        let len = payload.len() + 2;
        let mut out = vec![0xff, marker, (len >> 8) as u8, len as u8];
        out.extend_from_slice(payload);
        out
    }

    fn cat(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    fn has(b: &[u8], needle: &[u8]) -> bool {
        b.windows(needle.len()).any(|w| w == needle)
    }

    fn find(b: &[u8], needle: &[u8]) -> Option<usize> {
        b.windows(needle.len()).position(|w| w == needle)
    }

    struct Jpeg {
        bytes: Vec<u8>,
        /// The bytes a clean copy must keep, in order (SOI first).
        kept: Vec<u8>,
    }

    fn jpeg(orientation: u16, gps: bool, le: bool) -> Jpeg {
        let jfif = seg(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        let exif = seg(0xe1, &cat(&[b"Exif\0\0", &tiff(orientation, gps, le)]));
        let xmp = seg(0xe1, b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>");
        let icc = seg(0xe2, b"ICC_PROFILE\0\x01\x01\x09\x09");
        let iptc = seg(0xed, b"Photoshop 3.0\0");
        let com = seg(0xfe, b"shot on a phone");
        let sof = seg(0xc0, &[8, 0, 2, 0, 3, 1, 1, 0x11, 0]);
        let scan = cat(&[&seg(0xda, &[1, 1, 0, 0, 0x3f, 0]), &[0x12, 0x34, 0xff, 0x00, 0x56, 0xff, 0xd9]]);
        Jpeg {
            bytes: cat(&[&[0xff, 0xd8], &jfif, &exif, &xmp, &icc, &iptc, &com, &sof, &scan]),
            kept: cat(&[&[0xff, 0xd8], &jfif, &icc, &sof, &scan]),
        }
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &byte in data {
            c ^= u32::from(byte);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    fn chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(ty);
        out.extend_from_slice(data);
        out.extend(crc32(&cat(&[ty, data])).to_be_bytes());
        out
    }

    const SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

    /// IHDR, IDAT and IEND of a 1x1 grey PNG; IDAT is a zlib stream with one stored block.
    fn png_image_chunks() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let ihdr = chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]);
        let raw = [0u8, 0x80];
        let mut z = vec![0x78, 0x01, 0x01, 0x02, 0x00, 0xfd, 0xff];
        z.extend_from_slice(&raw);
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &x| {
            let a = (a + u32::from(x)) % 65521;
            (a, (b + a) % 65521)
        });
        z.extend(((b << 16) | a).to_be_bytes());
        (ihdr, chunk(b"IDAT", &z), chunk(b"IEND", &[]))
    }

    /// Walks PNG chunks, checks every CRC and returns the chunk types.
    fn png_chunks_valid(b: &[u8]) -> Vec<[u8; 4]> {
        assert_eq!(&b[..8], &SIG);
        let mut types = Vec::new();
        let mut i = 8;
        while i < b.len() {
            let len = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
            let body = &b[i + 4..i + 8 + len];
            let crc = u32::from_be_bytes(b[i + 8 + len..i + 12 + len].try_into().unwrap());
            assert_eq!(crc32(body), crc, "bad CRC");
            types.push(body[..4].try_into().unwrap());
            i += 12 + len;
        }
        types
    }

    fn riff_chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = ty.to_vec();
        out.extend((data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        if data.len() & 1 == 1 {
            out.push(0);
        }
        out
    }

    fn riff(chunks: &[&[u8]]) -> Vec<u8> {
        let body = cat(&[b"WEBP", &chunks.concat()]);
        cat(&[b"RIFF", &(body.len() as u32).to_le_bytes(), &body])
    }

    /// A small deterministic generator for hostile-input tests.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u8 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as u8
        }
        fn bytes(&mut self, n: usize) -> Vec<u8> {
            (0..n).map(|_| self.next()).collect()
        }
    }

    /* ----------------------------------------------------- read_exif */

    #[test]
    fn read_exif_reads_orientation_and_spots_gps() {
        assert_eq!(read_exif(&tiff(6, true, true)), ExifInfo { orientation: 6, gps: true });
        assert_eq!(
            read_exif(&tiff(1, false, true)),
            ExifInfo {
                orientation: 1,
                gps: false
            }
        );
    }

    #[test]
    fn read_exif_big_endian() {
        assert_eq!(read_exif(&tiff(8, true, false)), ExifInfo { orientation: 8, gps: true });
        assert_eq!(
            read_exif(&tiff(3, false, false)),
            ExifInfo {
                orientation: 3,
                gps: false
            }
        );
    }

    #[test]
    fn read_exif_zero_gps_pointer_is_no_gps() {
        let mut t = tiff(1, true, true);
        // Value field of the second entry.
        let at = 8 + 2 + 12 + 8;
        t[at..at + 4].copy_from_slice(&[0, 0, 0, 0]);
        assert_eq!(
            read_exif(&t),
            ExifInfo {
                orientation: 1,
                gps: false
            }
        );
    }

    #[test]
    fn read_exif_bad_input_gives_defaults() {
        let none = ExifInfo {
            orientation: 1,
            gps: false,
        };
        assert_eq!(read_exif(&[]), none);
        assert_eq!(read_exif(b"II*\0\x08\0\0"), none);
        // IFD offset past the end, including ones near u32::MAX.
        assert_eq!(read_exif(b"II*\0\x40\0\0\0\0\0"), none);
        assert_eq!(read_exif(b"II*\0\xff\xff\xff\xff\0\0"), none);
        assert_eq!(read_exif(b"MM\0*\xff\xff\xff\xfe\0\0"), none);
        // Count claims many entries but only the first fits.
        let mut t = tiff(5, true, true);
        t[8] = 0xff;
        t[9] = 0xff;
        t.truncate(8 + 2 + 12 + 6);
        assert_eq!(
            read_exif(&t),
            ExifInfo {
                orientation: 5,
                gps: false
            }
        );
        // Every prefix of a valid block is safe.
        let full = tiff(6, true, false);
        for n in 0..=full.len() {
            let _ = read_exif(&full[..n]);
        }
    }

    #[test]
    fn read_exif_last_orientation_wins() {
        let mut t = b"II*\0\x08\0\0\0\x02\0".to_vec();
        t.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 3, 0, 0, 0]);
        t.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(read_exif(&t).orientation, 7);
    }

    #[test]
    fn orientation_segment_round_trips() {
        for o in 1..=8 {
            let s = orientation_segment(o);
            assert_eq!(s.len(), 36);
            assert_eq!(&s[..4], &[0xff, 0xe1, 0, 34]);
            assert_eq!(&s[4..10], b"Exif\0\0");
            assert_eq!(
                read_exif(&s[10..]),
                ExifInfo {
                    orientation: o,
                    gps: false
                }
            );
        }
        // Only the low byte is written.
        assert_eq!(read_exif(&orientation_segment(0x0106)[10..]).orientation, 6);
    }

    /* ---------------------------------------------------- strip_jpeg */

    #[test]
    fn jpeg_drops_exif_xmp_iptc_comments_and_keeps_icc_and_image_data() {
        let src = jpeg(1, true, true);
        let StripResult { bytes, found } = strip_jpeg(&src.bytes).unwrap();
        assert_eq!(
            found,
            MetadataScan {
                exif: true,
                gps: true,
                xmp: true,
                iptc: true,
                comments: true,
                orientation: 1
            }
        );
        assert!(!has(&bytes, b"Exif"));
        assert!(!has(&bytes, b"adobe.com"));
        assert!(!has(&bytes, b"Photoshop"));
        assert!(!has(&bytes, b"shot on a phone"));
        assert!(has(&bytes, b"ICC_PROFILE"));
        assert!(has(&bytes, b"JFIF"));
        assert_eq!(&bytes[bytes.len() - 7..], &[0x12, 0x34, 0xff, 0x00, 0x56, 0xff, 0xd9]);
        // Every non-metadata byte is kept, in order, and nothing else.
        assert_eq!(bytes, src.kept);
    }

    #[test]
    fn jpeg_rotated_photo_keeps_orientation_only_exif() {
        for le in [true, false] {
            let src = jpeg(6, true, le);
            let StripResult { bytes, found } = strip_jpeg(&src.bytes).unwrap();
            assert_eq!(found.orientation, 6);
            assert!(found.gps);
            let at = find(&bytes, b"Exif").unwrap();
            assert_eq!(at, 6, "inserted right after SOI");
            assert_eq!(
                read_exif(&bytes[at + 6..]),
                ExifInfo {
                    orientation: 6,
                    gps: false
                }
            );
            assert_eq!(bytes, cat(&[&src.kept[..2], &orientation_segment(6), &src.kept[2..]]));
        }
    }

    #[test]
    fn jpeg_out_of_range_orientation_is_reported_but_not_written() {
        let src = jpeg(9, false, true);
        let StripResult { bytes, found } = strip_jpeg(&src.bytes).unwrap();
        assert_eq!(found.orientation, 9);
        assert!(!found.gps);
        assert_eq!(bytes, src.kept);
    }

    #[test]
    fn jpeg_without_metadata_is_unchanged() {
        let clean = jpeg(1, false, true).kept;
        assert_eq!(
            strip_jpeg(&clean).unwrap(),
            StripResult {
                bytes: clean.clone(),
                found: MetadataScan::default()
            }
        );
    }

    #[test]
    fn jpeg_rejects_non_jpeg_bytes() {
        assert_eq!(strip_jpeg(&[1, 2, 3]), Err(StripError::NotJpeg));
        assert_eq!(strip_jpeg(&[]), Err(StripError::NotJpeg));
        assert_eq!(strip_jpeg(&[0xff]), Err(StripError::NotJpeg));
        assert_eq!(StripError::NotJpeg.to_string(), "not a JPEG");
    }

    #[test]
    fn jpeg_keeps_adobe_and_drops_other_app_segments_and_fill_bytes() {
        let adobe = seg(0xee, b"Adobe\0\x64\0\0\0\0\x01");
        let app3 = seg(0xe3, b"META");
        let app1_other = seg(0xe1, b"something else");
        let sof = seg(0xc0, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
        let scan = cat(&[&seg(0xda, &[1, 1, 0, 0, 0x3f, 0]), &[0xaa, 0xff, 0xd9]]);
        let src = cat(&[&[0xff, 0xd8], &adobe, &[0xff, 0xff], &app3, &app1_other, &sof, &scan]);
        let StripResult { bytes, found } = strip_jpeg(&src).unwrap();
        assert_eq!(found, MetadataScan::default());
        assert_eq!(bytes, cat(&[&[0xff, 0xd8], &adobe, &sof, &scan]));
    }

    #[test]
    fn jpeg_last_exif_orientation_wins() {
        let a = seg(0xe1, &cat(&[b"Exif\0\0", &tiff(6, false, true)]));
        let b = seg(0xe1, &cat(&[b"Exif\0\0", &tiff(1, false, true)]));
        let src = cat(&[&[0xff, 0xd8], &a, &b, &seg(0xda, &[0]), &[0xff, 0xd9]]);
        let r = strip_jpeg(&src).unwrap();
        assert_eq!(r.found.orientation, 1);
        assert!(!has(&r.bytes, b"Exif"));
    }

    #[test]
    fn jpeg_tiny_segment_lengths_end_the_scan() {
        // Lengths 0 and 1 (invalid) land inside the length field, which is not
        // a marker, so the scan stops there, as the site does.
        let tail = [0xff, 0xda, 0x00, 0x02, 0x77];
        let r = strip_jpeg(&cat(&[&[0xff, 0xd8, 0xff, 0xc4, 0x00, 0x00], &tail])).unwrap();
        assert_eq!(r.bytes, [0xff, 0xd8, 0xff, 0xc4]);
        let r = strip_jpeg(&cat(&[&[0xff, 0xd8, 0xff, 0xc4, 0x00, 0x01], &tail])).unwrap();
        assert_eq!(r.bytes, [0xff, 0xd8, 0xff, 0xc4, 0x00]);
    }

    #[test]
    fn jpeg_truncated_and_hostile_input_never_panics() {
        let src = jpeg(6, true, false).bytes;
        for n in 2..=src.len() {
            let r = strip_jpeg(&src[..n]).unwrap();
            assert_eq!(&r.bytes[..2], &[0xff, 0xd8]);
            assert!(r.bytes.len() <= n + 36);
        }
        // An EXIF segment whose length runs past the end.
        let cut = cat(&[&[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff], b"Exif\0\0", &tiff(3, true, true)]);
        let r = strip_jpeg(&cut).unwrap();
        assert_eq!(
            r.found,
            MetadataScan {
                exif: true,
                gps: true,
                orientation: 3,
                ..MetadataScan::default()
            }
        );
        assert_eq!(r.bytes, cat(&[&[0xff, 0xd8], &orientation_segment(3)]));
        // Bytes that are not markers end the scan and are dropped, as the site does.
        let r = strip_jpeg(&[0xff, 0xd8, 0x00, 0x01, 0x02, 0x03]).unwrap();
        assert_eq!(r.bytes, [0xff, 0xd8]);
        let mut rng = Lcg(1);
        for n in 0..2000 {
            let mut b = vec![0xff, 0xd8];
            for _ in 0..(n % 7) {
                let m = 0xc0 + rng.next() % 0x40;
                b.extend([0xff, m]);
                let k = usize::from(rng.next()) % 40;
                b.extend(rng.bytes(k));
            }
            let _ = strip_jpeg(&b);
        }
    }

    /* ----------------------------------------------------- strip_png */

    #[test]
    fn png_removes_text_exif_and_time_and_keeps_image_chunks() {
        let (ihdr, idat, iend) = png_image_chunks();
        let gama = chunk(b"gAMA", &[0, 0, 0xb1, 0x8f]);
        let iccp = chunk(b"iCCP", b"icc\0\0xyz");
        let text = chunk(b"tEXt", b"Author\0Harsh");
        let ztxt = chunk(b"zTXt", b"Comment\0\0xx");
        let itxt = chunk(b"iTXt", b"Title\0\0\0\0\0hello");
        let xmp = chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0<x:xmpmeta/>");
        let exif = chunk(b"eXIf", &tiff(6, true, false));
        let time = chunk(b"tIME", &[0x07, 0xea, 12, 16, 10, 0, 0]);
        let trns = chunk(b"tRNS", &[0, 1]);
        let src = cat(&[
            &SIG, &ihdr, &gama, &iccp, &text, &ztxt, &itxt, &xmp, &exif, &time, &trns, &idat, &iend,
        ]);
        let StripResult { bytes, found } = strip_png(&src);
        // PNG eXIf sets exif and gps, never orientation, as the site does.
        assert_eq!(
            found,
            MetadataScan {
                exif: true,
                gps: true,
                xmp: true,
                iptc: false,
                comments: true,
                orientation: 1
            }
        );
        assert_eq!(bytes, cat(&[&SIG, &ihdr, &gama, &iccp, &trns, &idat, &iend]));
        assert_eq!(
            png_chunks_valid(&bytes),
            [*b"IHDR", *b"gAMA", *b"iCCP", *b"tRNS", *b"IDAT", *b"IEND"]
        );
        assert!(!has(&bytes, b"Author"));
    }

    #[test]
    fn png_flags_each_kind_on_its_own() {
        let (ihdr, idat, iend) = png_image_chunks();
        let only = |c: &[u8]| strip_png(&cat(&[&SIG, &ihdr, c, &idat, &iend])).found;
        let none = MetadataScan::default();
        assert_eq!(only(&chunk(b"tIME", &[0; 7])), none);
        assert_eq!(only(&chunk(b"tEXt", b"a\0b")), MetadataScan { comments: true, ..none });
        assert_eq!(only(&chunk(b"zTXt", b"a\0\0b")), MetadataScan { comments: true, ..none });
        assert_eq!(only(&chunk(b"iTXt", b"XML:com.adobe.xmp\0")), MetadataScan { xmp: true, ..none });
        assert_eq!(only(&chunk(b"eXIf", &tiff(1, false, true))), MetadataScan { exif: true, ..none });
        assert_eq!(
            only(&chunk(b"eXIf", &tiff(1, true, true))),
            MetadataScan {
                exif: true,
                gps: true,
                ..none
            }
        );
    }

    #[test]
    fn png_without_metadata_is_unchanged() {
        let (ihdr, idat, iend) = png_image_chunks();
        let src = cat(&[&SIG, &ihdr, &idat, &iend]);
        assert_eq!(
            strip_png(&src),
            StripResult {
                bytes: src.clone(),
                found: MetadataScan::default()
            }
        );
    }

    #[test]
    fn png_drops_bytes_after_iend() {
        let (ihdr, idat, iend) = png_image_chunks();
        let src = cat(&[&SIG, &ihdr, &idat, &iend, b"trailing junk bytes"]);
        assert_eq!(strip_png(&src).bytes, cat(&[&SIG, &ihdr, &idat, &iend]));
    }

    #[test]
    fn png_truncated_and_hostile_input_never_panics() {
        let (ihdr, idat, iend) = png_image_chunks();
        let src = cat(&[
            &SIG,
            &ihdr,
            &chunk(b"eXIf", &tiff(6, true, true)),
            &chunk(b"tEXt", b"k\0v"),
            &idat,
            &iend,
        ]);
        for n in 0..=src.len() {
            let r = strip_png(&src[..n]);
            assert!(r.bytes.len() <= n);
        }
        // A chunk length near u32::MAX is cut at the end of the input.
        let huge = cat(&[&SIG, &ihdr, &[0xff, 0xff, 0xff, 0xff], b"IDAT", &[1, 2, 3, 4, 5, 6, 7, 8]]);
        assert_eq!(strip_png(&huge).bytes, huge);
        let huge_exif = cat(&[&SIG, &[0xff, 0xff, 0xff, 0xf0], b"eXIf", &tiff(1, true, true)]);
        let r = strip_png(&huge_exif);
        assert_eq!(r.bytes, SIG);
        assert!(r.found.exif && r.found.gps);
        let mut rng = Lcg(2);
        for n in 0..2000 {
            let mut b = SIG.to_vec();
            b.extend(rng.bytes(n % 64));
            let _ = strip_png(&b);
        }
    }

    /* ---------------------------------------------------- strip_webp */

    #[test]
    fn webp_drops_exif_and_xmp_clears_flags_and_fixes_riff_size() {
        let vp8x = riff_chunk(b"VP8X", &[0x0c, 0, 0, 0, 9, 0, 0, 9, 0, 0]);
        let vp8 = riff_chunk(b"VP8 ", &[1, 2, 3, 4]);
        let src = riff(&[
            &vp8x,
            &vp8,
            &riff_chunk(b"EXIF", &tiff(1, true, true)),
            &riff_chunk(b"XMP ", b"<x/>"),
        ]);
        let StripResult { bytes, found } = strip_webp(&src);
        assert_eq!(
            found,
            MetadataScan {
                exif: true,
                gps: true,
                xmp: true,
                ..MetadataScan::default()
            }
        );
        assert!(!has(&bytes, b"EXIF"));
        assert!(!has(&bytes, b"XMP "));
        assert_eq!(bytes[20] & 0x0c, 0);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len() - 8);
        let mut clean_vp8x = vp8x.clone();
        clean_vp8x[8] = 0;
        assert_eq!(bytes, riff(&[&clean_vp8x, &vp8]));
    }

    #[test]
    fn webp_keeps_other_flags_padding_and_chunks() {
        // ICC (0x20), alpha (0x10), EXIF (0x08), XMP (0x04), animation (0x02).
        let vp8x = riff_chunk(b"VP8X", &[0x3e, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let iccp = riff_chunk(b"ICCP", b"icc");
        let alph = riff_chunk(b"ALPH", &[0, 9, 9]);
        let vp8l = riff_chunk(b"VP8L", &[0x2f, 1, 2, 3, 4]);
        let exif = riff_chunk(b"EXIF", &cat(&[b"Exif\0\0", &tiff(6, false, false)]));
        let src = riff(&[&vp8x, &iccp, &exif, &alph, &vp8l]);
        let StripResult { bytes, found } = strip_webp(&src);
        // WebP EXIF sets exif and gps, never orientation, as the site does.
        assert_eq!(
            found,
            MetadataScan {
                exif: true,
                ..MetadataScan::default()
            }
        );
        let mut v = vp8x.clone();
        v[8] = 0x32;
        assert_eq!(bytes, riff(&[&v, &iccp, &alph, &vp8l]));
    }

    #[test]
    fn webp_exif_with_header_finds_gps() {
        let vp8 = riff_chunk(b"VP8 ", &[1, 2]);
        let src = riff(&[&vp8, &riff_chunk(b"EXIF", &cat(&[b"Exif\0\0", &tiff(1, true, false)]))]);
        let r = strip_webp(&src);
        assert!(r.found.exif && r.found.gps);
        assert_eq!(r.bytes, riff(&[&vp8]));
    }

    #[test]
    fn webp_simple_file_is_unchanged() {
        let src = riff(&[&riff_chunk(b"VP8 ", &[1, 2, 3])]);
        assert_eq!(
            strip_webp(&src),
            StripResult {
                bytes: src.clone(),
                found: MetadataScan::default()
            }
        );
    }

    #[test]
    fn webp_truncated_and_hostile_input_never_panics() {
        let vp8x = riff_chunk(b"VP8X", &[0x0c, 0, 0, 0, 9, 0, 0, 9, 0, 0]);
        let src = riff(&[
            &vp8x,
            &riff_chunk(b"EXIF", &tiff(1, true, true)),
            &riff_chunk(b"VP8 ", &[1, 2, 3, 4]),
        ]);
        for n in 0..=src.len() {
            let r = strip_webp(&src[..n]);
            assert!(r.bytes.len() >= 12);
            assert_eq!(u32::from_le_bytes(r.bytes[4..8].try_into().unwrap()) as usize, r.bytes.len() - 8);
        }
        // Shorter than a RIFF header: zero-filled to 12 bytes, as the site does.
        assert_eq!(strip_webp(b"RIF").bytes, cat(&[b"RIF", &[0, 4, 0, 0, 0], &[0; 4]]));
        // A short VP8X chunk is kept without touching a flags byte it lacks.
        let short = cat(&[b"RIFF", &[0; 4], b"WEBP", b"VP8X", &[0xff, 0xff, 0xff, 0x7f]]);
        assert_eq!(&strip_webp(&short).bytes[12..], b"VP8X\xff\xff\xff\x7f");
        // Chunk lengths with the top bit set are read as unsigned and cut at the end.
        let huge = cat(&[b"RIFF", &[0; 4], b"WEBP", b"VP8 ", &[0xf8, 0xff, 0xff, 0xff], &[1, 2, 3]]);
        assert_eq!(&strip_webp(&huge).bytes[12..], &huge[12..]);
        let mut rng = Lcg(3);
        for n in 0..2000 {
            let mut b = cat(&[b"RIFF", &[0; 4], b"WEBP"]);
            b.extend(rng.bytes(n % 64));
            let _ = strip_webp(&b);
        }
    }

    /* ------------------------------------------------- strip and scan */

    #[test]
    fn strip_and_scan_pick_the_container() {
        let j = jpeg(1, true, true);
        assert_eq!(container(&j.bytes), Some(Container::Jpeg));
        assert_eq!(strip(&j.bytes).unwrap().bytes, j.kept);
        assert!(scan(&j.bytes).unwrap().gps);
        let (ihdr, idat, iend) = png_image_chunks();
        let p = cat(&[&SIG, &ihdr, &chunk(b"tEXt", b"a\0b"), &idat, &iend]);
        assert_eq!(container(&p), Some(Container::Png));
        assert!(scan(&p).unwrap().comments);
        let w = riff(&[&riff_chunk(b"VP8 ", &[1]), &riff_chunk(b"XMP ", b"<x/>")]);
        assert_eq!(container(&w), Some(Container::Webp));
        assert!(scan(&w).unwrap().xmp);
        assert_eq!(strip(b"GIF89a"), Err(StripError::Unsupported));
        assert_eq!(scan(b"RIFF\0\0\0\0WAVE"), Err(StripError::Unsupported));
        assert_eq!(scan(&[]), Err(StripError::Unsupported));
    }
}
