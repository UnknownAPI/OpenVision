//! Where the time and the memory of a run went (ADR 0076).
//!
//! A [`Profile`] is derived from the plan and the report of a run; nothing is
//! measured a second time. Two kinds of time are kept apart: what passed on the
//! clock and the work done. With several threads the work is more than the
//! time; the sum of durations that overlap is never called a duration.
//!
//! What cannot be measured is named in [`Profile::not_measured`] instead of
//! being given as zero.

use std::collections::BTreeMap;
use std::time::Duration;

use ov_core::{Copies, MemoryKind, MemoryReport, MemoryUse, NodeId, NodeTypeId, PortId, Value};
use serde::{Deserialize, Serialize};

use crate::cache::CacheOutcome;
use crate::compile::Plan;
use crate::execute::{ExecutionReport, NodeReport, NodeStatus, RunObserver, RunStatus, nanos};

/// What was measured beside a profile, and why it was not.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotMeasured {
    pub what: String,
    pub reason: String,
}

/// A step on the longest way through a workflow.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PathStep {
    pub node: NodeId,
    /// Everything it depends on was there, since the start of the run.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ready_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub started_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration_ns: u64,
    /// From `ready` to `started`: it waited for a thread or its turn.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub waited_ns: u64,
    pub thread: u32,
}

/// Every execution of one node at one place: in the workflow's own graph, or
/// in a subgraph as run from a certain node.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeProfile {
    /// Where it is, without iterations: `inspect[body]/measure`.
    pub path: String,
    pub node: NodeId,
    pub node_type: NodeTypeId,
    /// How often it ran, as far as the report holds it.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub executions: u64,
    /// How often a result was used again instead.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub reused: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub failed: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub skipped: u64,
    /// The sum of its executions. Work, not time that passed: executions
    /// may have overlapped.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub work_ns: u64,
    /// The same without the subgraphs it ran.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub own_work_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub min_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub median_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_ns: u64,
    /// The path of its slowest execution, with the iterations around it.
    pub slowest: String,
    #[cfg_attr(feature = "ts", ts(type = "{ [key in string]?: number }"))]
    pub copies: Copies,
    /// What its outputs hold, when a [`ProfileObserver`] watched the run;
    /// nodes of the workflow's own graph only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub output_memory: Option<MemoryUse>,
}

/// What the values of a run hold.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryProfile {
    /// All values of the workflow's own graph, every buffer once.
    pub total: MemoryUse,
    pub images: MemoryUse,
    pub tensors: MemoryUse,
    /// Lists, structures and texts.
    pub structures: MemoryUse,
    /// Models, maps and other values of extensions.
    pub extensions: MemoryUse,
    /// Values of extensions that do not say what they hold.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unmeasured: u64,
}

/// Where the time and the memory of a run went.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "RunProfile"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub status: RunStatus,
    /// Time that passed from the first to the last moment of the run.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total_ns: u64,
    /// Time during which at least one node was executing.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub busy_ns: u64,
    /// The rest: gathering inputs, conversions, bookkeeping.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub engine_ns: u64,
    /// The work of every node, in subgraphs too.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub work_ns: u64,
    /// How many threads worked on the run.
    pub threads: u32,
    /// `work / total`: how many nodes were executing at the same time on
    /// average.
    pub parallelism: f64,
    /// The longest way through the workflow by what the steps took, first to
    /// last: only making these faster makes a run faster that has enough
    /// threads.
    pub critical_path: Vec<PathStep>,
    /// What the steps take along the longest way through the workflow: with
    /// these durations and any number of threads it is never faster.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub longest_path_ns: u64,
    /// The sum over the workflow's own steps divided by the longest way: how
    /// many times faster than one after the other it can be at most.
    pub speedup_limit: f64,
    /// Most work of its own first.
    pub nodes: Vec<NodeProfile>,
    #[cfg_attr(feature = "ts", ts(type = "{ [key in string]?: number }"))]
    pub copies: Copies,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub memory: Option<MemoryProfile>,
    /// Subgraph runs that took place and are not in `nodes`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub omitted_runs: u64,
    pub not_measured: Vec<NotMeasured>,
}

/// Watches a run to say what its values hold.
#[derive(Debug, Default)]
pub struct ProfileObserver {
    memory: MemoryReport,
    nodes: BTreeMap<NodeId, MemoryUse>,
}

impl ProfileObserver {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the values of the run hold, and how many do not say.
    pub fn held(&self) -> (MemoryUse, u64) {
        (self.memory.total(), self.memory.unmeasured)
    }
}

