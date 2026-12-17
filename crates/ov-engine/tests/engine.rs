//! Engine behaviour verified through public APIs only, using a test
//! extension that is defined here — outside the engine — against `ov-core`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::any::Any;
use std::collections::BTreeMap;

use ov_core::{
    Capabilities, CustomValue, Diagnostic, ExecContext, Extension, ExtensionId, ExtensionManifest,
    InputDefinition, InterfaceId, Literal, Node, NodeDefinition, NodeError, NodeId, NodeTypeId,
    OutputDefinition, PortId, Registrar, Registry, RegistryError, SDK_VERSION, Type,
    TypeDefinition, TypeId, Value, Version, core_types, stateless,
};
use ov_engine::{
    BenchOptions, Binding, Executor, NodeInstance, NodeStatus, OutputSource, RunOptions, RunStatus,
    Validity, Workflow, WorkflowInput, WorkflowOutput, compile, run_benchmark,
};

const TOKEN: TypeId = TypeId::from_static("test.token");

#[derive(Debug)]
struct Token(String);

impl CustomValue for Token {
    fn value_type(&self) -> Type {
        TOKEN.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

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

/// Counts its executions and panics when asked to.
struct Fragile(i64);

impl Node for Fragile {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        self.0 += 1;
        if ctx.input::<i64>("trip")? != 0 {
            panic!("tripped");
        }
        ctx.set_output("count", self.0)
    }
}

struct TestExtension;

fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

fn def(id: &'static str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), id)
}

impl Extension for TestExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.engine"),
            name: "Engine test nodes".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        r.register_type(TypeDefinition::new(TOKEN, "Token", "Opaque test value."));
        r.register_node(
            def("test.add")
                .with_input(InputDefinition::new(port("a"), "A", core_types::INT))
                .with_input(
                    InputDefinition::new(port("b"), "B", core_types::INT)
                        .with_default(Literal::Int(1)),
                )
                .with_output(OutputDefinition::new(port("sum"), "Sum", core_types::INT)),
            stateless(|ctx| {
                let sum = ctx.input::<i64>("a")? + ctx.input::<i64>("b")?;
                ctx.set_output("sum", sum)
            }),
        );
        // Reports the diagnostic level it ran at (ADR 0045).
        r.register_node(
            def("test.diagnosed")
                .with_output(OutputDefinition::new(
                    port("level"),
                    "Level",
                    core_types::STRING,
                ))
                .with_output(
                    OutputDefinition::new(port("detail"), "Detail", core_types::INT)
                        .diagnostic(ov_core::DiagnosticLevel::Summary),
                ),
            stateless(|ctx| {
                let level = ctx.diagnostics();
                ctx.set_output("level", level.as_str())?;
                ctx.set_output(
                    "detail",
                    i64::from(level >= ov_core::DiagnosticLevel::Summary),
                )
            }),
        );
        r.register_node(
            def("test.half")
                .with_input(InputDefinition::new(port("x"), "X", core_types::FLOAT))
                .with_output(OutputDefinition::new(port("y"), "Y", core_types::FLOAT)),
            stateless(|ctx| {
                let x: f64 = ctx.input("x")?;
                ctx.set_output("y", x / 2.0)
            }),
        );
        r.register_node(
            def("test.fail").with_output(OutputDefinition::new(
                port("out"),
                "Out",
                core_types::INT,
            )),
            stateless(|_| Err(NodeError::processing("deliberate failure"))),
        );
        r.register_node(
            def("test.lazy").with_output(OutputDefinition::new(
                port("out"),
                "Out",
                core_types::INT,
            )),
            stateless(|_| Ok(())),
        );
        r.register_node(
            def("test.liar").with_output(OutputDefinition::new(
                port("out"),
                "Out",
                core_types::INT,
            )),
            stateless(|ctx| ctx.set_output("out", "not an int")),
        );
        r.register_node(
            def("test.counter")
                .with_output(OutputDefinition::new(
                    port("count"),
                    "Count",
                    core_types::INT,
                ))
                .with_capabilities(Capabilities {
                    stateful: true,
                    deterministic: true,
                    side_effects: false,
                    reads_files: false,
                }),
            std::sync::Arc::new(|| Ok(Box::new(Counter(0)) as Box<dyn Node>)),
        );
        r.register_node(
            def("test.fragile")
                .with_input(InputDefinition::new(port("trip"), "Trip", core_types::INT))
                .with_output(OutputDefinition::new(
                    port("count"),
                    "Count",
                    core_types::INT,
                ))
                .with_capabilities(Capabilities {
                    stateful: true,
                    deterministic: true,
                    side_effects: false,
                    reads_files: false,
                }),
            std::sync::Arc::new(|| Ok(Box::new(Fragile(0)) as Box<dyn Node>)),
        );
        r.register_node(
            def("test.make_token")
                .with_input(InputDefinition::new(
                    port("text"),
                    "Text",
                    core_types::STRING,
                ))
                .with_output(OutputDefinition::new(port("token"), "Token", TOKEN)),
            stateless(|ctx| {
                let text: std::sync::Arc<str> = ctx.input("text")?;
                ctx.set_output("token", Value::custom(Token(text.to_string())))
            }),
        );
        r.register_node(
            def("test.token_len")
                .with_input(InputDefinition::new(port("token"), "Token", TOKEN))
                .with_output(OutputDefinition::new(port("len"), "Len", core_types::INT)),
            stateless(|ctx| {
                let token = ctx
                    .input_value("token")?
                    .downcast_ref::<Token>()
                    .ok_or_else(|| NodeError::internal("not a token"))?;
                let len = token.0.len() as i64;
                ctx.set_output("len", len)
            }),
        );
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&TestExtension).unwrap();
    registry
}

fn node(ty: &'static str, inputs: Vec<(&'static str, Binding)>) -> NodeInstance {
    NodeInstance::node(NodeTypeId::from_static(ty), 1)
        .with_inputs(inputs.into_iter().map(|(p, b)| (port(p), b)).collect())
}

fn constant(value: i64) -> Binding {
    Binding::Const(Literal::Int(value))
}

fn connect(node: &'static str, output: &'static str) -> Binding {
    Binding::Connection {
        node: NodeId::from_static(node),
        port: port(output),
    }
}

