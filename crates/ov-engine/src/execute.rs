//! Sequential execution of a [`Plan`] with per-node instrumentation.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, Diagnostic, DiagnosticLevel, ExecContext, InterfaceId, Node, NodeError,
    NodeErrorKind, NodeFactory, NodeId, NodeTypeId, PortId, Resources, SubgraphId, Value,
    VariableId,
};
use serde::{Serialize, Serializer};

use crate::compile::{Plan, PlanVariable, Source, Step, VariableKind};
use crate::debug::{BreakWhen, DebugControl, DebugFrame};

/// Per-run settings.
#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    /// Directory against which nodes resolve relative paths.
    pub base_dir: PathBuf,
    pub cancel: CancellationToken,
    /// Values for configuration variables; the others keep their defaults.
    pub variables: BTreeMap<VariableId, Value>,
    /// Limits the run must stay within.
    pub budget: Budget,
    /// How much of what happened inside loops the report keeps.
    pub trace: TraceOptions,
    /// What nodes with effects act on. A node that asks for a resource
    /// that is not here fails with kind `io`.
    pub resources: Resources,
    /// Counters the run keeps up to date while it executes, for whoever
    /// watches it from another thread.
    pub progress: Option<Arc<RunProgress>>,
    /// Breakpoints and stepping ([`crate::debug`]); `None`: the run never
    /// pauses and pays nothing for the debugger.
    pub debug: Option<Arc<DebugControl>>,
    /// How much diagnostic output nodes produce (ADR 0045); results never
    /// depend on it. `Full` by default.
    pub diagnostics: DiagnosticLevel,
}

/// How far a run has come: counts that only grow. They say what has
/// happened, not how much is left — a run does not know that.
#[derive(Debug, Default)]
pub struct RunProgress {
    operations: AtomicU64,
    iterations: AtomicU64,
}

impl RunProgress {
    /// Nodes that have started executing, at every depth.
    pub fn operations(&self) -> u64 {
        self.operations.load(Ordering::Relaxed)
    }

    /// Loop iterations that have started.
    pub fn iterations(&self) -> u64 {
        self.iterations.load(Ordering::Relaxed)
    }
}

/// How much of a run its report describes.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceLevel {
    /// The result, the total duration, and the nodes and subgraph runs
    /// that failed. Nothing about what succeeded.
    Minimal,
    /// Every node at every depth with status, timing and error; loop
    /// iterations up to the bounds of [`TraceOptions`].
    #[default]
    Normal,
    /// As `normal`, and a short text of every output value of every node
    /// ([`NodeReport::outputs`]).
    Debug,
}

/// What a run records beyond the result of every node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceOptions {
    pub level: TraceLevel,
    /// How many node entries the report keeps for nodes inside subgraphs,
    /// over the whole run. Once reached, subgraph runs that complete are
    /// only counted ([`NodeReport::nested_omitted`]) and the report says
    /// that it was cut ([`ExecutionReport::trace_truncated`]). Runs that
    /// fail are always kept.
    pub max_entries: usize,
    /// At level `debug`: how many characters of a value are kept.
    pub max_value_chars: usize,
    /// How many iterations of one loop node are reported in
    /// [`NodeReport::nested`]. Further iterations run but only count in
    /// [`NodeReport::nested_omitted`]; an iteration that fails is always
    /// reported. This bounds the size of a report, not the run.
    pub max_iterations_per_node: usize,
    /// Keep the output values of nodes inside subgraphs in
    /// [`NodeReport::values`], for tools that inspect them (images,
    /// overlays). Bounded like the report: only runs that are kept carry
    /// values. Values are shared, never copied.
    pub keep_nested_values: bool,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            level: TraceLevel::Normal,
            max_entries: 20_000,
            max_value_chars: 120,
            max_iterations_per_node: 32,
            keep_nested_values: false,
        }
    }
}

/// Limits of one run. Exceeding one fails the node that would have gone
/// over it with an error of kind `budget`; nothing recovers from that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    /// How deep subgraphs may be nested at run time.
    pub max_call_depth: usize,
    /// How many nodes may execute in one run, counting those in subgraphs
    /// every time they run. Unlimited if absent.
    pub max_operations: Option<u64>,
    /// How long the run may take. Checked before every node; a node that
    /// is running is not interrupted. Unlimited if absent.
    pub max_duration: Option<Duration>,
    /// How many loop iterations all loops of one run may execute together,
    /// in addition to the bound every loop states itself. Unlimited if
    /// absent.
    pub max_loop_iterations: Option<u64>,
    /// The longest list a node may produce and a loop may iterate over.
    /// Unlimited if absent.
    pub max_collection_size: Option<usize>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_call_depth: 64,
            max_operations: None,
            max_duration: None,
            max_loop_iterations: None,
            max_collection_size: None,
        }
    }
}

/// What all graphs of one run share.
pub(crate) struct Shared {
    pub budget: Budget,
    pub diagnostics: DiagnosticLevel,
    pub trace: TraceOptions,
    pub resources: Resources,
    pub progress: Option<Arc<RunProgress>>,
    pub debug: Option<Arc<DebugControl>>,
    started: Instant,
    /// Time spent paused by the debugger, not counted against the budget
    /// or in durations.
    paused: Cell<Duration>,
    operations: Cell<u64>,
    iterations: Cell<u64>,
    /// Node entries kept so far for nodes inside subgraphs.
    entries: Cell<usize>,
    /// Whether a subgraph run was left out because of `max_entries`.
    truncated: Cell<bool>,
}

