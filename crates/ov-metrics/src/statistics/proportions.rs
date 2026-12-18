//! Intervals for a proportion that was counted.

use serde::{Deserialize, Serialize};

use super::distributions::{inverse_incomplete_beta, normal_quantile};
use crate::numeric::confidence as check_confidence;
use crate::{MetricsError, Ratio, reason};

/// How an interval for a proportion was computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ProportionMethod {
    /// The score interval, without continuity correction. Its coverage is
    /// the confidence level on average, not at the least.
    Wilson,
    /// The exact interval. Covers at least at the confidence level.
    ClopperPearson,
}

/// A proportion with a two-sided interval. For independent trials only:
/// items cut from one image or one part are not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ProportionInterval {
    pub method: ProportionMethod,
    pub confidence: f64,
    /// Successes out of trials.
    pub proportion: Ratio,
    /// The limits. Without trials nothing is known: 0 and 1, while the
    /// proportion itself is undefined.
    pub lower: f64,
    pub upper: f64,
}

fn check(successes: u64, trials: u64, confidence: f64) -> Result<(), MetricsError> {
    check_confidence(confidence)?;
    if successes > trials {
        return Err(MetricsError::argument(
            "there cannot be more successes than trials",
        ));
    }
    Ok(())
}

/// The Wilson score interval
/// `(p + z²/2n ± z·√(p(1-p)/n + z²/4n²)) / (1 + z²/n)`.
pub fn wilson(
    successes: u64,
    trials: u64,
    confidence: f64,
) -> Result<ProportionInterval, MetricsError> {
    check(successes, trials, confidence)?;
    let (mut lower, mut upper) = (0.0, 1.0);
    if trials > 0 {
        let n = trials as f64;
        let p = successes as f64 / n;
        let z = normal_quantile(0.5 + 0.5 * confidence);
        let z2n = z * z / n;
        let centre = p + 0.5 * z2n;
        let half = z * (p * (1.0 - p) / n + 0.25 * z2n / n).sqrt();
        // At the ends the formula gives 0 and 1 but for rounding.
        if successes > 0 {
            lower = ((centre - half) / (1.0 + z2n)).max(0.0);
        }
        if successes < trials {
            upper = ((centre + half) / (1.0 + z2n)).min(1.0);
        }
    }
    Ok(ProportionInterval {
        method: ProportionMethod::Wilson,
        confidence,
        proportion: Ratio::new(successes, trials, reason::NO_ITEMS),
        lower,
        upper,
    })
}

/// The Clopper-Pearson interval: the proportions `p` for which neither
/// `P(X >= successes)` nor `P(X <= successes)` falls below `(1 - c)/2`.
pub fn clopper_pearson(
    successes: u64,
    trials: u64,
    confidence: f64,
) -> Result<ProportionInterval, MetricsError> {
    check(successes, trials, confidence)?;
    let tail = 0.5 * (1.0 - confidence);
    let (k, n) = (successes as f64, trials as f64);
    let lower = if successes == 0 {
        0.0
    } else {
        inverse_incomplete_beta(k, n - k + 1.0, tail)
    };
    let upper = if successes == trials {
        1.0
    } else {
        // One minus the lower limit for the failures.
        1.0 - inverse_incomplete_beta(n - k, k + 1.0, tail)
    };
    Ok(ProportionInterval {
        method: ProportionMethod::ClopperPearson,
        confidence,
        proportion: Ratio::new(successes, trials, reason::NO_ITEMS),
        lower,
        upper,
    })
}

/// The exact one-sided upper limit for a proportion of which no event was
/// seen in `trials`: `1 - (1 - c)^(1/trials)`, and 1 without trials.
pub fn zero_event_upper_bound(trials: u64, confidence: f64) -> Result<f64, MetricsError> {
    check_confidence(confidence)?;
    if trials == 0 {
        return Ok(1.0);
    }
    Ok(-((-confidence).ln_1p() / trials as f64).exp_m1())
}

/// Below which counts a proportion gets a warning. The defaults are rules
/// of thumb, not limits of any method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SampleLimits {
    pub trials: u64,
    /// Least number of events, and of items without the event.
    pub events: u64,
}

impl Default for SampleLimits {
    fn default() -> Self {
        Self {
            trials: 30,
            events: 5,
        }
    }
}

/// A caution to show beside a number; it changes no result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SampleWarning {
    /// `small-sample` or `few-events`.
    pub code: String,
    pub message: String,
}

