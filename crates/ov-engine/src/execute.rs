//! Execution of a [`Plan`] with per-node instrumentation: what a run is given,
//! what its report says, and the [`Executor`] that owns the nodes. How the
//! steps are run is in [`crate::schedule`].

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, ContentKey, Copies, Diagnostic, DiagnosticLevel, ExecContext, InterfaceId,
    Node, NodeError, NodeFactory, NodeId, NodeTypeId, PortId, Resources, SubgraphId, Value,
    VariableId, threads,
};
use serde::{Serialize, Serializer};

use crate::cache::{Cache, CacheOutcome};
use crate::compile::{Plan, PlanVariable, Step, VariableKind};
use crate::debug::{DebugControl, DebugFrame, FrameValues};
use crate::schedule::{self, GraphState, Nodes, Prepared, RunValues};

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
    /// How many steps may run at the same time; 0: as many as the process has
    /// threads for ([`ov_core::threads`]), 1: one after the other. The result
    /// is the same.
    pub threads: usize,
    /// Results of earlier runs to use again, and where those of this one are
    /// kept (ADR 0075). `None`: everything is computed.
    pub cache: Option<Arc<Cache>>,
    /// Something is only tried: what the cache holds is used and added to, but
    /// the next run is not explained by it. Without this a run after a preview
    /// on a smaller picture says that the picture changed.
    pub tentative: bool,
    /// The nodes whose results are wanted; only they and what they depend on
    /// run. `None`: the whole workflow. A restricted run is not an inspection:
    /// its report says so ([`ExecutionReport::partial`]).
    pub target: Option<BTreeSet<NodeId>>,
    /// What happens to nodes with effects.
    pub effects: EffectPolicy,
    /// A node of the workflow's own graph that does not run: what it would
    /// have read is kept instead ([`InputProbe`]).
    pub probe: Option<Arc<InputProbe>>,
}

/// Finds what a node reads without running it: for a preview that gives it
/// something else, or to run it alone. The run that carries it fails at the
/// node with `probed`; what the node depends on has run.
#[derive(Debug)]
pub struct InputProbe {
    node: NodeId,
    found: Mutex<Option<Vec<(PortId, Value)>>>,
}

impl InputProbe {
    pub fn new(node: NodeId) -> Arc<Self> {
        Arc::new(Self {
            node,
            found: Mutex::new(None),
        })
    }

    /// The value of every input port, with defaults; once. `None` when the
    /// run did not come that far.
    pub fn take(&self) -> Option<Vec<(PortId, Value)>> {
        self.lock().take()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Vec<(PortId, Value)>>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_of(&self, node: &NodeId) -> bool {
        node == &self.node
    }

    /// Keeps `inputs` when they are those of the node.
    pub(crate) fn stop(
        &self,
        node: &NodeId,
        inputs: Vec<(PortId, Value)>,
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        if node != &self.node {
            return Ok(inputs);
        }
        *self.lock() = Some(inputs);
        Err(NodeError::processing("only what it reads was asked for").with_code("probed"))
    }
}

/// What a run does with nodes that have effects.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectPolicy {
    /// They run.
    #[default]
    Allow,
    /// They are skipped, and so is what depends on them: for a run that only
    /// looks (a preview, a trial).
    Refuse,
}

/// Why a step did not run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Something it depends on failed or was skipped.
    Dependency,
    /// The run was cancelled before it could start.
    Cancelled,
    /// The values supplied to the run are not usable.
    InvalidInputs,
    /// Nothing that was asked for needs it ([`RunOptions::target`]).
    NotRequested,
    /// It has effects and the run allows none ([`EffectPolicy::Refuse`]).
    EffectsRefused,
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

