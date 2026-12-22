//! PDF text strings (ISO 32000-2, 7.9.2.2): PDFDocEncoding, UTF-16BE with a
//! byte-order mark, and (PDF 2.0) UTF-8 with a byte-order mark.

/// PDFDocEncoding code points for bytes 0x18 to 0x1F and 0x80 to 0xA0;
/// every other byte maps to the same Unicode value (Annex D.2).
fn pdfdoc_char(b: u8) -> char {
    let cp: u32 = match b {
        0x18 => 0x02D8,
        0x19 => 0x02C7,
        0x1A => 0x02C6,
        0x1B => 0x02D9,
        0x1C => 0x02DD,
        0x1D => 0x02DB,
        0x1E => 0x02DA,
        0x1F => 0x02DC,
        0x80 => 0x2022,
        0x81 => 0x2020,
        0x82 => 0x2021,
        0x83 => 0x2026,
        0x84 => 0x2014,
        0x85 => 0x2013,
        0x86 => 0x0192,
        0x87 => 0x2044,
        0x88 => 0x2039,
        0x89 => 0x203A,
        0x8A => 0x2212,
        0x8B => 0x2030,
        0x8C => 0x201E,
        0x8D => 0x201C,
        0x8E => 0x201D,
        0x8F => 0x2018,
        0x90 => 0x2019,
        0x91 => 0x201A,
        0x92 => 0x2122,
        0x93 => 0xFB01,
        0x94 => 0xFB02,
        0x95 => 0x0141,
        0x96 => 0x0152,
        0x97 => 0x0160,
        0x98 => 0x0178,
        0x99 => 0x017D,
        0x9A => 0x0131,
        0x9B => 0x0142,
        0x9C => 0x0153,
        0x9D => 0x0161,
        0x9E => 0x017E,
        0xA0 => 0x20AC,
        other => other as u32,
    };
    char::from_u32(cp).unwrap_or('\u{FFFD}')
}

/// The PDFDocEncoding byte for a character, if it has one.
pub(crate) fn pdfdoc_byte(c: char) -> Option<u8> {
    let cp = c as u32;
    // Bytes that map to themselves, minus the ones the table redefines or
    // leaves undefined (0x7F, 0x9F, 0xAD).
    if (cp < 0x18 && matches!(cp, 0x09 | 0x0A | 0x0D)) || (0x20..0x7F).contains(&cp) || ((0xA1..=0xFF).contains(&cp) && cp != 0xAD) {
        return Some(cp as u8);
    }
    (0x18u8..=0x1F).chain(0x80u8..=0xA0).find(|&b| b != 0x9F && pdfdoc_char(b) == c)
}

/// Decodes a text string to Unicode. Language escapes in UTF-16 strings
/// (U+001B ... U+001B) are removed; bad sequences become U+FFFD.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        decode_utf16(rest, true)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        // Not allowed by the standard, but written by some tools.
        decode_utf16(rest, false)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|&b| pdfdoc_char(b)).collect()
    }
}

fn decode_utf16(b: &[u8], big_endian: bool) -> String {
    let units = b.chunks_exact(2).map(|c| {
        if big_endian {
            u16::from_be_bytes([c[0], c[1]])
        } else {
            u16::from_le_bytes([c[0], c[1]])
        }
    });
    let mut out = String::new();
    let mut in_escape = false;
    for ch in char::decode_utf16(units) {
        let ch = ch.unwrap_or('\u{FFFD}');
        if ch == '\u{1B}' {
            in_escape = !in_escape;
            continue;
        }
        if !in_escape {
            out.push(ch);
        }
    }
    out
}

/// Encodes text as PDFDocEncoding when every character fits, otherwise as
/// UTF-16BE with a byte-order mark.
pub fn encode_text(s: &str) -> Vec<u8> {
    let doc: Option<Vec<u8>> = s.chars().map(pdfdoc_byte).collect();
    match doc {
        Some(b) => b,
        None => {
            let mut out = vec![0xFE, 0xFF];
            for u in s.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfdoc_round_trip() {
        for s in ["Hello, world", "Café €5 – “quoted” • ﬁne", "Łódz Œuvre ™"] {
            let b = encode_text(s);
            assert_ne!(b.get(..2), Some(&[0xFE, 0xFF][..]), "{s}");
            assert_eq!(decode_text(&b), s);
        }
    }

    #[test]
    fn utf16_for_other_text() {
        let s = "日本語 and emoji 😀";
        let b = encode_text(s);
        assert_eq!(&b[..2], &[0xFE, 0xFF]);
        assert_eq!(decode_text(&b), s);
    }

    #[test]
    fn decoders() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFgr\xC3\xBC\xC3\x9F"), "grüß");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
        // Language escape: ESC "en" ESC.
        assert_eq!(decode_text(&[0xFE, 0xFF, 0, 0x1B, 0, b'e', 0, b'n', 0, 0x1B, 0, b'x']), "x");
        assert_eq!(decode_text(&[0x80, 0x93]), "•ﬁ");
        // Odd trailing byte and lone surrogate do not panic.
        assert_eq!(decode_text(&[0xFE, 0xFF, 0xD8, 0x00, 0x00]), "\u{FFFD}");
    }

    #[test]
    fn every_byte_maps_back() {
        for b in 0u8..=255 {
            let c = pdfdoc_char(b);
            if let Some(back) = pdfdoc_byte(c) {
                assert_eq!(pdfdoc_char(back), c);
            }
        }
    }
}
