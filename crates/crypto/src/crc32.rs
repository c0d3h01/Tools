//! CRC-32 with the IEEE polynomial (as in zip, gzip and PNG). A checksum
//! against accidental damage, not a cryptographic hash.

const fn make_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

static TABLE: [u32; 256] = make_table();

/// Incremental CRC-32. `Clone` forks the state.
#[derive(Clone, Debug)]
pub struct Crc32 {
    crc: u32,
}

impl Crc32 {
    /// Checksum length in bytes.
    pub const OUTPUT_LEN: usize = 4;

    /// A fresh checksum.
    pub const fn new() -> Self {
        Crc32 { crc: 0xffff_ffff }
    }

    /// Feeds more bytes.
    pub fn update(&mut self, data: &[u8]) {
        let mut c = self.crc;
        for &b in data {
            c = TABLE[usize::from((c as u8) ^ b)] ^ (c >> 8);
        }
        self.crc = c;
    }

    /// The checksum of everything fed so far.
    pub fn finalize(self) -> u32 {
        self.crc ^ 0xffff_ffff
    }

    /// Starts over as if new.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-32 of `data` in one go. Print it as eight hex digits, big-endian.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