impl Shared {
    /// Accounts for one node about to execute.
    fn charge(&self) -> Result<(), NodeError> {
        let operations = self.operations.get().saturating_add(1);
        self.operations.set(operations);
        if let Some(progress) = &self.progress {
            progress.operations.store(operations, Ordering::Relaxed);
        }
        if let Some(limit) = self.budget.max_operations {
            if operations > limit {
                return Err(NodeError::budget(format!(
                    "the run is limited to {limit} node executions"
                )));
            }
        }
        if let Some(limit) = self.budget.max_duration {
            if self.started.elapsed().saturating_sub(self.paused.get()) > limit {
                return Err(NodeError::budget(format!(
                    "the run is limited to {} ms",
                    limit.as_millis()
                )));
            }
        }
        Ok(())
    }

    /// Accounts for one loop iteration about to start.
    pub fn charge_iteration(&self) -> Result<(), NodeError> {
        let iterations = self.iterations.get().saturating_add(1);
        self.iterations.set(iterations);
        if let Some(progress) = &self.progress {
            progress.iterations.store(iterations, Ordering::Relaxed);
        }
        match self.budget.max_loop_iterations {
            Some(limit) if iterations > limit => Err(NodeError::budget(format!(
                "the run is limited to {limit} loop iterations"
            ))),
            _ => Ok(()),
        }
    }

    /// A list of `length` items is about to be iterated over or produced.
    pub fn check_collection(&self, length: usize, what: &str) -> Result<(), NodeError> {
        match self.budget.max_collection_size {
            Some(limit) if length > limit => Err(NodeError::budget(format!(
                "{what} has {length} items; the run is limited to lists of {limit}"
            ))),
            _ => Ok(()),
        }
    }
}

/// The engine's side of a node execution, handed to nodes as their host.
/// Structured operations use it to run their subgraphs in the same run.
pub(crate) struct Host {
    pub shared: Rc<Shared>,
    /// Number of subgraphs around the graph being executed.
    pub depth: usize,
    /// The subgraph runs of the node that is executing.
    pub nested: RefCell<Vec<NestedRun>>,
    /// Subgraph runs of the node that is executing which completed but
    /// are not in `nested`.
    pub omitted: Cell<u64>,
    /// Time the node that is executing spent in subgraph runs, whether or
    /// not they are in `nested`.
    pub nested_time: Cell<Duration>,
    /// The subgraph runs around this graph, outermost first (debugger).
    pub frames: Vec<DebugFrame>,
    /// The values of each graph around this one when it ran the subgraph,
    /// outermost first, one per frame (debugger).
    around: Vec<Rc<crate::debug::FrameValues>>,
    /// The values of this graph as the structured operation executing now
    /// started (debugger only): what a pause inside it shows of this graph.
    here: RefCell<Option<Rc<crate::debug::FrameValues>>>,
    /// The node of this graph that is executing.
    pub current: RefCell<Option<NodeId>>,
}

impl Host {
    /// Keeps the report of one subgraph run, unless it is one more
    /// successful iteration than a report holds.
    pub fn record(&self, mut run: NestedRun) {
        self.nested_time
            .set(self.nested_time.get().saturating_add(run.duration));
        let trace = &self.shared.trace;
        let mut nested = self.nested.borrow_mut();
        if run.status != RunStatus::Completed {
            // What went wrong is always in the report.
            if trace.level == TraceLevel::Minimal {
                run.nodes.retain(|node| node.status == NodeStatus::Failed);
            }
            nested.push(run);
            return;
        }
        let entries = self.shared.entries.get().saturating_add(run.nodes.len());
        let over = entries > trace.max_entries;
        let full = run.iteration.is_some() && nested.len() >= trace.max_iterations_per_node;
        if trace.level == TraceLevel::Minimal || full || over {
            if over && trace.level != TraceLevel::Minimal {
                self.shared.truncated.set(true);
            }
            self.omitted.set(self.omitted.get().saturating_add(1));
        } else {
            self.shared.entries.set(entries);
            nested.push(run);
        }
    }

    fn new(
        shared: Rc<Shared>,
        depth: usize,
        frames: Vec<DebugFrame>,
        around: Vec<Rc<crate::debug::FrameValues>>,
    ) -> Self {
        Self {
            shared,
            depth,
            nested: RefCell::new(Vec::new()),
            omitted: Cell::new(0),
            nested_time: Cell::new(Duration::ZERO),
            frames,
            around,
            here: RefCell::new(None),
            current: RefCell::new(None),
        }
    }
}

/// One run of a subgraph by a structured operation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct NestedRun {
    pub subgraph: SubgraphId,
    /// What the subgraph is to the node that ran it, where the node could
    /// have run another: `then`, `else`, `case <value>`, `default`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
    /// Zero-based iteration, if a loop ran the subgraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number | null", optional))]
    pub iteration: Option<u64>,
    pub status: RunStatus,
    #[serde(rename = "duration_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration: Duration,
    /// One entry per node of the subgraph, in execution order.
    pub nodes: Vec<NodeReport>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Every node executed successfully.
    Completed,
    /// At least one node failed or the supplied inputs were unusable.
    Failed,
    /// Cancellation was requested before the run finished.
    Cancelled,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    Ok,
    Failed,
    /// Not executed because a dependency did not succeed or the run stopped.
    Skipped,
}

