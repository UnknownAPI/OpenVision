//! Where to put a threshold. Looking is free; choosing is written down,
//! because the samples it was chosen on are no unseen data any more, and a
//! locked partition is refused.

use std::collections::BTreeMap;

use ov_core::data::{DataError, ResourceLink};
use ov_core::{InterfaceId, Literal, VariableId};
use ov_data::{Author, Dataset, Purpose, Result, Watch, WorkflowSource, error, now};
use ov_engine::VariableScope;
use ov_metrics::classification::{BinaryCounts, DefectRates};
use ov_metrics::curves::{ErrorCosts, RankedScores};
use ov_metrics::detection::{ImageObjects, PredictionFate, match_objects};
use ov_metrics::{Metric, Ratio, reason};
use ov_session::{EditCommand, Patch, ValidationPolicy};
use serde::{Deserialize, Serialize};

use crate::definition::{EvaluationOptions, Predictions};
use crate::evidence::Evidence;
use crate::measure;
use crate::study::Study;

/// The most thresholds that are tried.
const MOST_POINTS: usize = 500;

/// What a threshold is put on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case", deny_unknown_fields)]
pub enum ThresholdSubject {
    /// The score of the image: at or above it the part is defective.
    Score,
    /// The score of found things, of one class or of all: below it they do
    /// not count.
    Objects {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        class: Option<String>,
    },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThresholdRequest {
    pub subject: ThresholdSubject,
    #[serde(default)]
    pub level: u32,
    /// What the two errors cost, for the expected cost per part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub costs: Option<ErrorCosts>,
    /// Further thresholds to look at: the one in use.
    #[serde(default)]
    pub also: Vec<f64>,
}

/// What happens at one threshold.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperatingPoint {
    pub threshold: f64,
    /// Of parts for the score (positive: defective), of things for
    /// objects, which have no true negatives.
    pub counts: BinaryCounts,
    pub precision: Ratio,
    pub recall: Ratio,
    /// Defective parts accepted, of all defective; missed things, of all.
    pub false_acceptance: Ratio,
    /// Good parts rejected, of all good; undefined for things.
    pub false_rejection: Ratio,
    /// Per part, with the costs of the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cost: Option<Metric>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThresholdAnalysis {
    pub study: String,
    pub subject: ThresholdSubject,
    /// By rising threshold. Between two of them nothing changes.
    pub points: Vec<OperatingPoint>,
    /// The index of the point with the lowest cost; of several the one in
    /// the middle, which is furthest from where it gets worse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cheapest: Option<u32>,
    /// Samples per partition the numbers are from.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    pub notes: Vec<String>,
}

fn failed(e: impl ToString) -> DataError {
    DataError::new("evaluation-failed", e.to_string())
}

/// Thresholds between the scores there are, so that every one splits them
/// differently; one below and one above all.
fn candidates(mut scores: Vec<f64>, also: &[f64]) -> Vec<f64> {
    scores.sort_unstable_by(f64::total_cmp);
    scores.dedup();
    let mut all = Vec::new();
    if let (Some(low), Some(high)) = (scores.first(), scores.last()) {
        let margin = if high > low {
            (high - low) / 100.0
        } else {
            0.5
        };
        all.push(low - margin);
        all.extend(scores.windows(2).map(|w| {
            let middle = w[0] + (w[1] - w[0]) / 2.0;
            // Neighbouring numbers have nothing between them.
            if middle > w[0] { middle } else { w[1] }
        }));
        all.push(high + margin);
    }
    if all.len() > MOST_POINTS {
        let last = all.len() - 1;
        all = (0..MOST_POINTS)
            .map(|i| all[i * last / (MOST_POINTS - 1)])
            .collect();
    }
    all.extend(also);
    all.sort_unstable_by(f64::total_cmp);
    all.dedup();
    all
}

/// Looks at thresholds. Nothing is recorded and nothing changes.
pub fn thresholds(study: &Study, request: &ThresholdRequest) -> Result<ThresholdAnalysis> {
    if request.also.iter().any(|t| !t.is_finite()) {
        return error("invalid-option", "a threshold is a finite number");
    }
    let all = study.evidence()?;
    let here: Vec<&Evidence> = all.iter().filter(|e| e.level == request.level).collect();
    let options = &study.record().definition.options;
    let mut notes = Vec::new();
    let mut points = match &request.subject {
        ThresholdSubject::Score => {
            let every: Vec<usize> = (0..here.len()).collect();
            let scores = measure::scores_of(&here, &every);
            let left = here.len() - scores.len();
            if left > 0 {
                notes.push(format!(
                    "{left} samples have no score or no label that says good or defective; they \
                     are not in these numbers."
                ));
            }
            by_score(&scores, request)?
        }
        ThresholdSubject::Objects { class } => {
            by_object(&here, class.as_deref(), options, &request.also)?
        }
    };
    if points.is_empty() {
        return error("no-scores", "the study has no scores to put a threshold on");
    }
    points.sort_by(|a, b| a.threshold.total_cmp(&b.threshold));
    notes.push(
        "Numbers at a threshold chosen on these samples are too good for new ones: check it on \
         samples it was not chosen on."
            .into(),
    );
    Ok(ThresholdAnalysis {
        study: study.record().id.clone(),
        subject: request.subject.clone(),
        cheapest: cheapest(&points),
        points,
        partitions: study.record().partitions.clone(),
        notes,
    })
}