/// What all graphs of one run share, on every thread of it.
pub(crate) struct Shared {
    pub budget: Budget,
    pub diagnostics: DiagnosticLevel,
    pub trace: TraceOptions,
    pub resources: Resources,
    pub progress: Option<Arc<RunProgress>>,
    pub debug: Option<Arc<DebugControl>>,
    pub cancel: CancellationToken,
    pub base_dir: PathBuf,
    pub cache: Option<Arc<Cache>>,
    pub effects: EffectPolicy,
    pub probe: Option<Arc<InputProbe>>,
    /// How many threads may work on the run.
    pub threads: usize,
    /// No order in which loops run their iterations can reach a limit that
    /// running them one after the other would not.
    within_limits: bool,
    /// Threads working on it beside the calling one.
    helpers: AtomicUsize,
    /// The threads that worked on it, in the order they came: their position
    /// is their number in the report.
    lanes: Mutex<Vec<ThreadId>>,
    started: Instant,
    /// Time spent paused by the debugger in nanoseconds, not counted against
    /// the budget or in durations.
    paused: AtomicU64,
    operations: AtomicU64,
    iterations: AtomicU64,
    /// Node entries kept so far for nodes inside subgraphs.
    entries: AtomicUsize,
    /// Whether a subgraph run was left out because of `max_entries`.
    truncated: AtomicBool,
}

/// Another thread for a run, until its job ends.
pub(crate) struct Helper {
    lease: threads::Lease,
    place: HelperPlace,
}

struct HelperPlace(Arc<Shared>);

