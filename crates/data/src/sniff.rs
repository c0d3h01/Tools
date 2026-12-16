//! Guessing a file's type from its first bytes.
pub fn looks_like_text(_b: &[u8]) -> bool {
    unimplemented!()
}
/// (extension, MIME type)
pub fn sniff_file(_b: &[u8], _declared: Option<&str>) -> (String, String) {
    unimplemented!()
}
/// MIME type for a lower-case extension, as MIME_BY_EXT in the site.
pub fn mime_by_ext(_ext: &str) -> Option<&'static str> {
    unimplemented!()
}