/// What to say about a proportion that rests on few items or few events.
pub fn small_sample_warnings(
    events: u64,
    trials: u64,
    limits: &SampleLimits,
) -> Vec<SampleWarning> {
    let mut warnings = Vec::new();
    if trials < limits.trials {
        warnings.push(SampleWarning {
            code: "small-sample".to_owned(),
            message: format!(
                "Only {trials} items, fewer than {}: one item more or less changes the value a lot.",
                limits.trials
            ),
        });
    }
    let rarer = events.min(trials.saturating_sub(events));
    if rarer < limits.events {
        warnings.push(SampleWarning {
            code: "few-events".to_owned(),
            message: format!(
                "The rarer outcome occurred {rarer} times, fewer than {}: read the interval, not the proportion alone.",
                limits.events
            ),
        });
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_interval(i: &ProportionInterval, limits: [f64; 2], tolerance: f64) {
        for (actual, expected) in [i.lower, i.upper].into_iter().zip(limits) {
            assert!(
                (actual - expected).abs() <= tolerance,
                "{actual} is not {expected}"
            );
        }
    }

    #[test]
    fn intervals_of_newcombe() {
        // R. G. Newcombe, Two-sided confidence intervals for the single
        // proportion, Statistics in Medicine 17 (1998), Table I, methods 3
        // (Wilson) and 5 (exact); the next but one test has them with more
        // digits from the script.
        for (k, n, score, exact) in [
            (81, 263, [0.2553, 0.3662], [0.2527, 0.3676]),
            (15, 148, [0.0624, 0.1605], [0.0578, 0.1617]),
            (0, 20, [0.0, 0.1611], [0.0, 0.1684]),
            (1, 29, [0.0061, 0.1718], [0.0009, 0.1776]),
        ] {
            assert_interval(&wilson(k, n, 0.95).unwrap(), score, 5e-5);
            assert_interval(&clopper_pearson(k, n, 0.95).unwrap(), exact, 5e-5);
        }
    }

    #[test]
    fn interval_of_the_r_manual() {
        // `binom.test(682, 925)` in the examples of R's own manual page.
        let i = clopper_pearson(682, 925, 0.95).unwrap();
        assert_interval(&i, [0.707_668, 0.765_407], 5e-7);
        assert_eq!(i.proportion.numerator, 682);
    }

    #[test]
    fn limits_agree_with_summed_binomials() {
        // Printed by tests/reference/proportions.mjs: bisection on sums of
        // binomial probabilities, and on the score test for Wilson.
        for (k, n, level, score, exact) in [
            (
                81,
                263,
                0.95,
                [0.2552885198783, 0.3662095769828],
                [0.2527367455853, 0.3676219226014],
            ),
            (
                15,
                148,
                0.95,
                [0.06238639953074, 0.1604872417233],
                [0.05784401008345, 0.1616504903495],
            ),
            (
                0,
                20,
                0.95,
                [0.000000000000, 0.1611251580528],
                [0.000000000000, 0.1684334709831],
            ),
            (
                1,
                29,
                0.95,
                [0.006113214292763, 0.1717552187932],
                [0.0008726468835799, 0.1776442954887],
            ),
            (
                1,
                29,
                0.99,
                [0.004061494196884, 0.2382542531364],
                [0.0001728313327215, 0.2296003065750],
            ),
            (
                3,
                10,
                0.9,
                [0.1268765839032, 0.5583002041302],
                [0.08726443391415, 0.6066242161054],
            ),
            (
                499,
                500,
                0.95,
                [0.9887592932949, 0.9996468636054],
                [0.9889075231010, 0.9999493656660],
            ),
            (
                0,
                20,
                0.99,
                [0.000000000000, 0.2491054010988],
                [0.000000000000, 0.2327295009891],
            ),
        ] {
            assert_interval(&wilson(k, n, level).unwrap(), score, 1e-10);
            assert_interval(&clopper_pearson(k, n, level).unwrap(), exact, 1e-10);
        }
    }

    #[test]
    fn without_events() {
        // The limit p solves (1 - p)^20 = 0.05; for one trial it is 0.95.
        let bound = zero_event_upper_bound(20, 0.95).unwrap();
        assert!(((1.0 - bound).powi(20) - 0.05).abs() < 1e-14);
        assert!((zero_event_upper_bound(1, 0.95).unwrap() - 0.95).abs() < 1e-15);
        // It is the two-sided exact limit at the level 2c - 1.
        let exact = clopper_pearson(0, 20, 0.90).unwrap();
        assert!((exact.upper - bound).abs() < 1e-13);
        assert_eq!(zero_event_upper_bound(0, 0.95).unwrap(), 1.0);
    }

    #[test]
    fn ends_and_refusals() {
        for f in [wilson, clopper_pearson] {
            let none = f(0, 0, 0.95).unwrap();
            assert_eq!((none.lower, none.upper), (0.0, 1.0));
            assert_eq!(none.proportion.value(), None);
            assert_eq!(f(7, 7, 0.95).unwrap().upper, 1.0);
            assert_eq!(f(0, 7, 0.95).unwrap().lower, 0.0);
            assert!(f(8, 7, 0.95).is_err());
            assert!(f(1, 7, 0.0).is_err());
        }
    }

    #[test]
    fn warnings_of_small_samples() {
        let codes = |k, n| -> Vec<String> {
            small_sample_warnings(k, n, &SampleLimits::default())
                .into_iter()
                .map(|w| w.code)
                .collect()
        };
        assert_eq!(codes(2, 12), ["small-sample", "few-events"]);
        assert_eq!(codes(998, 1000), ["few-events"]);
        assert!(codes(50, 100).is_empty());
    }
}
