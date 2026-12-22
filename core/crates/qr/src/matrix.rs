//! Symbol construction: function patterns, format and version information,
//! data placement.

use crate::tables::ALIGNMENT;

/// A square grid of modules being built, with a map of function modules.
#[derive(Debug, Clone)]
pub(crate) struct Matrix {
    pub(crate) size: usize,
    pub(crate) dark: Vec<bool>,
    pub(crate) function: Vec<bool>,
}

impl Matrix {
    /// Empty symbol of a version with all function patterns drawn (format
    /// areas reserved, light).
    pub(crate) fn new(version: u8) -> Matrix {
        let size = 17 + 4 * version as usize;
        let mut m = Matrix {
            size,
            dark: vec![false; size * size],
            function: vec![false; size * size],
        };
        m.draw_function_patterns(version);
        m
    }

    #[cfg(test)]
    pub(crate) fn get(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.function[i] = true;
    }

    fn draw_function_patterns(&mut self, version: u8) {
        let size = self.size;
        // Timing patterns.
        for i in 0..size {
            self.set_function(6, i, i % 2 == 0);
            self.set_function(i, 6, i % 2 == 0);
        }
        // Finder patterns with separators.
        self.draw_finder(3, 3);
        self.draw_finder(size - 4, 3);
        self.draw_finder(3, size - 4);
        // Alignment patterns, except the three that would overlap finders.
        let pos = ALIGNMENT[version as usize];
        let n = pos.len();
        for (i, &cy) in pos.iter().enumerate() {
            for (j, &cx) in pos.iter().enumerate() {
                let corner = (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0);
                if !corner {
                    self.draw_alignment(cx as usize, cy as usize);
                }
            }
        }
        // Reserve format areas (drawn later) and the dark module.
        self.draw_format_bits(0);
        self.draw_version(version);
    }

    fn draw_finder(&mut self, cx: usize, cy: usize) {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let x = cx as i32 + dx;
                let y = cy as i32 + dy;
                if x < 0 || y < 0 || x >= self.size as i32 || y >= self.size as i32 {
                    continue;
                }
                let d = dx.abs().max(dy.abs());
                self.set_function(x as usize, y as usize, d != 2 && d != 4);
            }
        }
    }

    fn draw_alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let d = dx.abs().max(dy.abs());
                self.set_function((cx as i32 + dx) as usize, (cy as i32 + dy) as usize, d != 1);
            }
        }
    }

    /// Draws both copies of the format information for a level and mask, and
    /// the dark module.
    pub(crate) fn draw_format(&mut self, level_bits: u32, mask: u8) {
        self.draw_format_bits(format_bits(level_bits, mask));
    }

    fn draw_format_bits(&mut self, bits: u32) {
        let size = self.size;
        let bit = |i: u32| (bits >> i) & 1 != 0;
        // Copy around the top-left finder.
        for i in 0..6 {
            self.set_function(8, i as usize, bit(i));
        }
        self.set_function(8, 7, bit(6));
        self.set_function(8, 8, bit(7));
        self.set_function(7, 8, bit(8));
        for i in 9..15 {
            self.set_function((14 - i) as usize, 8, bit(i));
        }
        // Copy split between the top-right and bottom-left finders.
        for i in 0..8 {
            self.set_function(size - 1 - i as usize, 8, bit(i));
        }
        for i in 8..15 {
            self.set_function(8, size - 15 + i as usize, bit(i));
        }
        self.set_function(8, size - 8, true);
    }

    fn draw_version(&mut self, version: u8) {
        if version < 7 {
            return;
        }
        let bits = version_bits(version);
        let size = self.size;
        for i in 0..18usize {
            let dark = (bits >> i) & 1 != 0;
            let a = size - 11 + i % 3;
            let b = i / 3;
            self.set_function(a, b, dark);
            self.set_function(b, a, dark);
        }
    }

    /// Number of modules not used by function patterns.
    #[cfg(test)]
    pub(crate) fn data_module_count(&self) -> usize {
        self.function.iter().filter(|&&f| !f).count()
    }

    /// Places codeword bits in the zigzag order; leftover modules (remainder
    /// bits) stay light.
    pub(crate) fn place_codewords(&mut self, codewords: &[u8]) {
        let size = self.size;
        let total_bits = codewords.len() * 8;
        let mut i = 0usize;
        let mut right = size as isize - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            let r = right as usize;
            let upward = (r + 1) & 2 == 0;
            for vert in 0..size {
                let y = if upward { size - 1 - vert } else { vert };
                for j in 0..2 {
                    let x = r - j;
                    let idx = y * size + x;
                    if !self.function[idx] && i < total_bits {
                        let byte = codewords.get(i >> 3).copied().unwrap_or(0);
                        self.dark[idx] = (byte >> (7 - (i & 7))) & 1 != 0;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    /// XORs a mask pattern onto the non-function modules.
    pub(crate) fn apply_mask(&mut self, mask: u8) {
        let size = self.size;
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if !self.function[idx] && mask_bit(mask, y, x) {
                    self.dark[idx] = !self.dark[idx];
                }
            }
        }
    }
}

/// Mask condition of Table 10 for row `i`, column `j`: true means invert.
pub(crate) fn mask_bit(mask: u8, i: usize, j: usize) -> bool {
    match mask {
        0 => (i + j).is_multiple_of(2),
        1 => i.is_multiple_of(2),
        2 => j.is_multiple_of(3),
        3 => (i + j).is_multiple_of(3),
        4 => (i / 2 + j / 3).is_multiple_of(2),
        5 => (i * j) % 2 + (i * j) % 3 == 0,
        6 => ((i * j) % 2 + (i * j) % 3).is_multiple_of(2),
        _ => ((i + j) % 2 + (i * j) % 3).is_multiple_of(2),
    }
}

/// The 15-bit format information: 2 level bits and 3 mask bits, BCH(15,5)
/// with generator 0x537, XORed with 0x5412.
pub(crate) fn format_bits(level_bits: u32, mask: u8) -> u32 {
    let data = (level_bits << 3) | u32::from(mask & 7);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | (rem & 0x3FF)) ^ 0x5412
}

