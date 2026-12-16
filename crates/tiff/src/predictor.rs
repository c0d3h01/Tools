//! TIFF predictors: horizontal differencing (2) and floating point (3).
//!
//! Buffers hold rows of `row_bytes` bytes; multi-byte samples are big-endian
//! (the crate's canonical order) when these run.

use crate::error::{unsupported, Result};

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
