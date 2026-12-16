//! Document outlines, also called bookmarks (ISO 32000-1, 12.3.3), and the
//! destinations they point at (12.3.2).

use std::collections::{HashMap, HashSet};

use crate::error::{Error, Result};
use crate::object::{Dict, ObjRef, Object, PdfString};
use crate::text::{decode_text, encode_text};
use crate::Document;

/// Deepest outline nesting read.
const MAX_DEPTH: usize = 64;
/// Most outline items read.
const MAX_ITEMS: usize = 100_000;
/// Deepest name tree read when looking up a named destination.
const MAX_NAME_TREE_DEPTH: usize = 32;

/// One outline (bookmark) item.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineItem {
    /// The text shown.
    pub title: String,
    /// The page it opens (0-based), if it points at a page of this
    /// document.
    pub page: Option<usize>,
    /// How the page is shown: the destination after its page, such as
    /// `[/XYZ left top zoom]` or `[/Fit]` (names, numbers and nulls only).
    /// Empty for the default, `/XYZ null null null` (keep the view).
    pub view: Vec<Object>,
    /// A web address it opens instead of a page.
    pub uri: Option<String>,
    /// Items nested under this one.
    pub children: Vec<OutlineItem>,
    /// Whether the children are shown expanded.
    pub open: bool,
    /// Text colour, red, green and blue from 0 to 1.
    pub color: Option<[f32; 3]>,
    /// Shown in bold.
    pub bold: bool,
    /// Shown in italic.
    pub italic: bool,
}

impl OutlineItem {
    /// An item opening `page` with the default view, closed, with no
    /// children.
    pub fn new(title: &str, page: Option<usize>) -> OutlineItem {
        OutlineItem {
            title: title.to_string(),
            page,
            view: Vec::new(),
            uri: None,
            children: Vec::new(),
            open: false,
            color: None,
            bold: false,
            italic: false,
        }
    }

    /// The number of items in this item's subtree, itself included.
    fn size(&self) -> usize {
        1 + self.children.iter().map(OutlineItem::size).sum::<usize>()
    }
}

/// Moves outline items to new page numbers: `map` gives each old page's new
/// index, or `None` for a page that is gone. An item whose page is gone, or
/// that has neither a page nor a web address, is dropped, unless children of
/// it are kept: then it stays and opens its first kept child's page. Use it
/// after copying pages, with [`Document::outline`] of the source and
/// [`Document::set_outline`] of the copy.
pub fn remap_outline(items: &[OutlineItem], map: impl Fn(usize) -> Option<usize>) -> Vec<OutlineItem> {
    fn walk(items: &[OutlineItem], map: &dyn Fn(usize) -> Option<usize>, depth: usize) -> Vec<OutlineItem> {
        let mut out = Vec::new();
        for item in items {
            let children = if depth < MAX_DEPTH {
                walk(&item.children, map, depth + 1)
            } else {
                Vec::new()
            };
            let page = item.page.and_then(map);
            let mut kept = OutlineItem {
                children,
                page,
                ..item.clone()
            };
            if page.is_none() && item.page.is_some() {
                // The view belonged to the page that is gone.
                kept.view.clear();
            }
            if page.is_none() && (item.page.is_some() || item.uri.is_none()) {
                kept.uri = None;
                match kept.children.first() {
                    Some(first) => kept.page = first.page,
                    None => continue,
                }
            }
            out.push(kept);
        }
        out
    }
    walk(items, &map, 0)
}

/// Lookup state for destinations: page objects and named destinations.
struct Dests<'a> {
    doc: &'a Document,
    pages: HashMap<u32, usize>,
    page_count: usize,
    /// The catalog's `/Dests` dictionary (PDF 1.1 style).
    old: Option<&'a Dict>,
    /// The root of the `/Names /Dests` name tree.
    tree: Option<&'a Dict>,
}

impl<'a> Dests<'a> {
    fn new(doc: &'a Document) -> Result<Dests<'a>> {
        let pages = doc.pages()?;
        let catalog = doc.catalog()?;
        let names = doc.resolve_dict(catalog.get(b"Names"));
        Ok(Dests {
            doc,
            page_count: pages.len(),
            pages: pages.iter().enumerate().map(|(i, r)| (r.num, i)).rev().collect(),
            old: doc.resolve_dict(catalog.get(b"Dests")),
            tree: names.and_then(|n| doc.resolve_dict(n.get(b"Dests"))),
        })
    }

    /// The page and view of a destination (an array, a name or a string).
    fn resolve(&self, dest: &Object) -> (Option<usize>, Vec<Object>) {
        let mut dest = self.doc.resolve(dest);
        // A named destination's value may be a dictionary with /D; a name
        // may point at another name, so follow a few steps.
        for _ in 0..4 {
            let next = match dest {
                Object::Name(n) => self.old.and_then(|d| d.get(&n.0)),
                Object::String(s) => self.lookup_tree(&s.bytes),
                Object::Dict(d) => d.get(b"D"),
                _ => break,
            };
            match next {
                Some(n) => dest = self.doc.resolve(n),
                None => return (None, Vec::new()),
            }
        }
        let Some(arr) = dest.as_array() else {
            return (None, Vec::new());
        };
        let page = match arr.first() {
            Some(Object::Ref(r)) => self.pages.get(&r.num).copied(),
            Some(Object::Int(i)) => usize::try_from(*i).ok().filter(|&i| i < self.page_count),
            _ => None,
        };
        let view = arr
            .iter()
            .skip(1)
            .take(5)
            .map(|v| match self.doc.resolve(v) {
                v @ (Object::Name(_) | Object::Int(_) | Object::Real(_) | Object::Null) => v.clone(),
                _ => Object::Null,
            })
            .collect();
        (page, view)
    }

    /// Looks `key` up in the `/Dests` name tree.
    fn lookup_tree(&self, key: &[u8]) -> Option<&'a Object> {
        let mut seen = HashSet::new();
        self.search(self.tree?, key, &mut seen, 0)
    }