fn workflow(nodes: Vec<(&'static str, NodeInstance)>) -> Workflow {
    let mut workflow = Workflow::new("test");
    for (id, instance) in nodes {
        workflow.nodes.insert(NodeId::from_static(id), instance);
    }
    workflow
}

fn publish(
    workflow: &mut Workflow,
    id: &'static str,
    ty: TypeId,
    node: &'static str,
    out: &'static str,
) {
    workflow.outputs.insert(
        InterfaceId::from_static(id),
        WorkflowOutput {
            ty: ty.into(),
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

fn executor(workflow: &Workflow) -> Executor {
    let result = compile(workflow, &registry());
    assert!(
        result.plan.is_some(),
        "unexpected diagnostics: {:?}",
        result.diagnostics
    );
    Executor::new(result.plan.unwrap()).unwrap()
}

fn no_inputs() -> BTreeMap<InterfaceId, Value> {
    BTreeMap::new()
}

fn output(report: &ov_engine::ExecutionReport, id: &str) -> Value {
    let published = &report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "{id}");
    published.value.clone().unwrap()
}

// ---------------------------------------------------------------- compile

#[test]
fn orders_nodes_by_dependency_then_identifier() {
    // Declared so that identifier order contradicts dependency order.
    let workflow = workflow(vec![
        (
            "a_last",
            node("test.add", vec![("a", connect("m_mid", "sum"))]),
        ),
        (
            "m_mid",
            node("test.add", vec![("a", connect("z_first", "sum"))]),
        ),
        ("z_first", node("test.add", vec![("a", constant(1))])),
        ("b_free", node("test.add", vec![("a", constant(1))])),
    ]);
    let result = compile(&workflow, &registry());
    let order: Vec<&str> = result
        .plan
        .as_ref()
        .unwrap()
        .order()
        .map(|n| n.as_str())
        .collect();
    assert_eq!(order, ["b_free", "z_first", "m_mid", "a_last"]);
}

#[test]
fn reports_all_binding_errors_at_once() {
    let mut wf = workflow(vec![
        ("unknown", node("test.does_not_exist", vec![])),
        ("unbound", node("test.add", vec![])),
        (
            "wrong_const",
            node("test.add", vec![("a", Binding::Const(Literal::Bool(true)))]),
        ),
        (
            "extra_port",
            node("test.add", vec![("a", constant(1)), ("nope", constant(1))]),
        ),
        (
            "ghost_source",
            node("test.add", vec![("a", connect("nobody", "sum"))]),
        ),
        (
            "ghost_port",
            node("test.add", vec![("a", connect("unbound", "nope"))]),
        ),
        (
            "ghost_input",
            node(
                "test.add",
                vec![("a", Binding::Input(InterfaceId::from_static("missing")))],
            ),
        ),
        // float output into an int input: no implicit narrowing exists.
        ("half", node("test.half", vec![("x", constant(4))])),
        (
            "narrowing",
            node("test.add", vec![("a", connect("half", "y"))]),
        ),
    ]);
    publish(&mut wf, "bad_type", core_types::BOOL, "half", "y");
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    let mut found = codes(&result.diagnostics);
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "missing-input",
            "type-mismatch",
            "type-mismatch",
            "type-mismatch",
            "unknown-input-port",
            "unknown-node-type",
            "unknown-output-port",
            "unknown-source-node",
            "unknown-workflow-input",
        ]
    );
    let missing = result
        .diagnostics
        .iter()
        .find(|d| d.code == "missing-input")
        .unwrap();
    assert_eq!(missing.location.node.as_ref().unwrap().as_str(), "unbound");
    assert_eq!(missing.location.port.as_ref().unwrap().as_str(), "a");
}

#[test]
fn detects_cycles_and_names_only_their_members() {
    let workflow = workflow(vec![
        ("a", node("test.add", vec![("a", connect("b", "sum"))])),
        ("b", node("test.add", vec![("a", connect("a", "sum"))])),
        (
            "downstream",
            node("test.add", vec![("a", connect("b", "sum"))]),
        ),
        (
            "selfish",
            node("test.add", vec![("a", connect("selfish", "sum"))]),
        ),
        ("fine", node("test.add", vec![("a", constant(1))])),
    ]);
    let result = compile(&workflow, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["cycle"]);
    let message = &result.diagnostics[0].message;
    assert!(message.contains("`a`, `b`, `selfish`"), "{message}");
    assert!(!message.contains("downstream"), "{message}");
}

#[test]
fn version_mismatch_is_a_warning_not_an_error() {
    let mut instance = node("test.add", vec![("a", constant(1))]);
    if let ov_engine::NodeKind::Node { type_version, .. } = &mut instance.kind {
        *type_version = 7;
    }
    let result = compile(&workflow(vec![("n", instance)]), &registry());
    assert!(result.plan.is_some());
    assert_eq!(codes(&result.diagnostics), ["node-version-mismatch"]);
}

// ---------------------------------------------------------------- execute

#[test]
fn executes_with_defaults_constants_and_implicit_conversion() {
    // (5 + default 1) = 6 as int -> implicit int->float -> half = 3.0
    let mut wf = workflow(vec![
        ("sum", node("test.add", vec![("a", constant(5))])),
        (
            "half",
            node("test.half", vec![("x", connect("sum", "sum"))]),
        ),
    ]);
    publish(&mut wf, "result", core_types::FLOAT, "half", "y");
    // Publishing an int output as float also converts.
    publish(&mut wf, "sum_as_float", core_types::FLOAT, "sum", "sum");
    let report = executor(&wf).run(&no_inputs(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert!(matches!(output(&report, "result"), Value::Float(v) if v == 3.0));
    assert!(matches!(output(&report, "sum_as_float"), Value::Float(v) if v == 6.0));
    assert_eq!(report.nodes.len(), 2);
    assert!(report.nodes.iter().all(|n| n.status == NodeStatus::Ok));
    assert!(report.total_duration >= report.node_duration());
}

#[test]
fn workflow_inputs_use_defaults_and_are_type_checked() {
    let mut wf = workflow(vec![(
        "sum",
        node(
            "test.add",
            vec![
                ("a", Binding::Input(InterfaceId::from_static("x"))),
                ("b", Binding::Input(InterfaceId::from_static("y"))),
            ],
        ),
    )]);
    let input = |default| WorkflowInput {
        ty: core_types::INT.into(),
        description: String::new(),
        default,
    };
    wf.inputs.insert(InterfaceId::from_static("x"), input(None));
    wf.inputs
        .insert(InterfaceId::from_static("y"), input(Some(Literal::Int(10))));
    publish(&mut wf, "sum", core_types::INT, "sum", "sum");
    let mut executor = executor(&wf);
    let x = InterfaceId::from_static("x");

    let mut inputs = BTreeMap::new();
    inputs.insert(x.clone(), Value::Int(5));
    let report = executor.run(&inputs, &RunOptions::default());
    assert!(matches!(output(&report, "sum"), Value::Int(15)));

    // Missing required input: nothing runs, outputs are invalid.
    let report = executor.run(&no_inputs(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(codes(&report.diagnostics), ["missing-workflow-input"]);
    assert_eq!(report.nodes[0].status, NodeStatus::Skipped);
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("sum")].validity,
        Validity::Invalid { .. }
    ));

    // Wrong type and undeclared input are both reported.
    inputs.insert(x, Value::from("five"));
    inputs.insert(InterfaceId::from_static("bogus"), Value::Int(1));
    let report = executor.run(&inputs, &RunOptions::default());
    let mut found = codes(&report.diagnostics);
    found.sort_unstable();
    assert_eq!(found, ["type-mismatch", "unknown-workflow-input"]);
}

#[test]
fn failure_skips_dependents_but_not_independent_nodes() {
    let mut wf = workflow(vec![
        ("boom", node("test.fail", vec![])),
        (
            "after",
            node("test.add", vec![("a", connect("boom", "out"))]),
        ),
        (
            "later",
            node("test.add", vec![("a", connect("after", "sum"))]),
        ),
        ("separate", node("test.add", vec![("a", constant(2))])),
    ]);
    publish(&mut wf, "broken", core_types::INT, "later", "sum");
    publish(&mut wf, "intact", core_types::INT, "separate", "sum");
    let report = executor(&wf).run(&no_inputs(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let status = |id: &str| {
        report
            .nodes
            .iter()
            .find(|n| n.node.as_str() == id)
            .unwrap()
            .status
    };
    assert_eq!(status("boom"), NodeStatus::Failed);
    assert_eq!(status("after"), NodeStatus::Skipped);
    assert_eq!(status("later"), NodeStatus::Skipped);
    assert_eq!(status("separate"), NodeStatus::Ok);
    let boom = report
        .nodes
        .iter()
        .find(|n| n.node.as_str() == "boom")
        .unwrap();
    assert_eq!(boom.error.as_ref().unwrap().message, "deliberate failure");
    assert!(matches!(output(&report, "intact"), Value::Int(3)));
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("broken")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn nodes_violating_their_output_contract_fail() {
    for ty in ["test.lazy", "test.liar"] {
        let report = executor(&workflow(vec![("n", node(ty, vec![]))]))
            .run(&no_inputs(), &RunOptions::default());
        assert_eq!(report.status, RunStatus::Failed, "{ty}");
        assert_eq!(
            report.nodes[0].error.as_ref().unwrap().kind,
            ov_core::NodeErrorKind::Internal,
            "{ty}"
        );
    }
}

#[test]
fn cancellation_skips_remaining_nodes() {
    let mut wf = workflow(vec![("n", node("test.add", vec![("a", constant(1))]))]);
    publish(&mut wf, "sum", core_types::INT, "n", "sum");
    let options = RunOptions::default();
    options.cancel.cancel();
    let report = executor(&wf).run(&no_inputs(), &options);
    assert_eq!(report.status, RunStatus::Cancelled);
    assert_eq!(report.nodes[0].status, NodeStatus::Skipped);
}

/// A panic in a node is a failure of that node, not of the host: the run is
/// reported as failed, independent nodes still execute, and the instance —
/// whose state the panic left undefined — is replaced by a fresh one.
#[test]
fn a_panicking_node_fails_its_run_and_is_replaced() {
    let mut wf = workflow(vec![
        (
            "fragile",
            node(
                "test.fragile",
                vec![("trip", Binding::Input(InterfaceId::from_static("trip")))],
            ),
        ),
        (
            "after",
            node("test.add", vec![("a", connect("fragile", "count"))]),
        ),
        ("separate", node("test.add", vec![("a", constant(2))])),
    ]);
    wf.inputs.insert(
        InterfaceId::from_static("trip"),
        WorkflowInput {
            ty: core_types::INT.into(),
            description: String::new(),
            default: Some(Literal::Int(0)),
        },
    );
    publish(&mut wf, "count", core_types::INT, "fragile", "count");
    publish(&mut wf, "intact", core_types::INT, "separate", "sum");
    let mut executor = executor(&wf);
    let trip = |value: i64| -> BTreeMap<InterfaceId, Value> {
        [(InterfaceId::from_static("trip"), Value::Int(value))].into()
    };

    let first = executor.run(&trip(0), &RunOptions::default());
    assert!(matches!(output(&first, "count"), Value::Int(1)));
    let second = executor.run(&trip(0), &RunOptions::default());
    assert!(matches!(output(&second, "count"), Value::Int(2)));

    let failed = executor.run(&trip(1), &RunOptions::default());
    assert_eq!(failed.status, RunStatus::Failed);
    let find = |id: &str| failed.nodes.iter().find(|n| n.node.as_str() == id).unwrap();
    assert_eq!(find("fragile").status, NodeStatus::Failed);
    let error = find("fragile").error.as_ref().unwrap();
    assert_eq!(error.kind, ov_core::NodeErrorKind::Internal);
    assert_eq!(error.message, "the node panicked: tripped");
    assert_eq!(find("after").status, NodeStatus::Skipped);
    assert_eq!(find("separate").status, NodeStatus::Ok);
    assert!(matches!(output(&failed, "intact"), Value::Int(3)));
    assert!(matches!(
        failed.outputs[&InterfaceId::from_static("count")].validity,
        Validity::Invalid { .. }
    ));

    // The executor is still usable, with a fresh instance of the node.
    let again = executor.run(&trip(0), &RunOptions::default());
    assert_eq!(again.status, RunStatus::Completed);
    assert!(matches!(output(&again, "count"), Value::Int(1)));
}

#[test]
fn stateful_nodes_keep_state_between_runs_until_reset() {
    let mut wf = workflow(vec![("c", node("test.counter", vec![]))]);
    publish(&mut wf, "count", core_types::INT, "c", "count");
    let mut executor = executor(&wf);
    let run = |executor: &mut Executor| match output(
        &executor.run(&no_inputs(), &RunOptions::default()),
        "count",
    ) {
        Value::Int(v) => v,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(run(&mut executor), 1);
    assert_eq!(run(&mut executor), 2);
    executor.reset();
    assert_eq!(run(&mut executor), 1);
}

#[test]
fn extension_defined_types_flow_between_nodes_and_are_type_checked() {
    let mut wf = workflow(vec![
        (
            "make",
            node(
                "test.make_token",
                vec![("text", Binding::Const(Literal::String("hello".into())))],
            ),
        ),
        (
            "len",
            node("test.token_len", vec![("token", connect("make", "token"))]),
        ),
    ]);
    publish(&mut wf, "len", core_types::INT, "len", "len");
    publish(&mut wf, "token", TOKEN, "make", "token");
    let report = executor(&wf).run(&no_inputs(), &RunOptions::default());
    assert!(matches!(output(&report, "len"), Value::Int(5)));
    assert_eq!(output(&report, "token").value_type(), TOKEN);

    // A token cannot be connected to an int input.
    let bad = workflow(vec![
        (
            "make",
            node(
                "test.make_token",
                vec![("text", Binding::Const(Literal::String("x".into())))],
            ),
        ),
        (
            "sum",
            node("test.add", vec![("a", connect("make", "token"))]),
        ),
    ]);
    assert_eq!(
        codes(&compile(&bad, &registry()).diagnostics),
        ["type-mismatch"]
    );
}

#[test]
fn a_saved_workflow_reloads_and_executes_identically() {
    let mut wf = workflow(vec![("sum", node("test.add", vec![("a", constant(41))]))]);
    publish(&mut wf, "sum", core_types::INT, "sum", "sum");
    let dir = std::env::temp_dir().join(format!("ov-engine-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("roundtrip.ovflow.json");
    wf.save(&path).unwrap();
    let reloaded = Workflow::load(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(reloaded, wf);
    let report = executor(&reloaded).run(&no_inputs(), &RunOptions::default());
    assert!(matches!(output(&report, "sum"), Value::Int(42)));
}

// ------------------------------------------------------------------ bench

#[test]
fn benchmark_measures_every_node_and_refuses_failing_workflows() {
    let mut wf = workflow(vec![
        ("a", node("test.add", vec![("a", constant(1))])),
        ("b", node("test.add", vec![("a", connect("a", "sum"))])),
    ]);
    publish(&mut wf, "sum", core_types::INT, "b", "sum");
    let options = BenchOptions {
        warmup: 2,
        iterations: 25,
    };
    let report = run_benchmark(
        &mut executor(&wf),
        &no_inputs(),
        &RunOptions::default(),
        options,
    )
    .unwrap();
    assert_eq!(report.total.samples, 25);
    assert_eq!(report.nodes.len(), 2);
    assert!(report.nodes.iter().all(|n| n.stats.samples == 25));
    assert!(report.total.min_ns <= report.total.median_ns);
    assert!(report.total.median_ns <= report.total.max_ns);

    let failing = workflow(vec![("boom", node("test.fail", vec![]))]);
    assert!(
        run_benchmark(
            &mut executor(&failing),
            &no_inputs(),
            &RunOptions::default(),
            options
        )
        .is_err()
    );
}

// --------------------------------------------------------------- observer

#[test]
fn observer_sees_intermediate_values_of_executed_nodes_only() {
    struct Collect(Vec<(String, Vec<(String, String)>)>);
    impl ov_engine::RunObserver for Collect {
        fn node_finished(&mut self, report: &ov_engine::NodeReport, outputs: &[(&PortId, &Value)]) {
            let values = outputs
                .iter()
                .map(|(port, value)| (port.to_string(), value.to_string()))
                .collect();
            self.0.push((report.node.to_string(), values));
        }
    }
    // `sum` is not published anywhere, yet the observer receives its value.
    let wf = workflow(vec![
        ("boom", node("test.fail", vec![])),
        (
            "skipped",
            node("test.add", vec![("a", connect("boom", "out"))]),
        ),
        ("sum", node("test.add", vec![("a", constant(4))])),
    ]);
    let mut seen = Collect(Vec::new());
    executor(&wf).run_observed(&no_inputs(), &RunOptions::default(), &mut seen);
    // They depend on nothing of each other: either may finish first.
    seen.0.sort();
    assert_eq!(
        seen.0,
        vec![
            ("boom".to_owned(), vec![]),
            ("sum".to_owned(), vec![("sum".to_owned(), "5".to_owned())]),
        ]
    );
}

// ------------------------------------------------------------- migration

/// The workflow file exactly as Milestone 1 committed it (format version 1).
const MILESTONE_1_WORKFLOW: &str = include_str!("data/milestone-1/foreground_ratio.ovflow.json");

#[test]
fn a_milestone_1_file_is_migrated_without_losing_anything() {
    let (workflow, migration) = Workflow::from_json_migrating(MILESTONE_1_WORKFLOW).unwrap();
    assert_eq!(
        migration,
        Some(ov_engine::Migration {
            from: 1,
            to: ov_engine::WORKFLOW_FORMAT_VERSION
        })
    );

    // Every node, binding, input and output of the original is still there:
    // apart from the version number the migrated document is the original.
    let original: serde_json::Value = serde_json::from_str(MILESTONE_1_WORKFLOW).unwrap();
    let mut migrated: serde_json::Value =
        serde_json::from_str(&workflow.to_json().unwrap()).unwrap();
    assert_eq!(migrated["format_version"], workflow.written_version());
    migrated["format_version"] = original["format_version"].clone();
    assert_eq!(migrated, original);

    // The example committed in the current format is that migration.
    let current = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/foreground-ratio/foreground_ratio.ovflow.json"),
    )
    .unwrap();
    // It also records the extensions its node types come from, which a
    // migration cannot know (it has no registry).
    let mut committed = Workflow::from_json(&current).unwrap();
    assert!(committed.requires.contains_key("openvision.std"));
    committed.requires.clear();
    assert_eq!(workflow.to_json().unwrap(), committed.to_json().unwrap());

    // A current file is not reported as migrated.
    let (_, none) = Workflow::from_json_migrating(&current).unwrap();
    assert_eq!(none, None);
}

#[test]
fn files_outside_the_supported_version_range_are_refused_with_a_reason() {
    let newer = MILESTONE_1_WORKFLOW.replacen(
        "\"format_version\": 1",
        &format!(
            "\"format_version\": {}",
            ov_engine::WORKFLOW_FORMAT_VERSION + 1
        ),
        1,
    );
    let error = Workflow::from_json(&newer).unwrap_err().to_string();
    assert!(error.contains("is not supported"), "{error}");

    let ancient =
        MILESTONE_1_WORKFLOW.replacen("\"format_version\": 1", "\"format_version\": 0", 1);
    assert!(Workflow::from_json(&ancient).is_err());
}

#[test]
fn the_backup_of_a_migrated_file_is_named_after_its_version() {
    let path = std::path::Path::new("project").join("part.ovflow.json");
    assert_eq!(
        ov_engine::backup_path(&path, 1),
        std::path::Path::new("project").join("part.ovflow.json.v1.bak")
    );
}

#[test]
fn a_node_error_code_survives_a_subgraph_call_and_can_be_expected_by_a_test() {
    let wf = structured::workflow(serde_json::json!({
        "inputs": {"x": {"type": "core.int"}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "call", "port": "y"}}},
        "subgraphs": {"check": {
            "inputs": {"x": {"type": "core.int"}},
            "outputs": {"y": {"type": "core.int", "source": {"node": "positive", "port": "x"}}},
            "nodes": {"positive": {"type": "test.positive", "type_version": 1,
                                   "inputs": {"x": {"input": "x"}}}}
        }},
        "nodes": {"call": {"call": "check", "inputs": {"x": {"input": "x"}}}}
    }));
    let report = structured::run(&wf, &[("x", Value::Int(-3))]);
    let error = structured::node_report(&report, "call")
        .error
        .clone()
        .unwrap();
    assert_eq!(error.kind, ov_core::NodeErrorKind::Processing);
    assert_eq!(error.code.as_deref(), Some("negative"));
    assert_eq!(error.path_text(), "check/positive");
    // Serialized with the error, omitted when absent.
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["code"], "negative");
    assert!(
        serde_json::to_value(NodeError::processing("x"))
            .unwrap()
            .get("code")
            .is_none()
    );

    // A test case can require the code.
    let dir = std::env::temp_dir().join(format!("ov-engine-codes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("w.ovflow.json"), wf.to_json().unwrap()).unwrap();
    let suite = dir.join("w.ovtest.json");
    std::fs::write(
        &suite,
        r#"{"format": "openvision.test", "format_version": 1, "workflow": "w.ovflow.json",
            "cases": [
              {"name": "coded", "inputs": {"x": -1}, "status": "failed", "error_code": "negative"},
              {"name": "other code", "inputs": {"x": -1}, "status": "failed", "error_code": "frame-mismatch"}
            ]}"#,
    )
    .unwrap();
    let result = ov_engine::run_suite(&suite, &structured::registry()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(result.cases[0].passed, "{:?}", result.cases[0].failures);
    assert!(!result.cases[1].passed);
    assert!(
        result.cases[1].failures[0].contains("codes were [negative]"),
        "{:?}",
        result.cases[1].failures
    );
}

#[test]
fn values_of_nested_runs_are_kept_on_request_and_bounded_like_the_report() {
    let wf = structured::workflow(serde_json::json!({
        "inputs": {"x": {"type": "core.int"}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "call", "port": "y"}}},
        "subgraphs": {"check": {
            "inputs": {"x": {"type": "core.int"}},
            "outputs": {"y": {"type": "core.int", "source": {"node": "positive", "port": "x"}}},
            "nodes": {"positive": {"type": "test.positive", "type_version": 1,
                                   "inputs": {"x": {"input": "x"}}}}
        }},
        "nodes": {"call": {"call": "check", "inputs": {"x": {"input": "x"}}}}
    }));
    let registry = structured::registry();
    let mut executor = structured::executor(&wf, &registry);
    let inputs = structured::inputs(&[("x", Value::Int(4))]);

    // Off by default: nothing beyond the report.
    let report = executor.run(&inputs, &RunOptions::default());
    let call = structured::node_report(&report, "call");
    assert!(call.values.is_empty());
    assert!(call.nested[0].nodes[0].values.is_empty());

    let mut options = RunOptions::default();
    options.trace.keep_nested_values = true;
    let report = executor.run(&inputs, &options);
    let call = structured::node_report(&report, "call");
    assert!(
        call.values.is_empty(),
        "top-level values go to the observer"
    );
    let inner = &call.nested[0].nodes[0];
    assert_eq!(inner.values.len(), 1);
    assert_eq!(inner.values[0].0.as_str(), "x");
    assert!(matches!(inner.values[0].1, Value::Int(4)));
    // Never serialized.
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("\"values\""), "{json}");

    // A run the report does not keep keeps no values either.
    options.trace.level = ov_engine::TraceLevel::Minimal;
    let report = executor.run(&inputs, &options);
    assert!(report.nodes.iter().all(|node| node.nested.is_empty()));
}

/// An extension that knows a node type it cannot provide in this build.
struct GpuExtension;

impl Extension for GpuExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.gpu"),
            name: "GPU test nodes".into(),
            version: Version::new(1, 0, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.declare_capability(
            ov_core::ExtensionCapability::unavailable("cuda", "CUDA", "no CUDA device")
                .with_node_types([NodeTypeId::from_static("test.gpu.blur")]),
        );
        Ok(())
    }
}

/// A node whose type nobody registers is reported with what is missing:
/// an extension that is not installed (from the workflow's `requires`), a
/// capability a loaded extension lacks, or nothing known. The workflow is
/// not changed, and a save records the requirements it cannot check as it
/// read them.
#[test]
fn missing_node_types_name_the_extension_or_capability_they_need() {
    let text = r#"{
      "format": "openvision.workflow",
      "format_version": 5,
      "name": "Needs more",
      "nodes": {
        "blobs": { "type": "acme.vision.blobs", "type_version": 3, "inputs": { "min_area": { "const": 12 } } },
        "blur": { "type": "test.gpu.blur", "type_version": 1 },
        "gone": { "type": "test.retired", "type_version": 1 },
        "nowhere": { "type": "other.thing", "type_version": 1 },
        "sum": { "type": "test.add", "type_version": 1, "inputs": { "a": { "const": 1 }, "b": { "connection": { "node": "blobs", "port": "count" } } } }
      },
      "requires": {
        "acme.vision": { "version": "2.1.0", "node_types": ["acme.vision.blobs"] },
        "test.engine": { "version": "0.0.9", "node_types": ["test.add", "test.retired"] }
      }
    }"#;
    let workflow = Workflow::from_json(text).unwrap();
    let mut registry = registry();
    registry.load(&GpuExtension).unwrap();
    let result = compile(&workflow, &registry);
    assert!(result.plan.is_none());
    let at = |node: &str| {
        result
            .diagnostics
            .iter()
            .find(|d| d.location.node.as_ref().map(|n| n.as_str()) == Some(node))
            .unwrap()
    };
    let blobs = at("blobs");
    assert_eq!(blobs.code, "extension-missing", "{blobs}");
    let missing = blobs.missing.as_ref().unwrap();
    assert_eq!(missing.extension.as_ref().unwrap().as_str(), "acme.vision");
    assert_eq!(missing.recorded_version.as_deref(), Some("2.1.0"));
    assert_eq!(missing.node_type.as_str(), "acme.vision.blobs");

    let blur = at("blur");
    assert_eq!(blur.code, "capability-unavailable", "{blur}");
    let missing = blur.missing.as_ref().unwrap();
    assert_eq!(missing.capability.as_deref(), Some("cuda"));
    assert_eq!(missing.reason.as_deref(), Some("no CUDA device"));
    assert_eq!(missing.extension.as_ref().unwrap().as_str(), "test.gpu");

    let gone = at("gone");
    assert_eq!(gone.code, "unknown-node-type");
    assert_eq!(
        gone.missing
            .as_ref()
            .unwrap()
            .extension
            .as_ref()
            .unwrap()
            .as_str(),
        "test.engine"
    );
    assert!(gone.message.contains("0.0.9"), "{gone}");
    let nowhere = at("nowhere");
    assert_eq!(nowhere.code, "unknown-node-type");
    assert!(nowhere.missing.is_none());

    // The record: registered node types at the extension's current version,
    // the others as they were read; nothing about types nobody knows.
    let requires = ov_engine::requirements::requirements(&workflow, &registry);
    let names: Vec<&str> = requires.keys().map(|k| k.as_str()).collect();
    assert_eq!(names, ["acme.vision", "test.engine"]);
    assert_eq!(requires["acme.vision"].version, "2.1.0");
    assert_eq!(requires["test.engine"].version, "0.1.0");
    let types: Vec<&str> = requires["test.engine"]
        .node_types
        .iter()
        .map(|t| t.as_str())
        .collect();
    assert_eq!(types, ["test.add", "test.retired"]);
    // The content hash ignores the record: it is derived.
    let mut bare = workflow.clone();
    bare.requires.clear();
    assert_eq!(
        ov_engine::content_hash(&bare).unwrap(),
        ov_engine::content_hash(&workflow).unwrap()
    );
}

struct RangedExtension;

impl Extension for RangedExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.ranged"),
            name: "Ranged inputs".into(),
            version: Version::new(1, 0, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.ranged.scale"), "Scale")
                .with_description("Multiplies by a factor between 0 and 10.")
                .with_input(
                    InputDefinition::new(PortId::from_static("x"), "X", core_types::FLOAT)
                        .with_description("The value."),
                )
                .with_input(
                    InputDefinition::new(PortId::from_static("factor"), "Factor", core_types::INT)
                        .with_default(Literal::Int(2))
                        .with_range(Some(0.0), Some(10.0))
                        .advanced()
                        .with_description("At most 10."),
                )
                .with_output(OutputDefinition::new(
                    PortId::from_static("y"),
                    "Y",
                    core_types::FLOAT,
                )),
            stateless(|ctx| {
                let x: f64 = ctx.input("x")?;
                let factor: i64 = ctx.input("factor")?;
                ctx.set_output("y", x * factor as f64)
            }),
        );
        Ok(())
    }
}

