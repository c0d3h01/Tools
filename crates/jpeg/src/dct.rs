//! Fixed-point 8x8 DCTs (T.81 A.3.3) using the Loeffler-Ligtenberg-Moschytz
//! factorisation: 12 multiplies per 8-point pass for the odd part and 3 for
//! the even part.
//!
//! Constants have 13 fractional bits (`CONST_BITS`). Between the two passes
//! results keep 2 extra bits (`PASS1_BITS`). Each descale rounds to nearest.
//! The inverse transform works in `i64`, so no coefficient values, however
//! hostile, can overflow; for real data the result is within one level of
//! an exact floating-point IDCT.

const CONST_BITS: u32 = 13;
const PASS1_BITS: u32 = 2;

const FIX_0_298631336: i64 = 2446;
const FIX_0_390180644: i64 = 3196;
const FIX_0_541196100: i64 = 4433;
const FIX_0_765366865: i64 = 6270;
const FIX_0_899976223: i64 = 7373;
const FIX_1_175875602: i64 = 9633;
const FIX_1_501321110: i64 = 12299;
const FIX_1_847759065: i64 = 15137;
const FIX_1_961570560: i64 = 16069;
const FIX_2_053119869: i64 = 16819;
const FIX_2_562915447: i64 = 20995;
const FIX_3_072711026: i64 = 25172;

#[inline(always)]
fn descale(x: i64, n: u32) -> i64 {
    (x + (1 << (n - 1))) >> n
}

/// One 8-point inverse transform on `v` (even part, odd part, butterflies),
/// returning the eight outputs scaled by `2^CONST_BITS`, undescaled.
#[inline(always)]
fn idct_1d(v: [i64; 8]) -> [i64; 8] {
    // Even part.
    let z2 = v[2];
    let z3 = v[6];
    let z1 = (z2 + z3) * FIX_0_541196100;
    let tmp2 = z1 - z3 * FIX_1_847759065;
    let tmp3 = z1 + z2 * FIX_0_765366865;
    let tmp0 = (v[0] + v[4]) << CONST_BITS;
    let tmp1 = (v[0] - v[4]) << CONST_BITS;
    let tmp10 = tmp0 + tmp3;
    let tmp13 = tmp0 - tmp3;
    let tmp11 = tmp1 + tmp2;
    let tmp12 = tmp1 - tmp2;
    // Odd part.
    let (mut t0, mut t1, mut t2, mut t3) = (v[7], v[5], v[3], v[1]);
    let z1 = t0 + t3;
    let z2 = t1 + t2;
    let z3 = t0 + t2;
    let z4 = t1 + t3;
    let z5 = (z3 + z4) * FIX_1_175875602;
    t0 *= FIX_0_298631336;
    t1 *= FIX_2_053119869;
    t2 *= FIX_3_072711026;
    t3 *= FIX_1_501321110;
    let z1 = -z1 * FIX_0_899976223;
    let z2 = -z2 * FIX_2_562915447;
    let z3 = -z3 * FIX_1_961570560 + z5;
    let z4 = -z4 * FIX_0_390180644 + z5;
    t0 += z1 + z3;
    t1 += z2 + z4;
    t2 += z2 + z3;
    t3 += z1 + z4;
    [
        tmp10 + t3,
        tmp11 + t2,
        tmp12 + t1,
        tmp13 + t0,
        tmp13 - t0,
        tmp12 - t1,
        tmp11 - t2,
        tmp10 - t3,
    ]
}

