//! The document: loading, lazy object access, editing primitives.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::crypt::{EncryptionInfo, SecurityHandler};
use crate::error::{Error, Result};
use crate::filters::{self, Decoded, Filter, FilterStep};
use crate::lexer::{find, Lexer, Tok};
use crate::object::{Bytes, Dict, Name, ObjRef, Object, PdfString, Stream, NULL};
use crate::parser::{parse_indirect, parse_object};
use crate::text;
use crate::xref::{self, Entry};
use crate::Limits;

/// How eagerly to repair a damaged file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepairMode {
    /// Read the cross-reference data; rebuild it by scanning only when it is
    /// missing or broken.
    #[default]
    Auto,
    /// Always rebuild by scanning the whole file.
    Always,
    /// Never scan; fail instead.
    Never,
}

/// Options for [`Document::load_with`].
#[derive(Clone, Default)]
pub struct LoadOptions {
    /// Safety limits.
    pub limits: Limits,
    /// Repair behaviour.
    pub repair: RepairMode,
    /// Password for an encrypted file (user or owner). Without one the
    /// empty user password is tried.
    pub password: Option<String>,
}

impl std::fmt::Debug for LoadOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadOptions")
            .field("limits", &self.limits)
            .field("repair", &self.repair)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Loc {
    Offset(usize),
    InStream { container: u32, index: u32 },
    New,
}

pub(crate) struct ObjStmIndex {
    data: Vec<u8>,
    first: usize,
    entries: Vec<(u32, usize)>,
}

pub(crate) struct Slot {
    pub(crate) gen: u16,
    pub(crate) loc: Loc,
    obj: OnceCell<std::result::Result<Object, Error>>,
    busy: Cell<bool>,
    objstm: OnceCell<std::result::Result<Arc<ObjStmIndex>, Error>>,
}

impl Slot {
    fn at(loc: Loc, gen: u16) -> Slot {
        Slot {
            gen,
            loc,
            obj: OnceCell::new(),
            busy: Cell::new(false),
            objstm: OnceCell::new(),
        }
    }
    /// Forgets the cached object (used once decryption is set up).
    fn reset(&mut self) {
        if self.loc != Loc::New {
            self.obj = OnceCell::new();
            self.objstm = OnceCell::new();
        }
    }
    fn with(obj: Object, gen: u16) -> Slot {
        let s = Slot::at(Loc::New, gen);
        let _ = s.obj.set(Ok(obj));
        s
    }
}

/// A PDF document.
///
/// Objects are loaded lazily on first access and cached; reading needs only
/// `&self`. Editing methods take `&mut self`.
pub struct Document {
    pub(crate) buf: Bytes,
    header_offset: usize,
    version: (u8, u8),
    pub(crate) slots: BTreeMap<u32, Slot>,
    pub(crate) trailer: Dict,
    pub(crate) limits: Limits,
    warnings: RefCell<Vec<String>>,
    depth: Cell<u32>,
    repaired: bool,
    scan_offsets: OnceCell<BTreeMap<u32, (usize, u16)>>,
    next_num: u32,
    pub(crate) flat_pages: Option<Vec<ObjRef>>,
    /// Set when a walk of the page tree met a loop, a repeat or a bad entry.
    pub(crate) tree_damaged: Cell<bool>,
    /// The security handler of an encrypted file.
    security: Option<SecurityHandler>,
    /// Fonts added for drawing text.
    pub(crate) fonts: Vec<crate::font::FontEntry>,
    /// Tells this document's font handles from other documents'.
    pub(crate) uid: u64,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("version", &self.version)
            .field("objects", &self.slots.len())
            .field("repaired", &self.repaired)
            .finish()
    }
}

const MAX_LOAD_DEPTH: u32 = 64;

impl Document {
    /// A new, empty document (PDF 1.7) with a catalog and an empty page tree.
    pub fn new() -> Document {
        let mut doc = Document {
            buf: Bytes::from_vec(Vec::new()),
            header_offset: 0,
            version: (1, 7),
            slots: BTreeMap::new(),
            trailer: Dict::new(),
            limits: Limits::default(),
            warnings: RefCell::new(Vec::new()),
            depth: Cell::new(0),
            repaired: false,
            scan_offsets: OnceCell::new(),
            next_num: 1,
            flat_pages: None,
            tree_damaged: Cell::new(false),
            security: None,
            fonts: Vec::new(),
            uid: crate::font::next_uid(),
        };
        let pages = doc.add(Object::Dict(Dict::from_pairs([
            ("Type", Object::name("Pages")),
            ("Kids", Object::Array(vec![])),
            ("Count", Object::Int(0)),
        ])));
        let catalog = doc.add(Object::Dict(Dict::from_pairs([
            ("Type", Object::name("Catalog")),
            ("Pages", Object::Ref(pages)),
        ])));
        doc.trailer.set("Root", catalog);
        doc.flat_pages = Some(Vec::new());
        doc
    }

