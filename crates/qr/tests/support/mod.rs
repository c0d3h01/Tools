//! Test helpers: a small PRNG and an independent QR reader.
//!
//! The reader is written from the standard's description without using the
//! crate's internals: it builds its own function-pattern map, its own block
//! table, does GF(256) arithmetic bit by bit, and checks every structural rule
//! it can (finders, timing, alignment, dark module, both format copies, both
//! version copies, remainder bits, Reed-Solomon syndromes, padding).

#![allow(dead_code, clippy::needless_range_loop)]

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// A decoded segment as the reader saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Numeric(String),
    Alnum(String),
    Byte(Vec<u8>),
    Eci(u32),
}

#[derive(Debug, Clone)]
pub struct Decoded {
    pub version: u8,
    /// 'L', 'M', 'Q' or 'H'.
    pub level: char,
    pub mask: u8,
    pub segments: Vec<Seg>,
    /// All payload bytes (numeric and alphanumeric as ASCII).
    pub bytes: Vec<u8>,
    /// Total data bits before the terminator.
    pub data_bits: usize,
}

// Blocks per version (index 1..=40) for L, M, Q, H, written from the
// standard's error correction characteristics table.
const BLOCKS: [[u16; 41]; 4] = [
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

/// Data codewords per version for L, M, Q, H (the standard's capacity table).
pub const DATA_CODEWORDS: [[u16; 4]; 41] = [
    [0, 0, 0, 0],
    [19, 16, 13, 9],
    [34, 28, 22, 16],
    [55, 44, 34, 26],
    [80, 64, 48, 36],
    [108, 86, 62, 46],
    [136, 108, 76, 60],
    [156, 124, 88, 66],
    [194, 154, 110, 86],
    [232, 182, 132, 100],
    [274, 216, 154, 122],
    [324, 254, 180, 140],
    [370, 290, 206, 158],
    [428, 334, 244, 180],
    [461, 365, 261, 197],
    [523, 415, 295, 223],
    [589, 453, 325, 253],
    [647, 507, 367, 283],
    [721, 563, 397, 313],
    [795, 627, 445, 341],
    [861, 669, 485, 385],
    [932, 714, 512, 406],
    [1006, 782, 568, 442],
    [1094, 860, 614, 464],
    [1174, 914, 664, 514],
    [1276, 1000, 718, 538],
    [1370, 1062, 754, 596],
    [1468, 1128, 808, 628],
    [1531, 1193, 871, 661],
    [1631, 1267, 911, 701],
    [1735, 1373, 985, 745],
    [1843, 1455, 1033, 793],
    [1955, 1541, 1115, 845],
    [2071, 1631, 1171, 901],
    [2191, 1725, 1231, 961],
    [2306, 1812, 1286, 986],
    [2434, 1914, 1354, 1054],
    [2566, 1992, 1426, 1096],
    [2702, 2102, 1502, 1142],
    [2812, 2216, 1582, 1222],
    [2956, 2334, 1666, 1276],
];

/// GF(256) multiply, bit by bit, modulo 0x11D.
pub fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        let carry = a & 0x80 != 0;
        a <<= 1;
        if carry {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    p
}

/// Remainder of a binary polynomial `value` (degree < 32) modulo `gen`.
fn poly_mod(mut value: u32, gen: u32) -> u32 {
    let gdeg = 31 - gen.leading_zeros();
    while value != 0 && 31 - value.leading_zeros() >= gdeg {
        let shift = (31 - value.leading_zeros()) - gdeg;
        value ^= gen << shift;
    }
    value
}

fn alignment_centres(version: usize) -> Vec<usize> {
    if version == 1 {
        return vec![];
    }
    let count = version / 7 + 2;
    let size = 17 + 4 * version;
    let step = if version == 32 {
        26
    } else {
        (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2
    };
    let mut v: Vec<usize> = (0..count - 1).map(|i| size - 7 - i * step).collect();
    v.push(6);
    v.sort_unstable();
    v
}

struct Grid {
    n: usize,
    m: Vec<Vec<bool>>,
}

impl Grid {
    fn at(&self, row: usize, col: usize) -> bool {
        self.m[row][col]
    }
}

/// Reads a QR symbol given as rows of modules, possibly with a light quiet
/// zone around it.
pub fn read(rows: &[Vec<bool>]) -> Result<Decoded, String> {
    // Crop to the dark bounding box (finders reach three corners; the
    // bottom-right corner may be light, so use top/left/bottom/right separately).
    let h = rows.len();
    if h == 0 {
        return Err("empty".into());
    }
    let w = rows[0].len();
    if rows.iter().any(|r| r.len() != w) {
        return Err("ragged".into());
    }
    let mut top = usize::MAX;
    let mut left = usize::MAX;
    let mut bottom = 0;
    let mut right = 0;
    for (y, r) in rows.iter().enumerate() {
        for (x, &d) in r.iter().enumerate() {
            if d {
                top = top.min(y);
                left = left.min(x);
                bottom = bottom.max(y);
                right = right.max(x);
            }
        }
    }
    if top == usize::MAX {
        return Err("no dark modules".into());
    }
    let n = bottom - top + 1;
    if right - left + 1 != n {
        return Err(format!("not square: {} x {}", right - left + 1, n));
    }
    if n < 21 || (n - 17) % 4 != 0 || n > 177 {
        return Err(format!("bad size {n}"));
    }
    let grid = Grid {
        n,
        m: (0..n).map(|y| (0..n).map(|x| rows[top + y][left + x]).collect()).collect(),
    };
    decode(&grid)
}

fn decode(g: &Grid) -> Result<Decoded, String> {
    let n = g.n;
    let version = (n - 17) / 4;

    // --- Function map and pattern checks.
    let mut func = vec![vec![false; n]; n];
    // Finders with separators: check shape.
    for &(r0, c0) in &[(0usize, 0usize), (0, n - 7), (n - 7, 0)] {
        for dr in 0..7 {
            for dc in 0..7 {
                let ring = dr.min(dc).min(6 - dr).min(6 - dc);
                let want = ring != 1;
                if g.at(r0 + dr, c0 + dc) != want {
                    return Err(format!("finder at ({r0},{c0}) wrong at +({dr},{dc})"));
                }
            }
        }
    }
    // Separators are light.
    for i in 0..8 {
        let seps = [(7, i), (i, 7), (7, n - 1 - i), (i, n - 8), (n - 8, i), (n - 1 - i, 7)];
        for (r, c) in seps {
            if g.at(r, c) {
                return Err(format!("separator dark at ({r},{c})"));
            }
        }
    }
    for r in 0..9 {
        for c in 0..9 {
            func[r][c] = true;
        }
    }
    for r in 0..9 {
        for c in n - 8..n {
            func[r][c] = true;
        }
    }
    for r in n - 8..n {
        for c in 0..9 {
            func[r][c] = true;
        }
    }
    // Timing.
    for i in 8..n - 8 {
        if g.at(6, i) != (i % 2 == 0) || g.at(i, 6) != (i % 2 == 0) {
            return Err(format!("timing wrong at {i}"));
        }
        func[6][i] = true;
        func[i][6] = true;
    }
    // Alignment patterns, skipping any that would touch a finder area.
    let centres = alignment_centres(version);
    for &r in &centres {
        for &c in &centres {
            let overlaps = (r <= 8 && c <= 8) || (r <= 8 && c >= n - 9) || (r >= n - 9 && c <= 8);
            if overlaps {
                continue;
            }
            for dr in 0..5 {
                for dc in 0..5 {
                    let rr = r + dr - 2;
                    let cc = c + dc - 2;
                    let ring = dr.min(dc).min(4 - dr).min(4 - dc);
                    if g.at(rr, cc) != (ring != 1) {
                        return Err(format!("alignment ({r},{c}) wrong"));
                    }
                    func[rr][cc] = true;
                }
            }
        }
    }
    // Dark module.
    if !g.at(n - 8, 8) {
        return Err("dark module is light".into());
    }

    // --- Format information, MSB first.
    let copy_a: [(usize, usize); 15] = [
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 7),
        (8, 8),
        (7, 8),
        (5, 8),
        (4, 8),
        (3, 8),
        (2, 8),
        (1, 8),
        (0, 8),
    ];
    let mut copy_b = Vec::new();
    for k in 0..7 {
        copy_b.push((n - 1 - k, 8));
    }
    for k in 0..8 {
        copy_b.push((8, n - 8 + k));
    }
    let read_bits = |cells: &[(usize, usize)]| -> u32 { cells.iter().fold(0u32, |acc, &(r, c)| (acc << 1) | u32::from(g.at(r, c))) };
    let fa = read_bits(&copy_a);
    let fb = read_bits(&copy_b);
    if fa != fb {
        return Err(format!("format copies differ: {fa:015b} vs {fb:015b}"));
    }
    let unmasked = fa ^ 0b101010000010010;
    if poly_mod(unmasked, 0b10100110111) != 0 {
        return Err(format!("format BCH check failed: {fa:015b}"));
    }
    let level = match unmasked >> 13 {
        0b01 => 'L',
        0b00 => 'M',
        0b11 => 'Q',
        _ => 'H',
    };
    let level_idx = "LMQH".find(level).unwrap_or(0);
    let mask = ((unmasked >> 10) & 7) as u8;

    // --- Version information.
    if version >= 7 {
        let mut va = 0u32;
        let mut vb = 0u32;
        for i in 0..18 {
            let r = i / 3;
            let c = n - 11 + i % 3;
            va |= u32::from(g.at(r, c)) << i;
            vb |= u32::from(g.at(c, r)) << i;
            func[r][c] = true;
            func[c][r] = true;
        }
        if va != vb {
            return Err("version copies differ".into());
        }
        if poly_mod(va, 0b1111100100101) != 0 {
            return Err("version BCH check failed".into());
        }
        if (va >> 12) as usize != version {
            return Err(format!("version info says {} but size says {version}", va >> 12));
        }
    }

    // --- Read data modules in the zigzag, unmasking.
    let invert = |row: usize, col: usize| -> bool {
        let (r, c) = (row, col);
        match mask {
            0 => (r + c) % 2 == 0,
            1 => r % 2 == 0,
            2 => c % 3 == 0,
            3 => (r + c) % 3 == 0,
            4 => ((r / 2) + (c / 3)) % 2 == 0,
            5 => (r * c) % 2 + (r * c) % 3 == 0,
            6 => ((r * c) % 2 + (r * c) % 3) % 2 == 0,
            _ => ((r * c) % 3 + (r + c) % 2) % 2 == 0,
        }
    };
    let mut bits = Vec::new();
    let mut col = n as isize - 1;
    let mut up = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for k in 0..n {
            let row = if up { n - 1 - k } else { k };
            for c in [col as usize, col as usize - 1] {
                if !func[row][c] {
                    bits.push(g.at(row, c) ^ invert(row, c));
                }
            }
        }
        up = !up;
        col -= 2;
    }
    let total = bits.len() / 8;
    let remainder = &bits[total * 8..];
    if remainder.iter().any(|&b| b) {
        return Err("remainder bits not light".into());
    }
    let codewords: Vec<u8> = bits[..total * 8]
        .chunks(8)
        .map(|ch| ch.iter().fold(0u8, |a, &b| (a << 1) | u8::from(b)))
        .collect();

    // --- De-interleave.
    let blocks = BLOCKS[level_idx][version] as usize;
    let data_total = DATA_CODEWORDS[version][level_idx] as usize;
    let ecc_total = total - data_total;
    if !ecc_total.is_multiple_of(blocks) {
        return Err("ECC codewords do not divide into blocks".into());
    }
    let ecc_len = ecc_total / blocks;
    let long = total % blocks;
    let short_data = (data_total - long) / blocks;
    if short_data * blocks + long != data_total {
        return Err("data codewords do not divide into blocks".into());
    }
    let short = blocks - long;
    let data_len = |b: usize| short_data + usize::from(b >= short);
    let mut block_data: Vec<Vec<u8>> = vec![Vec::new(); blocks];
    let mut block_ecc: Vec<Vec<u8>> = vec![Vec::new(); blocks];
    let mut it = codewords.iter().copied();
    for i in 0..=short_data {
        for (b, bd) in block_data.iter_mut().enumerate() {
            if i < data_len(b) {
                bd.push(it.next().ok_or("ran out of codewords")?);
            }
        }
    }
    for _ in 0..ecc_len {
        for be in block_ecc.iter_mut() {
            be.push(it.next().ok_or("ran out of codewords")?);
        }
    }
    if it.next().is_some() {
        return Err("codewords left over".into());
    }

    // --- Reed-Solomon syndromes.
    for b in 0..blocks {
        let word: Vec<u8> = block_data[b].iter().chain(&block_ecc[b]).copied().collect();
        let mut alpha = 1u8;
        for j in 0..ecc_len {
            // Horner at alpha^j.
            let s = word.iter().fold(0u8, |acc, &c| gmul(acc, alpha) ^ c);
            if s != 0 {
                return Err(format!("block {b} syndrome {j} is {s}"));
            }
            alpha = gmul(alpha, 2);
        }
    }

    // --- Parse the bit stream.
    let data: Vec<u8> = block_data.concat();
    let mut r = BitReader { data: &data, pos: 0 };
    let class = match version {
        1..=9 => 0,
        10..=26 => 1,
        _ => 2,
    };
    let mut segments = Vec::new();
    let mut bytes = Vec::new();
    const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    loop {
        if r.left() < 4 {
            break;
        }
        let mode = r.take(4)?;
        match mode {
            0 => {
                r.pos -= 4;
                break;
            }
            1 => {
                let count = r.take([10, 12, 14][class])? as usize;
                let mut s = String::new();
                let mut left = count;
                while left > 0 {
                    let k = left.min(3);
                    let v = r.take([0, 4, 7, 10][k])?;
                    if v >= [1, 10, 100, 1000][k] {
                        return Err("numeric group too large".into());
                    }
                    s.push_str(&format!("{v:0width$}", width = k));
                    left -= k;
                }
                bytes.extend_from_slice(s.as_bytes());
                segments.push(Seg::Numeric(s));
            }
            2 => {
                let count = r.take([9, 11, 13][class])? as usize;
                let mut s = String::new();
                let mut left = count;
                while left > 0 {
                    if left >= 2 {
                        let v = r.take(11)? as usize;
                        if v >= 45 * 45 {
                            return Err("alphanumeric pair too large".into());
                        }
                        s.push(ALNUM[v / 45] as char);
                        s.push(ALNUM[v % 45] as char);
                        left -= 2;
                    } else {
                        let v = r.take(6)? as usize;
                        if v >= 45 {
                            return Err("alphanumeric char too large".into());
                        }
                        s.push(ALNUM[v] as char);
                        left -= 1;
                    }
                }
                bytes.extend_from_slice(s.as_bytes());
                segments.push(Seg::Alnum(s));
            }
            4 => {
                let count = r.take([8, 16, 16][class])? as usize;
                let mut v = Vec::with_capacity(count);
                for _ in 0..count {
                    v.push(r.take(8)? as u8);
                }
                bytes.extend_from_slice(&v);
                segments.push(Seg::Byte(v));
            }
            7 => {
                let first = r.take(8)?;
                let value = if first & 0x80 == 0 {
                    first
                } else if first & 0xC0 == 0x80 {
                    ((first & 0x3F) << 8) | r.take(8)?
                } else if first & 0xE0 == 0xC0 {
                    ((first & 0x1F) << 16) | r.take(16)?
                } else {
                    return Err("bad ECI designator".into());
                };
                segments.push(Seg::Eci(value));
            }
            m => return Err(format!("unknown mode {m:04b}")),
        }
    }
    let data_bits = r.pos;
    // Terminator: up to 4 zero bits, then zero bits to a byte boundary.
    let term = r.left().min(4);
    if r.take(term)? != 0 {
        return Err("terminator not zero".into());
    }
    let to_byte = (8 - r.pos % 8) % 8;
    if r.take(to_byte)? != 0 {
        return Err("bit padding not zero".into());
    }
    let mut pad = 0xECu32;
    while r.left() >= 8 {
        let b = r.take(8)?;
        if b != pad {
            return Err(format!("pad byte {b:#x}, expected {pad:#x}"));
        }
        pad = if pad == 0xEC { 0x11 } else { 0xEC };
    }
    if r.left() != 0 {
        return Err("stray bits".into());
    }
    Ok(Decoded {
        version: version as u8,
        level,
        mask,
        segments,
        bytes,
        data_bits,
    })
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl BitReader<'_> {
    fn left(&self) -> usize {
        self.data.len() * 8 - self.pos
    }
    fn take(&mut self, n: usize) -> Result<u32, String> {
        if n > self.left() {
            return Err(format!("needed {n} bits, {} left", self.left()));
        }
        let mut v = 0u32;
        for _ in 0..n {
            let byte = self.data[self.pos / 8];
            v = (v << 1) | u32::from((byte >> (7 - self.pos % 8)) & 1);
            self.pos += 1;
        }
        Ok(v)
    }
}

/// Reads a code straight from the crate's type.
pub fn read_qr(qr: &tools_qr::QrCode) -> Result<Decoded, String> {
    read(&qr.to_matrix(4))
}
