//! The type system seen through the engine's public API: enums, composite
//! values and generic nodes contributed by a test extension defined here,
//! outside the engine, against `ov-core` only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    Capability, Diagnostic, EnumVariant, Extension, ExtensionId, ExtensionManifest,
    FieldDefinition, FieldId, Image, InputDefinition, InterfaceId, Literal, NodeDefinition,
    NodeError, NodeId, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Registry,
    RegistryError, SDK_VERSION, Type, TypeDefinition, TypeId, TypeParameter, TypeVarId, Value,
    VariantId, Version, core_types, stateless,
};
use ov_engine::{
    Binding, Executor, NodeInstance, NodeStatus, OutputSource, RunOptions, RunStatus, Validity,
    Workflow, WorkflowInput, WorkflowOutput, compile,
};

const GRADE: TypeId = TypeId::from_static("test.grade");
const SAMPLE: TypeId = TypeId::from_static("test.sample");

fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

fn t() -> Type {
    Type::var(TypeVarId::from_static("t"))
}

fn generic(id: &'static str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), id)
        .with_type_param(TypeParameter::new(TypeVarId::from_static("t"), "Value"))
}

struct TypesExtension;

impl Extension for TypesExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.types"),
            name: "Type system test nodes".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        r.register_type(TypeDefinition::enumeration(
            GRADE,
            "Grade",
            "",
            vec![
                EnumVariant::new(VariantId::from_static("good"), "Good"),
                EnumVariant::new(VariantId::from_static("marginal"), "Marginal"),
                EnumVariant::new(VariantId::from_static("bad"), "Bad"),
            ],
        ));
        r.register_type(TypeDefinition::structure(
            SAMPLE,
            "Sample",
            "",
            vec![
                FieldDefinition::new(FieldId::from_static("image"), "Image", core_types::IMAGE),
                FieldDefinition::new(FieldId::from_static("grade"), "Grade", GRADE),
            ],
        ));

        // Enum in, enum out.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.worse"), "Worse")
                .with_input(
                    InputDefinition::new(port("grade"), "Grade", GRADE)
                        .with_default(Literal::String("good".into())),
                )
                .with_output(OutputDefinition::new(port("grade"), "Grade", GRADE)),
            stateless(|ctx| {
                let next = match ctx.input_variant("grade")? {
                    "good" => "marginal",
                    _ => "bad",
                };
                ctx.set_output(
                    "grade",
                    Value::enumeration(GRADE, VariantId::from_static(next)),
                )
            }),
        );
        // Violates its contract with a variant the enum does not have.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.bogus_grade"), "Bogus")
                .with_output(OutputDefinition::new(port("grade"), "Grade", GRADE)),
            stateless(|ctx| {
                ctx.set_output(
                    "grade",
                    Value::enumeration(GRADE, VariantId::from_static("excellent")),
                )
            }),
        );
        // Violates its contract with a structure that lacks a field.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.bogus_sample"), "Bogus")
                .with_output(OutputDefinition::new(port("sample"), "Sample", SAMPLE)),
            stateless(|ctx| {
                ctx.set_output(
                    "sample",
                    Value::structure(
                        SAMPLE,
                        vec![(
                            FieldId::from_static("grade"),
                            Value::enumeration(GRADE, VariantId::from_static("good")),
                        )],
                    ),
                )
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.make_image"), "Image").with_output(
                OutputDefinition::new(port("image"), "Image", core_types::IMAGE),
            ),
            stateless(|ctx| {
                let image = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2])
                    .map_err(|e| NodeError::internal(e.to_string()))?;
                ctx.set_output("image", image)
            }),
        );

        // Generic nodes.
        r.register_node(
            generic("test.identity")
                .with_input(InputDefinition::new(port("value"), "Value", t()))
                .with_output(OutputDefinition::new(port("value"), "Value", t())),
            stateless(|ctx| {
                let value = ctx.input_value("value")?.clone();
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            generic("test.pick")
                .with_input(InputDefinition::new(port("a"), "A", t()))
                .with_input(InputDefinition::new(port("b"), "B", t()))
                .with_output(OutputDefinition::new(port("value"), "Value", t())),
            stateless(|ctx| {
                let value = ctx.input_value("b")?.clone();
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            generic("test.pair")
                .with_input(InputDefinition::new(port("a"), "A", t()))
                .with_input(InputDefinition::new(port("b"), "B", t()))
                .with_output(OutputDefinition::new(port("list"), "List", Type::list(t()))),
            stateless(|ctx| {
                let a = ctx.input_value("a")?.clone();
                let b = ctx.input_value("b")?.clone();
                let element = ctx
                    .output_type("list")?
                    .args()
                    .first()
                    .cloned()
                    .ok_or_else(|| NodeError::internal("not a list type"))?;
                let list = Value::list(element, vec![a, b])
                    .map_err(|e| NodeError::internal(e.to_string()))?;
                ctx.set_output("list", list)
            }),
        );
        r.register_node(
            generic("test.first")
                .with_input(InputDefinition::new(port("list"), "List", Type::list(t())))
                .with_output(OutputDefinition::new(
                    port("value"),
                    "Value",
                    Type::optional(t()),
                )),
            stateless(|ctx| {
                let list = ctx
                    .input_value("list")?
                    .as_list()
                    .ok_or_else(|| NodeError::internal("not a list"))?;
                let value = match list.items().first() {
                    Some(first) => Value::some(first.clone()),
                    None => Value::none(list.element_type().clone()),
                };
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            generic("test.empty").with_output(OutputDefinition::new(
                port("list"),
                "List",
                Type::list(t()),
            )),
            stateless(|ctx| {
                let element = ctx
                    .output_type("list")?
                    .args()
                    .first()
                    .cloned()
                    .ok_or_else(|| NodeError::internal("not a list type"))?;
                let list = Value::list(element, Vec::new())
                    .map_err(|e| NodeError::internal(e.to_string()))?;
                ctx.set_output("list", list)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.equal"), "Equal")
                .with_type_param(
                    TypeParameter::new(TypeVarId::from_static("t"), "Value")
                        .with_constraint(Capability::Equatable),
                )
                .with_input(InputDefinition::new(port("a"), "A", t()))
                .with_input(InputDefinition::new(port("b"), "B", t()))
                .with_output(OutputDefinition::new(
                    port("equal"),
                    "Equal",
                    core_types::BOOL,
                )),
            stateless(|ctx| {
                let equal = ctx
                    .input_value("a")?
                    .try_eq(ctx.input_value("b")?)
                    .ok_or_else(|| NodeError::internal("values are not comparable"))?;
                ctx.set_output("equal", equal)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.len"), "Length")
                .with_type_param(TypeParameter::new(TypeVarId::from_static("t"), "Element"))
                .with_input(InputDefinition::new(port("list"), "List", Type::list(t())))
                .with_output(OutputDefinition::new(
                    port("len"),
                    "Length",
                    core_types::INT,
                )),
            stateless(|ctx| {
                let len = ctx
                    .input_value("list")?
                    .as_list()
                    .map(|list| list.len() as i64)
                    .ok_or_else(|| NodeError::internal("not a list"))?;
                ctx.set_output("len", len)
            }),
        );
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&TypesExtension).unwrap();
    registry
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

fn input(id: &'static str) -> Binding {
    Binding::Input(InterfaceId::from_static(id))
}

fn literal(json: &str) -> Literal {
    serde_json::from_str(json).unwrap()
}

fn workflow(nodes: Vec<(&'static str, NodeInstance)>) -> Workflow {
    let mut workflow = Workflow::new("test");
    for (id, instance) in nodes {
        workflow.nodes.insert(NodeId::from_static(id), instance);
    }
    workflow
}

fn declare(workflow: &mut Workflow, id: &'static str, ty: Type, default: Option<&str>) {
    workflow.inputs.insert(
        InterfaceId::from_static(id),
        WorkflowInput {
            ty,
            description: String::new(),
            default: default.map(literal),
        },
    );
}

fn publish(
    workflow: &mut Workflow,
    id: &'static str,
    ty: Type,
    node: &'static str,
    out: &'static str,
) {
    workflow.outputs.insert(
        InterfaceId::from_static(id),
        WorkflowOutput {
            ty,
            description: String::new(),
            unit: None,
            source: OutputSource {
                node: NodeId::from_static(node),
                port: port(out),
            },
        },
    );
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
    diagnostics.iter().map(|d| d.code).collect()
}

fn run(workflow: &Workflow) -> ov_engine::ExecutionReport {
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

fn output(report: &ov_engine::ExecutionReport, id: &str) -> Value {
    let published = &report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "{id}");
    published.value.clone().unwrap()
}

fn float() -> Type {
    core_types::FLOAT.into()
}

fn int() -> Type {
    core_types::INT.into()
}

// ------------------------------------------------------------------ enums

#[test]
fn enum_constants_defaults_and_inputs_flow_as_typed_values() {
    let mut wf = workflow(vec![
        ("from_default", node("test.worse", vec![])),
        (
            "from_constant",
            node(
                "test.worse",
                vec![("grade", Binding::Const(Literal::String("marginal".into())))],
            ),
        ),
        (
            "from_input",
            node("test.worse", vec![("grade", input("grade"))]),
        ),
    ]);
    declare(&mut wf, "grade", GRADE.into(), Some("\"bad\""));
    publish(&mut wf, "a", GRADE.into(), "from_default", "grade");
    publish(&mut wf, "b", GRADE.into(), "from_constant", "grade");
    publish(&mut wf, "c", GRADE.into(), "from_input", "grade");
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Completed);
    let variant = |id| output(&report, id).as_enum().unwrap().variant().to_string();
    assert_eq!(variant("a"), "marginal");
    assert_eq!(variant("b"), "bad");
    assert_eq!(variant("c"), "bad");
    // The published value serializes as a tagged enum, not as a bare string.
    let json = serde_json::to_string(&report.outputs[&InterfaceId::from_static("a")]).unwrap();
    assert!(
        json.contains(r#""value":{"kind":"enum","type":"test.grade","variant":"marginal"}"#),
        "{json}"
    );
}

#[test]
fn an_unknown_variant_is_a_compile_error_wherever_it_is_written() {
    let mut wf = workflow(vec![(
        "n",
        node(
            "test.worse",
            vec![("grade", Binding::Const(Literal::String("superb".into())))],
        ),
    )]);
    declare(&mut wf, "grade", GRADE.into(), Some("\"superb\""));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(
        codes(&result.diagnostics),
        ["type-mismatch", "type-mismatch"]
    );
    assert!(
        result.diagnostics[1]
            .message
            .contains("expected one of: good, marginal, bad"),
        "{}",
        result.diagnostics[1].message
    );
    // A string source is not an enum, and an enum is not a string.
    let mut wf = workflow(vec![(
        "n",
        node("test.worse", vec![("grade", input("text"))]),
    )]);
    declare(&mut wf, "text", core_types::STRING.into(), None);
    assert_eq!(
        codes(&compile(&wf, &registry()).diagnostics),
        ["type-mismatch"]
    );
}

#[test]
fn a_node_that_produces_an_undeclared_variant_fails_and_its_output_is_invalid() {
    let mut wf = workflow(vec![("n", node("test.bogus_grade", vec![]))]);
    publish(&mut wf, "grade", GRADE.into(), "n", "grade");
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.nodes[0].status, NodeStatus::Failed);
    let message = &report.nodes[0].error.as_ref().unwrap().message;
    assert!(message.contains("not a variant"), "{message}");
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("grade")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn a_run_input_with_an_undeclared_variant_is_rejected() {
    let mut wf = workflow(vec![(
        "n",
        node("test.worse", vec![("grade", input("grade"))]),
    )]);
    declare(&mut wf, "grade", GRADE.into(), None);
    let plan = compile(&wf, &registry()).plan.unwrap();
    let mut executor = Executor::new(plan).unwrap();
    let inputs = BTreeMap::from([(
        InterfaceId::from_static("grade"),
        Value::enumeration(GRADE, VariantId::from_static("excellent")),
    )]);
    let report = executor.run(&inputs, &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(codes(&report.diagnostics), ["invalid-value"]);
    assert_eq!(report.nodes[0].status, NodeStatus::Skipped);
}

#[test]
fn a_missing_extension_type_is_reported_and_the_document_is_kept() {
    let mut wf = workflow(vec![("n", node("test.worse", vec![]))]);
    declare(
        &mut wf,
        "mode",
        TypeId::from_static("vendor.mode").into(),
        Some("\"fast\""),
    );
    publish(
        &mut wf,
        "out",
        Type::list(TypeId::from_static("vendor.thing").into()),
        "n",
        "grade",
    );
    wf.nodes.insert(
        NodeId::from_static("gone"),
        node("vendor.node", vec![("x", Binding::Const(Literal::Int(1)))]),
    );
    let text = wf.to_json().unwrap();
    let reloaded = Workflow::from_json(&text).unwrap();
    assert_eq!(reloaded, wf, "nothing unknown may be dropped on load");
    let result = compile(&reloaded, &registry());
    assert!(result.plan.is_none());
    let mut found = codes(&result.diagnostics);
    found.sort_unstable();
    assert_eq!(found, ["unknown-node-type", "unknown-type", "unknown-type"]);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("`vendor.mode` is not registered"))
    );
}

// ------------------------------------------------------- composite values

#[test]
fn nested_composite_inputs_are_decoded_checked_and_published() {
    let ty = Type::list(Type::optional(float()));
    let mut wf = workflow(vec![(
        "id",
        node("test.identity", vec![("value", input("values"))]),
    )]);
    declare(&mut wf, "values", ty.clone(), Some("[1, null, 2.5]"));
    publish(&mut wf, "values", ty.clone(), "id", "value");
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Completed);
    let value = output(&report, "values");
    assert!(value.has_type(&ty));
    assert_eq!(
        registry().literal_from_value(&value),
        Some(literal("[1.0, null, 2.5]"))
    );

    declare(&mut wf, "values", ty, Some("[1, \"x\"]"));
    let result = compile(&wf, &registry());
    assert_eq!(codes(&result.diagnostics), ["type-mismatch"]);
    assert!(result.diagnostics[0].message.contains("[1]"));
}

#[test]
fn a_list_is_not_implicitly_converted_element_by_element() {
    let mut wf = workflow(vec![(
        "id",
        node("test.identity", vec![("value", input("ints"))]),
    )]);
    declare(&mut wf, "ints", Type::list(int()), Some("[1, 2]"));
    publish(&mut wf, "floats", Type::list(float()), "id", "value");
    let result = compile(&wf, &registry());
    assert_eq!(codes(&result.diagnostics), ["type-mismatch"]);
}

#[test]
fn optional_inputs_are_absent_unless_supplied() {
    let ty = Type::optional(int());
    let mut wf = workflow(vec![(
        "id",
        node("test.identity", vec![("value", input("limit"))]),
    )]);
    declare(&mut wf, "limit", ty.clone(), None);
    publish(&mut wf, "limit", ty, "id", "value");
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Completed);
    assert!(
        output(&report, "limit")
            .as_optional()
            .unwrap()
            .value()
            .is_none()
    );
}

#[test]
fn images_inside_lists_are_shared_not_copied() {
    let mut wf = workflow(vec![
        ("image", node("test.make_image", vec![])),
        (
            "pair",
            node(
                "test.pair",
                vec![
                    ("a", connect("image", "image")),
                    ("b", connect("image", "image")),
                ],
            ),
        ),
        (
            "first",
            node("test.first", vec![("list", connect("pair", "list"))]),
        ),
    ]);
    publish(&mut wf, "image", core_types::IMAGE.into(), "image", "image");
    publish(
        &mut wf,
        "pair",
        Type::list(core_types::IMAGE.into()),
        "pair",
        "list",
    );
    publish(
        &mut wf,
        "first",
        Type::optional(core_types::IMAGE.into()),
        "first",
        "value",
    );
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Completed);
    let Value::Image(original) = output(&report, "image") else {
        panic!("expected an image");
    };
    for item in output(&report, "pair").as_list().unwrap().items() {
        let Value::Image(item) = item else {
            panic!("expected an image");
        };
        assert!(item.shares_buffer_with(&original));
    }
    let first = output(&report, "first");
    let Some(Value::Image(first)) = first.as_optional().unwrap().value() else {
        panic!("expected a present image");
    };
    assert!(first.shares_buffer_with(&original));
    // Serializing never touches pixels: metadata only, at every depth.
    let json = serde_json::to_string(&report.outputs).unwrap();
    assert!(
        json.contains(r#""width":2"#) && !json.contains("data"),
        "{json}"
    );
}

#[test]
fn a_malformed_structure_from_a_node_is_rejected() {
    let mut wf = workflow(vec![("n", node("test.bogus_sample", vec![]))]);
    publish(&mut wf, "sample", SAMPLE.into(), "n", "sample");
    let report = run(&wf);
    assert_eq!(report.status, RunStatus::Failed);
    let message = &report.nodes[0].error.as_ref().unwrap().message;
    assert!(message.contains("malformed value"), "{message}");
}

#[test]
fn types_that_are_not_serializable_cannot_be_constants() {
    let mut wf = workflow(vec![(
        "id",
        node(
            "test.first",
            vec![("list", Binding::Const(Literal::List(vec![])))],
        ),
    )]);
    wf.nodes
        .get_mut(&NodeId::from_static("id"))
        .unwrap()
        .type_args_mut()
        .unwrap()
        .insert(TypeVarId::from_static("t"), core_types::IMAGE.into());
    // An empty list of images is fine; an image element cannot be written.
    assert!(compile(&wf, &registry()).plan.is_some());
    wf.nodes
        .get_mut(&NodeId::from_static("id"))
        .unwrap()
        .inputs
        .insert(
            port("list"),
            Binding::Const(Literal::List(vec![Literal::String("a.png".into())])),
        );
    let result = compile(&wf, &registry());
    assert_eq!(codes(&result.diagnostics), ["type-mismatch"]);
    assert!(
        result.diagnostics[0]
            .message
            .contains("cannot be written as constants")
    );
}

// ---------------------------------------------------------- generic nodes

#[test]
fn generic_nodes_resolve_from_their_sources_and_the_plan_is_concrete() {
    let mut wf = workflow(vec![
        (
            "pair",
            node("test.pair", vec![("a", input("x")), ("b", input("y"))]),
        ),
        (
            "first",
            node("test.first", vec![("list", connect("pair", "list"))]),
        ),
        (
            "len",
            node("test.len", vec![("list", connect("pair", "list"))]),
        ),
    ]);
    declare(&mut wf, "x", float(), Some("1.5"));
    declare(&mut wf, "y", float(), Some("2.5"));
    publish(&mut wf, "first", Type::optional(float()), "first", "value");
    publish(&mut wf, "len", int(), "len", "len");
    let result = compile(&wf, &registry());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let pair = &result.node_types[&NodeId::from_static("pair")];
    assert_eq!(pair.type_args[&TypeVarId::from_static("t")], float());
    assert_eq!(pair.outputs[&port("list")], Type::list(float()));
    let first = &result.node_types[&NodeId::from_static("first")];
    assert_eq!(first.inputs[&port("list")], Type::list(float()));
    assert_eq!(first.outputs[&port("value")], Type::optional(float()));
    for types in result.node_types.values() {
        assert!(
            types
                .inputs
                .values()
                .chain(types.outputs.values())
                .all(Type::is_concrete)
        );
    }

    let report = Executor::new(result.plan.unwrap())
        .unwrap()
        .run(&BTreeMap::new(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert!(matches!(output(&report, "len"), Value::Int(2)));
    let first = output(&report, "first");
    assert!(matches!(first.as_optional().unwrap().value(), Some(Value::Float(v)) if *v == 1.5));
}

#[test]
fn the_same_generic_definition_is_instantiated_at_different_types() {
    let mut wf = workflow(vec![
        (
            "a",
            node(
                "test.identity",
                vec![("value", Binding::Const(Literal::Int(7)))],
            ),
        ),
        ("b", node("test.identity", vec![("value", input("grade"))])),
        (
            "c",
            node("test.identity", vec![("value", connect("b", "value"))]),
        ),
    ]);
    declare(&mut wf, "grade", GRADE.into(), Some("\"bad\""));
    publish(&mut wf, "number", int(), "a", "value");
    publish(&mut wf, "grade", GRADE.into(), "c", "value");
    let report = run(&wf);
    assert!(matches!(output(&report, "number"), Value::Int(7)));
    assert_eq!(
        output(&report, "grade")
            .as_enum()
            .unwrap()
            .variant()
            .as_str(),
        "bad"
    );
}

#[test]
fn an_integer_source_widens_to_float_in_either_order() {
    for (a, b) in [("i", "f"), ("f", "i")] {
        let mut wf = workflow(vec![(
            "pick",
            node("test.pick", vec![("a", input(a)), ("b", input(b))]),
        )]);
        declare(&mut wf, "i", int(), Some("2"));
        declare(&mut wf, "f", float(), Some("0.5"));
        publish(&mut wf, "value", float(), "pick", "value");
        let result = compile(&wf, &registry());
        assert!(
            result.diagnostics.is_empty(),
            "{a},{b}: {:?}",
            result.diagnostics
        );
        let types = &result.node_types[&NodeId::from_static("pick")];
        assert_eq!(types.type_args[&TypeVarId::from_static("t")], float());
        let report = Executor::new(result.plan.unwrap())
            .unwrap()
            .run(&BTreeMap::new(), &RunOptions::default());
        assert!(
            matches!(output(&report, "value"), Value::Float(_)),
            "{a},{b}"
        );
    }
}

#[test]
fn conflicting_sources_are_reported_with_both_types() {
    let mut wf = workflow(vec![(
        "pick",
        node("test.pick", vec![("a", input("n")), ("b", input("s"))]),
    )]);
    declare(&mut wf, "n", int(), Some("2"));
    declare(&mut wf, "s", core_types::STRING.into(), Some("\"x\""));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["type-conflict"]);
    let diagnostic = &result.diagnostics[0];
    assert!(
        diagnostic.message.contains("`core.int` (input `a`)"),
        "{}",
        diagnostic.message
    );
    assert!(
        diagnostic.message.contains("`core.string`"),
        "{}",
        diagnostic.message
    );
    assert_eq!(diagnostic.location.port, Some(port("b")));

    // A parameter fixed inside a list cannot be widened by a later source.
    let mut wf = workflow(vec![
        ("empty", node("test.empty", vec![])),
        (
            "eq",
            node(
                "test.equal",
                vec![("a", connect("empty", "list")), ("b", input("s"))],
            ),
        ),
    ]);
    wf.nodes
        .get_mut(&NodeId::from_static("empty"))
        .unwrap()
        .type_args_mut()
        .unwrap()
        .insert(TypeVarId::from_static("t"), int());
    declare(&mut wf, "s", Type::list(float()), Some("[]"));
    assert_eq!(
        codes(&compile(&wf, &registry()).diagnostics),
        ["type-conflict"]
    );
}

#[test]
fn an_uninferable_parameter_needs_an_explicit_argument() {
    let mut wf = workflow(vec![
        ("empty", node("test.empty", vec![])),
        (
            "len",
            node("test.len", vec![("list", connect("empty", "list"))]),
        ),
    ]);
    publish(&mut wf, "len", int(), "len", "len");
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    // Reported once, at the node that cannot be resolved; its consumer is
    // not blamed for it.
    assert_eq!(codes(&result.diagnostics), ["unresolved-type-parameter"]);
    assert_eq!(
        result.diagnostics[0].location.node,
        Some(NodeId::from_static("empty"))
    );

    wf.nodes
        .get_mut(&NodeId::from_static("empty"))
        .unwrap()
        .type_args_mut()
        .unwrap()
        .insert(TypeVarId::from_static("t"), Type::optional(GRADE.into()));
    let report = run(&wf);
    assert!(matches!(output(&report, "len"), Value::Int(0)));
    // The choice is part of the document.
    let text = wf.to_json().unwrap();
    assert!(text.contains("type_args"), "{text}");
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
}

#[test]
fn a_source_of_the_wrong_shape_is_a_mismatch_on_its_port() {
    // A float where `list<t>` is expected: the port is wrong; `t` is not
    // additionally reported as uninferable.
    let mut wf = workflow(vec![("len", node("test.len", vec![("list", input("x"))]))]);
    declare(&mut wf, "x", float(), Some("1.5"));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["type-mismatch"]);
    let diagnostic = &result.diagnostics[0];
    assert_eq!(diagnostic.location.port, Some(port("list")));
    assert!(
        diagnostic.message.contains("core.list<t>") && diagnostic.message.contains("core.float"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn explicit_arguments_are_validated() {
    let mut wf = workflow(vec![("empty", node("test.empty", vec![]))]);
    let args = &mut wf
        .nodes
        .get_mut(&NodeId::from_static("empty"))
        .unwrap()
        .type_args_mut()
        .unwrap();
    args.insert(TypeVarId::from_static("u"), int());
    args.insert(TypeVarId::from_static("t"), Type::from(core_types::LIST));
    let mut found = codes(&compile(&wf, &registry()).diagnostics);
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "invalid-type",
            "unknown-type-parameter",
            "unresolved-type-parameter"
        ]
    );
}

#[test]
fn capability_constraints_are_enforced() {
    let mut wf = workflow(vec![
        ("image", node("test.make_image", vec![])),
        (
            "eq",
            node(
                "test.equal",
                vec![
                    ("a", connect("image", "image")),
                    ("b", connect("image", "image")),
                ],
            ),
        ),
    ]);
    let result = compile(&wf, &registry());
    assert_eq!(codes(&result.diagnostics), ["constraint-not-satisfied"]);
    assert!(result.diagnostics[0].message.contains("equatable"));

    // Enums and lists of floats are equatable.
    wf = workflow(vec![(
        "eq",
        node("test.equal", vec![("a", input("x")), ("b", input("y"))]),
    )]);
    declare(&mut wf, "x", Type::list(float()), Some("[1, 2]"));
    declare(&mut wf, "y", Type::list(float()), Some("[1.0, 2.0]"));
    publish(&mut wf, "equal", core_types::BOOL.into(), "eq", "equal");
    assert!(matches!(output(&run(&wf), "equal"), Value::Bool(true)));
}

#[test]
fn scalar_constants_infer_a_parameter_only_as_a_last_resort() {
    let mut wf = workflow(vec![(
        "pick",
        node(
            "test.pick",
            vec![("a", Binding::Const(Literal::Int(1))), ("b", input("f"))],
        ),
    )]);
    declare(&mut wf, "f", float(), Some("0.5"));
    let result = compile(&wf, &registry());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    // The typed source decides; the constant `1` is then read as a float.
    assert_eq!(
        result.node_types[&NodeId::from_static("pick")].type_args[&TypeVarId::from_static("t")],
        float()
    );
}
