//! Content streams (ISO 32000-1, 7.8.2 and 8.9.7): tokenizing into
//! operations, inline images, and writing operations back.

use crate::error::Result;
use crate::geometry::{Matrix, Rect};
use crate::lexer::{decode_name, is_regular, is_white, Lexer, Tok};
use crate::object::{Dict, Name, Object, PdfString};
use crate::parser::parse_from;
use crate::serialize::{write_dict, write_object, write_real};

/// One operator with its operands.
///
/// An inline image is one operation with operator `BI` and two operands: the
/// image dictionary and a string holding the image data.
#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    /// The operator, e.g. `cm`, `Do`, `Tj`.
    pub operator: Vec<u8>,
    /// The operands, in order.
    pub operands: Vec<Object>,
}

impl Operation {
    /// An operation.
    pub fn new(operator: &str, operands: Vec<Object>) -> Self {
        Operation {
            operator: operator.as_bytes().to_vec(),
            operands,
        }
    }
}

const MAX_DEPTH: u32 = 64;
const MAX_OPERANDS: usize = 4096;

/// Splits content into operations. Lenient: junk tokens are skipped and an
/// operator-less tail is dropped; only nesting deeper than 64 fails.
pub fn parse(data: &[u8]) -> Result<Vec<Operation>> {
    let mut lx = Lexer::new(data, 0);
    let mut ops = Vec::new();
    let mut operands: Vec<Object> = Vec::new();
    loop {
        let tok = lx.next_tok();
        match tok {
            Tok::Eof => break,
            Tok::Word(b"true") => operands.push(Object::Bool(true)),
            Tok::Word(b"false") => operands.push(Object::Bool(false)),
            Tok::Word(b"null") => operands.push(Object::Null),
            Tok::Word(b"BI") => {
                let (dict, img) = inline_image(&mut lx)?;
                ops.push(Operation {
                    operator: b"BI".to_vec(),
                    operands: vec![Object::Dict(dict), Object::String(PdfString::literal(img))],
                });
                operands.clear();
            }
            Tok::Word(w) => {
                if w.len() == 1 && !is_regular(w[0]) {
                    continue;
                }
                ops.push(Operation {
                    operator: w.to_vec(),
                    operands: std::mem::take(&mut operands),
                });
            }
            Tok::ArrClose | Tok::DictClose | Tok::BraceOpen | Tok::BraceClose => {}
            other => {
                let o = parse_from(&mut lx, other, 0, MAX_DEPTH, false)?;
                if operands.len() < MAX_OPERANDS {
                    operands.push(o);
                }
            }
        }
    }
    Ok(ops)
}

/// Reads an inline image after `BI`: the dictionary, then the data after `ID`.
fn inline_image(lx: &mut Lexer<'_>) -> Result<(Dict, Vec<u8>)> {
    let mut dict = Dict::new();
    loop {
        let t = lx.next_tok();
        match t {
            Tok::Eof => return Ok((dict, Vec::new())),
            Tok::Word(b"ID") => break,
            Tok::Name(k) => {
                let vt = lx.next_tok();
                if vt == Tok::Word(b"ID") {
                    break;
                }
                let v = match vt {
                    Tok::Word(b"true") => Object::Bool(true),
                    Tok::Word(b"false") => Object::Bool(false),
                    Tok::Word(_) | Tok::Eof => Object::Null,
                    other => parse_from(lx, other, 0, MAX_DEPTH, false)?,
                };
                dict.set(Name(decode_name(k)), v);
            }
            _ => {}
        }
    }
    let data = lx.data;
    // One white-space byte separates ID from the data.
    let start = if data.get(lx.pos).is_some_and(|&c| is_white(c)) {
        lx.pos + 1
    } else {
        lx.pos
    };
    let (end, after) = inline_end(data, start, &dict);
    lx.pos = after;
    Ok((dict, data.get(start..end).unwrap_or(&[]).to_vec()))
}

