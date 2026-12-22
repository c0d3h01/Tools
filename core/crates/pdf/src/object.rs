//! The PDF object model (ISO 32000-1, 7.3).

use std::fmt;
use std::ops::{Deref, Range};
use std::sync::Arc;

/// A reference to an indirect object: object number and generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjRef {
    /// Object number (1 or more in a valid file).
    pub num: u32,
    /// Generation number.
    pub gen: u16,
}

impl ObjRef {
    /// A reference to object `num` generation `gen`.
    pub fn new(num: u32, gen: u16) -> Self {
        ObjRef { num, gen }
    }
}

impl fmt::Display for ObjRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} R", self.num, self.gen)
    }
}

/// Shared, immutable bytes: a range of an `Arc<Vec<u8>>`.
///
/// Stream data read from a file points into the file's buffer, so loading a
/// stream does not copy it and cloning an object is cheap.
#[derive(Clone)]
pub struct Bytes {
    buf: Arc<Vec<u8>>,
    start: usize,
    end: usize,
}

impl Bytes {
    /// Wraps a vector without copying it.
    pub fn from_vec(v: Vec<u8>) -> Self {
        let end = v.len();
        Bytes {
            buf: Arc::new(v),
            start: 0,
            end,
        }
    }

    /// A sub-range of these bytes; out-of-range parts are clipped.
    pub fn slice(&self, range: Range<usize>) -> Bytes {
        let len = self.end - self.start;
        let s = range.start.min(len);
        let e = range.end.clamp(s, len);
        Bytes {
            buf: Arc::clone(&self.buf),
            start: self.start + s,
            end: self.start + e,
        }
    }

    /// Copies the bytes into a new vector.
    pub fn to_vec(&self) -> Vec<u8> {
        self.deref().to_vec()
    }
}

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.buf.get(self.start..self.end).unwrap_or(&[])
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        self.deref() == other.deref()
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bytes({} bytes)", self.len())
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(v: Vec<u8>) -> Self {
        Bytes::from_vec(v)
    }
}

impl From<&[u8]> for Bytes {
    fn from(v: &[u8]) -> Self {
        Bytes::from_vec(v.to_vec())
    }
}

/// A name object, holding its decoded bytes (after `#xx` escapes).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(pub Vec<u8>);

impl Name {
    /// A name from bytes.
    pub fn new(b: &[u8]) -> Self {
        Name(b.to_vec())
    }
    /// The name's bytes, without the leading slash.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/{}", String::from_utf8_lossy(&self.0))
    }
}

impl From<&str> for Name {
    fn from(s: &str) -> Self {
        Name(s.as_bytes().to_vec())
    }
}

impl From<&[u8]> for Name {
    fn from(s: &[u8]) -> Self {
        Name(s.to_vec())
    }
}

impl<const N: usize> From<&[u8; N]> for Name {
    fn from(s: &[u8; N]) -> Self {
        Name(s.to_vec())
    }
}

/// A string object: raw bytes plus whether it was written in hex form.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct PdfString {
    /// The string's bytes (escapes already decoded).
    pub bytes: Vec<u8>,
    /// Written as `<hex>` rather than `(literal)`.
    pub hex: bool,
}

impl PdfString {
    /// A literal string.
    pub fn literal(bytes: impl Into<Vec<u8>>) -> Self {
        PdfString {
            bytes: bytes.into(),
            hex: false,
        }
    }
    /// A hex string.
    pub fn hex(bytes: impl Into<Vec<u8>>) -> Self {
        PdfString {
            bytes: bytes.into(),
            hex: true,
        }
    }
}

impl fmt::Debug for PdfString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.hex {
            write!(f, "<{} bytes>", self.bytes.len())
        } else {
            write!(f, "({})", String::from_utf8_lossy(&self.bytes))
        }
    }
}

/// A dictionary: insertion-ordered key/value pairs.
#[derive(Clone, Default, PartialEq)]
pub struct Dict {
    entries: Vec<(Name, Object)>,
}

