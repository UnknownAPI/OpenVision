//! Quantities, units, dimensions and type invariants seen through the
//! engine's public API (ADR 0021). The quantity types, a structure with an
//! invariant and the nodes are contributed by a test extension defined
//! here, against `ov-core` only: the engine knows none of them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    BaseDimension, Capability, Diagnostic, Dimension, Extension, ExtensionId, ExtensionManifest,
    FieldDefinition, FieldId, InputDefinition, InterfaceId, Literal, NodeDefinition, NodeErrorKind,
    NodeId, NodeTypeId, OutputDefinition, PortId, Registrar, Registry, RegistryError, SDK_VERSION,
    Type, TypeDefinition, TypeId, TypeParameter, TypeVarId, UnitDefinition, UnitId, Value, Version,
    core_types, stateless,
};
use ov_engine::{
    Binding, ExecutionReport, Executor, NodeInstance, NodeStatus, OutputSource, RunOptions,
    RunStatus, Validity, Variable, Workflow, WorkflowOutput, compile,
};

const LENGTH: TypeId = TypeId::from_static("test.length");
const ANGLE: TypeId = TypeId::from_static("test.angle");
/// Same dimension as `LENGTH`, different type.
const GAP: TypeId = TypeId::from_static("test.gap");
/// A structure with the invariant `low <= high`.
const SPAN: TypeId = TypeId::from_static("test.span");

fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

fn q() -> Type {
    Type::var(TypeVarId::from_static("q"))
}

fn unit(id: &'static str, factor: f64) -> UnitDefinition {
    UnitDefinition::new(UnitId::from_static(id), id, id, factor)
}

struct QuantityExtension;

impl Extension for QuantityExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.quantities"),
            name: "Quantity test nodes".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        let length = Dimension::base(BaseDimension::Length);
        for definition in [
            TypeDefinition::quantity(
                LENGTH,
                "Length",
                "",
                length.clone(),
                vec![unit("m", 1.0), unit("mm", 1e-3)],
            ),
            TypeDefinition::quantity(
                ANGLE,
                "Angle",
                "",
                Dimension::base(BaseDimension::Angle),
                vec![unit("rad", 1.0), unit("deg", std::f64::consts::PI / 180.0)],
            ),
            TypeDefinition::quantity(GAP, "Gap", "", length, vec![unit("m", 1.0)]),
        ] {
            r.register_type(definition.clone());
            r.register_quantity_nodes(&definition, "Test")?;
        }
        let span = TypeDefinition::structure(
            SPAN,
            "Span",
            "",
            vec![
                FieldDefinition::new(FieldId::from_static("low"), "Low", LENGTH),
                FieldDefinition::new(FieldId::from_static("high"), "High", LENGTH),
            ],
        );
        r.register_type(span.clone());
        r.register_invariant(SPAN, "Low is not above high.", |value| {
            let s = value.as_struct().ok_or("not a structure")?;
            let (low, high) = (s.field("low").unwrap(), s.field("high").unwrap());
            match low.try_cmp(high) {
                Some(std::cmp::Ordering::Greater) => Err(format!("{low} is above {high}")),
                _ => Ok(()),
            }
        });
        r.register_struct_nodes(&span, "Test")?;

        // Passes a length on: a port of a fixed quantity type.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.keep_length"), "Keep")
                .with_input(InputDefinition::new(port("value"), "Value", LENGTH))
                .with_output(OutputDefinition::new(port("value"), "Value", LENGTH)),
            stateless(|ctx| {
                let value = ctx.input_value("value")?.clone();
                ctx.set_output("value", value)
            }),
        );
        // Any quantity: the generic port of a quantity node.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.first"), "First")
                .with_type_param(
                    TypeParameter::new(TypeVarId::from_static("q"), "Quantity")
                        .with_constraint(Capability::Quantity),
                )
                .with_input(InputDefinition::new(port("a"), "A", q()))
                .with_input(InputDefinition::new(port("b"), "B", q()))
                .with_output(OutputDefinition::new(port("value"), "Value", q())),
            stateless(|ctx| {
                let value = ctx.input_value("a")?.clone();
                ctx.set_output("value", value)
            }),
        );
        // Plain values of any type, to evaluate expressions into.
        for (id, ty) in [
            ("test.float", Type::from(core_types::FLOAT)),
            ("test.bool", Type::from(core_types::BOOL)),
            ("test.length_value", Type::from(LENGTH)),
        ] {
            r.register_node(
                NodeDefinition::new(NodeTypeId::from_static(id), id)
                    .with_input(InputDefinition::new(port("value"), "Value", ty.clone()))
                    .with_output(OutputDefinition::new(port("value"), "Value", ty)),
                stateless(|ctx| {
                    let value = ctx.input_value("value")?.clone();
                    ctx.set_output("value", value)
                }),
            );
        }
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&QuantityExtension).unwrap();
    registry
}

