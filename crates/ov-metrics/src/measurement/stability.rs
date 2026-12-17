//! Stability: does the measurement of one unchanged part drift or jump?

use serde::{Deserialize, Serialize};

use crate::MetricsError;
use crate::numeric::{finite, mean};
use crate::statistics::{LinearFit, linear_fit};

/// A reading and when it was taken, in any unit of time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TimedReading {
    pub time: f64,
    pub value: f64,
}

/// Limits of a chart of individual values from their moving range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct IndividualsChart {
    pub center: f64,
    /// Mean absolute difference of successive readings.
    pub mean_moving_range: f64,
    /// `center ∓ 2.66·mean_moving_range`; 2.66 is 3/d₂ with d₂ = 1.128 for
    /// two values. Supposes independent readings from roughly a normal
    /// distribution.
    pub lower: f64,
    pub upper: f64,
    /// Indices, in order of time, of readings outside the limits.
    pub outside: Vec<usize>,
}

/// A stability study. The trend finds a slow drift, the chart single
/// readings and jumps that do not fit the spread from one to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StabilityStudy {
    /// `value = intercept + slope·time`, with the t test of the slope.
    pub trend: LinearFit,
    pub chart: IndividualsChart,
}

/// Evaluates readings of one part over time; they are put in order of time
/// first. Refused with fewer than two different times.
pub fn stability_study(readings: &[TimedReading]) -> Result<StabilityStudy, MetricsError> {
    finite(
        "the readings",
        readings.iter().flat_map(|r| [r.time, r.value]),
    )?;
    let mut ordered = readings.to_vec();
    ordered.sort_by(|a, b| a.time.total_cmp(&b.time));
    let (time, value): (Vec<f64>, Vec<f64>) = ordered.iter().map(|r| (r.time, r.value)).unzip();
    if time.first() == time.last() {
        return Err(MetricsError::study(
            "too-few-times",
            "a stability study needs readings at two or more different times",
        ));
    }
    let ranges: Vec<f64> = value.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let (center, mean_moving_range) = (mean(&value), mean(&ranges));
    let half = 2.66 * mean_moving_range;
    let (lower, upper) = (center - half, center + half);
    Ok(StabilityStudy {
        trend: linear_fit(&time, &value)?,
        chart: IndividualsChart {
            center,
            mean_moving_range,
            lower,
            upper,
            outside: (0..value.len())
                .filter(|&i| value[i] < lower || value[i] > upper)
                .collect(),
        },
    })
}
