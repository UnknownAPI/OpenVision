//! A straight line through points, by ordinary least squares.

use serde::{Deserialize, Serialize};

use super::distributions::{t_quantile, t_two_sided};
use crate::numeric::{confidence as check_confidence, finite, mean, same_length, without_noise};
use crate::{Metric, MetricsError, reason};

/// The line `y = intercept + slope·x` with the uncertainty of its
/// coefficients. `x` is taken as exact; the errors of `y` are supposed
/// independent and equally large everywhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LinearFit {
    pub count: u64,
    /// `count - 2`.
    pub degrees_of_freedom: u64,
    pub x_mean: f64,
    pub slope: f64,
    pub intercept: f64,
    /// `√(Σ residual² / (count - 2))`; needs three points.
    pub residual_standard_deviation: Metric,
    pub slope_standard_error: Metric,
    pub intercept_standard_error: Metric,
    /// Coefficient divided by its standard error, and the two-sided
    /// p-value of the hypothesis that the coefficient is zero.
    pub slope_t: Metric,
    pub slope_p_value: Metric,
    pub intercept_t: Metric,
    pub intercept_p_value: Metric,
    /// `1 - Σ residual² / Σ (y - ȳ)²`; undefined when y does not vary.
    pub r_squared: Metric,
}

/// The line at one position, with the confidence band of the mean of `y`
/// there. The limits are undefined for a line through two points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LineBand {
    pub x: f64,
    pub value: f64,
    pub confidence: f64,
    pub lower: Metric,
    pub upper: Metric,
}

impl LinearFit {
    /// `value ± t(n-2)·s·√(1/n + (x - x̄)²/Sxx)`.
    pub fn at(&self, x: f64, confidence: f64) -> Result<LineBand, MetricsError> {
        check_confidence(confidence)?;
        finite("the position on the line", [x])?;
        let value = self.intercept + self.slope * x;
        let n = self.count as f64;
        let half = match (
            &self.residual_standard_deviation,
            &self.slope_standard_error,
        ) {
            // s/√Sxx is the standard error of the slope.
            (Metric::Value(s), Metric::Value(b)) => {
                let error = (s * s / n + (b * (x - self.x_mean)).powi(2)).sqrt();
                let t = t_quantile(0.5 + 0.5 * confidence, self.degrees_of_freedom as f64);
                Metric::Value(error * t)
            }
            _ => Metric::undefined(reason::TOO_FEW_VALUES),
        };
        Ok(LineBand {
            x,
            value,
            confidence,
            lower: half.map(|h| value - h),
            upper: half.map(|h| value + h),
        })
    }
}

