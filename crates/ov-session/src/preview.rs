//! Seeing what a change would do before making it (ADR 0079).
//!
//! A [`PreviewRequest`] carries changes that are not in the document: edits,
//! run values. The engine runs a changed copy, only as much of it as was
//! asked for, and takes from its cache what the change does not reach, so a
//! threshold behind a model is moved without running the model again. The
//! document, its last run and its history stay as they are, and nodes with
//! effects never run.
//!
//! A preview says what it is. Only [`PreviewLevel::Full`] of something that
//! ran completely is a result of the workflow; a reduced picture is
//! approximate and says by how much, and what knows nothing of being reduced
//! is refused rather than guessed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use ov_core::imaging::{Interpolation, resample};
use ov_core::preview::ReducedPreview;
use ov_core::{
    Affine2, CancellationToken, InterfaceId, Literal, NodeId, Overlay, PixelFormat, PortId,
    Registry, Value, VariableId,
};
use ov_engine::{
    Binding, Budget, CacheOutcome, Collected, EffectPolicy, ExecutionReport, Executor, FrameValues,
    InputProbe, NodeInstance, NodeKind, NodeStatus, RunOptions, RunStatus, SkipReason, Workflow,
    WorkflowInput, compile,
};
use serde::{Deserialize, Serialize};

use crate::difference::{KeptRun, Reach, RunDifference, compare_runs};
use crate::edit::EditCommand;
use crate::patch::summarize;
use crate::session::{OutputView, RunRequest, Session, SessionError};

/// The longer side of a reduced picture when nothing else is asked for.
const REDUCED_SIDE: u32 = 512;

/// How much a preview does, from nothing to everything.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewLevel {
    /// Draws the node's changed values. Nothing runs.
    Visual,
    /// Runs the node alone, on a smaller picture.
    Approximate,
    /// Runs the node, as a run of the workflow would.
    Exact,
    /// And everything the changes may reach.
    Downstream,
    /// And all the rest: what the workflow would say.
    Full,
}

/// What to show.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    /// The revision of the document the changes are meant for.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    pub level: PreviewLevel,
    /// The node being tried, in the workflow's own graph. Without one only
    /// `full` and `downstream` mean something.
    #[serde(default)]
    pub node: Option<NodeId>,
    /// Edits for this preview only.
    #[serde(default)]
    pub changes: Vec<EditCommand>,
    /// Run values for this preview only.
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, Literal>,
    #[serde(default)]
    pub variables: BTreeMap<VariableId, Literal>,
    /// The longer side of the picture for `approximate`, in pixels.
    #[serde(default)]
    pub max_side: Option<u32>,
    /// Stops the preview after this long; what cannot be interrupted is
    /// finished first.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub max_ms: Option<u64>,
    /// For `downstream`: only what these nodes need. Nothing behind them
    /// runs, whatever the changes may reach.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<NodeId>>", optional))]
    pub up_to: Vec<NodeId>,
    /// Say for every node output whether it is what the document gave last
    /// ([`PreviewView::difference`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub compare: bool,
}

impl PreviewRequest {
    pub fn new(revision: u64, level: PreviewLevel) -> Self {
        Self {
            revision,
            level,
            node: None,
            changes: Vec::new(),
            inputs: BTreeMap::new(),
            variables: BTreeMap::new(),
            max_side: None,
            max_ms: None,
            up_to: Vec::new(),
            compare: false,
        }
    }
}

/// A picture was reduced.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reduction {
    /// One pixel shown stands for so many in each direction.
    pub factor: f64,
    /// Inputs that were changed to fit, with the value used.
    pub adjusted: BTreeMap<PortId, String>,
}

