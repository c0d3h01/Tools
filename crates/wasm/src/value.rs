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

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Bytes(Vec<u8>),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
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
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }
    pub fn map<K: Into<String>>(entries: impl IntoIterator<Item = (K, Value)>) -> Value {
        Value::Map(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }
}

impl From<usize> for Value {
    fn from(n: usize) -> Self {
        Value::Num(n as f64)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}
impl From<Vec<u8>> for Value {
    fn from(b: Vec<u8>) -> Self {
        Value::Bytes(b)
    }
}

pub fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    write(v, &mut out);
    out
}

fn put_len(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u32).to_le_bytes());
}

fn write(v: &Value, out: &mut Vec<u8>) {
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
        Value::Bytes(b) => {
            out.push(5);
            put_len(out, b.len());
            out.extend_from_slice(b);
        }
        Value::List(items) => {
            out.push(6);
            put_len(out, items.len());
            for item in items {
                write(item, out);
            }
        }
        Value::Map(entries) => {
            out.push(7);
            put_len(out, entries.len());
            for (k, item) in entries {
                put_len(out, k.len());
                out.extend_from_slice(k.as_bytes());
                write(item, out);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DecodeError;

pub fn decode(bytes: &[u8]) -> Result<Value, DecodeError> {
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

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], DecodeError> {
        let end = self.at.checked_add(n).ok_or(DecodeError)?;
        let s = self.bytes.get(self.at..end).ok_or(DecodeError)?;
        self.at = end;
        Ok(s)
    }
    fn len(&mut self) -> Result<usize, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
    fn string(&mut self) -> Result<String, DecodeError> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError)
    }
    fn value(&mut self, depth: usize) -> Result<Value, DecodeError> {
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
                Value::Bytes(self.take(n)?.to_vec())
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
            ("b", Value::Bytes(vec![0, 255, 7])),
            ("l", Value::List(vec![Value::Num(1.0), Value::str("")])),
        ]);
        assert_eq!(decode(&encode(&v)).unwrap(), v);
    }

    #[test]
    fn rejects_truncated_input() {
        let bytes = encode(&Value::str("hello"));
        assert_eq!(decode(&bytes[..bytes.len() - 1]), Err(DecodeError));
        assert_eq!(decode(&[9]), Err(DecodeError));
    }
}