/// A constant outside an input's declared range is an error of the
/// workflow, located at the node, with a stable code; the range and the
/// advanced flag are part of the catalog's description of the input.
#[test]
fn constants_outside_an_inputs_range_are_refused_before_running() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&RangedExtension).unwrap();
    let definition = registry
        .node(&NodeTypeId::from_static("test.ranged.scale"))
        .unwrap();
    let factor = &definition.definition.inputs[1];
    assert!(factor.advanced);
    let described = serde_json::to_value(factor).unwrap();
    assert_eq!(described["range"]["max"], 10.0);
    assert_eq!(described["advanced"], true);
    // Not advanced, no range: nothing is written.
    let x = serde_json::to_value(&definition.definition.inputs[0]).unwrap();
    assert!(x.get("advanced").is_none() && x.get("range").is_none());

    let workflow = |factor: i64| {
        Workflow::from_json(&format!(
            r#"{{ "format": "openvision.workflow", "format_version": 5, "name": "Ranged",
                 "nodes": {{ "s": {{ "type": "test.ranged.scale", "type_version": 1,
                   "inputs": {{ "x": {{ "const": 1.5 }}, "factor": {{ "const": {factor} }} }} }} }} }}"#
        ))
        .unwrap()
    };
    let result = compile(&workflow(11), &registry);
    assert!(result.plan.is_none());
    let error = &result.diagnostics[0];
    assert_eq!(error.code, "value-out-of-range", "{error}");
    assert_eq!(error.location.node.as_ref().unwrap().as_str(), "s");
    assert!(error.message.contains("between 0 and 10"), "{error}");
    let result = compile(&workflow(10), &registry);
    assert!(result.plan.is_some(), "{:?}", result.diagnostics);
}