/// Whether a published output carries a trustworthy value.
///
/// This separates a *rejected part* (a valid `false` result) from an *invalid
/// inspection* (no result because processing failed).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Validity {
    Valid,
    Invalid { reason: String },
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct PublishedValue {
    #[cfg_attr(feature = "ts", ts(as = "Option<ov_core::ValueSummary>"))]
    pub value: Option<Value>,
    pub validity: Validity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct NodeReport {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    pub status: NodeStatus,
    /// Time spent inside the node's `execute`, measured with a monotonic
    /// clock: for a structured operation this includes the subgraphs it
    /// ran (inclusive time). Zero for skipped nodes.
    #[serde(rename = "duration_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration: Duration,
    /// `duration` without the time spent in subgraph runs (exclusive
    /// time): what the node itself cost. Equal to `duration` for a node
    /// that runs no subgraph. Summing this over all nodes at all depths
    /// counts no time twice.
    #[serde(rename = "exclusive_duration_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub exclusive_duration: Duration,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<NodeError>,
    /// At trace level `debug`: a short text of every output value. Images
    /// appear as their description, never as pixels.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "{ [key in string]?: string }", optional))]
    pub outputs: BTreeMap<PortId, String>,
    /// The subgraph runs of a structured operation, in the order they
    /// happened. Empty for every other node.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<NestedRun>,
    /// Subgraph runs that completed but are not in `nested` because the
    /// report keeps only so many ([`TraceOptions`]).
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub nested_omitted: u64,
    /// Diagnostic outputs the node was not asked to fill at the run's
    /// diagnostic level (ADR 0045): their value is the node's empty form,
    /// not a result. Never an output something reads: such an output
    /// raises the node's level instead.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Array<string>", optional))]
    pub omitted_diagnostics: Vec<PortId>,
    /// With [`TraceOptions::keep_nested_values`]: the output values of a
    /// node inside a subgraph, in port order. Never serialized (images
    /// do not pass through JSON); empty for top-level nodes, whose values
    /// go to the [`RunObserver`].
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub values: Vec<(PortId, Value)>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// The structured result of one run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct ExecutionReport {
    pub status: RunStatus,
    pub outputs: BTreeMap<InterfaceId, PublishedValue>,
    /// One entry per node, in execution order.
    pub nodes: Vec<NodeReport>,
    /// Wall time of the whole run, including engine overhead.
    #[serde(rename = "total_duration_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total_duration: Duration,
    /// Problems with the run as a whole (e.g. missing workflow inputs or
    /// configuration variables).
    pub diagnostics: Vec<Diagnostic>,
    /// How much of the run `nodes` describes.
    pub trace_level: TraceLevel,
    /// Whether subgraph runs were left out because the report reached
    /// [`TraceOptions::max_entries`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(type = "boolean", optional))]
    pub trace_truncated: bool,
}

impl ExecutionReport {
    /// Sum of node execution times; `total_duration` minus this is engine
    /// overhead (input gathering, conversions, bookkeeping).
    pub fn node_duration(&self) -> Duration {
        self.nodes.iter().map(|node| node.duration).sum()
    }
}

pub(crate) fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

fn as_nanos<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u64(nanos(*duration))
}

#[derive(Debug, thiserror::Error)]
#[error("cannot create node `{node}` of type `{node_type}`: {error}")]
pub struct InstantiateError {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    pub error: Box<NodeError>,
}

/// Receives nodes as they finish during [`Executor::run_observed`].
///
/// Called on the executing thread, outside the node's timed section, for
/// every node that was executed (not for skipped nodes). `outputs` holds the
/// values of all output ports of a successful node and is empty for a failed
/// one. Values are cheap to clone.
pub trait RunObserver {
    fn node_finished(&mut self, report: &NodeReport, outputs: &[(&PortId, &Value)]);
}

struct NoObserver;

impl RunObserver for NoObserver {
    fn node_finished(&mut self, _report: &NodeReport, _outputs: &[(&PortId, &Value)]) {}
}

/// The text a panic was raised with, when it has one.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(text) = payload.downcast_ref::<&str>() {
        text
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text
    } else {
        "no message"
    }
}

/// Stands in for a node that panicked and could not be created again:
/// it fails every execution with the original reason.
struct Poisoned(String);

impl Node for Poisoned {
    fn execute(&mut self, _ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        Err(NodeError::internal(format!(
            "the node cannot run again: {}",
            self.0
        )))
    }
}

/// A fresh instance for a node that panicked.
fn replacement(factory: &dyn NodeFactory, reason: &str) -> Box<dyn Node> {
    match catch_unwind(AssertUnwindSafe(|| factory.create())) {
        Ok(Ok(node)) => node,
        _ => Box::new(Poisoned(reason.to_owned())),
    }
}

