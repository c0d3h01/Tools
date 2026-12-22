//! The TIFF header and image file directories (IFDs).
//!
//! Directories are parsed eagerly (tag, type, count and where the value
//! lives) but values are read only when asked for, after a bounds check.

use std::collections::HashSet;

use crate::error::{corrupt, Error, Result};
use crate::Limits;

/// Byte order of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrder {
    /// `II`: least significant byte first.
    Little,
    /// `MM`: most significant byte first.
    Big,
}

/// Field (value) types defined by TIFF 6 and BigTIFF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    /// 8-bit unsigned integer.
    Byte,
    /// 8-bit bytes holding 7-bit ASCII, NUL-terminated.
    Ascii,
    /// 16-bit unsigned integer.
    Short,
    /// 32-bit unsigned integer.
    Long,
    /// Two LONGs: numerator and denominator.
    Rational,
    /// 8-bit signed integer.
    SByte,
    /// 8-bit bytes of any meaning.
    Undefined,
    /// 16-bit signed integer.
    SShort,
    /// 32-bit signed integer.
    SLong,
    /// Two SLONGs: numerator and denominator.
    SRational,
    /// IEEE single precision.
    Float,
    /// IEEE double precision.
    Double,
    /// 32-bit IFD offset.
    Ifd,
    /// 64-bit unsigned integer (BigTIFF).
    Long8,
    /// 64-bit signed integer (BigTIFF).
    SLong8,
    /// 64-bit IFD offset (BigTIFF).
    Ifd8,
}

impl FieldType {
    /// Maps the numeric type code; `None` for codes TIFF does not define.
    pub fn from_code(code: u16) -> Option<FieldType> {
        Some(match code {
            1 => FieldType::Byte,
            2 => FieldType::Ascii,
            3 => FieldType::Short,
            4 => FieldType::Long,
            5 => FieldType::Rational,
            6 => FieldType::SByte,
            7 => FieldType::Undefined,
            8 => FieldType::SShort,
            9 => FieldType::SLong,
            10 => FieldType::SRational,
            11 => FieldType::Float,
            12 => FieldType::Double,
            13 => FieldType::Ifd,
            16 => FieldType::Long8,
            17 => FieldType::SLong8,
            18 => FieldType::Ifd8,
            _ => return None,
        })
    }

    /// Size in bytes of one value of this type.
    pub fn size(self) -> u64 {
        match self {
            FieldType::Byte | FieldType::Ascii | FieldType::SByte | FieldType::Undefined => 1,
            FieldType::Short | FieldType::SShort => 2,
            FieldType::Long | FieldType::SLong | FieldType::Float | FieldType::Ifd => 4,
            FieldType::Rational | FieldType::SRational | FieldType::Double | FieldType::Long8 | FieldType::SLong8 | FieldType::Ifd8 => 8,
        }
    }
}

/// Where an entry's value bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueLoc {
    /// Stored in the entry itself (up to 8 bytes, the first `len` used).
    Inline([u8; 8], u8),
    /// Stored at this file offset.
    Offset(u64),
}

/// One directory entry: a tag and its value's description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The tag number (see [`crate::tags`]).
    pub tag: u16,
    /// The value type.
    pub field_type: FieldType,
    /// Number of values.
    pub count: u64,
    loc: ValueLoc,
}

/// A decoded entry value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// BYTE values.
    Byte(Vec<u8>),
    /// ASCII bytes, including any NUL terminators.
    Ascii(Vec<u8>),
    /// SHORT values.
    Short(Vec<u16>),
    /// LONG values.
    Long(Vec<u32>),
    /// RATIONAL values as (numerator, denominator).
    Rational(Vec<(u32, u32)>),
    /// SBYTE values.
    SByte(Vec<i8>),
    /// UNDEFINED bytes.
    Undefined(Vec<u8>),
    /// SSHORT values.
    SShort(Vec<i16>),
    /// SLONG values.
    SLong(Vec<i32>),
    /// SRATIONAL values as (numerator, denominator).
    SRational(Vec<(i32, i32)>),
    /// FLOAT values.
    Float(Vec<f32>),
    /// DOUBLE values.
    Double(Vec<f64>),
    /// IFD offsets.
    Ifd(Vec<u32>),
    /// LONG8 values.
    Long8(Vec<u64>),
    /// SLONG8 values.
    SLong8(Vec<i64>),
    /// IFD8 offsets.
    Ifd8(Vec<u64>),
}

impl Value {
    /// Number of values.
    pub fn len(&self) -> usize {
        match self {
            Value::Byte(v) | Value::Ascii(v) | Value::Undefined(v) => v.len(),
            Value::Short(v) => v.len(),
            Value::Long(v) | Value::Ifd(v) => v.len(),
            Value::Rational(v) => v.len(),
            Value::SByte(v) => v.len(),
            Value::SShort(v) => v.len(),
            Value::SLong(v) => v.len(),
            Value::SRational(v) => v.len(),
            Value::Float(v) => v.len(),
            Value::Double(v) => v.len(),
            Value::Long8(v) | Value::Ifd8(v) => v.len(),
            Value::SLong8(v) => v.len(),
        }
    }

