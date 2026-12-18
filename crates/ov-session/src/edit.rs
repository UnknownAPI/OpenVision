//! The edit command model.
//!
//! Every semantic change to a workflow is one [`EditCommand`]. Commands are
//! plain data, so the same value can come from a GUI, a script or a test, and
//! applying one is all-or-nothing.
//!
//! Commands check *referential* validity only — that the nodes, ports and
//! interface entries they name exist. Whether the resulting workflow is
//! *semantically* valid (types, cycles, missing inputs) is the compiler's
//! job and is reported as diagnostics, so an editor can pass through invalid
//! intermediate states while the user works.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ov_core::{
    IdError, InterfaceId, Literal, NodeDefinition, NodeId, NodeTypeId, PortId, Registry,
    SubgraphId, Type, TypeVarId, VariableId, core_types,
};
use ov_engine::{
    Binding, BodyRole, ForEachOperation, Graph, GraphMut, IfOperation, Interface, MatchCase,
    MatchOperation, NodeInstance, NodeKind, RepeatOperation, Subgraph, TryOperation, Variable,
    Workflow, WorkflowInput, WorkflowOutput, operation_definition,
};
use serde::{Deserialize, Serialize};

/// A canvas position supplied by a frontend.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// One semantic change to the workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditCommand {
    /// Adds an instance of a registered node type. Without `id`, one is
    /// derived from the type (`threshold`, `threshold_2`, …).
    AddNode {
        node_type: NodeTypeId,
        id: Option<NodeId>,
        /// Where an editor should draw it. Stored in the layout, not the
        /// workflow.
        position: Option<Position>,
    },
    /// Adds a node as it would be written in a workflow file: an instance
    /// of a registered type or a structured operation, with its bindings.
    /// The type must be registered and the subgraphs it runs must exist.
    /// Without `id`, one is derived from the type or the subgraph.
    InsertNode {
        id: Option<NodeId>,
        node: NodeInstance,
        position: Option<Position>,
    },
    /// Replaces what a node is and what its inputs are bound to, keeping
    /// its id, its place on the canvas and every connection, ordering and
    /// published output that refers to it. This is how the subgraphs or
    /// the cases of a structured operation are changed.
    ReplaceNode {
        node: NodeId,
        with: NodeInstance,
    },
    /// Chooses the subgraph a structured operation runs in one of its
    /// roles (`then`, `else`, `body`, `fallback`, `default`, or a case of
    /// a `match` given as `{"case": <value>}`), or with `subgraph: null`
    /// leaves an optional role empty and removes a case. A case that does
    /// not exist yet is added. Which roles a node has and which of them
    /// may be empty is in `DocumentState::body_choices`.
    SetBody {
        node: NodeId,
        role: BodyRole,
        subgraph: Option<SubgraphId>,
    },
    /// Adds a structured operation together with new, empty subgraphs for
    /// it to run: `if` with a `then` and an `else`, `match` on a boolean
    /// with a case for each value, `for_each` with a body that takes a
    /// float `item` (bound of 1000 items), `repeat` with an empty body
    /// (bound of 100 iterations), `try` with a body and a fallback. `within` is the subgraph whose graph gets
    /// the node (`null`: the workflow's own).
    AddOperation {
        operation: String,
        within: Option<SubgraphId>,
        id: Option<NodeId>,
        position: Option<Position>,
    },
    /// Removes nodes together with every connection from them, every
    /// ordering after them and every published output sourced from them.
    RemoveNodes {
        nodes: Vec<NodeId>,
    },
    /// Binds an input port to a source, or with `binding: null` returns it
    /// to the node definition's default.
    SetBinding {
        node: NodeId,
        port: PortId,
        binding: Option<Binding>,
    },
    /// Connects an output port to an input port, replacing the input's
    /// previous binding.
    Connect {
        from_node: NodeId,
        from_port: PortId,
        to_node: NodeId,
        to_port: PortId,
    },
    /// Removes the connection into an input port, if there is one.
    Disconnect {
        node: NodeId,
        port: PortId,
    },
    /// States which nodes must have run before `node`, in addition to the
    /// nodes it reads from. Replaces what was stated before.
    SetOrder {
        node: NodeId,
        after: BTreeSet<NodeId>,
    },
    /// Chooses the argument of a type parameter of a generic node, or with
    /// `ty: null` leaves it to inference again.
    SetTypeArgument {
        node: NodeId,
        param: TypeVarId,
        #[serde(rename = "type")]
        ty: Option<Type>,
    },
    /// Declares a workflow input or replaces its declaration.
    SetWorkflowInput {
        id: InterfaceId,
        input: WorkflowInput,
    },
    /// Removes a workflow input and every binding to it.
    RemoveWorkflowInput {
        id: InterfaceId,
    },
    /// Publishes a node output or replaces a published output.
    SetWorkflowOutput {
        id: InterfaceId,
        output: WorkflowOutput,
    },
    RemoveWorkflowOutput {
        id: InterfaceId,
    },
    /// Gives a workflow input another identifier and updates everything in
    /// the workflow that names it: bindings, expressions, and for the input
    /// of a subgraph every node that runs it. What names it outside (tests,
    /// studies, programs) is not changed.
    RenameWorkflowInput {
        id: InterfaceId,
        to: InterfaceId,
    },
    /// The same for a published output.
    RenameWorkflowOutput {
        id: InterfaceId,
        to: InterfaceId,
    },
    /// Says in which order and under which headings the inputs and outputs
    /// are shown. Names stay what they are, so nothing a run computes
    /// changes. What is left out follows in alphabetical order.
    ArrangeInterface {
        interface: Interface,
    },
    /// Declares a variable or replaces its declaration. Bindings refer to
    /// the identifier, so changing the display name breaks nothing.
    SetVariable {
        id: VariableId,
        variable: Variable,
    },
    /// Removes a variable and every node input bound to it. Another
    /// variable computed from it keeps its source and is reported as
    /// invalid until it is given a new one.
    RemoveVariable {
        id: VariableId,
    },
    /// Gives a variable another identifier and updates every binding,
    /// expression and `set` node that names it. To change only what is
    /// displayed, set `name` with `set_variable` instead.
    RenameVariable {
        id: VariableId,
        to: VariableId,
    },
    /// Gives a node another identifier and updates everything in its graph
    /// that names it: connections, expressions (`$node.port`), the nodes
    /// that run after it and the outputs it publishes. Its place on the
    /// canvas goes with it. To change only what is displayed, there is
    /// nothing else: a node is shown by its identifier and its type's name.
    RenameNode {
        node: NodeId,
        to: NodeId,
    },
    /// Moves nodes into a new subgraph and puts a call of it in their
    /// place. What the nodes read from outside becomes inputs of the
    /// subgraph, what is read from them outside becomes its outputs, and
    /// everything is reconnected; identifiers of the nodes are kept.
    /// `within` is the subgraph whose graph the nodes are in (`null`: the
    /// workflow's own); `node` is the id of the call (default: derived
    /// from `subgraph`). Refused without any change when the result would
    /// not be equivalent (see `docs/transactions.md`).
    ExtractSubgraph {
        nodes: Vec<NodeId>,
        /// Identifier of the subgraph to create.
        subgraph: SubgraphId,
        #[serde(default)]
        name: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        node: Option<NodeId>,
        #[serde(default)]
        within: Option<SubgraphId>,
    },
    /// Changes the workflow's name and description.
    SetMetadata {
        name: String,
        description: String,
    },
    /// Creates an empty subgraph, or changes the name and description of an
    /// existing one (and its category, when given; otherwise it is kept).
    SetSubgraph {
        id: SubgraphId,
        name: String,
        description: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        category: Option<String>,
    },
    /// Copies a subgraph under a new identifier: its interface, variables
    /// and nodes, which keep their identifiers. Nothing runs the copy yet.
    /// Refused when `to` exists.
    DuplicateSubgraph {
        from: SubgraphId,
        to: SubgraphId,
        /// Display name of the copy (default: that of `from`).
        #[serde(default)]
        name: Option<String>,
    },
    /// Removes a subgraph that no node runs any more.
    RemoveSubgraph {
        id: SubgraphId,
    },
    /// Applies a command to the graph of a subgraph instead of the
    /// workflow's own. Every command that edits nodes, bindings, inputs,
    /// outputs or variables can be applied this way; inside a subgraph
    /// "workflow input" and "workflow output" mean those of the subgraph.
    Within {
        subgraph: SubgraphId,
        command: Box<EditCommand>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("node type `{0}` is not registered")]
    UnknownNodeType(NodeTypeId),
    #[error("a node named `{0}` already exists")]
    DuplicateNode(NodeId),
    #[error("there is no node `{0}`")]
    UnknownNode(NodeId),
    #[error("node `{node}` has no input port `{port}`")]
    UnknownInputPort { node: NodeId, port: PortId },
    #[error("node `{node}` has no output port `{port}`")]
    UnknownOutputPort { node: NodeId, port: PortId },
    #[error("node `{node}` has no type parameter `{param}`")]
    UnknownTypeParameter { node: NodeId, param: TypeVarId },
    #[error("the workflow declares no input `{0}`")]
    UnknownWorkflowInput(InterfaceId),
    #[error("the workflow publishes no output `{0}`")]
    UnknownWorkflowOutput(InterfaceId),
    #[error("an input or output named `{0}` already exists")]
    DuplicateInterface(InterfaceId),
    #[error("`{0}` is arranged more than once")]
    ArrangedTwice(InterfaceId),
    #[error("`{id}` cannot be renamed to `{to}`: {reason}")]
    NotRenamable {
        id: InterfaceId,
        to: InterfaceId,
        reason: String,
    },
    #[error("the workflow declares no variable `{0}`")]
    UnknownVariable(VariableId),
    #[error("a variable named `{0}` already exists")]
    DuplicateVariable(VariableId),
    #[error("a subgraph named `{0}` already exists")]
    DuplicateSubgraph(SubgraphId),
    #[error("the nodes cannot be extracted: {reason}")]
    NotExtractable { reason: String },
    #[error("there is no subgraph `{0}`")]
    UnknownSubgraph(SubgraphId),
    #[error("subgraph `{subgraph}` is still run by {user}")]
    SubgraphInUse { subgraph: SubgraphId, user: String },
    #[error("`{0}` is not a structured operation that can be added with empty subgraphs")]
    UnknownOperation(String),
    #[error("this command does not edit a graph and cannot be applied within a subgraph")]
    NotAGraphCommand,
    #[error("this command adds no node")]
    AddsNoNode,
    #[error("node `{node}`: {reason}")]
    InvalidBody { node: NodeId, reason: String },
    #[error("node `{node}`: the case value does not fit: {reason}")]
    InvalidCase { node: NodeId, reason: String },
    #[error(transparent)]
    InvalidId(#[from] IdError),
}

