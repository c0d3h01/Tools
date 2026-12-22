//! Code tables from ITU-T T.4 (tables 2 and 3) and T.6, and the lookup
//! tables built from them.

use std::sync::OnceLock;

/// White terminating codes for runs 0..=63.
pub(crate) const WHITE_TERM: [&str; 64] = [
    "00110101", "000111", "0111", "1000", "1011", "1100", "1110", "1111", "10011", "10100", "00111", "01000", "001000", "000011", "110100",
    "110101", "101010", "101011", "0100111", "0001100", "0001000", "0010111", "0000011", "0000100", "0101000", "0101011", "0010011",
    "0100100", "0011000", "00000010", "00000011", "00011010", "00011011", "00010010", "00010011", "00010100", "00010101", "00010110",
    "00010111", "00101000", "00101001", "00101010", "00101011", "00101100", "00101101", "00000100", "00000101", "00001010", "00001011",
    "01010010", "01010011", "01010100", "01010101", "00100100", "00100101", "01011000", "01011001", "01011010", "01011011", "01001010",
    "01001011", "00110010", "00110011", "00110100",
];

/// White makeup codes for runs 64, 128, ..., 1728.
pub(crate) const WHITE_MAKEUP: [&str; 27] = [
    "11011",
    "10010",
    "010111",
    "0110111",
    "00110110",
    "00110111",
    "01100100",
    "01100101",
    "01101000",
    "01100111",
    "011001100",
    "011001101",
    "011010010",
    "011010011",
    "011010100",
    "011010101",
    "011010110",
    "011010111",
    "011011000",
    "011011001",
    "011011010",
    "011011011",
    "010011000",
    "010011001",
    "010011010",
    "011000",
    "010011011",
];

/// Black terminating codes for runs 0..=63.
pub(crate) const BLACK_TERM: [&str; 64] = [
    "0000110111",
    "010",
    "11",
    "10",
    "011",
    "0011",
    "0010",
    "00011",
    "000101",
    "000100",
    "0000100",
    "0000101",
    "0000111",
    "00000100",
    "00000111",
    "000011000",
    "0000010111",
    "0000011000",
    "0000001000",
    "00001100111",
    "00001101000",
    "00001101100",
    "00000110111",
    "00000101000",
    "00000010111",
    "00000011000",
    "000011001010",
    "000011001011",
    "000011001100",
    "000011001101",
    "000001101000",
    "000001101001",
    "000001101010",
    "000001101011",
    "000011010010",
    "000011010011",
    "000011010100",
    "000011010101",
    "000011010110",
    "000011010111",
    "000001101100",
    "000001101101",
    "000011011010",
    "000011011011",
    "000001010100",
    "000001010101",
    "000001010110",
    "000001010111",
    "000001100100",
    "000001100101",
    "000001010010",
    "000001010011",
    "000000100100",
    "000000110111",
    "000000111000",
    "000000100111",
    "000000101000",
    "000001011000",
    "000001011001",
    "000000101011",
    "000000101100",
    "000001011010",
    "000001100110",
    "000001100111",
];

/// Black makeup codes for runs 64, 128, ..., 1728.
pub(crate) const BLACK_MAKEUP: [&str; 27] = [
    "0000001111",
    "000011001000",
    "000011001001",
    "000001011011",
    "000000110011",
    "000000110100",
    "000000110101",
    "0000001101100",
    "0000001101101",
    "0000001001010",
    "0000001001011",
    "0000001001100",
    "0000001001101",
    "0000001110010",
    "0000001110011",
    "0000001110100",
    "0000001110101",
    "0000001110110",
    "0000001110111",
    "0000001010010",
    "0000001010011",
    "0000001010100",
    "0000001010101",
    "0000001011010",
    "0000001011011",
    "0000001100100",
    "0000001100101",
];

/// Extended makeup codes (both colours) for runs 1792, 1856, ..., 2560.
pub(crate) const EXT_MAKEUP: [&str; 13] = [
    "00000001000",
    "00000001100",
    "00000001101",
    "000000010010",
    "000000010011",
    "000000010100",
    "000000010101",
    "000000010110",
    "000000010111",
    "000000011100",
    "000000011101",
    "000000011110",
    "000000011111",
];

/// The end-of-line code.
pub(crate) const EOL: &str = "000000000001";

/// Number of bits a run table is indexed by.
pub(crate) const RUN_BITS: u32 = 13;

/// What a run-table entry means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunCode {
    /// No code starts with these bits.
    Invalid,
    /// A terminating code: the run ends here.
    Term(u16),
    /// A makeup code: more codes follow.
    Makeup(u16),
    /// An end-of-line code.
    Eol,
}

/// A decoded entry: the meaning and the code length in bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunEntry {
    pub code: RunCode,
    pub len: u8,
}

/// The 2-D mode codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Pass mode.
    Pass,
    /// Horizontal mode.
    Horizontal,
    /// Vertical mode with offset a1 - b1.
    Vertical(i8),
    /// The extension code (uncompressed mode), not supported.
    Extension,
    /// Seven zero bits: an EOL or fill, checked separately.
    Zeros,
}

/// Mode table entry: the mode and code length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModeEntry {
    pub mode: Mode,
    pub len: u8,
}

/// Parses a code written as a string of '0' and '1'.
pub(crate) fn parse(code: &str) -> (u32, u8) {
    let mut v = 0u32;
    for c in code.bytes() {
        v = (v << 1) | u32::from(c == b'1');
    }
    (v, code.len() as u8)
}