/// Inverse DCT of one block of dequantised coefficients (natural order),
/// writing level-shifted, clamped samples to `out` with row stride `stride`.
/// `out` must hold at least `7 * stride + 8` bytes.
pub(crate) fn idct_block(coef: &[i32; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i64; 64];
    // Pass 1: columns.
    for c in 0..8 {
        let col = |r: usize| i64::from(coef[r * 8 + c]);
        if (1..8).all(|r| coef[r * 8 + c] == 0) {
            let dc = col(0) << PASS1_BITS;
            for r in 0..8 {
                ws[r * 8 + c] = dc;
            }
            continue;
        }
        let o = idct_1d([col(0), col(1), col(2), col(3), col(4), col(5), col(6), col(7)]);
        for (r, &x) in o.iter().enumerate() {
            ws[r * 8 + c] = descale(x, CONST_BITS - PASS1_BITS);
        }
    }
    // Pass 2: rows, then +128 and clamp.
    for r in 0..8 {
        let row = &ws[r * 8..r * 8 + 8];
        let Some(dst) = out.get_mut(r * stride..r * stride + 8) else {
            return;
        };
        if row[1..].iter().all(|&x| x == 0) {
            let v = (descale(row[0], PASS1_BITS + 3) + 128).clamp(0, 255) as u8;
            dst.fill(v);
            continue;
        }
        let o = idct_1d([row[0], row[1], row[2], row[3], row[4], row[5], row[6], row[7]]);
        for (d, &x) in dst.iter_mut().zip(o.iter()) {
            *d = (descale(x, CONST_BITS + PASS1_BITS + 3) + 128).clamp(0, 255) as u8;
        }
    }
}

