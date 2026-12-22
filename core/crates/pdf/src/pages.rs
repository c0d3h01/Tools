//! The page tree (ISO 32000-1, 7.7.3): listing, inheritance, boxes and
//! page-level editing.

use std::collections::HashSet;

use crate::error::{Error, Result};
use crate::geometry::{Matrix, Rect};
use crate::object::{Dict, Name, ObjRef, Object, Stream};
use crate::Document;

/// Attributes a page can inherit from its ancestors.
pub(crate) const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// The page boxes (ISO 32000-1, 14.11.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageBox {
    /// `/MediaBox`.
    Media,
    /// `/CropBox`.
    Crop,
    /// `/BleedBox`.
    Bleed,
    /// `/TrimBox`.
    Trim,
    /// `/ArtBox`.
    Art,
}

impl PageBox {
    /// The dictionary key.
    pub fn key(self) -> &'static str {
        match self {
            PageBox::Media => "MediaBox",
            PageBox::Crop => "CropBox",
            PageBox::Bleed => "BleedBox",
            PageBox::Trim => "TrimBox",
            PageBox::Art => "ArtBox",
        }
    }
}

/// US Letter, the default media box when none is given anywhere.
pub const LETTER: Rect = Rect {
    llx: 0.0,
    lly: 0.0,
    urx: 612.0,
    ury: 792.0,
};

/// A page's effective geometry and resources, inheritance applied.
#[derive(Debug, Clone, PartialEq)]
pub struct PageInfo {
    /// The page object.
    pub r: ObjRef,
    /// Effective media box.
    pub media_box: Rect,
    /// Effective crop box (clipped to the media box).
    pub crop_box: Rect,
    /// `/Rotate`, normalised to 0, 90, 180 or 270.
    pub rotate: i32,
    /// `/UserUnit` (1.0 when absent).
    pub user_unit: f64,
    /// The resources entry as found (direct dictionary or reference).
    pub resources: Option<Object>,
}

impl PageInfo {
    /// Width and height as a viewer shows the page (crop box after rotation).
    pub fn display_size(&self) -> (f64, f64) {
        let (w, h) = (self.crop_box.width(), self.crop_box.height());
        if self.rotate % 180 == 90 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// The matrix from display space (points, origin at the bottom-left of
    /// the page as shown) to the page's user space.
    pub fn display_matrix(&self) -> Matrix {
        let b = &self.crop_box;
        let (w, h) = (b.width(), b.height());
        match self.rotate {
            90 => Matrix([0.0, 1.0, -1.0, 0.0, b.llx + w, b.lly]),
            180 => Matrix([-1.0, 0.0, 0.0, -1.0, b.llx + w, b.lly + h]),
            270 => Matrix([0.0, -1.0, 1.0, 0.0, b.llx, b.lly + h]),
            _ => Matrix([1.0, 0.0, 0.0, 1.0, b.llx, b.lly]),
        }
    }
}

/// Inherited attribute values from ancestors.
#[derive(Debug, Clone, Default)]
pub(crate) struct Inherited {
    pub values: [Option<Object>; 4],
}

/// Pages in order with what they inherit, and the intermediate nodes.
pub(crate) type PageWalk = (Vec<(ObjRef, Inherited)>, HashSet<u32>);

/// Normalises a `/Rotate` value to 0, 90, 180 or 270.
pub fn normalize_rotation(v: i64) -> i32 {
    let r = v.rem_euclid(360);
    ((r / 90) * 90) as i32
}

impl Document {
    pub(crate) fn pages_root_ref(&self) -> Result<ObjRef> {
        let cat = self.catalog()?;
        cat.get(b"Pages")
            .and_then(Object::as_ref)
            .ok_or_else(|| Error::Damaged("the catalog has no page tree".into()))
    }

