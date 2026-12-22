//! zlib (RFC 1950) and gzip (RFC 1952) framing.

use crate::checksum::{adler32_update, crc32_update};
use crate::inflate::Inflater;
use crate::{Error, InflateOptions};

/// Result of decoding one raw DEFLATE stream.
pub(crate) struct Raw {
    pub(crate) out: Vec<u8>,
    /// Input bytes used.
    pub(crate) used: usize,
    /// False if lenient mode stopped early.
    pub(crate) complete: bool,
}

pub(crate) fn inflate_raw(data: &[u8], opts: InflateOptions) -> Result<Raw, Error> {
    let mut inf = Inflater::new(data, opts.max_output);
    match inf.run() {
        Ok(()) => {
            let used = inf.consumed();
            Ok(Raw {
                out: inf.out,
                used,
                complete: true,
            })
        }
        Err(Error::TooLarge) => Err(Error::TooLarge),
        Err(e) => {
            if opts.lenient {
                let used = inf.consumed();
                Ok(Raw {
                    out: inf.out,
                    used,
                    complete: false,
                })
            } else {
                Err(e)
            }
        }
    }
}

fn zlib_header(level: u8) -> [u8; 2] {
    let flevel: u8 = match level {
        0 | 1 => 0,
        2..=5 => 1,
        6 => 2,
        _ => 3,
    };
    let cmf = 0x78u8;
    let mut flg = flevel << 6;
    let rem = ((cmf as u16) << 8 | flg as u16) % 31;
    if rem != 0 {
        flg += (31 - rem) as u8;
    }
    [cmf, flg]
}

pub(crate) fn zlib_compress(data: &[u8], level: u8) -> Vec<u8> {
    let body = crate::deflate::deflate(data, level);
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&zlib_header(level.min(9)));
    out.extend_from_slice(&body);
    out.extend_from_slice(&adler32_update(1, data).to_be_bytes());
    out
}

fn check_zlib_header(data: &[u8]) -> Result<(), Error> {
    let (cmf, flg) = match data {
        [a, b, ..] => (*a, *b),
        _ => return Err(Error::UnexpectedEof),
    };
    if cmf & 0x0F != 8 {
        return Err(Error::Corrupt("zlib header names an unknown compression method"));
    }
    if cmf >> 4 > 7 {
        return Err(Error::Corrupt("zlib header has a window size over 32 KiB"));
    }
    if !((cmf as u16) << 8 | flg as u16).is_multiple_of(31) {
        return Err(Error::Corrupt("zlib header check bits are wrong"));
    }
    if flg & 0x20 != 0 {
        return Err(Error::Corrupt("the stream needs a preset dictionary, which is not supported"));
    }
    Ok(())
}

pub(crate) fn zlib_decompress(data: &[u8], opts: InflateOptions) -> Result<Vec<u8>, Error> {
    if let Err(e) = check_zlib_header(data) {
        // Some writers leave the header out; lenient readers try raw DEFLATE.
        if opts.lenient && !matches!(e, Error::Corrupt(m) if m.contains("dictionary")) {
            return inflate_raw(data, opts).map(|r| r.out);
        }
        return Err(e);
    }
    let body = data.get(2..).unwrap_or(&[]);
    let raw = inflate_raw(body, opts)?;
    if opts.lenient {
        return Ok(raw.out);
    }
    let t = body.get(raw.used..raw.used + 4).ok_or(Error::UnexpectedEof)?;
    let want = u32::from_be_bytes([t[0], t[1], t[2], t[3]]);
    if want != adler32_update(1, &raw.out) {
        return Err(Error::Checksum);
    }
    Ok(raw.out)
}