/// Owns the node objects of one plan and runs it repeatedly. Node state
/// persists between runs until [`Executor::reset`].
pub struct Executor {
    plan: Arc<Plan>,
    nodes: Vec<Box<dyn Node>>,
    /// The steps whose node has executed since the last cleanup, in the
    /// order of their first execution.
    executed: Vec<usize>,
}

impl Executor {
    /// Creates one node object per plan step, and through the structured
    /// operations among them one per step of every subgraph run from here.
    pub fn new(plan: impl Into<Arc<Plan>>) -> Result<Self, InstantiateError> {
        let plan = plan.into();
        let mut nodes = Vec::with_capacity(plan.steps.len());
        for step in &plan.steps {
            let node = step.factory.create().map_err(|error| InstantiateError {
                node: step.node.clone(),
                node_type: step.node_type.clone(),
                error: Box::new(error),
            })?;
            nodes.push(node);
        }
        Ok(Self {
            plan,
            nodes,
            executed: Vec::new(),
        })
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Resets every node to its freshly created state.
    pub fn reset(&mut self) {
        for node in &mut self.nodes {
            node.reset();
        }
    }

    /// Executes the plan once.
    ///
    /// Nodes run in plan order on the calling thread. A failed node does not
    /// abort the run: nodes that depend on it are skipped, independent nodes
    /// still execute, and published outputs fed by a failed or skipped node
    /// are reported as invalid.
    pub fn run(
        &mut self,
        inputs: &BTreeMap<InterfaceId, Value>,
        options: &RunOptions,
    ) -> ExecutionReport {
        self.run_observed(inputs, options, &mut NoObserver)
    }

    /// Like [`Executor::run`], additionally reporting every node to
    /// `observer` as soon as it has finished. This is how tools obtain
    /// intermediate (unpublished) values.
    pub fn run_observed(
        &mut self,
        inputs: &BTreeMap<InterfaceId, Value>,
        options: &RunOptions,
        observer: &mut dyn RunObserver,
    ) -> ExecutionReport {
        let started = Instant::now();
        let mut diagnostics = Vec::new();

        let mut input_values: Vec<Option<Value>> = Vec::with_capacity(self.plan.inputs.len());
        for decl in &self.plan.inputs {
            let value = match inputs.get(&decl.id) {
                Some(value) if !value.has_type(&decl.ty) => {
                    diagnostics.push(
                        Diagnostic::error(
                            "type-mismatch",
                            format!(
                                "workflow input expects `{}` but received `{}`",
                                decl.ty,
                                value.value_type()
                            ),
                        )
                        .at_interface(&decl.id),
                    );
                    None
                }
                Some(value) => match decl.check.check(value, &decl.ty) {
                    Ok(()) => Some(value.clone()),
                    Err(problem) => {
                        diagnostics.push(
                            Diagnostic::error(
                                "invalid-value",
                                format!("workflow input received a malformed value: {problem}"),
                            )
                            .at_interface(&decl.id),
                        );
                        None
                    }
                },
                None => match &decl.default {
                    Some(default) => Some(default.clone()),
                    None => {
                        diagnostics.push(
                            Diagnostic::error(
                                "missing-workflow-input",
                                "no value supplied and the input has no default",
                            )
                            .at_interface(&decl.id),
                        );
                        None
                    }
                },
            };
            input_values.push(value);
        }
        for id in inputs.keys() {
            if !self.plan.inputs.iter().any(|decl| &decl.id == id) {
                diagnostics.push(
                    Diagnostic::error(
                        "unknown-workflow-input",
                        "the workflow declares no such input",
                    )
                    .at_interface(id),
                );
            }
        }
        let mut variable_values: Vec<Option<Result<Value, String>>> =
            Vec::with_capacity(self.plan.variables.len());
        for decl in &self.plan.variables {
            let VariableKind::Configuration { default } = &decl.kind else {
                variable_values.push(initial_value(decl));
                continue;
            };
            let value = match options.variables.get(&decl.id) {
                Some(value) if !value.has_type(&decl.ty) => Err(Diagnostic::error(
                    "type-mismatch",
                    format!(
                        "the variable is `{}` but received `{}`",
                        decl.ty,
                        value.value_type()
                    ),
                )),
                Some(value) => match decl.check.check(value, &decl.ty) {
                    Ok(()) => Ok(value.clone()),
                    Err(problem) => Err(Diagnostic::error(
                        "invalid-value",
                        format!("the variable received a malformed value: {problem}"),
                    )),
                },
                None => default.clone().ok_or_else(|| {
                    Diagnostic::error(
                        "missing-variable",
                        "no value supplied and the configuration variable has no default",
                    )
                }),
            };
            variable_values.push(Some(value.map_err(|diagnostic| {
                let message = diagnostic.message.clone();
                diagnostics.push(diagnostic.at_variable(&decl.id));
                message
            })));
        }
        for id in options.variables.keys() {
            match self.plan.variables.iter().find(|decl| &decl.id == id) {
                None => diagnostics.push(
                    Diagnostic::error("unknown-variable", "the workflow declares no such variable")
                        .at_variable(id),
                ),
                Some(decl) if !matches!(decl.kind, VariableKind::Configuration { .. }) => {
                    diagnostics.push(
                        Diagnostic::error(
                            "variable-not-configurable",
                            "only configuration variables can be set for a run",
                        )
                        .at_variable(id),
                    );
                }
                Some(_) => {}
            }
        }
        let host = Host::new(
            Rc::new(Shared {
                budget: options.budget.clone(),
                // A debug run keeps every diagnostic output: pausing to
                // look at a node is what they are for (ADR 0045).
                diagnostics: if options.debug.is_some() {
                    DiagnosticLevel::Full
                } else {
                    options.diagnostics
                },
                trace: options.trace.clone(),
                resources: options.resources.clone(),
                progress: options.progress.clone(),
                debug: options.debug.clone(),
                started,
                paused: Cell::new(Duration::ZERO),
                operations: Cell::new(0),
                iterations: Cell::new(0),
                entries: Cell::new(0),
                truncated: Cell::new(false),
            }),
            0,
            Vec::new(),
            Vec::new(),
        );
        let mut report = self.run_steps(
            Prepared {
                inputs: input_values,
                variables: variable_values,
                diagnostics,
            },
            &host,
            &options.cancel,
            &options.base_dir,
            observer,
            started,
        );
        report.trace_truncated = host.shared.truncated.get();
        if options.trace.level == TraceLevel::Minimal {
            report
                .nodes
                .retain(|node| node.status == NodeStatus::Failed);
        }
        // However the run ended, what its nodes acquired is released.
        for (node, error) in self.finish() {
            report.diagnostics.push(
                Diagnostic::warning(
                    "cleanup-failed",
                    format!(
                        "the node could not release what it held for the run: {}",
                        error.message
                    ),
                )
                .at_node(&node),
            );
        }
        report
    }

    /// Tells every node that executed since the last call that the run is
    /// over, last one first, and returns the nodes that failed to clean up.
    /// A structured operation passes this on to the subgraphs it ran.
    pub(crate) fn finish(&mut self) -> Vec<(NodeId, NodeError)> {
        let mut failures = Vec::new();
        for index in std::mem::take(&mut self.executed).into_iter().rev() {
            let (Some(node), Some(step)) = (self.nodes.get_mut(index), self.plan.steps.get(index))
            else {
                continue;
            };
            // Extension code: a panic here must not unwind into the host.
            match catch_unwind(AssertUnwindSafe(|| node.end_run())) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => failures.push((step.node.clone(), error)),
                Err(payload) => {
                    let message = format!("the node panicked: {}", panic_message(&*payload));
                    *node = replacement(step.factory.as_ref(), &message);
                    failures.push((step.node.clone(), NodeError::internal(message)));
                }
            }
        }
        failures
    }

