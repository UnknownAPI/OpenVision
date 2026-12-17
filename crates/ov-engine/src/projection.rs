//! Views of a workflow for programs: a structured description with
//! everything the compiler resolved, and a compact text that says the same
//! in fewer bytes.
//!
//! Both are derived from the workflow and are read-only: the workflow file
//! stays the only thing that is ever parsed back. See
//! `docs/machine-interface.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ov_core::{
    Capabilities, Diagnostic, InterfaceId, NodeId, PortId, Registry, SubgraphId, Type, VariableId,
};
use ov_expr::Reference;
use serde::Serialize;
use serde_json::Value;

use crate::compile::{GraphAnalysis, OperationBody, compile};
use crate::interface::Interface;
use crate::workflow::{
    Binding, Graph, NodeInstance, Variable, VariableScope, Workflow, WorkflowFileError,
    WorkflowInput, WorkflowOutput,
};

pub const INSPECTION_SCHEMA: &str = "openvision.inspection";
pub const INSPECTION_SCHEMA_VERSION: u32 = 1;

/// A fingerprint of what a workflow says: `fnv1a64:` and 16 hexadecimal
/// digits over its canonical JSON. Two files that differ only in
/// formatting have the same one. It detects that a workflow changed
/// between reading and writing; it is not a cryptographic hash and proves
/// nothing about who wrote a file. `requires` is left out: it is derived
/// from the registry when a file is written, so recording it is not a
/// change of what the workflow says.
pub fn content_hash(workflow: &Workflow) -> Result<String, WorkflowFileError> {
    if workflow.requires.is_empty() {
        return Ok(crate::workflow::fnv1a64(workflow.to_json()?.as_bytes()));
    }
    let mut without = workflow.clone();
    without.requires.clear();
    Ok(crate::workflow::fnv1a64(without.to_json()?.as_bytes()))
}

/// An input port of a node as the workflow uses it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InputInspection {
    /// The type of the port in this workflow; where the compiler could not
    /// resolve it, the declared type, which may name a type parameter.
    #[serde(rename = "type")]
    pub ty: Type,
    /// What the port is bound to, as in the workflow file. Absent: the
    /// port uses its default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<Binding>,
}

/// One node with what the compiler knows about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeInspection {
    /// The id of the node type, or `core.<operation>` for a structured
    /// operation.
    pub kind: String,
    /// For a structured operation: its part of the workflow file (which
    /// subgraphs it runs and how).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<Value>,
    pub inputs: BTreeMap<PortId, InputInspection>,
    pub outputs: BTreeMap<PortId, Type>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<NodeId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<OperationBody>,
    /// Absent if the node type is not registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Capabilities>,
}

/// One graph: the workflow's own or a subgraph's.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphInspection {
    pub inputs: BTreeMap<InterfaceId, WorkflowInput>,
    pub outputs: BTreeMap<InterfaceId, WorkflowOutput>,
    /// Order and sections of the inputs and outputs, where the workflow says
    /// any; it never affects a run.
    #[serde(skip_serializing_if = "Interface::is_empty")]
    pub interface: Interface,
    pub variables: BTreeMap<VariableId, Variable>,
    pub nodes: BTreeMap<NodeId, NodeInspection>,
    /// Nodes left out because of the limit that was asked for.
    pub nodes_omitted: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SubgraphInspection {
    pub name: String,
    pub description: String,
    #[serde(flatten)]
    pub graph: GraphInspection,
}

/// How much there is, whatever was left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub nodes: usize,
    pub subgraphs: usize,
    pub bindings: usize,
    pub expressions: usize,
}

/// The size of the representations of the workflow, in bytes of UTF-8.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Sizes {
    /// The workflow file as the application writes it.
    pub canonical: usize,
    /// The same without insignificant whitespace.
    pub canonical_minified: usize,
    /// [`compact`].
    pub compact: usize,
}

/// A workflow described for a program.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Inspection {
    pub schema: &'static str,
    pub schema_version: u32,
    pub format_version: u32,
    pub content_hash: String,
    pub name: String,
    pub description: String,
    /// Whether the workflow compiles without errors.
    pub valid: bool,
    /// The order in which the nodes of the workflow's own graph run, if
    /// the workflow is valid.
    pub order: Option<Vec<NodeId>>,
    pub diagnostics: Vec<Diagnostic>,
    pub counts: Counts,
    pub sizes: Sizes,
    #[serde(flatten)]
    pub graph: GraphInspection,
    pub subgraphs: BTreeMap<SubgraphId, SubgraphInspection>,
}

