//! Writing objects as PDF syntax (ISO 32000-1, 7.3).

use crate::lexer::is_regular;
use crate::object::{Dict, ObjRef, Object};

/// Maps a reference while writing; `None` writes `null`.
pub type RefMap<'a> = dyn FnMut(ObjRef) -> Option<ObjRef> + 'a;

/// Writes a direct object. Streams write only their dictionary (the caller
/// writes the data). References go through `map`.
pub fn write_object(out: &mut Vec<u8>, o: &Object, map: &mut RefMap<'_>) {
    match o {
        Object::Null => out.extend_from_slice(b"null"),
        Object::Bool(true) => out.extend_from_slice(b"true"),
        Object::Bool(false) => out.extend_from_slice(b"false"),
        Object::Int(i) => out.extend_from_slice(i.to_string().as_bytes()),
        Object::Real(r) => write_real(out, *r),
        Object::String(s) => {
            if s.hex {
                write_hex_string(out, &s.bytes)
            } else {
                write_literal_string(out, &s.bytes)
            }
        }
        Object::Name(n) => write_name(out, &n.0),
        Object::Array(a) => {
            out.push(b'[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_object(out, item, map);
            }
            out.push(b']');
        }
        Object::Dict(d) => write_dict(out, d, map),
        Object::Stream(s) => write_dict(out, &s.dict, map),
        Object::Ref(r) => match map(*r) {
            Some(r) => {
                out.extend_from_slice(r.num.to_string().as_bytes());
                out.push(b' ');
                out.extend_from_slice(r.gen.to_string().as_bytes());
                out.extend_from_slice(b" R");
            }
            None => out.extend_from_slice(b"null"),
        },
    }
}

/// Writes a dictionary.
pub fn write_dict(out: &mut Vec<u8>, d: &Dict, map: &mut RefMap<'_>) {
    out.extend_from_slice(b"<<");
    for (k, v) in d.iter() {
        write_name(out, &k.0);
        out.push(b' ');
        write_object(out, v, map);
    }
    out.extend_from_slice(b">>");
}

/// Writes a real number without an exponent; whole numbers without a point.
pub fn write_real(out: &mut Vec<u8>, r: f64) {
    if !r.is_finite() {
        out.push(b'0');
        return;
    }
    if r.fract() == 0.0 && r.abs() < 1e15 {
        let i = r as i64;
        out.extend_from_slice(i.to_string().as_bytes());
        return;
    }
    // Shortest representation that reads back to the same value.
    let s = format!("{r}");
    let s = s.strip_prefix("-0.").map(|rest| format!("-.{rest}")).unwrap_or(s);
    let s = s.strip_prefix("0.").map(|rest| format!(".{rest}")).unwrap_or(s);
    out.extend_from_slice(s.as_bytes());
}

/// Writes a name with `#xx` escapes where needed.
pub fn write_name(out: &mut Vec<u8>, n: &[u8]) {
    out.push(b'/');
    for &c in n {
        if c == b'#' || !(0x21..=0x7E).contains(&c) || !is_regular(c) {
            out.push(b'#');
            out.extend_from_slice(format!("{c:02X}").as_bytes());
        } else {
            out.push(c);
        }
    }
}

/// Writes a literal string, escaping what must be escaped.
pub fn write_literal_string(out: &mut Vec<u8>, s: &[u8]) {
    out.push(b'(');
    for &c in s {
        match c {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(c);
            }
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(c),
        }
    }
    out.push(b')');
}

/// Writes a hex string.
pub fn write_hex_string(out: &mut Vec<u8>, s: &[u8]) {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    out.push(b'<');
    for &c in s {
        out.push(DIGITS[(c >> 4) as usize]);
        out.push(DIGITS[(c & 15) as usize]);
    }
    out.push(b'>');
}

/// Writes an object with references unchanged.
pub fn to_bytes(o: &Object) -> Vec<u8> {
    let mut v = Vec::new();
    write_object(&mut v, o, &mut Some);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::object::{Name, PdfString};
    use crate::parser::parse_object;

    fn round(o: &Object) -> Object {
        let b = to_bytes(o);
        parse_object(&mut Lexer::new(&b, 0), 64).unwrap()
    }

    #[test]
    fn numbers() {
        let mut v = Vec::new();
        write_real(&mut v, 0.5);
        v.push(b' ');
        write_real(&mut v, -0.25);
        v.push(b' ');
        write_real(&mut v, 3.0);
        v.push(b' ');
        write_real(&mut v, 1e-7);
        v.push(b' ');
        write_real(&mut v, f64::NAN);
        assert_eq!(String::from_utf8(v).unwrap(), ".5 -.25 3 .0000001 0");
    }

    #[test]
    fn round_trips() {
        let mut d = Dict::new();
        d.set("Type", Object::name("Pa ge#(x)"));
        d.set("S", Object::String(PdfString::literal(b"a(b)\\c\rd\n\xff".to_vec())));
        d.set("H", Object::String(PdfString::hex(vec![0, 1, 255])));
        d.set(
            "A",
            Object::Array(vec![
                Object::Real(0.123456789),
                Object::Int(-7),
                Object::Ref(ObjRef::new(3, 1)),
                Object::Null,
                Object::Bool(true),
            ]),
        );
        d.set(Name::new(b"\x00k"), Object::Real(-1234.5));
        let o = Object::Dict(d);
        assert_eq!(round(&o), o);
    }

    #[test]
    fn refs_can_be_dropped() {
        let o = Object::Array(vec![Object::Ref(ObjRef::new(1, 0)), Object::Ref(ObjRef::new(2, 0))]);
        let mut v = Vec::new();
        write_object(&mut v, &o, &mut |r| (r.num == 2).then_some(ObjRef::new(9, 0)));
        assert_eq!(v, b"[null 9 0 R]");
    }
}
