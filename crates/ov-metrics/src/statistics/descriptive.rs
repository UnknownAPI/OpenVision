//! Mean, spread and quantiles of a list of numbers.

use serde::{Deserialize, Serialize};

use super::distributions::{t_quantile, t_two_sided};
use crate::numeric::{confidence as check_confidence, finite, mean, squares};
use crate::{Metric, MetricsError, reason};

/// What a list of numbers looks like.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Summary {
    pub count: u64,
    pub mean: Metric,
    /// Sample standard deviation: divided by `count - 1`; needs two values.
    pub standard_deviation: Metric,
    pub minimum: Metric,
    /// Quantiles by definition 7 of Hyndman and Fan, see [`quantile`].
    pub lower_quartile: Metric,
    pub median: Metric,
    pub upper_quartile: Metric,
    pub percentile_95: Metric,
    pub maximum: Metric,
}

/// Summarises the values.
pub fn summarise(values: &[f64]) -> Result<Summary, MetricsError> {
    finite("the values", values.iter().copied())?;
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let at = |p| Metric::of(quantile_sorted(&sorted, p), reason::NO_ITEMS);
    let centre = (!values.is_empty()).then(|| mean(values));
    Ok(Summary {
        count: values.len() as u64,
        mean: Metric::of(centre, reason::NO_ITEMS),
        standard_deviation: Metric::of(standard_deviation(values), reason::TOO_FEW_VALUES),
        minimum: at(0.0),
        lower_quartile: at(0.25),
        median: at(0.5),
        upper_quartile: at(0.75),
        percentile_95: at(0.95),
        maximum: at(1.0),
    })
}

/// The quantile `p` in `[0, 1]` by definition 7 of Hyndman and Fan, the
/// default of R and NumPy: linear interpolation at position `(n - 1)·p`,
/// counted from 0, of the sorted values.
pub fn quantile(values: &[f64], p: f64) -> Result<Metric, MetricsError> {
    finite("the values", values.iter().copied())?;
    if !(0.0..=1.0).contains(&p) {
        return Err(MetricsError::argument(
            "a quantile must be asked for between 0 and 1",
        ));
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    Ok(Metric::of(quantile_sorted(&sorted, p), reason::NO_ITEMS))
}

pub(crate) fn quantile_sorted(sorted: &[f64], p: f64) -> Option<f64> {
    let position = sorted.len().checked_sub(1)? as f64 * p;
    let below = sorted[position.floor() as usize];
    let above = sorted[position.ceil() as usize];
    Some(below + (above - below) * position.fract())
}

/// Sample standard deviation, with two values or more.
pub(crate) fn standard_deviation(values: &[f64]) -> Option<f64> {
    (values.len() >= 2).then(|| (squares(values) / (values.len() - 1) as f64).sqrt())
}

/// The mean of a sample with Student's t interval, and the two-sided t test
/// of the hypothesis that the true mean is zero. Both suppose independent
/// values from roughly a normal distribution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MeanInterval {
    pub count: u64,
    pub confidence: f64,
    pub mean: Metric,
    /// Standard error of the mean, `s / √n`.
    pub standard_error: Metric,
    /// `mean ± t(n-1)·s/√n`; needs two values.
    pub lower: Metric,
    pub upper: Metric,
    /// `mean / standard_error`, undefined for values without spread.
    pub t: Metric,
    pub p_value: Metric,
}

/// The mean with its interval at the confidence level, for example 0.95.
pub fn mean_interval(values: &[f64], confidence: f64) -> Result<MeanInterval, MetricsError> {
    finite("the values", values.iter().copied())?;
    check_confidence(confidence)?;
    let count = values.len();
    let centre = (count > 0).then(|| mean(values));
    let error = standard_deviation(values).map(|s| s / (count as f64).sqrt());
    let degrees = count as f64 - 1.0;
    let half = error.map(|e| e * t_quantile(0.5 + 0.5 * confidence, degrees));
    let limit = |sign: f64| {
        let value = centre.zip(half).map(|(m, h)| m + sign * h);
        Metric::of(value, reason::TOO_FEW_VALUES)
    };
    let t = match centre.zip(error) {
        None => Metric::undefined(reason::TOO_FEW_VALUES),
        Some((m, e)) => Metric::divide(m, e, reason::ZERO_VARIANCE),
    };
    Ok(MeanInterval {
        count: count as u64,
        confidence,
        mean: Metric::of(centre, reason::NO_ITEMS),
        standard_error: Metric::of(error, reason::TOO_FEW_VALUES),
        lower: limit(-1.0),
        upper: limit(1.0),
        p_value: t.map(|t| t_two_sided(t, degrees)),
        t,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_of_one_to_ten() {
        // Position (10-1)·0.25 = 2.25, so 3 + 0.25·(4-3) = 3.25.
        let values: Vec<f64> = (1..=10).rev().map(f64::from).collect();
        let s = summarise(&values).unwrap();
        assert_eq!(s.lower_quartile, Metric::Value(3.25));
        assert_eq!(s.median, Metric::Value(5.5));
        assert_eq!(s.upper_quartile, Metric::Value(7.75));
        assert_eq!(s.maximum, Metric::Value(10.0));
        // Σ(v - 5.5)² = 82.5, divided by 9.
        let sd = s.standard_deviation.value().unwrap();
        assert!((sd - (82.5_f64 / 9.0).sqrt()).abs() < 1e-14);
    }

    #[test]
    fn interval_of_the_mean() {
        // 1..5: mean 3, s = √2.5, standard error √0.5 = 0.70711; the
        // t table of NIST gives 2.776 for 4 degrees: 3 ± 1.9629.
        let i = mean_interval(&[1.0, 2.0, 3.0, 4.0, 5.0], 0.95).unwrap();
        assert!((i.lower.value().unwrap() - 1.0371).abs() < 5e-4);
        assert!((i.upper.value().unwrap() - 4.9629).abs() < 5e-4);
        assert!((i.t.value().unwrap() - 3.0 / 0.5_f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn degenerate_lists() {
        let none = summarise(&[]).unwrap();
        assert_eq!(none.mean.reason(), Some(reason::NO_ITEMS));
        let one = summarise(&[2.0]).unwrap();
        assert_eq!(one.median, Metric::Value(2.0));
        let few = Some(reason::TOO_FEW_VALUES);
        assert_eq!(one.standard_deviation.reason(), few);
        // 0.1 is not exact, and still three of them have no spread.
        let same = mean_interval(&[0.1; 3], 0.95).unwrap();
        assert_eq!(same.standard_error, Metric::Value(0.0));
        assert_eq!(same.lower, Metric::Value(0.1));
        assert_eq!(same.p_value.reason(), Some(reason::ZERO_VARIANCE));
        assert_eq!(summarise(&[f64::NAN]).unwrap_err().code(), "not-finite");
        assert!(mean_interval(&[1.0], 1.0).is_err());
        assert!(quantile(&[1.0], 1.1).is_err());
    }
}