fn inspect_node(
    instance: &NodeInstance,
    id: &NodeId,
    analysis: &GraphAnalysis,
    registry: &Registry,
) -> NodeInspection {
    let registered = instance.node_type().and_then(|ty| registry.node(ty));
    let definition = registered
        .map(|registered| &registered.definition)
        .or_else(|| analysis.definitions.get(id));
    let resolved = analysis.node_types.get(id);
    let mut inputs: BTreeMap<PortId, InputInspection> = BTreeMap::new();
    let mut outputs: BTreeMap<PortId, Type> = BTreeMap::new();
    if let Some(definition) = definition {
        for port in &definition.inputs {
            let ty = resolved
                .and_then(|types| types.inputs.get(&port.id))
                .unwrap_or(&port.ty);
            inputs.insert(
                port.id.clone(),
                InputInspection {
                    ty: ty.clone(),
                    binding: instance.inputs.get(&port.id).cloned(),
                },
            );
        }
        for port in &definition.outputs {
            let ty = resolved
                .and_then(|types| types.outputs.get(&port.id))
                .unwrap_or(&port.ty);
            outputs.insert(port.id.clone(), ty.clone());
        }
    }
    let operation = match instance.node_type() {
        Some(_) => None,
        None => operation_of(instance),
    };
    NodeInspection {
        kind: match instance.node_type() {
            Some(ty) => ty.to_string(),
            None => format!("core.{}", instance.kind.name()),
        },
        operation,
        inputs,
        outputs,
        after: instance.after.iter().cloned().collect(),
        bodies: analysis.bodies.get(id).cloned().unwrap_or_default(),
        capabilities: definition.map(|definition| definition.capabilities),
    }
}

/// What a node is, as the workflow file says it, without its bindings and
/// its ordering.
fn node_document(instance: &NodeInstance) -> serde_json::Map<String, Value> {
    let mut document = match serde_json::to_value(instance) {
        Ok(Value::Object(document)) => document,
        _ => serde_json::Map::new(),
    };
    document.remove("inputs");
    document.remove("after");
    document
}

fn operation_of(instance: &NodeInstance) -> Option<Value> {
    node_document(instance)
        .into_iter()
        .next()
        .map(|(_, value)| value)
}

fn inspect_graph(
    graph: Graph<'_>,
    analysis: &GraphAnalysis,
    registry: &Registry,
    limit: Option<usize>,
) -> GraphInspection {
    let shown = limit.unwrap_or(usize::MAX);
    GraphInspection {
        inputs: graph.inputs.clone(),
        outputs: graph.outputs.clone(),
        interface: graph.interface.normalized(graph),
        variables: graph.variables.clone(),
        nodes: graph
            .nodes
            .iter()
            .take(shown)
            .map(|(id, instance)| (id.clone(), inspect_node(instance, id, analysis, registry)))
            .collect(),
        nodes_omitted: graph.nodes.len().saturating_sub(shown),
    }
}

fn count(graph: Graph<'_>, counts: &mut Counts) {
    counts.nodes += graph.nodes.len();
    let bindings = graph
        .nodes
        .values()
        .flat_map(|instance| instance.inputs.values())
        .chain(graph.variables.values().filter_map(|v| v.source.as_ref()));
    for binding in bindings {
        counts.bindings += 1;
        if matches!(binding, Binding::Expression(_)) {
            counts.expressions += 1;
        }
    }
}

/// Describes a workflow with everything the compiler resolved: types of
/// ports, ports of structured operations, the execution order and the
/// diagnostics. With `max_nodes`, every graph lists at most that many
/// nodes (in the order of their identifiers) and says how many it left
/// out; counts, sizes and diagnostics always cover the whole workflow.
pub fn inspect(
    workflow: &Workflow,
    registry: &Registry,
    max_nodes: Option<usize>,
) -> Result<Inspection, WorkflowFileError> {
    let compiled = compile(workflow, registry);
    let own = GraphAnalysis {
        node_types: compiled.node_types,
        variable_expressions: compiled.variable_expressions,
        definitions: compiled.definitions,
        bodies: compiled.bodies,
        body_choices: compiled.body_choices,
        interface: compiled.interface,
    };
    let empty = GraphAnalysis::default();
    let mut counts = Counts {
        subgraphs: workflow.subgraphs.len(),
        ..Counts::default()
    };
    count(workflow.graph(), &mut counts);
    for subgraph in workflow.subgraphs.values() {
        count(subgraph.graph(), &mut counts);
    }
    let canonical = workflow.to_json()?;
    let minified = serde_json::to_string(workflow).map_err(WorkflowFileError::Syntax)?;
    Ok(Inspection {
        schema: INSPECTION_SCHEMA,
        schema_version: INSPECTION_SCHEMA_VERSION,
        format_version: workflow.written_version(),
        content_hash: content_hash(workflow)?,
        name: workflow.name.clone(),
        description: workflow.description.clone(),
        valid: compiled.plan.is_some(),
        order: compiled
            .plan
            .as_ref()
            .map(|plan| plan.order().cloned().collect()),
        diagnostics: compiled.diagnostics,
        counts,
        sizes: Sizes {
            canonical: canonical.len(),
            canonical_minified: minified.len(),
            compact: compact(workflow).len(),
        },
        graph: inspect_graph(workflow.graph(), &own, registry, max_nodes),
        subgraphs: workflow
            .subgraphs
            .iter()
            .map(|(id, subgraph)| {
                let analysis = compiled.subgraphs.get(id).unwrap_or(&empty);
                (
                    id.clone(),
                    SubgraphInspection {
                        name: subgraph.name.clone(),
                        description: subgraph.description.clone(),
                        graph: inspect_graph(subgraph.graph(), analysis, registry, max_nodes),
                    },
                )
            })
            .collect(),
    })
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "?".to_owned())
}

