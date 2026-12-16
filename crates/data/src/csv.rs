//! CSV reading and writing, and CSV <-> JSON, as the site's `parseCsv`,
//! `detectDelimiter`, `headerNames`, `typedValue`, `csvCell`, `flatten`,
//! `recordsOf`, `csvToJson` and `jsonToCsv`.
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

use crate::json::{self, number_to_string, Indent, Json, ParseError, Props};

/// Fixed hash keys: wasm32-unknown-unknown has no randomness to seed them.
type Hasher = BuildHasherDefault<DefaultHasher>;

/// JavaScript's `String.prototype.trim` white space, which differs from
/// Rust's: it has U+FEFF and lacks U+0085.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{B}' | '\u{C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// `s.trim()` in JavaScript.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// The lines of `text.split(/\r?\n/)`.
fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut pieces = text.split('\n').peekable();
    std::iter::from_fn(move || {
        let piece = pieces.next()?;
        // Only a line break takes the \r before it.
        Some(if pieces.peek().is_some() {
            piece.strip_suffix('\r').unwrap_or(piece)
        } else {
            piece
        })
    })
}

/// Picks the delimiter that splits the first lines into the most consistent
/// number of columns: comma, semicolon, tab or pipe; comma when none splits.
pub fn detect_delimiter(text: &str) -> char {
    let lines: Vec<&str> = split_lines(text).filter(|l| !js_trim(l).is_empty()).take(20).collect();
    let mut best = ',';
    let mut best_score = None;
    for d in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| parse(l, d).first().map_or(1, Vec::len)).collect();
        let Some(&first) = counts.first() else { continue };
        if first < 2 {
            continue;
        }
        let score = counts.iter().filter(|&&c| c == first).count() * 100 + first;
        if best_score.is_none_or(|b| score > b) {
            best = d;
            best_score = Some(score);
        }
    }
    best
}

/// RFC 4180 CSV: quoted fields, doubled quotes, line breaks inside quotes,
/// CRLF, LF or CR. A leading U+FEFF is skipped and blank lines are dropped.
/// A delimiter outside the Basic Multilingual Plane never splits, as in the
/// site, which compares it with one UTF-16 unit at a time.
pub fn parse(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let delimiter = ((delimiter as u32) <= 0xFFFF).then_some(delimiter);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.strip_prefix('\u{FEFF}').unwrap_or(text).chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            quoted = true;
        } else if Some(ch) == delimiter {
            row.push(std::mem::take(&mut field));
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(ch);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| r.len() > 1 || !r[0].is_empty());
    rows
}

/// Is `t` matched by `/^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?$/`?
fn is_json_number(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    if b.first() == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    }
    if let Some(b'e' | b'E') = b.get(i) {
        i += 1;
        if let Some(b'+' | b'-') = b.get(i) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == b.len()
}

/// Turns "42", "-1.5", "true" and "" into numbers, booleans and null; keeps
/// "007", "1e5x" and numbers of 16 characters or more as text.
pub fn typed_value(s: &str) -> Json {
    let t = js_trim(s);
    match t {
        "" => Json::Null,
        "true" => Json::Bool(true),
        "false" => Json::Bool(false),
        // A match is ASCII, so its length in bytes is its length in UTF-16 units.
        _ if is_json_number(t) && t.len() < 16 => Json::Number(t.parse().unwrap_or(f64::NAN)),
        _ => Json::String(s.to_string()),
    }
}

/// Unique, non-empty header names: blanks become `column_N`, repeats `name_2`.
pub fn header_names(row: &[String]) -> Vec<String> {
    let mut seen: HashMap<String, usize, Hasher> = HashMap::default();
    row.iter()
        .enumerate()
        .map(|(i, h)| {
            let trimmed = js_trim(h);
            let base = if trimmed.is_empty() {
                format!("column_{}", i + 1)
            } else {
                trimmed.to_string()
            };
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            if *n > 1 {
                format!("{base}_{n}")
            } else {
                base
            }
        })
        .collect()
}

/// JavaScript's `String(value)`.
pub fn js_string(v: &Json) -> String {
    match v {
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Number(f) => number_to_string(*f),
        Json::String(s) => s.clone(),
        Json::Array(items) => join(items, ","),
        Json::Object(_) => "[object Object]".into(),
    }
}

/// `Array.prototype.join`: null becomes an empty string.
fn join(items: &[Json], sep: &str) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|v| if *v == Json::Null { String::new() } else { js_string(v) })
        .collect();
    parts.join(sep)
}

