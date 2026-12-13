//! Evaluation metrics and statistics for machine vision results.
//!
//! Pure functions over plain values: no files, no images, no knowledge of
//! workflows. Three rules hold everywhere:
//!
//! - What cannot be computed is [`Metric::Undefined`] with a stable reason
//!   (see [`reason`]), never 0 and never NaN.
//! - A ratio of counts comes with its counts ([`Ratio`]).
//! - The same input gives the same output: maps are ordered, and everything
//!   random takes a seed and returns it.
//!
//! Wrong input (a value that is not finite, lists of different lengths, a
//! study that is not balanced) is a [`MetricsError`] with a stable code.

pub mod classification;
pub mod conformity;
pub mod curves;
pub mod detection;
mod error;
pub mod keypoints;
pub mod measurement;
mod metric;
mod numeric;
pub mod overlap;
pub mod segmentation;
pub mod statistics;
pub mod text;

pub use error::MetricsError;
pub use metric::{AveragedMetric, Metric, Ratio, reason};
