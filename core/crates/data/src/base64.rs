//! Base64, standard and URL-safe.
//!
//! A port of `toBase64` and `fromBase64` in the site's `engine/util/data.ts`.
//! Positions and lengths are counted in UTF-16 code units, as JavaScript does.

use std::fmt;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Value of an ASCII character in the standard or URL-safe alphabet, or -1.
const B64_INDEX: [i8; 128] = {
    let mut t = [-1i8; 128];
    let mut i = 0;
    while i < 64 {
        t[B64[i] as usize] = i as i8;
        i += 1;
    }
    t[b'-' as usize] = 62; // base64url
    t[b'_' as usize] = 63;
    t
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub bytes: Vec<u8>,
    pub mime: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    Empty,
    Length,
    /// 1-based position, in UTF-16 units, after the prefix and whitespace are removed.
    Character(usize),
}

impl fmt::Display for DecodeError {
    /// The same words as the site's error messages.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Empty => f.write_str("empty"),
            DecodeError::Length => f.write_str("length"),
            DecodeError::Character(i) => write!(f, "character {i}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// True for the characters JavaScript's `\s`, `trim` and `trimStart` treat as
/// white space (WhiteSpace and LineTerminator). Unlike `char::is_whitespace`
/// it includes U+FEFF and excludes U+0085.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// Encodes with the standard alphabet and padding. `wrap` 0 gives one line;
/// otherwise lines of `wrap` characters joined by "\n", with no trailing newline.
pub fn encode(data: &[u8], wrap: usize) -> String {
    let mut flat = String::with_capacity(data.len().div_ceil(3) * 4);
    for group in data.chunks(3) {
        let b = group.get(1).copied();
        let c = group.get(2).copied();
        let n = (group[0] as u32) << 16 | (b.unwrap_or(0) as u32) << 8 | c.unwrap_or(0) as u32;
        let at = |shift: u32| B64[(n >> shift) as usize & 63] as char;
        flat.push(at(18));
        flat.push(at(12));
        flat.push(if b.is_none() { '=' } else { at(6) });
        flat.push(if c.is_none() { '=' } else { at(0) });
    }
    if wrap == 0 || flat.len() <= wrap {
        return flat;
    }
    let mut out = String::with_capacity(flat.len() + flat.len() / wrap);
    // The output is ASCII, so byte offsets are character offsets.
    let mut start = 0;
    while start < flat.len() {
        if start > 0 {
            out.push('\n');
        }
        let end = (start + wrap).min(flat.len());
        out.push_str(&flat[start..end]);
        start = end;
    }
    out
}

/// Splits off a `data:<mime>(;...)?,` prefix, matched case-insensitively.
/// Returns the MIME type (None when empty) and the rest.
fn split_data_uri(text: &str) -> Option<(Option<String>, &str)> {
    let head = text.get(..5)?;
    if !head.eq_ignore_ascii_case("data:") {
        return None;
    }
    let rest = &text[5..];
    let comma = rest.find(',')?;
    let mime_end = rest.find([';', ',']).unwrap_or(comma);
    let mime = &rest[..mime_end];
    let mime = (!mime.is_empty()).then(|| mime.to_string());
    Some((mime, &rest[comma + 1..]))
}

/// Decodes standard or URL-safe Base64, with or without padding, line breaks
/// or a data: URI prefix.
pub fn decode(input: &str) -> Result<Decoded, DecodeError> {
    let mut text = input.trim_matches(is_js_whitespace);
    let mut mime = None;
    if let Some((m, rest)) = split_data_uri(text) {
        mime = m;
        text = rest;
    }
    let cleaned: String = text.chars().filter(|&c| !is_js_whitespace(c)).collect();
    let cleaned = cleaned.trim_end_matches('=');
    if cleaned.is_empty() {
        return Err(DecodeError::Empty);
    }
    let units: usize = cleaned.chars().map(char::len_utf16).sum();
    if units % 4 == 1 {
        return Err(DecodeError::Length);
    }
    let mut out = Vec::with_capacity(units * 3 / 4);
    let mut bits = 0u32;
    let mut acc = 0u32;
    let mut pos = 0usize; // UTF-16 index of the current character
    for c in cleaned.chars() {
        let v = if c.is_ascii() { B64_INDEX[c as usize] } else { -1 };
        if v < 0 {
            return Err(DecodeError::Character(pos + 1));
        }
        pos += c.len_utf16();
        // Only the low 13 bits are ever read back.
        acc = ((acc << 6) | v as u32) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(Decoded { bytes: out, mime })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Vec<u8> {
        decode(s).unwrap().bytes
    }

    fn err(s: &str) -> DecodeError {
        decode(s).unwrap_err()
    }

    const RFC: [(&str, &str); 7] = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];

    #[test]
    fn rfc4648_encode() {
        for (plain, coded) in RFC {
            assert_eq!(encode(plain.as_bytes(), 0), coded, "{plain:?}");
        }
    }

    #[test]
    fn rfc4648_decode_padded_and_unpadded() {
        for (plain, coded) in RFC.iter().skip(1) {
            assert_eq!(dec(coded), plain.as_bytes(), "{coded:?}");
            assert_eq!(dec(coded.trim_end_matches('=')), plain.as_bytes());
        }
    }

    #[test]
    fn round_trips_every_length_like_the_site_test() {
        for n in 0..10usize {
            let b: Vec<u8> = (0..n).map(|i| ((i * 97 + 13) & 255) as u8).collect();
            let text = encode(&b, 0);
            assert_eq!(text.len(), n.div_ceil(3) * 4);
            if n > 0 {
                assert_eq!(dec(&text), b);
            }
        }
        assert_eq!(encode(&[13, 110, 207], 0), "DW7P");
    }

    #[test]
    fn round_trips_all_byte_values() {
        let b: Vec<u8> = (0..=255u8).collect();
        let text = encode(&b, 0);
        assert!(text.starts_with("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8g"));
        assert!(text.ends_with("+fr7/P3+/w=="));
        assert_eq!(dec(&text), b);
    }

    #[test]
    fn encodes_large_input_past_the_js_chunk_size() {
        // The site encodes in chunks of 12288 bytes; output must not depend on it.
        let b: Vec<u8> = (0..30_001u32).map(|i| (i * 31 % 251) as u8).collect();
        let text = encode(&b, 0);
        assert_eq!(text.len(), 30_001usize.div_ceil(3) * 4);
        assert_eq!(dec(&text), b);
        let wrapped = encode(&b, 76);
        assert_eq!(wrapped.replace('\n', ""), text);
        let lines: Vec<&str> = wrapped.split('\n').collect();
        let (last, full) = lines.split_last().unwrap();
        assert!(full.iter().all(|l| l.len() == 76));
        assert!(!last.is_empty() && last.len() <= 76);
        assert_eq!(dec(&wrapped), b);
    }

    #[test]
    fn wraps_at_76() {
        let text = encode(&[0u8; 200], 76);
        let lens: Vec<usize> = text.split('\n').map(str::len).collect();
        assert_eq!(lens, [76, 76, 76, 40]);
        assert_eq!(text.replace('\n', ""), "A".repeat(267) + "=");
    }

    #[test]
    fn wrap_has_no_trailing_newline_on_exact_multiple() {
        // 57 bytes give exactly 76 characters.
        assert_eq!(encode(&[0xffu8; 57], 76), "/".repeat(76));
        let two = encode(&[0xffu8; 114], 76);
        assert_eq!(two, format!("{}\n{}", "/".repeat(76), "/".repeat(76)));
        assert_eq!(encode(&[], 76), "");
        assert_eq!(encode(b"f", 76), "Zg==");
        assert_eq!(encode(b"foobar", 3), "Zm9\nvYm\nFy");
        assert_eq!(encode(b"foobar", 4), "Zm9v\nYmFy");
        assert_eq!(encode(b"foob", 1), "Z\nm\n9\nv\nY\ng\n=\n=");
    }

    #[test]
    fn decodes_url_safe() {
        assert_eq!(dec("aGk_"), dec("aGk/"));
        assert_eq!(dec("-_-_"), dec("+/+/"));
        assert_eq!(dec("-_-_"), [0xfb, 0xff, 0xbf]);
        // Mixed alphabets are accepted.
        assert_eq!(dec("+_-/"), [0xfb, 0xff, 0xbf]);
        assert_eq!(dec("aGVsbG8"), b"hello");
    }

    #[test]
    fn ignores_whitespace_anywhere() {
        assert_eq!(dec("  Zm9v\r\nYmFy\t "), b"foobar");
        assert_eq!(dec("Zm 9v\u{0B}Ym\u{0C}Fy"), b"foobar");
        // Unicode spaces that JavaScript's \s matches.
        assert_eq!(dec("\u{FEFF}Zm9v\u{00A0}Ym\u{3000}Fy\u{2028}\u{202F}"), b"foobar");
        assert_eq!(dec("Zm9v\u{1680}\u{2000}\u{200A}\u{205F}\u{2029}YmFy"), b"foobar");
        // Whitespace between padding characters goes first, then the padding.
        assert_eq!(dec("Zg= =\n"), b"f");
    }

    #[test]
    fn whitespace_set_is_javascripts() {
        // U+0085 is white space to Rust but not to JavaScript.
        assert_eq!(err("Zm9v\u{0085}YmF"), DecodeError::Character(5));
        assert!(!is_js_whitespace('\u{0085}'));
        assert!(is_js_whitespace('\u{FEFF}'));
        assert!(!is_js_whitespace('\u{180E}'));
        assert!(!is_js_whitespace('\u{200B}'));
        assert!(!is_js_whitespace('\u{1C}'));
    }

    #[test]
    fn decodes_data_uris() {
        let uri = decode("data:image/png;base64,iVBORw0KGgo=").unwrap();
        assert_eq!(uri.mime.as_deref(), Some("image/png"));
        assert_eq!(uri.bytes, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

        let up = decode(" \u{FEFF} DATA:Text/Plain;charset=utf-8;base64,aGk=").unwrap();
        assert_eq!(up.mime.as_deref(), Some("Text/Plain"));
        assert_eq!(up.bytes, b"hi");

        let bare = decode("data:,aGk").unwrap();
        assert_eq!(bare.mime, None);
        assert_eq!(bare.bytes, b"hi");

        assert_eq!(decode("data:;base64,aGk").unwrap().mime, None);
        assert_eq!(decode("data:text/plain,aGk").unwrap().mime.as_deref(), Some("text/plain"));

        // The MIME part is kept as written, spaces and non-ASCII included.
        assert_eq!(decode("data: a b ,aGk").unwrap().mime.as_deref(), Some(" a b "));
        assert_eq!(decode("data:é/ü,aGk").unwrap().mime.as_deref(), Some("é/ü"));
        assert_eq!(decode("data:é/ü,ab$c").unwrap_err(), DecodeError::Character(3));

        // Only the first comma ends the prefix.
        assert_eq!(err("data:x;y,aGk,"), DecodeError::Character(4));

        // No comma: not a data URI, so ':' is a bad character.
        assert_eq!(err("data:aGk"), DecodeError::Character(5));
        assert_eq!(decode("aGk=").unwrap().mime, None);

        // Not at the start (after trimming): not a prefix.
        assert_eq!(err("x data:a,aGk"), DecodeError::Character(6));
        // Whitespace inside "data:" stops it being a prefix.
        assert_eq!(err("da ta:a,aGk"), DecodeError::Character(5));
    }

    #[test]
    fn empty_errors() {
        assert_eq!(err(""), DecodeError::Empty);
        assert_eq!(err("   \n\t\u{3000}"), DecodeError::Empty);
        assert_eq!(err("===="), DecodeError::Empty);
        assert_eq!(err("data:image/png;base64,"), DecodeError::Empty);
        assert_eq!(err("data:text/plain, = = "), DecodeError::Empty);
    }

    #[test]
    fn length_errors() {
        assert_eq!(err("A"), DecodeError::Length);
        assert_eq!(err("A==="), DecodeError::Length);
        assert_eq!(err("Zm9vY"), DecodeError::Length);
        assert_eq!(err("Zm9vY="), DecodeError::Length);
        // Length is checked before characters.
        assert_eq!(err("$"), DecodeError::Length);
        assert_eq!(err("abc$$"), DecodeError::Length);
        // An astral character counts as two UTF-16 units: 3 + 2 = 5.
        assert_eq!(err("abc\u{1F600}"), DecodeError::Length);
        // 'é' counts as one unit, though it is two UTF-8 bytes: 4 + 1 = 5.
        assert_eq!(err("abcdé"), DecodeError::Length);
    }

    #[test]
    fn character_errors_at_exact_positions() {
        assert_eq!(err("abc$"), DecodeError::Character(4));
        assert_eq!(err("$abc"), DecodeError::Character(1));
        assert_eq!(err("ab.d"), DecodeError::Character(3));
        assert_eq!(err("%%%"), DecodeError::Character(1));
        // '=' in the middle is not stripped.
        assert_eq!(err("Zg==Zg=="), DecodeError::Character(3));
        assert_eq!(err("Z=g"), DecodeError::Character(2));
        // Positions count after whitespace and the prefix are removed.
        assert_eq!(err("  ab\n c$"), DecodeError::Character(4));
        assert_eq!(err("data:a/b;base64,ab c$"), DecodeError::Character(4));
        // Non-ASCII characters and DEL are invalid.
        assert_eq!(err("abcé"), DecodeError::Character(4));
        assert_eq!(err("\u{0100}bcd"), DecodeError::Character(1));
        assert_eq!(err("\u{7F}bcd"), DecodeError::Character(1));
        // Zero-width space is neither whitespace nor Base64.
        assert_eq!(err("ab\u{200B}c"), DecodeError::Character(3));
    }

    #[test]
    fn character_positions_with_multibyte_chars() {
        // 2 + 2 units passes the length check; the astral character fails at 3.
        assert_eq!(err("ab\u{1F600}"), DecodeError::Character(3));
        // Positions are UTF-16 indexes, not byte indexes: 'é' (2 bytes) at 8.
        assert_eq!(err("abcdabcé"), DecodeError::Character(8));
        // '€' is 3 bytes but one unit.
        assert_eq!(err("ab cd\u{00A0}€$"), DecodeError::Character(5));
        // Multi-byte whitespace before the bad character is removed, so it
        // does not count: U+3000 and U+FEFF are 3 bytes each.
        assert_eq!(err("\u{3000}\u{3000}abc$"), DecodeError::Character(4));
        assert_eq!(err("ab\u{FEFF}\u{2029}c$"), DecodeError::Character(4));
        // After a multi-byte MIME type in the prefix.
        assert_eq!(err("data:画像/png,abc$"), DecodeError::Character(4));
    }

    #[test]
    fn ignores_leftover_bits() {
        // "Zh" has non-zero leftover bits; the site ignores them.
        assert_eq!(dec("Zh"), b"f");
        assert_eq!(dec("Zm9"), b"fo");
        assert_eq!(dec("Zm9="), b"fo");
        assert_eq!(dec("Zm9w"), b"fop");
    }

    #[test]
    fn long_decode_keeps_bits_in_step() {
        let b: Vec<u8> = (0..10_000u32).map(|i| (i * 7 + i / 256) as u8).collect();
        assert_eq!(dec(&encode(&b, 64)), b);
    }

    #[test]
    fn error_messages_match_the_site() {
        assert_eq!(DecodeError::Empty.to_string(), "empty");
        assert_eq!(DecodeError::Length.to_string(), "length");
        assert_eq!(DecodeError::Character(4).to_string(), "character 4");
    }
}
