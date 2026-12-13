//! Measurement: errors against a reference, agreement within stated
//! uncertainties, linearity, stability and gauge studies.
//!
//! The formulas are those commonly used for measurement system analysis.
//! That a study was computed here says nothing about whether it was planned
//! or carried out as a standard or customer requires.

mod error;
mod gauge;
mod linearity;
mod stability;

pub use error::{
    MeasurementErrorReport, MeasurementErrors, NormalisedErrors, ReferencedReading, StatedReading,
    measurement_errors, normalised_errors,
};
pub use gauge::{
    AnovaRow, AnovaSource, GaugeComponent, GaugeDesign, GaugeOptions, GaugeReading, GaugeStudy,
    VarianceSource, crossed_gauge_study, nested_gauge_study, single_operator_gauge_study,
};
pub use linearity::{LinearityStudy, ReferenceBias, linearity_study};
pub use stability::{IndividualsChart, StabilityStudy, TimedReading, stability_study};