/// Fits the line. Refused with fewer than two different `x`.
pub fn linear_fit(x: &[f64], y: &[f64]) -> Result<LinearFit, MetricsError> {
    same_length("x and y", x.len(), y.len())?;
    finite("x", x.iter().copied())?;
    finite("y", y.iter().copied())?;
    if x.iter().all(|v| *v == x[0]) {
        return Err(MetricsError::study(
            "too-few-positions",
            "a line needs values at two or more different positions",
        ));
    }
    let n = x.len() as f64;
    let (x_mean, y_mean) = (mean(x), mean(y));
    let pairs = || {
        x.iter()
            .map(|v| v - x_mean)
            .zip(y.iter().map(|v| v - y_mean))
    };
    let sxx: f64 = pairs().map(|(a, _)| a * a).sum();
    let slope = pairs().map(|(a, b)| a * b).sum::<f64>() / sxx;
    let residual = pairs().map(|(a, b)| (b - slope * a).powi(2)).sum();
    let residual = without_noise(residual, y);
    let total = without_noise(pairs().map(|(_, b)| b * b).sum(), y);
    let intercept = y_mean - slope * x_mean;
    let degrees = x.len() - 2;
    let s = (degrees > 0).then(|| (residual / degrees as f64).sqrt());
    let of = |v: Option<f64>| Metric::of(v, reason::TOO_FEW_VALUES);
    let slope_error = of(s.map(|s| s / sxx.sqrt()));
    let intercept_error = of(s.map(|s| s * (1.0 / n + x_mean * x_mean / sxx).sqrt()));
    let test = |coefficient: f64, error: &Metric| match error {
        Metric::Value(e) => Metric::divide(coefficient, *e, reason::ZERO_VARIANCE),
        undefined => undefined.clone(),
    };
    let p = |t: &Metric| t.map(|t| t_two_sided(t, degrees as f64));
    let slope_t = test(slope, &slope_error);
    let intercept_t = test(intercept, &intercept_error);
    Ok(LinearFit {
        count: x.len() as u64,
        degrees_of_freedom: degrees as u64,
        x_mean,
        slope,
        intercept,
        residual_standard_deviation: of(s),
        slope_p_value: p(&slope_t),
        intercept_p_value: p(&intercept_t),
        slope_standard_error: slope_error,
        intercept_standard_error: intercept_error,
        slope_t,
        intercept_t,
        r_squared: Metric::divide(total - residual, total, reason::ZERO_VARIANCE),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual / expected - 1.0).abs() <= tolerance,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn certified_values_of_norris() {
        // NIST Statistical Reference Datasets, linear regression, "Norris":
        // calibration of ozone monitors, 36 observations (y, x).
        const DATA: [(f64, f64); 36] = [
            (0.1, 0.2),
            (338.8, 337.4),
            (118.1, 118.2),
            (888.0, 884.6),
            (9.2, 10.1),
            (228.1, 226.5),
            (668.5, 666.3),
            (998.5, 996.3),
            (449.1, 448.6),
            (778.9, 777.0),
            (559.2, 558.2),
            (0.3, 0.4),
            (0.1, 0.6),
            (778.1, 775.5),
            (668.8, 666.9),
            (339.3, 338.0),
            (448.9, 447.5),
            (10.8, 11.6),
            (557.7, 556.0),
            (228.3, 228.1),
            (998.0, 995.8),
            (888.8, 887.6),
            (119.6, 120.2),
            (0.3, 0.3),
            (0.6, 0.3),
            (557.6, 556.8),
            (339.3, 339.1),
            (888.0, 887.2),
            (998.5, 999.0),
            (778.9, 779.0),
            (10.2, 11.1),
            (117.6, 118.3),
            (228.9, 229.2),
            (668.4, 669.1),
            (449.2, 448.9),
            (0.2, 0.5),
        ];
        let (y, x): (Vec<f64>, Vec<f64>) = DATA.into_iter().unzip();
        let fit = linear_fit(&x, &y).unwrap();
        relative(fit.intercept, -0.262_323_073_774_029, 1e-11);
        relative(fit.slope, 1.002_116_818_020_45, 1e-13);
        for (actual, expected) in [
            (&fit.intercept_standard_error, 0.232_818_234_301_152),
            (&fit.slope_standard_error, 0.429_796_848_199_937e-3),
            (&fit.residual_standard_deviation, 0.884_796_396_144_373),
            (&fit.r_squared, 0.999_993_745_883_712),
            // The certified F statistic is the square of t.
            (&fit.slope_t.map(|t| t * t), 5_436_385.540_797_85),
        ] {
            relative(actual.value().unwrap(), expected, 1e-11);
        }
        assert_eq!(fit.degrees_of_freedom, 34);
    }

    #[test]
    fn lines_without_error_and_without_enough_points() {
        let exact = linear_fit(&[0.0, 1.0, 2.0], &[1.0, 3.0, 5.0]).unwrap();
        assert_eq!((exact.slope, exact.intercept), (2.0, 1.0));
        assert_eq!(exact.r_squared, Metric::Value(1.0));
        assert_eq!(exact.slope_p_value.reason(), Some(reason::ZERO_VARIANCE));
        let flat = linear_fit(&[0.0, 1.0, 2.0], &[0.1; 3]).unwrap();
        assert_eq!(flat.r_squared.reason(), Some(reason::ZERO_VARIANCE));
        let two = linear_fit(&[0.0, 1.0], &[1.0, 3.0]).unwrap();
        assert_eq!(two.slope_t.reason(), Some(reason::TOO_FEW_VALUES));
        let band = two.at(2.0, 0.95).unwrap();
        assert_eq!((band.value, band.lower.value()), (5.0, None));
        let same = linear_fit(&[1.0, 1.0], &[1.0, 3.0]).unwrap_err();
        assert_eq!(same.code(), "too-few-positions");
        assert!(linear_fit(&[], &[]).is_err());
    }
}
