//! Bootstrap percentile intervals, of items, of groups of items and of the
//! difference between two results for the same items.

use serde::{Deserialize, Serialize};

use super::descriptive::quantile_sorted;
use super::rng::Rng;
use crate::numeric::{confidence as check_confidence, finite, mean, same_length};
use crate::{Metric, MetricsError, reason};

/// How to resample.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BootstrapOptions {
    pub resamples: u32,
    pub confidence: f64,
    /// Keep it below 2^53 if it passes through JavaScript.
    pub seed: u64,
}

impl Default for BootstrapOptions {
    fn default() -> Self {
        Self {
            resamples: 2000,
            confidence: 0.95,
            seed: 0,
        }
    }
}

/// A percentile interval. It is known to be too narrow for small samples,
/// and cannot reach values the sample does not hold: for a proportion of
/// which no event was seen it is `[0, 0]`; use an exact interval there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BootstrapInterval {
    /// What was asked for, the seed included: the same options and data
    /// give the same interval.
    pub options: BootstrapOptions,
    /// Units that were drawn: items, or groups.
    pub units: u64,
    /// The statistic of the sample itself.
    pub estimate: Metric,
    /// The quantiles `(1 ∓ confidence)/2` of the resampled statistics.
    pub lower: Metric,
    pub upper: Metric,
    /// Resamples for which the statistic was undefined (for example because
    /// no defective item was drawn). The limits leave them out.
    pub undefined_resamples: u32,
}

/// The interval of a statistic of `items` items. `statistic` gets the
/// indices of the items that were drawn, with repetitions, and for the
/// estimate all indices in order.
pub fn bootstrap(
    items: usize,
    options: &BootstrapOptions,
    statistic: impl FnMut(&[usize]) -> Metric,
) -> Result<BootstrapInterval, MetricsError> {
    let groups: Vec<[usize; 1]> = (0..items).map(|i| [i]).collect();
    cluster_bootstrap(&groups, options, statistic)
}

/// The interval when items come in groups that belong together (images of
/// one part, parts of one batch): whole groups are drawn, so that the
/// interval is not too narrow because related items count as independent.
/// `statistic` gets the indices of all items of the drawn groups.
pub fn cluster_bootstrap<G: AsRef<[usize]>>(
    groups: &[G],
    options: &BootstrapOptions,
    mut statistic: impl FnMut(&[usize]) -> Metric,
) -> Result<BootstrapInterval, MetricsError> {
    check_confidence(options.confidence)?;
    if options.resamples == 0 {
        return Err(MetricsError::argument(
            "a bootstrap needs at least one resample",
        ));
    }
    let mut drawn: Vec<usize> = Vec::new();
    for group in groups {
        drawn.extend_from_slice(group.as_ref());
    }
    let estimate = statistic(&drawn);
    let mut values = Vec::new();
    let mut undefined = 0;
    if !groups.is_empty() {
        let mut rng = Rng::new(options.seed);
        for _ in 0..options.resamples {
            drawn.clear();
            for _ in 0..groups.len() {
                drawn.extend_from_slice(groups[rng.below(groups.len())].as_ref());
            }
            match statistic(&drawn) {
                Metric::Value(v) => values.push(v),
                Metric::Undefined(_) => undefined += 1,
            }
        }
    }
    finite("the resampled statistic", values.iter().copied())?;
    values.sort_unstable_by(f64::total_cmp);
    let why = if groups.is_empty() {
        reason::NO_ITEMS
    } else {
        reason::NOTHING_DEFINED
    };
    let tail = 0.5 * (1.0 - options.confidence);
    Ok(BootstrapInterval {
        options: *options,
        units: groups.len() as u64,
        estimate,
        lower: Metric::of(quantile_sorted(&values, tail), why),
        upper: Metric::of(quantile_sorted(&values, 1.0 - tail), why),
        undefined_resamples: undefined,
    })
}

