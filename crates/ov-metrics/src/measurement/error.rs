//! Errors of measurements against reference values.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::numeric::finite;
use crate::statistics::{MeanInterval, Summary, mean_interval, summarise};
use crate::{Metric, MetricsError, Ratio, reason};

/// A measured value and what it should be, in the same unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReferencedReading {
    pub measured: f64,
    pub reference: f64,
    /// What the reading belongs to, such as a feature or a camera.
    pub group: Option<String>,
}

/// The errors `measured - reference` of some readings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MeasurementErrors {
    /// The signed errors; their mean is the bias, their standard deviation
    /// the spread around it.
    pub signed: Summary,
    /// The bias with its t interval and the t test that it is zero.
    pub bias: MeanInterval,
    /// MAE: the mean of the absolute errors.
    pub mean_absolute: Metric,
    /// RMS: the root of the mean squared error, around zero, not around
    /// the bias.
    pub root_mean_square: Metric,
    pub largest_absolute: Metric,
}

/// The errors of all readings and by group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MeasurementErrorReport {
    pub all: MeasurementErrors,
    /// Readings without a group are only in `all`.
    pub groups: BTreeMap<String, MeasurementErrors>,
}

/// Evaluates readings; `confidence` is that of the intervals of the bias.
pub fn measurement_errors(
    readings: &[ReferencedReading],
    confidence: f64,
) -> Result<MeasurementErrorReport, MetricsError> {
    let error = |r: &ReferencedReading| r.measured - r.reference;
    let mut groups: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for reading in readings {
        if let Some(group) = &reading.group {
            groups.entry(group).or_default().push(error(reading));
        }
    }
    let all: Vec<f64> = readings.iter().map(error).collect();
    Ok(MeasurementErrorReport {
        all: errors_of(&all, confidence)?,
        groups: groups
            .into_iter()
            .map(|(name, errors)| Ok((name.to_owned(), errors_of(&errors, confidence)?)))
            .collect::<Result<_, MetricsError>>()?,
    })
}

fn errors_of(errors: &[f64], confidence: f64) -> Result<MeasurementErrors, MetricsError> {
    let n = errors.len() as f64;
    let mean = |sum: f64| Metric::divide(sum, n, reason::NO_ITEMS);
    let largest = errors.iter().map(|e| e.abs()).reduce(f64::max);
    Ok(MeasurementErrors {
        signed: summarise(errors)?,
        bias: mean_interval(errors, confidence)?,
        mean_absolute: mean(errors.iter().map(|e| e.abs()).sum()),
        root_mean_square: mean(errors.iter().map(|e| e * e).sum()).map(f64::sqrt),
        largest_absolute: Metric::of(largest, reason::NO_ITEMS),
    })
}

/// A measured value and its reference, both with their expanded
/// uncertainty (the same coverage factor, usually 2).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StatedReading {
    pub measured: f64,
    pub uncertainty: f64,
    pub reference: f64,
    pub reference_uncertainty: f64,
}

/// Errors in units of the uncertainty that was stated for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct NormalisedErrors {
    /// Per reading `Eₙ = (measured - reference) / √(U² + U_ref²)`;
    /// undefined when both uncertainties are zero.
    pub values: Vec<Metric>,
    /// Readings with `|Eₙ| <= 1`, out of those with a defined value. With
    /// honest uncertainties for 95 % coverage about 95 % lie within; far
    /// more means they were stated too large.
    pub within: Ratio,
    pub largest_absolute: Metric,
}

/// Compares the errors with the stated uncertainties.
pub fn normalised_errors(readings: &[StatedReading]) -> Result<NormalisedErrors, MetricsError> {
    let numbers = |r: &StatedReading| {
        [
            r.measured,
            r.uncertainty,
            r.reference,
            r.reference_uncertainty,
        ]
    };
    finite("the readings", readings.iter().flat_map(numbers))?;
    let negative = |r: &StatedReading| r.uncertainty < 0.0 || r.reference_uncertainty < 0.0;
    if readings.iter().any(negative) {
        return Err(MetricsError::argument("an uncertainty cannot be negative"));
    }
    let values: Vec<Metric> = readings
        .iter()
        .map(|r| {
            Metric::divide(
                r.measured - r.reference,
                r.uncertainty.hypot(r.reference_uncertainty),
                reason::ZERO_UNCERTAINTY,
            )
        })
        .collect();
    let defined = || values.iter().filter_map(Metric::value).map(f64::abs);
    let within = defined().filter(|e| *e <= 1.0).count() as u64;
    let largest = defined().reduce(f64::max);
    let why = if values.is_empty() {
        reason::NO_ITEMS
    } else {
        reason::ZERO_UNCERTAINTY
    };
    Ok(NormalisedErrors {
        within: Ratio::new(within, defined().count() as u64, why),
        largest_absolute: Metric::of(largest, why),
        values,
    })
}
