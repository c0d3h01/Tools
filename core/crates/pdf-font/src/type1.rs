//! Type 1 font programs (Adobe Type 1 Font Format; ISO 32000-1 §9.9):
//! file parsing, eexec and charstring decryption, and a charstring
//! interpreter that draws outlines through [`tools_font::OutlineBuilder`].
//!
//! Outlines come out in charstring units (usually 1/1000 em); apply
//! [`Type1Font::font_matrix`] to reach text space.
//!
//! ```no_run
//! use tools_font::Outline;
//! use tools_pdf_font::type1::Type1Font;
//! let bytes = std::fs::read("font.pfb").unwrap();
//! let font = Type1Font::parse(&bytes).unwrap();
//! let g = font.glyph_index("A").unwrap();
//! let mut outline = Outline::new();
//! let advance = font.outline(g, &mut outline).unwrap();
//! ```

use std::collections::HashMap;

use tools_font::OutlineBuilder;
use tools_pdf::lexer::{decode_hex, decode_name, hex_val, is_white, Lexer, Tok};

use crate::encoding::{BaseEncoding, Encoding};
use crate::error::{Error, Result};
use crate::util::NullBuilder;

/// Most operators run for one glyph, `seac` parts and subroutines included.
pub const MAX_OPS: usize = 100_000;
/// Deepest subroutine nesting.
pub const MAX_SUBR_DEPTH: usize = 10;
/// Most charstrings or subroutines kept.
pub const MAX_GLYPHS: usize = 65_536;
const MAX_STACK: usize = 48;

/// eexec decryption key.
pub const EEXEC_KEY: u16 = 55665;
/// Charstring decryption key.
pub const CHARSTRING_KEY: u16 = 4330;

/// Decrypts Type 1 encrypted data with key `r`, dropping the first `skip`
/// bytes of plain text (4 for eexec, `lenIV` for charstrings).
pub fn decrypt(data: &[u8], mut r: u16, skip: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &c in data {
        out.push(c ^ (r >> 8) as u8);
        r = (c as u16).wrapping_add(r).wrapping_mul(52845).wrapping_add(22719);
    }
    if skip >= out.len() {
        return Vec::new();
    }
    out.drain(..skip);
    out
}

/// Encrypts plain text with key `r` (for tests and font writers).
pub fn encrypt(plain: &[u8], mut r: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(plain.len());
    for &p in plain {
        let c = p ^ (r >> 8) as u8;
        out.push(c);
        r = (c as u16).wrapping_add(r).wrapping_mul(52845).wrapping_add(22719);
    }
    out
}

/// A parsed Type 1 font program.
#[derive(Clone)]
pub struct Type1Font {
    font_name: Option<String>,
    font_matrix: [f64; 6],
    font_bbox: [f64; 4],
    /// `None`: StandardEncoding.
    encoding: Option<Encoding>,
    names: Vec<String>,
    charstrings: Vec<Vec<u8>>,
    index: HashMap<String, usize>,
    subrs: Vec<Vec<u8>>,
    /// Multiple-master `/WeightVector` (empty for ordinary fonts).
    weights: Vec<f64>,
}

impl std::fmt::Debug for Type1Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Type1Font({:?}, {} glyphs, {} subrs)",
            self.font_name,
            self.names.len(),
            self.subrs.len()
        )
    }
}

/// Splits a PFB file (segments of `0x80 type length`) into its cleartext
/// and binary parts. `None` when the data is not PFB.
fn split_pfb(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.first() != Some(&0x80) {
        return None;
    }
    let (mut clear, mut binary) = (Vec::new(), Vec::new());
    let mut pos = 0usize;
    while let (Some(&0x80), Some(&kind)) = (data.get(pos), data.get(pos + 1)) {
        if kind == 3 {
            break;
        }
        let len = data
            .get(pos + 2..pos + 6)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)?;
        let start = pos + 6;
        let end = start.checked_add(len)?.min(data.len());
        let seg = data.get(start..end)?;
        match kind {
            1 if binary.is_empty() => clear.extend_from_slice(seg),
            1 => {} // trailer zeros and cleartomark
            2 => binary.extend_from_slice(seg),
            _ => return None,
        }
        pos = end;
    }
    Some((clear, binary))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Splits a font into cleartext and the (still encrypted, binary) eexec
/// part.
fn split(data: &[u8]) -> (Vec<u8>, Vec<u8>) {
    if let Some(parts) = split_pfb(data) {
        return parts;
    }
    let Some(p) = find(data, b"eexec") else {
        return (data.to_vec(), Vec::new());
    };
    let clear = data[..p].to_vec();
    let mut i = p + 5;
    while data.get(i).is_some_and(|&c| is_white(c)) {
        i += 1;
    }
    let rest = data.get(i..).unwrap_or(&[]);
    // Hex form: the first four bytes are hex digits.
    let is_hex = rest.len() >= 4 && rest[..4].iter().all(|&c| hex_val(c).is_some());
    if is_hex {
        let end = rest
            .iter()
            .position(|&c| hex_val(c).is_none() && !is_white(c))
            .unwrap_or(rest.len());
        (clear, decode_hex(&rest[..end]))
    } else {
        (clear, rest.to_vec())
    }
}

