//! CMaps (ISO 32000-1 §9.7.5, §9.10.3): embedded encodings of composite
//! fonts and `/ToUnicode` maps.
//!
//! ```
//! use tools_pdf_font::cmap::CMap;
//! let src = b"1 begincodespacerange <00> <7F> <8140> <9FFC> endcodespacerange
//!             1 begincidrange <8140> <817E> 633 endcidrange
//!             1 beginbfrange <41> <43> <0061> endbfrange";
//! let cmap = CMap::parse(src, &|_| None).unwrap();
//! assert_eq!(cmap.next_code(b"\x81\x42A", 0), (0x8142, 2));
//! assert_eq!(cmap.cid(0x8142, 2), Some(635));
//! assert_eq!(cmap.unicode(0x42, 1).as_deref(), Some("b"));
//! ```

use std::collections::{BTreeMap, HashSet};

use tools_pdf::lexer::{decode_hex, decode_literal, decode_name, Lexer, Tok};

use crate::error::{Error, Result};

/// Most mapping entries in one CMap (with everything it uses).
pub const MAX_ENTRIES: usize = 1_000_000;
/// Deepest chain of `usecmap`.
pub const MAX_USE_DEPTH: usize = 8;

/// A codespace range: codes of `len` bytes whose every byte lies between
/// the matching bytes of `lo` and `hi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Codespace {
    len: u8,
    lo: [u8; 4],
    hi: [u8; 4],
}

/// A mapping range after overlaps are resolved: codes `lo..=hi` of one
/// length map to `value` for code `base`, `value + 1` for `base + 1`...
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    lo: u32,
    hi: u32,
    base: u32,
    value: u32,
}

/// Where a Unicode mapping's text comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UniDest {
    /// UTF-16 code units; the last one is incremented along the range.
    Incr(Vec<u16>),
    /// One string per code of the range.
    Array(Vec<String>),
}

/// Overlap-resolving builder: later insertions win.
#[derive(Debug, Clone, Default)]
struct Painter {
    maps: [BTreeMap<u32, Entry>; 4],
    count: usize,
}

impl Painter {
    fn insert(&mut self, len: u8, e: Entry) -> Result<()> {
        let Some(map) = self.maps.get_mut((len as usize).wrapping_sub(1)) else {
            return Ok(());
        };
        if e.lo > e.hi {
            return Ok(());
        }
        // Remove or trim every interval that overlaps [lo, hi].
        let mut hit = Vec::new();
        for (&k, old) in map.range(..=e.hi).rev() {
            if old.hi < e.lo {
                break;
            }
            hit.push(k);
        }
        for k in hit {
            if let Some(old) = map.remove(&k) {
                self.count = self.count.saturating_sub(1);
                if old.lo < e.lo {
                    map.insert(old.lo, Entry { hi: e.lo - 1, ..old });
                    self.count += 1;
                }
                if old.hi > e.hi {
                    map.insert(e.hi + 1, Entry { lo: e.hi + 1, ..old });
                    self.count += 1;
                }
            }
        }
        map.insert(e.lo, e);
        self.count += 1;
        if self.count > MAX_ENTRIES {
            return Err(Error::TooLarge("a CMap"));
        }
        Ok(())
    }

    fn finish(self) -> [Vec<Entry>; 4] {
        self.maps.map(|m| m.into_values().collect())
    }
}

/// A parsed CMap.
#[derive(Debug, Clone, Default)]
pub struct CMap {
    name: Option<String>,
    vertical: bool,
    codespace: Vec<Codespace>,
    cids: [Vec<Entry>; 4],
    notdef: [Vec<Entry>; 4],
    uni: [Vec<Entry>; 4],
    dests: Vec<UniDest>,
    /// Codes are text themselves (`UCS2`, `UTF16`, `UTF32`, `UTF8` CMaps).
    code_text: CodeText,
    /// Built from a predefined CMap's name only, without its data.
    approximate: bool,
}

/// How codes read as text in a Unicode-based predefined CMap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum CodeText {
    #[default]
    None,
    Utf16,
    Utf32,
    Utf8,
}

