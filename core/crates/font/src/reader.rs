//! Bounds-checked big-endian reading over borrowed bytes.

use crate::error::{Error, Result};

/// A cursor over a byte slice. Every read is checked and returns `Err` when
/// the data is too short; nothing here can panic.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    what: &'static str,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `data`. `what` names the structure in errors.
    pub fn new(data: &'a [u8], what: &'static str) -> Self {
        Reader { data, pos: 0, what }
    }

    /// A reader at `offset` into `data`.
    pub fn at(data: &'a [u8], offset: usize, what: &'static str) -> Result<Self> {
        if offset > data.len() {
            return Err(Error::Truncated(what));
        }
        Ok(Reader { data, pos: offset, what })
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    #[cfg(test)]
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated(self.what))?;
        if end > self.data.len() {
            return Err(Error::Truncated(self.what));
        }
        self.pos = end;
        Ok(())
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated(self.what))?;
        let s = self.data.get(self.pos..end).ok_or(Error::Truncated(self.what))?;
        self.pos = end;
        Ok(s)
    }

    pub fn u8(&mut self) -> Result<u8> {
        let b = *self.data.get(self.pos).ok_or(Error::Truncated(self.what))?;
        self.pos += 1;
        Ok(b)
    }

    pub fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }

    pub fn u16(&mut self) -> Result<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn i16(&mut self) -> Result<i16> {
        Ok(self.u16()? as i16)
    }

    pub fn u24(&mut self) -> Result<u32> {
        let b = self.bytes(3)?;
        Ok(u32::from_be_bytes([0, b[0], b[1], b[2]]))
    }

    pub fn u32(&mut self) -> Result<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    /// 16.16 fixed-point number.
    pub fn fixed(&mut self) -> Result<f32> {
        Ok(self.i32()? as f32 / 65536.0)
    }

    /// 2.14 fixed-point number.
    pub fn f2dot14(&mut self) -> Result<f32> {
        Ok(self.i16()? as f32 / 16384.0)
    }

    pub fn tag(&mut self) -> Result<[u8; 4]> {
        let b = self.bytes(4)?;
        Ok([b[0], b[1], b[2], b[3]])
    }

    /// Reads an unsigned offset of `size` bytes (1 to 4).
    pub fn offset(&mut self, size: u8) -> Result<u32> {
        match size {
            1 => Ok(self.u8()? as u32),
            2 => Ok(self.u16()? as u32),
            3 => self.u24(),
            4 => self.u32(),
            _ => Err(Error::Malformed("an offset size is not 1 to 4")),
        }
    }
}

/// Reads a `u16` at `off`, or `Err` if out of range.
pub(crate) fn u16_at(data: &[u8], off: usize) -> Result<u16> {
    let end = off.checked_add(2).ok_or(Error::Truncated("table"))?;
    let b = data.get(off..end).ok_or(Error::Truncated("table"))?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

/// Reads an `i16` at `off`.
pub(crate) fn i16_at(data: &[u8], off: usize) -> Result<i16> {
    Ok(u16_at(data, off)? as i16)
}

/// Reads a `u32` at `off`.
pub(crate) fn u32_at(data: &[u8], off: usize) -> Result<u32> {
    let end = off.checked_add(4).ok_or(Error::Truncated("table"))?;
    let b = data.get(off..end).ok_or(Error::Truncated("table"))?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_bounds() {
        let d = [0x12, 0x34, 0x56, 0x78, 0xff];
        let mut r = Reader::new(&d, "t");
        assert_eq!(r.u16().unwrap(), 0x1234);
        assert_eq!(r.u24().unwrap(), 0x5678ff);
        assert!(r.u8().is_err());
        let mut r = Reader::new(&d, "t");
        assert_eq!(r.u32().unwrap(), 0x12345678);
        assert_eq!(r.i8().unwrap(), -1);
        assert!(r.skip(1).is_err());
        assert!(Reader::at(&d, 6, "t").is_err());
        let mut r = Reader::new(&d, "t");
        assert!(r.skip(usize::MAX).is_err());
        assert!(r.bytes(usize::MAX).is_err());
        assert!(u16_at(&d, usize::MAX).is_err());
        let f = [0x00, 0x01, 0x80, 0x00];
        assert_eq!(Reader::new(&f, "t").fixed().unwrap(), 1.5);
        let f = [0x40, 0x00];
        assert_eq!(Reader::new(&f, "t").f2dot14().unwrap(), 1.0);
        let f = [0xC0, 0x00];
        assert_eq!(Reader::new(&f, "t").f2dot14().unwrap(), -1.0);
    }
}
