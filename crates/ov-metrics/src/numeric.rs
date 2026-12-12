//! Small numerical helpers every module shares.

use crate::MetricsError;

/// Refuses values that are not finite.
pub(crate) fn finite(
    what: &str,
    values: impl IntoIterator<Item = f64>,
) -> Result<(), MetricsError> {
    if values.into_iter().all(f64::is_finite) {
        Ok(())
    } else {
        Err(MetricsError::NotFinite {
            what: what.to_owned(),
        })
    }
}

/// Refuses lists of different lengths.
pub(crate) fn same_length(what: &str, left: usize, right: usize) -> Result<(), MetricsError> {
    if left == right {
        Ok(())
    } else {
        Err(MetricsError::LengthMismatch {
            what: what.to_owned(),
            left,
            right,
        })
    }
}

/// Refuses a confidence level outside the open interval (0, 1).
pub(crate) fn confidence(level: f64) -> Result<(), MetricsError> {
    if level > 0.0 && level < 1.0 {
        Ok(())
    } else {
        Err(MetricsError::argument(
            "the confidence level must lie between 0 and 1",
        ))
    }
}

/// The mean of a list that is not empty. The second pass removes the
/// rounding error of the first, so that equal values have their value as
/// the mean.
pub(crate) fn mean(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let first = values.iter().sum::<f64>() / n;
    first + values.iter().map(|v| v - first).sum::<f64>() / n
}

/// Sum of squared deviations from the mean.
pub(crate) fn squares(values: &[f64]) -> f64 {
    let centre = mean(values);
    let sum = values.iter().map(|v| (v - centre).powi(2)).sum();
    without_noise(sum, values)
}

/// Zero for a sum of squares that is no more than the rounding error of
/// the values it was computed from: otherwise identical readings would
/// have a spread of 1e-17 and every test on them would be significant.
pub(crate) fn without_noise(sum: f64, values: &[f64]) -> f64 {
    let largest = values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let noise = values.len() as f64 * (8.0 * f64::EPSILON * largest).powi(2);
    if sum <= noise { 0.0 } else { sum }
}

/// Where `f`, which does not increase, falls to zero in `[low, high]`, by
/// bisection until the interval cannot be divided.
pub(crate) fn falling_root(mut low: f64, mut high: f64, f: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..1100 {
        let middle = 0.5 * (low + high);
        if middle <= low || middle >= high {
            break;
        }
        if f(middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}