impl EditError {
    /// A stable identifier of the kind of error, for programs.
    pub fn code(&self) -> &'static str {
        match self {
            EditError::UnknownNodeType(_) => "unknown-node-type",
            EditError::DuplicateNode(_) => "duplicate-node",
            EditError::UnknownNode(_) => "unknown-node",
            EditError::UnknownInputPort { .. } => "unknown-input-port",
            EditError::UnknownOutputPort { .. } => "unknown-output-port",
            EditError::UnknownTypeParameter { .. } => "unknown-type-parameter",
            EditError::UnknownWorkflowInput(_) => "unknown-input",
            EditError::UnknownWorkflowOutput(_) => "unknown-output",
            EditError::DuplicateInterface(_) => "duplicate-interface",
            EditError::ArrangedTwice(_) => "arranged-twice",
            EditError::NotRenamable { .. } => "not-renamable",
            EditError::UnknownVariable(_) => "unknown-variable",
            EditError::DuplicateVariable(_) => "duplicate-variable",
            EditError::DuplicateSubgraph(_) => "duplicate-subgraph",
            EditError::NotExtractable { .. } => "not-extractable",
            EditError::UnknownSubgraph(_) => "unknown-subgraph",
            EditError::SubgraphInUse { .. } => "subgraph-in-use",
            EditError::UnknownOperation(_) => "unknown-operation",
            EditError::NotAGraphCommand => "not-a-graph-command",
            EditError::AddsNoNode => "adds-no-node",
            EditError::InvalidBody { .. } => "invalid-body",
            EditError::InvalidCase { .. } => "invalid-case",
            EditError::InvalidId(_) => "invalid-id",
        }
    }
}