fn literal(json: &str) -> Literal {
    serde_json::from_str(json).unwrap()
}

fn constant(json: &str) -> Binding {
    Binding::Const(literal(json))
}

fn node(ty: &'static str, inputs: Vec<(&'static str, Binding)>) -> NodeInstance {
    NodeInstance::node(NodeTypeId::from_static(ty), 1)
        .with_inputs(inputs.into_iter().map(|(p, b)| (port(p), b)).collect())
}

fn connect(node: &'static str, output: &'static str) -> Binding {
    Binding::Connection {
        node: NodeId::from_static(node),
        port: port(output),
    }
}

/// A workflow of `nodes` that publishes `result` from the `value` output of
/// the node `out`, with the constant variables `a` (10 mm), `b` (0.02 m) and
/// `turn` (90 deg).
fn workflow(nodes: Vec<(&'static str, NodeInstance)>, result: Type) -> Workflow {
    let mut workflow = Workflow::new("quantities");
    for (id, instance) in nodes {
        workflow.nodes.insert(NodeId::from_static(id), instance);
    }
    for (id, ty, value) in [
        ("a", LENGTH, r#"{"value": 10, "unit": "mm"}"#),
        ("b", LENGTH, r#"{"value": 0.02, "unit": "m"}"#),
        ("turn", ANGLE, r#"{"value": 90, "unit": "deg"}"#),
    ] {
        workflow.variables.insert(
            ov_core::VariableId::from_static(id),
            Variable::constant(ty, literal(value)),
        );
    }
    if workflow.nodes.contains_key("out") {
        workflow.outputs.insert(
            InterfaceId::from_static("result"),
            WorkflowOutput {
                ty: result,
                description: String::new(),
                unit: None,
                source: OutputSource {
                    node: NodeId::from_static("out"),
                    port: port("value"),
                },
            },
        );
    }
    workflow
}

fn diagnostics(workflow: &Workflow) -> Vec<Diagnostic> {
    compile(workflow, &registry()).diagnostics
}

fn codes(workflow: &Workflow) -> Vec<&'static str> {
    diagnostics(workflow).iter().map(|d| d.code).collect()
}

fn run(workflow: &Workflow) -> ExecutionReport {
    let result = compile(workflow, &registry());
    assert!(
        result.plan.is_some(),
        "unexpected diagnostics: {:?}",
        result.diagnostics
    );
    Executor::new(result.plan.unwrap())
        .unwrap()
        .run(&BTreeMap::new(), &RunOptions::default())
}

fn result(workflow: &Workflow) -> Value {
    let report = run(workflow);
    let published = &report.outputs[&InterfaceId::from_static("result")];
    assert_eq!(published.validity, Validity::Valid, "{:?}", report.nodes);
    published.value.clone().unwrap()
}

fn expression(text: &str, ty: Type) -> Workflow {
    let node_type = if ty.is(&LENGTH) {
        "test.length_value"
    } else if ty.is(&core_types::BOOL) {
        "test.bool"
    } else {
        "test.float"
    };
    workflow(
        vec![(
            "out",
            node(node_type, vec![("value", Binding::Expression(text.into()))]),
        )],
        ty,
    )
}

#[test]
fn a_quantity_constant_keeps_its_unit_through_a_run() {
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.keep_length",
                vec![("value", constant(r#"{"value": 2.5, "unit": "mm"}"#))],
            ),
        )],
        LENGTH.into(),
    );
    let value = result(&wf);
    assert_eq!(value.to_string(), "2.5 mm");
    let summary = serde_json::to_value(&value).unwrap();
    assert_eq!(
        summary,
        serde_json::json!({"kind": "quantity", "type": "test.length", "value": 2.5, "unit": "mm", "symbol": "mm"})
    );
    // The file keeps the constant as it was written.
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert!(text.contains(r#""unit": "mm""#), "{text}");
}

#[test]
fn a_bare_number_is_not_a_quantity() {
    let wf = workflow(
        vec![(
            "out",
            node("test.keep_length", vec![("value", constant("2.5"))]),
        )],
        LENGTH.into(),
    );
    let found = diagnostics(&wf);
    assert_eq!(found[0].code, "type-mismatch");
    assert!(
        found[0].message.contains("write the unit"),
        "{}",
        found[0].message
    );
}

#[test]
fn connecting_a_quantity_of_another_dimension_is_a_dimension_mismatch() {
    let wf = workflow(
        vec![
            (
                "angle",
                node(
                    "test.angle.from_number",
                    vec![("number", constant("1")), ("unit", constant(r#""deg""#))],
                ),
            ),
            (
                "out",
                node(
                    "test.keep_length",
                    vec![("value", connect("angle", "value"))],
                ),
            ),
        ],
        LENGTH.into(),
    );
    let found = diagnostics(&wf);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "dimension-mismatch");
    assert!(
        found[0].message.contains("dimension angle"),
        "{}",
        found[0].message
    );

    // Same dimension, different quantity type: an ordinary type mismatch.
    let wf = workflow(
        vec![
            (
                "gap",
                node(
                    "test.gap.from_number",
                    vec![("number", constant("1")), ("unit", constant(r#""m""#))],
                ),
            ),
            (
                "out",
                node("test.keep_length", vec![("value", connect("gap", "value"))]),
            ),
        ],
        LENGTH.into(),
    );
    assert_eq!(codes(&wf), ["type-mismatch"]);
}

#[test]
fn a_generic_quantity_node_rejects_mixed_dimensions() {
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.first",
                vec![
                    (
                        "a",
                        Binding::Variable(ov_core::VariableId::from_static("a")),
                    ),
                    (
                        "b",
                        Binding::Variable(ov_core::VariableId::from_static("turn")),
                    ),
                ],
            ),
        )],
        LENGTH.into(),
    );
    assert_eq!(codes(&wf), ["dimension-mismatch"]);

    // Two lengths in different units are fine.
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.first",
                vec![
                    (
                        "a",
                        Binding::Variable(ov_core::VariableId::from_static("a")),
                    ),
                    (
                        "b",
                        Binding::Variable(ov_core::VariableId::from_static("b")),
                    ),
                ],
            ),
        )],
        LENGTH.into(),
    );
    assert_eq!(result(&wf).to_string(), "10 mm");

    // A plain number does not satisfy the `quantity` constraint.
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.first",
                vec![("a", constant("1.0")), ("b", constant("2.0"))],
            ),
        )],
        core_types::FLOAT.into(),
    );
    assert_eq!(codes(&wf), ["constraint-not-satisfied"]);
}

