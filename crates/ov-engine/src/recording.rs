//! What happened in a run, kept to be looked at later (ADR 0078).
//!
//! A [`Recording`] holds what is needed to say what a run was — the workflow,
//! its settings, the files it read, the versions that ran it — and what came
//! of it: every event with its identity, and intermediate values within a
//! budget. Looking at one ([`Recording::at`]) executes nothing, so no camera
//! is triggered and no output is switched a second time. It is not running
//! backwards: what was not kept is said to be missing and is not worked out.
//!
//! Saved ([`Recording::save`]) it is a folder: `recording.json`, pixels
//! beside it. Nothing in it is a path outside the workflow's own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ov_core::memory::MemoryReport;
use ov_core::{
    Affine2, CancellationToken, Image, ImageCalibration, ImageSpatial, InterfaceId, Literal,
    NodeId, PixelFormat, PortId, Registry, Type, Value, VariableId, content_key,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::execute::{
    EffectPolicy, ExecutionReport, Executor, NodeReport, PublishedValue, RunOptions, RunStatus,
    TraceOptions, Validity, nanos,
};
use crate::record::Machine;
use crate::trace::{TraceEvent, TraceEventKind, visit};
use crate::workflow::{Workflow, fnv1a64, write_replacing};

pub const RECORDING_FORMAT: &str = "openvision.recording";
pub const RECORDING_FORMAT_VERSION: u32 = 1;

/// The file of a saved recording.
const MAIN: &str = "recording.json";
/// Files a run read are hashed up to this size; of a larger one the size is
/// recorded.
const MAX_HASHED: u64 = 64 << 20;

/// Which values are kept.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedValues {
    None,
    /// Those of graphs something failed in, and of the workflow's own.
    AroundFailures,
    #[default]
    All,
}

/// How much is kept. The report of the run decides first what there is: a
/// run that keeps no values of nodes inside loops records none of them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RecordingPolicy {
    pub values: RecordedValues,
    /// Only values of these nodes: an id, or a path as events have it, with
    /// all that is inside. Empty: of every node.
    pub nodes: Vec<String>,
    /// Pixels and other large values too, not only what they are.
    pub images: bool,
    /// What kept values may take together.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_bytes: u64,
    pub max_events: usize,
}

impl Default for RecordingPolicy {
    fn default() -> Self {
        Self {
            values: RecordedValues::All,
            nodes: Vec::new(),
            images: true,
            max_bytes: 256 << 20,
            max_events: 50_000,
        }
    }
}

/// A value as it was.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordedValue {
    #[serde(rename = "type")]
    pub ty: Type,
    /// What it is, for people ([`ov_core::ValueSummary`]).
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub summary: Json,
    /// Equal for equal values; absent for one that cannot be recognised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub literal: Option<Literal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixels: Option<RecordedPixels>,
    /// Why the value itself is not here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub left_out: Option<String>,
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    value: Option<Value>,
}

impl RecordedOutput {
    /// What was published, with its value told ([`RecordedValue::told`]).
    pub fn told(published: &PublishedValue) -> Self {
        let (validity, reason) = match &published.validity {
            Validity::Valid => ("valid", None),
            Validity::Invalid { reason } => ("invalid", Some(reason.clone())),
        };
        Self {
            validity: validity.to_owned(),
            reason,
            value: published.value.as_ref().map(RecordedValue::told),
            unit: published.unit.clone(),
        }
    }
}

impl RecordedValue {
    /// What a value is and by what it is recognised, without the value: enough
    /// to tell it from another.
    pub fn told(value: &Value) -> Self {
        Self {
            ty: value.value_type(),
            summary: serde_json::to_value(value.summary()).unwrap_or(Json::Null),
            key: content_key(value).map(|key| key.to_string()),
            literal: None,
            pixels: None,
            left_out: None,
            value: None,
        }
    }

    /// The value itself; `None` when it was not kept.
    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }
}

/// An image in a file of its own.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordedPixels {
    /// The rows of the image, without gaps, as they are in memory.
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub frame: String,
    pub to_frame: Affine2,
    pub to_source: Affine2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub calibration: Option<ImageCalibration>,
    /// Images of one acquisition have the same, within a recording.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub source: u64,
}

/// A file the run read.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RecordedFile {
    /// As the workflow names it.
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// `fnv1a64:…`, after the run; absent for a large file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hash: Option<String>,
}

