//! The editing session exercised headlessly, with the same extensions the
//! desktop application loads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::{
    InterfaceId, Literal, NodeId, NodeTypeId, PixelFormat, PortId, Registry, Scalar, Type, TypeId,
    TypeVarId, ValueSummary, VariableId, core_types,
};
use ov_engine::{
    Binding, NodeStatus, OutputSource, RunStatus, Validity, Variable, VariableScope, WorkflowInput,
    WorkflowOutput,
};
use ov_session::{
    EditCommand, EditError, ErrorView, ExpressionTarget, ImageHandle, LayoutUpdate, NodeLayout,
    PREVIEW_HEADER_LEN, Position, Session, SessionError, Viewport, encode_preview, layout_path,
};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn example_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio")
}

/// A private copy of the example project, removed when dropped.
struct TempProject(PathBuf);

impl TempProject {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ov-session-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for entry in std::fs::read_dir(example_dir()).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
        }
        Self(dir)
    }
    fn workflow(&self) -> PathBuf {
        self.0.join("foreground_ratio.ovflow.json")
    }
    fn layout(&self) -> PathBuf {
        layout_path(&self.workflow())
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}
fn port(id: &str) -> PortId {
    PortId::new(id).unwrap()
}
fn interface(id: &str) -> InterfaceId {
    InterfaceId::new(id).unwrap()
}

fn add(session: &mut Session, node_type: &str) {
    session
        .apply(EditCommand::AddNode {
            node_type: NodeTypeId::new(node_type).unwrap(),
            id: None,
            position: None,
        })
        .unwrap();
}

fn set_const(session: &mut Session, node_id: &str, port_id: &str, literal: Literal) {
    session
        .apply(EditCommand::SetBinding {
            node: node(node_id),
            port: port(port_id),
            binding: Some(Binding::Const(literal)),
        })
        .unwrap();
}

fn published(run: &ov_session::RunView, id: &str) -> ValueSummary {
    let output = &run.report.outputs[&interface(id)];
    assert_eq!(output.validity, Validity::Valid, "{id}");
    output.value.as_ref().unwrap().summary()
}

// ------------------------------------------------------------- discovery

#[test]
fn catalog_lists_nodes_of_every_loaded_extension() {
    let catalog = session().catalog();
    let find = |id: &str| {
        catalog
            .nodes
            .iter()
            .find(|n| n.definition.id.as_str() == id)
            .unwrap()
    };
    assert_eq!(
        find("std.image.threshold").extension.as_str(),
        "openvision.std"
    );
    let invert = find("example.image.invert");
    assert_eq!(invert.extension.as_str(), "example.imaging");
    assert_eq!(invert.definition.display_name, "Invert");
    assert_eq!(invert.definition.inputs[0].ty, core_types::IMAGE);
    assert!(catalog.types.iter().any(|t| t.id == core_types::IMAGE));
    assert_eq!(catalog.extensions.len(), 3);
}

// --------------------------------------------------------------- editing

#[test]
fn builds_validates_and_runs_a_workflow_from_scratch() {
    let mut s = session();
    assert!(!s.is_dirty());
    add(&mut s, "std.math.add");
    add(&mut s, "std.math.add");
    add(&mut s, "std.math.less_than");
    assert_eq!(
        s.workflow()
            .nodes
            .keys()
            .map(NodeId::as_str)
            .collect::<Vec<_>>(),
        ["add", "add_2", "less_than"]
    );
    // Unbound required inputs are diagnostics, not edit errors.
    let state = s.state();
    assert!(!state.valid);
    assert!(state.diagnostics.iter().all(|d| d.code == "missing-input"));
    assert_eq!(state.diagnostics.len(), 6);
    assert!(matches!(s.begin_run(), Err(SessionError::Invalid { .. })));

    s.apply(EditCommand::SetWorkflowInput {
        id: interface("x"),
        input: WorkflowInput {
            ty: core_types::FLOAT.into(),
            description: String::new(),
            default: Some(Literal::Float(1.5)),
        },
    })
    .unwrap();
    s.apply(EditCommand::SetBinding {
        node: node("add"),
        port: port("a"),
        binding: Some(Binding::Input(interface("x"))),
    })
    .unwrap();
    set_const(&mut s, "add", "b", Literal::Int(2));
    s.apply(EditCommand::Connect {
        from_node: node("add"),
        from_port: port("result"),
        to_node: node("add_2"),
        to_port: port("a"),
    })
    .unwrap();
    set_const(&mut s, "add_2", "b", Literal::Float(10.0));
    s.apply(EditCommand::Connect {
        from_node: node("add_2"),
        from_port: port("result"),
        to_node: node("less_than"),
        to_port: port("a"),
    })
    .unwrap();
    set_const(&mut s, "less_than", "b", Literal::Int(100));
    for (id, source, ty) in [
        ("total", "add_2", core_types::FLOAT),
        ("small", "less_than", core_types::BOOL),
    ] {
        s.apply(EditCommand::SetWorkflowOutput {
            id: interface(id),
            output: WorkflowOutput {
                ty: ty.into(),
                description: String::new(),
                unit: None,
                source: OutputSource {
                    node: node(source),
                    port: port("result"),
                },
            },
        })
        .unwrap();
    }
    assert!(s.state().valid, "{:?}", s.diagnostics());

    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert_eq!(run.revision, s.revision());
    assert_eq!(
        published(&run, "total"),
        ValueSummary::Scalar(Scalar::Float(13.5))
    );
    assert_eq!(
        published(&run, "small"),
        ValueSummary::Scalar(Scalar::Bool(true))
    );
    // Intermediate, unpublished values are available per node.
    assert_eq!(
        run.node_outputs[&node("add")][0].value,
        ValueSummary::Scalar(Scalar::Float(3.5))
    );
    assert_eq!(run.report.nodes.len(), 3);

    // The editor's run input overrides the default; an int literal is
    // adapted to the declared float type.
    s.update_layout(LayoutUpdate::SetRunInput {
        id: interface("x"),
        value: Some(Literal::Int(88)),
    });
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "total"),
        ValueSummary::Scalar(Scalar::Float(100.0))
    );
    assert_eq!(
        published(&run, "small"),
        ValueSummary::Scalar(Scalar::Bool(false))
    );
}

fn connect(s: &mut Session, from: (&str, &str), to: (&str, &str)) {
    s.apply(EditCommand::Connect {
        from_node: node(from.0),
        from_port: port(from.1),
        to_node: node(to.0),
        to_port: port(to.1),
    })
    .unwrap();
}

fn publish(s: &mut Session, id: &str, ty: Type, source: (&str, &str)) {
    s.apply(EditCommand::SetWorkflowOutput {
        id: interface(id),
        output: WorkflowOutput {
            ty,
            description: String::new(),
            unit: None,
            source: OutputSource {
                node: node(source.0),
                port: port(source.1),
            },
        },
    })
    .unwrap();
}

fn list_of(inner: Type) -> Type {
    Type::list(inner)
}

#[test]
fn generic_collection_nodes_resolve_and_execute_in_a_workflow() {
    let mut s = session();
    // measurements: List<Float> input → sort → first/last/length/sum.
    s.apply(EditCommand::SetWorkflowInput {
        id: interface("measurements"),
        input: WorkflowInput {
            ty: list_of(core_types::FLOAT.into()),
            description: String::new(),
            default: Some(Literal::List(vec![
                Literal::Float(10.2),
                Literal::Int(9),
                Literal::Float(10.05),
            ])),
        },
    })
    .unwrap();
    for ty in [
        "std.list.sort",
        "std.list.first",
        "std.list.last",
        "std.list.length",
        "std.list.sum",
        "std.list.append",
        "std.optional.unwrap_or",
    ] {
        add(&mut s, ty);
    }
    s.apply(EditCommand::SetBinding {
        node: node("sort"),
        port: port("list"),
        binding: Some(Binding::Input(interface("measurements"))),
    })
    .unwrap();
    for consumer in ["first", "last", "length", "sum", "append"] {
        connect(&mut s, ("sort", "result"), (consumer, "list"));
    }
    // An integer constant appended to a list of floats is decoded as a float.
    set_const(&mut s, "append", "item", Literal::Int(11));
    connect(&mut s, ("first", "item"), ("unwrap_or", "optional"));
    set_const(&mut s, "unwrap_or", "fallback", Literal::Float(-1.0));

    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    // The backend reports what every generic port resolved to.
    let float: Type = core_types::FLOAT.into();
    let t = TypeVarId::new("t").unwrap();
    let sort = &state.node_types[&node("sort")];
    assert_eq!(sort.type_args[&t], float);
    assert_eq!(sort.outputs[&port("result")], list_of(float.clone()));
    assert_eq!(
        state.node_types[&node("first")].outputs[&port("item")],
        Type::optional(float.clone())
    );
    assert_eq!(
        state.node_types[&node("sum")].outputs[&port("result")],
        float
    );
    assert_eq!(
        state.node_types[&node("unwrap_or")].outputs[&port("value")],
        float
    );

    publish(&mut s, "smallest", float.clone(), ("unwrap_or", "value"));
    publish(
        &mut s,
        "largest",
        Type::optional(float.clone()),
        ("last", "item"),
    );
    publish(
        &mut s,
        "count",
        core_types::INT.into(),
        ("length", "result"),
    );
    publish(&mut s, "total", float.clone(), ("sum", "result"));
    publish(
        &mut s,
        "extended",
        list_of(float.clone()),
        ("append", "result"),
    );

    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed, "{:?}", run.report);
    assert_eq!(
        published(&run, "smallest"),
        ValueSummary::Scalar(Scalar::Float(9.0))
    );
    assert_eq!(
        published(&run, "count"),
        ValueSummary::Scalar(Scalar::Int(3))
    );
    assert_eq!(
        published(&run, "total"),
        ValueSummary::Scalar(Scalar::Float(29.25))
    );
    let json = |id: &str| serde_json::to_value(published(&run, id)).unwrap();
    assert_eq!(
        json("largest"),
        serde_json::json!({
            "kind": "optional",
            "type": {"type": "core.optional", "args": ["core.float"]},
            "value": 10.2
        })
    );
    assert_eq!(
        json("extended")["items"],
        serde_json::json!([9.0, 10.05, 10.2, 11.0])
    );

    // An empty list: nothing breaks, the optional results are simply absent.
    s.update_layout(LayoutUpdate::SetRunInput {
        id: interface("measurements"),
        value: Some(Literal::List(Vec::new())),
    });
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert_eq!(
        published(&run, "smallest"),
        ValueSummary::Scalar(Scalar::Float(-1.0))
    );
    assert_eq!(
        serde_json::to_value(published(&run, "largest")).unwrap()["value"],
        serde_json::Value::Null
    );

    // Re-wiring changes what a generic node resolves to: the sum of a list
    // of integers is an integer (and still fits the published float).
    add(&mut s, "std.list.range");
    set_const(&mut s, "range", "count", Literal::Int(4));
    connect(&mut s, ("range", "list"), ("sum", "list"));
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert_eq!(
        state.node_types[&node("sum")].outputs[&port("result")],
        Type::from(core_types::INT)
    );
    assert_eq!(
        published(&s.run().unwrap(), "total"),
        ValueSummary::Scalar(Scalar::Float(6.0))
    );

    // A list where an optional is expected is refused by the compiler, and
    // the workflow can no longer run.
    connect(&mut s, ("range", "list"), ("unwrap_or", "optional"));
    let state = s.state();
    assert!(!state.valid);
    assert!(
        state
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.location.node == Some(node("unwrap_or"))),
        "{:?}",
        state.diagnostics
    );
    assert!(matches!(s.begin_run(), Err(SessionError::Invalid { .. })));
}

