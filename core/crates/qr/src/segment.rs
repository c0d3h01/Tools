//! Data segments, bit encoding, and optimal segmentation by dynamic programming.

use crate::Error;

/// Characters of the alphanumeric mode, in value order.
pub(crate) const ALNUM: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Largest ECI assignment number the ECI designator can hold.
pub const MAX_ECI: u32 = 999_999;

/// Value of an alphanumeric character, or `None` if it is not in the set.
pub(crate) fn alnum_value(b: u8) -> Option<u16> {
    ALNUM.iter().position(|&c| c == b).map(|p| p as u16)
}

/// An encoding mode for data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Digits 0-9, 10 bits per 3 digits.
    Numeric,
    /// Digits, upper-case A-Z, space and `$%*+-./:`, 11 bits per 2 characters.
    Alphanumeric,
    /// Any bytes, 8 bits each.
    Byte,
}

impl Mode {
    /// The 4-bit mode indicator.
    pub fn indicator(self) -> u32 {
        match self {
            Mode::Numeric => 0b0001,
            Mode::Alphanumeric => 0b0010,
            Mode::Byte => 0b0100,
        }
    }

    /// Width of the character count field for a version (1..=40).
    pub fn count_bits(self, version: u8) -> usize {
        let class = version_class(version);
        match self {
            Mode::Numeric => [10, 12, 14][class],
            Mode::Alphanumeric => [9, 11, 13][class],
            Mode::Byte => [8, 16, 16][class],
        }
    }
}

/// 0 for versions 1-9, 1 for 10-26, 2 for 27-40.
pub(crate) fn version_class(version: u8) -> usize {
    match version {
        0..=9 => 0,
        10..=26 => 1,
        _ => 2,
    }
}

/// One piece of the data, in one mode.
///
/// The payload of `Numeric` and `Alphanumeric` is the ASCII text of the
/// characters; it is checked when the segment is encoded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Segment {
    /// ASCII digits.
    Numeric(Vec<u8>),
    /// ASCII characters from the alphanumeric set.
    Alphanumeric(Vec<u8>),
    /// Raw bytes.
    Byte(Vec<u8>),
    /// An Extended Channel Interpretation designator (26 is UTF-8).
    Eci(u32),
}

impl Segment {
    /// A numeric segment, or an error if `text` holds anything but digits.
    pub fn numeric(text: &str) -> Result<Segment, Error> {
        let s = Segment::Numeric(text.as_bytes().to_vec());
        s.validate()?;
        Ok(s)
    }

    /// An alphanumeric segment, or an error if `text` has a character outside the set.
    pub fn alphanumeric(text: &str) -> Result<Segment, Error> {
        let s = Segment::Alphanumeric(text.as_bytes().to_vec());
        s.validate()?;
        Ok(s)
    }

    /// A byte segment.
    pub fn bytes(data: &[u8]) -> Segment {
        Segment::Byte(data.to_vec())
    }

    /// The mode of a data segment, `None` for ECI.
    pub fn mode(&self) -> Option<Mode> {
        match self {
            Segment::Numeric(_) => Some(Mode::Numeric),
            Segment::Alphanumeric(_) => Some(Mode::Alphanumeric),
            Segment::Byte(_) => Some(Mode::Byte),
            Segment::Eci(_) => None,
        }
    }

