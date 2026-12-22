//! A bounds-checked reader of the serialized fields in a language file.
//!
//! Language files are written in the byte order of the machine that made
//! them, which in practice is little-endian. A file whose component count only
//! makes sense byte-swapped is read with `swap` set, as the format allows.

use crate::error::{Error, Result};

/// Reads fixed-size fields from a byte slice, failing with
/// [`Error::Truncated`] instead of reading past the end.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    swap: bool,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `data`; `swap` reads big-endian.
    pub(crate) fn new(data: &'a [u8], swap: bool) -> Self {
        Reader { data, pos: 0, swap }
    }

    /// Bytes read so far.
    pub(crate) fn position(&self) -> usize {
        self.pos
    }

    /// Bytes left.
    pub(crate) fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// Everything not yet read.
    pub(crate) fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    /// Skips `n` bytes.
    pub(crate) fn skip(&mut self, n: usize, what: &'static str) -> Result<()> {
        self.bytes(n, what).map(|_| ())
    }

    /// The next `n` bytes.
    pub(crate) fn bytes(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(Error::Truncated(what));
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N]> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.bytes(N, what)?);
        if self.swap {
            a.reverse();
        }
        Ok(a)
    }

    /// One unsigned byte.
    pub(crate) fn u8(&mut self, what: &'static str) -> Result<u8> {
        Ok(self.array::<1>(what)?[0])
    }

    /// One signed byte.
    pub(crate) fn i8(&mut self, what: &'static str) -> Result<i8> {
        Ok(self.u8(what)? as i8)
    }

    /// A 32-bit signed integer.
    pub(crate) fn i32(&mut self, what: &'static str) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array(what)?))
    }

    /// A 32-bit unsigned integer.
    pub(crate) fn u32(&mut self, what: &'static str) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array(what)?))
    }

    /// A 64-bit signed integer.
    pub(crate) fn i64(&mut self, what: &'static str) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array(what)?))
    }

    /// A 32-bit float.
    pub(crate) fn f32(&mut self, what: &'static str) -> Result<f32> {
        Ok(f32::from_le_bytes(self.array(what)?))
    }

    /// A 64-bit float.
    pub(crate) fn f64(&mut self, what: &'static str) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array(what)?))
    }

    /// A count stored as a 32-bit integer, refused when larger than `max`.
    pub(crate) fn count(&mut self, max: usize, what: &'static str) -> Result<usize> {
        let n = self.u32(what)? as usize;
        if n > max {
            return Err(Error::Corrupt(format!("{what} claims {n} entries")));
        }
        Ok(n)
    }

    /// A string: a 32-bit byte length and that many bytes (no terminator).
    pub(crate) fn string(&mut self, what: &'static str) -> Result<String> {
        let n = self.u32(what)? as usize;
        let bytes = self.bytes(n, what)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// One text line, up to and including its `\n` (or to the end of the
    /// data), without the line break.
    pub(crate) fn line(&mut self, what: &'static str) -> Result<&'a [u8]> {
        let rest = self.rest();
        if rest.is_empty() {
            return Err(Error::Truncated(what));
        }
        let (line, used) = match rest.iter().position(|&b| b == b'\n') {
            Some(i) => (&rest[..i], i + 1),
            None => (rest, rest.len()),
        };
        self.pos += used;
        Ok(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_and_big_endian() {
        let data = [1, 0, 0, 0, 0, 0, 0, 2];
        let mut r = Reader::new(&data, false);
        assert_eq!(r.i32("a").unwrap(), 1);
        assert_eq!(r.i32("b").unwrap(), 0x0200_0000);
        let mut r = Reader::new(&data, true);
        assert_eq!(r.i32("a").unwrap(), 0x0100_0000);
        assert_eq!(r.i32("b").unwrap(), 2);
        assert_eq!(r.u8("c"), Err(Error::Truncated("c")));
    }

    #[test]
    fn strings_and_lines() {
        let mut data = vec![3, 0, 0, 0];
        data.extend_from_slice(b"abcline one\nline two");
        let mut r = Reader::new(&data, false);
        assert_eq!(r.string("s").unwrap(), "abc");
        assert_eq!(r.line("l").unwrap(), b"line one");
        assert_eq!(r.line("l").unwrap(), b"line two");
        assert!(r.line("l").is_err());
        let mut r = Reader::new(&[9, 0, 0, 0, b'a'], false);
        assert_eq!(r.string("s"), Err(Error::Truncated("s")));
    }
}