// ----- persistent resources (ADR 0042) --------------------------------------

mod resource_files {
    use std::any::Any;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use ov_core::{
        CustomValue, Extension, ExtensionId, ExtensionManifest, Registrar, Registry, RegistryError,
        ResourceCodec, ResourceError, ResourceFile, ResourceFormatDefinition, ResourceSummary,
        SDK_VERSION, Type, TypeDefinition, TypeId, Value, Version,
    };
    use ov_engine::{Overwrite, export_resource, import_resource, inspect_resource};

    const NOTE: TypeId = TypeId::from_static("test.note");

    #[derive(Debug)]
    struct Note(String);

    impl CustomValue for Note {
        fn value_type(&self) -> Type {
            NOTE.into()
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// How the codec misbehaves, to check what the engine does about it.
    #[derive(Clone, Copy, PartialEq)]
    enum Flaw {
        None,
        /// Names a companion file outside the folder.
        Escapes,
        /// Reads back something else than it wrote.
        Forgets,
    }

    struct NoteCodec(Flaw);

    fn text(value: &Value) -> String {
        value
            .downcast_ref::<Note>()
            .map(|n| n.0.clone())
            .unwrap_or_default()
    }

    impl ResourceCodec for NoteCodec {
        fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
            let companion = if self.0 == Flaw::Escapes {
                format!("../{stem}.bin")
            } else {
                format!("{stem}.bin")
            };
            Ok(vec![
                ResourceFile {
                    name: format!("{stem}.note.json"),
                    bytes: format!(r#"{{"version": 1, "body": "{companion}"}}"#).into_bytes(),
                },
                ResourceFile {
                    name: companion,
                    bytes: text(value).into_bytes(),
                },
            ])
        }
        fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
            let doc: serde_json::Value = serde_json::from_slice(main)
                .map_err(|e| ResourceError::new("invalid-note", e.to_string()))?;
            Ok(doc["version"].as_u64().unwrap_or(0) as u32)
        }
        fn decode(
            &self,
            main: &[u8],
            companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
        ) -> Result<Value, ResourceError> {
            let doc: serde_json::Value = serde_json::from_slice(main)
                .map_err(|e| ResourceError::new("invalid-note", e.to_string()))?;
            let body = companion(doc["body"].as_str().unwrap_or_default())?;
            let mut text = String::from_utf8(body)
                .map_err(|e| ResourceError::new("invalid-note", e.to_string()))?;
            if self.0 == Flaw::Forgets {
                text.push('!');
            }
            Ok(Value::custom(Note(text)))
        }
        fn summarize(&self, value: &Value) -> ResourceSummary {
            ResourceSummary {
                tables: Vec::new(),
                name: Some("note".into()),
                checksum: Some(text(value)),
                details: Default::default(),
            }
        }
    }