    /// Walks the page tree: pages in order with the attributes they inherit,
    /// plus every intermediate node seen.
    pub(crate) fn walk_pages(&self) -> Result<PageWalk> {
        let root = self.pages_root_ref()?;
        let mut out = Vec::new();
        let mut nodes: HashSet<u32> = HashSet::new();
        let mut stack: Vec<(ObjRef, Inherited)> = vec![(root, Inherited::default())];
        while let Some((r, inh)) = stack.pop() {
            let Ok(obj) = self.get(r) else {
                self.tree_damaged.set(true);
                self.warn(format!("page tree entry {} is missing", r.num));
                continue;
            };
            let Some(d) = obj.as_dict() else {
                self.tree_damaged.set(true);
                self.warn(format!("page tree entry {} is not a dictionary", r.num));
                continue;
            };
            let kids = d.get(b"Kids").map(|k| self.resolve(k)).and_then(Object::as_array);
            let is_node = !d.has_type(b"Page") && (kids.is_some() || d.has_type(b"Pages"));
            if !is_node {
                out.push((r, inh));
                if out.len() > self.limits.max_objects {
                    return Err(Error::TooLarge("the page tree"));
                }
                continue;
            }
            if !nodes.insert(r.num) {
                self.tree_damaged.set(true);
                self.warn("the page tree contains a loop".to_string());
                continue;
            }
            let mut next = inh.clone();
            for (i, key) in INHERITABLE.iter().enumerate() {
                if let Some(v) = d.get(key) {
                    if !self.resolve(v).is_null() {
                        next.values[i] = Some(v.clone());
                    }
                }
            }
            if let Some(kids) = kids {
                for k in kids.iter().rev() {
                    match k {
                        Object::Ref(kr) => stack.push((*kr, next.clone())),
                        _ => {
                            self.tree_damaged.set(true);
                            self.warn("the page tree has an entry that is not a reference".to_string());
                        }
                    }
                }
            }
        }
        Ok((out, nodes))
    }

    /// The pages in order.
    pub fn pages(&self) -> Result<Vec<ObjRef>> {
        if let Some(p) = &self.flat_pages {
            return Ok(p.clone());
        }
        Ok(self.walk_pages()?.0.into_iter().map(|(r, _)| r).collect())
    }

    /// Number of pages.
    pub fn page_count(&self) -> Result<usize> {
        Ok(self.pages()?.len())
    }

    /// The page object for index `i` (0-based).
    pub fn page_ref(&self, i: usize) -> Result<ObjRef> {
        let pages = self.pages()?;
        pages.get(i).copied().ok_or(Error::PageIndex {
            index: i,
            count: pages.len(),
        })
    }

    pub(crate) fn info_for(&self, r: ObjRef, inh: &Inherited) -> PageInfo {
        let d = self.get(r).ok().and_then(Object::as_dict);
        let attr = |i: usize| -> Option<&Object> {
            d.and_then(|d| d.get(INHERITABLE[i]))
                .filter(|v| !self.resolve(v).is_null())
                .or(inh.values[i].as_ref())
        };
        let rect = |o: Option<&Object>| o.and_then(|o| Rect::from_object(&self.resolve_deep(o))).filter(Rect::is_valid);
        let media_box = rect(attr(1)).unwrap_or(LETTER);
        let crop_box = rect(attr(2)).and_then(|c| c.intersect(&media_box)).unwrap_or(media_box);
        let rotate = attr(3).and_then(|o| self.resolve(o).as_int()).map(normalize_rotation).unwrap_or(0);
        let user_unit = d
            .and_then(|d| d.get(b"UserUnit"))
            .and_then(|o| self.resolve(o).as_f64())
            .filter(|&u| u > 0.0)
            .unwrap_or(1.0);
        PageInfo {
            r,
            media_box,
            crop_box,
            rotate,
            user_unit,
            resources: attr(0).cloned(),
        }
    }

