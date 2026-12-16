//! Where a connection that is being dragged may end
//! ([`crate::Session::connection_candidates`]).
//!
//! Each pair is judged as validation will judge it: the connection is made on
//! a copy of the workflow and compiled, and the pair is a candidate unless
//! that makes a cycle or a new error at the node that receives it. Done for
//! every pair, that is a compilation of the whole workflow per input of every
//! other node: seconds for a few hundred nodes, during which an editor that
//! asked could change nothing.
//!
//! Two things keep the answer the same and the work small:
//!
//! - Where the nodes of the graph depend on each other through connections
//!   only (no expressions, variables, inputs of the workflow or stated order),
//!   whether a pair closes a cycle is read from the connections once.
//! - In such a graph the verdict for the receiving node depends on nothing but
//!   that node (its kind and bindings, with each connection replaced by the
//!   type of its source) and the type of the new source. Pairs alike in all of
//!   that are compiled once. A node with an error already is always compiled.
//!
//! Every other graph is judged pair by pair as before. A [`CandidateQuery`]
//! holds its own copy of the workflow, so a host can answer without keeping
//! the document from being edited meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ov_core::{NodeId, PortId, Registry, SubgraphId};
use ov_engine::{Binding, CompileResult, Workflow, compile};

use crate::edit::{self, EditCommand};
use crate::session::{PortDirection, PortRef};

/// A copy of a workflow to ask where connections may end.
pub struct CandidateQuery {
    workflow: Workflow,
    registry: Arc<Registry>,
}

impl CandidateQuery {
    pub(crate) fn new(workflow: Workflow, registry: Arc<Registry>) -> Self {
        Self { workflow, registry }
    }

    /// See [`crate::Session::connection_candidates_in`].
    pub fn candidates(
        &self,
        subgraph: Option<&SubgraphId>,
        node: &NodeId,
        port: &PortId,
        direction: PortDirection,
    ) -> Vec<PortRef> {
        candidates(
            &self.workflow,
            &self.registry,
            subgraph,
            node,
            port,
            direction,
        )
    }
}

pub(crate) fn candidates(
    workflow: &Workflow,
    registry: &Registry,
    subgraph: Option<&SubgraphId>,
    node: &NodeId,
    port: &PortId,
    direction: PortDirection,
) -> Vec<PortRef> {
    let Some(graph) = workflow.graph_of(subgraph) else {
        return Vec::new();
    };
    let baseline = compile(workflow, registry);
    let mut pairs: Vec<(PortRef, PortRef)> = Vec::new();
    for (other, instance) in graph.nodes {
        if other == node {
            continue;
        }
        let Some(definition) =
            edit::definition_of(instance, &workflow.subgraphs, graph.variables, registry)
        else {
            continue;
        };
        let here = PortRef {
            node: node.clone(),
            port: port.clone(),
        };
        match direction {
            PortDirection::Output => {
                for input in &definition.inputs {
                    let there = PortRef {
                        node: other.clone(),
                        port: input.id.clone(),
                    };
                    pairs.push((here.clone(), there));
                }
            }
            PortDirection::Input => {
                for output in &definition.outputs {
                    let there = PortRef {
                        node: other.clone(),
                        port: output.id.clone(),
                    };
                    pairs.push((there, here.clone()));
                }
            }
        }
    }

    // Only the workflow's own graph has its types in `baseline`.
    let plain = subgraph.is_none() && connected_only(graph.nodes);
    let closing = plain.then(|| match direction {
        // node -> other closes a cycle where node already reads from other.
        PortDirection::Output => reached(graph.nodes, node, Upstream),
        // other -> node closes one where other already reads from node.
        PortDirection::Input => reached(graph.nodes, node, Downstream),
    });
    let mut known: BTreeMap<String, bool> = BTreeMap::new();
    let mut found = Vec::new();
    for (from, to) in pairs {
        let other = match direction {
            PortDirection::Output => &to.node,
            PortDirection::Input => &from.node,
        };
        if closing
            .as_ref()
            .is_some_and(|closing| closing.contains(other))
        {
            continue;
        }
        let alike = closing
            .is_some()
            .then(|| likeness(workflow, &baseline, &from, &to))
            .flatten();
        let fits = match alike.as_ref().and_then(|key| known.get(key)) {
            Some(fits) => *fits,
            None => {
                let fits = tried(workflow, registry, &baseline, subgraph, &from, &to);
                if let Some(key) = alike {
                    known.insert(key, fits);
                }
                fits
            }
        };
        if fits {
            found.push(match direction {
                PortDirection::Output => to,
                PortDirection::Input => from,
            });
        }
    }
    found
}

