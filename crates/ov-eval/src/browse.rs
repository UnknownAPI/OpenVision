//! From a number back to the samples it is made of: pages of results, and
//! one result with everything that is known about it.

use ov_core::data::{Acceptance, Annotation, Sample, SampleId};
use ov_data::{Dataset, Result, error};
use serde::{Deserialize, Serialize};

use crate::evidence::{Evidence, RunState, SampleResult};
use crate::measure::defective;
use crate::study::Study;

/// The most results of one page.
pub const MAX_RESULTS: u32 = 1000;

/// What a listed result has to be like. All that are given must hold.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResultFilter {
    /// The run ended so.
    State {
        state: RunState,
    },
    /// The run gave no valid result.
    Invalid,
    /// It is labelled so; without a class: not labelled.
    Expected {
        class: Option<String>,
    },
    /// It was said to be so; without a class: nothing was said.
    Predicted {
        class: Option<String>,
    },
    /// A cell of the table of acceptance.
    Accepted {
        expected: Option<Acceptance>,
        predicted: Option<Acceptance>,
    },
    WrongLabel,
    /// A defective part that was accepted.
    FalseAcceptance,
    /// A good part that was rejected or sent to rework.
    FalseRejection,
    /// Neither accepted nor rejected nor reworked.
    Undecided,
    /// Something there was not found.
    Missed,
    /// Something found is not there.
    FalseFinding,
    WrongText,
    /// A measurement is off by at least this, in the unit of its reference.
    MeasurementError {
        class: String,
        at_least: f64,
    },
    /// A reference without a measurement.
    NotMeasured,
    /// The system decided against the reference.
    WrongDecision,
    ScoreBetween {
        lower: f64,
        upper: f64,
    },
    Partition {
        partition: String,
    },
    Group {
        group: String,
    },
    /// These samples.
    Samples {
        samples: Vec<SampleId>,
    },
}

fn held_back(a: Option<Acceptance>) -> bool {
    matches!(a, Some(Acceptance::Reject | Acceptance::Rework))
}

impl ResultFilter {
    /// The results that keep a number of a summary from being perfect, where
    /// one filter says exactly which they are. A number per class has none: no
    /// filter here asks for one class and how it was found.
    pub fn behind(metric: &str) -> Option<Self> {
        Some(match metric {
            "acceptance.false_acceptance" | "acceptance.false_acceptance_decided" => {
                Self::FalseAcceptance
            }
            "acceptance.false_rejection" | "acceptance.false_rejection_decided" => {
                Self::FalseRejection
            }
            "labels.accuracy" | "labels.exact_match" => Self::WrongLabel,
            "objects.recall" | "areas.region_recall" => Self::Missed,
            "objects.precision" | "objects.false_per_image" | "areas.false_regions_per_image" => {
                Self::FalseFinding
            }
            "text.exact" | "text.character_error_rate" => Self::WrongText,
            "execution.invalid" => Self::Invalid,
            _ => return None,
        })
    }

