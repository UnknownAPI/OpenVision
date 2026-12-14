//! Where a node that is not in a graph yet could be connected.
//!
//! An editor asks this when a node is taken from the library, before it is
//! put down: the answer says which ports belong together and into which
//! connections the node fits. Nothing changes; the compiler's own rules
//! decide, and the edit that follows is checked like any other.

use crate::edit::{self, EditCommand, EditError};
use crate::session::{PortRef, Session};
use ov_core::{NodeDefinition, NodeId, NodeTypeId, PortId, SubgraphId, Type};
use ov_engine::{Binding, NodeInstance, NodeTypes, compile, takes};
use serde::Serialize;
use std::collections::BTreeMap;

/// What a node would find in the graph it is brought to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InsertionOffer {
    /// The identifier it would get; a command that adds it may name it, so
    /// that the commands after it can connect it.
    pub node: NodeId,
    pub definition: NodeDefinition,
    /// For each of its inputs: the outputs of the graph it takes.
    pub inputs: BTreeMap<PortId, Vec<PortRef>>,
    /// For each of its outputs: the inputs of the graph that take it and
    /// have no value of their own yet.
    pub outputs: BTreeMap<PortId, Vec<PortRef>>,
    /// The connections it fits into.
    pub connections: Vec<Between>,
}

/// A connection a node can be put into: what comes from `from` enters the
/// node at `input`, and `output` goes on to `to`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Between {
    pub from: PortRef,
    pub to: PortRef,
    pub input: PortId,
    pub output: PortId,
}

/// A node of the graph as far as its ports are concerned.
struct Around<'a> {
    id: &'a NodeId,
    instance: &'a NodeInstance,
    definition: NodeDefinition,
    types: NodeTypes,
}

impl Session {
    /// Where the node `command` adds could be connected. `command` is one
    /// that adds a node (`add_node`, `insert_node`, `add_operation`); it is
    /// refused as it would be when it is applied.
    pub fn insertion_offer(&self, command: EditCommand) -> Result<InsertionOffer, EditError> {
        let trial = self.prepare(vec![command])?;
        let added = trial.effects.first().and_then(|e| e.added.clone());
        let Some((subgraph, node, _)) = added else {
            return Err(EditError::AddsNoNode);
        };
        let subgraph = subgraph.as_ref();
        let registry = self.registry();
        let workflow = &trial.workflow;
        let analysis = compile(workflow, registry);
        let nothing = BTreeMap::new();
        let types = match subgraph {
            None => &analysis.node_types,
            Some(id) => analysis
                .subgraphs
                .get(id)
                .map_or(&nothing, |graph| &graph.node_types),
        };
        let Some(graph) = workflow.graph_of(subgraph) else {
            return Err(EditError::AddsNoNode);
        };
        let described = |instance: &NodeInstance| {
            edit::definition_of(instance, &workflow.subgraphs, graph.variables, registry)
                .map(std::borrow::Cow::into_owned)
        };
        let Some(definition) = graph.nodes.get(&node).and_then(described) else {
            return Err(EditError::AddsNoNode);
        };
        let around: Vec<Around> = graph
            .nodes
            .iter()
            .filter(|(id, _)| **id != node)
            .filter_map(|(id, instance)| {
                Some(Around {
                    id,
                    instance,
                    definition: described(instance)?,
                    types: types.get(id).cloned().unwrap_or_default(),
                })
            })
            .collect();
        let none = BTreeMap::new();

        let inputs = definition
            .inputs
            .iter()
            .map(|input| {
                let found = around.iter().flat_map(|other| {
                    let fits = other.types.outputs.iter().filter(|(_, ty)| {
                        ty.is_concrete()
                            && takes(registry, &definition, &none, &[(&input.id, ty)]).is_some()
                    });
                    fits.map(|(port, _)| port_of(other.id, port))
                });
                (input.id.clone(), found.collect())
            })
            .collect();

        let outputs = definition
            .outputs
            .iter()
            // What a generic output gives is known once its node is connected.
            .filter(|output| output.ty.is_concrete())
            .map(|output| {
                let found = around.iter().flat_map(|other| {
                    let free = other.definition.inputs.iter().filter(|input| {
                        !other.instance.inputs.contains_key(&input.id)
                            && accepts(registry, &around, other, &input.id, &output.ty)
                    });
                    free.map(|input| port_of(other.id, &input.id))
                });
                (output.id.clone(), found.collect())
            })
            .collect();

        let mut connections = Vec::new();
        for to in &around {
            for (port, binding) in &to.instance.inputs {
                let Binding::Connection {
                    node: source,
                    port: out,
                } = binding
                else {
                    continue;
                };
                let Some(ty) = output_type(&around, source, out) else {
                    continue;
                };
                // An input that has to be given first, then the others.
                let ways = [true, false].into_iter().flat_map(|needed| {
                    let entries = definition.inputs.iter();
                    entries.filter(move |i| i.default.is_none() == needed)
                });
                let way = ways.filter(|input| !input.advanced).find_map(|input| {
                    let chosen = takes(registry, &definition, &none, &[(&input.id, ty)])?;
                    let gives = |output: &&ov_core::OutputDefinition| {
                        let given = output.ty.substitute(&chosen);
                        given.is_concrete() && accepts(registry, &around, to, port, &given)
                    };
                    let same = definition
                        .outputs
                        .iter()
                        .filter(gives)
                        .find(|output| &output.ty.substitute(&chosen) == ty);
                    let output = same.or_else(|| definition.outputs.iter().find(gives))?;
                    Some((input.id.clone(), output.id.clone()))
                });
                if let Some((input, output)) = way {
                    connections.push(Between {
                        from: port_of(source, out),
                        to: port_of(to.id, port),
                        input,
                        output,
                    });
                }
            }
        }
        Ok(InsertionOffer {
            node,
            definition,
            inputs,
            outputs,
            connections,
        })
    }
}

