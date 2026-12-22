//! Lossless metadata helpers: walk the segments of a JPEG, read EXIF
//! orientation, strip metadata, and set the orientation tag, all without
//! touching the entropy-coded image data.

use crate::error::{invalid, Error};

/// One marker segment before the first scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// The marker code (the byte after `0xFF`), e.g. `0xE1` for APP1.
    pub marker: u8,
    /// Offset of the `0xFF` that starts the marker.
    pub offset: usize,
    /// Total length in bytes, marker included.
    pub len: usize,
}

impl Segment {
    /// The segment's payload (after the marker and the 2-byte length).
    pub fn payload<'a>(&self, data: &'a [u8]) -> &'a [u8] {
        data.get(self.offset + 4..self.offset + self.len).unwrap_or(&[])
    }
}

/// The segments of a JPEG up to its first start-of-scan, and where the scan
/// (which is copied verbatim by the rewriting helpers) begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Segments between SOI and the first SOS, in file order.
    pub segments: Vec<Segment>,
    /// Offset of the first SOS marker, or the end of the data if there is none.
    pub scan_offset: usize,
}

/// Lists the segments before the first scan.
///
/// Fill bytes between segments are skipped. Returns an error when the data
/// is not a JPEG or a segment runs past the end of the file.
pub fn segments(data: &[u8]) -> Result<Layout, Error> {
    if data.get(..2) != Some(&[0xFF, 0xD8]) {
        return Err(Error::NotJpeg);
    }
    let mut segs = Vec::new();
    let mut i = 2usize;
    loop {
        // Find the next 0xFF xx with xx a marker code.
        while data.get(i).is_some_and(|&b| b != 0xFF) {
            i += 1;
        }
        let mut j = i;
        while data.get(j + 1) == Some(&0xFF) {
            j += 1;
        }
        let Some(&marker) = data.get(j + 1) else {
            return Ok(Layout {
                segments: segs,
                scan_offset: data.len(),
            });
        };
        let start = j;
        match marker {
            0xDA => {
                return Ok(Layout {
                    segments: segs,
                    scan_offset: start,
                })
            }
            0xD9 => {
                return Ok(Layout {
                    segments: segs,
                    scan_offset: start,
                })
            }
            0x01 | 0xD0..=0xD8 | 0x00 => {
                i = j + 2;
            }
            _ => {
                let hi = *data.get(start + 2).ok_or(Error::Truncated("a marker segment"))?;
                let lo = *data.get(start + 3).ok_or(Error::Truncated("a marker segment"))?;
                let len = usize::from(hi) << 8 | usize::from(lo);
                if len < 2 {
                    return Err(invalid("a marker segment has an impossible length"));
                }
                if start + 2 + len > data.len() {
                    return Err(Error::Truncated("a marker segment"));
                }
                segs.push(Segment {
                    marker,
                    offset: start,
                    len: len + 2,
                });
                i = start + 2 + len;
            }
        }
    }
}