pub(crate) fn gzip_compress(data: &[u8], level: u8) -> Vec<u8> {
    let level = level.min(9);
    let body = crate::deflate::deflate(data, level);
    let xfl = match level {
        9 => 2,
        1 => 4,
        _ => 0,
    };
    let mut out = Vec::with_capacity(body.len() + 18);
    out.extend_from_slice(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, xfl, 255]);
    out.extend_from_slice(&body);
    out.extend_from_slice(&(!crc32_update(!0, data)).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

const FHCRC: u8 = 0x02;
const FEXTRA: u8 = 0x04;
const FNAME: u8 = 0x08;
const FCOMMENT: u8 = 0x10;

/// Parses a gzip member header and returns its length.
fn gzip_header(d: &[u8]) -> Result<usize, Error> {
    let eof = Error::UnexpectedEof;
    let fixed = d.get(..10).ok_or(eof.clone())?;
    if fixed[0] != 0x1F || fixed[1] != 0x8B {
        return Err(Error::Corrupt("not a gzip stream"));
    }
    if fixed[2] != 8 {
        return Err(Error::Corrupt("gzip header names an unknown compression method"));
    }
    let flg = fixed[3];
    if flg & 0xE0 != 0 {
        return Err(Error::Corrupt("gzip header has reserved flags set"));
    }
    let mut p = 10;
    if flg & FEXTRA != 0 {
        let x = d.get(p..p + 2).ok_or(eof.clone())?;
        let xlen = u16::from_le_bytes([x[0], x[1]]) as usize;
        p += 2 + xlen;
        if p > d.len() {
            return Err(eof);
        }
    }
    for flag in [FNAME, FCOMMENT] {
        if flg & flag != 0 {
            let z = d.get(p..).unwrap_or(&[]).iter().position(|&b| b == 0).ok_or(eof.clone())?;
            p += z + 1;
        }
    }
    if flg & FHCRC != 0 {
        let c = d.get(p..p + 2).ok_or(eof.clone())?;
        let want = u16::from_le_bytes([c[0], c[1]]);
        let got = !crc32_update(!0, d.get(..p).unwrap_or(&[])) as u16;
        if want != got {
            return Err(Error::Checksum);
        }
        p += 2;
    }
    Ok(p)
}

pub(crate) fn gzip_decompress(data: &[u8], opts: InflateOptions) -> Result<Vec<u8>, Error> {
    let mut out: Vec<u8> = Vec::new();
    let mut p = 0;
    let mut first = true;
    loop {
        let rest = data.get(p..).unwrap_or(&[]);
        let hlen = match gzip_header(rest) {
            Ok(h) => h,
            Err(e) => {
                if opts.lenient && !first {
                    return Ok(out);
                }
                return Err(e);
            }
        };
        first = false;
        let body = rest.get(hlen..).unwrap_or(&[]);
        let remaining = opts.max_output.map(|m| m.saturating_sub(out.len()));
        let raw = inflate_raw(
            body,
            InflateOptions {
                max_output: remaining,
                ..opts
            },
        )?;
        let crc = crc32_update(!0, &raw.out);
        let n = raw.out.len();
        if out.is_empty() {
            out = raw.out;
        } else {
            out.extend_from_slice(&raw.out);
        }
        let t = body.get(raw.used..raw.used + 8);
        let t = match (t, raw.complete) {
            (Some(t), true) => t,
            _ if opts.lenient => return Ok(out),
            _ => return Err(Error::UnexpectedEof),
        };
        if !opts.lenient {
            let want_crc = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
            let want_size = u32::from_le_bytes([t[4], t[5], t[6], t[7]]);
            if want_crc != !crc || want_size != n as u32 {
                return Err(Error::Checksum);
            }
        }
        p += hlen + raw.used + 8;
        let tail = data.get(p..).unwrap_or(&[]);
        if tail.iter().all(|&b| b == 0) {
            return Ok(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zlib_headers_valid() {
        for level in 0..=9 {
            let h = zlib_header(level);
            assert!(check_zlib_header(&h).is_ok());
        }
        assert_eq!(zlib_header(6), [0x78, 0x9C]);
        assert_eq!(zlib_header(9), [0x78, 0xDA]);
        assert_eq!(zlib_header(1), [0x78, 0x01]);
    }

    #[test]
    fn dictionary_rejected() {
        // 0x78 0xBB: FDICT set, check bits valid.
        let e = check_zlib_header(&[0x78, 0xBB]).unwrap_err();
        assert!(e.to_string().contains("dictionary"));
    }
}