#[test]
fn connection_candidates_come_from_the_compiler() {
    use ov_session::{PortDirection, PortRef};
    let mut s = session();
    for ty in [
        "std.list.range",  // range: List<Int>
        "std.list.sum",    // sum: List<T: Numeric> -> T
        "std.list.all",    // all: List<Bool> -> Bool
        "std.math.add",    // add: Float, Float -> Float
        "std.logic.not",   // not: Bool -> Bool
        "std.list.length", // length: List<T> -> Int
    ] {
        add(&mut s, ty);
    }
    let at = |n: &str, p: &str| PortRef {
        node: node(n),
        port: port(p),
    };
    let from_output = |s: &Session, n: &str, p: &str| {
        s.connection_candidates(&node(n), &port(p), PortDirection::Output)
    };

    // A List<Int> fits the generic list inputs, not List<Bool> or scalars.
    let targets = from_output(&s, "range", "list");
    assert_eq!(targets, [at("length", "list"), at("sum", "list")]);

    // An Int output fits Float inputs through the implicit conversion, and
    // Int inputs; never a Bool input.
    let targets = from_output(&s, "length", "result");
    assert_eq!(
        targets,
        [
            at("add", "a"),
            at("add", "b"),
            at("range", "start"),
            at("range", "count")
        ]
    );

    // Dragging backwards from an input lists the outputs that may feed it.
    let sources = s.connection_candidates(&node("not"), &port("value"), PortDirection::Input);
    // `sum` has no source yet, so its output type is unknown: it is not
    // ruled out. Outputs of a known, incompatible type are.
    assert_eq!(sources, [at("all", "result"), at("sum", "result")]);

    // A connection that would close a cycle is not offered.
    connect(&mut s, ("length", "result"), ("range", "count"));
    let targets = from_output(&s, "range", "list");
    assert_eq!(targets, [at("sum", "list")]);

    // Asking changes nothing.
    assert_eq!(s.revision(), 7);
    assert!(s.workflow().nodes[&node("sum")].inputs.is_empty());
}

#[test]
fn a_type_argument_can_be_chosen_cleared_undone_and_redone() {
    let mut s = session();
    add(&mut s, "std.list.empty");
    add(&mut s, "std.list.length");
    connect(&mut s, ("empty", "list"), ("length", "list"));
    let t = TypeVarId::new("t").unwrap();

    // Nothing determines the element type of an empty list.
    let state = s.state();
    assert!(
        state.diagnostics.iter().any(
            |d| d.code == "unresolved-type-parameter" && d.location.node == Some(node("empty"))
        ),
        "{:?}",
        state.diagnostics
    );
    assert!(!state.node_types[&node("empty")].type_args.contains_key(&t));

    let choose = |ty: Option<Type>| EditCommand::SetTypeArgument {
        node: node("empty"),
        param: t.clone(),
        ty,
    };
    s.apply(choose(Some(core_types::STRING.into()))).unwrap();
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    let string: Type = core_types::STRING.into();
    assert_eq!(state.node_types[&node("empty")].type_args[&t], string);
    // The consumer's parameter follows from the connection.
    assert_eq!(state.node_types[&node("length")].type_args[&t], string);
    assert_eq!(
        state.workflow.nodes[&node("empty")]
            .type_args()
            .unwrap()
            .get(&t),
        Some(&string)
    );

    s.undo().unwrap();
    assert!(!s.state().valid);
    s.redo().unwrap();
    assert!(s.state().valid);

    // An unregistered type is stored (the extension may be missing) but reported.
    s.apply(choose(Some(TypeId::new("vendor.missing").unwrap().into())))
        .unwrap();
    assert!(
        s.state()
            .diagnostics
            .iter()
            .any(|d| d.code == "unknown-type")
    );

    s.apply(choose(None)).unwrap();
    assert!(
        s.workflow().nodes[&node("empty")]
            .type_args()
            .unwrap()
            .is_empty()
    );
    assert!(!s.state().valid);
}

#[test]
fn rejected_commands_change_nothing() {
    let mut s = session();
    add(&mut s, "std.math.add");
    let before = s.state();
    let errors = [
        s.apply(EditCommand::AddNode {
            node_type: NodeTypeId::new("no.such.node").unwrap(),
            id: None,
            position: None,
        }),
        s.apply(EditCommand::AddNode {
            node_type: NodeTypeId::new("std.math.add").unwrap(),
            id: Some(node("add")),
            position: None,
        }),
        s.apply(EditCommand::RemoveNodes {
            nodes: vec![node("add"), node("ghost")],
        }),
        s.apply(EditCommand::SetBinding {
            node: node("add"),
            port: port("nope"),
            binding: None,
        }),
        s.apply(EditCommand::Connect {
            from_node: node("add"),
            from_port: port("nope"),
            to_node: node("add"),
            to_port: port("a"),
        }),
        s.apply(EditCommand::SetBinding {
            node: node("add"),
            port: port("a"),
            binding: Some(Binding::Input(interface("undeclared"))),
        }),
        s.apply(EditCommand::RemoveWorkflowInput { id: interface("x") }),
        s.apply(EditCommand::RemoveWorkflowOutput { id: interface("x") }),
    ];
    let kinds: Vec<&EditError> = errors
        .iter()
        .map(|result| match result {
            Err(SessionError::Edit(error)) => error,
            other => panic!("expected an edit error, got {other:?}"),
        })
        .collect();
    assert!(matches!(kinds[0], EditError::UnknownNodeType(_)));
    assert!(matches!(kinds[1], EditError::DuplicateNode(_)));
    assert!(matches!(kinds[2], EditError::UnknownNode(_)));
    assert!(matches!(kinds[3], EditError::UnknownInputPort { .. }));
    assert!(matches!(kinds[4], EditError::UnknownOutputPort { .. }));
    assert!(matches!(kinds[5], EditError::UnknownWorkflowInput(_)));
    assert_eq!(s.state(), before);
}

// ----------------------------------------------------------- transactions

fn command(json: &str) -> EditCommand {
    serde_json::from_str(json).unwrap()
}