    /// Executes the plan as a subgraph of a run in progress. `inputs` are
    /// the values of the calling node's ports, already checked and
    /// converted by the graph that contains it.
    pub(crate) fn run_nested(
        &mut self,
        inputs: &[(PortId, Value)],
        parent: &Host,
        frame: (&SubgraphId, Option<&str>, Option<u64>),
        cancel: &CancellationToken,
        base_dir: &Path,
    ) -> ExecutionReport {
        let started = Instant::now();
        let input_values = self
            .plan
            .inputs
            .iter()
            .map(|decl| {
                inputs
                    .iter()
                    .find(|(port, _)| port.as_str() == decl.id.as_str())
                    .map(|(_, value)| value.clone())
                    .or_else(|| decl.default.clone())
            })
            .collect();
        let around = match (&parent.shared.debug, parent.here.borrow().as_ref()) {
            (Some(_), Some(here)) => {
                let mut around = parent.around.clone();
                around.push(Rc::clone(here));
                around
            }
            _ => Vec::new(),
        };
        let frames = match &parent.shared.debug {
            // Only a debugged run needs to know where it is.
            Some(_) => {
                let (subgraph, label, iteration) = frame;
                let mut frames = parent.frames.clone();
                frames.push(DebugFrame {
                    node: parent
                        .current
                        .borrow()
                        .clone()
                        .unwrap_or_else(|| subgraph_node(subgraph)),
                    subgraph: subgraph.clone(),
                    label: label.map(str::to_owned),
                    iteration,
                });
                frames
            }
            None => Vec::new(),
        };
        let host = Host::new(Rc::clone(&parent.shared), parent.depth + 1, frames, around);
        let prepared = Prepared {
            inputs: input_values,
            variables: self.plan.variables.iter().map(initial_value).collect(),
            diagnostics: Vec::new(),
        };
        self.run_steps(prepared, &host, cancel, base_dir, &mut NoObserver, started)
    }