    /// Resolves an object and, for arrays, each element (one level).
    pub(crate) fn resolve_deep(&self, o: &Object) -> Object {
        match self.resolve(o) {
            Object::Array(a) => Object::Array(a.iter().map(|x| self.resolve(x).clone()).collect()),
            other => other.clone(),
        }
    }

    /// Geometry and resources of every page.
    pub fn page_infos(&self) -> Result<Vec<PageInfo>> {
        Ok(self.walk_pages()?.0.iter().map(|(r, inh)| self.info_for(*r, inh)).collect())
    }

    /// Geometry and resources of page `i`.
    pub fn page_info(&self, i: usize) -> Result<PageInfo> {
        let (list, _) = self.walk_pages()?;
        let count = list.len();
        let (r, inh) = list.get(i).ok_or(Error::PageIndex { index: i, count })?;
        Ok(self.info_for(*r, inh))
    }

    /// Makes the page tree flat: one `/Pages` node holding every page,
    /// inherited attributes copied into each page, and every listed page a
    /// distinct object. Editing methods call this first.
    pub fn normalize_pages(&mut self) -> Result<Vec<ObjRef>> {
        if let Some(p) = &self.flat_pages {
            return Ok(p.clone());
        }
        let (list, _) = self.walk_pages()?;
        let root = self.pages_root_ref()?;
        let mut seen: HashSet<u32> = HashSet::new();
        let mut kids = Vec::with_capacity(list.len());
        for (r, inh) in list {
            let Some(mut d) = self.get(r).ok().and_then(Object::as_dict).cloned() else {
                continue;
            };
            for (i, key) in INHERITABLE.iter().enumerate() {
                let own = d.get(key).is_some_and(|v| !self.resolve(v).is_null());
                if !own {
                    if let Some(v) = &inh.values[i] {
                        d.set(Name::new(key), v.clone());
                    }
                }
            }
            d.set("Type", Object::name("Page"));
            d.set("Parent", root);
            let target = if seen.insert(r.num) {
                // Keep stream pages (never valid) as they are.
                let obj = match self.get(r) {
                    Ok(Object::Stream(s)) => Object::Stream(Stream {
                        dict: d,
                        data: s.data.clone(),
                    }),
                    _ => Object::Dict(d),
                };
                self.put(r, obj);
                r
            } else {
                let copy = self.copy_annotations(d);
                self.add(Object::Dict(copy))
            };
            kids.push(target);
        }
        let mut rd = self.get(root).ok().and_then(Object::as_dict).cloned().unwrap_or_default();
        for key in INHERITABLE {
            rd.remove(key);
        }
        rd.remove(b"Parent");
        rd.set("Type", Object::name("Pages"));
        self.put(root, Object::Dict(rd));
        self.write_kids(root, &kids);
        self.flat_pages = Some(kids.clone());
        Ok(kids)
    }

    /// For a page copy: gives it its own copies of its annotations.
    fn copy_annotations(&mut self, mut d: Dict) -> Dict {
        let annots = d.get(b"Annots").map(|a| self.resolve(a).clone());
        if let Some(Object::Array(a)) = annots {
            let mut out = Vec::with_capacity(a.len());
            for item in a {
                let ad = self.resolve(&item).as_dict().cloned();
                match ad {
                    Some(mut ad) => {
                        ad.remove(b"P");
                        // Widgets belong to a form field; a second widget
                        // would not be listed there, so keep them shared.
                        if ad.get_name(b"Subtype") == Some(b"Widget") {
                            out.push(item);
                        } else {
                            out.push(Object::Ref(self.add(Object::Dict(ad))));
                        }
                    }
                    None => out.push(item),
                }
            }
            d.set("Annots", Object::Array(out));
        }
        d
    }

    fn write_kids(&mut self, root: ObjRef, kids: &[ObjRef]) {
        if let Ok(Some(rd)) = self.get_mut_internal(root).map(Object::as_dict_mut) {
            rd.set("Kids", Object::Array(kids.iter().map(|&r| Object::Ref(r)).collect()));
            rd.set("Count", Object::from(kids.len()));
        }
    }

