//! Where a node that is not in a graph yet could be connected.
//!
//! An editor asks this when a node is taken from the library, before it is
//! put down: the answer says which ports belong together and into which
//! connections the node fits. Nothing changes; the compiler's own rules
//! decide, and the edit that follows is checked like any other.

use crate::edit::{self, EditCommand, EditError};
use crate::session::{PortDirection, PortRef, Session};
use ov_core::{NodeDefinition, NodeId, NodeTypeId, PortId, SubgraphId, Type};
use ov_engine::{Binding, CompileResult, Graph, NodeInstance, NodeTypes, Workflow, compile, takes};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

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

/// A kind of node that could stand at the open end of a connection.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WireEnd {
    pub node_type: NodeTypeId,
    /// The port the connection would go to, or come from.
    pub port: PortId,
    /// It cannot do without it: that is what the node is for.
    pub wanted: bool,
}

/// A kind of node that makes of one value another that fits.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conversion {
    pub node_type: NodeTypeId,
    pub input: PortId,
    pub output: PortId,
}

/// What a node reads, however many nodes lie between, and what reads it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reach {
    pub reads: BTreeSet<NodeId>,
    pub read_by: BTreeSet<NodeId>,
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
        let mut around = nodes_of(workflow, graph, subgraph, &analysis, registry);
        around.retain(|other| *other.id != node);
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

    /// What could stand at the other end of a connection that begins at
    /// `port` of `node` and ends where nothing is: kinds of nodes that take
    /// what an output gives, or that give what an input takes. Those that
    /// are made for it come first.
    pub fn wire_ends(
        &self,
        subgraph: Option<&SubgraphId>,
        node: &NodeId,
        port: &PortId,
        direction: PortDirection,
    ) -> Vec<WireEnd> {
        let registry = self.registry();
        let workflow = self.workflow();
        let Some(graph) = workflow.graph_of(subgraph) else {
            return Vec::new();
        };
        let analysis = compile(workflow, registry);
        let around = nodes_of(workflow, graph, subgraph, &analysis, registry);
        let kinds = registry.nodes().map(|node| &node.definition);
        let mut found: Vec<WireEnd> = match direction {
            PortDirection::Output => {
                let Some(ty) = output_type(&around, node, port) else {
                    return Vec::new();
                };
                let end = |definition: &NodeDefinition| {
                    let input = entry(registry, definition, ty)?;
                    Some(WireEnd {
                        node_type: definition.id.clone(),
                        port: input.id.clone(),
                        wanted: input.default.is_none(),
                    })
                };
                kinds.filter_map(end).collect()
            }
            PortDirection::Input => {
                let Some(to) = around.iter().find(|other| other.id == node) else {
                    return Vec::new();
                };
                let end = |definition: &NodeDefinition| {
                    let output = definition.outputs.iter().find(|output| {
                        output.ty.is_concrete() && accepts(registry, &around, to, port, &output.ty)
                    })?;
                    Some(WireEnd {
                        node_type: definition.id.clone(),
                        port: output.id.clone(),
                        wanted: definition
                            .outputs
                            .first()
                            .is_some_and(|o| o.id == output.id),
                    })
                };
                kinds.filter_map(end).collect()
            }
        };
        found.sort_by_key(|end| !end.wanted);
        found
    }

    /// Kinds of nodes that make of what `from` gives something `to` takes.
    /// Only those that need nothing else and change nothing outside; the
    /// person chooses, because each means something.
    pub fn conversions(
        &self,
        subgraph: Option<&SubgraphId>,
        from: &PortRef,
        to: &PortRef,
    ) -> Vec<Conversion> {
        let registry = self.registry();
        let workflow = self.workflow();
        let Some(graph) = workflow.graph_of(subgraph) else {
            return Vec::new();
        };
        // What would be read by itself is no connection, whatever lies between.
        if from.node == to.node || self.reach(subgraph, &to.node).read_by.contains(&from.node) {
            return Vec::new();
        }
        let analysis = compile(workflow, registry);
        let around = nodes_of(workflow, graph, subgraph, &analysis, registry);
        let target = around.iter().find(|other| *other.id == to.node);
        let (Some(ty), Some(target)) = (output_type(&around, &from.node, &from.port), target)
        else {
            return Vec::new();
        };
        let none = BTreeMap::new();
        let mut found: Vec<(usize, Conversion)> = registry
            .nodes()
            .map(|node| &node.definition)
            .filter(|definition| !definition.capabilities.side_effects)
            .filter_map(|definition| {
                let mut needed = definition.inputs.iter().filter(|i| i.default.is_none());
                let (input, None) = (needed.next()?, needed.next()) else {
                    return None;
                };
                let chosen = takes(registry, definition, &none, &[(&input.id, ty)])?;
                let output = definition.outputs.iter().find(|output| {
                    let given = output.ty.substitute(&chosen);
                    given.is_concrete() && accepts(registry, &around, target, &to.port, &given)
                })?;
                let conversion = Conversion {
                    node_type: definition.id.clone(),
                    input: input.id.clone(),
                    output: output.id.clone(),
                };
                Some((
                    definition.inputs.len() + definition.outputs.len(),
                    conversion,
                ))
            })
            .collect();
        // The plainest first.
        found.sort_by_key(|(ports, _)| *ports);
        found
            .into_iter()
            .map(|(_, conversion)| conversion)
            .collect()
    }

    /// What `node` depends on and what depends on it, through connections,
    /// expressions, variables and the order that was asked for. Known also
    /// of a workflow that is not complete.
    pub fn reach(&self, subgraph: Option<&SubgraphId>, node: &NodeId) -> Reach {
        let Some(graph) = self.workflow().graph_of(subgraph) else {
            return Reach::default();
        };
        let sources = crate::layout::sources(graph);
        let mut readers: BTreeMap<&NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for (reader, read) in &sources {
            for source in read {
                readers.entry(source).or_default().insert((*reader).clone());
            }
        }
        let along = |next: &BTreeMap<&NodeId, BTreeSet<NodeId>>| {
            let mut found = BTreeSet::new();
            let mut open = vec![node.clone()];
            while let Some(at) = open.pop() {
                for other in next.get(&at).into_iter().flatten() {
                    if other != node
                        && graph.nodes.contains_key(other)
                        && found.insert(other.clone())
                    {
                        open.push(other.clone());
                    }
                }
            }
            found
        };
        Reach {
            reads: along(&sources),
            read_by: along(&readers),
        }
    }
}