    fn run_steps(
        &mut self,
        prepared: Prepared,
        host: &Host,
        cancel: &CancellationToken,
        base_dir: &Path,
        observer: &mut dyn RunObserver,
        started: Instant,
    ) -> ExecutionReport {
        let Prepared {
            inputs: input_values,
            variables: variable_values,
            diagnostics,
        } = prepared;
        let inputs_ok = diagnostics.is_empty();
        let paused_at_start = host.shared.paused.get();

        let mut values = RunValues {
            variables: &self.plan.variables,
            slots: vec![None; self.plan.slot_count],
            inputs: input_values,
            variable_values,
        };
        let mut reports: Vec<NodeReport> = Vec::with_capacity(self.plan.steps.len());
        let mut cancelled = false;

        for (index, step) in self.plan.steps.iter().enumerate() {
            cancelled = cancelled || cancel.is_cancelled();
            let blocked = !inputs_ok
                || cancelled
                || step
                    .deps
                    .iter()
                    .any(|dep| reports[*dep].status != NodeStatus::Ok);
            if blocked {
                reports.push(NodeReport {
                    node: step.node.clone(),
                    node_type: step.node_type.clone(),
                    status: NodeStatus::Skipped,
                    duration: Duration::ZERO,
                    exclusive_duration: Duration::ZERO,
                    error: None,
                    outputs: BTreeMap::new(),
                    nested: Vec::new(),
                    nested_omitted: 0,
                    omitted_diagnostics: Vec::new(),
                    values: Vec::new(),
                });
                continue;
            }

            if let Some(debug) = &host.shared.debug {
                let waited = debug.reach(
                    &host.frames,
                    &host.around,
                    &step.node,
                    BreakWhen::Before,
                    cancel,
                    || frame_values(&self.plan, &reports, &values),
                );
                host.shared.paused.set(host.shared.paused.get() + waited);
                // Cancelled while paused: the node does not run.
                if cancel.is_cancelled() {
                    cancelled = true;
                    reports.push(NodeReport {
                        node: step.node.clone(),
                        node_type: step.node_type.clone(),
                        status: NodeStatus::Skipped,
                        duration: Duration::ZERO,
                        exclusive_duration: Duration::ZERO,
                        error: None,
                        outputs: BTreeMap::new(),
                        nested: Vec::new(),
                        nested_omitted: 0,
                        omitted_diagnostics: Vec::new(),
                        values: Vec::new(),
                    });
                    continue;
                }
                *host.current.borrow_mut() = Some(step.node.clone());
            }
            let paused_before = host.shared.paused.get();
            let gathered = host
                .shared
                .charge()
                .and_then(|()| gather_inputs(step, &mut values));
            // A pause inside the subgraphs this node runs shows this graph
            // as it is now.
            if host.shared.debug.is_some() && step.runs_bodies {
                *host.here.borrow_mut() =
                    Some(Rc::new(frame_values(&self.plan, &reports, &values)));
            }
            let mut produced: Vec<(PortId, Value)> = Vec::with_capacity(step.outputs.len());
            if gathered.is_ok() && !self.executed.contains(&index) {
                self.executed.push(index);
            }
            let node = &mut self.nodes[index];
            let node_started = Instant::now();
            // A diagnostic output something reads is filled at any level.
            let level = step
                .required_diagnostics
                .map_or(host.shared.diagnostics, |required| {
                    required.max(host.shared.diagnostics)
                });
            let result = gathered.and_then(|gathered| {
                let ctx = ExecContext::new(&gathered, &mut produced, cancel, base_dir)
                    .with_output_types(&step.output_types)
                    .with_overlays(&self.plan.overlays)
                    .with_structures(&self.plan.structures)
                    .with_inference_backends(&self.plan.backends)
                    .with_diagnostics(level)
                    .with_host(host);
                // Host resources are reachable only by nodes that declare
                // side effects: what recomputation and effect ordering rely
                // on is then enforced, not trusted.
                let mut ctx = if step.side_effects {
                    ctx.with_resources(&host.shared.resources)
                } else {
                    ctx.refusing_resources()
                };
                // A panic in extension code fails this node instead of
                // unwinding through the engine and its host.
                match catch_unwind(AssertUnwindSafe(|| node.execute(&mut ctx))) {
                    Ok(result) => result,
                    Err(payload) => {
                        let message = format!("the node panicked: {}", panic_message(&*payload));
                        // What the panic left of the node's state is
                        // unknown: the instance is not used again.
                        *node = replacement(step.factory.as_ref(), &message);
                        Err(NodeError::internal(message))
                    }
                }
            });
            // Pauses inside a subgraph run of this node are not its time.
            let duration = node_started
                .elapsed()
                .saturating_sub(host.shared.paused.get() - paused_before);
            let result = result
                .and_then(|()| {
                    produced.iter().try_for_each(|(port, value)| match value {
                        Value::List(list) => host
                            .shared
                            .check_collection(list.len(), &format!("output `{port}`")),
                        _ => Ok(()),
                    })
                })
                .and_then(|()| store_outputs(step, produced, &mut values.slots))
                .map(|()| {
                    // A `set`: the variable now holds what the node produced.
                    let written = step
                        .outputs
                        .first()
                        .and_then(|output| values.slots.get(output.slot).cloned().flatten());
                    if let (Some(variable), Some(value)) = (step.writes, written) {
                        if let Some(entry) = values.variable_values.get_mut(variable) {
                            *entry = Some(Ok(value));
                        }
                    }
                });

            let (status, error) = match result {
                Ok(()) => (NodeStatus::Ok, None),
                Err(error) => {
                    if error.kind == NodeErrorKind::Cancelled {
                        cancelled = true;
                    }
                    (NodeStatus::Failed, Some(error))
                }
            };
            let mut report = NodeReport {
                node: step.node.clone(),
                node_type: step.node_type.clone(),
                status,
                duration,
                exclusive_duration: duration.saturating_sub(host.nested_time.take()),
                error,
                outputs: BTreeMap::new(),
                nested: host.nested.take(),
                nested_omitted: host.omitted.take(),
                omitted_diagnostics: if status == NodeStatus::Ok {
                    step.outputs
                        .iter()
                        .filter(|output| output.diagnostic.is_some_and(|needed| level < needed))
                        .map(|output| output.port.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                values: Vec::new(),
            };
            let outputs: Vec<(&PortId, &Value)> = if status == NodeStatus::Ok {
                step.outputs
                    .iter()
                    .filter_map(|output| Some((&output.port, values.slots[output.slot].as_ref()?)))
                    .collect()
            } else {
                Vec::new()
            };
            if host.shared.trace.level == TraceLevel::Debug {
                let limit = host.shared.trace.max_value_chars;
                for (port, value) in &outputs {
                    let text = value.to_string();
                    let text = match text.char_indices().nth(limit) {
                        Some((end, _)) => format!("{}…", &text[..end]),
                        None => text,
                    };
                    report.outputs.insert((*port).clone(), text);
                }
            }
            observer.node_finished(&report, &outputs);
            if host.depth > 0 && host.shared.trace.keep_nested_values {
                report.values = outputs
                    .iter()
                    .map(|(port, value)| ((*port).clone(), (*value).clone()))
                    .collect();
            }
            reports.push(report);
            if let Some(debug) = &host.shared.debug {
                if status == NodeStatus::Ok {
                    let waited = debug.reach(
                        &host.frames,
                        &host.around,
                        &step.node,
                        BreakWhen::After,
                        cancel,
                        || frame_values(&self.plan, &reports, &values),
                    );
                    host.shared.paused.set(host.shared.paused.get() + waited);
                    cancelled = cancelled || cancel.is_cancelled();
                }
            }
        }

        let mut outputs = BTreeMap::new();
        for output in &self.plan.outputs {
            let producer = &reports[output.step];
            let published = match (producer.status, values.slots[output.slot].as_ref()) {
                (NodeStatus::Ok, Some(value)) => {
                    let converted = match &output.conversion {
                        Some(conversion) => conversion.apply(value),
                        None => Ok(value.clone()),
                    };
                    match converted {
                        Ok(value) => PublishedValue {
                            value: Some(value),
                            validity: Validity::Valid,
                            unit: output.unit.clone(),
                        },
                        Err(error) => invalid(output.unit.clone(), error.message),
                    }
                }
                (NodeStatus::Failed, _) => invalid(
                    output.unit.clone(),
                    format!("source node `{}` failed", producer.node),
                ),
                _ => invalid(
                    output.unit.clone(),
                    format!("source node `{}` did not run", producer.node),
                ),
            };
            outputs.insert(output.id.clone(), published);
        }

        let status = if cancelled {
            RunStatus::Cancelled
        } else if !inputs_ok || reports.iter().any(|r| r.status == NodeStatus::Failed) {
            RunStatus::Failed
        } else {
            RunStatus::Completed
        };

        ExecutionReport {
            status,
            outputs,
            nodes: reports,
            total_duration: started
                .elapsed()
                .saturating_sub(host.shared.paused.get() - paused_at_start),
            diagnostics,
            trace_level: host.shared.trace.level,
            trace_truncated: false,
        }
    }
}

/// The values a run starts from.
struct Prepared {
    inputs: Vec<Option<Value>>,
    /// The values of configuration variables, `None` for the others.
    variables: Vec<Option<Result<Value, String>>>,
    /// What is wrong with the values supplied. Nothing runs if anything is.
    diagnostics: Vec<Diagnostic>,
}

fn invalid(unit: Option<String>, reason: String) -> PublishedValue {
    PublishedValue {
        value: None,
        validity: Validity::Invalid { reason },
        unit,
    }
}

/// What a variable holds before anything has run: the initial value of a
/// state variable, nothing for the others.
fn initial_value(variable: &PlanVariable) -> Option<Result<Value, String>> {
    match &variable.kind {
        VariableKind::State {
            initial: Some(value),
        } => Some(Ok(value.clone())),
        _ => None,
    }
}

/// The values of one run: node outputs, workflow inputs and variables.
struct RunValues<'a> {
    variables: &'a [PlanVariable],
    slots: Vec<Option<Value>>,
    inputs: Vec<Option<Value>>,
    /// `None` until evaluated. A variable is evaluated at most once per run
    /// and a failure is remembered like a value.
    variable_values: Vec<Option<Result<Value, String>>>,
}

impl RunValues<'_> {
    fn read(&mut self, source: &Source) -> Result<Value, String> {
        match source {
            Source::Const(value) => Ok(value.clone()),
            Source::Slot(slot) => self
                .slots
                .get(*slot)
                .cloned()
                .flatten()
                .ok_or_else(|| "the source node produced no value".to_owned()),
            Source::WorkflowInput(index) => self
                .inputs
                .get(*index)
                .cloned()
                .flatten()
                .ok_or_else(|| "the workflow input has no value".to_owned()),
            Source::Variable(index) => self.variable(*index),
            Source::Expression(expression) => expression
                .compiled
                .evaluate(&mut |source: &Source| self.read(source))
                .map_err(|error| format!("expression: {}", error.describe(&expression.text))),
        }
    }

