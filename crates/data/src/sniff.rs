//! Guessing a file's type from its first bytes.
//!
//! A port of `SIGNATURES`, `EXT_BY_MIME`, `MIME_BY_EXT`, `looksLikeText` and
//! `sniffFile` in the site's `engine/util/data.ts`.

use crate::base64::is_js_whitespace;

/// Magic numbers at the start of a file: (bytes, extension, MIME type).
const SIGNATURES: [(&[u8], &str, &str); 9] = [
    (&[0x25, 0x50, 0x44, 0x46], "pdf", "application/pdf"),
    (&[0x89, 0x50, 0x4e, 0x47], "png", "image/png"),
    (&[0xff, 0xd8, 0xff], "jpg", "image/jpeg"),
    (&[0x47, 0x49, 0x46, 0x38], "gif", "image/gif"),
    (&[0x50, 0x4b, 0x03, 0x04], "zip", "application/zip"),
    (&[0x1f, 0x8b], "gz", "application/gzip"),
    (&[0x49, 0x44, 0x33], "mp3", "audio/mpeg"),
    (&[0x00, 0x00, 0x01, 0x00], "ico", "image/x-icon"),
    (&[0x42, 0x4d], "bmp", "image/bmp"),
];

/// How many leading bytes `looks_like_text` decodes.
const TEXT_PROBE: usize = 4096;

/// Extension for an exact MIME type, as EXT_BY_MIME in the site.
pub fn ext_by_mime(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "application/pdf" => "pdf",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/x-icon" => "ico",
        "image/avif" => "avif",
        "application/zip" => "zip",
        "application/json" => "json",
        "text/plain" => "txt",
        "text/html" => "html",
        "text/csv" => "csv",
        "audio/mpeg" => "mp3",
        "video/mp4" => "mp4",
        _ => return None,
    })
}

/// True when the first 4096 bytes are valid UTF-8 with no control characters
/// U+0000 to U+0008 or U+000E to U+001A. Empty input counts as text.
pub fn looks_like_text(b: &[u8]) -> bool {
    if b.is_empty() {
        return true;
    }
    let head = &b[..b.len().min(TEXT_PROBE)];
    match std::str::from_utf8(head) {
        // In UTF-8 those characters are exactly these single bytes.
        Ok(_) => !head.iter().any(|&x| x <= 0x08 || (0x0e..=0x1a).contains(&x)),
        // A multi-byte character cut at 4096 bytes is not a reason to call it
        // binary. As on the site, this applies to any decoding error in a
        // file longer than 4096 bytes.
        Err(_) => b.len() > TEXT_PROBE && !b[..4000].iter().any(|&x| x < 9),
    }
}

/// (extension, MIME type)
pub fn sniff_file(b: &[u8], declared: Option<&str>) -> (String, String) {
    let pair = |ext: &str, mime: &str| (ext.to_string(), mime.to_string());
    for (sig, ext, mime) in SIGNATURES {
        if b.starts_with(sig) {
            return pair(ext, mime);
        }
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return pair("webp", "image/webp");
    }
    if let Some(declared) = declared {
        if let Some(ext) = ext_by_mime(declared) {
            return pair(ext, declared);
        }
    }
    if looks_like_text(b) {
        let head = String::from_utf8_lossy(&b[..b.len().min(256)]);
        // TextDecoder drops a leading BOM; trimStart drops U+FEFF anyway.
        let head = head.trim_start_matches(is_js_whitespace);
        if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
            return pair("svg", "image/svg+xml");
        }
        if head.starts_with('{') || head.starts_with('[') {
            return pair("json", "application/json");
        }
        return pair("txt", "text/plain;charset=utf-8");
    }
    pair("bin", "application/octet-stream")
}

