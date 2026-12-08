//! Expression bindings seen through the engine's public API: checking at
//! compile time, dependency tracking, evaluation and failures. Nodes and
//! functions come from a test extension defined against `ov-core` only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    Diagnostic, Extension, ExtensionId, ExtensionManifest, FunctionDefinition, FunctionError,
    FunctionId, InputDefinition, InterfaceId, Literal, NodeDefinition, NodeError, NodeId,
    NodeTypeId, OutputDefinition, PortId, Registrar, Registry, RegistryError, SDK_VERSION, Type,
    TypeParameter, TypeVarId, Value, VariableId, Version, core_types,
};
use ov_engine::{
    Binding, ExecutionReport, Executor, NodeInstance, NodeStatus, OutputSource, RunOptions,
    RunStatus, Validity, Variable, Workflow, WorkflowInput, WorkflowOutput, binding_dependencies,
    compile,
};

fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

fn float() -> Type {
    core_types::FLOAT.into()
}

fn int() -> Type {
    core_types::INT.into()
}

struct ExpressionExtension;

impl Extension for ExpressionExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.expressions"),
            name: "Expression test nodes".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        let t = || TypeVarId::from_static("t");
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.id"), "Identity")
                .with_type_param(TypeParameter::new(t(), "Value"))
                .with_input(InputDefinition::new(port("value"), "Value", Type::var(t())))
                .with_output(OutputDefinition::new(
                    port("value"),
                    "Value",
                    Type::var(t()),
                )),
            ov_core::stateless(|ctx| {
                let value = ctx.input_value("value")?.clone();
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.float"), "Float")
                .with_input(InputDefinition::new(
                    port("value"),
                    "Value",
                    core_types::FLOAT,
                ))
                .with_output(OutputDefinition::new(
                    port("value"),
                    "Value",
                    core_types::FLOAT,
                )),
            ov_core::stateless(|ctx| {
                let value: f64 = ctx.input("value")?;
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.maybe"), "Maybe")
                .with_input(InputDefinition::new(
                    port("value"),
                    "Value",
                    Type::optional(float()),
                ))
                .with_output(OutputDefinition::new(
                    port("value"),
                    "Value",
                    Type::optional(float()),
                )),
            ov_core::stateless(|ctx| {
                let value = ctx.input_value("value")?.clone();
                ctx.set_output("value", value)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.fail"), "Fail").with_output(
                OutputDefinition::new(port("value"), "Value", core_types::FLOAT),
            ),
            ov_core::stateless(|_| Err(NodeError::processing("always fails"))),
        );
        r.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.double"), float())
                .with_param("x", float()),
            |args| match args {
                [Value::Float(x)] => Ok(Value::Float(x * 2.0)),
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        r.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.positive"), float())
                .with_param("x", float()),
            |args| match args {
                [Value::Float(x)] if *x > 0.0 => Ok(Value::Float(*x)),
                [Value::Float(x)] => Err(FunctionError::new(format!("{x} is not positive"))),
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        r.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.explode"), float())
                .with_param("x", float()),
            |_| panic!("exploded"),
        );
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ExpressionExtension).unwrap();
    registry
}

fn node(ty: &'static str, inputs: Vec<(&'static str, Binding)>) -> NodeInstance {
    NodeInstance {
        ty: NodeTypeId::from_static(ty),
        type_version: 1,
        type_args: BTreeMap::new(),
        inputs: inputs.into_iter().map(|(p, b)| (port(p), b)).collect(),
    }
}

fn expr(text: &str) -> Binding {
    Binding::Expression(text.to_owned())
}

fn literal(json: &str) -> Literal {
    serde_json::from_str(json).unwrap()
}

struct Build(Workflow);

impl Build {
    fn new() -> Self {
        Self(Workflow::new("expressions"))
    }

    fn node(mut self, id: &'static str, instance: NodeInstance) -> Self {
        self.0.nodes.insert(NodeId::from_static(id), instance);
        self
    }

    fn variable(mut self, id: &'static str, variable: Variable) -> Self {
        self.0
            .variables
            .insert(VariableId::from_static(id), variable);
        self
    }

    fn input(mut self, id: &'static str, ty: Type, default: Option<&str>) -> Self {
        self.0.inputs.insert(
            InterfaceId::from_static(id),
            WorkflowInput {
                ty,
                description: String::new(),
                default: default.map(literal),
            },
        );
        self
    }

    fn publish(mut self, id: &'static str, ty: Type, node: &'static str) -> Self {
        self.0.outputs.insert(
            InterfaceId::from_static(id),
            WorkflowOutput {
                ty,
                description: String::new(),
                unit: None,
                source: OutputSource {
                    node: NodeId::from_static(node),
                    port: port("value"),
                },
            },
        );
        self
    }
}

/// A float node `out` fed by `text`, published as `result`, with a
/// constant `limit` (2.5), a configuration variable `gain` (default 2) and
/// a workflow input `raw` (default 10).
fn single(text: &str) -> Build {
    Build::new()
        .variable("limit", Variable::constant(float(), literal("2.5")))
        .variable(
            "gain",
            Variable::configuration(float(), Some(literal("2.0"))),
        )
        .input("raw", float(), Some("10.0"))
        .node("out", node("test.float", vec![("value", expr(text))]))
        .publish("result", float(), "out")
}

fn executor(workflow: &Workflow) -> Executor {
    let result = compile(workflow, &registry());
    assert!(
        result.plan.is_some(),
        "unexpected diagnostics: {:?}",
        result.diagnostics
    );
    Executor::new(result.plan.unwrap()).unwrap()
}

fn run(workflow: &Workflow) -> ExecutionReport {
    executor(workflow).run(&BTreeMap::new(), &RunOptions::default())
}

fn result(workflow: &Workflow) -> Value {
    let report = run(workflow);
    let published = &report.outputs[&InterfaceId::from_static("result")];
    assert_eq!(published.validity, Validity::Valid);
    published.value.clone().unwrap()
}

#[track_caller]
fn assert_float(workflow: &Workflow, expected: f64) {
    let actual = result(workflow);
    assert_eq!(
        actual.try_eq(&Value::Float(expected)),
        Some(true),
        "expected {expected} but got {actual}"
    );
}

fn errors(workflow: &Workflow) -> Vec<Diagnostic> {
    let result = compile(workflow, &registry());
    assert!(result.plan.is_none(), "expected the workflow to be invalid");
    result
        .diagnostics
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect()
}

/// The text a diagnostic points at.
fn pointed<'a>(diagnostic: &Diagnostic, text: &'a str) -> &'a str {
    let span = diagnostic.location.span.expect("a span");
    &text[span.start..span.end]
}