/// Values collected between a `begin...` and its `end...`.
#[derive(Debug, Clone)]
enum Val {
    Str(Vec<u8>),
    Int(i64),
    Name(Vec<u8>),
    Arr(Vec<Vec<u8>>),
}

fn code_of(b: &[u8]) -> Option<(u32, u8)> {
    if b.is_empty() || b.len() > 4 {
        return None;
    }
    let mut v = 0u32;
    for &x in b {
        v = (v << 8) | x as u32;
    }
    Some((v, b.len() as u8))
}

fn utf16_units(b: &[u8]) -> Vec<u16> {
    b.chunks(2)
        .map(|c| match c {
            [a, b] => u16::from_be_bytes([*a, *b]),
            [a] => *a as u16,
            _ => 0,
        })
        .collect()
}

/// Decodes UTF-16 code units leniently (lone surrogates become U+FFFD).
pub(crate) fn utf16_string(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied()).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

fn dest_text(b: &[u8]) -> String {
    // Destinations are UTF-16BE; a one-byte destination is taken as a code
    // point (written by some producers).
    if b.len() == 1 {
        return char::from(b[0]).to_string();
    }
    utf16_string(&utf16_units(b))
}

impl CMap {
    /// `Identity-H` or `Identity-V`: two-byte codes, CID equal to the code.
    pub fn identity(vertical: bool) -> CMap {
        let mut c = CMap {
            name: Some(if vertical { "Identity-V" } else { "Identity-H" }.to_string()),
            vertical,
            codespace: vec![Codespace {
                len: 2,
                lo: [0; 4],
                hi: [0xFF, 0xFF, 0, 0],
            }],
            ..CMap::default()
        };
        c.cids[1] = vec![Entry {
            lo: 0,
            hi: 0xFFFF,
            base: 0,
            value: 0,
        }];
        c
    }

    /// The CMap for a predefined name. `Identity-H`/`-V` are exact. Other
    /// predefined CMaps are not bundled: the CMap that comes back splits
    /// codes the way the named encoding does and, for `UCS2`, `UTF16`,
    /// `UTF32` and `UTF8` CMaps, reads the codes as text, but maps no CIDs
    /// ([`CMap::is_approximate`] is true). `None` for a name that is not a
    /// known predefined CMap.
    pub fn predefined(name: &str) -> Option<CMap> {
        match name {
            "Identity-H" => return Some(CMap::identity(false)),
            "Identity-V" => return Some(CMap::identity(true)),
            _ => {}
        }
        let vertical = name.ends_with("-V");
        if !(vertical || name.ends_with("-H")) {
            return None;
        }
        let cs = |len: u8, lo: &[u8], hi: &[u8]| {
            let mut c = Codespace {
                len,
                lo: [0; 4],
                hi: [0; 4],
            };
            c.lo[..lo.len()].copy_from_slice(lo);
            c.hi[..hi.len()].copy_from_slice(hi);
            c
        };
        let mut code_text = CodeText::None;
        let codespace = if name.contains("UTF16") {
            code_text = CodeText::Utf16;
            vec![
                cs(2, &[0x00, 0x00], &[0xD7, 0xFF]),
                cs(2, &[0xE0, 0x00], &[0xFF, 0xFF]),
                cs(4, &[0xD8, 0x00, 0xDC, 0x00], &[0xDB, 0xFF, 0xDF, 0xFF]),
            ]
        } else if name.contains("UCS2") {
            code_text = CodeText::Utf16;
            vec![cs(2, &[0, 0], &[0xFF, 0xFF])]
        } else if name.contains("UTF32") {
            code_text = CodeText::Utf32;
            vec![cs(4, &[0, 0, 0, 0], &[0, 0x10, 0xFF, 0xFF])]
        } else if name.contains("UTF8") {
            code_text = CodeText::Utf8;
            vec![
                cs(1, &[0x00], &[0x7F]),
                cs(2, &[0xC2, 0x80], &[0xDF, 0xBF]),
                cs(3, &[0xE0, 0x80, 0x80], &[0xEF, 0xBF, 0xBF]),
                cs(4, &[0xF0, 0x80, 0x80, 0x80], &[0xF4, 0xBF, 0xBF, 0xBF]),
            ]
        } else if name.contains("RKSJ") {
            vec![
                cs(1, &[0x00], &[0x80]),
                cs(1, &[0xA0], &[0xDF]),
                cs(2, &[0x81, 0x40], &[0x9F, 0xFC]),
                cs(2, &[0xE0, 0x40], &[0xFC, 0xFC]),
            ]
        } else if [
            "EUC", "GBK", "GBpc", "GBT", "B5", "KSC", "UHC", "ETen", "HKscs", "CNS", "Johab", "GB-",
        ]
        .iter()
        .any(|w| name.contains(w))
        {
            vec![cs(1, &[0x00], &[0x80]), cs(2, &[0x81, 0x40], &[0xFE, 0xFE])]
        } else {
            vec![cs(2, &[0, 0], &[0xFF, 0xFF])]
        };
        Some(CMap {
            name: Some(name.to_string()),
            vertical,
            codespace,
            code_text,
            approximate: true,
            ..CMap::default()
        })
    }

