//! A run report as a flat list of events with explicit identity.
//!
//! [`ExecutionReport`] is a tree: nodes, the subgraph runs of a node, the
//! nodes of each run. [`events`] walks it and gives every node execution
//! and every subgraph run a number, the number of its parent and a path,
//! so that the same node executing in different calls and iterations is
//! told apart without rebuilding the tree.

use ov_core::{NodeError, NodeId, NodeTypeId, SubgraphId};
use serde::{Deserialize, Serialize};

use crate::execute::{ExecutionReport, NestedRun, NodeReport, busy, nanos};

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceEventKind {
    /// One execution of a node (or the decision to skip it).
    Node,
    /// One run of a subgraph by a structured operation.
    Run,
}

/// One node execution or subgraph run of a run report.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceEvent {
    /// Position in the list; events are in the order things happened,
    /// parents before their children.
    pub id: usize,
    /// The subgraph run a node executed in, or the node that ran a
    /// subgraph. Absent for the nodes of the workflow's own graph.
    pub parent: Option<usize>,
    pub kind: TraceEventKind,
    /// Where it happened, from the workflow's own graph inwards:
    /// `node`, `node[label]`, `node[2]` (third iteration),
    /// `node[body#1]/inner`. Unique within a report.
    pub path: String,
    /// Number of subgraph runs around it.
    pub depth: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub node: Option<NodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub node_type: Option<NodeTypeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subgraph: Option<SubgraphId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub iteration: Option<u64>,
    /// `ok`, `failed`, `skipped` for a node; `completed`, `failed`,
    /// `cancelled` for a run.
    pub status: String,
    /// When it started, since the start of the run; for a node also when
    /// everything it depends on was there, and the thread it ran on.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub started_ns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub ready_ns: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub thread: Option<u32>,
    /// Time including everything inside.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub inclusive_ns: u64,
    /// Time without the children: for a node, without its subgraph runs;
    /// for a run, without its nodes (the engine's own work).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub exclusive_ns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<NodeError>,
    /// Subgraph runs of a node that completed and were not recorded.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub omitted: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn status_text<T: Serialize>(status: &T) -> String {
    match serde_json::to_value(status) {
        Ok(serde_json::Value::String(text)) => text,
        _ => String::new(),
    }
}

/// Walks a report and hands on every event, with the report of the node it
/// is about.
struct Walk<'s, 'r> {
    next: usize,
    see: &'s mut dyn FnMut(TraceEvent, Option<&'r NodeReport>),
}

impl<'r> Walk<'_, 'r> {
    fn push(&mut self, mut event: TraceEvent, node: Option<&'r NodeReport>) -> usize {
        let id = self.next;
        event.id = id;
        self.next += 1;
        (self.see)(event, node);
        id
    }

    fn node(&mut self, report: &'r NodeReport, parent: Option<usize>, prefix: &str, depth: usize) {
        let path = format!("{prefix}{}", report.node);
        let event = TraceEvent {
            id: 0,
            parent,
            kind: TraceEventKind::Node,
            path: path.clone(),
            depth,
            node: Some(report.node.clone()),
            node_type: Some(report.node_type.clone()),
            subgraph: None,
            label: None,
            iteration: None,
            status: status_text(&report.status),
            started_ns: nanos(report.started),
            ready_ns: Some(nanos(report.ready)),
            thread: Some(report.thread),
            inclusive_ns: nanos(report.duration),
            exclusive_ns: nanos(report.exclusive_duration),
            error: report.error.clone(),
            omitted: report.nested_omitted,
        };
        let id = self.push(event, Some(report));
        // Runs with the same label and no iteration (the attempts of a `try`
        // that has one) are told apart by their position.
        for (position, run) in report.nested.iter().enumerate() {
            let twin = run.iteration.is_none()
                && report.nested.iter().enumerate().any(|(other, earlier)| {
                    other != position && earlier.label == run.label && earlier.iteration.is_none()
                });
            self.run(run, id, &path, depth, twin.then_some(position));
        }
    }

    fn run(
        &mut self,
        run: &'r NestedRun,
        parent: usize,
        node_path: &str,
        depth: usize,
        position: Option<usize>,
    ) {
        let mut qualifier = match (&run.label, run.iteration) {
            (Some(label), Some(iteration)) => format!("{label}#{iteration}"),
            (Some(label), None) => label.clone(),
            (None, Some(iteration)) => iteration.to_string(),
            (None, None) => run.subgraph.to_string(),
        };
        if let Some(position) = position {
            qualifier.push_str(&format!("@{position}"));
        }
        let path = format!("{node_path}[{qualifier}]");
        let inside = busy(&run.nodes);
        let event = TraceEvent {
            id: 0,
            parent: Some(parent),
            kind: TraceEventKind::Run,
            path: path.clone(),
            depth: depth + 1,
            node: None,
            node_type: None,
            subgraph: Some(run.subgraph.clone()),
            label: run.label.clone(),
            iteration: run.iteration,
            status: status_text(&run.status),
            started_ns: nanos(run.started),
            ready_ns: None,
            thread: None,
            inclusive_ns: nanos(run.duration),
            exclusive_ns: nanos(run.duration.saturating_sub(inside)),
            error: None,
            omitted: 0,
        };
        let id = self.push(event, None);
        let prefix = format!("{path}/");
        for node in &run.nodes {
            self.node(node, Some(id), &prefix, depth + 1);
        }
    }
}

