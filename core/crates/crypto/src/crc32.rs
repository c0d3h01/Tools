//! CRC-32 with the IEEE polynomial (as in zip, gzip and PNG). A checksum
//! against accidental damage, not a cryptographic hash.
//!
//! The table-driven core lives in `tools-flate`, which needs it for gzip and
//! ZIP; this module only adapts it to the incremental hasher interface used
//! by [`crate::Hasher`].

/// Incremental CRC-32. `Clone` forks the state.
#[derive(Clone, Debug, Default)]
pub struct Crc32 {
    inner: tools_flate::Crc32,
}

impl Crc32 {
    /// Checksum length in bytes.
    pub const OUTPUT_LEN: usize = 4;

    /// A fresh checksum.
    pub const fn new() -> Self {
        Crc32 {
            inner: tools_flate::Crc32::new(),
        }
    }

    /// Feeds more bytes.
    pub fn update(&mut self, data: &[u8]) {
        self.inner = self.inner.update(data);
    }

    /// The checksum of everything fed so far.
    pub fn finalize(self) -> u32 {
        self.inner.finish()
    }

    /// Starts over as if new.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// CRC-32 of `data` in one go. Print it as eight hex digits, big-endian.
pub fn crc32(data: &[u8]) -> u32 {
    tools_flate::crc32(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn incremental_matches_one_shot() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 31 % 251) as u8).collect();
        for split in [0, 1, 7, 8, 9, 500, 999, 1000] {
            let mut c = Crc32::new();
            c.update(&data[..split]);
            let fork = c.clone();
            c.update(&data[split..]);
            assert_eq!(c.finalize(), crc32(&data), "split {split}");
            let mut f = fork;
            f.reset();
            f.update(b"123456789");
            assert_eq!(f.finalize(), 0xcbf4_3926);
        }
    }
}