/// What applying a command did beyond changing the workflow.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct EditEffect {
    /// A node that was created: the graph it is in and the position
    /// requested for it.
    pub added: Option<(Option<SubgraphId>, NodeId, Option<Position>)>,
    /// Subgraphs created together with the node, by the role they have
    /// for it (`body`, `then`, …).
    pub created: Vec<(String, SubgraphId)>,
    /// Nodes that were moved from the graph of `added` into a new subgraph.
    pub extracted: Option<(SubgraphId, BTreeSet<NodeId>)>,
    /// A variable of the workflow's own graph that got another identifier.
    pub renamed: Option<(Option<SubgraphId>, VariableId, VariableId)>,
    /// An input of the workflow itself that got another identifier.
    pub renamed_input: Option<(InterfaceId, InterfaceId)>,
    /// A node that got another identifier: the graph it is in, from, to.
    pub renamed_node: Option<(Option<SubgraphId>, NodeId, NodeId)>,
}

/// Applies `command` to `workflow`. On error the workflow may be partly
/// changed: callers apply commands to a copy.
pub(crate) fn apply(
    workflow: &mut Workflow,
    registry: &Registry,
    command: EditCommand,
) -> Result<EditEffect, EditError> {
    match command {
        EditCommand::RenameWorkflowInput { id, to } => {
            crate::refactor::rename_interface(workflow, registry, None, false, &id, &to)?;
            Ok(EditEffect {
                renamed_input: Some((id, to)),
                ..EditEffect::default()
            })
        }
        EditCommand::RenameWorkflowOutput { id, to } => {
            crate::refactor::rename_interface(workflow, registry, None, true, &id, &to)?;
            Ok(EditEffect::default())
        }
        EditCommand::Within { subgraph, command }
            if matches!(
                *command,
                EditCommand::RenameWorkflowInput { .. } | EditCommand::RenameWorkflowOutput { .. }
            ) =>
        {
            // The nodes that run the subgraph name it, too.
            let (output, id, to) = match *command {
                EditCommand::RenameWorkflowInput { id, to } => (false, id, to),
                EditCommand::RenameWorkflowOutput { id, to } => (true, id, to),
                _ => return Err(EditError::NotAGraphCommand),
            };
            let within = Some(&subgraph);
            crate::refactor::rename_interface(workflow, registry, within, output, &id, &to)?;
            Ok(EditEffect::default())
        }
        EditCommand::Within { subgraph, command } => {
            // The subgraph is taken out while it is edited, so that the
            // interfaces of the others stay readable.
            let mut edited = workflow
                .subgraphs
                .remove(&subgraph)
                .ok_or_else(|| EditError::UnknownSubgraph(subgraph.clone()))?;
            let result =
                apply_to_graph(edited.graph_mut(), &workflow.subgraphs, registry, *command);
            workflow.subgraphs.insert(subgraph.clone(), edited);
            let mut effect = result?;
            if let Some(added) = &mut effect.added {
                added.0 = Some(subgraph.clone());
            }
            if let Some(renamed) = &mut effect.renamed {
                renamed.0 = Some(subgraph.clone());
            }
            if let Some(renamed) = &mut effect.renamed_node {
                renamed.0 = Some(subgraph);
            }
            Ok(effect)
        }
        EditCommand::SetSubgraph {
            id,
            name,
            description,
            category,
        } => {
            let subgraph = workflow.subgraphs.entry(id).or_default();
            subgraph.name = name;
            subgraph.description = description;
            if let Some(category) = category {
                subgraph.category = normalise_category(&category);
            }
            Ok(EditEffect::default())
        }
        EditCommand::DuplicateSubgraph { from, to, name } => {
            if workflow.subgraphs.contains_key(&to) {
                return Err(EditError::DuplicateSubgraph(to));
            }
            let mut copy = workflow
                .subgraphs
                .get(&from)
                .cloned()
                .ok_or(EditError::UnknownSubgraph(from))?;
            if let Some(name) = name {
                copy.name = name;
            }
            workflow.subgraphs.insert(to, copy);
            Ok(EditEffect::default())
        }
        EditCommand::RemoveSubgraph { id } => {
            if !workflow.subgraphs.contains_key(&id) {
                return Err(EditError::UnknownSubgraph(id));
            }
            let runs = |nodes: &BTreeMap<NodeId, NodeInstance>| {
                nodes
                    .iter()
                    .find(|(_, instance)| instance.kind.subgraphs().contains(&&id))
                    .map(|(node, _)| node.clone())
            };
            let user = runs(&workflow.nodes)
                .map(|node| format!("node `{node}`"))
                .or_else(|| {
                    workflow
                        .subgraphs
                        .iter()
                        .filter(|(other, _)| **other != id)
                        .find_map(|(other, subgraph)| {
                            runs(&subgraph.nodes)
                                .map(|node| format!("node `{node}` of subgraph `{other}`"))
                        })
                });
            if let Some(user) = user {
                return Err(EditError::SubgraphInUse { subgraph: id, user });
            }
            workflow.subgraphs.remove(&id);
            Ok(EditEffect::default())
        }
        EditCommand::AddOperation {
            operation,
            within,
            id,
            position,
        } => {
            let nodes = match &within {
                Some(subgraph) => {
                    &workflow
                        .subgraphs
                        .get(subgraph)
                        .ok_or_else(|| EditError::UnknownSubgraph(subgraph.clone()))?
                        .nodes
                }
                None => &workflow.nodes,
            };
            let id = match id {
                Some(id) if nodes.contains_key(&id) => return Err(EditError::DuplicateNode(id)),
                Some(id) => id,
                None => fresh_id(nodes, &operation)?,
            };
            // One new subgraph per role, named after the node.
            let mut created = Vec::new();
            let mut fresh = |role: &str| -> Result<SubgraphId, EditError> {
                let base = format!("{id}_{role}");
                let mut candidate = SubgraphId::new(base.as_str())?;
                let mut suffix = 2u32;
                while workflow.subgraphs.contains_key(&candidate) {
                    candidate = SubgraphId::new(format!("{base}_{suffix}"))?;
                    suffix += 1;
                }
                workflow
                    .subgraphs
                    .insert(candidate.clone(), Subgraph::default());
                created.push((role.to_owned(), candidate.clone()));
                Ok(candidate)
            };
            let kind = match operation.as_str() {
                "if" => NodeKind::If(IfOperation {
                    then: fresh("then")?,
                    otherwise: Some(fresh("else")?),
                }),
                "match" => NodeKind::Match(MatchOperation {
                    ty: core_types::BOOL.into(),
                    cases: vec![
                        MatchCase {
                            when: Literal::Bool(true),
                            run: fresh("true")?,
                        },
                        MatchCase {
                            when: Literal::Bool(false),
                            run: fresh("false")?,
                        },
                    ],
                    default: None,
                }),
                "for_each" => {
                    let body = fresh("body")?;
                    let item = InterfaceId::from_static("item");
                    if let Some(subgraph) = workflow.subgraphs.get_mut(&body) {
                        subgraph.inputs.insert(
                            item.clone(),
                            WorkflowInput {
                                ty: core_types::FLOAT.into(),
                                description: "The item of this iteration.".to_owned(),
                                default: None,
                            },
                        );
                    }
                    NodeKind::ForEach(ForEachOperation {
                        body,
                        item,
                        index: None,
                        carry: BTreeSet::new(),
                        keep: None,
                        max_iterations: 1000,
                    })
                }
                "repeat" => NodeKind::Repeat(RepeatOperation {
                    body: fresh("body")?,
                    index: None,
                    carry: BTreeSet::new(),
                    stop: None,
                    max_iterations: 100,
                }),
                "try" => NodeKind::Try(TryOperation {
                    body: fresh("body")?,
                    fallback: Some(fresh("fallback")?),
                    attempts: 1,
                }),
                _ => return Err(EditError::UnknownOperation(operation)),
            };
            let insert = EditCommand::InsertNode {
                id: Some(id),
                node: NodeInstance::of(kind),
                position,
            };
            let mut effect = apply(
                workflow,
                registry,
                match within {
                    Some(subgraph) => EditCommand::Within {
                        subgraph,
                        command: Box::new(insert),
                    },
                    None => insert,
                },
            )?;
            effect.created = created;
            Ok(effect)
        }
        EditCommand::ExtractSubgraph {
            nodes,
            subgraph,
            name,
            description,
            node,
            within,
        } => {
            let selected: BTreeSet<NodeId> = nodes.into_iter().collect();
            let call = crate::refactor::extract(
                workflow,
                registry,
                crate::refactor::Extraction {
                    nodes: selected.clone(),
                    subgraph: subgraph.clone(),
                    name,
                    description,
                    node,
                    within: within.clone(),
                },
            )?;
            Ok(EditEffect {
                added: Some((within, call, None)),
                extracted: Some((subgraph, selected)),
                ..EditEffect::default()
            })
        }
        EditCommand::SetMetadata { name, description } => {
            workflow.name = name;
            workflow.description = description;
            Ok(EditEffect::default())
        }
        command => {
            let graph = GraphMut {
                inputs: &mut workflow.inputs,
                outputs: &mut workflow.outputs,
                interface: &mut workflow.interface,
                variables: &mut workflow.variables,
                nodes: &mut workflow.nodes,
            };
            apply_to_graph(graph, &workflow.subgraphs, registry, command)
        }
    }
}

