//! Debug execution: breakpoints, pause, resume and stepping inside the one
//! real run (`docs/debugging.md`).
//!
//! There is no second interpreter and nothing is re-run. The executor asks
//! the run's [`DebugControl`] at two points of every node it is about to
//! execute or has executed, at any depth: *before* (inputs ready, nothing
//! done yet) and *after* (outputs stored). When the control says so, the
//! worker thread executing the run waits there — holding everything the
//! run has computed — until a person continues, steps or cancels. A paused
//! node therefore executes exactly once, as it would without a debugger;
//! side effects are never repeated. Stepping only moves forward: there is
//! no reverse execution.
//!
//! While paused, the [`PausePoint`] carries the values of the graph being
//! executed (the *frame*): every output of a node of that graph that has
//! run, and its variables that have a value. Values of frames that have
//! finished are in the run's report when it ends, as for any run.
//!
//! Conditions of breakpoints and watches are expressions of the language
//! workflows use (`docs/expressions.md`) over those values: typed, bounded
//! and without effects, so looking changes nothing. A condition that cannot
//! be evaluated pauses and says why.
//!
//! With a debugger a run does one thing at a time, also where it would
//! otherwise do several: what a pause shows is all there is. Results are the
//! same either way (ADR 0074).
//!
//! Waiting does not count against the run's time budget, and cancellation
//! ends a pause at once.

use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, InterfaceId, NodeError, NodeId, PortId, Registry, SubgraphId, Type, Value,
    VariableId,
};
use ov_expr::{Checked, Compiled, ErrorKind, Missing, Scope};
use serde::{Deserialize, Serialize};

/// Most watches of a run; each is evaluated at every pause.
pub const MAX_WATCHES: usize = 64;

/// What a graph that is being executed holds.
#[derive(Clone, Debug, Default)]
pub struct FrameValues {
    /// Outputs of its nodes that have run, in run order.
    pub outputs: Vec<(NodeId, PortId, Value)>,
    /// Its variables that hold a value.
    pub variables: Vec<(VariableId, Value)>,
    pub inputs: Vec<(InterfaceId, Value)>,
}

/// What an expression reads of [`FrameValues`].
#[derive(Clone, Debug)]
enum Name {
    Variable(VariableId),
    Input(InterfaceId),
    Output(NodeId, PortId),
}

impl FrameValues {
    fn read(&self, name: &Name) -> Option<&Value> {
        match name {
            Name::Variable(id) => (self.variables.iter()).find_map(|(i, v)| (i == id).then_some(v)),
            Name::Input(id) => (self.inputs.iter()).find_map(|(i, v)| (i == id).then_some(v)),
            Name::Output(node, port) => {
                (self.outputs.iter()).find_map(|(n, p, v)| (n == node && p == port).then_some(v))
            }
        }
    }

    fn named(&self, name: Option<Name>, what: &str) -> Result<(Name, Type), Missing> {
        let found = name.and_then(|n| {
            let ty = self.read(&n)?.value_type();
            Some((n, ty))
        });
        found.ok_or_else(|| Missing::Unknown {
            kind: ErrorKind::UnknownNode,
            message: format!("{what} has no value here yet"),
        })
    }
}

impl Scope<Name> for FrameValues {
    fn variable(&self, name: &str) -> Result<(Name, Type), Missing> {
        let id = VariableId::new(name).ok().map(Name::Variable);
        self.named(id, &format!("variable `{name}`"))
    }

    fn input(&self, name: &str) -> Result<(Name, Type), Missing> {
        let id = InterfaceId::new(name).ok().map(Name::Input);
        self.named(id, &format!("input `{name}`"))
    }

    fn output(&self, node: &str, port: &str) -> Result<(Name, Type), Missing> {
        let id = (NodeId::new(node).ok().zip(PortId::new(port).ok()))
            .map(|(node, port)| Name::Output(node, port));
        self.named(id, &format!("output `{port}` of `{node}`"))
    }
}

/// Computes an expression over what a graph holds. It is a problem, and not a
/// value, when a name has none yet.
fn compute(
    text: &str,
    values: &FrameValues,
    expected: Option<&Type>,
    registry: &Registry,
) -> Result<Value, String> {
    let parsed = ov_expr::parse(text).map_err(|e| e.message)?;
    let compiled: Compiled<Name> = match ov_expr::check(&parsed, values, registry, expected) {
        Checked::Ok(compiled) => compiled,
        Checked::Unavailable => return Err("it reads something that has no value".to_owned()),
        Checked::Errors(errors) => {
            return Err(errors
                .into_iter()
                .next()
                .map_or_else(|| "it is not valid here".to_owned(), |error| error.message));
        }
    };
    let mut read = |name: &Name| {
        let value = values.read(name).cloned();
        value.ok_or_else(|| "it reads something that has no value".to_owned())
    };
    compiled.evaluate(&mut read).map_err(|e| e.message)
}