    /// True when there are no values.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The values as unsigned integers, for the unsigned integer types
    /// (BYTE, SHORT, LONG, LONG8, IFD, IFD8, UNDEFINED). `None` otherwise.
    pub fn to_u64s(&self) -> Option<Vec<u64>> {
        Some(match self {
            Value::Byte(v) | Value::Undefined(v) => v.iter().map(|&x| u64::from(x)).collect(),
            Value::Short(v) => v.iter().map(|&x| u64::from(x)).collect(),
            Value::Long(v) | Value::Ifd(v) => v.iter().map(|&x| u64::from(x)).collect(),
            Value::Long8(v) | Value::Ifd8(v) => v.clone(),
            _ => return None,
        })
    }

    /// The values as floating point numbers, for every numeric type
    /// (rationals are divided out; a zero denominator gives 0). `None` for
    /// ASCII.
    pub fn to_f64s(&self) -> Option<Vec<f64>> {
        fn ratio(n: f64, d: f64) -> f64 {
            if d == 0.0 {
                0.0
            } else {
                n / d
            }
        }
        Some(match self {
            Value::Ascii(_) => return None,
            Value::Rational(v) => v.iter().map(|&(n, d)| ratio(f64::from(n), f64::from(d))).collect(),
            Value::SRational(v) => v.iter().map(|&(n, d)| ratio(f64::from(n), f64::from(d))).collect(),
            Value::SByte(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Value::SShort(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Value::SLong(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Value::SLong8(v) => v.iter().map(|&x| x as f64).collect(),
            Value::Float(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Value::Double(v) => v.clone(),
            other => other.to_u64s()?.into_iter().map(|x| x as f64).collect(),
        })
    }

    /// ASCII text up to the first NUL, with non-ASCII bytes replaced.
    pub fn to_text(&self) -> Option<String> {
        match self {
            Value::Ascii(v) => {
                let end = v.iter().position(|&b| b == 0).unwrap_or(v.len());
                Some(String::from_utf8_lossy(&v[..end]).into_owned())
            }
            _ => None,
        }
    }
}

/// One image file directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ifd {
    /// File offset of the directory.
    pub offset: u64,
    entries: Vec<Entry>,
}

impl Ifd {
    /// All entries, sorted by tag.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry for `tag`, if present (the first one when a tag repeats).
    pub fn entry(&self, tag: u16) -> Option<&Entry> {
        let i = self.entries.partition_point(|e| e.tag < tag);
        self.entries.get(i).filter(|e| e.tag == tag)
    }
}

/// The parsed file header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Byte order.
    pub byte_order: ByteOrder,
    /// True for BigTIFF (version 43).
    pub big_tiff: bool,
    /// Offset of the first IFD.
    pub first_ifd: u64,
}

/// Bounds-checked reading of numbers in the file's byte order.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'a> {
    pub data: &'a [u8],
    pub order: ByteOrder,
}

impl<'a> Reader<'a> {
    pub fn bytes(&self, off: u64, len: u64) -> Result<&'a [u8]> {
        let start = usize::try_from(off).map_err(|_| Error::Truncated("offset"))?;
        let len = usize::try_from(len).map_err(|_| Error::Truncated("length"))?;
        let end = start.checked_add(len).ok_or(Error::Truncated("length"))?;
        self.data.get(start..end).ok_or(Error::Truncated("a value or directory"))
    }

    fn array<const N: usize>(&self, off: u64) -> Result<[u8; N]> {
        let b = self.bytes(off, N as u64)?;
        let mut out = [0u8; N];
        out.copy_from_slice(b);
        Ok(out)
    }

    pub fn u16(&self, off: u64) -> Result<u16> {
        let b = self.array::<2>(off)?;
        Ok(match self.order {
            ByteOrder::Little => u16::from_le_bytes(b),
            ByteOrder::Big => u16::from_be_bytes(b),
        })
    }

    pub fn u32(&self, off: u64) -> Result<u32> {
        let b = self.array::<4>(off)?;
        Ok(match self.order {
            ByteOrder::Little => u32::from_le_bytes(b),
            ByteOrder::Big => u32::from_be_bytes(b),
        })
    }

    pub fn u64(&self, off: u64) -> Result<u64> {
        let b = self.array::<8>(off)?;
        Ok(match self.order {
            ByteOrder::Little => u64::from_le_bytes(b),
            ByteOrder::Big => u64::from_be_bytes(b),
        })
    }
}

