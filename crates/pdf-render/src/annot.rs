//! Annotation appearances (ISO 32000-1 §12.5.5).

use tools_pdf::{Dict, Document, Object, Stream};
use tools_raster::{Matrix, Rect};

use crate::error::Result;
use crate::render::{Interp, OptionalContent};
use crate::state::GState;
use crate::util::{dict_num, matrix_obj, obj_key, rect_obj};

/// Most annotations drawn per page.
const MAX_ANNOTS: usize = 10_000;

/// The Hidden and NoView flags (§12.5.3).
const HIDDEN: i64 = 1 << 1;
const NO_VIEW: i64 = 1 << 5;

/// Maps a box (after `m`) onto `rect`, as Algorithm 8.1 in §12.5.5 does.
pub(crate) fn fit(bbox: &Rect, m: &Matrix, rect: &Rect) -> Option<Matrix> {
    let corners = [(bbox.x0, bbox.y0), (bbox.x1, bbox.y0), (bbox.x0, bbox.y1), (bbox.x1, bbox.y1)];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in corners {
        let p = m.transform_point(tools_raster::Point::new(x, y));
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let sx = (rect.x1 - rect.x0) / w;
    let sy = (rect.y1 - rect.y0) / h;
    Some(
        Matrix::translate(-x0, -y0)
            .concat(&Matrix::scale(sx, sy))
            .concat(&Matrix::translate(rect.x0, rect.y0)),
    )
}

/// The annotations of a page, at most [`MAX_ANNOTS`].
pub(crate) fn page_annots<'a>(doc: &'a Document, page: &'a Dict) -> &'a [Object] {
    match page.get(b"Annots").map(|a| doc.resolve(a)).and_then(Object::as_array) {
        Some(a) => &a[..a.len().min(MAX_ANNOTS)],
        None => &[],
    }
}

/// The normal appearance of an annotation that is shown: its entry (for
/// caching), its stream and the matrix that maps it onto `/Rect` (before
/// the stream's own `/Matrix`). `None` for annotations flagged Hidden or
/// NoView, hidden by optional content, or without a usable appearance.
pub(crate) fn normal_appearance<'a>(
    doc: &'a Document,
    oc: &OptionalContent,
    entry: &'a Object,
) -> Option<(&'a Object, &'a Stream, Matrix)> {
    let a = doc.resolve_dict(Some(entry))?;
    let flags = dict_num(doc, a, b"F").map(|f| f as i64).unwrap_or(0);
    if flags & (HIDDEN | NO_VIEW) != 0 {
        return None;
    }
    if let Some(oc_entry) = a.get(b"OC") {
        if !oc.visible(doc, oc_entry) {
            return None;
        }
    }
    let rect = rect_obj(doc, a.get(b"Rect"))?;
    let n = doc.resolve_dict(a.get(b"AP")).and_then(|ap| ap.get(b"N"))?;
    // The normal appearance is a stream, or a dictionary of streams by
    // appearance state.
    let ap_entry = match doc.resolve(n) {
        Object::Stream(_) => n,
        Object::Dict(states) => {
            let state = a.get(b"AS").map(|s| doc.resolve(s)).and_then(Object::as_name)?;
            states.get(state)?
        }
        _ => return None,
    };
    let stream = doc.resolve(ap_entry).as_stream()?;
    let m = matrix_obj(doc, stream.dict.get(b"Matrix")).unwrap_or(Matrix::identity());
    let bbox = rect_obj(doc, stream.dict.get(b"BBox"))?;
    let fit = fit(&bbox, &m, &rect)?;
    Some((ap_entry, stream, fit))
}

impl<'a> Interp<'a> {
    /// Draws the normal appearances of a page's annotations.
    pub(crate) fn annotations(&mut self, page: &'a Dict, page_gs: &GState<'a>) -> Result<()> {
        let doc = self.doc;
        for entry in page_annots(doc, page) {
            self.tick()?;
            let Some((ap_entry, stream, fit)) = normal_appearance(doc, &self.oc, entry) else {
                continue;
            };
            let mut gs = page_gs.clone();
            gs.ctm = fit.concat(&page_gs.ctm);
            let key = obj_key(doc, ap_entry);
            self.form(stream, key, &gs, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_maps_box_to_rect() {
        let b = Rect::new(0.0, 0.0, 10.0, 20.0);
        let r = Rect::new(100.0, 200.0, 120.0, 220.0);
        let m = fit(&b, &Matrix::identity(), &r).unwrap();
        let p = m.transform_point(tools_raster::Point::new(10.0, 20.0));
        assert!((p.x - 120.0).abs() < 1e-9 && (p.y - 220.0).abs() < 1e-9);
        let p = m.transform_point(tools_raster::Point::new(0.0, 0.0));
        assert!((p.x - 100.0).abs() < 1e-9 && (p.y - 200.0).abs() < 1e-9);
        assert!(fit(&Rect::new(0.0, 0.0, 0.0, 5.0), &Matrix::identity(), &r).is_none());
    }
}
