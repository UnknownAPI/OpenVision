//! Validation and lowering of a [`Workflow`] into an executable [`Plan`].
//!
//! `compile` never stops at the first problem: it reports every diagnostic it
//! can find so an editor can show them all at once. A plan is produced only
//! when there are no errors.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ov_core::{
    Compatibility, Conversion, Diagnostic, InterfaceId, NodeFactory, NodeId, NodeTypeId, PortId,
    RegisteredNode, Registry, TypeId, Value,
};

use crate::workflow::{Binding, Workflow};

/// A validated workflow lowered to a linear, dependency-ordered list of
/// steps. Values travel through numbered slots instead of named connections.
///
/// The plan owns everything execution needs (node factories, conversions,
/// constants), so an executor does not need the registry or the workflow.
pub struct Plan {
    pub(crate) steps: Vec<Step>,
    pub(crate) slot_count: usize,
    pub(crate) inputs: Vec<PlanInput>,
    pub(crate) outputs: Vec<PlanOutput>,
}

impl Plan {
    /// Node instances in execution order.
    pub fn order(&self) -> impl Iterator<Item = &NodeId> {
        self.steps.iter().map(|step| &step.node)
    }
}

pub(crate) struct Step {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    pub factory: Arc<dyn NodeFactory>,
    pub inputs: Vec<StepInput>,
    pub outputs: Vec<StepOutput>,
    /// Indices of the steps this step reads from.
    pub deps: Vec<usize>,
}

pub(crate) struct StepInput {
    pub port: PortId,
    pub source: Source,
    pub conversion: Option<Conversion>,
}

pub(crate) enum Source {
    /// A constant, already converted to the port's type.
    Const(Value),
    Slot(usize),
    WorkflowInput(usize),
}

pub(crate) struct StepOutput {
    pub port: PortId,
    pub ty: TypeId,
    pub slot: usize,
}

pub(crate) struct PlanInput {
    pub id: InterfaceId,
    pub ty: TypeId,
    pub default: Option<Value>,
}

pub(crate) struct PlanOutput {
    pub id: InterfaceId,
    pub unit: Option<String>,
    pub slot: usize,
    /// Index of the step that produces the value.
    pub step: usize,
    pub conversion: Option<Conversion>,
}

/// Outcome of [`compile`].
pub struct CompileResult {
    /// Present only if `diagnostics` contains no errors.
    pub plan: Option<Plan>,
    pub diagnostics: Vec<Diagnostic>,
}