    /// Number of characters (bytes for byte mode) in the segment.
    pub fn char_count(&self) -> usize {
        match self {
            Segment::Numeric(d) | Segment::Alphanumeric(d) | Segment::Byte(d) => d.len(),
            Segment::Eci(_) => 0,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        match self {
            Segment::Numeric(d) => {
                if d.iter().all(u8::is_ascii_digit) {
                    Ok(())
                } else {
                    Err(Error::InvalidSegment("A numeric segment can hold only the digits 0 to 9."))
                }
            }
            Segment::Alphanumeric(d) => {
                if d.iter().all(|&b| alnum_value(b).is_some()) {
                    Ok(())
                } else {
                    Err(Error::InvalidSegment(
                        "An alphanumeric segment can hold only digits, capital letters, space and $%*+-./:.",
                    ))
                }
            }
            Segment::Byte(_) => Ok(()),
            Segment::Eci(v) => {
                if *v <= MAX_ECI {
                    Ok(())
                } else {
                    Err(Error::InvalidSegment("An ECI number must be between 0 and 999999."))
                }
            }
        }
    }

    /// Payload bits without header.
    fn payload_bits(&self) -> usize {
        match self {
            Segment::Numeric(d) => {
                let n = d.len();
                n / 3 * 10 + [0, 4, 7][n % 3]
            }
            Segment::Alphanumeric(d) => {
                let n = d.len();
                n / 2 * 11 + (n % 2) * 6
            }
            Segment::Byte(d) => d.len() * 8,
            Segment::Eci(v) => {
                if *v < 128 {
                    8
                } else if *v < 16384 {
                    16
                } else {
                    24
                }
            }
        }
    }

    /// Bits this segment takes in a symbol of `version`, or `None` if its
    /// length does not fit the character count field.
    pub fn bit_len(&self, version: u8) -> Option<usize> {
        match self.mode() {
            None => Some(4 + self.payload_bits()),
            Some(mode) => {
                let cc = mode.count_bits(version);
                if self.char_count() >= (1usize << cc) {
                    return None;
                }
                Some(4 + cc + self.payload_bits())
            }
        }
    }

    /// Appends header and payload. Assumes `validate` passed and the count fits.
    pub(crate) fn write(&self, version: u8, out: &mut BitBuffer) {
        match self {
            Segment::Eci(v) => {
                out.push(0b0111, 4);
                if *v < 128 {
                    out.push(*v, 8);
                } else if *v < 16384 {
                    out.push(0b10, 2);
                    out.push(*v, 14);
                } else {
                    out.push(0b110, 3);
                    out.push(*v, 21);
                }
            }
            Segment::Numeric(d) => {
                out.push(Mode::Numeric.indicator(), 4);
                out.push(d.len() as u32, Mode::Numeric.count_bits(version));
                for chunk in d.chunks(3) {
                    let v = chunk.iter().fold(0u32, |acc, &c| acc * 10 + u32::from(c.wrapping_sub(b'0')));
                    out.push(v, chunk.len() * 3 + 1);
                }
            }
            Segment::Alphanumeric(d) => {
                out.push(Mode::Alphanumeric.indicator(), 4);
                out.push(d.len() as u32, Mode::Alphanumeric.count_bits(version));
                for chunk in d.chunks(2) {
                    let v = chunk.iter().fold(0u32, |acc, &c| acc * 45 + u32::from(alnum_value(c).unwrap_or(0)));
                    out.push(v, if chunk.len() == 2 { 11 } else { 6 });
                }
            }
            Segment::Byte(d) => {
                out.push(Mode::Byte.indicator(), 4);
                out.push(d.len() as u32, Mode::Byte.count_bits(version));
                for &b in d {
                    out.push(u32::from(b), 8);
                }
            }
        }
    }
}

/// Total bits of a list of segments in `version`, or `None` if one of them
/// overflows its count field.
pub(crate) fn total_bits(segments: &[Segment], version: u8) -> Option<usize> {
    let mut total = 0usize;
    for s in segments {
        total = total.checked_add(s.bit_len(version)?)?;
    }
    Some(total)
}

/// A growable bit sequence, most significant bit first.
#[derive(Debug, Default, Clone)]
pub(crate) struct BitBuffer {
    pub(crate) bytes: Vec<u8>,
    pub(crate) len: usize,
}

impl BitBuffer {
    /// Appends the low `n` bits of `value`, high bit first (n <= 32).
    pub(crate) fn push(&mut self, value: u32, n: usize) {
        for i in (0..n).rev() {
            let bit = (value >> i) & 1 != 0;
            self.push_bit(bit);
        }
    }