    /// Mutable access that keeps the flat page cache.
    pub(crate) fn get_mut_internal(&mut self, r: ObjRef) -> Result<&mut Object> {
        self.slot_obj_mut(r)
    }

    fn set_page_list(&mut self, kids: Vec<ObjRef>) -> Result<()> {
        let root = self.pages_root_ref()?;
        for &k in &kids {
            if let Ok(Some(d)) = self.get_mut_internal(k).map(Object::as_dict_mut) {
                d.set("Parent", root);
            }
        }
        self.write_kids(root, &kids);
        self.flat_pages = Some(kids);
        Ok(())
    }

    /// Rearranges pages: the new document has the pages at `order` (0-based
    /// indexes into the current pages). Indexes may repeat (the page is
    /// copied) or be left out (the page is removed).
    pub fn set_page_order(&mut self, order: &[usize]) -> Result<()> {
        let pages = self.normalize_pages()?;
        let mut used: HashSet<u32> = HashSet::new();
        let mut kids = Vec::with_capacity(order.len());
        for &i in order {
            let r = *pages.get(i).ok_or(Error::PageIndex {
                index: i,
                count: pages.len(),
            })?;
            if used.insert(r.num) {
                kids.push(r);
            } else {
                let d = self.get(r)?.as_dict().cloned().unwrap_or_default();
                let copy = self.copy_annotations(d);
                kids.push(self.add(Object::Dict(copy)));
            }
        }
        self.set_page_list(kids)
    }

    /// Removes the pages at the given indexes.
    pub fn delete_pages(&mut self, indexes: &[usize]) -> Result<()> {
        let count = self.normalize_pages()?.len();
        let remove: HashSet<usize> = indexes.iter().copied().collect();
        if let Some(&bad) = indexes.iter().find(|&&i| i >= count) {
            return Err(Error::PageIndex { index: bad, count });
        }
        let order: Vec<usize> = (0..count).filter(|i| !remove.contains(i)).collect();
        self.set_page_order(&order)
    }

    /// Inserts a copy of page `i` right after it; returns the copy's index.
    pub fn duplicate_page(&mut self, i: usize) -> Result<usize> {
        let count = self.normalize_pages()?.len();
        if i >= count {
            return Err(Error::PageIndex { index: i, count });
        }
        let mut order: Vec<usize> = (0..count).collect();
        order.insert(i + 1, i);
        self.set_page_order(&order)?;
        Ok(i + 1)
    }

    /// Moves page `from` so that it ends up at index `to`.
    pub fn move_page(&mut self, from: usize, to: usize) -> Result<()> {
        let count = self.normalize_pages()?.len();
        if from >= count || to >= count {
            return Err(Error::PageIndex {
                index: from.max(to),
                count,
            });
        }
        let mut order: Vec<usize> = (0..count).collect();
        let p = order.remove(from);
        order.insert(to, p);
        self.set_page_order(&order)
    }

    /// Inserts already-built page objects (for example from
    /// [`crate::Importer::import_pages`]) at `at` (`page_count()` appends).
    pub fn insert_pages(&mut self, at: usize, refs: &[ObjRef]) -> Result<()> {
        let mut pages = self.normalize_pages()?;
        if at > pages.len() {
            return Err(Error::PageIndex {
                index: at,
                count: pages.len(),
            });
        }
        let existing: HashSet<u32> = pages.iter().map(|r| r.num).collect();
        let mut new = Vec::with_capacity(refs.len());
        let mut added: HashSet<u32> = HashSet::new();
        for &r in refs {
            let d = self
                .get(r)?
                .as_dict()
                .cloned()
                .ok_or_else(|| Error::Invalid(format!("object {} is not a page", r.num)))?;
            if existing.contains(&r.num) || !added.insert(r.num) {
                let copy = self.copy_annotations(d);
                new.push(self.add(Object::Dict(copy)));
            } else {
                new.push(r);
            }
        }
        pages.splice(at..at, new);
        self.set_page_list(pages)
    }