impl RunObserver for ProfileObserver {
    fn node_finished(&mut self, report: &NodeReport, outputs: &[(&PortId, &Value)]) {
        let mut own = MemoryReport::new();
        for (_, value) in outputs {
            own.add(value);
            self.memory.add(value);
        }
        self.nodes.insert(report.node.clone(), own.total());
    }
}

#[derive(Default)]
struct Gathered {
    nodes: BTreeMap<String, (NodeId, NodeTypeId, NodeSums)>,
    threads: u32,
    omitted: u64,
}

#[derive(Default)]
struct NodeSums {
    durations: Vec<u64>,
    own: u64,
    reused: u64,
    failed: u64,
    skipped: u64,
    slowest: (u64, String),
    copies: Copies,
}

impl Gathered {
    fn node(&mut self, report: &NodeReport, place: &str, path: &str) {
        let place = format!("{place}{}", report.node);
        let path = format!("{path}{}", report.node);
        self.omitted += report.nested_omitted;
        let (_, _, sums) = self.nodes.entry(place.clone()).or_insert_with(|| {
            (
                report.node.clone(),
                report.node_type.clone(),
                NodeSums::default(),
            )
        });
        if report.status == NodeStatus::Skipped {
            sums.skipped += 1;
            return;
        }
        if matches!(
            report.cache,
            Some(CacheOutcome::Reused | CacheOutcome::Invariant)
        ) {
            // What is below it was measured when it was computed.
            sums.reused += 1;
            return;
        }
        sums.failed += u64::from(report.status == NodeStatus::Failed);
        let duration = nanos(report.duration);
        sums.durations.push(duration);
        sums.own += nanos(report.exclusive_duration);
        sums.copies = sums.copies.plus(&report.copies);
        if sums.slowest.1.is_empty() || duration > sums.slowest.0 {
            sums.slowest = (duration, path.clone());
        }
        self.threads = self.threads.max(report.thread + 1);
        for run in &report.nested {
            let role = run.label.as_deref().unwrap_or("body");
            let inside = format!("{place}[{role}]/");
            let path = match run.iteration {
                Some(iteration) => format!("{path}[{role}#{iteration}]/"),
                None => format!("{path}[{role}]/"),
            };
            for node in &run.nodes {
                self.node(node, &inside, &path);
            }
        }
    }
}

impl Profile {
    /// Takes what the values held from a run that was watched for it, and
    /// keeps the times of this one: looking at values costs time.
    pub fn take_memory(&mut self, watched: Self) {
        self.memory = watched.memory;
        for node in &mut self.nodes {
            node.output_memory = (watched.nodes.iter())
                .find(|other| other.path == node.path)
                .and_then(|other| other.output_memory);
        }
        self.not_measured
            .retain(|missing| missing.what != "memory of values");
    }

