//! Distribution functions and quantiles of the normal, Student t,
//! chi-square and F distributions, and the incomplete beta and gamma
//! functions they rest on.
//!
//! `*_upper` is the probability above the argument, computed directly so
//! that small p-values keep their digits. Parameters must be positive and
//! finite and arguments not NaN, otherwise the result is NaN; the rest of
//! the crate calls these only with checked values. The error is below 1e-11
//! for parameters up to some thousands and grows to some 1e-8 for
//! parameters near 10^7, where `x^a` itself loses digits.

use crate::numeric::falling_root;

/// Logarithm of the gamma function for `x > 0` (Lanczos).
pub fn ln_gamma(x: f64) -> f64 {
    // The coefficients for g = 607/128, n = 15 (P. Godfrey).
    const C: [f64; 14] = [
        57.156_235_665_862_92,
        -59.597_960_355_475_49,
        14.136_097_974_741_746,
        -0.491_913_816_097_620_2,
        0.339_946_499_848_118_9e-4,
        0.465_236_289_270_485_8e-4,
        -0.983_744_753_048_795_6e-4,
        0.158_088_703_224_912_5e-3,
        -0.210_264_441_724_104_9e-3,
        0.217_439_618_115_212_6e-3,
        -0.164_318_106_536_763_9e-3,
        0.844_182_239_838_527_4e-4,
        -0.261_908_384_015_814_1e-4,
        0.368_991_826_595_316_2e-5,
    ];
    if x.is_nan() || x <= 0.0 {
        return f64::NAN;
    }
    let t = x + 607.0 / 128.0 + 0.5;
    let mut sum = 0.999_999_999_999_997_1;
    for (i, c) in C.iter().enumerate() {
        sum += c / (x + 1.0 + i as f64);
    }
    (x + 0.5) * t.ln() - t + (2.506_628_274_631_000_5 * sum / x).ln()
}

/// The regularised incomplete beta function `I_x(a, b)`.
pub fn incomplete_beta(a: f64, b: f64, x: f64) -> f64 {
    if x.is_nan() || !(a > 0.0 && b > 0.0) {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (-x).ln_1p()).exp();
    // The continued fraction converges fast only below the mean.
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_fraction(a, b, x) / a
    } else {
        1.0 - front * beta_fraction(b, a, 1.0 - x) / b
    }
}

const TINY: f64 = 1e-300;

fn nonzero(v: f64) -> f64 {
    if v.abs() < TINY { TINY } else { v }
}

/// The continued fraction of the incomplete beta function, by Lentz.
fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    let mut c = 1.0;
    let mut d = 1.0 / nonzero(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..100_000 {
        let m = f64::from(m);
        let even = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
        d = 1.0 / nonzero(1.0 + even * d);
        c = nonzero(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
        d = 1.0 / nonzero(1.0 + odd * d);
        c = nonzero(1.0 + odd / c);
        let step = d * c;
        h *= step;
        if (step - 1.0).abs() < 3.0 * f64::EPSILON {
            break;
        }
    }
    h
}

/// The `x` with `I_x(a, b) = p`.
pub fn inverse_incomplete_beta(a: f64, b: f64, p: f64) -> f64 {
    if p.is_nan() || !(a > 0.0 && b > 0.0) {
        return f64::NAN;
    }
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return 1.0;
    }
    falling_root(0.0, 1.0, |x| p - incomplete_beta(a, b, x))
}

/// The regularised incomplete gamma functions `(P(a, x), Q(a, x))`.
pub fn incomplete_gamma(a: f64, x: f64) -> (f64, f64) {
    if x.is_nan() || a.is_nan() || a <= 0.0 {
        return (f64::NAN, f64::NAN);
    }
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    if x.is_infinite() {
        return (1.0, 0.0);
    }
    let front = (a * x.ln() - x - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut term, mut sum) = (1.0 / a, 1.0 / a);
        for n in 1..100_000 {
            term *= x / (a + f64::from(n));
            sum += term;
            if term < sum * f64::EPSILON {
                break;
            }
        }
        let p = front * sum;
        (p, 1.0 - p)
    } else {
        // Lentz again, for the upper function.
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / TINY;
        let mut d = 1.0 / nonzero(b);
        let mut h = d;
        for n in 1..100_000 {
            let n = f64::from(n);
            let an = -n * (n - a);
            b += 2.0;
            d = 1.0 / nonzero(an * d + b);
            c = nonzero(b + an / c);
            let step = d * c;
            h *= step;
            if (step - 1.0).abs() < 3.0 * f64::EPSILON {
                break;
            }
        }
        let q = front * h;
        (1.0 - q, q)
    }
}

