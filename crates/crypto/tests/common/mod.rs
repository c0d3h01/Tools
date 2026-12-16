//! Shared helpers for the integration tests.
#![allow(dead_code)]

/// splitmix64, matching `SplitMix` in tests/data/gen_vectors.py.
pub struct SplitMix(u64);

impl SplitMix {
    pub fn new(seed: u64) -> Self {
        SplitMix(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(n + 8);
        while out.len() < n {
            out.extend_from_slice(&self.next_u64().to_le_bytes());
        }
        out.truncate(n);
        out
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

/// Hex field where `-` means empty.
pub fn hex_field(s: &str) -> Vec<u8> {
    if s == "-" {
        Vec::new()
    } else {
        tools_crypto::from_hex(s).expect("fixture hex")
    }
}

/// Non-comment, non-empty lines of a fixture, split on spaces.
pub fn rows(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split(' ').collect())
        .collect()
}

pub fn h(s: &str) -> Vec<u8> {
    tools_crypto::from_hex(s).expect("test hex")
}