/// The text the site's `csvCell` makes of a value before it guards and
/// quotes it: `None` is `undefined`, arrays are joined with "; " and null is
/// empty.
pub fn cell_text(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => String::new(),
        Some(Json::Array(items)) => join(items, "; "),
        Some(v) => js_string(v),
    }
}

/// The site's `csvCell` on text: a leading =, +, -, @, tab or CR gets a `'`
/// so spreadsheets don't run it as a formula, unless the cell is a plain
/// number; cells with quotes, line breaks or the delimiter are quoted.
pub fn csv_cell(s: &str, delimiter: char) -> String {
    let guarded;
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) && !is_plain_number(js_trim(s)) {
        guarded = format!("'{s}");
        &guarded
    } else {
        s
    };
    if s.contains(['"', '\n', '\r']) || s.contains(delimiter) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// `/^[+-]?\d+(\.\d+)?$/`.
fn is_plain_number(t: &str) -> bool {
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (int, frac) = match t.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (t, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(int) && frac.is_none_or(digits)
}

/// What a flattened record inherits, which `row[key]` reads for a column the
/// record lacks. The site builds each row with plain assignment, so a
/// top-level `"__proto__"` key replaces the prototype instead of adding a
/// column.
#[derive(Debug, Clone, PartialEq)]
pub enum Proto {
    Object,
    Null,
    Array(Vec<Json>),
}

/// One record flattened to dot-separated keys.
#[derive(Debug, Clone)]
pub struct FlatRow {
    pub props: Props,
    pub proto: Proto,
}

/// `Object.prototype`'s methods in V8, `constructor` aside.
const OBJECT_PROTO: [&str; 10] = [
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "toLocaleString",
];

/// `Array.prototype`'s methods in Node 22's V8, `constructor` aside.
const ARRAY_PROTO: [&str; 38] = [
    "at",
    "concat",
    "copyWithin",
    "fill",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "lastIndexOf",
    "pop",
    "push",
    "reverse",
    "shift",
    "unshift",
    "slice",
    "sort",
    "splice",
    "includes",
    "indexOf",
    "join",
    "keys",
    "entries",
    "values",
    "forEach",
    "filter",
    "flat",
    "flatMap",
    "map",
    "every",
    "some",
    "reduce",
    "reduceRight",
    "toReversed",
    "toSorted",
    "toSpliced",
    "with",
    "toLocaleString",
    "toString",
];

/// `String()` of a built-in function, as V8 prints it.
fn native(name: &str) -> Json {
    Json::String(format!("function {name}() {{ [native code] }}"))
}

impl FlatRow {
    /// `row[key]`: an own value, else what the prototype chain holds. A
    /// column named `toString` reads the method, whose text fills the cell
    /// of a record without that key.
    pub fn lookup(&self, key: &str) -> Option<Cow<'_, Json>> {
        if let Some(v) = self.props.get(key) {
            return Some(Cow::Borrowed(v));
        }
        let object = |key: &str| match key {
            "constructor" => Some(native("Object")),
            k if OBJECT_PROTO.contains(&k) => Some(native(k)),
            _ => None,
        };
        match &self.proto {
            Proto::Null => None,
            Proto::Object => object(key).map(Cow::Owned),
            Proto::Array(items) => {
                if let Some(i) = json::array_index(key) {
                    return items.get(i as usize).map(Cow::Borrowed);
                }
                match key {
                    "length" => Some(Json::Number(items.len() as f64)),
                    "constructor" => Some(native("Array")),
                    k if ARRAY_PROTO.contains(&k) => Some(native(k)),
                    k => object(k),
                }
                .map(Cow::Owned)
            }
        }
    }

    /// `out[key] = value` on the row object.
    fn assign(&mut self, key: &str, value: Json) {
        if key == "__proto__" {
            match value {
                Json::Null => self.proto = Proto::Null,
                Json::Array(items) => self.proto = Proto::Array(items),
                // Setting the prototype to anything else does nothing.
                _ => {}
            }
        } else {
            self.props.set(key.to_string(), value);
        }
    }
}

/// The site's `flatten`: nested objects become dot keys, arrays of plain
/// values stay arrays and other arrays become JSON text; a value that is not
/// an object is one column named `value`.
pub fn flatten(value: &Json) -> FlatRow {
    let mut out = FlatRow {
        props: Props::default(),
        proto: Proto::Object,
    };
    flatten_into(value, "", &mut out);
    out
}