/// Whether the nodes depend on each other through connections only.
fn connected_only(nodes: &BTreeMap<NodeId, ov_engine::NodeInstance>) -> bool {
    nodes.values().all(|instance| {
        instance.after.is_empty()
            && instance
                .inputs
                .values()
                .all(|binding| matches!(binding, Binding::Const(_) | Binding::Connection { .. }))
    })
}

/// The connection made on a copy and compiled: no cycle and no new error at
/// the node that receives it.
fn tried(
    workflow: &Workflow,
    registry: &Registry,
    baseline: &CompileResult,
    subgraph: Option<&SubgraphId>,
    from: &PortRef,
    to: &PortRef,
) -> bool {
    let mut trial = workflow.clone();
    let connect = EditCommand::Connect {
        from_node: from.node.clone(),
        from_port: from.port.clone(),
        to_node: to.node.clone(),
        to_port: to.port.clone(),
    };
    let command = match subgraph {
        None => connect,
        Some(subgraph) => EditCommand::Within {
            subgraph: subgraph.clone(),
            command: Box::new(connect),
        },
    };
    if edit::apply(&mut trial, registry, command).is_err() {
        return false;
    }
    !compile(&trial, registry)
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error() && !baseline.diagnostics.contains(diagnostic))
        .filter(|diagnostic| diagnostic.location.subgraph.as_ref() == subgraph)
        .any(|diagnostic| {
            diagnostic.code == "cycle" || diagnostic.location.node.as_ref() == Some(&to.node)
        })
}

/// What the verdict for a pair depends on, in a graph of connections only;
/// `None` where that is not known well enough to share it.
fn likeness(
    workflow: &Workflow,
    baseline: &CompileResult,
    from: &PortRef,
    to: &PortRef,
) -> Option<String> {
    let instance = workflow.nodes.get(&to.node)?;
    let has_error = baseline.diagnostics.iter().any(|d| {
        d.is_error() && d.location.subgraph.is_none() && d.location.node.as_ref() == Some(&to.node)
    });
    if has_error {
        return None;
    }
    let typed =
        |node: &NodeId, port: &PortId| baseline.node_types.get(node)?.outputs.get(port).cloned();
    let source = typed(&from.node, &from.port)?;
    let mut inputs = BTreeMap::new();
    for (port, binding) in &instance.inputs {
        if *port == to.port {
            continue;
        }
        let said = match binding {
            Binding::Const(literal) => serde_json::json!({ "const": literal }),
            Binding::Connection { node, port } => serde_json::json!({ "from": typed(node, port)? }),
            _ => return None,
        };
        inputs.insert(port.as_str(), said);
    }
    serde_json::to_string(&serde_json::json!({
        "kind": format!("{:?}", instance.kind),
        "port": to.port,
        "source": source,
        "inputs": inputs,
    }))
    .ok()
}

#[derive(Clone, Copy)]
enum Way {
    Upstream,
    Downstream,
}
use Way::{Downstream, Upstream};