impl Drop for HelperPlace {
    fn drop(&mut self) {
        self.0.helpers.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Helper {
    pub fn run(self, job: impl FnOnce() + Send + 'static) {
        let Self { lease, place } = self;
        threads::run_on(lease, move || {
            let _place = place;
            job();
        });
    }
}

impl Shared {
    fn new(options: &RunOptions, plan: &Plan, started: Instant) -> Self {
        let threads = match options.threads {
            0 => threads::capacity(),
            n => n,
        };
        Self {
            budget: options.budget.clone(),
            // A debug run keeps every diagnostic output: pausing to look at a
            // node is what they are for (ADR 0045).
            diagnostics: if options.debug.is_some() {
                DiagnosticLevel::Full
            } else {
                options.diagnostics
            },
            trace: options.trace.clone(),
            resources: options.resources.clone(),
            progress: options.progress.clone(),
            debug: options.debug.clone(),
            cancel: options.cancel.clone(),
            base_dir: options.base_dir.clone(),
            cache: options.cache.clone(),
            effects: options.effects,
            probe: options.probe.clone(),
            threads,
            within_limits: {
                let most = plan.most();
                let fits = |limit: Option<u64>, most| limit.is_none_or(|limit| most <= limit);
                fits(options.budget.max_operations, most.operations)
                    && fits(options.budget.max_loop_iterations, most.iterations)
            },
            helpers: AtomicUsize::new(0),
            lanes: Mutex::new(vec![std::thread::current().id()]),
            started,
            paused: AtomicU64::new(0),
            operations: AtomicU64::new(0),
            iterations: AtomicU64::new(0),
            entries: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
        }
    }

    /// Whether a loop may run iterations at the same time. An iteration that
    /// follows a failed one is then run though it would not have been; where
    /// that could use up a limit of the run, it must not happen.
    pub fn may_race(&self) -> bool {
        self.threads > 1 && self.debug.is_none() && self.within_limits
    }

    /// Time since the run started, without pauses.
    pub fn elapsed(&self) -> Duration {
        self.at(Instant::now())
    }

    /// The same for a moment.
    pub fn at(&self, moment: Instant) -> Duration {
        moment
            .saturating_duration_since(self.started)
            .saturating_sub(self.paused())
    }

    pub fn paused(&self) -> Duration {
        Duration::from_nanos(self.paused.load(Ordering::Relaxed))
    }

    pub fn add_pause(&self, waited: Duration) {
        self.paused.fetch_add(nanos(waited), Ordering::Relaxed);
    }

    /// The number of the current thread in this run; the calling one is 0.
    pub fn thread(&self) -> u32 {
        let this = std::thread::current().id();
        let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        let position = lanes.iter().position(|id| *id == this).unwrap_or_else(|| {
            lanes.push(this);
            lanes.len() - 1
        });
        u32::try_from(position).unwrap_or(u32::MAX)
    }

    /// Another thread for this run, if it may have one more and the process
    /// has one free.
    pub fn helper(self: &Arc<Self>) -> Option<Helper> {
        let more = self.threads.saturating_sub(1);
        // Counted first: whoever is over the limit takes it back.
        let before = self.helpers.fetch_add(1, Ordering::AcqRel);
        let place = HelperPlace(Arc::clone(self));
        if before >= more {
            return None;
        }
        let lease = threads::lease(1);
        (lease.extra() == 1).then_some(Helper { lease, place })
    }

    /// Accounts for one node about to execute.
    pub fn charge(&self) -> Result<(), NodeError> {
        let operations = self.operations.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(progress) = &self.progress {
            progress.operations.fetch_max(operations, Ordering::Relaxed);
        }
        if let Some(limit) = self.budget.max_operations {
            if operations > limit {
                return Err(NodeError::budget(format!(
                    "the run is limited to {limit} node executions"
                )));
            }
        }
        if let Some(limit) = self.budget.max_duration {
            if self.elapsed() > limit {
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
        let iterations = self.iterations.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(progress) = &self.progress {
            progress.iterations.fetch_max(iterations, Ordering::Relaxed);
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
/// Structured operations use it to run their subgraphs in the same run. Every
/// thread that works on a graph has its own.
pub(crate) struct Host {
    pub shared: Arc<Shared>,
    /// Number of subgraphs around the graph being executed.
    pub depth: usize,
    /// Where the graph is in the workflow, for the cache: empty, or the path
    /// of the node that runs it with a slash.
    pub place: String,
    /// How the inputs of the node that is executing are recognised, in port
    /// order (only with a cache).
    pub input_keys: RefCell<Vec<Option<ContentKey>>>,
    /// The files read by the nodes of subgraphs the executing node ran.
    files: RefCell<BTreeSet<PathBuf>>,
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
    pub around: Vec<Arc<FrameValues>>,
    /// The values of this graph as the structured operation executing now
    /// started (debugger only): what a pause inside it shows of this graph.
    pub here: RefCell<Option<Arc<FrameValues>>>,
    /// The node of this graph that is executing.
    pub current: RefCell<Option<NodeId>>,
    /// The number of the thread, once asked for.
    thread: Cell<Option<u32>>,
}

impl Host {
    pub fn new(shared: Arc<Shared>, depth: usize, place: String) -> Self {
        Self {
            shared,
            depth,
            place,
            input_keys: RefCell::default(),
            files: RefCell::default(),
            nested: RefCell::default(),
            omitted: Cell::new(0),
            nested_time: Cell::new(Duration::ZERO),
            frames: Vec::new(),
            around: Vec::new(),
            here: RefCell::new(None),
            current: RefCell::new(None),
            thread: Cell::new(None),
        }
    }

    /// The number of this thread in the run.
    pub fn thread(&self) -> u32 {
        self.thread.get().unwrap_or_else(|| {
            let number = self.shared.thread();
            self.thread.set(Some(number));
            number
        })
    }

    /// Notes files something in this graph read.
    pub fn named(&self, files: impl IntoIterator<Item = PathBuf>) {
        self.files.borrow_mut().extend(files);
    }

    pub fn take_files(&self) -> BTreeSet<PathBuf> {
        self.files.take()
    }

    /// Keeps the report of one subgraph run and counts its time as time the
    /// node spent in subgraphs.
    pub fn record(&self, run: NestedRun) {
        self.spend(run.duration);
        self.keep(run);
    }

    /// Counts time spent in subgraph runs: of several at once, the time from
    /// the first to the last.
    pub fn spend(&self, time: Duration) {
        self.nested_time
            .set(self.nested_time.get().saturating_add(time));
    }

    /// Counts a subgraph run that completed and whose report is not kept.
    pub fn omit(&self) {
        self.omitted.set(self.omitted.get().saturating_add(1));
    }

    /// Keeps the report of one subgraph run, unless it is one more
    /// successful iteration than a report holds.
    pub fn keep(&self, mut run: NestedRun) {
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
        let added = run.nodes.len();
        let entries = self.shared.entries.load(Ordering::Relaxed) + added;
        let over = entries > trace.max_entries;
        let full = run.iteration.is_some() && nested.len() >= trace.max_iterations_per_node;
        if trace.level == TraceLevel::Minimal || full || over {
            if over && trace.level != TraceLevel::Minimal {
                self.shared.truncated.store(true, Ordering::Relaxed);
            }
            self.omit();
        } else {
            self.shared.entries.fetch_add(added, Ordering::Relaxed);
            nested.push(run);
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
    /// When it started, since the start of the whole run.
    #[serde(rename = "started_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub started: Duration,
    #[serde(rename = "duration_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration: Duration,
    /// One entry per node of the subgraph, in execution order.
    pub nodes: Vec<NodeReport>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
    /// When everything it depends on was there, since the start of the whole
    /// run (pauses of the debugger left out, as in every time here).
    #[serde(rename = "ready_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ready: Duration,
    /// When it started; from `ready` until then it waited for a thread or for
    /// its turn.
    #[serde(rename = "started_ns", serialize_with = "as_nanos")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub started: Duration,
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
    /// The thread it ran on, numbered within the run; 0 is the one that
    /// called the engine.
    pub thread: u32,
    /// Bytes that were copied on its thread while it ran, by reason
    /// ([`ov_core::memory`]); copies a library makes by itself are not seen.
    #[serde(skip_serializing_if = "no_copies")]
    #[cfg_attr(feature = "ts", ts(type = "{ [key in string]?: number }", optional))]
    pub copies: Copies,
    /// Why it did not run, for a skipped node.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub skipped: Option<SkipReason>,
    /// With a cache: whether its result was taken from there, and if not,
    /// why it ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cache: Option<CacheOutcome>,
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

impl NodeReport {
    pub(crate) fn skipped(node: NodeId, node_type: NodeTypeId, reason: SkipReason) -> Self {
        Self {
            node,
            node_type,
            status: NodeStatus::Skipped,
            ready: Duration::ZERO,
            started: Duration::ZERO,
            duration: Duration::ZERO,
            exclusive_duration: Duration::ZERO,
            thread: 0,
            copies: Copies::default(),
            skipped: Some(reason),
            cache: None,
            error: None,
            outputs: BTreeMap::new(),
            nested: Vec::new(),
            nested_omitted: 0,
            omitted_diagnostics: Vec::new(),
            values: Vec::new(),
        }
    }
}

fn no_copies(copies: &Copies) -> bool {
    copies.total() == 0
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
    /// Only a part of the workflow was asked for ([`RunOptions::target`]), or
    /// nodes with effects were not allowed to run. The values are those of a
    /// whole run; the report as a whole is not the result of an inspection.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(type = "boolean", optional))]
    pub partial: bool,
}

impl ExecutionReport {
    /// Sum of node execution times. With several threads this can be more
    /// than `total_duration`: use [`ExecutionReport::busy_duration`] for what
    /// the run spent in nodes.
    pub fn node_duration(&self) -> Duration {
        self.nodes.iter().map(|node| node.duration).sum()
    }

    /// Time during which at least one node was executing; `total_duration`
    /// minus this is engine overhead (input gathering, conversions,
    /// bookkeeping).
    pub fn busy_duration(&self) -> Duration {
        busy(&self.nodes)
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

/// Time during which at least one of `nodes` was executing.
pub(crate) fn busy(nodes: &[NodeReport]) -> Duration {
    let mut spans: Vec<(Duration, Duration)> = nodes
        .iter()
        .filter(|node| node.status != NodeStatus::Skipped)
        .map(|node| (node.started, node.started + node.duration))
        .collect();
    spans.sort_unstable();
    let (mut busy, mut until) = (Duration::ZERO, Duration::ZERO);
    for (start, end) in spans {
        busy += end.saturating_sub(start.max(until));
        until = until.max(end);
    }
    busy
}

/// Receives nodes as they finish during [`Executor::run_observed`].
///
/// Called on the thread that called the engine, outside the node's timed
/// section, for every node that was executed or whose result was used again
/// (not for skipped nodes), in the order they finished. `outputs` holds the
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
pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> &str {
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
pub(crate) fn replacement(factory: &dyn NodeFactory, reason: &str) -> Box<dyn Node> {
    match catch_unwind(AssertUnwindSafe(|| factory.create())) {
        Ok(Ok(node)) => node,
        _ => Box::new(Poisoned(reason.to_owned())),
    }
}

/// Owns the node objects of one plan and runs it repeatedly. Node state
/// persists between runs until [`Executor::reset`].
pub struct Executor {
    plan: Arc<Plan>,
    nodes: Nodes,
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
            nodes: Nodes::new(nodes),
            plan,
        })
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub(crate) fn shared_plan(&self) -> &Arc<Plan> {
        &self.plan
    }

    /// Resets every node to its freshly created state.
    pub fn reset(&mut self) {
        for node in &mut self.nodes.objects {
            node.reset();
        }
    }

    /// Executes the plan once.
    ///
    /// Nodes run in plan order; independent ones may run at the same time
    /// ([`RunOptions::threads`]), which changes no result. A failed node does
    /// not abort the run: nodes that depend on it are skipped, independent
    /// nodes still execute, and published outputs fed by a failed or skipped
    /// node are reported as invalid.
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
        let wanted = match &options.target {
            Some(target) => {
                for node in target {
                    if !self.plan.steps.iter().any(|step| step.node == *node) {
                        diagnostics.push(
                            Diagnostic::error(
                                "unknown-target",
                                "the workflow has no such node to run",
                            )
                            .at_node(node),
                        );
                    }
                }
                Some(self.plan.needed_for(target))
            }
            None => None,
        };
        let partial = wanted.is_some();
        // No node is called so: the places of a try are its own.
        let place = if options.tentative { "~/" } else { "" };
        let host = Host::new(
            Arc::new(Shared::new(options, &self.plan, started)),
            0,
            place.to_owned(),
        );
        let mut report = self.run_steps(
            Prepared {
                inputs: input_values,
                input_keys: Vec::new(),
                variables: variable_values,
                usable: diagnostics.is_empty(),
                wanted,
                known: None,
                keeps: options.debug.is_some(),
            },
            &host,
            observer,
            Duration::ZERO,
            &mut Repeated::default(),
        );
        report.diagnostics = diagnostics;
        report.partial = partial
            || report
                .nodes
                .iter()
                .any(|node| node.skipped == Some(SkipReason::EffectsRefused));
        report.trace_truncated = host.shared.truncated.load(Ordering::Relaxed);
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
        for index in self.nodes.take_executed().into_iter().rev() {
            let (Some(node), Some(step)) = (
                self.nodes.objects.get_mut(index),
                self.plan.steps.get(index),
            ) else {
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
    /// converted by the graph that contains it; `keys` say how they are
    /// recognised.
    pub(crate) fn run_nested(
        &mut self,
        inputs: &[(PortId, Value)],
        keys: &[Option<ContentKey>],
        parent: &Host,
        frame: (&SubgraphId, Option<&str>, Option<u64>),
        repeated: &mut Repeated,
    ) -> ExecutionReport {
        let started = parent.shared.elapsed();
        let position = |decl: &crate::compile::PlanInput| {
            inputs
                .iter()
                .position(|(port, _)| port.as_str() == decl.id.as_str())
        };
        let input_values = self
            .plan
            .inputs
            .iter()
            .map(|decl| match position(decl) {
                Some(at) => Some(inputs[at].1.clone()),
                None => decl.default.clone(),
            })
            .collect();
        let input_keys = if parent.shared.cache.is_some() {
            self.plan
                .inputs
                .iter()
                .map(|decl| position(decl).and_then(|at| keys.get(at).copied().flatten()))
                .collect()
        } else {
            Vec::new()
        };
        let (subgraph, label, iteration) = frame;
        let mut host = Host::new(
            Arc::clone(&parent.shared),
            parent.depth + 1,
            match &parent.shared.cache {
                Some(_) => format!(
                    "{}{}[{}{}]/",
                    parent.place,
                    (parent.current.borrow().as_ref())
                        .map_or(subgraph.as_str(), |node| node.as_str()),
                    label.unwrap_or_default(),
                    iteration.map(|i| i.to_string()).unwrap_or_default()
                ),
                None => String::new(),
            },
        );
        host.thread = parent.thread.clone();
        // Only a debugged run needs to know where it is.
        if parent.shared.debug.is_some() {
            if let Some(here) = parent.here.borrow().as_ref() {
                host.around = parent.around.clone();
                host.around.push(Arc::clone(here));
            }
            host.frames = parent.frames.clone();
            host.frames.push(DebugFrame {
                node: parent
                    .current
                    .borrow()
                    .clone()
                    .unwrap_or_else(|| subgraph_node(subgraph)),
                subgraph: subgraph.clone(),
                label: label.map(str::to_owned),
                iteration,
            });
        }
        let prepared = Prepared {
            inputs: input_values,
            input_keys,
            variables: self.plan.variables.iter().map(initial_value).collect(),
            usable: true,
            wanted: None,
            known: repeated.known.clone(),
            keeps: parent.shared.debug.is_some()
                || (repeated.steps.is_some() && repeated.known.is_none()),
        };
        let report = self.run_steps(prepared, &host, &mut NoObserver, started, repeated);
        parent.named(host.take_files());
        report
    }

    /// `started` is when the graph was entered, since the start of the run.
    fn run_steps(
        &mut self,
        prepared: Prepared,
        host: &Host,
        observer: &mut dyn RunObserver,
        started: Duration,
        repeated: &mut Repeated,
    ) -> ExecutionReport {
        let usable = prepared.usable;
        let mut state = schedule::run(&self.plan, &mut self.nodes, prepared, host, observer);
        if let (Some(steps), None) = (&repeated.steps, &repeated.known) {
            repeated.known = state.known_of(steps).map(Arc::new);
        }
        let GraphState {
            values: RunValues { slots, .. },
            reports,
            cancelled,
            ..
        } = state;
        // Every step has a report when the graph is done.
        let reports: Vec<NodeReport> = reports
            .into_iter()
            .zip(&self.plan.steps)
            .map(|(report, step)| {
                report.unwrap_or_else(|| {
                    NodeReport::skipped(
                        step.node.clone(),
                        step.node_type.clone(),
                        SkipReason::Dependency,
                    )
                })
            })
            .collect();

        let mut outputs = BTreeMap::new();
        for output in &self.plan.outputs {
            let producer = &reports[output.step];
            let published = match (producer.status, slots[output.slot].as_ref()) {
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
        } else if !usable || reports.iter().any(|r| r.status == NodeStatus::Failed) {
            RunStatus::Failed
        } else {
            RunStatus::Completed
        };

        ExecutionReport {
            status,
            outputs,
            nodes: reports,
            total_duration: host.shared.elapsed().saturating_sub(started),
            diagnostics: Vec::new(),
            trace_level: host.shared.trace.level,
            trace_truncated: false,
            partial: false,
        }
    }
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

pub(crate) fn gather_inputs(
    step: &Step,
    values: &mut RunValues,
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

/// What runs of a graph one after the other have in common: the iterations of
/// a loop.
#[derive(Clone, Default)]
pub(crate) struct Repeated {
    /// The steps that give the same every time ([`Plan::invariant`]).
    pub steps: Option<Arc<Vec<bool>>>,
    /// What they gave, once the graph has run.
    pub known: Option<Arc<schedule::Known>>,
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
