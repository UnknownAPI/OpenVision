//! Lightweight batch execution: one workflow over samples of a dataset.
//!
//! [`Session::begin_batch`] compiles the workflow once and checks the
//! request; the returned [`BatchJob`] runs without the session (a frontend
//! runs it on a worker while the window stays responsive), one engine run
//! per sample through the same executor, reset between samples so nothing
//! carries over. Every sample gets one of four outcomes, kept apart:
//!
//! - **accepted** / **rejected**: the run completed and the verdict output
//!   (a `core.bool` workflow output) is valid and true / false;
//! - **invalid**: the run failed, the verdict is invalid, or the sample's
//!   file is gone — the inspection could not say anything about the part;
//! - **cancelled**: the batch was cancelled before or during the sample.
//!
//! Invalid is never counted as accepted or rejected. Where a sample has an
//! expected classification, the report says whether the verdict agrees
//! with it; the expectation itself is never changed by a run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ov_core::{CancellationToken, InterfaceId, Value, core_types};
use ov_engine::{Budget, Executor, RunOptions, RunStatus, TraceOptions, Validity};
use serde::{Deserialize, Serialize};

use crate::dataset::{Dataset, Expected, SampleId};
use crate::session::{RunRequest, Session, SessionError};

pub const BATCH_SCHEMA: &str = "openvision.batch";
pub const BATCH_SCHEMA_VERSION: u32 = 1;

/// What to run a batch on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchRequest {
    /// The `core.string` workflow input that receives each sample's path.
    pub input: InterfaceId,
    /// The `core.bool` workflow output that says accepted (true) or
    /// rejected (false); `None`: the workflow's only `core.bool` output.
    #[serde(default)]
    pub verdict: Option<InterfaceId>,
    /// The samples, in the order they run; empty: every sample.
    #[serde(default)]
    pub samples: Vec<SampleId>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    Rejected,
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
    pub expected: Expected,
    /// Whether the verdict agrees with the expected classification: `None`
    /// when nothing is expected or the inspection gave no verdict.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub agrees: Option<bool>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BatchCounts {
    pub accepted: u32,
    pub rejected: u32,
    pub invalid: u32,
    pub cancelled: u32,
}

/// Verdicts against expected classifications; samples without one, and
/// invalid or cancelled ones, are not counted here.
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
    pub verdict: InterfaceId,
    pub results: Vec<SampleResult>,
    pub counts: BatchCounts,
    pub agreement: Agreement,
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
    verdict: InterfaceId,
    dataset: String,
    workflow: String,
    samples: Vec<(SampleId, String, Expected, PathBuf)>,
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
        let bools: Vec<&InterfaceId> = workflow
            .outputs
            .iter()
            .filter(|(_, output)| output.ty.is(&core_types::BOOL))
            .map(|(id, _)| id)
            .collect();
        let verdict = match &request.verdict {
            Some(id) => {
                if !bools.contains(&id) {
                    return Err(SessionError::Batch(format!(
                        "the verdict must be a `core.bool` workflow output; `{id}` is not one"
                    )));
                }
                id.clone()
            }
            None => match bools.as_slice() {
                [only] => (*only).clone(),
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
        let chosen: Vec<SampleId> = if request.samples.is_empty() {
            dataset.samples.iter().map(|s| s.id.clone()).collect()
        } else {
            request.samples.clone()
        };
        let mut samples = Vec::with_capacity(chosen.len());
        for id in &chosen {
            let sample = dataset.sample(id)?;
            samples.push((
                id.clone(),
                sample.name.clone(),
                sample.expected,
                Dataset::resolve(folder, sample),
            ));
        }
        let name = workflow.name.clone();
        // One ordinary run preparation: the same compiled plan, inputs,
        // variables, resources and base directory as a run of the editor.
        let (executor, mut fixed, mut options) = self.prepare_run(&RunRequest {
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
            dataset: dataset.name.clone(),
            workflow: name,
            samples,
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
        for (id, name, expected, path) in samples {
            let result = if cancel.is_cancelled() {
                SampleResult {
                    sample: id,
                    name,
                    outcome: Outcome::Cancelled,
                    reason: Some("the batch was cancelled".into()),
                    duration_ms: 0.0,
                    expected,
                    agrees: None,
                }
            } else {
                self.run_one(id, name, expected, &path, cancel)
            };
            progress(&result);
            results.push(result);
        }
        let mut counts = BatchCounts::default();
        let mut agreement = Agreement::default();
        for result in &results {
            match result.outcome {
                Outcome::Accepted => counts.accepted += 1,
                Outcome::Rejected => counts.rejected += 1,
                Outcome::Invalid => counts.invalid += 1,
                Outcome::Cancelled => counts.cancelled += 1,
            }
            match (result.expected, result.outcome) {
                (Expected::Good, Outcome::Accepted) => agreement.good_accepted += 1,
                (Expected::Good, Outcome::Rejected) => agreement.good_rejected += 1,
                (Expected::Defective, Outcome::Accepted) => agreement.defective_accepted += 1,
                (Expected::Defective, Outcome::Rejected) => agreement.defective_rejected += 1,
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
            results,
            counts,
            agreement,
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        }
    }

    fn run_one(
        &mut self,
        sample: SampleId,
        name: String,
        expected: Expected,
        path: &Path,
        cancel: &CancellationToken,
    ) -> SampleResult {
        let started = Instant::now();
        let finish = |outcome: Outcome, reason: Option<String>| {
            let agrees = match (expected, outcome) {
                (Expected::Unknown, _) | (_, Outcome::Invalid | Outcome::Cancelled) => None,
                (Expected::Good, verdict) => Some(verdict == Outcome::Accepted),
                (Expected::Defective, verdict) => Some(verdict == Outcome::Rejected),
            };
            SampleResult {
                sample: sample.clone(),
                name: name.clone(),
                outcome,
                reason,
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                expected,
                agrees,
            }
        };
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
        let verdict = report.outputs.get(&self.verdict);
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
                Some("the verdict was not published".into()),
            ),
        }
    }
}