    /// Creates a note from a text file; `append` names a file beside it
    /// whose text is added, `panic` makes it panic.
    struct NoteSource;

    impl ov_core::ResourceSource for NoteSource {
        fn create(&self, request: &mut ov_core::SourceRequest<'_>) -> Result<Value, ResourceError> {
            if request.options.get("panic").is_some() {
                panic!("a source with a bug");
            }
            let mut text = String::from_utf8(request.bytes.clone())
                .map_err(|e| ResourceError::new("invalid-note", e.to_string()))?;
            if let Some(other) = request.options.get("append").and_then(|v| v.as_str()) {
                let more = (request.companion)(other)?;
                text.push_str(&String::from_utf8_lossy(&more));
            }
            Ok(Value::custom(Note(text)))
        }

        /// Adds the note's length to an input; a note reading `panic`
        /// panics.
        fn starter(
            &self,
            request: &ov_core::StarterRequest<'_>,
        ) -> Option<Result<serde_json::Value, ResourceError>> {
            let note = request.value.downcast_ref::<Note>()?;
            if note.0 == "panic" {
                panic!("a starter with a bug");
            }
            Some(Ok(serde_json::json!({
                "format": "openvision.workflow",
                "format_version": 5,
                "name": "Try a note",
                "description": format!("Uses {}.", request.path),
                "inputs": {"n": {"type": "core.int", "default": 1}},
                "outputs": {"sum": {"source": {"node": "add", "port": "sum"}}},
                "nodes": {"add": {"type": "test.add", "type_version": 1, "inputs": {
                    "a": {"input": "n"}, "b": {"const": note.0.len() as i64}
                }}}
            })))
        }
    }

    struct Notes {
        flaw: Flaw,
        max_bytes: u64,
        /// A type of another extension instead of its own.
        foreign: bool,
    }

