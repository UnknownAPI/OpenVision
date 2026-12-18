//! A number that may be undefined, and ratios that keep their counts.

use serde::{Deserialize, Serialize};

/// The reasons a metric can be undefined. They are stable.
pub mod reason {
    /// No item at all.
    pub const NO_ITEMS: &str = "no-items";
    /// No item whose truth is the class (or the defect) in question.
    pub const NO_POSITIVES: &str = "no-positives";
    /// No item whose truth is another class (or good).
    pub const NO_NEGATIVES: &str = "no-negatives";
    /// Nothing was predicted as the class in question.
    pub const NO_PREDICTIONS: &str = "no-predictions";
    /// The class occurs neither in the truth nor in the predictions.
    pub const CLASS_ABSENT: &str = "class-absent";
    /// An average of which no member is defined.
    pub const NOTHING_DEFINED: &str = "nothing-defined";
    /// Both shapes are empty.
    pub const EMPTY_UNION: &str = "empty-union";
    /// The reference text is empty.
    pub const EMPTY_REFERENCE: &str = "empty-reference";
    /// Fewer values than the statistic needs.
    pub const TOO_FEW_VALUES: &str = "too-few-values";
    /// The values do not vary, so that nothing can be divided by their
    /// spread.
    pub const ZERO_VARIANCE: &str = "zero-variance";
    /// A stated uncertainty is zero.
    pub const ZERO_UNCERTAINTY: &str = "zero-uncertainty";
    /// The table has fewer than two rows or columns that are not empty.
    pub const DEGENERATE_TABLE: &str = "degenerate-table";
    /// No tolerance was given.
    pub const NO_TOLERANCE: &str = "no-tolerance";
    /// No item was decided one way or the other.
    pub const NO_DECISIONS: &str = "no-decisions";
}

/// A metric: a finite number, or the reason there is none. Serialised as
/// `{"value":0.5}` or `{"undefined":"no-positives"}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Metric {
    Value(f64),
    Undefined(String),
}

impl Metric {
    pub fn undefined(reason: &str) -> Self {
        Self::Undefined(reason.to_owned())
    }

    /// The number, if there is one.
    pub fn value(&self) -> Option<f64> {
        match self {
            Self::Value(v) => Some(*v),
            Self::Undefined(_) => None,
        }
    }

    /// The reason, if the metric is undefined.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Value(_) => None,
            Self::Undefined(reason) => Some(reason),
        }
    }

    /// The same metric after a calculation; stays undefined if it was.
    pub fn map(&self, f: impl FnOnce(f64) -> f64) -> Self {
        match self {
            Self::Value(v) => Self::Value(f(*v)),
            Self::Undefined(_) => self.clone(),
        }
    }

    /// `numerator / denominator`, undefined for a denominator of zero.
    pub(crate) fn divide(numerator: f64, denominator: f64, reason: &str) -> Self {
        if denominator == 0.0 {
            Self::undefined(reason)
        } else {
            Self::Value(numerator / denominator)
        }
    }

    pub(crate) fn of(value: Option<f64>, reason: &str) -> Self {
        value.map_or_else(|| Self::undefined(reason), Self::Value)
    }
}

/// A quotient of two counts, with the counts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Ratio {
    pub numerator: u64,
    pub denominator: u64,
    /// `numerator / denominator`, undefined for a denominator of zero.
    pub metric: Metric,
}

impl Ratio {
    pub fn new(numerator: u64, denominator: u64, reason_when_zero: &str) -> Self {
        Self {
            numerator,
            denominator,
            metric: Metric::divide(numerator as f64, denominator as f64, reason_when_zero),
        }
    }

    /// The number, if there is one.
    pub fn value(&self) -> Option<f64> {
        self.metric.value()
    }
}

/// An average over those members (classes, labels) for which the metric is
/// defined, with the number of members it leaves out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AveragedMetric {
    pub metric: Metric,
    /// Members the average is over.
    pub defined: u64,
    /// Members left out because the metric is undefined for them.
    pub undefined: u64,
}

impl AveragedMetric {
    /// The plain mean of the defined members.
    pub fn mean<'a>(members: impl IntoIterator<Item = &'a Metric>) -> Self {
        Self::weighted(members.into_iter().map(|m| (m, 1.0)))
    }

    /// `Σ weight·value / Σ weight` over the defined members. Undefined when
    /// none is defined or their weights are all zero.
    pub fn weighted<'a>(members: impl IntoIterator<Item = (&'a Metric, f64)>) -> Self {
        let (mut sum, mut weights, mut defined, mut undefined) = (0.0, 0.0, 0, 0);
        for (metric, weight) in members {
            match metric {
                Metric::Value(v) => {
                    sum += weight * v;
                    weights += weight;
                    defined += 1;
                }
                Metric::Undefined(_) => undefined += 1,
            }
        }
        Self {
            metric: Metric::divide(sum, weights, reason::NOTHING_DEFINED),
            defined,
            undefined,
        }
    }

    /// The number, if there is one.
    pub fn value(&self) -> Option<f64> {
        self.metric.value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_metric_is_serialised_unambiguously() {
        let json = |m: &Metric| serde_json::to_string(m).unwrap();
        assert_eq!(json(&Metric::Value(0.5)), r#"{"value":0.5}"#);
        let undefined = Metric::undefined(reason::NO_POSITIVES);
        assert_eq!(json(&undefined), r#"{"undefined":"no-positives"}"#);
        let back: Metric = serde_json::from_str(&json(&undefined)).unwrap();
        assert_eq!(back, undefined);
    }

    #[test]
    fn averages_say_what_they_leave_out() {
        let members = [
            Metric::Value(1.0),
            Metric::undefined(reason::NO_POSITIVES),
            Metric::Value(0.0),
        ];
        let mean = AveragedMetric::mean(&members);
        assert_eq!(
            (mean.value(), mean.defined, mean.undefined),
            (Some(0.5), 2, 1)
        );
        let none = AveragedMetric::mean(&members[1..2]);
        assert_eq!(none.metric.reason(), Some(reason::NOTHING_DEFINED));
    }
}
