//! Copying pages and objects between documents, and turning pages into
//! Form XObjects (ISO 32000-1, 8.10).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::geometry::Rect;
use crate::object::{Dict, ObjRef, Object, Stream};
use crate::pages::{Inherited, INHERITABLE};
use crate::Document;

/// A page turned into a Form XObject.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormXObject {
    /// The form XObject.
    pub r: ObjRef,
    /// Its `/BBox`: the page's crop box, in the page's own coordinates.
    pub bbox: Rect,
    /// The source page's `/Rotate` (the form itself is not rotated).
    pub rotate: i32,
}

/// Copies objects from one document into another, sharing every object it
/// has already copied (fonts and images used by several pages are copied
/// once). Use one importer per source document.
pub struct Importer<'s> {
    src: &'s Document,
    map: HashMap<u32, ObjRef>,
    queue: Vec<ObjRef>,
    /// Source pages with their inherited attributes.
    pages: Vec<(ObjRef, Inherited)>,
    /// Page-tree objects of the source (pages and nodes).
    tree: HashSet<u32>,
    /// Source pages being copied (references to other pages become null).
    allowed: HashSet<u32>,
    /// The source's embedded-font objects not yet written into it (see
    /// [`Document::finish_fonts`]), read in place of its placeholders.
    generated: Arc<HashMap<u32, Object>>,
}

impl<'s> Importer<'s> {
    /// An importer reading from `src`.
    pub fn new(src: &'s Document) -> Result<Self> {
        let (pages, nodes) = src.walk_pages()?;
        let mut tree = nodes;
        tree.extend(pages.iter().map(|(r, _)| r.num));
        let generated = src.font_objects()?.into_iter().map(|(r, o)| (r.num, o)).collect();
        Ok(Importer {
            src,
            map: HashMap::new(),
            queue: Vec::new(),
            pages,
            tree,
            allowed: HashSet::new(),
            generated: Arc::new(generated),
        })
    }