    /// Opens a PDF with default options.
    pub fn load(data: impl Into<Vec<u8>>) -> Result<Document> {
        Document::load_with(data, &LoadOptions::default())
    }

    /// Opens a PDF.
    ///
    /// Fails with [`Error::NotPdf`] when there is no `%PDF-` header in the
    /// first 1024 bytes. Encrypted files open with `opts.password` (user or
    /// owner) or the empty password; otherwise the error is
    /// [`Error::NeedsPassword`], or [`Error::Encrypted`] when the encryption
    /// is not the standard kind or is damaged.
    /// Damaged cross-reference data is rebuilt (see [`RepairMode`]); check
    /// [`Document::was_repaired`] and [`Document::warnings`].
    pub fn load_with(data: impl Into<Vec<u8>>, opts: &LoadOptions) -> Result<Document> {
        let data: Vec<u8> = data.into();
        let head = &data[..data.len().min(1024)];
        let header_offset = find(head, b"%PDF-", 0).ok_or(Error::NotPdf)?;
        let version = parse_version(data.get(header_offset + 5..).unwrap_or(&[]));
        let buf = Bytes::from_vec(data);
        let mut doc = Document {
            buf,
            header_offset,
            version,
            slots: BTreeMap::new(),
            trailer: Dict::new(),
            limits: opts.limits.clone(),
            warnings: RefCell::new(Vec::new()),
            depth: Cell::new(0),
            repaired: false,
            scan_offsets: OnceCell::new(),
            next_num: 1,
            flat_pages: None,
            tree_damaged: Cell::new(false),
            security: None,
            fonts: Vec::new(),
            uid: crate::font::next_uid(),
        };
        if opts.repair != RepairMode::Always {
            match xref::read_chain(&doc.buf, header_offset, &doc.limits) {
                Ok(x) => {
                    doc.install(x.entries, x.trailer);
                    for w in x.warnings {
                        doc.warn(w);
                    }
                    if let Err(e) = doc.setup_security(opts.password.as_deref()) {
                        if matches!(e, Error::NeedsPassword { .. } | Error::Encrypted | Error::Unsupported(_))
                            || opts.repair == RepairMode::Never
                        {
                            return Err(e);
                        }
                        doc.warn(format!(
                            "the encryption dictionary could not be read ({e}); rebuilt the file by scanning"
                        ));
                        doc.security = None;
                        doc.repair(opts.password.as_deref())?;
                        doc.fix_page_tree();
                        return Ok(doc);
                    }
                    match doc.check_structure() {
                        Ok(()) => {
                            doc.fix_page_tree();
                            return Ok(doc);
                        }
                        Err(e) => {
                            if opts.repair == RepairMode::Never {
                                return Err(e);
                            }
                            doc.warn(format!(
                                "the cross-reference data is unusable ({e}); rebuilt it by scanning the file"
                            ));
                        }
                    }
                }
                Err(e) => {
                    if opts.repair == RepairMode::Never || matches!(e, Error::TooLarge(_)) {
                        return Err(e);
                    }
                    doc.warn(format!(
                        "the cross-reference data could not be read ({e}); rebuilt it by scanning the file"
                    ));
                }
            }
        }
        doc.security = None;
        doc.repair(opts.password.as_deref())?;
        doc.fix_page_tree();
        Ok(doc)
    }

    /// Sets up decryption when the trailer names an `/Encrypt` dictionary.
    fn setup_security(&mut self, password: Option<&str>) -> Result<()> {
        let Some(enc) = self.trailer.get(b"Encrypt").cloned() else {
            return Ok(());
        };
        if enc.is_null() {
            return Ok(());
        }
        let encrypt_num = enc.as_ref().map(|r| r.num);
        let dict = match &enc {
            Object::Ref(r) => self.get(*r)?.as_dict().cloned(),
            Object::Dict(d) => Some(d.clone()),
            _ => None,
        }
        .ok_or(Error::Encrypted)?;
        // Values in the dictionary may be indirect; resolve one level.
        let mut direct = Dict::new();
        for (k, v) in dict.iter() {
            let v = self.resolve(v).clone();
            let v = match v {
                Object::Dict(d) => {
                    let mut dd = Dict::new();
                    for (k2, v2) in d.iter() {
                        let v2 = self.resolve(v2).clone();
                        let v2 = match v2 {
                            Object::Dict(d3) => {
                                let mut e = Dict::new();
                                for (k3, v3) in d3.iter() {
                                    e.set(k3.clone(), self.resolve(v3).clone());
                                }
                                Object::Dict(e)
                            }
                            other => other,
                        };
                        dd.set(k2.clone(), v2);
                    }
                    Object::Dict(dd)
                }
                other => other,
            };
            direct.set(k.clone(), v);
        }
        let id0 = self.id().map(|(a, _)| a).unwrap_or_default();
        let (mut handler, warning) = SecurityHandler::open(&direct, &id0, password)?;
        handler.encrypt_num = encrypt_num;
        if let Some(w) = warning {
            self.warn(w);
        }
        self.security = Some(handler);
        // Anything read so far was read without decryption.
        for (n, slot) in self.slots.iter_mut() {
            if Some(*n) != encrypt_num {
                slot.reset();
            }
        }
        Ok(())
    }

