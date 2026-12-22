//! Objects from tokens (ISO 32000-1, 7.3 and 7.3.10).

use crate::error::{Error, Result};
use crate::lexer::{decode_hex, decode_literal, decode_name, find, is_white, Lexer, Tok};
use crate::object::{Bytes, Dict, Name, ObjRef, Object, PdfString, Stream};

/// Parses one direct object at the lexer's position.
///
/// Lenient: a missing `]` or `>>` ends the container at end of input or at a
/// keyword such as `endobj`, which is left for the caller.
pub fn parse_object(lx: &mut Lexer<'_>, max_depth: u32) -> Result<Object> {
    let tok = lx.next_tok();
    parse_from(lx, tok, 0, max_depth, true)
}

/// Parses an object whose first token was already read. `refs` turns on
/// `n g R` references (off in content streams).
pub(crate) fn parse_from(lx: &mut Lexer<'_>, tok: Tok<'_>, depth: u32, max_depth: u32, refs: bool) -> Result<Object> {
    if depth > max_depth {
        return Err(Error::TooDeep);
    }
    Ok(match tok {
        Tok::Int(i) => {
            if refs && i >= 0 && i <= u32::MAX as i64 {
                if let Some((gen, end)) = lx.looks_like_ref_tail() {
                    lx.pos = end;
                    return Ok(Object::Ref(ObjRef::new(i as u32, gen)));
                }
            }
            Object::Int(i)
        }
        Tok::Real(r) => Object::Real(r),
        Tok::Lit(raw) => Object::String(PdfString::literal(decode_literal(raw))),
        Tok::Hex(raw) => Object::String(PdfString::hex(decode_hex(raw))),
        Tok::Name(raw) => Object::Name(Name(decode_name(raw))),
        Tok::ArrOpen => {
            let mut items = Vec::new();
            loop {
                let save = lx.pos;
                let t = lx.next_tok();
                match t {
                    Tok::ArrClose | Tok::Eof => break,
                    Tok::DictClose => {
                        lx.pos = save;
                        break;
                    }
                    Tok::Word(w) if is_structural(w) => {
                        lx.pos = save;
                        break;
                    }
                    Tok::Word(w) if !is_value_word(w) => continue,
                    other => items.push(parse_from(lx, other, depth + 1, max_depth, refs)?),
                }
            }
            Object::Array(items)
        }
        Tok::DictOpen => Object::Dict(parse_dict_body(lx, depth, max_depth, refs)?),
        Tok::Word(b"true") => Object::Bool(true),
        Tok::Word(b"false") => Object::Bool(false),
        Tok::Word(b"null") => Object::Null,
        Tok::Eof => {
            return Err(Error::Syntax {
                offset: lx.pos,
                message: "unexpected end of data",
            })
        }
        Tok::Word(_) | Tok::ArrClose | Tok::DictClose | Tok::BraceOpen | Tok::BraceClose => {
            return Err(Error::Syntax {
                offset: lx.pos,
                message: "expected an object",
            })
        }
    })
}

fn parse_dict_body(lx: &mut Lexer<'_>, depth: u32, max_depth: u32, refs: bool) -> Result<Dict> {
    let mut d = Dict::new();
    let mut seen_dupe_check = 0usize;
    loop {
        let save = lx.pos;
        let t = lx.next_tok();
        match t {
            Tok::DictClose | Tok::Eof => break,
            Tok::Name(raw) => {
                let key = Name(decode_name(raw));
                let vsave = lx.pos;
                let vt = lx.next_tok();
                let value = match vt {
                    Tok::DictClose => {
                        lx.pos = vsave;
                        continue;
                    }
                    Tok::Word(w) if is_structural(w) => {
                        lx.pos = vsave;
                        break;
                    }
                    Tok::Word(w) if !is_value_word(w) => continue,
                    Tok::Eof => break,
                    other => parse_from(lx, other, depth + 1, max_depth, refs)?,
                };
                // Duplicate keys: the last one wins. Checking is linear, so
                // only check while the dictionary is small; large ones (name
                // trees, font widths) are rebuilt once at the end.
                if d.len() < 64 {
                    d.set(key, value);
                } else {
                    seen_dupe_check += 1;
                    d.push_unchecked(key, value);
                }
            }
            Tok::Word(w) if is_structural(w) => {
                lx.pos = save;
                break;
            }
            Tok::ArrClose => {}
            _ => {
                // Not a key: skip one value-shaped token.
            }
        }
    }
    if seen_dupe_check > 0 {
        d = dedupe_dict(d);
    }
    Ok(d)
}

