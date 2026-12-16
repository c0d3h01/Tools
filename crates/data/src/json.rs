//! JSON with the same results as JavaScript's JSON.parse and JSON.stringify.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub column: usize,
    pub reason: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indent {
    None,
    Spaces(usize),
    Tab,
}
pub fn parse(_text: &str) -> Result<Json, ParseError> {
    unimplemented!()
}
pub fn stringify(_v: &Json, _indent: Indent) -> String {
    unimplemented!()
}
pub fn sort_keys(_v: Json) -> Json {
    unimplemented!()
}
/// (values, depth) as jsonStats in the site.
pub fn stats(_v: &Json) -> (usize, usize) {
    unimplemented!()
}
pub struct Formatted {
    pub text: String,
    pub values: usize,
    pub depth: usize,
}
pub fn format(_text: &str, _sort: bool, _minify: bool, _indent: Indent) -> Result<Formatted, ParseError> {
    unimplemented!()
}
