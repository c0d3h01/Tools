//! CRC-32 (slice-by-8) and Adler-32.

/// Eight 256-entry tables for slice-by-8 CRC-32, built at compile time.
static CRC_TABLES: [[u32; 256]; 8] = build_crc_tables();

const fn build_crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut s = 1;
    while s < 8 {
        let mut i = 0;
        while i < 256 {
            let prev = t[s - 1][i];
            t[s][i] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            i += 1;
        }
        s += 1;
    }
    t
}

/// Advances a raw (pre-inverted) CRC-32 register over `data`.
pub(crate) fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    let t = &CRC_TABLES;
    let mut chunks = data.chunks_exact(8);
    for c in &mut chunks {
        let lo = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ crc;
        let hi = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
        crc = t[7][(lo & 0xFF) as usize]
            ^ t[6][((lo >> 8) & 0xFF) as usize]
            ^ t[5][((lo >> 16) & 0xFF) as usize]
            ^ t[4][(lo >> 24) as usize]
            ^ t[3][(hi & 0xFF) as usize]
            ^ t[2][((hi >> 8) & 0xFF) as usize]
            ^ t[1][((hi >> 16) & 0xFF) as usize]
            ^ t[0][(hi >> 24) as usize];
    }
    for &b in chunks.remainder() {
        crc = (crc >> 8) ^ t[0][((crc ^ b as u32) & 0xFF) as usize];
    }
    crc
}

/// Largest n such that 255·n·(n+1)/2 + (n+1)·(65521-1) fits in a u32.
const NMAX: usize = 5552;
const MOD_ADLER: u32 = 65521;

/// Advances an Adler-32 value over `data`.
pub(crate) fn adler32_update(adler: u32, data: &[u8]) -> u32 {
    let mut a = adler & 0xFFFF;
    let mut b = adler >> 16;
    for chunk in data.chunks(NMAX) {
        let mut quads = chunk.chunks_exact(4);
        for q in &mut quads {
            a += q[0] as u32;
            b += a;
            a += q[1] as u32;
            b += a;
            a += q[2] as u32;
            b += a;
            a += q[3] as u32;
            b += a;
        }
        for &x in quads.remainder() {
            a += x as u32;
            b += a;
        }
        a %= MOD_ADLER;
        b %= MOD_ADLER;
    }
    (b << 16) | a
}

/// Incremental Adler-32.
///
/// ```
/// let a = tools_flate::Adler32::new().update(b"Wiki").update(b"pedia").finish();
/// assert_eq!(a, tools_flate::adler32(b"Wikipedia"));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Adler32(u32);

impl Default for Adler32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Adler32 {
    /// A fresh checksum (value 1).
    pub fn new() -> Self {
        Adler32(1)
    }
    /// Feed bytes.
    #[must_use]
    pub fn update(self, data: &[u8]) -> Self {
        Adler32(adler32_update(self.0, data))
    }
    /// The final value.
    pub fn finish(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc_bitwise(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    #[test]
    fn crc_known_answers() {
        assert_eq!(!crc32_update(!0, b""), 0);
        assert_eq!(!crc32_update(!0, b"123456789"), 0xCBF4_3926);
        assert_eq!(!crc32_update(!0, b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
    }

    #[test]
    fn crc_matches_bitwise_all_lengths() {
        let data: Vec<u8> = (0..300u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        for n in 0..data.len() {
            assert_eq!(!crc32_update(!0, &data[..n]), crc_bitwise(&data[..n]), "len {n}");
        }
    }

    #[test]
    fn adler_known_answers() {
        assert_eq!(adler32_update(1, b""), 1);
        assert_eq!(adler32_update(1, b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32_update(1, b"123456789"), 0x091E_01DE);
    }

    #[test]
    fn adler_large_all_ff_no_overflow() {
        let data = vec![0xFFu8; 100_000];
        let mut a = 1u32;
        let mut b = 0u32;
        for &x in &data {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        assert_eq!(adler32_update(1, &data), (b << 16) | a);
        // Split anywhere gives the same answer.
        let s = adler32_update(adler32_update(1, &data[..12345]), &data[12345..]);
        assert_eq!(s, (b << 16) | a);
    }
}
