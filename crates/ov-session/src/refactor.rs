//! Refactorings: edits that change how a workflow is written without
//! changing what it computes.
//!
//! They are reached through [`crate::EditCommand`] like every other edit
//! and are applied to a copy by the session, so a refactoring that is
//! refused leaves the document as it was.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{InterfaceId, NodeId, PortId, Registry, SubgraphId, Type, VariableId};
use ov_engine::{
    Binding, ExpressionReference, GraphMut, Interface, NodeInstance, NodeKind, NodeTypes,
    OutputSource, Subgraph, Variable, Workflow, WorkflowInput, WorkflowOutput, compile,
    operation_definition, rewrite_expression,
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
        interface: Interface::default(),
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

/// Gives a node another identifier and updates everything in its graph that
/// names it: connections, expressions, `after` lists and published outputs.
pub(crate) fn rename_node(graph: GraphMut<'_>, id: &NodeId, to: &NodeId) -> Result<(), EditError> {
    if !graph.nodes.contains_key(id) {
        return Err(EditError::UnknownNode(id.clone()));
    }
    if id == to {
        return Ok(());
    }
    if graph.nodes.contains_key(to) {
        return Err(EditError::DuplicateNode(to.clone()));
    }
    if let Some(instance) = graph.nodes.remove(id) {
        graph.nodes.insert(to.clone(), instance);
    }
    each_binding(graph.nodes, graph.variables, &mut |binding| match binding {
        Binding::Connection { node, .. } if node == id => *node = to.clone(),
        Binding::Expression(text) => {
            let rewritten = rewrite_expression(text, |reference| match reference {
                ExpressionReference::Output { node, port } if node == id.as_str() => {
                    Some(ExpressionReference::Output {
                        node: to.to_string(),
                        port: port.clone(),
                    })
                }
                _ => None,
            });
            // Text that does not parse names nothing and is left alone.
            if let Some(rewritten) = rewritten {
                *text = rewritten;
            }
        }
        _ => {}
    });
    for instance in graph.nodes.values_mut() {
        if instance.after.remove(id) {
            instance.after.insert(to.clone());
        }
    }
    for output in graph.outputs.values_mut() {
        if &output.source.node == id {
            output.source.node = to.clone();
        }
    }
    Ok(())
}

/// Gives an input (or, with `output`, an output) of the workflow or of a
/// subgraph another identifier and updates everything in the workflow that
/// names it. Refused where the nodes that run the subgraph would get other
/// ports than the renamed one.
pub(crate) fn rename_interface(
    workflow: &mut Workflow,
    registry: &Registry,
    within: Option<&SubgraphId>,
    output: bool,
    id: &InterfaceId,
    to: &InterfaceId,
) -> Result<(), EditError> {
    let refuse = |reason: String| EditError::NotRenamable {
        id: id.clone(),
        to: to.clone(),
        reason,
    };
    // Branches of one node have to publish the same outputs.
    if let Some(body) = within.filter(|_| output) {
        let other = |s: &&SubgraphId| {
            *s != body && (workflow.subgraphs.get(*s)).is_some_and(|s| s.outputs.contains_key(id))
        };
        for (name, node) in all_nodes(workflow).into_iter().flatten() {
            let runs = node.kind.subgraphs();
            if let Some(other) = runs.iter().find(|s| runs.contains(&body) && other(s)) {
                return Err(refuse(format!(
                    "node `{name}` runs `{body}` or `{other}`, which have to publish the same outputs"
                )));
            }
        }
    }
    // What a loop carries is an input and an output with one name.
    let carried = within.is_some_and(|body| {
        let graphs = all_nodes(workflow);
        graphs
            .into_iter()
            .flatten()
            .any(|(_, node)| match &node.kind {
                NodeKind::ForEach(o) => &o.body == body && o.carry.contains(id),
                NodeKind::Repeat(o) => &o.body == body && o.carry.contains(id),
                _ => false,
            })
    });
    let ports = |workflow: &Workflow, node: &NodeInstance| {
        let d = operation_definition(
            &workflow.subgraphs,
            &workflow.variables,
            registry,
            &node.kind,
        );
        d.map(|d| {
            let ins: BTreeSet<String> = d.inputs.iter().map(|p| p.id.to_string()).collect();
            let outs: BTreeSet<String> = d.outputs.iter().map(|p| p.id.to_string()).collect();
            (ins, outs)
        })
    };
    // The ports every node that runs the subgraph has before.
    let before: Vec<_> = match within {
        None => Vec::new(),
        Some(body) => all_nodes(workflow)
            .into_iter()
            .flatten()
            .filter(|(_, node)| node.kind.subgraphs().contains(&body))
            .map(|(name, node)| (name.clone(), ports(workflow, node)))
            .collect(),
    };
    for side in [false, true] {
        if side == output || carried {
            rename_one(workflow, within, side, id, to)?;
        }
    }
    let Some(body) = within else { return Ok(()) };
    let after: Vec<_> = all_nodes(workflow)
        .into_iter()
        .flatten()
        .filter(|(_, node)| node.kind.subgraphs().contains(&body))
        .map(|(_, node)| ports(workflow, node))
        .collect();
    for ((node, before), after) in before.into_iter().zip(after) {
        let (Some(before), Some(after)) = (before, after) else {
            continue;
        };
        let expected = |ports: &BTreeSet<String>, found: &BTreeSet<String>, side: bool| {
            if side != output && !carried {
                return ports == found;
            }
            let mut wanted = ports.clone();
            if found.contains(to.as_str()) && !ports.contains(to.as_str()) {
                wanted.insert(to.to_string());
                // Another branch may still have the old one.
                if side || !found.contains(id.as_str()) {
                    wanted.remove(id.as_str());
                }
            }
            &wanted == found && !(ports.contains(id.as_str()) && ports.contains(to.as_str()))
        };
        if !expected(&before.0, &after.0, false) || !expected(&before.1, &after.1, true) {
            return Err(refuse(format!(
                "node `{node}` would have other ports than before; it has a port of its own with that name, or runs another subgraph that shares this one"
            )));
        }
    }
    Ok(())
}

/// The nodes of the workflow and of every subgraph.
fn all_nodes(workflow: &Workflow) -> Vec<&BTreeMap<NodeId, NodeInstance>> {
    std::iter::once(&workflow.nodes)
        .chain(workflow.subgraphs.values().map(|s| &s.nodes))
        .collect()
}

fn rename_one(
    workflow: &mut Workflow,
    within: Option<&SubgraphId>,
    output: bool,
    id: &InterfaceId,
    to: &InterfaceId,
) -> Result<(), EditError> {
    let Some(graph) = workflow.graph_mut(within) else {
        return Err(EditError::UnknownSubgraph(
            within
                .cloned()
                .unwrap_or_else(|| SubgraphId::from_static("workflow")),
        ));
    };
    if output {
        if id != to && graph.outputs.contains_key(to) {
            return Err(EditError::DuplicateInterface(to.clone()));
        }
        let declared = (graph.outputs.remove(id))
            .ok_or_else(|| EditError::UnknownWorkflowOutput(id.clone()))?;
        graph.outputs.insert(to.clone(), declared);
    } else {
        if id != to && graph.inputs.contains_key(to) {
            return Err(EditError::DuplicateInterface(to.clone()));
        }
        let declared =
            (graph.inputs.remove(id)).ok_or_else(|| EditError::UnknownWorkflowInput(id.clone()))?;
        graph.inputs.insert(to.clone(), declared);
        each_binding(graph.nodes, graph.variables, &mut |binding| match binding {
            Binding::Input(input) if input == id => *input = to.clone(),
            Binding::Expression(text) => {
                let rewritten = rewrite_expression(text, |reference| match reference {
                    ExpressionReference::Input(name) if name == id.as_str() => {
                        Some(ExpressionReference::Input(to.to_string()))
                    }
                    _ => None,
                });
                if let Some(rewritten) = rewritten {
                    *text = rewritten;
                }
            }
            _ => {}
        });
    }
    graph.interface.replace(output, id, Some(to));

    let Some(body) = within else { return Ok(()) };
    let (Ok(port), Ok(renamed)) = (PortId::new(id.as_str()), PortId::new(to.as_str())) else {
        return Ok(());
    };
    // Which inputs other branches of the same node still have under this name.
    let shared: BTreeSet<SubgraphId> = (workflow.subgraphs.iter())
        .filter(|(other, s)| *other != body && s.inputs.contains_key(id))
        .map(|(other, _)| other.clone())
        .collect();
    let mut graphs = vec![(
        &mut workflow.nodes,
        &mut workflow.variables,
        &mut workflow.outputs,
    )];
    graphs.extend(
        (workflow.subgraphs.values_mut()).map(|s| (&mut s.nodes, &mut s.variables, &mut s.outputs)),
    );
    for (nodes, variables, outputs) in graphs {
        let mut callers = BTreeSet::new();
        for (node, instance) in nodes.iter_mut() {
            if !instance.kind.subgraphs().contains(&body) {
                continue;
            }
            callers.insert(node.clone());
            let swap = |name: &mut Option<InterfaceId>| {
                if name.as_ref() == Some(id) {
                    *name = Some(to.clone());
                }
            };
            let mut own = false;
            match &mut instance.kind {
                NodeKind::ForEach(o) => {
                    if output {
                        swap(&mut o.keep);
                        if o.carry.remove(id) {
                            o.carry.insert(to.clone());
                        }
                    } else {
                        own = &o.item == id || o.index.as_ref() == Some(id);
                        if &o.item == id {
                            o.item = to.clone();
                        }
                        swap(&mut o.index);
                    }
                }
                NodeKind::Repeat(o) => {
                    if output {
                        swap(&mut o.stop);
                        if o.carry.remove(id) {
                            o.carry.insert(to.clone());
                        }
                    } else {
                        own = o.index.as_ref() == Some(id);
                        swap(&mut o.index);
                    }
                }
                _ => {}
            }
            if output || own {
                continue;
            }
            let kept = instance
                .kind
                .subgraphs()
                .iter()
                .any(|s| shared.contains(*s));
            let binding = match kept {
                true => instance.inputs.get(&port).cloned(),
                false => instance.inputs.remove(&port),
            };
            if let Some(binding) = binding {
                instance.inputs.insert(renamed.clone(), binding);
            }
        }
        if !output || callers.is_empty() {
            continue;
        }
        each_binding(nodes, variables, &mut |binding| match binding {
            Binding::Connection { node, port: from } if from == &port && callers.contains(node) => {
                *from = renamed.clone();
            }
            Binding::Expression(text) => {
                let rewritten = rewrite_expression(text, |reference| match reference {
                    ExpressionReference::Output { node, port: from }
                        if from == port.as_str() && callers.iter().any(|c| c.as_str() == node) =>
                    {
                        Some(ExpressionReference::Output {
                            node: node.clone(),
                            port: renamed.to_string(),
                        })
                    }
                    _ => None,
                });
                if let Some(rewritten) = rewritten {
                    *text = rewritten;
                }
            }
            _ => {}
        });
        for declared in outputs.values_mut() {
            if declared.source.port == port && callers.contains(&declared.source.node) {
                declared.source.port = renamed.clone();
            }
        }
    }
    Ok(())
}

/// Every binding of a graph: those of nodes and the sources of variables.
fn each_binding(
    nodes: &mut BTreeMap<NodeId, NodeInstance>,
    variables: &mut BTreeMap<VariableId, Variable>,
    change: &mut dyn FnMut(&mut Binding),
) {
    for instance in nodes.values_mut() {
        instance.inputs.values_mut().for_each(&mut *change);
    }
    for variable in variables.values_mut() {
        if let Some(source) = &mut variable.source {
            change(source);
        }
    }
}