/// What the run was given and how it was run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Configuration {
    pub inputs: BTreeMap<InterfaceId, RecordedValue>,
    /// Values given for configuration variables; the others had what the
    /// workflow says.
    pub variables: BTreeMap<VariableId, RecordedValue>,
    pub diagnostics: String,
    /// Whether nodes with effects ran.
    pub effects: String,
    /// The nodes that were asked for; empty: all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target: Vec<NodeId>,
    /// Whether results of earlier runs were used again.
    pub reuse: bool,
    pub debugged: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordedOutput {
    /// `valid` or `invalid`.
    pub validity: String,
    /// Why it is invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<RecordedValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
}

/// What there was and is not here.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// Events after the last one kept.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub events: u64,
    /// Runs of functions and iterations the report had counted only.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub iterations: u64,
    /// Values of which only the description is kept, or nothing.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub values: u64,
}

type Ports = BTreeMap<PortId, RecordedValue>;

/// A run that can be looked at.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recording {
    pub format: String,
    pub format_version: u32,
    /// Seconds since 1970.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created: u64,
    /// The revision of the document in its editor, if it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub revision: Option<u64>,
    /// Of the workflow ([`crate::content_hash`]).
    pub content_hash: String,
    pub workflow: Workflow,
    /// The engine and the extensions with their versions.
    pub versions: BTreeMap<String, String>,
    pub machine: Machine,
    pub configuration: Configuration,
    pub files: Vec<RecordedFile>,
    /// `completed`, `failed` or `cancelled`.
    pub status: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub diagnostics: Vec<Json>,
    pub outputs: BTreeMap<InterfaceId, RecordedOutput>,
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub events: Vec<TraceEvent>,
    /// The outputs of nodes, by the path of the event.
    pub values: BTreeMap<String, Ports>,
    pub policy: RecordingPolicy,
    pub left_out: LeftOut,
}

/// A run that has just ended, to make a [`Recording`] of.
pub struct Recorded<'a> {
    pub workflow: &'a Workflow,
    pub revision: Option<u64>,
    pub registry: &'a Registry,
    pub inputs: &'a BTreeMap<InterfaceId, Value>,
    pub options: &'a RunOptions,
    pub report: &'a ExecutionReport,
    /// What the nodes of the workflow's own graph made, as a
    /// [`RunObserver`](crate::RunObserver) is told.
    pub values: &'a [(NodeId, PortId, Value)],
}

/// A moment of a recording.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct Moment {
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub event: TraceEvent,
    /// The events around it, outermost first: the node that ran the function
    /// and the run of it, and so on.
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub around: Vec<TraceEvent>,
    /// Outputs of the nodes of the same graph that had ended when it
    /// started, and its own, by node.
    pub values: BTreeMap<NodeId, Ports>,
    /// Nodes of the same graph that had ended and whose values were not
    /// kept.
    pub not_recorded: Vec<NodeId>,
}

/// How a value of one recording is in another.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ValueDifference {
    pub path: String,
    pub port: PortId,
    /// `different`, `only-in-first`, `only-in-second` or `cannot-tell`.
    pub how: &'static str,
}

/// Why a recording cannot be run again.
#[derive(Debug, thiserror::Error)]
pub enum AgainError {
    #[error("the value of `{0}` was not kept")]
    NotRecorded(String),
    #[error("this program cannot run the workflow: {0}")]
    CannotRun(String),
}

/// The values of a recording as they were given.
fn given<K: Ord + Clone + ToString>(
    recorded: &BTreeMap<K, RecordedValue>,
) -> Result<BTreeMap<K, Value>, AgainError> {
    (recorded.iter())
        .map(|(id, kept)| match &kept.value {
            Some(value) => Ok((id.clone(), value.clone())),
            None => Err(AgainError::NotRecorded(id.to_string())),
        })
        .collect()
}

struct Keeping<'a> {
    registry: &'a Registry,
    policy: &'a RecordingPolicy,
    memory: MemoryReport,
    left_out: u64,
}