    /// The source document.
    pub fn source(&self) -> &'s Document {
        self.src
    }

    /// Source object number to destination reference, for everything copied
    /// so far (useful for remapping outlines and form fields later).
    pub fn map(&self) -> &HashMap<u32, ObjRef> {
        &self.map
    }

    /// Number of pages in the source.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Copies source pages (0-based indexes, repeats allowed) into `dst`.
    /// The new page objects are returned but not yet in `dst`'s page tree;
    /// pass them to [`Document::insert_pages`].
    pub fn import_pages(&mut self, dst: &mut Document, indexes: &[usize]) -> Result<Vec<ObjRef>> {
        let count = self.pages.len();
        for &i in indexes {
            if i >= count {
                return Err(Error::PageIndex { index: i, count });
            }
        }
        for &i in indexes {
            if let Some((r, _)) = self.pages.get(i) {
                self.allowed.insert(r.num);
            }
        }
        let mut out = Vec::with_capacity(indexes.len());
        let mut used: HashSet<u32> = HashSet::new();
        for &i in indexes {
            let Some((r, _)) = self.pages.get(i) else {
                continue;
            };
            let r = *r;
            let new = match self.map.get(&r.num).copied() {
                Some(existing) => existing,
                None => {
                    let new = dst.add(Object::Null);
                    self.map.insert(r.num, new);
                    self.queue.push(r);
                    new
                }
            };
            out.push(new);
            used.insert(new.num);
        }
        self.drain(dst);
        // A page copied twice must be two objects.
        let mut seen: HashSet<u32> = HashSet::new();
        for r in out.iter_mut() {
            if !seen.insert(r.num) {
                let d = dst.get(*r)?.clone();
                *r = dst.add(d);
            }
        }
        Ok(out)
    }

    /// Deep-copies a direct object into `dst`, copying what it refers to.
    pub fn copy_object(&mut self, dst: &mut Document, o: &Object) -> Object {
        let out = self.convert(dst, o);
        self.drain(dst);
        out
    }

    /// Copies the object `r` into `dst`; returns the new reference (`None`
    /// when it is missing or is a page that is not being copied).
    pub fn copy_ref(&mut self, dst: &mut Document, r: ObjRef) -> Option<ObjRef> {
        let out = self.map_ref(dst, r);
        self.drain(dst);
        out
    }

    fn map_ref(&mut self, dst: &mut Document, r: ObjRef) -> Option<ObjRef> {
        if let Some(&d) = self.map.get(&r.num) {
            return Some(d);
        }
        let src = self.src;
        let generated = Arc::clone(&self.generated);
        let obj = match generated.get(&r.num) {
            Some(o) => o,
            None => src.get(r).ok()?,
        };
        let in_tree = self.tree.contains(&r.num) || obj.as_dict().is_some_and(|d| d.has_type(b"Page") || d.has_type(b"Pages"));
        if in_tree && !self.allowed.contains(&r.num) {
            return None;
        }
        let new = dst.add(Object::Null);
        self.map.insert(r.num, new);
        self.queue.push(r);
        Some(new)
    }

    fn drain(&mut self, dst: &mut Document) {
        let src = self.src;
        while let Some(r) = self.queue.pop() {
            let Some(&new) = self.map.get(&r.num) else {
                continue;
            };
            let generated = Arc::clone(&self.generated);
            let obj = match generated.get(&r.num) {
                Some(o) => o,
                None => match src.get(r) {
                    Ok(o) => o,
                    Err(_) => continue,
                },
            };
            let copied = if self.allowed.contains(&r.num) {
                self.convert_page(dst, r, obj)
            } else {
                self.convert(dst, obj)
            };
            dst.put(new, copied);
        }
    }

    fn convert_page(&mut self, dst: &mut Document, r: ObjRef, obj: &Object) -> Object {
        let src = self.src;
        let Some(d) = obj.as_dict() else {
            return self.convert(dst, obj);
        };
        let mut d = d.clone();
        d.remove(b"Parent");
        if let Some((_, inh)) = self.pages.iter().find(|(p, _)| p.num == r.num) {
            for (i, key) in INHERITABLE.iter().enumerate() {
                let own = d.get(key).is_some_and(|v| !src.resolve(v).is_null());
                if !own {
                    if let Some(v) = &inh.values[i] {
                        d.set(crate::object::Name::new(key), v.clone());
                    }
                }
            }
        }
        d.set("Type", Object::name("Page"));
        self.convert(dst, &Object::Dict(d))
    }

    fn convert(&mut self, dst: &mut Document, o: &Object) -> Object {
        match o {
            Object::Ref(r) => self.map_ref(dst, *r).map(Object::Ref).unwrap_or(Object::Null),
            Object::Array(a) => Object::Array(a.iter().map(|x| self.convert(dst, x)).collect()),
            Object::Dict(d) => Object::Dict(self.convert_dict(dst, d)),
            Object::Stream(s) => Object::Stream(Stream {
                dict: self.convert_dict(dst, &s.dict),
                data: s.data.clone(),
            }),
            other => other.clone(),
        }
    }

    fn convert_dict(&mut self, dst: &mut Document, d: &Dict) -> Dict {
        let mut out = Dict::new();
        for (k, v) in d.iter() {
            let c = self.convert(dst, v);
            // A reference that was dropped leaves no entry (null = absent).
            if matches!(v, Object::Ref(_)) && c.is_null() {
                continue;
            }
            out.push_unchecked(k.clone(), c);
        }
        out
    }

    /// Turns source page `index` into a Form XObject in `dst`.
    pub fn page_as_form(&mut self, dst: &mut Document, index: usize) -> Result<FormXObject> {
        let src = self.src;
        let (r, inh) = self.pages.get(index).cloned().ok_or(Error::PageIndex {
            index,
            count: self.pages.len(),
        })?;
        let info = src.info_for(r, &inh);
        let page = src.get(r)?.as_dict().cloned().unwrap_or_default();
        let parts = form_parts(src, &page, &info)?;
        let mut dict = Dict::new();
        for (k, v) in parts.dict.iter() {
            let c = self.convert(dst, v);
            dict.set(k.clone(), c);
        }
        self.drain(dst);
        let form = dst.add(Object::Stream(Stream::new(dict, parts.data)));
        Ok(FormXObject {
            r: form,
            bbox: info.crop_box,
            rotate: info.rotate,
        })
    }
}