    /// The profile of a run of `plan`.
    pub fn new(plan: &Plan, report: &ExecutionReport, watched: Option<&ProfileObserver>) -> Self {
        let mut gathered = Gathered::default();
        for node in &report.nodes {
            gathered.node(node, "", "");
        }
        let mut copies = Copies::default();
        let mut work = 0u64;
        let mut nodes: Vec<NodeProfile> = gathered
            .nodes
            .into_iter()
            .map(|(path, (node, node_type, mut sums))| {
                sums.durations.sort_unstable();
                work += sums.own;
                copies = copies.plus(&sums.copies);
                let at = |position: usize| sums.durations.get(position).copied().unwrap_or(0);
                let count = sums.durations.len();
                let output_memory =
                    watched.and_then(|w| (path == node.as_str()).then(|| w.nodes.get(&node))?);
                NodeProfile {
                    executions: count as u64,
                    reused: sums.reused,
                    failed: sums.failed,
                    skipped: sums.skipped,
                    work_ns: sums.durations.iter().sum(),
                    own_work_ns: sums.own,
                    min_ns: at(0),
                    median_ns: at(count.saturating_sub(1) / 2),
                    max_ns: at(count.saturating_sub(1)),
                    slowest: sums.slowest.1,
                    copies: sums.copies,
                    output_memory: output_memory.copied(),
                    path,
                    node,
                    node_type,
                }
            })
            .collect();
        nodes.sort_by(|a, b| {
            (b.own_work_ns, &a.path)
                .partial_cmp(&(a.own_work_ns, &b.path))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let total = nanos(report.total_duration);
        let busy = nanos(report.busy_duration());
        let until = longest_ways(plan, report);
        let longest = until.iter().copied().max().unwrap_or(0);
        let sum = nanos(report.node_duration());
        let ratio = |a: u64, b: u64| if b == 0 { 1.0 } else { a as f64 / b as f64 };
        let mut not_measured = vec![NotMeasured {
            what: "processor time per node".into(),
            reason: "the system counts it in steps of about 15 ms, longer than most nodes take"
                .into(),
        }];
        if watched.is_none() {
            not_measured.push(NotMeasured {
                what: "memory of values".into(),
                reason: "the run was not watched".into(),
            });
        }
        if gathered.omitted > 0 {
            not_measured.push(NotMeasured {
                what: format!("{} subgraph runs", gathered.omitted),
                reason: "the report holds no more; their time is in the node that ran them".into(),
            });
        }
        Self {
            status: report.status,
            total_ns: total,
            busy_ns: busy,
            engine_ns: total.saturating_sub(busy),
            work_ns: work,
            threads: gathered.threads,
            parallelism: ratio(work, total),
            critical_path: critical_path(plan, report, &until),
            longest_path_ns: longest,
            speedup_limit: ratio(sum, longest),
            nodes,
            copies,
            memory: watched.map(|watched| memory_of(&watched.memory)),
            omitted_runs: gathered.omitted,
            not_measured,
        }
    }
}

fn memory_of(report: &MemoryReport) -> MemoryProfile {
    MemoryProfile {
        total: report.total(),
        images: report.of(MemoryKind::Image),
        tensors: report.of(MemoryKind::Tensor),
        structures: report.of(MemoryKind::Structure),
        extensions: report.of(MemoryKind::Extension),
        unmeasured: report.unmeasured,
    }
}

/// What the steps take along the longest way to the end of each one.
fn longest_ways(plan: &Plan, report: &ExecutionReport) -> Vec<u64> {
    let mut until: Vec<u64> = Vec::with_capacity(report.nodes.len());
    for (step, node) in plan.steps.iter().zip(&report.nodes) {
        let before = step.waits.iter().filter_map(|wait| until.get(*wait)).max();
        until.push(before.copied().unwrap_or(0) + nanos(node.duration));
    }
    until
}

/// From the end of the longest way back to its start.
fn critical_path(plan: &Plan, report: &ExecutionReport, until: &[u64]) -> Vec<PathStep> {
    let latest = |candidates: &mut dyn Iterator<Item = usize>| {
        candidates
            .filter(|index| report.nodes[*index].status != NodeStatus::Skipped)
            .max_by_key(|index| (until[*index], std::cmp::Reverse(*index)))
    };
    let mut path = Vec::new();
    let mut at = latest(&mut (0..until.len()));
    while let Some(index) = at {
        let node = &report.nodes[index];
        path.push(PathStep {
            node: node.node.clone(),
            ready_ns: nanos(node.ready),
            started_ns: nanos(node.started),
            duration_ns: nanos(node.duration),
            waited_ns: nanos(node.started.saturating_sub(node.ready)),
            thread: node.thread,
        });
        at = latest(&mut plan.steps[index].waits.iter().copied());
    }
    path.reverse();
    path
}

/// The nodes of a run as events of the Trace Event Format, which the trace
/// viewers of browsers and Perfetto open: one row per thread, with subgraph
/// runs below the node that ran them.
pub fn chrome_trace(report: &ExecutionReport) -> serde_json::Value {
    fn micros(time: Duration) -> f64 {
        time.as_nanos() as f64 / 1000.0
    }
    fn add(events: &mut Vec<serde_json::Value>, nodes: &[NodeReport], path: &str) {
        for node in nodes {
            if node.status == NodeStatus::Skipped {
                continue;
            }
            let path = format!("{path}{}", node.node);
            events.push(serde_json::json!({
                "name": node.node,
                "cat": node.node_type,
                "ph": "X",
                "pid": 1,
                "tid": node.thread,
                "ts": micros(node.started),
                "dur": micros(node.duration),
                "args": {
                    "path": path,
                    "status": node.status,
                    "waited_us": micros(node.started.saturating_sub(node.ready)),
                    "cache": node.cache,
                    "copies": node.copies,
                },
            }));
            for run in &node.nested {
                let inside = match run.iteration {
                    Some(iteration) => format!("{path}[{iteration}]/"),
                    None => format!("{path}/"),
                };
                add(events, &run.nodes, &inside);
            }
        }
    }
    let mut events = Vec::new();
    add(&mut events, &report.nodes, "");
    serde_json::json!({ "traceEvents": events, "displayTimeUnit": "ms" })
}
