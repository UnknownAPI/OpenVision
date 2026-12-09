//! Refactorings: edits that change how a workflow is written without
//! changing what it computes.
//!
//! They are reached through [`crate::EditCommand`] like every other edit
//! and are applied to a copy by the session, so a refactoring that is
//! refused leaves the document as it was.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{InterfaceId, NodeId, PortId, Registry, SubgraphId, Type, VariableId};
use ov_engine::{
    Binding, ExpressionReference, GraphMut, NodeInstance, NodeKind, NodeTypes, OutputSource,
    Subgraph, Workflow, WorkflowInput, WorkflowOutput, compile, rewrite_expression,
};

use crate::edit::EditError;

/// What [`extract`] is asked to do.
pub(crate) struct Extraction {
    pub nodes: BTreeSet<NodeId>,
    pub subgraph: SubgraphId,
    pub name: String,
    pub description: String,
    pub node: Option<NodeId>,
    pub within: Option<SubgraphId>,
}

/// Something outside the selection that a selected node reads.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Node(NodeId, PortId),
    Input(InterfaceId),
    Variable(VariableId),
}

fn refuse(reason: impl Into<String>) -> EditError {
    EditError::NotExtractable {
        reason: reason.into(),
    }
}

/// `preferred`, or if that is taken `fallback`, then `fallback_2`, ….
fn free_name(taken: &BTreeSet<String>, preferred: &str, fallback: &str) -> String {
    if !taken.contains(preferred) {
        return preferred.to_owned();
    }
    if !taken.contains(fallback) {
        return fallback.to_owned();
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{fallback}_{suffix}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// The inputs of the new subgraph and what the call binds them to.
#[derive(Default)]
struct Incoming {
    by_source: BTreeMap<Source, InterfaceId>,
    inputs: BTreeMap<InterfaceId, WorkflowInput>,
    bindings: BTreeMap<PortId, Binding>,
}

impl Incoming {
    fn input_for(
        &mut self,
        source: Source,
        ty: Type,
        description: String,
    ) -> Result<InterfaceId, EditError> {
        if let Some(existing) = self.by_source.get(&source) {
            return Ok(existing.clone());
        }
        let taken: BTreeSet<String> = self.inputs.keys().map(ToString::to_string).collect();
        let (name, binding) = match &source {
            Source::Node(node, port) => (
                free_name(&taken, port.as_str(), &format!("{node}_{port}")),
                Binding::Connection {
                    node: node.clone(),
                    port: port.clone(),
                },
            ),
            Source::Input(input) => (
                free_name(&taken, input.as_str(), &format!("{input}_input")),
                Binding::Input(input.clone()),
            ),
            Source::Variable(variable) => (
                free_name(&taken, variable.as_str(), &format!("{variable}_variable")),
                Binding::Variable(variable.clone()),
            ),
        };
        let id = InterfaceId::new(name.as_str())?;
        self.inputs.insert(
            id.clone(),
            WorkflowInput {
                ty,
                description,
                default: None,
            },
        );
        self.bindings.insert(PortId::new(name.as_str())?, binding);
        self.by_source.insert(source, id.clone());
        Ok(id)
    }
}

/// The outputs of the new subgraph: one per output port of a selected node
/// that something outside the selection reads.
struct Outgoing<'a> {
    types: &'a BTreeMap<NodeId, NodeTypes>,
    by_port: BTreeMap<(NodeId, PortId), PortId>,
    outputs: BTreeMap<InterfaceId, WorkflowOutput>,
}

impl Outgoing<'_> {
    fn output_for(&mut self, node: &NodeId, port: &PortId) -> Result<PortId, EditError> {
        let key = (node.clone(), port.clone());
        if let Some(existing) = self.by_port.get(&key) {
            return Ok(existing.clone());
        }
        let ty = output_type(self.types, node, port)?;
        let taken: BTreeSet<String> = self.outputs.keys().map(ToString::to_string).collect();
        let name = free_name(&taken, port.as_str(), &format!("{node}_{port}"));
        self.outputs.insert(
            InterfaceId::new(name.as_str())?,
            WorkflowOutput {
                ty,
                description: String::new(),
                unit: None,
                source: OutputSource {
                    node: node.clone(),
                    port: port.clone(),
                },
            },
        );
        let id = PortId::new(name.as_str())?;
        self.by_port.insert(key, id.clone());
        Ok(id)
    }
}

