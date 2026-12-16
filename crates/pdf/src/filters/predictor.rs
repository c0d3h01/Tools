//! PNG (10 to 15) and TIFF (2) predictors (ISO 32000-1, 7.4.4.4).

use crate::error::{Error, Result};

/// Predictor parameters from `/DecodeParms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Predictor {
    /// `/Predictor`: 1 none, 2 TIFF, 10 to 15 PNG.
    pub predictor: i64,
    /// `/Colors`: components per sample.
    pub colors: usize,
    /// `/BitsPerComponent`: 1, 2, 4, 8 or 16.
    pub bpc: usize,
    /// `/Columns`: samples per row.
    pub columns: usize,
}

impl Predictor {
    /// Bytes per row of predicted data (without the PNG tag byte).
    pub fn row_bytes(&self) -> Result<usize> {
        self.colors
            .checked_mul(self.bpc)
            .and_then(|b| b.checked_mul(self.columns))
            .map(|bits| bits.div_ceil(8))
            .filter(|&n| n > 0 && n < (1 << 28))
            .ok_or(Error::TooLarge("a predictor row"))
    }

    fn bpp(&self) -> usize {
        (self.colors * self.bpc).div_ceil(8).max(1)
    }

    fn check(&self) -> Result<()> {
        if !matches!(self.bpc, 1 | 2 | 4 | 8 | 16) {
            return Err(Error::Filter(format!("predictor with {} bits per component", self.bpc)));
        }
        if self.colors == 0 || self.colors > 256 || self.columns == 0 {
            return Err(Error::Filter("predictor with no colours or columns".into()));
        }
        Ok(())
    }
}

/// Undoes the predictor. Data shorter than a whole row is decoded as far as
/// it goes.
pub fn undo(data: &[u8], p: &Predictor) -> Result<Vec<u8>> {
    match p.predictor {
        0 | 1 => Ok(data.to_vec()),
        2 => {
            p.check()?;
            Ok(undo_tiff(data, p, p.row_bytes()?))
        }
        10..=15 => {
            p.check()?;
            Ok(undo_png(data, p.row_bytes()?, p.bpp()))
        }
        other => Err(Error::Filter(format!("unknown predictor {other}"))),
    }
}