    /// Searches the subtree at `node`, skipping kids whose `/Limits` leave
    /// the key out; every node is visited at most once.
    fn search(&self, node: &'a Dict, key: &[u8], seen: &mut HashSet<*const Dict>, depth: usize) -> Option<&'a Object> {
        if depth > MAX_NAME_TREE_DEPTH || !seen.insert(node as *const Dict) {
            return None;
        }
        let doc = self.doc;
        if let Some(names) = node.get(b"Names").map(|n| doc.resolve(n)).and_then(Object::as_array) {
            for pair in names.chunks(2) {
                if let [k, v] = pair {
                    if doc.resolve(k).as_str_bytes() == Some(key) {
                        return Some(v);
                    }
                }
            }
        }
        let kids = node.get(b"Kids").map(|k| doc.resolve(k)).and_then(Object::as_array)?;
        for kid in kids {
            let Some(k) = doc.resolve_dict(Some(kid)) else { continue };
            let limits = k.get(b"Limits").map(|l| doc.resolve(l)).and_then(Object::as_array);
            if let Some([lo, hi]) = limits.map(Vec::as_slice) {
                if let (Some(lo), Some(hi)) = (doc.resolve(lo).as_str_bytes(), doc.resolve(hi).as_str_bytes()) {
                    if key < lo || key > hi {
                        continue;
                    }
                }
            }
            if let Some(v) = self.search(k, key, seen, depth + 1) {
                return Some(v);
            }
        }
        None
    }
}

impl Document {
    /// The document's outline (bookmarks), top-level items first. Damaged
    /// outlines give what could be read: loops are cut, items without a
    /// valid title get an empty one and destinations that cannot be found
    /// give no page.
    pub fn outline(&self) -> Result<Vec<OutlineItem>> {
        let catalog = self.catalog()?;
        let Some(root) = self.resolve_dict(catalog.get(b"Outlines")) else {
            return Ok(Vec::new());
        };
        let dests = Dests::new(self)?;
        let mut seen: HashSet<u32> = HashSet::new();
        let mut count = 0usize;
        Ok(self.outline_level(root.get(b"First"), &dests, &mut seen, &mut count, 0))
    }

    fn outline_level(
        &self,
        first: Option<&Object>,
        dests: &Dests,
        seen: &mut HashSet<u32>,
        count: &mut usize,
        depth: usize,
    ) -> Vec<OutlineItem> {
        let mut out = Vec::new();
        if depth >= MAX_DEPTH {
            return out;
        }
        let mut next = first.cloned();
        while let Some(Object::Ref(r)) = next {
            if *count >= MAX_ITEMS || !seen.insert(r.num) {
                break;
            }
            *count += 1;
            let Some(d) = self.get(r).ok().and_then(Object::as_dict) else {
                break;
            };
            let title = match d.get(b"Title").map(|t| self.resolve(t)) {
                Some(Object::String(s)) => decode_text(&s.bytes),
                _ => String::new(),
            };
            let mut item = OutlineItem::new(&title, None);
            if let Some(dest) = d.get(b"Dest") {
                (item.page, item.view) = dests.resolve(dest);
            } else if let Some(a) = self.resolve_dict(d.get(b"A")) {
                match a.get_name(b"S") {
                    Some(b"GoTo") => {
                        if let Some(dest) = a.get(b"D") {
                            (item.page, item.view) = dests.resolve(dest);
                        }
                    }
                    Some(b"URI") => {
                        item.uri = a
                            .get(b"URI")
                            .map(|u| self.resolve(u))
                            .and_then(Object::as_str_bytes)
                            .map(|b| String::from_utf8_lossy(b).into_owned());
                    }
                    _ => {}
                }
            }
            if item.view.first().and_then(Object::as_name) == Some(b"XYZ") && item.view[1..].iter().all(Object::is_null) {
                item.view.clear();
            }
            item.open = d
                .get(b"Count")
                .map(|c| self.resolve(c))
                .and_then(Object::as_int)
                .is_some_and(|c| c > 0);
            if let Some(c) = d.get(b"C").map(|c| self.resolve(c)).and_then(Object::as_array) {
                if let [r, g, b] = c.as_slice() {
                    let f = |o: &Object| o.as_f64().map(|v| v.clamp(0.0, 1.0) as f32);
                    if let (Some(r), Some(g), Some(b)) = (f(r), f(g), f(b)) {
                        if [r, g, b] != [0.0; 3] {
                            item.color = Some([r, g, b]);
                        }
                    }
                }
            }
            let flags = d.get(b"F").map(|f| self.resolve(f)).and_then(Object::as_int).unwrap_or(0);
            item.italic = flags & 1 != 0;
            item.bold = flags & 2 != 0;
            item.children = self.outline_level(d.get(b"First"), dests, seen, count, depth + 1);
            out.push(item);
            next = d.get(b"Next").cloned();
        }
        out
    }

