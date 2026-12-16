//! JSON with the same results as JavaScript's `JSON.parse` and
//! `JSON.stringify`, and the site's `formatJson`, `jsonErrorAt`, `sortKeys`
//! and `jsonStats`.
//!
//! Objects keep JavaScript's property order: keys that are array indices
//! (`"0"` to `"4294967294"`, written without leading zeros) come first in
//! ascending numeric order, then the other keys in the order they were first
//! added. A repeated key keeps its first position and takes its last value.
//!
//! Two things a JavaScript string can hold and a Rust `String` cannot:
//! a lone surrogate escape such as `"\uD800"` parses to U+FFFD, so it prints
//! as that character rather than as `"\ud800"`, and two keys that differ only
//! in lone surrogates become the same key.

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// Where and why `parse` failed, as the site's `jsonErrorAt` reports it.
/// `line` and `column` start at 1 and count UTF-16 code units; both are 0
/// when there is no position to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub column: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indent {
    None,
    /// Capped at 10, as `JSON.stringify` does; 0 means no indentation.
    Spaces(usize),
    Tab,
}

/// The deepest nesting of arrays and objects `parse` accepts. JavaScript has
/// no such limit in `JSON.parse`, but `JSON.stringify` runs out of stack at a
/// few thousand levels, so the site fails on such input too. The limit keeps
/// this crate's recursive functions well inside a WebAssembly stack.
pub const MAX_DEPTH: usize = 1000;

/// The reason `jsonErrorAt` gives when the text stops before the value ends.
pub const ENDS_EARLY: &str = "The text ends too early";

/* ------------------------------------------------------------ objects */

type Index = HashMap<String, usize, BuildHasherDefault<DefaultHasher>>;

/// The array index a key stands for, as JavaScript orders object keys.
pub fn array_index(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    if b.is_empty() || b.len() > 10 || !b.iter().all(u8::is_ascii_digit) || (b[0] == b'0' && b.len() > 1) {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    (n <= 4_294_967_294).then_some(n as u32)
}

/// Puts entries in JavaScript's property order: array-index keys first in
/// numeric order, then the rest as they were added.
pub fn js_order(entries: Vec<(String, Json)>) -> Vec<(String, Json)> {
    if !entries.iter().any(|(k, _)| array_index(k).is_some()) {
        return entries;
    }
    let (mut first, rest): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(k, _)| array_index(k).is_some());
    first.sort_by_key(|(k, _)| array_index(k));
    first.extend(rest);
    first
}

/// A JavaScript object being built: assigning a key that is already there
/// keeps its place and replaces its value.
#[derive(Debug, Default, Clone)]
pub struct Props {
    entries: Vec<(String, Json)>,
    index: Option<Index>,
}

impl Props {
    const LINEAR: usize = 16;

    fn find(&mut self, key: &str) -> Option<usize> {
        if self.index.is_none() && self.entries.len() >= Self::LINEAR {
            let mut ix = Index::default();
            for (i, (k, _)) in self.entries.iter().enumerate() {
                ix.insert(k.clone(), i);
            }
            self.index = Some(ix);
        }
        match &self.index {
            Some(ix) => ix.get(key).copied(),
            None => self.entries.iter().position(|(k, _)| k == key),
        }
    }

    /// `object[key] = value`.
    pub fn set(&mut self, key: String, value: Json) {
        match self.find(&key) {
            Some(i) => self.entries[i].1 = value,
            None => {
                if let Some(ix) = &mut self.index {
                    ix.insert(key.clone(), self.entries.len());
                }
                self.entries.push((key, value));
            }
        }
    }

    /// The value of an own property.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match &self.index {
            Some(ix) => ix.get(key).map(|&i| &self.entries[i].1),
            None => self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The keys in JavaScript's order, as `Object.keys` lists them.
    pub fn keys(&self) -> Vec<&str> {
        let mut first: Vec<(u32, &str)> = Vec::new();
        let mut rest = Vec::with_capacity(self.entries.len());
        for (k, _) in &self.entries {
            match array_index(k) {
                Some(n) => first.push((n, k)),
                None => rest.push(k.as_str()),
            }
        }
        first.sort_by_key(|(n, _)| *n);
        first.into_iter().map(|(_, k)| k).chain(rest).collect()
    }

    /// The finished object, in JavaScript's order.
    pub fn finish(self) -> Json {
        Json::Object(js_order(self.entries))
    }
}

/* ------------------------------------------------------------ parse */

/// `JSON.parse(text)`. On failure the error is what `jsonErrorAt` reports.
pub fn parse(text: &str) -> Result<Json, ParseError> {
    let result = Parser {
        text,
        b: text.as_bytes(),
        i: 0,
    }
    .run();
    match result {
        Ok(v) => Ok(v),
        Err(Fail::Syntax) => Err(syntax_error(text)),
        Err(Fail::TooDeep(at)) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            if !matches!(v8_scan(&units), V8::Valid) {
                return Err(syntax_error(text));
            }
            let offset = text[..at].encode_utf16().count();
            let (line, column) = line_column(&units, offset);
            Err(ParseError {
                line,
                column,
                reason: format!("It nests arrays and objects more than {MAX_DEPTH} levels deep"),
            })
        }
    }
}

enum Fail {
    Syntax,
    /// Byte offset of the bracket that went past `MAX_DEPTH`.
    TooDeep(usize),
}

enum Frame {
    Array(Vec<Json>),
    /// The object so far and the key waiting for its value.
    Object(Props, String),
}

struct Parser<'a> {
    text: &'a str,
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.b.get(self.i) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn run(&mut self) -> Result<Json, Fail> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            self.ws();
            let mut value = match self.peek() {
                Some(c @ (b'{' | b'[')) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(Fail::TooDeep(self.i));
                    }
                    self.i += 1;
                    self.ws();
                    if c == b'[' {
                        if self.peek() == Some(b']') {
                            self.i += 1;
                            Json::Array(Vec::new())
                        } else {
                            stack.push(Frame::Array(Vec::new()));
                            continue;
                        }
                    } else if self.peek() == Some(b'}') {
                        self.i += 1;
                        Json::Object(Vec::new())
                    } else {
                        let key = self.key()?;
                        stack.push(Frame::Object(Props::default(), key));
                        continue;
                    }
                }
                Some(b'"') => Json::String(self.string()?),
                Some(b't') => self.literal("true", Json::Bool(true))?,
                Some(b'f') => self.literal("false", Json::Bool(false))?,
                Some(b'n') => self.literal("null", Json::Null)?,
                Some(b'-' | b'0'..=b'9') => Json::Number(self.number()?),
                _ => return Err(Fail::Syntax),
            };
            loop {
                match stack.last_mut() {
                    None => {
                        self.ws();
                        return if self.i == self.b.len() { Ok(value) } else { Err(Fail::Syntax) };
                    }
                    Some(Frame::Array(items)) => {
                        items.push(value);
                        self.ws();
                        match self.peek() {
                            Some(b',') => {
                                self.i += 1;
                                break;
                            }
                            Some(b']') => {
                                self.i += 1;
                                let Some(Frame::Array(items)) = stack.pop() else { unreachable!() };
                                value = Json::Array(items);
                            }
                            _ => return Err(Fail::Syntax),
                        }
                    }
                    Some(Frame::Object(props, key)) => {
                        props.set(std::mem::take(key), value);
                        self.ws();
                        match self.peek() {
                            Some(b',') => {
                                self.i += 1;
                                self.ws();
                                *key = self.key()?;
                                break;
                            }
                            Some(b'}') => {
                                self.i += 1;
                                let Some(Frame::Object(props, _)) = stack.pop() else {
                                    unreachable!()
                                };
                                value = props.finish();
                            }
                            _ => return Err(Fail::Syntax),
                        }
                    }
                }
            }
        }
    }

    /// A property name and its colon.
    fn key(&mut self) -> Result<String, Fail> {
        if self.peek() != Some(b'"') {
            return Err(Fail::Syntax);
        }
        let key = self.string()?;
        self.ws();
        if self.peek() != Some(b':') {
            return Err(Fail::Syntax);
        }
        self.i += 1;
        Ok(key)
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, Fail> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(value)
        } else {
            Err(Fail::Syntax)
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while let Some(b'0'..=b'9') = self.peek() {
            self.i += 1;
        }
        self.i - start
    }

    fn number(&mut self) -> Result<f64, Fail> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(Fail::Syntax),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return Err(Fail::Syntax);
            }
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.i += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.i += 1;
            }
            if self.digits() == 0 {
                return Err(Fail::Syntax);
            }
        }
        // Rust's parser rounds correctly, as JavaScript's does; too large is infinity.
        self.text[start..self.i].parse().map_err(|_| Fail::Syntax)
    }

    fn hex4(&self, at: usize) -> Option<u16> {
        let s = self.b.get(at..at + 4)?;
        let mut n = 0u16;
        for &c in s {
            n = n * 16 + (c as char).to_digit(16)? as u16;
        }
        Some(n)
    }

    fn string(&mut self) -> Result<String, Fail> {
        self.i += 1;
        let mut out = String::new();
        let mut run = self.i;
        loop {
            match self.peek() {
                None => return Err(Fail::Syntax),
                Some(b'"') => {
                    out.push_str(&self.text[run..self.i]);
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    out.push_str(&self.text[run..self.i]);
                    let simple = match self.b.get(self.i + 1) {
                        Some(b'"') => Some('"'),
                        Some(b'\\') => Some('\\'),
                        Some(b'/') => Some('/'),
                        Some(b'b') => Some('\u{8}'),
                        Some(b'f') => Some('\u{c}'),
                        Some(b'n') => Some('\n'),
                        Some(b'r') => Some('\r'),
                        Some(b't') => Some('\t'),
                        Some(b'u') => None,
                        _ => return Err(Fail::Syntax),
                    };
                    if let Some(c) = simple {
                        out.push(c);
                        self.i += 2;
                    } else {
                        let unit = self.hex4(self.i + 2).ok_or(Fail::Syntax)?;
                        self.i += 6;
                        let c = match unit {
                            0xD800..=0xDBFF => {
                                let low = (self.b.get(self.i) == Some(&b'\\') && self.b.get(self.i + 1) == Some(&b'u'))
                                    .then(|| self.hex4(self.i + 2))
                                    .flatten()
                                    .filter(|l| (0xDC00..=0xDFFF).contains(l));
                                match low {
                                    Some(low) => {
                                        self.i += 6;
                                        let cp = 0x10000 + (((unit as u32) - 0xD800) << 10) + (low as u32 - 0xDC00);
                                        char::from_u32(cp).unwrap_or('\u{FFFD}')
                                    }
                                    None => '\u{FFFD}',
                                }
                            }
                            0xDC00..=0xDFFF => '\u{FFFD}',
                            u => char::from_u32(u as u32).unwrap_or('\u{FFFD}'),
                        };
                        out.push(c);
                    }
                    run = self.i;
                }
                Some(c) if c < 0x20 => return Err(Fail::Syntax),
                Some(_) => self.i += 1,
            }
        }
    }
}