    /// Evaluates a variable and everything it reads, without recursion: the
    /// length of a chain of variables is under the author's control.
    fn variable(&mut self, index: usize) -> Result<Value, String> {
        let variables = self.variables;
        let mut pending = vec![index];
        while let Some(&current) = pending.last() {
            let Some(decl) = variables.get(current) else {
                return Err("the plan refers to a variable it does not contain".to_owned());
            };
            if matches!(self.variable_values.get(current), Some(Some(_))) {
                pending.pop();
                continue;
            }
            let unevaluated: Vec<usize> = decl
                .reads
                .iter()
                .copied()
                .filter(|read| matches!(self.variable_values.get(*read), Some(None)))
                .collect();
            if !unevaluated.is_empty() {
                pending.extend(unevaluated);
                continue;
            }
            let result = match &decl.kind {
                VariableKind::Computed { source, conversion } => {
                    self.read_direct(source).and_then(|value| match conversion {
                        Some(conversion) => conversion.apply(&value).map_err(|error| error.message),
                        None => Ok(value),
                    })
                }
                VariableKind::Constant
                | VariableKind::Configuration { .. }
                | VariableKind::State { .. } => Err("the variable has no value".to_owned()),
            }
            .map_err(|message| format!("variable `{}`: {message}", decl.id));
            if let Some(entry) = self.variable_values.get_mut(current) {
                *entry = Some(result);
            }
            pending.pop();
        }
        match self.variable_values.get(index) {
            Some(Some(result)) => result.clone(),
            _ => Err("the variable was not evaluated".to_owned()),
        }
    }