    /// Appends a blank page of `width` x `height` points; returns its index.
    pub fn add_page(&mut self, width: f64, height: f64) -> Result<usize> {
        self.add_page_with(Rect::new(0.0, 0.0, width, height), Dict::new(), None)
    }

    /// Appends a page with a media box, resources and optional content
    /// (stored Flate-compressed); returns its index.
    pub fn add_page_with(&mut self, media_box: Rect, resources: Dict, content: Option<&[u8]>) -> Result<usize> {
        if !media_box.is_valid() {
            return Err(Error::Invalid("the page size must be larger than zero".into()));
        }
        let count = self.normalize_pages()?.len();
        let mut d = Dict::new();
        d.set("Type", Object::name("Page"));
        d.set("MediaBox", media_box.to_object());
        d.set("Resources", Object::Dict(resources));
        if let Some(c) = content {
            let s = self.add(Object::Stream(Stream::flate(Dict::new(), c)));
            d.set("Contents", s);
        }
        let r = self.add(Object::Dict(d));
        self.insert_pages(count, &[r])?;
        Ok(count)
    }

    fn page_dict_mut(&mut self, i: usize) -> Result<&mut Dict> {
        let pages = self.normalize_pages()?;
        let r = *pages.get(i).ok_or(Error::PageIndex {
            index: i,
            count: pages.len(),
        })?;
        self.get_mut_internal(r)?
            .as_dict_mut()
            .ok_or_else(|| Error::Damaged(format!("page {} is not a dictionary", i + 1)))
    }

    /// The page dictionary of page `i`.
    pub fn page_dict(&self, i: usize) -> Result<&Dict> {
        let r = self.page_ref(i)?;
        self.get(r)?
            .as_dict()
            .ok_or_else(|| Error::Damaged(format!("page {} is not a dictionary", i + 1)))
    }

    /// Sets page `i`'s rotation (any multiple of 90 degrees).
    pub fn set_rotation(&mut self, i: usize, degrees: i64) -> Result<()> {
        if degrees % 90 != 0 {
            return Err(Error::Invalid("rotation must be a multiple of 90 degrees".into()));
        }
        let d = self.page_dict_mut(i)?;
        d.set("Rotate", normalize_rotation(degrees) as i64);
        Ok(())
    }

    /// Turns pages clockwise by `delta` degrees (a multiple of 90).
    pub fn rotate_pages(&mut self, indexes: &[usize], delta: i64) -> Result<()> {
        if delta % 90 != 0 {
            return Err(Error::Invalid("rotation must be a multiple of 90 degrees".into()));
        }
        let infos = self.page_infos()?;
        let mut done: HashSet<usize> = HashSet::new();
        for &i in indexes {
            let info = infos.get(i).ok_or(Error::PageIndex {
                index: i,
                count: infos.len(),
            })?;
            if done.insert(i) {
                let angle = info.rotate as i64 + delta;
                self.set_rotation(i, angle)?;
            }
        }
        Ok(())
    }

    /// Sets a page box on page `i`.
    pub fn set_page_box(&mut self, i: usize, which: PageBox, rect: Rect) -> Result<()> {
        if !rect.is_valid() {
            return Err(Error::Invalid("the box must be larger than zero".into()));
        }
        let d = self.page_dict_mut(i)?;
        d.set(which.key(), rect.to_object());
        Ok(())
    }

    /// Removes a page box from page `i` (the media box cannot be removed).
    pub fn remove_page_box(&mut self, i: usize, which: PageBox) -> Result<()> {
        if which == PageBox::Media {
            return Err(Error::Invalid("a page must keep its media box".into()));
        }
        let d = self.page_dict_mut(i)?;
        d.remove(which.key().as_bytes());
        Ok(())
    }