fn u16_at(t: &[u8], o: usize, le: bool) -> Option<u16> {
    let b = t.get(o..o + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn u32_at(t: &[u8], o: usize, le: bool) -> Option<u32> {
    let b = t.get(o..o + 4)?;
    let a = [b[0], b[1], b[2], b[3]];
    Some(if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
}

/// Byte order and IFD0 location of a TIFF structure.
fn tiff_ifd0(t: &[u8]) -> Option<(bool, usize)> {
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    if u16_at(t, 2, le)? != 42 {
        return None;
    }
    let ifd = u32_at(t, 4, le)? as usize;
    Some((le, ifd))
}

/// Finds the offset of the IFD0 entry with the given tag.
fn find_tag(t: &[u8], tag: u16) -> Option<(bool, usize)> {
    let (le, ifd) = tiff_ifd0(t)?;
    let count = usize::from(u16_at(t, ifd, le)?);
    for k in 0..count {
        let e = ifd + 2 + k * 12;
        if u16_at(t, e, le)? == tag {
            return Some((le, e));
        }
    }
    None
}

/// Reads the orientation tag (0x0112) from IFD0 of an EXIF TIFF structure
/// (the APP1 payload after `Exif\0\0`). Returns a value from 1 to 8, or
/// `None` when the tag is missing or out of range.
pub fn exif_orientation(tiff: &[u8]) -> Option<u16> {
    let (le, e) = find_tag(tiff, 0x0112)?;
    let typ = u16_at(tiff, e + 2, le)?;
    let v = match typ {
        3 => u16_at(tiff, e + 8, le)?,
        4 => u16::try_from(u32_at(tiff, e + 8, le)?).ok()?,
        _ => return None,
    };
    (1..=8).contains(&v).then_some(v)
}

/// True when IFD0 of an EXIF TIFF structure has a non-zero GPS IFD
/// pointer (tag 0x8825).
pub fn exif_has_gps(tiff: &[u8]) -> bool {
    find_tag(tiff, 0x8825).is_some_and(|(le, e)| u32_at(tiff, e + 8, le).unwrap_or(0) > 0)
}

/// A complete APP1 EXIF segment (marker included) holding only an
/// orientation tag.
pub fn orientation_segment(orientation: u16) -> Vec<u8> {
    let o = orientation.to_le_bytes();
    let tiff: [u8; 26] = [
        0x49, 0x49, 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00, // header, IFD0 at 8
        0x01, 0x00, // one entry
        0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, o[0], o[1], 0x00, 0x00, // orientation
        0x00, 0x00, 0x00, 0x00, // no next IFD
    ];
    let mut seg = vec![0xFF, 0xE1, 0, 0];
    seg.extend_from_slice(b"Exif\0\0");
    seg.extend_from_slice(&tiff);
    let len = (seg.len() - 2) as u16;
    seg[2..4].copy_from_slice(&len.to_be_bytes());
    seg
}

/// What `scan_metadata` and `strip_metadata` found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataScan {
    /// An EXIF block is present (camera, dates, software).
    pub exif: bool,
    /// The EXIF block points to GPS coordinates.
    pub gps: bool,
    /// An XMP packet is present.
    pub xmp: bool,
    /// An IPTC / Photoshop resource block (APP13) is present.
    pub iptc: bool,
    /// Text comments (COM) are present.
    pub comments: bool,
    /// An ICC colour profile is present.
    pub icc: bool,
    /// EXIF orientation, 1 when absent.
    pub orientation: u16,
}

fn is_exif(p: &[u8]) -> bool {
    p.starts_with(b"Exif\0")
}

fn is_xmp(p: &[u8]) -> bool {
    p.starts_with(b"http://ns.adobe.com/")
}

/// Reports which kinds of metadata a JPEG carries.
pub fn scan_metadata(data: &[u8]) -> Result<MetadataScan, Error> {
    let layout = segments(data)?;
    let mut found = MetadataScan {
        orientation: 1,
        ..MetadataScan::default()
    };
    for s in &layout.segments {
        let p = s.payload(data);
        match s.marker {
            0xE1 if is_exif(p) => {
                found.exif = true;
                let t = p.get(6..).unwrap_or(&[]);
                found.gps |= exif_has_gps(t);
                if let Some(o) = exif_orientation(t) {
                    found.orientation = o;
                }
            }
            0xE1 if is_xmp(p) => found.xmp = true,
            0xE2 if p.starts_with(b"ICC_PROFILE\0") => found.icc = true,
            0xED => found.iptc = true,
            0xFE => found.comments = true,
            _ => {}
        }
    }
    Ok(found)
}

/// The result of `strip_metadata`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stripped {
    /// The rewritten file.
    pub bytes: Vec<u8>,
    /// What the original file carried.
    pub found: MetadataScan,
}

/// Removes EXIF, XMP, IPTC, comments and unknown APPn segments, keeping
/// JFIF (APP0), ICC profiles (APP2) and the Adobe marker (APP14), which
/// are needed to show the colours correctly. With `keep_orientation`, a
/// rotated photo gets a tiny orientation-only EXIF segment so it still
/// displays the right way up. The image data is copied byte for byte.
pub fn strip_metadata(data: &[u8], keep_orientation: bool) -> Result<Stripped, Error> {
    let layout = segments(data)?;
    let found = scan_metadata(data)?;
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let keep_seg = |s: &Segment| matches!(s.marker, 0xE0 | 0xE2 | 0xEE) || !(0xE0..=0xEF).contains(&s.marker) && s.marker != 0xFE;
    let mut inserted = !(keep_orientation && found.orientation > 1);
    for s in &layout.segments {
        if !inserted && s.marker != 0xE0 {
            out.extend_from_slice(&orientation_segment(found.orientation));
            inserted = true;
        }
        if keep_seg(s) {
            out.extend_from_slice(data.get(s.offset..s.offset + s.len).unwrap_or(&[]));
        }
    }
    if !inserted {
        out.extend_from_slice(&orientation_segment(found.orientation));
    }
    out.extend_from_slice(data.get(layout.scan_offset..).unwrap_or(&[]));
    Ok(Stripped { bytes: out, found })
}

/// Rebuilds an EXIF payload (`Exif\0\0` + TIFF) with the orientation tag
/// added to IFD0. The new IFD0 is appended after the existing data and the
/// header is pointed at it, so every other offset stays valid.
fn add_orientation_tag(payload: &[u8], orientation: u16) -> Option<Vec<u8>> {
    let t = payload.get(6..)?;
    let (le, ifd) = tiff_ifd0(t)?;
    let count = usize::from(u16_at(t, ifd, le)?);
    let entries = t.get(ifd + 2..ifd + 2 + count * 12)?;
    let next = u32_at(t, ifd + 2 + count * 12, le).unwrap_or(0);
    let mut tiff = t.to_vec();
    if tiff.len() % 2 == 1 {
        tiff.push(0);
    }
    let new_ifd = u32::try_from(tiff.len()).ok()?;
    let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let mut entry = Vec::with_capacity(12);
    entry.extend_from_slice(&w16(0x0112));
    entry.extend_from_slice(&w16(3));
    entry.extend_from_slice(&w32(1));
    entry.extend_from_slice(&w16(orientation));
    entry.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&w16(u16::try_from(count + 1).ok()?));
    let mut placed = false;
    for e in entries.chunks_exact(12) {
        let tag = u16_at(e, 0, le)?;
        if !placed && tag > 0x0112 {
            tiff.extend_from_slice(&entry);
            placed = true;
        }
        tiff.extend_from_slice(e);
    }
    if !placed {
        tiff.extend_from_slice(&entry);
    }
    tiff.extend_from_slice(&w32(next));
    tiff.get_mut(4..8)?.copy_from_slice(&w32(new_ifd));
    let mut p = payload.get(..6)?.to_vec();
    p.extend_from_slice(&tiff);
    Some(p)
}

