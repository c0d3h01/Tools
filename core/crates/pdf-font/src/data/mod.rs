//! Generated tables (see `tests/oracle/gen_tables.py`).

pub(crate) mod cff_strings;
pub(crate) mod glyphlist;
pub(crate) mod names;

/// Entry `i` of a packed name table.
pub(crate) fn packed(names: &'static str, offsets: &[u16], i: usize) -> Option<&'static str> {
    let s = *offsets.get(i)? as usize;
    let e = *offsets.get(i + 1)? as usize;
    names.get(s..e)
}

/// Binary search of a sorted packed name table.
pub(crate) fn packed_find(names: &'static str, offsets: &[u16], name: &str) -> Option<usize> {
    let n = offsets.len().checked_sub(1)?;
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let probe = packed(names, offsets, mid)?;
        match probe.cmp(name) {
            std::cmp::Ordering::Equal => return Some(mid),
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    None
}
