//! CFF DICT data: operands and operators.

use crate::error::{Error, Result};

/// One DICT operand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Operand {
    Int(i32),
    Real(f64),
}

impl Operand {
    pub fn as_f64(self) -> f64 {
        match self {
            Operand::Int(i) => i as f64,
            Operand::Real(r) => r,
        }
    }

    pub fn as_i64(self) -> i64 {
        match self {
            Operand::Int(i) => i as i64,
            Operand::Real(r) => r as i64,
        }
    }
}

/// One DICT entry: an operator, its operands and the raw bytes of the
/// operands (so unchanged entries can be copied exactly).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry<'a> {
    pub op: u16,
    pub operands: Vec<Operand>,
    pub raw_operands: &'a [u8],
}

/// A parsed DICT.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Dict<'a> {
    pub entries: Vec<Entry<'a>>,
}

/// Two-byte operators are stored as `1200 + second byte`.
pub(crate) const fn esc(b: u8) -> u16 {
    1200 + b as u16
}

pub(crate) mod op {
    use super::esc;
    pub const VERSION: u16 = 0;
    pub const NOTICE: u16 = 1;
    pub const FULL_NAME: u16 = 2;
    pub const FAMILY_NAME: u16 = 3;
    pub const WEIGHT: u16 = 4;
    pub const STD_VW: u16 = 11;
    pub const UNIQUE_ID: u16 = 13;
    pub const XUID: u16 = 14;
    pub const CHARSET: u16 = 15;
    pub const ENCODING: u16 = 16;
    pub const CHAR_STRINGS: u16 = 17;
    pub const PRIVATE: u16 = 18;
    pub const SUBRS: u16 = 19;
    pub const DEFAULT_WIDTH_X: u16 = 20;
    pub const NOMINAL_WIDTH_X: u16 = 21;
    pub const COPYRIGHT: u16 = esc(0);
    pub const CHARSTRING_TYPE: u16 = esc(6);
    pub const POSTSCRIPT: u16 = esc(21);
    pub const BASE_FONT_NAME: u16 = esc(22);
    pub const ROS: u16 = esc(30);
    pub const CID_COUNT: u16 = esc(34);
    pub const UID_BASE: u16 = esc(35);
    pub const FD_ARRAY: u16 = esc(36);
    pub const FD_SELECT: u16 = esc(37);
    pub const FONT_NAME: u16 = esc(38);
}

/// Operators whose operand is a string id.
pub(crate) fn is_sid_op(o: u16) -> bool {
    matches!(
        o,
        op::VERSION
            | op::NOTICE
            | op::FULL_NAME
            | op::FAMILY_NAME
            | op::WEIGHT
            | op::COPYRIGHT
            | op::POSTSCRIPT
            | op::BASE_FONT_NAME
            | op::FONT_NAME
    )
}

impl<'a> Dict<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Dict<'a>> {
        let mut entries = Vec::new();
        let mut operands = Vec::new();
        let mut start = 0usize;
        let mut i = 0usize;
        while i < data.len() {
            let b = data[i];
            match b {
                0..=21 => {
                    let raw = &data[start..i];
                    let op = if b == 12 {
                        i += 1;
                        esc(*data.get(i).ok_or(Error::Truncated("CFF DICT operator"))?)
                    } else {
                        b as u16
                    };
                    i += 1;
                    entries.push(Entry {
                        op,
                        operands: std::mem::take(&mut operands),
                        raw_operands: raw,
                    });
                    start = i;
                    if entries.len() > 4096 {
                        return Err(Error::Limit("a CFF DICT has too many entries"));
                    }
                }
                28 => {
                    let v = data.get(i + 1..i + 3).ok_or(Error::Truncated("CFF DICT number"))?;
                    operands.push(Operand::Int(i16::from_be_bytes([v[0], v[1]]) as i32));
                    i += 3;
                }
                29 => {
                    let v = data.get(i + 1..i + 5).ok_or(Error::Truncated("CFF DICT number"))?;
                    operands.push(Operand::Int(i32::from_be_bytes([v[0], v[1], v[2], v[3]])));
                    i += 5;
                }
                30 => {
                    let (val, len) = parse_real(&data[i + 1..])?;
                    operands.push(Operand::Real(val));
                    i += 1 + len;
                }
                32..=246 => {
                    operands.push(Operand::Int(b as i32 - 139));
                    i += 1;
                }
                247..=250 => {
                    let b1 = *data.get(i + 1).ok_or(Error::Truncated("CFF DICT number"))? as i32;
                    operands.push(Operand::Int((b as i32 - 247) * 256 + b1 + 108));
                    i += 2;
                }
                251..=254 => {
                    let b1 = *data.get(i + 1).ok_or(Error::Truncated("CFF DICT number"))? as i32;
                    operands.push(Operand::Int(-(b as i32 - 251) * 256 - b1 - 108));
                    i += 2;
                }
                _ => return Err(Error::Malformed("a CFF DICT has a reserved byte")),
            }
            if operands.len() > 48 {
                return Err(Error::Malformed("a CFF DICT entry has too many operands"));
            }
        }
        Ok(Dict { entries })
    }

    pub fn get(&self, op: u16) -> Option<&[Operand]> {
        self.entries.iter().find(|e| e.op == op).map(|e| &e.operands[..])
    }

    pub fn number(&self, op: u16) -> Option<f64> {
        self.get(op).and_then(|o| o.first()).map(|o| o.as_f64())
    }

    /// An offset operand (non-negative integer) as `usize`.
    pub fn offset(&self, op: u16) -> Result<Option<usize>> {
        match self.get(op).and_then(|o| o.first()) {
            None => Ok(None),
            Some(o) => {
                let v = o.as_i64();
                if v < 0 {
                    Err(Error::Malformed("a CFF offset is negative"))
                } else {
                    Ok(Some(v as usize))
                }
            }
        }
    }

    /// Two operands (size, offset) as for `Private`.
    pub fn pair(&self, op: u16) -> Result<Option<(usize, usize)>> {
        match self.get(op) {
            None => Ok(None),
            Some([a, b, ..]) => {
                let (a, b) = (a.as_i64(), b.as_i64());
                if a < 0 || b < 0 {
                    Err(Error::Malformed("a CFF offset is negative"))
                } else {
                    Ok(Some((a as usize, b as usize)))
                }
            }
            Some(_) => Err(Error::Malformed("a CFF DICT entry lacks operands")),
        }
    }
}

