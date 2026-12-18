//! A workflow run on the samples a query finds, to look at what it gives:
//! each sample's outputs in brief, failures with their reasons, and per
//! output what the samples have in common. Nothing is compared with ground
//! truth (that is a study) and nothing is changed.

use std::collections::BTreeMap;

use ov_core::data::SampleId;
use ov_core::{InterfaceId, Value};
use serde::{Deserialize, Serialize};

use crate::files::{Result, error};
use crate::query::Query;
use crate::run::{InputSource, PreparedWorkflow};
use crate::snapshot::{Snapshot, Watch};

/// The most samples one request runs.
pub const MAX_SAMPLE_RUNS: u32 = 500;
/// The samples whose outputs an answer lists; the rest are only counted.
const LISTED: usize = 100;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleRunsRequest {
    /// The samples, by the dataset query language; all when left out.
    /// Samples of a locked partition are never run.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Query>", optional))]
    pub query: Query,
    /// The first this many samples the query finds (at most 500; 20 when
    /// left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub limit: Option<u32>,
    /// The outputs to report; all of the workflow's when left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<InterfaceId>>", optional))]
    pub outputs: Vec<InterfaceId>,
}

/// One sample's run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SampleRunResult {
    pub sample: SampleId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partition: Option<String>,
    /// `completed` or `failed`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    pub duration_ms: f64,
    /// Each reported output in brief (images as their size and format), or
    /// the reason it is invalid.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub outputs: BTreeMap<InterfaceId, serde_json::Value>,
}

/// What the samples' values of one output have in common.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OutputTally {
    /// Samples with a valid value.
    pub valid: u64,
    pub invalid: u64,
    /// For yes-or-no outputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#true: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#false: Option<u64>,
    /// For numbers (and the lengths of lists).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean: Option<f64>,
    /// `number`, `length` (of a list), `bool` or nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SampleRuns {
    /// Samples run.
    pub samples: u64,
    pub completed: u64,
    pub failed: u64,
    /// Samples of a locked partition the query found and that were left out.
    pub locked: u64,
    /// Samples the query found beyond the limit.
    pub beyond_limit: u64,
    pub median_ms: Option<f64>,
    pub outputs: BTreeMap<InterfaceId, OutputTally>,
    /// The first 100 samples; the rest are in the counts only.
    pub runs: Vec<SampleRunResult>,
}

/// An output as an answer lists it: its summary, unless that is large (a
/// mask's or a list's elements); then its kind and size only. Debugging one
/// sample shows the value whole.
fn brief(value: &Value) -> serde_json::Value {
    const MOST: usize = 600;
    let summary = serde_json::to_value(value.summary()).unwrap_or_default();
    let size = summary.to_string().len();
    if size <= MOST {
        return summary;
    }
    let mut short = serde_json::Map::new();
    if let serde_json::Value::Object(o) = &summary {
        for (k, v) in o {
            if v.to_string().len() <= 80 {
                short.insert(k.clone(), v.clone());
            }
        }
    }
    short.insert(
        "left_out".into(),
        format!("{size} bytes of detail; run the workflow on this sample to see it").into(),
    );
    serde_json::Value::Object(short)
}

fn number(value: &Value) -> Option<(f64, &'static str)> {
    match value {
        Value::Int(v) => Some((*v as f64, "number")),
        Value::Float(v) => Some((*v, "number")),
        Value::List(items) => Some((items.len() as f64, "length")),
        _ => None,
    }
}