/// What a client without a screen needs to build a workflow in one step:
/// several commands, each seeing the result of the one before, applied
/// together or not at all.
#[test]
fn a_batch_of_commands_is_one_revision_and_one_undo_step() {
    let mut s = session();
    let before = s.revision();
    s.transact(
        Some(before),
        vec![
            command(r#"{"op": "add_node", "node_type": "std.value.identity", "id": "a", "position": null}"#),
            command(r#"{"op": "add_node", "node_type": "std.value.identity", "id": "b", "position": null}"#),
            command(r#"{"op": "set_binding", "node": "a", "port": "value", "binding": {"const": 2.5}}"#),
            command(r#"{"op": "connect", "from_node": "a", "from_port": "result", "to_node": "b", "to_port": "value"}"#),
            command(r#"{"op": "set_workflow_output", "id": "out", "output": {"type": "core.float", "source": {"node": "b", "port": "result"}}}"#),
        ],
    )
    .unwrap();
    assert_eq!(s.revision(), before + 1);
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert_eq!(state.workflow.nodes.len(), 2);
    // Nodes added without a position do not land on top of each other.
    assert_ne!(
        state.layout.nodes[&node("a")],
        state.layout.nodes[&node("b")]
    );
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "out"),
        ValueSummary::Scalar(Scalar::Float(2.5))
    );

    s.undo().unwrap();
    assert!(s.workflow().nodes.is_empty());
    assert!(!s.state().can_undo);
    s.redo().unwrap();
    assert_eq!(s.workflow().nodes.len(), 2);
}

#[test]
fn a_batch_with_a_rejected_command_changes_nothing() {
    let mut s = session();
    let before = s.state();
    let error = s
        .transact(
            None,
            vec![
                command(r#"{"op": "add_node", "node_type": "std.value.identity", "id": "a", "position": null}"#),
                command(r#"{"op": "connect", "from_node": "a", "from_port": "result", "to_node": "missing", "to_port": "value"}"#),
            ],
        )
        .unwrap_err();
    assert_eq!(ErrorView::from(&error).kind, "edit");
    assert_eq!(s.state(), before);
}

/// A client that edits from a state it read earlier says which revision
/// that was; if the document has moved on, nothing is changed.
#[test]
fn an_edit_based_on_an_outdated_revision_is_refused() {
    let mut s = session();
    let seen = s.revision();
    add(&mut s, "std.value.identity");
    let before = s.state();
    let error = s
        .transact(
            Some(seen),
            vec![command(r#"{"op": "remove_nodes", "nodes": ["identity"]}"#)],
        )
        .unwrap_err();
    assert!(matches!(
        error,
        SessionError::StaleRevision { expected, actual } if expected == seen && actual == seen + 1
    ));
    assert_eq!(ErrorView::from(&error).kind, "stale_revision");
    assert_eq!(s.state(), before);
    // With the current revision the same edit is accepted.
    s.transact(
        Some(s.revision()),
        vec![command(r#"{"op": "remove_nodes", "nodes": ["identity"]}"#)],
    )
    .unwrap();
    assert!(s.workflow().nodes.is_empty());
}

/// Everything a tool needs to write an expression is in the catalog: the
/// functions and the language itself.
#[test]
fn the_catalog_describes_the_expression_language() {
    let catalog = serde_json::to_value(session().catalog()).unwrap();
    let language = &catalog["expression_language"];
    let operators = language["operators"].as_array().unwrap();
    let divide = operators.iter().find(|o| o["syntax"] == "a / b").unwrap();
    assert!(
        divide["description"]
            .as_str()
            .unwrap()
            .contains("always a float")
    );
    assert!(divide["precedence"].as_u64() > operators[0]["precedence"].as_u64());
    assert_eq!(language["limits"]["max_source_bytes"], 4096);
    assert!(
        language["keywords"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k == "none")
    );
    assert!(
        language["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["syntax"] == "$node.port")
    );
}

#[test]
fn revisions_undo_and_redo() {
    let mut s = session();
    assert!(matches!(s.undo(), Err(SessionError::NothingToUndo)));
    let r0 = s.revision();
    add(&mut s, "std.math.add");
    set_const(&mut s, "add", "a", Literal::Int(1));
    assert_eq!(s.revision(), r0 + 2);

    // A command that changes nothing is not a revision or an undo step.
    set_const(&mut s, "add", "a", Literal::Int(1));
    s.apply(EditCommand::Disconnect {
        node: node("add"),
        port: port("a"),
    })
    .unwrap();
    assert_eq!(s.revision(), r0 + 2);

    s.undo().unwrap();
    assert!(s.workflow().nodes[&node("add")].inputs.is_empty());
    assert!(s.state().can_redo);
    s.undo().unwrap();
    assert!(s.workflow().nodes.is_empty());
    assert!(!s.is_dirty(), "undoing everything restores the saved state");
    assert!(!s.state().can_undo);
    // Undo and redo are changes too: the revision keeps increasing.
    assert_eq!(s.revision(), r0 + 4);

    s.redo().unwrap();
    s.redo().unwrap();
    assert!(matches!(s.redo(), Err(SessionError::NothingToRedo)));
    assert_eq!(
        s.workflow().nodes[&node("add")].inputs[&port("a")],
        Binding::Const(Literal::Int(1))
    );

    // A new edit after undo discards the redo branch.
    s.undo().unwrap();
    set_const(&mut s, "add", "b", Literal::Int(2));
    assert!(!s.state().can_redo);
}

#[test]
fn removing_a_node_removes_what_referred_to_it_and_undo_restores_everything() {
    let project = TempProject::new("remove");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let position = s.layout().nodes[&node("count")];
    let before = s.workflow().clone();

    s.apply(EditCommand::RemoveNodes {
        nodes: vec![node("count")],
    })
    .unwrap();
    let workflow = s.workflow();
    assert!(!workflow.nodes.contains_key(&node("count")));
    // `ratio` lost both connections; the output published from `count` is gone.
    assert!(workflow.nodes[&node("ratio")].inputs.is_empty());
    assert!(
        !workflow
            .outputs
            .contains_key(&interface("foreground_pixels"))
    );
    assert!(workflow.outputs.contains_key(&interface("pass")));
    assert!(!s.state().valid);

    s.undo().unwrap();
    assert_eq!(s.workflow(), &before);
    assert_eq!(s.layout().nodes[&node("count")], position);
    assert!(s.state().valid);
}

#[test]
fn removing_a_workflow_input_unbinds_it() {
    let project = TempProject::new("remove-input");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    s.apply(EditCommand::RemoveWorkflowInput {
        id: interface("threshold"),
    })
    .unwrap();
    // The port falls back to the node's default (128), so it stays valid.
    assert!(
        !s.workflow().nodes[&node("threshold")]
            .inputs
            .contains_key(&port("threshold"))
    );
    assert!(s.state().valid);
}

// ------------------------------------------------------ files and layout

#[test]
fn the_committed_example_opens_clean_and_resaves_byte_identically() {
    let project = TempProject::new("canonical");
    let workflow_before = std::fs::read(project.workflow()).unwrap();
    let layout_before = std::fs::read(project.layout()).unwrap();
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let state = s.state();
    assert!(!state.dirty && !state.layout_dirty && state.valid);
    assert_eq!(state.layout_warning, None);
    assert_eq!(state.layout.nodes.len(), 7);

    // Force both files to be rewritten through "save as" onto themselves.
    let copy = project.0.join("copy.ovflow.json");
    s.save(Some(&copy)).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), workflow_before);
    assert_eq!(std::fs::read(layout_path(&copy)).unwrap(), layout_before);
    assert!(!workflow_before.contains(&b'\r') && !layout_before.contains(&b'\r'));
}

/// The workflow file exactly as Milestone 1 committed it (format version 1).
fn milestone_1_workflow() -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ov-engine/tests/data/milestone-1/foreground_ratio.ovflow.json"),
    )
    .unwrap()
}

#[test]
fn an_older_file_is_upgraded_in_memory_and_backed_up_on_the_first_save() {
    let project = TempProject::new("migration");
    let original = milestone_1_workflow();
    std::fs::write(project.workflow(), &original).unwrap();
    let backup = ov_engine::backup_path(&project.workflow(), 1);

    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let state = s.state();
    assert_eq!(state.migrated_from, Some(1));
    // Opening is not a modification, and nothing on disk changed.
    assert!(!state.dirty && state.valid);
    assert_eq!(std::fs::read(project.workflow()).unwrap(), original);
    assert!(!backup.exists());

    // The migrated workflow runs like the original did.
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "foreground_pixels"),
        ValueSummary::Scalar(Scalar::Int(12))
    );

    // Saving writes the current format and keeps the original next to it.
    s.save(None).unwrap();
    assert_eq!(s.state().migrated_from, None);
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(project.workflow()).unwrap()).unwrap();
    assert_eq!(saved["format_version"], ov_engine::WORKFLOW_FORMAT_VERSION);

    // An existing backup is never replaced: migrate "again" from a file that
    // differs from the first original.
    let mut edited: serde_json::Value = serde_json::from_slice(&original).unwrap();
    edited["name"] = "Edited later".into();
    std::fs::write(
        project.workflow(),
        serde_json::to_vec_pretty(&edited).unwrap(),
    )
    .unwrap();
    s.open(&project.workflow()).unwrap();
    assert_eq!(s.state().migrated_from, Some(1));
    s.save(None).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), original);
}

#[test]
fn save_as_of_an_upgraded_file_leaves_the_original_alone() {
    let project = TempProject::new("migration-save-as");
    let original = milestone_1_workflow();
    std::fs::write(project.workflow(), &original).unwrap();
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let copy = project.0.join("copy.ovflow.json");
    s.save(Some(&copy)).unwrap();
    assert_eq!(std::fs::read(project.workflow()).unwrap(), original);
    assert!(!ov_engine::backup_path(&project.workflow(), 1).exists());
    assert_eq!(s.state().migrated_from, None);
    let (_, migration) =
        ov_engine::Workflow::from_json_migrating(&std::fs::read_to_string(&copy).unwrap()).unwrap();
    assert_eq!(migration, None);
}

#[test]
fn a_type_argument_is_only_accepted_for_a_declared_parameter() {
    let mut s = session();
    add(&mut s, "std.logic.and");
    let before = s.state();
    let id = before.workflow.nodes.keys().next().unwrap().clone();
    let error = s
        .apply(EditCommand::SetTypeArgument {
            node: id,
            param: TypeVarId::new("t").unwrap(),
            ty: Some(core_types::INT.into()),
        })
        .unwrap_err();
    assert!(error.to_string().contains("type parameter"), "{error}");
    assert_eq!(s.state().revision, before.revision);
}

#[test]
fn layout_changes_never_touch_the_workflow_file() {
    let project = TempProject::new("layout");
    let workflow_before = std::fs::read(project.workflow()).unwrap();
    let layout_before = std::fs::read(project.layout()).unwrap();
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let revision = s.revision();

    // Make the workflow file read-only: a write attempt would fail the save.
    let mut permissions = std::fs::metadata(project.workflow()).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(project.workflow(), permissions.clone()).unwrap();

    let mut positions = BTreeMap::new();
    positions.insert(node("load"), Position { x: 41.6, y: -7.2 });
    positions.insert(node("ghost"), Position { x: 1.0, y: 1.0 });
    s.update_layout(LayoutUpdate::MoveNodes { positions });
    s.update_layout(LayoutUpdate::SetViewport {
        viewport: Viewport {
            x: 12.3,
            y: 4.0,
            zoom: 0.75049,
        },
    });
    s.update_layout(LayoutUpdate::SetCollapsed {
        node: node("gray"),
        collapsed: true,
    });
    let state = s.state();
    assert!(state.layout_dirty && !state.dirty);
    assert_eq!(state.revision, revision, "layout changes are not revisions");
    // Moving and collapsing are undo steps (the viewport is not); undoing
    // them changes no revision either.
    s.undo().unwrap();
    assert!(!s.layout().nodes[&node("gray")].collapsed);
    s.undo().unwrap();
    assert_ne!(s.layout().nodes[&node("load")].x, 42);
    assert!(matches!(s.undo(), Err(SessionError::NothingToUndo)));
    s.redo().unwrap();
    s.redo().unwrap();
    assert_eq!(s.layout().nodes[&node("load")].x, 42);
    assert!(s.layout().nodes[&node("gray")].collapsed);
    assert_eq!(s.state().revision, revision);

    s.save(None).unwrap();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(project.workflow(), permissions).unwrap();

    assert_eq!(std::fs::read(project.workflow()).unwrap(), workflow_before);
    assert_ne!(std::fs::read(project.layout()).unwrap(), layout_before);
    assert!(!s.state().layout_dirty);

    let mut reopened = session();
    reopened.open(&project.workflow()).unwrap();
    let layout = reopened.layout();
    assert_eq!(
        layout.nodes[&node("load")],
        NodeLayout {
            x: 42,
            y: -7,
            collapsed: false
        }
    );
    assert!(layout.nodes[&node("gray")].collapsed);
    assert!(!layout.nodes.contains_key(&node("ghost")));
    assert_eq!(
        layout.viewport,
        Viewport {
            x: 12.0,
            y: 4.0,
            zoom: 0.75
        }
    );
    assert!(!reopened.state().layout_dirty);
}

#[test]
fn node_groups_are_layout_and_never_change_what_the_workflow_computes() {
    let project = TempProject::new("groups");
    let workflow_before = std::fs::read(project.workflow()).unwrap();
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let before = s.run().unwrap();
    let revision = s.revision();

    let group = |label: &str, ids: &[&str]| ov_session::NodeGroup {
        label: label.to_owned(),
        nodes: ids.iter().map(|id| node(id)).collect(),
        color: None,
    };
    s.update_layout(LayoutUpdate::SetGroup {
        id: "pre".to_owned(),
        group: Some(group("Preprocessing", &["load", "gray", "ghost"])),
    });
    // A group of nodes the graph does not have is not kept.
    s.update_layout(LayoutUpdate::SetGroup {
        id: "nothing".to_owned(),
        group: Some(group("Nothing", &["ghost"])),
    });
    let state = s.state();
    assert!(state.layout_dirty && !state.dirty);
    assert_eq!(state.revision, revision, "groups are not revisions");
    assert!(state.can_undo, "a group is an undo step");
    assert_eq!(
        s.layout().groups.keys().collect::<Vec<_>>(),
        vec!["pre"],
        "{:?}",
        s.layout().groups
    );
    assert_eq!(
        s.layout().groups["pre"],
        group("Preprocessing", &["gray", "load"])
    );

    // The same run, value for value.
    let after = s.run().unwrap();
    let values = |run: &ov_session::RunView| {
        run.node_outputs
            .iter()
            .map(|(id, outputs)| {
                let values: Vec<_> = outputs
                    .iter()
                    .map(|o| serde_json::to_value(&o.value).unwrap())
                    .collect();
                (id.clone(), values)
            })
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(values(&after), values(&before));
    assert!(!values(&before).is_empty());

    s.save(None).unwrap();
    assert_eq!(std::fs::read(project.workflow()).unwrap(), workflow_before);
    let text = std::fs::read_to_string(project.layout()).unwrap();
    assert!(text.contains(r#""format_version": 3"#), "{text}");
    let mut reopened = session();
    reopened.open(&project.workflow()).unwrap();
    assert_eq!(reopened.layout().groups, s.layout().groups);

    // Removing a member leaves the group; removing the last one removes it.
    reopened
        .apply(command(r#"{"op":"remove_nodes","nodes":["gray"]}"#))
        .unwrap();
    reopened.save(None).unwrap();
    let saved =
        ov_session::Layout::from_json(&std::fs::read_to_string(project.layout()).unwrap()).unwrap();
    assert_eq!(saved.groups["pre"].nodes.len(), 1);
    reopened.update_layout(LayoutUpdate::SetGroup {
        id: "pre".to_owned(),
        group: None,
    });
    reopened.save(None).unwrap();
    let text = std::fs::read_to_string(project.layout()).unwrap();
    assert!(
        text.contains(r#""format_version": 2"#) && !text.contains("groups"),
        "{text}"
    );
}

#[test]
fn missing_invalid_and_outdated_layouts_do_not_prevent_opening() {
    let project = TempProject::new("bad-layout");

    std::fs::remove_file(project.layout()).unwrap();
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let state = s.state();
    assert_eq!(state.layout_warning, None);
    assert_eq!(state.layout.nodes.len(), 7);
    // Generated positions follow the dependency order, left to right.
    let x = |id: &str| state.layout.nodes[&node(id)].x;
    assert!(x("load") < x("gray") && x("gray") < x("invert") && x("ratio") < x("compare"));
    assert!(state.layout_dirty, "generated positions are not saved yet");

    for broken in [
        "{ this is not json",
        r#"{"format": "openvision.layout", "format_version": 999}"#,
        r#"{"format": "openvision.layout", "format_version": 1, "nodes": {"load": {"x": "a"}}}"#,
    ] {
        std::fs::write(project.layout(), broken).unwrap();
        let mut s = session();
        s.open(&project.workflow()).unwrap();
        let state = s.state();
        assert!(state.layout_warning.is_some(), "{broken}");
        assert_eq!(state.layout.nodes.len(), 7);
        assert!(state.valid);
        // Saving replaces the unusable file with a valid one.
        s.save(None).unwrap();
        assert_eq!(s.state().layout_warning, None);
        let mut again = session();
        again.open(&project.workflow()).unwrap();
        assert_eq!(again.state().layout_warning, None);
    }
}

#[test]
fn layout_entries_of_removed_nodes_are_not_saved() {
    let project = TempProject::new("prune");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    s.apply(EditCommand::RemoveNodes {
        nodes: vec![node("compare")],
    })
    .unwrap();
    s.save(None).unwrap();
    let text = std::fs::read_to_string(project.layout()).unwrap();
    assert!(!text.contains("\"compare\""), "{text}");
}

#[test]
fn save_requires_a_path_once_and_tracks_unsaved_changes() {
    let project = TempProject::new("save");
    let mut s = session();
    add(&mut s, "std.logic.not");
    assert!(s.is_dirty());
    assert!(matches!(s.save(None), Err(SessionError::NoPath)));

    let target = project.0.join("new.ovflow.json");
    s.save(Some(&target)).unwrap();
    assert!(!s.is_dirty());
    assert_eq!(s.path(), Some(target.as_path()));
    assert!(layout_path(&target).exists());

    set_const(&mut s, "not", "value", Literal::Bool(true));
    assert!(s.is_dirty());
    s.save(None).unwrap();
    assert!(!s.is_dirty());

    let mut reopened = session();
    reopened.open(&target).unwrap();
    assert_eq!(reopened.workflow(), s.workflow());
    assert_eq!(reopened.layout().nodes, s.layout().nodes);
}

#[test]
fn a_failed_open_keeps_the_current_document() {
    let mut s = session();
    add(&mut s, "std.logic.not");
    let before = s.state();
    assert!(matches!(
        s.open(Path::new("definitely/not/here.ovflow.json")),
        Err(SessionError::WorkflowFile(_))
    ));
    assert_eq!(s.state(), before);
}

// ------------------------------------------------------ runs and images

#[test]
fn example_run_exposes_intermediate_images_through_handles() {
    let project = TempProject::new("images");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert_eq!(
        published(&run, "foreground_pixels"),
        ValueSummary::Scalar(Scalar::Int(12))
    );
    assert_eq!(
        published(&run, "ratio"),
        ValueSummary::Scalar(Scalar::Float(0.75))
    );
    assert_eq!(
        published(&run, "pass"),
        ValueSummary::Scalar(Scalar::Bool(true))
    );
    assert!(run.report.nodes.iter().all(|n| n.status == NodeStatus::Ok));

    let image_of =
        |run: &ov_session::RunView, id: &str| run.node_outputs[&node(id)][0].image.clone().unwrap();
    let loaded = image_of(&run, "load");
    assert_eq!(
        (loaded.width, loaded.height, loaded.format),
        (4, 4, PixelFormat::Rgb8)
    );
    let mask = image_of(&run, "threshold");
    assert_eq!(mask.format, PixelFormat::Gray8);
    // Scalar outputs carry no handle.
    assert!(
        run.node_outputs[&node("count")]
            .iter()
            .all(|o| o.image.is_none())
    );
    assert_eq!(s.retained_images(), 4);

    // The preview of the mask has 12 white pixels, as the count says. This
    // is the example extension's node feeding a standard node, inspected
    // through the same path the desktop viewer uses.
    let bytes = encode_preview(&s.image(mask.handle).unwrap(), 4096);
    let white = bytes[PREVIEW_HEADER_LEN..]
        .chunks_exact(4)
        .filter(|p| p[0] == 255)
        .count();
    assert_eq!(white, 12);

    // The histogram and a profile of the mask come from its source pixels:
    // 12 white pixels of 16, and a row read pixel by pixel.
    let histogram = s.image_histogram(mask.handle, None).unwrap();
    assert_eq!((histogram.pixels, histogram.channels.len()), (16, 1));
    assert_eq!(histogram.channels[0].bins[255], 12);
    assert_eq!(histogram.channels[0].bins.iter().sum::<u64>(), 16);
    let source = s.image(mask.handle).unwrap();
    let profile = s
        .image_profile(mask.handle, [0.5, 1.5], [3.5, 1.5])
        .unwrap();
    let row: Vec<u8> = source.rows().nth(1).unwrap().to_vec();
    assert_eq!(
        profile
            .samples
            .iter()
            .map(|p| p.values[0])
            .collect::<Vec<_>>(),
        row
    );
    let empty = ov_session::PixelRect {
        x: 9,
        y: 0,
        width: 1,
        height: 1,
    };
    let error = ErrorView::from(&s.image_histogram(mask.handle, Some(empty)).unwrap_err());
    assert_eq!(error.kind, "analysis");
    assert_eq!(error.diagnostics[0].code, "analysis-empty-region");

    // A second run replaces the images: old handles are stale, and the
    // number retained does not grow.
    let second = s.run().unwrap();
    assert_eq!(s.retained_images(), 4);
    assert!(matches!(
        s.image(mask.handle),
        Err(SessionError::StaleImage(_))
    ));
    assert!(s.image(image_of(&second, "threshold").handle).is_ok());
    assert!(matches!(
        s.image(ImageHandle(u64::MAX)),
        Err(SessionError::StaleImage(_))
    ));
    assert!(matches!(
        s.image_histogram(mask.handle, None),
        Err(SessionError::StaleImage(_))
    ));

    // A pinned image survives the next run under its own handle, without
    // a copy of its pixels; unpinning releases it; pins are bounded.
    let current = image_of(&second, "threshold");
    let pin = s
        .pin_image(current.handle, "threshold.image".into())
        .unwrap();
    assert_ne!(pin.info.handle, current.handle);
    assert_eq!(
        (pin.pinned_from, pin.label.as_str()),
        (current.handle, "threshold.image")
    );
    assert_eq!(
        (pin.info.width, pin.info.format),
        (current.width, current.format)
    );
    let third = s.run().unwrap();
    assert!(matches!(
        s.image(current.handle),
        Err(SessionError::StaleImage(_))
    ));
    let kept = s.image(pin.info.handle).unwrap();
    assert_eq!(
        kept.data(),
        s.image(image_of(&third, "threshold").handle)
            .unwrap()
            .data()
    );
    assert_eq!(s.pinned_images(), vec![pin.clone()]);
    assert_eq!(s.retained_images(), 5);
    assert_eq!(s.image_histogram(pin.info.handle, None).unwrap().pixels, 16);
    // A pin of a pin, or of a stale handle, is refused as stale.
    assert!(matches!(
        s.pin_image(pin.info.handle, "again".into()),
        Err(SessionError::StaleImage(_))
    ));
    let mut pins = vec![pin.info.handle];
    let fresh = image_of(&third, "threshold").handle;
    while pins.len() < ov_session::MAX_PINNED_IMAGES {
        pins.push(s.pin_image(fresh, "more".into()).unwrap().info.handle);
    }
    let error = ErrorView::from(&s.pin_image(fresh, "one too many".into()).unwrap_err());
    assert_eq!(error.kind, "pin_limit");
    s.unpin_image(pin.info.handle).unwrap();
    assert!(matches!(
        s.image(pin.info.handle),
        Err(SessionError::StaleImage(_))
    ));
    assert!(s.unpin_image(pin.info.handle).is_err());
    assert_eq!(s.pinned_images().len(), ov_session::MAX_PINNED_IMAGES - 1);

    s.close_document();
    assert_eq!(s.retained_images(), 0);
    assert!(s.pinned_images().is_empty());
    assert!(s.last_run().is_none());
}

#[test]
fn rejected_part_and_failed_inspection_stay_distinguishable() {
    let project = TempProject::new("validity");
    let mut s = session();
    s.open(&project.workflow()).unwrap();

    s.update_layout(LayoutUpdate::SetRunInput {
        id: interface("max_ratio"),
        value: Some(Literal::Float(0.5)),
    });
    let rejected = s.run().unwrap();
    assert_eq!(rejected.report.status, RunStatus::Completed);
    assert_eq!(
        published(&rejected, "pass"),
        ValueSummary::Scalar(Scalar::Bool(false))
    );

    s.update_layout(LayoutUpdate::SetRunInput {
        id: interface("image_path"),
        value: Some(Literal::String("missing.ppm".into())),
    });
    let failed = s.run().unwrap();
    assert_eq!(failed.report.status, RunStatus::Failed);
    assert!(matches!(
        failed.report.outputs[&interface("pass")].validity,
        Validity::Invalid { .. }
    ));
    assert_eq!(failed.report.nodes[0].status, NodeStatus::Failed);
    assert!(failed.report.nodes[0].error.is_some());
    assert_eq!(failed.report.nodes[1].status, NodeStatus::Skipped);
    assert!(failed.node_outputs.is_empty());
    assert_eq!(s.retained_images(), 0);
}

#[test]
fn run_results_record_their_revision_and_edits_make_them_stale() {
    let project = TempProject::new("stale");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let run = s.run().unwrap();
    assert_eq!(run.revision, s.revision());
    set_const(&mut s, "threshold", "threshold", Literal::Int(200));
    assert!(s.last_run().unwrap().revision < s.revision());
    let rerun = s.run().unwrap();
    assert_eq!(
        published(&rerun, "foreground_pixels"),
        ValueSummary::Scalar(Scalar::Int(11))
    );
}

#[test]
fn a_run_finishing_after_its_document_was_replaced_is_discarded() {
    let project = TempProject::new("superseded");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let job = s.begin_run().unwrap();
    s.new_document();
    let outcome = job.execute();
    assert!(matches!(
        s.finish_run(outcome),
        Err(SessionError::Superseded)
    ));
    assert!(s.last_run().is_none());
    assert_eq!(s.retained_images(), 0);
}

#[test]
fn run_inputs_of_the_wrong_type_are_reported_before_running() {
    let project = TempProject::new("run-input");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    s.update_layout(LayoutUpdate::SetRunInput {
        id: interface("threshold"),
        value: Some(Literal::String("high".into())),
    });
    let error = s.run().unwrap_err();
    assert!(matches!(error, SessionError::RunInput { .. }));
    assert_eq!(ErrorView::from(&error).kind, "run_input");
}

// ------------------------------------------------------------ variables

fn variable(id: &str) -> VariableId {
    VariableId::new(id).unwrap()
}

fn set_variable(s: &mut Session, id: &str, declaration: Variable) {
    s.apply(EditCommand::SetVariable {
        id: variable(id),
        variable: declaration,
    })
    .unwrap();
}

fn bind_variable(s: &mut Session, to: (&str, &str), id: &str) {
    s.apply(EditCommand::SetBinding {
        node: node(to.0),
        port: port(to.1),
        binding: Some(Binding::Variable(variable(id))),
    })
    .unwrap();
}

/// `nominal + tolerance`, published as `upper`.
fn limits_session() -> Session {
    let float: Type = core_types::FLOAT.into();
    let mut s = session();
    add(&mut s, "std.math.add");
    set_variable(
        &mut s,
        "nominal",
        Variable::constant(float.clone(), Literal::Float(10.0)).named("Nominal"),
    );
    set_variable(
        &mut s,
        "tolerance",
        Variable::configuration(float.clone(), Some(Literal::Float(0.5))).named("Tolerance"),
    );
    bind_variable(&mut s, ("add", "a"), "nominal");
    bind_variable(&mut s, ("add", "b"), "tolerance");
    publish(&mut s, "upper", float, ("add", "result"));
    s
}

#[test]
fn variables_are_declared_bound_and_executed() {
    let mut s = limits_session();
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert_eq!(state.workflow.variables.len(), 2);
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "upper"),
        ValueSummary::Scalar(Scalar::Float(10.5))
    );
}

#[test]
fn a_run_value_overrides_a_configuration_default_without_changing_the_workflow() {
    let mut s = limits_session();
    let revision = s.revision();
    s.update_layout(LayoutUpdate::SetRunVariable {
        id: variable("tolerance"),
        value: Some(Literal::Float(2.0)),
    });
    assert_eq!(s.revision(), revision);
    assert_eq!(
        s.workflow().variables[&variable("tolerance")].value,
        Some(Literal::Float(0.5))
    );
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "upper"),
        ValueSummary::Scalar(Scalar::Float(12.0))
    );

    // A value that does not fit the declared type is refused before running.
    s.update_layout(LayoutUpdate::SetRunVariable {
        id: variable("tolerance"),
        value: Some(Literal::String("wide".into())),
    });
    let error = s.run().unwrap_err();
    assert!(matches!(error, SessionError::RunVariable { .. }));
    assert_eq!(ErrorView::from(&error).kind, "run_variable");

    s.update_layout(LayoutUpdate::SetRunVariable {
        id: variable("tolerance"),
        value: None,
    });
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "upper"),
        ValueSummary::Scalar(Scalar::Float(10.5))
    );
}

#[test]
fn renaming_a_variable_keeps_every_binding() {
    let mut s = limits_session();
    let mut renamed = s.workflow().variables[&variable("tolerance")].clone();
    renamed.name = "Allowed deviation".into();
    set_variable(&mut s, "tolerance", renamed);
    assert!(s.state().valid);
    assert_eq!(
        s.workflow().nodes[&node("add")].inputs[&port("b")],
        Binding::Variable(variable("tolerance"))
    );
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "upper"),
        ValueSummary::Scalar(Scalar::Float(10.5))
    );
}