type Subgraphs = BTreeMap<SubgraphId, Subgraph>;

/// Applies a command that edits one graph. `subgraphs` are the subgraphs
/// the nodes of the graph can run.
fn apply_to_graph(
    workflow: GraphMut<'_>,
    subgraphs: &Subgraphs,
    registry: &Registry,
    command: EditCommand,
) -> Result<EditEffect, EditError> {
    let mut effect = EditEffect::default();
    match command {
        EditCommand::AddNode {
            node_type,
            id,
            position,
        } => {
            let registered = registry
                .node(&node_type)
                .ok_or_else(|| EditError::UnknownNodeType(node_type.clone()))?;
            let instance = NodeInstance::node(node_type, registered.definition.version);
            return apply_to_graph(
                workflow,
                subgraphs,
                registry,
                EditCommand::InsertNode {
                    id,
                    node: instance,
                    position,
                },
            );
        }
        EditCommand::ReplaceNode { node, with } => {
            if !workflow.nodes.contains_key(&node) {
                return Err(EditError::UnknownNode(node));
            }
            check_instance(
                &with,
                workflow.nodes,
                workflow.variables,
                subgraphs,
                registry,
            )?;
            workflow.nodes.insert(node, with);
        }
        EditCommand::InsertNode { id, node, position } => {
            check_instance(
                &node,
                workflow.nodes,
                workflow.variables,
                subgraphs,
                registry,
            )?;
            let id = match id {
                Some(id) if workflow.nodes.contains_key(&id) => {
                    return Err(EditError::DuplicateNode(id));
                }
                Some(id) => id,
                None => fresh_node_id(workflow.nodes, &node)?,
            };
            workflow.nodes.insert(id.clone(), node);
            effect.added = Some((None, id, position));
        }
        EditCommand::RemoveNodes { nodes } => {
            for id in &nodes {
                if !workflow.nodes.contains_key(id) {
                    return Err(EditError::UnknownNode(id.clone()));
                }
            }
            for id in &nodes {
                workflow.nodes.remove(id);
            }
            for instance in workflow.nodes.values_mut() {
                instance.inputs.retain(|_, binding| {
                    !matches!(binding, Binding::Connection { node, .. } if nodes.contains(node))
                });
                instance.after.retain(|node| !nodes.contains(node));
            }
            workflow
                .outputs
                .retain(|_, output| !nodes.contains(&output.source.node));
        }
        EditCommand::SetBinding {
            node,
            port,
            binding,
        } => {
            check_input_port(
                workflow.nodes,
                subgraphs,
                workflow.variables,
                registry,
                &node,
                &port,
            )?;
            match &binding {
                Some(Binding::Connection {
                    node: source,
                    port: source_port,
                }) => check_output_port(
                    workflow.nodes,
                    subgraphs,
                    workflow.variables,
                    registry,
                    source,
                    source_port,
                )?,
                Some(Binding::Input(input)) if !workflow.inputs.contains_key(input) => {
                    return Err(EditError::UnknownWorkflowInput(input.clone()));
                }
                Some(Binding::Variable(variable)) if !workflow.variables.contains_key(variable) => {
                    return Err(EditError::UnknownVariable(variable.clone()));
                }
                _ => {}
            }
            let inputs = &mut instance_mut(workflow.nodes, &node)?.inputs;
            match binding {
                Some(binding) => {
                    inputs.insert(port, binding);
                }
                None => {
                    inputs.remove(&port);
                }
            }
        }
        EditCommand::Connect {
            from_node,
            from_port,
            to_node,
            to_port,
        } => {
            return apply_to_graph(
                workflow,
                subgraphs,
                registry,
                EditCommand::SetBinding {
                    node: to_node,
                    port: to_port,
                    binding: Some(Binding::Connection {
                        node: from_node,
                        port: from_port,
                    }),
                },
            );
        }
        EditCommand::Disconnect { node, port } => {
            let inputs = &mut instance_mut(workflow.nodes, &node)?.inputs;
            if matches!(inputs.get(&port), Some(Binding::Connection { .. })) {
                inputs.remove(&port);
            }
        }
        EditCommand::SetBody {
            node,
            role,
            subgraph,
        } => {
            if let Some(subgraph) = &subgraph {
                if !subgraphs.contains_key(subgraph) {
                    return Err(EditError::UnknownSubgraph(subgraph.clone()));
                }
            }
            let instance = instance_mut(workflow.nodes, &node)?;
            if let (BodyRole::Case { case }, Some(choices)) = (&role, instance.kind.body_choices())
            {
                if let Some(ty) = &choices.case_type {
                    registry.value_from_literal(case, ty).map_err(|error| {
                        EditError::InvalidCase {
                            node: node.clone(),
                            reason: error.to_string(),
                        }
                    })?;
                }
            }
            instance
                .kind
                .set_body(&role, subgraph)
                .map_err(|error| EditError::InvalidBody {
                    node,
                    reason: error.to_string(),
                })?;
        }
        EditCommand::SetOrder { node, after } => {
            for other in &after {
                if !workflow.nodes.contains_key(other) {
                    return Err(EditError::UnknownNode(other.clone()));
                }
            }
            instance_mut(workflow.nodes, &node)?.after = after;
        }
        EditCommand::SetTypeArgument { node, param, ty } => {
            let instance = instance_mut(workflow.nodes, &node)?;
            let declared = instance
                .node_type()
                .and_then(|ty| registry.node(ty))
                .map(|registered| &registered.definition.type_params);
            if let Some(declared) = declared {
                if !declared.iter().any(|declared| declared.id == param) {
                    return Err(EditError::UnknownTypeParameter { node, param });
                }
            }
            let Some(type_args) = instance.type_args_mut() else {
                return Err(EditError::UnknownTypeParameter { node, param });
            };
            match ty {
                Some(ty) => {
                    type_args.insert(param, ty);
                }
                None => {
                    type_args.remove(&param);
                }
            }
        }
        EditCommand::SetWorkflowInput { id, input } => {
            workflow.inputs.insert(id, input);
        }
        EditCommand::RemoveWorkflowInput { id } => {
            if workflow.inputs.remove(&id).is_none() {
                return Err(EditError::UnknownWorkflowInput(id));
            }
            workflow.interface.replace(false, &id, None);
            for instance in workflow.nodes.values_mut() {
                instance
                    .inputs
                    .retain(|_, binding| !matches!(binding, Binding::Input(input) if *input == id));
            }
        }
        EditCommand::SetWorkflowOutput { id, output } => {
            check_output_port(
                workflow.nodes,
                subgraphs,
                workflow.variables,
                registry,
                &output.source.node,
                &output.source.port,
            )?;
            workflow.outputs.insert(id, output);
        }
        EditCommand::RemoveWorkflowOutput { id } => {
            if workflow.outputs.remove(&id).is_none() {
                return Err(EditError::UnknownWorkflowOutput(id));
            }
            workflow.interface.replace(true, &id, None);
        }
        EditCommand::ArrangeInterface { interface } => {
            let mut seen = BTreeSet::new();
            for id in interface.inputs.iter().flat_map(|s| &s.members) {
                if !workflow.inputs.contains_key(id) {
                    return Err(EditError::UnknownWorkflowInput(id.clone()));
                }
                if !seen.insert(id) {
                    return Err(EditError::ArrangedTwice(id.clone()));
                }
            }
            seen.clear();
            for id in interface.outputs.iter().flat_map(|s| &s.members) {
                if !workflow.outputs.contains_key(id) {
                    return Err(EditError::UnknownWorkflowOutput(id.clone()));
                }
                if !seen.insert(id) {
                    return Err(EditError::ArrangedTwice(id.clone()));
                }
            }
            *workflow.interface = interface.normalized(Graph {
                inputs: workflow.inputs,
                outputs: workflow.outputs,
                interface: &interface,
                variables: workflow.variables,
                nodes: workflow.nodes,
            });
        }
        EditCommand::SetVariable { id, variable } => {
            workflow.variables.insert(id, variable);
        }
        EditCommand::RemoveVariable { id } => {
            if workflow.variables.remove(&id).is_none() {
                return Err(EditError::UnknownVariable(id));
            }
            for instance in workflow.nodes.values_mut() {
                instance.inputs.retain(
                    |_, binding| !matches!(binding, Binding::Variable(variable) if *variable == id),
                );
            }
        }
        EditCommand::RenameVariable { id, to } => {
            crate::refactor::rename_variable(workflow, &id, &to)?;
            effect.renamed = Some((None, id, to));
        }
        EditCommand::RenameNode { node, to } => {
            crate::refactor::rename_node(workflow, &node, &to)?;
            effect.renamed_node = Some((None, node, to));
        }
        EditCommand::Within { .. }
        | EditCommand::ExtractSubgraph { .. }
        | EditCommand::AddOperation { .. }
        | EditCommand::SetSubgraph { .. }
        | EditCommand::DuplicateSubgraph { .. }
        | EditCommand::RemoveSubgraph { .. }
        | EditCommand::SetMetadata { .. }
        | EditCommand::RenameWorkflowInput { .. }
        | EditCommand::RenameWorkflowOutput { .. } => return Err(EditError::NotAGraphCommand),
    }
    Ok(effect)
}