/// Every node execution and subgraph run of a report, in order, with
/// identity, parent and timing.
pub fn events(report: &ExecutionReport) -> Vec<TraceEvent> {
    let mut events = Vec::new();
    visit(report, &mut |event, _| events.push(event));
    events
}

/// The same one by one, with the report of each node.
pub(crate) fn visit<'r>(
    report: &'r ExecutionReport,
    see: &mut dyn FnMut(TraceEvent, Option<&'r NodeReport>),
) {
    let mut walk = Walk { next: 0, see };
    for node in &report.nodes {
        walk.node(node, None, "", 0);
    }
}

/// Which events are asked for, so that nobody has to read a whole trace to
/// find one component that failed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TraceQuery {
    /// Only this event and what happened inside it, by its path.
    pub inside: Option<String>,
    pub node: Option<NodeId>,
    pub subgraph: Option<SubgraphId>,
    /// `failed`, `ok`, `skipped`, `completed`, `cancelled`.
    pub status: Option<String>,
    /// In this iteration of the innermost loop around.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub iteration: Option<u64>,
    /// At most so many subgraph runs around: 0 is the workflow's own graph.
    pub max_depth: Option<usize>,
    /// Events after this one.
    pub after: Option<usize>,
    /// 0: 200.
    pub limit: usize,
}

/// Some events, and whether there are more.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TracePage {
    /// How many fit the query, all pages together.
    pub total: usize,
    pub events: Vec<TraceEvent>,
    /// What to give as `after` for the next page.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub next: Option<usize>,
}

/// The events of a trace that fit `query`.
pub fn find(events: &[TraceEvent], query: &TraceQuery) -> TracePage {
    let limit = if query.limit == 0 { 200 } else { query.limit };
    // The iteration a thing happened in is that of the run around it.
    let iteration = |event: &TraceEvent| {
        let mut at = Some(event);
        while let Some(event) = at {
            if event.iteration.is_some() {
                return event.iteration;
            }
            at = event.parent.and_then(|id| events.get(id));
        }
        None
    };
    let inside = |event: &TraceEvent| {
        query.inside.as_deref().is_none_or(|path| {
            (event.path.strip_prefix(path))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['[', '/']))
        })
    };
    let fits = |event: &&TraceEvent| {
        inside(event)
            && (query.node.is_none() || query.node == event.node)
            && (query.subgraph.is_none() || query.subgraph == event.subgraph)
            && query.status.as_ref().is_none_or(|s| *s == event.status)
            && query.max_depth.is_none_or(|d| event.depth <= d)
            && (query.iteration.is_none() || query.iteration == iteration(event))
    };
    let total = events.iter().filter(fits).count();
    let mut rest = (events.iter())
        .filter(fits)
        .skip_while(|e| query.after.is_some_and(|after| e.id <= after));
    let page: Vec<TraceEvent> = rest.by_ref().take(limit).cloned().collect();
    let next = rest.next().and(page.last().map(|e| e.id));
    TracePage {
        total,
        events: page,
        next,
    }
}