/// `P(Z > z)` of the standard normal distribution.
pub fn normal_upper(z: f64) -> f64 {
    let (p, q) = incomplete_gamma(0.5, 0.5 * z * z);
    if z > 0.0 { 0.5 * q } else { 0.5 + 0.5 * p }
}

/// `P(Z <= z)` of the standard normal distribution.
pub fn normal_cdf(z: f64) -> f64 {
    normal_upper(-z)
}

/// The `z` with `P(Z <= z) = p`.
pub fn normal_quantile(p: f64) -> f64 {
    symmetric_quantile(p, normal_upper)
}

/// `P(T > t)` of Student's t distribution.
pub fn t_upper(t: f64, degrees: f64) -> f64 {
    let square = t * t;
    if square.is_infinite() {
        return if t > 0.0 { 0.0 } else { 1.0 };
    }
    let tail = 0.5 * incomplete_beta(0.5 * degrees, 0.5, degrees / (degrees + square));
    if t > 0.0 { tail } else { 1.0 - tail }
}

/// `P(T <= t)` of Student's t distribution.
pub fn t_cdf(t: f64, degrees: f64) -> f64 {
    t_upper(-t, degrees)
}

/// `P(|T| > |t|)`: the p-value of a two-sided t test.
pub fn t_two_sided(t: f64, degrees: f64) -> f64 {
    2.0 * t_upper(t.abs(), degrees).min(0.5)
}

/// The `t` with `P(T <= t) = p`.
pub fn t_quantile(p: f64, degrees: f64) -> f64 {
    symmetric_quantile(p, |t| t_upper(t, degrees))
}

/// `P(X > x)` of the chi-square distribution.
pub fn chi_square_upper(x: f64, degrees: f64) -> f64 {
    incomplete_gamma(0.5 * degrees, 0.5 * x).1
}

/// `P(X <= x)` of the chi-square distribution.
pub fn chi_square_cdf(x: f64, degrees: f64) -> f64 {
    incomplete_gamma(0.5 * degrees, 0.5 * x).0
}

/// The `x` with `P(X <= x) = p` of the chi-square distribution.
pub fn chi_square_quantile(p: f64, degrees: f64) -> f64 {
    positive_quantile(p, |x| incomplete_gamma(0.5 * degrees, 0.5 * x))
}

/// `P(X > f)` of the F distribution: the p-value of an F test.
pub fn f_upper(f: f64, numerator: f64, denominator: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    if f.is_infinite() {
        return 0.0;
    }
    let x = denominator / (denominator + numerator * f);
    incomplete_beta(0.5 * denominator, 0.5 * numerator, x)
}

/// `P(X <= f)` of the F distribution.
pub fn f_cdf(f: f64, numerator: f64, denominator: f64) -> f64 {
    if f <= 0.0 {
        return 0.0;
    }
    if f.is_infinite() {
        return 1.0;
    }
    let x = numerator * f / (denominator + numerator * f);
    incomplete_beta(0.5 * numerator, 0.5 * denominator, x)
}

/// The `f` with `P(X <= f) = p` of the F distribution.
pub fn f_quantile(p: f64, numerator: f64, denominator: f64) -> f64 {
    let both = |f| {
        (
            f_cdf(f, numerator, denominator),
            f_upper(f, numerator, denominator),
        )
    };
    positive_quantile(p, both)
}

