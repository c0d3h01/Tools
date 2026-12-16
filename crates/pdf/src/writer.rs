//! Writing a whole document (ISO 32000-1, 7.5): garbage collection,
//! renumbering, stream recompression, object streams and xref streams.

use std::collections::{HashMap, VecDeque};

use crate::crypt::{Encryption, Encryptor};
use crate::error::{Error, Result};
use crate::filters::{self, Filter, FilterStep};
use crate::hash::Hash128;
use crate::object::{Dict, ObjRef, Object, PdfString, Stream};
use crate::serialize::{write_dict, write_object};
use crate::Document;

/// What to do with object streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObjectStreams {
    /// Write every object on its own, with a classic cross-reference table.
    Disable,
    /// Keep objects that were in object streams in object streams, grouped
    /// as in the source.
    Preserve,
    /// Pack every object that may go in an object stream (100 per stream)
    /// and write a cross-reference stream.
    #[default]
    Generate,
}

/// How far to decode streams before writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DecodeLevel {
    /// Leave filters as they are.
    #[default]
    None,
    /// Remove LZW, ASCII hex/85, run-length and Flate (with predictors);
    /// with `compress_streams` the result is stored as plain Flate.
    Generalized,
}

/// Options for [`Document::save`].
#[derive(Debug, Clone)]
pub struct SaveOptions {
    /// Object stream handling.
    pub object_streams: ObjectStreams,
    /// Flate-compress streams that have no filter (XMP metadata excepted).
    pub compress_streams: bool,
    /// Stream decoding level.
    pub decode_level: DecodeLevel,
    /// Re-deflate Flate streams; kept only when smaller.
    pub recompress_flate: bool,
    /// Flate level, 1 to 9.
    pub compression_level: u8,
    /// Lowest header version to write (raised to 1.5 when object or xref
    /// streams are used).
    pub min_version: Option<(u8, u8)>,
    /// Encrypt the output (AES-256 or AES-128). `None` writes it
    /// unencrypted, also when the source was encrypted.
    pub encryption: Option<Encryption>,
}

impl Default for SaveOptions {
    fn default() -> Self {
        SaveOptions {
            object_streams: ObjectStreams::Generate,
            compress_streams: true,
            decode_level: DecodeLevel::None,
            recompress_flate: false,
            compression_level: 6,
            min_version: None,
            encryption: None,
        }
    }
}

impl SaveOptions {
    /// The settings of the repair tool: generate object streams, compress
    /// streams, generalized decode level, recompress Flate at level 9.
    pub fn repair() -> Self {
        SaveOptions {
            object_streams: ObjectStreams::Generate,
            compress_streams: true,
            decode_level: DecodeLevel::Generalized,
            recompress_flate: true,
            compression_level: 9,
            min_version: None,
            encryption: None,
        }
    }

    /// Plain output: no object streams, streams unchanged.
    pub fn plain() -> Self {
        SaveOptions {
            object_streams: ObjectStreams::Disable,
            compress_streams: false,
            decode_level: DecodeLevel::None,
            recompress_flate: false,
            compression_level: 6,
            min_version: None,
            encryption: None,
        }
    }
}

/// Calls `f` on references inside `o` in writing order, skipping a stream's
/// `/Length` (it is always written direct).
pub(crate) fn refs_in_order(o: &Object, f: &mut impl FnMut(ObjRef)) {
    match o {
        Object::Stream(s) => {
            for (k, v) in s.dict.iter() {
                if k.as_bytes() != b"Length" {
                    v.for_each_ref(f);
                }
            }
        }
        other => other.for_each_ref(f),
    }
}

const PER_OBJSTM: usize = 100;