fn output_type(
    types: &BTreeMap<NodeId, NodeTypes>,
    node: &NodeId,
    port: &PortId,
) -> Result<Type, EditError> {
    types
        .get(node)
        .and_then(|types| types.outputs.get(port))
        .cloned()
        .ok_or_else(|| {
            refuse(format!(
                "the type of `{node}.{port}` is not known; resolve the problems of that node first"
            ))
        })
}

/// Moves `nodes` into a new subgraph and puts a call of it in their place.
///
/// - Everything a selected node reads from outside the selection — the
///   output of another node, an input or a variable of the graph, by a
///   binding or inside an expression — becomes an input of the subgraph,
///   one per source, bound at the call to that source.
/// - Every output of a selected node that something outside reads becomes
///   an output of the subgraph, and the readers (bindings, expressions,
///   variable sources, published outputs) are pointed at the call.
/// - Connections and orderings between selected nodes are kept as they
///   are, as are the identifiers of the nodes. Orderings across the
///   boundary are moved to the call.
///
/// Refused, with the workflow unchanged for the caller's copy semantics:
/// an empty selection, a `set` node (state belongs to the graph that
/// declares it), a boundary whose type is unknown, a node outside the
/// selection that lies between selected nodes, and any extraction after
/// which a workflow without errors would have one.
///
/// Returns the id of the call.
pub(crate) fn extract(
    workflow: &mut Workflow,
    registry: &Registry,
    extraction: Extraction,
) -> Result<NodeId, EditError> {
    let Extraction {
        nodes: selected,
        subgraph: target,
        name,
        description,
        node: call_id,
        within,
    } = extraction;
    if selected.is_empty() {
        return Err(refuse("no nodes were selected"));
    }
    if workflow.subgraphs.contains_key(&target) {
        return Err(EditError::DuplicateSubgraph(target));
    }
    let before = compile(workflow, registry);
    let types = match &within {
        None => &before.node_types,
        Some(id) => before
            .subgraphs
            .get(id)
            .map(|analysis| &analysis.node_types)
            .ok_or_else(|| EditError::UnknownSubgraph(id.clone()))?,
    };
    let graph = workflow
        .graph_of(within.as_ref())
        .ok_or_else(|| match &within {
            Some(id) => EditError::UnknownSubgraph(id.clone()),
            None => refuse("the workflow has no graph"),
        })?;
    for id in &selected {
        let instance = graph
            .nodes
            .get(id)
            .ok_or_else(|| EditError::UnknownNode(id.clone()))?;
        if let NodeKind::Set { variable } = &instance.kind {
            return Err(refuse(format!(
                "`{id}` writes the state variable `{variable}`, which belongs to this graph"
            )));
        }
    }
    let call_id = match call_id {
        Some(id) if graph.nodes.contains_key(&id) && !selected.contains(&id) => {
            return Err(EditError::DuplicateNode(id));
        }
        Some(id) => id,
        None => {
            let mut candidate = NodeId::new(target.as_str())?;
            let mut suffix = 2u32;
            while graph.nodes.contains_key(&candidate) && !selected.contains(&candidate) {
                candidate = NodeId::new(format!("{target}_{suffix}"))?;
                suffix += 1;
            }
            candidate
        }
    };

    // The selected nodes, reading from the inputs of the new subgraph.
    let mut incoming = Incoming::default();
    let mut moved: BTreeMap<NodeId, NodeInstance> = BTreeMap::new();
    let mut call_after: BTreeSet<NodeId> = BTreeSet::new();
    for id in &selected {
        let Some(instance) = graph.nodes.get(id) else {
            continue;
        };
        let mut instance = instance.clone();
        for binding in instance.inputs.values_mut() {
            let replacement = match &*binding {
                Binding::Const(_) => None,
                Binding::Connection { node, .. } if selected.contains(node) => None,
                Binding::Connection { node, port } => {
                    let ty = output_type(types, node, port)?;
                    Some(Binding::Input(incoming.input_for(
                        Source::Node(node.clone(), port.clone()),
                        ty,
                        String::new(),
                    )?))
                }
                Binding::Input(input) => {
                    let declared = graph.inputs.get(input).ok_or_else(|| {
                        refuse(format!(
                            "`{id}` reads the input `{input}`, which does not exist"
                        ))
                    })?;
                    Some(Binding::Input(incoming.input_for(
                        Source::Input(input.clone()),
                        declared.ty.clone(),
                        declared.description.clone(),
                    )?))
                }
                Binding::Variable(variable) => {
                    let declared = graph.variables.get(variable).ok_or_else(|| {
                        refuse(format!(
                            "`{id}` reads the variable `{variable}`, which does not exist"
                        ))
                    })?;
                    Some(Binding::Input(incoming.input_for(
                        Source::Variable(variable.clone()),
                        declared.ty.clone(),
                        declared.description.clone(),
                    )?))
                }
                Binding::Expression(text) => {
                    let mut failure = None;
                    let rewritten = rewrite_expression(text, |reference| {
                        let source = match reference {
                            ExpressionReference::Output { node, port } => {
                                let (node, port) = (
                                    NodeId::new(node.as_str()).ok()?,
                                    PortId::new(port.as_str()).ok()?,
                                );
                                if selected.contains(&node) {
                                    return None;
                                }
                                Source::Node(node, port)
                            }
                            ExpressionReference::Input(input) => {
                                Source::Input(InterfaceId::new(input.as_str()).ok()?)
                            }
                            ExpressionReference::Variable(variable) => {
                                Source::Variable(VariableId::new(variable.as_str()).ok()?)
                            }
                        };
                        let (ty, description) = match &source {
                            Source::Node(node, port) => match output_type(types, node, port) {
                                Ok(ty) => (ty, String::new()),
                                Err(error) => {
                                    failure.get_or_insert(error);
                                    return None;
                                }
                            },
                            // A name that refers to nothing stays as it is
                            // and is reported inside the subgraph.
                            Source::Input(input) => {
                                let declared = graph.inputs.get(input)?;
                                (declared.ty.clone(), declared.description.clone())
                            }
                            Source::Variable(variable) => {
                                let declared = graph.variables.get(variable)?;
                                (declared.ty.clone(), declared.description.clone())
                            }
                        };
                        match incoming.input_for(source, ty, description) {
                            Ok(input) => Some(ExpressionReference::Input(input.to_string())),
                            Err(error) => {
                                failure.get_or_insert(error);
                                None
                            }
                        }
                    })
                    .ok_or_else(|| {
                        refuse(format!(
                            "an expression of `{id}` has a syntax error; correct it first"
                        ))
                    })?;
                    if let Some(error) = failure {
                        return Err(error);
                    }
                    Some(Binding::Expression(rewritten))
                }
            };
            if let Some(replacement) = replacement {
                *binding = replacement;
            }
        }
        // What had to run before a selected node has to run before the call.
        let (inside, outside): (BTreeSet<NodeId>, BTreeSet<NodeId>) = instance
            .after
            .iter()
            .cloned()
            .partition(|other| selected.contains(other));
        instance.after = inside;
        call_after.extend(outside);
        moved.insert(id.clone(), instance);
    }

    // Everything that stays, reading from the outputs of the call.
    let mut outgoing = Outgoing {
        types,
        by_port: BTreeMap::new(),
        outputs: BTreeMap::new(),
    };
    let mut redirect = |binding: &mut Binding, what: &str| -> Result<(), EditError> {
        match binding {
            Binding::Connection { node, port } if selected.contains(node) => {
                *port = outgoing.output_for(node, port)?;
                *node = call_id.clone();
            }
            Binding::Expression(text) => {
                let mut failure = None;
                let rewritten = rewrite_expression(text, |reference| {
                    let ExpressionReference::Output { node, port } = reference else {
                        return None;
                    };
                    let (node, port) = (
                        NodeId::new(node.as_str()).ok()?,
                        PortId::new(port.as_str()).ok()?,
                    );
                    if !selected.contains(&node) {
                        return None;
                    }
                    match outgoing.output_for(&node, &port) {
                        Ok(output) => Some(ExpressionReference::Output {
                            node: call_id.to_string(),
                            port: output.to_string(),
                        }),
                        Err(error) => {
                            failure.get_or_insert(error);
                            None
                        }
                    }
                });
                if let Some(error) = failure {
                    return Err(error);
                }
                match rewritten {
                    Some(rewritten) => *text = rewritten,
                    // Unparsable text cannot be checked for references to
                    // the selection.
                    None => {
                        return Err(refuse(format!(
                            "an expression of {what} has a syntax error; correct it first"
                        )));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    };
    let mut remaining: BTreeMap<NodeId, NodeInstance> = BTreeMap::new();
    for (id, instance) in graph.nodes {
        if selected.contains(id) {
            continue;
        }
        let mut instance = instance.clone();
        for binding in instance.inputs.values_mut() {
            redirect(binding, &format!("`{id}`"))?;
        }
        if instance.after.iter().any(|other| selected.contains(other)) {
            instance.after.retain(|other| !selected.contains(other));
            instance.after.insert(call_id.clone());
        }
        remaining.insert(id.clone(), instance);
    }
    let mut variables = graph.variables.clone();
    for (id, variable) in &mut variables {
        if let Some(source) = &mut variable.source {
            redirect(source, &format!("the variable `{id}`"))?;
        }
    }
    let mut outputs = graph.outputs.clone();
    for output in outputs.values_mut() {
        if selected.contains(&output.source.node) {
            output.source.port = outgoing.output_for(&output.source.node, &output.source.port)?;
            output.source.node = call_id.clone();
        }
    }

    let mut call = NodeInstance::of(NodeKind::Call {
        subgraph: target.clone(),
    });
    call.inputs = incoming.bindings;
    call.after = call_after;
    remaining.insert(call_id.clone(), call);
    let extracted = Subgraph {
        name,
        description,
        category: String::new(),
        inputs: incoming.inputs,
        outputs: outgoing.outputs,
        variables: BTreeMap::new(),
        nodes: moved,
    };

    // From here on the workflow changes.
    let had_errors = before.has_errors();
    let known: BTreeSet<String> = before
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error())
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    let Some(GraphMut {
        outputs: graph_outputs,
        variables: graph_variables,
        nodes: graph_nodes,
        ..
    }) = workflow.graph_mut(within.as_ref())
    else {
        return Err(refuse("the graph does not exist"));
    };
    *graph_nodes = remaining;
    *graph_variables = variables;
    *graph_outputs = outputs;
    workflow.subgraphs.insert(target, extracted);

    let after = compile(workflow, registry);
    for diagnostic in after.diagnostics.iter().filter(|d| d.is_error()) {
        if diagnostic.code == "cycle" && !known.contains(&diagnostic.message) {
            return Err(refuse(
                "a node outside the selection lies between selected nodes: the call would have to run both before and after it",
            ));
        }
        if !had_errors {
            return Err(refuse(format!(
                "the result would not be valid: {}",
                diagnostic.message
            )));
        }
    }
    Ok(call_id)
}

/// Gives a variable another identifier and updates everything that names
/// it: bindings, expressions of nodes and of other variables, and the
/// `set` nodes that write it.
pub(crate) fn rename_variable(
    graph: GraphMut<'_>,
    id: &VariableId,
    to: &VariableId,
) -> Result<(), EditError> {
    if id == to {
        return if graph.variables.contains_key(id) {
            Ok(())
        } else {
            Err(EditError::UnknownVariable(id.clone()))
        };
    }
    if graph.variables.contains_key(to) {
        return Err(EditError::DuplicateVariable(to.clone()));
    }
    let variable = graph
        .variables
        .remove(id)
        .ok_or_else(|| EditError::UnknownVariable(id.clone()))?;
    graph.variables.insert(to.clone(), variable);

    let rename = |binding: &mut Binding| match binding {
        Binding::Variable(variable) if variable == id => *variable = to.clone(),
        Binding::Expression(text) => {
            let rewritten = rewrite_expression(text, |reference| match reference {
                ExpressionReference::Variable(name) if name == id.as_str() => {
                    Some(ExpressionReference::Variable(to.to_string()))
                }
                _ => None,
            });
            // Text that does not parse names nothing and is left alone.
            if let Some(rewritten) = rewritten {
                *text = rewritten;
            }
        }
        _ => {}
    };
    for instance in graph.nodes.values_mut() {
        instance.inputs.values_mut().for_each(rename);
        if let NodeKind::Set { variable } = &mut instance.kind {
            if variable == id {
                *variable = to.clone();
            }
        }
    }
    for variable in graph.variables.values_mut() {
        if let Some(source) = &mut variable.source {
            rename(source);
        }
    }
    Ok(())
}
