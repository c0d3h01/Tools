//! Stream filters (ISO 32000-1, 7.4).
//!
//! Decoding stops before image codecs (DCT, JPX, CCITT fax, JBIG2): their
//! data is returned still encoded, with the filters that remain, so images
//! keep their compressed bytes.

pub mod ascii;
pub mod lzw;
pub mod predictor;

use crate::error::{Error, Result};
use crate::object::{Dict, Name, Object};
use predictor::Predictor;

/// A stream filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    /// FlateDecode (`Fl`).
    Flate,
    /// LZWDecode (`LZW`).
    Lzw,
    /// ASCIIHexDecode (`AHx`).
    AsciiHex,
    /// ASCII85Decode (`A85`).
    Ascii85,
    /// RunLengthDecode (`RL`).
    RunLength,
    /// DCTDecode (`DCT`), JPEG.
    Dct,
    /// JPXDecode, JPEG 2000.
    Jpx,
    /// CCITTFaxDecode (`CCF`).
    CcittFax,
    /// JBIG2Decode.
    Jbig2,
    /// Crypt (encryption filter).
    Crypt,
    /// Any other name.
    Unknown(Vec<u8>),
}

impl Filter {
    /// The filter for a `/Filter` name, abbreviations included.
    pub fn from_name(n: &[u8]) -> Filter {
        match n {
            b"FlateDecode" | b"Fl" => Filter::Flate,
            b"LZWDecode" | b"LZW" => Filter::Lzw,
            b"ASCIIHexDecode" | b"AHx" => Filter::AsciiHex,
            b"ASCII85Decode" | b"A85" => Filter::Ascii85,
            b"RunLengthDecode" | b"RL" => Filter::RunLength,
            b"DCTDecode" | b"DCT" => Filter::Dct,
            b"JPXDecode" => Filter::Jpx,
            b"CCITTFaxDecode" | b"CCF" => Filter::CcittFax,
            b"JBIG2Decode" => Filter::Jbig2,
            b"Crypt" => Filter::Crypt,
            other => Filter::Unknown(other.to_vec()),
        }
    }

    /// The full filter name.
    pub fn name(&self) -> &[u8] {
        match self {
            Filter::Flate => b"FlateDecode",
            Filter::Lzw => b"LZWDecode",
            Filter::AsciiHex => b"ASCIIHexDecode",
            Filter::Ascii85 => b"ASCII85Decode",
            Filter::RunLength => b"RunLengthDecode",
            Filter::Dct => b"DCTDecode",
            Filter::Jpx => b"JPXDecode",
            Filter::CcittFax => b"CCITTFaxDecode",
            Filter::Jbig2 => b"JBIG2Decode",
            Filter::Crypt => b"Crypt",
            Filter::Unknown(n) => n,
        }
    }

    /// True for image codecs whose data is kept encoded.
    pub fn is_image_codec(&self) -> bool {
        matches!(self, Filter::Dct | Filter::Jpx | Filter::CcittFax | Filter::Jbig2)
    }

    /// True for lossless general-purpose filters (what a "generalized" decode
    /// level removes).
    pub fn is_generalized(&self) -> bool {
        matches!(
            self,
            Filter::Flate | Filter::Lzw | Filter::AsciiHex | Filter::Ascii85 | Filter::RunLength
        )
    }
}

/// One step of a filter chain: the filter and its (direct) parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterStep {
    /// The filter.
    pub filter: Filter,
    /// Its `/DecodeParms` dictionary, with references already resolved.
    pub params: Option<Dict>,
}

/// The result of decoding as far as possible.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    /// The bytes after every general filter ran.
    pub data: Vec<u8>,
    /// Filters still to apply (image codecs), in order.
    pub remaining: Vec<FilterStep>,
}