/// A quantile of a distribution symmetric around zero, from its upper tail.
fn symmetric_quantile(p: f64, upper: impl Fn(f64) -> f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    let tail = p.min(1.0 - p);
    if tail == 0.5 {
        return 0.0;
    }
    if tail == 0.0 {
        return f64::INFINITY.copysign(p - 0.5);
    }
    falling_root(0.0, beyond(|x| upper(x) > tail), |x| upper(x) - tail).copysign(p - 0.5)
}

/// A quantile of a distribution on the positive numbers, from its
/// probabilities below and above; the smaller of the two decides.
fn positive_quantile(p: f64, probabilities: impl Fn(f64) -> (f64, f64)) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return 0.0;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    let missing = |x: f64| {
        let (below, above) = probabilities(x);
        if p < 0.5 {
            p - below
        } else {
            above - (1.0 - p)
        }
    };
    falling_root(0.0, beyond(|x| missing(x) > 0.0), missing)
}

/// The first power of two at which `still_below` no longer holds.
fn beyond(still_below: impl Fn(f64) -> bool) -> f64 {
    let mut high = 1.0;
    while high < 1e300 && still_below(high) {
        high *= 2.0;
    }
    high
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not {expected} within {tolerance}"
        );
    }

    #[test]
    fn gamma_of_whole_and_half_numbers() {
        // Γ(n) = (n-1)!, Γ(1/2) = √π, Γ(11/2) = 945√π/32.
        let root_pi = std::f64::consts::PI.sqrt();
        close(ln_gamma(1.0), 0.0, 1e-14);
        close(ln_gamma(11.0), 3_628_800_f64.ln(), 1e-13);
        close(ln_gamma(0.5), root_pi.ln(), 1e-14);
        close(ln_gamma(5.5), (945.0 * root_pi / 32.0).ln(), 1e-13);
    }

    #[test]
    fn beta_has_its_closed_forms() {
        // I_x(1, 1) = x, I_x(a, 1) = x^a, I_x(1, b) = 1 - (1-x)^b,
        // I_x(2, 2) = 3x² - 2x³, I_x(1/2, 1/2) = (2/π) asin √x.
        for i in 1..100 {
            let x = f64::from(i) / 100.0;
            let arcsine = 2.0 / std::f64::consts::PI * x.sqrt().asin();
            for (a, b, expected) in [
                (1.0, 1.0, x),
                (7.5, 1.0, x.powf(7.5)),
                (1.0, 30.0, 1.0 - (1.0 - x).powi(30)),
                (2.0, 2.0, x * x * (3.0 - 2.0 * x)),
                (0.5, 0.5, arcsine),
            ] {
                close(incomplete_beta(a, b, x), expected, 1e-13);
            }
        }
    }

    #[test]
    fn beta_inverse_returns_to_the_probability() {
        let parameters = [(0.5, 0.5), (1.0, 20.0), (15.0, 134.0), (3e4, 2e5)];
        for (a, b) in parameters {
            for p in [1e-12, 1e-4, 0.025, 0.3, 0.5, 0.975, 0.9999] {
                let x = inverse_incomplete_beta(a, b, p);
                close(incomplete_beta(a, b, x), p, 1e-11);
            }
        }
    }

    #[test]
    fn values_agree_with_numerical_integration() {
        // Printed by tests/reference/distributions.mjs, which integrates
        // the densities.
        let cases = [
            (normal_cdf(0.5_f64), 0.691462461274013),
            (normal_cdf(1_f64), 0.841344746068543),
            (normal_cdf(1.959964_f64), 0.975000000903558),
            (normal_cdf(3_f64), 0.998650101968370),
            (t_cdf(0.7_f64, 1.0), 0.694400112214215),
            (t_cdf(2_f64, 3.0), 0.930337015720578),
            (t_cdf(2.5_f64, 9.0), 0.983069086158506),
            (t_cdf(1.2_f64, 33.0), 0.880658155070966),
            (t_cdf(4_f64, 120.0), 0.999945028078688),
            (chi_square_cdf(0.5_f64, 1.0), 0.520499877813046),
            (chi_square_cdf(3_f64, 2.0), 0.776869839851570),
            (chi_square_cdf(11.07_f64, 5.0), 0.949990381377594),
            (chi_square_cdf(24.57_f64, 6.0), 0.999589947767274),
            (chi_square_cdf(90_f64, 100.0), 0.246802034400170),
            (f_cdf(0.3_f64, 1.0, 4.0), 0.386988886733819),
            (f_cdf(5.19_f64, 4.0, 5.0), 0.949960623272057),
            (f_cdf(2.45_f64, 5.0, 40.0), 0.950040847198640),
            (f_cdf(1.18046237_f64, 4.0, 20.0), 0.650552504800602),
            (f_cdf(0.434_f64, 18.0, 60.0), 0.0259791971109922),
            (f_cdf(1.1_f64, 90.0, 70.0), 0.659554718845763),
            (incomplete_beta(0.1_f64, 0.2_f64, 0.4), 0.647828860437486),
            (incomplete_beta(15_f64, 134_f64, 0.1), 0.518119354191908),
            (incomplete_beta(300_f64, 200_f64, 0.62), 0.819069988157797),
        ];
        for (actual, expected) in cases {
            close(actual, expected, 1e-11);
        }
    }

    #[test]
    fn large_parameters_lose_few_digits() {
        // By symmetry I_{1/2}(a, a) = 1/2.
        for (a, tolerance) in [(1e3, 1e-12), (1e5, 1e-9), (1e7, 1e-7)] {
            close(incomplete_beta(a, a, 0.5), 0.5, tolerance);
        }
    }

    #[test]
    fn critical_values_of_the_nist_tables() {
        // NIST/SEMATECH e-Handbook, 1.3.6.7.2 (t): rows 1, 10 and 60.
        for (degrees, p, expected) in [
            (1.0, 0.95, 6.314),
            (1.0, 0.975, 12.706),
            (10.0, 0.95, 1.812),
            (10.0, 0.975, 2.228),
            (10.0, 0.999, 4.143),
            (60.0, 0.975, 2.000),
        ] {
            // The table rounds some entries to the even digit.
            close(t_quantile(p, degrees), expected, 1.0e-3);
            close(t_quantile(1.0 - p, degrees), -expected, 1.0e-3);
        }
        // Critical values quoted in 3.2.3.3 of the same handbook.
        close(f_quantile(0.95, 4.0, 5.0), 5.19, 0.005);
        close(f_quantile(0.95, 5.0, 40.0), 2.45, 0.005);
        // Chi-square with two degrees of freedom is exponential.
        close(chi_square_quantile(0.95, 2.0), -2.0 * 0.05_f64.ln(), 1e-12);
        // With one degree of freedom P(|T| > t) = 1 - (2/π) atan t.
        let atan = 2.0 / std::f64::consts::PI * 3.0_f64.atan();
        close(t_two_sided(-3.0, 1.0), 1.0 - atan, 1e-14);
    }

    #[test]
    fn quantiles_invert_their_functions() {
        for p in [1e-9, 0.01, 0.2, 0.5, 0.7, 0.99, 0.999_999] {
            close(normal_cdf(normal_quantile(p)), p, 1e-13);
            close(t_cdf(t_quantile(p, 3.0), 3.0), p, 1e-13);
            close(chi_square_cdf(chi_square_quantile(p, 7.0), 7.0), p, 1e-13);
            close(f_cdf(f_quantile(p, 3.0, 9.0), 3.0, 9.0), p, 1e-13);
        }
    }

    #[test]
    fn extremes_and_wrong_parameters() {
        assert_eq!(normal_upper(0.0), 0.5);
        assert_eq!(normal_quantile(0.5), 0.0);
        assert_eq!(normal_quantile(1.0), f64::INFINITY);
        assert!(normal_quantile(1.5).is_nan());
        assert!(normal_quantile(f64::NAN).is_nan());
        assert_eq!(f_upper(0.0, 2.0, 3.0), 1.0);
        assert_eq!(f_upper(f64::INFINITY, 2.0, 3.0), 0.0);
        assert_eq!(t_upper(f64::INFINITY, 2.0), 0.0);
        assert!(incomplete_beta(0.0, 1.0, 0.5).is_nan());
        assert!(incomplete_gamma(-1.0, 1.0).0.is_nan());
    }
}