/// Why an expression typed against values has no value: a stable `code`
/// (those of the language, `expression-unavailable` or
/// `expression-evaluation`) and where in the text, when one place is meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationProblem {
    pub code: &'static str,
    pub message: String,
    pub span: Option<ov_core::TextSpan>,
}

/// An expression typed against values that are there: its type, when it has
/// one, and its value or why there is none.
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub ty: Option<Type>,
    pub value: Result<Value, EvaluationProblem>,
}

/// Parses, types and computes `text` over `values` with the language
/// workflows use (`docs/expressions.md`): typed, bounded and without effects.
/// Nothing but `values` can be read.
pub fn evaluate_over(text: &str, values: &FrameValues, registry: &Registry) -> Evaluation {
    let problem = |error: ov_expr::ExprError| EvaluationProblem {
        code: error.kind.code(),
        message: error.message,
        span: Some(error.span),
    };
    let parsed = match ov_expr::parse(text) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Evaluation {
                ty: None,
                value: Err(problem(error)),
            };
        }
    };
    let compiled: Compiled<Name> = match ov_expr::check(&parsed, values, registry, None) {
        Checked::Ok(compiled) => compiled,
        Checked::Unavailable => {
            return Evaluation {
                ty: None,
                value: Err(EvaluationProblem {
                    code: "expression-unavailable",
                    message: "it reads something that has no value".to_owned(),
                    span: None,
                }),
            };
        }
        Checked::Errors(errors) => {
            let first = errors.into_iter().next().map_or_else(
                || EvaluationProblem {
                    code: "expression-syntax",
                    message: "it is not valid here".to_owned(),
                    span: None,
                },
                problem,
            );
            return Evaluation {
                ty: None,
                value: Err(first),
            };
        }
    };
    let mut read = |name: &Name| {
        let value = values.read(name).cloned();
        value.ok_or_else(|| "it reads something that has no value".to_owned())
    };
    let value = compiled
        .evaluate(&mut read)
        .map_err(|error| EvaluationProblem {
            code: "expression-evaluation",
            message: error.message,
            span: error.span,
        });
    Evaluation {
        ty: Some(compiled.ty().clone()),
        value,
    }
}

/// What a watch shows at a pause.
#[derive(Clone, Debug)]
pub struct Watched {
    pub expression: String,
    /// The graph it was computed in, as the number of subgraph runs around
    /// it: the paused one, or else the nearest around it that has the names.
    pub depth: usize,
    /// Why there is no value.
    pub value: Result<Value, String>,
}

/// Where around a node execution pauses.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakWhen {
    /// Its inputs are ready; it has not executed.
    Before,
    /// It has executed and its outputs are stored.
    After,
}

/// A breakpoint on a node of the workflow's graph (`subgraph` absent) or of
/// a subgraph: it holds in every run of that subgraph.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Breakpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subgraph: Option<SubgraphId>,
    pub node: NodeId,
    pub when: BreakWhen,
    /// Pauses only where this expression is true: over the outputs, variables
    /// and inputs of the node's graph that have a value then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub condition: Option<String>,
    /// Pauses only in this iteration (from 0) of the innermost loop around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub iteration: Option<u64>,
}

impl Breakpoint {
    pub fn new(node: NodeId, when: BreakWhen) -> Self {
        Self {
            subgraph: None,
            node,
            when,
            condition: None,
            iteration: None,
        }
    }

    #[must_use]
    pub fn within(mut self, subgraph: SubgraphId) -> Self {
        self.subgraph = Some(subgraph);
        self
    }

    #[must_use]
    pub fn only_if(mut self, condition: impl Into<String>) -> Self {
        self.condition = Some(condition.into());
        self
    }

    #[must_use]
    pub fn at_iteration(mut self, iteration: u64) -> Self {
        self.iteration = Some(iteration);
        self
    }
}

/// Something that may happen at any node.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakEvent {
    /// A node failed. Unless a `try` around it goes on, the inspection is
    /// invalid.
    Failure,
    /// The workflow's own graph published `false`: the part is rejected.
    Rejection,
}

/// What a run under the debugger stops at and shows.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DebugSettings {
    pub breakpoints: Vec<Breakpoint>,
    pub events: BTreeSet<BreakEvent>,
    /// Expressions computed at every pause, at most [`MAX_WATCHES`].
    pub watches: Vec<String>,
    /// Pauses before the first node.
    pub pause_at_start: bool,
}

