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
//! Waiting does not count against the run's time budget, and cancellation
//! ends a pause at once.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ov_core::{CancellationToken, NodeId, PortId, SubgraphId, Value, VariableId};
use serde::{Deserialize, Serialize};

/// The outputs (of nodes that have run, in run order) and the variables
/// that hold a value, of a graph being executed.
pub type FrameValues = (Vec<(NodeId, PortId, Value)>, Vec<(VariableId, Value)>);

/// Where around a node execution pauses.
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Breakpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subgraph: Option<SubgraphId>,
    pub node: NodeId,
    pub when: BreakWhen,
}

/// What a person does while the run is paused (or, for `pause`, running).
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
    /// Outputs of the nodes of this graph that have run, in run order.
    pub values: Vec<(NodeId, PortId, Value)>,
    /// Variables of this graph that hold a value.
    pub variables: Vec<(VariableId, Value)>,
    /// The values of each graph around this one (outermost first, one per
    /// frame) as they were when it ran the subgraph: the locals of the
    /// callers, as far as they had run.
    pub around: Vec<FrameValues>,
}

impl PausePoint {
    /// The subgraph whose node is paused; `None`: the workflow's graph.
    pub fn subgraph(&self) -> Option<&SubgraphId> {
        self.frames.last().map(|frame| &frame.subgraph)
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
    mode: Mode,
    paused: Option<PausePoint>,
    pauses: u64,
    /// Where the run goes on to and pauses once ([`DebugControl::run_to`]).
    target: Option<Breakpoint>,
}

/// The debugger's side of one run, shared between the thread that runs it
/// and the frontend that controls it.
#[derive(Debug)]
pub struct DebugControl {
    state: Mutex<DebugState>,
    wake: Condvar,
}

/// How often a pause looks at the cancellation token.
const CANCEL_POLL: Duration = Duration::from_millis(25);

impl DebugControl {
    /// A control with `breakpoints`; with `pause_at_start` the run pauses
    /// before its first node.
    pub fn new(
        breakpoints: impl IntoIterator<Item = Breakpoint>,
        pause_at_start: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DebugState {
                breakpoints: breakpoints.into_iter().collect(),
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
        })
    }

    fn lock(&self) -> MutexGuard<'_, DebugState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the breakpoints; also while the run is running or paused.
    pub fn set_breakpoints(&self, breakpoints: impl IntoIterator<Item = Breakpoint>) {
        self.lock().breakpoints = breakpoints.into_iter().collect();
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
    /// there. `values` is asked for only when it pauses. Returns how long
    /// it waited.
    pub(crate) fn reach(
        &self,
        frames: &[DebugFrame],
        around: &[Rc<FrameValues>],
        node: &NodeId,
        when: BreakWhen,
        cancel: &CancellationToken,
        values: impl FnOnce() -> FrameValues,
    ) -> Duration {
        let mut state = self.lock();
        let depth = frames.len();
        let stepping = match state.mode {
            Mode::Before {
                depth: limit,
                reason,
            } if when == BreakWhen::Before && depth <= limit => Some(reason),
            _ => None,
        };
        let subgraph = frames.last().map(|frame| &frame.subgraph);
        let here =
            |b: &Breakpoint| b.when == when && &b.node == node && b.subgraph.as_ref() == subgraph;
        let breakpoint = state.breakpoints.iter().any(here);
        let reached = state.target.as_ref().is_some_and(here);
        if (stepping.is_none() && !breakpoint && !reached) || cancel.is_cancelled() {
            return Duration::ZERO;
        }
        // Any pause ends a run to a node.
        state.target = None;
        let started = Instant::now();
        let (values, variables) = values();
        state.pauses += 1;
        state.paused = Some(PausePoint {
            sequence: state.pauses,
            frames: frames.to_vec(),
            node: node.clone(),
            when,
            reason: match stepping {
                _ if breakpoint => PauseReason::Breakpoint,
                _ if reached => PauseReason::RunTo,
                Some(reason) => reason,
                None => PauseReason::Breakpoint,
            },
            values,
            variables,
            around: around.iter().map(|values| (**values).clone()).collect(),
        });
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
}
