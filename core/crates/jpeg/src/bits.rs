//! Bit-level reading of entropy-coded segments (T.81 F.2.2.5 and B.1.1.5).
//!
//! The reader removes byte stuffing (`FF 00` stands for a data byte `FF`)
//! and stops at the first marker: from then on it supplies zero bits and
//! remembers that it did, so the decoder can tell real data from padding.

/// Reads bits, most significant first, from entropy-coded data.
pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    /// Index of the next byte to take from `data`.
    pos: usize,
    /// Buffered bits, left-aligned: the next bit is bit 63.
    acc: u64,
    /// Number of valid bits in `acc`.
    n: u32,
    /// The marker byte the reader stopped at, if any (position `pos`).
    marker: Option<u8>,
    /// Zero bytes supplied after the data ran out or a marker was reached.
    padded: u32,
}

impl<'a> BitReader<'a> {
    /// Starts reading at `pos`.
    pub fn new(data: &'a [u8], pos: usize) -> Self {
        BitReader {
            data,
            pos: pos.min(data.len()),
            acc: 0,
            n: 0,
            marker: None,
            padded: 0,
        }
    }

    /// The position of the next unread byte, or of the marker the reader
    /// stopped at.
    pub fn position(&self) -> usize {
        self.pos
    }

    fn next_byte(&mut self) -> u8 {
        if self.marker.is_some() {
            self.padded = self.padded.saturating_add(1);
            return 0;
        }
        let Some(&b) = self.data.get(self.pos) else {
            self.padded = self.padded.saturating_add(1);
            return 0;
        };
        if b != 0xFF {
            self.pos += 1;
            return b;
        }
        // 0xFF: stuffing, fill bytes or a marker.
        let mut p = self.pos + 1;
        while self.data.get(p) == Some(&0xFF) {
            p += 1;
        }
        match self.data.get(p) {
            Some(0x00) => {
                self.pos = p + 1;
                0xFF
            }
            Some(&m) => {
                // Leave `pos` on the last 0xFF before the marker code.
                self.pos = p - 1;
                self.marker = Some(m);
                self.padded = self.padded.saturating_add(1);
                0
            }
            None => {
                self.pos = self.data.len();
                self.padded = self.padded.saturating_add(1);
                0
            }
        }
    }

    /// Makes sure at least 57 bits are buffered.
    #[inline]
    fn fill(&mut self) {
        while self.n <= 56 {
            let b = self.next_byte();
            self.acc |= u64::from(b) << (56 - self.n);
            self.n += 8;
        }
    }

    /// Returns the next `k` bits (1..=32) without consuming them.
    #[inline]
    pub fn peek(&mut self, k: u32) -> u32 {
        if self.n < k {
            self.fill();
        }
        (self.acc >> (64 - k)) as u32
    }

    /// Drops `k` bits that were peeked.
    #[inline]
    pub fn consume(&mut self, k: u32) {
        let k = k.min(self.n);
        self.acc = self.acc.checked_shl(k).unwrap_or(0);
        self.n -= k;
    }

    /// Reads `k` bits (0..=16) as an unsigned number.
    #[inline]
    pub fn bits(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        let v = self.peek(k);
        self.consume(k);
        v
    }

    /// Reads one bit.
    #[inline]
    pub fn bit(&mut self) -> bool {
        self.bits(1) != 0
    }

    /// Reads `s` bits and sign-extends them as in F.2.2.1 (`EXTEND`).
    #[inline]
    pub fn receive_extend(&mut self, s: u32) -> i32 {
        if s == 0 {
            return 0;
        }
        let s = s.min(16);
        let v = self.bits(s) as i32;
        if v < (1 << (s - 1)) {
            v - (1 << s) + 1
        } else {
            v
        }
    }

    /// True when the decoder has consumed bits that were not in the data,
    /// i.e. it read past a marker or the end of the file.
    pub fn overrun(&self) -> bool {
        u64::from(self.padded) * 8 > u64::from(self.n)
    }

    /// True when the reader ran off the end of the data (as opposed to
    /// stopping at a marker).
    pub fn at_eof(&self) -> bool {
        self.marker.is_none() && self.pos >= self.data.len()
    }

    /// Drops buffered bits (the padding before a marker) and finds the next
    /// marker at or after the read position. Returns the marker code and
    /// leaves the reader positioned on it, or `None` at the end of the data.
    pub fn next_marker(&mut self) -> Option<u8> {
        self.acc = 0;
        self.n = 0;
        self.padded = 0;
        if let Some(m) = self.marker {
            return Some(m);
        }
        let mut p = self.pos;
        while p + 1 < self.data.len() {
            if self.data.get(p) == Some(&0xFF) {
                match self.data.get(p + 1) {
                    Some(0x00) | Some(0xFF) => {}
                    Some(&m) => {
                        self.pos = p;
                        self.marker = Some(m);
                        return Some(m);
                    }
                    None => break,
                }
            }
            p += 1;
        }
        self.pos = self.data.len();
        None
    }

    /// Steps over the marker the reader is stopped at and resumes reading
    /// the data after it.
    pub fn skip_marker(&mut self) {
        if self.marker.take().is_some() {
            self.pos = (self.pos + 2).min(self.data.len());
        }
        self.acc = 0;
        self.n = 0;
        self.padded = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstuffs_and_stops_at_markers() {
        let data = [0b1010_0000, 0xFF, 0x00, 0x12, 0xFF, 0xD0, 0x34];
        let mut r = BitReader::new(&data, 0);
        assert_eq!(r.bits(3), 0b101);
        assert_eq!(r.bits(5), 0);
        assert_eq!(r.bits(8), 0xFF);
        assert_eq!(r.bits(8), 0x12);
        assert!(!r.overrun());
        assert_eq!(r.bits(8), 0); // padding past the marker
        assert!(r.overrun());
        assert_eq!(r.next_marker(), Some(0xD0));
        assert_eq!(r.position(), 4);
        r.skip_marker();
        assert_eq!(r.bits(8), 0x34);
    }

    #[test]
    fn fill_bytes_before_marker() {
        let data = [0xAB, 0xFF, 0xFF, 0xFF, 0xD9];
        let mut r = BitReader::new(&data, 0);
        assert_eq!(r.bits(8), 0xAB);
        assert_eq!(r.next_marker(), Some(0xD9));
        assert_eq!(r.position(), 3);
    }

    #[test]
    fn extend() {
        // 3 bits "010" = 2 in category 3 is -5.
        let data = [0b0100_0000];
        let mut r = BitReader::new(&data, 0);
        assert_eq!(r.receive_extend(3), -5);
        let data = [0b1100_0000];
        let mut r = BitReader::new(&data, 0);
        assert_eq!(r.receive_extend(2), 3);
    }

    #[test]
    fn eof_is_reported() {
        let data = [0x01];
        let mut r = BitReader::new(&data, 0);
        assert_eq!(r.bits(16), 0x0100);
        assert!(r.overrun());
        assert!(r.at_eof());
        assert_eq!(r.next_marker(), None);
    }
}