impl Keeping<'_> {
    /// `wanted`: whether it is one of those the policy keeps.
    fn keep(&mut self, value: &Value, wanted: bool) -> RecordedValue {
        let literal = self.registry.literal_from_value(value);
        let mut kept = RecordedValue::told(value);
        let small = matches!(
            value,
            Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
        );
        let why = if !wanted && !small {
            Some("values of this node are not recorded")
        } else if literal.is_none() && !self.policy.images {
            Some("large values are not recorded")
        } else {
            let before = self.memory.total().backing_bytes;
            let mut memory = self.memory.clone();
            memory.add(value);
            let more = memory.total().backing_bytes;
            if more > self.policy.max_bytes && more > before {
                Some("the recording is full")
            } else {
                self.memory = memory;
                None
            }
        };
        if let Some(why) = why {
            kept.left_out = Some(why.to_owned());
            self.left_out += 1;
        } else {
            kept.literal = literal;
            kept.value = Some(value.clone());
        }
        kept
    }
}

/// Whether the policy asks for values of the node at `path`.
fn asked_for(nodes: &[String], path: &str) -> bool {
    let id = path.rsplit('/').next().unwrap_or(path);
    nodes.is_empty()
        || nodes.iter().any(|asked| {
            asked == id
                || (path.strip_prefix(asked.as_str()))
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['[', '/']))
        })
}

/// The path of the graph an event is in: empty, or that of the run around.
fn graph_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(graph, _)| graph)
}

fn text_of(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Json::String(text)) => text,
        _ => String::new(),
    }
}

impl Recording {
    /// Records a run. Values are shared with the run, not copied.
    pub fn of(run: &Recorded<'_>, policy: RecordingPolicy) -> Self {
        let mut keeping = Keeping {
            registry: run.registry,
            policy: &policy,
            memory: MemoryReport::new(),
            left_out: 0,
        };
        let mut configuration = Configuration {
            diagnostics: text_of(&run.options.diagnostics),
            effects: text_of(&run.options.effects),
            target: run.options.target.iter().flatten().cloned().collect(),
            reuse: run.options.cache.is_some(),
            debugged: run.options.debug.is_some(),
            ..Configuration::default()
        };
        for (id, value) in run.inputs {
            let value = keeping.keep(value, true);
            configuration.inputs.insert(id.clone(), value);
        }
        for (id, value) in &run.options.variables {
            let value = keeping.keep(value, true);
            configuration.variables.insert(id.clone(), value);
        }

        let mut events = Vec::new();
        let mut reports: Vec<(String, &NodeReport)> = Vec::new();
        let mut iterations = 0;
        visit(run.report, &mut |event, node| {
            if let Some(node) = node {
                iterations += node.nested_omitted;
                reports.push((event.path.clone(), node));
            }
            events.push(event);
        });
        let failed: BTreeSet<&str> = (events.iter())
            .filter(|e| e.kind == TraceEventKind::Node && e.status == "failed")
            .map(|e| graph_of(&e.path))
            .collect();
        let mut outer: BTreeMap<&NodeId, Vec<(&PortId, &Value)>> = BTreeMap::new();
        for (node, port, value) in run.values {
            outer.entry(node).or_default().push((port, value));
        }
        let mut values: BTreeMap<String, Ports> = BTreeMap::new();
        for (path, node) in &reports {
            let graph = graph_of(path);
            let wanted = asked_for(&policy.nodes, path)
                && match policy.values {
                    RecordedValues::None => false,
                    RecordedValues::All => true,
                    RecordedValues::AroundFailures => graph.is_empty() || failed.contains(graph),
                };
            let mut ports = Ports::new();
            let mut keep = |port: &PortId, value: &Value| {
                ports.insert(port.clone(), keeping.keep(value, wanted));
            };
            if graph.is_empty() {
                for (port, value) in outer.get(&node.node).into_iter().flatten() {
                    keep(port, value);
                }
            }
            for (port, value) in &node.values {
                keep(port, value);
            }
            if !ports.is_empty() {
                values.insert(path.clone(), ports);
            }
        }
        let outputs = (run.report.outputs.iter())
            .map(|(id, published)| {
                let (validity, reason) = match &published.validity {
                    Validity::Valid => ("valid", None),
                    Validity::Invalid { reason } => ("invalid", Some(reason.clone())),
                };
                let output = RecordedOutput {
                    validity: validity.to_owned(),
                    reason,
                    value: (published.value.as_ref()).map(|value| keeping.keep(value, true)),
                    unit: published.unit.clone(),
                };
                (id.clone(), output)
            })
            .collect();
        let beyond = events.len().saturating_sub(policy.max_events);
        let left_out = LeftOut {
            events: beyond as u64,
            iterations,
            values: keeping.left_out,
        };
        if beyond > 0 {
            events.truncate(policy.max_events);
            let there: BTreeSet<&str> = events.iter().map(|e| e.path.as_str()).collect();
            values.retain(|path, _| there.contains(path.as_str()));
        }
        let mut versions: BTreeMap<String, String> = (run.registry.extensions())
            .map(|e| (e.id.to_string(), e.version.to_string()))
            .collect();
        versions.insert("engine".to_owned(), env!("CARGO_PKG_VERSION").to_owned());
        Self {
            format: RECORDING_FORMAT.to_owned(),
            format_version: RECORDING_FORMAT_VERSION,
            created: (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |d| d.as_secs()),
            revision: run.revision,
            content_hash: crate::content_hash(run.workflow).unwrap_or_default(),
            workflow: run.workflow.clone(),
            versions,
            machine: Machine::here(),
            files: files_read(run, &configuration),
            configuration,
            status: text_of(&run.report.status),
            duration_ns: nanos(run.report.total_duration),
            diagnostics: (run.report.diagnostics.iter())
                .filter_map(|d| serde_json::to_value(d).ok())
                .collect(),
            outputs,
            events,
            values,
            policy,
            left_out,
        }
    }

