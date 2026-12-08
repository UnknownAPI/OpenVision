//! Workflow variables seen through the engine's public API: scopes,
//! lifetimes, bindings, dependency ordering and diagnostics. The nodes come
//! from a test extension defined here against `ov-core` only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    Diagnostic, ExecContext, Extension, ExtensionId, ExtensionManifest, InputDefinition,
    InterfaceId, Literal, Node, NodeDefinition, NodeError, NodeId, NodeTypeId, OutputDefinition,
    PortId, Registrar, Registry, RegistryError, SDK_VERSION, Type, TypeParameter, TypeVarId, Value,
    VariableId, Version, core_types,
};
use ov_engine::{
    Binding, ExecutionReport, Executor, NodeInstance, NodeStatus, OutputSource, RunOptions,
    RunStatus, Validity, Variable, VariableScope, Workflow, WorkflowInput, WorkflowOutput, compile,
};

fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

/// Counts its executions since the last reset.
#[derive(Default)]
struct Counter(i64);

impl Node for Counter {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        self.0 += 1;
        ctx.set_output("count", self.0)
    }

    fn reset(&mut self) {
        self.0 = 0;
    }
}

struct VariablesExtension;

impl Extension for VariablesExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.variables"),
            name: "Variable test nodes".into(),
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
            NodeDefinition::new(NodeTypeId::from_static("test.add"), "Add")
                .with_input(InputDefinition::new(port("a"), "A", core_types::FLOAT))
                .with_input(InputDefinition::new(port("b"), "B", core_types::FLOAT))
                .with_output(OutputDefinition::new(port("sum"), "Sum", core_types::FLOAT)),
            ov_core::stateless(|ctx| {
                let (a, b): (f64, f64) = (ctx.input("a")?, ctx.input("b")?);
                ctx.set_output("sum", a + b)
            }),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.fail"), "Fail").with_output(
                OutputDefinition::new(port("value"), "Value", core_types::FLOAT),
            ),
            ov_core::stateless(|_| Err(NodeError::processing("always fails"))),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.counter"), "Counter").with_output(
                OutputDefinition::new(port("count"), "Count", core_types::INT),
            ),
            std::sync::Arc::new(|| Ok(Box::new(Counter::default()) as Box<dyn Node>)),
        );
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&VariablesExtension).unwrap();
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

fn connect(node: &'static str, output: &'static str) -> Binding {
    Binding::Connection {
        node: NodeId::from_static(node),
        port: port(output),
    }
}

fn var(id: &'static str) -> Binding {
    Binding::Variable(VariableId::from_static(id))
}

fn literal(json: &str) -> Literal {
    serde_json::from_str(json).unwrap()
}

fn float() -> Type {
    core_types::FLOAT.into()
}

fn int() -> Type {
    core_types::INT.into()
}

struct Build(Workflow);

impl Build {
    fn new() -> Self {
        Self(Workflow::new("variables"))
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

    fn publish(
        mut self,
        id: &'static str,
        ty: Type,
        node: &'static str,
        out: &'static str,
    ) -> Self {
        self.0.outputs.insert(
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
        self
    }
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

fn run_with(workflow: &Workflow, variables: Vec<(&'static str, Value)>) -> ExecutionReport {
    let options = RunOptions {
        variables: variables
            .into_iter()
            .map(|(id, value)| (VariableId::from_static(id), value))
            .collect(),
        ..RunOptions::default()
    };
    executor(workflow).run(&BTreeMap::new(), &options)
}

fn run(workflow: &Workflow) -> ExecutionReport {
    run_with(workflow, Vec::new())
}

fn output(report: &ExecutionReport, id: &str) -> Value {
    let published = &report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "{id}");
    published.value.clone().unwrap()
}

fn assert_value(actual: &Value, expected: &Value) {
    assert_eq!(
        actual.try_eq(expected),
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

fn at_variable<'a>(diagnostics: &'a [Diagnostic], id: &str, code: &str) -> &'a Diagnostic {
    diagnostics
        .iter()
        .find(|d| {
            d.code == code
                && d.location
                    .variable
                    .as_ref()
                    .is_some_and(|v| v.as_str() == id)
        })
        .unwrap_or_else(|| panic!("no `{code}` at variable `{id}` in {diagnostics:?}"))
}

/// `sum = a + b`, published as `sum`.
fn adder(a: Binding, b: Binding) -> Build {
    Build::new()
        .node("add", node("test.add", vec![("a", a), ("b", b)]))
        .publish("sum", float(), "add", "sum")
}

// -------------------------------------------------------------- constants

#[test]
fn a_constant_variable_supplies_every_input_bound_to_it() {
    let workflow = adder(var("offset"), var("offset"))
        .variable("offset", Variable::constant(float(), literal("1.5")))
        .0;
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(3.0));
}

#[test]
fn a_constant_variable_converts_like_any_other_source() {
    // An int variable read by a float input.
    let workflow = adder(var("count"), Binding::Const(literal("0.5")))
        .variable("count", Variable::constant(int(), literal("2")))
        .0;
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(2.5));
}

#[test]
fn a_constant_variable_cannot_be_set_for_a_run() {
    let workflow = adder(var("offset"), var("offset"))
        .variable("offset", Variable::constant(float(), literal("1.5")))
        .0;
    let report = run_with(&workflow, vec![("offset", Value::Float(9.0))]);
    assert_eq!(report.status, RunStatus::Failed);
    at_variable(&report.diagnostics, "offset", "variable-not-configurable");
    assert!(report.nodes.iter().all(|n| n.status == NodeStatus::Skipped));
}

// ---------------------------------------------------------- configuration

fn configured() -> Workflow {
    adder(var("tolerance"), Binding::Const(literal("1.0")))
        .variable(
            "tolerance",
            Variable::configuration(float(), Some(literal("0.25"))),
        )
        .0
}

#[test]
fn a_configuration_variable_uses_its_default_unless_the_run_sets_it() {
    let workflow = configured();
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(1.25));
    let report = run_with(&workflow, vec![("tolerance", Value::Float(0.5))]);
    assert_value(&output(&report, "sum"), &Value::Float(1.5));
}