/* ------------------------------------------------------------ errors */

fn is_ws(u: u16) -> bool {
    matches!(u, 0x20 | 0x09 | 0x0A | 0x0D)
}

fn is_digit(u: Option<&u16>) -> bool {
    matches!(u, Some(0x30..=0x39))
}

/// Line and column of a UTF-16 offset, as `jsonErrorAt` counts them.
fn line_column(s: &[u16], offset: usize) -> (usize, usize) {
    let before = &s[..offset.min(s.len())];
    let line = 1 + before.iter().filter(|&&u| u == 0x0A).count();
    let column = match before.iter().rposition(|&u| u == 0x0A) {
        Some(nl) => offset - nl,
        None => offset + 1,
    };
    (line, column)
}

/// `JSON.stringify` of a one-unit string.
fn quote_unit(u: u16) -> String {
    match u {
        0x22 => "\"\\\"\"".into(),
        0x5C => "\"\\\\\"".into(),
        0x08 => "\"\\b\"".into(),
        0x0C => "\"\\f\"".into(),
        0x0A => "\"\\n\"".into(),
        0x0D => "\"\\r\"".into(),
        0x09 => "\"\\t\"".into(),
        0..=0x1F | 0xD800..=0xDFFF => format!("\"\\u{u:04x}\""),
        _ => format!("\"{}\"", char::from_u32(u as u32).unwrap_or('\u{FFFD}')),
    }
}

/// What `jsonErrorAt(text, err)` returns for text that `JSON.parse` rejects.
fn syntax_error(text: &str) -> ParseError {
    let s: Vec<u16> = text.encode_utf16().collect();
    let offset = error_offset(&s);
    let (line, column) = match offset {
        Some(o) => line_column(&s, o),
        None => (0, 0),
    };
    let reason = match offset {
        _ if v8_message_ends_early(&s) => ENDS_EARLY.to_string(),
        Some(o) if o < s.len() => format!("Unexpected {}", quote_unit(s[o])),
        _ => ENDS_EARLY.to_string(),
    };
    ParseError { line, column, reason }
}

/// The site's `jsonErrorOffset`: the first offset where `text` stops being
/// JSON, or `None` when it is valid. Numbers are matched in a 400-unit
/// window, as the site does.
fn error_offset(s: &[u16]) -> Option<usize> {
    let n = s.len();
    let at = |i: usize| s.get(i).copied();
    let mut i = 0usize;
    let mut stack: Vec<u16> = Vec::new();
    macro_rules! ws {
        () => {
            while i < n && is_ws(s[i]) {
                i += 1;
            }
        };
    }
    // The site's string(): i is on the opening quote.
    let string = |i: &mut usize| -> Result<(), ()> {
        *i += 1;
        while *i < n {
            let ch = s[*i];
            if ch == 0x22 {
                *i += 1;
                return Ok(());
            }
            if ch == 0x5C {
                let e = at(*i + 1);
                let hex = *i + 6 <= n
                    && s[*i + 2..*i + 6]
                        .iter()
                        .all(|&u| (u as u8 as u16 == u) && (u as u8).is_ascii_hexdigit());
                if e == Some(0x75) && hex {
                    *i += 6;
                } else if matches!(e, Some(0x22 | 0x5C | 0x2F | 0x62 | 0x66 | 0x6E | 0x72 | 0x74)) {
                    *i += 2;
                } else {
                    return Err(());
                }
            } else if ch < 0x20 {
                return Err(());
            } else {
                *i += 1;
            }
        }
        Err(())
    };
    'value: loop {
        ws!();
        match at(i) {
            Some(0x7B) => {
                i += 1;
                ws!();
                if at(i) == Some(0x7D) {
                    i += 1;
                } else {
                    ws!();
                    if at(i) != Some(0x22) || string(&mut i).is_err() {
                        return Some(i);
                    }
                    ws!();
                    if at(i) != Some(0x3A) {
                        return Some(i);
                    }
                    i += 1;
                    stack.push(0x7B);
                    continue 'value;
                }
            }
            Some(0x5B) => {
                i += 1;
                ws!();
                if at(i) == Some(0x5D) {
                    i += 1;
                } else {
                    stack.push(0x5B);
                    continue 'value;
                }
            }
            Some(0x22) => {
                if string(&mut i).is_err() {
                    return Some(i);
                }
            }
            Some(c @ (0x74 | 0x66 | 0x6E)) => {
                let word: &[u8] = match c {
                    0x74 => b"true",
                    0x66 => b"false",
                    _ => b"null",
                };
                if s.len() >= i + word.len() && s[i..i + word.len()].iter().zip(word).all(|(&a, &b)| a == b as u16) {
                    i += word.len();
                } else {
                    return Some(i);
                }
            }
            _ => match number_match(&s[i..n.min(i + 400)]) {
                Some(len) => i += len,
                None => return Some(i),
            },
        }
        loop {
            match stack.last() {
                None => {
                    ws!();
                    return (i < n).then_some(i);
                }
                Some(&open) => {
                    ws!();
                    let close = if open == 0x7B { 0x7D } else { 0x5D };
                    match at(i) {
                        Some(0x2C) => {
                            i += 1;
                            if open == 0x7B {
                                ws!();
                                if at(i) != Some(0x22) || string(&mut i).is_err() {
                                    return Some(i);
                                }
                                ws!();
                                if at(i) != Some(0x3A) {
                                    return Some(i);
                                }
                                i += 1;
                            }
                            continue 'value;
                        }
                        Some(c) if c == close => {
                            i += 1;
                            stack.pop();
                        }
                        _ => return Some(i),
                    }
                }
            }
        }
    }
}

/// Length of the match of `/^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/`.
fn number_match(w: &[u16]) -> Option<usize> {
    let mut j = 0;
    if w.first() == Some(&0x2D) {
        j += 1;
    }
    match w.get(j) {
        Some(0x30) => j += 1,
        Some(0x31..=0x39) => {
            j += 1;
            while is_digit(w.get(j)) {
                j += 1;
            }
        }
        _ => return None,
    }
    if w.get(j) == Some(&0x2E) && is_digit(w.get(j + 1)) {
        j += 2;
        while is_digit(w.get(j)) {
            j += 1;
        }
    }
    if let Some(0x65 | 0x45) = w.get(j) {
        let mut k = j + 1;
        if let Some(0x2B | 0x2D) = w.get(k) {
            k += 1;
        }
        if is_digit(w.get(k)) {
            while is_digit(w.get(k)) {
                k += 1;
            }
            j = k;
        }
    }
    Some(j)
}

/// The kind of message V8's `JSON.parse` throws, as far as `jsonErrorAt`
/// can tell them apart.
enum V8 {
    Valid,
    /// "Unexpected end of JSON input".
    EndOfInput,
    /// "Unterminated string" or "Unterminated fractional number".
    Unterminated,
    /// "Unexpected token 'x', "…source…" is not valid JSON" at this offset.
    Token(usize),
    /// Any message that never matches `jsonErrorAt`'s test.
    Other,
}

/// Does V8's message match `/end of (JSON|data) input|Unterminated/i`?
fn v8_message_ends_early(s: &[u16]) -> bool {
    match v8_scan(s) {
        V8::EndOfInput | V8::Unterminated => true,
        V8::Token(pos) => {
            // V8 quotes up to 10 units each side of the error, or all of a short text.
            let n = s.len();
            let context = if n <= 20 {
                s
            } else if pos < 10 {
                &s[..pos + 10]
            } else if pos < n - 10 {
                &s[pos - 10..pos + 10]
            } else {
                &s[pos - 10..]
            };
            let lower: Vec<u8> = context
                .iter()
                .map(|&u| if u < 0x80 { (u as u8).to_ascii_lowercase() } else { 0 })
                .collect();
            [&b"unterminated"[..], b"end of json input", b"end of data input"]
                .iter()
                .any(|p| lower.windows(p.len()).any(|w| w == *p))
        }
        V8::Valid | V8::Other => false,
    }
}

/// Follows V8's JSON parser far enough to know which message it throws.
fn v8_scan(s: &[u16]) -> V8 {
    let n = s.len();
    let at = |i: usize| s.get(i).copied();
    // V8's ReportUnexpectedCharacter: numbers and strings get messages of their own.
    let unexpected = |i: usize| match at(i) {
        None => V8::EndOfInput,
        Some(0x22 | 0x2D | 0x30..=0x39) => V8::Other,
        Some(_) => V8::Token(i),
    };
    let string = |i: &mut usize| -> Result<(), V8> {
        *i += 1;
        loop {
            match at(*i) {
                None => return Err(V8::Unterminated),
                Some(0x22) => {
                    *i += 1;
                    return Ok(());
                }
                Some(0x5C) => match at(*i + 1) {
                    None => return Err(V8::EndOfInput),
                    Some(0x22 | 0x5C | 0x2F | 0x62 | 0x66 | 0x6E | 0x72 | 0x74) => *i += 2,
                    Some(0x75) => {
                        let ok = *i + 6 <= n && s[*i + 2..*i + 6].iter().all(|&u| u < 0x80 && (u as u8).is_ascii_hexdigit());
                        if !ok {
                            return Err(V8::Other);
                        }
                        *i += 6;
                    }
                    Some(_) => return Err(V8::Other),
                },
                Some(0..=0x1F) => return Err(V8::Other),
                Some(_) => *i += 1,
            }
        }
    };
    let digits = |i: &mut usize| {
        let start = *i;
        while is_digit(s.get(*i)) {
            *i += 1;
        }
        *i > start
    };
    let mut i = 0usize;
    let mut stack: Vec<u16> = Vec::new();
    macro_rules! ws {
        () => {
            while i < n && is_ws(s[i]) {
                i += 1;
            }
        };
    }
    macro_rules! try_v8 {
        ($e:expr) => {
            if let Err(e) = $e {
                return e;
            }
        };
    }
    'value: loop {
        ws!();
        match at(i) {
            Some(0x22) => try_v8!(string(&mut i)),
            Some(0x2D | 0x30..=0x39) => {
                if at(i) == Some(0x2D) {
                    i += 1;
                }
                if at(i) == Some(0x30) {
                    i += 1;
                    if is_digit(s.get(i)) {
                        return V8::Other;
                    }
                } else if !digits(&mut i) {
                    return V8::Other;
                }
                if at(i) == Some(0x2E) {
                    i += 1;
                    if !digits(&mut i) {
                        return V8::Unterminated;
                    }
                }
                if let Some(0x65 | 0x45) = at(i) {
                    i += 1;
                    if let Some(0x2B | 0x2D) = at(i) {
                        i += 1;
                    }
                    if !digits(&mut i) {
                        return V8::Other;
                    }
                }
            }
            Some(0x7B) => {
                i += 1;
                ws!();
                if at(i) == Some(0x7D) {
                    i += 1;
                } else {
                    if at(i) != Some(0x22) {
                        return V8::Other;
                    }
                    try_v8!(string(&mut i));
                    ws!();
                    if at(i) != Some(0x3A) {
                        return V8::Other;
                    }
                    i += 1;
                    stack.push(0x7B);
                    continue 'value;
                }
            }
            Some(0x5B) => {
                i += 1;
                ws!();
                if at(i) == Some(0x5D) {
                    i += 1;
                } else {
                    stack.push(0x5B);
                    continue 'value;
                }
            }
            Some(c @ (0x74 | 0x66 | 0x6E)) => {
                let word: &[u8] = match c {
                    0x74 => b"true",
                    0x66 => b"false",
                    _ => b"null",
                };
                let remaining = n - i;
                if remaining >= word.len() && s[i..i + word.len()].iter().zip(word).all(|(&a, &b)| a == b as u16) {
                    i += word.len();
                } else {
                    i += 1;
                    for &w in &word[1..word.len().min(remaining)] {
                        if s[i] != w as u16 {
                            return unexpected(i);
                        }
                        i += 1;
                    }
                    return V8::EndOfInput;
                }
            }
            _ => return unexpected(i),
        }
        loop {
            match stack.last() {
                None => {
                    ws!();
                    return if i < n { V8::Other } else { V8::Valid };
                }
                Some(&open) => {
                    ws!();
                    let close = if open == 0x7B { 0x7D } else { 0x5D };
                    match at(i) {
                        Some(0x2C) => {
                            i += 1;
                            if open == 0x7B {
                                ws!();
                                if at(i) != Some(0x22) {
                                    return V8::Other;
                                }
                                try_v8!(string(&mut i));
                                ws!();
                                if at(i) != Some(0x3A) {
                                    return V8::Other;
                                }
                                i += 1;
                            }
                            continue 'value;
                        }
                        Some(c) if c == close => {
                            i += 1;
                            stack.pop();
                        }
                        _ => return V8::Other,
                    }
                }
            }
        }
    }
}