/// What a preview showed, and what that is worth.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct PreviewView {
    /// Which preview of the session this is; a later one replaces it.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sequence: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// What was done, which can be more than was asked for: a picture that
    /// is small already is not reduced.
    pub level: PreviewLevel,
    /// Of the workflow with the changes in it.
    pub content_hash: String,
    /// There were changes that are not in the document.
    pub temporary: bool,
    /// The results are those the workflow with these changes gives: all of
    /// it ran, at full size, and nothing was left out. Everything else is
    /// for looking only.
    pub authoritative: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reduction: Option<Reduction>,
    /// Absent when nothing ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub report: Option<ExecutionReport>,
    pub node_outputs: BTreeMap<NodeId, Vec<OutputView>>,
    /// The changed values of the node that can be drawn, for `visual`.
    pub drawn: BTreeMap<PortId, Vec<Overlay>>,
    /// Nodes that ran, and those whose result was there already.
    pub ran: u32,
    pub reused: u32,
    /// Nodes that did not run because nothing that was asked for needs them.
    pub left_out: u32,
    /// Compared with what the document gave last, if that was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub difference: Option<RunDifference>,
    /// Why it was not compared although it was asked for:
    /// `no-current-result`, the document has not run as it is now.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_compared: Option<String>,
    /// From the request to this, in nanoseconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub latency_ns: u64,
}

enum Work {
    Draw(BTreeMap<PortId, Vec<Overlay>>),
    Run {
        executor: Box<Executor>,
        inputs: BTreeMap<InterfaceId, Value>,
        options: Box<RunOptions>,
        /// Reduce what the node reads, and run it alone.
        reduce: Option<Box<Reduce>>,
    },
}

/// What a preview is compared with.
struct Against {
    run: Arc<KeptRun>,
    reach: Reach,
}

struct Reduce {
    registry: Arc<Registry>,
    how: Arc<dyn ReducedPreview>,
    node: NodeId,
    kind: NodeKind,
    /// The types of its inputs.
    ports: BTreeMap<PortId, ov_core::Type>,
    max_side: u32,
}

/// A preview that can run without the session.
pub struct PreviewJob {
    document: u64,
    sequence: u64,
    revision: u64,
    level: PreviewLevel,
    content_hash: String,
    temporary: bool,
    began: Instant,
    work: Work,
    against: Option<Against>,
    not_compared: Option<&'static str>,
}

/// What came of a [`PreviewJob`], for [`Session::finish_preview`].
pub struct PreviewOutcome {
    document: u64,
    sequence: u64,
    revision: u64,
    level: PreviewLevel,
    content_hash: String,
    temporary: bool,
    began: Instant,
    reduction: Option<Reduction>,
    report: Option<ExecutionReport>,
    outputs: Vec<(NodeId, PortId, Value)>,
    drawn: BTreeMap<PortId, Vec<Overlay>>,
    difference: Option<RunDifference>,
    not_compared: Option<&'static str>,
}

/// What a run is given.
fn given(inputs: &BTreeMap<InterfaceId, Value>, options: &RunOptions) -> FrameValues {
    FrameValues {
        outputs: Vec::new(),
        variables: options.variables.clone().into_iter().collect(),
        inputs: inputs.clone().into_iter().collect(),
    }
}

/// Why something cannot be shown.
fn refused(code: &'static str, message: impl Into<String>) -> SessionError {
    SessionError::Preview {
        code,
        message: message.into(),
    }
}

impl Session {
    /// Prepares a preview and stops the one before it. Nothing of the
    /// document changes.
    pub fn begin_preview(&mut self, request: &PreviewRequest) -> Result<PreviewJob, SessionError> {
        let began = Instant::now();
        if request.revision != self.revision() {
            return Err(SessionError::StaleRevision {
                expected: request.revision,
                actual: self.revision(),
            });
        }
        let changed = self.prepare(request.changes.clone())?.workflow;
        for node in request.node.iter().chain(&request.up_to) {
            if !changed.nodes.contains_key(node) {
                return Err(refused(
                    "unknown-node",
                    format!("there is no node `{node}`"),
                ));
            }
        }
        if !request.up_to.is_empty() && request.level != PreviewLevel::Downstream {
            return Err(refused(
                "preview-not-limitable",
                "only a preview of what the changes may reach can end at chosen nodes",
            ));
        }
        if request.compare && request.level <= PreviewLevel::Approximate {
            return Err(refused(
                "preview-not-comparable",
                "a drawing or a smaller picture is no result to compare",
            ));
        }
        let cancel = CancellationToken::new();
        let work = match request.level {
            PreviewLevel::Visual => Work::Draw(self.drawn(&changed, request)?),
            _ => self.preview_run(&changed, request, &cancel)?,
        };
        let against = match (&work, self.current_run()) {
            (
                Work::Run {
                    inputs, options, ..
                },
                Some(run),
            ) if request.compare => {
                let given = given(inputs, options);
                let known = run.same_given(&given);
                Some(self.against(run, &changed, known))
            }
            _ => None,
        };
        let (document, sequence) = self.next_preview(cancel);
        Ok(PreviewJob {
            document,
            sequence,
            revision: request.revision,
            level: request.level,
            content_hash: ov_engine::content_hash(&changed)?,
            temporary: &changed != self.workflow()
                || !request.inputs.is_empty()
                || !request.variables.is_empty(),
            began,
            work,
            not_compared: (request.compare && against.is_none()).then_some("no-current-result"),
            against,
        })
    }