#[test]
fn the_unit_of_a_generated_node_is_checked_when_the_workflow_is_compiled() {
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.length.from_number",
                vec![("number", constant("3")), ("unit", constant(r#""deg""#))],
            ),
        )],
        LENGTH.into(),
    );
    assert_eq!(codes(&wf), ["type-mismatch"]);

    let wf = workflow(
        vec![
            (
                "len",
                node(
                    "test.length.from_number",
                    vec![("number", constant("3")), ("unit", constant(r#""m""#))],
                ),
            ),
            (
                "mm",
                node(
                    "test.length.to_number",
                    vec![
                        ("value", connect("len", "value")),
                        ("unit", constant(r#""mm""#)),
                    ],
                ),
            ),
            (
                "out",
                node("test.float", vec![("value", connect("mm", "number"))]),
            ),
        ],
        core_types::FLOAT.into(),
    );
    let report = run(&wf);
    let published = report.outputs[&InterfaceId::from_static("result")]
        .value
        .clone()
        .unwrap();
    assert!(matches!(published, Value::Float(v) if (v - 3000.0).abs() < 1e-9));
}

#[test]
fn expressions_compute_with_quantities_and_keep_dimensions_apart() {
    let length = || Type::from(LENGTH);
    let float = || Type::from(core_types::FLOAT);
    let boolean = || Type::from(core_types::BOOL);

    // a = 10 mm, b = 0.02 m: results are in the unit of the left operand.
    assert_eq!(result(&expression("a + b", length())).to_string(), "30 mm");
    assert_eq!(result(&expression("b - a", length())).to_string(), "0.01 m");
    assert_eq!(result(&expression("a * 3", length())).to_string(), "30 mm");
    assert_eq!(result(&expression("2 * a", length())).to_string(), "20 mm");
    assert_eq!(result(&expression("a / 4", length())).to_string(), "2.5 mm");
    assert_eq!(result(&expression("-a", length())).to_string(), "-10 mm");
    let ratio = result(&expression("b / a", float()));
    assert!(
        matches!(ratio, Value::Float(r) if (r - 2.0).abs() < 1e-12),
        "{ratio}"
    );
    assert!(matches!(
        result(&expression("a < b", boolean())),
        Value::Bool(true)
    ));
    assert!(matches!(
        result(&expression("b >= a", boolean())),
        Value::Bool(true)
    ));

    let wrong = |text: &str, ty: Type| {
        let found = diagnostics(&expression(text, ty));
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        (found[0].code, found[0].message.clone())
    };
    assert_eq!(wrong("a + turn", length()).0, "dimension-mismatch");
    assert_eq!(wrong("a < turn", boolean()).0, "dimension-mismatch");
    assert_eq!(wrong("a == turn", boolean()).0, "dimension-mismatch");
    let (code, message) = wrong("a + 1", length());
    assert_eq!(code, "type-mismatch");
    assert!(message.contains("no unit"), "{message}");
    assert_eq!(wrong("a * b", length()).0, "type-mismatch");
    assert_eq!(wrong("3 / a", length()).0, "type-mismatch");
    // A length where a float is expected.
    assert_eq!(wrong("a", float()).0, "type-mismatch");

    // Constants are folded: dividing one by zero is found before the run.
    assert_eq!(wrong("a / 0", length()).0, "expression-evaluation");
}

#[test]
fn invariants_reject_constants_and_fail_constructors_as_input_errors() {
    let span = |low: &str, high: &str| {
        format!(
            r#"{{"low": {{"value": {low}, "unit": "mm"}}, "high": {{"value": {high}, "unit": "mm"}}}}"#
        )
    };
    let mut wf = workflow(vec![], LENGTH.into());
    wf.variables.insert(
        ov_core::VariableId::from_static("ok"),
        Variable::constant(SPAN, literal(&span("1", "2"))),
    );
    assert!(diagnostics(&wf).is_empty());
    wf.variables.insert(
        ov_core::VariableId::from_static("bad"),
        Variable::constant(SPAN, literal(&span("3", "2"))),
    );
    let found = diagnostics(&wf);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].message.contains("Low is not above high"),
        "{}",
        found[0].message
    );

    // Built by the generated constructor from values that violate it: the
    // node fails with an input error, which a workflow may handle.
    let wf = workflow(
        vec![(
            "out",
            node(
                "test.span.make",
                vec![
                    (
                        "low",
                        Binding::Variable(ov_core::VariableId::from_static("b")),
                    ),
                    (
                        "high",
                        Binding::Variable(ov_core::VariableId::from_static("a")),
                    ),
                ],
            ),
        )],
        SPAN.into(),
    );
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.nodes[0].status, NodeStatus::Failed);
    let error = report.nodes[0].error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("result")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn quantities_and_invariant_types_work_inside_lists() {
    let mut wf = workflow(vec![], LENGTH.into());
    wf.variables.insert(
        ov_core::VariableId::from_static("lengths"),
        Variable::constant(
            Type::list(LENGTH.into()),
            literal(r#"[{"value": 1, "unit": "mm"}, {"value": 2, "unit": "m"}]"#),
        ),
    );
    assert!(diagnostics(&wf).is_empty());
    wf.variables.insert(
        ov_core::VariableId::from_static("spans"),
        Variable::constant(
            Type::list(SPAN.into()),
            literal(
                r#"[{"low": {"value": 1, "unit": "mm"}, "high": {"value": 2, "unit": "mm"}},
                    {"low": {"value": 3, "unit": "m"}, "high": {"value": 2, "unit": "mm"}}]"#,
            ),
        ),
    );
    let found = diagnostics(&wf);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("[1]"), "{}", found[0].message);
}