#[test]
fn variable_and_binding_changes_undo_and_redo() {
    let mut s = limits_session();
    let complete = s.workflow().clone();

    // Rebind to a constant, then change the variable's scope.
    set_const(&mut s, "add", "b", Literal::Float(1.0));
    let mut constant = complete.variables[&variable("tolerance")].clone();
    constant.scope = VariableScope::Constant;
    set_variable(&mut s, "tolerance", constant);
    let edited = s.workflow().clone();
    assert_ne!(edited, complete);

    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.workflow(), &complete);
    s.redo().unwrap();
    assert_eq!(
        s.workflow().nodes[&node("add")].inputs[&port("b")],
        Binding::Const(Literal::Float(1.0))
    );
    s.redo().unwrap();
    assert_eq!(s.workflow(), &edited);
}

#[test]
fn removing_a_variable_unbinds_it_and_undo_restores_the_bindings() {
    let mut s = limits_session();
    let before = s.workflow().clone();
    s.apply(EditCommand::RemoveVariable {
        id: variable("tolerance"),
    })
    .unwrap();
    assert!(
        !s.workflow().nodes[&node("add")]
            .inputs
            .contains_key(&port("b"))
    );
    assert!(
        s.state()
            .diagnostics
            .iter()
            .any(|d| d.code == "missing-input")
    );
    s.undo().unwrap();
    assert_eq!(s.workflow(), &before);

    let revision = s.revision();
    assert_eq!(
        s.apply(EditCommand::RemoveVariable {
            id: variable("nope"),
        })
        .unwrap_err()
        .to_string(),
        "the workflow declares no variable `nope`"
    );
    let error = s
        .apply(EditCommand::SetBinding {
            node: node("add"),
            port: port("a"),
            binding: Some(Binding::Variable(variable("nope"))),
        })
        .unwrap_err();
    assert!(matches!(
        error,
        SessionError::Edit(EditError::UnknownVariable(_))
    ));
    assert_eq!(s.revision(), revision);
}