    /// The decoded content of page `i`: all content streams joined, with a
    /// newline between them (a stream may end in the middle of a token).
    pub fn page_content(&self, i: usize) -> Result<Vec<u8>> {
        let d = self.page_dict(i)?;
        let mut out = Vec::new();
        for (k, s) in self.content_streams(d).into_iter().enumerate() {
            if k > 0 {
                out.push(b'\n');
            }
            out.extend_from_slice(&self.decode_stream(s)?);
        }
        Ok(out)
    }

    pub(crate) fn content_streams<'a>(&'a self, page: &'a Dict) -> Vec<&'a Stream> {
        match page.get(b"Contents").map(|c| self.resolve(c)) {
            Some(Object::Stream(s)) => vec![s],
            Some(Object::Array(a)) => a.iter().filter_map(|o| self.resolve(o).as_stream()).collect(),
            _ => vec![],
        }
    }

    /// Adds content to page `i`, above (`over`) or below the existing content.
    ///
    /// The first time, the existing content is wrapped in `q` ... `Q`, so an
    /// unbalanced graphics state in it cannot affect what is added. The new
    /// content is stored Flate-compressed.
    pub fn add_content(&mut self, i: usize, content: &[u8], over: bool) -> Result<()> {
        let pages = self.normalize_pages()?;
        let r = *pages.get(i).ok_or(Error::PageIndex {
            index: i,
            count: pages.len(),
        })?;
        let page = self
            .get(r)?
            .as_dict()
            .cloned()
            .ok_or_else(|| Error::Damaged(format!("page {} is not a dictionary", i + 1)))?;
        let mut items: Vec<Object> = match page.get(b"Contents") {
            Some(Object::Ref(cr)) => match self.get(*cr) {
                Ok(Object::Array(a)) => a.clone(),
                Ok(Object::Stream(_)) => vec![Object::Ref(*cr)],
                _ => vec![],
            },
            Some(Object::Array(a)) => a.clone(),
            _ => vec![],
        };
        let mut data = content.to_vec();
        if !data.ends_with(b"\n") {
            data.push(b'\n');
        }
        let new = if data.len() > 64 {
            Stream::flate(Dict::new(), &data)
        } else {
            Stream::new(Dict::new(), data)
        };
        let new_ref = self.add(Object::Stream(new));
        if over {
            if !items.is_empty() && !self.is_wrapped(&items) {
                let q = self.add(Object::Stream(Stream::new(Dict::new(), b"q\n".to_vec())));
                let qq = self.add(Object::Stream(Stream::new(Dict::new(), b"\nQ\n".to_vec())));
                items.insert(0, Object::Ref(q));
                items.push(Object::Ref(qq));
            }
            items.push(Object::Ref(new_ref));
        } else {
            // Content underneath runs first; wrap it so it cannot leak state.
            let q = self.add(Object::Stream(Stream::new(Dict::new(), b"q\n".to_vec())));
            let qq = self.add(Object::Stream(Stream::new(Dict::new(), b"\nQ\n".to_vec())));
            items.splice(0..0, [Object::Ref(q), Object::Ref(new_ref), Object::Ref(qq)]);
        }
        let d = self
            .get_mut_internal(r)?
            .as_dict_mut()
            .ok_or_else(|| Error::Damaged("page is not a dictionary".into()))?;
        d.set("Contents", Object::Array(items));
        Ok(())
    }

    /// True when the content array starts with our `q` and has our `Q` later.
    fn is_wrapped(&self, items: &[Object]) -> bool {
        let data = |o: &Object| self.resolve(o).as_stream().map(|s| s.data.to_vec());
        items.first().and_then(data).as_deref() == Some(b"q\n") && items.iter().skip(1).any(|o| data(o).as_deref() == Some(b"\nQ\n"))
    }