impl Session {
    /// The node types that have to be given something and take it from one of
    /// the outputs of `node`: what may come after it.
    pub fn followers(&self, subgraph: Option<&SubgraphId>, node: &NodeId) -> Vec<NodeTypeId> {
        let registry = self.registry();
        let analysis = compile(self.workflow(), registry);
        let types = match subgraph {
            None => Some(&analysis.node_types),
            Some(id) => (analysis.subgraphs.get(id)).map(|graph| &graph.node_types),
        };
        let Some(types) = types.and_then(|types| types.get(node)) else {
            return Vec::new();
        };
        let none = BTreeMap::new();
        let outputs: Vec<&Type> = (types.outputs.values())
            .filter(|ty| ty.is_concrete())
            .collect();
        let fits = |definition: &NodeDefinition| {
            let needed = |input: &&ov_core::InputDefinition| input.default.is_none();
            definition.inputs.iter().filter(needed).any(|input| {
                outputs
                    .iter()
                    .any(|ty| takes(registry, definition, &none, &[(&input.id, ty)]).is_some())
            })
        };
        (registry.nodes())
            .filter(|node| fits(&node.definition))
            .map(|node| node.definition.id.clone())
            .collect()
    }
}

fn port_of(node: &NodeId, port: &PortId) -> PortRef {
    PortRef {
        node: node.clone(),
        port: port.clone(),
    }
}

fn output_type<'a>(around: &'a [Around], node: &NodeId, port: &PortId) -> Option<&'a Type> {
    let source = around.iter().find(|other| other.id == node)?;
    source.types.outputs.get(port).filter(|ty| ty.is_concrete())
}

/// Whether `node` takes `ty` at `port` beside what it is connected to already.
fn accepts(
    registry: &ov_core::Registry,
    around: &[Around],
    node: &Around,
    port: &PortId,
    ty: &Type,
) -> bool {
    let none = BTreeMap::new();
    let chosen = node.instance.type_args().unwrap_or(&none);
    let mut sources: Vec<(&PortId, &Type)> = vec![(port, ty)];
    for (other, binding) in &node.instance.inputs {
        if let Binding::Connection {
            node: source,
            port: out,
        } = binding
            && other != port
            && let Some(ty) = output_type(around, source, out)
        {
            sources.push((other, ty));
        }
    }
    takes(registry, &node.definition, chosen, &sources).is_some()
}