#[test]
fn an_execution_variable_carries_a_node_result_to_its_readers() {
    let float: Type = core_types::FLOAT.into();
    let mut s = limits_session();
    add(&mut s, "std.value.identity");
    set_variable(
        &mut s,
        "upper",
        Variable::execution(
            float.clone(),
            Binding::Connection {
                node: node("add"),
                port: port("result"),
            },
        ),
    );
    bind_variable(&mut s, ("identity", "value"), "upper");
    publish(&mut s, "copy", float.clone(), ("identity", "result"));
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    // The generic node is typed from the variable's declared type.
    assert_eq!(
        state.node_types[&node("identity")].outputs[&port("result")],
        float
    );
    let run = s.run().unwrap();
    assert_eq!(
        published(&run, "copy"),
        ValueSummary::Scalar(Scalar::Float(10.5))
    );

    // A problem in a declaration is located at the variable.
    let mut broken = s.workflow().variables[&variable("upper")].clone();
    broken.source = None;
    set_variable(&mut s, "upper", broken);
    let state = s.state();
    assert!(!state.valid);
    let diagnostic = state
        .diagnostics
        .iter()
        .find(|d| d.code == "invalid-variable")
        .unwrap();
    assert_eq!(diagnostic.location.variable, Some(variable("upper")));
}