#[test]
fn a_value_set_for_one_run_does_not_leak_into_the_next() {
    let workflow = configured();
    let mut executor = executor(&workflow);
    let set = RunOptions {
        variables: [(VariableId::from_static("tolerance"), Value::Float(4.0))].into(),
        ..RunOptions::default()
    };
    let first = executor.run(&BTreeMap::new(), &set);
    let second = executor.run(&BTreeMap::new(), &RunOptions::default());
    assert_value(&output(&first, "sum"), &Value::Float(5.0));
    assert_value(&output(&second, "sum"), &Value::Float(1.25));
}

#[test]
fn a_run_value_of_the_wrong_type_invalidates_the_run() {
    let report = run_with(&configured(), vec![("tolerance", Value::from("wide"))]);
    assert_eq!(report.status, RunStatus::Failed);
    at_variable(&report.diagnostics, "tolerance", "type-mismatch");
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("sum")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn a_configuration_variable_without_default_must_be_set() {
    let workflow = adder(var("tolerance"), Binding::Const(literal("1.0")))
        .variable("tolerance", Variable::configuration(float(), None))
        .0;
    let report = run(&workflow);
    assert_eq!(report.status, RunStatus::Failed);
    at_variable(&report.diagnostics, "tolerance", "missing-variable");
    let report = run_with(&workflow, vec![("tolerance", Value::Float(2.0))]);
    assert_value(&output(&report, "sum"), &Value::Float(3.0));
}

#[test]
fn an_optional_configuration_variable_is_absent_unless_set() {
    let optional = Type::optional(float());
    let workflow = Build::new()
        .node("id", node("test.id", vec![("value", var("limit"))]))
        .variable("limit", Variable::configuration(optional.clone(), None))
        .publish("limit", optional, "id", "value")
        .0;
    assert_value(&output(&run(&workflow), "limit"), &Value::none(float()));
}

#[test]
fn setting_an_undeclared_variable_invalidates_the_run() {
    let report = run_with(&configured(), vec![("tolerence", Value::Float(1.0))]);
    assert_eq!(report.status, RunStatus::Failed);
    at_variable(&report.diagnostics, "tolerence", "unknown-variable");
}

// -------------------------------------------------------------- execution

#[test]
fn an_execution_variable_is_computed_from_its_source_in_every_run() {
    // `zz_reader` sorts after the counter but would also work before it:
    // the reader depends on the node the variable is computed from.
    let workflow = Build::new()
        .node("counter", node("test.counter", vec![]))
        .node("a_reader", node("test.id", vec![("value", var("runs"))]))
        .variable(
            "runs",
            Variable::execution(int(), connect("counter", "count")),
        )
        .publish("runs", int(), "a_reader", "value")
        .0;
    let result = compile(&workflow, &registry());
    let order: Vec<String> = result
        .plan
        .as_ref()
        .unwrap()
        .order()
        .map(ToString::to_string)
        .collect();
    assert_eq!(order, ["counter", "a_reader"]);

    // Nothing of the variable survives a run: the second run sees the
    // counter's second value, not a remembered first one.
    let mut executor = Executor::new(result.plan.unwrap()).unwrap();
    let options = RunOptions::default();
    let first = executor.run(&BTreeMap::new(), &options);
    let second = executor.run(&BTreeMap::new(), &options);
    assert_value(&output(&first, "runs"), &Value::Int(1));
    assert_value(&output(&second, "runs"), &Value::Int(2));
}

#[test]
fn an_execution_variable_converts_its_source_to_the_declared_type() {
    let workflow = adder(var("runs"), Binding::Const(literal("0.5")))
        .node("counter", node("test.counter", vec![]))
        .variable(
            "runs",
            Variable::execution(float(), connect("counter", "count")),
        )
        .0;
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(1.5));
}

