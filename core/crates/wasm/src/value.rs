//! The values that cross between JavaScript and WebAssembly, and their wire
//! format. `js/tools-core.js` has the same codec on the other side.
//!
//! Every value starts with a one-byte tag. Lengths and counts are u32,
//! little-endian.
//!
//! | tag | value  | body                                   |
//! |-----|--------|----------------------------------------|
//! | 0   | null   |                                        |
//! | 1   | false  |                                        |
//! | 2   | true   |                                        |
//! | 3   | number | f64                                    |
//! | 4   | string | length, UTF-8 bytes                    |
//! | 5   | bytes  | length, bytes                          |
//! | 6   | list   | count, values                          |
//! | 7   | map    | count, then key (length, UTF-8), value |
//! | 8   | bytes  | address, length: only in answers        |
//!
//! Large byte strings are never copied inside the module. Those in a request
//! are borrowed from it, and an answer gives the address of those that are at
//! least [`IN_PLACE`] bytes long, which JavaScript copies out before it
//! clears the answer.

use std::borrow::Cow;

/// Byte strings at least this long are left where they are in an [`Answer`].
pub const IN_PLACE: usize = 1024;

/// A value, borrowing text and bytes from the request it was read from.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    Null,
    Bool(bool),
    Num(f64),
    Str(Cow<'a, str>),
    Bytes(Cow<'a, [u8]>),
    List(Vec<Value<'a>>),
    Map(Vec<(Cow<'a, str>, Value<'a>)>),
}

impl<'a> Value<'a> {
    pub fn get(&self, key: &str) -> Option<&Value<'a>> {
        match self {
            Value::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&[Value<'a>]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }
    pub fn map<K: Into<Cow<'a, str>>>(entries: impl IntoIterator<Item = (K, Value<'a>)>) -> Self {
        Value::Map(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }
    pub fn str(s: impl Into<Cow<'a, str>>) -> Self {
        Value::Str(s.into())
    }
    pub fn bytes(b: impl Into<Cow<'a, [u8]>>) -> Self {
        Value::Bytes(b.into())
    }
}

impl From<usize> for Value<'_> {
    fn from(n: usize) -> Self {
        Value::Num(n as f64)
    }
}
impl From<bool> for Value<'_> {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

/// Encodes a value whole, as a request is.
pub fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    write(v, &mut out, usize::MAX);
    out
}

/// An encoded answer together with the byte strings it points at.
pub struct Answer {
    encoded: Vec<u8>,
    // Moving this doesn't move the heap buffers the addresses point into.
    _value: Value<'static>,
}

impl Answer {
    pub fn new(value: Value<'static>) -> Self {
        let mut encoded = Vec::new();
        write(&value, &mut encoded, IN_PLACE);
        Answer { encoded, _value: value }
    }
    pub fn encoded(&self) -> &[u8] {
        &self.encoded
    }
}

fn put_len(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u32).to_le_bytes());
}

