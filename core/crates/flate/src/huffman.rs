//! Length-limited Huffman code lengths (package-merge) and canonical codes.

/// Computes code lengths for `freqs` with no length above `limit`.
///
/// Symbols with zero frequency get length 0. If fewer than two symbols are
/// used, extra symbols are given length 1 so the code has exactly two codes
/// (`freqs.len()` must be at least 2). The result is optimal for the limit.
pub(crate) fn code_lengths(freqs: &[u32], limit: u32, out: &mut [u8]) {
    debug_assert_eq!(freqs.len(), out.len());
    out.iter_mut().for_each(|l| *l = 0);
    let mut leaves: Vec<(u64, usize)> = freqs
        .iter()
        .enumerate()
        .filter(|(_, &f)| f > 0)
        .map(|(i, &f)| (f as u64, i))
        .collect();
    if leaves.len() < 2 {
        // Give two symbols length 1: the used one (if any) and the lowest other.
        let used = leaves.first().map(|&(_, i)| i);
        if let Some(i) = used {
            out[i] = 1;
        }
        let mut need = if used.is_some() { 1 } else { 2 };
        for (i, l) in out.iter_mut().enumerate() {
            if need == 0 {
                break;
            }
            if Some(i) != used {
                *l = 1;
                need -= 1;
            }
        }
        return;
    }
    leaves.sort_unstable();
    let n = leaves.len();
    debug_assert!(n <= 1 << limit);

    // lists[j] for j = 0 (deepest, leaves only) .. limit-1 (top).
    // Each item: (weight, is_package).
    let mut prev: Vec<(u64, bool)> = leaves.iter().map(|&(w, _)| (w, false)).collect();
    let mut lists: Vec<Vec<(u64, bool)>> = Vec::with_capacity(limit as usize);
    for _ in 1..limit {
        let packages: Vec<u64> = prev.chunks_exact(2).map(|p| p[0].0 + p[1].0).collect();
        let mut merged = Vec::with_capacity(n + packages.len());
        let (mut a, mut b) = (0, 0);
        while a < n || b < packages.len() {
            let take_leaf = match (leaves.get(a), packages.get(b)) {
                (Some(l), Some(&p)) => l.0 <= p,
                (Some(_), None) => true,
                _ => false,
            };
            if take_leaf {
                merged.push((leaves[a].0, false));
                a += 1;
            } else {
                merged.push((packages[b], true));
                b += 1;
            }
        }
        lists.push(std::mem::replace(&mut prev, merged));
    }
    lists.push(prev);

    // Walk from the top list down.
    let mut take = 2 * n - 2;
    for list in lists.iter().rev() {
        let mut leaves_taken = 0;
        let mut packages_taken = 0;
        for &(_, is_pkg) in list.iter().take(take) {
            if is_pkg {
                packages_taken += 1;
            } else {
                leaves_taken += 1;
            }
        }
        for &(_, sym) in &leaves[..leaves_taken] {
            out[sym] += 1;
        }
        take = 2 * packages_taken;
        if take == 0 {
            break;
        }
    }
}

/// Canonical codes (RFC 1951 §3.2.2), bit-reversed for an LSB-first writer.
pub(crate) fn canonical_codes(lens: &[u8], codes: &mut [u16]) {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize & 15] += 1;
    }
    count[0] = 0;
    let mut next = [0u16; 16];
    let mut code = 0u16;
    for len in 1..16 {
        code = (code.wrapping_add(count[len - 1])) << 1;
        next[len] = code;
    }
    for (sym, &l) in lens.iter().enumerate() {
        if l == 0 {
            codes[sym] = 0;
            continue;
        }
        let c = next[l as usize];
        next[l as usize] = c.wrapping_add(1);
        codes[sym] = c.reverse_bits() >> (16 - l as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kraft(lens: &[u8]) -> f64 {
        lens.iter().filter(|&&l| l > 0).map(|&l| 0.5f64.powi(l as i32)).sum()
    }

    fn cost(freqs: &[u32], lens: &[u8]) -> u64 {
        freqs.iter().zip(lens).map(|(&f, &l)| f as u64 * l as u64).sum()
    }

    /// Plain (unlimited) Huffman cost for comparison.
    fn huffman_cost(freqs: &[u32]) -> u64 {
        let mut w: Vec<u64> = freqs.iter().filter(|&&f| f > 0).map(|&f| f as u64).collect();
        if w.len() < 2 {
            return w.iter().sum();
        }
        let mut total = 0;
        while w.len() > 1 {
            w.sort_unstable_by(|a, b| b.cmp(a));
            let a = w.pop().unwrap();
            let b = w.pop().unwrap();
            total += a + b;
            w.push(a + b);
        }
        total
    }

    #[test]
    fn simple() {
        let f = [5, 9, 12, 13, 16, 45];
        let mut l = [0u8; 6];
        code_lengths(&f, 15, &mut l);
        assert_eq!(kraft(&l), 1.0);
        assert_eq!(cost(&f, &l), huffman_cost(&f));
    }

    #[test]
    fn limit_respected_fibonacci() {
        // Fibonacci weights force a deep tree without a limit.
        let mut f = vec![1u32, 1];
        while f.len() < 30 {
            let k = f.len();
            f.push(f[k - 1] + f[k - 2]);
        }
        for limit in [7u32, 9, 15] {
            let mut l = vec![0u8; f.len()];
            code_lengths(&f, limit, &mut l);
            assert!(l.iter().all(|&x| x as u32 <= limit && x > 0));
            assert!(kraft(&l) <= 1.0 + 1e-12);
            assert!((kraft(&l) - 1.0).abs() < 1e-12, "complete");
        }
    }

    #[test]
    fn optimal_when_unconstrained() {
        let mut x = 88172645463325252u64;
        for _ in 0..200 {
            let n = 2 + (x % 60) as usize;
            let mut f = vec![0u32; n];
            for v in f.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *v = (x % 1000) as u32;
            }
            let mut l = vec![0u8; n];
            code_lengths(&f, 15, &mut l);
            let used = f.iter().filter(|&&v| v > 0).count();
            if used >= 2 {
                assert_eq!(cost(&f, &l), huffman_cost(&f));
                assert!((kraft(&l) - 1.0).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn degenerate() {
        let mut l = [0u8; 4];
        code_lengths(&[0, 0, 0, 0], 15, &mut l);
        assert_eq!(l, [1, 1, 0, 0]);
        code_lengths(&[0, 0, 7, 0], 15, &mut l);
        assert_eq!(l, [1, 0, 1, 0]);
    }

    #[test]
    fn canonical_example() {
        // RFC 1951 §3.2.2 example: lengths (3,3,3,3,3,2,4,4).
        let lens = [3u8, 3, 3, 3, 3, 2, 4, 4];
        let mut codes = [0u16; 8];
        canonical_codes(&lens, &mut codes);
        let expect = [0b010u16, 0b011, 0b100, 0b101, 0b110, 0b00, 0b1110, 0b1111];
        for i in 0..8 {
            let l = lens[i] as u32;
            let rev = codes[i].reverse_bits() >> (16 - l);
            assert_eq!(rev, expect[i]);
        }
    }
}
