//! Mask evaluation: the four penalty rules of ISO/IEC 18004 section 7.8.3.

/// Weight of rule N1 (runs of five or more).
pub(crate) const N1: u32 = 3;
/// Weight of rule N2 (2x2 blocks).
pub(crate) const N2: u32 = 3;
/// Weight of rule N3 (finder-like patterns).
pub(crate) const N3: u32 = 40;
/// Weight of rule N4 (dark proportion).
pub(crate) const N4: u32 = 10;

/// Calls `f(line)` with every row and every column of a `size` x `size` grid
/// stored row by row.
fn for_each_line(grid: &[bool], size: usize, mut f: impl FnMut(&[bool])) {
    for row in grid.chunks_exact(size.max(1)).take(size) {
        f(row);
    }
    let mut col = vec![false; size];
    for x in 0..size {
        for (y, m) in col.iter_mut().enumerate() {
            *m = grid.get(y * size + x).copied().unwrap_or(false);
        }
        f(&col);
    }
}

/// N1 score of one line.
fn line_runs(line: &[bool]) -> u32 {
    let mut score = 0u32;
    let mut run = 0u32;
    let mut prev = None;
    for &m in line {
        if Some(m) == prev {
            run += 1;
        } else {
            if run >= 5 {
                score += N1 + run - 5;
            }
            run = 1;
            prev = Some(m);
        }
    }
    if run >= 5 {
        score += N1 + run - 5;
    }
    score
}

/// N3 score of one line. A 15-bit window slides over the line padded with
/// four light modules on each side: bits 10..4 must be 1011101 and either the
/// four bits before (14..11) or the four after (3..0) must be light.
fn line_finder(line: &[bool]) -> u32 {
    if line.len() < 7 {
        return 0;
    }
    let mut score = 0u32;
    let mut window = 0u32;
    let padded = line.len() + 8;
    for i in 0..padded {
        let dark = i >= 4 && line.get(i - 4).copied().unwrap_or(false);
        window = ((window << 1) | u32::from(dark)) & 0x7FFF;
        if i >= 14 && (window >> 4) & 0x7F == 0b101_1101 && (window >> 11 == 0 || window & 0xF == 0) {
            score += N3;
        }
    }
    score
}

#[cfg(test)]
/// Rule 1: each run of k >= 5 same-coloured modules in a row or column
/// scores N1 + (k - 5).
pub(crate) fn penalty_runs(grid: &[bool], size: usize) -> u32 {
    let mut score = 0;
    for_each_line(grid, size, |l| score += line_runs(l));
    score
}

/// Rule 2: each 2x2 block of one colour scores N2 (blocks may overlap).
pub(crate) fn penalty_blocks(grid: &[bool], size: usize) -> u32 {
    let mut score = 0u32;
    let rows: Vec<&[bool]> = grid.chunks_exact(size.max(1)).take(size).collect();
    for pair in rows.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for x in 0..size.saturating_sub(1) {
            let c = a[x];
            if a[x + 1] == c && b[x] == c && b[x + 1] == c {
                score += N2;
            }
        }
    }
    score
}

#[cfg(test)]
/// Rule 3: each 1:1:3:1:1 pattern (dark, light, dark x3, light, dark) in a row
/// or column with four light modules before or after it scores N3, once per
/// occurrence. Positions outside the symbol are light (quiet zone).
pub(crate) fn penalty_finder_like(grid: &[bool], size: usize) -> u32 {
    let mut score = 0;
    for_each_line(grid, size, |l| score += line_finder(l));
    score
}

/// Rule 4: N4 for every full 5 % the dark share is away from 50 %.
pub(crate) fn penalty_balance(grid: &[bool]) -> u32 {
    let total = grid.len();
    if total == 0 {
        return 0;
    }
    let dark = grid.iter().filter(|&&m| m).count();
    let k = (20 * dark).abs_diff(10 * total) / total;
    N4 * k as u32
}