/// A category as stored: trimmed parts joined by `/`, empty parts dropped.
fn normalise_category(category: &str) -> String {
    category
        .split('/')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

type Nodes = BTreeMap<NodeId, NodeInstance>;

/// What a node refers to must exist: its type, the subgraphs it runs and
/// the nodes it runs after.
fn check_instance(
    node: &NodeInstance,
    nodes: &Nodes,
    variables: &BTreeMap<VariableId, Variable>,
    subgraphs: &Subgraphs,
    registry: &Registry,
) -> Result<(), EditError> {
    if let Some(ty) = node.node_type() {
        if registry.node(ty).is_none() {
            return Err(EditError::UnknownNodeType(ty.clone()));
        }
    }
    for subgraph in node.kind.subgraphs() {
        if !subgraphs.contains_key(subgraph) {
            return Err(EditError::UnknownSubgraph(subgraph.clone()));
        }
    }
    if let NodeKind::Set { variable } = &node.kind {
        if !variables.contains_key(variable) {
            return Err(EditError::UnknownVariable(variable.clone()));
        }
    }
    for other in &node.after {
        if !nodes.contains_key(other) {
            return Err(EditError::UnknownNode(other.clone()));
        }
    }
    Ok(())
}

/// The structured operations of the engine, for the catalog.
pub(crate) fn operations() -> Vec<crate::session::CatalogOperation> {
    ov_engine::operations()
        .into_iter()
        .map(|operation| crate::session::CatalogOperation {
            scaffold: matches!(operation.id, "if" | "match" | "for_each" | "repeat" | "try"),
            operation,
        })
        .collect()
}

fn instance_mut<'a>(
    nodes: &'a mut Nodes,
    node: &NodeId,
) -> Result<&'a mut NodeInstance, EditError> {
    nodes
        .get_mut(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))
}

