//! Arithmetic in GF(256) with the primitive polynomial x^8 + x^4 + x^3 + x^2 + 1
//! (0x11D) and Reed-Solomon error correction codewords.

/// Antilog table: `EXP[i] = a^i`, doubled so `EXP[log a + log b]` needs no reduction.
pub(crate) const EXP: [u8; 512] = build_tables().0;
/// Log table: `LOG[a^i] = i` for nonzero values; `LOG[0]` is unused.
pub(crate) const LOG: [u8; 256] = build_tables().1;

const fn build_tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x: u16 = 1;
    let mut i = 0;
    while i < 255 {
        exp[i] = x as u8;
        exp[i + 255] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11D;
        }
        i += 1;
    }
    // Two extra entries so any sum of two logs (at most 508) is in range.
    exp[510] = exp[0];
    exp[511] = exp[1];
    (exp, log)
}

/// Multiplies two field elements.
#[inline]
pub(crate) fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + LOG[b as usize] as usize]
    }
}

/// Coefficients of the generator polynomial prod_{i<degree} (x - a^i), highest
/// power first, without the leading 1.
pub(crate) fn generator(degree: usize) -> Vec<u8> {
    let mut g = vec![0u8; degree];
    if let Some(last) = g.last_mut() {
        *last = 1;
    }
    // g holds the polynomial (without leading 1) for the product so far,
    // starting from the constant 1.
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            let next = g.get(j + 1).copied().unwrap_or(0);
            g[j] = mul(g[j], root) ^ next;
        }
        root = mul(root, 2);
    }
    g
}

/// Reed-Solomon ECC codewords: the remainder of data(x) * x^n divided by the
/// generator of degree n.
pub(crate) fn ecc(data: &[u8], n: usize) -> Vec<u8> {
    let gen = generator(n);
    ecc_with(data, &gen)
}

/// Same as [`ecc`] with a precomputed generator.
pub(crate) fn ecc_with(data: &[u8], gen: &[u8]) -> Vec<u8> {
    let n = gen.len();
    let mut rem = vec![0u8; n];
    if n == 0 {
        return rem;
    }
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[n - 1] = 0;
        if factor != 0 {
            for (r, &g) in rem.iter_mut().zip(gen) {
                *r ^= mul(g, factor);
            }
        }
    }
    rem
}

#[cfg(test)]
#[allow(clippy::needless_range_loop)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_inverse() {
        for a in 1..=255u8 {
            assert_eq!(EXP[LOG[a as usize] as usize], a);
        }
        // a^255 = 1 and all powers distinct
        let mut seen = [false; 256];
        for &e in &EXP[..255] {
            assert!(!seen[e as usize]);
            seen[e as usize] = true;
        }
        assert!(!seen[0]);
    }

    #[test]
    fn mul_matches_slow() {
        fn slow(mut a: u8, mut b: u8) -> u8 {
            let mut r = 0u8;
            while b != 0 {
                if b & 1 != 0 {
                    r ^= a;
                }
                let hi = a & 0x80;
                a <<= 1;
                if hi != 0 {
                    a ^= 0x1D;
                }
                b >>= 1;
            }
            r
        }
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                assert_eq!(mul(a, b), slow(a, b));
            }
        }
    }

    #[test]
    fn generator_known_degree_7() {
        // Degree 7 generator from the standard's Annex A, as exponents of a:
        // x^7 + a^87 x^6 + a^229 x^5 + a^146 x^4 + a^149 x^3 + a^238 x^2 + a^102 x + a^21
        let want: Vec<u8> = [87, 229, 146, 149, 238, 102, 21].iter().map(|&e| EXP[e]).collect();
        assert_eq!(generator(7), want);
    }

    #[test]
    fn generator_roots() {
        for n in [7usize, 10, 13, 17, 30] {
            let g = generator(n);
            for i in 0..n {
                let x = EXP[i];
                let mut acc = 1u8; // leading coefficient
                for &c in &g {
                    acc = mul(acc, x) ^ c;
                }
                assert_eq!(acc, 0, "a^{i} is a root of degree {n}");
            }
        }
    }
}