    /// What is known of the reach of the changes before anything runs. Other
    /// run values may reach any node: where the two were not given the same,
    /// nothing is said to be out of reach.
    fn against(&self, run: &Arc<KeptRun>, changed: &Workflow, same_given: bool) -> Against {
        let summary = summarize(self.workflow(), changed);
        let mut reach = Reach {
            sources: (changed.outputs.iter())
                .map(|(id, output)| (id.clone(), output.source.clone()))
                .collect(),
            redeclared: summary.outputs_changed.iter().cloned().collect(),
            ..Reach::default()
        };
        if same_given {
            reach.unreached = (changed.nodes.keys())
                .filter(|id| !summary.affected.iter().any(|path| path == id.as_str()))
                .cloned()
                .collect();
        }
        Against {
            run: Arc::clone(run),
            reach,
        }
    }

    /// The constants of the node that have a shape.
    fn drawn(
        &self,
        changed: &Workflow,
        request: &PreviewRequest,
    ) -> Result<BTreeMap<PortId, Vec<Overlay>>, SessionError> {
        let node = (request.node.as_ref())
            .ok_or_else(|| refused("preview-without-node", "drawing needs a node"))?;
        let types = compile(changed, self.registry()).node_types;
        let mut drawn = BTreeMap::new();
        let instance = &changed.nodes[node];
        for (port, binding) in &instance.inputs {
            let (Binding::Const(literal), Some(ty)) =
                (binding, types.get(node).and_then(|t| t.inputs.get(port)))
            else {
                continue;
            };
            let overlays = self.literal_overlays(ty, literal, None)?;
            if !overlays.is_empty() {
                drawn.insert(port.clone(), overlays);
            }
        }
        Ok(drawn)
    }

    fn preview_run(
        &self,
        changed: &Workflow,
        request: &PreviewRequest,
        cancel: &CancellationToken,
    ) -> Result<Work, SessionError> {
        let needs_node = || refused("preview-without-node", "this preview needs a node");
        let node = request.node.clone();
        let mut reduce = None;
        let target: Option<BTreeSet<NodeId>> = match request.level {
            PreviewLevel::Full => None,
            PreviewLevel::Downstream if !request.up_to.is_empty() => {
                Some(request.up_to.iter().cloned().collect())
            }
            PreviewLevel::Downstream => {
                let mut reached: BTreeSet<NodeId> =
                    (summarize(self.workflow(), changed).affected.iter())
                        .filter(|path| !path.contains('/'))
                        .filter_map(|path| NodeId::new(path.as_str()).ok())
                        .collect();
                reached.extend(node);
                Some(reached)
            }
            PreviewLevel::Approximate => {
                let node = node.ok_or_else(needs_node)?;
                reduce = Some(Box::new(self.reduce(changed, &node, request)?));
                Some([node].into())
            }
            PreviewLevel::Visual | PreviewLevel::Exact => {
                Some([node.ok_or_else(needs_node)?].into())
            }
        };
        let run = RunRequest {
            inputs: request.inputs.clone(),
            variables: request.variables.clone(),
            budget: Budget {
                max_duration: request.max_ms.map(std::time::Duration::from_millis),
                ..Budget::default()
            },
            cancel: Some(cancel.clone()),
            reuse: true,
            target,
            effects: EffectPolicy::Refuse,
            ..RunRequest::default()
        };
        let (executor, inputs, mut options) = self.prepare_run_of(changed, &run)?;
        options.tentative = true;
        Ok(Work::Run {
            executor: Box::new(executor),
            inputs,
            options: Box::new(options),
            reduce,
        })
    }