    /// How the file was encrypted when it was opened, or `None` for a file
    /// that was not encrypted. Saving writes it unencrypted unless
    /// [`crate::SaveOptions::encryption`] is set.
    pub fn encryption(&self) -> Option<&EncryptionInfo> {
        self.security.as_ref().map(|h| &h.info)
    }

    /// Flattens a page tree that loops, lists a page twice, holds entries
    /// that are not pages or has a wrong `/Count`, so that what is saved
    /// reads the same everywhere.
    fn fix_page_tree(&mut self) {
        let Ok((list, _)) = self.walk_pages() else {
            return;
        };
        let mut seen = std::collections::HashSet::new();
        let repeated = list.iter().any(|(r, _)| !seen.insert(r.num));
        let count = self
            .pages_root_ref()
            .ok()
            .and_then(|r| self.get(r).ok())
            .and_then(Object::as_dict)
            .and_then(|d| d.get_int(b"Count"));
        let wrong_count = count != i64::try_from(list.len()).ok();
        if (repeated || wrong_count || self.tree_damaged.get()) && self.normalize_pages().is_ok() {
            self.warn("the page tree was damaged; rebuilt it".to_string());
        }
    }

    fn install(&mut self, entries: BTreeMap<u32, Entry>, trailer: Dict) {
        self.slots.clear();
        self.scan_offsets = OnceCell::new();
        for (num, e) in entries {
            let slot = match e {
                Entry::Free => continue,
                Entry::Offset { offset, gen } => Slot::at(Loc::Offset(offset), gen),
                Entry::InStream { container, index } => Slot::at(Loc::InStream { container, index }, 0),
            };
            self.slots.insert(num, slot);
        }
        self.next_num = self.slots.keys().next_back().map_or(1, |n| n.saturating_add(1));
        let size = trailer.get_int(b"Size").and_then(|s| u32::try_from(s).ok()).unwrap_or(0);
        self.next_num = self.next_num.max(size).max(1);
        self.trailer = trailer;
        self.flat_pages = None;
    }

    /// Root must be a dictionary whose /Pages is a dictionary.
    fn check_structure(&self) -> Result<()> {
        let root = self
            .trailer
            .get(b"Root")
            .ok_or_else(|| Error::Damaged("the trailer has no /Root".into()))?;
        let cat = self
            .resolve(root)
            .as_dict()
            .ok_or_else(|| Error::Damaged("the document catalog is missing".into()))?;
        let pages = cat
            .get(b"Pages")
            .ok_or_else(|| Error::Damaged("the catalog has no page tree".into()))?;
        if self.resolve(pages).as_dict().is_none() {
            return Err(Error::Damaged("the page tree is missing".into()));
        }
        Ok(())
    }