    pub(crate) fn push_bit(&mut self, bit: bool) {
        if self.len.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if bit {
            if let Some(last) = self.bytes.last_mut() {
                *last |= 0x80 >> (self.len % 8);
            }
        }
        self.len += 1;
    }
}

/// Largest number of input units any QR code can hold (7089 digits in 40-L).
pub(crate) const MAX_UNITS: usize = 7089;

#[derive(Clone, Copy)]
struct Unit {
    start: usize,
    end: usize,
    numeric: bool,
    alnum: bool,
}

// DP states: 0..3 numeric with count % 3, 3..5 alphanumeric with count % 2, 5 byte.
const STATES: usize = 6;

fn state_mode(s: usize) -> Mode {
    match s {
        0..=2 => Mode::Numeric,
        3 | 4 => Mode::Alphanumeric,
        _ => Mode::Byte,
    }
}

/// Optimal segments for `data` split into `units`. Every unit is a run of bytes
/// that must stay in one segment (a UTF-8 character or a single byte).
fn segment_units(data: &[u8], units: &[Unit], version: u8) -> Vec<Segment> {
    let n = units.len();
    if n == 0 {
        return Vec::new();
    }
    const INF: usize = usize::MAX / 4;
    let header = |m: Mode| 4 + m.count_bits(version);
    // cost[i * STATES + s]: least bits for units[..=i] with unit i in state s.
    let mut cost = vec![INF; n * STATES];
    // prev[i * STATES + s] = previous state + 1, or 0 when a new segment starts at i.
    let mut prev = vec![0u8; n * STATES];

    // Transition helper: (state after, bits added) for continuing from state s.
    let cont = |s: usize, u: &Unit| -> Option<(usize, usize)> {
        match s {
            0 => u.numeric.then_some((1, 4)),
            1 => u.numeric.then_some((2, 3)),
            2 => u.numeric.then_some((0, 3)),
            3 => u.alnum.then_some((4, 6)),
            4 => u.alnum.then_some((3, 5)),
            _ => Some((5, 8 * (u.end - u.start))),
        }
    };
    let starts = |u: &Unit| -> [Option<(usize, usize)>; 3] {
        [
            u.numeric.then_some((1, header(Mode::Numeric) + 4)),
            u.alnum.then_some((4, header(Mode::Alphanumeric) + 6)),
            Some((5, header(Mode::Byte) + 8 * (u.end - u.start))),
        ]
    };

    for (i, u) in units.iter().enumerate() {
        let base = i * STATES;
        // New segment starting at i.
        let before = if i == 0 {
            0
        } else {
            let pb = (i - 1) * STATES;
            cost[pb..pb + STATES].iter().copied().min().unwrap_or(INF)
        };
        for (ns, add) in starts(u).into_iter().flatten() {
            let c = before + add;
            if c < cost[base + ns] {
                cost[base + ns] = c;
                prev[base + ns] = 0;
            }
        }
        if i > 0 {
            let pb = (i - 1) * STATES;
            for s in 0..STATES {
                let c0 = cost[pb + s];
                if c0 >= INF {
                    continue;
                }
                if let Some((ns, add)) = cont(s, u) {
                    let c = c0 + add;
                    if c < cost[base + ns] {
                        cost[base + ns] = c;
                        prev[base + ns] = s as u8 + 1;
                    }
                }
            }
        }
    }

    // Backtrack.
    let last = (n - 1) * STATES;
    let mut state = (0..STATES).min_by_key(|&s| (cost[last + s], s)).unwrap_or(5);
    // modes[i] and whether a segment starts at i.
    let mut modes = vec![Mode::Byte; n];
    let mut new_seg = vec![false; n];
    let mut i = n;
    while i > 0 {
        i -= 1;
        modes[i] = state_mode(state);
        let p = prev[i * STATES + state];
        if p == 0 {
            new_seg[i] = true;
            if i > 0 {
                let pb = (i - 1) * STATES;
                state = (0..STATES).min_by_key(|&s| (cost[pb + s], s)).unwrap_or(5);
            }
        } else {
            state = (p - 1) as usize;
        }
    }

    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let mode = modes[i];
        let mut j = i + 1;
        while j < n && !new_seg[j] {
            j += 1;
        }
        let bytes = data.get(units[i].start..units[j - 1].end).unwrap_or(&[]).to_vec();
        out.push(match mode {
            Mode::Numeric => Segment::Numeric(bytes),
            Mode::Alphanumeric => Segment::Alphanumeric(bytes),
            Mode::Byte => Segment::Byte(bytes),
        });
        i = j;
    }
    out
}