    /// Adds `value` to page `i`'s resources under `category` (`XObject`,
    /// `Font`, `ExtGState`, ...) with a fresh name starting with `prefix`;
    /// returns the name. A shared resources dictionary is copied first so
    /// other pages are not affected.
    pub fn add_resource(&mut self, i: usize, category: &str, prefix: &str, value: Object) -> Result<Name> {
        let pages = self.normalize_pages()?;
        let r = *pages.get(i).ok_or(Error::PageIndex {
            index: i,
            count: pages.len(),
        })?;
        let page = self.get(r)?.as_dict().cloned().unwrap_or_default();
        let mut res = page
            .get(b"Resources")
            .map(|o| self.resolve(o).clone())
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_default();
        let mut sub = res
            .get(category.as_bytes())
            .map(|o| self.resolve(o).clone())
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_default();
        let mut n = sub.len() + 1;
        let name = loop {
            let candidate = format!("{prefix}{n}");
            if !sub.contains(candidate.as_bytes()) {
                break Name::from(candidate.as_str());
            }
            n += 1;
        };
        sub.set(name.clone(), value);
        res.set(category, Object::Dict(sub));
        let d = self
            .get_mut_internal(r)?
            .as_dict_mut()
            .ok_or_else(|| Error::Damaged("page is not a dictionary".into()))?;
        d.set("Resources", Object::Dict(res));
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_normalises() {
        assert_eq!(normalize_rotation(-90), 270);
        assert_eq!(normalize_rotation(450), 90);
        assert_eq!(normalize_rotation(45), 0);
        assert_eq!(normalize_rotation(360), 0);
    }

    #[test]
    fn display_space() {
        let info = PageInfo {
            r: ObjRef::new(1, 0),
            media_box: Rect::new(0.0, 0.0, 200.0, 100.0),
            crop_box: Rect::new(0.0, 0.0, 200.0, 100.0),
            rotate: 90,
            user_unit: 1.0,
            resources: None,
        };
        assert_eq!(info.display_size(), (100.0, 200.0));
        // Display origin (bottom-left as shown) maps to the media box's
        // bottom-right corner for a 90-degree page.
        assert_eq!(info.display_matrix().apply(0.0, 0.0), (200.0, 0.0));
    }

    #[test]
    fn editing_a_new_document() {
        let mut d = Document::new();
        d.add_page(100.0, 200.0).unwrap();
        d.add_page(300.0, 400.0).unwrap();
        d.add_page(500.0, 600.0).unwrap();
        assert_eq!(d.page_count().unwrap(), 3);
        d.set_page_order(&[2, 0, 0]).unwrap();
        let infos = d.page_infos().unwrap();
        assert_eq!(infos.len(), 3);
        assert_eq!(infos[0].media_box.width(), 500.0);
        assert_ne!(infos[1].r, infos[2].r);
        d.rotate_pages(&[0, 0], 90).unwrap();
        assert_eq!(d.page_info(0).unwrap().rotate, 90);
        d.delete_pages(&[1]).unwrap();
        assert_eq!(d.page_count().unwrap(), 2);
        assert!(d.delete_pages(&[5]).is_err());
        d.set_page_box(0, PageBox::Crop, Rect::new(10.0, 10.0, 50.0, 50.0)).unwrap();
        assert_eq!(d.page_info(0).unwrap().crop_box, Rect::new(10.0, 10.0, 50.0, 50.0));
        d.remove_page_box(0, PageBox::Crop).unwrap();
        assert_eq!(d.page_info(0).unwrap().crop_box.width(), 500.0);
        assert!(d.set_rotation(0, 45).is_err());
        let n = d.add_resource(0, "XObject", "Im", Object::Null).unwrap();
        assert_eq!(n.as_bytes(), b"Im1");
        let n = d.add_resource(0, "XObject", "Im", Object::Null).unwrap();
        assert_eq!(n.as_bytes(), b"Im2");
    }
}