    fn reduce(
        &self,
        changed: &Workflow,
        node: &NodeId,
        request: &PreviewRequest,
    ) -> Result<Reduce, SessionError> {
        let instance = &changed.nodes[node];
        let how = (instance.node_type())
            .and_then(|ty| self.registry().reduced_preview(ty))
            .ok_or_else(|| {
                refused(
                    "preview-not-approximable",
                    format!("`{node}` does not say how it behaves on a smaller picture"),
                )
            })?;
        let compiled = compile(changed, self.registry());
        let ports = (compiled.node_types.get(node))
            .map(|types| types.inputs.clone())
            .unwrap_or_default();
        Ok(Reduce {
            registry: self.shared_registry(),
            how: Arc::clone(how),
            node: node.clone(),
            kind: instance.kind.clone(),
            ports,
            max_side: request.max_side.unwrap_or(REDUCED_SIDE).max(16),
        })
    }

    /// Presents a preview. One that a later preview, run or change of the
    /// document has overtaken is refused: an old answer is never shown for a
    /// new question.
    pub fn finish_preview(&mut self, outcome: PreviewOutcome) -> Result<PreviewView, SessionError> {
        if !self.is_latest_preview(outcome.document, outcome.sequence)
            || outcome.revision != self.revision()
        {
            return Err(SessionError::Superseded);
        }
        let node_outputs = self.preview_outputs(outcome.outputs);
        let (mut ran, mut reused, mut left_out) = (0, 0, 0);
        for node in outcome.report.iter().flat_map(|r| &r.nodes) {
            if node.status == NodeStatus::Skipped {
                left_out += u32::from(node.skipped == Some(SkipReason::NotRequested));
                continue;
            }
            match node.cache {
                Some(CacheOutcome::Reused) => reused += 1,
                _ => ran += 1,
            }
        }
        let complete = (outcome.report.as_ref())
            .is_some_and(|r| !r.partial && r.status == RunStatus::Completed);
        Ok(PreviewView {
            sequence: outcome.sequence,
            revision: outcome.revision,
            level: outcome.level,
            content_hash: outcome.content_hash,
            temporary: outcome.temporary,
            authoritative: outcome.level == PreviewLevel::Full && complete,
            reduction: outcome.reduction,
            report: outcome.report,
            node_outputs,
            drawn: outcome.drawn,
            ran,
            reused,
            left_out,
            difference: outcome.difference,
            not_compared: outcome.not_compared.map(str::to_owned),
            latency_ns: u64::try_from(outcome.began.elapsed().as_nanos()).unwrap_or(u64::MAX),
        })
    }

    /// Runs a preview where it is called.
    pub fn preview(&mut self, request: &PreviewRequest) -> Result<PreviewView, SessionError> {
        let outcome = self.begin_preview(request)?.execute()?;
        self.finish_preview(outcome)
    }
}

impl PreviewJob {
    /// Which preview of its session this is.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Runs it. Blocks until it has finished or was stopped.
    pub fn execute(self) -> Result<PreviewOutcome, SessionError> {
        let mut outcome = PreviewOutcome {
            document: self.document,
            sequence: self.sequence,
            revision: self.revision,
            level: self.level,
            content_hash: self.content_hash,
            temporary: self.temporary,
            began: self.began,
            reduction: None,
            report: None,
            outputs: Vec::new(),
            drawn: BTreeMap::new(),
            difference: None,
            not_compared: self.not_compared,
        };
        match self.work {
            Work::Draw(drawn) => outcome.drawn = drawn,
            Work::Run {
                mut executor,
                inputs,
                mut options,
                reduce,
            } => {
                let mut made = Collected::default();
                let report = match reduce {
                    None => executor.run_observed(&inputs, &options, &mut made),
                    Some(reduce) => {
                        let probe = InputProbe::new(reduce.node.clone());
                        options.probe = Some(Arc::clone(&probe));
                        let before = executor.run(&inputs, &options);
                        match probe.take() {
                            // What it depends on failed or was stopped.
                            None => before,
                            Some(read) => {
                                options.probe = None;
                                options.target = None;
                                let (reduction, report) =
                                    reduce.run(read, &options, before, &mut made)?;
                                if reduction.is_none() {
                                    outcome.level = PreviewLevel::Exact;
                                }
                                outcome.reduction = reduction;
                                report
                            }
                        }
                    }
                };
                if let Some(Against { run, reach }) = self.against {
                    let values = FrameValues {
                        outputs: made.0.clone(),
                        ..given(&inputs, &options)
                    };
                    // Beside the document, as the run was: pictures are read
                    // through for it.
                    let this = KeptRun::new(self.revision, 0, report.clone(), values);
                    outcome.difference = compare_runs(&run, &this, &reach, &options.cancel);
                }
                outcome.report = Some(report);
                outcome.outputs = made.0;
            }
        }
        Ok(outcome)
    }
}

