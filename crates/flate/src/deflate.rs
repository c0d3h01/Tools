//! DEFLATE encoder: LZ77 with hash chains, exact per-block cost model.

use crate::bits::BitWriter;
use crate::huffman::{canonical_codes, code_lengths};
use crate::tables::{dist_code, CLEN_ORDER, DIST_BASE, DIST_EXTRA, FIXED_DIST, FIXED_LIT, LEN_BASE, LEN_CODE, LEN_EXTRA};

const WSIZE: usize = 32768;
const WMASK: usize = WSIZE - 1;
const HASH_BITS: u32 = 15;
const HASH_SIZE: usize = 1 << HASH_BITS;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
/// A 3-byte match further back than this costs more than three literals.
const TOO_FAR: usize = 4096;
const MAX_STORED: usize = 65535;

/// Search parameters for one level.
#[derive(Clone, Copy)]
struct Params {
    /// Quarter the chain once the previous match is this long.
    good: usize,
    /// Lazy levels: don't look for a better match once this long.
    /// Greedy levels: hash positions inside a match only up to this length.
    lazy: usize,
    /// Stop searching at a match this long.
    nice: usize,
    /// Most candidates to try.
    chain: u32,
    lazy_mode: bool,
    /// Tokens per block before it is flushed.
    block_tokens: usize,
    /// Try splitting full blocks in halves.
    split: bool,
}

fn params(level: u8) -> Params {
    let (good, lazy, nice, chain, lazy_mode) = match level {
        1 => (4, 4, 8, 4, false),
        2 => (4, 5, 16, 8, false),
        3 => (4, 6, 32, 32, false),
        4 => (4, 4, 16, 16, true),
        5 => (8, 16, 32, 32, true),
        6 => (8, 16, 128, 128, true),
        7 => (8, 32, 128, 256, true),
        8 => (32, 128, 258, 1024, true),
        _ => (32, 258, 258, 4096, true),
    };
    Params {
        good,
        lazy,
        nice,
        chain,
        lazy_mode,
        block_tokens: if level <= 3 { 16384 } else { 32768 },
        split: level >= 6,
    }
}

/// Compresses `data` to a raw DEFLATE stream.
pub(crate) fn deflate(data: &[u8], level: u8) -> Vec<u8> {
    let level = level.min(9);
    let mut bw = BitWriter::with_capacity(data.len() / 2 + 64);
    if level == 0 {
        write_stored(&mut bw, data, true);
        return bw.finish();
    }
    let p = params(level);
    let mut enc = Encoder {
        data,
        head: vec![0u32; HASH_SIZE],
        prev: vec![0u32; WSIZE],
        tokens: Vec::with_capacity(p.block_tokens.min(data.len() + 1)),
        block_start: 0,
        covered: 0,
        bw,
        p,
        fixed: FixedCodes::new(),
    };
    if p.lazy_mode {
        enc.run_lazy();
    } else {
        enc.run_greedy();
    }
    enc.flush(true);
    enc.bw.finish()
}

/// Writes `data` as stored blocks (at least one).
fn write_stored(bw: &mut BitWriter, data: &[u8], last: bool) {
    let mut chunks = data.chunks(MAX_STORED).peekable();
    if chunks.peek().is_none() {
        bw.put(last as u32, 1);
        bw.put(0, 2);
        bw.align();
        bw.put_bytes(&[0, 0, 0xFF, 0xFF]);
        return;
    }
    while let Some(c) = chunks.next() {
        let fin = last && chunks.peek().is_none();
        bw.put(fin as u32, 1);
        bw.put(0, 2);
        bw.align();
        let len = c.len() as u16;
        let mut hdr = [0u8; 4];
        hdr[..2].copy_from_slice(&len.to_le_bytes());
        hdr[2..].copy_from_slice(&(!len).to_le_bytes());
        bw.put_bytes(&hdr);
        bw.put_bytes(c);
    }
}