    fn repair(&mut self, password: Option<&str>) -> Result<()> {
        self.repaired = true;
        let scan = xref::scan(&self.buf, &self.limits);
        let mut entries: BTreeMap<u32, Entry> = scan
            .objects
            .iter()
            .map(|(&n, &(o, g))| (n, Entry::Offset { offset: o, gen: g }))
            .collect();
        // Trailer: merge every one found, later ones winning.
        let mut trailer = Dict::new();
        for t in &scan.trailers {
            for (k, v) in t.iter() {
                if matches!(k.as_bytes(), b"Root" | b"Info" | b"ID" | b"Encrypt") {
                    trailer.set(k.clone(), v.clone());
                }
            }
        }
        // Members of object streams that no plain object defines.
        let objstms = scan.objstms.clone();
        self.install(entries.clone(), trailer.clone());
        let _ = self.scan_offsets.set(scan.objects.clone());
        self.setup_security(password)?;
        for c in objstms {
            if let Ok(idx) = self.objstm_index(c) {
                for (i, &(num, _)) in idx.entries.iter().enumerate() {
                    if num > 0 && !entries.contains_key(&num) {
                        entries.insert(
                            num,
                            Entry::InStream {
                                container: c,
                                index: i as u32,
                            },
                        );
                    }
                }
            }
        }
        self.install(entries, trailer);
        let _ = self.scan_offsets.set(scan.objects);

        if self.check_structure().is_err() {
            // Find a catalog by its type.
            let nums: Vec<u32> = self.slots.keys().copied().collect();
            let mut catalog = None;
            let mut pages_node = None;
            let mut page_objs = Vec::new();
            for &n in &nums {
                let r = ObjRef::new(n, self.slots.get(&n).map_or(0, |s| s.gen));
                let Ok(o) = self.get(r) else { continue };
                let Some(d) = o.as_dict() else { continue };
                if d.has_type(b"Catalog") && d.get(b"Pages").is_some_and(|p| self.resolve(p).as_dict().is_some()) {
                    catalog = Some(r);
                } else if d.has_type(b"Pages") {
                    pages_node = Some(r);
                } else if d.has_type(b"Page") {
                    page_objs.push(r);
                }
            }
            if let Some(c) = catalog {
                self.trailer.set("Root", c);
                self.warn("the catalog was found by scanning".to_string());
            } else {
                let pages_ref = match pages_node {
                    Some(p) => p,
                    None if !page_objs.is_empty() => {
                        let kids = page_objs.iter().map(|&r| Object::Ref(r)).collect();
                        self.add(Object::Dict(Dict::from_pairs([
                            ("Type", Object::name("Pages")),
                            ("Kids", Object::Array(kids)),
                            ("Count", Object::from(page_objs.len())),
                        ])))
                    }
                    None => return Err(Error::Damaged("no pages could be found".into())),
                };
                let c = self.add(Object::Dict(Dict::from_pairs([
                    ("Type", Object::name("Catalog")),
                    ("Pages", Object::Ref(pages_ref)),
                ])));
                self.trailer.set("Root", c);
                self.warn("a new catalog was built around the pages that were found".to_string());
            }
        }
        // If the page tree yields nothing, collect loose pages.
        if self.pages().map(|p| p.is_empty()).unwrap_or(true) {
            let mut page_objs = Vec::new();
            let nums: Vec<u32> = self.slots.keys().copied().collect();
            for n in nums {
                let r = ObjRef::new(n, self.slots.get(&n).map_or(0, |s| s.gen));
                if self.get(r).ok().and_then(Object::as_dict).is_some_and(|d| d.has_type(b"Page")) {
                    page_objs.push(r);
                }
            }
            if !page_objs.is_empty() {
                let kids = page_objs.iter().map(|&r| Object::Ref(r)).collect();
                let pages_ref = self.add(Object::Dict(Dict::from_pairs([
                    ("Type", Object::name("Pages")),
                    ("Kids", Object::Array(kids)),
                    ("Count", Object::from(page_objs.len())),
                ])));
                for &r in &page_objs {
                    if let Ok(Some(d)) = self.get_mut(r).map(Object::as_dict_mut) {
                        d.set("Parent", pages_ref);
                    }
                }
                if let Ok(cat) = self.catalog_mut() {
                    cat.set("Pages", pages_ref);
                }
                self.warn(format!("the page tree was rebuilt from {} loose pages", page_objs.len()));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ access

    /// The object `r`, loading it on first use.
    pub fn get(&self, r: ObjRef) -> Result<&Object> {
        let slot = self.slots.get(&r.num).ok_or(Error::MissingObject(r))?;
        if let Some(res) = slot.obj.get() {
            return res.as_ref().map_err(Clone::clone);
        }
        if slot.busy.get() {
            return Err(Error::Cycle(r));
        }
        if self.depth.get() >= MAX_LOAD_DEPTH {
            return Err(Error::TooDeep);
        }
        slot.busy.set(true);
        self.depth.set(self.depth.get() + 1);
        let res = self.load_slot(r.num, slot);
        self.depth.set(self.depth.get().saturating_sub(1));
        slot.busy.set(false);
        if let Err(e) = &res {
            self.warn(format!("object {} could not be read: {e}", r.num));
        }
        let _ = slot.obj.set(res);
        match slot.obj.get() {
            Some(res) => res.as_ref().map_err(Clone::clone),
            None => Err(Error::MissingObject(r)),
        }
    }

    /// Follows a reference (or a short chain of them); anything that cannot be
    /// resolved is `null`, as ISO 32000 specifies.
    pub fn resolve<'a>(&'a self, o: &'a Object) -> &'a Object {
        let mut cur = o;
        for _ in 0..8 {
            match cur {
                Object::Ref(r) => cur = self.get(*r).unwrap_or(&NULL),
                _ => return cur,
            }
        }
        &NULL
    }

    /// `resolve(o).as_dict()`.
    pub fn resolve_dict<'a>(&'a self, o: Option<&'a Object>) -> Option<&'a Dict> {
        o.map(|o| self.resolve(o)).and_then(Object::as_dict)
    }

    /// The object `r`, mutably (loaded first). Clears cached page data.
    pub fn get_mut(&mut self, r: ObjRef) -> Result<&mut Object> {
        self.flat_pages = None;
        self.slot_obj_mut(r)
    }

    pub(crate) fn slot_obj_mut(&mut self, r: ObjRef) -> Result<&mut Object> {
        self.get(r)?;
        let slot = self.slots.get_mut(&r.num).ok_or(Error::MissingObject(r))?;
        match slot.obj.get_mut() {
            Some(Ok(o)) => Ok(o),
            Some(Err(e)) => Err(e.clone()),
            None => Err(Error::MissingObject(r)),
        }
    }

    /// Replaces (or creates) object `r`. Clears cached page data.
    pub fn set(&mut self, r: ObjRef, obj: Object) {
        self.flat_pages = None;
        self.put(r, obj);
    }

    pub(crate) fn put(&mut self, r: ObjRef, obj: Object) {
        if r.num >= self.next_num {
            self.next_num = r.num.saturating_add(1);
        }
        self.slots.insert(r.num, Slot::with(obj, r.gen));
    }

    /// Adds a new indirect object and returns its reference.
    pub fn add(&mut self, obj: Object) -> ObjRef {
        let r = ObjRef::new(self.next_num, 0);
        self.put(r, obj);
        r
    }

    /// Deletes object `r`. References to it then resolve to `null`.
    pub fn delete(&mut self, r: ObjRef) {
        self.flat_pages = None;
        self.slots.remove(&r.num);
    }

    /// Every object number in the document, with its generation, in order.
    pub fn object_refs(&self) -> Vec<ObjRef> {
        self.slots.iter().map(|(&n, s)| ObjRef::new(n, s.gen)).collect()
    }

    /// True when the object was stored inside an object stream in the source.
    pub(crate) fn source_container(&self, num: u32) -> Option<u32> {
        match self.slots.get(&num)?.loc {
            Loc::InStream { container, .. } => Some(container),
            _ => None,
        }
    }

    /// The trailer dictionary.
    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }

    /// The trailer dictionary, mutably.
    pub fn trailer_mut(&mut self) -> &mut Dict {
        &mut self.trailer
    }

    /// The catalog's reference.
    pub fn catalog_ref(&self) -> Result<ObjRef> {
        self.trailer
            .get(b"Root")
            .and_then(Object::as_ref)
            .ok_or_else(|| Error::Damaged("the document has no catalog".into()))
    }

    /// The catalog dictionary.
    pub fn catalog(&self) -> Result<&Dict> {
        let r = self.catalog_ref()?;
        self.get(r)?
            .as_dict()
            .ok_or_else(|| Error::Damaged("the catalog is not a dictionary".into()))
    }

    /// The catalog dictionary, mutably.
    pub fn catalog_mut(&mut self) -> Result<&mut Dict> {
        let r = self.catalog_ref()?;
        self.get_mut(r)?
            .as_dict_mut()
            .ok_or_else(|| Error::Damaged("the catalog is not a dictionary".into()))
    }

    /// The header version, e.g. `(1, 7)`.
    pub fn version(&self) -> (u8, u8) {
        self.version
    }

    /// Changes the version written to the header.
    pub fn set_version(&mut self, v: (u8, u8)) {
        self.version = v;
    }

    /// Problems met while reading, in plain words.
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.borrow().clone()
    }

    pub(crate) fn warn(&self, w: String) {
        let mut ws = self.warnings.borrow_mut();
        if ws.len() < 1000 && !ws.contains(&w) {
            ws.push(w);
        }
    }

    /// True when the cross-reference data had to be rebuilt by scanning.
    pub fn was_repaired(&self) -> bool {
        self.repaired
    }

    /// The safety limits in force.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The file identifier pair from the trailer's `/ID`.
    pub fn id(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        let a = self.resolve(self.trailer.get(b"ID")?).as_array()?;
        let first = self.resolve(a.first()?).as_str_bytes()?.to_vec();
        let second = a
            .get(1)
            .and_then(|o| self.resolve(o).as_str_bytes())
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| first.clone());
        Some((first, second))
    }