/* ------------------------------------------------------------ stringify */

/// `Number.prototype.toString()` for any number: the shortest digits that
/// read back as the same number, in exponent form from 1e21 up and below 1e-6.
pub fn number_to_string(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f == 0.0 {
        return "0".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        // Every integer this small is exact, so its digits are the shortest.
        return (f as i64).to_string();
    }
    let e = format!("{:e}", f.abs());
    let (mantissa, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let mut digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    if let Some(even) = even_tie(f.abs(), &digits, exp) {
        digits = even;
    }
    let k = digits.len() as i32;
    let n = exp + 1;
    let mut out = String::new();
    if f < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n > 0 { '+' } else { '-' });
        out.push_str(&(n - 1).abs().to_string());
    }
    out
}

/// When `v` lies exactly halfway between the shortest `digits` and their
/// neighbour, JavaScript takes the even one and Rust may not: the even
/// neighbour, if it reads back as `v`.
fn even_tie(v: f64, digits: &str, exp: i32) -> Option<String> {
    let k = digits.len();
    let bits = v.to_bits();
    let (mut m, mut e) = match ((bits >> 52) & 0x7ff) as i32 {
        0 => (bits & ((1 << 52) - 1), -1074),
        be => ((bits & ((1 << 52) - 1)) | (1 << 52), be - 1075),
    };
    if m == 0 {
        return None;
    }
    while m & 1 == 0 {
        m >>= 1;
        e += 1;
    }
    // The exact decimal value's digits. A tie needs at most 18 of them,
    // which rules out the other cases.
    let exact: u128 = if e >= 0 {
        if e > 74 {
            return None;
        }
        (m as u128) << e
    } else {
        if -e > 27 {
            return None;
        }
        m as u128 * 5u128.pow((-e) as u32)
    };
    let exact = exact.to_string();
    let exact = exact.trim_end_matches('0');
    if exact.len() != k + 1 || !exact.ends_with('5') {
        return None;
    }
    let lower: u128 = exact[..k].parse().ok()?;
    let current: u128 = digits.parse().ok()?;
    let other = if current == lower {
        lower + 1
    } else if current == lower + 1 {
        lower
    } else {
        return None;
    };
    let other = other.to_string();
    if current.is_multiple_of(2) || other.len() != k {
        return None;
    }
    let back: f64 = format!("{other}e{}", exp - (k as i32 - 1)).parse().ok()?;
    (back == v).then_some(other)
}

/// `JSON.stringify` of a string.
pub fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `JSON.stringify(value, null, indent)`.
pub fn stringify(v: &Json, indent: Indent) -> String {
    let gap = match indent {
        Indent::None => String::new(),
        Indent::Spaces(n) => " ".repeat(n.min(10)),
        Indent::Tab => "\t".into(),
    };
    let mut out = String::new();
    write(&mut out, v, &gap, 0);
    out
}

fn newline(out: &mut String, gap: &str, level: usize) {
    out.push('\n');
    for _ in 0..level {
        out.push_str(gap);
    }
}

fn write(out: &mut String, v: &Json, gap: &str, level: usize) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(f) if f.is_finite() => out.push_str(&number_to_string(*f)),
        Json::Number(_) => out.push_str("null"),
        Json::String(s) => quote(out, s),
        Json::Array(items) if items.is_empty() => out.push_str("[]"),
        Json::Object(entries) if entries.is_empty() => out.push_str("{}"),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if !gap.is_empty() {
                    newline(out, gap, level + 1);
                }
                write(out, item, gap, level + 1);
            }
            if !gap.is_empty() {
                newline(out, gap, level);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (i, (k, item)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if !gap.is_empty() {
                    newline(out, gap, level + 1);
                }
                quote(out, k);
                out.push_str(if gap.is_empty() { ":" } else { ": " });
                write(out, item, gap, level + 1);
            }
            if !gap.is_empty() {
                newline(out, gap, level);
            }
            out.push('}');
        }
    }
}

/* ------------------------------------------------------------ sortKeys */

/// The site's `sortKeys`: object keys sorted with `localeCompare`, at every
/// level; arrays keep their order. Array-index keys still come first in
/// numeric order, because JavaScript objects always list them that way.
pub fn sort_keys(v: Json) -> Json {
    match v {
        Json::Array(mut items) => {
            for item in &mut items {
                *item = sort_keys(std::mem::replace(item, Json::Null));
            }
            Json::Array(items)
        }
        Json::Object(mut entries) => {
            sort_by_locale(&mut entries);
            for (_, item) in &mut entries {
                *item = sort_keys(std::mem::replace(item, Json::Null));
            }
            Json::Object(js_order(entries))
        }
        v => v,
    }
}

// Kept out of `sort_keys` so its recursion stays light on the stack.
#[inline(never)]
fn sort_by_locale(entries: &mut [(String, Json)]) {
    entries.sort_by_cached_key(|(k, _)| collation_key(k));
}

/// `a.localeCompare(b)` in the root locale, approximated.
///
/// ICU's root collation is approximated with three levels, compared one after
/// the other over the whole string: first the base characters (ignoring case
/// and accents; white space, then punctuation and symbols, then digits, then
/// letters), then accents, then case (lower case first). Every character up to
/// U+017F (ASCII, Latin-1 and Latin Extended-A) uses weights read from ICU,
/// with æ, œ, ß and ĳ expanded to two letters; ǎ-ǜ, ș and ț sort as accented
/// letters too. Beyond that it is a guess: other symbols sort after ASCII's
/// and before the currency signs and digits; other letters after the Latin
/// ones by code point, ignoring case, with Hangul before kana and Han last.
/// Control characters are ignored, so keys that differ only in them keep
/// their order, as JavaScript's stable sort does when `localeCompare`
/// returns 0.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    collation_key(a).cmp(&collation_key(b))
}

type CollationKey = (Vec<u64>, Vec<u8>, Vec<u8>);

fn collation_key(s: &str) -> CollationKey {
    let (mut p, mut sec, mut ter) = (Vec::new(), Vec::new(), Vec::new());
    let mut push = |prim: u64, s2: u8, t: u8| {
        if prim != 0 {
            p.push(prim);
            sec.push(s2);
            ter.push(t);
        } else if s2 != 0 {
            sec.push(s2);
        }
    };
    let latin = |c: char| {
        let (p, s, t) = LATIN[c as usize];
        ((p as u64) << 32, s * 4, t)
    };
    for c in s.chars() {
        // Letters that ICU expands to two: (first, second, secondary, tertiary).
        let expansion = match c {
            'æ' => Some(('a', 'e', 0x40, 0)),
            'Æ' => Some(('a', 'e', 0x40, 1)),
            'œ' => Some(('o', 'e', 0x40, 0)),
            'Œ' => Some(('o', 'e', 0x40, 1)),
            'ß' => Some(('s', 's', 0x40, 0)),
            'ĳ' => Some(('i', 'j', 0, 0x40)),
            'Ĳ' => Some(('i', 'j', 0, 0x41)),
            _ => None,
        };
        if let Some((x, y, s2, t)) = expansion {
            let (px, _, _) = latin(x);
            let (py, _, _) = latin(y);
            push(px, s2, t);
            push(py, 0, t);
        } else if c == 'µ' {
            // The micro sign is a Greek mu that sorts after it.
            push((LETTERS << 32) + (('μ' as u64) << 8), 0, 1);
        } else if (c as u32) < 0x180 {
            let (p, s2, t) = latin(c);
            push(p, s2, t);
        } else if ('\u{300}'..='\u{36F}').contains(&c) {
            // Combining accents only add an accent difference.
            push(0, 0x80 + (c as u32 - 0x300) as u8, 0);
        } else if is_han(c) {
            // Han ideographs come after every other script.
            push(((LETTERS + 1) << 32) + c as u64, 0, 0);
        } else if let Some((base, accent)) = latin_b(c) {
            let (p, _, t) = latin(base);
            push(p, accent, t);
        } else if ('\u{AC00}'..='\u{D7A3}').contains(&c) {
            // Hangul syllables come before the kana.
            push((LETTERS << 32) + (0x3000 << 8) + (c as u64 - 0xAC00), 0, 0);
        } else if c.is_alphanumeric() {
            let lower = c.to_lowercase().next().unwrap_or(c);
            push((LETTERS << 32) + ((lower as u64) << 8), 0, (lower != c) as u8);
        } else if ('\u{20A0}'..='\u{20CF}').contains(&c) {
            // Currency signs come last among symbols, just before the digits.
            push(((DIGIT_ZERO - 1) << 32) + c as u64, 0, 0);
        } else {
            push(((CURRENCY - 1) << 32) + c as u64, 0, 0);
        }
    }
    (p, sec, ter)
}

