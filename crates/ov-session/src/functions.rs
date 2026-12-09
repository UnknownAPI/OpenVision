//! The subgraphs of a workflow seen as reusable functions: where each one is
//! used and what it depends on.
//!
//! Derived from the workflow on every [`crate::Session::state`]; nothing
//! here is stored. Frontends and agents search, open and navigate functions
//! from this index instead of reading structured operations out of nodes.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{NodeId, NodeTypeId, SubgraphId};
use ov_engine::{NodeInstance, Workflow};
use serde::Serialize;

/// One node that runs a subgraph.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct FunctionUse {
    /// The graph the node is in: `None` is the workflow's own.
    pub scope: Option<SubgraphId>,
    pub node: NodeId,
    /// What the subgraph is to the node (`body`, `then`, `case 0`, …).
    pub role: String,
}

/// Where a subgraph is used and what it uses.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FunctionSummary {
    /// Every node, at any depth, that runs this subgraph.
    pub used_by: Vec<FunctionUse>,
    /// Subgraphs its own nodes run directly.
    pub calls: Vec<SubgraphId>,
    /// Every subgraph it runs at any depth, itself excluded.
    pub depends_on: Vec<SubgraphId>,
    /// The registered node types its own nodes are instances of.
    pub node_types: Vec<NodeTypeId>,
    /// Whether it runs itself through the subgraphs it runs. The compiler
    /// reports such a workflow as an error.
    pub recursive: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub nodes: usize,
}

fn runs(
    nodes: &BTreeMap<NodeId, NodeInstance>,
) -> impl Iterator<Item = (&NodeId, String, &SubgraphId)> {
    nodes.iter().flat_map(|(id, node)| {
        node.kind
            .bodies()
            .into_iter()
            .map(move |(role, subgraph)| (id, role, subgraph))
    })
}

/// The index of every subgraph of `workflow`.
pub fn function_index(workflow: &Workflow) -> BTreeMap<SubgraphId, FunctionSummary> {
    let mut index: BTreeMap<SubgraphId, FunctionSummary> = workflow
        .subgraphs
        .iter()
        .map(|(id, subgraph)| {
            let calls: BTreeSet<SubgraphId> =
                runs(&subgraph.nodes).map(|(_, _, s)| s.clone()).collect();
            let node_types: BTreeSet<NodeTypeId> = subgraph
                .nodes
                .values()
                .filter_map(|node| node.node_type().cloned())
                .collect();
            let summary = FunctionSummary {
                calls: calls.into_iter().collect(),
                node_types: node_types.into_iter().collect(),
                nodes: subgraph.nodes.len(),
                ..FunctionSummary::default()
            };
            (id.clone(), summary)
        })
        .collect();

    let scopes = std::iter::once((None, &workflow.nodes)).chain(
        workflow
            .subgraphs
            .iter()
            .map(|(id, subgraph)| (Some(id), &subgraph.nodes)),
    );
    for (scope, nodes) in scopes {
        for (node, role, subgraph) in runs(nodes) {
            if let Some(summary) = index.get_mut(subgraph) {
                summary.used_by.push(FunctionUse {
                    scope: scope.cloned(),
                    node: node.clone(),
                    role,
                });
            }
        }
    }

    let direct: BTreeMap<SubgraphId, Vec<SubgraphId>> = index
        .iter()
        .map(|(id, summary)| (id.clone(), summary.calls.clone()))
        .collect();
    for (id, summary) in &mut index {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&SubgraphId> = direct.get(id).into_iter().flatten().collect();
        while let Some(next) = pending.pop() {
            if seen.insert(next.clone()) {
                pending.extend(direct.get(next).into_iter().flatten());
            }
        }
        summary.recursive = seen.remove(id);
        summary.depends_on = seen.into_iter().collect();
        summary.used_by.sort();
    }
    index
}