fn cheapest(points: &[OperatingPoint]) -> Option<u32> {
    let cost = |p: &OperatingPoint| p.cost.as_ref().and_then(Metric::value);
    let least = points.iter().filter_map(cost).reduce(f64::min)?;
    // Of the first run of equal ones, the middle.
    let start = points.iter().position(|p| cost(p) == Some(least))?;
    let run = points[start..]
        .iter()
        .take_while(|p| cost(p) == Some(least))
        .count();
    Some((start + run / 2) as u32)
}

fn by_score(scores: &[(f64, bool)], request: &ThresholdRequest) -> Result<Vec<OperatingPoint>> {
    let ranked = RankedScores::new(scores.iter().copied()).map_err(failed)?;
    let tried = candidates(scores.iter().map(|s| s.0).collect(), &request.also);
    let costs = request.costs.unwrap_or(ErrorCosts {
        false_acceptance: 1.0,
        false_rejection: 1.0,
        defective_share: None,
    });
    let swept = ranked.sweep(&tried, &costs).map_err(failed)?;
    Ok(swept
        .into_iter()
        .map(|p| OperatingPoint {
            threshold: p.threshold,
            counts: p.rates.counts,
            precision: p.rates.counts.precision(),
            recall: p.rates.counts.recall(),
            false_acceptance: p.rates.false_acceptance,
            false_rejection: p.rates.false_rejection,
            cost: request.costs.map(|_| p.expected_cost),
        })
        .collect())
}

fn by_object(
    evidence: &[&Evidence],
    class: Option<&str>,
    options: &EvaluationOptions,
    also: &[f64],
) -> Result<Vec<OperatingPoint>> {
    let images: Vec<_> = evidence.iter().filter_map(|e| e.objects.as_ref()).collect();
    let wanted = |c: &str| class.is_none_or(|k| k == c);
    let scores = images
        .iter()
        .flat_map(|o| &o.objects.predictions)
        .filter(|p| wanted(&p.class))
        .map(|p| p.score)
        .collect();
    let tried = candidates(scores, also);
    let mut counts = vec![BinaryCounts::default(); tried.len()];
    for image in images {
        for (threshold, sum) in tried.iter().zip(&mut counts) {
            let kept: Vec<usize> = (0..image.objects.predictions.len())
                .filter(|p| {
                    let p = &image.objects.predictions[*p];
                    wanted(&p.class) && p.score >= *threshold
                })
                .collect();
            let chosen = ImageObjects {
                predictions: kept
                    .iter()
                    .map(|p| image.objects.predictions[*p].clone())
                    .collect(),
                truths: image.objects.truths.clone(),
            };
            let most = options.objects.most_per_class.map(|n| n as usize);
            let overlap = |p: usize, t| image.overlap(kept[p], t);
            let matching = match_objects(&chosen, options.objects.minimum_overlap, most, overlap)
                .map_err(failed)?;
            for fate in &matching.predictions {
                match fate {
                    PredictionFate::Matched { .. } => sum.true_positives += 1,
                    PredictionFate::Duplicate { .. } | PredictionFate::Unmatched => {
                        sum.false_positives += 1;
                    }
                    PredictionFate::Ignored { .. } | PredictionFate::OverLimit => {}
                }
            }
            for (t, by) in chosen.truths.iter().zip(&matching.truths) {
                if wanted(&t.class) && !t.ignore && by.is_none() {
                    sum.false_negatives += 1;
                }
            }
        }
    }
    Ok(tried
        .into_iter()
        .zip(counts)
        .map(|(threshold, counts)| {
            let there = counts.true_positives + counts.false_negatives;
            OperatingPoint {
                threshold,
                counts,
                precision: counts.precision(),
                recall: counts.recall(),
                false_acceptance: Ratio::new(counts.false_negatives, there, reason::NO_POSITIVES),
                false_rejection: Ratio::new(0, 0, reason::NO_NEGATIVES),
                cost: None,
            }
        })
        .collect())
}

/// Where the chosen number goes in the workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "into", rename_all = "snake_case", deny_unknown_fields)]
pub enum ThresholdTarget {
    /// The default of a workflow input.
    Input { input: InterfaceId },
    /// The value of a constant or configuration variable.
    Variable { variable: VariableId },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChooseRequest {
    pub subject: ThresholdSubject,
    #[serde(default)]
    pub level: u32,
    pub threshold: f64,
    /// Why this one.
    pub reason: String,
    /// Without it the choice is recorded and no change of the workflow is
    /// prepared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub target: Option<ThresholdTarget>,
}

/// A threshold somebody chose, with what it was chosen on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThresholdChoice {
    pub at: String,
    pub by: Author,
    pub study: String,
    pub request: ChooseRequest,
    /// What happens there, on the samples of the study.
    pub found: OperatingPoint,
    pub dataset: ResourceLink,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// The workflow of the study, which the change is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub workflow: Option<ResourceLink>,
    /// The change, refused by a workflow that is not the one evaluated.
    /// It is applied like any patch, by whoever may change the workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
    pub patch: Option<Patch>,
    pub warnings: Vec<String>,
}

