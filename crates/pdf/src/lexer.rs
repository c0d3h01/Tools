//! Zero-copy tokenizer for PDF syntax (ISO 32000-1, 7.2 and 7.3).
//!
//! Tokens borrow the input. String and name escapes are decoded by separate
//! functions, only when an object is built.

/// True for PDF white-space characters.
#[inline]
pub fn is_white(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}

/// True for PDF delimiter characters.
#[inline]
pub fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// True for characters that are neither white space nor delimiters.
#[inline]
pub fn is_regular(c: u8) -> bool {
    !is_white(c) && !is_delim(c)
}

/// One token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tok<'a> {
    /// An integer.
    Int(i64),
    /// A real number.
    Real(f64),
    /// The raw bytes between the parentheses of a literal string.
    Lit(&'a [u8]),
    /// The raw bytes between the angle brackets of a hex string.
    Hex(&'a [u8]),
    /// The raw bytes of a name after the slash (escapes not decoded).
    Name(&'a [u8]),
    /// `[`
    ArrOpen,
    /// `]`
    ArrClose,
    /// `<<`
    DictOpen,
    /// `>>`
    DictClose,
    /// `{`
    BraceOpen,
    /// `}`
    BraceClose,
    /// A keyword or operator (`true`, `obj`, `R`, `Tf`...), or a stray delimiter.
    Word(&'a [u8]),
    /// End of input.
    Eof,
}

/// A cursor over PDF bytes.
#[derive(Debug, Clone)]
pub struct Lexer<'a> {
    /// The whole input.
    pub data: &'a [u8],
    /// Current position.
    pub pos: usize,
}

impl<'a> Lexer<'a> {
    /// A lexer at `pos`.
    pub fn new(data: &'a [u8], pos: usize) -> Self {
        Lexer {
            data,
            pos: pos.min(data.len()),
        }
    }

    /// The byte at the cursor.
    #[inline]
    pub fn peek_byte(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    /// Skips white space and comments.
    pub fn skip_ws(&mut self) {
        while let Some(c) = self.peek_byte() {
            if is_white(c) {
                self.pos += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek_byte() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    /// Reads the next token.
    pub fn next_tok(&mut self) -> Tok<'a> {
        self.skip_ws();
        let data = self.data;
        let Some(c) = self.peek_byte() else {
            return Tok::Eof;
        };
        let start = self.pos;
        match c {
            b'[' => {
                self.pos += 1;
                Tok::ArrOpen
            }
            b']' => {
                self.pos += 1;
                Tok::ArrClose
            }
            b'{' => {
                self.pos += 1;
                Tok::BraceOpen
            }
            b'}' => {
                self.pos += 1;
                Tok::BraceClose
            }
            b'<' => {
                if data.get(start + 1) == Some(&b'<') {
                    self.pos += 2;
                    Tok::DictOpen
                } else {
                    let body = start + 1;
                    let end = data[body..].iter().position(|&b| b == b'>').map(|p| body + p);
                    match end {
                        Some(e) => {
                            self.pos = e + 1;
                            Tok::Hex(&data[body..e])
                        }
                        None => {
                            self.pos = data.len();
                            Tok::Hex(&data[body..])
                        }
                    }
                }
            }
            b'>' => {
                if data.get(start + 1) == Some(&b'>') {
                    self.pos += 2;
                    Tok::DictClose
                } else {
                    self.pos += 1;
                    Tok::Word(&data[start..start + 1])
                }
            }
            b'(' => {
                let body = start + 1;
                let mut depth = 1usize;
                let mut i = body;
                while i < data.len() {
                    match data[i] {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                let end = i.min(data.len());
                self.pos = (end + 1).min(data.len());
                Tok::Lit(&data[body..end])
            }
            b')' => {
                self.pos += 1;
                Tok::Word(&data[start..start + 1])
            }
            b'/' => {
                let body = start + 1;
                let mut i = body;
                while i < data.len() && is_regular(data[i]) {
                    i += 1;
                }
                self.pos = i;
                Tok::Name(&data[body..i])
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => {
                let mut i = start;
                while i < data.len() && matches!(data[i], b'0'..=b'9' | b'+' | b'-' | b'.') {
                    i += 1;
                }
                // "12abc" style garbage: let the letters become their own word.
                self.pos = i;
                parse_number(&data[start..i])
            }
            _ => {
                let mut i = start;
                while i < data.len() && is_regular(data[i]) {
                    i += 1;
                }
                if i == start {
                    i += 1;
                }
                self.pos = i;
                Tok::Word(&data[start..i])
            }
        }
    }

    /// Peeks the next token without moving.
    pub fn peek_tok(&self) -> Tok<'a> {
        self.clone().next_tok()
    }

    /// True if the bytes at `pos` (after white space) are `n R` with a
    /// regular-character boundary after `R`; used to tell `1 0 R` from numbers.
    pub fn looks_like_ref_tail(&self) -> Option<(u16, usize)> {
        let d = self.data;
        let mut i = self.pos;
        while i < d.len() && is_white(d[i]) {
            i += 1;
        }
        let gstart = i;
        while i < d.len() && d[i].is_ascii_digit() {
            i += 1;
        }
        if i == gstart || i - gstart > 5 {
            return None;
        }
        let gen: u32 = std::str::from_utf8(&d[gstart..i]).ok()?.parse().ok()?;
        let gen = u16::try_from(gen).ok()?;
        let after_gen = i;
        while i < d.len() && is_white(d[i]) {
            i += 1;
        }
        if i == after_gen || d.get(i) != Some(&b'R') {
            return None;
        }
        match d.get(i + 1) {
            None => Some((gen, i + 1)),
            Some(&c) if !is_regular(c) => Some((gen, i + 1)),
            _ => None,
        }
    }
}

/// Parses a number leniently: `-.5`, `4.`, `--2`, `+3`, `1.2.3` (as 1.2),
/// a lone sign (as 0). Integers too large for `i64` become reals.
pub fn parse_number(s: &[u8]) -> Tok<'static> {
    let mut i = 0;
    let mut neg = false;
    while i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        if s[i] == b'-' {
            neg = true;
        }
        i += 1;
    }
    let int_start = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    let int_part = &s[int_start..i];
    let mut frac_part: &[u8] = &[];
    let mut has_dot = false;
    if i < s.len() && s[i] == b'.' {
        has_dot = true;
        let fs = i + 1;
        let mut j = fs;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        frac_part = &s[fs..j];
    }
    if !has_dot {
        let mut v: i64 = 0;
        let mut overflow = false;
        for &d in int_part {
            match v.checked_mul(10).and_then(|v| v.checked_add((d - b'0') as i64)) {
                Some(n) => v = n,
                None => {
                    overflow = true;
                    break;
                }
            }
        }
        if !overflow {
            return Tok::Int(if neg { -v } else { v });
        }
    }
    let mut text = String::with_capacity(int_part.len() + frac_part.len() + 3);
    text.push('0');
    text.extend(int_part.iter().map(|&c| c as char));
    text.push('.');
    text.extend(frac_part.iter().map(|&c| c as char));
    text.push('0');
    let mut v: f64 = text.parse().unwrap_or(0.0);
    if !v.is_finite() {
        v = 0.0;
    }
    Tok::Real(if neg { -v } else { v })
}

/// Decodes the raw body of a literal string: escapes, octal codes, line
/// continuations; bare CR and CRLF become LF.
pub fn decode_literal(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        if c == b'\\' {
            i += 1;
            let Some(&e) = raw.get(i) else { break };
            match e {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(8),
                b'f' => out.push(12),
                b'(' | b')' | b'\\' => out.push(e),
                b'\r' => {
                    if raw.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                }
                b'\n' => {}
                b'0'..=b'7' => {
                    let mut v: u32 = 0;
                    let mut n = 0;
                    while n < 3 {
                        match raw.get(i) {
                            Some(&d @ b'0'..=b'7') => {
                                v = v * 8 + (d - b'0') as u32;
                                i += 1;
                                n += 1;
                            }
                            _ => break,
                        }
                    }
                    out.push((v & 0xFF) as u8);
                    continue;
                }
                other => out.push(other),
            }
            i += 1;
        } else if c == b'\r' {
            out.push(b'\n');
            if raw.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Decodes the body of a hex string, skipping white space and junk; an odd
/// final digit is padded with 0.
pub fn decode_hex(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() / 2);
    let mut hi: Option<u8> = None;
    for &c in raw {
        let Some(v) = hex_val(c) else { continue };
        match hi.take() {
            Some(h) => out.push((h << 4) | v),
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

/// The value of a hex digit.
#[inline]
pub fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Decodes `#xx` escapes in a name. An invalid escape keeps the `#`.
pub fn decode_name(raw: &[u8]) -> Vec<u8> {
    if !raw.contains(&b'#') {
        return raw.to_vec();
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'#' {
            if let (Some(h), Some(l)) = (raw.get(i + 1).and_then(|&c| hex_val(c)), raw.get(i + 2).and_then(|&c| hex_val(c))) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(raw[i]);
        i += 1;
    }
    out
}

/// Finds `needle` in `hay` at or after `from`.
pub fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let first = *needle.first()?;
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let p = hay[i..].iter().position(|&b| b == first)?;
        let at = i + p;
        if hay.get(at..at + needle.len()) == Some(needle) {
            return Some(at);
        }
        i = at + 1;
    }
    None
}

/// Finds the last `needle` in `hay` that starts before `before`.
pub fn rfind(hay: &[u8], needle: &[u8], before: usize) -> Option<usize> {
    let end = before.min(hay.len());
    if needle.is_empty() || needle.len() > end {
        return None;
    }
    (0..=end - needle.len())
        .rev()
        .find(|&i| hay.get(i..i + needle.len()) == Some(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &[u8]) -> Vec<Tok<'_>> {
        let mut lx = Lexer::new(s, 0);
        let mut v = Vec::new();
        loop {
            let t = lx.next_tok();
            if t == Tok::Eof {
                return v;
            }
            v.push(t);
        }
    }

    #[test]
    fn odd_numbers() {
        assert_eq!(parse_number(b"-.5"), Tok::Real(-0.5));
        assert_eq!(parse_number(b"4."), Tok::Real(4.0));
        assert_eq!(parse_number(b"--2"), Tok::Int(-2));
        assert_eq!(parse_number(b"+17"), Tok::Int(17));
        assert_eq!(parse_number(b"-"), Tok::Int(0));
        assert_eq!(parse_number(b"."), Tok::Real(0.0));
        assert_eq!(parse_number(b"1.2.3"), Tok::Real(1.2));
        assert_eq!(parse_number(b"0.000"), Tok::Real(0.0));
        assert!(matches!(parse_number(b"99999999999999999999999"), Tok::Real(_)));
    }

    #[test]
    fn tokens_and_comments() {
        let t = toks(b"<< /Type /Page % comment\n /K [1 2.5 (a(b)c) <414>] >> true R");
        assert_eq!(
            t,
            vec![
                Tok::DictOpen,
                Tok::Name(b"Type"),
                Tok::Name(b"Page"),
                Tok::Name(b"K"),
                Tok::ArrOpen,
                Tok::Int(1),
                Tok::Real(2.5),
                Tok::Lit(b"a(b)c"),
                Tok::Hex(b"414"),
                Tok::ArrClose,
                Tok::DictClose,
                Tok::Word(b"true"),
                Tok::Word(b"R"),
            ]
        );
    }

    #[test]
    fn literal_escapes() {
        assert_eq!(decode_literal(b"a\\nb\\(c\\)\\\\"), b"a\nb(c)\\");
        assert_eq!(decode_literal(b"\\101\\7\\0053"), b"A\x07\x053");
        assert_eq!(decode_literal(b"line\\\r\ncont"), b"linecont");
        assert_eq!(decode_literal(b"line\\\ncont"), b"linecont");
        assert_eq!(decode_literal(b"a\r\nb\rc"), b"a\nb\nc");
        assert_eq!(decode_literal(b"\\q\\"), b"q");
        assert_eq!(decode_literal(b"\\777"), &[0xFF]);
    }

    #[test]
    fn unterminated_literal_is_lenient() {
        let t = toks(b"(abc\\)");
        assert_eq!(t, vec![Tok::Lit(b"abc\\)")]);
    }

    #[test]
    fn hex_and_names() {
        assert_eq!(decode_hex(b"48 65 6C6c6F7"), b"Hello\x70");
        assert_eq!(decode_hex(b"zz41"), b"A");
        assert_eq!(decode_name(b"A#20B#2"), b"A B#2");
        assert_eq!(decode_name(b"Lime#20Green"), b"Lime Green");
    }

    #[test]
    fn ref_tail() {
        let lx = Lexer::new(b"12 0 R]", 2);
        assert_eq!(lx.looks_like_ref_tail(), Some((0, 6)));
        let lx = Lexer::new(b"12 0 RG", 2);
        assert_eq!(lx.looks_like_ref_tail(), None);
        let lx = Lexer::new(b"12 0 1", 2);
        assert_eq!(lx.looks_like_ref_tail(), None);
    }

    #[test]
    fn find_helpers() {
        assert_eq!(find(b"abcabc", b"bc", 0), Some(1));
        assert_eq!(find(b"abcabc", b"bc", 2), Some(4));
        assert_eq!(rfind(b"abcabc", b"bc", 6), Some(4));
        assert_eq!(rfind(b"abcabc", b"bc", 4), Some(1));
        assert_eq!(find(b"ab", b"abc", 0), None);
    }
}
