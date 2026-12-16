//! Interactive forms (ISO 32000-1, 12.7): listing fields and flattening
//! widgets into page content.

use std::collections::{HashMap, HashSet};

use crate::content::xobject_op;
use crate::error::Result;
use crate::geometry::{Matrix, Rect};
use crate::object::{Dict, ObjRef, Object};
use crate::text::decode_text;
use crate::Document;

/// Deepest field tree read.
const MAX_DEPTH: usize = 32;
/// Most fields and widgets read.
const MAX_FIELDS: usize = 100_000;

/// The type of a form field (`/FT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A text box (`/Tx`).
    Text,
    /// A push button, check box or radio button (`/Btn`).
    Button,
    /// A list or combo box (`/Ch`).
    Choice,
    /// A signature (`/Sig`).
    Signature,
    /// No type or one not in the standard.
    Other,
}

/// One terminal form field.
#[derive(Debug, Clone, PartialEq)]
pub struct FormField {
    /// The full name: the partial names (`/T`) from the root, joined by
    /// dots.
    pub name: String,
    /// The field type, inherited from its parents when absent.
    pub kind: FieldKind,
    /// The value (`/V`): text, or the state name of a check box or radio
    /// button; the first one for a list with several. `None` when unset.
    pub value: Option<String>,
    /// The field flags (`/Ff`), inherited.
    pub flags: u32,
    /// The field's widgets: page index (when the widget is on a page) and
    /// rectangle.
    pub widgets: Vec<(Option<usize>, Rect)>,
}

/// A field still to visit: the object, its parent's full name, and the
/// inherited `/FT`, `/Ff` and `/V`, and its depth.
struct Pending {
    obj: Object,
    prefix: String,
    ft: Option<Vec<u8>>,
    ff: u32,
    v: Option<Object>,
    depth: usize,
}

/// Whether a field dictionary is only a widget of its parent (no name).
fn is_widget_only(d: &Dict) -> bool {
    d.get_name(b"Subtype") == Some(b"Widget") && !d.contains(b"T")
}

impl Document {
    /// Widget annotation objects to the index of the page that lists them.
    fn annotation_pages(&self) -> Result<HashMap<u32, usize>> {
        let mut out = HashMap::new();
        for (i, p) in self.pages()?.into_iter().enumerate() {
            let Some(page) = self.get(p).ok().and_then(Object::as_dict) else {
                continue;
            };
            if let Some(annots) = page.get(b"Annots").map(|a| self.resolve(a)).and_then(Object::as_array) {
                for a in annots {
                    if let Object::Ref(r) = a {
                        out.entry(r.num).or_insert(i);
                    }
                }
            }
        }
        Ok(out)
    }

    /// The form's terminal fields, in tree order. A document without a form
    /// gives an empty list; damaged trees give what could be read.
    pub fn form_fields(&self) -> Result<Vec<FormField>> {
        let catalog = self.catalog()?;
        let Some(form) = self.resolve_dict(catalog.get(b"AcroForm")) else {
            return Ok(Vec::new());
        };
        let Some(fields) = form.get(b"Fields").map(|f| self.resolve(f)).and_then(Object::as_array) else {
            return Ok(Vec::new());
        };
        let pages = self.annotation_pages()?;
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut work: Vec<Pending> = fields
            .iter()
            .rev()
            .map(|f| Pending {
                obj: f.clone(),
                prefix: String::new(),
                ft: None,
                ff: 0,
                v: None,
                depth: 0,
            })
            .collect();
        let mut count = 0;
        while let Some(Pending {
            obj,
            prefix,
            ft,
            ff,
            v,
            depth,
        }) = work.pop()
        {
            count += 1;
            if count > MAX_FIELDS || depth > MAX_DEPTH {
                break;
            }
            if let Object::Ref(r) = obj {
                if !seen.insert(r.num) {
                    continue;
                }
            }
            let Some(d) = self.resolve_dict(Some(&obj)) else { continue };
            let name = match d.get(b"T").map(|t| self.resolve(t)).and_then(Object::as_str_bytes) {
                Some(t) if prefix.is_empty() => decode_text(t),
                Some(t) => format!("{prefix}.{}", decode_text(t)),
                None => prefix.clone(),
            };
            let ft = d.get_name(b"FT").map(<[u8]>::to_vec).or(ft);
            let ff = d
                .get(b"Ff")
                .map(|f| self.resolve(f))
                .and_then(Object::as_int)
                .map_or(ff, |f| f as u32);
            let v = d.get(b"V").cloned().or(v);
            let kids: Vec<Object> = d
                .get(b"Kids")
                .map(|k| self.resolve(k))
                .and_then(Object::as_array)
                .cloned()
                .unwrap_or_default();
            let named_kids: Vec<&Object> = kids
                .iter()
                .filter(|k| self.resolve_dict(Some(k)).is_some_and(|kd| !is_widget_only(kd)))
                .collect();
            if !named_kids.is_empty() {
                for k in named_kids.into_iter().rev() {
                    work.push(Pending {
                        obj: k.clone(),
                        prefix: name.clone(),
                        ft: ft.clone(),
                        ff,
                        v: v.clone(),
                        depth: depth + 1,
                    });
                }
                continue;
            }
            // A terminal field: itself a widget, or with widget kids.
            let mut widgets = Vec::new();
            let mut widget_objs: Vec<Object> = kids;
            if d.get_name(b"Subtype") == Some(b"Widget") {
                widget_objs.insert(0, obj.clone());
            }
            for w in widget_objs.iter().take(MAX_FIELDS) {
                let Some(wd) = self.resolve_dict(Some(w)) else { continue };
                let Some(rect) = wd.get(b"Rect").map(|r| self.resolve(r)).and_then(Rect::from_object) else {
                    continue;
                };
                let page = match w {
                    Object::Ref(r) => pages.get(&r.num).copied(),
                    _ => None,
                };
                widgets.push((page, rect));
            }
            let kind = match ft.as_deref() {
                Some(b"Tx") => FieldKind::Text,
                Some(b"Btn") => FieldKind::Button,
                Some(b"Ch") => FieldKind::Choice,
                Some(b"Sig") => FieldKind::Signature,
                _ => FieldKind::Other,
            };
            let value = v.as_ref().and_then(|v| match self.resolve(v) {
                Object::String(s) => Some(decode_text(&s.bytes)),
                Object::Name(n) => Some(String::from_utf8_lossy(&n.0).into_owned()),
                Object::Array(a) => a.iter().find_map(|x| self.resolve(x).as_str_bytes().map(decode_text)),
                _ => None,
            });
            out.push(FormField {
                name,
                kind,
                value,
                flags: ff,
                widgets,
            });
        }
        Ok(out)
    }