impl Dict {
    /// An empty dictionary.
    pub fn new() -> Self {
        Dict { entries: Vec::new() }
    }

    /// Builds a dictionary from pairs; later duplicates replace earlier ones.
    pub fn from_pairs<K: Into<Name>>(pairs: impl IntoIterator<Item = (K, Object)>) -> Self {
        let mut d = Dict::new();
        for (k, v) in pairs {
            d.set(k, v);
        }
        d
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when there are no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value for `key`, if present.
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        self.entries.iter().find(|(k, _)| k.0 == key).map(|(_, v)| v)
    }

    /// A mutable reference to the value for `key`.
    pub fn get_mut(&mut self, key: &[u8]) -> Option<&mut Object> {
        self.entries.iter_mut().find(|(k, _)| k.0 == key).map(|(_, v)| v)
    }

    /// True when `key` is present.
    pub fn contains(&self, key: &[u8]) -> bool {
        self.get(key).is_some()
    }

    /// Sets `key` to `value`, replacing an existing value in place.
    pub fn set(&mut self, key: impl Into<Name>, value: impl Into<Object>) {
        let key = key.into();
        let value = value.into();
        if let Some(slot) = self.get_mut(&key.0) {
            *slot = value;
        } else {
            self.entries.push((key, value));
        }
    }

    /// Appends without checking for an existing key (parser fast path).
    pub(crate) fn push_unchecked(&mut self, key: Name, value: Object) {
        self.entries.push((key, value));
    }

    /// Removes `key`, returning its value.
    pub fn remove(&mut self, key: &[u8]) -> Option<Object> {
        let i = self.entries.iter().position(|(k, _)| k.0 == key)?;
        Some(self.entries.remove(i).1)
    }

    /// Iterates over entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&Name, &Object)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    /// Iterates mutably over entries in order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Name, &mut Object)> {
        self.entries.iter_mut().map(|(k, v)| (&*k, v))
    }

    /// Iterates mutably over values.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.entries.iter_mut().map(|(_, v)| v)
    }

    /// Keeps only the entries for which `f` returns true.
    pub fn retain(&mut self, mut f: impl FnMut(&Name, &Object) -> bool) {
        self.entries.retain(|(k, v)| f(k, v));
    }

    /// The value for `key` when it is a direct name.
    pub fn get_name(&self, key: &[u8]) -> Option<&[u8]> {
        self.get(key).and_then(Object::as_name)
    }

    /// The value for `key` when it is a direct integer.
    pub fn get_int(&self, key: &[u8]) -> Option<i64> {
        self.get(key).and_then(Object::as_int)
    }

    /// True when `/Type` is the given name.
    pub fn has_type(&self, ty: &[u8]) -> bool {
        self.get_name(b"Type") == Some(ty)
    }
}

impl fmt::Debug for Dict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<<")?;
        for (k, v) in &self.entries {
            write!(f, " {k:?} {v:?}")?;
        }
        f.write_str(" >>")
    }
}

/// A stream: a dictionary and its encoded data.
#[derive(Clone, PartialEq)]
pub struct Stream {
    /// The stream dictionary. `/Length` is rewritten by the writer.
    pub dict: Dict,
    /// The data exactly as stored (still encoded by `/Filter`).
    pub data: Bytes,
}

impl Stream {
    /// A stream with the given dictionary and already-encoded data.
    pub fn new(mut dict: Dict, data: impl Into<Bytes>) -> Self {
        let data = data.into();
        dict.set("Length", Object::Int(data.len() as i64));
        Stream { dict, data }
    }

    /// A Flate-compressed stream holding `plain`; `/Filter` is set.
    pub fn flate(mut dict: Dict, plain: &[u8]) -> Self {
        let z = tools_flate::zlib_compress(plain, 6);
        dict.set("Filter", Object::Name(Name::from("FlateDecode")));
        dict.remove(b"DecodeParms");
        Stream::new(dict, z)
    }
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} stream[{}]", self.dict, self.data.len())
    }
}

