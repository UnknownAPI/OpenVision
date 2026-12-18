//! Comparing two results or several groups: tests and effect sizes.

use serde::{Deserialize, Serialize};

use super::distributions::{f_upper, incomplete_beta};
use crate::numeric::{finite, mean, squares, without_noise};
use crate::{Metric, MetricsError, reason};

/// McNemar's test of two yes/no results for the same items, for example
/// two models judging the same parts. Only the items on which they differ
/// count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct McNemarTest {
    /// Items only the first result has right, and only the second.
    pub only_first: u64,
    pub only_second: u64,
    /// Exact two-sided p-value: `min(1, 2·P(X <= min))` with X binomial,
    /// `only_first + only_second` trials, probability 1/2. Undefined when
    /// the results agree on every item.
    pub p_value: Metric,
    /// The mid-p variant, `p_value - P(X = min)`: less conservative, but
    /// not a bound on the error rate.
    pub mid_p_value: Metric,
}

/// McNemar's exact test from the two counts of disagreement.
pub fn mcnemar_exact(only_first: u64, only_second: u64) -> McNemarTest {
    let trials = only_first as f64 + only_second as f64;
    let least = only_first.min(only_second) as f64;
    // P(X <= k) = I_{1/2}(n - k, k + 1).
    let below = |k: f64| {
        if k < 0.0 {
            0.0
        } else {
            incomplete_beta(trials - k, k + 1.0, 0.5)
        }
    };
    let (p_value, mid_p_value) = if trials == 0.0 {
        let none = Metric::undefined(reason::NO_ITEMS);
        (none.clone(), none)
    } else if only_first == only_second {
        // Twice a tail would count the middle twice.
        (Metric::Value(1.0), Metric::Value(1.0))
    } else {
        let (p, before) = (below(least), below(least - 1.0));
        (
            Metric::Value((2.0 * p).min(1.0)),
            Metric::Value((p + before).min(1.0)),
        )
    };
    McNemarTest {
        only_first,
        only_second,
        p_value,
        mid_p_value,
    }
}

/// Cohen's d: `(mean(first) - mean(second)) / s`, with the pooled standard
/// deviation `s = √((SS₁ + SS₂)/(n₁ + n₂ - 2))`. No small-sample
/// correction. Needs two values in each group.
pub fn cohens_d(first: &[f64], second: &[f64]) -> Result<Metric, MetricsError> {
    finite("the first group", first.iter().copied())?;
    finite("the second group", second.iter().copied())?;
    if first.len() < 2 || second.len() < 2 {
        return Ok(Metric::undefined(reason::TOO_FEW_VALUES));
    }
    let degrees = (first.len() + second.len() - 2) as f64;
    let pooled = ((squares(first) + squares(second)) / degrees).sqrt();
    Ok(Metric::divide(
        mean(first) - mean(second),
        pooled,
        reason::ZERO_VARIANCE,
    ))
}

/// Cliff's delta: the share of pairs (one value of each group) in which the
/// first is larger, less the share in which it is smaller; -1 to 1.
pub fn cliffs_delta(first: &[f64], second: &[f64]) -> Result<Metric, MetricsError> {
    finite("the first group", first.iter().copied())?;
    finite("the second group", second.iter().copied())?;
    let mut sorted = second.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let mut sum = 0.0;
    for v in first {
        let smaller = sorted.partition_point(|s| s < v);
        let larger = sorted.len() - sorted.partition_point(|s| s <= v);
        sum += smaller as f64 - larger as f64;
    }
    let pairs = first.len() as f64 * second.len() as f64;
    Ok(Metric::divide(sum, pairs, reason::NO_ITEMS))
}

/// One-way analysis of variance: do the means of the groups differ by more
/// than the spread within them explains? Groups may differ in size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OneWayAnova {
    /// Groups with at least one value; empty ones are left out.
    pub groups: u64,
    pub count: u64,
    /// `Σ nᵢ(ȳᵢ - ȳ)²` with `groups - 1` degrees of freedom.
    pub between_sum_of_squares: f64,
    pub between_degrees_of_freedom: u64,
    /// `ΣΣ (yᵢⱼ - ȳᵢ)²` with `count - groups` degrees of freedom.
    pub within_sum_of_squares: f64,
    pub within_degrees_of_freedom: u64,
    /// Quotient of the mean squares, and the probability above it.
    pub f: Metric,
    pub p_value: Metric,
    /// `between / (between + within)`: the share of the variance the
    /// groups explain (the squared correlation ratio).
    pub eta_squared: Metric,
}

