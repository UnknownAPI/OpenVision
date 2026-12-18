//! The numbers of a study: metrics with intervals, what they are made of,
//! and the gates.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{Acceptance, DataError, MetricResult};
use ov_data::Result;
use ov_metrics::classification::{
    ClassPrediction, ClassificationReport, ConfusionMatrix, MultilabelItem, MultilabelReport,
    multilabel_report,
};
use ov_metrics::conformity::{ConformityReport, conformity_report};
use ov_metrics::curves::{
    BinnedMetric, BinnedScores, PrecisionRecallPoint, RankedScores, RocPoint, ScoreHistograms,
    score_histograms,
};
use ov_metrics::detection::{DetectionReport, ImageObjects, evaluate_detection};
use ov_metrics::keypoints::{KeypointReport, keypoint_report};
use ov_metrics::{Metric, MetricsError};
use serde::{Deserialize, Serialize};

use crate::definition::StudyDefinition;
use crate::evidence::{Evidence, RunState};
use crate::gate::{Gate, GateResult};
use crate::measure::{self, Better, MetricValue};

/// Points of a curve that are kept.
const CURVE: usize = 500;
const HISTOGRAM: usize = 50;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StudySummary {
    pub levels: Vec<LevelSummary>,
    pub gates: Vec<GateResult>,
}

/// What was found under one condition.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelSummary {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Samples that are independent of each other: groups count once, and
    /// changed images are no further samples.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub independent: u64,
    #[cfg_attr(
        feature = "ts",
        ts(type = "Partial<Record<import('./RunState').RunState, number>>")
    )]
    pub states: BTreeMap<RunState, u64>,
    /// What went wrong, by code.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub problems: BTreeMap<String, u64>,
    /// Ground truth the condition made unusable, by reason.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>", optional))]
    pub left_out: BTreeMap<String, u64>,
    pub metrics: Vec<MetricValue>,
    pub details: Details,
    /// What makes the metrics doubtful, said before anyone reads them: a
    /// workflow that predicts one class for every sample, for instance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub cautions: Vec<String>,
}

/// What stands behind the metrics.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    /// One label per sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub confusion: Option<ConfusionMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub classification: Option<ClassificationReport>,
    /// Any number of labels per sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub multilabel: Option<MultilabelReport>,
    /// What parts were treated as, by what they should be treated as;
    /// `none` where nothing says so.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(type = "Record<string, Record<string, number>>", optional)
    )]
    pub acceptance: BTreeMap<String, BTreeMap<String, u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scores: Option<ScoreDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixels: Option<PixelDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub detection: Option<DetectionReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub landmarks: Option<KeypointReport>,
    /// By class and quantity.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ConformityReport>>", optional)
    )]
    pub conformity: BTreeMap<String, ConformityReport>,
}

/// The scores of the images: those of good and of defective parts.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoreDetails {
    /// Classes `good` and `defective`. Left out when all scores are equal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub histograms: Option<ScoreHistograms>,
    pub roc: Vec<RocPoint>,
    pub precision_recall: Vec<PrecisionRecallPoint>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PixelDetails {
    /// With the most the bins can be off.
    pub auroc: BinnedMetric,
    pub average_precision: BinnedMetric,
    pub scores: BinnedScores,
}

fn failed(e: MetricsError) -> DataError {
    DataError::new("evaluation-failed", e.to_string())
}

impl StudySummary {
    pub fn level(&self, name: Option<&str>) -> Option<&LevelSummary> {
        match name {
            None => self.levels.first(),
            Some(name) => self.levels.iter().find(|l| l.name == name),
        }
    }

    /// Compares the metrics with the limits.
    pub fn decide(&mut self, gates: &[Gate]) {
        self.gates = gates
            .iter()
            .map(|g| {
                let level = self.level(g.level.as_deref());
                g.decide(
                    level.map(|l| l.metrics.as_slice()),
                    level.map_or(0, |l| l.independent),
                )
            })
            .collect();
    }
}

impl LevelSummary {
    pub fn metric(&self, id: &str) -> Option<&MetricValue> {
        self.metrics.iter().find(|m| m.id == id)
    }

