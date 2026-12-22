//! TIFF predictors: horizontal differencing (2) and floating point (3).
//!
//! Buffers hold rows of `row_bytes` bytes; multi-byte samples are big-endian
//! (the crate's canonical order) when these run. [`undo_horizontal_rows`] is
//! public for the PDF `/Predictor 2`, which also allows 1, 2 and 4-bit samples.

use crate::error::{unsupported, Result};

/// Undoes horizontal differencing (predictor 2) in place, as TIFF and the PDF
/// `/Predictor 2` define it. Rows are `row_bytes` long (a shorter last row is
/// undone as far as it goes) and hold `width` pixels of `samples` samples of
/// `bits` bits each. Samples of 8 bits or more are big-endian; 1, 2 and 4-bit
/// samples are packed most significant bit first, and the padding bits at
/// the end of a row are left as they are. Other sample sizes are
/// [`crate::Error::Unsupported`].
///
/// ```
/// // One row of four 4-bit samples, each stored as the difference from the
/// // one before: 1, +1, +1, +1.
/// let mut row = [0x11, 0x11];
/// tools_tiff::predictor::undo_horizontal_rows(&mut row, 2, 4, 1, 4).unwrap();
/// assert_eq!(row, [0x12, 0x34]);
/// ```
pub fn undo_horizontal_rows(buf: &mut [u8], row_bytes: usize, width: usize, samples: usize, bits: u16) -> Result<()> {
    if !matches!(bits, 1 | 2 | 4) {
        return undo_horizontal(buf, row_bytes, samples, bits);
    }
    if row_bytes == 0 || samples == 0 {
        return Ok(());
    }
    let bits = usize::from(bits);
    let mask = (1u8 << bits) - 1;
    let shift = |s: usize| 8 - bits - s * bits % 8;
    for row in buf.chunks_mut(row_bytes) {
        let count = (row.len() * 8 / bits).min(samples.saturating_mul(width));
        for s in samples..count {
            let left = (row[(s - samples) * bits / 8] >> shift(s - samples)) & mask;
            let (at, sh) = (s * bits / 8, shift(s));
            let v = ((row[at] >> sh) & mask).wrapping_add(left) & mask;
            row[at] = (row[at] & !(mask << sh)) | (v << sh);
        }
    }
    Ok(())
}

/// Undoes horizontal differencing (predictor 2) in place. `stride` is the
/// number of samples per pixel in the buffer (1 for a planar plane).
pub(crate) fn undo_horizontal(buf: &mut [u8], row_bytes: usize, stride: usize, bits: u16) -> Result<()> {
    if row_bytes == 0 || stride == 0 {
        return Ok(());
    }
    match bits {
        8 => {
            for row in buf.chunks_mut(row_bytes) {
                for i in stride..row.len() {
                    row[i] = row[i].wrapping_add(row[i - stride]);
                }
            }
        }
        16 => {
            let step = stride * 2;
            for row in buf.chunks_mut(row_bytes) {
                let mut i = step;
                while i + 2 <= row.len() {
                    let a = u16::from_be_bytes([row[i - step], row[i - step + 1]]);
                    let b = u16::from_be_bytes([row[i], row[i + 1]]);
                    row[i..i + 2].copy_from_slice(&b.wrapping_add(a).to_be_bytes());
                    i += 2;
                }
            }
        }
        32 => {
            let step = stride * 4;
            for row in buf.chunks_mut(row_bytes) {
                let mut i = step;
                while i + 4 <= row.len() {
                    let a = u32::from_be_bytes([row[i - step], row[i - step + 1], row[i - step + 2], row[i - step + 3]]);
                    let b = u32::from_be_bytes([row[i], row[i + 1], row[i + 2], row[i + 3]]);
                    row[i..i + 4].copy_from_slice(&b.wrapping_add(a).to_be_bytes());
                    i += 4;
                }
            }
        }
        64 => {
            let step = stride * 8;
            for row in buf.chunks_mut(row_bytes) {
                let mut i = step;
                while i + 8 <= row.len() {
                    let mut a = [0u8; 8];
                    let mut b = [0u8; 8];
                    a.copy_from_slice(&row[i - step..i - step + 8]);
                    b.copy_from_slice(&row[i..i + 8]);
                    let v = u64::from_be_bytes(b).wrapping_add(u64::from_be_bytes(a));
                    row[i..i + 8].copy_from_slice(&v.to_be_bytes());
                    i += 8;
                }
            }
        }
        other => return Err(unsupported(format!("the horizontal predictor with {other}-bit samples"))),
    }
    Ok(())
}