fn undo_png(data: &[u8], row_bytes: usize, bpp: usize) -> Vec<u8> {
    let stride = row_bytes + 1;
    let rows = data.len().div_ceil(stride);
    let mut out = Vec::with_capacity(rows * row_bytes);
    let mut prev = vec![0u8; row_bytes];
    for chunk in data.chunks(stride) {
        let Some((&tag, src)) = chunk.split_first() else {
            break;
        };
        let mut row = vec![0u8; src.len()];
        for i in 0..src.len() {
            let a = if i >= bpp { row[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            let x = src[i];
            row[i] = match tag {
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => x.wrapping_add(paeth(a, b, c)),
                _ => x,
            };
        }
        out.extend_from_slice(&row);
        prev[..row.len()].copy_from_slice(&row);
    }
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let pa = (p - a as i16).abs();
    let pb = (p - b as i16).abs();
    let pc = (p - c as i16).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn undo_tiff(data: &[u8], p: &Predictor, row_bytes: usize) -> Vec<u8> {
    let mut out = data.to_vec();
    let colors = p.colors;
    for row in out.chunks_mut(row_bytes) {
        match p.bpc {
            8 => {
                for i in colors..row.len() {
                    row[i] = row[i].wrapping_add(row[i - colors]);
                }
            }
            16 => {
                let step = colors * 2;
                let mut i = step;
                while i + 1 < row.len() {
                    let cur = u16::from_be_bytes([row[i], row[i + 1]]);
                    let left = u16::from_be_bytes([row[i - step], row[i - step + 1]]);
                    let v = cur.wrapping_add(left).to_be_bytes();
                    row[i] = v[0];
                    row[i + 1] = v[1];
                    i += 2;
                }
            }
            bits => {
                let mask = (1u16 << bits) - 1;
                let samples = row.len() * 8 / bits;
                let get = |row: &[u8], s: usize| -> u16 {
                    let bit = s * bits;
                    let byte = row[bit / 8] as u16;
                    (byte >> (8 - bits - bit % 8)) & mask
                };
                for s in colors..samples.min(colors * p.columns) {
                    let v = (get(row, s) + get(row, s - colors)) & mask;
                    let bit = s * bits;
                    let shift = 8 - bits - bit % 8;
                    let idx = bit / 8;
                    row[idx] = (row[idx] & !((mask as u8) << shift)) | ((v as u8) << shift);
                }
            }
        }
    }
    out
}

/// Applies the PNG Up predictor (tag 2 on every row) for `row_bytes`-wide rows.
pub fn png_up(data: &[u8], row_bytes: usize) -> Vec<u8> {
    let row_bytes = row_bytes.max(1);
    let mut out = Vec::with_capacity(data.len() + data.len() / row_bytes + 1);
    let mut prev: &[u8] = &[];
    for row in data.chunks(row_bytes) {
        out.push(2);
        for (i, &x) in row.iter().enumerate() {
            out.push(x.wrapping_sub(prev.get(i).copied().unwrap_or(0)));
        }
        prev = row;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(predictor: i64, colors: usize, bpc: usize, columns: usize) -> Predictor {
        Predictor {
            predictor,
            colors,
            bpc,
            columns,
        }
    }

    /// Encodes one row with a PNG filter type, the reference way.
    fn png_encode(data: &[u8], row_bytes: usize, bpp: usize, tag: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut prev = vec![0u8; row_bytes];
        for row in data.chunks(row_bytes) {
            out.push(tag);
            for i in 0..row.len() {
                let a = if i >= bpp { row[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                let pred = match tag {
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    4 => paeth(a, b, c),
                    _ => 0,
                };
                out.push(row[i].wrapping_sub(pred));
            }
            prev[..row.len()].copy_from_slice(row);
        }
        out
    }

    #[test]
    fn png_all_types() {
        let data: Vec<u8> = (0..3 * 5 * 7).map(|i| (i * 37 % 251) as u8).collect();
        for tag in 0..=4 {
            let enc = png_encode(&data, 15, 3, tag);
            assert_eq!(undo(&enc, &p(10 + tag as i64, 3, 8, 5)).unwrap(), data, "tag {tag}");
        }
        assert_eq!(undo(&png_up(&data, 15), &p(12, 3, 8, 5)).unwrap(), data);
    }

    #[test]
    fn tiff_8_and_16() {
        let data: Vec<u8> = vec![10, 20, 30, 5, 5, 5, 250, 1, 2];
        // Encode: subtract the previous pixel.
        let mut enc = data.clone();
        for i in (3..9).rev() {
            enc[i] = data[i].wrapping_sub(data[i - 3]);
        }
        assert_eq!(undo(&enc, &p(2, 3, 8, 3)).unwrap(), data);
        let d16: Vec<u8> = vec![0x01, 0x00, 0x02, 0x00, 0x03, 0x05];
        let enc16 = vec![0x01, 0x00, 0x01, 0x00, 0x01, 0x05];
        assert_eq!(undo(&enc16, &p(2, 1, 16, 3)).unwrap(), d16);
    }

    #[test]
    fn tiff_small_bits() {
        // 1 colour, 4 bits, 4 columns: samples 1,2,3,4 encoded as 1,1,1,1.
        let enc = [0x11, 0x11];
        assert_eq!(undo(&enc, &p(2, 1, 4, 4)).unwrap(), vec![0x12, 0x34]);
        // 1 bit: 1,1,0,1 -> diffs 1,0,1,1
        let enc = [0b1011_0000];
        assert_eq!(undo(&enc, &p(2, 1, 1, 4)).unwrap(), vec![0b1101_0000]);
    }

    #[test]
    fn partial_rows_and_bad_params() {
        let enc = [2u8, 1, 2, 3, 2, 1];
        assert_eq!(undo(&enc, &p(12, 1, 8, 3)).unwrap(), vec![1, 2, 3, 2]);
        assert!(undo(&enc, &p(12, 1, 7, 3)).is_err());
        assert!(undo(&enc, &p(12, 0, 8, 3)).is_err());
        assert!(undo(&enc, &p(12, 200, 16, usize::MAX / 2)).is_err());
        assert!(undo(&enc, &p(5, 1, 8, 3)).is_err());
    }
}