/// A binding in the notation of expressions: `$node.port`, `@input`, a
/// variable by its name, a constant as JSON, an expression between braces.
fn binding_text(binding: &Binding) -> String {
    match binding {
        Binding::Const(literal) => json(literal),
        Binding::Connection { node, port } => Reference::Output {
            node: node.to_string(),
            port: port.to_string(),
        }
        .text(),
        Binding::Input(input) => Reference::Input(input.to_string()).text(),
        Binding::Variable(variable) => Reference::Variable(variable.to_string()).text(),
        Binding::Expression(text) => format!("{{{text}}}"),
    }
}

fn compact_graph(graph: Graph<'_>, indent: &str, text: &mut String) {
    // Writing to a `String` cannot fail.
    for (id, input) in
        (graph.interface.input_order(graph).iter()).filter_map(|id| graph.inputs.get_key_value(id))
    {
        let _ = write!(text, "{indent}in {id}: {}", input.ty);
        if let Some(default) = &input.default {
            let _ = write!(text, " = {}", json(default));
        }
        text.push('\n');
    }
    for (id, variable) in graph.variables {
        let scope = match variable.scope {
            VariableScope::Constant => "const",
            VariableScope::Configuration => "config",
            VariableScope::Execution => "let",
            VariableScope::State => "state",
        };
        let _ = write!(text, "{indent}{scope} {id}: {}", variable.ty);
        if let Some(value) = &variable.value {
            let _ = write!(text, " = {}", json(value));
        }
        if let Some(source) = &variable.source {
            let _ = write!(text, " = {}", binding_text(source));
        }
        text.push('\n');
    }
    for (id, instance) in graph.nodes {
        let _ = write!(text, "{indent}{id} = ");
        let mut document = node_document(instance);
        match instance.node_type() {
            Some(ty) => {
                let _ = write!(text, "{ty}");
                if let Some(arguments) = document.remove("type_args") {
                    let _ = write!(text, "<{}>", json(&arguments));
                }
            }
            None => {
                for (key, value) in document {
                    let _ = match value {
                        Value::String(name) => write!(text, "{key} {name}"),
                        other => write!(text, "{key} {}", json(&other)),
                    };
                }
            }
        }
        let inputs: Vec<String> = instance
            .inputs
            .iter()
            .map(|(port, binding)| format!("{port}={}", binding_text(binding)))
            .collect();
        let _ = write!(text, "({})", inputs.join(", "));
        if !instance.after.is_empty() {
            let after: Vec<&str> = instance.after.iter().map(NodeId::as_str).collect();
            let _ = write!(text, " after {}", after.join(", "));
        }
        text.push('\n');
    }
    for (id, output) in (graph.interface.output_order(graph).iter())
        .filter_map(|id| graph.outputs.get_key_value(id))
    {
        let source = Reference::Output {
            node: output.source.node.to_string(),
            port: output.source.port.to_string(),
        };
        let _ = writeln!(text, "{indent}out {id}: {} = {}", output.ty, source.text());
    }
}

/// The workflow as a compact text: one line per input, variable, node and
/// output, bindings in the notation of expressions.
///
/// It is a projection for reading — by a person or a language model — and
/// cannot be parsed back. Left out: descriptions, display names, units and
/// the version of the node type an instance was written against.
/// Everything that decides what the workflow computes is there.
pub fn compact(workflow: &Workflow) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "workflow {}", json(&workflow.name));
    compact_graph(workflow.graph(), "", &mut text);
    for (id, subgraph) in &workflow.subgraphs {
        let _ = writeln!(text, "subgraph {id}");
        compact_graph(subgraph.graph(), "  ", &mut text);
    }
    text
}
