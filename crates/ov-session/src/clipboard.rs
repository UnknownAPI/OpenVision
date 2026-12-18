//! Copying and pasting nodes.
//!
//! Copying is read-only: [`Session::copy_nodes`] returns a [`Fragment`], the
//! nodes as a workflow file writes them plus their places on the canvas.
//! Pasting is not a command of its own: [`Session::paste_commands`] turns a
//! fragment into ordinary edit commands — `insert_node` for every node, with
//! a fresh id, then `replace_node` for those that read another pasted node —
//! which a frontend applies as one batch (one revision, one undo step).
//!
//! What the pasted nodes read is rewritten so that the graph stays valid:
//! a connection to, an ordering after, or an expression reference
//! (`$node.port`) to a node that was copied with them follows that node's
//! new id; one to a node outside the fragment is kept if that node exists
//! in the target graph, and otherwise a connection or ordering is dropped
//! (the input falls back to its default) — an expression is kept as written
//! and its unknown reference is reported by validation.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{NodeId, SubgraphId};
use ov_engine::{Binding, ExpressionReference as Reference, NodeInstance, rewrite_expression};
use serde::{Deserialize, Serialize};

use crate::edit::{EditCommand, Position};
use crate::session::{Session, SessionError};

/// Nodes copied from a graph, with their positions on its canvas.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fragment {
    pub nodes: BTreeMap<NodeId, NodeInstance>,
    /// Canvas positions of the nodes that have one.
    #[serde(default)]
    pub positions: BTreeMap<NodeId, Position>,
}

/// The nodes of a graph and, if it has one, its canvas layout.
type GraphView<'a> = (
    &'a BTreeMap<NodeId, NodeInstance>,
    Option<&'a BTreeMap<NodeId, crate::layout::NodeLayout>>,
);

impl Session {
    /// The nodes `ids` of the workflow's graph (`subgraph` `None`) or of a
    /// subgraph, as a fragment that can be pasted. Changes nothing.
    pub fn copy_nodes(
        &self,
        subgraph: Option<&SubgraphId>,
        ids: &[NodeId],
    ) -> Result<Fragment, SessionError> {
        let (nodes, layout) = self.graph_of(subgraph)?;
        let mut fragment = Fragment::default();
        for id in ids {
            let node = nodes
                .get(id)
                .ok_or_else(|| crate::edit::EditError::UnknownNode(id.clone()))?;
            fragment.nodes.insert(id.clone(), node.clone());
            if let Some(place) = layout.and_then(|l| l.get(id)) {
                fragment.positions.insert(
                    id.clone(),
                    Position {
                        x: f64::from(place.x),
                        y: f64::from(place.y),
                    },
                );
            }
        }
        Ok(fragment)
    }

    /// The edit commands that paste `fragment` into the workflow's graph or
    /// a subgraph, `offset` away from where the nodes were. Apply them as
    /// one batch. Changes nothing.
    pub fn paste_commands(
        &self,
        subgraph: Option<&SubgraphId>,
        fragment: &Fragment,
        offset: Position,
    ) -> Result<Vec<EditCommand>, SessionError> {
        let (existing, _) = self.graph_of(subgraph)?;
        // Fresh ids: the copied id if it is free, else `<id>_2`, `<id>_3`, …
        let mut taken: BTreeSet<NodeId> = existing.keys().cloned().collect();
        let mut renamed: BTreeMap<NodeId, NodeId> = BTreeMap::new();
        for id in fragment.nodes.keys() {
            let mut candidate = id.clone();
            let mut suffix = 2u32;
            while taken.contains(&candidate) {
                candidate = NodeId::new(format!("{}_{suffix}", id.as_str()))
                    .map_err(crate::edit::EditError::from)?;
                suffix += 1;
            }
            taken.insert(candidate.clone());
            renamed.insert(id.clone(), candidate);
        }
        let target = |node: &NodeId| -> Option<NodeId> {
            renamed
                .get(node)
                .cloned()
                .or_else(|| existing.contains_key(node).then(|| node.clone()))
        };

        let mut inserts = Vec::new();
        let mut replaces = Vec::new();
        for (old, node) in &fragment.nodes {
            let new = renamed[old].clone();
            let mut full = node.clone();
            let mut reads_fragment = false;
            full.inputs = node
                .inputs
                .iter()
                .filter_map(|(port, binding)| {
                    let binding = match binding {
                        Binding::Connection { node, port } => {
                            reads_fragment |= renamed.contains_key(node);
                            Binding::Connection {
                                node: target(node)?,
                                port: port.clone(),
                            }
                        }
                        Binding::Expression(text) => {
                            let rewritten = rewrite_expression(text, |reference| match reference {
                                Reference::Output { node, port } => {
                                    let node = NodeId::new(node.as_str()).ok()?;
                                    let new = renamed.get(&node)?;
                                    reads_fragment = true;
                                    Some(Reference::Output {
                                        node: new.as_str().to_owned(),
                                        port: port.clone(),
                                    })
                                }
                                _ => None,
                            });
                            Binding::Expression(rewritten.unwrap_or_else(|| text.clone()))
                        }
                        other => other.clone(),
                    };
                    Some((port.clone(), binding))
                })
                .collect();
            full.after = node
                .after
                .iter()
                .filter_map(|before| {
                    reads_fragment |= renamed.contains_key(before);
                    target(before)
                })
                .collect();
            let position = fragment.positions.get(old).map(|p| Position {
                x: p.x + offset.x,
                y: p.y + offset.y,
            });
            if reads_fragment {
                // Inserted first without what it reads from the fragment
                // (those nodes may not exist yet), completed afterwards.
                let mut first = full.clone();
                first.inputs.retain(|_, binding| match binding {
                    Binding::Connection { node, .. } => !renamed.values().any(|n| n == node),
                    Binding::Expression(_) => false,
                    _ => true,
                });
                first.after.retain(|n| !renamed.values().any(|r| r == n));
                inserts.push(EditCommand::InsertNode {
                    id: Some(new.clone()),
                    node: first,
                    position,
                });
                replaces.push(EditCommand::ReplaceNode {
                    node: new,
                    with: full,
                });
            } else {
                inserts.push(EditCommand::InsertNode {
                    id: Some(new),
                    node: full,
                    position,
                });
            }
        }
        let commands = inserts.into_iter().chain(replaces);
        Ok(match subgraph {
            None => commands.collect(),
            Some(subgraph) => commands
                .map(|command| EditCommand::Within {
                    subgraph: subgraph.clone(),
                    command: Box::new(command),
                })
                .collect(),
        })
    }

    /// The nodes of a graph and its canvas positions.
    fn graph_of(&self, subgraph: Option<&SubgraphId>) -> Result<GraphView<'_>, SessionError> {
        match subgraph {
            None => Ok((&self.workflow().nodes, Some(&self.layout().nodes))),
            Some(id) => {
                let graph = self
                    .workflow()
                    .subgraphs
                    .get(id)
                    .ok_or_else(|| crate::edit::EditError::UnknownSubgraph(id.clone()))?;
                Ok((
                    &graph.nodes,
                    self.layout().subgraphs.get(id).map(|l| &l.nodes),
                ))
            }
        }
    }
}
