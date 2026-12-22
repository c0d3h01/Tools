//! Shared helpers for the integration tests (included with `mod common`).
#![allow(dead_code)]

/// Small deterministic PRNG (xorshift64*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// Uniform random bytes.
pub fn random(rng: &mut Rng, n: usize) -> Vec<u8> {
    rng.bytes(n)
}

/// Long runs and short repeated patterns.
pub fn repetitive(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(n);
    while v.len() < n {
        match rng.below(3) {
            0 => {
                let b = rng.next() as u8;
                let r = 1 + rng.below(300) as usize;
                v.extend(std::iter::repeat_n(b, r));
            }
            1 => {
                let k = 1 + rng.below(8) as usize;
                let p = rng.bytes(k);
                let r = 1 + rng.below(50) as usize;
                for _ in 0..r {
                    v.extend_from_slice(&p);
                }
            }
            _ => {
                if v.len() > 10 {
                    let start = rng.below(v.len() as u64) as usize;
                    let len = (rng.below(300) as usize).min(v.len() - start);
                    let copy = v[start..start + len].to_vec();
                    v.extend_from_slice(&copy);
                } else {
                    v.push(rng.next() as u8);
                }
            }
        }
    }
    v.truncate(n);
    v
}

/// Word-like text with a skewed vocabulary.
pub fn text(rng: &mut Rng, n: usize) -> Vec<u8> {
    const WORDS: &[&str] = &[
        "the",
        "of",
        "and",
        "to",
        "in",
        "a",
        "is",
        "that",
        "for",
        "it",
        "as",
        "was",
        "with",
        "be",
        "by",
        "on",
        "not",
        "he",
        "this",
        "are",
        "or",
        "his",
        "from",
        "at",
        "which",
        "but",
        "have",
        "an",
        "had",
        "they",
        "you",
        "were",
        "their",
        "one",
        "all",
        "we",
        "document",
        "page",
        "compression",
        "window",
        "stream",
        "image",
        "insurance",
        "policy",
    ];
    let mut v = Vec::with_capacity(n + 16);
    while v.len() < n {
        let r = rng.below(1000) as usize;
        let idx = (r * r / 1000 * WORDS.len()) / 1000;
        v.extend_from_slice(WORDS[idx.min(WORDS.len() - 1)].as_bytes());
        v.push(match rng.below(20) {
            0 => b'\n',
            1 => b',',
            2 => b'.',
            _ => b' ',
        });
        if rng.below(30) == 0 {
            v.extend_from_slice(format!("{}", rng.below(100000)).as_bytes());
        }
    }
    v.truncate(n);
    v
}

/// Read a fixture from tests/data.
pub fn fixture(name: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