    pub fn holds(&self, e: &Evidence) -> bool {
        let one = |set: &std::collections::BTreeSet<String>, class: &Option<String>| match class {
            Some(c) => set.contains(c),
            None => set.is_empty(),
        };
        match self {
            Self::State { state } => e.state == *state,
            Self::Invalid => e.state != RunState::Valid,
            Self::Expected { class } => one(&e.expected, class),
            Self::Predicted { class } => one(&e.predicted, class),
            Self::Accepted {
                expected,
                predicted,
            } => e.expected_acceptance == *expected && e.predicted_acceptance == *predicted,
            Self::WrongLabel => !e.expected.is_empty() && e.expected != e.predicted,
            Self::FalseAcceptance => {
                defective(e) == Some(true) && e.predicted_acceptance == Some(Acceptance::Accept)
            }
            Self::FalseRejection => {
                defective(e) == Some(false) && held_back(e.predicted_acceptance)
            }
            Self::Undecided => {
                !held_back(e.predicted_acceptance)
                    && e.predicted_acceptance != Some(Acceptance::Accept)
            }
            Self::Missed => {
                e.objects.as_ref().is_some_and(|o| o.missed > 0)
                    || e.areas.as_ref().is_some_and(|a| a.regions_seen < a.regions)
            }
            Self::FalseFinding => {
                e.objects.as_ref().is_some_and(|o| o.false_found > 0)
                    || e.areas.as_ref().is_some_and(|a| a.false_regions > 0)
            }
            Self::WrongText => e.texts.iter().any(|t| t.reference != t.read),
            Self::MeasurementError { class, at_least } => e
                .measurements
                .iter()
                .filter(|m| &m.class == class)
                .filter_map(|m| Some((m.measured? - m.reference?).abs()))
                .any(|v| v >= *at_least),
            Self::NotMeasured => e.measurements.iter().any(|m| m.measured.is_none()),
            Self::WrongDecision => e.measurements.iter().any(|m| {
                use ov_metrics::conformity::ConformityDecision::{Fail, Pass};
                crate::measure::conformity_of(m).is_some_and(|c| {
                    matches!(
                        (c.conforming, c.decision),
                        (Some(true), Fail) | (Some(false), Pass)
                    )
                })
            }),
            Self::ScoreBetween { lower, upper } => {
                e.score.is_some_and(|s| s >= *lower && s <= *upper)
            }
            Self::Partition { partition } => e.partition.as_ref() == Some(partition),
            Self::Group { group } => &e.group == group,
            Self::Samples { samples } => samples.contains(&e.sample),
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultOrder {
    #[default]
    Sample,
    /// The highest score first.
    Score,
    /// The slowest run first.
    Duration,
    /// The measurement that is off most first, as a share of its
    /// tolerance where there is one.
    MeasurementError,
    /// The least overlap of areas first.
    Overlap,
}

impl ResultOrder {
    /// What comes first has the lowest key; without one it is last.
    fn key(self, e: &Evidence) -> f64 {
        match self {
            Self::Sample => Some(0.0),
            Self::Score => e.score.map(|s| -s),
            Self::Duration => e.duration_ms.map(|d| -d),
            Self::MeasurementError => e
                .measurements
                .iter()
                .filter_map(|m| {
                    let off = (m.measured? - m.reference?).abs();
                    let width = m.lower.zip(m.upper).map(|(a, b)| b - a);
                    Some(-off / width.filter(|w| *w > 0.0).unwrap_or(1.0))
                })
                .reduce(f64::min),
            Self::Overlap => e.areas.as_ref().and_then(|a| {
                let overlaps = a.classes.values().filter_map(|c| c.iou().value());
                overlaps.reduce(f64::min)
            }),
        }
        .unwrap_or(f64::INFINITY)
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResultRequest {
    /// Which condition, from 0.
    pub level: u32,
    pub filters: Vec<ResultFilter>,
    pub order: ResultOrder,
    pub offset: u32,
    pub limit: u32,
}

impl Default for ResultRequest {
    fn default() -> Self {
        Self {
            level: 0,
            filters: Vec::new(),
            order: ResultOrder::Sample,
            offset: 0,
            limit: 100,
        }
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResultPage {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    /// Without the counts of their pixels.
    pub results: Vec<Evidence>,
}

/// One result with what it was compared with.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResultDetail {
    pub sample: Sample,
    pub result: SampleResult,
    pub evidence: Evidence,
    /// The ground truth on the image as it was inspected.
    pub truth: Vec<Annotation>,
    /// Size of that image.
    pub width: u32,
    pub height: u32,
}

impl Study {
    pub fn page(&self, request: &ResultRequest) -> Result<ResultPage> {
        let mut found: Vec<Evidence> = self
            .evidence()?
            .into_iter()
            .filter(|e| e.level == request.level && request.filters.iter().all(|f| f.holds(e)))
            .collect();
        found.sort_by(|a, b| {
            let key = |e| request.order.key(e);
            key(a).total_cmp(&key(b)).then(a.sample.cmp(&b.sample))
        });
        Ok(ResultPage {
            total: found.len() as u64,
            results: found
                .into_iter()
                .skip(request.offset as usize)
                .take(request.limit.min(MAX_RESULTS) as usize)
                .map(|e| Evidence { pixels: None, ..e })
                .collect(),
        })
    }

    pub fn detail(&self, dataset: &Dataset, sample: &SampleId, level: u32) -> Result<ResultDetail> {
        let Some(mut result) = self.results_of(sample)?.remove(&(sample.clone(), level)) else {
            return error(
                "unknown-result",
                format!("the study has no result for `{sample}` under condition {level}"),
            );
        };
        let snapshot = self.snapshot(dataset)?;
        let sample = snapshot.get(sample)?;
        let judge = self.judge(dataset.registry(), &snapshot);
        let visible = self
            .record()
            .definition
            .all_levels()
            .get(level as usize)
            .map_or(0.25, |l| l.recipe.minimum_visible());
        let (truth, _) = judge.truth(&sample, result.variation.as_ref(), visible)?;
        let (width, height) = judge.size(&sample, result.variation.as_ref());
        let group = crate::study::group_of(&sample);
        let mut evidence = judge.compare(&sample, group, &result, visible)?;
        evidence.pixels = None;
        result.pixels = None;
        Ok(ResultDetail {
            sample: (*sample).clone(),
            result,
            evidence,
            truth,
            width,
            height,
        })
    }
}
