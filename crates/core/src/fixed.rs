//! Fixed-point maths that gives the same bits on every machine.
//!
//! Scores that decide what a device keeps or whom it asks must rank the
//! same way on a phone, a server and in the simulator. The platform's
//! `exp` and `ln` are not bit-identical everywhere, so these are done in
//! integers: unsigned Q32.32, a `u64` whose value is `bits / 2^32`.

/// 1.0 in Q32.32.
pub const ONE: u64 = 1 << 32;
/// ln 2.
const LN_2: u64 = 2_977_044_472;
/// log2 e = 1 / ln 2.
const LOG2_E: u64 = 6_196_328_019;

fn mul(a: u64, b: u64) -> u64 {
    ((u128::from(a) * u128::from(b)) >> 32) as u64
}

/// `2^-x`. Within 2e-6 of the true value.
pub fn exp2_neg(x: u64) -> u64 {
    let whole = x >> 32;
    if whole >= 32 {
        return 0;
    }
    // 2^-f = e^-z with z = f ln 2 in [0, 0.6932): the series for e^-z up
    // to z^7, each bracket between 0 and 1.
    let z = mul(x & (ONE - 1), LN_2);
    let mut bracket = ONE;
    for k in (1..=7).rev() {
        bracket = ONE - mul(z, bracket) / k;
    }
    bracket >> whole
}

/// `e^-x`. Within 2e-6 of the true value.
pub fn exp_neg(x: u64) -> u64 {
    let halvings = (u128::from(x) * u128::from(LOG2_E)) >> 32;
    exp2_neg(u64::try_from(halvings).unwrap_or(u64::MAX))
}

/// `-ln(u)` for `u = numerator / 2^64`, a number in (0, 1). Within 3e-6 of
/// the true value. Zero gives the largest result there is, 64 ln 2.
pub fn neg_ln(numerator: u64) -> u64 {
    if numerator == 0 {
        return 64 * LN_2;
    }
    // u = m / 2^k with m in [1/2, 1), so -ln u = k ln 2 - ln m, and
    // -ln m = 2 atanh(y) with y = (1 - m) / (1 + m) in (0, 1/3].
    let shift = numerator.leading_zeros();
    let m = (numerator << shift) >> 32;
    let y = ((ONE - m) << 32) / (ONE + m);
    let square = mul(y, y);
    let mut bracket = ONE / 9;
    for k in [7, 5, 3, 1] {
        bracket = ONE / k + mul(square, bracket);
    }
    u64::from(shift) * LN_2 + 2 * mul(y, bracket)
}

/// The integer square root: the largest `r` with `r * r <= n`.
pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    // Newton's method from above.
    let mut r = 1u64 << (64 - n.leading_zeros()).div_ceil(2);
    loop {
        let next = (r + n / r) / 2;
        if next >= r {
            return r;
        }
        r = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(x: u64) -> f64 {
        x as f64 / ONE as f64
    }

    /// A fixed sequence of test inputs.
    fn inputs() -> impl Iterator<Item = u64> {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        (0..20_000).map(move |_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        })
    }

    #[test]
    fn close_to_the_real_functions() {
        for input in inputs() {
            // x in [0, 40).
            let x = input % (40 * ONE);
            assert!((real(exp2_neg(x)) - (-real(x)).exp2()).abs() < 2e-6);
            assert!((real(exp_neg(x)) - (-real(x)).exp()).abs() < 2e-6);
            if input != 0 {
                let u = input as f64 / 2f64.powi(64);
                assert!((real(neg_ln(input)) + u.ln()).abs() < 3e-6, "{input}");
            }
        }
        // Small numerators too.
        for numerator in [1u64, 2, 3, 1000, 1 << 32, u64::MAX] {
            let u = numerator as f64 / 2f64.powi(64);
            assert!((real(neg_ln(numerator)) + u.ln()).abs() < 3e-6);
        }
    }

    #[test]
    fn the_same_bits_everywhere() {
        // If a platform ever computes these differently, this fails.
        assert_eq!(exp2_neg(0), ONE);
        assert_eq!(exp2_neg(ONE), ONE / 2);
        assert_eq!(exp2_neg(32 * ONE), 0);
        let golden: Vec<u64> = [ONE / 2, ONE / 3, 5 * ONE + 12_345, 31 * ONE + ONE / 7]
            .into_iter()
            .flat_map(|x| [exp2_neg(x), exp_neg(x)])
            .chain([1u64 << 63, 0xD999_9999_9999_9999, 12_345, u64::MAX].map(neg_ln))
            .collect();
        assert_eq!(golden, GOLDEN);
    }

    const GOLDEN: [u64; 12] = [
        3_037_000_479,
        2_605_028_954,
        3_408_917_802,
        3_077_478_531,
        134_217_460,
        28_939_178,
        1,
        0,
        2_977_039_602,
        698_013_484,
        150_067_931_812,
        0,
    ];

    #[test]
    fn square_roots() {
        for n in (0..2000).chain([1 << 40, (1 << 40) - 1, u64::MAX, u64::MAX - 1]) {
            let r = isqrt(n);
            assert!(r.checked_mul(r).is_some_and(|square| square <= n));
            assert!((r + 1).checked_mul(r + 1).is_none_or(|square| square > n));
        }
    }
}