// ------------------------------------------------------------- execution

#[test]
fn an_expression_binding_computes_an_input() {
    assert_float(&single("@raw * gain + limit").0, 22.5);
}

#[test]
fn an_expression_reads_node_outputs_and_orders_the_nodes() {
    // `out` sorts before `source`; the expression makes it run after.
    let workflow = Build::new()
        .node(
            "source",
            node(
                "test.float",
                vec![("value", Binding::Const(literal("4.0")))],
            ),
        )
        .node(
            "out",
            node("test.float", vec![("value", expr("$source.value / 2"))]),
        )
        .publish("result", float(), "out")
        .0;
    let result_ = compile(&workflow, &registry());
    let order: Vec<String> = result_
        .plan
        .as_ref()
        .unwrap()
        .order()
        .map(ToString::to_string)
        .collect();
    assert_eq!(order, ["source", "out"]);
    assert_float(&workflow, 2.0);
}

#[test]
fn names_that_are_not_plain_words_are_quoted() {
    let workflow = Build::new()
        .variable("max-width", Variable::constant(float(), literal("3.0")))
        .input("raw.gain", float(), Some("2.0"))
        .node(
            "stage-1",
            node(
                "test.float",
                vec![("value", Binding::Const(literal("1.0")))],
            ),
        )
        .node(
            "out",
            node(
                "test.float",
                vec![(
                    "value",
                    expr("`max-width` * @`raw.gain` + $`stage-1`.value"),
                )],
            ),
        )
        .publish("result", float(), "out")
        .0;
    assert_float(&workflow, 7.0);
}

#[test]
fn an_int_expression_converts_to_a_float_input() {
    assert_float(&single("1 + 2").0, 3.0);
}

#[test]
fn the_port_type_gives_context_dependent_literals_their_type() {
    let build = |text: &str| {
        Build::new()
            .variable("limit", Variable::constant(float(), literal("2.5")))
            .node("out", node("test.maybe", vec![("value", expr(text))]))
            .publish("result", Type::optional(float()), "out")
            .0
    };
    let absent = result(&build("none"));
    assert_eq!(absent.try_eq(&Value::none(float())), Some(true));
    // A plain value is wrapped.
    let present = result(&build("limit * 2"));
    assert_eq!(
        present.try_eq(&Value::some(Value::Float(5.0))),
        Some(true),
        "{present}"
    );
    let chosen = result(&build("if limit > 3 then limit else none"));
    assert_eq!(chosen.try_eq(&Value::none(float())), Some(true));
}