#[test]
fn variables_and_run_values_survive_save_and_reopen() {
    let project = TempProject::new("variables");
    let path = project.0.join("limits.ovflow.json");
    let mut s = limits_session();
    s.update_layout(LayoutUpdate::SetRunVariable {
        id: variable("tolerance"),
        value: Some(Literal::Float(2.0)),
    });
    // A run value for a variable that is not configurable is not kept.
    s.update_layout(LayoutUpdate::SetRunVariable {
        id: variable("nominal"),
        value: Some(Literal::Float(1.0)),
    });
    s.save(Some(&path)).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(r#""scope": "configuration""#), "{text}");
    assert!(
        !text.contains("2.0"),
        "run values belong to the layout: {text}"
    );

    let mut reopened = session();
    reopened.open(&path).unwrap();
    assert_eq!(reopened.workflow(), s.workflow());
    assert_eq!(
        reopened.layout().run_variables,
        BTreeMap::from([(variable("tolerance"), Literal::Float(2.0))])
    );
    let run = reopened.run().unwrap();
    assert_eq!(
        published(&run, "upper"),
        ValueSummary::Scalar(Scalar::Float(12.0))
    );
}

// ------------------------------------------------------------- contract

#[test]
fn frontend_contract_json_shapes() {
    // Commands exactly as the frontend sends them.
    let command: EditCommand = serde_json::from_str(
        r#"{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 100}}"#,
    )
    .unwrap();
    assert_eq!(
        command,
        EditCommand::SetBinding {
            node: node("threshold"),
            port: port("threshold"),
            binding: Some(Binding::Const(Literal::Int(100))),
        }
    );
    let command: EditCommand = serde_json::from_str(
        r#"{"op": "add_node", "node_type": "example.image.invert", "id": null, "position": {"x": 1.5, "y": 2}}"#,
    )
    .unwrap();
    assert!(matches!(command, EditCommand::AddNode { .. }));
    let update: LayoutUpdate =
        serde_json::from_str(r#"{"op": "set_run_input", "id": "threshold", "value": null}"#)
            .unwrap();
    assert!(matches!(
        update,
        LayoutUpdate::SetRunInput { value: None, .. }
    ));
    assert!(serde_json::from_str::<EditCommand>(r#"{"op": "format_disk"}"#).is_err());

    let project = TempProject::new("contract");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let state = serde_json::to_value(s.state()).unwrap();
    assert_eq!(state["valid"], true);
    assert_eq!(
        state["workflow"]["nodes"]["invert"]["type"],
        "example.image.invert"
    );
    assert_eq!(state["layout"]["run_inputs"]["image_path"], "sample.ppm");
    assert!(state["layout"]["nodes"]["load"]["x"].is_i64());

    let run = serde_json::to_value(s.run().unwrap()).unwrap();
    assert_eq!(run["report"]["status"], "completed");
    assert_eq!(
        run["report"]["outputs"]["pass"]["validity"]["state"],
        "valid"
    );
    assert!(run["report"]["nodes"][0]["duration_ns"].is_u64());
    let image = &run["node_outputs"]["gray"][0]["image"];
    assert!(image["handle"].is_u64());
    assert_eq!(image["format"], "gray8");
    // Images cross as metadata only: no pixel array anywhere in the payload.
    let text = run.to_string();
    assert!(
        text.len() < 4000,
        "unexpectedly large run payload: {} bytes",
        text.len()
    );

    let error = ErrorView::from(&s.image(ImageHandle(0)).unwrap_err());
    let error = serde_json::to_value(error).unwrap();
    assert_eq!(error["kind"], "stale_image");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("most recent run")
    );
}

// ---------------------------------------------------------- expressions

fn bind_expression(s: &mut Session, to: (&str, &str), text: &str) {
    s.apply(EditCommand::SetBinding {
        node: node(to.0),
        port: port(to.1),
        binding: Some(Binding::Expression(text.to_owned())),
    })
    .unwrap();
}

fn input_target(node_id: &str, port_id: &str) -> ExpressionTarget {
    ExpressionTarget::Input {
        node: node(node_id),
        port: port(port_id),
    }
}

#[test]
fn the_catalog_lists_the_functions_expressions_can_call() {
    let catalog = session().catalog();
    let signatures: Vec<&str> = catalog
        .functions
        .iter()
        .filter(|function| function.definition.id.as_str() == "abs")
        .map(|function| function.signature.as_str())
        .collect();
    assert_eq!(
        signatures,
        [
            "abs(x: core.int) -> core.int",
            "abs(x: core.float) -> core.float"
        ]
    );
    assert!(
        catalog
            .functions
            .iter()
            .all(|function| !function.definition.description.is_empty())
    );
}

#[test]
fn an_expression_binding_is_validated_executed_undone_and_redone() {
    let mut s = limits_session();
    let before = s.workflow().clone();
    bind_expression(&mut s, ("add", "b"), "max(tolerance, 0.1) * 2");
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert_eq!(
        state.node_types[&node("add")].expressions[&port("b")],
        Type::from(core_types::FLOAT)
    );
    assert_eq!(
        published(&s.run().unwrap(), "upper"),
        ValueSummary::Scalar(Scalar::Float(11.0))
    );
    let bound = s.workflow().clone();

    s.undo().unwrap();
    assert_eq!(s.workflow(), &before);
    assert_eq!(
        published(&s.run().unwrap(), "upper"),
        ValueSummary::Scalar(Scalar::Float(10.5))
    );
    s.redo().unwrap();
    assert_eq!(s.workflow(), &bound);

    // Editing the text is one undo step as well.
    bind_expression(&mut s, ("add", "b"), "tolerance + nominal");
    assert_eq!(
        published(&s.run().unwrap(), "upper"),
        ValueSummary::Scalar(Scalar::Float(20.5))
    );
    s.undo().unwrap();
    assert_eq!(s.workflow(), &bound);
}

#[test]
fn an_invalid_expression_is_stored_and_reported_not_rejected() {
    let mut s = limits_session();
    bind_expression(&mut s, ("add", "b"), "tolerance +");
    let state = s.state();
    assert!(!state.valid);
    let diagnostic = state
        .diagnostics
        .iter()
        .find(|d| d.code == "expression-syntax")
        .unwrap();
    assert_eq!(diagnostic.location.node, Some(node("add")));
    assert_eq!(diagnostic.location.port, Some(port("b")));
    assert!(matches!(s.run(), Err(SessionError::Invalid { .. })));
}

#[test]
fn an_expression_is_checked_without_changing_the_document() {
    let s = limits_session();
    let revision = s.revision();
    let before = s.workflow().clone();

    let good = s
        .check_expression(&input_target("add", "b"), "round(tolerance) + 1")
        .unwrap();
    assert!(good.valid, "{:?}", good.problems);
    // An integer result is converted where a float is expected.
    assert_eq!(good.ty, Some(core_types::FLOAT.into()));
    assert_eq!(good.expected, Some(core_types::FLOAT.into()));
    assert_eq!(good.variables, [variable("tolerance")]);
    assert!(good.inputs.is_empty() && good.nodes.is_empty());

    let text = "\"é\" + tolerance\n  + nope";
    let bad = s.check_expression(&input_target("add", "b"), text).unwrap();
    assert!(!bad.valid);
    assert_eq!(bad.ty, None);
    let found: Vec<Located<'_>> = bad
        .problems
        .iter()
        .map(|p| (p.code.as_str(), p.start, p.line, p.column))
        .collect();
    // Offsets count UTF-16 units: `é` is one unit but two bytes, so `nope`
    // is at 20 and not at byte 21.
    assert_eq!(
        found,
        [
            ("type-mismatch", Some(0), Some(1), Some(1)),
            ("unknown-variable", Some(20), Some(2), Some(5)),
        ]
    );

    let wrong = s
        .check_expression(&input_target("add", "b"), "tolerance > 1")
        .unwrap();
    assert!(!wrong.valid);
    assert_eq!(wrong.ty, Some(core_types::BOOL.into()));
    assert_eq!(wrong.problems[0].code, "type-mismatch");
    assert_eq!(wrong.problems[0].start, None);

    let cyclic = s
        .check_expression(&input_target("add", "b"), "$add.result")
        .unwrap();
    assert!(cyclic.problems.iter().any(|p| p.code == "cycle"));
    assert_eq!(cyclic.nodes, [node("add")]);

    assert!(matches!(
        s.check_expression(&input_target("nope", "b"), "1"),
        Err(SessionError::Edit(_))
    ));
    assert_eq!(s.revision(), revision);
    assert_eq!(s.workflow(), &before);
}

#[test]
fn a_variable_can_be_computed_by_an_expression_and_checked_before_it_is() {
    let float: Type = core_types::FLOAT.into();
    let mut s = limits_session();
    set_variable(
        &mut s,
        "span",
        Variable::execution(
            float.clone(),
            Binding::Expression("tolerance * 2".to_owned()),
        ),
    );
    bind_variable(&mut s, ("add", "b"), "span");
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert_eq!(state.variable_expressions[&variable("span")], float);
    assert_eq!(
        published(&s.run().unwrap(), "upper"),
        ValueSummary::Scalar(Scalar::Float(11.0))
    );

    let target = ExpressionTarget::Variable {
        variable: variable("span"),
    };
    let check = s.check_expression(&target, "span + 1").unwrap();
    assert!(check.problems.iter().any(|p| p.code == "variable-cycle"));
    let check = s.check_expression(&target, "nominal / 4").unwrap();
    assert!(check.valid, "{:?}", check.problems);
    assert_eq!(check.expected, Some(float));
    assert_eq!(check.variables, [variable("nominal")]);
}

#[test]
fn generated_positions_follow_expression_dependencies() {
    let mut s = session();
    add(&mut s, "std.math.add");
    add(&mut s, "std.math.add");
    let ids: Vec<NodeId> = s.workflow().nodes.keys().cloned().collect();
    // The first node reads the second through an expression.
    bind_expression(
        &mut s,
        (ids[0].as_str(), "a"),
        &format!("$`{}`.result * 2", ids[1]),
    );
    let dir = std::env::temp_dir().join(format!("ov-session-exprlayout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.ovflow.json");
    s.save(Some(&path)).unwrap();
    std::fs::remove_file(layout_path(&path)).unwrap();
    let mut reopened = session();
    reopened.open(&path).unwrap();
    let layout = reopened.layout();
    assert!(
        layout.nodes[&ids[0]].x > layout.nodes[&ids[1]].x,
        "{:?}",
        layout.nodes
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generated_positions_leave_room_for_every_port_a_node_draws() {
    // Two nodes of one column whose ports are unbound (defaults): each is
    // drawn with a row per port, so the second must start below the first.
    let mut s = session();
    add(&mut s, "std.draw.dimension");
    add(&mut s, "std.draw.dimension");
    let ids: Vec<NodeId> = s.workflow().nodes.keys().cloned().collect();
    let dir = std::env::temp_dir().join(format!("ov-session-portlayout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.ovflow.json");
    s.save(Some(&path)).unwrap();
    std::fs::remove_file(layout_path(&path)).unwrap();
    let mut reopened = session();
    reopened.open(&path).unwrap();
    let layout = reopened.layout();
    let (a, b) = (&layout.nodes[&ids[0]], &layout.nodes[&ids[1]]);
    assert_eq!(a.x, b.x);
    // Seven ports (start, end, colour, label, line, fill; drawing) of 20 px.
    assert!((a.y - b.y).abs() >= 74 + 7 * 20, "{:?}", layout.nodes);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A problem's code, UTF-16 start, line and column.
type Located<'a> = (&'a str, Option<u32>, Option<u32>, Option<u32>);

#[test]
fn a_file_changed_by_another_program_is_not_overwritten_by_an_ordinary_save() {
    let project = TempProject::new("external");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Unchanged);

    // A local edit that is not saved yet.
    s.apply(EditCommand::SetMetadata {
        name: "mine".into(),
        description: String::new(),
    })
    .unwrap();
    // Meanwhile another program changes the file.
    let mut theirs = ov_engine::Workflow::load(&project.workflow()).unwrap();
    theirs.description = "changed outside".into();
    theirs.save(&project.workflow()).unwrap();
    let on_disk = std::fs::read(project.workflow()).unwrap();
    let actual = match s.disk_status().unwrap() {
        ov_session::DiskStatus::Modified { actual } => actual,
        other => panic!("not detected: {other:?}"),
    };
    assert_eq!(actual, ov_engine::fnv1a64(&on_disk));

    // The ordinary save is refused and writes nothing.
    let error = s.save(None).unwrap_err();
    assert!(
        matches!(&error, SessionError::ExternallyModified { actual: a, .. } if *a == actual),
        "{error:?}"
    );
    assert_eq!(ErrorView::from(&error).kind, "externally_modified");
    assert_eq!(std::fs::read(project.workflow()).unwrap(), on_disk);
    assert!(s.state().dirty);

    // Reloading shows their version as one change; undo brings back the
    // local edit, which is then unsaved again.
    let revision = s.revision();
    assert!(s.reload().unwrap());
    assert_eq!(s.revision(), revision + 1);
    let state = s.state();
    assert_eq!(state.workflow.description, "changed outside");
    assert!(!state.dirty && state.can_undo);
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Unchanged);
    s.undo().unwrap();
    assert_eq!(s.state().workflow.name, "mine");
    assert!(s.state().dirty);

    // Saving now is the person's decision against a file they have seen:
    // allowed, since the session read the current file when reloading.
    s.save(None).unwrap();
    let saved = ov_engine::Workflow::load(&project.workflow()).unwrap();
    assert_eq!(saved.name, "mine");
    assert_eq!(saved.description, "");

    // Changed again outside: an explicit overwrite replaces it.
    std::fs::write(
        project.workflow(),
        std::fs::read_to_string(project.workflow())
            .unwrap()
            .replace("\"mine\"", "\"other\""),
    )
    .unwrap();
    assert!(matches!(
        s.save(None),
        Err(SessionError::ExternallyModified { .. })
    ));
    s.save_overwriting(None).unwrap();
    assert_eq!(
        ov_engine::Workflow::load(&project.workflow()).unwrap().name,
        "mine"
    );
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Unchanged);
}

#[test]
fn a_deleted_file_is_saved_again_and_save_as_is_not_a_conflict() {
    let project = TempProject::new("deleted");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    std::fs::remove_file(project.workflow()).unwrap();
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Missing);
    s.save(None).unwrap();
    assert!(project.workflow().exists());
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Unchanged);

    // Saving under another name follows that file from then on.
    let copy = project.0.join("copy.ovflow.json");
    s.save(Some(&copy)).unwrap();
    assert_eq!(s.disk_status().unwrap(), ov_session::DiskStatus::Unchanged);
    // A reload of an unchanged file changes nothing and adds no undo step.
    assert!(!s.reload().unwrap());
    assert!(!s.state().can_undo);
    let mut fresh = session();
    assert_eq!(
        fresh.disk_status().unwrap(),
        ov_session::DiskStatus::Unsaved
    );
    assert!(matches!(fresh.reload(), Err(SessionError::NoPath)));
}

/// A run request supplies inputs for one run without touching the layout,
/// is limited by its budget and stopped by its cancellation token; inputs
/// the workflow does not declare are refused.
#[test]
fn a_run_request_sets_inputs_budget_and_cancellation_for_one_run() {
    let project = TempProject::new("run-request");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let request = ov_session::RunRequest {
        inputs: [
            (
                interface("image_path"),
                Literal::String("sample.ppm".into()),
            ),
            (interface("threshold"), Literal::Int(1)),
        ]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    let job = s.begin_run_with(&request).unwrap();
    let run = s.finish_run(job.execute()).unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    let layout_inputs = s.layout().run_inputs.clone();
    assert!(
        !layout_inputs.contains_key(&interface("threshold")),
        "the layout is unchanged"
    );

    // A budget of one operation stops the run.
    let limited = ov_session::RunRequest {
        budget: ov_engine::Budget {
            max_operations: Some(1),
            ..Default::default()
        },
        ..request.clone()
    };
    let job = s.begin_run_with(&limited).unwrap();
    let run = s.finish_run(job.execute()).unwrap();
    assert_eq!(run.report.status, ov_engine::RunStatus::Failed);
    // A cancelled token stops it before the first node.
    let cancel = ov_core::CancellationToken::new();
    cancel.cancel();
    let cancelled = ov_session::RunRequest {
        cancel: Some(cancel),
        ..request.clone()
    };
    let job = s.begin_run_with(&cancelled).unwrap();
    let run = s.finish_run(job.execute()).unwrap();
    assert_ne!(run.report.status, ov_engine::RunStatus::Completed);
    // An undeclared input is an error, not ignored.
    let unknown = ov_session::RunRequest {
        inputs: [(interface("nope"), Literal::Int(1))].into_iter().collect(),
        ..Default::default()
    };
    assert!(matches!(
        s.begin_run_with(&unknown),
        Err(SessionError::RunInput { .. })
    ));
}

#[test]
fn copied_nodes_paste_with_fresh_ids_and_their_connections_as_one_change() {
    let project = TempProject::new("clipboard");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let before = s.run().unwrap();
    let nodes_before = s.workflow().nodes.len();

    // `count` reads `threshold` (not copied); `ratio` reads `count` (copied).
    let fragment = s.copy_nodes(None, &[node("count"), node("ratio")]).unwrap();
    assert_eq!(fragment.nodes.len(), 2);
    // A fragment is plain data: it survives a round trip through JSON.
    let json = serde_json::to_string(&fragment).unwrap();
    let fragment: ov_session::Fragment = serde_json::from_str(&json).unwrap();
    let commands = s
        .paste_commands(None, &fragment, ov_session::Position { x: 40.0, y: 40.0 })
        .unwrap();
    let revision = s.revision();
    s.transact(Some(revision), commands).unwrap();
    assert_eq!(s.revision(), revision + 1, "one change");
    assert_eq!(s.workflow().nodes.len(), nodes_before + 2);
    let ratio = &s.workflow().nodes[&node("ratio_2")];
    // The copy of `ratio` reads the copy of `count`, which reads the
    // original `threshold`: the graph stays connected and valid.
    assert!(matches!(
        &ratio.inputs[&port("a")],
        ov_engine::Binding::Connection { node: n, .. } if *n == node("count_2")
    ));
    assert!(matches!(
        &s.workflow().nodes[&node("count_2")].inputs[&port("image")],
        ov_engine::Binding::Connection { node: n, .. } if *n == node("threshold")
    ));
    assert!(
        s.diagnostics()
            .iter()
            .all(|d| d.severity != ov_core::Severity::Error),
        "{:?}",
        s.diagnostics()
    );
    // Pasting does not change what the workflow computes.
    let after = s.run().unwrap();
    assert_eq!(published(&after, "ratio"), published(&before, "ratio"));
    // One undo removes both nodes.
    s.undo().unwrap();
    assert_eq!(s.workflow().nodes.len(), nodes_before);

    // Pasted into a new document, connections to nodes that are not there
    // are dropped: the inputs fall back to their defaults.
    s.new_document();
    let commands = s
        .paste_commands(None, &fragment, ov_session::Position { x: 0.0, y: 0.0 })
        .unwrap();
    s.transact(None, commands).unwrap();
    let count = &s.workflow().nodes[&node("count")];
    assert!(!count.inputs.contains_key(&port("image")));
    assert!(matches!(
        &s.workflow().nodes[&node("ratio")].inputs[&port("b")],
        ov_engine::Binding::Connection { node: n, .. } if *n == node("count")
    ));
}

#[test]
fn pasted_expressions_follow_the_copied_nodes() {
    let project = TempProject::new("clipboard-expressions");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    s.apply(EditCommand::SetBinding {
        node: node("ratio"),
        port: port("a"),
        binding: Some(ov_engine::Binding::Expression("$count.count + 0".into())),
    })
    .unwrap();
    let fragment = s.copy_nodes(None, &[node("count"), node("ratio")]).unwrap();
    let commands = s
        .paste_commands(None, &fragment, ov_session::Position { x: 0.0, y: 0.0 })
        .unwrap();
    s.transact(None, commands).unwrap();
    assert_eq!(
        s.workflow().nodes[&node("ratio_2")].inputs[&port("a")],
        ov_engine::Binding::Expression("$count_2.count + 0".into())
    );
    // The original still reads the original.
    assert_eq!(
        s.workflow().nodes[&node("ratio")].inputs[&port("a")],
        ov_engine::Binding::Expression("$count.count + 0".into())
    );
    // Unknown nodes are refused, and nothing is copied.
    assert!(s.copy_nodes(None, &[node("nowhere")]).is_err());
}

/// A debug run through the session pauses in the one real run; the paused
/// view carries the values computed so far, images with handles, and the
/// finished run is stored like any other.
#[test]
fn a_debug_run_pauses_and_presents_the_values_computed_so_far() {
    use ov_engine::{BreakWhen, Breakpoint, DebugCommand, DebugControl};
    let project = TempProject::new("debug-run");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let control = DebugControl::new(
        [Breakpoint::new(node("threshold"), BreakWhen::Before)],
        false,
    );
    let request = ov_session::RunRequest {
        inputs: [(
            interface("image_path"),
            Literal::String("sample.ppm".into()),
        )]
        .into_iter()
        .collect(),
        debug: Some(std::sync::Arc::clone(&control)),
        ..Default::default()
    };
    let job = s.begin_run_with(&request).unwrap();
    let worker = std::thread::spawn(move || job.execute());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let point = loop {
        if let Some(point) = control.paused() {
            break point;
        }
        assert!(std::time::Instant::now() < deadline, "no pause");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let view = s.pause_view(point.clone());
    assert_eq!(view.node, node("threshold"));
    assert!(view.frames.is_empty());
    assert!(view.around.is_empty(), "no graph around the workflow's own");
    assert!(!view.node_outputs.contains_key(&node("threshold")));
    let gray = &view.node_outputs[&node("gray")][0];
    let handle = gray.image.as_ref().expect("an image").handle;
    assert!(s.image(handle).is_ok(), "the paused image can be fetched");
    // A newer view of the pause releases the images of the previous one.
    let again = s.pause_view(point);
    assert!(s.image(handle).is_err());
    let newer = again.node_outputs[&node("gray")][0]
        .image
        .as_ref()
        .unwrap()
        .handle;
    assert!(s.image(newer).is_ok());

    assert!(control.command(DebugCommand::Continue));
    let run = s.finish_run(worker.join().unwrap()).unwrap();
    assert_eq!(run.report.status, ov_engine::RunStatus::Completed);
    assert!(run.node_outputs.contains_key(&node("threshold")));
    assert!(s.image(newer).is_err(), "a finished run replaces the pause");
}

#[test]
fn a_workflow_from_a_template_is_a_new_file_and_the_template_is_never_written() {
    let project = TempProject::new("template");
    let template = project.workflow();
    let template_bytes = std::fs::read(&template).unwrap();
    let layout_bytes = std::fs::read(project.layout()).unwrap();
    let target = project.0.join("line_7.ovflow.json");
    let mut s = session();
    s.new_from_template(&template, &target).unwrap();
    assert_eq!(s.path(), Some(target.as_path()));
    assert!(!s.is_dirty(), "the new file holds the document");
    let state = s.state();
    let from =
        ov_engine::Workflow::from_json(std::str::from_utf8(&template_bytes).unwrap()).unwrap();
    assert_eq!(
        state.workflow.nodes.keys().collect::<Vec<_>>(),
        from.nodes.keys().collect::<Vec<_>>(),
        "identifiers are kept"
    );
    assert!(
        layout_path(&target).exists(),
        "the layout is copied with it"
    );
    // Editing and saving the new document never touches the template.
    add(&mut s, "std.math.add");
    s.save(None).unwrap();
    assert_eq!(std::fs::read(&template).unwrap(), template_bytes);
    assert_eq!(std::fs::read(project.layout()).unwrap(), layout_bytes);
    // An existing file is never replaced, the template included.
    for existing in [&target, &template] {
        let error = s.new_from_template(&template, existing).unwrap_err();
        assert_eq!(ov_session::ErrorView::from(&error).kind, "file_exists");
    }
    assert_eq!(
        s.path(),
        Some(target.as_path()),
        "a refused template leaves the document open"
    );
}

#[test]
fn comments_and_layout_steps_share_one_history_with_document_edits() {
    let project = TempProject::new("comments");
    let mut s = session();
    s.open(&project.workflow()).unwrap();
    let workflow_before = std::fs::read(project.workflow()).unwrap();
    let revision = s.state().revision;
    let comment = |text: &str| ov_session::CanvasComment {
        text: text.to_owned(),
        x: 10,
        y: -20,
        width: Some(10),
        color: Some("#ffcc00".into()),
    };
    // 1: a comment (layout), 2: an edit (document), 3: a move (layout).
    s.update_layout(LayoutUpdate::SetComment {
        id: "c1".into(),
        comment: Some(comment("Threshold chosen on the 2026 samples")),
    });
    assert_eq!(
        s.layout().comments["c1"].width,
        Some(80),
        "the width is bounded"
    );
    add(&mut s, "std.math.add");
    let mut positions = BTreeMap::new();
    positions.insert(node("load"), Position { x: 500.0, y: 500.0 });
    s.update_layout(LayoutUpdate::MoveNodes { positions });
    assert_eq!(s.state().revision, revision + 1);

    // Undo goes back through them in the opposite order.
    s.undo().unwrap();
    assert_ne!(s.layout().nodes[&node("load")].x, 500, "the move first");
    assert_eq!(s.state().revision, revision + 1);
    s.undo().unwrap();
    assert_eq!(s.state().revision, revision + 2, "then the edit");
    assert!(s.layout().comments.contains_key("c1"));
    s.undo().unwrap();
    assert!(s.layout().comments.is_empty(), "then the comment");
    s.redo().unwrap();
    assert!(s.layout().comments.contains_key("c1"));
    // A new change after an undo drops what could be redone.
    s.update_layout(LayoutUpdate::SetComment {
        id: "c1".into(),
        comment: Some(comment("Changed")),
    });
    assert!(!s.state().can_redo);

    // An empty comment is removed; comments are saved in the layout
    // (version 4) and never in the workflow file.
    s.update_layout(LayoutUpdate::SetComment {
        id: "c2".into(),
        comment: Some(comment("  ")),
    });
    assert!(!s.layout().comments.contains_key("c2"));
    s.save(None).unwrap();
    assert_eq!(std::fs::read(project.workflow()).unwrap(), workflow_before);
    let layout = std::fs::read_to_string(project.layout()).unwrap();
    assert!(layout.contains("\"format_version\": 4") && layout.contains("Changed"));
    let mut again = session();
    again.open(&project.workflow()).unwrap();
    assert_eq!(again.layout().comments["c1"].text, "Changed");
}

/// Looking at another part of the canvas is nothing to lose; a node that was
/// moved is, and a workflow that was never saved as soon as it holds anything.
#[test]
fn what_closing_would_lose() {
    let project = TempProject::new("unsaved");
    let mut s = session();
    assert!(!s.has_unsaved_work());
    s.open(&project.workflow()).unwrap();
    s.update_layout(LayoutUpdate::SetViewport {
        viewport: Viewport {
            x: 12.0,
            y: 7.0,
            zoom: 0.5,
        },
    });
    assert!(s.is_layout_dirty() && !s.has_unsaved_work());

    let node = s.workflow().nodes.keys().next().unwrap().clone();
    s.update_layout(LayoutUpdate::MoveNodes {
        positions: BTreeMap::from([(node, Position { x: 901.0, y: -33.0 })]),
    });
    assert!(s.has_unsaved_work());
    s.save(None).unwrap();
    assert!(!s.has_unsaved_work());
}
