//! Constant tables from RFC 1951 §3.2.5 and §3.2.7.

/// Base match length for length codes 257..=285.
pub(crate) const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
/// Extra bits for length codes 257..=285.
pub(crate) const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
/// Base distance for distance codes 0..=29.
pub(crate) const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385,
    24577,
];
/// Extra bits for distance codes 0..=29.
pub(crate) const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
/// Order in which code-length code lengths are sent.
pub(crate) const CLEN_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Length code index (0..=28) for each match length 3..=258, indexed by `len - 3`.
pub(crate) static LEN_CODE: [u8; 256] = build_len_code();

const fn build_len_code() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut code = 0;
    while code < 29 {
        let base = LEN_BASE[code] as usize;
        let n = if code == 28 { 1 } else { 1usize << LEN_EXTRA[code] };
        let mut k = 0;
        while k < n {
            let len = base + k;
            if len >= 3 && len - 3 < 256 {
                t[len - 3] = code as u8;
            }
            k += 1;
        }
        code += 1;
    }
    // 258 must be code 28, not the top of code 27's range (227 + 31 = 258).
    t[255] = 28;
    t
}

/// Distance code for `dist - 1`: entries 0..256 are for `dist - 1 < 256`,
/// entries 256..512 for `256 + ((dist - 1) >> 7)`.
pub(crate) static DIST_CODE: [u8; 512] = build_dist_code();

const fn build_dist_code() -> [u8; 512] {
    let mut t = [0u8; 512];
    let mut code = 0;
    while code < 30 {
        let base = DIST_BASE[code] as usize - 1;
        let n = 1usize << DIST_EXTRA[code];
        let mut k = 0;
        while k < n {
            let d = base + k;
            if d < 256 {
                t[d] = code as u8;
            } else {
                t[256 + (d >> 7)] = code as u8;
            }
            k += 1;
        }
        code += 1;
    }
    t
}

/// Distance code (0..=29) for a distance 1..=32768.
#[inline]
pub(crate) fn dist_code(dist: u32) -> usize {
    let d = (dist - 1) as usize;
    if d < 256 {
        DIST_CODE[d] as usize
    } else {
        DIST_CODE[(256 + (d >> 7)) & 511] as usize
    }
}

/// Fixed literal/length code lengths (RFC 1951 §3.2.6).
pub(crate) const fn fixed_lit_lengths() -> [u8; 288] {
    let mut l = [0u8; 288];
    let mut i = 0;
    while i < 288 {
        l[i] = if i < 144 {
            8
        } else if i < 256 {
            9
        } else if i < 280 {
            7
        } else {
            8
        };
        i += 1;
    }
    l
}

/// Fixed literal/length lengths.
pub(crate) static FIXED_LIT: [u8; 288] = fixed_lit_lengths();
/// Fixed distance lengths (all 5 bits, 32 codes of which 30 are valid).
pub(crate) static FIXED_DIST: [u8; 32] = [5; 32];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn len_codes_cover_ranges() {
        for len in 3..=258usize {
            let c = LEN_CODE[len - 3] as usize;
            let base = LEN_BASE[c] as usize;
            assert!(len >= base, "len {len}");
            assert!(len - base < (1 << LEN_EXTRA[c]) || (c == 28 && len == 258), "len {len}");
        }
        assert_eq!(LEN_CODE[0], 0);
        assert_eq!(LEN_CODE[257 - 3], 27);
        assert_eq!(LEN_CODE[258 - 3], 28);
    }

    #[test]
    fn dist_codes_cover_ranges() {
        for dist in 1..=32768u32 {
            let c = dist_code(dist);
            let base = DIST_BASE[c] as u32;
            assert!(dist >= base && dist - base < (1 << DIST_EXTRA[c]), "dist {dist}");
        }
    }
}