/// Appends `v`. Byte strings of `in_place` bytes or more are given by address.
fn write(v: &Value, out: &mut Vec<u8>, in_place: usize) {
    match v {
        Value::Null => out.push(0),
        Value::Bool(false) => out.push(1),
        Value::Bool(true) => out.push(2),
        Value::Num(n) => {
            out.push(3);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Str(s) => {
            out.push(4);
            put_len(out, s.len());
            out.extend_from_slice(s.as_bytes());
        }
        Value::Bytes(b) if b.len() >= in_place => {
            out.push(8);
            put_len(out, b.as_ptr() as usize);
            put_len(out, b.len());
        }
        Value::Bytes(b) => {
            out.push(5);
            put_len(out, b.len());
            out.extend_from_slice(b);
        }
        Value::List(items) => {
            out.push(6);
            put_len(out, items.len());
            for item in items {
                write(item, out, in_place);
            }
        }
        Value::Map(entries) => {
            out.push(7);
            put_len(out, entries.len());
            for (k, item) in entries {
                put_len(out, k.len());
                out.extend_from_slice(k.as_bytes());
                write(item, out, in_place);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DecodeError;

/// Reads a request. The value borrows its text and bytes from `bytes`.
pub fn decode(bytes: &[u8]) -> Result<Value<'_>, DecodeError> {
    let mut r = Reader { bytes, at: 0 };
    let v = r.value(0)?;
    if r.at != bytes.len() {
        return Err(DecodeError);
    }
    Ok(v)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.at.checked_add(n).ok_or(DecodeError)?;
        let s = self.bytes.get(self.at..end).ok_or(DecodeError)?;
        self.at = end;
        Ok(s)
    }
    fn len(&mut self) -> Result<usize, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
    fn string(&mut self) -> Result<Cow<'a, str>, DecodeError> {
        let n = self.len()?;
        std::str::from_utf8(self.take(n)?).map(Cow::Borrowed).map_err(|_| DecodeError)
    }
    fn value(&mut self, depth: usize) -> Result<Value<'a>, DecodeError> {
        if depth > 256 {
            return Err(DecodeError);
        }
        Ok(match self.take(1)?[0] {
            0 => Value::Null,
            1 => Value::Bool(false),
            2 => Value::Bool(true),
            3 => {
                let b = self.take(8)?;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                Value::Num(f64::from_le_bytes(a))
            }
            4 => Value::Str(self.string()?),
            5 => {
                let n = self.len()?;
                Value::bytes(self.take(n)?)
            }
            6 => {
                let n = self.len()?;
                let mut items = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    items.push(self.value(depth + 1)?);
                }
                Value::List(items)
            }
            7 => {
                let n = self.len()?;
                let mut entries = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    let k = self.string()?;
                    entries.push((k, self.value(depth + 1)?));
                }
                Value::Map(entries)
            }
            _ => return Err(DecodeError),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_kind() {
        let v = Value::map([
            ("n", Value::Null),
            ("t", Value::Bool(true)),
            ("f", Value::Bool(false)),
            ("x", Value::Num(-1.5)),
            ("s", Value::str("héllo")),
            ("b", Value::bytes(vec![0, 255, 7])),
            ("l", Value::List(vec![Value::Num(1.0), Value::str("")])),
        ]);
        assert_eq!(decode(&encode(&v)).unwrap(), v);
    }

    #[test]
    fn borrows_bytes_from_the_request() {
        let request = encode(&Value::bytes(vec![7; 100]));
        let Value::Bytes(b) = decode(&request).unwrap() else {
            panic!("not bytes")
        };
        assert!(matches!(b, Cow::Borrowed(_)));
    }

    #[test]
    fn answers_point_at_large_byte_strings() {
        let answer = Answer::new(Value::List(vec![
            Value::bytes(vec![1; IN_PLACE - 1]),
            Value::bytes(vec![2; IN_PLACE]),
        ]));
        let Value::List(items) = &answer._value else { panic!("not a list") };
        let e = answer.encoded();
        // The list's tag and count, the short string whole, then an address.
        let at = 5 + 5 + IN_PLACE - 1;
        assert_eq!(e[5], 5);
        assert_eq!(e[at], 8);
        assert_eq!(
            e[at + 1..at + 5],
            (items[1].as_bytes().unwrap().as_ptr() as usize as u32).to_le_bytes()
        );
        assert_eq!(e[at + 5..], (IN_PLACE as u32).to_le_bytes());
    }

    #[test]
    fn requests_cannot_name_addresses() {
        assert_eq!(decode(&[8, 0, 0, 0, 0, 1, 0, 0, 0]), Err(DecodeError));
    }

    #[test]
    fn rejects_truncated_input() {
        let bytes = encode(&Value::str("hello"));
        assert_eq!(decode(&bytes[..bytes.len() - 1]), Err(DecodeError));
        assert_eq!(decode(&[9]), Err(DecodeError));
    }
}