impl Study {
    /// Records a choice: the partitions of the samples are marked as used,
    /// which a locked one refuses, and the change is prepared. The workflow
    /// itself is not touched.
    pub fn choose(
        &self,
        dataset: &mut Dataset,
        request: ChooseRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<ThresholdChoice> {
        if !request.threshold.is_finite() {
            return error("invalid-option", "a threshold is a finite number");
        }
        if request.reason.trim().is_empty() {
            return error("invalid-option", "say why this threshold is chosen");
        }
        let analysis = thresholds(
            self,
            &ThresholdRequest {
                subject: request.subject.clone(),
                level: request.level,
                costs: None,
                also: vec![request.threshold],
            },
        )?;
        let found = analysis
            .points
            .into_iter()
            .find(|p| p.threshold == request.threshold);
        let Some(found) = found else {
            return error("evaluation-failed", "the threshold was not evaluated");
        };
        let (workflow, patch) = match &request.target {
            None => (None, None),
            Some(target) => self.change(dataset, target, request.threshold)?,
        };
        // Last, because it is what stays.
        let snapshot = self.snapshot(dataset)?;
        let record = self.record();
        let used = dataset.record_use(
            &snapshot,
            &record.definition.query,
            Purpose::ThresholdSelection,
            &format!("study {}", record.id),
            by,
            watch,
        )?;
        let choice = ThresholdChoice {
            at: now(),
            by: by.clone(),
            study: record.id.clone(),
            found,
            dataset: record.dataset.clone(),
            partitions: record.partitions.clone(),
            workflow,
            patch,
            warnings: used.warnings,
            request,
        };
        let mut all = self.choices()?;
        all.push(choice.clone());
        ov_data::replace(&self.folder().join("choices.json"), &ov_data::pretty(&all)?)?;
        Ok(choice)
    }

    /// The thresholds chosen with this study.
    pub fn choices(&self) -> Result<Vec<ThresholdChoice>> {
        let file = self.folder().join("choices.json");
        if file.is_file() {
            ov_data::read_json(&file)
        } else {
            Ok(Vec::new())
        }
    }

    fn change(
        &self,
        dataset: &Dataset,
        target: &ThresholdTarget,
        threshold: f64,
    ) -> Result<(Option<ResourceLink>, Option<Patch>)> {
        let Predictions::Workflow { path, .. } = &self.record().definition.predictions else {
            return error(
                "invalid-option",
                "the predictions come from a file; there is no workflow to change",
            );
        };
        // As it was evaluated, whatever became of the file.
        let source = WorkflowSource::load(&self.folder().join("workflow.json"))?;
        let workflow = &source.workflow;
        let literal = |whole: bool| -> Result<Literal> {
            if whole {
                if threshold.fract() != 0.0 {
                    return error(
                        "invalid-option",
                        format!("{threshold} does not fit a whole number"),
                    );
                }
                return Ok(Literal::Int(threshold as i64));
            }
            Ok(Literal::Float(threshold))
        };
        let whole = |ty: &ov_core::Type| ty.is(&ov_core::core_types::INT);
        let command = match target {
            ThresholdTarget::Input { input: id } => {
                let Some(input) = workflow.inputs.get(id) else {
                    return error("unknown-input", format!("the workflow has no input `{id}`"));
                };
                let mut input = input.clone();
                input.default = Some(literal(whole(&input.ty))?);
                EditCommand::SetWorkflowInput {
                    id: id.clone(),
                    input,
                }
            }
            ThresholdTarget::Variable { variable: id } => {
                let found = workflow.variables.get(id).filter(|v| {
                    matches!(
                        v.scope,
                        VariableScope::Constant | VariableScope::Configuration
                    )
                });
                let Some(variable) = found else {
                    return error(
                        "unknown-variable",
                        format!("the workflow has no constant or configuration variable `{id}`"),
                    );
                };
                let mut variable = variable.clone();
                variable.value = Some(literal(whole(&variable.ty))?);
                EditCommand::SetVariable {
                    id: id.clone(),
                    variable,
                }
            }
        };
        let mut patch = Patch::of(ValidationPolicy::Executable, &[command]);
        patch.expected_content_hash = Some(
            ov_engine::content_hash(workflow)
                .map_err(|e| DataError::new("invalid-workflow", e.to_string()))?,
        );
        patch.description = format!(
            "Threshold {threshold} chosen with study {} of dataset `{}`",
            self.record().id,
            dataset.id()
        );
        let mut link = source.link;
        link.path = Some(path.clone());
        Ok((Some(link), Some(patch)))
    }
}

/// Rates of a score's operating point as a defect decision.
impl From<&OperatingPoint> for DefectRates {
    fn from(p: &OperatingPoint) -> Self {
        p.counts.into()
    }
}