/// Parses the 8- or 16-byte header.
pub(crate) fn parse_header(data: &[u8]) -> Result<Header> {
    let order = match data.get(0..2) {
        Some(b"II") => ByteOrder::Little,
        Some(b"MM") => ByteOrder::Big,
        _ => return Err(Error::NotTiff),
    };
    let r = Reader { data, order };
    let version = r.u16(2).map_err(|_| Error::NotTiff)?;
    match version {
        42 => Ok(Header {
            byte_order: order,
            big_tiff: false,
            first_ifd: u64::from(r.u32(4)?),
        }),
        43 => {
            let size = r.u16(4)?;
            let zero = r.u16(6)?;
            if size != 8 || zero != 0 {
                return Err(corrupt("the BigTIFF header has an unexpected offset size"));
            }
            Ok(Header {
                byte_order: order,
                big_tiff: true,
                first_ifd: r.u64(8)?,
            })
        }
        _ => Err(Error::NotTiff),
    }
}

/// Parses one IFD; returns it and the offset of the next one.
fn parse_ifd(r: &Reader<'_>, big: bool, off: u64, budget: &mut usize) -> Result<(Ifd, u64)> {
    let (count, entry_size, first, value_size) = if big {
        (r.u64(off)?, 20u64, off.checked_add(8), 8u64)
    } else {
        (u64::from(r.u16(off)?), 12u64, off.checked_add(2), 4u64)
    };
    let first = first.ok_or(Error::Truncated("directory"))?;
    let table_len = count.checked_mul(entry_size).ok_or(Error::Truncated("directory"))?;
    // The whole table must be inside the file before anything is allocated.
    r.bytes(first, table_len)?;
    let count_usize = usize::try_from(count).map_err(|_| Error::LimitExceeded("directory entries"))?;
    if count_usize > *budget {
        return Err(Error::LimitExceeded("directory entries"));
    }
    *budget -= count_usize;
    let mut entries = Vec::with_capacity(count_usize);
    for i in 0..count {
        let e = first + i * entry_size;
        let tag = r.u16(e)?;
        let ty = r.u16(e + 2)?;
        let (n, value_off) = if big {
            (r.u64(e + 4)?, e + 12)
        } else {
            (u64::from(r.u32(e + 4)?), e + 8)
        };
        // TIFF 6: readers skip fields of unknown type.
        let Some(field_type) = FieldType::from_code(ty) else {
            continue;
        };
        let total = match n.checked_mul(field_type.size()) {
            Some(t) => t,
            None => continue,
        };
        let loc = if total <= value_size {
            let mut inline = [0u8; 8];
            let src = r.bytes(value_off, value_size)?;
            inline[..src.len()].copy_from_slice(src);
            ValueLoc::Inline(inline, total as u8)
        } else if big {
            ValueLoc::Offset(r.u64(value_off)?)
        } else {
            ValueLoc::Offset(u64::from(r.u32(value_off)?))
        };
        entries.push(Entry {
            tag,
            field_type,
            count: n,
            loc,
        });
    }
    // Stable sort keeps the first occurrence of a repeated tag first.
    entries.sort_by_key(|e| e.tag);
    let next_off = first + table_len;
    let next = if big {
        r.u64(next_off).unwrap_or(0)
    } else {
        u64::from(r.u32(next_off).unwrap_or(0))
    };
    Ok((Ifd { offset: off, entries }, next))
}

/// Walks the IFD chain from the header, stopping at a loop, at a damaged
/// directory after the first, or at the limits.
pub(crate) fn parse_chain(data: &[u8], header: &Header, limits: &Limits) -> Result<Vec<Ifd>> {
    let r = Reader {
        data,
        order: header.byte_order,
    };
    let mut ifds = Vec::new();
    let mut seen = HashSet::new();
    let mut budget = limits.max_directory_entries;
    let mut off = header.first_ifd;
    while off != 0 {
        if !seen.insert(off) {
            break;
        }
        if ifds.len() >= limits.max_pages {
            return Err(Error::LimitExceeded("number of pages"));
        }
        match parse_ifd(&r, header.big_tiff, off, &mut budget) {
            Ok((ifd, next)) => {
                ifds.push(ifd);
                off = next;
            }
            Err(e @ Error::LimitExceeded(_)) => return Err(e),
            Err(e) => {
                if ifds.is_empty() {
                    return Err(e);
                }
                break;
            }
        }
    }
    if ifds.is_empty() {
        return Err(corrupt("the file has no image directory"));
    }
    Ok(ifds)
}