impl Snapshot {
    /// Runs `workflow` on the samples `request` selects.
    pub fn run_samples(
        &self,
        workflow: &PreparedWorkflow,
        request: &SampleRunsRequest,
        watch: &Watch<'_>,
    ) -> Result<SampleRuns> {
        if workflow.takes(|i| {
            !matches!(
                i,
                InputSource::Image { .. } | InputSource::Value { .. } | InputSource::Field { .. }
            )
        }) {
            return error(
                "invalid-input",
                "this workflow needs a person to point at something, or another image",
            );
        }
        let limit = request.limit.unwrap_or(20);
        if limit == 0 || limit > MAX_SAMPLE_RUNS {
            return error(
                "invalid-parameter",
                format!("`limit` is 1 to {MAX_SAMPLE_RUNS}"),
            );
        }
        let wanted: Vec<InterfaceId> = if request.outputs.is_empty() {
            workflow.outputs.keys().cloned().collect()
        } else {
            for id in &request.outputs {
                if !workflow.outputs.contains_key(id) {
                    let known: Vec<&str> = workflow.outputs.keys().map(|k| k.as_str()).collect();
                    return error(
                        "unknown-output",
                        format!(
                            "the workflow has no output `{id}`; it has {}",
                            known.join(", ")
                        ),
                    );
                }
            }
            request.outputs.clone()
        };
        let mut answer = SampleRuns::default();
        let mut chosen = Vec::new();
        for id in self.select(&request.query, watch)? {
            let sample = self.get(&id)?;
            if self.locked(&sample) {
                answer.locked += 1;
            } else if chosen.len() < limit as usize {
                chosen.push(id);
            } else {
                answer.beyond_limit += 1;
            }
        }
        let runs = workflow.each(
            self.reader(),
            &chosen,
            watch,
            |id| self.get(id),
            |id, run| {
                let (sample, run) = match run {
                    Ok(run) => run,
                    Err(e) => {
                        return (
                            SampleRunResult {
                                sample: id.clone(),
                                partition: None,
                                status: "failed".into(),
                                failure: Some(format!("{}: {}", e.code, e.message)),
                                duration_ms: 0.0,
                                outputs: BTreeMap::new(),
                            },
                            Vec::new(),
                        );
                    }
                };
                let mut outputs = BTreeMap::new();
                let mut values = Vec::new();
                for out in &wanted {
                    match run.output(out) {
                        Ok(value) => {
                            outputs.insert(out.clone(), brief(value));
                            values.push((
                                out.clone(),
                                Ok(match value {
                                    Value::Bool(b) => Err(*b),
                                    other => Ok(number(other)),
                                }),
                            ));
                        }
                        Err(e) => {
                            outputs.insert(out.clone(), serde_json::json!({"invalid": e.message}));
                            values.push((out.clone(), Err(())));
                        }
                    }
                }
                let failure = run.failure();
                (
                    SampleRunResult {
                        sample: sample.id.clone(),
                        partition: sample.partition.clone(),
                        status: if failure.is_none() {
                            "completed"
                        } else {
                            "failed"
                        }
                        .into(),
                        failure,
                        duration_ms: run.report.total_duration.as_secs_f64() * 1000.0,
                        outputs,
                    },
                    values,
                )
            },
        )?;
        let mut durations = Vec::new();
        let mut sums: BTreeMap<InterfaceId, (f64, u64)> = BTreeMap::new();
        for (result, values) in runs {
            answer.samples += 1;
            if result.status == "completed" {
                answer.completed += 1;
                durations.push(result.duration_ms);
            } else {
                answer.failed += 1;
            }
            for (out, value) in values {
                let tally = answer.outputs.entry(out.clone()).or_default();
                match value {
                    Err(()) => tally.invalid += 1,
                    Ok(Err(b)) => {
                        tally.valid += 1;
                        tally.of = Some("bool".into());
                        let slot = if b {
                            &mut tally.r#true
                        } else {
                            &mut tally.r#false
                        };
                        *slot.get_or_insert(0) += 1;
                    }
                    Ok(Ok(Some((x, of)))) => {
                        tally.valid += 1;
                        tally.of = Some(of.into());
                        tally.min = Some(tally.min.map_or(x, |m| m.min(x)));
                        tally.max = Some(tally.max.map_or(x, |m| m.max(x)));
                        let s = sums.entry(out).or_default();
                        s.0 += x;
                        s.1 += 1;
                    }
                    Ok(Ok(None)) => tally.valid += 1,
                }
            }
            if answer.runs.len() < LISTED {
                answer.runs.push(result);
            }
        }
        for (out, (sum, n)) in sums {
            if let Some(t) = answer.outputs.get_mut(&out) {
                t.mean = Some(sum / n as f64);
            }
        }
        durations.sort_by(f64::total_cmp);
        answer.median_ms = durations.get(durations.len() / 2).copied();
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_output_is_listed_by_its_kind_and_size() {
        let small = brief(&Value::Int(3));
        assert_eq!(small, serde_json::json!(3));
        let large = brief(&Value::String("x".repeat(5000).into()));
        let text = large.to_string();
        assert!(text.len() < 300, "{text}");
        assert!(text.contains("bytes of detail"), "{text}");
    }
}