impl DebugSettings {
    /// What can be said before anything runs: the syntax, and how many.
    pub fn check(&self) -> Result<(), String> {
        check_watches(&self.watches)?;
        for b in &self.breakpoints {
            if let Some(Err(e)) = b.condition.as_deref().map(ov_expr::parse) {
                return Err(format!("the condition at `{}`: {}", b.node, e.message));
            }
        }
        Ok(())
    }
}

fn check_watches(watches: &[String]) -> Result<(), String> {
    if watches.len() > MAX_WATCHES {
        return Err(format!("a run has at most {MAX_WATCHES} watches"));
    }
    for text in watches {
        ov_expr::parse(text).map_err(|e| format!("the watch `{text}`: {}", e.message))?;
    }
    Ok(())
}

/// What a person does while the run is paused (or, for `pause`, running).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugCommand {
    /// Run on to the next breakpoint.
    Continue,
    /// Pause before the next node of this graph or of a graph around it;
    /// a structured operation runs its subgraphs without pausing.
    StepOver,
    /// Pause before the next node, also inside a subgraph.
    StepInto,
    /// Pause before the next node of a graph around this one.
    StepOut,
    /// Pause before the next node that is about to execute.
    Pause,
}

/// One subgraph run the paused node is inside, outermost first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DebugFrame {
    /// The structured operation, in the graph around, that runs the subgraph.
    pub node: NodeId,
    pub subgraph: SubgraphId,
    /// The body's role (`then`, `body`, …), if the operation names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub iteration: Option<u64>,
}

/// Why the run paused.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    Breakpoint,
    Step,
    Pause,
    /// The node a person asked the run to go on to ([`DebugControl::run_to`]).
    RunTo,
    /// The node failed ([`BreakEvent::Failure`]).
    Failure,
    /// What the node made rejects the part ([`BreakEvent::Rejection`]).
    Rejection,
}

/// Where the executor is: what [`DebugControl::reach`] needs to decide.
pub(crate) struct Reached<'a> {
    pub frames: &'a [DebugFrame],
    pub around: &'a [Arc<FrameValues>],
    pub node: &'a NodeId,
    pub when: BreakWhen,
    /// The node failed.
    pub error: Option<&'a NodeError>,
    /// The node published `false`.
    pub rejects: bool,
}

/// The run as it waits: where, why, and the values of the graph it is in.
#[derive(Clone, Debug)]
pub struct PausePoint {
    /// Counts pauses of this run, from 1.
    pub sequence: u64,
    pub frames: Vec<DebugFrame>,
    pub node: NodeId,
    pub when: BreakWhen,
    pub reason: PauseReason,
    /// What this graph holds.
    pub values: FrameValues,
    /// The values of each graph around this one (outermost first, one per
    /// frame) as they were when it ran the subgraph: the locals of the
    /// callers, as far as they had run.
    pub around: Vec<FrameValues>,
    /// What is watched, in the order asked for.
    pub watches: Vec<Watched>,
    /// Why the node failed.
    pub error: Option<NodeError>,
    /// The breakpoint's condition could not be evaluated, and why.
    pub problem: Option<String>,
}

impl PausePoint {
    /// The subgraph whose node is paused; `None`: the workflow's graph.
    pub fn subgraph(&self) -> Option<&SubgraphId> {
        self.frames.last().map(|frame| &frame.subgraph)
    }

    /// Computes an expression here, and where a name has no value in this
    /// graph, in the nearest around it.
    fn watch(&self, text: &str, registry: &Registry) -> Watched {
        let here = compute(text, &self.values, None, registry);
        let mut depth = self.around.len();
        let mut value = here;
        if value.is_err() {
            let outer = (self.around.iter().enumerate().rev())
                .find_map(|(d, v)| Some((d, compute(text, v, None, registry).ok()?)));
            if let Some((d, found)) = outer {
                (depth, value) = (d, Ok(found));
            }
        }
        Watched {
            expression: text.to_owned(),
            depth,
            value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Run,
    /// Pause before the next node at most `depth` deep (`usize::MAX`: any).
    Before {
        depth: usize,
        reason: PauseReason,
    },
}

#[derive(Debug)]
struct DebugState {
    breakpoints: BTreeSet<Breakpoint>,
    events: BTreeSet<BreakEvent>,
    watches: Vec<String>,
    mode: Mode,
    paused: Option<PausePoint>,
    pauses: u64,
    /// Where the run goes on to and pauses once ([`DebugControl::run_to`]).
    target: Option<Breakpoint>,
}

/// The debugger's side of one run, shared between the thread that runs it
/// and the frontend that controls it.
pub struct DebugControl {
    /// The functions and types expressions may use.
    registry: Option<Arc<Registry>>,
    state: Mutex<DebugState>,
    wake: Condvar,
}

impl std::fmt::Debug for DebugControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DebugControl")
            .field("state", &*self.lock())
            .finish_non_exhaustive()
    }
}