#[test]
fn an_expression_resolves_the_type_parameter_of_a_generic_node() {
    let workflow = Build::new()
        .variable("limit", Variable::constant(float(), literal("2.5")))
        .node("out", node("test.id", vec![("value", expr("limit > 1"))]))
        .publish("result", core_types::BOOL.into(), "out")
        .0;
    let compiled = compile(&workflow, &registry());
    let types = &compiled.node_types[&NodeId::from_static("out")];
    assert_eq!(types.outputs[&port("value")].to_string(), "core.bool");
    assert_eq!(types.expressions[&port("value")].to_string(), "core.bool");
    assert_eq!(result(&workflow).try_eq(&Value::Bool(true)), Some(true));
}

#[test]
fn extension_functions_are_called() {
    assert_float(&single("test.double(limit) + test.double(@raw)").0, 25.0);
}

#[test]
fn a_variable_can_be_computed_by_an_expression() {
    let workflow = single("scaled + 1")
        .variable("scaled", Variable::execution(float(), expr("@raw * gain")))
        .0;
    assert_float(&workflow, 21.0);
    let compiled = compile(&workflow, &registry());
    assert_eq!(
        compiled.variable_expressions[&VariableId::from_static("scaled")].to_string(),
        "core.float"
    );
}

#[test]
fn a_variable_expression_carries_its_node_dependencies_to_its_readers() {
    // `out` reads `half`, which reads `source`; `out` sorts first.
    let workflow = Build::new()
        .node(
            "source",
            node(
                "test.float",
                vec![("value", Binding::Const(literal("4.0")))],
            ),
        )
        .variable(
            "half",
            Variable::execution(float(), expr("$source.value / 2")),
        )
        .node("out", node("test.float", vec![("value", expr("half + 1"))]))
        .publish("result", float(), "out")
        .0;
    assert_float(&workflow, 3.0);
}

#[test]
fn configuration_values_reach_expressions() {
    let workflow = single("gain * 10").0;
    let options = RunOptions {
        variables: [(VariableId::from_static("gain"), Value::Float(0.5))].into(),
        ..RunOptions::default()
    };
    let report = executor(&workflow).run(&BTreeMap::new(), &options);
    let value = report.outputs[&InterfaceId::from_static("result")]
        .value
        .clone()
        .unwrap();
    assert_eq!(value.try_eq(&Value::Float(5.0)), Some(true));
}

// ---------------------------------------------------------- dependencies

#[test]
fn dependencies_are_read_from_the_expression() {
    let found = binding_dependencies(&expr("limit * @raw + $source.value + $source.other"));
    assert_eq!(
        found
            .variables
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        ["limit"]
    );
    assert_eq!(
        found.inputs.iter().map(|v| v.as_str()).collect::<Vec<_>>(),
        ["raw"]
    );
    assert_eq!(
        found.nodes.iter().map(|v| v.as_str()).collect::<Vec<_>>(),
        ["source"]
    );
    assert_eq!(binding_dependencies(&expr("1 +")), Default::default());
}

#[test]
fn expressions_that_read_each_other_through_nodes_are_a_cycle() {
    let workflow = Build::new()
        .node(
            "a",
            node("test.float", vec![("value", expr("$b.value + 1"))]),
        )
        .node(
            "b",
            node("test.float", vec![("value", expr("$a.value + 1"))]),
        )
        .0;
    let all = errors(&workflow);
    assert!(all.iter().any(|d| d.code == "cycle"), "{all:?}");
}

#[test]
fn variables_defined_by_each_other_through_expressions_are_a_cycle() {
    let workflow = Build::new()
        .variable("a", Variable::execution(float(), expr("b + 1")))
        .variable("b", Variable::execution(float(), expr("a * 2")))
        .0;
    let all = errors(&workflow);
    assert!(all.iter().any(|d| d.code == "variable-cycle"), "{all:?}");
}

