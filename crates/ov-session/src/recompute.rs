//! Whether a workflow may be recomputed automatically after a change.
//!
//! Derived from what nodes declare (`Capabilities`) and from the workflow,
//! never from node type ids. Conservative: automatic recomputation is
//! allowed only when running the workflow again changes nothing outside the
//! run — every node (subgraphs included) is stateless and free of side
//! effects, the workflow keeps no state variables, and the host gave it no
//! resources to act on (cameras, outputs, files to write). Anything else
//! runs only when a person asks. A node that is merely not deterministic
//! (`std.image.load` reads a file that may have changed) does not block:
//! running it again does no harm, and gives the current answer. See
//! `docs/editing-session.md` (Recomputation).

use ov_core::{NodeId, Registry, SubgraphId};
use ov_engine::{Graph, NodeKind, VariableScope, Workflow};
use serde::Serialize;

/// Why a workflow is not recomputed automatically.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecomputeBlocker {
    /// `stateful-node`, `side-effect-node`, `state-variable` or
    /// `host-resources`.
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subgraph: Option<SubgraphId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub node: Option<NodeId>,
}

/// The execution policy of a document: whether a frontend may run it again
/// by itself after an edit or a change of run inputs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RecomputePolicy {
    pub automatic: bool,
    /// Every reason it may not; empty when `automatic`.
    pub blockers: Vec<RecomputeBlocker>,
}

/// The most blockers listed; the first ones are enough to explain.
const MAX_BLOCKERS: usize = 20;

pub fn recompute_policy(
    workflow: &Workflow,
    registry: &Registry,
    resources: bool,
) -> RecomputePolicy {
    let mut blockers = Vec::new();
    if resources {
        blockers.push(RecomputeBlocker {
            code: "host-resources".into(),
            message: "the application gives this workflow resources to act on".into(),
            subgraph: None,
            node: None,
        });
    }
    check_graph(workflow.graph(), None, registry, &mut blockers);
    for (id, subgraph) in &workflow.subgraphs {
        check_graph(subgraph.graph(), Some(id), registry, &mut blockers);
    }
    blockers.truncate(MAX_BLOCKERS);
    RecomputePolicy {
        automatic: blockers.is_empty(),
        blockers,
    }
}

fn check_graph(
    graph: Graph<'_>,
    subgraph: Option<&SubgraphId>,
    registry: &Registry,
    blockers: &mut Vec<RecomputeBlocker>,
) {
    for (id, variable) in graph.variables {
        if variable.scope == VariableScope::State {
            blockers.push(RecomputeBlocker {
                code: "state-variable".into(),
                message: format!("state variable `{id}` keeps values between runs"),
                subgraph: subgraph.cloned(),
                node: None,
            });
        }
    }
    for (id, node) in graph.nodes {
        // Structured operations run nodes of subgraphs, checked there.
        let NodeKind::Node { ty, .. } = &node.kind else {
            continue;
        };
        // An unknown type is a validation error: such a workflow does not run.
        let Some(registered) = registry.node(ty) else {
            continue;
        };
        let capabilities = registered.definition.capabilities;
        let mut block = |code: &str, what: &str| {
            blockers.push(RecomputeBlocker {
                code: code.into(),
                message: format!("node `{id}` ({ty}) {what}"),
                subgraph: subgraph.cloned(),
                node: Some(id.clone()),
            });
        };
        if capabilities.side_effects {
            block("side-effect-node", "acts outside the workflow");
        }
        if capabilities.stateful {
            block("stateful-node", "keeps state between runs");
        }
    }
}