/// How often a pause looks at the cancellation token.
const CANCEL_POLL: Duration = Duration::from_millis(25);

impl DebugControl {
    /// A control with conditions and watches; fails with the reason when one
    /// of them is no expression.
    pub fn with(settings: DebugSettings, registry: Arc<Registry>) -> Result<Arc<Self>, String> {
        settings.check()?;
        let mut control = Self::made(settings.breakpoints, settings.pause_at_start);
        control.registry = Some(registry);
        {
            let mut state = control.lock();
            state.events = settings.events;
            state.watches = settings.watches;
        }
        Ok(Arc::new(control))
    }

    /// A control with `breakpoints`; with `pause_at_start` the run pauses
    /// before its first node. Conditions need [`DebugControl::with`].
    pub fn new(
        breakpoints: impl IntoIterator<Item = Breakpoint>,
        pause_at_start: bool,
    ) -> Arc<Self> {
        Arc::new(Self::made(breakpoints, pause_at_start))
    }

    fn made(breakpoints: impl IntoIterator<Item = Breakpoint>, pause_at_start: bool) -> Self {
        Self {
            registry: None,
            state: Mutex::new(DebugState {
                breakpoints: breakpoints.into_iter().collect(),
                events: BTreeSet::new(),
                watches: Vec::new(),
                mode: if pause_at_start {
                    Mode::Before {
                        depth: usize::MAX,
                        reason: PauseReason::Pause,
                    }
                } else {
                    Mode::Run
                },
                paused: None,
                pauses: 0,
                target: None,
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, DebugState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the breakpoints; also while the run is running or paused.
    pub fn set_breakpoints(&self, breakpoints: impl IntoIterator<Item = Breakpoint>) {
        self.lock().breakpoints = breakpoints.into_iter().collect();
    }

    /// Replaces what happens anywhere that pauses the run.
    pub fn set_events(&self, events: BTreeSet<BreakEvent>) {
        self.lock().events = events;
    }

    /// Replaces the watches; a paused run shows the new ones at once.
    pub fn set_watches(&self, watches: Vec<String>) -> Result<(), String> {
        check_watches(&watches)?;
        let mut state = self.lock();
        if let Some(mut point) = state.paused.take() {
            point.watches = self.watched(&point, &watches);
            state.paused = Some(point);
        }
        state.watches = watches;
        Ok(())
    }

    /// Computes one expression where the run waits; `None` when it does not.
    pub fn evaluate(&self, text: &str) -> Option<Watched> {
        let point = self.paused()?;
        self.watched(&point, &[text.to_owned()]).pop()
    }

    fn watched(&self, point: &PausePoint, watches: &[String]) -> Vec<Watched> {
        let Some(registry) = &self.registry else {
            return Vec::new();
        };
        (watches.iter())
            .map(|text| point.watch(text, registry))
            .collect()
    }

    pub fn breakpoints(&self) -> Vec<Breakpoint> {
        self.lock().breakpoints.iter().cloned().collect()
    }

    /// Where the run waits, if it does.
    pub fn paused(&self) -> Option<PausePoint> {
        self.lock().paused.clone()
    }

    /// Runs on to `target` (a node of a graph, before or after it) and
    /// pauses there once, as at a breakpoint that is then removed; any
    /// pause before it (a breakpoint) also ends it. Resumes a paused run;
    /// a running one, or one not started, goes on to it.
    pub fn run_to(&self, target: Breakpoint) {
        let mut state = self.lock();
        state.target = Some(target);
        if state.paused.take().is_some() {
            state.mode = Mode::Run;
            drop(state);
            self.wake.notify_all();
        }
    }

    /// Applies a command. Returns false when it does not apply: a step or
    /// continue while the run is not paused.
    pub fn command(&self, command: DebugCommand) -> bool {
        let mut state = self.lock();
        if command == DebugCommand::Pause {
            if state.paused.is_none() {
                state.mode = Mode::Before {
                    depth: usize::MAX,
                    reason: PauseReason::Pause,
                };
            }
            return true;
        }
        let Some(paused) = state.paused.take() else {
            return false;
        };
        let depth = paused.frames.len();
        let step = |depth| Mode::Before {
            depth,
            reason: PauseReason::Step,
        };
        state.mode = match command {
            DebugCommand::Continue => Mode::Run,
            DebugCommand::StepInto | DebugCommand::Pause => step(usize::MAX),
            DebugCommand::StepOver => step(depth),
            // From the outermost graph there is no graph around: run on.
            DebugCommand::StepOut => match depth.checked_sub(1) {
                Some(outer) => step(outer),
                None => Mode::Run,
            },
        };
        drop(state);
        self.wake.notify_all();
        true
    }

    /// Called by the executor at a node; waits while the run is paused
    /// there. `values` is asked for only when it may pause. Returns how long
    /// it waited.
    pub(crate) fn reach(
        &self,
        at: &Reached<'_>,
        cancel: &CancellationToken,
        values: impl FnOnce() -> FrameValues,
    ) -> Duration {
        let mut state = self.lock();
        let depth = at.frames.len();
        let stepping = match state.mode {
            Mode::Before {
                depth: limit,
                reason,
            } if at.when == BreakWhen::Before && depth <= limit => Some(reason),
            _ => None,
        };
        let subgraph = at.frames.last().map(|frame| &frame.subgraph);
        let iteration = at.frames.iter().rev().find_map(|frame| frame.iteration);
        let here = |b: &Breakpoint| {
            b.when == at.when
                && &b.node == at.node
                && b.subgraph.as_ref() == subgraph
                && (b.iteration.is_none() || b.iteration == iteration)
        };
        // A node that failed has made nothing to pause after.
        let usable = at.error.is_none();
        let mut breakpoint = false;
        let mut conditions: BTreeSet<&str> = BTreeSet::new();
        for b in state.breakpoints.iter().filter(|b| usable && here(b)) {
            match &b.condition {
                None => breakpoint = true,
                Some(text) => {
                    conditions.insert(text);
                }
            }
        }
        let conditions: Vec<String> = conditions.into_iter().map(str::to_owned).collect();
        let event = if at.error.is_some() {
            (state.events.contains(&BreakEvent::Failure)).then_some(PauseReason::Failure)
        } else if at.rejects && at.when == BreakWhen::After {
            (state.events.contains(&BreakEvent::Rejection)).then_some(PauseReason::Rejection)
        } else {
            None
        };
        let reached = usable && state.target.as_ref().is_some_and(here);
        let certain = stepping.is_some() || breakpoint || reached || event.is_some();
        if (!certain && conditions.is_empty()) || cancel.is_cancelled() {
            return Duration::ZERO;
        }
        let started = Instant::now();
        let values = values();
        let mut problem = None;
        if !breakpoint {
            for text in &conditions {
                match self.holds(text, &values) {
                    Ok(true) => breakpoint = true,
                    Ok(false) => {}
                    Err(why) => problem = Some(format!("the condition `{text}`: {why}")),
                }
            }
        }
        if !certain && !breakpoint && problem.is_none() {
            return Duration::ZERO;
        }
        // Any pause ends a run to a node.
        state.target = None;
        state.pauses += 1;
        let mut point = PausePoint {
            sequence: state.pauses,
            frames: at.frames.to_vec(),
            node: at.node.clone(),
            when: at.when,
            reason: match (event, stepping) {
                (Some(event), _) => event,
                _ if breakpoint => PauseReason::Breakpoint,
                _ if reached => PauseReason::RunTo,
                (_, Some(reason)) => reason,
                _ => PauseReason::Breakpoint,
            },
            values,
            around: at.around.iter().map(|values| (**values).clone()).collect(),
            watches: Vec::new(),
            error: at.error.cloned(),
            problem,
        };
        point.watches = self.watched(&point, &state.watches);
        state.paused = Some(point);
        // The pause is the one that was asked for; the next is decided by
        // the command that ends it.
        state.mode = Mode::Run;
        while state.paused.is_some() {
            if cancel.is_cancelled() {
                state.paused = None;
                break;
            }
            state = self
                .wake
                .wait_timeout(state, CANCEL_POLL)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0);
        }
        started.elapsed()
    }

    fn holds(&self, text: &str, values: &FrameValues) -> Result<bool, String> {
        let Some(registry) = &self.registry else {
            return Err("this run was started without the functions it needs".to_owned());
        };
        let flag: Type = ov_core::core_types::BOOL.into();
        match compute(text, values, Some(&flag), registry)? {
            Value::Bool(holds) => Ok(holds),
            other => Err(format!(
                "it gives {}, not true or false",
                other.value_type()
            )),
        }
    }
}