fn parse_real(d: &[u8]) -> Result<(f64, usize)> {
    let mut s = String::new();
    for (i, &b) in d.iter().enumerate() {
        for nib in [b >> 4, b & 15] {
            match nib {
                0..=9 => s.push((b'0' + nib) as char),
                0xa => s.push('.'),
                0xb => s.push('E'),
                0xc => s.push_str("E-"),
                0xe => s.push('-'),
                0xf => {
                    let v = s.parse::<f64>().unwrap_or(0.0);
                    return Ok((if v.is_finite() { v } else { 0.0 }, i + 1));
                }
                _ => return Err(Error::Malformed("a CFF real number is invalid")),
            }
        }
        if s.len() > 64 {
            return Err(Error::Malformed("a CFF real number is too long"));
        }
    }
    Err(Error::Truncated("CFF real number"))
}

/// Encodes an integer in the shortest DICT form.
pub(crate) fn push_int(v: i32, out: &mut Vec<u8>) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => {
            let v = v - 108;
            out.push((v / 256 + 247) as u8);
            out.push((v % 256) as u8);
        }
        -1131..=-108 => {
            let v = -v - 108;
            out.push((v / 256 + 251) as u8);
            out.push((v % 256) as u8);
        }
        -32768..=32767 => {
            out.push(28);
            out.extend_from_slice(&(v as i16).to_be_bytes());
        }
        _ => push_int5(v, out),
    }
}

/// Encodes an integer in the fixed 5-byte form (for offsets laid out in
/// one pass).
pub(crate) fn push_int5(v: i32, out: &mut Vec<u8>) {
    out.push(29);
    out.extend_from_slice(&v.to_be_bytes());
}

/// Encodes a real number.
#[cfg(test)]
pub(crate) fn push_real(v: f64, out: &mut Vec<u8>) {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        push_int(v as i32, out);
        return;
    }
    let s = format!("{v:e}");
    let mut nibbles = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => nibbles.push(c as u8 - b'0'),
            '.' => nibbles.push(0xa),
            '-' => nibbles.push(0xe),
            'e' | 'E' => {
                if chars.peek() == Some(&'-') {
                    chars.next();
                    nibbles.push(0xc);
                } else {
                    nibbles.push(0xb);
                }
            }
            _ => {}
        }
    }
    nibbles.push(0xf);
    if nibbles.len() % 2 == 1 {
        nibbles.push(0xf);
    }
    out.push(30);
    for p in nibbles.chunks(2) {
        out.push((p[0] << 4) | p[1]);
    }
}

/// Encodes an operator.
pub(crate) fn push_op(o: u16, out: &mut Vec<u8>) {
    if o >= 1200 {
        out.push(12);
        out.push((o - 1200) as u8);
    } else {
        out.push(o as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        for v in [
            0,
            1,
            -1,
            107,
            108,
            -107,
            -108,
            1131,
            -1131,
            1132,
            -1132,
            32767,
            -32768,
            40000,
            -100000,
            i32::MAX,
        ] {
            let mut d = Vec::new();
            push_int(v, &mut d);
            push_op(op::CHARSET, &mut d);
            let dict = Dict::parse(&d).unwrap();
            assert_eq!(dict.get(op::CHARSET), Some(&[Operand::Int(v)][..]), "{v}");
        }
        for v in [0.5, -2.25, 0.001, 1e-5, 123456.75, -0.039625] {
            let mut d = Vec::new();
            push_real(v, &mut d);
            push_op(esc(2), &mut d);
            let got = Dict::parse(&d).unwrap().number(esc(2)).unwrap();
            assert!((got - v).abs() < 1e-9 * v.abs().max(1.0), "{v} {got}");
        }
    }

    #[test]
    fn known_real() {
        // -2.25 encoded as 1e e2 a2 5f
        let d = [0x1e, 0xe2, 0xa2, 0x5f, 12, 2];
        assert_eq!(Dict::parse(&d).unwrap().number(esc(2)), Some(-2.25));
        // 0.140541E-3: 1e 0a 14 05 41 c3 ff
        let d = [0x1e, 0x0a, 0x14, 0x05, 0x41, 0xc3, 0xff, 12, 2];
        let v = Dict::parse(&d).unwrap().number(esc(2)).unwrap();
        assert!((v - 0.140541e-3).abs() < 1e-12);
    }

    #[test]
    fn damaged() {
        assert!(Dict::parse(&[28, 1]).is_err());
        assert!(Dict::parse(&[30, 0x12]).is_err());
        assert!(Dict::parse(&[255]).is_err());
        assert!(Dict::parse(&[12]).is_err());
        assert!(Dict::parse(&[139; 60]).is_err());
        let d = Dict::parse(&[139, 18]).unwrap();
        assert!(d.pair(op::PRIVATE).is_err());
        let d = Dict::parse(&[138, 17]).unwrap();
        assert!(d.offset(op::CHAR_STRINGS).is_err());
    }
}
