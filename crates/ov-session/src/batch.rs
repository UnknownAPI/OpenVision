//! Lightweight batch execution: one workflow over samples of a dataset.
//!
//! [`Session::begin_batch`] compiles the workflow once and checks the
//! request; the returned [`BatchJob`] runs without the session (a frontend
//! runs it on a worker while the window stays responsive), one engine run
//! per sample through the same executor, reset between samples so nothing
//! carries over. Every sample gets one of five outcomes, kept apart:
//!
//! - **accepted** / **rejected**: the run completed and the verdict output
//!   (a `core.bool` workflow output) is valid and true / false;
//! - **classified**: the batch classifies by an outcome output instead (a
//!   `core.string` workflow output naming one of the dataset's outcome
//!   definitions: good, to clean, unknown …), the run completed and named
//!   one; "unknown" is such an outcome, not a failure;
//! - **invalid**: the run failed, the verdict is invalid, or the sample's
//!   file is gone — the inspection could not say anything about the part;
//! - **cancelled**: the batch was cancelled before or during the sample.
//!
//! Invalid is never counted as accepted, rejected or classified. Where a
//! sample has an expected classification (or expected outcome), the report
//! says whether the verdict (or outcome) agrees with it; the expectation
//! itself is never changed by a run. Counts are kept per outcome, and the
//! report holds expected against found outcomes.
//!
//! Agreement with an expected good/defective classification is one rule
//! for verdicts and outcomes: a verdict accepts or rejects; an outcome
//! accepts or rejects when its definition's `acceptance` says so, and
//! otherwise (rework, review, undecided) decides nothing and is not
//! counted as agreeing or disagreeing. `by_expected` keeps every result
//! apart against the expected class, unknown, manual review and invalid
//! included.
//!
//! Inputs other than the sample's path can be given for the whole batch
//! ([`BatchRequest::inputs`]): they take precedence over the session's run
//! inputs, which take precedence over the workflow's defaults. The
//! sample's path always comes from the dataset.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ov_core::{CancellationToken, InterfaceId, Literal, Value, VariableId, core_types};
use ov_engine::{Budget, Executor, RunOptions, RunStatus, TraceOptions, Validity};
use serde::{Deserialize, Serialize};

use crate::dataset::{Acceptance, Dataset, Expected, OutcomeDefinition, SampleId};
use crate::session::{RunRequest, Session, SessionError};

pub const BATCH_SCHEMA: &str = "openvision.batch";
/// 2: outcome classification (`outcome`, `classification`, `by_outcome`,
/// `confusion`); `verdict` is absent when the batch classifies by outcome.
/// 3: `by_expected`; outcomes agree by their acceptance; input and
/// variable overrides (`inputs`, `variables`).
pub const BATCH_SCHEMA_VERSION: u32 = 3;

/// What to run a batch on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchRequest {
    /// The `core.string` workflow input that receives each sample's path.
    pub input: InterfaceId,
    /// The `core.bool` workflow output that says accepted (true) or
    /// rejected (false); `None`: the workflow's only `core.bool` output.
    #[serde(default)]
    pub verdict: Option<InterfaceId>,
    /// The `core.string` workflow output naming each part's outcome (one of
    /// the dataset's outcome ids). Given: the batch classifies by it, and
    /// no verdict may be given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outcome: Option<InterfaceId>,
    /// The samples, in the order they run; empty: every sample.
    #[serde(default)]
    pub samples: Vec<SampleId>,
    /// Workflow inputs for every sample, decoded against their declared
    /// types: they take precedence over the session's run inputs and the
    /// workflow's defaults. Never the sample input.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<InterfaceId, Literal>>", optional)
    )]
    pub inputs: BTreeMap<InterfaceId, Literal>,
    /// Configuration variables for every sample, as for a run.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<VariableId, Literal>>", optional)
    )]
    pub variables: BTreeMap<VariableId, Literal>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    Rejected,
    /// The run completed and the outcome output named an outcome
    /// ([`SampleResult::classification`]).
    Classified,
    Invalid,
    Cancelled,
}