/// MIME type for a lower-case extension, as MIME_BY_EXT in the site.
pub fn mime_by_ext(ext: &str) -> Option<&'static str> {
    Some(match ext {
        // EXT_BY_MIME reversed.
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "zip" => "application/zip",
        "json" => "application/json",
        "txt" => "text/plain",
        "html" => "text/html",
        "csv" => "text/csv",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        // The extras added with Object.assign.
        "jpeg" => "image/jpeg",
        "htm" => "text/html",
        "md" => "text/markdown",
        "xml" => "application/xml",
        "js" => "text/javascript",
        "css" => "text/css",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sniff(b: &[u8]) -> (String, String) {
        sniff_file(b, None)
    }

    fn ext(b: &[u8]) -> String {
        sniff(b).0
    }

    const ALL_MIMES: [&str; 15] = [
        "application/pdf",
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
        "image/svg+xml",
        "image/x-icon",
        "image/avif",
        "application/zip",
        "application/json",
        "text/plain",
        "text/html",
        "text/csv",
        "audio/mpeg",
        "video/mp4",
    ];

    #[test]
    fn site_cases() {
        assert_eq!(ext(b"%PDF-1.7"), "pdf");
        assert_eq!(ext(br#"{"a":1}"#), "json");
        assert_eq!(ext(b"<svg xmlns='x'/>"), "svg");
        assert_eq!(ext(&[0, 1, 2, 3, 0xff]), "bin");
    }

    #[test]
    fn every_signature() {
        let cases: [(&[u8], &str, &str); 9] = [
            (b"%PDF-1.7\n", "pdf", "application/pdf"),
            (b"\x89PNG\r\n\x1a\n", "png", "image/png"),
            (b"\xff\xd8\xff\xe0\x00\x10JFIF", "jpg", "image/jpeg"),
            (b"GIF89a", "gif", "image/gif"),
            (b"PK\x03\x04\x14\x00", "zip", "application/zip"),
            (b"\x1f\x8b\x08\x00", "gz", "application/gzip"),
            (b"ID3\x04\x00", "mp3", "audio/mpeg"),
            (b"\x00\x00\x01\x00\x01\x00", "ico", "image/x-icon"),
            (b"BM\x36\x00", "bmp", "image/bmp"),
        ];
        for (bytes, e, m) in cases {
            assert_eq!(sniff(bytes), (e.to_string(), m.to_string()), "{e}");
            // Exactly the signature is enough.
            let sig = SIGNATURES.iter().find(|s| s.1 == e).unwrap().0;
            assert_eq!(ext(sig), e);
            // One byte short is not.
            assert_ne!(ext(&sig[..sig.len() - 1]), e);
        }
    }

    #[test]
    fn signatures_win_over_declared_type() {
        assert_eq!(sniff_file(b"%PDF-1.4", Some("image/png")), ("pdf".into(), "application/pdf".into()));
        assert_eq!(sniff_file(b"GIF87a", Some("text/plain")).0, "gif");
    }

    #[test]
    fn office_files_sniff_as_zip() {
        assert_eq!(
            sniff_file(
                b"PK\x03\x04",
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
            )
            .0,
            "zip"
        );
    }

    #[test]
    fn webp() {
        let mut w = b"RIFF\x24\x00\x00\x00WEBPVP8 ".to_vec();
        assert_eq!(sniff(&w), ("webp".into(), "image/webp".into()));
        w.truncate(12);
        assert_eq!(ext(&w), "webp");
        // Too short for the WEBP tag.
        assert_eq!(ext(b"RIFF\x24\x20\x20\x20WEB"), "txt");
        assert_eq!(ext(b"RIFF\x24\x00\x00\x00WEB"), "bin");
        // A RIFF file that is not WebP (WAV) falls through; it has NUL bytes.
        assert_eq!(ext(b"RIFF\x24\x00\x00\x00WAVEfmt "), "bin");
        assert_eq!(sniff_file(b"RIFF\x24\x00\x00\x00WAVEfmt ", Some("audio/mpeg")).0, "mp3");
        // Case matters.
        assert_eq!(ext(b"riff\x24\x20\x20\x20WEBP"), "txt");
        assert_eq!(ext(b"RIFF\x24\x20\x20\x20webp"), "txt");
    }

    #[test]
    fn declared_type_lookup() {
        for m in ALL_MIMES {
            let (e, mime) = sniff_file(b"\x00\x01", Some(m));
            assert_eq!(mime, m);
            assert_eq!(Some(e.as_str()), ext_by_mime(m));
        }
        assert_eq!(sniff_file(b"hello", Some("image/jpeg")), ("jpg".into(), "image/jpeg".into()));
        assert_eq!(sniff_file(b"", Some("text/csv")), ("csv".into(), "text/csv".into()));
        // Exact keys only: parameters, case or unknown types fall through.
        assert_eq!(sniff_file(b"hello", Some("text/plain;charset=utf-8")).1, "text/plain;charset=utf-8");
        assert_eq!(sniff_file(b"hello", Some("text/plain;charset=utf-8")).0, "txt");
        assert_eq!(sniff_file(b"\x00", Some("Image/PNG")).0, "bin");
        assert_eq!(sniff_file(b"{}", Some("application/octet-stream")).0, "json");
        assert_eq!(sniff_file(b"{}", Some("")).0, "json");
        assert_eq!(sniff_file(b"\x00", Some("image/bmp")).0, "bin");
    }

    #[test]
    fn svg_detection() {
        assert_eq!(sniff(b"<svg/>"), ("svg".into(), "image/svg+xml".into()));
        assert_eq!(ext(b"  \n\t<svg viewBox='0 0 1 1'/>"), "svg");
        assert_eq!(ext(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), "svg");
        assert_eq!(ext(b"<?xml version=\"1.0\"?><note/>"), "txt");
        assert_eq!(ext(b"<SVG/>"), "txt");
        assert_eq!(ext(b"<html><svg/></html>"), "txt");
        // A UTF-8 BOM and Unicode spaces are trimmed first.
        assert_eq!(ext(b"\xef\xbb\xbf<svg/>"), "svg");
        assert_eq!(ext("\u{3000}\u{00A0}\u{2028}\u{FEFF}<svg/>".as_bytes()), "svg");
        // "<svg" past the first 256 bytes is not seen.
        let mut late = b"<?xml version=\"1.0\"?>".to_vec();
        late.extend(std::iter::repeat_n(b' ', 240));
        late.extend_from_slice(b"<svg/>");
        assert_eq!(ext(&late), "txt");
        // "<svg" that ends exactly at byte 256 is seen.
        let mut edge = b"<?xml?>".to_vec();
        edge.extend(std::iter::repeat_n(b' ', 256 - 7 - 4));
        edge.extend_from_slice(b"<svg");
        assert_eq!(edge.len(), 256);
        assert_eq!(ext(&edge), "svg");
        // Leading spaces count towards the 256 bytes.
        let mut padded = vec![b' '; 253];
        padded.extend_from_slice(b"<svg/>");
        assert_eq!(ext(&padded), "txt");
    }

    #[test]
    fn json_detection() {
        assert_eq!(sniff(b"[1,2]"), ("json".into(), "application/json".into()));
        assert_eq!(ext(b"\r\n  {\"a\": 1}"), "json");
        assert_eq!(ext(b"\xef\xbb\xbf{}"), "json");
        // Not checked for validity.
        assert_eq!(ext(b"{ nope"), "json");
        assert_eq!(ext(b"\"a\""), "txt");
        // U+0085 is not white space to JavaScript.
        assert_eq!(ext("\u{0085}{}".as_bytes()), "txt");
        // U+200B is not white space either.
        assert_eq!(ext("\u{200B}[]".as_bytes()), "txt");
    }

    #[test]
    fn plain_text() {
        assert_eq!(sniff(b"hello"), ("txt".into(), "text/plain;charset=utf-8".into()));
        assert_eq!(sniff(b""), ("txt".into(), "text/plain;charset=utf-8".into()));
        assert_eq!(ext("héllo wörld €".as_bytes()), "txt");
        // A multi-byte character cut at byte 256 still reads as text.
        let mut cut = vec![b'a'; 255];
        cut.extend_from_slice("é".as_bytes());
        assert_eq!(ext(&cut), "txt");
    }

    #[test]
    fn binary() {
        assert_eq!(sniff(&[0, 1, 2, 3, 0xff]), ("bin".into(), "application/octet-stream".into()));
        assert_eq!(ext(b"abc\xffdef"), "bin");
        assert_eq!(ext(b"\x00"), "bin");
        assert_eq!(ext(b"abc\x07"), "bin");
    }

    #[test]
    fn text_control_characters() {
        for c in (0x00u8..=0x08).chain(0x0e..=0x1a) {
            assert!(!looks_like_text(&[b'a', c, b'b']), "{c:#x}");
        }
        for c in [0x09u8, 0x0a, 0x0b, 0x0c, 0x0d, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x7f] {
            assert!(looks_like_text(&[b'a', c, b'b']), "{c:#x}");
        }
        // C1 controls are allowed.
        assert!(looks_like_text("a\u{0085}\u{009b}b".as_bytes()));
        assert!(looks_like_text(b""));
        assert!(looks_like_text(b"\xef\xbb\xbfhi"));
    }

    #[test]
    fn text_invalid_utf8() {
        assert!(!looks_like_text(b"\xff"));
        assert!(!looks_like_text(b"\xc3")); // cut character in a short file
        assert!(!looks_like_text(b"\xc0\xaf")); // overlong
        assert!(!looks_like_text(b"\xed\xa0\x80")); // surrogate
        assert!(!looks_like_text(b"\xf4\x90\x80\x80")); // above U+10FFFF
    }

    #[test]
    fn text_only_reads_the_first_4096_bytes() {
        let mut b = vec![b'a'; 4096];
        b.extend_from_slice(b"\x00\xff");
        assert!(looks_like_text(&b));
        let mut b = vec![b'a'; 4095];
        b.push(0);
        assert!(!looks_like_text(&b));
    }

    #[test]
    fn text_multibyte_cut_at_4096() {
        // 4095 ASCII bytes, then "é" split across the boundary.
        let mut b = vec![b'a'; 4095];
        b.extend_from_slice("é".as_bytes());
        assert_eq!(b.len(), 4097);
        assert!(looks_like_text(&b));
        // "€" (3 bytes) cut after its first two bytes.
        let mut b = vec![b'a'; 4094];
        b.extend_from_slice("€tail".as_bytes());
        assert!(looks_like_text(&b));
        assert_eq!(ext(&b), "txt");
        // The fallback still rejects low bytes in the first 4000.
        let mut b = vec![b'a'; 4095];
        b[10] = 0x01;
        b.extend_from_slice("é".as_bytes());
        assert!(!looks_like_text(&b));
        // Exactly 4096 bytes ending in a cut character: no fallback.
        let mut b = vec![b'a'; 4095];
        b.push(0xc3);
        assert!(!looks_like_text(&b));
    }

    #[test]
    fn text_fallback_mirrors_the_site() {
        // Any invalid UTF-8 in a file over 4096 bytes takes the fallback,
        // which only looks for bytes below 9 in the first 4000.
        let mut b = vec![b'a'; 5000];
        b[0] = 0xff;
        assert!(looks_like_text(&b));
        // Control characters 0x0E to 0x1A are not checked there.
        b[1] = 0x10;
        assert!(looks_like_text(&b));
        // A byte below 9 after byte 4000 is not seen there either.
        let mut b = vec![b'a'; 5000];
        b[0] = 0xff;
        b[4050] = 0x00;
        assert!(looks_like_text(&b));
        b[3999] = 0x08;
        assert!(!looks_like_text(&b));
    }

    #[test]
    fn mime_by_ext_table() {
        for m in ALL_MIMES {
            assert_eq!(mime_by_ext(ext_by_mime(m).unwrap()), Some(m));
        }
        assert_eq!(mime_by_ext("jpeg"), Some("image/jpeg"));
        assert_eq!(mime_by_ext("jpg"), Some("image/jpeg"));
        assert_eq!(mime_by_ext("htm"), Some("text/html"));
        assert_eq!(mime_by_ext("md"), Some("text/markdown"));
        assert_eq!(mime_by_ext("xml"), Some("application/xml"));
        assert_eq!(mime_by_ext("js"), Some("text/javascript"));
        assert_eq!(mime_by_ext("css"), Some("text/css"));
        assert_eq!(
            mime_by_ext("docx"),
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        );
        assert_eq!(
            mime_by_ext("xlsx"),
            Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
        );
        assert_eq!(
            mime_by_ext("pptx"),
            Some("application/vnd.openxmlformats-officedocument.presentationml.presentation")
        );
        // Sniffed-only types and unknown or upper-case extensions.
        assert_eq!(mime_by_ext("gz"), None);
        assert_eq!(mime_by_ext("bmp"), None);
        assert_eq!(mime_by_ext("bin"), None);
        assert_eq!(mime_by_ext("PNG"), None);
        assert_eq!(mime_by_ext(""), None);
        assert_eq!(mime_by_ext(".png"), None);
    }

    #[test]
    fn ext_by_mime_table() {
        assert_eq!(ext_by_mime("image/jpeg"), Some("jpg"));
        assert_eq!(ext_by_mime("text/plain"), Some("txt"));
        assert_eq!(ext_by_mime("image/bmp"), None);
        assert_eq!(ext_by_mime("application/gzip"), None);
        assert_eq!(ext_by_mime("text/markdown"), None);
    }
}