impl Reduce {
    /// Runs the node alone on what it read, made smaller.
    fn run(
        &self,
        read: Vec<(PortId, Value)>,
        options: &RunOptions,
        before: ExecutionReport,
        made: &mut Collected,
    ) -> Result<(Option<Reduction>, ExecutionReport), SessionError> {
        let failed = |message: String| refused("preview-not-approximable", message);
        let mut values: BTreeMap<PortId, Value> = read.into_iter().collect();
        let longest = (values.values())
            .filter_map(|value| match value {
                Value::Image(image) => Some(image.width().max(image.height())),
                _ => None,
            })
            .max()
            .ok_or_else(|| failed(format!("`{}` reads no picture", self.node)))?;
        let mut reduction = None;
        if longest > self.max_side {
            let factor = f64::from(longest) / f64::from(self.max_side);
            let how = &self.how;
            let kept = how.kept_pixels();
            let original = values.clone();
            for (port, value) in &mut values {
                let Value::Image(image) = value else {
                    continue;
                };
                let exact = kept.contains(port) || image.format() == PixelFormat::Gray32S;
                let side = |length: u32| ((f64::from(length) / factor).round() as u32).max(1);
                let (width, height) = (side(image.width()), side(image.height()));
                let scale = Affine2 {
                    a: f64::from(image.width()) / f64::from(width),
                    d: f64::from(image.height()) / f64::from(height),
                    ..Affine2::IDENTITY
                };
                let interpolation = if exact {
                    Interpolation::Nearest
                } else {
                    Interpolation::Area
                };
                let small = resample(image, width, height, &scale, interpolation, &options.cancel)
                    .map_err(|e| failed(e.message))?;
                *value = Value::Image(small);
            }
            how.reduce(&mut values, factor).map_err(failed)?;
            let adjusted = (values.iter())
                .filter(|(port, value)| {
                    !matches!(value, Value::Image(_))
                        && original.get(*port).map(Value::summary) != Some(value.summary())
                })
                .map(|(port, value)| (port.clone(), value.to_string()))
                .collect();
            reduction = Some(Reduction { factor, adjusted });
        }
        let (mut executor, inputs) = self.alone(values)?;
        let mut report = executor.run_observed(&inputs, options, made);
        // What came before it belongs to the preview, the probe does not.
        let mut nodes = before.nodes;
        nodes.retain(|node| node.node != self.node && node.status != NodeStatus::Skipped);
        nodes.append(&mut report.nodes);
        report.nodes = nodes;
        report.total_duration += before.total_duration;
        report.partial = true;
        Ok((reduction, report))
    }

    /// A workflow of only this node, every input of it given.
    fn alone(
        &self,
        values: BTreeMap<PortId, Value>,
    ) -> Result<(Executor, BTreeMap<InterfaceId, Value>), SessionError> {
        let mut workflow = Workflow::new("preview");
        let mut node = NodeInstance::of(self.kind.clone());
        let mut inputs = BTreeMap::new();
        for (port, value) in values {
            let Some(ty) = self.ports.get(&port) else {
                continue;
            };
            let id = InterfaceId::new(port.as_str())
                .map_err(|e| refused("preview-not-approximable", e.to_string()))?;
            let input = WorkflowInput {
                ty: ty.clone(),
                description: String::new(),
                default: None,
            };
            workflow.inputs.insert(id.clone(), input);
            node.inputs.insert(port, Binding::Input(id.clone()));
            inputs.insert(id, value);
        }
        workflow.nodes.insert(self.node.clone(), node);
        let compiled = compile(&workflow, &self.registry);
        let plan = compiled.plan.ok_or(SessionError::Invalid {
            diagnostics: compiled.diagnostics,
        })?;
        Ok((Executor::new(plan)?, inputs))
    }
}