    impl Extension for Notes {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.notes"),
                name: "Notes".into(),
                version: Version::new(0, 1, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: "Saves notes as files.".into(),
            }
        }
        fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
            r.register_type(TypeDefinition::new(
                NOTE,
                "Note",
                "A text kept in two files.",
            ));
            let ty = if self.foreign {
                TypeId::from_static("core.int")
            } else {
                NOTE
            };
            r.register_resource_format(
                ResourceFormatDefinition::new(
                    ty,
                    "test.note",
                    1,
                    ".note.json",
                    "A note: a JSON file and its body.",
                    Arc::new(NoteCodec(self.flaw)),
                )
                .with_max_bytes(self.max_bytes)
                .with_source(
                    ov_core::ResourceSourceDescription {
                        suffixes: vec![".txt".into()],
                        description: "A text file.".into(),
                        options: serde_json::json!({"type": "object"}),
                        presets: vec![ov_core::SourcePreset::new(
                            "appended",
                            "Appended",
                            "Appends more.dat.",
                            serde_json::json!({"append": "more.dat"}),
                        )],
                    },
                    Arc::new(NoteSource),
                ),
            );
            Ok(())
        }
    }

    fn registry(flaw: Flaw, max_bytes: u64) -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&Notes {
                flaw,
                max_bytes,
                foreign: false,
            })
            .unwrap();
        registry
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ov-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// ADR 0057: a resource is created from a source file of another kind
    /// by the format's source; the host reads the source and what it names
    /// within the size bound and beside it, contains a panic, and saves the
    /// value like an export. A preview writes nothing.
    #[test]
    fn a_starter_workflow_is_written_typed_and_contained() {
        use ov_engine::{create_resource, create_starter};
        let mut with_nodes = registry(Flaw::None, 1 << 20);
        with_nodes.load(&super::TestExtension).unwrap();
        let dir = folder("resource-starter");
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("hello.txt"), "hello").unwrap();
        let note = dir.join("notes").join("hello.note.json");
        create_resource(
            &with_nodes,
            &dir.join("hello.txt"),
            &serde_json::json!({}),
            &note,
            Overwrite::Refuse,
        )
        .unwrap();
        let to = dir.join("try.ovflow.json");
        create_starter(&with_nodes, &note, &to, Overwrite::Refuse).unwrap();
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&to).unwrap()).unwrap();
        // The host typed the output from the node and named the resource
        // relative to the workflow.
        assert_eq!(written["outputs"]["sum"]["type"], "core.int");
        assert_eq!(written["description"], "Uses notes/hello.note.json.");
        assert_eq!(written["nodes"]["add"]["inputs"]["b"]["const"], 5);
        let again = create_starter(&with_nodes, &note, &to, Overwrite::Refuse).unwrap_err();
        assert_eq!(again.code, "workflow-exists");
        create_starter(&with_nodes, &note, &to, Overwrite::Replace).unwrap();
        // Without the node the starter uses, it does not compile.
        let bare = registry(Flaw::None, 1 << 20);
        let e = create_starter(
            &bare,
            &note,
            &dir.join("bare.ovflow.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
        assert!(e.code == "invalid-starter", "{e:?}");
        // A panicking starter is contained.
        std::fs::write(dir.join("panic.txt"), "panic").unwrap();
        let bad = dir.join("notes").join("panic.note.json");
        create_resource(
            &with_nodes,
            &dir.join("panic.txt"),
            &serde_json::json!({}),
            &bad,
            Overwrite::Refuse,
        )
        .unwrap();
        let e = create_starter(
            &with_nodes,
            &bad,
            &dir.join("panic.ovflow.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
        assert_eq!(e.code, "extension-panicked");
        assert!(!dir.join("panic.ovflow.json").exists());
    }

    #[test]
    fn a_resource_is_created_from_a_source_file() {
        use ov_engine::{create_resource, preview_resource};
        let registry = registry(Flaw::None, 64);
        let dir = folder("resource-create");
        std::fs::write(dir.join("hello.txt"), "hello").unwrap();
        std::fs::write(dir.join("more.dat"), " world").unwrap();
        let options = serde_json::json!({"append": "more.dat"});
        let summary =
            preview_resource(&registry, "test.note", &dir.join("hello.txt"), &options).unwrap();
        assert_eq!(summary.checksum.as_deref(), Some("hello world"));
        assert_eq!(files_in(&dir), ["hello.txt", "more.dat"]);
        let main = dir.join("greeting.note.json");
        let info = create_resource(
            &registry,
            &dir.join("hello.txt"),
            &options,
            &main,
            Overwrite::Refuse,
        )
        .unwrap();
        assert_eq!(info.summary.checksum.as_deref(), Some("hello world"));
        let (value, _) = import_resource(&registry, &main).unwrap();
        assert_eq!(text(&value), "hello world");
        let code = |options: serde_json::Value, source: &str| {
            create_resource(
                &registry,
                &dir.join(source),
                &options,
                &dir.join("other.note.json"),
                Overwrite::Refuse,
            )
            .unwrap_err()
            .code
        };
        assert_eq!(
            code(serde_json::json!({"append": "../x"}), "hello.txt"),
            "invalid-resource-name"
        );
        assert_eq!(
            code(serde_json::json!({"append": "none.dat"}), "hello.txt"),
            "resource-not-found"
        );
        assert_eq!(
            code(serde_json::json!({"panic": true}), "hello.txt"),
            "extension-panicked"
        );
        assert_eq!(
            code(serde_json::json!([]), "hello.txt"),
            "invalid-resource-options"
        );
        assert_eq!(code(serde_json::json!({}), "more.dat"), "wrong-source-file");
        // The source and what it names count together against the bound.
        std::fs::write(dir.join("big.dat"), vec![b'x'; 60]).unwrap();
        assert_eq!(
            code(serde_json::json!({"append": "big.dat"}), "hello.txt"),
            "resource-too-large"
        );
        assert_eq!(
            create_resource(
                &registry,
                &dir.join("hello.txt"),
                &options,
                &main,
                Overwrite::Refuse
            )
            .unwrap_err()
            .code,
            "resource-exists"
        );
        assert_eq!(
            preview_resource(&registry, "test.unknown", &dir.join("hello.txt"), &options)
                .unwrap_err()
                .code,
            "unknown-resource-format"
        );
        assert_eq!(
            preview_resource(
                &registry,
                "openvision.tensor",
                &dir.join("hello.txt"),
                &options
            )
            .unwrap_err()
            .code,
            "no-resource-source"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_value_is_exported_with_its_companions_and_imported_again() {
        let registry = registry(Flaw::None, 1024);
        let dir = folder("resource-roundtrip");
        let note = Value::custom(Note("hello".into()));
        let main = dir.join("greeting.note.json");
        let info = export_resource(&registry, &note, &main, Overwrite::Refuse).unwrap();
        assert_eq!(info.files, vec![main.clone(), dir.join("greeting.bin")]);
        assert_eq!(files_in(&dir), ["greeting.bin", "greeting.note.json"]);
        assert_eq!(info.summary.checksum.as_deref(), Some("hello"));
        // Refused, then replaced on request; no temporary file remains.
        let other = Value::custom(Note("bye".into()));
        let refused = export_resource(&registry, &other, &main, Overwrite::Refuse).unwrap_err();
        assert_eq!(refused.code, "resource-exists");
        export_resource(&registry, &other, &main, Overwrite::Replace).unwrap();
        assert_eq!(files_in(&dir), ["greeting.bin", "greeting.note.json"]);
        let (value, info) = import_resource(&registry, &main).unwrap();
        assert_eq!(text(&value), "bye");
        assert_eq!(info.bytes, std::fs::metadata(&main).unwrap().len() + 3);
        assert_eq!(
            inspect_resource(&registry, &main)
                .unwrap()
                .summary
                .checksum
                .as_deref(),
            Some("bye")
        );

        let wrong = export_resource(
            &registry,
            &note,
            &dir.join("greeting.txt"),
            Overwrite::Refuse,
        );
        assert_eq!(wrong.unwrap_err().code, "wrong-file-suffix");
        let missing = export_resource(
            &registry,
            &note,
            &dir.join("no").join("a.note.json"),
            Overwrite::Refuse,
        );
        assert_eq!(missing.unwrap_err().code, "destination-missing");
        let unknown = import_resource(&registry, &dir.join("greeting.bin"));
        assert_eq!(unknown.unwrap_err().code, "unknown-resource-format");
        let absent = import_resource(&registry, &dir.join("absent.note.json"));
        assert_eq!(absent.unwrap_err().code, "resource-not-found");
        let no_format = export_resource(&registry, &Value::Int(1), &main, Overwrite::Replace);
        assert_eq!(no_format.unwrap_err().code, "no-resource-format");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_format_may_not_do_is_refused_before_anything_is_written() {
        let dir = folder("resource-guards");
        let note = Value::custom(Note("x".repeat(100)));
        let escaping = registry(Flaw::Escapes, 1024);
        let error = export_resource(
            &escaping,
            &note,
            &dir.join("a.note.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
        assert_eq!(error.code, "invalid-resource-name");
        let small = registry(Flaw::None, 64);
        let error = export_resource(&small, &note, &dir.join("a.note.json"), Overwrite::Refuse)
            .unwrap_err();
        assert_eq!(error.code, "resource-too-large");
        assert!(files_in(&dir).is_empty(), "{:?}", files_in(&dir));
        // Written, but it does not read back as it was: not reported as saved.
        let forgetful = registry(Flaw::Forgets, 1024);
        let error = export_resource(
            &forgetful,
            &note,
            &dir.join("a.note.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
        assert_eq!(error.code, "verification-failed");
        // Reading is bounded too.
        std::fs::write(
            dir.join("big.note.json"),
            r#"{"version": 1, "body": "big.bin"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("big.bin"), vec![b'x'; 100]).unwrap();
        assert_eq!(
            import_resource(&small, &dir.join("big.note.json"))
                .unwrap_err()
                .code,
            "resource-too-large"
        );
        // And refuses a newer version than the format's.
        std::fs::write(
            dir.join("new.note.json"),
            r#"{"version": 2, "body": "big.bin"}"#,
        )
        .unwrap();
        let normal = registry(Flaw::None, 1024);
        assert_eq!(
            import_resource(&normal, &dir.join("new.note.json"))
                .unwrap_err()
                .code,
            "incompatible-resource-version"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_format_belongs_to_the_extension_of_its_type() {
        let mut registry = Registry::with_core().unwrap();
        let error = registry
            .load(&Notes {
                flaw: Flaw::None,
                max_bytes: 10,
                foreign: true,
            })
            .unwrap_err();
        assert!(error.to_string().contains("resource format"), "{error}");
        let registry = super::resource_files::registry(Flaw::None, 10);
        let described = registry.type_def(&NOTE).unwrap();
        assert_eq!(described.resource.as_ref().unwrap().suffix, ".note.json");
    }
}

// ----- diagnostic levels (ADR 0045) -----------------------------------------

/// Runs `workflow` (JSON) at `level`.
fn run_at(
    workflow: serde_json::Value,
    level: ov_core::DiagnosticLevel,
) -> ov_engine::ExecutionReport {
    let workflow = Workflow::from_json(&workflow.to_string()).unwrap();
    executor(&workflow).run(
        &no_inputs(),
        &RunOptions {
            diagnostics: level,
            ..RunOptions::default()
        },
    )
}

fn text(report: &ov_engine::ExecutionReport, id: &str) -> String {
    match output(report, id) {
        Value::String(s) => s.to_string(),
        other => panic!("{other:?}"),
    }
}

fn report_of<'a>(report: &'a ov_engine::ExecutionReport, node: &str) -> &'a ov_engine::NodeReport {
    report
        .nodes
        .iter()
        .find(|n| n.node.as_str() == node)
        .unwrap()
}

const DIAGNOSED: &str = "{\"type\": \"test.diagnosed\", \"type_version\": 1}";

fn diagnosed() -> serde_json::Value {
    serde_json::from_str(DIAGNOSED).unwrap()
}

#[test]
fn the_diagnostic_level_of_a_run_reaches_every_node() {
    // Unused, the diagnostic output follows the run's level and the report
    // names it when it was not filled.
    let unused = serde_json::json!({
        "format": "openvision.workflow", "format_version": 5, "name": "d",
        "outputs": {"level": {"type": "core.string", "source": {"node": "d", "port": "level"}}},
        "nodes": {"d": diagnosed()}
    });
    let full = run_at(unused.clone(), ov_core::DiagnosticLevel::Full);
    assert_eq!(text(&full, "level"), "full");
    assert!(report_of(&full, "d").omitted_diagnostics.is_empty());
    let summary = run_at(unused.clone(), ov_core::DiagnosticLevel::Summary);
    assert_eq!(text(&summary, "level"), "summary");
    assert!(report_of(&summary, "d").omitted_diagnostics.is_empty());
    let off = run_at(unused, ov_core::DiagnosticLevel::Off);
    assert_eq!(text(&off, "level"), "off");
    assert_eq!(report_of(&off, "d").omitted_diagnostics, [port("detail")]);
    let json = serde_json::to_value(report_of(&off, "d")).unwrap();
    assert_eq!(json["omitted_diagnostics"], serde_json::json!(["detail"]));
    // The catalog says which outputs are diagnostic and from which level.
    let registry = registry();
    let definition = &registry
        .node(&ov_core::NodeTypeId::from_static("test.diagnosed"))
        .unwrap()
        .definition;
    let json = serde_json::to_value(definition).unwrap();
    assert_eq!(json["outputs"][1]["diagnostic"], "summary");
    assert!(json["outputs"][0].get("diagnostic").is_none());
}

#[test]
fn a_diagnostic_output_something_reads_is_filled_at_every_level() {
    let level = |report: &ov_engine::ExecutionReport| text(report, "level");
    let published = serde_json::json!({
        "format": "openvision.workflow", "format_version": 5, "name": "d",
        "outputs": {
            "level": {"type": "core.string", "source": {"node": "d", "port": "level"}},
            "detail": {"type": "core.int", "source": {"node": "d", "port": "detail"}}
        },
        "nodes": {"d": diagnosed()}
    });
    let connected = serde_json::json!({
        "format": "openvision.workflow", "format_version": 5, "name": "d",
        "outputs": {
            "level": {"type": "core.string", "source": {"node": "d", "port": "level"}},
            "sum": {"type": "core.int", "source": {"node": "add", "port": "sum"}}
        },
        "nodes": {"d": diagnosed(), "add": {"type": "test.add", "type_version": 1,
            "inputs": {"a": {"connection": {"node": "d", "port": "detail"}}}}}
    });
    let expression = serde_json::json!({
        "format": "openvision.workflow", "format_version": 5, "name": "d",
        "outputs": {
            "level": {"type": "core.string", "source": {"node": "d", "port": "level"}},
            "sum": {"type": "core.int", "source": {"node": "add", "port": "sum"}}
        },
        "nodes": {"d": diagnosed(), "add": {"type": "test.add", "type_version": 1,
            "inputs": {"a": {"expression": "$d.detail * 10"}}}}
    });
    for (name, workflow, id, value) in [
        ("published", published, "detail", 1),
        ("connected", connected, "sum", 2),
        ("expression", expression, "sum", 11),
    ] {
        for asked in [
            ov_core::DiagnosticLevel::Off,
            ov_core::DiagnosticLevel::Summary,
            ov_core::DiagnosticLevel::Full,
        ] {
            let report = run_at(workflow.clone(), asked);
            assert_eq!(report.status, RunStatus::Completed, "{name}");
            // Never a substitute value: the node runs at the level its
            // read output needs, or above when the run asks for more.
            assert!(
                matches!(output(&report, id), Value::Int(v) if v == value),
                "{name} {asked:?}"
            );
            let expected = asked.max(ov_core::DiagnosticLevel::Summary);
            assert_eq!(level(&report), expected.as_str(), "{name}");
            assert!(report_of(&report, "d").omitted_diagnostics.is_empty());
        }
    }
}

#[test]
fn a_function_or_branch_that_reads_a_diagnostic_output_gets_it_filled() {
    // The subgraph publishes the diagnostic output to its caller, which
    // reads it: inside the subgraph it is a published output.
    let body = serde_json::json!({
        "outputs": {"detail": {"type": "core.int", "source": {"node": "d", "port": "detail"}}},
        "nodes": {"d": diagnosed()}
    });
    let unread = serde_json::json!({
        "outputs": {"level": {"type": "core.string", "source": {"node": "d", "port": "level"}}},
        "nodes": {"d": diagnosed()}
    });
    let workflow = serde_json::json!({
        "format": "openvision.workflow", "format_version": 5, "name": "d",
        "outputs": {
            "detail": {"type": "core.int", "source": {"node": "f", "port": "detail"}},
            "branch": {"type": "core.string", "source": {"node": "b", "port": "level"}}
        },
        "subgraphs": {"measure": body, "plain": unread.clone(), "other": unread},
        "nodes": {
            "f": {"call": "measure"},
            "b": {"if": {"then": "plain", "else": "other"},
                  "inputs": {"condition": {"const": true}}}
        }
    });
    let report = run_at(workflow, ov_core::DiagnosticLevel::Off);
    assert_eq!(
        report.status,
        RunStatus::Completed,
        "{:?}",
        report.diagnostics
    );
    assert!(matches!(output(&report, "detail"), Value::Int(1)));
    // Nested and unread, it follows the run's level and is named as
    // omitted in the nested report.
    assert_eq!(text(&report, "branch"), "off");
    let nested = &report_of(&report, "b").nested[0].nodes[0];
    assert_eq!(nested.omitted_diagnostics, [port("detail")]);
    let called = &report_of(&report, "f").nested[0].nodes[0];
    assert!(called.omitted_diagnostics.is_empty());
}

#[test]
fn a_debug_run_keeps_every_diagnostic_output() {
    let mut wf = workflow(vec![("d", node("test.diagnosed", vec![]))]);
    publish(&mut wf, "level", core_types::STRING, "d", "level");
    let control = ov_engine::DebugControl::new(Vec::new(), false);
    let report = executor(&wf).run(
        &no_inputs(),
        &RunOptions {
            diagnostics: ov_core::DiagnosticLevel::Off,
            debug: Some(control),
            ..RunOptions::default()
        },
    );
    assert_eq!(text(&report, "level"), "full");
}

// ------------------------------------------------------------- inference

/// A backend that reads `test.fmt` models and is never run: the engine
/// only hands it to nodes (ADR 0047).
struct EchoBackend;

impl ov_core::InferenceBackend for EchoBackend {
    fn describe(&self) -> ov_core::BackendDescription {
        ov_core::BackendDescription {
            id: "test.echo".into(),
            name: "Echo".into(),
            version: "1".into(),
            description: String::new(),
            formats: vec![ov_core::ModelFormatSupport {
                format: "test.fmt".into(),
                suffixes: vec![".fmt".into()],
            }],
            element_types: vec![],
            dynamic_shapes: false,
            dynamic_batch: false,
            quantized_models: false,
            remote: false,
            limitations: vec![],
        }
    }
    fn availability(&self) -> ov_core::Availability {
        ov_core::Availability::Available {
            detail: String::new(),
        }
    }
    fn devices(&self) -> Vec<ov_core::DeviceDescription> {
        Vec::new()
    }
    fn inspect(
        &self,
        _: &ov_core::ModelArtifact,
    ) -> Result<ov_core::ModelSchema, ov_core::InferenceError> {
        Ok(ov_core::ModelSchema::default())
    }
    fn prepare(
        &self,
        _: &ov_core::ModelArtifact,
        _: &ov_core::SessionOptions,
    ) -> Result<Box<dyn ov_core::InferenceSession>, ov_core::InferenceError> {
        Err(ov_core::InferenceError::new(
            "inference-failed",
            "never prepared",
        ))
    }
}

struct BackendExtension;

impl Extension for BackendExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.backends"),
            name: "Backend test".into(),
            version: Version::new(1, 0, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_inference_backend(std::sync::Arc::new(EchoBackend));
        registrar.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("test.backends.select"),
                "Select backend",
            )
            .with_output(OutputDefinition::new(port("id"), "Id", core_types::STRING)),
            stateless(|ctx: &mut ExecContext<'_>| {
                let id = ctx
                    .inference_backends()
                    .select("", "test.fmt")
                    .map(|b| b.description.id.clone())
                    .map_err(|e| NodeError::invalid_input(e.message).with_code(e.code))?;
                ctx.set_output("id", Value::from(id))
            }),
        );
        Ok(())
    }
}

/// Nodes reach the inference backends of the registry the workflow was
/// compiled with, through the context, and nothing else: the engine names
/// no backend. A backend registered under another extension's namespace is
/// refused.
#[test]
fn nodes_see_the_inference_backends_of_their_registry() {
    let text = r#"{
      "format": "openvision.workflow", "format_version": 5, "name": "Backends",
      "outputs": { "id": { "type": "core.string", "source": { "node": "pick", "port": "id" } } },
      "nodes": { "pick": { "type": "test.backends.select", "type_version": 1 } }
    }"#;
    let workflow = Workflow::from_json(text).unwrap();
    let mut with = registry();
    with.load(&BackendExtension).unwrap();
    let plan = compile(&workflow, &with).plan.unwrap();
    let report = Executor::new(plan)
        .unwrap()
        .run(&no_inputs(), &RunOptions::default());
    assert_eq!(output(&report, "id").to_string(), "\"test.echo\"");
    assert_eq!(
        with.inference_backends().reports()[0].description.id,
        "test.echo"
    );

    struct Squatter;
    impl Extension for Squatter {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("other.thing"),
                name: "Squatter".into(),
                version: Version::new(1, 0, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }
        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            registrar.register_inference_backend(std::sync::Arc::new(EchoBackend));
            Ok(())
        }
    }
    let err = registry().load(&Squatter).unwrap_err();
    assert!(matches!(err, RegistryError::InvalidBackend { .. }), "{err}");
}

#[test]
fn a_number_is_read_from_a_file_exactly_as_it_was_written() {
    // Checksums of resources and pinned parameters depend on the last bit.
    let mut v = 0.1f64;
    for i in 0..2000u32 {
        v = (v * 1.000_37 + f64::from(i) * 1e-7).sin().abs() * 1234.567;
        let text = serde_json::to_string(&Literal::Float(v)).unwrap();
        assert_eq!(
            serde_json::from_str::<Literal>(&text).unwrap(),
            Literal::Float(v),
            "{text}"
        );
    }
}

#[test]
fn how_inputs_and_outputs_are_arranged_is_no_part_of_the_plan() {
    let text = r#"{"format": "openvision.workflow", "format_version": 6, "name": "x",
        "interface": {"inputs": [{"members": ["b", "a", "gone"]}]},
        "inputs": {"a": {"type": "core.int", "default": 1}, "b": {"type": "core.int", "default": 2}},
        "outputs": {"sum": {"type": "core.int", "source": {"node": "add", "port": "result"}}},
        "subgraphs": {"f": {
            "interface": {"inputs": [{"title": "Sizes", "members": ["x"]}, {"members": ["y"]}]},
            "inputs": {"x": {"type": "core.int"}, "y": {"type": "core.int"}},
            "outputs": {"result": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
            "nodes": {"n": {"type": "test.add", "type_version": 1, "inputs": {"a": {"input": "x"}, "b": {"input": "y"}}}}}},
        "nodes": {"add": {"call": "f", "inputs": {"x": {"input": "a"}, "y": {"input": "b"}}}}}"#;
    let arranged = Workflow::from_json(text).unwrap();
    let mut plain = arranged.clone();
    plain.interface = Default::default();
    for subgraph in plain.subgraphs.values_mut() {
        subgraph.interface = Default::default();
    }
    let registry = registry();
    let (with, without) = (compile(&arranged, &registry), compile(&plain, &registry));
    let ports = |result: &ov_engine::CompileResult| {
        let inputs = &result.definitions[&ov_core::NodeId::new("add").unwrap()].inputs;
        inputs
            .iter()
            .map(|i| format!("{} {}", i.group, i.id))
            .collect::<Vec<_>>()
    };
    assert_eq!(ports(&with), [" y", "Sizes x"]);
    assert_eq!(ports(&without), [" x", " y"]);
    // A name nothing declares is not shown.
    assert_eq!(with.interface.inputs[0].members.len(), 2);
    let described = |result: ov_engine::CompileResult| result.plan.unwrap().describe();
    assert_eq!(
        serde_json::to_value(described(with)).unwrap(),
        serde_json::to_value(described(without)).unwrap()
    );
    assert_eq!(
        (arranged.written_version(), plain.written_version()),
        (6, 5)
    );
}