    // ------------------------------------------------------------ loading

    fn load_slot(&self, num: u32, slot: &Slot) -> Result<Object> {
        match slot.loc {
            Loc::Offset(off) => {
                let (obj, gen) = self.load_at(num, off)?;
                match &self.security {
                    Some(h) if h.encrypt_num != Some(num) => Ok(h.decrypt_object(num, gen, obj, &|w| self.warn(w))),
                    _ => Ok(obj),
                }
            }
            Loc::InStream { container, index } => self.load_from_objstm(num, container, index),
            Loc::New => Err(Error::MissingObject(ObjRef::new(num, slot.gen))),
        }
    }

    fn parse_at(&self, num: u32, off: usize) -> Result<(Object, u16)> {
        let resolver = |r: ObjRef| self.get(r).ok().and_then(Object::as_int);
        let ind = parse_indirect(&self.buf, off, self.limits.max_depth, &resolver)?;
        if ind.id.num != num {
            return Err(Error::Syntax {
                offset: off,
                message: "the object at this offset has a different number",
            });
        }
        Ok((ind.obj, ind.id.gen))
    }

    fn load_at(&self, num: u32, off: usize) -> Result<(Object, u16)> {
        let first = match self.parse_at(num, off) {
            Ok(o) => return Ok(o),
            Err(e) => e,
        };
        if self.header_offset > 0 {
            if let Ok(o) = self.parse_at(num, off + self.header_offset) {
                return Ok(o);
            }
        }
        // The offset is wrong: look the object up by scanning (once).
        let table = self.scan_offsets.get_or_init(|| {
            self.warn("some cross-reference offsets are wrong; objects were located by scanning".into());
            xref::scan(&self.buf, &self.limits).objects
        });
        match table.get(&num) {
            Some(&(o, _)) if o != off => self.parse_at(num, o),
            _ => Err(first),
        }
    }

