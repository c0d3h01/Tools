//! PackBits run-length coding (TIFF compression 32773).
//!
//! The same format as the PDF `RunLengthDecode` filter, except that a length
//! byte of 128 is a no-op in TIFF and end-of-data in PDF ([`decode_with`]).

/// Decodes PackBits data, stopping after `max_out` bytes or at the end of the
/// input. Truncated input yields what was decoded so far.
pub fn decode(data: &[u8], max_out: usize) -> Vec<u8> {
    decode_with(data, max_out, false)
}

/// Like [`decode`]; when `eod_128` is true a length byte of 128 ends the
/// data (PDF `RunLengthDecode`) instead of being skipped.
pub fn decode_with(data: &[u8], max_out: usize, eod_128: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(max_out.min(data.len().saturating_mul(4)));
    let mut i = 0;
    while i < data.len() && out.len() < max_out {
        let n = data[i];
        i += 1;
        if n < 128 {
            let len = usize::from(n) + 1;
            let end = (i + len).min(data.len());
            let take = (end - i).min(max_out - out.len());
            out.extend_from_slice(&data[i..i + take]);
            i = end;
        } else if n > 128 {
            let len = 257 - usize::from(n);
            let Some(&b) = data.get(i) else { break };
            i += 1;
            let take = len.min(max_out - out.len());
            out.resize(out.len() + take, b);
        } else if eod_128 {
            break;
        }
    }
    out
}

/// Encodes bytes with PackBits. TIFF writers call this once per row.
pub fn encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 128 + 1);
    encode_into(data, &mut out);
    out
}

/// Appends the PackBits encoding of `data` to `out`.
pub fn encode_into(data: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    let n = data.len();
    while i < n {
        // Length of the run starting at i.
        let b = data[i];
        let mut run = 1;
        while i + run < n && run < 128 && data[i + run] == b {
            run += 1;
        }
        if run >= 2 {
            out.push((257 - run) as u8);
            out.push(b);
            i += run;
            continue;
        }
        // Literal: extend until a run of 3 or more starts, or 128 bytes.
        let start = i;
        let mut len = 0;
        while i < n && len < 128 {
            if i + 2 < n && data[i] == data[i + 1] && data[i] == data[i + 2] {
                break;
            }
            i += 1;
            len += 1;
        }
        if len == 0 {
            continue;
        }
        out.push((len - 1) as u8);
        out.extend_from_slice(&data[start..start + len]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_answer_from_tiff_spec() {
        // TIFF 6.0 section 9 example.
        let packed = [
            0xFE, 0xAA, 0x02, 0x80, 0x00, 0x2A, 0xFD, 0xAA, 0x03, 0x80, 0x00, 0x2A, 0x22, 0xF7, 0xAA,
        ];
        let unpacked = [
            0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0xAA, 0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0x22, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA,
            0xAA, 0xAA, 0xAA,
        ];
        assert_eq!(decode(&packed, 1000), unpacked);
        assert_eq!(decode(&encode(&unpacked), 1000), unpacked);
    }

    #[test]
    fn round_trip_random() {
        let mut s = 0x1234_5678_9abc_def0u64;
        for len in 0..600 {
            let mut v = Vec::with_capacity(len);
            for _ in 0..len {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                // Small alphabet so runs happen.
                v.push((s % 3) as u8);
            }
            let e = encode(&v);
            assert_eq!(decode(&e, usize::MAX), v);
        }
    }

    #[test]
    fn noop_and_eod() {
        assert_eq!(decode(&[0x80, 0x00, 0x41], 10), b"A");
        assert_eq!(decode_with(&[0x80, 0x00, 0x41], 10, true), b"");
        assert_eq!(decode(&[0x05, 1, 2], 10), [1, 2]);
        assert_eq!(decode(&[0xFF], 10), Vec::<u8>::new());
        assert_eq!(decode(&[0x81, 7], 3), [7, 7, 7]);
    }
}
