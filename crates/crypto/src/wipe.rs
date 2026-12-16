//! Best-effort wiping of secret state without `unsafe`.

/// Overwrites `buf` with zeros and passes it through `black_box` so the
/// compiler is discouraged from dropping the write as dead.
pub(crate) fn wipe_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    core::hint::black_box(buf);
}

/// Like [`wipe_bytes`] for `u32` words.
pub(crate) fn wipe_u32(buf: &mut [u32]) {
    for w in buf.iter_mut() {
        *w = 0;
    }
    core::hint::black_box(buf);
}

/// Like [`wipe_bytes`] for `u64` words.
pub(crate) fn wipe_u64(buf: &mut [u64]) {
    for w in buf.iter_mut() {
        *w = 0;
    }
    core::hint::black_box(buf);
}