/// Undoes the floating-point predictor (3) in place, leaving big-endian
/// samples. Each row holds the samples' bytes split into planes, most
/// significant byte plane first, then byte-wise differenced.
pub(crate) fn undo_float(buf: &mut [u8], row_bytes: usize, stride: usize, bits: u16) -> Result<()> {
    if !matches!(bits, 16 | 24 | 32 | 64) {
        return Err(unsupported(format!("the floating-point predictor with {bits}-bit samples")));
    }
    if row_bytes == 0 || stride == 0 {
        return Ok(());
    }
    let bps = usize::from(bits / 8);
    let mut tmp = vec![0u8; row_bytes];
    for row in buf.chunks_mut(row_bytes) {
        if row.len() != row_bytes {
            break;
        }
        for i in stride..row.len() {
            row[i] = row[i].wrapping_add(row[i - stride]);
        }
        tmp.copy_from_slice(row);
        let wc = row_bytes / bps;
        for count in 0..wc {
            for byte in 0..bps {
                row[bps * count + byte] = tmp[byte * wc + count];
            }
        }
    }
    Ok(())
}

/// Applies horizontal differencing to 8-bit rows (for the writer).
pub(crate) fn apply_horizontal_8(buf: &mut [u8], row_bytes: usize, stride: usize) {
    if row_bytes == 0 {
        return;
    }
    for row in buf.chunks_mut(row_bytes) {
        for i in (stride..row.len()).rev() {
            row[i] = row[i].wrapping_sub(row[i - stride]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_8_round_trip() {
        let orig: Vec<u8> = (0..60u32).map(|i| (i * 37 % 251) as u8).collect();
        let mut b = orig.clone();
        apply_horizontal_8(&mut b, 12, 3);
        assert_ne!(b, orig);
        undo_horizontal(&mut b, 12, 3, 8).unwrap();
        assert_eq!(b, orig);
    }

    #[test]
    fn horizontal_16() {
        // Two pixels of one sample: 1000, +5 -> 1005.
        let mut b = vec![0x03, 0xE8, 0x00, 0x05];
        undo_horizontal(&mut b, 4, 1, 16).unwrap();
        assert_eq!(b, [0x03, 0xE8, 0x03, 0xED]);
    }

    #[test]
    fn packed_rows() {
        // 1 bit: 1,1,0,1 stored as 1,0,1,1; the padding bits stay.
        let mut b = [0b1011_0101];
        undo_horizontal_rows(&mut b, 1, 4, 1, 1).unwrap();
        assert_eq!(b, [0b1101_0101]);
        // 2 bits, two samples per pixel: (1,2), (+1,+3), (+2,+0) -> (1,2), (2,1), (0,1).
        let mut b = [0b01_10_01_11, 0b10_00_00_00];
        undo_horizontal_rows(&mut b, 2, 3, 2, 2).unwrap();
        assert_eq!(b, [0b01_10_10_01, 0b00_01_00_00]);
        // Two rows of three 4-bit samples, the last row cut short.
        let mut b = [0x12, 0x30, 0xF1];
        undo_horizontal_rows(&mut b, 2, 3, 1, 4).unwrap();
        assert_eq!(b, [0x13, 0x60, 0xF0]);
        // Nothing to do.
        undo_horizontal_rows(&mut [], 0, 0, 1, 1).unwrap();
        undo_horizontal_rows(&mut [7], 1, 8, 0, 1).unwrap();
    }

    #[test]
    fn whole_byte_rows_match_the_decoder() {
        let orig: Vec<u8> = (0..72u32).map(|i| (i * 53 % 251) as u8).collect();
        for (bits, samples) in [(8u16, 3usize), (16, 1), (16, 3), (32, 1), (64, 1)] {
            let mut a = orig.clone();
            let mut b = orig.clone();
            undo_horizontal(&mut a, 24, samples, bits).unwrap();
            undo_horizontal_rows(&mut b, 24, 1, samples, bits).unwrap();
            assert_eq!(a, b, "{bits} bits");
        }
        assert!(undo_horizontal_rows(&mut [0; 4], 4, 4, 1, 3).is_err());
        assert!(undo_horizontal_rows(&mut [0; 4], 4, 4, 1, 12).is_err());
    }

    #[test]
    fn float_predictor() {
        // Encode two f32 samples (1.5, -2.0) the way the predictor does.
        let vals = [1.5f32, -2.0];
        let bytes: Vec<[u8; 4]> = vals.iter().map(|v| v.to_be_bytes()).collect();
        let mut planes = Vec::new();
        for byte in 0..4 {
            for b in &bytes {
                planes.push(b[byte]);
            }
        }
        for i in (1..planes.len()).rev() {
            planes[i] = planes[i].wrapping_sub(planes[i - 1]);
        }
        undo_float(&mut planes, 8, 1, 32).unwrap();
        assert_eq!(&planes[0..4], &1.5f32.to_be_bytes());
        assert_eq!(&planes[4..8], &(-2.0f32).to_be_bytes());
    }
}
