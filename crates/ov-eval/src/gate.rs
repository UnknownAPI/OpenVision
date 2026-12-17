//! Criteria a study has to meet. Meeting them approves nothing for
//! production: they say what was asked and what was found.

use serde::{Deserialize, Serialize};

use crate::measure::MetricValue;

/// What is compared with the limits.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateBasis {
    /// The number itself: what happened on these samples.
    #[default]
    Estimate,
    /// Its whole interval: met or missed only when all of it is on one
    /// side of the limit, insufficient evidence otherwise.
    Interval,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// The id of a metric of the study: `acceptance.false_acceptance`.
    pub metric: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum: Option<f64>,
    #[serde(default)]
    pub basis: GateBasis,
    /// Fewer independent samples or groups are insufficient evidence.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub fewest: u64,
    /// The condition of a robustness study it is about; the first one when
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub level: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    InsufficientEvidence,
    /// The study has no such metric or condition.
    NotApplicable,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::InsufficientEvidence => "insufficient evidence",
            Self::NotApplicable => "not applicable",
        }
    }
}

/// A gate with what was found, which stays with it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GateResult {
    pub gate: Gate,
    pub verdict: Verdict,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub found: Option<MetricValue>,
}

impl Gate {
    pub fn limits(&self) -> String {
        match (self.minimum, self.maximum) {
            (Some(a), Some(b)) => format!("between {a} and {b}"),
            (Some(a), None) => format!("at least {a}"),
            (None, Some(b)) => format!("at most {b}"),
            (None, None) => "without a limit".into(),
        }
    }

    pub fn check(&self) -> ov_data::Result<()> {
        let limits = [self.minimum, self.maximum];
        if limits.iter().all(Option::is_none) || limits.iter().flatten().any(|v| !v.is_finite()) {
            return ov_data::error(
                "invalid-gate",
                format!("the gate on `{}` needs a minimum or a maximum", self.metric),
            );
        }
        if matches!((self.minimum, self.maximum), (Some(a), Some(b)) if a > b) {
            return ov_data::error(
                "invalid-gate",
                format!("the gate on `{}` has its limits reversed", self.metric),
            );
        }
        Ok(())
    }

    /// `metrics`: those of its condition; `None` when there is none such.
    /// `units`: independent samples or groups of the condition.
    pub(crate) fn decide(&self, metrics: Option<&[MetricValue]>, units: u64) -> GateResult {
        let found = metrics.and_then(|m| m.iter().find(|m| m.id == self.metric));
        let (verdict, reason) = match (metrics, found) {
            (None, _) => (
                Verdict::NotApplicable,
                format!(
                    "there is no condition `{}`",
                    self.level.as_deref().unwrap_or("")
                ),
            ),
            (_, None) => (
                Verdict::NotApplicable,
                format!("the study has no metric `{}`", self.metric),
            ),
            (_, Some(m)) => self.judge(m, units),
        };
        GateResult {
            gate: self.clone(),
            verdict,
            reason,
            found: found.cloned(),
        }
    }

    fn judge(&self, m: &MetricValue, units: u64) -> (Verdict, String) {
        let insufficient = |why: String| (Verdict::InsufficientEvidence, why);
        let Some(value) = m.value.value() else {
            return insufficient(format!(
                "it is not defined: {}",
                m.value.reason().unwrap_or("no reason")
            ));
        };
        // Those the metric is made of, when that is known.
        let units = m.interval.as_ref().map_or(units, |i| i.units);
        if units < self.fewest {
            return insufficient(format!(
                "{units} independent cases are fewer than the {} asked for",
                self.fewest
            ));
        }
        let holds = |v: f64| {
            self.minimum.is_none_or(|limit| v >= limit)
                && self.maximum.is_none_or(|limit| v <= limit)
        };
        let met = |yes| if yes { Verdict::Pass } else { Verdict::Fail };
        match (self.basis, &m.interval) {
            (GateBasis::Estimate, _) => (
                met(holds(value)),
                format!("{value} should be {}", self.limits()),
            ),
            (GateBasis::Interval, None) => {
                insufficient("there is no interval to compare with the limits".into())
            }
            (GateBasis::Interval, Some(i)) => {
                let outside = self.minimum.is_some_and(|limit| i.upper < limit)
                    || self.maximum.is_some_and(|limit| i.lower > limit);
                let text = format!(
                    "{} to {} ({} % confidence) should be {}",
                    i.lower,
                    i.upper,
                    100.0 * i.confidence,
                    self.limits()
                );
                if holds(i.lower) && holds(i.upper) {
                    (Verdict::Pass, text)
                } else if outside {
                    (Verdict::Fail, text)
                } else {
                    insufficient(format!("{text}: a limit lies within it"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::measure::{Better, Interval};
    use ov_metrics::Metric;

    fn metric(value: Metric, interval: Option<(f64, f64)>) -> MetricValue {
        MetricValue {
            id: "m".into(),
            name: "M".into(),
            value,
            unit: None,
            better: Better::Higher,
            counts: None,
            interval: interval.map(|(lower, upper)| Interval {
                lower,
                upper,
                confidence: 0.95,
                method: "wilson".into(),
                units: 40,
            }),
            notes: Vec::new(),
        }
    }

    fn verdict(gate: &Gate, m: MetricValue) -> Verdict {
        gate.decide(Some(&[m]), 40).verdict
    }

    #[test]
    fn an_interval_across_the_limit_is_no_evidence_either_way() {
        let value = || metric(Metric::Value(0.96), Some((0.9, 0.99)));
        let mut gate = Gate {
            metric: "m".into(),
            minimum: Some(0.95),
            ..Gate::default()
        };
        assert_eq!(verdict(&gate, value()), Verdict::Pass);
        gate.basis = GateBasis::Interval;
        assert_eq!(verdict(&gate, value()), Verdict::InsufficientEvidence);
        gate.minimum = Some(0.9);
        assert_eq!(verdict(&gate, value()), Verdict::Pass);
        gate.minimum = Some(0.995);
        assert_eq!(verdict(&gate, value()), Verdict::Fail);
        gate.fewest = 41;
        assert_eq!(verdict(&gate, value()), Verdict::InsufficientEvidence);
    }

    #[test]
    fn what_is_undefined_or_missing_does_not_pass() {
        let gate = Gate {
            metric: "m".into(),
            maximum: Some(0.1),
            ..Gate::default()
        };
        let none = metric(Metric::undefined("no-positives"), None);
        assert_eq!(verdict(&gate, none), Verdict::InsufficientEvidence);
        assert_eq!(gate.decide(Some(&[]), 9).verdict, Verdict::NotApplicable);
        assert_eq!(gate.decide(None, 9).verdict, Verdict::NotApplicable);
        assert!(Gate::default().check().is_err());
    }
}