/// Forward DCT of one block of samples already shifted to -128..=127
/// (natural order). The output is the T.81 DCT scaled by 8.
pub(crate) fn fdct_block(data: &mut [i32; 64]) {
    const C: u32 = CONST_BITS;
    const P: u32 = PASS1_BITS;
    let d = |x: i32, n: u32| (x + (1 << (n - 1))) >> n;
    let f = |k: i64| k as i32;
    // Pass 1: rows.
    for r in 0..8 {
        let p = &mut data[r * 8..r * 8 + 8];
        let tmp0 = p[0] + p[7];
        let tmp7 = p[0] - p[7];
        let tmp1 = p[1] + p[6];
        let tmp6 = p[1] - p[6];
        let tmp2 = p[2] + p[5];
        let tmp5 = p[2] - p[5];
        let tmp3 = p[3] + p[4];
        let tmp4 = p[3] - p[4];
        let tmp10 = tmp0 + tmp3;
        let tmp13 = tmp0 - tmp3;
        let tmp11 = tmp1 + tmp2;
        let tmp12 = tmp1 - tmp2;
        p[0] = (tmp10 + tmp11) << P;
        p[4] = (tmp10 - tmp11) << P;
        let z1 = (tmp12 + tmp13) * f(FIX_0_541196100);
        p[2] = d(z1 + tmp13 * f(FIX_0_765366865), C - P);
        p[6] = d(z1 - tmp12 * f(FIX_1_847759065), C - P);
        let z1 = tmp4 + tmp7;
        let z2 = tmp5 + tmp6;
        let z3 = tmp4 + tmp6;
        let z4 = tmp5 + tmp7;
        let z5 = (z3 + z4) * f(FIX_1_175875602);
        let tmp4 = tmp4 * f(FIX_0_298631336);
        let tmp5 = tmp5 * f(FIX_2_053119869);
        let tmp6 = tmp6 * f(FIX_3_072711026);
        let tmp7 = tmp7 * f(FIX_1_501321110);
        let z1 = -z1 * f(FIX_0_899976223);
        let z2 = -z2 * f(FIX_2_562915447);
        let z3 = -z3 * f(FIX_1_961570560) + z5;
        let z4 = -z4 * f(FIX_0_390180644) + z5;
        p[7] = d(tmp4 + z1 + z3, C - P);
        p[5] = d(tmp5 + z2 + z4, C - P);
        p[3] = d(tmp6 + z2 + z3, C - P);
        p[1] = d(tmp7 + z1 + z4, C - P);
    }
    // Pass 2: columns.
    for c in 0..8 {
        let g = |r: usize| data[r * 8 + c];
        let tmp0 = g(0) + g(7);
        let tmp7 = g(0) - g(7);
        let tmp1 = g(1) + g(6);
        let tmp6 = g(1) - g(6);
        let tmp2 = g(2) + g(5);
        let tmp5 = g(2) - g(5);
        let tmp3 = g(3) + g(4);
        let tmp4 = g(3) - g(4);
        let tmp10 = tmp0 + tmp3;
        let tmp13 = tmp0 - tmp3;
        let tmp11 = tmp1 + tmp2;
        let tmp12 = tmp1 - tmp2;
        let mut o = [0i32; 8];
        o[0] = d(tmp10 + tmp11, P);
        o[4] = d(tmp10 - tmp11, P);
        let z1 = (tmp12 + tmp13) * f(FIX_0_541196100);
        o[2] = d(z1 + tmp13 * f(FIX_0_765366865), C + P);
        o[6] = d(z1 - tmp12 * f(FIX_1_847759065), C + P);
        let z1 = tmp4 + tmp7;
        let z2 = tmp5 + tmp6;
        let z3 = tmp4 + tmp6;
        let z4 = tmp5 + tmp7;
        let z5 = (z3 + z4) * f(FIX_1_175875602);
        let tmp4 = tmp4 * f(FIX_0_298631336);
        let tmp5 = tmp5 * f(FIX_2_053119869);
        let tmp6 = tmp6 * f(FIX_3_072711026);
        let tmp7 = tmp7 * f(FIX_1_501321110);
        let z1 = -z1 * f(FIX_0_899976223);
        let z2 = -z2 * f(FIX_2_562915447);
        let z3 = -z3 * f(FIX_1_961570560) + z5;
        let z4 = -z4 * f(FIX_0_390180644) + z5;
        o[7] = d(tmp4 + z1 + z3, C + P);
        o[5] = d(tmp5 + z2 + z4, C + P);
        o[3] = d(tmp6 + z2 + z3, C + P);
        o[1] = d(tmp7 + z1 + z4, C + P);
        for (r, &x) in o.iter().enumerate() {
            data[r * 8 + c] = x;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    fn float_idct(coef: &[i32; 64]) -> [f64; 64] {
        let mut out = [0f64; 64];
        let c = |u: usize| {
            if u == 0 {
                std::f64::consts::FRAC_1_SQRT_2
            } else {
                1.0
            }
        };
        for y in 0..8 {
            for x in 0..8 {
                let mut s = 0.0;
                for v in 0..8 {
                    for u in 0..8 {
                        s += c(u)
                            * c(v)
                            * f64::from(coef[v * 8 + u])
                            * (((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI) / 16.0).cos()
                            * (((2 * y + 1) as f64 * v as f64 * std::f64::consts::PI) / 16.0).cos();
                    }
                }
                out[y * 8 + x] = s / 4.0 + 128.0;
            }
        }
        out
    }

    #[test]
    fn idct_matches_float_reference() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        let mut worst = 0.0f64;
        for _ in 0..2000 {
            // Random sparse blocks with a realistic falloff, like real data.
            let mut coef = [0i32; 64];
            for (i, c) in coef.iter_mut().enumerate() {
                if rng.next().is_multiple_of(3) {
                    let range = 512 / (1 + i as i64);
                    *c = (rng.next() % (2 * range as u64 + 1)) as i32 - range as i32;
                }
            }
            let mut out = [0u8; 64];
            idct_block(&coef, &mut out, 8);
            let f = float_idct(&coef);
            for (a, b) in out.iter().zip(f.iter()) {
                let b = b.round().clamp(0.0, 255.0);
                worst = worst.max((f64::from(*a) - b).abs());
            }
        }
        assert!(worst <= 1.0, "worst error {worst}");
    }

    #[test]
    fn fdct_then_idct_round_trips() {
        let mut rng = Rng(42);
        for _ in 0..500 {
            let mut px = [0i32; 64];
            for p in px.iter_mut() {
                *p = (rng.next() % 256) as i32;
            }
            let mut d = px.map(|p| p - 128);
            fdct_block(&mut d);
            // Undo the x8 scaling with rounding, as quantising by 1 would.
            let coef = d.map(|x| if x >= 0 { (x + 4) / 8 } else { -((-x + 4) / 8) });
            let mut out = [0u8; 64];
            idct_block(&coef, &mut out, 8);
            for (a, b) in out.iter().zip(px.iter()) {
                assert!((i32::from(*a) - b).abs() <= 1);
            }
        }
    }

    #[test]
    fn extreme_coefficients_do_not_overflow() {
        let coef = [i32::MAX; 64];
        let mut out = [0u8; 64];
        idct_block(&coef, &mut out, 8);
        let coef = [i32::MIN; 64];
        idct_block(&coef, &mut out, 8);
    }

    #[test]
    fn dc_only_block_is_flat() {
        let mut coef = [0i32; 64];
        coef[0] = 80; // +10 levels
        let mut out = [0u8; 64];
        idct_block(&coef, &mut out, 8);
        assert!(out.iter().all(|&v| v == 138));
    }
}