/// Any PDF object.
#[derive(Clone, PartialEq, Default)]
pub enum Object {
    /// `null`.
    #[default]
    Null,
    /// `true` / `false`.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A real number.
    Real(f64),
    /// A string.
    String(PdfString),
    /// A name.
    Name(Name),
    /// An array.
    Array(Vec<Object>),
    /// A dictionary.
    Dict(Dict),
    /// A stream (only as an indirect object).
    Stream(Stream),
    /// A reference to an indirect object.
    Ref(ObjRef),
}

/// A shared `null`, returned when a reference cannot be resolved.
pub static NULL: Object = Object::Null;

impl Object {
    /// A name object.
    pub fn name(n: &str) -> Object {
        Object::Name(Name::from(n))
    }

    /// A literal string object.
    pub fn string(b: impl Into<Vec<u8>>) -> Object {
        Object::String(PdfString::literal(b))
    }

    /// An array of numbers.
    pub fn numbers(v: &[f64]) -> Object {
        Object::Array(v.iter().map(|&x| Object::from(x)).collect())
    }

    /// True for `null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Object::Null)
    }
    /// The boolean value.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Object::Bool(b) => Some(*b),
            _ => None,
        }
    }
    /// The integer value (a real with no fraction counts too).
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Object::Int(i) => Some(*i),
            Object::Real(r) if r.fract() == 0.0 && r.abs() < 9.0e15 => Some(*r as i64),
            _ => None,
        }
    }
    /// The numeric value of an integer or real.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Object::Int(i) => Some(*i as f64),
            Object::Real(r) if r.is_finite() => Some(*r),
            _ => None,
        }
    }
    /// The name's bytes.
    pub fn as_name(&self) -> Option<&[u8]> {
        match self {
            Object::Name(n) => Some(&n.0),
            _ => None,
        }
    }
    /// The string's bytes.
    pub fn as_str_bytes(&self) -> Option<&[u8]> {
        match self {
            Object::String(s) => Some(&s.bytes),
            _ => None,
        }
    }
    /// The array.
    pub fn as_array(&self) -> Option<&Vec<Object>> {
        match self {
            Object::Array(a) => Some(a),
            _ => None,
        }
    }
    /// The array, mutably.
    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Object>> {
        match self {
            Object::Array(a) => Some(a),
            _ => None,
        }
    }
    /// The dictionary (a stream's dictionary counts too).
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Object::Dict(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }
    /// The dictionary, mutably (a stream's dictionary counts too).
    pub fn as_dict_mut(&mut self) -> Option<&mut Dict> {
        match self {
            Object::Dict(d) => Some(d),
            Object::Stream(s) => Some(&mut s.dict),
            _ => None,
        }
    }
    /// The stream.
    pub fn as_stream(&self) -> Option<&Stream> {
        match self {
            Object::Stream(s) => Some(s),
            _ => None,
        }
    }
    /// The reference.
    pub fn as_ref(&self) -> Option<ObjRef> {
        match self {
            Object::Ref(r) => Some(*r),
            _ => None,
        }
    }
    /// A short word for the object's type, for messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            Object::Null => "null",
            Object::Bool(_) => "boolean",
            Object::Int(_) => "integer",
            Object::Real(_) => "number",
            Object::String(_) => "string",
            Object::Name(_) => "name",
            Object::Array(_) => "array",
            Object::Dict(_) => "dictionary",
            Object::Stream(_) => "stream",
            Object::Ref(_) => "reference",
        }
    }

    /// Calls `f` for every reference inside this object (not following them).
    pub fn for_each_ref(&self, f: &mut impl FnMut(ObjRef)) {
        match self {
            Object::Ref(r) => f(*r),
            Object::Array(a) => a.iter().for_each(|o| o.for_each_ref(f)),
            Object::Dict(d) => d.iter().for_each(|(_, o)| o.for_each_ref(f)),
            Object::Stream(s) => s.dict.iter().for_each(|(_, o)| o.for_each_ref(f)),
            _ => {}
        }
    }

    /// Calls `f` on every reference inside this object, allowing changes.
    pub fn for_each_ref_mut(&mut self, f: &mut impl FnMut(&mut ObjRef)) {
        match self {
            Object::Ref(r) => f(r),
            Object::Array(a) => a.iter_mut().for_each(|o| o.for_each_ref_mut(f)),
            Object::Dict(d) => d.values_mut().for_each(|o| o.for_each_ref_mut(f)),
            Object::Stream(s) => s.dict.values_mut().for_each(|o| o.for_each_ref_mut(f)),
            _ => {}
        }
    }
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Object::Null => f.write_str("null"),
            Object::Bool(b) => write!(f, "{b}"),
            Object::Int(i) => write!(f, "{i}"),
            Object::Real(r) => write!(f, "{r}"),
            Object::String(s) => write!(f, "{s:?}"),
            Object::Name(n) => write!(f, "{n:?}"),
            Object::Array(a) => f.debug_list().entries(a).finish(),
            Object::Dict(d) => write!(f, "{d:?}"),
            Object::Stream(s) => write!(f, "{s:?}"),
            Object::Ref(r) => write!(f, "{r}"),
        }
    }
}