/// Exact bit cost of storing `n` bytes starting at bit position `bitpos`.
fn stored_cost(bitpos: u64, n: usize) -> u64 {
    let chunks = n.div_ceil(MAX_STORED).max(1) as u64;
    let first_pad = (8 - (bitpos + 3) % 8) % 8;
    // First chunk: 3 + pad + 32; later chunks start aligned: 3 + 5 + 32.
    3 + first_pad + 32 + (chunks - 1) * 40 + n as u64 * 8
}

struct FixedCodes {
    lit: [u16; 288],
    dist: [u16; 32],
}

impl FixedCodes {
    fn new() -> Self {
        let mut lit = [0u16; 288];
        let mut dist = [0u16; 32];
        canonical_codes(&FIXED_LIT, &mut lit);
        canonical_codes(&FIXED_DIST, &mut dist);
        FixedCodes { lit, dist }
    }
}

#[inline]
fn token_match(len: usize, dist: usize) -> u32 {
    ((dist as u32) << 16) | len as u32
}

struct Encoder<'a> {
    data: &'a [u8],
    head: Vec<u32>,
    prev: Vec<u32>,
    tokens: Vec<u32>,
    /// First input byte of the current block.
    block_start: usize,
    /// Input bytes covered by tokens so far.
    covered: usize,
    bw: BitWriter,
    p: Params,
    fixed: FixedCodes,
}

impl Encoder<'_> {
    #[inline]
    fn hash(&self, pos: usize) -> usize {
        match self.data.get(pos..pos + 3) {
            Some(b) => {
                let v = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
                (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
            }
            None => 0,
        }
    }

    /// Inserts `pos` (which must have 3 bytes after it) and returns the old head.
    #[inline]
    fn insert(&mut self, pos: usize) -> u32 {
        let h = self.hash(pos);
        let old = self.head[h];
        self.head[h] = (pos as u32).wrapping_add(1);
        self.prev[pos & WMASK] = old;
        old
    }

    /// Longest match at `pos` longer than `best`, starting from chain `cand`.
    /// Returns (len, dist); len <= `best` means none found.
    fn longest(&self, pos: usize, mut cand: u32, best: usize) -> (usize, usize) {
        let data = self.data;
        let max_len = MAX_MATCH.min(data.len() - pos);
        let mut best_len = best;
        let mut best_dist = 0;
        if max_len < MIN_MATCH || best_len >= max_len {
            return (best_len, 0);
        }
        let nice = self.p.nice.min(max_len);
        let mut chain = self.p.chain;
        if best_len >= self.p.good {
            chain = (chain >> 2).max(1);
        }
        let mut last_delta = 0usize;
        while cand != 0 {
            let c = cand.wrapping_sub(1);
            let delta = (pos as u32).wrapping_sub(c) as usize;
            if delta <= last_delta || delta > WSIZE || delta > pos {
                break;
            }
            last_delta = delta;
            let p = pos - delta;
            // Cheap rejections first: the two bytes ending at the current
            // best length, then the first two bytes.
            if pair(data, p + best_len - 1) == pair(data, pos + best_len - 1) && pair(data, p) == pair(data, pos) {
                let l = match_len(data, p, pos, max_len);
                if l > best_len {
                    best_len = l;
                    best_dist = delta;
                    if l >= nice {
                        break;
                    }
                }
            }
            chain -= 1;
            if chain == 0 {
                break;
            }
            cand = self.prev[p & WMASK];
        }
        if best_len == MIN_MATCH && best_dist > TOO_FAR {
            return (best, 0);
        }
        (best_len, best_dist)
    }

    #[inline]
    fn push(&mut self, tok: u32, n: usize) {
        self.tokens.push(tok);
        self.covered += n;
        if self.tokens.len() >= self.p.block_tokens {
            self.flush(false);
        }
    }

    fn run_greedy(&mut self) {
        let n = self.data.len();
        let mut pos = 0;
        while pos < n {
            let head = if pos + MIN_MATCH <= n { self.insert(pos) } else { 0 };
            let (len, dist) = if head != 0 {
                self.longest(pos, head, MIN_MATCH - 1)
            } else {
                (0, 0)
            };
            if len >= MIN_MATCH && dist > 0 {
                self.push(token_match(len, dist), len);
                if len <= self.p.lazy {
                    for q in pos + 1..pos + len {
                        if q + MIN_MATCH <= n {
                            self.insert(q);
                        }
                    }
                }
                pos += len;
            } else {
                self.push(self.data[pos] as u32, 1);
                pos += 1;
            }
        }
    }

    fn run_lazy(&mut self) {
        let n = self.data.len();
        let mut pos = 0;
        // The byte at pos-1 is not yet emitted; `prev` is its match.
        let mut pending = false;
        let mut prev = (MIN_MATCH - 1, 0usize);
        while pos < n {
            let head = if pos + MIN_MATCH <= n { self.insert(pos) } else { 0 };
            let mut cur = (MIN_MATCH - 1, 0usize);
            if head != 0 && prev.0 < self.p.lazy {
                let found = self.longest(pos, head, prev.0.max(MIN_MATCH - 1));
                if found.1 != 0 {
                    cur = found;
                }
            }
            if pending && prev.0 >= MIN_MATCH && cur.0 <= prev.0 {
                let end = pos - 1 + prev.0;
                // Hash the rest of the match before tokens may flush.
                for q in pos + 1..end {
                    if q + MIN_MATCH <= n {
                        self.insert(q);
                    }
                }
                self.push(token_match(prev.0, prev.1), prev.0);
                pos = end;
                pending = false;
                prev = (MIN_MATCH - 1, 0);
            } else {
                if pending {
                    self.push(self.data[pos - 1] as u32, 1);
                }
                pending = true;
                prev = cur;
                pos += 1;
            }
        }
        if pending {
            self.push(self.data[n - 1] as u32, 1);
        }
    }

    /// Writes the buffered tokens as one or more blocks.
    fn flush(&mut self, last: bool) {
        let tokens = std::mem::take(&mut self.tokens);
        let data = self.data;
        let raw = &data[self.block_start..self.covered];
        let depth = if self.p.split && tokens.len() >= 4096 { 3 } else { 0 };
        let mut pieces = Vec::new();
        split_tokens(&tokens, raw, depth, &mut pieces);
        let count = pieces.len();
        for (i, (t, r)) in pieces.into_iter().enumerate() {
            write_block(&mut self.bw, &self.fixed, t, r, last && i + 1 == count);
        }
        self.block_start = self.covered;
        self.tokens = tokens;
        self.tokens.clear();
    }
}