/// Sets the EXIF orientation (1 to 8) without re-encoding. An existing
/// orientation tag is changed in place; an EXIF block without one gets the
/// tag added; a file without EXIF gets a small orientation-only segment
/// (unless `orientation` is 1, which needs no tag at all).
pub fn set_orientation(data: &[u8], orientation: u16) -> Result<Vec<u8>, Error> {
    if !(1..=8).contains(&orientation) {
        return Err(Error::BadInput("EXIF orientation must be between 1 and 8.".into()));
    }
    let layout = segments(data)?;
    let exif = layout.segments.iter().find(|s| s.marker == 0xE1 && is_exif(s.payload(data)));
    let mut out = data.to_vec();
    match exif {
        Some(seg) => {
            let tiff_start = seg.offset + 10;
            let t = data.get(tiff_start..seg.offset + seg.len).unwrap_or(&[]);
            if let Some((le, e)) = find_tag(t, 0x0112) {
                // Rewrite as SHORT, count 1, value in the first two bytes.
                let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
                let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
                let at = tiff_start + e;
                let mut entry = Vec::with_capacity(12);
                entry.extend_from_slice(&w16(0x0112));
                entry.extend_from_slice(&w16(3));
                entry.extend_from_slice(&w32(1));
                entry.extend_from_slice(&w16(orientation));
                entry.extend_from_slice(&[0, 0]);
                out.get_mut(at..at + 12)
                    .ok_or_else(|| invalid("the EXIF block is cut short"))?
                    .copy_from_slice(&entry);
                return Ok(out);
            }
            let payload = seg.payload(data);
            let new_payload =
                add_orientation_tag(payload, orientation).ok_or_else(|| invalid("the EXIF block is not a valid TIFF structure"))?;
            let len = u16::try_from(new_payload.len() + 2)
                .map_err(|_| Error::BadInput("The EXIF block is too large to add an orientation tag.".into()))?;
            let mut seg_bytes = vec![0xFF, 0xE1];
            seg_bytes.extend_from_slice(&len.to_be_bytes());
            seg_bytes.extend_from_slice(&new_payload);
            out.splice(seg.offset..seg.offset + seg.len, seg_bytes);
            Ok(out)
        }
        None if orientation == 1 => Ok(out),
        None => {
            // After APP0 if the file starts with one, else right after SOI.
            let at = match layout.segments.first() {
                Some(s) if s.marker == 0xE0 => s.offset + s.len,
                _ => 2,
            };
            out.splice(at..at, orientation_segment(orientation));
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiff_be(orientation: u16) -> Vec<u8> {
        let mut t = vec![b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 2];
        t.extend_from_slice(&[0x01, 0x0F, 0, 2, 0, 0, 0, 4, b'A', b'B', b'C', 0]); // Make
        t.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1]);
        t.extend_from_slice(&orientation.to_be_bytes());
        t.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        t
    }

    #[test]
    fn reads_orientation_both_byte_orders() {
        assert_eq!(exif_orientation(&tiff_be(6)), Some(6));
        let seg = orientation_segment(8);
        assert_eq!(exif_orientation(&seg[10..]), Some(8));
        assert_eq!(exif_orientation(&tiff_be(9)), None);
        assert_eq!(exif_orientation(b"II*\0\xff\xff\xff\xff"), None);
        assert_eq!(exif_orientation(b""), None);
    }

    fn minimal_jpeg(extra: &[u8]) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.extend_from_slice(&[0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]);
        v.extend_from_slice(extra);
        v.extend_from_slice(&[0xFF, 0xFE, 0, 5, b'h', b'i', b'!']);
        v.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0x12, 0x34, 0xFF, 0xD9]);
        v
    }

    #[test]
    fn strip_keeps_orientation_and_scan() {
        let mut exif = vec![0xFF, 0xE1, 0, 0];
        exif.extend_from_slice(b"Exif\0\0");
        exif.extend_from_slice(&tiff_be(6));
        let n = (exif.len() - 2) as u16;
        exif[2..4].copy_from_slice(&n.to_be_bytes());
        let jpeg = minimal_jpeg(&exif);
        let s = strip_metadata(&jpeg, true).unwrap();
        assert!(s.found.exif && s.found.comments && !s.found.gps);
        assert_eq!(s.found.orientation, 6);
        let after = scan_metadata(&s.bytes).unwrap();
        assert_eq!(after.orientation, 6);
        assert!(!after.comments);
        assert!(s.bytes.ends_with(&[0xFF, 0xDA, 0, 2, 0x12, 0x34, 0xFF, 0xD9]));
        let s = strip_metadata(&jpeg, false).unwrap();
        assert!(!scan_metadata(&s.bytes).unwrap().exif);
    }

    #[test]
    fn set_orientation_in_place_added_and_inserted() {
        let jpeg = minimal_jpeg(&[]);
        let out = set_orientation(&jpeg, 3).unwrap();
        assert_eq!(scan_metadata(&out).unwrap().orientation, 3);
        let out2 = set_orientation(&out, 1).unwrap();
        assert_eq!(out2.len(), out.len());
        assert_eq!(scan_metadata(&out2).unwrap().orientation, 1);
        // EXIF without an orientation tag: the tag is added.
        let mut t = vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0];
        t.extend_from_slice(&[0x0F, 0x01, 2, 0, 4, 0, 0, 0, b'A', b'B', b'C', 0]);
        t.extend_from_slice(&[0, 0, 0, 0]);
        let mut exif = vec![0xFF, 0xE1, 0, 0];
        exif.extend_from_slice(b"Exif\0\0");
        exif.extend_from_slice(&t);
        let n = (exif.len() - 2) as u16;
        exif[2..4].copy_from_slice(&n.to_be_bytes());
        let jpeg = minimal_jpeg(&exif);
        let out = set_orientation(&jpeg, 7).unwrap();
        assert_eq!(scan_metadata(&out).unwrap().orientation, 7);
        assert!(set_orientation(&jpeg, 0).is_err());
    }

    #[test]
    fn segments_reject_truncation() {
        assert_eq!(segments(b"not a jpeg"), Err(Error::NotJpeg));
        assert!(segments(&[0xFF, 0xD8, 0xFF, 0xE0, 0x10]).is_err());
        assert!(segments(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x40, 1]).is_err());
    }
}