/// Least-bits segmentation of `text` for a symbol of `version`.
///
/// Each character is placed in numeric, alphanumeric or byte mode (as its
/// UTF-8 bytes) so that the total bit length, headers included, is as small
/// as possible. The result depends only on the version class (1-9, 10-26,
/// 27-40). Text longer than any QR code can hold still gets an answer, but
/// it is only computed for up to 7089 characters; longer text yields one
/// byte segment.
pub fn optimal_segments(text: &str, version: u8) -> Vec<Segment> {
    if text.chars().count() > MAX_UNITS {
        return vec![Segment::Byte(text.as_bytes().to_vec())];
    }
    let units: Vec<Unit> = text
        .char_indices()
        .map(|(start, c)| {
            let b = if c.is_ascii() { c as u8 } else { 0 };
            Unit {
                start,
                end: start + c.len_utf8(),
                numeric: c.is_ascii_digit(),
                alnum: c.is_ascii() && alnum_value(b).is_some(),
            }
        })
        .collect();
    segment_units(text.as_bytes(), &units, version)
}

/// Least-bits segmentation of raw bytes, each byte being one unit.
pub fn optimal_segments_bytes(data: &[u8], version: u8) -> Vec<Segment> {
    if data.len() > MAX_UNITS {
        return vec![Segment::Byte(data.to_vec())];
    }
    let units: Vec<Unit> = data
        .iter()
        .enumerate()
        .map(|(i, &b)| Unit {
            start: i,
            end: i + 1,
            numeric: b.is_ascii_digit(),
            alnum: alnum_value(b).is_some(),
        })
        .collect();
    segment_units(data, &units, version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(segs: &[Segment], v: u8) -> usize {
        total_bits(segs, v).unwrap()
    }

    fn written_len(segs: &[Segment], v: u8) -> usize {
        let mut b = BitBuffer::default();
        for s in segs {
            s.write(v, &mut b);
        }
        b.len
    }

    #[test]
    fn single_mode_inputs() {
        assert_eq!(optimal_segments("01234567", 1), vec![Segment::Numeric(b"01234567".to_vec())]);
        assert_eq!(
            optimal_segments("HELLO WORLD", 1),
            vec![Segment::Alphanumeric(b"HELLO WORLD".to_vec())]
        );
        assert_eq!(optimal_segments("hello", 1), vec![Segment::Byte(b"hello".to_vec())]);
        assert!(optimal_segments("", 1).is_empty());
    }

    #[test]
    fn short_digit_run_stays_in_byte_mode() {
        // 4 digits in numeric would cost 4 + 10 + 14 = 28 bits (+ a new byte
        // header of 12 for the tail) versus 32 bits in byte mode.
        let segs = optimal_segments("abc1234def", 1);
        assert_eq!(segs, vec![Segment::Byte(b"abc1234def".to_vec())]);
    }

    #[test]
    fn long_digit_run_switches_to_numeric() {
        let segs = optimal_segments("abc12345678901234def", 1);
        assert_eq!(
            segs,
            vec![
                Segment::Byte(b"abc".to_vec()),
                Segment::Numeric(b"12345678901234".to_vec()),
                Segment::Byte(b"def".to_vec()),
            ]
        );
        // And it is cheaper than one byte segment.
        assert!(bits(&segs, 1) < bits(&[Segment::Byte(b"abc12345678901234def".to_vec())], 1));
    }

    #[test]
    fn digits_at_the_end_need_fewer_to_switch() {
        // At the end there is no return switch to pay for.
        let segs = optimal_segments("hello123456", 1);
        assert_eq!(segs, vec![Segment::Byte(b"hello".to_vec()), Segment::Numeric(b"123456".to_vec())]);
    }

    #[test]
    fn alphanumeric_prefix_then_numeric() {
        let segs = optimal_segments("ABCDEFGH0123456789012345", 1);
        assert_eq!(
            segs,
            vec![
                Segment::Alphanumeric(b"ABCDEFGH".to_vec()),
                Segment::Numeric(b"0123456789012345".to_vec())
            ]
        );
    }

    #[test]
    fn switch_point_depends_on_version_class() {
        // In versions 27-40 the numeric count field is 14 bits, so a run that
        // pays off in version 1 may not pay off there.
        let text = "aaaaaaaa1234567aaaaaaaa";
        let small = optimal_segments(text, 1);
        let big = optimal_segments(text, 40);
        assert!(bits(&small, 1) <= bits(&[Segment::Byte(text.as_bytes().to_vec())], 1));
        assert!(bits(&big, 40) <= bits(&[Segment::Byte(text.as_bytes().to_vec())], 40));
        assert_eq!(big, vec![Segment::Byte(text.as_bytes().to_vec())]);
        assert_eq!(small.len(), 3);
    }

    #[test]
    fn utf8_characters_stay_whole() {
        let text = "नमस्ते 12345678901 漢字";
        for v in [1u8, 10, 27] {
            let segs = optimal_segments(text, v);
            let mut joined = Vec::new();
            for s in &segs {
                match s {
                    Segment::Numeric(d) | Segment::Alphanumeric(d) | Segment::Byte(d) => {
                        assert!(std::str::from_utf8(d).is_ok());
                        joined.extend_from_slice(d);
                    }
                    Segment::Eci(_) => unreachable!(),
                }
            }
            assert_eq!(joined, text.as_bytes());
        }
    }

    /// Brute force over every mode assignment for short strings: the DP must
    /// find the true minimum.
    #[test]
    fn dp_matches_brute_force() {
        let alphabet = ['1', '2', 'A', 'b', ' ', 'é'];
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..300 {
            let len = (next() % 9) as usize + 1;
            let text: String = (0..len).map(|_| alphabet[(next() % alphabet.len() as u64) as usize]).collect();
            let chars: Vec<char> = text.chars().collect();
            for v in [1u8, 15, 30] {
                let got = bits(&optimal_segments(&text, v), v);
                // Enumerate 3^len assignments, merging equal neighbours.
                let mut best = usize::MAX;
                let total = 3usize.pow(len as u32);
                'outer: for code in 0..total {
                    let mut c = code;
                    let mut segs: Vec<Segment> = Vec::new();
                    for ch in &chars {
                        let m = c % 3;
                        c /= 3;
                        let mut buf = [0u8; 4];
                        let b = ch.encode_utf8(&mut buf).as_bytes();
                        let ok = match m {
                            0 => ch.is_ascii_digit(),
                            1 => ch.is_ascii() && alnum_value(b[0]).is_some(),
                            _ => true,
                        };
                        if !ok {
                            continue 'outer;
                        }
                        let same = matches!(
                            (segs.last(), m),
                            (Some(Segment::Numeric(_)), 0) | (Some(Segment::Alphanumeric(_)), 1) | (Some(Segment::Byte(_)), 2)
                        );
                        if same {
                            if let Some(Segment::Numeric(d) | Segment::Alphanumeric(d) | Segment::Byte(d)) = segs.last_mut() {
                                d.extend_from_slice(b);
                            }
                        } else {
                            segs.push(match m {
                                0 => Segment::Numeric(b.to_vec()),
                                1 => Segment::Alphanumeric(b.to_vec()),
                                _ => Segment::Byte(b.to_vec()),
                            });
                        }
                    }
                    best = best.min(bits(&segs, v));
                }
                assert_eq!(got, best, "{text:?} v{v}");
            }
        }
    }

    #[test]
    fn bit_len_matches_written_bits() {
        let segs = vec![
            Segment::Eci(26),
            Segment::Eci(1000),
            Segment::Eci(999_999),
            Segment::Numeric(b"12345".to_vec()),
            Segment::Numeric(b"1".to_vec()),
            Segment::Numeric(b"12".to_vec()),
            Segment::Alphanumeric(b"AB1".to_vec()),
            Segment::Byte(vec![0, 255, 7]),
        ];
        for v in [1u8, 9, 10, 26, 27, 40] {
            assert_eq!(bits(&segs, v), written_len(&segs, v));
        }
    }

    #[test]
    fn count_overflow_is_reported() {
        let s = Segment::Byte(vec![0; 256]);
        assert_eq!(s.bit_len(9), None);
        assert_eq!(s.bit_len(10), Some(4 + 16 + 2048));
    }

    #[test]
    fn validation() {
        assert!(Segment::numeric("12a").is_err());
        assert!(Segment::alphanumeric("abc").is_err());
        assert!(Segment::alphanumeric("ABC $%*+-./:").is_ok());
        assert!(Segment::Eci(1_000_000).validate().is_err());
    }
}