fn flatten_into(value: &Json, prefix: &str, out: &mut FlatRow) {
    let key = if prefix.is_empty() { "value" } else { prefix };
    match value {
        Json::Object(entries) => {
            if entries.is_empty() && !prefix.is_empty() {
                out.assign(prefix, Json::String(String::new()));
            }
            for (k, v) in entries {
                if prefix.is_empty() {
                    flatten_into(v, k, out);
                } else {
                    flatten_into(v, &format!("{prefix}.{k}"), out);
                }
            }
        }
        Json::Array(items) => {
            let plain = items.iter().all(|v| !matches!(v, Json::Array(_) | Json::Object(_)));
            let v = if plain {
                value.clone()
            } else {
                Json::String(json::stringify(value, Indent::None))
            };
            out.assign(key, v);
        }
        v => out.assign(key, v.clone()),
    }
}

/// The site's `recordsOf`: the value itself when it is an array, else the
/// first array among an object's values, else the object as one record.
/// `None` for anything that is not an array or object.
pub fn records_of(v: &Json) -> Option<&[Json]> {
    match v {
        Json::Array(items) => Some(items),
        Json::Object(entries) => Some(match entries.iter().find(|(_, v)| matches!(v, Json::Array(_))) {
            Some((_, Json::Array(items))) => items,
            _ => std::slice::from_ref(v),
        }),
        _ => None,
    }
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

/// The site's `csvToJson`. `delimiter` None means detect it. The text must
/// already have its byte-order mark removed.
pub fn csv_to_json(text: &str, delimiter: Option<char>, header: bool, types: bool) -> Result<CsvToJson, CsvError> {
    let delimiter = delimiter.unwrap_or_else(|| detect_delimiter(text));
    let rows = parse(text, delimiter);
    if rows.is_empty() {
        return Err(CsvError::NoRows);
    }
    let cell = |s: Option<&String>| {
        let s = s.map_or("", String::as_str);
        if types {
            typed_value(s)
        } else {
            Json::String(s.to_string())
        }
    };
    let (data, columns): (Vec<Json>, usize) = if header {
        let head = header_names(&rows[0]);
        let data = rows[1..]
            .iter()
            .map(|r| {
                let mut props = Props::default();
                for (i, h) in head.iter().enumerate() {
                    props.set(h.clone(), cell(r.get(i)));
                }
                props.finish()
            })
            .collect();
        (data, head.len())
    } else {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        (
            rows.iter()
                .map(|r| Json::Array(r.iter().map(|v| cell(Some(v))).collect()))
                .collect(),
            columns,
        )
    };
    let count = data.len();
    let json = json::stringify(&Json::Array(data), Indent::Spaces(2)) + "\n";
    Ok(CsvToJson {
        json,
        rows: count,
        columns,
        delimiter,
    })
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

/// The site's `jsonToCsv`: CRLF line endings, and a byte-order mark first
/// when `bom` is set. The text must already have its byte-order mark removed.
pub fn json_to_csv(text: &str, delimiter: char, bom: bool) -> Result<JsonToCsv, JsonToCsvError> {
    let value = json::parse(text).map_err(JsonToCsvError::Parse)?;
    let records = records_of(&value).filter(|r| !r.is_empty()).ok_or(JsonToCsvError::NoRecords)?;
    let d = delimiter.to_string();
    let (lines, columns): (Vec<String>, usize) = if records.iter().all(|r| matches!(r, Json::Array(_))) {
        let mut columns = 0;
        let mut lines = Vec::with_capacity(records.len());
        for r in records {
            let Json::Array(items) = r else { continue };
            columns = columns.max(items.len());
            let cells: Vec<String> = items
                .iter()
                .map(|v| match v {
                    Json::Array(_) | Json::Object(_) => csv_cell(&json::stringify(v, Indent::None), delimiter),
                    v => csv_cell(&cell_text(Some(v)), delimiter),
                })
                .collect();
            lines.push(cells.join(&d));
        }
        (lines, columns)
    } else {
        let flat: Vec<FlatRow> = records.iter().map(flatten).collect();
        let mut keys: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str, Hasher> = HashSet::default();
        for row in &flat {
            for k in row.props.keys() {
                if seen.insert(k) {
                    keys.push(k);
                }
            }
        }
        let mut lines = Vec::with_capacity(flat.len() + 1);
        lines.push(keys.iter().map(|k| csv_cell(k, delimiter)).collect::<Vec<_>>().join(&d));
        for row in &flat {
            let cells: Vec<String> = keys
                .iter()
                .map(|k| csv_cell(&cell_text(row.lookup(k).as_deref()), delimiter))
                .collect();
            lines.push(cells.join(&d));
        }
        (lines, keys.len())
    };
    let mut csv = String::new();
    if bom {
        csv.push('\u{FEFF}');
    }
    csv.push_str(&lines.join("\r\n"));
    csv.push_str("\r\n");
    Ok(JsonToCsv {
        csv,
        rows: records.len(),
        columns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(rows: &[Vec<&str>]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    // Expected values come from Node 22 running the site's own functions.
    #[test]
    fn parses_like_parse_csv() {
        let cases: Vec<(&str, char, Vec<Vec<&str>>)> = vec![
            (
                "a,b\r\n\"x, y\",\"say \"\"hi\"\"\"\n\"two\nlines\",3\n",
                ',',
                vec![vec!["a", "b"], vec!["x, y", "say \"hi\""], vec!["two\nlines", "3"]],
            ),
            ("\u{feff}a;b", ';', vec![vec!["a", "b"]]),
            ("", ',', vec![]),
            ("\n\n\r\n", ',', vec![]),
            (",", ',', vec![vec!["", ""]]),
            ("a", ',', vec![vec!["a"]]),
            ("a,b\r\r1,2", ',', vec![vec!["a", "b"], vec!["1", "2"]]),
            ("x\"y\",z", ',', vec![vec!["x\"y\"", "z"]]),
            ("\"a\"b,c", ',', vec![vec!["ab", "c"]]),
            ("\"unterminated,x\ny", ',', vec![vec!["unterminated,x\ny"]]),
            ("a,,b\n,,\n", ',', vec![vec!["a", "", "b"], vec!["", "", ""]]),
            ("a\tb\n1\t2", '\t', vec![vec!["a", "b"], vec!["1", "2"]]),
            ("a|b", '|', vec![vec!["a", "b"]]),
            ("a\"b", '"', vec![vec!["a", "b"]]),
            ("x\"\"y", '"', vec![vec!["x", "y"]]),
            ("a\nb\nc", '\n', vec![vec!["a", "b", "c"]]),
            ("\u{feff}\u{feff}a,b", ',', vec![vec!["\u{feff}a", "b"]]),
            ("\"\"", ',', vec![]),
            ("\"\",\"\"", ',', vec![vec!["", ""]]),
            ("a,b\n\"\"\n", ',', vec![vec!["a", "b"]]),
            ("é,日本,😀", ',', vec![vec!["é", "日本", "😀"]]),
            ("a😀b", '😀', vec![vec!["a😀b"]]),
        ];
        for (text, d, rows) in cases {
            assert_eq!(parse(text, d), strings(&rows), "{text:?} {d:?}");
        }
    }

    #[test]
    fn parses_quotes_doubled_quotes_line_breaks_and_crlf() {
        assert_eq!(
            parse("a,b\r\n\"x, y\",\"say \"\"hi\"\"\"\n\"two\nlines\",3\n", ','),
            strings(&[vec!["a", "b"], vec!["x, y", "say \"hi\""], vec!["two\nlines", "3"]])
        );
        assert_eq!(parse("\u{feff}a;b", ';'), strings(&[vec!["a", "b"]]));
    }

    #[test]
    fn detects_like_detect_delimiter() {
        let cases: &[(&str, char)] = &[
        ("a;b;c\n1;2;3", ';'),
        ("a\tb\n1\t2", '\t'),
        ("name,note\n\"Ada\",\"a; b\"", ','),
        ("", ','),
        ("a", ','),
        ("a|b|c\n1|2|3", '|'),
        ("a;b\n1;2\n3,4,5,6,7,8\n", ';'),
        ("a,b;c\n1,2;3", ','),
        ("a;b\r\n1;2\r\n", ';'),
        ("\n\n  \na;b", ';'),
        (" , \n1,2", ','),
        ("a|b\na|b\na;b;c;d", '|'),
        ("x,y\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n1;2;3\n", ','),
        ];
        for &(text, d) in cases {
            assert_eq!(detect_delimiter(text), d, "{text:?}");
        }
    }

    #[test]
    fn types_values_like_typed_value() {
        let cases: &[(&str, &str)] = &[
            ("42", "42"),
            ("-1.5", "-1.5"),
            ("007", "\"007\""),
            ("true", "true"),
            ("false", "false"),
            ("", "null"),
            (" ", "null"),
            (" 42 ", "42"),
            ("1e5", "100000"),
            ("1e5x", "\"1e5x\""),
            ("-0", "0"),
            ("1e400", "null"),
            ("123456789012345", "123456789012345"),
            ("1234567890123456", "\"1234567890123456\""),
            ("\u{a0} 7 \u{feff}", "7"),
            ("TRUE", "\"TRUE\""),
            ("null", "\"null\""),
            ("0.5", "0.5"),
            (".5", "\".5\""),
            ("5.", "\"5.\""),
            ("+5", "\"+5\""),
            ("1E+2", "100"),
            ("\u{85} 1", "\"\u{85} 1\""),
        ];
        for &(s, json) in cases {
            assert_eq!(json::stringify(&typed_value(s), Indent::None), json, "{s:?}");
        }
    }

    #[test]
    fn names_headers_like_header_names() {
        let cases: Vec<(Vec<&str>, Vec<&str>)> = vec![
            (vec!["id", "", "id"], vec!["id", "column_2", "id_2"]),
            (vec!["a", "a", "a", "a_2"], vec!["a", "a_2", "a_3", "a_2"]),
            (vec!["a_2", "a", "a"], vec!["a_2", "a", "a_2"]),
            (vec![" x ", "x", "  "], vec!["x", "x_2", "column_3"]),
            (vec!["", "", ""], vec!["column_1", "column_2", "column_3"]),
        ];
        for (row, names) in cases {
            let row: Vec<String> = row.iter().map(|s| s.to_string()).collect();
            assert_eq!(header_names(&row), names, "{row:?}");
        }
    }

    #[test]
    fn guards_and_quotes_cells_like_csv_cell() {
        let cases: &[(&str, char, &str)] = &[
            ("=HYPERLINK(\"http://x\")", ',', "\"'=HYPERLINK(\"\"http://x\"\")\""),
            ("+cmd", ',', "'+cmd"),
            ("@SUM(A1)", ',', "'@SUM(A1)"),
            ("-2+3", ',', "'-2+3"),
            ("-12.5", ',', "-12.5"),
            ("+44", ',', "+44"),
            ("Paper, A4", ',', "\"Paper, A4\""),
            ("a;b", ';', "\"a;b\""),
            ("a;b", ',', "a;b"),
            ("0", ',', "0"),
            ("a0", ',', "a0"),
            ("\tx", ',', "'\tx"),
            ("\tx", '\t', "\"'\tx\""),
            ("\rx", ',', "\"'\rx\""),
            (" -5 ", ',', " -5 "),
            ("-5 ", ',', "-5 "),
            ("\u{a0}-5", ',', "\u{a0}-5"),
            ("-", ',', "'-"),
            ("", ',', ""),
            ("line\nbreak", ',', "\"line\nbreak\""),
            ("q\"q", ',', "\"q\"\"q\""),
            ("-1e-7", ',', "'-1e-7"),
            ("- 1", ',', "'- 1"),
            ("x", 'x', "\"x\""),
        ];
        for &(s, d, cell) in cases {
            assert_eq!(csv_cell(s, d), cell, "{s:?} {d:?}");
        }
        assert_eq!(cell_text(Some(&json::parse(r#"["a","b"]"#).unwrap())), "a; b");
        assert_eq!(cell_text(None), "");
        assert_eq!(cell_text(Some(&Json::Null)), "");
        assert_eq!(cell_text(Some(&Json::Bool(true))), "true");
        assert_eq!(cell_text(Some(&Json::Number(-1.5e-7))), "-1.5e-7");
    }

    /// Text, delimiter, header, types; then JSON, rows, columns, delimiter.
    type CsvCase<'a> = (&'a str, Option<char>, bool, bool, &'a str, usize, usize, char);

    #[test]
    fn converts_csv_to_json_like_csv_to_json() {
        let cases: &[CsvCase] = &[
        ("name;age;zip\nAda;36;01234\n", None, true, true, "[\n  {\n    \"name\": \"Ada\",\n    \"age\": 36,\n    \"zip\": \"01234\"\n  }\n]\n", 1, 3, ';'),
        ("a,b\n1,2\n3", None, true, true, "[\n  {\n    \"a\": 1,\n    \"b\": 2\n  },\n  {\n    \"a\": 3,\n    \"b\": null\n  }\n]\n", 2, 2, ','),
        ("a,b\n1,2\n3", None, false, true, "[\n  [\n    \"a\",\n    \"b\"\n  ],\n  [\n    1,\n    2\n  ],\n  [\n    3\n  ]\n]\n", 3, 2, ','),
        ("a,b\n1,2\n3", None, true, false, "[\n  {\n    \"a\": \"1\",\n    \"b\": \"2\"\n  },\n  {\n    \"a\": \"3\",\n    \"b\": \"\"\n  }\n]\n", 2, 2, ','),
        ("a,b\n1,2\n3", None, false, false, "[\n  [\n    \"a\",\n    \"b\"\n  ],\n  [\n    \"1\",\n    \"2\"\n  ],\n  [\n    \"3\"\n  ]\n]\n", 3, 2, ','),
        ("h1,h1,,h1_2, h1 \n1,2,3,4,5,6", None, true, true, "[\n  {\n    \"h1\": 1,\n    \"h1_2\": 4,\n    \"column_3\": 3,\n    \"h1_3\": 5\n  }\n]\n", 1, 5, ','),
        ("007,1e5,1e5x,  42  ,true , false,null,-0,1e400,123456789012345,1234567890123456,-1.50,1E3, \u{a0}", Some(','), false, true, "[\n  [\n    \"007\",\n    100000,\n    \"1e5x\",\n    42,\n    true,\n    false,\n    \"null\",\n    0,\n    null,\n    123456789012345,\n    \"1234567890123456\",\n    -1.5,\n    1000,\n    null\n  ]\n]\n", 1, 14, ','),
        ("b,a,2,1,10,01\nx,y,z,w,v,u", None, true, true, "[\n  {\n    \"1\": \"w\",\n    \"2\": \"z\",\n    \"10\": \"v\",\n    \"b\": \"x\",\n    \"a\": \"y\",\n    \"01\": \"u\"\n  }\n]\n", 1, 6, ','),
        ("constructor,__proto__,toString,0\n1,2,3,4", Some(','), true, true, "[\n  {\n    \"0\": 4,\n    \"constructor\": 1,\n    \"__proto__\": 2,\n    \"toString\": 3\n  }\n]\n", 1, 4, ','),
        ("a\tb\r\n1\t2\r", Some('\t'), true, true, "[\n  {\n    \"a\": 1,\n    \"b\": 2\n  }\n]\n", 1, 2, '\t'),
        ("only header", None, true, true, "[]\n", 0, 1, ','),
        ("x\n\n\ny", None, true, true, "[\n  {\n    \"x\": \"y\"\n  }\n]\n", 1, 1, ','),
        ("\"a\nb\",c\n\"x\"\"y\",z", None, true, false, "[\n  {\n    \"a\\nb\": \"x\\\"y\",\n    \"c\": \"z\"\n  }\n]\n", 1, 2, ','),
        ("é;日本\n😀;ü", None, true, true, "[\n  {\n    \"é\": \"😀\",\n    \"日本\": \"ü\"\n  }\n]\n", 1, 2, ';'),
        ("a|b|c\n1|2|3", None, true, true, "[\n  {\n    \"a\": 1,\n    \"b\": 2,\n    \"c\": 3\n  }\n]\n", 1, 3, '|'),
        ("1,2\n3,4", Some(';'), true, true, "[\n  {\n    \"1,2\": \"3,4\"\n  }\n]\n", 1, 1, ';'),
        ("a,b\n1,2,3,4", Some(','), true, true, "[\n  {\n    \"a\": 1,\n    \"b\": 2\n  }\n]\n", 1, 2, ','),
        ("0.1,0.30000000000000004,1e21,1e-7", Some(','), false, true, "[\n  [\n    0.1,\n    \"0.30000000000000004\",\n    1e+21,\n    1e-7\n  ]\n]\n", 1, 4, ','),
        ];
        for &(text, d, header, types, json, rows, columns, delimiter) in cases {
            let r = csv_to_json(text, d, header, types).unwrap();
            assert_eq!(
                (r.json.as_str(), r.rows, r.columns, r.delimiter),
                (json, rows, columns, delimiter),
                "{text:?}"
            );
        }
    }

    #[test]
    fn converts_csv_to_json_records() {
        let r = csv_to_json("name;age;zip\nAda;36;01234\n", None, true, true).unwrap();
        assert_eq!(
            json::parse(&r.json).unwrap(),
            json::parse(r#"[{"name":"Ada","age":36,"zip":"01234"}]"#).unwrap()
        );
        assert_eq!((r.rows, r.columns, r.delimiter), (1, 3, ';'));
        assert_eq!(csv_to_json("", None, true, true).err(), Some(CsvError::NoRows));
        assert_eq!(csv_to_json("\n\r\n\n", Some(','), false, true).err(), Some(CsvError::NoRows));
    }

    #[test]
    fn converts_json_to_csv_like_json_to_csv() {
        let cases: &[(&str, char, bool, &str, usize, usize)] = &[
        ("{\"data\":[{\"name\":\"Ada\",\"address\":{\"city\":\"London\"},\"tags\":[\"a\",\"b\"]},{\"name\":\"=cmd()\",\"extra\":1}]}", ',', false, "name,address.city,tags,extra\r\nAda,London,a; b,\r\n'=cmd(),,,1\r\n", 2, 4),
        ("{\"data\":[{\"name\":\"Ada\",\"address\":{\"city\":\"London\"},\"tags\":[\"a\",\"b\"]},{\"name\":\"=cmd()\",\"extra\":1}]}", ',', true, "\u{feff}name,address.city,tags,extra\r\nAda,London,a; b,\r\n'=cmd(),,,1\r\n", 2, 4),
        ("[[\"a;b\", 1]]", ';', true, "\u{feff}\"a;b\";1\r\n", 1, 2),
        ("[{\"a\":1},{\"constructor\":2}]", ',', false, "a,constructor\r\n1,function Object() { [native code] }\r\n,2\r\n", 2, 2),
        ("[{\"toString\":1},{\"b\":2},{\"valueOf\":3,\"hasOwnProperty\":4}]", ',', false, "toString,b,valueOf,hasOwnProperty\r\n1,,function valueOf() { [native code] },function hasOwnProperty() { [native code] }\r\nfunction toString() { [native code] },2,function valueOf() { [native code] },function hasOwnProperty() { [native code] }\r\nfunction toString() { [native code] },,3,4\r\n", 3, 4),
        ("[{\"__proto__\":[7,8],\"a\":1},{\"0\":5,\"length\":3,\"map\":1,\"toString\":2,\"constructor\":4,\"valueOf\":9,\"x\":1}]", ',', false, "a,0,length,map,toString,constructor,valueOf,x\r\n1,7,2,function map() { [native code] },function toString() { [native code] },function Array() { [native code] },function valueOf() { [native code] },\r\n,5,3,1,2,4,9,1\r\n", 2, 8),
        ("[{\"__proto__\":null},{\"toString\":1,\"a\":2}]", ',', false, "toString,a\r\n,\r\n1,2\r\n", 2, 2),
        ("[{\"__proto__\":5,\"a\":1}]", ',', false, "a\r\n1\r\n", 1, 1),
        ("[{\"__proto__\":{\"x\":1}},{\"a\":1}]", ',', false, "__proto__.x,a\r\n1,\r\n,1\r\n", 2, 2),
        ("[{\"\":1},{\"\":{\"x\":1}},{\"\":{}},{\"a\":{\"\":2}}]", ',', false, "value,x,a.\r\n1,,\r\n,1,\r\n,,\r\n,,2\r\n", 4, 3),
        ("[{\"b\":1,\"2\":2,\"a\":{\"1\":3}},{\"1\":0}]", ',', false, "2,b,a.1,1\r\n2,1,3,\r\n,,,0\r\n", 2, 4),
        ("[{\"a.b\":1,\"a\":{\"b\":2}}]", ',', false, "a.b\r\n2\r\n", 1, 1),
        ("[5,\"x\",null,true,[1,2],{\"a\":1}]", ',', false, "value,a\r\n5,\r\nx,\r\n,\r\ntrue,\r\n1; 2,\r\n,1\r\n", 6, 2),
        ("{\"x\":{\"y\":1},\"rows\":[1,2]}", ',', false, "value\r\n1\r\n2\r\n", 2, 1),
        ("{\"x\":1}", ',', false, "x\r\n1\r\n", 1, 1),
        ("[[],[1,[2,{\"a\":\"b\"}]],[null,true,\"=x\",\"-1e-7\",-1e-7,1e21]]", ',', false, "\r\n1,\"[2,{\"\"a\"\":\"\"b\"\"}]\"\r\n,true,'=x,'-1e-7,'-1e-7,1e+21\r\n", 3, 6),
        ("[{\"a\":[1,[2]]},{\"a\":[]},{\"a\":{}}]", ';', false, "a\r\n[1,[2]]\r\n\r\n\r\n", 3, 1),
        ("[{\"a\":\"line\\nbreak\",\"b\":\"q\\\"x\",\"c\":\"a,b\",\"d\":\"\\t=1\",\"e\":\"\\r\",\"f\":\" -5 \",\"g\":\"+5.\",\"h\":\"-5.5\",\"i\":\"@x\",\"j\":\"+44\"}]", ',', false, "a,b,c,d,e,f,g,h,i,j\r\n\"line\nbreak\",\"q\"\"x\",\"a,b\",'\t=1,\"'\r\", -5 ,'+5.,-5.5,'@x,+44\r\n", 1, 10),
        ("[{\"n\":1e400},{\"n\":-1e400},{\"n\":-0},{\"n\":1.5e-7},{\"n\":123456789012345680000},{\"n\":0.1}]", ',', false, "n\r\nInfinity\r\n'-Infinity\r\n0\r\n1.5e-7\r\n123456789012345680000\r\n0.1\r\n", 6, 1),
        ("[{\"a\":\"x y\"}]", ' ', false, "a\r\n\"x y\"\r\n", 1, 1),
        ("[{\"a\":\"tab\\there\"}]", '\t', false, "a\r\n\"tab\there\"\r\n", 1, 1),
        ("[{\"a\":[null,\"x\",true,1.5]}]", ',', false, "a\r\n; x; true; 1.5\r\n", 1, 1),
        ];
        for &(text, d, bom, csv, rows, columns) in cases {
            let r = json_to_csv(text, d, bom).unwrap();
            assert_eq!((r.csv.as_str(), r.rows, r.columns), (csv, rows, columns), "{text:?} {d:?}");
        }
    }

    #[test]
    fn converts_json_to_csv_with_nested_columns_and_safe_cells() {
        let json = r#"{"data":[{"name":"Ada","address":{"city":"London"},"tags":["a","b"]},{"name":"=cmd()","extra":1}]}"#;
        let r = json_to_csv(json, ',', false).unwrap();
        assert_eq!(r.csv, "name,address.city,tags,extra\r\nAda,London,a; b,\r\n'=cmd(),,,1\r\n");
        assert!(json_to_csv(r#"[["a;b", 1]]"#, ';', true).unwrap().csv.contains("\"a;b\";1"));
        assert_eq!(records_of(&Json::Number(5.0)), None);
        let flat = flatten(&json::parse(r#"{"a":{"b":{"c":1}},"d":[{"x":1}]}"#).unwrap());
        assert_eq!(flat.props.keys(), ["a.b.c", "d"]);
        assert_eq!(flat.lookup("a.b.c").as_deref(), Some(&Json::Number(1.0)));
        assert_eq!(flat.lookup("d").as_deref(), Some(&Json::String(r#"[{"x":1}]"#.into())));
    }

    #[test]
    fn keeps_csv_cell_safe() {
        assert_eq!(["0", "a0"].map(|s| csv_cell(s, ',')), ["0", "a0"]);
        assert_eq!(csv_cell("a;b", ';'), "\"a;b\"");
    }

    #[test]
    fn json_to_csv_errors() {
        for text in ["5", "null", "\"x\"", "[]", "{\"a\":[]}", "true"] {
            assert_eq!(json_to_csv(text, ',', true).err(), Some(JsonToCsvError::NoRecords), "{text}");
        }
        assert_eq!(json_to_csv("{}", ',', false).unwrap().csv, "\r\n\r\n");
        let e = json::parse("[1,]").unwrap_err();
        assert_eq!(json_to_csv("[1,]", ',', true).err(), Some(JsonToCsvError::Parse(e)));
    }

    #[test]
    fn javascript_white_space() {
        assert_eq!(js_trim("\u{feff}\u{a0} x \u{3000}"), "x");
        assert_eq!(js_trim("\u{85}x"), "\u{85}x");
        assert_eq!(split_lines("a\r\nb\r").collect::<Vec<_>>(), ["a", "b\r"]);
    }

    #[test]
    fn delimiters_outside_the_bmp_never_split() {
        assert_eq!(parse("a😀b", '😀'), strings(&[vec!["a😀b"]]));
    }
}