fn dedupe_dict(d: Dict) -> Dict {
    use std::collections::HashMap;
    let pairs: Vec<(Name, Object)> = d.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut last: HashMap<&[u8], usize> = HashMap::new();
    for (i, (k, _)) in pairs.iter().enumerate() {
        last.insert(k.as_bytes(), i);
    }
    let keep: Vec<bool> = pairs
        .iter()
        .enumerate()
        .map(|(i, (k, _))| last.get(k.as_bytes()) == Some(&i))
        .collect();
    let mut out = Dict::new();
    for ((k, v), keep) in pairs.into_iter().zip(keep) {
        if keep {
            out.push_unchecked(k, v);
        }
    }
    out
}

fn is_structural(w: &[u8]) -> bool {
    matches!(
        w,
        b"endobj" | b"stream" | b"endstream" | b"obj" | b"xref" | b"trailer" | b"startxref"
    )
}

fn is_value_word(w: &[u8]) -> bool {
    matches!(w, b"true" | b"false" | b"null")
}

/// How the parser learns the value of an indirect `/Length`.
pub type LengthResolver<'r> = &'r dyn Fn(ObjRef) -> Option<i64>;

/// An indirect object read from the file.
pub struct Indirect {
    /// The `n g` from the header.
    pub id: ObjRef,
    /// The object.
    pub obj: Object,
    /// Offset just after the object (after `endobj` when present).
    pub end: usize,
}

/// Reads `n g obj ... endobj` at `offset` in `data` (whose buffer is `buf`,
/// so stream data can share it). Streams whose `/Length` is wrong are cut at
/// `endstream`.
pub fn parse_indirect(buf: &Bytes, offset: usize, max_depth: u32, length: LengthResolver<'_>) -> Result<Indirect> {
    let data: &[u8] = buf;
    if offset >= data.len() {
        return Err(Error::Syntax {
            offset,
            message: "object offset is past the end of the file",
        });
    }
    let mut lx = Lexer::new(data, offset);
    let num = match lx.next_tok() {
        Tok::Int(n) if (0..=u32::MAX as i64).contains(&n) => n as u32,
        _ => {
            return Err(Error::Syntax {
                offset,
                message: "expected an object number",
            })
        }
    };
    let gen = match lx.next_tok() {
        Tok::Int(g) if (0..=u16::MAX as i64).contains(&g) => g as u16,
        _ => {
            return Err(Error::Syntax {
                offset,
                message: "expected a generation number",
            })
        }
    };
    match lx.next_tok() {
        Tok::Word(b"obj") => {}
        _ => {
            return Err(Error::Syntax {
                offset,
                message: "expected the keyword obj",
            })
        }
    }
    let id = ObjRef::new(num, gen);
    let save = lx.pos;
    let obj = match lx.next_tok() {
        // "1 0 obj endobj": an empty object is null.
        Tok::Word(b"endobj") => {
            return Ok(Indirect {
                id,
                obj: Object::Null,
                end: lx.pos,
            });
        }
        t => {
            lx.pos = save;
            let _ = t;
            parse_object(&mut lx, max_depth)?
        }
    };
    let save = lx.pos;
    match lx.next_tok() {
        Tok::Word(b"stream") => {
            let Object::Dict(dict) = obj else {
                return Err(Error::Syntax {
                    offset,
                    message: "stream data without a dictionary",
                });
            };
            let (data_start, data_end, after) = stream_extent(data, lx.pos, &dict, length);
            let stream = Stream {
                dict,
                data: buf.slice(data_start..data_end),
            };
            let mut lx2 = Lexer::new(data, after);
            let s2 = lx2.pos;
            let end = match lx2.next_tok() {
                Tok::Word(b"endobj") => lx2.pos,
                _ => s2,
            };
            Ok(Indirect {
                id,
                obj: Object::Stream(stream),
                end,
            })
        }
        Tok::Word(b"endobj") => Ok(Indirect { id, obj, end: lx.pos }),
        _ => Ok(Indirect { id, obj, end: save }),
    }
}

