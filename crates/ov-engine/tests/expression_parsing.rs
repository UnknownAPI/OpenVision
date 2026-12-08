//! Expressions are parsed when a workflow is compiled and never while it
//! runs. This file holds a single test so that nothing else in the process
//! parses while it counts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    Extension, ExtensionId, ExtensionManifest, InputDefinition, InterfaceId, Literal,
    NodeDefinition, NodeId, NodeTypeId, OutputDefinition, PortId, Registrar, Registry,
    RegistryError, SDK_VERSION, Value, VariableId, Version, core_types,
};
use ov_engine::{
    Binding, Executor, NodeInstance, OutputSource, RunOptions, RunStatus, Variable, Workflow,
    WorkflowInput, WorkflowOutput, compile,
};

struct OneNode;

impl Extension for OneNode {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.parsing"),
            name: "Parsing test node".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        let value = || PortId::from_static("value");
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.float"), "Float")
                .with_input(InputDefinition::new(value(), "Value", core_types::FLOAT))
                .with_output(OutputDefinition::new(value(), "Value", core_types::FLOAT)),
            ov_core::stateless(|ctx| {
                let value: f64 = ctx.input("value")?;
                ctx.set_output("value", value)
            }),
        );
        Ok(())
    }
}

#[test]
fn expressions_are_parsed_once_per_compilation_and_never_during_a_run() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&OneNode).unwrap();

    let float = || ov_core::Type::from(core_types::FLOAT);
    let expression = |text: &str| Binding::Expression(text.to_owned());
    let node = |text: &str| NodeInstance {
        ty: NodeTypeId::from_static("test.float"),
        type_version: 1,
        type_args: BTreeMap::new(),
        inputs: [(PortId::from_static("value"), expression(text))].into(),
    };
    let mut workflow = Workflow::new("parsing");
    workflow.inputs.insert(
        InterfaceId::from_static("raw"),
        WorkflowInput {
            ty: float(),
            description: String::new(),
            default: Some(Literal::Float(1.0)),
        },
    );
    workflow.variables.insert(
        VariableId::from_static("scaled"),
        Variable::execution(float(), expression("@raw * 3")),
    );
    workflow
        .nodes
        .insert(NodeId::from_static("a"), node("scaled + @raw"));
    // The same text twice: one parse serves both.
    workflow
        .nodes
        .insert(NodeId::from_static("b"), node("$a.value * 2"));
    workflow
        .nodes
        .insert(NodeId::from_static("c"), node("$a.value * 2"));
    workflow.outputs.insert(
        InterfaceId::from_static("result"),
        WorkflowOutput {
            ty: float(),
            description: String::new(),
            unit: None,
            source: OutputSource {
                node: NodeId::from_static("c"),
                port: PortId::from_static("value"),
            },
        },
    );

    let before = ov_expr::parse_count();
    let compiled = compile(&workflow, &registry);
    assert_eq!(
        ov_expr::parse_count() - before,
        3,
        "one parse per distinct expression"
    );
    let mut executor = Executor::new(compiled.plan.expect("a plan")).unwrap();

    let parsed = ov_expr::parse_count();
    for run in 0..200 {
        let inputs: BTreeMap<InterfaceId, Value> = [(
            InterfaceId::from_static("raw"),
            Value::Float(f64::from(run)),
        )]
        .into();
        let report = executor.run(&inputs, &RunOptions::default());
        assert_eq!(report.status, RunStatus::Completed);
        let value = report.outputs[&InterfaceId::from_static("result")]
            .value
            .clone()
            .unwrap();
        let expected = Value::Float(f64::from(run) * 4.0 * 2.0);
        assert_eq!(value.try_eq(&expected), Some(true), "run {run}: {value}");
    }
    assert_eq!(ov_expr::parse_count(), parsed, "a run parsed an expression");
}