/// The input a value of type `ty` would enter `definition` at: one that has to
/// be given before one that has a value.
fn entry<'a>(
    registry: &ov_core::Registry,
    definition: &'a NodeDefinition,
    ty: &Type,
) -> Option<&'a ov_core::InputDefinition> {
    let none = BTreeMap::new();
    let ways = [true, false].into_iter().flat_map(|needed| {
        let entries = definition.inputs.iter();
        entries.filter(move |i| i.default.is_none() == needed)
    });
    let mut open = ways.filter(|input| !input.advanced);
    open.find(|input| takes(registry, definition, &none, &[(&input.id, ty)]).is_some())
}

/// The nodes of a graph with what is known of their ports.
fn nodes_of<'a>(
    workflow: &'a Workflow,
    graph: Graph<'a>,
    subgraph: Option<&SubgraphId>,
    analysis: &CompileResult,
    registry: &ov_core::Registry,
) -> Vec<Around<'a>> {
    let types = match subgraph {
        None => Some(&analysis.node_types),
        Some(id) => (analysis.subgraphs.get(id)).map(|graph| &graph.node_types),
    };
    let described = |(id, instance): (&'a NodeId, &'a NodeInstance)| {
        let definition =
            edit::definition_of(instance, &workflow.subgraphs, graph.variables, registry)?;
        Some(Around {
            id,
            instance,
            definition: definition.into_owned(),
            types: types
                .and_then(|types| types.get(id))
                .cloned()
                .unwrap_or_default(),
        })
    };
    graph.nodes.iter().filter_map(described).collect()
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