/// Finds where stream data starts and ends. Returns (start, end, position
/// after `endstream`).
fn stream_extent(data: &[u8], after_kw: usize, dict: &Dict, length: LengthResolver<'_>) -> (usize, usize, usize) {
    // Data starts after CRLF or LF; tolerate a lone CR and stray spaces.
    let mut start = after_kw;
    while data.get(start) == Some(&b' ') || data.get(start) == Some(&b'\t') {
        start += 1;
    }
    if data.get(start) == Some(&b'\r') {
        start += 1;
        if data.get(start) == Some(&b'\n') {
            start += 1;
        }
    } else if data.get(start) == Some(&b'\n') {
        start += 1;
    }
    let start = start.min(data.len());
    let declared = match dict.get(b"Length") {
        Some(Object::Ref(r)) => length(*r),
        Some(o) => o.as_int(),
        None => None,
    };
    if let Some(len) = declared {
        if len >= 0 {
            if let Some(end) = start.checked_add(len as usize) {
                if end <= data.len() {
                    let mut k = end;
                    while k < data.len() && is_white(data[k]) {
                        k += 1;
                    }
                    if data.get(k..k + 9) == Some(b"endstream") {
                        return (start, end, k + 9);
                    }
                }
            }
        }
    }
    // /Length missing or wrong: cut at "endstream" (or "endobj").
    let (mut end, after) = match find(data, b"endstream", start) {
        Some(p) => (p, p + 9),
        None => match find(data, b"endobj", start) {
            Some(p) => (p, p),
            None => (data.len(), data.len()),
        },
    };
    // The EOL before "endstream" is not part of the data.
    if end > start && data.get(end - 1) == Some(&b'\n') {
        end -= 1;
        if end > start && data.get(end - 1) == Some(&b'\r') {
            end -= 1;
        }
    } else if end > start && data.get(end - 1) == Some(&b'\r') {
        end -= 1;
    }
    (start, end, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(s: &str) -> Object {
        parse_object(&mut Lexer::new(s.as_bytes(), 0), 64).unwrap()
    }

    #[test]
    fn basic_objects() {
        assert_eq!(obj("12 0 R"), Object::Ref(ObjRef::new(12, 0)));
        assert_eq!(
            obj("[1 2 R 3]"),
            Object::Array(vec![Object::Ref(ObjRef::new(1, 2)), Object::Int(3)])
        );
        assert_eq!(obj("[1 2 3]"), Object::Array(vec![Object::Int(1), Object::Int(2), Object::Int(3)]));
        assert_eq!(obj("[1 2 RG]").as_array().map(|a| a.len()), Some(2));
        let d = obj("<< /A 1 /B [true false null] /C << /D (x) >> /A 2 >>");
        let d = d.as_dict().unwrap();
        assert_eq!(d.get_int(b"A"), Some(2));
        assert_eq!(d.len(), 3);
    }

    #[test]
    fn lenient_containers() {
        // Missing ">>" before endobj.
        let mut lx = Lexer::new(b"<< /A 1 endobj", 0);
        let d = parse_object(&mut lx, 64).unwrap();
        assert_eq!(d.as_dict().unwrap().get_int(b"A"), Some(1));
        assert_eq!(lx.next_tok(), Tok::Word(b"endobj"));
        // Key without value.
        let d = obj("<< /A /B 2 /C >>");
        assert_eq!(d.as_dict().unwrap().get_name(b"A"), Some(&b"B"[..]));
        // Unterminated array.
        assert_eq!(obj("[1 2").as_array().unwrap().len(), 2);
    }

    #[test]
    fn depth_limit() {
        let deep = "[".repeat(100);
        assert_eq!(parse_object(&mut Lexer::new(deep.as_bytes(), 0), 50), Err(Error::TooDeep));
        let deep = "<</A ".repeat(100);
        assert_eq!(parse_object(&mut Lexer::new(deep.as_bytes(), 0), 50), Err(Error::TooDeep));
    }

    #[test]
    fn stream_with_wrong_length() {
        let buf = Bytes::from_vec(b"5 0 obj << /Length 999 >> stream\r\nhello\r\nendstream endobj".to_vec());
        let ind = parse_indirect(&buf, 0, 64, &|_| None).unwrap();
        assert_eq!(ind.id, ObjRef::new(5, 0));
        assert_eq!(&*ind.obj.as_stream().unwrap().data, b"hello");
        let buf = Bytes::from_vec(b"5 0 obj << /Length 3 0 R >> stream\nhel\nendstream endobj".to_vec());
        let ind = parse_indirect(&buf, 0, 64, &|_| Some(3)).unwrap();
        assert_eq!(&*ind.obj.as_stream().unwrap().data, b"hel");
        let buf = Bytes::from_vec(b"5 0 obj << /Length -4 >> stream\nabc".to_vec());
        let ind = parse_indirect(&buf, 0, 64, &|_| None).unwrap();
        assert_eq!(&*ind.obj.as_stream().unwrap().data, b"abc");
    }

    #[test]
    fn bad_headers() {
        let buf = Bytes::from_vec(b"x 0 obj 1 endobj".to_vec());
        assert!(parse_indirect(&buf, 0, 64, &|_| None).is_err());
        assert!(parse_indirect(&buf, 100, 64, &|_| None).is_err());
        let buf = Bytes::from_vec(b"1 0 obj endobj".to_vec());
        assert_eq!(parse_indirect(&buf, 0, 64, &|_| None).unwrap().obj, Object::Null);
    }
}