    pub(crate) fn add_contributed(&mut self, id: &str, name: &str, made: Vec<MetricResult>) {
        for m in made {
            self.metrics.push(MetricValue {
                id: if m.name.is_empty() {
                    id.to_owned()
                } else {
                    format!("{id}.{}", m.name)
                },
                name: if m.name.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}: {}", m.name)
                },
                value: match (m.value.filter(|v| v.is_finite()), m.undefined) {
                    (Some(v), _) => Metric::Value(v),
                    (None, why) => Metric::Undefined(why.unwrap_or_else(|| "not-defined".into())),
                },
                unit: m.unit,
                better: Better::Neither,
                counts: None,
                interval: None,
                notes: vec![format!("Computed from {} cases by an extension.", m.count)],
            });
        }
    }
}

/// Makes the summary from the evidence; the order of it does not matter.
pub fn summarise(definition: &StudyDefinition, evidence: &[Evidence]) -> Result<StudySummary> {
    let mut summary = StudySummary::default();
    for (number, level) in definition.all_levels().iter().enumerate() {
        let here: Vec<&Evidence> = evidence
            .iter()
            .filter(|e| e.level as usize == number)
            .collect();
        let groups = measure::groups(&here);
        let options = &definition.options;
        let metrics = measure::measures(&here, options)
            .iter()
            .map(|m| measure::value(m, &groups, &options.confidence))
            .collect();
        let mut of = LevelSummary {
            name: level.name.clone(),
            value: level.value,
            samples: here.len() as u64,
            independent: groups.len() as u64,
            metrics,
            details: details(definition, &here)?,
            ..LevelSummary::default()
        };
        of.cautions = cautions(&of.details);
        for e in &here {
            *of.states.entry(e.state).or_default() += 1;
            for code in &e.problems {
                *of.problems.entry(code.clone()).or_default() += 1;
            }
            for (_, why) in &e.left_out {
                *of.left_out.entry(why.clone()).or_default() += 1;
            }
        }
        summary.levels.push(of);
    }
    summary.decide(&definition.gates);
    Ok(summary)
}

pub(crate) fn acceptance_name(a: Option<Acceptance>) -> &'static str {
    match a {
        None => "none",
        Some(Acceptance::Accept) => "accept",
        Some(Acceptance::Reject) => "reject",
        Some(Acceptance::Review) => "review",
        Some(Acceptance::Rework) => "rework",
        Some(Acceptance::Undecided) => "undecided",
    }
}

/// One class predicted for every sample of a study with several true
/// classes: the metrics then describe the set-up more than the inspection
/// (outputs that become annotations of one fixed class, or a workflow that
/// does not tell the classes apart).
fn cautions(details: &Details) -> Vec<String> {
    let Some(m) = &details.confusion else {
        return vec![];
    };
    let truths = m
        .counts
        .iter()
        .filter(|(_, row)| row.values().sum::<u64>() > 0)
        .count();
    let mut predicted: BTreeMap<&str, u64> = BTreeMap::new();
    for row in m.counts.values() {
        for (class, n) in row {
            *predicted.entry(class.as_str()).or_default() += n;
        }
    }
    let total: u64 = predicted.values().sum();
    match predicted.iter().find(|(_, n)| **n == total) {
        Some((class, _)) if truths > 1 && total >= 10 => vec![format!(
            "every one of the {total} samples was predicted `{class}`: the workflow does not tell \
             the classes apart, or its outputs become annotations of one fixed class (check \
             `becomes`: a text output naming the class needs no `class`)"
        )],
        _ => vec![],
    }
}