impl Document {
    /// Writes the whole document: only objects reachable from the trailer,
    /// renumbered from 1, deterministically (the same document and options
    /// always give the same bytes).
    pub fn save(&self, opts: &SaveOptions) -> Result<Vec<u8>> {
        let root = self
            .trailer
            .get(b"Root")
            .and_then(Object::as_ref)
            .ok_or_else(|| Error::Damaged("the document has no catalog".into()))?;
        // Embedded fonts are generated now, from the glyphs used so far.
        let generated: HashMap<u32, Object> = self.font_objects()?.into_iter().map(|(r, o)| (r.num, o)).collect();
        let get = |r: ObjRef| -> Result<&Object> {
            match generated.get(&r.num) {
                Some(o) => Ok(o),
                None => self.get(r),
            }
        };
        get(root)?;

        // 1. Breadth-first walk; the visit order is the new numbering.
        let mut order: Vec<ObjRef> = Vec::new();
        let mut newnum: HashMap<u32, u32> = HashMap::new();
        let mut queue: VecDeque<ObjRef> = VecDeque::new();
        let mut info_direct: Option<Dict> = None;
        queue.push_back(root);
        match self.trailer.get(b"Info") {
            Some(Object::Ref(r)) => queue.push_back(*r),
            Some(Object::Dict(d)) => {
                Object::Dict(d.clone()).for_each_ref(&mut |r| queue.push_back(r));
                info_direct = Some(d.clone());
            }
            _ => {}
        }
        while let Some(r) = queue.pop_front() {
            if newnum.contains_key(&r.num) {
                continue;
            }
            let Ok(o) = get(r) else { continue };
            let n = u32::try_from(order.len() + 1).map_err(|_| Error::TooLarge("the number of objects"))?;
            newnum.insert(r.num, n);
            order.push(r);
            refs_in_order(o, &mut |x| {
                if !newnum.contains_key(&x.num) {
                    queue.push_back(x);
                }
            });
        }
        let mut map = |r: ObjRef| newnum.get(&r.num).map(|&n| ObjRef::new(n, 0));

        // 2. Decide which objects go into object streams.
        let in_objstm = |r: &ObjRef, o: &Object| -> bool {
            if matches!(o, Object::Stream(_)) {
                return false;
            }
            match opts.object_streams {
                ObjectStreams::Disable => false,
                ObjectStreams::Generate => true,
                ObjectStreams::Preserve => self.source_container(r.num).is_some(),
            }
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut group_of: HashMap<u32, usize> = HashMap::new();
        for (i, r) in order.iter().enumerate() {
            let Ok(o) = get(*r) else { continue };
            if !in_objstm(r, o) {
                continue;
            }
            match opts.object_streams {
                ObjectStreams::Preserve => {
                    let c = self.source_container(r.num).unwrap_or(0);
                    let g = *group_of.entry(c).or_insert_with(|| {
                        groups.push(Vec::new());
                        groups.len() - 1
                    });
                    groups[g].push(i);
                }
                _ => {
                    if groups.last().is_none_or(|g| g.len() >= PER_OBJSTM) {
                        groups.push(Vec::new());
                    }
                    if let Some(g) = groups.last_mut() {
                        g.push(i);
                    }
                }
            }
        }
        let use_xref_stream = !groups.is_empty() || opts.object_streams == ObjectStreams::Generate;

        // Encryption needs the first file identifier before anything is written.
        let source_id = self.id().map(|(a, _)| a).filter(|a| !a.is_empty());
        let mut enc: Option<Encryptor> = None;
        let mut first_id_fixed: Option<Vec<u8>> = None;
        if let Some(e) = &opts.encryption {
            let (x, id0) = Encryptor::new(e, source_id.clone())?;
            enc = Some(x);
            first_id_fixed = Some(id0);
        }

        // 3. Header.
        let mut version = self.version();
        if let Some(e) = &enc {
            version = version.max(e.min_version);
        }
        if let Some(v) = opts.min_version {
            version = version.max(v);
        }
        if use_xref_stream {
            version = version.max((1, 5));
        }
        let mut out = {
            let mut v = format!("%PDF-{}.{}\n", version.0, version.1).into_bytes();
            v.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
            v
        };

        // Info written direct in the source becomes an object of its own.
        let info_num = match (&info_direct, self.trailer.get(b"Info")) {
            (Some(_), _) => Some(order.len() as u32 + 1),
            (None, Some(Object::Ref(r))) => newnum.get(&r.num).copied(),
            _ => None,
        };
        let extra_info = usize::from(info_direct.is_some());

        // Entries: index = object number.
        #[derive(Clone, Copy)]
        enum XEntry {
            Free,
            At(usize),
            In(u32, u32),
        }
        let objstm_base = order.len() as u32 + 1 + extra_info as u32;
        let encrypt_num = objstm_base as usize + groups.len();
        let total_objs = order.len() + extra_info + groups.len() + usize::from(enc.is_some());
        let mut xentries = vec![XEntry::Free; total_objs + 1];
        for (gi, g) in groups.iter().enumerate() {
            for (k, &i) in g.iter().enumerate() {
                if let Some(e) = xentries.get_mut(i + 1) {
                    *e = XEntry::In(objstm_base + gi as u32, k as u32);
                }
            }
        }

        // 4. Plain objects.
        let mut body_hash = Hash128::new();
        let mut buf = Vec::new();
        for (i, r) in order.iter().enumerate() {
            let num = i as u32 + 1;
            if matches!(xentries.get(num as usize), Some(XEntry::In(..))) {
                continue;
            }
            let o = get(*r).unwrap_or(&crate::object::NULL);
            let start = out.len();
            out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
            match o {
                Object::Stream(s) => {
                    let (mut dict, mut data) = self.prepare_stream(s, opts);
                    if let Some(e) = enc.as_mut() {
                        if !e.skips_stream(&dict) {
                            data = e.encrypt(num, &data);
                            dict.set("Length", data.len());
                        }
                        e.encrypt_dict_strings(num, &mut dict);
                    }
                    buf.clear();
                    write_dict(&mut buf, &dict, &mut map);
                    out.extend_from_slice(&buf);
                    out.extend_from_slice(b"\nstream\n");
                    out.extend_from_slice(&data);
                    out.extend_from_slice(b"\nendstream");
                }
                other => match enc.as_mut() {
                    Some(e) => write_object(&mut out, &e.encrypt_strings(num, other), &mut map),
                    None => write_object(&mut out, other, &mut map),
                },
            }
            out.extend_from_slice(b"\nendobj\n");
            body_hash.update(&out[start..]);
            xentries[num as usize] = XEntry::At(start);
        }
        if let Some(d) = &info_direct {
            let num = order.len() + 1;
            let start = out.len();
            out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
            let mut d = d.clone();
            if let Some(e) = enc.as_mut() {
                e.encrypt_dict_strings(num as u32, &mut d);
            }
            write_dict(&mut out, &d, &mut map);
            out.extend_from_slice(b"\nendobj\n");
            body_hash.update(&out[start..]);
            xentries[num] = XEntry::At(start);
        }

        // 5. Object streams.
        for (gi, g) in groups.iter().enumerate() {
            let num = objstm_base + gi as u32;
            let mut header = Vec::new();
            let mut body = Vec::new();
            for &i in g {
                let Some(r) = order.get(i) else { continue };
                let o = get(*r).unwrap_or(&crate::object::NULL);
                header.extend_from_slice(format!("{} {} ", i + 1, body.len()).as_bytes());
                write_object(&mut body, o, &mut map);
                body.push(b'\n');
            }
            header.push(b'\n');
            let first = header.len();
            header.extend_from_slice(&body);
            let mut z = filters::flate_encode(&header, opts.compression_level);
            if let Some(e) = enc.as_mut() {
                z = e.encrypt(num, &z);
            }
            let mut d = Dict::new();
            d.set("Type", Object::name("ObjStm"));
            d.set("N", g.len());
            d.set("First", first);
            d.set("Filter", Object::name("FlateDecode"));
            d.set("Length", z.len());
            let start = out.len();
            out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
            write_dict(&mut out, &d, &mut |r| Some(r));
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(&z);
            out.extend_from_slice(b"\nendstream\nendobj\n");
            body_hash.update(&out[start..]);
            if let Some(e) = xentries.get_mut(num as usize) {
                *e = XEntry::At(start);
            }
        }

        // The encryption dictionary, never encrypted itself.
        if let Some(e) = &enc {
            let start = out.len();
            out.extend_from_slice(format!("{encrypt_num} 0 obj\n").as_bytes());
            write_dict(&mut out, &e.dict, &mut |r| Some(r));
            out.extend_from_slice(b"\nendobj\n");
            body_hash.update(&out[start..]);
            if let Some(x) = xentries.get_mut(encrypt_num) {
                *x = XEntry::At(start);
            }
        }

        // 6. Trailer values.
        let digest = body_hash.finish().to_vec();
        let first_id = first_id_fixed.or(source_id).unwrap_or_else(|| digest.clone());
        let id = Object::Array(vec![
            Object::String(PdfString::hex(first_id)),
            Object::String(PdfString::hex(digest)),
        ]);
        let root_new = map(root).ok_or_else(|| Error::Damaged("the catalog could not be written".into()))?;
        let mut trailer = Dict::new();
        trailer.set("Root", root_new);
        if let Some(n) = info_num {
            trailer.set("Info", ObjRef::new(n, 0));
        }
        trailer.set("ID", id);
        if enc.is_some() {
            trailer.set("Encrypt", ObjRef::new(encrypt_num as u32, 0));
        }

        // 7. Cross-reference data.
        if use_xref_stream {
            let xref_num = total_objs + 1;
            let xref_off = out.len();
            xentries.push(XEntry::At(xref_off));
            let size = xentries.len();
            let max_field = xentries
                .iter()
                .map(|e| match e {
                    XEntry::At(o) => *o as u64,
                    XEntry::In(c, _) => *c as u64,
                    XEntry::Free => 0,
                })
                .max()
                .unwrap_or(0);
            let w1 = (1..=8).find(|&b| b == 8 || max_field < (1u64 << (8 * b))).unwrap_or(8);
            let row = 1 + w1 + 2;
            let mut raw = Vec::with_capacity(size * row);
            for (n, e) in xentries.iter().enumerate() {
                let (t, f2, f3): (u8, u64, u16) = match e {
                    XEntry::Free if n == 0 => (0, 0, 65535),
                    XEntry::Free => (0, 0, 0),
                    XEntry::At(o) => (1, *o as u64, 0),
                    XEntry::In(c, i) => (2, *c as u64, *i as u16),
                };
                raw.push(t);
                raw.extend_from_slice(&f2.to_be_bytes()[8 - w1..]);
                raw.extend_from_slice(&f3.to_be_bytes());
            }
            let (z, parms) = filters::flate_encode_png_up(&raw, 1, 8, row, opts.compression_level)?;
            let mut d = Dict::new();
            d.set("Type", Object::name("XRef"));
            d.set("Size", size);
            d.set("W", Object::Array(vec![Object::Int(1), Object::from(w1), Object::Int(2)]));
            for (k, v) in trailer.iter() {
                d.set(k.clone(), v.clone());
            }
            d.set("Filter", Object::name("FlateDecode"));
            d.set("DecodeParms", Object::Dict(parms));
            d.set("Length", z.len());
            out.extend_from_slice(format!("{xref_num} 0 obj\n").as_bytes());
            write_dict(&mut out, &d, &mut |r| Some(r));
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(&z);
            out.extend_from_slice(b"\nendstream\nendobj\n");
            out.extend_from_slice(format!("startxref\n{xref_off}\n%%EOF\n").as_bytes());
        } else {
            let xref_off = out.len();
            out.extend_from_slice(format!("xref\n0 {}\n", xentries.len()).as_bytes());
            for (n, e) in xentries.iter().enumerate() {
                let line = match e {
                    XEntry::At(o) => format!("{o:010} 00000 n\r\n"),
                    _ if n == 0 => "0000000000 65535 f\r\n".to_string(),
                    _ => "0000000000 00000 f\r\n".to_string(),
                };
                out.extend_from_slice(line.as_bytes());
            }
            trailer.set("Size", xentries.len());
            out.extend_from_slice(b"trailer\n");
            write_dict(&mut out, &trailer, &mut |r| Some(r));
            out.extend_from_slice(format!("\nstartxref\n{xref_off}\n%%EOF\n").as_bytes());
        }
        Ok(out)
    }

    /// The dictionary and data to write for a stream, after the options'
    /// transformations. Anything that fails keeps the original bytes.
    fn prepare_stream(&self, s: &Stream, opts: &SaveOptions) -> (Dict, Vec<u8>) {
        let mut dict = s.dict.clone();
        dict.remove(b"DL");
        let original: &[u8] = &s.data;
        let steps = self.filter_steps(&s.dict);
        let mut result: Option<(Vec<u8>, Vec<FilterStep>)> = None;
        let is_metadata = self.resolve(dict.get(b"Type").unwrap_or(&crate::object::NULL)).as_name() == Some(b"Metadata");
        let level = opts.compression_level.clamp(1, 9);

        if opts.decode_level == DecodeLevel::Generalized && !steps.is_empty() && steps.iter().all(|s| s.filter.is_generalized()) {
            if let Ok(d) = filters::decode(original, &steps, self.limits.max_decoded) {
                let flate_only = steps.iter().all(|s| s.filter == Filter::Flate);
                let (data, new_steps) = if opts.compress_streams && !is_metadata {
                    (
                        filters::flate_encode(&d.data, level),
                        vec![FilterStep {
                            filter: Filter::Flate,
                            params: None,
                        }],
                    )
                } else {
                    (d.data, vec![])
                };
                // Removing a predictor can make data larger; keep the
                // original Flate data then.
                if !(flate_only && data.len() > original.len()) {
                    result = Some((data, new_steps));
                }
            }
        } else if opts.recompress_flate && steps.len() == 1 && steps[0].filter == Filter::Flate {
            if let Ok(inflated) = filters::decode_one(original, &Filter::Flate, None, self.limits.max_decoded) {
                let z = filters::flate_encode(&inflated, level);
                if z.len() < original.len() {
                    result = Some((z, steps.clone()));
                }
            }
        } else if opts.compress_streams && steps.is_empty() && !is_metadata && original.len() > 32 {
            let z = filters::flate_encode(original, level);
            if z.len() < original.len() {
                result = Some((
                    z,
                    vec![FilterStep {
                        filter: Filter::Flate,
                        params: None,
                    }],
                ));
            }
        }

        let data = match result {
            Some((data, new_steps)) => {
                let (f, p) = filters::filter_entries(&new_steps);
                dict.remove(b"Filter");
                dict.remove(b"DecodeParms");
                dict.remove(b"DP");
                if let Some(f) = f {
                    dict.set("Filter", f);
                }
                if let Some(p) = p {
                    dict.set("DecodeParms", p);
                }
                data
            }
            None => original.to_vec(),
        };
        dict.set("Length", data.len());
        (dict, data)
    }
}