/// Decodes `data` through `steps`, stopping before the first image codec.
/// `max` limits the size of every intermediate result.
pub fn decode(data: &[u8], steps: &[FilterStep], max: usize) -> Result<Decoded> {
    let mut cur: Option<Vec<u8>> = None;
    for (i, step) in steps.iter().enumerate() {
        if step.filter.is_image_codec() {
            return Ok(Decoded {
                data: cur.unwrap_or_else(|| data.to_vec()),
                remaining: steps[i..].to_vec(),
            });
        }
        let input: &[u8] = cur.as_deref().unwrap_or(data);
        let out = decode_one(input, &step.filter, step.params.as_ref(), max)?;
        cur = Some(out);
    }
    Ok(Decoded {
        data: cur.unwrap_or_else(|| data.to_vec()),
        remaining: Vec::new(),
    })
}

fn param_int(params: Option<&Dict>, key: &[u8], default: i64) -> i64 {
    params.and_then(|p| p.get(key)).and_then(Object::as_int).unwrap_or(default)
}

/// The predictor described by `params`, if any.
pub fn predictor_of(params: Option<&Dict>) -> Result<Option<Predictor>> {
    let pred = param_int(params, b"Predictor", 1);
    if pred <= 1 {
        return Ok(None);
    }
    let get = |k: &[u8], d: i64| -> Result<usize> {
        let v = param_int(params, k, d);
        usize::try_from(v).map_err(|_| Error::Filter(format!("negative /{}", String::from_utf8_lossy(k))))
    };
    Ok(Some(Predictor {
        predictor: pred,
        colors: get(b"Colors", 1)?,
        bpc: get(b"BitsPerComponent", 8)?,
        columns: get(b"Columns", 1)?,
    }))
}

/// Decodes one filter.
pub fn decode_one(data: &[u8], filter: &Filter, params: Option<&Dict>, max: usize) -> Result<Vec<u8>> {
    let out = match filter {
        Filter::Flate => {
            let opts = tools_flate::InflateOptions {
                max_output: Some(max),
                lenient: true,
            };
            let mut out = tools_flate::zlib_decompress_with(data, opts)?;
            if out.is_empty() && !data.is_empty() {
                // Some writers omit the zlib header: try raw DEFLATE.
                if let Ok(raw) = tools_flate::inflate_with(data, opts) {
                    out = raw;
                }
            }
            apply_predictor(out, params, max)?
        }
        Filter::Lzw => {
            let early = param_int(params, b"EarlyChange", 1) != 0;
            let out = lzw::decode(data, early, max)?;
            apply_predictor(out, params, max)?
        }
        Filter::AsciiHex => ascii::hex_decode(data),
        Filter::Ascii85 => ascii::a85_decode(data, max)?,
        Filter::RunLength => ascii::rl_decode(data, max)?,
        Filter::Crypt => {
            // /Identity crypt filters leave data unchanged.
            let name = params.and_then(|p| p.get_name(b"Name"));
            if name.is_none() || name == Some(b"Identity") {
                data.to_vec()
            } else {
                return Err(Error::Encrypted);
            }
        }
        Filter::Dct | Filter::Jpx | Filter::CcittFax | Filter::Jbig2 => {
            return Err(Error::Unsupported(format!(
                "decoding {} images",
                String::from_utf8_lossy(filter.name())
            )))
        }
        Filter::Unknown(n) => return Err(Error::Filter(format!("unknown filter /{}", String::from_utf8_lossy(n)))),
    };
    if out.len() > max {
        return Err(Error::TooLarge("a decompressed stream"));
    }
    Ok(out)
}

fn apply_predictor(data: Vec<u8>, params: Option<&Dict>, max: usize) -> Result<Vec<u8>> {
    match predictor_of(params)? {
        None => Ok(data),
        Some(p) => {
            let out = predictor::undo(&data, &p)?;
            if out.len() > max {
                return Err(Error::TooLarge("a decompressed stream"));
            }
            Ok(out)
        }
    }
}

/// Flate-compresses `data` (zlib format).
pub fn flate_encode(data: &[u8], level: u8) -> Vec<u8> {
    tools_flate::zlib_compress(data, level)
}