    fn objstm_index(&self, container: u32) -> Result<Arc<ObjStmIndex>> {
        let slot = self.slots.get(&container).ok_or(Error::MissingObject(ObjRef::new(container, 0)))?;
        if let Some(r) = slot.objstm.get() {
            return r.clone();
        }
        let res = self.build_objstm_index(ObjRef::new(container, slot.gen));
        let _ = slot.objstm.set(res);
        slot.objstm
            .get()
            .cloned()
            .unwrap_or(Err(Error::MissingObject(ObjRef::new(container, 0))))
    }

    fn build_objstm_index(&self, r: ObjRef) -> Result<Arc<ObjStmIndex>> {
        let s = self
            .get(r)?
            .as_stream()
            .ok_or_else(|| Error::Damaged(format!("object stream {} is not a stream", r.num)))?;
        let n = self.resolve(s.dict.get(b"N").unwrap_or(&NULL)).as_int().unwrap_or(0);
        let first = self.resolve(s.dict.get(b"First").unwrap_or(&NULL)).as_int().unwrap_or(-1);
        let data = self.decode_stream(s)?;
        if n < 0 || first < 0 || first as usize > data.len() || n as usize > data.len() / 2 + 1 {
            return Err(Error::Damaged(format!("object stream {} has an invalid header", r.num)));
        }
        let mut lx = Lexer::new(&data, 0);
        let mut entries = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let (Tok::Int(num), Tok::Int(off)) = (lx.next_tok(), lx.next_tok()) else {
                break;
            };
            if lx.pos > first as usize + 1 {
                break;
            }
            match (u32::try_from(num), usize::try_from(off)) {
                (Ok(num), Ok(off)) => entries.push((num, off)),
                _ => break,
            }
        }
        Ok(Arc::new(ObjStmIndex {
            data,
            first: first as usize,
            entries,
        }))
    }

    fn load_from_objstm(&self, num: u32, container: u32, index: u32) -> Result<Object> {
        let idx = self.objstm_index(container)?;
        let off = match idx.entries.get(index as usize) {
            Some(&(n, off)) if n == num => off,
            _ => idx
                .entries
                .iter()
                .find(|(n, _)| *n == num)
                .map(|&(_, off)| off)
                .ok_or_else(|| Error::Damaged(format!("object {num} is not in object stream {container}")))?,
        };
        let pos = idx
            .first
            .checked_add(off)
            .filter(|&p| p <= idx.data.len())
            .ok_or_else(|| Error::Damaged(format!("object {num} lies outside its object stream")))?;
        let mut lx = Lexer::new(&idx.data, pos);
        parse_object(&mut lx, self.limits.max_depth)
    }

    // ------------------------------------------------------------ streams

    /// The filter chain of a stream dictionary, with references resolved.
    pub fn filter_steps(&self, dict: &Dict) -> Vec<FilterStep> {
        let names: Vec<Vec<u8>> = match dict.get(b"Filter").map(|f| self.resolve(f)) {
            Some(Object::Name(n)) => vec![n.0.clone()],
            Some(Object::Array(a)) => a.iter().filter_map(|o| self.resolve(o).as_name().map(<[u8]>::to_vec)).collect(),
            _ => vec![],
        };
        let parms: Vec<Option<Dict>> = match dict.get(b"DecodeParms").or_else(|| dict.get(b"DP")).map(|p| self.resolve(p)) {
            Some(Object::Dict(d)) => vec![Some(self.direct_params(d))],
            Some(Object::Array(a)) => a.iter().map(|o| self.resolve(o).as_dict().map(|d| self.direct_params(d))).collect(),
            _ => vec![],
        };
        names
            .into_iter()
            .enumerate()
            .map(|(i, n)| FilterStep {
                filter: Filter::from_name(&n),
                params: parms.get(i).cloned().flatten(),
            })
            .collect()
    }

    fn direct_params(&self, d: &Dict) -> Dict {
        let mut out = Dict::new();
        for (k, v) in d.iter() {
            out.set(k.clone(), self.resolve(v).clone());
        }
        out
    }

    /// Decodes a stream as far as possible: image codecs are left in place
    /// and listed in [`Decoded::remaining`].
    pub fn decode_stream_partial(&self, s: &Stream) -> Result<Decoded> {
        let steps = self.filter_steps(&s.dict);
        filters::decode(&s.data, &steps, self.limits.max_decoded)
    }

    /// Fully decodes a stream. Fails for image codecs (DCT, JPX, CCITT fax,
    /// JBIG2), whose data should be used still encoded.
    pub fn decode_stream(&self, s: &Stream) -> Result<Vec<u8>> {
        let d = self.decode_stream_partial(s)?;
        if let Some(step) = d.remaining.first() {
            return Err(Error::Unsupported(format!(
                "decoding {} data",
                String::from_utf8_lossy(step.filter.name())
            )));
        }
        Ok(d.data)
    }

    // ------------------------------------------------------------ info

    fn info_dict(&self) -> Option<&Dict> {
        self.resolve_dict(self.trailer.get(b"Info"))
    }

    /// A document information entry (`Title`, `Author`, `Subject`,
    /// `Keywords`, `Creator`, `Producer`, `CreationDate`, `ModDate`) as text.
    pub fn info(&self, key: &str) -> Option<String> {
        let v = self.resolve(self.info_dict()?.get(key.as_bytes())?);
        match v {
            Object::String(s) => Some(text::decode_text(&s.bytes)),
            Object::Name(n) => Some(String::from_utf8_lossy(&n.0).into_owned()),
            _ => None,
        }
    }

    /// Sets (or with `None`, removes) a document information entry.
    pub fn set_info(&mut self, key: &str, value: Option<&str>) -> Result<()> {
        let info_ref = match self.trailer.get(b"Info") {
            Some(Object::Ref(r)) if self.get(*r).ok().and_then(Object::as_dict).is_some() => *r,
            Some(Object::Dict(d)) => {
                let d = d.clone();
                let r = self.add(Object::Dict(d));
                self.trailer.set("Info", r);
                r
            }
            _ => {
                if value.is_none() {
                    return Ok(());
                }
                let r = self.add(Object::Dict(Dict::new()));
                self.trailer.set("Info", r);
                r
            }
        };
        let d = self
            .get_mut(info_ref)?
            .as_dict_mut()
            .ok_or_else(|| Error::Damaged("the information dictionary is broken".into()))?;
        match value {
            None => {
                d.remove(key.as_bytes());
            }
            Some(v) => {
                let bytes = text::encode_text(v);
                let hex = bytes.starts_with(&[0xFE, 0xFF]);
                d.set(Name::new(key.as_bytes()), Object::String(PdfString { bytes, hex }));
            }
        }
        Ok(())
    }

    /// Removes the information dictionary entirely.
    pub fn clear_info(&mut self) {
        self.trailer.remove(b"Info");
    }

    // ------------------------------------------------------------ dedupe

    /// Points every reference to a byte-identical stream (same dictionary and
    /// data) at one copy. Returns how many duplicates were folded. Unused
    /// copies are dropped when the document is saved.
    pub fn dedupe_streams(&mut self) -> Result<usize> {
        let mut folded = 0;
        for _pass in 0..4 {
            let live = self.reachable();
            let mut groups: std::collections::HashMap<[u8; 16], Vec<ObjRef>> = std::collections::HashMap::new();
            for &r in &live {
                let Ok(Object::Stream(s)) = self.get(r) else {
                    continue;
                };
                let mut h = crate::hash::Hash128::new();
                let mut dict_bytes = Vec::new();
                crate::serialize::write_dict(&mut dict_bytes, &s.dict, &mut |r| Some(r));
                h.update(&(dict_bytes.len() as u64).to_le_bytes());
                h.update(&dict_bytes);
                h.update(&s.data);
                groups.entry(h.finish()).or_default().push(r);
            }
            let mut replace: std::collections::HashMap<u32, ObjRef> = std::collections::HashMap::new();
            let mut keys: Vec<_> = groups.into_iter().filter(|(_, v)| v.len() > 1).map(|(_, v)| v).collect();
            keys.sort();
            for group in keys {
                let mut canon: Vec<ObjRef> = Vec::new();
                for r in group {
                    let s = self.get(r)?.as_stream().cloned();
                    let found = canon
                        .iter()
                        .copied()
                        .find(|c| self.get(*c).ok().and_then(Object::as_stream) == s.as_ref());
                    match found {
                        Some(c) => {
                            replace.insert(r.num, c);
                        }
                        None => canon.push(r),
                    }
                }
            }
            if replace.is_empty() {
                break;
            }
            folded += replace.len();
            for r in live {
                if let Ok(o) = self.get(r) {
                    let mut hit = false;
                    o.for_each_ref(&mut |x| hit |= replace.contains_key(&x.num));
                    if hit {
                        if let Ok(o) = self.get_mut(r) {
                            o.for_each_ref_mut(&mut |x| {
                                if let Some(&c) = replace.get(&x.num) {
                                    *x = c;
                                }
                            });
                        }
                    }
                }
            }
            self.trailer.for_each_ref_mut_dict(&replace);
        }
        Ok(folded)
    }

    /// Object references reachable from the trailer, in breadth-first order.
    pub fn reachable(&self) -> Vec<ObjRef> {
        let mut seen: HashSet<u32> = HashSet::new();
        let mut order = Vec::new();
        let mut queue = std::collections::VecDeque::new();
        for key in [&b"Root"[..], b"Info"] {
            if let Some(o) = self.trailer.get(key) {
                o.for_each_ref(&mut |r| queue.push_back(r));
            }
        }
        while let Some(r) = queue.pop_front() {
            if !seen.insert(r.num) {
                continue;
            }
            let Ok(o) = self.get(r) else { continue };
            order.push(ObjRef::new(r.num, self.slots.get(&r.num).map_or(0, |s| s.gen)));
            crate::writer::refs_in_order(o, &mut |x| {
                if !seen.contains(&x.num) {
                    queue.push_back(x)
                }
            });
        }
        order
    }
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