impl From<bool> for Object {
    fn from(v: bool) -> Self {
        Object::Bool(v)
    }
}
impl From<i64> for Object {
    fn from(v: i64) -> Self {
        Object::Int(v)
    }
}
impl From<i32> for Object {
    fn from(v: i32) -> Self {
        Object::Int(v as i64)
    }
}
impl From<u32> for Object {
    fn from(v: u32) -> Self {
        Object::Int(v as i64)
    }
}
impl From<usize> for Object {
    fn from(v: usize) -> Self {
        Object::Int(i64::try_from(v).unwrap_or(i64::MAX))
    }
}
impl From<f64> for Object {
    /// Whole numbers become integers, so output stays compact.
    fn from(v: f64) -> Self {
        if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
            Object::Int(v as i64)
        } else if v.is_finite() {
            Object::Real(v)
        } else {
            Object::Int(0)
        }
    }
}
impl From<Name> for Object {
    fn from(v: Name) -> Self {
        Object::Name(v)
    }
}
impl From<PdfString> for Object {
    fn from(v: PdfString) -> Self {
        Object::String(v)
    }
}
impl From<Dict> for Object {
    fn from(v: Dict) -> Self {
        Object::Dict(v)
    }
}
impl From<Vec<Object>> for Object {
    fn from(v: Vec<Object>) -> Self {
        Object::Array(v)
    }
}
impl From<Stream> for Object {
    fn from(v: Stream) -> Self {
        Object::Stream(v)
    }
}
impl From<ObjRef> for Object {
    fn from(v: ObjRef) -> Self {
        Object::Ref(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dict_keeps_order_and_replaces() {
        let mut d = Dict::new();
        d.set("A", 1);
        d.set("B", 2);
        d.set("A", 3);
        let keys: Vec<_> = d.iter().map(|(k, _)| k.0.clone()).collect();
        assert_eq!(keys, vec![b"A".to_vec(), b"B".to_vec()]);
        assert_eq!(d.get_int(b"A"), Some(3));
        assert_eq!(d.remove(b"A"), Some(Object::Int(3)));
        assert!(!d.contains(b"A"));
    }

    #[test]
    fn bytes_slice_clips() {
        let b = Bytes::from_vec(vec![1, 2, 3, 4]);
        assert_eq!(&*b.slice(1..3), &[2, 3]);
        assert_eq!(&*b.slice(3..100), &[4]);
        let (from, to) = (10, 2);
        assert_eq!(&*b.slice(from..to), &[] as &[u8]);
        let s = b.slice(1..4).slice(1..2);
        assert_eq!(&*s, &[3]);
    }

    #[test]
    fn number_conversion() {
        assert_eq!(Object::from(2.0), Object::Int(2));
        assert_eq!(Object::from(2.5), Object::Real(2.5));
        assert_eq!(Object::from(f64::NAN), Object::Int(0));
        assert_eq!(Object::Real(3.0).as_int(), Some(3));
    }
}