#[test]
fn variables_can_be_computed_from_other_variables() {
    let workflow = adder(var("c"), var("a"))
        .variable("a", Variable::constant(float(), literal("2.0")))
        .variable("b", Variable::execution(float(), var("a")))
        .variable("c", Variable::execution(float(), var("b")))
        .0;
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(4.0));
}

#[test]
fn a_long_chain_of_variables_is_evaluated_without_recursion() {
    let mut workflow = adder(var("v09999"), Binding::Const(literal("0.0")))
        .variable(
            "v00000",
            Variable::configuration(float(), Some(literal("7.0"))),
        )
        .0;
    for index in 1..10_000 {
        workflow.variables.insert(
            VariableId::new(format!("v{index:05}")).unwrap(),
            Variable::execution(
                float(),
                Binding::Variable(VariableId::new(format!("v{:05}", index - 1)).unwrap()),
            ),
        );
    }
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(7.0));
}

#[test]
fn a_reader_is_skipped_when_the_source_of_its_variable_failed() {
    let workflow = adder(var("measured"), Binding::Const(literal("1.0")))
        .node("fail", node("test.fail", vec![]))
        .variable(
            "measured",
            Variable::execution(float(), connect("fail", "value")),
        )
        .0;
    let report = run(&workflow);
    assert_eq!(report.status, RunStatus::Failed);
    let status = |id: &str| {
        report
            .nodes
            .iter()
            .find(|n| n.node.as_str() == id)
            .unwrap()
            .status
    };
    assert_eq!(status("fail"), NodeStatus::Failed);
    assert_eq!(status("add"), NodeStatus::Skipped);
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("sum")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn a_variable_can_read_a_workflow_input() {
    let mut workflow = adder(var("scaled"), Binding::Const(literal("1.0")))
        .variable(
            "scaled",
            Variable::execution(float(), Binding::Input(InterfaceId::from_static("gain"))),
        )
        .0;
    workflow.inputs.insert(
        InterfaceId::from_static("gain"),
        WorkflowInput {
            ty: int(),
            description: String::new(),
            default: Some(literal("3")),
        },
    );
    assert_value(&output(&run(&workflow), "sum"), &Value::Float(4.0));
}

#[test]
fn a_generic_node_takes_its_type_from_a_variable() {
    let list = Type::list(int());
    let workflow = Build::new()
        .node("id", node("test.id", vec![("value", var("sizes"))]))
        .variable(
            "sizes",
            Variable::constant(list.clone(), literal("[3, 1, 2]")),
        )
        .publish("sizes", list.clone(), "id", "value")
        .0;
    let result = compile(&workflow, &registry());
    assert_eq!(
        result.node_types[&NodeId::from_static("id")].outputs[&port("value")],
        list
    );
    assert_value(
        &output(&run(&workflow), "sizes"),
        &Value::list(int(), vec![Value::Int(3), Value::Int(1), Value::Int(2)]).unwrap(),
    );
}

// ------------------------------------------------------------ identifiers

#[test]
fn bindings_refer_to_the_identifier_so_a_display_name_can_change() {
    let mut workflow = configured();
    let before = output(&run(&workflow), "sum");
    let id = VariableId::from_static("tolerance");
    workflow.variables.get_mut(&id).unwrap().name = "Tolerance (mm)".into();
    assert_value(&output(&run(&workflow), "sum"), &before);

    // The name is stored; the binding still names the identifier.
    let json = workflow.to_json().unwrap();
    assert!(json.contains(r#""name": "Tolerance (mm)""#), "{json}");
    assert!(json.contains(r#""variable": "tolerance""#), "{json}");
    assert_eq!(Workflow::from_json(&json).unwrap(), workflow);
}

#[test]
fn a_workflow_without_variables_has_no_variables_section() {
    let workflow = adder(
        Binding::Const(literal("1.0")),
        Binding::Const(literal("2.0")),
    )
    .0;
    assert!(!workflow.to_json().unwrap().contains("\"variables\":"));
}

// ------------------------------------------------------------ diagnostics

#[test]
fn a_binding_to_an_undeclared_variable_is_reported_at_the_port() {
    let workflow = adder(var("missing"), Binding::Const(literal("1.0"))).0;
    let diagnostics = errors(&workflow);
    let diagnostic = diagnostics
        .iter()
        .find(|d| d.code == "unknown-variable")
        .unwrap();
    assert_eq!(diagnostic.location.node, Some(NodeId::from_static("add")));
    assert_eq!(diagnostic.location.port, Some(port("a")));
}

#[test]
fn declarations_that_contradict_their_scope_are_rejected() {
    let with = |variable: Variable| {
        errors(
            &adder(var("v"), Binding::Const(literal("1.0")))
                .variable("v", variable)
                .0,
        )
    };
    let mut no_value = Variable::constant(float(), literal("1.0"));
    no_value.value = None;
    let mut constant_with_source = Variable::constant(float(), literal("1.0"));
    constant_with_source.source = Some(var("v"));
    let mut configuration_with_source = Variable::configuration(float(), None);
    configuration_with_source.source = Some(Binding::Const(literal("1.0")));
    let mut execution_with_value = Variable::execution(float(), Binding::Const(literal("1.0")));
    execution_with_value.value = Some(literal("1.0"));
    let mut execution_without_source = Variable::execution(float(), var("v"));
    execution_without_source.source = None;
    for variable in [
        no_value,
        constant_with_source,
        configuration_with_source,
        execution_with_value,
        execution_without_source,
    ] {
        let diagnostics = with(variable.clone());
        at_variable(&diagnostics, "v", "invalid-variable");
        // The reader is not blamed for the broken declaration.
        assert!(
            diagnostics.iter().all(|d| d.location.node.is_none()),
            "{variable:?}: {diagnostics:?}"
        );
    }
}

#[test]
fn values_and_sources_are_checked_against_the_declared_type() {
    let diagnostics = errors(
        &adder(var("v"), Binding::Const(literal("1.0")))
            .variable("v", Variable::constant(float(), literal("\"wide\"")))
            .0,
    );
    at_variable(&diagnostics, "v", "type-mismatch");

    let diagnostics = errors(
        &adder(var("v"), Binding::Const(literal("1.0")))
            .variable(
                "v",
                Variable::configuration(float(), Some(literal("[1.0]"))),
            )
            .0,
    );
    at_variable(&diagnostics, "v", "type-mismatch");

    // A float source cannot feed an int variable.
    let diagnostics = errors(
        &adder(
            Binding::Const(literal("1.0")),
            Binding::Const(literal("1.0")),
        )
        .variable("v", Variable::execution(int(), connect("add", "sum")))
        .0,
    );
    at_variable(&diagnostics, "v", "type-mismatch");

    let diagnostics = errors(
        &adder(var("v"), Binding::Const(literal("1.0")))
            .variable(
                "v",
                Variable::constant(
                    Type::from(ov_core::TypeId::from_static("nope.type")),
                    literal("1"),
                ),
            )
            .0,
    );
    at_variable(&diagnostics, "v", "unknown-type");
}

#[test]
fn a_dangling_variable_source_is_reported_at_the_variable() {
    let base = || {
        adder(
            Binding::Const(literal("1.0")),
            Binding::Const(literal("1.0")),
        )
    };
    let diagnostics = errors(
        &base()
            .variable("v", Variable::execution(float(), connect("gone", "value")))
            .0,
    );
    at_variable(&diagnostics, "v", "unknown-source-node");
    let diagnostics = errors(
        &base()
            .variable("v", Variable::execution(float(), connect("add", "nope")))
            .0,
    );
    at_variable(&diagnostics, "v", "unknown-output-port");
    let diagnostics = errors(
        &base()
            .variable("v", Variable::execution(float(), var("gone")))
            .0,
    );
    at_variable(&diagnostics, "v", "unknown-variable");
}

#[test]
fn variables_defined_in_terms_of_each_other_are_a_cycle() {
    let diagnostics = errors(
        &adder(var("a"), Binding::Const(literal("1.0")))
            .variable("a", Variable::execution(float(), var("b")))
            .variable("b", Variable::execution(float(), var("a")))
            .0,
    );
    let cycle = at_variable(&diagnostics, "a", "variable-cycle");
    assert!(cycle.message.contains("`a`") && cycle.message.contains("`b`"));
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
}

#[test]
fn a_node_that_reads_a_variable_computed_from_itself_is_a_cycle() {
    let diagnostics = errors(
        &adder(var("total"), Binding::Const(literal("1.0")))
            .variable("total", Variable::execution(float(), connect("add", "sum")))
            .0,
    );
    let cycle = diagnostics.iter().find(|d| d.code == "cycle").unwrap();
    assert_eq!(cycle.location.node, Some(NodeId::from_static("add")));
}

#[test]
fn variable_scopes_are_written_in_snake_case() {
    for (scope, text) in [
        (VariableScope::Constant, "constant"),
        (VariableScope::Configuration, "configuration"),
        (VariableScope::Execution, "execution"),
    ] {
        assert_eq!(serde_json::to_value(scope).unwrap(), text);
    }
}