    /// Draws every visible form widget's appearance into its page's content
    /// and removes the widgets and the form, so the filled-in values become
    /// part of the page. Uses the appearances the file holds (for a check
    /// box, the one its `/AS` state selects); a form marked as needing new
    /// appearances is drawn as it was last saved. Returns the number of
    /// widgets drawn.
    pub fn flatten_form(&mut self) -> Result<usize> {
        let mut drawn = 0;
        let pages = self.pages()?;
        for (i, page_ref) in pages.iter().enumerate() {
            let Some(page) = self.get(*page_ref).ok().and_then(Object::as_dict) else {
                continue;
            };
            let Some(annots) = page.get(b"Annots").map(|a| self.resolve(a)).and_then(Object::as_array).cloned() else {
                continue;
            };
            let mut keep = Vec::new();
            let mut ops = Vec::new();
            let mut forms: Vec<(ObjRef, Matrix)> = Vec::new();
            for a in annots {
                let Some(d) = self.resolve_dict(Some(&a)).cloned() else {
                    keep.push(a);
                    continue;
                };
                if d.get_name(b"Subtype") != Some(b"Widget") {
                    keep.push(a);
                    continue;
                }
                let flags = d.get(b"F").map(|f| self.resolve(f)).and_then(Object::as_int).unwrap_or(0);
                // Hidden (bit 2) and NoView (bit 6) widgets are not drawn.
                if flags & (2 | 32) != 0 {
                    continue;
                }
                if let Some(placed) = self.widget_appearance(&d) {
                    forms.push(placed);
                }
            }
            for (r, m) in forms {
                let name = self.add_resource(i, "XObject", "FX", Object::Ref(r))?;
                ops.extend(xobject_op(&name, &m));
                drawn += 1;
            }
            if !ops.is_empty() {
                self.add_content(i, &ops, true)?;
            }
            let page = self.get_mut(*page_ref)?.as_dict_mut();
            if let Some(page) = page {
                if keep.is_empty() {
                    page.remove(b"Annots");
                } else {
                    page.set("Annots", Object::Array(keep));
                }
            }
        }
        self.catalog_mut()?.remove(b"AcroForm");
        Ok(drawn)
    }

    /// The appearance stream to draw for a widget and the matrix placing
    /// it on the page (ISO 32000-1, 12.5.5): the appearance's bounding box,
    /// transformed by its `/Matrix`, is fitted to the widget's `/Rect`.
    fn widget_appearance(&mut self, d: &Dict) -> Option<(ObjRef, Matrix)> {
        let rect = d.get(b"Rect").map(|r| self.resolve(r)).and_then(Rect::from_object)?;
        let ap = self.resolve_dict(d.get(b"AP"))?;
        let normal = ap.get(b"N")?.clone();
        let chosen = match self.resolve(&normal) {
            Object::Stream(_) => normal.clone(),
            Object::Dict(states) => {
                let state = d.get_name(b"AS")?;
                states.get(state)?.clone()
            }
            _ => return None,
        };
        let stream = self.resolve(&chosen).as_stream()?.clone();
        let bbox = stream.dict.get(b"BBox").map(|b| self.resolve(b)).and_then(Rect::from_object)?;
        let m = stream
            .dict
            .get(b"Matrix")
            .map(|m| self.resolve(m))
            .and_then(Matrix::from_object)
            .unwrap_or(Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        let corners = [
            (bbox.llx, bbox.lly),
            (bbox.urx, bbox.lly),
            (bbox.llx, bbox.ury),
            (bbox.urx, bbox.ury),
        ]
        .map(|(x, y)| m.apply(x, y));
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in corners {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let (w, h) = (x1 - x0, y1 - y0);
        if !(w > 1e-9 && h > 1e-9 && rect.width() > 0.0 && rect.height() > 0.0 && w.is_finite() && h.is_finite()) {
            return None;
        }
        let (sx, sy) = (rect.width() / w, rect.height() / h);
        let place = Matrix([sx, 0.0, 0.0, sy, rect.llx - x0 * sx, rect.lly - y0 * sy]);
        let has_form_type = stream.dict.get_name(b"Subtype") == Some(b"Form");
        let mut form = stream;
        form.dict.set("Type", Object::name("XObject"));
        form.dict.set("Subtype", Object::name("Form"));
        let r = match chosen {
            Object::Ref(r) if has_form_type => r,
            _ => self.add(Object::Stream(form)),
        };
        Some((r, place))
    }
}