fn dict_get<'a>(d: &'a Dict, long: &[u8], short: &[u8]) -> Option<&'a Object> {
    d.get(long).or_else(|| d.get(short))
}

/// Exact byte length of unfiltered inline image data, when it can be known.
fn exact_len(d: &Dict) -> Option<usize> {
    if dict_get(d, b"Filter", b"F").is_some_and(|f| !f.is_null() && f.as_array().is_none_or(|a| !a.is_empty())) {
        return None;
    }
    let w = usize::try_from(dict_get(d, b"Width", b"W")?.as_int()?).ok()?;
    let h = usize::try_from(dict_get(d, b"Height", b"H")?.as_int()?).ok()?;
    let mask = dict_get(d, b"ImageMask", b"IM").and_then(Object::as_bool).unwrap_or(false);
    let bpc = if mask {
        1
    } else {
        usize::try_from(dict_get(d, b"BitsPerComponent", b"BPC")?.as_int()?).ok()?
    };
    let comps = if mask {
        1
    } else {
        match dict_get(d, b"ColorSpace", b"CS")? {
            Object::Name(n) => match n.as_bytes() {
                b"DeviceGray" | b"G" | b"CalGray" => 1,
                b"DeviceRGB" | b"RGB" | b"CalRGB" => 3,
                b"DeviceCMYK" | b"CMYK" => 4,
                _ => return None,
            },
            Object::Array(a) => match a.first().and_then(Object::as_name) {
                Some(b"Indexed") | Some(b"I") => 1,
                _ => return None,
            },
            _ => return None,
        }
    };
    let row = w.checked_mul(comps)?.checked_mul(bpc)?.div_ceil(8);
    row.checked_mul(h)
}

/// Is there an `EI` operator at `p` (followed by a delimiter or white space)?
fn ei_at(data: &[u8], p: usize) -> bool {
    data.get(p..p + 2) == Some(b"EI") && data.get(p + 2).is_none_or(|&c| !is_regular(c))
}

/// Finds the end of inline image data. Returns (data end, position after EI).
fn inline_end(data: &[u8], start: usize, d: &Dict) -> (usize, usize) {
    let declared = exact_len(d).or_else(|| {
        dict_get(d, b"Length", b"L")
            .and_then(Object::as_int)
            .and_then(|v| usize::try_from(v).ok())
    });
    if let Some(len) = declared {
        if let Some(end) = start.checked_add(len).filter(|&e| e <= data.len()) {
            let mut k = end;
            while k < data.len() && is_white(data[k]) {
                k += 1;
            }
            if ei_at(data, k) {
                return (end, k + 2);
            }
        }
    }
    // Search: "EI" after white space, followed by something that reads as
    // more content (ASCII only) or by the end of the data.
    let mut p = start;
    while p + 1 < data.len() {
        if data[p] == b'E' && p > start && is_white(data[p - 1]) && ei_at(data, p) {
            let tail = &data[p + 2..data.len().min(p + 2 + 48)];
            let plausible = tail
                .iter()
                .all(|&c| c == b'\n' || c == b'\r' || c == b'\t' || (0x20..0x7F).contains(&c));
            if plausible {
                return (p - 1, p + 2);
            }
        }
        p += 1;
    }
    (data.len(), data.len())
}

/// Writes operations back as content, one per line.
pub fn serialize(ops: &[Operation]) -> Vec<u8> {
    let mut out = Vec::new();
    for op in ops {
        if op.operator == b"BI" {
            out.extend_from_slice(b"BI");
            if let Some(Object::Dict(d)) = op.operands.first() {
                for (k, v) in d.iter() {
                    out.push(b' ');
                    crate::serialize::write_name(&mut out, &k.0);
                    out.push(b' ');
                    write_object(&mut out, v, &mut Some);
                }
            }
            out.extend_from_slice(b" ID ");
            if let Some(Object::String(s)) = op.operands.get(1) {
                out.extend_from_slice(&s.bytes);
            }
            out.extend_from_slice(b"\nEI\n");
            continue;
        }
        for o in &op.operands {
            match o {
                Object::Dict(d) => write_dict(&mut out, d, &mut Some),
                other => write_object(&mut out, other, &mut Some),
            }
            out.push(b' ');
        }
        out.extend_from_slice(&op.operator);
        out.push(b'\n');
    }
    out
}