/// One sample of a batch.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SampleResult {
    pub sample: SampleId,
    pub name: String,
    pub outcome: Outcome,
    /// Why the inspection is invalid or cancelled.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reason: Option<String>,
    pub duration_ms: f64,
    /// The outcome id the workflow named, for a classified sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub classification: Option<String>,
    pub expected: Expected,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expected_outcome: Option<String>,
    /// Whether the verdict (or outcome) agrees with the expected classification: `None`
    /// when nothing is expected or the inspection gave no verdict.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub agrees: Option<bool>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
/// Samples per execution status. `accepted` and `rejected` count
/// verdicts and stay 0 in a batch by outcome, where every completed run is
/// `classified`; how outcomes accept or reject is in `by_outcome`,
/// `Agreement` and `BatchReport::by_expected`.
pub struct BatchCounts {
    /// Verdict `true` (batch by verdict only).
    pub accepted: u32,
    /// Verdict `false` (batch by verdict only).
    pub rejected: u32,
    /// Completed runs of a batch by outcome, whatever the outcome.
    pub classified: u32,
    pub invalid: u32,
    pub cancelled: u32,
    /// Classified samples per outcome id.
    pub by_outcome: BTreeMap<String, u32>,
}

/// Verdicts against expected classifications; samples without one, and
/// invalid or cancelled ones, are not counted here. In a batch by outcome,
/// an outcome counts as accepted or rejected by its `acceptance`; rework,
/// review and undecided outcomes are not counted here (see
/// `BatchReport::by_expected`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Agreement {
    pub good_accepted: u32,
    /// Good parts rejected (false rejects).
    pub good_rejected: u32,
    /// Defective parts accepted (escapes).
    pub defective_accepted: u32,
    pub defective_rejected: u32,
}

/// The machine-readable summary of a batch.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BatchReport {
    pub schema: String,
    pub schema_version: u32,
    pub dataset: String,
    pub workflow: String,
    pub input: InterfaceId,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub verdict: Option<InterfaceId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outcome: Option<InterfaceId>,
    /// The dataset's outcome definitions, as the batch used them.
    pub outcomes: Vec<OutcomeDefinition>,
    pub results: Vec<SampleResult>,
    pub counts: BatchCounts,
    pub agreement: Agreement,
    /// Classified samples with an expected outcome: expected id, then the
    /// id found, then how many.
    pub confusion: BTreeMap<String, BTreeMap<String, u32>>,
    /// Samples with an expected classification: `good` or `defective`,
    /// then what the batch found (`accepted`, `rejected`, an outcome id,
    /// or `invalid`), then how many. Cancelled samples are left out.
    pub by_expected: BTreeMap<String, BTreeMap<String, u32>>,
    /// The input overrides the batch ran with.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<InterfaceId, Literal>>", optional)
    )]
    pub inputs: BTreeMap<InterfaceId, Literal>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<VariableId, Literal>>", optional)
    )]
    pub variables: BTreeMap<VariableId, Literal>,
    pub duration_ms: f64,
}

/// A batch in progress, as a frontend polls it: the results so far.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BatchProgress {
    pub total: u32,
    pub results: Vec<SampleResult>,
}

/// A batch ready to run ([`Session::begin_batch`]).
pub struct BatchJob {
    executor: Executor,
    options: RunOptions,
    fixed: BTreeMap<InterfaceId, Value>,
    input: InterfaceId,
    verdict: Option<InterfaceId>,
    outcome: Option<InterfaceId>,
    outcomes: Vec<OutcomeDefinition>,
    dataset: String,
    workflow: String,
    samples: Vec<Planned>,
    inputs: BTreeMap<InterfaceId, Literal>,
    variables: BTreeMap<VariableId, Literal>,
}

/// A sample a batch will run.
struct Planned {
    id: SampleId,
    name: String,
    expected: Expected,
    expected_outcome: Option<String>,
    path: PathBuf,
}