/// The ports of a node as far as they are known: from the registry for a
/// registered type, from the subgraphs it runs for a structured operation.
pub(crate) fn definition_of<'a>(
    instance: &NodeInstance,
    subgraphs: &Subgraphs,
    variables: &BTreeMap<VariableId, Variable>,
    registry: &'a Registry,
) -> Option<Cow<'a, NodeDefinition>> {
    match instance.node_type() {
        Some(ty) => registry
            .node(ty)
            .map(|registered| Cow::Borrowed(&registered.definition)),
        None => {
            operation_definition(subgraphs, variables, registry, &instance.kind).map(Cow::Owned)
        }
    }
}

/// The node must exist. If its ports are known, the port must be one of
/// its inputs; otherwise nothing more can be checked.
fn check_input_port(
    nodes: &Nodes,
    subgraphs: &Subgraphs,
    variables: &BTreeMap<VariableId, Variable>,
    registry: &Registry,
    node: &NodeId,
    port: &PortId,
) -> Result<(), EditError> {
    let instance = nodes
        .get(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))?;
    match definition_of(instance, subgraphs, variables, registry) {
        Some(definition) if definition.input(port.as_str()).is_none() => {
            Err(EditError::UnknownInputPort {
                node: node.clone(),
                port: port.clone(),
            })
        }
        _ => Ok(()),
    }
}

