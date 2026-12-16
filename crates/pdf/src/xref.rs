//! Cross-reference reading (ISO 32000-1, 7.5.4 to 7.5.8) and the repair scan.

use std::collections::{BTreeMap, HashSet};

use crate::error::{Error, Result};
use crate::filters::{self, Filter, FilterStep};
use crate::lexer::{find, is_regular, is_white, rfind, Lexer, Tok};
use crate::object::{Bytes, Dict, Object};
use crate::parser::{parse_indirect, parse_object};
use crate::Limits;

/// Where an object lives, according to a cross-reference section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    /// Deleted (or never used).
    Free,
    /// At a byte offset, with a generation number.
    Offset { offset: usize, gen: u16 },
    /// Inside an object stream.
    InStream { container: u32, index: u32 },
}

/// The merged result of an xref chain.
pub(crate) struct XrefResult {
    pub entries: BTreeMap<u32, Entry>,
    pub trailer: Dict,
    pub warnings: Vec<String>,
}

/// Finds the offset after the last `startxref`.
pub(crate) fn find_startxref(data: &[u8]) -> Option<usize> {
    let p = rfind(data, b"startxref", data.len())?;
    let mut lx = Lexer::new(data, p + 9);
    match lx.next_tok() {
        Tok::Int(n) if n >= 0 => usize::try_from(n).ok(),
        _ => None,
    }
}