impl Session {
    /// Prepares a batch of the current workflow over samples of `dataset`
    /// (whose manifest is in `folder`). Fails, changing nothing, when the
    /// workflow has errors, the input is not a `core.string` input, the
    /// verdict is not a `core.bool` output, or a sample is unknown. Other
    /// workflow inputs take their run inputs or defaults, as in a run.
    pub fn begin_batch(
        &self,
        dataset: &Dataset,
        folder: &Path,
        request: &BatchRequest,
        budget: Budget,
    ) -> Result<BatchJob, SessionError> {
        let workflow = self.workflow();
        let declared =
            workflow
                .inputs
                .get(&request.input)
                .ok_or_else(|| SessionError::RunInput {
                    id: request.input.clone(),
                    message: "the workflow declares no such input".into(),
                })?;
        if !declared.ty.is(&core_types::STRING) {
            return Err(SessionError::RunInput {
                id: request.input.clone(),
                message: format!(
                    "a batch gives each sample's path to a `core.string` input; this one is `{}`",
                    declared.ty
                ),
            });
        }
        let outcome = match &request.outcome {
            None => None,
            Some(id) => {
                if request.verdict.is_some() {
                    return Err(SessionError::Batch(
                        "a batch classifies either by a verdict or by an outcome output, not both"
                            .into(),
                    ));
                }
                let output = workflow.outputs.get(id).ok_or_else(|| {
                    SessionError::Batch(format!("the workflow has no output `{id}`"))
                })?;
                if !output.ty.is(&core_types::STRING) {
                    return Err(SessionError::Batch(format!(
                        "the outcome must be a `core.string` workflow output naming an outcome id; `{id}` is `{}`",
                        output.ty
                    )));
                }
                Some(id.clone())
            }
        };
        let bools: Vec<&InterfaceId> = workflow
            .outputs
            .iter()
            .filter(|(_, output)| output.ty.is(&core_types::BOOL))
            .map(|(id, _)| id)
            .collect();
        let verdict = match &request.verdict {
            _ if outcome.is_some() => None,
            Some(id) => {
                if !bools.contains(&id) {
                    return Err(SessionError::Batch(format!(
                        "the verdict must be a `core.bool` workflow output; `{id}` is not one"
                    )));
                }
                Some(id.clone())
            }
            None => match bools.as_slice() {
                [only] => Some((*only).clone()),
                [] => {
                    return Err(SessionError::Batch(
                        "the workflow has no `core.bool` output to use as the verdict".into(),
                    ));
                }
                _ => {
                    return Err(SessionError::Batch(format!(
                        "choose the verdict among the `core.bool` outputs: {}",
                        bools
                            .iter()
                            .map(|id| id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
            },
        };
        if request.inputs.contains_key(&request.input) {
            return Err(SessionError::RunInput {
                id: request.input.clone(),
                message: "a batch gives this input each sample's path; it cannot be overridden"
                    .into(),
            });
        }
        let chosen: Vec<SampleId> = if request.samples.is_empty() {
            dataset.samples.iter().map(|s| s.id.clone()).collect()
        } else {
            request.samples.clone()
        };
        let mut samples = Vec::with_capacity(chosen.len());
        for id in &chosen {
            let sample = dataset.sample(id)?;
            samples.push(Planned {
                id: id.clone(),
                name: sample.name.clone(),
                expected: sample.expected,
                expected_outcome: sample.expected_outcome.clone(),
                path: Dataset::resolve(folder, sample),
            });
        }
        let name = workflow.name.clone();
        // One ordinary run preparation: the same compiled plan, inputs,
        // variables, resources and base directory as a run of the editor.
        let (executor, mut fixed, mut options) = self.prepare_run(&RunRequest {
            inputs: request.inputs.clone(),
            variables: request.variables.clone(),
            budget,
            ..Default::default()
        })?;
        fixed.remove(&request.input);
        // A batch keeps the report small: what decides the outcome is the
        // published outputs, not the trace.
        options.trace = TraceOptions::default();
        options.progress = None;
        Ok(BatchJob {
            executor,
            options,
            fixed,
            input: request.input.clone(),
            verdict,
            outcome,
            outcomes: dataset.outcomes_in_order().into_iter().cloned().collect(),
            dataset: dataset.name.clone(),
            workflow: name,
            samples,
            inputs: request.inputs.clone(),
            variables: request.variables.clone(),
        })
    }
}

impl BatchJob {
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Runs every sample in order. `cancel` stops the sample in progress
    /// and the rest are reported cancelled. `progress` sees each result as
    /// soon as it exists.
    pub fn execute(
        mut self,
        cancel: &CancellationToken,
        mut progress: impl FnMut(&SampleResult),
    ) -> BatchReport {
        let started = Instant::now();
        let mut results = Vec::with_capacity(self.samples.len());
        let samples = std::mem::take(&mut self.samples);
        for planned in samples {
            let result = if cancel.is_cancelled() {
                SampleResult {
                    sample: planned.id,
                    name: planned.name,
                    outcome: Outcome::Cancelled,
                    reason: Some("the batch was cancelled".into()),
                    duration_ms: 0.0,
                    classification: None,
                    expected: planned.expected,
                    expected_outcome: planned.expected_outcome,
                    agrees: None,
                }
            } else {
                self.run_one(planned, cancel)
            };
            progress(&result);
            results.push(result);
        }
        let mut counts = BatchCounts::default();
        let mut agreement = Agreement::default();
        let mut confusion: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
        let mut by_expected: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
        for result in &results {
            let class = match result.expected {
                Expected::Good => Some("good"),
                Expected::Defective => Some("defective"),
                Expected::Unknown => None,
            };
            let found = match result.outcome {
                Outcome::Accepted => Some("accepted"),
                Outcome::Rejected => Some("rejected"),
                Outcome::Classified => result.classification.as_deref(),
                Outcome::Invalid => Some("invalid"),
                Outcome::Cancelled => None,
            };
            if let (Some(class), Some(found)) = (class, found) {
                *by_expected
                    .entry(class.to_owned())
                    .or_default()
                    .entry(found.to_owned())
                    .or_default() += 1;
            }
            if let (Some(found), Outcome::Classified) = (&result.classification, result.outcome) {
                *counts.by_outcome.entry(found.clone()).or_default() += 1;
                if let Some(expected) = &result.expected_outcome {
                    *confusion
                        .entry(expected.clone())
                        .or_default()
                        .entry(found.clone())
                        .or_default() += 1;
                }
            }
            match result.outcome {
                Outcome::Accepted => counts.accepted += 1,
                Outcome::Rejected => counts.rejected += 1,
                Outcome::Classified => counts.classified += 1,
                Outcome::Invalid => counts.invalid += 1,
                Outcome::Cancelled => counts.cancelled += 1,
            }
            let decision = match result.outcome {
                Outcome::Classified => result
                    .classification
                    .as_deref()
                    .and_then(|id| decision(&self.outcomes, id)),
                other => Some(other),
            };
            match (result.expected, decision) {
                (Expected::Good, Some(Outcome::Accepted)) => agreement.good_accepted += 1,
                (Expected::Good, Some(Outcome::Rejected)) => agreement.good_rejected += 1,
                (Expected::Defective, Some(Outcome::Accepted)) => {
                    agreement.defective_accepted += 1;
                }
                (Expected::Defective, Some(Outcome::Rejected)) => {
                    agreement.defective_rejected += 1;
                }
                _ => {}
            }
        }
        BatchReport {
            schema: BATCH_SCHEMA.to_owned(),
            schema_version: BATCH_SCHEMA_VERSION,
            dataset: self.dataset,
            workflow: self.workflow,
            input: self.input,
            verdict: self.verdict,
            outcome: self.outcome,
            outcomes: self.outcomes,
            results,
            counts,
            agreement,
            confusion,
            by_expected,
            inputs: self.inputs,
            variables: self.variables,
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        }
    }

    fn run_one(&mut self, planned: Planned, cancel: &CancellationToken) -> SampleResult {
        let Planned {
            id: sample,
            name,
            expected,
            expected_outcome,
            path,
        } = planned;
        let path = path.as_path();
        let started = Instant::now();
        let classifying = self.outcome.is_some();
        let outcomes = self.outcomes.clone();
        let finish_classified =
            |outcome: Outcome, reason: Option<String>, found: Option<String>| {
                let agrees = if classifying {
                    match (&expected_outcome, &found, expected) {
                        (Some(wanted), Some(found), _) => Some(wanted == found),
                        // Without an expected outcome, an outcome that
                        // accepts or rejects is compared with the expected
                        // class; one that decides nothing is not.
                        (None, Some(found), Expected::Good | Expected::Defective) => {
                            decision(&outcomes, found).map(|d| {
                                d == if expected == Expected::Good {
                                    Outcome::Accepted
                                } else {
                                    Outcome::Rejected
                                }
                            })
                        }
                        _ => None,
                    }
                } else {
                    match (expected, outcome) {
                        (Expected::Unknown, _) | (_, Outcome::Invalid | Outcome::Cancelled) => None,
                        (Expected::Good, verdict) => Some(verdict == Outcome::Accepted),
                        (Expected::Defective, verdict) => Some(verdict == Outcome::Rejected),
                    }
                };
                SampleResult {
                    sample: sample.clone(),
                    name: name.clone(),
                    outcome,
                    reason,
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    classification: found,
                    expected,
                    expected_outcome: expected_outcome.clone(),
                    agrees,
                }
            };
        let finish =
            |outcome: Outcome, reason: Option<String>| finish_classified(outcome, reason, None);
        if !path.is_file() {
            return finish(
                Outcome::Invalid,
                Some(format!("the file {} is missing", path.display())),
            );
        }
        let mut inputs = self.fixed.clone();
        inputs.insert(
            self.input.clone(),
            Value::from(path.to_string_lossy().as_ref()),
        );
        let mut options = self.options.clone();
        options.cancel = cancel.clone();
        // Each sample starts from freshly created nodes: no state carries
        // over from the sample before.
        self.executor.reset();
        let report = self.executor.run(&inputs, &options);
        if report.status == RunStatus::Cancelled {
            return finish(Outcome::Cancelled, Some("the batch was cancelled".into()));
        }
        let decisive = self.outcome.as_ref().or(self.verdict.as_ref());
        let verdict = decisive.and_then(|id| report.outputs.get(id));
        let failure = || {
            report
                .nodes
                .iter()
                .find_map(|node| {
                    node.error.as_ref().map(|e| match &e.code {
                        Some(code) => format!("{} ({code}): {}", node.node, e.message),
                        None => format!("{}: {}", node.node, e.message),
                    })
                })
                .or_else(|| report.diagnostics.first().map(|d| d.message.clone()))
        };
        match verdict {
            _ if report.status == RunStatus::Failed => finish(
                Outcome::Invalid,
                Some(failure().unwrap_or_else(|| "the run failed".into())),
            ),
            Some(published) if classifying => match (&published.validity, &published.value) {
                (Validity::Valid, Some(Value::String(found))) => {
                    let found = found.to_string();
                    if !self.outcomes.is_empty() && !self.outcomes.iter().any(|o| o.id == found) {
                        finish(
                            Outcome::Invalid,
                            Some(format!(
                                "the workflow named the outcome `{found}`, which the dataset does not define"
                            )),
                        )
                    } else {
                        finish_classified(Outcome::Classified, None, Some(found))
                    }
                }
                (Validity::Invalid { reason }, _) => finish(Outcome::Invalid, Some(reason.clone())),
                _ => finish(Outcome::Invalid, Some("the outcome is not a string".into())),
            },
            Some(published) => match (&published.validity, &published.value) {
                (Validity::Valid, Some(Value::Bool(true))) => finish(Outcome::Accepted, None),
                (Validity::Valid, Some(Value::Bool(false))) => finish(Outcome::Rejected, None),
                (Validity::Invalid { reason }, _) => finish(Outcome::Invalid, Some(reason.clone())),
                _ => finish(
                    Outcome::Invalid,
                    Some("the verdict is not a boolean".into()),
                ),
            },
            None => finish(
                Outcome::Invalid,
                Some(if classifying {
                    "the outcome was not published".into()
                } else {
                    "the verdict was not published".into()
                }),
            ),
        }
    }
}

/// What outcome `id` decides about a part: accepted or rejected by its
/// definition's acceptance; `None` for rework, review, undecided or an
/// outcome the dataset does not define.
fn decision(outcomes: &[OutcomeDefinition], id: &str) -> Option<Outcome> {
    match outcomes.iter().find(|o| o.id == id)?.acceptance {
        Acceptance::Accept => Some(Outcome::Accepted),
        Acceptance::Reject => Some(Outcome::Rejected),
        Acceptance::Rework | Acceptance::Review | Acceptance::Undecided => None,
    }
}