/// The nodes `start` reads from, directly or not (`Upstream`), or those that
/// read from it (`Downstream`), through connections; `start` among them.
fn reached(
    nodes: &BTreeMap<NodeId, ov_engine::NodeInstance>,
    start: &NodeId,
    way: Way,
) -> BTreeSet<NodeId> {
    let mut readers: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
    if let Downstream = way {
        for (id, instance) in nodes {
            for binding in instance.inputs.values() {
                if let Binding::Connection { node, .. } = binding {
                    readers.entry(node).or_default().push(id);
                }
            }
        }
    }
    let mut seen = BTreeSet::from([start.clone()]);
    let mut todo = vec![start.clone()];
    while let Some(at) = todo.pop() {
        let next: Vec<NodeId> = match way {
            Upstream => nodes
                .get(&at)
                .map(|instance| {
                    instance
                        .inputs
                        .values()
                        .filter_map(|binding| match binding {
                            Binding::Connection { node, .. } => Some(node.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Downstream => readers
                .get(&at)
                .map(|r| r.iter().map(|id| (*id).clone()).collect())
                .unwrap_or_default(),
        };
        for id in next {
            if seen.insert(id.clone()) {
                todo.push(id);
            }
        }
    }
    seen
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The answer of the copy-and-compile rule for every pair, without
    /// shortcuts: what `candidates` must equal.
    fn exhaustive(
        workflow: &Workflow,
        registry: &Registry,
        node: &NodeId,
        port: &PortId,
        direction: PortDirection,
    ) -> Vec<PortRef> {
        let graph = workflow.graph();
        let baseline = compile(workflow, registry);
        let mut found = Vec::new();
        for (other, instance) in graph.nodes {
            if other == node {
                continue;
            }
            let Some(definition) =
                edit::definition_of(instance, &workflow.subgraphs, graph.variables, registry)
            else {
                continue;
            };
            let here = PortRef {
                node: node.clone(),
                port: port.clone(),
            };
            let ports: Vec<PortId> = match direction {
                PortDirection::Output => definition.inputs.iter().map(|i| i.id.clone()).collect(),
                PortDirection::Input => definition.outputs.iter().map(|o| o.id.clone()).collect(),
            };
            for p in ports {
                let there = PortRef {
                    node: other.clone(),
                    port: p,
                };
                let (from, to) = match direction {
                    PortDirection::Output => (here.clone(), there.clone()),
                    PortDirection::Input => (there.clone(), here.clone()),
                };
                if tried(workflow, registry, &baseline, None, &from, &to) {
                    found.push(there);
                }
            }
        }
        found
    }

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_ext_example::ExampleExtension).unwrap();
        registry
    }

    fn same_for_every_port(workflow: &Workflow, registry: &Registry, what: &str) -> usize {
        let mut asked = 0;
        for (id, instance) in &workflow.nodes {
            let Some(definition) =
                edit::definition_of(instance, &workflow.subgraphs, &workflow.variables, registry)
            else {
                continue;
            };
            let ports = definition
                .outputs
                .iter()
                .map(|o| (o.id.clone(), PortDirection::Output))
                .chain(
                    definition
                        .inputs
                        .iter()
                        .map(|i| (i.id.clone(), PortDirection::Input)),
                );
            for (port, direction) in ports {
                let quick = candidates(workflow, registry, None, id, &port, direction);
                let slow = exhaustive(workflow, registry, id, &port, direction);
                assert_eq!(quick, slow, "{what}: {id}.{port} ({direction:?})");
                asked += 1;
            }
        }
        asked
    }

    #[test]
    fn the_shortcuts_change_no_answer_in_any_example() {
        let registry = registry();
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&examples).unwrap() {
            let dir = entry.unwrap().path();
            for file in std::fs::read_dir(&dir).into_iter().flatten() {
                let file = file.unwrap().path();
                if file.to_string_lossy().ends_with(".ovflow.json") {
                    files.push(file);
                }
            }
        }
        let mut asked = 0;
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            // Workflows of extensions this registry lacks are not about this.
            let Ok(workflow) = Workflow::from_json(&text) else {
                continue;
            };
            // Other graphs are judged pair by pair, as `exhaustive` does.
            if !connected_only(&workflow.nodes) {
                continue;
            }
            asked += same_for_every_port(&workflow, &registry, &file.display().to_string());
        }
        assert!(asked > 50, "only {asked} ports were asked");
    }

    #[test]
    fn the_shortcuts_change_no_answer_in_chains_and_branches() {
        let registry = registry();
        let node = |i: usize, a: serde_json::Value, b: serde_json::Value| {
            (
                format!("n{i}"),
                serde_json::json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": b}}),
            )
        };
        let from = |i: usize| serde_json::json!({"connection": {"node": format!("n{i}"), "port": "result"}});
        let one = serde_json::json!({"const": 1.0});
        // A chain, a diamond, and an integer constant beside float sources.
        let mut nodes: serde_json::Map<String, serde_json::Value> = (0..12)
            .map(|i| {
                if i == 0 {
                    node(0, one.clone(), one.clone())
                } else {
                    node(i, from(i - 1), one.clone())
                }
            })
            .collect();
        nodes.insert("d".into(), serde_json::json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": from(3), "b": from(7)}}));
        nodes.insert("i".into(), serde_json::json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": {"const": 2}, "b": from(5)}}));
        nodes.insert("t".into(), serde_json::json!({"type": "std.image.threshold", "type_version": 1, "inputs": {"threshold": from(2)}}));
        let workflow = serde_json::json!({"format": "openvision.workflow", "format_version": 5, "name": "Chain", "nodes": nodes});
        let workflow = Workflow::from_json(&workflow.to_string()).unwrap();
        assert!(same_for_every_port(&workflow, &registry, "chain") > 30);
    }
}
