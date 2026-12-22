//! Constant tables from ISO/IEC 18004: error correction block structure and
//! alignment pattern positions.

/// ECC codewords per block, indexed `[level][version]` (index 0 unused).
/// Levels in the order L, M, Q, H.
pub(crate) const ECC_PER_BLOCK: [[u8; 41]; 4] = [
    [
        0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

/// Number of error correction blocks, indexed `[level][version]`.
pub(crate) const NUM_BLOCKS: [[u8; 41]; 4] = [
    [
        0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22,
        24, 25,
    ],
    [
        0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38,
        40, 43, 45, 47, 49,
    ],
    [
        0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53,
        56, 59, 62, 65, 68,
    ],
    [
        0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60,
        63, 66, 70, 74, 77, 81,
    ],
];

/// Row/column coordinates of alignment pattern centres (Annex E), per version.
pub(crate) const ALIGNMENT: [&[u8]; 41] = [
    &[],
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
    &[6, 30, 54],
    &[6, 32, 58],
    &[6, 34, 62],
    &[6, 26, 46, 66],
    &[6, 26, 48, 70],
    &[6, 26, 50, 74],
    &[6, 30, 54, 78],
    &[6, 30, 56, 82],
    &[6, 30, 58, 86],
    &[6, 34, 62, 90],
    &[6, 28, 50, 72, 94],
    &[6, 26, 50, 74, 98],
    &[6, 30, 54, 78, 102],
    &[6, 28, 54, 80, 106],
    &[6, 32, 58, 84, 110],
    &[6, 30, 58, 86, 114],
    &[6, 34, 62, 90, 118],
    &[6, 26, 50, 74, 98, 122],
    &[6, 30, 54, 78, 102, 126],
    &[6, 26, 52, 78, 104, 130],
    &[6, 30, 56, 82, 108, 134],
    &[6, 34, 60, 86, 112, 138],
    &[6, 30, 58, 86, 114, 142],
    &[6, 34, 62, 90, 118, 146],
    &[6, 30, 54, 78, 102, 126, 150],
    &[6, 24, 50, 76, 102, 128, 154],
    &[6, 28, 54, 80, 106, 132, 158],
    &[6, 32, 58, 84, 110, 136, 162],
    &[6, 26, 54, 82, 110, 138, 166],
    &[6, 30, 58, 86, 114, 142, 170],
];

/// Number of modules available for data and ECC (including remainder bits) in a
/// symbol of the given version (1..=40).
pub(crate) const fn raw_data_modules(version: usize) -> usize {
    let v = version;
    let mut result = (16 * v + 128) * v + 64;
    if v >= 2 {
        let n = v / 7 + 2;
        result -= (25 * n - 10) * n - 55;
        if v >= 7 {
            result -= 36;
        }
    }
    result
}

/// Total codewords (data + ECC) of a version.
pub(crate) const fn total_codewords(version: usize) -> usize {
    raw_data_modules(version) / 8
}

/// Data codewords for a version (1..=40) and level index (0..4).
pub(crate) const fn data_codewords(version: usize, level: usize) -> usize {
    total_codewords(version) - ECC_PER_BLOCK[level][version] as usize * NUM_BLOCKS[level][version] as usize
}

#[cfg(test)]
#[allow(clippy::needless_range_loop)]
mod tests {
    use super::*;

    #[test]
    fn alignment_table_matches_spacing_rule() {
        // Independent rule: first at 6, last at size - 7, the others evenly
        // spaced by an even step, with any slack put between the first two.
        for v in 2..=40usize {
            let size = 17 + 4 * v;
            let count = v / 7 + 2;
            let step = if v == 32 {
                26
            } else {
                (v * 4 + count * 2 + 1) / (count * 2 - 2) * 2
            };
            let mut want = vec![6usize];
            let mut rest: Vec<usize> = (0..count - 1).map(|k| size - 7 - k * step).collect();
            rest.reverse();
            want.extend(rest);
            let got: Vec<usize> = ALIGNMENT[v].iter().map(|&x| x as usize).collect();
            assert_eq!(got, want, "version {v}");
        }
    }

    #[test]
    fn block_structure_is_consistent() {
        for v in 1..=40 {
            for l in 0..4 {
                let blocks = NUM_BLOCKS[l][v] as usize;
                let ecc = ECC_PER_BLOCK[l][v] as usize;
                let total = total_codewords(v);
                assert!(blocks >= 1 && (7..=30).contains(&ecc));
                let short_len = total / blocks;
                assert!(short_len > ecc, "v{v} l{l}");
                if l > 0 {
                    assert!(data_codewords(v, l) < data_codewords(v, l - 1));
                }
                if v > 1 {
                    assert!(data_codewords(v, l) > data_codewords(v - 1, l));
                }
            }
        }
    }
}