/// Flate-compresses rows with the PNG Up predictor. Returns the data and the
/// `/DecodeParms` dictionary to store with it.
pub fn flate_encode_png_up(data: &[u8], colors: usize, bpc: usize, columns: usize, level: u8) -> Result<(Vec<u8>, Dict)> {
    let p = Predictor {
        predictor: 12,
        colors,
        bpc,
        columns,
    };
    let row = p.row_bytes()?;
    let predicted = predictor::png_up(data, row);
    let mut parms = Dict::new();
    parms.set("Predictor", 12);
    if colors != 1 {
        parms.set("Colors", colors);
    }
    if bpc != 8 {
        parms.set("BitsPerComponent", bpc);
    }
    parms.set("Columns", columns);
    Ok((tools_flate::zlib_compress(&predicted, level), parms))
}

/// Builds the `/Filter` and `/DecodeParms` values for a list of steps.
pub fn filter_entries(steps: &[FilterStep]) -> (Option<Object>, Option<Object>) {
    match steps {
        [] => (None, None),
        [one] => (
            Some(Object::Name(Name::new(one.filter.name()))),
            one.params.clone().map(Object::Dict),
        ),
        many => {
            let f = many.iter().map(|s| Object::Name(Name::new(s.filter.name()))).collect();
            let any = many.iter().any(|s| s.params.is_some());
            let p = any.then(|| {
                Object::Array(
                    many.iter()
                        .map(|s| s.params.clone().map(Object::Dict).unwrap_or(Object::Null))
                        .collect(),
                )
            });
            (Some(Object::Array(f)), p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(Filter::from_name(b"Fl"), Filter::Flate);
        assert_eq!(Filter::from_name(b"A85"), Filter::Ascii85);
        assert!(Filter::from_name(b"DCT").is_image_codec());
        assert_eq!(Filter::from_name(b"Foo").name(), b"Foo");
    }

    #[test]
    fn chain_stops_at_image_codec() {
        let data = ascii::hex_encode(b"\xff\xd8jpegdata");
        let steps = vec![
            FilterStep {
                filter: Filter::AsciiHex,
                params: None,
            },
            FilterStep {
                filter: Filter::Dct,
                params: None,
            },
        ];
        let d = decode(&data, &steps, 1 << 20).unwrap();
        assert_eq!(d.data, b"\xff\xd8jpegdata");
        assert_eq!(d.remaining.len(), 1);
    }

    #[test]
    fn chain_of_ascii_filters() {
        let plain = b"q 1 0 0 1 0 0 cm Q".to_vec();
        let a = ascii::a85_encode(&ascii::hex_encode(&plain));
        let steps = vec![
            FilterStep {
                filter: Filter::Ascii85,
                params: None,
            },
            FilterStep {
                filter: Filter::AsciiHex,
                params: None,
            },
        ];
        assert_eq!(decode(&a, &steps, 1 << 20).unwrap().data, plain);
        assert!(decode(
            &a,
            &[FilterStep {
                filter: Filter::Unknown(b"X".to_vec()),
                params: None
            }],
            100
        )
        .is_err());
    }

    #[test]
    fn lzw_with_predictor() {
        let rows: Vec<u8> = (0..60).map(|i| (i * 3) as u8).collect();
        let pred = predictor::png_up(&rows, 6);
        let enc = lzw::encode(&pred);
        let mut parms = Dict::new();
        parms.set("Predictor", 12);
        parms.set("Columns", 6);
        let out = decode_one(&enc, &Filter::Lzw, Some(&parms), 1 << 20).unwrap();
        assert_eq!(out, rows);
    }

    #[test]
    fn filter_entries_shapes() {
        let (f, p) = filter_entries(&[FilterStep {
            filter: Filter::Flate,
            params: None,
        }]);
        assert_eq!(f, Some(Object::name("FlateDecode")));
        assert_eq!(p, None);
        let mut d = Dict::new();
        d.set("Columns", 3);
        let (f, p) = filter_entries(&[
            FilterStep {
                filter: Filter::Ascii85,
                params: None,
            },
            FilterStep {
                filter: Filter::Flate,
                params: Some(d),
            },
        ]);
        assert!(matches!(f, Some(Object::Array(ref a)) if a.len() == 2));
        assert!(matches!(p, Some(Object::Array(ref a)) if a[0].is_null()));
    }
}