    /// Reads a source whose variables have all been evaluated.
    fn read_direct(&mut self, source: &Source) -> Result<Value, String> {
        match source {
            Source::Variable(index) => match self.variable_values.get(*index) {
                Some(Some(result)) => result.clone(),
                _ => Err("the variable was not evaluated".to_owned()),
            },
            other => self.read(other),
        }
    }
}

fn gather_inputs(
    step: &Step,
    values: &mut RunValues<'_>,
) -> Result<Vec<(PortId, Value)>, NodeError> {
    let mut gathered = Vec::with_capacity(step.inputs.len());
    for input in &step.inputs {
        let value = values.read(&input.source).map_err(|message| {
            NodeError::invalid_input(format!("input `{}`: {message}", input.port))
        })?;
        let value = match &input.conversion {
            Some(conversion) => conversion.apply(&value)?,
            None => value,
        };
        gathered.push((input.port.clone(), value));
    }
    Ok(gathered)
}

/// Checks the node honoured its declared outputs and moves them into slots.
fn store_outputs(
    step: &Step,
    produced: Vec<(PortId, Value)>,
    slots: &mut [Option<Value>],
) -> Result<(), NodeError> {
    for (port, _) in &produced {
        if !step.outputs.iter().any(|output| &output.port == port) {
            return Err(NodeError::internal(format!(
                "node type `{}` set undeclared output `{port}`",
                step.node_type
            )));
        }
    }
    let mut produced = produced;
    for output in &step.outputs {
        let Some(position) = produced.iter().position(|(port, _)| port == &output.port) else {
            return Err(NodeError::internal(format!(
                "node type `{}` did not set output `{}`",
                step.node_type, output.port
            )));
        };
        let (_, value) = produced.swap_remove(position);
        if !value.has_type(&output.ty) {
            return Err(NodeError::internal(format!(
                "node type `{}` set output `{}` to `{}` but declares `{}`",
                step.node_type,
                output.port,
                value.value_type(),
                output.ty
            )));
        }
        if let Err(problem) = output.check.check(&value, &output.ty) {
            return Err(NodeError::internal(format!(
                "node type `{}` set output `{}` to a malformed value: {problem}",
                step.node_type, output.port
            )));
        }
        slots[output.slot] = Some(value);
    }
    Ok(())
}

/// A node id for a frame whose operation is unknown (never expected: the
/// executor sets the current node before a node can run a subgraph).
fn subgraph_node(subgraph: &SubgraphId) -> NodeId {
    NodeId::new(subgraph.as_str()).unwrap_or_else(|_| unreachable_node())
}

#[allow(clippy::expect_used)]
fn unreachable_node() -> NodeId {
    NodeId::new("node").expect("`node` is a valid identifier")
}

/// The values of a graph that is executing: outputs of its nodes that
/// have run, in run order, and its variables that hold a value.
fn frame_values(
    plan: &Plan,
    reports: &[NodeReport],
    values: &RunValues<'_>,
) -> crate::debug::FrameValues {
    let mut outputs = Vec::new();
    for (step, report) in plan.steps.iter().zip(reports) {
        if report.status != NodeStatus::Ok {
            continue;
        }
        for output in &step.outputs {
            if let Some(value) = values.slots.get(output.slot).cloned().flatten() {
                outputs.push((step.node.clone(), output.port.clone(), value));
            }
        }
    }
    let variables = plan
        .variables
        .iter()
        .zip(&values.variable_values)
        .filter_map(|(decl, value)| match value {
            Some(Ok(value)) => Some((decl.id.clone(), value.clone())),
            _ => None,
        })
        .collect();
    (outputs, variables)
}