#[test]
fn a_failed_source_node_skips_the_reader_of_the_expression() {
    let workflow = Build::new()
        .node("source", node("test.fail", vec![]))
        .node(
            "out",
            node("test.float", vec![("value", expr("$source.value + 1"))]),
        )
        .publish("result", float(), "out")
        .0;
    let report = run(&workflow);
    assert_eq!(report.status, RunStatus::Failed);
    let out = report
        .nodes
        .iter()
        .find(|n| n.node.as_str() == "out")
        .unwrap();
    assert_eq!(out.status, NodeStatus::Skipped);
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("result")].validity,
        Validity::Invalid { .. }
    ));
}

// ----------------------------------------------------------- diagnostics

#[test]
fn a_syntax_error_is_reported_at_the_port_with_its_position() {
    let text = "@raw * (gain + ";
    let all = errors(&single(text).0);
    assert_eq!(all.len(), 1, "{all:?}");
    let diagnostic = &all[0];
    assert_eq!(diagnostic.code, "expression-syntax");
    assert_eq!(diagnostic.location.node, Some(NodeId::from_static("out")));
    assert_eq!(diagnostic.location.port, Some(port("value")));
    assert!(diagnostic.location.span.is_some());
}

#[test]
fn unknown_names_are_reported_with_the_usual_codes() {
    let text = "nope + @nope + $nope.value + $other.nope + nope(1) + limit.x";
    let workflow = single(text)
        .node(
            "other",
            node(
                "test.float",
                vec![("value", Binding::Const(literal("1.0")))],
            ),
        )
        .0;
    let all = errors(&workflow);
    let found: Vec<(&str, &str)> = all.iter().map(|d| (d.code, pointed(d, text))).collect();
    assert_eq!(
        found,
        [
            ("unknown-variable", "nope"),
            ("unknown-workflow-input", "@nope"),
            ("unknown-source-node", "$nope.value"),
            ("unknown-output-port", "$other.nope"),
            ("unknown-function", "nope"),
            ("type-mismatch", "limit"),
        ]
    );
    assert!(all.iter().all(|d| d.location.port == Some(port("value"))));
}

#[test]
fn a_result_of_the_wrong_type_is_a_type_mismatch() {
    let all = errors(&single("limit > 1").0);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].code, "type-mismatch");
    assert!(all[0].message.contains("core.bool"), "{}", all[0].message);
    assert!(all[0].message.contains("core.float"), "{}", all[0].message);
}

#[test]
fn a_type_error_inside_an_expression_points_at_the_operand() {
    let text = "limit + \"a\"";
    let all = errors(&single(text).0);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].code, "type-mismatch");
    assert_eq!(pointed(&all[0], text), "\"a\"");
}

#[test]
fn a_literal_without_a_type_is_reported_on_a_generic_port() {
    let workflow = Build::new()
        .node("out", node("test.id", vec![("value", expr("none"))]))
        .0;
    let all = errors(&workflow);
    assert!(
        all.iter().any(|d| d.code == "untyped-expression"),
        "{all:?}"
    );
}

#[test]
fn an_expression_reading_a_broken_variable_is_not_blamed() {
    let workflow = single("broken + 1")
        .variable("broken", Variable::constant(float(), literal("\"x\"")))
        .0;
    let all = errors(&workflow);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        all[0].location.variable,
        Some(VariableId::from_static("broken"))
    );
}

#[test]
fn a_variable_expression_is_checked_against_the_declared_type() {
    let workflow = Build::new()
        .variable("flag", Variable::execution(float(), expr("1 < 2")))
        .0;
    let all = errors(&workflow);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].code, "type-mismatch");
    assert_eq!(
        all[0].location.variable,
        Some(VariableId::from_static("flag"))
    );
}

#[test]
fn a_constant_expression_is_evaluated_when_compiling() {
    // Only constants are read, so nothing is left to do in a run and a
    // certain failure is found before one.
    assert_float(&single("limit * 2 + 1").0, 6.0);
    let text = "limit / (1 - 1)";
    let all = errors(&single(text).0);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].code, "expression-evaluation");
    assert!(
        all[0].message.contains("division by zero"),
        "{}",
        all[0].message
    );
    assert!(pointed(&all[0], text).starts_with("limit / "));
}

#[test]
fn an_oversized_expression_is_refused() {
    let text = vec!["1"; 1500].join("+");
    let all = errors(&single(&text).0);
    assert_eq!(all[0].code, "expression-too-complex");
}

// -------------------------------------------------------------- failures