/// Total penalty score of a finished symbol.
pub(crate) fn penalty(grid: &[bool], size: usize) -> u32 {
    let mut lines = 0;
    for_each_line(grid, size, |l| lines += line_runs(l) + line_finder(l));
    lines + penalty_blocks(grid, size) + penalty_balance(grid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&str]) -> (Vec<bool>, usize) {
        let size = rows.len();
        let mut g = Vec::new();
        for r in rows {
            assert_eq!(r.len(), size);
            g.extend(r.bytes().map(|b| b == b'#'));
        }
        (g, size)
    }

    #[test]
    fn runs() {
        // 6x6 checkerboard has no runs.
        let (g, n) = grid(&["#.#.#.", ".#.#.#", "#.#.#.", ".#.#.#", "#.#.#.", ".#.#.#"]);
        assert_eq!(penalty_runs(&g, n), 0);
        // One row of 5 dark (3), one row of 6 light (4); columns: none.
        let (g, n) = grid(&["#####.", "......", "#.#.#.", ".#.#.#", "#.#.#.", ".#.#.#"]);
        // Column 5: ". . . # . #" no run; column 0: "# . # . # ." none.
        assert_eq!(penalty_runs(&g, n), 3 + 4);
        // All light 5x5: 5 rows + 5 columns of length 5 -> 10 * 3.
        let (g, n) = grid(&["....."; 5]);
        assert_eq!(penalty_runs(&g, n), 30);
        // 7x7 all dark: 14 runs of 7 -> 14 * 5.
        let (g, n) = grid(&["#######"; 7]);
        assert_eq!(penalty_runs(&g, n), 70);
    }

    #[test]
    fn blocks() {
        let (g, n) = grid(&["#.#.", ".#.#", "#.#.", ".#.#"]);
        assert_eq!(penalty_blocks(&g, n), 0);
        // 3x3 all dark: four overlapping 2x2 blocks.
        let (g, n) = grid(&["###", "###", "###"]);
        assert_eq!(penalty_blocks(&g, n), 12);
        let (g, n) = grid(&["##.", "##.", "..#"]);
        // Top-left dark block; no other uniform 2x2 block.
        assert_eq!(penalty_blocks(&g, n), 3);
    }

    #[test]
    fn finder_like() {
        // Row with the pattern at the left edge: 4 light after it.
        let mut rows = vec!["#.###.#....#".to_string()];
        // Fill other rows with a pattern that cannot match: alternate rows.
        for i in 1..12 {
            rows.push(if i % 2 == 1 { "##.##.##.##." } else { ".##.##.##.##" }.to_string());
        }
        let r: Vec<&str> = rows.iter().map(String::as_str).collect();
        let (g, n) = grid(&r);
        assert_eq!(penalty_finder_like(&g, n), 40);

        // Pattern in the middle with only 3 light either side: no score.
        let mut rows = vec!["#...#.###.#...".to_string()];
        rows[0] = "#..#.###.#..##".to_string();
        for i in 1..14 {
            rows.push(if i % 2 == 1 { "##.##.##.##.##" } else { ".##.##.##.##.#" }.to_string());
        }
        let r: Vec<&str> = rows.iter().map(String::as_str).collect();
        let (g, n) = grid(&r);
        assert_eq!(penalty_finder_like(&g, n), 0);

        // Pattern touching the right edge counts: the outside is light.
        let mut rows = vec!["##.#.#..#.###.#".to_string()];
        for i in 1..15 {
            rows.push(if i % 2 == 1 { "##.##.##.##.##." } else { ".##.##.##.##.##" }.to_string());
        }
        let r: Vec<&str> = rows.iter().map(String::as_str).collect();
        let (g, n) = grid(&r);
        assert_eq!(penalty_finder_like(&g, n), 40);

        // Light on both sides still counts once.
        let mut rows = vec!["....#.###.#....".to_string()];
        for i in 1..15 {
            rows.push(if i % 2 == 1 { "##.##.##.##.##." } else { ".##.##.##.##.##" }.to_string());
        }
        let r: Vec<&str> = rows.iter().map(String::as_str).collect();
        let (g, n) = grid(&r);
        assert_eq!(penalty_finder_like(&g, n), 40);
    }

    #[test]
    fn finder_like_in_columns() {
        // Transpose of the first row case above.
        let row = "#.###.#....#";
        let n = row.len();
        let mut g = vec![false; n * n];
        for (y, c) in row.bytes().enumerate() {
            g[y * n] = c == b'#';
        }
        for y in 0..n {
            for x in 1..n {
                // Columns 1.. alternate so no column or row matches.
                g[y * n + x] = (x + y) % 3 != 0;
            }
        }
        assert_eq!(penalty_finder_like(&g, n), 40);
    }

    #[test]
    fn balance() {
        // 50 %: 0.
        assert_eq!(penalty_balance(&[true, false, true, false]), 0);
        // 100 %: 10 steps of 5 %.
        assert_eq!(penalty_balance(&[true; 20]), 100);
        // 0 %: also 100.
        assert_eq!(penalty_balance(&[false; 20]), 100);
        // 55 % exactly: k = 1.
        let mut g = vec![false; 20];
        g[..11].fill(true);
        assert_eq!(penalty_balance(&g), 10);
        // 54 %: k = 0.
        let mut g = vec![false; 100];
        g[..54].fill(true);
        assert_eq!(penalty_balance(&g), 0);
        // 39 %: |39 - 50| = 11 -> k = 2.
        let mut g = vec![false; 100];
        g[..39].fill(true);
        assert_eq!(penalty_balance(&g), 20);
    }

    /// Direct transcription of rule 3 used to check the sliding window.
    fn finder_reference(grid: &[bool], size: usize) -> u32 {
        const PATTERN: [bool; 7] = [true, false, true, true, true, false, true];
        let mut score = 0;
        let mut lines: Vec<Vec<bool>> = Vec::new();
        for y in 0..size {
            lines.push((0..size).map(|x| grid[y * size + x]).collect());
        }
        for x in 0..size {
            lines.push((0..size).map(|y| grid[y * size + x]).collect());
        }
        for line in lines {
            let light = |i: isize| i < 0 || i >= size as isize || !line[i as usize];
            for s in 0..size.saturating_sub(6) {
                if line[s..s + 7] == PATTERN {
                    let s = s as isize;
                    if (s - 4..s).all(light) || (s + 7..s + 11).all(light) {
                        score += N3;
                    }
                }
            }
        }
        score
    }

    #[test]
    fn finder_window_matches_reference() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for size in [7usize, 8, 11, 15, 21, 25] {
            for _ in 0..300 {
                let g: Vec<bool> = (0..size * size)
                    .map(|_| {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        // Bias toward patterns with light runs.
                        seed % 5 < 2
                    })
                    .collect();
                assert_eq!(penalty_finder_like(&g, size), finder_reference(&g, size));
            }
        }
    }
}