    pub fn failed(&self) -> bool {
        self.status != text_of(&RunStatus::Completed)
    }

    /// What was known when an event happened: for a node that ended, with
    /// what it made.
    pub fn at(&self, event: usize) -> Option<Moment> {
        let here = self.events.get(event)?.clone();
        let mut around = Vec::new();
        let mut parent = here.parent;
        while let Some(outer) = parent.and_then(|id| self.events.get(id)) {
            around.push(outer.clone());
            parent = outer.parent;
        }
        around.reverse();
        let mut values = BTreeMap::new();
        let mut not_recorded = Vec::new();
        // In order of start, so what began later is not in question; with
        // several threads something before it may still have been running.
        for other in &self.events[..=event] {
            let same = other.parent == here.parent && other.kind == TraceEventKind::Node;
            let ended = other.id == here.id
                || other.started_ns.saturating_add(other.inclusive_ns) <= here.started_ns;
            let (true, true, "ok", Some(node)) = (same, ended, other.status.as_str(), &other.node)
            else {
                continue;
            };
            match self.values.get(&other.path) {
                Some(ports) => {
                    if ports.values().any(|v| v.left_out.is_some()) {
                        not_recorded.push(node.clone());
                    }
                    values.insert(node.clone(), ports.clone());
                }
                None => not_recorded.push(node.clone()),
            }
        }
        Some(Moment {
            event: here,
            around,
            values,
            not_recorded,
        })
    }

    /// The next event after `after` (from the beginning without one) that
    /// failed; the innermost, where it went wrong.
    pub fn next_failure(&self, after: Option<usize>) -> Option<usize> {
        let from = after.map_or(0, |id| id + 1);
        (self.events.iter().skip(from))
            .find(|e| {
                let inner = self.events.iter().skip(e.id + 1);
                e.kind == TraceEventKind::Node
                    && e.status == "failed"
                    && !inner
                        .take_while(|i| i.depth > e.depth)
                        .any(|i| i.kind == TraceEventKind::Node && i.status == "failed")
            })
            .map(|e| e.id)
    }

    /// Runs the recorded workflow again with what it was given, to see with
    /// [`Recording::differences`] whether the same comes out. Nodes with
    /// effects do not run; files are read as they are now, in `folder`.
    pub fn again(
        &self,
        registry: &Registry,
        folder: &Path,
        cancel: CancellationToken,
    ) -> Result<Self, AgainError> {
        let inputs = given(&self.configuration.inputs)?;
        let options = RunOptions {
            base_dir: folder.to_path_buf(),
            cancel,
            variables: given(&self.configuration.variables)?,
            effects: EffectPolicy::Refuse,
            target: (!self.configuration.target.is_empty())
                .then(|| self.configuration.target.iter().cloned().collect()),
            trace: TraceOptions {
                keep_nested_values: true,
                ..TraceOptions::default()
            },
            ..RunOptions::default()
        };
        let compiled = crate::compile(&self.workflow, registry);
        let plan = compiled.plan.ok_or_else(|| {
            let first = compiled.diagnostics.into_iter().next();
            AgainError::CannotRun(first.map_or_else(String::new, |d| d.message))
        })?;
        let mut executor = Executor::new(plan).map_err(|e| AgainError::CannotRun(e.to_string()))?;
        let mut made = Collected::default();
        let report = executor.run_observed(&inputs, &options, &mut made);
        let run = Recorded {
            workflow: &self.workflow,
            revision: self.revision,
            registry,
            inputs: &inputs,
            options: &options,
            report: &report,
            values: &made.0,
        };
        Ok(Self::of(&run, self.policy.clone()))
    }