/// The analysis of variance of the groups.
pub fn one_way_anova<G: AsRef<[f64]>>(groups: &[G]) -> Result<OneWayAnova, MetricsError> {
    let groups: Vec<&[f64]> = groups
        .iter()
        .map(AsRef::as_ref)
        .filter(|g| !g.is_empty())
        .collect();
    let all: Vec<f64> = groups.iter().flat_map(|g| g.iter().copied()).collect();
    finite("the groups", all.iter().copied())?;
    let within: f64 = groups.iter().map(|g| squares(g)).sum();
    let mut between = 0.0;
    if !all.is_empty() {
        let centre = mean(&all);
        let share = |g: &&[f64]| g.len() as f64 * (mean(g) - centre).powi(2);
        between = without_noise(groups.iter().map(share).sum(), &all);
    }
    let between_degrees = groups.len().saturating_sub(1);
    let within_degrees = all.len() - groups.len();
    let f = if between_degrees == 0 || within_degrees == 0 {
        Metric::undefined(reason::TOO_FEW_VALUES)
    } else {
        Metric::divide(
            between / between_degrees as f64,
            within / within_degrees as f64,
            reason::ZERO_VARIANCE,
        )
    };
    let eta_squared = if all.is_empty() {
        Metric::undefined(reason::NO_ITEMS)
    } else {
        Metric::divide(between, between + within, reason::ZERO_VARIANCE)
    };
    Ok(OneWayAnova {
        groups: groups.len() as u64,
        count: all.len() as u64,
        between_sum_of_squares: between,
        between_degrees_of_freedom: between_degrees as u64,
        within_sum_of_squares: within,
        within_degrees_of_freedom: within_degrees as u64,
        p_value: f.map(|f| f_upper(f, between_degrees as f64, within_degrees as f64)),
        f,
        eta_squared,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(metric: &Metric, expected: f64, tolerance: f64) {
        let actual = metric.value().unwrap();
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn mcnemar_by_hand_and_as_published() {
        // 1 and 8: P(X <= 1) = (1 + 9)/2^9, twice that = 20/512; the
        // middle term P(X = 1) = 9/512 comes off for mid-p: 11/512.
        let t = mcnemar_exact(8, 1);
        close(&t.p_value, 20.0 / 512.0, 1e-14);
        close(&t.mid_p_value, 11.0 / 512.0, 1e-14);
        // The second example of the Wikipedia article "McNemar's test",
        // 6 and 16 of 161 patients: mid-p 0.035. It prints 0.053 for the
        // exact test, but the sum of C(22, 0..=6) is 110056 and twice
        // that over 2^22 is 0.05248; without C(22, 6) it is 35443.
        let t = mcnemar_exact(6, 16);
        close(&t.p_value, 2.0 * 110_056.0 / 4_194_304.0, 1e-14);
        close(&t.mid_p_value, (110_056.0 + 35_443.0) / 4_194_304.0, 1e-14);
        close(&t.mid_p_value, 0.035, 5e-4);
        assert_eq!(mcnemar_exact(5, 5).p_value, Metric::Value(1.0));
        assert_eq!(mcnemar_exact(5, 5).mid_p_value, Metric::Value(1.0));
        assert_eq!(mcnemar_exact(0, 0).p_value.reason(), Some(reason::NO_ITEMS));
        // Nothing on one side: 2·(1/2)^10.
        close(&mcnemar_exact(0, 10).p_value, 2.0 / 1024.0, 1e-15);
    }

    #[test]
    fn effect_sizes_by_hand() {
        // Means 4 and 2; squares 8 and 2 with 2 + 2 degrees: s² = 10/4.
        let d = cohens_d(&[2.0, 4.0, 6.0], &[1.0, 2.0, 3.0]).unwrap();
        close(&d, 2.0 / 2.5_f64.sqrt(), 1e-14);
        // 2 against 1, 2, 3 gives +1 0 -1; 4 and 6 give +3 each: 6 of 9.
        let delta = cliffs_delta(&[2.0, 4.0, 6.0], &[1.0, 2.0, 3.0]).unwrap();
        close(&delta, 6.0 / 9.0, 1e-15);
        assert_eq!(cliffs_delta(&[1.0], &[1.0]).unwrap(), Metric::Value(0.0));
        let none = cliffs_delta(&[], &[1.0]).unwrap();
        assert_eq!(none.reason(), Some(reason::NO_ITEMS));
        let same = cohens_d(&[1.0, 1.0], &[2.0, 2.0]).unwrap();
        assert_eq!(same.reason(), Some(reason::ZERO_VARIANCE));
        let few = cohens_d(&[1.0], &[2.0, 2.0]).unwrap();
        assert_eq!(few.reason(), Some(reason::TOO_FEW_VALUES));
    }

    #[test]
    fn certified_values_of_si_resistivity() {
        // NIST Statistical Reference Datasets, analysis of variance,
        // "SiRstv": five instruments, five readings each.
        let anova = one_way_anova(&[
            [196.3052, 196.1240, 196.1890, 196.2569, 196.3403],
            [196.3042, 196.3825, 196.1669, 196.3257, 196.0422],
            [196.1303, 196.2005, 196.2889, 196.0343, 196.1811],
            [196.2795, 196.1748, 196.1494, 196.1485, 195.9885],
            [196.2119, 196.1051, 196.1850, 196.0052, 196.2090],
        ])
        .unwrap();
        assert!((anova.between_sum_of_squares - 5.114_626_16e-2).abs() < 1e-11);
        assert!((anova.within_sum_of_squares - 2.166_365_6e-1).abs() < 1e-11);
        assert_eq!(anova.between_degrees_of_freedom, 4);
        assert_eq!(anova.within_degrees_of_freedom, 20);
        close(&anova.f, 1.180_462_374_402_55, 1e-9);
        close(&anova.eta_squared, 1.909_990_390_511_29e-1, 1e-10);
    }

    #[test]
    fn degenerate_groups() {
        let one = one_way_anova(&[vec![1.0, 2.0], vec![]]).unwrap();
        assert_eq!(one.groups, 1);
        assert_eq!(one.f.reason(), Some(reason::TOO_FEW_VALUES));
        let flat = one_way_anova(&[[0.1, 0.1], [0.1, 0.1]]).unwrap();
        assert_eq!(flat.f.reason(), Some(reason::ZERO_VARIANCE));
        assert_eq!(flat.eta_squared.reason(), Some(reason::ZERO_VARIANCE));
        let none = one_way_anova::<Vec<f64>>(&[]).unwrap();
        assert_eq!(none.eta_squared.reason(), Some(reason::NO_ITEMS));
    }
}