struct FormParts {
    dict: Dict,
    data: crate::object::Bytes,
}

/// The dictionary (still with source references) and data of a page's form.
fn form_parts(src: &Document, page: &Dict, info: &crate::pages::PageInfo) -> Result<FormParts> {
    let mut dict = Dict::new();
    dict.set("Type", Object::name("XObject"));
    dict.set("Subtype", Object::name("Form"));
    dict.set("BBox", info.crop_box.to_object());
    if let Some(res) = &info.resources {
        dict.set("Resources", res.clone());
    } else {
        dict.set("Resources", Object::Dict(Dict::new()));
    }
    if let Some(g) = page.get(b"Group") {
        dict.set("Group", g.clone());
    }
    let streams = src.content_streams(page);
    let data = match streams.as_slice() {
        [one] => {
            for key in [&b"Filter"[..], b"DecodeParms"] {
                if let Some(v) = one.dict.get(key) {
                    dict.set(crate::object::Name::new(key), v.clone());
                }
            }
            one.data.clone()
        }
        many => {
            let mut joined = Vec::new();
            for s in many {
                joined.extend_from_slice(&src.decode_stream(s)?);
                joined.push(b'\n');
            }
            let z = crate::filters::flate_encode(&joined, 6);
            dict.set("Filter", Object::name("FlateDecode"));
            crate::object::Bytes::from_vec(z)
        }
    };
    Ok(FormParts { dict, data })
}

impl Document {
    /// Copies pages from `src` and appends them; returns their new indexes.
    pub fn import_pages(&mut self, src: &Document, indexes: &[usize]) -> Result<Vec<usize>> {
        let mut imp = Importer::new(src)?;
        let refs = imp.import_pages(self, indexes)?;
        let start = self.page_count()?;
        self.insert_pages(start, &refs)?;
        Ok((start..start + refs.len()).collect())
    }

    /// A new document holding the given pages of this one (repeats allowed),
    /// with the same information dictionary and version, and the outline
    /// items of the pages kept (see [`crate::remap_outline`]).
    pub fn extract_pages(&self, indexes: &[usize]) -> Result<Document> {
        let mut out = Document::new();
        out.set_version(self.version());
        out.import_pages(self, indexes)?;
        // The outline, pointing at the first copy of each page kept.
        let mut first: HashMap<usize, usize> = HashMap::new();
        for (new, &old) in indexes.iter().enumerate() {
            first.entry(old).or_insert(new);
        }
        let outline = crate::remap_outline(&self.outline().unwrap_or_default(), |old| first.get(&old).copied());
        out.set_outline(&outline)?;
        if let Some(info) = self.resolve_dict(self.trailer.get(b"Info")) {
            let mut imp = Importer::new(self)?;
            let copied = imp.copy_object(&mut out, &Object::Dict(info.clone()));
            let r = out.add(copied);
            out.trailer.set("Info", r);
        }
        Ok(out)
    }

    /// A new document with every page of each source, in order, and their
    /// outlines one after another.
    pub fn merge(sources: &[&Document]) -> Result<Document> {
        let mut out = Document::new();
        let mut v = (1, 4);
        let mut outline = Vec::new();
        for src in sources {
            v = v.max(src.version());
            let n = src.page_count()?;
            let start = out.import_pages(src, &(0..n).collect::<Vec<_>>())?.first().copied().unwrap_or(0);
            outline.extend(crate::remap_outline(&src.outline().unwrap_or_default(), |old| Some(start + old)));
        }
        out.set_outline(&outline)?;
        out.set_version(v.max((1, 4)));
        Ok(out)
    }

    /// Turns page `index` of this document into a Form XObject (sharing its
    /// resources), e.g. to draw it scaled onto another page.
    pub fn page_as_form(&mut self, index: usize) -> Result<FormXObject> {
        let info = self.page_info(index)?;
        let page = self.get(info.r)?.as_dict().cloned().unwrap_or_default();
        let parts = form_parts(self, &page, &info)?;
        let r = self.add(Object::Stream(Stream::new(parts.dict, parts.data)));
        Ok(FormXObject {
            r,
            bbox: info.crop_box,
            rotate: info.rotate,
        })
    }
}