    /// Parses an embedded CMap. `provider` returns the bytes of a CMap
    /// named by `usecmap` (predefined names are tried first; `None` when it
    /// has no data, in which case the name is ignored).
    pub fn parse(data: &[u8], provider: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<CMap> {
        let mut seen = HashSet::new();
        Self::parse_inner(data, None, provider, &mut seen, 0)
    }

    /// Parses an embedded CMap on top of `parent` (a stream's `/UseCMap`).
    pub fn parse_with_parent(data: &[u8], parent: &CMap, provider: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<CMap> {
        let mut seen = HashSet::new();
        Self::parse_inner(data, Some(parent), provider, &mut seen, 0)
    }

    fn parse_inner(
        data: &[u8],
        parent: Option<&CMap>,
        provider: &dyn Fn(&str) -> Option<Vec<u8>>,
        seen: &mut HashSet<String>,
        depth: usize,
    ) -> Result<CMap> {
        let mut b = Builder::default();
        if let Some(p) = parent {
            b.inherit(p)?;
        }
        let mut lx = Lexer::new(data, 0);
        let mut stack: Vec<Val> = Vec::new();
        let mut section: Option<&'static str> = None;
        let mut steps = 0usize;
        loop {
            steps += 1;
            if steps > 4 * MAX_ENTRIES + 64 {
                return Err(Error::TooLarge("a CMap"));
            }
            let tok = lx.next_tok();
            match tok {
                Tok::Eof => break,
                Tok::Hex(h) => stack.push(Val::Str(decode_hex(h))),
                Tok::Lit(l) => stack.push(Val::Str(decode_literal(l))),
                Tok::Int(i) => stack.push(Val::Int(i)),
                Tok::Real(r) => stack.push(Val::Int(r as i64)),
                Tok::Name(n) => stack.push(Val::Name(decode_name(n))),
                Tok::ArrOpen => {
                    let mut items = Vec::new();
                    loop {
                        match lx.next_tok() {
                            Tok::Hex(h) => items.push(decode_hex(h)),
                            Tok::Lit(l) => items.push(decode_literal(l)),
                            Tok::Name(n) => items.push(decode_name(n)),
                            Tok::ArrClose | Tok::Eof => break,
                            _ => {}
                        }
                        if items.len() > 65_536 {
                            break;
                        }
                    }
                    stack.push(Val::Arr(items));
                }
                Tok::Word(w) => {
                    match w {
                        b"begincodespacerange" => section = Some("codespace"),
                        b"begincidrange" => section = Some("cidrange"),
                        b"begincidchar" => section = Some("cidchar"),
                        b"beginnotdefrange" => section = Some("notdefrange"),
                        b"beginnotdefchar" => section = Some("notdefchar"),
                        b"beginbfrange" => section = Some("bfrange"),
                        b"beginbfchar" => section = Some("bfchar"),
                        b"endcodespacerange" | b"endcidrange" | b"endcidchar" | b"endnotdefrange" | b"endnotdefchar" | b"endbfrange"
                        | b"endbfchar" => {
                            if let Some(s) = section.take() {
                                b.section(s, &stack)?;
                            }
                        }
                        b"usecmap" => {
                            if let Some(Val::Name(n)) = stack.last() {
                                let n = String::from_utf8_lossy(n).into_owned();
                                b.use_cmap(&n, provider, seen, depth)?;
                            }
                        }
                        b"def" => {
                            if let [.., Val::Name(k), v] = stack.as_slice() {
                                match (k.as_slice(), v) {
                                    (b"WMode", Val::Int(m)) => b.vertical = *m == 1,
                                    (b"CMapName", Val::Name(n)) => b.name = Some(String::from_utf8_lossy(n).into_owned()),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                    // Stray keywords inside a section are ignored.
                    if section.is_none() || w.starts_with(b"begin") {
                        stack.clear();
                    }
                }
                _ => {}
            }
            if section.is_none() && stack.len() > 64 {
                stack.drain(..stack.len() - 8);
            }
        }
        Ok(b.finish())
    }

    /// The CMap's name, if it declares one.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// True for vertical writing (`/WMode 1`).
    pub fn is_vertical(&self) -> bool {
        self.vertical
    }

    /// True when this stands in for a predefined CMap whose data is not
    /// bundled (see [`CMap::predefined`]).
    pub fn is_approximate(&self) -> bool {
        self.approximate
    }

    /// True when the codes are text themselves (`UCS2`, `UTF16`, `UTF32`
    /// and `UTF8` predefined CMaps).
    pub fn codes_are_unicode(&self) -> bool {
        self.code_text != CodeText::None
    }

    /// True when the CMap maps nothing.
    pub fn is_empty(&self) -> bool {
        self.cids.iter().all(Vec::is_empty) && self.uni.iter().all(Vec::is_empty) && self.code_text == CodeText::None
    }

    /// The length of codes when there is no codespace: that of the first
    /// mapping, else 2.
    fn default_len(&self) -> usize {
        (0..4)
            .find(|&i| !self.cids[i].is_empty() || !self.uni[i].is_empty())
            .map(|i| i + 1)
            .unwrap_or(2)
    }

    /// Reads one character code at `pos` (ISO 32000-1 §9.7.6.2): bytes are
    /// added one at a time until the code matches a codespace range of that
    /// length. With no match, as many bytes as the shortest range are
    /// taken. Returns the code and its length (at least 1 while bytes
    /// remain, 0 at the end).
    pub fn next_code(&self, bytes: &[u8], pos: usize) -> (u32, usize) {
        let rest = bytes.get(pos..).unwrap_or(&[]);
        if rest.is_empty() {
            return (0, 0);
        }
        if self.codespace.is_empty() {
            let n = self.default_len().min(rest.len());
            return (code_of(&rest[..n]).map(|c| c.0).unwrap_or(0), n);
        }
        let mut code = 0u32;
        for n in 1..=4usize.min(rest.len()) {
            code = (code << 8) | rest[n - 1] as u32;
            let fits = self
                .codespace
                .iter()
                .any(|c| c.len as usize == n && (0..n).all(|i| rest.get(i).is_some_and(|&b| b >= c.lo[i] && b <= c.hi[i])));
            if fits {
                return (code, n);
            }
        }
        let n = self
            .codespace
            .iter()
            .map(|c| c.len as usize)
            .min()
            .unwrap_or(1)
            .clamp(1, rest.len());
        (code_of(&rest[..n]).map(|c| c.0).unwrap_or(0), n)
    }

    fn find(list: &[Entry], code: u32) -> Option<&Entry> {
        let i = list.partition_point(|e| e.lo <= code).checked_sub(1)?;
        list.get(i).filter(|e| e.hi >= code)
    }

    /// The CID of a code of `len` bytes, or `None` when unmapped (callers
    /// use [`CMap::notdef_cid`] or 0 then).
    pub fn cid(&self, code: u32, len: usize) -> Option<u32> {
        let list = self.cids.get(len.wrapping_sub(1))?;
        let e = Self::find(list, code)?;
        e.value.checked_add(code - e.base).or(Some(e.value))
    }

    /// The CID a `notdefrange` gives an unmapped code.
    pub fn notdef_cid(&self, code: u32, len: usize) -> Option<u32> {
        let e = Self::find(self.notdef.get(len.wrapping_sub(1))?, code)?;
        Some(e.value)
    }

    /// The Unicode text of a code. Entries of the code's own length are
    /// searched first, then entries of other lengths with the same value
    /// (ToUnicode maps of simple fonts are sometimes written with
    /// two-byte codes).
    pub fn unicode(&self, code: u32, len: usize) -> Option<String> {
        match self.code_text {
            CodeText::None => {}
            CodeText::Utf16 => {
                let units: Vec<u16> = if len == 4 {
                    vec![(code >> 16) as u16, code as u16]
                } else {
                    vec![code as u16]
                };
                return Some(utf16_string(&units));
            }
            CodeText::Utf32 => return Some(char::from_u32(code).unwrap_or('\u{FFFD}').to_string()),
            CodeText::Utf8 => {
                let bytes = code.to_be_bytes();
                let b = bytes.get(4usize.saturating_sub(len)..).unwrap_or(&[]);
                return Some(String::from_utf8_lossy(b).into_owned());
            }
        }
        let own = len.wrapping_sub(1);
        let found = self
            .uni
            .get(own)
            .and_then(|l| Self::find(l, code))
            .or_else(|| (0..4).filter(|&i| i != own).find_map(|i| Self::find(&self.uni[i], code)))?;
        let offset = code - found.base;
        match self.dests.get(found.value as usize)? {
            UniDest::Incr(units) => {
                let mut u = units.clone();
                if let Some(last) = u.last_mut() {
                    *last = last.wrapping_add(offset as u16);
                }
                Some(utf16_string(&u))
            }
            UniDest::Array(items) => items.get(offset as usize).cloned(),
        }
    }

    /// True when some code of this CMap has a Unicode mapping.
    pub fn has_unicode(&self) -> bool {
        self.code_text != CodeText::None || self.uni.iter().any(|l| !l.is_empty())
    }

    /// True when the single-byte code `code` is a valid one-byte code
    /// (word spacing applies to such a code 32 only).
    pub fn is_single_byte(&self, code: u8) -> bool {
        if self.codespace.is_empty() {
            return self.default_len() == 1;
        }
        self.codespace.iter().any(|c| c.len == 1 && code >= c.lo[0] && code <= c.hi[0])
    }
}

#[derive(Default)]
struct Builder {
    name: Option<String>,
    vertical: bool,
    codespace: Vec<Codespace>,
    cids: Painter,
    notdef: Painter,
    uni: Painter,
    dests: Vec<UniDest>,
    code_text: CodeText,
}

impl Builder {
    fn inherit(&mut self, p: &CMap) -> Result<()> {
        self.vertical = p.vertical;
        self.codespace.extend(p.codespace.iter().copied());
        if p.code_text != CodeText::None {
            self.code_text = p.code_text;
        }
        for (i, list) in p.cids.iter().enumerate() {
            for e in list {
                self.cids.insert(i as u8 + 1, *e)?;
            }
        }
        for (i, list) in p.notdef.iter().enumerate() {
            for e in list {
                self.notdef.insert(i as u8 + 1, *e)?;
            }
        }
        let offset = self.dests.len() as u32;
        self.dests.extend(p.dests.iter().cloned());
        for (i, list) in p.uni.iter().enumerate() {
            for e in list {
                self.uni.insert(
                    i as u8 + 1,
                    Entry {
                        value: e.value + offset,
                        ..*e
                    },
                )?;
            }
        }
        Ok(())
    }

    fn use_cmap(&mut self, name: &str, provider: &dyn Fn(&str) -> Option<Vec<u8>>, seen: &mut HashSet<String>, depth: usize) -> Result<()> {
        if depth >= MAX_USE_DEPTH || !seen.insert(name.to_string()) {
            return Ok(());
        }
        let parent = if let Some(bytes) = provider(name) {
            CMap::parse_inner(&bytes, None, provider, seen, depth + 1)?
        } else if let Some(p) = CMap::predefined(name) {
            p
        } else {
            return Ok(());
        };
        self.inherit(&parent)
    }

    fn section(&mut self, kind: &str, vals: &[Val]) -> Result<()> {
        match kind {
            "codespace" => {
                for pair in vals.chunks(2) {
                    if let [Val::Str(lo), Val::Str(hi)] = pair {
                        if lo.len() == hi.len() && (1..=4).contains(&lo.len()) && self.codespace.len() < 256 {
                            let mut c = Codespace {
                                len: lo.len() as u8,
                                lo: [0; 4],
                                hi: [0; 4],
                            };
                            c.lo[..lo.len()].copy_from_slice(lo);
                            c.hi[..hi.len()].copy_from_slice(hi);
                            self.codespace.push(c);
                        }
                    }
                }
            }
            "cidrange" | "notdefrange" => {
                for t in vals.chunks(3) {
                    if let [Val::Str(lo), Val::Str(hi), Val::Int(cid)] = t {
                        self.cid_range(kind == "notdefrange", lo, hi, *cid)?;
                    }
                }
            }
            "cidchar" | "notdefchar" => {
                for t in vals.chunks(2) {
                    if let [Val::Str(c), Val::Int(cid)] = t {
                        self.cid_range(kind == "notdefchar", c, c, *cid)?;
                    }
                }
            }
            "bfchar" => {
                for t in vals.chunks(2) {
                    let [Val::Str(src), dst] = t else { continue };
                    let Some((code, len)) = code_of(src) else { continue };
                    let units = match dst {
                        Val::Str(d) if d.len() == 1 => vec![d[0] as u16],
                        Val::Str(d) => utf16_units(d),
                        Val::Name(n) => match crate::glyphlist::to_unicode(&String::from_utf8_lossy(n)) {
                            Some(s) => s.encode_utf16().collect(),
                            None => continue,
                        },
                        _ => continue,
                    };
                    self.add_uni(len, code, code, UniDest::Incr(units))?;
                }
            }
            "bfrange" => {
                for t in vals.chunks(3) {
                    let [Val::Str(lo), Val::Str(hi), dst] = t else { continue };
                    let (Some((l, n)), Some((h, m))) = (code_of(lo), code_of(hi)) else {
                        continue;
                    };
                    if n != m || h < l {
                        continue;
                    }
                    let dest = match dst {
                        Val::Str(d) if d.len() == 1 => UniDest::Incr(vec![d[0] as u16]),
                        Val::Str(d) => UniDest::Incr(utf16_units(d)),
                        Val::Arr(items) => {
                            // At most one string per code of the range.
                            let max = (h - l) as usize + 1;
                            UniDest::Array(items.iter().take(max).map(|s| dest_text(s)).collect())
                        }
                        _ => continue,
                    };
                    let hi = match &dest {
                        UniDest::Array(items) if items.is_empty() => continue,
                        UniDest::Array(items) => l + (items.len() as u32 - 1),
                        UniDest::Incr(_) => h,
                    };
                    self.add_uni(n, l, hi, dest)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn cid_range(&mut self, notdef: bool, lo: &[u8], hi: &[u8], cid: i64) -> Result<()> {
        let (Some((l, n)), Some((h, m))) = (code_of(lo), code_of(hi)) else {
            return Ok(());
        };
        if n != m || h < l || !(0..=u32::MAX as i64).contains(&cid) {
            return Ok(());
        }
        let e = Entry {
            lo: l,
            hi: h,
            base: l,
            value: cid as u32,
        };
        if notdef {
            self.notdef.insert(n, e)
        } else {
            self.cids.insert(n, e)
        }
    }

    fn add_uni(&mut self, len: u8, lo: u32, hi: u32, dest: UniDest) -> Result<()> {
        if self.dests.len() >= MAX_ENTRIES {
            return Err(Error::TooLarge("a CMap"));
        }
        let value = self.dests.len() as u32;
        self.dests.push(dest);
        self.uni.insert(len, Entry { lo, hi, base: lo, value })
    }

    fn finish(self) -> CMap {
        CMap {
            name: self.name,
            vertical: self.vertical,
            codespace: self.codespace,
            cids: self.cids.finish(),
            notdef: self.notdef.finish(),
            uni: self.uni.finish(),
            dests: self.dests,
            code_text: self.code_text,
            approximate: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<Vec<u8>> {
        None
    }

    #[test]
    fn identity() {
        let c = CMap::identity(false);
        assert_eq!(c.next_code(&[0x01, 0x02, 0x03], 0), (0x0102, 2));
        assert_eq!(c.next_code(&[0x01, 0x02, 0x03], 2), (0x03, 1));
        assert_eq!(c.next_code(&[0x01], 1), (0, 0));
        assert_eq!(c.cid(0x1234, 2), Some(0x1234));
        assert_eq!(c.cid(0x12, 1), None);
        assert!(CMap::identity(true).is_vertical());
        assert!(!c.is_single_byte(32));
    }

    #[test]
    fn full_cmap() {
        let src = br"%!PS-Adobe-3.0 Resource-CMap
/CIDInit /ProcSet findresource begin 12 dict begin begincmap
/CMapName /Test-H def /WMode 0 def
2 begincodespacerange <00> <80> <8140> <FEFE> endcodespacerange
2 begincidrange <20> <7E> 1 <8140> <817E> 633 endcidrange
1 begincidchar <8150> 7000 endcidchar
1 beginnotdefrange <00> <1F> 99 endnotdefrange
3 beginbfchar <20> <0020> <8150> <D83DDE00> <41> /Aacute endbfchar
2 beginbfrange <61> <63> <0041> <8141> <8143> [<0078> (y) <007A0301>] endbfrange
endcmap CMapName currentdict /CMap defineresource pop end end";
        let c = CMap::parse(src, &none).unwrap();
        assert_eq!(c.name(), Some("Test-H"));
        assert!(!c.is_vertical());
        let s = b"A\x81\x50\x81\x7F\xFF";
        assert_eq!(c.next_code(s, 0), (0x41, 1));
        assert_eq!(c.next_code(s, 1), (0x8150, 2));
        assert_eq!(c.next_code(s, 3), (0x817F, 2));
        assert_eq!(c.next_code(s, 5), (0xFF, 1));
        assert_eq!(c.cid(0x41, 1), Some(0x41 - 0x20 + 1));
        assert_eq!(c.cid(0x8150, 2), Some(7000));
        assert_eq!(c.cid(0x8151, 2), Some(633 + 0x11));
        assert_eq!(c.cid(0x10, 1), None);
        assert_eq!(c.notdef_cid(0x10, 1), Some(99));
        assert_eq!(c.unicode(0x20, 1).as_deref(), Some(" "));
        assert_eq!(c.unicode(0x8150, 2).as_deref(), Some("😀"));
        assert_eq!(c.unicode(0x41, 1).as_deref(), Some("Á"));
        assert_eq!(c.unicode(0x62, 1).as_deref(), Some("B"));
        assert_eq!(c.unicode(0x8142, 2).as_deref(), Some("y"));
        assert_eq!(c.unicode(0x8143, 2).as_deref(), Some("z\u{301}"));
        assert_eq!(c.unicode(0x64, 1), None);
        assert!(c.is_single_byte(32));
        assert!(!c.is_single_byte(0x90));
    }

    #[test]
    fn later_entries_win_and_split() {
        let src = b"1 begincodespacerange <0000> <FFFF> endcodespacerange
            1 begincidrange <0000> <00FF> 1000 endcidrange
            1 begincidrange <0010> <0012> 5 endcidrange";
        let c = CMap::parse(src, &none).unwrap();
        assert_eq!(c.cid(0x000F, 2), Some(1015));
        assert_eq!(c.cid(0x0011, 2), Some(6));
        assert_eq!(c.cid(0x0013, 2), Some(1019));
        assert_eq!(c.cid(0x00FF, 2), Some(1255));
    }

    #[test]
    fn usecmap_and_loops() {
        let provider = |name: &str| -> Option<Vec<u8>> {
            match name {
                "Loop-A" => Some(b"/Loop-B usecmap 1 begincidchar <0001> 11 endcidchar".to_vec()),
                "Loop-B" => Some(b"/Loop-A usecmap 1 begincidchar <0002> 22 endcidchar".to_vec()),
                _ => None,
            }
        };
        let c = CMap::parse(b"/Loop-A usecmap 1 begincidchar <0003> 33 endcidchar", &provider).unwrap();
        assert_eq!(c.cid(1, 2), Some(11));
        assert_eq!(c.cid(2, 2), Some(22));
        assert_eq!(c.cid(3, 2), Some(33));
        let c = CMap::parse(b"/Identity-V usecmap", &none).unwrap();
        assert!(c.is_vertical());
        assert_eq!(c.cid(0x4142, 2), Some(0x4142));
        let c = CMap::parse(b"/Nothing usecmap", &none).unwrap();
        assert!(c.is_empty());
    }

    #[test]
    fn huge_ranges_cost_nothing() {
        let c = CMap::parse(
            b"1 begincidrange <00000000> <FFFFFFFF> 0 endcidrange 1 beginbfrange <0000> <FFFF> <0000> endbfrange",
            &none,
        )
        .unwrap();
        assert_eq!(c.cid(0xFFFF_FFFF, 4), Some(0xFFFF_FFFF));
        assert_eq!(c.unicode(0x0041, 2).as_deref(), Some("A"));
        assert_eq!(c.next_code(b"\x00\x00\x00\x01", 0), (0, 2));
    }

    #[test]
    fn garbage_is_tolerated() {
        for src in [
            &b"begincidrange <00> 1 endcidrange"[..],
            b"beginbfrange <0010> <0001> <0041> endbfrange",
            b"beginbfrange <00> <0001> <0041> endbfrange",
            b"begincodespacerange <0000000000> <FFFFFFFFFF> endcodespacerange",
            b"[[[[ <<>> ) ( } {",
            b"beginbfrange <00> <FF> [] endbfrange",
            b"begincidrange <00> <FF> -5 endcidrange",
        ] {
            let c = CMap::parse(src, &none).unwrap();
            let _ = c.next_code(b"\xFF\xFF", 0);
            let _ = c.unicode(0xFF, 1);
        }
    }

    #[test]
    fn predefined_fallbacks() {
        let c = CMap::predefined("UniJIS-UCS2-H").unwrap();
        assert!(c.is_approximate() && c.codes_are_unicode());
        assert_eq!(c.next_code(&[0x30, 0x42], 0), (0x3042, 2));
        assert_eq!(c.unicode(0x3042, 2).as_deref(), Some("あ"));
        let c = CMap::predefined("UniJIS-UTF32-H").unwrap();
        assert_eq!(c.next_code(&[0, 1, 0xF6, 0x00], 0), (0x1F600, 4));
        assert_eq!(c.unicode(0x1F600, 4).as_deref(), Some("\u{1F600}"));
        let c = CMap::predefined("UniJIS-UTF8-H").unwrap();
        assert_eq!(c.next_code("aあ".as_bytes(), 1), (0xE38182, 3));
        assert_eq!(c.unicode(0xE38182, 3).as_deref(), Some("あ"));
        let c = CMap::predefined("UniGB-UTF16-V").unwrap();
        assert!(c.is_vertical());
        assert_eq!(c.next_code(&[0xD8, 0x3D, 0xDE, 0x00], 0), (0xD83DDE00, 4));
        assert_eq!(c.unicode(0xD83DDE00, 4).as_deref(), Some("\u{1F600}"));
        let c = CMap::predefined("90ms-RKSJ-H").unwrap();
        assert_eq!(c.next_code(b"A\x82\xA0", 0), (0x41, 1));
        assert_eq!(c.next_code(b"A\x82\xA0", 1), (0x82A0, 2));
        assert_eq!(c.cid(0x82A0, 2), None);
        let c = CMap::predefined("UniGB-UTF16-V").unwrap();
        assert!(c.is_vertical());
        assert_eq!(c.next_code(&[0xD8, 0x3D, 0xDE, 0x00], 0), (0xD83D_DE00, 4));
        assert_eq!(c.unicode(0xD83D_DE00, 4).as_deref(), Some("😀"));
        assert!(CMap::predefined("NotACMap").is_none());
    }
}