/// Reads an entry's values.
pub(crate) fn read_value(r: &Reader<'_>, e: &Entry) -> Result<Value> {
    let size = e.field_type.size();
    let total = e.count.checked_mul(size).ok_or(Error::Truncated("a value"))?;
    let bytes: &[u8] = match &e.loc {
        ValueLoc::Inline(b, len) => &b[..usize::from(*len)],
        ValueLoc::Offset(off) => r.bytes(*off, total)?,
    };
    let order = r.order;
    let u16s = || {
        bytes
            .chunks_exact(2)
            .map(|c| match order {
                ByteOrder::Little => u16::from_le_bytes([c[0], c[1]]),
                ByteOrder::Big => u16::from_be_bytes([c[0], c[1]]),
            })
            .collect::<Vec<u16>>()
    };
    let u32s = || {
        bytes
            .chunks_exact(4)
            .map(|c| {
                let a = [c[0], c[1], c[2], c[3]];
                match order {
                    ByteOrder::Little => u32::from_le_bytes(a),
                    ByteOrder::Big => u32::from_be_bytes(a),
                }
            })
            .collect::<Vec<u32>>()
    };
    let u64s = || {
        bytes
            .chunks_exact(8)
            .map(|c| {
                let mut a = [0u8; 8];
                a.copy_from_slice(c);
                match order {
                    ByteOrder::Little => u64::from_le_bytes(a),
                    ByteOrder::Big => u64::from_be_bytes(a),
                }
            })
            .collect::<Vec<u64>>()
    };
    Ok(match e.field_type {
        FieldType::Byte => Value::Byte(bytes.to_vec()),
        FieldType::Ascii => Value::Ascii(bytes.to_vec()),
        FieldType::Undefined => Value::Undefined(bytes.to_vec()),
        FieldType::SByte => Value::SByte(bytes.iter().map(|&b| b as i8).collect()),
        FieldType::Short => Value::Short(u16s()),
        FieldType::SShort => Value::SShort(u16s().into_iter().map(|v| v as i16).collect()),
        FieldType::Long => Value::Long(u32s()),
        FieldType::Ifd => Value::Ifd(u32s()),
        FieldType::SLong => Value::SLong(u32s().into_iter().map(|v| v as i32).collect()),
        FieldType::Float => Value::Float(u32s().into_iter().map(f32::from_bits).collect()),
        FieldType::Rational => Value::Rational(u32s().chunks_exact(2).map(|p| (p[0], p[1])).collect()),
        FieldType::SRational => Value::SRational(u32s().chunks_exact(2).map(|p| (p[0] as i32, p[1] as i32)).collect()),
        FieldType::Double => Value::Double(u64s().into_iter().map(f64::from_bits).collect()),
        FieldType::Long8 => Value::Long8(u64s()),
        FieldType::Ifd8 => Value::Ifd8(u64s()),
        FieldType::SLong8 => Value::SLong8(u64s().into_iter().map(|v| v as i64).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_both_byte_orders() {
        // One IFD with a SHORT (inline), a RATIONAL and ASCII (out of line).
        for order in [ByteOrder::Little, ByteOrder::Big] {
            let mut f = Vec::new();
            let p16 = |v: u16| match order {
                ByteOrder::Little => v.to_le_bytes(),
                ByteOrder::Big => v.to_be_bytes(),
            };
            let p32 = |v: u32| match order {
                ByteOrder::Little => v.to_le_bytes(),
                ByteOrder::Big => v.to_be_bytes(),
            };
            f.extend_from_slice(if order == ByteOrder::Little { b"II" } else { b"MM" });
            f.extend_from_slice(&p16(42));
            f.extend_from_slice(&p32(8));
            f.extend_from_slice(&p16(3));
            for (tag, ty, count, val) in [(259u16, 3u16, 1u32, 0u32), (282, 5, 1, 50), (305, 2, 5, 58)] {
                f.extend_from_slice(&p16(tag));
                f.extend_from_slice(&p16(ty));
                f.extend_from_slice(&p32(count));
                if ty == 3 {
                    f.extend_from_slice(&p16(5));
                    f.extend_from_slice(&[0, 0]);
                } else {
                    f.extend_from_slice(&p32(val));
                }
            }
            f.extend_from_slice(&p32(0));
            assert_eq!(f.len(), 50);
            f.extend_from_slice(&p32(300));
            f.extend_from_slice(&p32(2));
            f.extend_from_slice(b"abcd\0");
            let header = parse_header(&f).unwrap();
            assert_eq!(header.byte_order, order);
            let ifds = parse_chain(&f, &header, &Limits::default()).unwrap();
            let r = Reader { data: &f, order };
            let get = |tag| read_value(&r, ifds[0].entry(tag).unwrap()).unwrap();
            assert_eq!(get(259), Value::Short(vec![5]));
            assert_eq!(get(282).to_f64s(), Some(vec![150.0]));
            assert_eq!(get(305).to_text().as_deref(), Some("abcd"));
            assert_eq!(get(305).to_u64s(), None);
            assert!(ifds[0].entry(999).is_none());
        }
    }
}