    /// Where two runs made different values, by path: of the same workflow
    /// run twice, or of two versions of it.
    pub fn differences(&self, other: &Recording) -> Vec<ValueDifference> {
        let flat = |r: &Recording| -> BTreeMap<(String, PortId), Option<String>> {
            (r.values.iter())
                .flat_map(|(path, ports)| {
                    (ports.iter())
                        .map(|(port, v)| ((path.clone(), port.clone()), v.key.clone()))
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let (first, second) = (flat(self), flat(other));
        let all: BTreeSet<_> = first.keys().chain(second.keys()).collect();
        (all.into_iter())
            .filter_map(|at| {
                let how = match (first.get(at), second.get(at)) {
                    (Some(Some(a)), Some(Some(b))) if a == b => return None,
                    (Some(Some(_)), Some(Some(_))) => "different",
                    (Some(_), None) => "only-in-first",
                    (None, _) => "only-in-second",
                    _ => "cannot-tell",
                };
                Some(ValueDifference {
                    path: at.0.clone(),
                    port: at.1.clone(),
                    how,
                })
            })
            .collect()
    }

    /// Writes the recording into a folder, which must not hold another.
    pub fn save(&self, folder: &Path) -> std::io::Result<()> {
        let main = folder.join(MAIN);
        if main.exists() {
            let text = format!("`{}` holds a recording already", folder.display());
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, text));
        }
        std::fs::create_dir_all(folder)?;
        let mut saved = self.clone();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for value in saved.every_value() {
            let Some(Value::Image(image)) = &value.value else {
                if value.literal.is_none() && value.left_out.is_none() {
                    value.left_out = Some("a value of this type has no file".to_owned());
                }
                continue;
            };
            // The same pixels are written once.
            let key = value.key.clone().unwrap_or_default();
            let next = format!("image-{:04}.raw", files.len() + 1);
            let file = files.entry(key).or_insert_with(|| next.clone()).clone();
            if file == next {
                std::fs::write(folder.join(&file), image.contiguous().data())?;
            }
            let spatial = image.spatial();
            value.pixels = Some(RecordedPixels {
                file,
                width: image.width(),
                height: image.height(),
                format: image.format(),
                frame: spatial.frame.to_string(),
                to_frame: spatial.to_frame,
                to_source: spatial.to_source,
                calibration: spatial.calibration.as_deref().cloned(),
                source: image.source(),
            });
        }
        let text = serde_json::to_string_pretty(&saved)?;
        // Last: without it the folder is no recording.
        write_replacing(&main, &text)
    }

    /// Reads a saved recording. `registry` gives typed values back; what it
    /// does not know stays a description.
    pub fn open(folder: &Path, registry: &Registry) -> std::io::Result<Self> {
        let bad = |text: String| std::io::Error::new(std::io::ErrorKind::InvalidData, text);
        let text = std::fs::read(folder.join(MAIN))?;
        let mut recording: Self = serde_json::from_slice(&text)?;
        if recording.format != RECORDING_FORMAT {
            return Err(bad("this is no recording".to_owned()));
        }
        if recording.format_version > RECORDING_FORMAT_VERSION {
            let version = recording.format_version;
            return Err(bad(format!("version {version} is newer than this program")));
        }
        let mut read: BTreeMap<String, Arc<Vec<u8>>> = BTreeMap::new();
        // Sources are numbers of this process: those of the file get new ones.
        let mut sources: BTreeMap<u64, u64> = BTreeMap::new();
        for value in recording.every_value() {
            if let Some(literal) = &value.literal {
                value.value = registry.value_from_literal(literal, &value.ty).ok();
            }
            let Some(pixels) = &value.pixels else {
                continue;
            };
            if !ov_core::persistence::is_plain_file_name(&pixels.file) {
                return Err(bad(format!("`{}` is no file beside it", pixels.file)));
            }
            let bytes = match read.get(&pixels.file) {
                Some(bytes) => Arc::clone(bytes),
                None => {
                    let path = folder.join(&pixels.file);
                    let wanted = u64::from(pixels.width)
                        * u64::from(pixels.height)
                        * pixels.format.bytes_per_pixel() as u64;
                    if std::fs::metadata(&path)?.len() != wanted {
                        return Err(bad(format!("`{}` has another size", pixels.file)));
                    }
                    let bytes = Arc::new(std::fs::read(path)?);
                    read.insert(pixels.file.clone(), Arc::clone(&bytes));
                    bytes
                }
            };
            let (width, height) = (pixels.width, pixels.height);
            let image = Image::from_vec(width, height, pixels.format, bytes.to_vec())
                .map_err(|e| bad(e.to_string()))?;
            let source = *(sources.entry(pixels.source)).or_insert_with(|| image.source());
            let image = image.with_source(source).with_spatial(ImageSpatial {
                frame: pixels.frame.as_str().into(),
                to_frame: pixels.to_frame,
                to_source: pixels.to_source,
                calibration: pixels.calibration.clone().map(Arc::new),
            });
            value.value = Some(Value::Image(image));
        }
        Ok(recording)
    }

    fn every_value(&mut self) -> impl Iterator<Item = &mut RecordedValue> {
        (self.configuration.inputs.values_mut())
            .chain(self.configuration.variables.values_mut())
            .chain(self.values.values_mut().flat_map(BTreeMap::values_mut))
            .chain(self.outputs.values_mut().filter_map(|o| o.value.as_mut()))
    }
}

/// The files nodes that read files were given, as far as the workflow or its
/// inputs name them.
fn files_read(run: &Recorded<'_>, configuration: &Configuration) -> Vec<RecordedFile> {
    use crate::workflow::Binding;
    let mut named: BTreeSet<String> = BTreeSet::new();
    let functions = run.workflow.subgraphs.values().map(crate::Subgraph::graph);
    let graphs = std::iter::once(run.workflow.graph()).chain(functions);
    for (at, graph) in graphs.enumerate() {
        for node in graph.nodes.values() {
            let reads = (node.node_type())
                .and_then(|ty| run.registry.node(ty))
                .is_some_and(|n| n.definition.capabilities.reads_files);
            if !reads {
                continue;
            }
            for binding in node.inputs.values() {
                let literal = match binding {
                    Binding::Const(literal) => Some(literal),
                    Binding::Input(id) => {
                        let given = (at == 0)
                            .then(|| configuration.inputs.get(id))
                            .flatten()
                            .and_then(|v| v.literal.as_ref());
                        given.or_else(|| graph.inputs.get(id)?.default.as_ref())
                    }
                    Binding::Variable(id) => {
                        let given = (at == 0)
                            .then(|| configuration.variables.get(id))
                            .flatten()
                            .and_then(|v| v.literal.as_ref());
                        given.or_else(|| graph.variables.get(id)?.value.as_ref())
                    }
                    _ => None,
                };
                if let Some(Literal::String(text)) = literal {
                    named.insert(text.clone());
                }
            }
        }
    }
    (named.into_iter())
        .filter_map(|path| {
            let place = run.options.base_dir.join(&path);
            let metadata = std::fs::metadata(&place).ok().filter(|m| m.is_file())?;
            let hash = (metadata.len() <= MAX_HASHED)
                .then(|| std::fs::read(&place).ok())
                .flatten()
                .map(|bytes| fnv1a64(&bytes));
            Some(RecordedFile {
                path,
                bytes: metadata.len(),
                hash,
            })
        })
        .collect()
}

/// Keeps what the nodes of the workflow's own graph made: the observer of a
/// run that is recorded.
#[derive(Debug, Default)]
pub struct Collected(pub Vec<(NodeId, PortId, Value)>);

impl crate::RunObserver for Collected {
    fn node_finished(&mut self, report: &NodeReport, outputs: &[(&PortId, &Value)]) {
        (self.0).extend((outputs.iter()).map(|(port, value)| {
            let node = report.node.clone();
            (node, (*port).clone(), (*value).clone())
        }));
    }
}