fn check_output_port(
    nodes: &Nodes,
    subgraphs: &Subgraphs,
    variables: &BTreeMap<VariableId, Variable>,
    registry: &Registry,
    node: &NodeId,
    port: &PortId,
) -> Result<(), EditError> {
    let instance = nodes
        .get(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))?;
    match definition_of(instance, subgraphs, variables, registry) {
        Some(definition) if definition.output(port.as_str()).is_none() => {
            Err(EditError::UnknownOutputPort {
                node: node.clone(),
                port: port.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// `std.image.threshold` → `threshold`, then `threshold_2`, `threshold_3`, …
/// A call is named after the subgraph it runs, a `set` after its variable
/// and every other structured operation after its kind.
fn fresh_node_id(nodes: &Nodes, node: &NodeInstance) -> Result<NodeId, EditError> {
    let written;
    let name = match &node.kind {
        NodeKind::Node { ty, .. } => ty.as_str(),
        NodeKind::Call { subgraph } => subgraph.as_str(),
        NodeKind::Set { variable } => {
            written = format!("set_{variable}");
            written.as_str()
        }
        other => other.name(),
    };
    fresh_id(nodes, name)
}

fn fresh_id(nodes: &Nodes, name: &str) -> Result<NodeId, EditError> {
    let base = name.rsplit('.').next().unwrap_or(name);
    let mut candidate = NodeId::new(base)?;
    let mut suffix = 2u32;
    while nodes.contains_key(&candidate) {
        candidate = NodeId::new(format!("{base}_{suffix}"))?;
        suffix += 1;
    }
    Ok(candidate)
}