/// Reads a number that may carry an exponent the PDF lexer splits off
/// (`1e-3`), or a radix number (`16#FF`).
fn number(tok: Tok<'_>, lx: &mut Lexer<'_>) -> Option<f64> {
    let v = match tok {
        Tok::Int(i) => i as f64,
        Tok::Real(r) => r,
        _ => return None,
    };
    let rest = lx.data.get(lx.pos..).unwrap_or(&[]);
    if let Some(&b) = rest.first() {
        if b == b'e' || b == b'E' {
            let mut j = 1;
            if rest.get(1).is_some_and(|&c| c == b'-' || c == b'+') {
                j += 1;
            }
            let ds = j;
            while rest.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            if j > ds {
                let exp: i32 = std::str::from_utf8(&rest[1..j]).ok()?.parse().ok()?;
                lx.pos += j;
                return Some(v * 10f64.powi(exp.clamp(-300, 300)));
            }
        }
    }
    Some(v)
}

/// Reads up to `n` numbers from an array or procedure `[ ... ]`/`{ ... }`.
fn number_array(lx: &mut Lexer<'_>, n: usize) -> Vec<f64> {
    let mut out = Vec::new();
    let open = lx.next_tok();
    if !matches!(open, Tok::ArrOpen | Tok::BraceOpen) {
        return out;
    }
    for _ in 0..64 {
        let t = lx.next_tok();
        match t {
            Tok::ArrClose | Tok::BraceClose | Tok::Eof => break,
            Tok::Int(_) | Tok::Real(_) => {
                if let Some(v) = number(t, lx) {
                    if out.len() < n {
                        out.push(v);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

struct Clear {
    font_name: Option<String>,
    font_matrix: Option<[f64; 6]>,
    font_bbox: Option<[f64; 4]>,
    encoding: Option<Option<Encoding>>,
    weights: Vec<f64>,
}

/// Reads the cleartext dictionary entries this crate uses.
fn parse_clear(data: &[u8]) -> Clear {
    let mut c = Clear {
        font_name: None,
        font_matrix: None,
        font_bbox: None,
        encoding: None,
        weights: Vec::new(),
    };
    let mut lx = Lexer::new(data, 0);
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > 1_000_000 {
            break;
        }
        let tok = lx.next_tok();
        match tok {
            Tok::Eof => break,
            Tok::Name(b"FontName") if c.font_name.is_none() => {
                if let Tok::Name(n) = lx.next_tok() {
                    c.font_name = Some(String::from_utf8_lossy(&decode_name(n)).into_owned());
                }
            }
            Tok::Name(b"FontMatrix") if c.font_matrix.is_none() => {
                c.font_matrix = crate::util::finite_matrix(&number_array(&mut lx, 6));
            }
            Tok::Name(b"FontBBox") if c.font_bbox.is_none() => {
                let v = number_array(&mut lx, 4);
                if let Ok(b) = <[f64; 4]>::try_from(v.as_slice()) {
                    c.font_bbox = Some(b);
                }
            }
            Tok::Name(b"WeightVector") if c.weights.is_empty() => {
                c.weights = number_array(&mut lx, 16);
            }
            Tok::Name(b"Encoding") if c.encoding.is_none() => {
                c.encoding = Some(parse_encoding(&mut lx));
            }
            _ => {}
        }
    }
    c
}

/// After `/Encoding`: `StandardEncoding` (→ `None`) or an array built with
/// `dup code /name put`.
fn parse_encoding(lx: &mut Lexer<'_>) -> Option<Encoding> {
    match lx.next_tok() {
        Tok::Word(b"StandardEncoding") => return None,
        Tok::Int(_) => {}
        _ => return None,
    }
    let mut enc = Encoding::empty();
    let mut hist: [Option<Tok<'_>>; 3] = [None, None, None];
    for _ in 0..100_000 {
        let t = lx.next_tok();
        match t {
            Tok::Eof | Tok::Word(b"def") | Tok::Word(b"readonly") => break,
            Tok::Word(b"put") => {
                if let [Some(Tok::Word(b"dup")), Some(Tok::Int(code)), Some(Tok::Name(n))] = hist {
                    if (0..256).contains(&code) {
                        enc.set(code as u8, &String::from_utf8_lossy(&decode_name(n)));
                    }
                }
            }
            _ => {}
        }
        hist = [hist[1], hist[2], Some(t)];
    }
    Some(enc)
}

impl Type1Font {
    /// Parses a Type 1 font program: a PDF `FontFile` stream's decoded
    /// bytes, a PFA file or a PFB file.
    pub fn parse(data: &[u8]) -> Result<Type1Font> {
        let (clear, encrypted) = split(data);
        let c = parse_clear(&clear);
        let private = if encrypted.is_empty() {
            // A font without eexec: the private part is in the clear.
            clear.clone()
        } else {
            decrypt(&encrypted, EEXEC_KEY, 4)
        };
        let mut font = Type1Font {
            font_name: c.font_name,
            font_matrix: c.font_matrix.unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]),
            font_bbox: c.font_bbox.unwrap_or([0.0; 4]),
            encoding: c.encoding.unwrap_or(None),
            names: Vec::new(),
            charstrings: Vec::new(),
            index: HashMap::new(),
            subrs: Vec::new(),
            weights: c.weights,
        };
        // Some fonts keep the matrix in the private part.
        if c.font_matrix.is_none() {
            if let Some(m) = parse_clear(&private).font_matrix {
                font.font_matrix = m;
            }
        }
        font.parse_private(&private)?;
        if font.names.is_empty() {
            return Err(Error::Malformed("the Type 1 font has no glyphs"));
        }
        Ok(font)
    }

    fn parse_private(&mut self, data: &[u8]) -> Result<()> {
        #[derive(PartialEq)]
        enum Mode {
            None,
            Subrs,
            CharStrings,
        }
        let mut mode = Mode::None;
        let mut len_iv: i64 = 4;
        let mut rd_names: Vec<Vec<u8>> = vec![b"RD".to_vec(), b"-|".to_vec()];
        let mut lx = Lexer::new(data, 0);
        let mut hist: [Tok<'_>; 3] = [Tok::Eof, Tok::Eof, Tok::Eof];
        let mut raw_subrs: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut raw_glyphs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut steps = 0usize;
        loop {
            steps += 1;
            if steps > 4_000_000 {
                break;
            }
            let tok = lx.next_tok();
            match tok {
                Tok::Eof => break,
                Tok::Name(b"lenIV") => {
                    if let Tok::Int(v) = lx.peek_tok() {
                        len_iv = v;
                    }
                }
                Tok::Name(b"Subrs") => mode = Mode::Subrs,
                Tok::Name(b"CharStrings") => mode = Mode::CharStrings,
                Tok::Name(n) => {
                    // A procedure that reads binary data: `/RD {string currentfile exch readstring pop} def`.
                    let mut peek = lx.clone();
                    if peek.next_tok() == Tok::BraceOpen {
                        for _ in 0..16 {
                            match peek.next_tok() {
                                Tok::Word(b"readstring") => {
                                    if rd_names.len() < 16 {
                                        rd_names.push(n.to_vec());
                                    }
                                    break;
                                }
                                Tok::BraceClose | Tok::Eof => break,
                                _ => {}
                            }
                        }
                    }
                }
                Tok::Int(len) if len >= 0 => {
                    // `len RD <binary>`: the operator is matched on the raw bytes, since
                    // names like `-|` do not lex as words.
                    let mut j = lx.pos;
                    while data.get(j).is_some_and(|&c| is_white(c)) {
                        j += 1;
                    }
                    let rd = rd_names
                        .iter()
                        .find(|r| data.get(j..).is_some_and(|d| d.starts_with(r)) && data.get(j + r.len()).is_some_and(|&c| is_white(c)));
                    if let Some(rd) = rd {
                        // Exactly one white-space byte separates the operator from the data.
                        let start = j + rd.len() + 1;
                        let Some(end) = start.checked_add(len as usize).filter(|&e| e <= data.len()) else {
                            break;
                        };
                        let bin = data[start..end].to_vec();
                        lx.pos = end;
                        match mode {
                            Mode::Subrs => {
                                if let (Tok::Word(b"dup"), Tok::Int(i)) = (hist[1], hist[2]) {
                                    if (0..MAX_GLYPHS as i64).contains(&i) {
                                        raw_subrs.push((i as usize, bin));
                                    }
                                }
                            }
                            Mode::CharStrings => {
                                if let Tok::Name(n) = hist[2] {
                                    if raw_glyphs.len() < MAX_GLYPHS {
                                        raw_glyphs.push((decode_name(n), bin));
                                    }
                                }
                            }
                            Mode::None => {}
                        }
                        hist = [Tok::Eof, Tok::Eof, Tok::Eof];
                        continue;
                    }
                }
                _ => {}
            }
            hist = [hist[1], hist[2], tok];
        }
        let skip = if len_iv < 0 { None } else { Some(len_iv.min(64) as usize) };
        let dec = |b: &[u8]| match skip {
            Some(s) => decrypt(b, CHARSTRING_KEY, s),
            None => b.to_vec(),
        };
        if let Some(max) = raw_subrs.iter().map(|(i, _)| *i).max() {
            self.subrs = vec![Vec::new(); max + 1];
            for (i, b) in &raw_subrs {
                if let Some(slot) = self.subrs.get_mut(*i) {
                    *slot = dec(b);
                }
            }
        }
        for (name, b) in raw_glyphs {
            let name = String::from_utf8_lossy(&name).into_owned();
            if self.index.contains_key(&name) {
                continue;
            }
            self.index.insert(name.clone(), self.names.len());
            self.names.push(name);
            self.charstrings.push(dec(&b));
        }
        Ok(())
    }

    /// The `/FontName`.
    pub fn font_name(&self) -> Option<&str> {
        self.font_name.as_deref()
    }

    /// The `/FontMatrix` (charstring units to text space).
    pub fn font_matrix(&self) -> [f64; 6] {
        self.font_matrix
    }

    /// The `/FontBBox` in charstring units.
    pub fn font_bbox(&self) -> [f64; 4] {
        self.font_bbox
    }

    /// True when the font's built-in encoding is StandardEncoding.
    pub fn uses_standard_encoding(&self) -> bool {
        self.encoding.is_none()
    }

    /// The font's built-in encoding.
    pub fn builtin_encoding(&self) -> Encoding {
        match &self.encoding {
            Some(e) => e.clone(),
            None => Encoding::base(BaseEncoding::Standard),
        }
    }

    /// Number of glyphs (charstrings).
    pub fn glyph_count(&self) -> usize {
        self.names.len()
    }

    /// The name of glyph `i`.
    pub fn glyph_name(&self, i: usize) -> Option<&str> {
        self.names.get(i).map(String::as_str)
    }

    /// The glyph with this name.
    pub fn glyph_index(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    /// The `.notdef` glyph, or glyph 0.
    pub fn notdef(&self) -> usize {
        self.glyph_index(".notdef").unwrap_or(0)
    }

    /// Draws glyph `i` in charstring units and returns its advance width
    /// (the `hsbw`/`sbw` x width).
    pub fn outline(&self, i: usize, b: &mut dyn OutlineBuilder) -> Result<f64> {
        let cs = self
            .charstrings
            .get(i)
            .ok_or(Error::Malformed("a glyph index is outside the Type 1 font"))?;
        let mut it = Interp::new(self, b);
        it.run_glyph(cs, (0.0, 0.0))?;
        it.finish();
        Ok(it.wx)
    }

    /// The advance width of glyph `i` in charstring units.
    pub fn advance(&self, i: usize) -> Result<f64> {
        self.outline(i, &mut NullBuilder)
    }
}

struct Interp<'f, 'b> {
    font: &'f Type1Font,
    out: &'b mut dyn OutlineBuilder,
    stack: Vec<f64>,
    ps: Vec<f64>,
    x: f64,
    y: f64,
    origin: (f64, f64),
    sbx: f64,
    wx: f64,
    width_set: bool,
    flex: Option<Vec<(f64, f64)>>,
    after_flex: bool,
    open: bool,
    start: (f64, f64),
    move_pt: (f64, f64),
    pending_move: bool,
    ops: usize,
    in_seac: bool,
}

enum Flow {
    Continue,
    Return,
    End,
}

impl<'f, 'b> Interp<'f, 'b> {
    fn new(font: &'f Type1Font, out: &'b mut dyn OutlineBuilder) -> Self {
        Interp {
            font,
            out,
            stack: Vec::with_capacity(MAX_STACK),
            ps: Vec::new(),
            x: 0.0,
            y: 0.0,
            origin: (0.0, 0.0),
            sbx: 0.0,
            wx: 0.0,
            width_set: false,
            flex: None,
            after_flex: false,
            open: false,
            start: (0.0, 0.0),
            move_pt: (0.0, 0.0),
            pending_move: false,
            ops: 0,
            in_seac: false,
        }
    }

    fn push(&mut self, v: f64) {
        if self.stack.len() < MAX_STACK {
            self.stack.push(v);
        }
    }

    fn close(&mut self) {
        if self.open {
            self.out.close();
            self.open = false;
        }
    }

    fn finish(&mut self) {
        self.close();
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.close();
        self.x = x;
        self.y = y;
        self.move_pt = (x, y);
        self.pending_move = true;
    }

    fn ensure_open(&mut self) {
        if !self.pending_move && !self.open {
            self.move_pt = (self.x, self.y);
        }
        if self.pending_move || !self.open {
            // Flex points move the pen without moving the contour start.
            self.out.move_to(self.move_pt.0 as f32, self.move_pt.1 as f32);
            self.start = self.move_pt;
            self.pending_move = false;
            self.open = true;
        }
    }

    fn line_to(&mut self, x: f64, y: f64) {
        if x == self.x && y == self.y {
            return;
        }
        self.ensure_open();
        self.x = x;
        self.y = y;
        self.out.line_to(x as f32, y as f32);
    }

    fn curve_to(&mut self, p: [f64; 6]) {
        self.ensure_open();
        self.x = p[4];
        self.y = p[5];
        self.out
            .curve_to(p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32, p[4] as f32, p[5] as f32);
    }

    fn rcurve(&mut self, d: [f64; 6]) {
        let (x1, y1) = (self.x + d[0], self.y + d[1]);
        let (x2, y2) = (x1 + d[2], y1 + d[3]);
        let (x3, y3) = (x2 + d[4], y2 + d[5]);
        self.curve_to([x1, y1, x2, y2, x3, y3]);
    }

    /// A relative move, which inside flex records a point instead.
    fn rmove(&mut self, dx: f64, dy: f64) {
        let (x, y) = (self.x + dx, self.y + dy);
        if let Some(points) = &mut self.flex {
            if points.len() < 16 {
                points.push((x, y));
            }
            self.x = x;
            self.y = y;
        } else {
            self.move_to(x, y);
        }
    }

    fn args<const N: usize>(&self) -> Option<[f64; N]> {
        let n = self.stack.len();
        let s = self.stack.get(n.checked_sub(N)?..)?;
        s.try_into().ok()
    }

    /// Runs a glyph's charstring with its origin at `origin`.
    fn run_glyph(&mut self, cs: &[u8], origin: (f64, f64)) -> Result<()> {
        self.origin = origin;
        self.x = origin.0;
        self.y = origin.1;
        self.stack.clear();
        self.flex = None;
        self.exec(cs, 0)?;
        Ok(())
    }

    fn exec(&mut self, cs: &[u8], depth: usize) -> Result<Flow> {
        if depth > MAX_SUBR_DEPTH {
            return Err(Error::Runaway("Type 1 subroutines nest too deeply"));
        }
        let mut i = 0usize;
        while i < cs.len() {
            self.ops += 1;
            if self.ops > MAX_OPS {
                return Err(Error::Runaway("a Type 1 glyph program runs too long"));
            }
            let v = cs[i];
            i += 1;
            match v {
                32..=246 => self.push(v as f64 - 139.0),
                247..=250 => {
                    let w = *cs.get(i).unwrap_or(&0) as f64;
                    i += 1;
                    self.push((v as f64 - 247.0) * 256.0 + w + 108.0);
                }
                251..=254 => {
                    let w = *cs.get(i).unwrap_or(&0) as f64;
                    i += 1;
                    self.push(-(v as f64 - 251.0) * 256.0 - w - 108.0);
                }
                255 => {
                    let b = cs.get(i..i + 4).unwrap_or(&[0, 0, 0, 0]);
                    let n = i32::from_be_bytes([b[0], b[1], b.get(2).copied().unwrap_or(0), b.get(3).copied().unwrap_or(0)]);
                    i += 4;
                    self.push(n as f64);
                }
                12 => {
                    let op = *cs.get(i).unwrap_or(&0);
                    i += 1;
                    match self.escape(op)? {
                        Flow::Continue => {}
                        other => return Ok(other),
                    }
                }
                _ => match self.op(v, depth)? {
                    Flow::Continue => {}
                    other => return Ok(other),
                },
            }
        }
        Ok(Flow::Continue)
    }

    fn op(&mut self, v: u8, depth: usize) -> Result<Flow> {
        match v {
            1 | 3 => {} // hstem, vstem
            4 => {
                if let Some([dy]) = self.args() {
                    self.rmove(0.0, dy);
                }
            }
            5 => {
                if let Some([dx, dy]) = self.args() {
                    self.line_to(self.x + dx, self.y + dy);
                }
            }
            6 => {
                if let Some([dx]) = self.args() {
                    self.line_to(self.x + dx, self.y);
                }
            }
            7 => {
                if let Some([dy]) = self.args() {
                    self.line_to(self.x, self.y + dy);
                }
            }
            8 => {
                if let Some(d) = self.args::<6>() {
                    self.rcurve(d);
                }
            }
            9 => self.close(),
            10 => {
                let idx = self.stack.pop().unwrap_or(-1.0);
                let font: &'f Type1Font = self.font;
                let sub = if idx >= 0.0 { font.subrs.get(idx as usize) } else { None };
                if let Some(sub) = sub {
                    if let Flow::End = self.exec(sub, depth + 1)? {
                        return Ok(Flow::End);
                    }
                }
                return Ok(Flow::Continue);
            }
            11 => return Ok(Flow::Return),
            13 => {
                if let Some([sbx, wx]) = self.args() {
                    self.set_width(sbx, 0.0, wx);
                }
            }
            14 => {
                self.close();
                self.stack.clear();
                return Ok(Flow::End);
            }
            21 => {
                if let Some([dx, dy]) = self.args() {
                    self.rmove(dx, dy);
                }
            }
            22 => {
                if let Some([dx]) = self.args() {
                    self.rmove(dx, 0.0);
                }
            }
            30 => {
                if let Some([dy1, dx2, dy2, dx3]) = self.args() {
                    self.rcurve([0.0, dy1, dx2, dy2, dx3, 0.0]);
                }
            }
            31 => {
                if let Some([dx1, dx2, dy2, dy3]) = self.args() {
                    self.rcurve([dx1, 0.0, dx2, dy2, 0.0, dy3]);
                }
            }
            _ => {}
        }
        self.stack.clear();
        Ok(Flow::Continue)
    }

    fn set_width(&mut self, sbx: f64, sby: f64, wx: f64) {
        if !self.width_set {
            self.wx = wx;
            self.sbx = sbx;
            self.width_set = true;
        }
        self.x = self.origin.0 + sbx;
        self.y = self.origin.1 + sby;
    }

    fn escape(&mut self, op: u8) -> Result<Flow> {
        match op {
            0..=2 => {} // dotsection, vstem3, hstem3
            6 => {
                let Some([asb, adx, ady, bchar, achar]) = self.args() else {
                    self.stack.clear();
                    return Ok(Flow::Continue);
                };
                self.stack.clear();
                self.seac(asb, adx, ady, bchar, achar)?;
                return Ok(Flow::End);
            }
            7 => {
                if let Some([sbx, sby, wx, _wy]) = self.args() {
                    self.set_width(sbx, sby, wx);
                }
            }
            12 => {
                // div leaves its result on the stack.
                if let Some([a, b]) = self.args() {
                    self.stack.truncate(self.stack.len() - 2);
                    self.push(if b != 0.0 { a / b } else { a });
                }
                return Ok(Flow::Continue);
            }
            16 => {
                self.other_subr();
                return Ok(Flow::Continue);
            }
            17 => {
                let v = self.ps.pop().unwrap_or(0.0);
                self.push(v);
                return Ok(Flow::Continue);
            }
            33 => {
                if let Some([x, y]) = self.args() {
                    // After flex the point is already where it should be.
                    if !self.after_flex {
                        self.x = self.origin.0 + x;
                        self.y = self.origin.1 + y;
                    }
                    self.after_flex = false;
                }
            }
            _ => {}
        }
        self.stack.clear();
        Ok(Flow::Continue)
    }

    fn other_subr(&mut self) {
        let num = self.stack.pop().unwrap_or(-1.0);
        let count = self.stack.pop().unwrap_or(0.0).max(0.0) as usize;
        let count = count.min(self.stack.len());
        let args: Vec<f64> = self.stack.split_off(self.stack.len() - count);
        match num as i64 {
            1 => {
                self.flex = Some(Vec::new());
                self.after_flex = false;
            }
            2 => {}
            0 => {
                let points = self.flex.take().unwrap_or_default();
                if points.len() >= 7 {
                    let p = &points;
                    self.curve_to([p[1].0, p[1].1, p[2].0, p[2].1, p[3].0, p[3].1]);
                    self.curve_to([p[4].0, p[4].1, p[5].0, p[5].1, p[6].0, p[6].1]);
                } else if let Some(&(x, y)) = points.last() {
                    self.line_to(x, y);
                }
                self.after_flex = true;
                // `pop pop setcurrentpoint` follows: leave the end point.
                let (ex, ey) = (self.x - self.origin.0, self.y - self.origin.1);
                self.ps.clear();
                self.ps.push(ey);
                self.ps.push(ex);
            }
            3 => {
                // Hint replacement: give the subroutine number back.
                self.ps.clear();
                self.ps.push(args.first().copied().unwrap_or(3.0));
            }
            14..=18 => {
                // Multiple-master blends: k values for the first master, then
                // for each value its deltas to the other masters, weighted by
                // WeightVector.
                let k = match num as i64 {
                    14 => 1,
                    15 => 2,
                    16 => 3,
                    17 => 4,
                    _ => 6,
                };
                let w = &self.font.weights;
                let n = w.len().max(1);
                let mut res: Vec<f64> = args.iter().take(k).copied().collect();
                for (j, r) in res.iter_mut().enumerate() {
                    for (m, wm) in w.iter().enumerate().skip(1) {
                        if let Some(d) = args.get(k + j * (n - 1) + (m - 1)) {
                            *r += wm * d;
                        }
                    }
                }
                self.ps.clear();
                for v in res.iter().rev() {
                    self.ps.push(*v);
                }
            }
            _ => {
                self.ps.clear();
                for v in args.iter().rev() {
                    self.ps.push(*v);
                }
            }
        }
    }

    fn seac(&mut self, asb: f64, adx: f64, ady: f64, bchar: f64, achar: f64) -> Result<()> {
        if self.in_seac {
            return Err(Error::Malformed("a Type 1 accented glyph is built from another accented glyph"));
        }
        let glyph = |code: f64| -> Option<&'f [u8]> {
            if !(0.0..256.0).contains(&code) {
                return None;
            }
            let name = BaseEncoding::Standard.name(code as u8)?;
            let i = self.font.glyph_index(name)?;
            self.font.charstrings.get(i).map(Vec::as_slice)
        };
        let (base, accent) = (glyph(bchar), glyph(achar));
        let comp_sbx = self.sbx;
        let origin = self.origin;
        self.close();
        self.in_seac = true;
        if let Some(b) = base {
            self.run_glyph(b, origin)?;
            self.close();
        }
        if let Some(a) = accent {
            self.run_glyph(a, (origin.0 + adx - asb + comp_sbx, origin.1 + ady))?;
            self.close();
        }
        self.in_seac = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tools_font::{Outline, PathCommand};

    /// Encodes a charstring from numbers and operators.
    enum Cs {
        N(i32),
        Op(u8),
        Esc(u8),
    }

    fn encode(items: &[Cs]) -> Vec<u8> {
        let mut out = Vec::new();
        for it in items {
            match *it {
                Cs::N(v) if (-107..=107).contains(&v) => out.push((v + 139) as u8),
                Cs::N(v) if (108..=1131).contains(&v) => {
                    let w = v - 108;
                    out.push((w / 256 + 247) as u8);
                    out.push((w % 256) as u8);
                }
                Cs::N(v) if (-1131..=-108).contains(&v) => {
                    let w = -v - 108;
                    out.push((w / 256 + 251) as u8);
                    out.push((w % 256) as u8);
                }
                Cs::N(v) => {
                    out.push(255);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cs::Op(o) => out.push(o),
                Cs::Esc(o) => out.extend_from_slice(&[12, o]),
            }
        }
        out
    }

    /// Builds a PFA-style font from charstrings and subroutines.
    pub(crate) fn make_font(glyphs: &[(&str, Vec<u8>)], subrs: &[Vec<u8>], encoding: &str) -> Vec<u8> {
        let mut private = Vec::new();
        private.extend_from_slice(b"dup /Private 8 dict dup begin /RD{string currentfile exch readstring pop}executeonly def\n");
        private.extend_from_slice(b"/ND{noaccess def}executeonly def /NP{noaccess put}executeonly def /lenIV 4 def\n");
        private.extend_from_slice(format!("/Subrs {} array\n", subrs.len()).as_bytes());
        for (i, s) in subrs.iter().enumerate() {
            let enc = encrypt(&[&[0u8, 0, 0, 0][..], s].concat(), CHARSTRING_KEY);
            private.extend_from_slice(format!("dup {i} {} RD ", enc.len()).as_bytes());
            private.extend_from_slice(&enc);
            private.extend_from_slice(b" NP\n");
        }
        private.extend_from_slice(b"ND\n2 index /CharStrings ");
        private.extend_from_slice(format!("{} dict dup begin\n", glyphs.len()).as_bytes());
        for (name, cs) in glyphs {
            let enc = encrypt(&[&[1u8, 2, 3, 4][..], cs].concat(), CHARSTRING_KEY);
            private.extend_from_slice(format!("/{name} {} RD ", enc.len()).as_bytes());
            private.extend_from_slice(&enc);
            private.extend_from_slice(b" ND\n");
        }
        private.extend_from_slice(b"end\nend\nmark currentfile closefile\n");
        let mut out = format!(
            "%!PS-AdobeFont-1.0: Test 001\n11 dict begin\n/FontName /Test def\n/FontMatrix [0.001 0 0 0.001 0 0] readonly def\n\
             /FontBBox {{-10 -20 1000 900}} readonly def\n/Encoding {encoding} def\ncurrentdict end\ncurrentfile eexec\n"
        )
        .into_bytes();
        out.extend_from_slice(&encrypt(&[&b"abcd"[..], &private].concat(), EEXEC_KEY));
        out.extend_from_slice(&[b'0'; 64]);
        out.extend_from_slice(b"\ncleartomark\n");
        out
    }

    fn square() -> Vec<u8> {
        use Cs::*;
        encode(&[
            N(50),
            N(600),
            Op(13),
            N(0),
            N(100),
            Op(21),
            N(400),
            Op(6),
            N(500),
            Op(7),
            N(-400),
            Op(6),
            Op(9),
            Op(14),
        ])
    }

    fn cmds(font: &Type1Font, name: &str) -> (Vec<PathCommand>, f64) {
        let mut o = Outline::new();
        let w = font.outline(font.glyph_index(name).unwrap(), &mut o).unwrap();
        (o.commands, w)
    }

    #[test]
    fn spec_decryption_example() {
        let plain = b"\x10\xbf\x31\x70\x9a\xa9\xe3\x3e";
        let c = encrypt(plain, EEXEC_KEY);
        assert_eq!(decrypt(&c, EEXEC_KEY, 0), plain.to_vec());
        assert_eq!(decrypt(&c, EEXEC_KEY, 4), plain[4..].to_vec());
        assert!(decrypt(&c, EEXEC_KEY, 100).is_empty());
        // Known answer: the first cipher byte is the plain byte xor 55665 >> 8 (0xD9).
        assert_eq!(c[0], 0x10 ^ 0xD9);
    }

    #[test]
    fn parses_and_draws() {
        let font = make_font(
            &[
                (".notdef", encode(&[Cs::N(0), Cs::N(250), Cs::Op(13), Cs::Op(14)])),
                ("A", square()),
            ],
            &[],
            "StandardEncoding",
        );
        let f = Type1Font::parse(&font).unwrap();
        assert_eq!(f.font_name(), Some("Test"));
        assert_eq!(f.font_matrix(), [0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
        assert_eq!(f.font_bbox(), [-10.0, -20.0, 1000.0, 900.0]);
        assert!(f.uses_standard_encoding());
        assert_eq!(f.glyph_count(), 2);
        let (c, w) = cmds(&f, "A");
        assert_eq!(w, 600.0);
        assert_eq!(
            c,
            vec![
                PathCommand::MoveTo(50.0, 100.0),
                PathCommand::LineTo(450.0, 100.0),
                PathCommand::LineTo(450.0, 600.0),
                PathCommand::LineTo(50.0, 600.0),
                PathCommand::Close
            ]
        );
        assert_eq!(f.advance(0).unwrap(), 250.0);
    }

    #[test]
    fn hex_eexec_and_pfb() {
        let font = make_font(&[("A", square())], &[], "StandardEncoding");
        let p = find(&font, b"eexec").unwrap() + 6;
        // Hex form.
        let mut hex = font[..p].to_vec();
        for (k, b) in font[p..font.len() - 77].iter().enumerate() {
            hex.extend_from_slice(format!("{b:02X}").as_bytes());
            if k % 32 == 31 {
                hex.push(b'\n');
            }
        }
        hex.extend_from_slice(&font[font.len() - 77..]);
        let f = Type1Font::parse(&hex).unwrap();
        assert_eq!(cmds(&f, "A").1, 600.0);
        // PFB form.
        let mut pfb = Vec::new();
        let seg = |kind: u8, d: &[u8], out: &mut Vec<u8>| {
            out.extend_from_slice(&[0x80, kind]);
            out.extend_from_slice(&(d.len() as u32).to_le_bytes());
            out.extend_from_slice(d);
        };
        seg(1, &font[..p], &mut pfb);
        seg(2, &font[p..font.len() - 77], &mut pfb);
        seg(1, &font[font.len() - 77..], &mut pfb);
        pfb.extend_from_slice(&[0x80, 3]);
        let f = Type1Font::parse(&pfb).unwrap();
        assert_eq!(cmds(&f, "A").0.len(), 5);
    }

    #[test]
    fn custom_encoding_array() {
        let font = make_font(
            &[("A", square())],
            &[],
            "256 array 0 1 255 {1 index exch /.notdef put} for dup 65 /A put dup 66 /B put readonly",
        );
        let f = Type1Font::parse(&font).unwrap();
        let e = f.builtin_encoding();
        assert_eq!(e.name(65), Some("A"));
        assert_eq!(e.name(66), Some("B"));
        assert_eq!(e.name(67), None);
    }

    #[test]
    fn subrs_flex_hints_and_div() {
        use Cs::*;
        // Subr 0: flex end; 1: flex start; 2: flex point; 3: hint replacement; 4: a plain line.
        let subrs = vec![
            encode(&[N(3), N(0), Esc(16), Esc(17), Esc(17), Esc(33), Op(11)]),
            encode(&[N(0), N(1), Esc(16), Op(11)]),
            encode(&[N(0), N(2), Esc(16), Op(11)]),
            encode(&[N(3), Op(11)]),
            encode(&[N(10), N(20), Op(5), Op(11)]),
        ];
        let glyph = encode(&[
            N(0),
            N(1000),
            Op(13),
            N(100),
            N(0),
            Op(21),
            N(4),
            Op(10),
            // hint replacement with subr 4 again: "4 1 3 callothersubr pop callsubr"
            N(4),
            N(1),
            N(3),
            Esc(16),
            Esc(17),
            Op(10),
            // flex from (120, 40): reference point then six points
            N(1),
            Op(10),
            N(50),
            N(0),
            Op(21),
            N(2),
            Op(10),
            N(-40),
            N(0),
            Op(21),
            N(2),
            Op(10),
            N(10),
            N(10),
            Op(21),
            N(2),
            Op(10),
            N(10),
            N(0),
            Op(21),
            N(2),
            Op(10),
            N(10),
            N(0),
            Op(21),
            N(2),
            Op(10),
            N(10),
            N(-10),
            Op(21),
            N(2),
            Op(10),
            N(10),
            N(0),
            Op(21),
            N(2),
            Op(10),
            N(50),
            N(170),
            N(30),
            N(0),
            Op(10),
            // div: 3000 / 10 = 300
            N(3000),
            N(10),
            Esc(12),
            Op(6),
            Op(9),
            Op(14),
        ]);
        let font = make_font(&[("g", glyph)], &subrs, "StandardEncoding");
        let f = Type1Font::parse(&font).unwrap();
        let (c, _) = cmds(&f, "g");
        assert_eq!(
            c,
            vec![
                PathCommand::MoveTo(100.0, 0.0),
                PathCommand::LineTo(110.0, 20.0),
                PathCommand::LineTo(120.0, 40.0),
                PathCommand::CurveTo(130.0, 40.0, 140.0, 50.0, 150.0, 50.0),
                PathCommand::CurveTo(160.0, 50.0, 170.0, 40.0, 180.0, 40.0),
                PathCommand::LineTo(480.0, 40.0),
                PathCommand::Close
            ]
        );
    }

    #[test]
    fn seac_places_accent() {
        use Cs::*;
        let base = encode(&[N(10), N(500), Op(13), N(0), N(0), Op(21), N(100), Op(6), Op(9), Op(14)]);
        let accent = encode(&[N(20), N(300), Op(13), N(0), N(600), Op(21), N(50), Op(6), Op(9), Op(14)]);
        // Aacute = A + acute (StandardEncoding 0xC2) with asb 20, adx 150, ady 100.
        let comp = encode(&[N(10), N(500), Op(13), N(20), N(150), N(100), N(65), N(0xC2), Esc(6)]);
        let font = make_font(&[("A", base), ("acute", accent), ("Aacute", comp)], &[], "StandardEncoding");
        let f = Type1Font::parse(&font).unwrap();
        let (c, w) = cmds(&f, "Aacute");
        assert_eq!(w, 500.0);
        assert_eq!(
            c,
            vec![
                PathCommand::MoveTo(10.0, 0.0),
                PathCommand::LineTo(110.0, 0.0),
                PathCommand::Close,
                PathCommand::MoveTo(160.0, 700.0),
                PathCommand::LineTo(210.0, 700.0),
                PathCommand::Close
            ]
        );
    }

    #[test]
    fn runaway_programs_fail() {
        use Cs::*;
        // A subroutine that calls itself.
        let subrs = vec![encode(&[N(0), Op(10), Op(11)])];
        let font = make_font(
            &[("g", encode(&[N(0), N(100), Op(13), N(0), Op(10), Op(14)]))],
            &subrs,
            "StandardEncoding",
        );
        let f = Type1Font::parse(&font).unwrap();
        assert!(f.outline(0, &mut NullBuilder).is_err());
        // seac inside seac.
        let comp = encode(&[N(0), N(500), Op(13), N(0), N(0), N(0), N(65), N(65), Esc(6)]);
        let font = make_font(&[("A", comp)], &[], "StandardEncoding");
        let f = Type1Font::parse(&font).unwrap();
        assert!(f.outline(0, &mut NullBuilder).is_err());
    }

    #[test]
    fn malformed_input_never_panics() {
        assert!(Type1Font::parse(b"").is_err());
        assert!(Type1Font::parse(b"\x80\x01\xff\xff\xff\xff").is_err());
        assert!(Type1Font::parse(b"%!FontType1 eexec").is_err());
        let font = make_font(&[("A", square())], &[Vec::new()], "StandardEncoding");
        for cut in (0..font.len()).step_by(7) {
            if let Ok(f) = Type1Font::parse(&font[..cut]) {
                for g in 0..f.glyph_count() {
                    let _ = f.outline(g, &mut NullBuilder);
                }
            }
        }
        // Truncated numbers and operators at the end of charstrings.
        let font = make_font(
            &[
                ("a", vec![255, 1]),
                ("b", vec![12]),
                ("c", vec![250]),
                ("d", vec![8, 10, 11, 12, 16, 12, 17]),
            ],
            &[],
            "StandardEncoding",
        );
        let f = Type1Font::parse(&font).unwrap();
        for g in 0..f.glyph_count() {
            let _ = f.outline(g, &mut NullBuilder);
        }
    }
}