/// Latin Extended-B letters with a caron or comma below, as their base
/// letter and an accent weight: a caron sorts just after a circumflex,
/// ǖ, ǘ, ǚ and ǜ just after ü, a comma below after a cedilla.
fn latin_b(c: char) -> Option<(char, u8)> {
    const CARON: [(char, char); 8] = [
        ('A', 'Â'),
        ('a', 'â'),
        ('I', 'Î'),
        ('i', 'î'),
        ('O', 'Ô'),
        ('o', 'ô'),
        ('U', 'Û'),
        ('u', 'û'),
    ];
    let after = |c: char, by: u8| LATIN[c as usize].1 * 4 + by;
    match c {
        '\u{1CD}'..='\u{1D4}' => {
            let (base, circumflex) = CARON[c as usize - 0x1CD];
            Some((base, after(circumflex, 2)))
        }
        '\u{1D5}'..='\u{1DC}' => {
            let i = c as usize - 0x1D5;
            let (base, umlaut) = if i.is_multiple_of(2) { ('U', 'Ü') } else { ('u', 'ü') };
            Some((base, after(umlaut, 1 + (i / 2) as u8 % 3)))
        }
        'Ș' => Some(('S', after('Ş', 2))),
        'ș' => Some(('s', after('ş', 2))),
        'Ț' => Some(('T', after('Ţ', 2))),
        'ț' => Some(('t', after('ţ', 2))),
        _ => None,
    }
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
}

/// ICU's primary rank of '0', of its first currency sign, and one past its
/// last Latin letter.
const DIGIT_ZERO: u64 = LATIN[b'0' as usize].0 as u64;
const CURRENCY: u64 = {
    let mut min = LATIN[b'$' as usize].0;
    let mut c = 0xA2;
    while c <= 0xA5 {
        if LATIN[c].0 < min {
            min = LATIN[c].0;
        }
        c += 1;
    }
    min as u64
};
const LETTERS: u64 = 113;

