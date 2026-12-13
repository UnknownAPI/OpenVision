//! A run report as a flat list of events with explicit identity.
//!
//! [`ExecutionReport`] is a tree: nodes, the subgraph runs of a node, the
//! nodes of each run. [`events`] walks it and gives every node execution
//! and every subgraph run a number, the number of its parent and a path,
//! so that the same node executing in different calls and iterations is
//! told apart without rebuilding the tree.

use ov_core::{NodeError, NodeId, NodeTypeId, SubgraphId};
use serde::Serialize;

use crate::execute::{ExecutionReport, NestedRun, NodeReport, busy, nanos};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceEventKind {
    /// One execution of a node (or the decision to skip it).
    Node,
    /// One run of a subgraph by a structured operation.
    Run,
}

/// One node execution or subgraph run of a run report.
#[derive(Clone, Debug, PartialEq, Serialize)]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<NodeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_type: Option<NodeTypeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subgraph: Option<SubgraphId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iteration: Option<u64>,
    /// `ok`, `failed`, `skipped` for a node; `completed`, `failed`,
    /// `cancelled` for a run.
    pub status: String,
    /// When it started, since the start of the run; for a node also when
    /// everything it depends on was there, and the thread it ran on.
    pub started_ns: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_ns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
    /// Time including everything inside.
    pub inclusive_ns: u64,
    /// Time without the children: for a node, without its subgraph runs;
    /// for a run, without its nodes (the engine's own work).
    pub exclusive_ns: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<NodeError>,
    /// Subgraph runs of a node that completed and were not recorded.
    #[serde(skip_serializing_if = "is_zero")]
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

fn walk_node(
    report: &NodeReport,
    parent: Option<usize>,
    prefix: &str,
    depth: usize,
    events: &mut Vec<TraceEvent>,
) {
    let id = events.len();
    let path = format!("{prefix}{}", report.node);
    events.push(TraceEvent {
        id,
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
    });
    // Runs with the same label and no iteration (the attempts of a `try`
    // that has one) are told apart by their position.
    for (position, run) in report.nested.iter().enumerate() {
        let twin = report.nested.iter().enumerate().any(|(other, earlier)| {
            other != position && earlier.label == run.label && earlier.iteration == run.iteration
        });
        walk_run(run, id, &path, depth, twin.then_some(position), events);
    }
}

fn walk_run(
    run: &NestedRun,
    parent: usize,
    node_path: &str,
    depth: usize,
    position: Option<usize>,
    events: &mut Vec<TraceEvent>,
) {
    let id = events.len();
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
    events.push(TraceEvent {
        id,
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
    });
    let prefix = format!("{path}/");
    for node in &run.nodes {
        walk_node(node, Some(id), &prefix, depth + 1, events);
    }
}

/// Every node execution and subgraph run of a report, in order, with
/// identity, parent and timing.
pub fn events(report: &ExecutionReport) -> Vec<TraceEvent> {
    let mut events = Vec::new();
    for node in &report.nodes {
        walk_node(node, None, "", 0, &mut events);
    }
    events
}
