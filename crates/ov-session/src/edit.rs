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

use ov_core::{
    IdError, InterfaceId, NodeId, NodeTypeId, PortId, Registry, Type, TypeVarId, VariableId,
};
use ov_engine::{Binding, NodeInstance, Variable, Workflow, WorkflowInput, WorkflowOutput};
use serde::{Deserialize, Serialize};

/// A canvas position supplied by a frontend.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// One semantic change to the workflow.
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
    /// Removes nodes together with every connection from them and every
    /// published output sourced from them.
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
    /// Changes the workflow's name and description.
    SetMetadata {
        name: String,
        description: String,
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
    #[error("the workflow declares no variable `{0}`")]
    UnknownVariable(VariableId),
    #[error(transparent)]
    InvalidId(#[from] IdError),
}

/// What applying a command did beyond changing the workflow.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct EditEffect {
    /// A node that was created, with the position requested for it.
    pub added: Option<(NodeId, Option<Position>)>,
}

/// Applies `command` to `workflow`. On error the workflow is unchanged.
pub(crate) fn apply(
    workflow: &mut Workflow,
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
            let id = match id {
                Some(id) if workflow.nodes.contains_key(&id) => {
                    return Err(EditError::DuplicateNode(id));
                }
                Some(id) => id,
                None => fresh_node_id(workflow, &node_type)?,
            };
            workflow.nodes.insert(
                id.clone(),
                NodeInstance {
                    ty: node_type,
                    type_version: registered.definition.version,
                    type_args: Default::default(),
                    inputs: Default::default(),
                },
            );
            effect.added = Some((id, position));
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
            check_input_port(workflow, registry, &node, &port)?;
            match &binding {
                Some(Binding::Connection {
                    node: source,
                    port: source_port,
                }) => check_output_port(workflow, registry, source, source_port)?,
                Some(Binding::Input(input)) if !workflow.inputs.contains_key(input) => {
                    return Err(EditError::UnknownWorkflowInput(input.clone()));
                }
                Some(Binding::Variable(variable)) if !workflow.variables.contains_key(variable) => {
                    return Err(EditError::UnknownVariable(variable.clone()));
                }
                _ => {}
            }
            let inputs = &mut instance_mut(workflow, &node)?.inputs;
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
            return apply(
                workflow,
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
            let inputs = &mut instance_mut(workflow, &node)?.inputs;
            if matches!(inputs.get(&port), Some(Binding::Connection { .. })) {
                inputs.remove(&port);
            }
        }
        EditCommand::SetTypeArgument { node, param, ty } => {
            let instance = instance_mut(workflow, &node)?;
            if let Some(registered) = registry.node(&instance.ty) {
                let declared = &registered.definition.type_params;
                if !declared.iter().any(|declared| declared.id == param) {
                    return Err(EditError::UnknownTypeParameter { node, param });
                }
            }
            match ty {
                Some(ty) => {
                    instance.type_args.insert(param, ty);
                }
                None => {
                    instance.type_args.remove(&param);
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
            for instance in workflow.nodes.values_mut() {
                instance
                    .inputs
                    .retain(|_, binding| !matches!(binding, Binding::Input(input) if *input == id));
            }
        }
        EditCommand::SetWorkflowOutput { id, output } => {
            check_output_port(workflow, registry, &output.source.node, &output.source.port)?;
            workflow.outputs.insert(id, output);
        }
        EditCommand::RemoveWorkflowOutput { id } => {
            if workflow.outputs.remove(&id).is_none() {
                return Err(EditError::UnknownWorkflowOutput(id));
            }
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
        EditCommand::SetMetadata { name, description } => {
            workflow.name = name;
            workflow.description = description;
        }
    }
    Ok(effect)
}

fn instance_mut<'a>(
    workflow: &'a mut Workflow,
    node: &NodeId,
) -> Result<&'a mut NodeInstance, EditError> {
    workflow
        .nodes
        .get_mut(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))
}

/// The node must exist. If its type is registered, the port must be one of
/// its inputs; for an unregistered type nothing more can be checked.
fn check_input_port(
    workflow: &Workflow,
    registry: &Registry,
    node: &NodeId,
    port: &PortId,
) -> Result<(), EditError> {
    let instance = workflow
        .nodes
        .get(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))?;
    match registry.node(&instance.ty) {
        Some(registered) if registered.definition.input(port.as_str()).is_none() => {
            Err(EditError::UnknownInputPort {
                node: node.clone(),
                port: port.clone(),
            })
        }
        _ => Ok(()),
    }
}

fn check_output_port(
    workflow: &Workflow,
    registry: &Registry,
    node: &NodeId,
    port: &PortId,
) -> Result<(), EditError> {
    let instance = workflow
        .nodes
        .get(node)
        .ok_or_else(|| EditError::UnknownNode(node.clone()))?;
    match registry.node(&instance.ty) {
        Some(registered) if registered.definition.output(port.as_str()).is_none() => {
            Err(EditError::UnknownOutputPort {
                node: node.clone(),
                port: port.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// `std.image.threshold` → `threshold`, then `threshold_2`, `threshold_3`, …
fn fresh_node_id(workflow: &Workflow, node_type: &NodeTypeId) -> Result<NodeId, EditError> {
    let base = node_type
        .as_str()
        .rsplit('.')
        .next()
        .unwrap_or(node_type.as_str());
    let mut candidate = NodeId::new(base)?;
    let mut suffix = 2u32;
    while workflow.nodes.contains_key(&candidate) {
        candidate = NodeId::new(format!("{base}_{suffix}"))?;
        suffix += 1;
    }
    Ok(candidate)
}