/// Two bytes at `i` as a number (`None` past the end).
#[inline]
fn pair(data: &[u8], i: usize) -> Option<u16> {
    data.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

/// Bytes matched between `data[a..]` and `data[b..]`, up to `max` (a < b).
#[inline]
fn match_len(data: &[u8], a: usize, b: usize, max: usize) -> usize {
    let mut l = 0;
    while l + 8 <= max {
        let (Some(x), Some(y)) = (data.get(a + l..a + l + 8), data.get(b + l..b + l + 8)) else {
            break;
        };
        let mut xa = [0u8; 8];
        let mut ya = [0u8; 8];
        xa.copy_from_slice(x);
        ya.copy_from_slice(y);
        let diff = u64::from_le_bytes(xa) ^ u64::from_le_bytes(ya);
        if diff != 0 {
            return l + (diff.trailing_zeros() / 8) as usize;
        }
        l += 8;
    }
    while l < max {
        match (data.get(a + l), data.get(b + l)) {
            (Some(x), Some(y)) if x == y => l += 1,
            _ => break,
        }
    }
    l
}

/// Input bytes covered by a token.
#[inline]
fn token_bytes(t: u32) -> usize {
    if t >> 16 == 0 {
        1
    } else {
        (t & 0xFFFF) as usize
    }
}

/// Splits a token run recursively while halves are cheaper than the whole.
fn split_tokens<'t, 'r>(tokens: &'t [u32], raw: &'r [u8], depth: u32, out: &mut Vec<(&'t [u32], &'r [u8])>) {
    if depth == 0 || tokens.len() < 1024 {
        out.push((tokens, raw));
        return;
    }
    let mid = tokens.len() / 2;
    let (a, b) = tokens.split_at(mid);
    let a_bytes: usize = a.iter().map(|&t| token_bytes(t)).sum();
    let (ra, rb) = raw.split_at(a_bytes.min(raw.len()));
    let whole = Stats::new(tokens).best_cost(raw.len());
    let halves = Stats::new(a).best_cost(ra.len()) + Stats::new(b).best_cost(rb.len());
    if halves < whole {
        split_tokens(a, ra, depth - 1, out);
        split_tokens(b, rb, depth - 1, out);
    } else {
        out.push((tokens, raw));
    }
}

/// Symbol statistics and the dynamic code for one block.
struct Stats {
    lit_freq: [u32; 286],
    dist_freq: [u32; 30],
    lit_len: [u8; 286],
    dist_len: [u8; 30],
    /// Extra bits of all length and distance codes.
    extra_bits: u64,
}

impl Stats {
    fn new(tokens: &[u32]) -> Self {
        let mut lit_freq = [0u32; 286];
        let mut dist_freq = [0u32; 30];
        let mut extra_bits = 0u64;
        for &t in tokens {
            let d = t >> 16;
            if d == 0 {
                lit_freq[(t & 0xFF) as usize] += 1;
            } else {
                let lc = LEN_CODE[((t & 0xFFFF) as usize - 3) & 255] as usize;
                lit_freq[257 + lc] += 1;
                let dc = dist_code(d);
                dist_freq[dc] += 1;
                extra_bits += LEN_EXTRA[lc] as u64 + DIST_EXTRA[dc] as u64;
            }
        }
        lit_freq[256] = 1;
        let mut lit_len = [0u8; 286];
        let mut dist_len = [0u8; 30];
        code_lengths(&lit_freq, 15, &mut lit_len);
        code_lengths(&dist_freq, 15, &mut dist_len);
        Stats {
            lit_freq,
            dist_freq,
            lit_len,
            dist_len,
            extra_bits,
        }
    }

    fn fixed_cost(&self) -> u64 {
        let mut c = 3 + self.extra_bits;
        for (f, l) in self.lit_freq.iter().zip(FIXED_LIT.iter()) {
            c += *f as u64 * *l as u64;
        }
        for f in &self.dist_freq {
            c += *f as u64 * 5;
        }
        c
    }

    fn dynamic(&self) -> DynHeader {
        DynHeader::new(&self.lit_len, &self.dist_len)
    }

    fn dynamic_cost(&self, h: &DynHeader) -> u64 {
        let mut c = 3 + h.bits + self.extra_bits;
        for (f, l) in self.lit_freq.iter().zip(self.lit_len.iter()) {
            c += *f as u64 * *l as u64;
        }
        for (f, l) in self.dist_freq.iter().zip(self.dist_len.iter()) {
            c += *f as u64 * *l as u64;
        }
        c
    }

    /// Cheapest of the three block types, assuming worst-case stored padding.
    fn best_cost(&self, raw_len: usize) -> u64 {
        let d = self.dynamic_cost(&self.dynamic());
        d.min(self.fixed_cost()).min(stored_cost(0, raw_len))
    }
}

/// The header of a dynamic block: run-length coded code lengths.
struct DynHeader {
    hlit: usize,
    hdist: usize,
    hclen: usize,
    /// (symbol 0..=18, extra value)
    rle: Vec<(u8, u8)>,
    clen_len: [u8; 19],
    clen_code: [u16; 19],
    /// Header size in bits after the 3 block-type bits.
    bits: u64,
}

impl DynHeader {
    fn new(lit_len: &[u8; 286], dist_len: &[u8; 30]) -> Self {
        let hlit = lit_len.iter().rposition(|&l| l != 0).map_or(0, |i| i + 1).max(257);
        let hdist = dist_len.iter().rposition(|&l| l != 0).map_or(0, |i| i + 1).max(1);
        let mut all = Vec::with_capacity(hlit + hdist);
        all.extend_from_slice(&lit_len[..hlit]);
        all.extend_from_slice(&dist_len[..hdist]);
        let rle = rle_lengths(&all);
        let mut freq = [0u32; 19];
        for &(s, _) in &rle {
            freq[s as usize] += 1;
        }
        let mut clen_len = [0u8; 19];
        code_lengths(&freq, 7, &mut clen_len);
        let mut clen_code = [0u16; 19];
        canonical_codes(&clen_len, &mut clen_code);
        let hclen = CLEN_ORDER.iter().rposition(|&s| clen_len[s] != 0).map_or(0, |i| i + 1).max(4);
        let mut bits = 14 + 3 * hclen as u64;
        for &(s, _) in &rle {
            bits += clen_len[s as usize] as u64
                + match s {
                    16 => 2,
                    17 => 3,
                    18 => 7,
                    _ => 0,
                };
        }
        DynHeader {
            hlit,
            hdist,
            hclen,
            rle,
            clen_len,
            clen_code,
            bits,
        }
    }

    fn write(&self, bw: &mut BitWriter) {
        bw.put((self.hlit - 257) as u32, 5);
        bw.put((self.hdist - 1) as u32, 5);
        bw.put((self.hclen - 4) as u32, 4);
        for &s in &CLEN_ORDER[..self.hclen] {
            bw.put(self.clen_len[s] as u32, 3);
        }
        for &(s, x) in &self.rle {
            let s = s as usize;
            bw.put(self.clen_code[s] as u32, self.clen_len[s] as u32);
            match s {
                16 => bw.put(x as u32, 2),
                17 => bw.put(x as u32, 3),
                18 => bw.put(x as u32, 7),
                _ => {}
            }
        }
    }
}

/// Run-length codes a code-length sequence with symbols 16, 17 and 18.
fn rle_lengths(lens: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::with_capacity(lens.len());
    let mut i = 0;
    while i < lens.len() {
        let v = lens[i];
        let mut run = lens[i..].iter().take_while(|&&x| x == v).count();
        i += run;
        if v == 0 {
            while run >= 11 {
                let r = run.min(138);
                out.push((18, (r - 11) as u8));
                run -= r;
            }
            if run >= 3 {
                out.push((17, (run - 3) as u8));
                run = 0;
            }
        } else {
            out.push((v, 0));
            run -= 1;
            while run >= 3 {
                let r = run.min(6);
                out.push((16, (r - 3) as u8));
                run -= r;
            }
        }
        for _ in 0..run {
            out.push((v, 0));
        }
    }
    out
}

/// Writes one block of tokens in the cheapest of the three forms.
fn write_block(bw: &mut BitWriter, fixed: &FixedCodes, tokens: &[u32], raw: &[u8], last: bool) {
    let stats = Stats::new(tokens);
    let dyn_hdr = stats.dynamic();
    let dyn_cost = stats.dynamic_cost(&dyn_hdr);
    let fixed_cost = stats.fixed_cost();
    let stored = stored_cost(bw.bit_len(), raw.len());
    if stored < dyn_cost.min(fixed_cost) {
        write_stored(bw, raw, last);
        return;
    }
    if fixed_cost <= dyn_cost {
        bw.put(last as u32, 1);
        bw.put(1, 2);
        write_tokens(bw, tokens, &fixed.lit, &FIXED_LIT, &fixed.dist, &FIXED_DIST);
    } else {
        bw.put(last as u32, 1);
        bw.put(2, 2);
        dyn_hdr.write(bw);
        let mut lc = [0u16; 286];
        let mut dc = [0u16; 30];
        canonical_codes(&stats.lit_len, &mut lc);
        canonical_codes(&stats.dist_len, &mut dc);
        write_tokens(bw, tokens, &lc, &stats.lit_len, &dc, &stats.dist_len);
    }
}

fn write_tokens(bw: &mut BitWriter, tokens: &[u32], lcode: &[u16], llen: &[u8], dcode: &[u16], dlen: &[u8]) {
    for &t in tokens {
        let d = t >> 16;
        if d == 0 {
            let s = (t & 0xFF) as usize;
            bw.put(lcode[s] as u32, llen[s] as u32);
        } else {
            let len = (t & 0xFFFF) as usize;
            let li = LEN_CODE[(len - 3) & 255] as usize;
            let s = 257 + li;
            let l = llen[s] as u32;
            let eb = LEN_EXTRA[li] as u32;
            bw.put(lcode[s] as u32 | ((len as u32 - LEN_BASE[li] as u32) << l), l + eb);
            let di = dist_code(d);
            let l = dlen[di] as u32;
            let eb = DIST_EXTRA[di] as u32;
            bw.put(dcode[di] as u32 | ((d - DIST_BASE[di] as u32) << l), l + eb);
        }
    }
    bw.put(lcode[256] as u32, llen[256] as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_examples() {
        assert_eq!(rle_lengths(&[0; 2]), vec![(0, 0), (0, 0)]);
        assert_eq!(rle_lengths(&[0; 3]), vec![(17, 0)]);
        assert_eq!(rle_lengths(&[0; 11]), vec![(18, 0)]);
        assert_eq!(rle_lengths(&[0; 139]), vec![(18, 127), (0, 0)]);
        assert_eq!(rle_lengths(&[5; 4]), vec![(5, 0), (16, 0)]);
        assert_eq!(rle_lengths(&[5; 3]), vec![(5, 0), (5, 0), (5, 0)]);
        assert_eq!(rle_lengths(&[5; 8]), vec![(5, 0), (16, 3), (5, 0)]);
    }

    #[test]
    fn stored_cost_matches_writer() {
        for start_bits in 0..8u32 {
            for n in [0usize, 1, 100, 65535, 65536, 140000] {
                let data = vec![7u8; n];
                let mut bw = BitWriter::with_capacity(0);
                bw.put(0, start_bits);
                let before = bw.bit_len();
                let est = stored_cost(before, n);
                write_stored(&mut bw, &data, false);
                assert_eq!(bw.bit_len() - before, est, "n={n} start={start_bits}");
            }
        }
    }

    #[test]
    fn dynamic_cost_matches_writer() {
        let data: Vec<u8> = b"abracadabra, abracadabra! the cat sat on the mat. "
            .iter()
            .cycle()
            .take(5000)
            .copied()
            .collect();
        let mut tokens: Vec<u32> = data[..300].iter().map(|&b| b as u32).collect();
        tokens.push(token_match(258, 51));
        tokens.push(token_match(3, 30000));
        let s = Stats::new(&tokens);
        let h = s.dynamic();
        let est = s.dynamic_cost(&h);
        let mut bw = BitWriter::with_capacity(0);
        let fixed = FixedCodes::new();
        // Force dynamic by writing it directly.
        bw.put(0, 1);
        bw.put(2, 2);
        h.write(&mut bw);
        let mut lc = [0u16; 286];
        let mut dc = [0u16; 30];
        canonical_codes(&s.lit_len, &mut lc);
        canonical_codes(&s.dist_len, &mut dc);
        write_tokens(&mut bw, &tokens, &lc, &s.lit_len, &dc, &s.dist_len);
        assert_eq!(bw.bit_len(), est);

        let mut bw = BitWriter::with_capacity(0);
        bw.put(0, 1);
        bw.put(1, 2);
        write_tokens(&mut bw, &tokens, &fixed.lit, &FIXED_LIT, &fixed.dist, &FIXED_DIST);
        assert_eq!(bw.bit_len(), s.fixed_cost());
    }
}