fn details(definition: &StudyDefinition, evidence: &[&Evidence]) -> Result<Details> {
    let options = &definition.options;
    let mut out = Details::default();
    let classes: BTreeSet<String> = evidence
        .iter()
        .flat_map(|e| e.expected.iter().chain(&e.predicted))
        .cloned()
        .collect();
    if measure::has_labels(evidence) {
        if measure::single_label(evidence) {
            let known = classes
                .into_iter()
                .filter(|c| !options.abstentions.contains(c));
            let mut matrix = ConfusionMatrix::new(known);
            for e in evidence {
                let said = match e.predicted.first() {
                    _ if e.state != RunState::Valid => ClassPrediction::Invalid,
                    Some(c) if !options.abstentions.contains(c) => {
                        ClassPrediction::Class(c.clone())
                    }
                    _ => ClassPrediction::Abstained,
                };
                matrix.add(e.expected.first().map(String::as_str), &said);
            }
            out.classification = Some(matrix.report());
            out.confusion = Some(matrix);
        } else {
            let items: Vec<MultilabelItem> = evidence
                .iter()
                .filter(|e| !e.expected.is_empty())
                .map(|e| MultilabelItem {
                    truth: e.expected.clone(),
                    prediction: e.predicted.clone(),
                })
                .collect();
            out.multilabel = Some(multilabel_report(classes, &items));
        }
    }
    if measure::has_acceptance(evidence) {
        for e in evidence {
            let expected = acceptance_name(e.expected_acceptance);
            let said = acceptance_name(e.predicted_acceptance);
            *out.acceptance
                .entry(expected.into())
                .or_default()
                .entry(said.into())
                .or_default() += 1;
        }
    }
    let all: Vec<usize> = (0..evidence.len()).collect();
    let scores = measure::scores_of(evidence, &all);
    if !scores.is_empty() {
        let ranked = RankedScores::new(scores.iter().copied()).map_err(failed)?;
        let (low, high) = scores
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (s, _)| {
                (a.min(*s), b.max(*s))
            });
        let named = scores
            .iter()
            .map(|(s, bad)| (if *bad { "defective" } else { "good" }, *s));
        out.scores = Some(ScoreDetails {
            histograms: (high > low)
                .then(|| score_histograms(named, low, high, HISTOGRAM))
                .transpose()
                .map_err(failed)?,
            roc: ranked.roc_curve(CURVE),
            precision_recall: ranked.precision_recall_curve(CURVE),
        });
    }
    if let Some(scores) = measure::merged_pixels(evidence, &all) {
        out.pixels = Some(PixelDetails {
            auroc: scores.auroc(),
            average_precision: scores.average_precision(),
            scores,
        });
    }
    let objects: Vec<_> = evidence.iter().filter_map(|e| e.objects.as_ref()).collect();
    if !objects.is_empty() && !options.objects.overlaps.is_empty() {
        let images: Vec<ImageObjects> = objects.iter().map(|o| o.objects.clone()).collect();
        let report = evaluate_detection(&images, &options.objects.detection(), |i, p, t| {
            objects[i].overlap(p, t)
        });
        out.detection = Some(report.map_err(failed)?);
    }
    let landmarks: Vec<_> = evidence
        .iter()
        .flat_map(|e| e.landmarks.iter().cloned())
        .collect();
    if !landmarks.is_empty() {
        let o = &options.landmarks;
        let report = keypoint_report(&landmarks, o.threshold, o.include_occluded);
        out.landmarks = Some(report.map_err(failed)?);
    }
    for (class, quantity, unit) in measure::measured_kinds(evidence) {
        let cases: Vec<_> = evidence
            .iter()
            .flat_map(|e| &e.measurements)
            .filter(|m| m.class == class && m.quantity == quantity && m.unit == unit)
            .filter_map(measure::conformity_of)
            .collect();
        if !cases.is_empty() {
            out.conformity
                .insert(format!("{class}.{quantity}"), conformity_report(&cases));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod caution_tests {
    use super::*;
    use ov_metrics::classification::{ClassPrediction, ConfusionMatrix};

    fn details(pairs: &[(&str, &str)]) -> Details {
        let mut m = ConfusionMatrix::new(["good".to_owned(), "defective".to_owned()]);
        for (truth, said) in pairs {
            m.add(Some(truth), &ClassPrediction::Class((*said).to_owned()));
        }
        Details {
            confusion: Some(m),
            ..Details::default()
        }
    }

    #[test]
    fn one_class_predicted_for_every_sample_is_said_before_the_metrics_are_read() {
        let all_defective: Vec<(&str, &str)> = (0..12)
            .map(|i| (if i % 3 == 0 { "defective" } else { "good" }, "defective"))
            .collect();
        let c = cautions(&details(&all_defective));
        assert_eq!(c.len(), 1);
        assert!(
            c[0].contains("every one of the 12 samples was predicted `defective`"),
            "{c:?}"
        );
        // A workflow that tells them apart, or too few samples: nothing to say.
        let mixed: Vec<(&str, &str)> = (0..12)
            .map(|i| {
                if i % 3 == 0 {
                    ("defective", "defective")
                } else {
                    ("good", "good")
                }
            })
            .collect();
        assert!(cautions(&details(&mixed)).is_empty());
        assert!(cautions(&details(&all_defective[..5])).is_empty());
    }
}
