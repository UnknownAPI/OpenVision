//! Linearity: does the bias change over the measuring range?

use serde::{Deserialize, Serialize};

use super::error::ReferencedReading;
use crate::MetricsError;
use crate::numeric::finite;
use crate::statistics::{LinearFit, MeanInterval, linear_fit, mean_interval};

/// The bias at one reference value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReferenceBias {
    pub reference: f64,
    /// Mean error with its t interval, and the t test that it is zero,
    /// from the spread of the readings of this reference alone.
    pub bias: MeanInterval,
}

/// A linearity study.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LinearityStudy {
    /// The line `bias = intercept + slope·reference` through the errors of
    /// all single readings. A slope different from zero means that the bias
    /// depends on the value measured. [`LinearFit::at`] gives its band.
    pub fit: LinearFit,
    /// By rising reference value. Read them beside the line: opposite
    /// biases at both ends, or a curved course, can give a flat line.
    pub references: Vec<ReferenceBias>,
}

/// Evaluates readings of parts with known values over the range. Refused
/// with fewer than two different reference values. The numbers of readings
/// may differ.
pub fn linearity_study(
    readings: &[ReferencedReading],
    confidence: f64,
) -> Result<LinearityStudy, MetricsError> {
    let reference: Vec<f64> = readings.iter().map(|r| r.reference).collect();
    let error: Vec<f64> = readings.iter().map(|r| r.measured - r.reference).collect();
    finite("the readings", reference.iter().chain(&error).copied())?;
    let mut distinct = reference.clone();
    distinct.sort_unstable_by(f64::total_cmp);
    distinct.dedup();
    if distinct.len() < 2 {
        return Err(MetricsError::study(
            "too-few-references",
            "a linearity study needs readings at two or more different reference values",
        ));
    }
    let mut references = Vec::with_capacity(distinct.len());
    for value in distinct {
        let at = reference.iter().zip(&error).filter(|(r, _)| **r == value);
        let errors: Vec<f64> = at.map(|(_, e)| *e).collect();
        references.push(ReferenceBias {
            reference: value,
            bias: mean_interval(&errors, confidence)?,
        });
    }
    Ok(LinearityStudy {
        fit: linear_fit(&reference, &error)?,
        references,
    })
}