/// Reads the chain of cross-reference sections starting at `startxref`.
pub(crate) fn read_chain(buf: &Bytes, header_offset: usize, limits: &Limits) -> Result<XrefResult> {
    let data: &[u8] = buf;
    let start = find_startxref(data).ok_or_else(|| Error::Damaged("no startxref was found".into()))?;
    let mut entries: BTreeMap<u32, Entry> = BTreeMap::new();
    let mut trailer: Option<Dict> = None;
    let mut warnings = Vec::new();
    let mut visited: HashSet<usize> = HashSet::new();
    let mut next = Some(start);
    let mut sections = 0usize;
    while let Some(off) = next.take() {
        if !visited.insert(off) {
            warnings.push("the cross-reference chain loops back on itself".into());
            break;
        }
        sections += 1;
        if sections > limits.max_xref_sections {
            return Err(Error::TooLarge("the cross-reference chain"));
        }
        let section = read_section(buf, off, limits).or_else(|e| {
            if header_offset > 0 {
                read_section(buf, off + header_offset, limits)
            } else {
                Err(e)
            }
        })?;
        let mut sec_entries = section.entries;
        // Hybrid file: the /XRefStm stream fills what the table leaves free.
        if let Some(xs) = section.trailer.get_int(b"XRefStm") {
            if let Ok(xs) = usize::try_from(xs) {
                match read_section(buf, xs, limits).or_else(|e| {
                    if header_offset > 0 {
                        read_section(buf, xs + header_offset, limits)
                    } else {
                        Err(e)
                    }
                }) {
                    Ok(stream_sec) => {
                        for (num, e) in stream_sec.entries {
                            match sec_entries.get(&num) {
                                None | Some(Entry::Free) => {
                                    sec_entries.insert(num, e);
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(_) => warnings.push("the hybrid cross-reference stream could not be read".into()),
                }
            }
        }
        for (num, e) in sec_entries {
            entries.entry(num).or_insert(e);
            if entries.len() > limits.max_objects {
                return Err(Error::TooLarge("the number of objects"));
            }
        }
        next = section.trailer.get_int(b"Prev").and_then(|p| usize::try_from(p).ok());
        match trailer.as_mut() {
            None => trailer = Some(section.trailer),
            Some(t) => {
                // Older trailers fill keys the newest one lacks.
                for (k, v) in section.trailer.iter() {
                    if !t.contains(k.as_bytes()) && !matches!(k.as_bytes(), b"Prev" | b"XRefStm") {
                        t.set(k.clone(), v.clone());
                    }
                }
            }
        }
    }
    let mut trailer = trailer.ok_or_else(|| Error::Damaged("no trailer was found".into()))?;
    for k in [
        &b"Prev"[..],
        b"XRefStm",
        b"Type",
        b"W",
        b"Index",
        b"Filter",
        b"DecodeParms",
        b"Length",
        b"DL",
    ] {
        trailer.remove(k);
    }
    entries.remove(&0);
    Ok(XrefResult {
        entries,
        trailer,
        warnings,
    })
}

struct Section {
    entries: BTreeMap<u32, Entry>,
    trailer: Dict,
}

fn read_section(buf: &Bytes, off: usize, limits: &Limits) -> Result<Section> {
    let data: &[u8] = buf;
    if off >= data.len() {
        return Err(Error::Damaged("the cross-reference offset is past the end of the file".into()));
    }
    let mut lx = Lexer::new(data, off);
    match lx.next_tok() {
        Tok::Word(b"xref") => read_table(&mut lx, limits),
        Tok::Int(_) => read_xref_stream(buf, off, limits),
        _ => Err(Error::Damaged("no cross-reference section at the given offset".into())),
    }
}

fn read_table(lx: &mut Lexer<'_>, limits: &Limits) -> Result<Section> {
    let mut entries = BTreeMap::new();
    let mut first_subsection = true;
    loop {
        let save = lx.pos;
        match lx.next_tok() {
            Tok::Word(b"trailer") => break,
            Tok::Int(start) => {
                let Tok::Int(count) = lx.next_tok() else {
                    return Err(Error::Damaged("a cross-reference subsection header is broken".into()));
                };
                if start < 0 || count < 0 {
                    return Err(Error::Damaged("a cross-reference subsection has negative numbers".into()));
                }
                let mut start = start as u64;
                let mut k: u64 = 0;
                while k < count as u64 {
                    let s = lx.pos;
                    let (Tok::Int(o), Tok::Int(g), Tok::Word(kind)) = (lx.next_tok(), lx.next_tok(), lx.next_tok()) else {
                        lx.pos = s;
                        break;
                    };
                    // Off-by-one writers start at 1 although the list
                    // begins with the free-list head "0000000000 65535 f".
                    if first_subsection && k == 0 && start == 1 && kind == b"f" && g == 65535 {
                        start = 0;
                    }
                    let num = start + k;
                    k += 1;
                    let Ok(num) = u32::try_from(num) else {
                        continue;
                    };
                    let entry = match kind {
                        b"n" if o > 0 => Entry::Offset {
                            offset: o as usize,
                            gen: g.clamp(0, 65535) as u16,
                        },
                        b"n" | b"f" => Entry::Free,
                        _ => {
                            lx.pos = s;
                            break;
                        }
                    };
                    entries.entry(num).or_insert(entry);
                    if entries.len() > limits.max_objects {
                        return Err(Error::TooLarge("the number of objects"));
                    }
                }
                first_subsection = false;
            }
            _ => {
                // Junk: look for the trailer keyword further on.
                lx.pos = save;
                let p = find(lx.data, b"trailer", save).ok_or_else(|| Error::Damaged("the cross-reference table has no trailer".into()))?;
                lx.pos = p + 7;
                break;
            }
        }
    }
    let trailer = match parse_object(lx, limits.max_depth)? {
        Object::Dict(d) => d,
        _ => return Err(Error::Damaged("the trailer is not a dictionary".into())),
    };
    Ok(Section { entries, trailer })
}

fn read_xref_stream(buf: &Bytes, off: usize, limits: &Limits) -> Result<Section> {
    let ind = parse_indirect(buf, off, limits.max_depth, &|_| None)?;
    let Object::Stream(s) = ind.obj else {
        return Err(Error::Damaged("the cross-reference stream is not a stream".into()));
    };
    let entries = xref_stream_entries(&s.dict, &s.data, limits)?;
    Ok(Section { entries, trailer: s.dict })
}

/// Decodes the entries of an xref stream.
pub(crate) fn xref_stream_entries(dict: &Dict, raw: &[u8], limits: &Limits) -> Result<BTreeMap<u32, Entry>> {
    let w: Vec<usize> = dict
        .get(b"W")
        .and_then(Object::as_array)
        .ok_or_else(|| Error::Damaged("the cross-reference stream has no /W".into()))?
        .iter()
        .map(|o| o.as_int().and_then(|v| usize::try_from(v).ok()).filter(|&v| v <= 8))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Error::Damaged("the cross-reference stream's /W is invalid".into()))?;
    if w.len() < 3 {
        return Err(Error::Damaged("the cross-reference stream's /W is too short".into()));
    }
    let row: usize = w.iter().sum();
    if row == 0 {
        return Err(Error::Damaged("the cross-reference stream's entries have no width".into()));
    }
    let steps = steps_direct(dict);
    let data = filters::decode(raw, &steps, limits.max_decoded)?;
    if !data.remaining.is_empty() {
        return Err(Error::Damaged("the cross-reference stream uses an image filter".into()));
    }
    let data = data.data;
    let size = dict.get_int(b"Size").unwrap_or(0).max(0);
    let index: Vec<(i64, i64)> = match dict.get(b"Index").and_then(Object::as_array) {
        Some(a) => a.chunks_exact(2).filter_map(|p| Some((p[0].as_int()?, p[1].as_int()?))).collect(),
        None => vec![(0, size)],
    };
    let mut entries = BTreeMap::new();
    let mut pos = 0usize;
    let read = |pos: usize, width: usize| -> u64 {
        data.get(pos..pos + width)
            .map(|b| b.iter().fold(0u64, |a, &x| (a << 8) | x as u64))
            .unwrap_or(0)
    };
    'outer: for (start, count) in index {
        if start < 0 || count < 0 {
            continue;
        }
        for k in 0..count {
            if pos + row > data.len() {
                break 'outer;
            }
            let ty = if w[0] == 0 { 1 } else { read(pos, w[0]) };
            let f2 = read(pos + w[0], w[1]);
            let f3 = read(pos + w[0] + w[1], w[2]);
            pos += row;
            let Ok(num) = u32::try_from(start + k) else {
                continue;
            };
            let e = match ty {
                0 => Entry::Free,
                1 => match usize::try_from(f2) {
                    Ok(o) if o > 0 => Entry::Offset {
                        offset: o,
                        gen: f3.min(65535) as u16,
                    },
                    _ => Entry::Free,
                },
                2 => match (u32::try_from(f2), u32::try_from(f3)) {
                    (Ok(c), Ok(i)) => Entry::InStream { container: c, index: i },
                    _ => continue,
                },
                _ => continue,
            };
            entries.entry(num).or_insert(e);
            if entries.len() > limits.max_objects {
                return Err(Error::TooLarge("the number of objects"));
            }
        }
    }
    Ok(entries)
}

/// Filter steps from a dictionary whose entries are all direct.
pub(crate) fn steps_direct(dict: &Dict) -> Vec<FilterStep> {
    let names: Vec<&[u8]> = match dict.get(b"Filter") {
        Some(Object::Name(n)) => vec![&n.0],
        Some(Object::Array(a)) => a.iter().filter_map(Object::as_name).collect(),
        _ => vec![],
    };
    let parms: Vec<Option<Dict>> = match dict.get(b"DecodeParms").or_else(|| dict.get(b"DP")) {
        Some(Object::Dict(d)) => vec![Some(d.clone())],
        Some(Object::Array(a)) => a.iter().map(|o| o.as_dict().cloned()).collect(),
        _ => vec![],
    };
    names
        .into_iter()
        .enumerate()
        .map(|(i, n)| FilterStep {
            filter: Filter::from_name(n),
            params: parms.get(i).cloned().flatten(),
        })
        .collect()
}

/// What a whole-file scan finds.
pub(crate) struct Scan {
    /// Object number to (offset, generation); later definitions win.
    pub objects: BTreeMap<u32, (usize, u16)>,
    /// Trailer dictionaries and xref-stream dictionaries, in file order.
    pub trailers: Vec<Dict>,
    /// Object numbers of object streams.
    pub objstms: Vec<u32>,
}

/// Scans the whole file for `n g obj` headers and trailers.
pub(crate) fn scan(buf: &Bytes, limits: &Limits) -> Scan {
    let data: &[u8] = buf;
    let mut objects = BTreeMap::new();
    let mut trailers = Vec::new();
    let mut objstms = Vec::new();
    let mut pos = 0usize;
    // Trailers are found in a separate pass so that one inside a skipped
    // stream (an attached PDF) does not count, the same as objects.
    let mut skip_ranges: Vec<(usize, usize)> = Vec::new();
    while let Some(p) = find(data, b"obj", pos) {
        pos = p + 3;
        if data.get(p + 3).is_some_and(|&c| is_regular(c)) {
            continue;
        }
        let Some((num, gen, start)) = header_before(data, p) else {
            continue;
        };
        match parse_indirect(buf, start, limits.max_depth, &|_| None) {
            Ok(ind) if ind.id.num == num => {
                if let Object::Stream(s) = &ind.obj {
                    if s.dict.has_type(b"XRef") {
                        trailers.push((start, s.dict.clone()));
                    } else if s.dict.has_type(b"ObjStm") {
                        objstms.push(num);
                    }
                    skip_ranges.push((start, ind.end));
                    pos = pos.max(ind.end);
                }
                if num > 0 {
                    objects.insert(num, (start, gen));
                }
                if objects.len() > limits.max_objects {
                    break;
                }
            }
            _ => {}
        }
    }
    let mut tpos = 0usize;
    while let Some(p) = find(data, b"trailer", tpos) {
        tpos = p + 7;
        if skip_ranges.iter().any(|&(s, e)| p > s && p < e) {
            continue;
        }
        let mut lx = Lexer::new(data, p + 7);
        if let Ok(Object::Dict(d)) = parse_object(&mut lx, limits.max_depth) {
            trailers.push((p, d));
        }
    }
    trailers.sort_by_key(|(p, _)| *p);
    Scan {
        objects,
        trailers: trailers.into_iter().map(|(_, d)| d).collect(),
        objstms,
    }
}

/// For "obj" at `p`, reads "num gen " backwards. Returns (num, gen, start).
fn header_before(data: &[u8], p: usize) -> Option<(u32, u16, usize)> {
    let mut i = p;
    let ws_end = i;
    while i > 0 && is_white(data[i - 1]) {
        i -= 1;
    }
    if i == ws_end {
        return None;
    }
    let gen_end = i;
    while i > 0 && data[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == gen_end || gen_end - i > 5 {
        return None;
    }
    let gen: u32 = std::str::from_utf8(&data[i..gen_end]).ok()?.parse().ok()?;
    let ws2 = i;
    while i > 0 && is_white(data[i - 1]) {
        i -= 1;
    }
    if i == ws2 {
        return None;
    }
    let num_end = i;
    while i > 0 && data[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == num_end || num_end - i > 10 {
        return None;
    }
    if i > 0 && is_regular(data[i - 1]) {
        return None;
    }
    let num: u32 = std::str::from_utf8(&data[i..num_end]).ok()?.parse().ok()?;
    Some((num, u16::try_from(gen).ok()?, i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_detection() {
        let d = b"xx\n12 0 obj";
        assert_eq!(header_before(d, 8), Some((12, 0, 3)));
        assert_eq!(header_before(b"a12 0 obj", 6), None);
        assert_eq!(header_before(b"12 0obj", 4), None);
        assert_eq!(header_before(b"0 obj", 2), None);
    }

    #[test]
    fn startxref() {
        assert_eq!(find_startxref(b"... startxref\n1234\n%%EOF"), Some(1234));
        assert_eq!(find_startxref(b"startxref 1 startxref\r\n99 %%EOF"), Some(99));
        assert_eq!(find_startxref(b"startxref -5"), None);
    }

    #[test]
    fn table_off_by_one() {
        let src = b"xref\n1 3\n0000000000 65535 f \n0000000010 00000 n \n0000000020 00000 n \ntrailer << /Size 3 >>";
        let mut lx = Lexer::new(src, 4);
        let s = read_table(&mut lx, &Limits::default()).unwrap();
        assert_eq!(s.entries.get(&1), Some(&Entry::Offset { offset: 10, gen: 0 }));
        assert_eq!(s.entries.get(&2), Some(&Entry::Offset { offset: 20, gen: 0 }));
    }

    #[test]
    fn zero_width_xref_stream_rejected() {
        let mut d = Dict::new();
        d.set("W", Object::Array(vec![Object::Int(0), Object::Int(0), Object::Int(0)]));
        d.set("Size", 1_000_000_000);
        assert!(xref_stream_entries(&d, &[], &Limits::default()).is_err());
        d.set("W", Object::Array(vec![Object::Int(1), Object::Int(2), Object::Int(1)]));
        // Claims a billion entries but has data for two.
        let e = xref_stream_entries(&d, &[1, 0, 10, 0, 2, 0, 5, 3], &Limits::default()).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e.get(&1), Some(&Entry::InStream { container: 5, index: 3 }));
    }
}