#[track_caller]
fn failure(workflow: &Workflow, inputs: Vec<(&'static str, Value)>) -> String {
    let inputs: BTreeMap<InterfaceId, Value> = inputs
        .into_iter()
        .map(|(id, value)| (InterfaceId::from_static(id), value))
        .collect();
    let report = executor(workflow).run(&inputs, &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let out = report
        .nodes
        .iter()
        .find(|n| n.node.as_str() == "out")
        .unwrap();
    assert_eq!(out.status, NodeStatus::Failed);
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("result")].validity,
        Validity::Invalid { .. }
    ));
    out.error.as_ref().unwrap().message.clone()
}

#[test]
fn a_failing_evaluation_fails_the_node_and_invalidates_the_result() {
    let workflow = single("limit / @raw").0;
    let message = failure(&workflow, vec![("raw", Value::Float(0.0))]);
    assert!(message.contains("input `value`"), "{message}");
    assert!(message.contains("division by zero"), "{message}");
    assert!(message.contains("1:1"), "{message}");
    // The same executor recovers with a usable input.
    assert_float(&workflow, 0.25);
}

#[test]
fn integer_overflow_and_non_finite_results_fail_the_run() {
    let ints = Build::new()
        .input("n", int(), None)
        .node("out", node("test.float", vec![("value", expr("@n * 2"))]))
        .publish("result", float(), "out")
        .0;
    let message = failure(&ints, vec![("n", Value::Int(i64::MAX))]);
    assert!(message.contains("overflow"), "{message}");

    let floats = single("@raw * 1e300").0;
    let message = failure(&floats, vec![("raw", Value::Float(1e300))]);
    assert!(message.contains("finite"), "{message}");
}

#[test]
fn a_failing_function_fails_the_run() {
    let workflow = single("test.positive(@raw)").0;
    let message = failure(&workflow, vec![("raw", Value::Float(-1.0))]);
    assert!(message.contains("test.positive"), "{message}");
    assert!(message.contains("-1 is not positive"), "{message}");
}

/// A panic in an extension's function fails the evaluation; it does not
/// unwind through the engine.
#[test]
fn a_panicking_function_fails_the_run() {
    let workflow = single("test.explode(@raw) + 1").0;
    let message = failure(&workflow, vec![("raw", Value::Float(1.0))]);
    assert!(message.contains("`test.explode` panicked"), "{message}");
    assert!(message.contains("(at 1:1)"), "{message}");

    // The same in a constant expression, which is evaluated while compiling.
    let folded = single("test.explode(1.0)").0;
    let result = compile(&folded, &registry());
    assert!(result.plan.is_none());
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "expression-evaluation" && d.message.contains("panicked")),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn a_failing_variable_expression_fails_only_its_readers() {
    let workflow = Build::new()
        .input("raw", float(), Some("0.0"))
        .variable("ratio", Variable::execution(float(), expr("1 / @raw")))
        .node(
            "out",
            node("test.float", vec![("value", expr("ratio + 1"))]),
        )
        .node(
            "other",
            node("test.float", vec![("value", expr("@raw + 1"))]),
        )
        .publish("result", float(), "out")
        .0;
    let report = run(&workflow);
    let status = |id: &str| {
        report
            .nodes
            .iter()
            .find(|n| n.node.as_str() == id)
            .unwrap()
            .status
    };
    assert_eq!(status("out"), NodeStatus::Failed);
    assert_eq!(status("other"), NodeStatus::Ok);
    let out = report
        .nodes
        .iter()
        .find(|n| n.node.as_str() == "out")
        .unwrap();
    let message = &out.error.as_ref().unwrap().message;
    assert!(message.contains("variable `ratio`"), "{message}");
    assert!(message.contains("division by zero"), "{message}");
}

#[test]
fn a_branch_that_is_not_taken_does_not_fail() {
    let workflow = single("if @raw == 0 then 0 else limit / @raw").0;
    let inputs: BTreeMap<InterfaceId, Value> =
        [(InterfaceId::from_static("raw"), Value::Float(0.0))].into();
    let report = executor(&workflow).run(&inputs, &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
}

// ----------------------------------------------------------- persistence

#[test]
fn expression_bindings_round_trip_through_the_file_format() {
    let workflow = single("@raw * gain // scaled\n  + limit")
        .variable("scaled", Variable::execution(float(), expr("@raw * gain")))
        .0;
    let json = workflow.to_json().unwrap();
    assert!(json.contains("\"expression\""), "{json}");
    let loaded = Workflow::from_json(&json).unwrap();
    assert_eq!(loaded, workflow);
    assert_float(&loaded, 22.5);
}
