//! CSV reading and writing, and CSV <-> JSON.
use crate::json::ParseError;
pub fn detect_delimiter(_text: &str) -> char {
    unimplemented!()
}
pub fn parse(_text: &str, _delimiter: char) -> Vec<Vec<String>> {
    unimplemented!()
}
pub struct CsvToJson {
    pub json: String,
    pub rows: usize,
    pub columns: usize,
    pub delimiter: char,
}
#[derive(Debug, PartialEq, Eq)]
pub enum CsvError {
    NoRows,
}
/// `delimiter` None means detect it.
pub fn csv_to_json(_text: &str, _delimiter: Option<char>, _header: bool, _types: bool) -> Result<CsvToJson, CsvError> {
    unimplemented!()
}
pub struct JsonToCsv {
    pub csv: String,
    pub rows: usize,
    pub columns: usize,
}
#[derive(Debug, PartialEq)]
pub enum JsonToCsvError {
    Parse(ParseError),
    NoRecords,
}
pub fn json_to_csv(_text: &str, _delimiter: char, _bom: bool) -> Result<JsonToCsv, JsonToCsvError> {
    unimplemented!()
}