/// All codes of one colour with their meanings.
pub(crate) fn codes(black: bool) -> Vec<(&'static str, RunCode)> {
    let (term, makeup) = if black {
        (&BLACK_TERM, &BLACK_MAKEUP)
    } else {
        (&WHITE_TERM, &WHITE_MAKEUP)
    };
    let mut v = Vec::with_capacity(105);
    for (i, c) in term.iter().enumerate() {
        v.push((*c, RunCode::Term(i as u16)));
    }
    for (i, c) in makeup.iter().enumerate() {
        v.push((*c, RunCode::Makeup(64 * (i as u16 + 1))));
    }
    for (i, c) in EXT_MAKEUP.iter().enumerate() {
        v.push((*c, RunCode::Makeup(1792 + 64 * i as u16)));
    }
    v.push((EOL, RunCode::Eol));
    v
}

fn build_runs(black: bool) -> Vec<RunEntry> {
    let mut t = vec![
        RunEntry {
            code: RunCode::Invalid,
            len: 0
        };
        1 << RUN_BITS
    ];
    for (s, code) in codes(black) {
        let (v, len) = parse(s);
        let shift = RUN_BITS - u32::from(len);
        let base = (v << shift) as usize;
        for e in &mut t[base..base + (1usize << shift)] {
            *e = RunEntry { code, len };
        }
    }
    t
}

fn build_modes() -> Vec<ModeEntry> {
    let list: [(&str, Mode); 10] = [
        ("1", Mode::Vertical(0)),
        ("011", Mode::Vertical(1)),
        ("010", Mode::Vertical(-1)),
        ("001", Mode::Horizontal),
        ("0001", Mode::Pass),
        ("000011", Mode::Vertical(2)),
        ("000010", Mode::Vertical(-2)),
        ("0000011", Mode::Vertical(3)),
        ("0000010", Mode::Vertical(-3)),
        ("0000001", Mode::Extension),
    ];
    let mut t = vec![ModeEntry { mode: Mode::Zeros, len: 7 }; 128];
    for (s, mode) in list {
        let (v, len) = parse(s);
        let shift = 7 - u32::from(len);
        let base = (v << shift) as usize;
        for e in &mut t[base..base + (1usize << shift)] {
            *e = ModeEntry { mode, len };
        }
    }
    t
}

/// Lookup tables shared by all decoders.
pub(crate) struct Tables {
    pub white: Vec<RunEntry>,
    pub black: Vec<RunEntry>,
    pub modes: Vec<ModeEntry>,
}

/// The lookup tables, built on first use.
pub(crate) fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| Tables {
        white: build_runs(false),
        black: build_runs(true),
        modes: build_modes(),
    })
}

/// Encoder table: (code, length) for a terminating run 0..=63.
pub(crate) fn term_code(black: bool, run: usize) -> (u32, u8) {
    parse(if black { BLACK_TERM[run] } else { WHITE_TERM[run] })
}

/// Encoder table: (code, length) for a makeup run that is a multiple of 64
/// from 64 to 2560.
pub(crate) fn makeup_code(black: bool, run: usize) -> (u32, u8) {
    let i = run / 64;
    if i <= 27 {
        parse(if black { BLACK_MAKEUP[i - 1] } else { WHITE_MAKEUP[i - 1] })
    } else {
        parse(EXT_MAKEUP[i - 28])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix_free(list: &[(&str, RunCode)]) {
        for (i, (a, _)) in list.iter().enumerate() {
            for (j, (b, _)) in list.iter().enumerate() {
                if i != j {
                    assert!(!b.starts_with(a), "{a} is a prefix of {b}");
                }
            }
        }
    }

    #[test]
    fn code_sets_are_prefix_free() {
        prefix_free(&codes(false));
        prefix_free(&codes(true));
        assert!(codes(true).iter().all(|(c, _)| c.len() <= 13));
        assert!(codes(false).iter().all(|(c, _)| c.len() <= 12));
    }

    #[test]
    fn kraft_sums() {
        // Every white/black code plus the patterns starting with 8+ zeros
        // (which only EOL/fill use) cover the code space exactly once: the
        // sum of 2^-len over the codes, plus 2^-8 for "00000000", is 1 for
        // white. Black leaves no gaps either except the same prefix.
        for black in [false, true] {
            let sum: f64 = codes(black)
                .iter()
                .filter(|(c, _)| !c.starts_with("00000000"))
                .map(|(c, _)| 0.5f64.powi(c.len() as i32))
                .sum();
            let rest = 1.0 - 0.5f64.powi(8);
            assert!((sum - rest).abs() < 1e-12, "black={black} sum={sum}");
        }
    }

    #[test]
    fn lookup_examples() {
        let t = tables();
        // White run 2 is "0111".
        let e = t.white[0b0111 << 9];
        assert_eq!(
            e,
            RunEntry {
                code: RunCode::Term(2),
                len: 4
            }
        );
        // Black run 2 is "11".
        let e = t.black[0b11 << 11];
        assert_eq!(
            e,
            RunEntry {
                code: RunCode::Term(2),
                len: 2
            }
        );
        let e = t.black[1 << 1];
        assert_eq!(
            e,
            RunEntry {
                code: RunCode::Eol,
                len: 12
            }
        );
        assert_eq!(t.modes[0b0001000].mode, Mode::Pass);
        assert_eq!(t.modes[0b0000011].mode, Mode::Vertical(3));
    }
}