fn push_matrix(out: &mut Vec<u8>, m: &Matrix) {
    for v in m.0 {
        write_real(out, v);
        out.push(b' ');
    }
    out.extend_from_slice(b"cm\n");
}

/// `q <matrix> cm /Name Do Q`: draws an XObject with a transformation.
pub fn xobject_op(name: &Name, m: &Matrix) -> Vec<u8> {
    let mut out = b"q\n".to_vec();
    push_matrix(&mut out, m);
    crate::serialize::write_name(&mut out, &name.0);
    out.extend_from_slice(b" Do\nQ\n");
    out
}

/// Draws an image XObject filling `rect`.
pub fn image_op(name: &Name, rect: Rect) -> Vec<u8> {
    xobject_op(name, &Matrix([rect.width(), 0.0, 0.0, rect.height(), rect.llx, rect.lly]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations() {
        let ops = parse(b"q 1 0 0 1 10 20 cm /Im1 Do Q BT /F1 12 Tf (Hi) Tj [(a) -20 (b)] TJ ET").unwrap();
        let names: Vec<&[u8]> = ops.iter().map(|o| o.operator.as_slice()).collect();
        assert_eq!(names, vec![&b"q"[..], b"cm", b"Do", b"Q", b"BT", b"Tf", b"Tj", b"TJ", b"ET"]);
        assert_eq!(ops[1].operands.len(), 6);
        assert_eq!(ops[2].operands, vec![Object::name("Im1")]);
        // No references in content: "0 0 R" is not a reference... nor "1 0 0 RG".
        let ops = parse(b"1 0 0 RG").unwrap();
        assert_eq!(ops[0].operands.len(), 3);
    }

    #[test]
    fn round_trip() {
        let src = b"q 0.5 0 0 .5 -3.25 4 cm /GS1 gs << /MCID 3 >> BDC EMC Q";
        let ops = parse(src).unwrap();
        assert_eq!(parse(&serialize(&ops)).unwrap(), ops);
    }

    #[test]
    fn inline_images() {
        // Exact length from the dictionary, data containing "EI".
        let src = b"BI /W 2 /H 2 /BPC 8 /CS /G ID \x00EI\xff EI Q";
        let ops = parse(src).unwrap();
        assert_eq!(ops[0].operator, b"BI");
        assert_eq!(ops[0].operands[1].as_str_bytes().unwrap(), b"\x00EI\xff");
        assert_eq!(ops[1].operator, b"Q");
        // Filtered data: search for EI followed by plausible content.
        let src = b"BI /W 4 /H 4 /F /AHx ID 0011 EI2233 EI Q\n";
        let ops = parse(src).unwrap();
        assert_eq!(ops[0].operands[1].as_str_bytes().unwrap(), b"0011 EI2233");
        assert_eq!(ops[1].operator, b"Q");
        let again = parse(&serialize(&ops)).unwrap();
        assert_eq!(again, ops);
        // Binary right after EI means it was not the end.
        let src = b"BI /F /Fl ID xx EI \x01\x02 EI Q";
        let ops = parse(src).unwrap();
        assert_eq!(ops[0].operands[1].as_str_bytes().unwrap(), b"xx EI \x01\x02");
        // Unterminated.
        let ops = parse(b"BI /W 1 ID abc").unwrap();
        assert_eq!(ops.len(), 1);
    }

    #[test]
    fn helpers() {
        let b = image_op(&Name::from("Im1"), Rect::from_xywh(10.0, 20.0, 100.0, 50.0));
        assert_eq!(b, b"q\n100 0 0 50 10 20 cm\n/Im1 Do\nQ\n");
    }
}