impl CompileResult {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

enum Resolved {
    Const(Value),
    Node(NodeId, PortId),
    Input(usize),
}

struct ResolvedInput {
    port: PortId,
    source: Resolved,
    conversion: Option<Conversion>,
}

fn convertible(
    registry: &Registry,
    from: &TypeId,
    to: &TypeId,
) -> Result<Option<Conversion>, String> {
    match registry.compatibility(from, to) {
        Compatibility::Identical => Ok(None),
        Compatibility::Implicit(conversion) => Ok(Some(conversion)),
        Compatibility::Incompatible => Err(format!("expected `{to}` but the source is `{from}`")),
    }
}

/// Validates `workflow` against `registry` and builds an execution plan.
pub fn compile(workflow: &Workflow, registry: &Registry) -> CompileResult {
    let mut diags: Vec<Diagnostic> = Vec::new();

    // Workflow inputs.
    let mut plan_inputs = Vec::new();
    let mut input_index: BTreeMap<&InterfaceId, usize> = BTreeMap::new();
    for (id, decl) in &workflow.inputs {
        let mut default = None;
        if registry.type_def(&decl.ty).is_none() {
            diags.push(
                Diagnostic::error(
                    "unknown-type",
                    format!("type `{}` is not registered", decl.ty),
                )
                .at_interface(id),
            );
        } else if let Some(literal) = &decl.default {
            match registry.coerce(Value::from(literal.clone()), &decl.ty) {
                Ok(value) => default = Some(value),
                Err(e) => diags.push(
                    Diagnostic::error("type-mismatch", format!("default value: {e}"))
                        .at_interface(id),
                ),
            }
        }
        input_index.insert(id, plan_inputs.len());
        plan_inputs.push(PlanInput {
            id: id.clone(),
            ty: decl.ty.clone(),
            default,
        });
    }

    // Node definitions.
    let mut defs: BTreeMap<&NodeId, &RegisteredNode> = BTreeMap::new();
    for (id, instance) in &workflow.nodes {
        match registry.node(&instance.ty) {
            Some(registered) => {
                let current = registered.definition.version;
                if instance.type_version != current {
                    diags.push(
                        Diagnostic::warning(
                            "node-version-mismatch",
                            format!(
                                "authored against version {} of `{}`, but version {current} is registered",
                                instance.type_version, instance.ty
                            ),
                        )
                        .at_node(id),
                    );
                }
                defs.insert(id, registered);
            }
            None => diags.push(
                Diagnostic::error(
                    "unknown-node-type",
                    format!("node type `{}` is not registered", instance.ty),
                )
                .at_node(id),
            ),
        }
    }

    // Input bindings and dependency edges.
    let mut deps: BTreeMap<&NodeId, BTreeSet<&NodeId>> = BTreeMap::new();
    let mut resolved: BTreeMap<&NodeId, Vec<ResolvedInput>> = BTreeMap::new();
    for (id, instance) in &workflow.nodes {
        let node_deps = deps.entry(id).or_default();
        for binding in instance.inputs.values() {
            if let Binding::Connection { node, .. } = binding {
                if let Some((key, _)) = workflow.nodes.get_key_value(node) {
                    node_deps.insert(key);
                }
            }
        }
        let Some(registered) = defs.get(id) else {
            continue;
        };
        let definition = &registered.definition;
        for port in instance.inputs.keys() {
            if definition.input(port.as_str()).is_none() {
                diags.push(
                    Diagnostic::error(
                        "unknown-input-port",
                        format!("node type `{}` has no input port `{port}`", instance.ty),
                    )
                    .at_node(id)
                    .at_port(port),
                );
            }
        }

        let mut node_inputs = Vec::new();
        for input in &definition.inputs {
            let located = |d: Diagnostic| d.at_node(id).at_port(&input.id);
            let outcome: Result<(Resolved, Option<Conversion>), Option<Diagnostic>> =
                match instance.inputs.get(&input.id) {
                    None => match &input.default {
                        Some(literal) => registry
                            .coerce(Value::from(literal.clone()), &input.ty)
                            .map(|value| (Resolved::Const(value), None))
                            .map_err(|e| {
                                Some(Diagnostic::error(
                                    "type-mismatch",
                                    format!("default value: {e}"),
                                ))
                            }),
                        None => Err(Some(Diagnostic::error(
                            "missing-input",
                            format!(
                                "input `{}` has no default and must be bound",
                                input.display_name
                            ),
                        ))),
                    },
                    Some(Binding::Const(literal)) => registry
                        .coerce(Value::from(literal.clone()), &input.ty)
                        .map(|value| (Resolved::Const(value), None))
                        .map_err(|e| {
                            Some(Diagnostic::error("type-mismatch", format!("constant: {e}")))
                        }),
                    Some(Binding::Connection { node, port }) => {
                        if !workflow.nodes.contains_key(node) {
                            Err(Some(Diagnostic::error(
                                "unknown-source-node",
                                format!("connected to node `{node}`, which does not exist"),
                            )))
                        } else if let Some(source) = defs.get(node) {
                            match source.definition.output(port.as_str()) {
                                Some(output) => convertible(registry, &output.ty, &input.ty)
                                    .map(|conversion| {
                                        (Resolved::Node(node.clone(), port.clone()), conversion)
                                    })
                                    .map_err(|e| Some(Diagnostic::error("type-mismatch", e))),
                                None => Err(Some(Diagnostic::error(
                                    "unknown-output-port",
                                    format!("node `{node}` has no output port `{port}`"),
                                ))),
                            }
                        } else {
                            // The source node's type is unknown; already reported.
                            Err(None)
                        }
                    }
                    Some(Binding::Input(interface)) => match input_index.get(interface) {
                        Some(&index) => convertible(registry, &plan_inputs[index].ty, &input.ty)
                            .map(|conversion| (Resolved::Input(index), conversion))
                            .map_err(|e| Some(Diagnostic::error("type-mismatch", e))),
                        None => Err(Some(Diagnostic::error(
                            "unknown-workflow-input",
                            format!("workflow input `{interface}` is not declared"),
                        ))),
                    },
                };
            match outcome {
                Ok((source, conversion)) => node_inputs.push(ResolvedInput {
                    port: input.id.clone(),
                    source,
                    conversion,
                }),
                Err(Some(diagnostic)) => diags.push(located(diagnostic)),
                Err(None) => {}
            }
        }
        resolved.insert(id, node_inputs);
    }

    // Deterministic topological order (Kahn's algorithm, ties broken by id).
    let order = topological_order(&deps);
    if order.len() < workflow.nodes.len() {
        let cyclic = cycle_members(&deps, &order);
        let names: Vec<String> = cyclic.iter().map(|id| format!("`{id}`")).collect();
        let mut diagnostic = Diagnostic::error(
            "cycle",
            format!(
                "dependency cycle involving nodes {}; dataflow graphs must be acyclic",
                names.join(", ")
            ),
        );
        if let Some(first) = cyclic.first() {
            diagnostic = diagnostic.at_node(first);
        }
        diags.push(diagnostic);
    }

    // Published outputs.
    let mut output_bindings: Vec<(&InterfaceId, Option<Conversion>)> = Vec::new();
    for (id, decl) in &workflow.outputs {
        let located = |d: Diagnostic| d.at_interface(id);
        if registry.type_def(&decl.ty).is_none() {
            diags.push(located(Diagnostic::error(
                "unknown-type",
                format!("type `{}` is not registered", decl.ty),
            )));
            continue;
        }
        let source = &decl.source;
        if !workflow.nodes.contains_key(&source.node) {
            diags.push(located(Diagnostic::error(
                "unknown-source-node",
                format!(
                    "published from node `{}`, which does not exist",
                    source.node
                ),
            )));
            continue;
        }
        let Some(registered) = defs.get(&source.node) else {
            continue;
        };
        match registered.definition.output(source.port.as_str()) {
            Some(output) => match convertible(registry, &output.ty, &decl.ty) {
                Ok(conversion) => output_bindings.push((id, conversion)),
                Err(e) => diags.push(located(Diagnostic::error("type-mismatch", e))),
            },
            None => diags.push(located(Diagnostic::error(
                "unknown-output-port",
                format!(
                    "node `{}` has no output port `{}`",
                    source.node, source.port
                ),
            ))),
        }
    }

    if diags.iter().any(Diagnostic::is_error) {
        return CompileResult {
            plan: None,
            diagnostics: diags,
        };
    }

    // Lowering. Every lookup below is guaranteed by the checks above; a miss
    // is reported as an internal diagnostic rather than a panic.
    let mut internal = |what: &str| {
        diags.push(Diagnostic::error(
            "internal",
            format!("compiler invariant violated: {what}"),
        ));
    };
    let step_index: BTreeMap<&NodeId, usize> =
        order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut slots: BTreeMap<(&NodeId, &PortId), usize> = BTreeMap::new();
    let mut slot_count = 0usize;
    let mut steps = Vec::with_capacity(order.len());
    for id in &order {
        let (Some(registered), Some(node_inputs)) = (defs.get(id), resolved.remove(id)) else {
            internal("node without definition in plan order");
            continue;
        };
        let mut step_deps = BTreeSet::new();
        let mut inputs = Vec::with_capacity(node_inputs.len());
        for input in node_inputs {
            let source = match input.source {
                Resolved::Const(value) => Source::Const(value),
                Resolved::Input(index) => Source::WorkflowInput(index),
                Resolved::Node(node, port) => {
                    match (slots.get(&(&node, &port)), step_index.get(&node)) {
                        (Some(&slot), Some(&step)) => {
                            step_deps.insert(step);
                            Source::Slot(slot)
                        }
                        _ => {
                            internal("connection to a node that is not scheduled earlier");
                            continue;
                        }
                    }
                }
            };
            inputs.push(StepInput {
                port: input.port,
                source,
                conversion: input.conversion,
            });
        }
        let mut outputs = Vec::with_capacity(registered.definition.outputs.len());
        for output in &registered.definition.outputs {
            slots.insert((id, &output.id), slot_count);
            outputs.push(StepOutput {
                port: output.id.clone(),
                ty: output.ty.clone(),
                slot: slot_count,
            });
            slot_count += 1;
        }
        steps.push(Step {
            node: (*id).clone(),
            node_type: registered.definition.id.clone(),
            factory: Arc::clone(&registered.factory),
            inputs,
            outputs,
            deps: step_deps.into_iter().collect(),
        });
    }

    let mut outputs = Vec::with_capacity(output_bindings.len());
    for (id, conversion) in output_bindings {
        let Some(decl) = workflow.outputs.get(id) else {
            continue;
        };
        match (
            slots.get(&(&decl.source.node, &decl.source.port)),
            step_index.get(&decl.source.node),
        ) {
            (Some(&slot), Some(&step)) => outputs.push(PlanOutput {
                id: id.clone(),
                unit: decl.unit.clone(),
                slot,
                step,
                conversion,
            }),
            _ => internal("published output without a producing step"),
        }
    }

    if diags.iter().any(Diagnostic::is_error) {
        return CompileResult {
            plan: None,
            diagnostics: diags,
        };
    }
    CompileResult {
        plan: Some(Plan {
            steps,
            slot_count,
            inputs: plan_inputs,
            outputs,
        }),
        diagnostics: diags,
    }
}

fn topological_order<'a>(deps: &BTreeMap<&'a NodeId, BTreeSet<&'a NodeId>>) -> Vec<&'a NodeId> {
    let mut remaining: BTreeMap<&NodeId, usize> =
        deps.iter().map(|(id, d)| (*id, d.len())).collect();
    let mut dependents: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
    for (id, node_deps) in deps {
        for dep in node_deps {
            dependents.entry(*dep).or_default().push(*id);
        }
    }
    let mut ready: BTreeSet<&NodeId> = remaining
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::with_capacity(deps.len());
    while let Some(id) = ready.pop_first() {
        order.push(id);
        for dependent in dependents.get(id).into_iter().flatten() {
            if let Some(count) = remaining.get_mut(dependent) {
                *count -= 1;
                if *count == 0 {
                    ready.insert(*dependent);
                }
            }
        }
    }
    order
}

/// Nodes that lie on a cycle or between two cycles: the unordered nodes minus
/// those that merely sit downstream of a cycle.
fn cycle_members<'a>(
    deps: &BTreeMap<&'a NodeId, BTreeSet<&'a NodeId>>,
    ordered: &[&'a NodeId],
) -> Vec<&'a NodeId> {
    let ordered: BTreeSet<&NodeId> = ordered.iter().copied().collect();
    let mut left: BTreeSet<&NodeId> = deps
        .keys()
        .copied()
        .filter(|id| !ordered.contains(id))
        .collect();
    loop {
        let removable: Vec<&NodeId> = left
            .iter()
            .copied()
            .filter(|candidate| {
                !left.iter().any(|other| {
                    deps.get(other)
                        .is_some_and(|other_deps| other_deps.contains(candidate))
                })
            })
            .collect();
        if removable.is_empty() {
            break;
        }
        for id in removable {
            left.remove(id);
        }
    }
    left.into_iter().collect()
}