    /// Replaces the document's outline. An empty list removes it. Items
    /// whose page is out of range keep their title and children but open
    /// nothing.
    pub fn set_outline(&mut self, items: &[OutlineItem]) -> Result<()> {
        let pages = self.pages()?;
        let total: usize = items.iter().map(OutlineItem::size).sum();
        if total > MAX_ITEMS {
            return Err(Error::Invalid(format!("an outline can have at most {MAX_ITEMS} items")));
        }
        let catalog = self.catalog_mut()?;
        catalog.remove(b"Outlines");
        if items.is_empty() {
            if catalog.get_name(b"PageMode") == Some(b"UseOutlines") {
                catalog.remove(b"PageMode");
            }
            return Ok(());
        }
        let root = self.add(Object::Null);
        let (first, last, visible) = self.write_level(items, root, &pages, 0)?;
        self.put(
            root,
            Object::Dict(Dict::from_pairs([
                ("Type", Object::name("Outlines")),
                ("First", Object::Ref(first)),
                ("Last", Object::Ref(last)),
                ("Count", Object::Int(visible as i64)),
            ])),
        );
        let catalog = self.catalog_mut()?;
        catalog.set("Outlines", root);
        catalog.set("PageMode", Object::name("UseOutlines"));
        Ok(())
    }

    /// Writes one level; returns its first and last items and the number of
    /// items it shows (open items show their children).
    fn write_level(&mut self, items: &[OutlineItem], parent: ObjRef, pages: &[ObjRef], depth: usize) -> Result<(ObjRef, ObjRef, usize)> {
        if depth >= MAX_DEPTH {
            return Err(Error::Invalid(format!("an outline can be at most {MAX_DEPTH} levels deep")));
        }
        let refs: Vec<ObjRef> = items.iter().map(|_| self.add(Object::Null)).collect();
        let mut visible = 0;
        for (i, item) in items.iter().enumerate() {
            let mut d = Dict::new();
            d.set("Title", Object::String(PdfString::literal(encode_text(&item.title))));
            d.set("Parent", parent);
            if i > 0 {
                d.set("Prev", refs[i - 1]);
            }
            if let Some(n) = refs.get(i + 1) {
                d.set("Next", *n);
            }
            if !item.children.is_empty() {
                let (first, last, shown) = self.write_level(&item.children, refs[i], pages, depth + 1)?;
                d.set("First", first);
                d.set("Last", last);
                d.set("Count", Object::Int(if item.open { shown as i64 } else { -(shown as i64) }));
                if item.open {
                    visible += shown;
                }
            }
            visible += 1;
            match (item.page.and_then(|p| pages.get(p)), &item.uri) {
                (Some(page), _) => {
                    let mut dest = vec![Object::Ref(*page)];
                    let view: Vec<Object> = item
                        .view
                        .iter()
                        .take(5)
                        .map(|v| match v {
                            Object::Name(_) | Object::Int(_) | Object::Null => v.clone(),
                            Object::Real(r) if r.is_finite() => v.clone(),
                            _ => Object::Null,
                        })
                        .collect();
                    if view.first().and_then(Object::as_name).is_some() {
                        dest.extend(view);
                    } else {
                        dest.extend([Object::name("XYZ"), Object::Null, Object::Null, Object::Null]);
                    }
                    d.set("Dest", Object::Array(dest));
                }
                (None, Some(uri)) => {
                    d.set(
                        "A",
                        Object::Dict(Dict::from_pairs([
                            ("S", Object::name("URI")),
                            ("URI", Object::String(PdfString::literal(uri.as_bytes()))),
                        ])),
                    );
                }
                (None, None) => {}
            }
            if let Some(c) = item.color {
                d.set(
                    "C",
                    Object::Array(c.iter().map(|&v| Object::Real(f64::from(v.clamp(0.0, 1.0)))).collect()),
                );
            }
            let flags = i64::from(item.italic) | (i64::from(item.bold) << 1);
            if flags != 0 {
                d.set("F", Object::Int(flags));
            }
            self.put(refs[i], Object::Dict(d));
        }
        match (refs.first(), refs.last()) {
            (Some(&f), Some(&l)) => Ok((f, l, visible)),
            _ => Err(Error::Invalid("an outline level is empty".into())),
        }
    }
}
