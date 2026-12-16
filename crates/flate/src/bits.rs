//! LSB-first bit reader and writer.

/// Reads bits LSB-first from a byte slice through a 64-bit buffer.
pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    /// Next byte of `data` to load into `buf`.
    pos: usize,
    buf: u64,
    /// Valid bits in `buf` (0..=64).
    count: u32,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            buf: 0,
            count: 0,
        }
    }

    /// Loads as many whole bytes as fit. Leaves at least 56 bits unless the
    /// input is exhausted.
    #[inline]
    pub(crate) fn refill(&mut self) {
        if let Some(chunk) = self.data.get(self.pos..self.pos + 8) {
            let mut w = [0u8; 8];
            w.copy_from_slice(chunk);
            let w = u64::from_le_bytes(w);
            // count <= 63 here unless already full.
            if self.count >= 57 {
                return;
            }
            self.buf |= w << self.count;
            let bytes = (63 - self.count) >> 3;
            self.pos += bytes as usize;
            self.count += bytes * 8;
        } else {
            while self.count <= 56 {
                match self.data.get(self.pos) {
                    Some(&b) => {
                        self.buf |= (b as u64) << self.count;
                        self.pos += 1;
                        self.count += 8;
                    }
                    None => break,
                }
            }
        }
    }

    /// The buffered bits (low `count` bits are valid; the rest are zero).
    #[inline]
    pub(crate) fn peek(&self) -> u64 {
        self.buf
    }

    /// Number of valid buffered bits.
    #[inline]
    pub(crate) fn available(&self) -> u32 {
        self.count
    }

    /// Drops `n` bits; caller checked `n <= available()`.
    #[inline]
    pub(crate) fn consume(&mut self, n: u32) {
        debug_assert!(n <= self.count);
        self.buf = if n >= 64 { 0 } else { self.buf >> n };
        self.count -= n.min(self.count);
    }

    /// Makes sure `n <= 32` bits are buffered.
    #[inline]
    pub(crate) fn ensure(&mut self, n: u32) -> bool {
        if self.count < n {
            self.refill();
        }
        self.count >= n
    }

    /// Reads `n <= 32` bits, or `None` if the input ends first.
    #[inline]
    pub(crate) fn bits(&mut self, n: u32) -> Option<u32> {
        if !self.ensure(n) {
            return None;
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.consume(n);
        Some(v)
    }

    /// Drops bits up to the next byte boundary and returns the byte offset in
    /// the input of the next unread byte; the buffer is emptied.
    pub(crate) fn align_to_byte(&mut self) -> usize {
        let drop = self.count % 8;
        self.consume(drop);
        let p = self.byte_pos();
        self.pos = p;
        self.buf = 0;
        self.count = 0;
        p
    }

    /// Input bytes used so far (bits not yet consumed are given back, rounded
    /// so that a partly used byte counts as used).
    pub(crate) fn byte_pos(&self) -> usize {
        self.pos - (self.count / 8) as usize
    }

    /// Moves to byte offset `p` with an empty buffer.
    pub(crate) fn seek(&mut self, p: usize) {
        self.pos = p.min(self.data.len());
        self.buf = 0;
        self.count = 0;
    }

    pub(crate) fn data(&self) -> &'a [u8] {
        self.data
    }
}

/// Writes bits LSB-first into a `Vec<u8>`.
pub(crate) struct BitWriter {
    pub(crate) out: Vec<u8>,
    buf: u64,
    count: u32,
}

impl BitWriter {
    pub(crate) fn with_capacity(n: usize) -> Self {
        BitWriter {
            out: Vec::with_capacity(n),
            buf: 0,
            count: 0,
        }
    }

    /// Appends the low `n <= 32` bits of `v` (higher bits of `v` must be zero).
    #[inline]
    pub(crate) fn put(&mut self, v: u32, n: u32) {
        debug_assert!(n <= 32);
        debug_assert!(n == 32 || v >> n == 0);
        self.buf |= (v as u64) << self.count;
        self.count += n;
        if self.count >= 32 {
            self.out.extend_from_slice(&(self.buf as u32).to_le_bytes());
            self.buf >>= 32;
            self.count -= 32;
        }
    }

    /// Total bits written.
    pub(crate) fn bit_len(&self) -> u64 {
        self.out.len() as u64 * 8 + self.count as u64
    }

    /// Pads with zero bits to a byte boundary.
    pub(crate) fn align(&mut self) {
        let pad = (8 - self.count % 8) % 8;
        self.put(0, pad);
        while self.count >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.count -= 8;
        }
    }

    /// Appends whole bytes; the writer must be byte aligned.
    pub(crate) fn put_bytes(&mut self, b: &[u8]) {
        self.align();
        self.out.extend_from_slice(b);
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_then_read() {
        let mut w = BitWriter::with_capacity(0);
        let mut vals = Vec::new();
        let mut x = 12345u32;
        for i in 0..1000u32 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let n = i % 33;
            let v = if n == 32 { x } else { x & ((1u32 << n) - 1) };
            w.put(v, n);
            vals.push((v, n));
        }
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        for (v, n) in vals {
            assert_eq!(r.bits(n), Some(v));
        }
    }

    #[test]
    fn reader_runs_out() {
        let d = [0xFFu8; 3];
        let mut r = BitReader::new(&d);
        assert_eq!(r.bits(20), Some(0xFFFFF));
        assert_eq!(r.bits(5), None);
        assert_eq!(r.bits(4), Some(0xF));
        assert_eq!(r.byte_pos(), 3);
    }
}