/// The 18-bit version information: 6 version bits, BCH(18,6) with generator 0x1F25.
pub(crate) fn version_bits(version: u8) -> u32 {
    let data = u32::from(version);
    let mut rem = data;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
    }
    (data << 12) | (rem & 0xFFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::raw_data_modules;

    #[test]
    fn data_modules_match_formula() {
        for v in 1..=40u8 {
            let m = Matrix::new(v);
            assert_eq!(m.data_module_count(), raw_data_modules(v as usize), "v{v}");
        }
    }

    #[test]
    fn known_format_strings() {
        // Level bits: L=01, M=00, Q=11, H=10.
        assert_eq!(format_bits(0b00, 0), 0b101010000010010);
        assert_eq!(format_bits(0b01, 0), 0b111011111000100);
        assert_eq!(format_bits(0b11, 0), 0b011010101011111);
        assert_eq!(format_bits(0b10, 0), 0b001011010001001);
        assert_eq!(format_bits(0b01, 7), 0b110100101110110);
        assert_eq!(format_bits(0b11, 6), 0b010111011011010);
        assert_eq!(format_bits(0b00, 3), 0b101101101001011);
        assert_eq!(format_bits(0b10, 7), 0b000100000111011);
        assert_eq!(format_bits(0b00, 5), 0b100000011001110);
    }

    #[test]
    fn known_version_strings() {
        assert_eq!(version_bits(7), 0b000111110010010100);
        assert_eq!(version_bits(8), 0b001000010110111100);
        assert_eq!(version_bits(40), 0b101000110001101001);
    }

    #[test]
    fn finder_shape() {
        let m = Matrix::new(1);
        let row0: Vec<bool> = (0..8).map(|x| m.get(x, 0)).collect();
        assert_eq!(row0, [true, true, true, true, true, true, true, false]);
        let row2: Vec<bool> = (0..8).map(|x| m.get(x, 2)).collect();
        assert_eq!(row2, [true, false, true, true, true, false, true, false]);
        // Dark module.
        assert!(m.get(8, m.size - 8));
    }
}