/// ICU root collation of U+0000 to U+017F, from `Intl.Collator`: (base rank,
/// accent rank within the base, case rank within the accent). Base rank 0 is
/// ignored.
#[rustfmt::skip]
const LATIN: [(u8, u8, u8); 0x180] = [
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (1, 0, 0), (2, 0, 0), (3, 0, 0), (4, 0, 0), (5, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (7, 0, 0), (13, 0, 0), (20, 0, 0), (36, 0, 0), (60, 0, 0), (37, 0, 0), (35, 0, 0), (19, 0, 0),
    (23, 0, 0), (24, 0, 0), (32, 0, 0), (47, 0, 0), (10, 0, 0), (9, 0, 0), (17, 0, 0), (33, 0, 0),
    (63, 0, 0), (64, 0, 0), (67, 0, 0), (68, 0, 0), (70, 0, 0), (71, 0, 0), (72, 0, 0), (73, 0, 0),
    (74, 0, 0), (75, 0, 0), (12, 0, 0), (11, 0, 0), (51, 0, 0), (52, 0, 0), (53, 0, 0), (15, 0, 0),
    (31, 0, 0), (76, 0, 1), (78, 0, 1), (79, 0, 1), (80, 0, 1), (81, 0, 1), (82, 0, 1), (83, 0, 1),
    (84, 0, 1), (85, 0, 1), (88, 0, 1), (89, 0, 1), (90, 0, 1), (91, 0, 1), (92, 0, 1), (94, 0, 1),
    (96, 0, 1), (97, 0, 1), (99, 0, 1), (100, 0, 1), (102, 0, 1), (104, 0, 1), (105, 0, 1), (106, 0, 1),
    (107, 0, 1), (108, 0, 1), (109, 0, 1), (25, 0, 0), (34, 0, 0), (26, 0, 0), (40, 0, 0), (8, 0, 0),
    (38, 0, 0), (76, 0, 0), (78, 0, 0), (79, 0, 0), (80, 0, 0), (81, 0, 0), (82, 0, 0), (83, 0, 0),
    (84, 0, 0), (85, 0, 0), (88, 0, 0), (89, 0, 0), (90, 0, 0), (91, 0, 0), (92, 0, 0), (94, 0, 0),
    (96, 0, 0), (97, 0, 0), (99, 0, 0), (100, 0, 0), (102, 0, 0), (104, 0, 0), (105, 0, 0), (106, 0, 0),
    (107, 0, 0), (108, 0, 0), (109, 0, 0), (27, 0, 0), (55, 0, 0), (28, 0, 0), (57, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (6, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0),
    (7, 0, 1), (14, 0, 0), (59, 0, 0), (61, 0, 0), (58, 0, 0), (62, 0, 0), (56, 0, 0), (29, 0, 0),
    (42, 0, 0), (45, 0, 0), (76, 0, 2), (21, 0, 0), (54, 0, 0), (0, 0, 0), (46, 0, 0), (41, 0, 0),
    (44, 0, 0), (48, 0, 0), (67, 0, 1), (68, 0, 1), (39, 0, 0), (112, 0, 0), (30, 0, 0), (18, 0, 0),
    (43, 0, 0), (64, 0, 1), (94, 0, 2), (22, 0, 0), (66, 0, 0), (65, 0, 0), (69, 0, 0), (16, 0, 0),
    (76, 2, 1), (76, 1, 1), (76, 4, 1), (76, 7, 1), (76, 6, 1), (76, 5, 1), (77, 0, 1), (79, 5, 1),
    (81, 2, 1), (81, 1, 1), (81, 4, 1), (81, 6, 1), (85, 2, 1), (85, 1, 1), (85, 4, 1), (85, 5, 1),
    (80, 3, 1), (92, 3, 1), (94, 2, 1), (94, 1, 1), (94, 4, 1), (94, 7, 1), (94, 5, 1), (50, 0, 0),
    (94, 8, 1), (104, 2, 1), (104, 1, 1), (104, 4, 1), (104, 6, 1), (108, 1, 1), (110, 0, 1), (101, 0, 0),
    (76, 2, 0), (76, 1, 0), (76, 4, 0), (76, 7, 0), (76, 6, 0), (76, 5, 0), (77, 0, 0), (79, 5, 0),
    (81, 2, 0), (81, 1, 0), (81, 4, 0), (81, 6, 0), (85, 2, 0), (85, 1, 0), (85, 4, 0), (85, 5, 0),
    (80, 3, 0), (92, 3, 0), (94, 2, 0), (94, 1, 0), (94, 4, 0), (94, 7, 0), (94, 5, 0), (49, 0, 0),
    (94, 8, 0), (104, 2, 0), (104, 1, 0), (104, 4, 0), (104, 6, 0), (108, 1, 0), (110, 0, 0), (108, 3, 0),
    (76, 9, 1), (76, 9, 0), (76, 3, 1), (76, 3, 0), (76, 8, 1), (76, 8, 0), (79, 1, 1), (79, 1, 0),
    (79, 2, 1), (79, 2, 0), (79, 4, 1), (79, 4, 0), (79, 3, 1), (79, 3, 0), (80, 1, 1), (80, 1, 0),
    (80, 2, 1), (80, 2, 0), (81, 9, 1), (81, 9, 0), (81, 3, 1), (81, 3, 0), (81, 7, 1), (81, 7, 0),
    (81, 8, 1), (81, 8, 0), (81, 5, 1), (81, 5, 0), (83, 2, 1), (83, 2, 0), (83, 1, 1), (83, 1, 0),
    (83, 3, 1), (83, 3, 0), (83, 4, 1), (83, 4, 0), (84, 1, 1), (84, 1, 0), (84, 2, 1), (84, 2, 0),
    (85, 6, 1), (85, 6, 0), (85, 9, 1), (85, 9, 0), (85, 3, 1), (85, 3, 0), (85, 8, 1), (85, 8, 0),
    (85, 7, 0), (87, 0, 0), (86, 0, 1), (86, 0, 0), (88, 1, 1), (88, 1, 0), (89, 1, 1), (89, 1, 0),
    (98, 0, 0), (90, 1, 1), (90, 1, 0), (90, 3, 1), (90, 3, 0), (90, 2, 1), (90, 2, 0), (90, 5, 1),
    (90, 5, 0), (90, 4, 1), (90, 4, 0), (92, 1, 1), (92, 1, 0), (92, 4, 1), (92, 4, 0), (92, 2, 1),
    (92, 2, 0), (111, 0, 0), (93, 0, 1), (93, 0, 0), (94, 9, 1), (94, 9, 0), (94, 3, 1), (94, 3, 0),
    (94, 6, 1), (94, 6, 0), (95, 0, 1), (95, 0, 0), (99, 1, 1), (99, 1, 0), (99, 3, 1), (99, 3, 0),
    (99, 2, 1), (99, 2, 0), (100, 1, 1), (100, 1, 0), (100, 2, 1), (100, 2, 0), (100, 4, 1), (100, 4, 0),
    (100, 3, 1), (100, 3, 0), (102, 2, 1), (102, 2, 0), (102, 1, 1), (102, 1, 0), (103, 0, 1), (103, 0, 0),
    (104, 8, 1), (104, 8, 0), (104, 10, 1), (104, 10, 0), (104, 3, 1), (104, 3, 0), (104, 5, 1), (104, 5, 0),
    (104, 7, 1), (104, 7, 0), (104, 9, 1), (104, 9, 0), (106, 1, 1), (106, 1, 0), (108, 2, 1), (108, 2, 0),
    (108, 3, 1), (109, 1, 1), (109, 1, 0), (109, 3, 1), (109, 3, 0), (109, 2, 1), (109, 2, 0), (100, 5, 0),
];

/* ------------------------------------------------------------ stats and format */

/// (values, depth) as the site's `jsonStats`: every value counts, containers
/// included; depth is how many arrays and objects the deepest value sits in.
pub fn stats(v: &Json) -> (usize, usize) {
    let mut values = 0;
    let mut depth = 0;
    let mut stack = vec![(v, 0usize)];
    while let Some((v, d)) = stack.pop() {
        values += 1;
        depth = depth.max(d);
        match v {
            Json::Array(items) => stack.extend(items.iter().map(|c| (c, d + 1))),
            Json::Object(entries) => stack.extend(entries.iter().map(|(_, c)| (c, d + 1))),
            _ => {}
        }
    }
    (values, depth)
}

pub struct Formatted {
    pub text: String,
    pub values: usize,
    pub depth: usize,
}

/// The site's `formatJson` on text: pretty output ends with a line break,
/// minified output does not. Blank text is a parse error here; the site
/// checks for it first and says the file is empty.
pub fn format(text: &str, sort: bool, minify: bool, indent: Indent) -> Result<Formatted, ParseError> {
    let mut value = parse(text)?;
    if sort {
        value = sort_keys(value);
    }
    let text = if minify {
        stringify(&value, Indent::None)
    } else {
        stringify(&value, indent) + "\n"
    };
    let (values, depth) = stats(&value);
    Ok(Formatted { text, values, depth })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(text: &str) -> (usize, usize, String) {
        let e = parse(text).unwrap_err();
        (e.line, e.column, e.reason)
    }

    fn keys(v: &Json) -> Vec<&str> {
        match v {
            Json::Object(entries) => entries.iter().map(|(k, _)| k.as_str()).collect(),
            _ => panic!("not an object"),
        }
    }

    // Expected values come from Node 22: JSON.parse and the site's jsonErrorAt.
    #[test]
    fn error_positions_match_json_error_at() {
        let cases: &[(&str, usize, usize, &str)] = &[
            ("", 1, 1, "The text ends too early"),
            (" ", 1, 2, "The text ends too early"),
            ("\n\n  ", 3, 3, "The text ends too early"),
            ("\t", 1, 2, "The text ends too early"),
            ("{", 1, 2, "The text ends too early"),
            ("[", 1, 2, "The text ends too early"),
            ("]", 1, 1, "Unexpected \"]\""),
            ("}", 1, 1, "Unexpected \"}\""),
            (":", 1, 1, "Unexpected \":\""),
            (",", 1, 1, "Unexpected \",\""),
            ("x", 1, 1, "Unexpected \"x\""),
            ("é", 1, 1, "Unexpected \"é\""),
            ("😀", 1, 1, "Unexpected \"\\ud83d\""),
            ("😀x", 1, 1, "Unexpected \"\\ud83d\""),
            ("[\"😀\", x]", 1, 8, "Unexpected \"x\""),
            ("tru", 1, 1, "The text ends too early"),
            ("trux", 1, 1, "Unexpected \"t\""),
            ("tr ue", 1, 1, "Unexpected \"t\""),
            ("tr1", 1, 1, "Unexpected \"t\""),
            ("tr\"", 1, 1, "Unexpected \"t\""),
            ("n-", 1, 1, "Unexpected \"n\""),
            ("nul", 1, 1, "The text ends too early"),
            ("[nulx]", 1, 2, "Unexpected \"n\""),
            ("[t", 1, 2, "The text ends too early"),
            ("f", 1, 1, "The text ends too early"),
            ("falsey", 1, 6, "Unexpected \"y\""),
            ("[tru]", 1, 2, "Unexpected \"t\""),
            ("{\"a\":tru}", 1, 6, "Unexpected \"t\""),
            ("{\"a\":}", 1, 6, "Unexpected \"}\""),
            ("{\"a\":", 1, 6, "The text ends too early"),
            ("{\"a\"", 1, 5, "The text ends too early"),
            ("{\"a\" 1}", 1, 6, "Unexpected \"1\""),
            ("{\"a\"}", 1, 5, "Unexpected \"}\""),
            ("{a:1}", 1, 2, "Unexpected \"a\""),
            ("{1:2}", 1, 2, "Unexpected \"1\""),
            ("{,}", 1, 2, "Unexpected \",\""),
            ("{\"a\":1,}", 1, 8, "Unexpected \"}\""),
            ("{\"a\":1,", 1, 8, "The text ends too early"),
            ("{\"a\":1", 1, 7, "The text ends too early"),
            ("{\"a\":1 ", 1, 8, "The text ends too early"),
            ("{\"a\":1 \"b\":2}", 1, 8, "Unexpected \"\\\"\""),
            ("{\"a\":1:}", 1, 7, "Unexpected \":\""),
            ("{\"a\":[}", 1, 7, "Unexpected \"}\""),
            ("{\"a\":1,\"b\"", 1, 11, "The text ends too early"),
            ("[1,]", 1, 4, "Unexpected \"]\""),
            ("[1,", 1, 4, "The text ends too early"),
            ("[1", 1, 3, "The text ends too early"),
            ("[1 2]", 1, 4, "Unexpected \"2\""),
            ("[,]", 1, 2, "Unexpected \",\""),
            ("[1,,2]", 1, 4, "Unexpected \",\""),
            ("[1]]", 1, 4, "Unexpected \"]\""),
            ("[\"a\" 1]", 1, 6, "Unexpected \"1\""),
            ("[-]", 1, 2, "Unexpected \"-\""),
            ("[1.]", 1, 3, "The text ends too early"),
            ("[1.e5]", 1, 3, "The text ends too early"),
            ("[01]", 1, 3, "Unexpected \"1\""),
            ("[1,2", 1, 5, "The text ends too early"),
            ("\"abc", 1, 5, "The text ends too early"),
            ("\"a", 1, 3, "The text ends too early"),
            ("\"\\", 1, 2, "The text ends too early"),
            ("\"abc\\", 1, 5, "The text ends too early"),
            ("\"\\u", 1, 2, "Unexpected \"\\\\\""),
            ("\"\\u12", 1, 2, "Unexpected \"\\\\\""),
            ("\"\\u12\"", 1, 2, "Unexpected \"\\\\\""),
            ("\"\\uZZZZ\"", 1, 2, "Unexpected \"\\\\\""),
            ("\"\\u12x4\"", 1, 2, "Unexpected \"\\\\\""),
            ("\"a\\x\"", 1, 3, "Unexpected \"\\\\\""),
            ("\"a\u{1}\"", 1, 3, "Unexpected \"\\u0001\""),
            ("\"\t\"", 1, 2, "Unexpected \"\\t\""),
            ("\"a\nb\"", 1, 3, "Unexpected \"\\n\""),
            ("1.", 1, 2, "The text ends too early"),
            ("1.x", 1, 2, "The text ends too early"),
            ("-", 1, 1, "Unexpected \"-\""),
            ("-x", 1, 1, "Unexpected \"-\""),
            ("- 1", 1, 1, "Unexpected \"-\""),
            ("1e", 1, 2, "Unexpected \"e\""),
            ("1ex", 1, 2, "Unexpected \"e\""),
            ("1e+", 1, 2, "Unexpected \"e\""),
            ("1e+x", 1, 2, "Unexpected \"e\""),
            ("1.5e+", 1, 4, "Unexpected \"e\""),
            ("[1.5e", 1, 5, "Unexpected \"e\""),
            ("01", 1, 2, "Unexpected \"1\""),
            ("-01", 1, 3, "Unexpected \"1\""),
            ("+1", 1, 1, "Unexpected \"+\""),
            (".5", 1, 1, "Unexpected \".\""),
            ("1 2", 1, 3, "Unexpected \"2\""),
            ("{\"a\":1}x", 1, 8, "Unexpected \"x\""),
            ("{\"a\":1}\u{2028}", 1, 8, "Unexpected \"\u{2028}\""),
            ("undefined", 1, 1, "Unexpected \"u\""),
            ("NaN", 1, 1, "Unexpected \"N\""),
            ("Infinity", 1, 1, "Unexpected \"I\""),
            ("[object Object]", 1, 2, "Unexpected \"o\""),
            ("{\n  \"a\": 1,\n  \"b\": 2,\n}", 4, 1, "Unexpected \"}\""),
            ("[\n1,\n2,\n\n  x]", 5, 3, "Unexpected \"x\""),
            ("{\r\n\"a\":\r\n}", 3, 1, "Unexpected \"}\""),
            ("\n\n\n[1,\n 2,\n 3,\n]", 7, 1, "Unexpected \"]\""),
            ("[\"é\", \"日本\", \"😀\",, ]", 1, 18, "Unexpected \",\""),
            ("{\"😀😀\": x}", 1, 10, "Unexpected \"x\""),
            ("{\"key\":Unterminated}", 1, 8, "The text ends too early"),
            ("[1,2,3,4,5,6,7,8,9,\"Unterminated\", x]", 1, 36, "Unexpected \"x\""),
            ("{\"end of json input\": x}", 1, 23, "Unexpected \"x\""),
            ("x end of JSON input", 1, 1, "The text ends too early"),
            ("\r\\end of JSON inputn\\", 1, 2, "Unexpected \"\\\\\""),
            ("\\end of JSON inputn\\", 1, 1, "The text ends too early"),
            ("aaaaaaaaaaaaUnterminatedaaaaaaaaaaaaaa", 1, 1, "Unexpected \"a\""),
            ("unterminatedxxxxxxxxxx", 1, 1, "Unexpected \"u\""),
            ("[\"unterminated\",x,\"aaaaaaaaaaaaaaaaaaaa\"]", 1, 17, "Unexpected \"x\""),
            (
                "[\"aaaaaaaaaaaaaaaaaaaaaaaaaaaa\",x,\"END OF DATA INPUT\"]",
                1,
                33,
                "Unexpected \"x\"",
            ),
            ("{\"a\":[1,{\"b\":tru}]}", 1, 14, "Unexpected \"t\""),
        ];
        for &(text, line, column, reason) in cases {
            assert_eq!(err(text), (line, column, reason.to_string()), "{text:?}");
        }
    }

    #[test]
    fn error_positions_in_long_text() {
        // The site matches numbers in a 400-character window.
        assert_eq!(err(&("1".repeat(500) + "x")), (1, 401, "Unexpected \"1\"".into()));
        assert_eq!(err(&format!("[{},x]", "1".repeat(450))), (1, 402, "Unexpected \"1\"".into()));
        assert_eq!(err(&format!("[{}.5e3x]", "1".repeat(399))), (1, 401, "Unexpected \".\"".into()));
        // Too deep and broken: the syntax error wins, as in the site.
        assert_eq!(err(&("[".repeat(1200) + "x")), (1, 1201, "Unexpected \"x\"".into()));
        assert_eq!(
            err(&("[".repeat(1001) + &"]".repeat(1000) + "x")),
            (1, 2002, "Unexpected \"x\"".into())
        );
    }

    #[test]
    fn points_at_the_line_and_column_of_a_mistake() {
        let (line, column, reason) = err("{\n  \"a\": 1,\n  \"b\": 2,\n}");
        assert_eq!(line, 4);
        assert!(column > 0);
        assert!(!reason.contains("position"));
        assert_eq!(err("{\"a\":}").0, 1);
    }

    #[test]
    fn columns_count_utf16_units() {
        assert_eq!(err("[\"😀\", x]"), (1, 8, "Unexpected \"x\"".into()));
        assert_eq!(err("😀"), (1, 1, "Unexpected \"\\ud83d\"".into()));
        assert_eq!(err("é\nx"), (1, 1, "Unexpected \"é\"".into()));
        assert_eq!(err("[\n\"é日\",\n x"), (3, 2, "Unexpected \"x\"".into()));
    }

    #[test]
    fn numbers_print_as_javascript_does() {
        let cases: &[(&str, &str)] = &[
            ("0", "0"),
            ("-0", "0"),
            ("0.0", "0"),
            ("1", "1"),
            ("-1", "-1"),
            ("0.1", "0.1"),
            ("0.30000000000000004", "0.30000000000000004"),
            ("1e21", "1e+21"),
            ("1e20", "100000000000000000000"),
            ("100000000000000000000", "100000000000000000000"),
            ("123456789012345680000", "123456789012345680000"),
            ("1e-7", "1e-7"),
            ("1e-6", "0.000001"),
            ("0.000001", "0.000001"),
            ("0.0000001", "1e-7"),
            ("1.5e-7", "1.5e-7"),
            ("-1.5e-7", "-1.5e-7"),
            ("5e-324", "5e-324"),
            ("-5e-324", "-5e-324"),
            ("2.2250738585072014e-308", "2.2250738585072014e-308"),
            ("1.7976931348623157e308", "1.7976931348623157e+308"),
            ("1e309", "null"),
            ("-1e309", "null"),
            ("1e400", "null"),
            ("9007199254740993", "9007199254740992"),
            ("9007199254740992", "9007199254740992"),
            ("4.35", "4.35"),
            ("0.5", "0.5"),
            ("1.0e0", "1"),
            ("1E+2", "100"),
            ("2.5e+30", "2.5e+30"),
            ("12345678901234567890123", "1.2345678901234568e+22"),
            ("3.14159265358979323846", "3.141592653589793"),
            ("530661.47119140625", "530661.4711914062"),
            ("971799134276807.25", "971799134276807.2"),
            ("145953.818603515625", "145953.81860351562"),
            ("1.25", "1.25"),
            ("1.75e-5", "0.0000175"),
            ("123e-20", "1.23e-18"),
            ("0.000123", "0.000123"),
            ("1234567.0", "1234567"),
            ("1e0", "1"),
            ("1e-0", "1"),
            ("100", "100"),
            ("1e2", "100"),
            ("1.7976931348623158e308", "1.7976931348623157e+308"),
            ("4.9406564584124654e-324", "5e-324"),
            ("2.4703282292062327e-324", "0"),
            ("2.4703282292062328e-324", "5e-324"),
            ("0.1e-300", "1e-301"),
            ("33333333333333333333", "33333333333333330000"),
            ("-123.456", "-123.456"),
            ("6.02214076e23", "6.02214076e+23"),
            ("1.602176634e-19", "1.602176634e-19"),
        ];
        for &(text, expected) in cases {
            assert_eq!(stringify(&parse(text).unwrap(), Indent::None), expected, "{text}");
        }
        assert_eq!(number_to_string(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_to_string(-0.0), "0");
        assert_eq!(number_to_string(f64::NAN), "NaN");
        assert_eq!(number_to_string(f64::INFINITY), "Infinity");
        assert_eq!(number_to_string(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(123456789012345680000.0), "123456789012345680000");
        assert_eq!(number_to_string(f64::MIN_POSITIVE / 4503599627370496.0), "5e-324");
        assert_eq!(number_to_string(f64::MAX), "1.7976931348623157e+308");
        assert_eq!(stringify(&Json::Number(f64::NAN), Indent::None), "null");
    }

    #[test]
    fn halfway_digits_round_to_even() {
        // Exactly halfway between two 16-digit numbers; JavaScript keeps the even one.
        assert_eq!(number_to_string("530661.47119140625".parse().unwrap()), "530661.4711914062");
        assert_eq!(number_to_string("971799134276807.25".parse().unwrap()), "971799134276807.2");
        assert_eq!(number_to_string("145953.818603515625".parse().unwrap()), "145953.81860351562");
    }

    #[test]
    fn format_matches_format_json() {
        let cases: &[(&str, bool, bool, Indent, &str, usize, usize)] = &[
        ("{\"b\":1,\"a\":[1,2]}", false, false, Indent::Spaces(2), "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2\n  ]\n}\n", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", true, false, Indent::Spaces(2), "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": 1\n}\n", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", false, true, Indent::Spaces(2), "{\"b\":1,\"a\":[1,2]}", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", true, false, Indent::Tab, "{\n\t\"a\": [\n\t\t1,\n\t\t2\n\t],\n\t\"b\": 1\n}\n", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", false, false, Indent::Spaces(4), "{\n    \"b\": 1,\n    \"a\": [\n        1,\n        2\n    ]\n}\n", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", false, false, Indent::Spaces(10), "{\n          \"b\": 1,\n          \"a\": [\n                    1,\n                    2\n          ]\n}\n", 5, 2),
        ("{\"b\":1,\"a\":[1,2]}", false, false, Indent::Spaces(1), "{\n \"b\": 1,\n \"a\": [\n  1,\n  2\n ]\n}\n", 5, 2),
        ("{ \"a\" : 1 }", false, false, Indent::Spaces(2), "{\n  \"a\": 1\n}\n", 2, 1),
        ("{ \"a\" : 1 }", true, false, Indent::Spaces(2), "{\n  \"a\": 1\n}\n", 2, 1),
        ("{ \"a\" : 1 }", false, true, Indent::Spaces(2), "{\"a\":1}", 2, 1),
        ("{ \"a\" : 1 }", true, false, Indent::Tab, "{\n\t\"a\": 1\n}\n", 2, 1),
        ("{ \"a\" : 1 }", false, false, Indent::Spaces(4), "{\n    \"a\": 1\n}\n", 2, 1),
        ("{ \"a\" : 1 }", false, false, Indent::Spaces(10), "{\n          \"a\": 1\n}\n", 2, 1),
        ("{ \"a\" : 1 }", false, false, Indent::Spaces(1), "{\n \"a\": 1\n}\n", 2, 1),
        ("[]", false, false, Indent::Spaces(2), "[]\n", 1, 0),
        ("[]", true, false, Indent::Spaces(2), "[]\n", 1, 0),
        ("[]", false, true, Indent::Spaces(2), "[]", 1, 0),
        ("[]", true, false, Indent::Tab, "[]\n", 1, 0),
        ("[]", false, false, Indent::Spaces(4), "[]\n", 1, 0),
        ("[]", false, false, Indent::Spaces(10), "[]\n", 1, 0),
        ("[]", false, false, Indent::Spaces(1), "[]\n", 1, 0),
        ("{}", false, false, Indent::Spaces(2), "{}\n", 1, 0),
        ("{}", true, false, Indent::Spaces(2), "{}\n", 1, 0),
        ("{}", false, true, Indent::Spaces(2), "{}", 1, 0),
        ("{}", true, false, Indent::Tab, "{}\n", 1, 0),
        ("{}", false, false, Indent::Spaces(4), "{}\n", 1, 0),
        ("{}", false, false, Indent::Spaces(10), "{}\n", 1, 0),
        ("{}", false, false, Indent::Spaces(1), "{}\n", 1, 0),
        ("[[],{},[[]],{\"a\":{}}]", false, false, Indent::Spaces(2), "[\n  [],\n  {},\n  [\n    []\n  ],\n  {\n    \"a\": {}\n  }\n]\n", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", true, false, Indent::Spaces(2), "[\n  [],\n  {},\n  [\n    []\n  ],\n  {\n    \"a\": {}\n  }\n]\n", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", false, true, Indent::Spaces(2), "[[],{},[[]],{\"a\":{}}]", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", true, false, Indent::Tab, "[\n\t[],\n\t{},\n\t[\n\t\t[]\n\t],\n\t{\n\t\t\"a\": {}\n\t}\n]\n", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", false, false, Indent::Spaces(4), "[\n    [],\n    {},\n    [\n        []\n    ],\n    {\n        \"a\": {}\n    }\n]\n", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", false, false, Indent::Spaces(10), "[\n          [],\n          {},\n          [\n                    []\n          ],\n          {\n                    \"a\": {}\n          }\n]\n", 7, 2),
        ("[[],{},[[]],{\"a\":{}}]", false, false, Indent::Spaces(1), "[\n [],\n {},\n [\n  []\n ],\n {\n  \"a\": {}\n }\n]\n", 7, 2),
        ("\"x\"", false, false, Indent::Spaces(2), "\"x\"\n", 1, 0),
        ("\"x\"", true, false, Indent::Spaces(2), "\"x\"\n", 1, 0),
        ("\"x\"", false, true, Indent::Spaces(2), "\"x\"", 1, 0),
        ("\"x\"", true, false, Indent::Tab, "\"x\"\n", 1, 0),
        ("\"x\"", false, false, Indent::Spaces(4), "\"x\"\n", 1, 0),
        ("\"x\"", false, false, Indent::Spaces(10), "\"x\"\n", 1, 0),
        ("\"x\"", false, false, Indent::Spaces(1), "\"x\"\n", 1, 0),
        ("true", false, false, Indent::Spaces(2), "true\n", 1, 0),
        ("true", true, false, Indent::Spaces(2), "true\n", 1, 0),
        ("true", false, true, Indent::Spaces(2), "true", 1, 0),
        ("true", true, false, Indent::Tab, "true\n", 1, 0),
        ("true", false, false, Indent::Spaces(4), "true\n", 1, 0),
        ("true", false, false, Indent::Spaces(10), "true\n", 1, 0),
        ("true", false, false, Indent::Spaces(1), "true\n", 1, 0),
        ("null", false, false, Indent::Spaces(2), "null\n", 1, 0),
        ("null", true, false, Indent::Spaces(2), "null\n", 1, 0),
        ("null", false, true, Indent::Spaces(2), "null", 1, 0),
        ("null", true, false, Indent::Tab, "null\n", 1, 0),
        ("null", false, false, Indent::Spaces(4), "null\n", 1, 0),
        ("null", false, false, Indent::Spaces(10), "null\n", 1, 0),
        ("null", false, false, Indent::Spaces(1), "null\n", 1, 0),
        ("-0", false, false, Indent::Spaces(2), "0\n", 1, 0),
        ("-0", true, false, Indent::Spaces(2), "0\n", 1, 0),
        ("-0", false, true, Indent::Spaces(2), "0", 1, 0),
        ("-0", true, false, Indent::Tab, "0\n", 1, 0),
        ("-0", false, false, Indent::Spaces(4), "0\n", 1, 0),
        ("-0", false, false, Indent::Spaces(10), "0\n", 1, 0),
        ("-0", false, false, Indent::Spaces(1), "0\n", 1, 0),
        (" 42 ", false, false, Indent::Spaces(2), "42\n", 1, 0),
        (" 42 ", true, false, Indent::Spaces(2), "42\n", 1, 0),
        (" 42 ", false, true, Indent::Spaces(2), "42", 1, 0),
        (" 42 ", true, false, Indent::Tab, "42\n", 1, 0),
        (" 42 ", false, false, Indent::Spaces(4), "42\n", 1, 0),
        (" 42 ", false, false, Indent::Spaces(10), "42\n", 1, 0),
        (" 42 ", false, false, Indent::Spaces(1), "42\n", 1, 0),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", false, false, Indent::Spaces(2), "{\n  \"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", true, false, Indent::Spaces(2), "{\n  \"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", false, true, Indent::Spaces(2), "{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"}", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", true, false, Indent::Tab, "{\n\t\"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", false, false, Indent::Spaces(4), "{\n    \"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", false, false, Indent::Spaces(10), "{\n          \"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"a\":\"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\\\/\\u007f\\u2028é😀\\uD83D\\uDE00\"}", false, false, Indent::Spaces(1), "{\n \"a\": \"\\u0000\\u001f\\b\\f\\n\\r\\t\\\"\\\\/\u{7f}\u{2028}é😀😀\"\n}\n", 2, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", false, false, Indent::Spaces(2), "{\n  \"0\": 4,\n  \"1\": 3,\n  \"9\": 10,\n  \"10\": 9,\n  \"4294967294\": 7,\n  \"b\": 1,\n  \"a\": 2,\n  \"01\": 5,\n  \"-1\": 6,\n  \"4294967295\": 8\n}\n", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", true, false, Indent::Spaces(2), "{\n  \"0\": 4,\n  \"1\": 3,\n  \"9\": 10,\n  \"10\": 9,\n  \"4294967294\": 7,\n  \"-1\": 6,\n  \"01\": 5,\n  \"4294967295\": 8,\n  \"a\": 2,\n  \"b\": 1\n}\n", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", false, true, Indent::Spaces(2), "{\"0\":4,\"1\":3,\"9\":10,\"10\":9,\"4294967294\":7,\"b\":1,\"a\":2,\"01\":5,\"-1\":6,\"4294967295\":8}", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", true, false, Indent::Tab, "{\n\t\"0\": 4,\n\t\"1\": 3,\n\t\"9\": 10,\n\t\"10\": 9,\n\t\"4294967294\": 7,\n\t\"-1\": 6,\n\t\"01\": 5,\n\t\"4294967295\": 8,\n\t\"a\": 2,\n\t\"b\": 1\n}\n", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", false, false, Indent::Spaces(4), "{\n    \"0\": 4,\n    \"1\": 3,\n    \"9\": 10,\n    \"10\": 9,\n    \"4294967294\": 7,\n    \"b\": 1,\n    \"a\": 2,\n    \"01\": 5,\n    \"-1\": 6,\n    \"4294967295\": 8\n}\n", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", false, false, Indent::Spaces(10), "{\n          \"0\": 4,\n          \"1\": 3,\n          \"9\": 10,\n          \"10\": 9,\n          \"4294967294\": 7,\n          \"b\": 1,\n          \"a\": 2,\n          \"01\": 5,\n          \"-1\": 6,\n          \"4294967295\": 8\n}\n", 11, 1),
        ("{\"b\":1,\"a\":2,\"1\":3,\"0\":4,\"01\":5,\"-1\":6,\"4294967294\":7,\"4294967295\":8,\"10\":9,\"9\":10}", false, false, Indent::Spaces(1), "{\n \"0\": 4,\n \"1\": 3,\n \"9\": 10,\n \"10\": 9,\n \"4294967294\": 7,\n \"b\": 1,\n \"a\": 2,\n \"01\": 5,\n \"-1\": 6,\n \"4294967295\": 8\n}\n", 11, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", false, false, Indent::Spaces(2), "{\n  \"a\": 3,\n  \"b\": 2\n}\n", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", true, false, Indent::Spaces(2), "{\n  \"a\": 3,\n  \"b\": 2\n}\n", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", false, true, Indent::Spaces(2), "{\"a\":3,\"b\":2}", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", true, false, Indent::Tab, "{\n\t\"a\": 3,\n\t\"b\": 2\n}\n", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", false, false, Indent::Spaces(4), "{\n    \"a\": 3,\n    \"b\": 2\n}\n", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", false, false, Indent::Spaces(10), "{\n          \"a\": 3,\n          \"b\": 2\n}\n", 3, 1),
        ("{\"a\":1,\"b\":2,\"a\":3}", false, false, Indent::Spaces(1), "{\n \"a\": 3,\n \"b\": 2\n}\n", 3, 1),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", false, false, Indent::Spaces(2), "{\n  \"x\": {\n    \"z\": 1,\n    \"y\": 2\n  },\n  \"w\": [\n    {\n      \"b\": 1,\n      \"a\": 2\n    }\n  ]\n}\n", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", true, false, Indent::Spaces(2), "{\n  \"w\": [\n    {\n      \"a\": 2,\n      \"b\": 1\n    }\n  ],\n  \"x\": {\n    \"y\": 2,\n    \"z\": 1\n  }\n}\n", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", false, true, Indent::Spaces(2), "{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", true, false, Indent::Tab, "{\n\t\"w\": [\n\t\t{\n\t\t\t\"a\": 2,\n\t\t\t\"b\": 1\n\t\t}\n\t],\n\t\"x\": {\n\t\t\"y\": 2,\n\t\t\"z\": 1\n\t}\n}\n", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", false, false, Indent::Spaces(4), "{\n    \"x\": {\n        \"z\": 1,\n        \"y\": 2\n    },\n    \"w\": [\n        {\n            \"b\": 1,\n            \"a\": 2\n        }\n    ]\n}\n", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", false, false, Indent::Spaces(10), "{\n          \"x\": {\n                    \"z\": 1,\n                    \"y\": 2\n          },\n          \"w\": [\n                    {\n                              \"b\": 1,\n                              \"a\": 2\n                    }\n          ]\n}\n", 8, 3),
        ("{\"x\":{\"z\":1,\"y\":2},\"w\":[{\"b\":1,\"a\":2}]}", false, false, Indent::Spaces(1), "{\n \"x\": {\n  \"z\": 1,\n  \"y\": 2\n },\n \"w\": [\n  {\n   \"b\": 1,\n   \"a\": 2\n  }\n ]\n}\n", 8, 3),
        ("[1,[2,[3,[4,[5]]]]]", false, false, Indent::Spaces(2), "[\n  1,\n  [\n    2,\n    [\n      3,\n      [\n        4,\n        [\n          5\n        ]\n      ]\n    ]\n  ]\n]\n", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", true, false, Indent::Spaces(2), "[\n  1,\n  [\n    2,\n    [\n      3,\n      [\n        4,\n        [\n          5\n        ]\n      ]\n    ]\n  ]\n]\n", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", false, true, Indent::Spaces(2), "[1,[2,[3,[4,[5]]]]]", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", true, false, Indent::Tab, "[\n\t1,\n\t[\n\t\t2,\n\t\t[\n\t\t\t3,\n\t\t\t[\n\t\t\t\t4,\n\t\t\t\t[\n\t\t\t\t\t5\n\t\t\t\t]\n\t\t\t]\n\t\t]\n\t]\n]\n", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", false, false, Indent::Spaces(4), "[\n    1,\n    [\n        2,\n        [\n            3,\n            [\n                4,\n                [\n                    5\n                ]\n            ]\n        ]\n    ]\n]\n", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", false, false, Indent::Spaces(10), "[\n          1,\n          [\n                    2,\n                    [\n                              3,\n                              [\n                                        4,\n                                        [\n                                                  5\n                                        ]\n                              ]\n                    ]\n          ]\n]\n", 10, 5),
        ("[1,[2,[3,[4,[5]]]]]", false, false, Indent::Spaces(1), "[\n 1,\n [\n  2,\n  [\n   3,\n   [\n    4,\n    [\n     5\n    ]\n   ]\n  ]\n ]\n]\n", 10, 5),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", false, false, Indent::Spaces(2), "{\n  \"日本\": \"語\",\n  \"é\": 1,\n  \"E\": 2,\n  \"e\": 3\n}\n", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", true, false, Indent::Spaces(2), "{\n  \"e\": 3,\n  \"E\": 2,\n  \"é\": 1,\n  \"日本\": \"語\"\n}\n", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", false, true, Indent::Spaces(2), "{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", true, false, Indent::Tab, "{\n\t\"e\": 3,\n\t\"E\": 2,\n\t\"é\": 1,\n\t\"日本\": \"語\"\n}\n", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", false, false, Indent::Spaces(4), "{\n    \"日本\": \"語\",\n    \"é\": 1,\n    \"E\": 2,\n    \"e\": 3\n}\n", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", false, false, Indent::Spaces(10), "{\n          \"日本\": \"語\",\n          \"é\": 1,\n          \"E\": 2,\n          \"e\": 3\n}\n", 5, 1),
        ("{\"日本\":\"語\",\"é\":1,\"E\":2,\"e\":3}", false, false, Indent::Spaces(1), "{\n \"日本\": \"語\",\n \"é\": 1,\n \"E\": 2,\n \"e\": 3\n}\n", 5, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", false, false, Indent::Spaces(2), "{\n  \"1\": 12,\n  \"Zebra\": 1,\n  \"apple\": 2,\n  \"Apple\": 3,\n  \"_x\": 4,\n  \"-y\": 5,\n  \"a b\": 6,\n  \"ab\": 7,\n  \"a-b\": 8,\n  \"a_b\": 9,\n  \"$\": 10,\n  \"~\": 11,\n  \"x10\": 13,\n  \"x2\": 14,\n  \"é\": 15,\n  \"f\": 16,\n  \"ß\": 17,\n  \"ss\": 18,\n  \"st\": 19,\n  \"æ\": 20,\n  \"ae\": 21,\n  \"af\": 22,\n  \"Ä\": 23,\n  \"ä\": 24,\n  \"b\": 25\n}\n", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", true, false, Indent::Spaces(2), "{\n  \"1\": 12,\n  \"_x\": 4,\n  \"-y\": 5,\n  \"~\": 11,\n  \"$\": 10,\n  \"ä\": 24,\n  \"Ä\": 23,\n  \"a b\": 6,\n  \"a_b\": 9,\n  \"a-b\": 8,\n  \"ab\": 7,\n  \"ae\": 21,\n  \"æ\": 20,\n  \"af\": 22,\n  \"apple\": 2,\n  \"Apple\": 3,\n  \"b\": 25,\n  \"é\": 15,\n  \"f\": 16,\n  \"ss\": 18,\n  \"ß\": 17,\n  \"st\": 19,\n  \"x10\": 13,\n  \"x2\": 14,\n  \"Zebra\": 1\n}\n", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", false, true, Indent::Spaces(2), "{\"1\":12,\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", true, false, Indent::Tab, "{\n\t\"1\": 12,\n\t\"_x\": 4,\n\t\"-y\": 5,\n\t\"~\": 11,\n\t\"$\": 10,\n\t\"ä\": 24,\n\t\"Ä\": 23,\n\t\"a b\": 6,\n\t\"a_b\": 9,\n\t\"a-b\": 8,\n\t\"ab\": 7,\n\t\"ae\": 21,\n\t\"æ\": 20,\n\t\"af\": 22,\n\t\"apple\": 2,\n\t\"Apple\": 3,\n\t\"b\": 25,\n\t\"é\": 15,\n\t\"f\": 16,\n\t\"ss\": 18,\n\t\"ß\": 17,\n\t\"st\": 19,\n\t\"x10\": 13,\n\t\"x2\": 14,\n\t\"Zebra\": 1\n}\n", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", false, false, Indent::Spaces(4), "{\n    \"1\": 12,\n    \"Zebra\": 1,\n    \"apple\": 2,\n    \"Apple\": 3,\n    \"_x\": 4,\n    \"-y\": 5,\n    \"a b\": 6,\n    \"ab\": 7,\n    \"a-b\": 8,\n    \"a_b\": 9,\n    \"$\": 10,\n    \"~\": 11,\n    \"x10\": 13,\n    \"x2\": 14,\n    \"é\": 15,\n    \"f\": 16,\n    \"ß\": 17,\n    \"ss\": 18,\n    \"st\": 19,\n    \"æ\": 20,\n    \"ae\": 21,\n    \"af\": 22,\n    \"Ä\": 23,\n    \"ä\": 24,\n    \"b\": 25\n}\n", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", false, false, Indent::Spaces(10), "{\n          \"1\": 12,\n          \"Zebra\": 1,\n          \"apple\": 2,\n          \"Apple\": 3,\n          \"_x\": 4,\n          \"-y\": 5,\n          \"a b\": 6,\n          \"ab\": 7,\n          \"a-b\": 8,\n          \"a_b\": 9,\n          \"$\": 10,\n          \"~\": 11,\n          \"x10\": 13,\n          \"x2\": 14,\n          \"é\": 15,\n          \"f\": 16,\n          \"ß\": 17,\n          \"ss\": 18,\n          \"st\": 19,\n          \"æ\": 20,\n          \"ae\": 21,\n          \"af\": 22,\n          \"Ä\": 23,\n          \"ä\": 24,\n          \"b\": 25\n}\n", 26, 1),
        ("{\"Zebra\":1,\"apple\":2,\"Apple\":3,\"_x\":4,\"-y\":5,\"a b\":6,\"ab\":7,\"a-b\":8,\"a_b\":9,\"$\":10,\"~\":11,\"1\":12,\"x10\":13,\"x2\":14,\"é\":15,\"f\":16,\"ß\":17,\"ss\":18,\"st\":19,\"æ\":20,\"ae\":21,\"af\":22,\"Ä\":23,\"ä\":24,\"b\":25}", false, false, Indent::Spaces(1), "{\n \"1\": 12,\n \"Zebra\": 1,\n \"apple\": 2,\n \"Apple\": 3,\n \"_x\": 4,\n \"-y\": 5,\n \"a b\": 6,\n \"ab\": 7,\n \"a-b\": 8,\n \"a_b\": 9,\n \"$\": 10,\n \"~\": 11,\n \"x10\": 13,\n \"x2\": 14,\n \"é\": 15,\n \"f\": 16,\n \"ß\": 17,\n \"ss\": 18,\n \"st\": 19,\n \"æ\": 20,\n \"ae\": 21,\n \"af\": 22,\n \"Ä\": 23,\n \"ä\": 24,\n \"b\": 25\n}\n", 26, 1),
        ];
        for &(text, sort, minify, indent, expected, values, depth) in cases {
            let f = format(text, sort, minify, indent).unwrap();
            assert_eq!(
                (f.text.as_str(), f.values, f.depth),
                (expected, values, depth),
                "{text} {sort} {minify} {indent:?}"
            );
        }
    }

    #[test]
    fn formats_minifies_and_sorts() {
        let pretty = format("{\"b\":1,\"a\":[1,2]}", true, false, Indent::Spaces(2)).unwrap();
        assert_eq!(pretty.text, "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": 1\n}\n");
        assert_eq!(format("{ \"a\" : 1 }", false, true, Indent::Spaces(2)).unwrap().text, "{\"a\":1}");
        assert_eq!(format("{\"a\":}", false, false, Indent::Spaces(2)).err().map(|e| e.line), Some(1));
        let sorted = sort_keys(parse("{\"b\":{\"d\":1,\"c\":2},\"a\":0}").unwrap());
        assert_eq!(sorted, parse("{\"a\":0,\"b\":{\"c\":2,\"d\":1}}").unwrap());
    }

    #[test]
    fn indents() {
        let v = parse("[1,{\"a\":[]}]").unwrap();
        assert_eq!(stringify(&v, Indent::None), "[1,{\"a\":[]}]");
        assert_eq!(stringify(&v, Indent::Spaces(0)), "[1,{\"a\":[]}]");
        assert_eq!(stringify(&v, Indent::Tab), "[\n\t1,\n\t{\n\t\t\"a\": []\n\t}\n]");
        assert_eq!(stringify(&v, Indent::Spaces(30)), stringify(&v, Indent::Spaces(10)));
    }

    #[test]
    fn keys_follow_javascript_order() {
        let v = parse(r#"{"b":1,"4294967294":1,"4294967295":1,"1":1,"01":1,"-1":1,"0":1,"a":1,"b":2}"#).unwrap();
        assert_eq!(keys(&v), ["0", "1", "4294967294", "b", "4294967295", "01", "-1", "a"]);
        let Json::Object(entries) = &v else { unreachable!() };
        assert_eq!(entries[3].1, Json::Number(2.0));
        // Many keys use the hash index; duplicates still keep their first place.
        let many: Vec<String> = (0..40).map(|i| format!("\"k{}\":{i}", i % 25)).collect();
        let v = parse(&format!("{{{}}}", many.join(","))).unwrap();
        let expected: Vec<String> = (0..25).map(|i| format!("k{i}")).collect();
        assert_eq!(keys(&v), expected);
        let Json::Object(entries) = &v else { unreachable!() };
        assert_eq!(entries[0].1, Json::Number(25.0));
        assert_eq!(entries[24].1, Json::Number(24.0));
    }

    #[test]
    fn sorting_keeps_index_keys_first() {
        let v = sort_keys(parse(r#"{"b":1,"10":2,"a":3,"2":4,"01":5,"_":6}"#).unwrap());
        assert_eq!(keys(&v), ["2", "10", "_", "01", "a", "b"]);
    }

    #[test]
    fn strings_and_escapes() {
        let v = parse(r#""\u0041\uD83D\uDE00\u00e9\/\b""#).unwrap();
        assert_eq!(v, Json::String("A😀é/\u{8}".into()));
        assert_eq!(
            stringify(&Json::String("\u{0}\u{1f}\u{7f}\u{2028}\"\\".into()), Indent::None),
            "\"\\u0000\\u001f\u{7f}\u{2028}\\\"\\\\\""
        );
    }

    #[test]
    fn lone_surrogates_become_replacement_characters() {
        assert_eq!(parse(r#""\uD800x""#).unwrap(), Json::String("\u{FFFD}x".into()));
        assert_eq!(parse(r#""\uDC00\uD800""#).unwrap(), Json::String("\u{FFFD}\u{FFFD}".into()));
        assert_eq!(parse(r#""\uD83D\u0041""#).unwrap(), Json::String("\u{FFFD}A".into()));
    }

    #[test]
    fn nesting_limit() {
        let ok = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        let f = format(&ok, true, false, Indent::Spaces(2)).unwrap();
        assert_eq!((f.values, f.depth), (MAX_DEPTH, MAX_DEPTH - 1));
        let deep = "{\"a\":".repeat(MAX_DEPTH + 1) + "1" + &"}".repeat(MAX_DEPTH + 1);
        let e = parse(&deep).unwrap_err();
        assert_eq!((e.line, e.column), (1, 5 * MAX_DEPTH + 1));
        assert!(e.reason.contains("levels deep"), "{}", e.reason);
    }

    #[test]
    fn stats_count_values_and_depth() {
        assert_eq!(stats(&parse("1").unwrap()), (1, 0));
        assert_eq!(stats(&parse("[]").unwrap()), (1, 0));
        assert_eq!(stats(&parse("[[1]]").unwrap()), (3, 2));
        assert_eq!(stats(&parse(r#"{"a":[1,{"b":null}],"c":{}}"#).unwrap()), (6, 3));
    }

    #[test]
    fn collation_matches_icu_for_latin() {
        const KEYS: [&str; 112] = [
            " ", "_", "-", ",", ";", ":", "!", "?", ".", "'", "\"", "(", ")", "[", "]", "{", "}", "@", "*", "/", "\\", "&", "#", "%", "`",
            "^", "+", "<", "=", ">", "|", "~", "$", "0", "1", "9", "a", "A", "b", "B", "z", "Z", "ab", "Ab", "aB", "AB", "a b", "a-b",
            "a_b", "a1", "a10", "a2", "é", "É", "e", "E", "f", "ë", "ê", "è", "ä", "Ä", "ö", "ø", "o", "p", "ß", "ss", "st", "æ", "Æ",
            "ae", "af", "œ", "oe", "ł", "l", "m", "ñ", "n", "ı", "i", "j", "þ", "ý", "y", "¿", "¡", "«", "©", "°", "±", "¥", "£", "¢", "€",
            "Ω", "ω", "ж", "Ж", "日", "本", "한", "ア", "ǎ", "ș", "ş", "t", "\u{1}a", "a\u{1}", "µ", "μ",
        ];
        const SORTED: [&str; 112] = [
            " ", "_", "-", ",", ";", ":", "!", "¡", "?", "¿", ".", "'", "\"", "«", "(", ")", "[", "]", "{", "}", "@", "*", "/", "\\", "&",
            "#", "%", "`", "^", "°", "©", "+", "±", "<", "=", ">", "|", "~", "¢", "$", "£", "¥", "€", "0", "1", "9", "a", "\u{1}a",
            "a\u{1}", "A", "ǎ", "ä", "Ä", "a b", "a_b", "a-b", "a1", "a10", "a2", "ab", "aB", "Ab", "AB", "ae", "æ", "Æ", "af", "b", "B",
            "e", "E", "é", "É", "è", "ê", "ë", "f", "i", "ı", "j", "l", "ł", "m", "n", "ñ", "o", "ö", "ø", "oe", "œ", "p", "ş", "ș", "ss",
            "ß", "st", "t", "y", "ý", "z", "Z", "þ", "μ", "µ", "ω", "Ω", "ж", "Ж", "한", "ア", "日", "本",
        ];
        let mut sorted = KEYS.to_vec();
        sorted.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(sorted, SORTED);
        assert_eq!(locale_compare("a\u{1}", "a"), Ordering::Equal);
        assert_eq!(locale_compare("é", "f"), Ordering::Less);
        assert_eq!(locale_compare("E", "é"), Ordering::Less);
        assert_eq!(locale_compare("ab", "Aa"), Ordering::Greater);
        // Accent weights must stay below the expansions' and combining marks'.
        assert!(LATIN.iter().all(|&(_, s, _)| (s as u32) * 4 + 3 < 0x40));
    }

    #[test]
    fn random_text_never_panics() {
        let mut seed = 0x2545_f491_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let atoms = [
            "{", "}", "[", "]", ",", ":", "\"", "\\", "u", "0", "1", "-", ".", "e", "+", "t", "rue", "n", "ull", "f", "alse", " ", "\n",
            "é", "😀", "\u{1}", "x",
        ];
        for _ in 0..20_000 {
            let len = next() % 12;
            let text: String = (0..len).map(|_| atoms[(next() as usize) % atoms.len()]).collect();
            match parse(&text) {
                Ok(v) => assert_eq!(parse(&stringify(&v, Indent::Spaces(2))).unwrap(), v, "{text:?}"),
                Err(e) => {
                    let units = text.encode_utf16().count();
                    assert!(e.line >= 1 && e.column >= 1 && e.column <= units + 1, "{text:?} {e:?}");
                    assert!(e.reason == ENDS_EARLY || e.reason.starts_with("Unexpected \""), "{text:?} {e:?}");
                }
            }
        }
    }
}