/// The mean of `second - first` over items measured both ways, such as two
/// models on the same images, with its interval: the pairs are drawn, so
/// that the variation items share cancels. For another statistic than the
/// mean, or for groups, give a closure to [`bootstrap`] or
/// [`cluster_bootstrap`] that computes both sides from the same indices.
pub fn paired_bootstrap_difference(
    first: &[f64],
    second: &[f64],
    options: &BootstrapOptions,
) -> Result<BootstrapInterval, MetricsError> {
    same_length("the two lists of paired values", first.len(), second.len())?;
    finite("the first list", first.iter().copied())?;
    finite("the second list", second.iter().copied())?;
    let differences: Vec<f64> = first.iter().zip(second).map(|(a, b)| b - a).collect();
    let mut picked = Vec::with_capacity(differences.len());
    bootstrap(differences.len(), options, |drawn| {
        picked.clear();
        picked.extend(drawn.iter().map(|&i| differences[i]));
        Metric::of(
            (!picked.is_empty()).then(|| mean(&picked)),
            reason::NO_ITEMS,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_of<'a>(values: &'a [f64]) -> impl FnMut(&[usize]) -> Metric + 'a {
        |drawn| {
            let sum: f64 = drawn.iter().map(|&i| values[i]).sum();
            Metric::divide(sum, drawn.len() as f64, reason::NO_ITEMS)
        }
    }

    #[test]
    fn the_interval_of_a_mean_is_the_normal_one() {
        // 400 values with mean 0.5 and variance 1/12·(1 - 1/400²): the
        // bootstrap distribution of the mean has the standard deviation
        // √(1/12/400) = 0.014434, so the limits are 0.5 ± 1.96·0.014434.
        let values: Vec<f64> = (0..400).map(|i| (f64::from(i) + 0.5) / 400.0).collect();
        let options = BootstrapOptions {
            resamples: 20_000,
            seed: 42,
            ..BootstrapOptions::default()
        };
        let i = bootstrap(values.len(), &options, mean_of(&values)).unwrap();
        // The quantile of 20000 resamples has a standard error of 2.7%
        // of a standard deviation: 4·0.027·0.0144 = 0.0016.
        assert!((i.lower.value().unwrap() - 0.471_71).abs() < 0.0016);
        assert!((i.upper.value().unwrap() - 0.528_29).abs() < 0.0016);
        assert_eq!(i.options.seed, 42);
        let again = bootstrap(values.len(), &options, mean_of(&values)).unwrap();
        assert_eq!(i, again);
    }

    #[test]
    fn groups_are_drawn_whole() {
        // Ten groups of ten equal values: the mean varies as that of ten
        // values, not of a hundred, so the interval is √10 times wider.
        let values: Vec<f64> = (0..100).map(|i| f64::from(i / 10)).collect();
        let groups: Vec<Vec<usize>> = (0..10).map(|g| (g * 10..g * 10 + 10).collect()).collect();
        let options = BootstrapOptions {
            resamples: 20_000,
            ..BootstrapOptions::default()
        };
        let width = |i: BootstrapInterval| i.upper.value().unwrap() - i.lower.value().unwrap();
        let wide = width(cluster_bootstrap(&groups, &options, mean_of(&values)).unwrap());
        let narrow = width(bootstrap(100, &options, mean_of(&values)).unwrap());
        assert!((wide / narrow - 10.0_f64.sqrt()).abs() < 0.15);
    }

    #[test]
    fn differences_of_pairs() {
        // A constant difference has no spread, whatever the items do.
        let first = [1.0, 5.0, 9.0];
        let second = [1.5, 5.5, 9.5];
        let i = paired_bootstrap_difference(&first, &second, &BootstrapOptions::default());
        let i = i.unwrap();
        assert_eq!(i.lower, Metric::Value(0.5));
        assert_eq!(i.upper, Metric::Value(0.5));
        let short = paired_bootstrap_difference(&first, &[1.0], &BootstrapOptions::default());
        assert_eq!(short.unwrap_err().code(), "length-mismatch");
    }

    #[test]
    fn undefined_resamples_are_counted() {
        // Defined only when item 0 is drawn: of two items, in 3/4 of the
        // resamples; √(2000·3/16) = 19.4.
        let i = bootstrap(2, &BootstrapOptions::default(), |drawn| {
            Metric::of(drawn.contains(&0).then_some(1.0), reason::NO_POSITIVES)
        })
        .unwrap();
        assert!(i.undefined_resamples.abs_diff(500) < 97);
        assert_eq!(i.lower, Metric::Value(1.0));
        let none = bootstrap(0, &BootstrapOptions::default(), mean_of(&[])).unwrap();
        assert_eq!(none.lower.reason(), Some(reason::NO_ITEMS));
        let zero = BootstrapOptions {
            resamples: 0,
            ..BootstrapOptions::default()
        };
        assert!(bootstrap(2, &zero, |_| Metric::Value(0.0)).is_err());
    }
}