trait ReplaceRefs {
    fn for_each_ref_mut_dict(&mut self, replace: &std::collections::HashMap<u32, ObjRef>);
}

impl ReplaceRefs for Dict {
    fn for_each_ref_mut_dict(&mut self, replace: &std::collections::HashMap<u32, ObjRef>) {
        for v in self.values_mut() {
            v.for_each_ref_mut(&mut |x| {
                if let Some(&c) = replace.get(&x.num) {
                    *x = c;
                }
            });
        }
    }
}

fn parse_version(rest: &[u8]) -> (u8, u8) {
    let digits = |s: &[u8]| -> (Option<u8>, usize) {
        let n = s.iter().take_while(|c| c.is_ascii_digit()).count();
        (std::str::from_utf8(s.get(..n).unwrap_or(&[])).ok().and_then(|t| t.parse().ok()), n)
    };
    let (major, n) = digits(rest);
    let minor = if rest.get(n) == Some(&b'.') {
        digits(rest.get(n + 1..).unwrap_or(&[])).0
    } else {
        None
    };
    match (major, minor) {
        (Some(a), Some(b)) if (1..=2).contains(&a) => (a, b),
        _ => (1, 4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version(b"1.7\n"), (1, 7));
        assert_eq!(parse_version(b"2.0"), (2, 0));
        assert_eq!(parse_version(b"x"), (1, 4));
        assert_eq!(parse_version(b"9.9"), (1, 4));
    }

    #[test]
    fn new_document_has_catalog() {
        let d = Document::new();
        assert!(d.catalog().unwrap().has_type(b"Catalog"));
        assert_eq!(d.pages().unwrap().len(), 0);
    }

    #[test]
    fn not_pdf() {
        assert_eq!(Document::load(b"hello".to_vec()).unwrap_err(), Error::NotPdf);
    }
}
