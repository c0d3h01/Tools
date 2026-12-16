//! Base64, standard and URL-safe.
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
pub fn encode(_data: &[u8], _wrap: usize) -> String {
    unimplemented!()
}
pub fn decode(_input: &str) -> Result<Decoded, DecodeError> {
    unimplemented!()
}
