//! Editing, validating, laying out and running subgraphs through the
//! session, headlessly, with commands written as a client would send them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{NodeId, PortId, Registry, Scalar, SubgraphId, ValueSummary, core_types};
use ov_engine::{NodeKind, RunStatus, Validity};
use ov_session::{
    EditCommand, EditError, ExpressionTarget, Layout, LayoutUpdate, PortDirection, Position,
    Session, SessionError, layout_path,
};
use serde_json::json;

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn command(value: serde_json::Value) -> EditCommand {
    serde_json::from_value(value).unwrap()
}

fn within(subgraph: &str, value: serde_json::Value) -> EditCommand {
    command(json!({"op": "within", "subgraph": subgraph, "command": value}))
}

fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}

fn subgraph(id: &str) -> SubgraphId {
    SubgraphId::new(id).unwrap()
}

/// `scale(x: float, factor: float = 2) -> (y: float)`, then a workflow
/// that runs it twice in a row and publishes the result.
fn build(session: &mut Session) {
    let float = json!("core.float");
    session
        .transact(
            None,
            vec![
                command(json!({"op": "set_subgraph", "id": "scale", "name": "Scale",
                    "description": "Multiplies by a factor."})),
                within(
                    "scale",
                    json!({"op": "set_workflow_input", "id": "x", "input": {"type": float}}),
                ),
                within(
                    "scale",
                    json!({"op": "set_workflow_input", "id": "factor",
                        "input": {"type": float, "default": 2.0}}),
                ),
                within(
                    "scale",
                    json!({"op": "add_node", "node_type": "std.math.multiply", "id": "times",
                        "position": null}),
                ),
                within(
                    "scale",
                    json!({"op": "set_binding", "node": "times", "port": "a",
                        "binding": {"input": "x"}}),
                ),
                within(
                    "scale",
                    json!({"op": "set_binding", "node": "times", "port": "b",
                        "binding": {"input": "factor"}}),
                ),
                within(
                    "scale",
                    json!({"op": "set_workflow_output", "id": "y", "output": {"type": float,
                        "source": {"node": "times", "port": "result"}}}),
                ),
                command(json!({"op": "set_workflow_input", "id": "value",
                    "input": {"type": float, "default": 1.5}})),
                command(
                    json!({"op": "insert_node", "id": null, "position": {"x": 40, "y": 80},
                    "node": {"call": "scale", "inputs": {"x": {"input": "value"}}}}),
                ),
                command(json!({"op": "insert_node", "id": "again", "position": null,
                    "node": {"call": "scale", "inputs": {"factor": {"const": 10}}}})),
                command(
                    json!({"op": "connect", "from_node": "scale", "from_port": "y",
                    "to_node": "again", "to_port": "x"}),
                ),
                command(
                    json!({"op": "set_workflow_output", "id": "result", "output": {
                    "type": float, "source": {"node": "again", "port": "y"}}}),
                ),
            ],
        )
        .unwrap();
}

#[test]
fn a_subgraph_is_built_called_and_run_with_commands_alone() {
    let mut s = session();
    build(&mut s);
    assert_eq!(s.revision(), 1, "one transaction, one revision");

    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    // A call node is named after its subgraph and described by it.
    assert!(matches!(
        &state.workflow.nodes[&node("scale")].kind,
        NodeKind::Call { subgraph } if subgraph.as_str() == "scale"
    ));
    let definition = &state.definitions[&node("scale")];
    assert_eq!(definition.display_name, "Scale");
    assert_eq!(definition.description, "Multiplies by a factor.");
    assert_eq!(definition.inputs.len(), 2);
    assert_eq!(
        state.node_types[&node("again")].outputs[&PortId::from_static("y")],
        ov_core::Type::from(core_types::FLOAT)
    );
    // The inside of the subgraph is analysed like the workflow's own graph.
    let inside = &state.subgraphs[&subgraph("scale")];
    assert_eq!(
        inside.node_types[&node("times")].inputs[&PortId::from_static("a")],
        ov_core::Type::from(core_types::FLOAT)
    );

    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    let result = &run.report.outputs[&ov_core::InterfaceId::from_static("result")];
    assert_eq!(result.validity, Validity::Valid);
    assert_eq!(
        result.value.as_ref().unwrap().summary(),
        ValueSummary::Scalar(Scalar::Float(30.0))
    );
    // The run reports what happened inside each call.
    let first = &run.report.nodes[0];
    assert_eq!(first.node.as_str(), "scale");
    assert_eq!(first.nested[0].nodes[0].node.as_str(), "times");

    s.undo().unwrap();
    assert!(s.workflow().subgraphs.is_empty() && s.workflow().nodes.is_empty());
    s.redo().unwrap();
    assert!(s.state().valid);
}

#[test]
fn nodes_of_a_subgraph_are_laid_out_on_their_own_canvas() {
    let dir = std::env::temp_dir().join(format!("ov-session-subgraphs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("scaled.ovflow.json");

    let mut s = session();
    build(&mut s);
    let layout = s.layout();
    assert_eq!(
        (
            layout.nodes[&node("scale")].x,
            layout.nodes[&node("scale")].y
        ),
        (40, 80)
    );
    assert!(layout.nodes.contains_key(&node("again")));
    assert!(!layout.nodes.contains_key(&node("times")));
    assert!(
        layout.subgraphs[&subgraph("scale")]
            .nodes
            .contains_key(&node("times"))
    );

    s.save(Some(&path)).unwrap();
    let revision = s.revision();
    s.update_layout(LayoutUpdate::Within {
        subgraph: subgraph("scale"),
        update: Box::new(LayoutUpdate::MoveNodes {
            positions: [(node("times"), Position { x: 300.0, y: 20.0 })].into(),
        }),
    });
    // Moving a node inside a subgraph is a layout change like any other.
    assert_eq!(s.revision(), revision);
    assert!(!s.is_dirty() && s.is_layout_dirty());
    let workflow_before = std::fs::read(&path).unwrap();
    s.save(None).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), workflow_before);

    let text = std::fs::read_to_string(layout_path(&path)).unwrap();
    assert!(text.contains(r#""format_version": 2"#), "{text}");
    let saved = Layout::from_json(&text).unwrap();
    assert_eq!(
        saved.subgraphs[&subgraph("scale")].nodes[&node("times")].x,
        300
    );

    let mut reopened = session();
    reopened.open(&path).unwrap();
    let state = reopened.state();
    assert!(state.valid && !state.dirty && !state.layout_dirty);
    assert_eq!(state.layout, saved);
    assert_eq!(state.workflow, *s.workflow());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn commands_about_subgraphs_are_checked_referentially() {
    let mut s = session();
    build(&mut s);
    let revision = s.revision();
    let edit = |s: &mut Session, value: serde_json::Value| match s.apply(command(value)) {
        Err(SessionError::Edit(error)) => error,
        other => panic!("expected an edit error, got {other:?}"),
    };

    let add = json!({"op": "add_node", "node_type": "std.math.add", "id": null, "position": null});
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "within", "subgraph": "ghost", "command": add})
        ),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "insert_node", "id": null, "position": null, "node": {"call": "ghost"}})
        ),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "insert_node", "id": null, "position": null,
                "node": {"type": "not.registered", "type_version": 1}})
        ),
        EditError::UnknownNodeType(ov_core::NodeTypeId::from_static("not.registered"))
    );
    // The ports of a call are those of its subgraph.
    assert!(matches!(
        edit(
            &mut s,
            json!({"op": "set_binding", "node": "again", "port": "nothing",
                "binding": {"const": 1}})
        ),
        EditError::UnknownInputPort { .. }
    ));
    assert!(matches!(
        edit(
            &mut s,
            json!({"op": "connect", "from_node": "scale", "from_port": "nothing",
                "to_node": "again", "to_port": "x"})
        ),
        EditError::UnknownOutputPort { .. }
    ));
    // Inside a subgraph only the subgraph's own things can be named.
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "within", "subgraph": "scale", "command": {"op": "set_binding",
                "node": "times", "port": "a", "binding": {"input": "value"}}})
        ),
        EditError::UnknownWorkflowInput(ov_core::InterfaceId::from_static("value"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "within", "subgraph": "scale", "command": {"op": "set_metadata",
                "name": "x", "description": ""}})
        ),
        EditError::NotAGraphCommand
    );
    assert!(matches!(
        edit(&mut s, json!({"op": "remove_subgraph", "id": "scale"})),
        EditError::SubgraphInUse { user, .. } if user == "node `again`"
    ));
    assert_eq!(
        edit(&mut s, json!({"op": "remove_subgraph", "id": "ghost"})),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
    assert_eq!(s.revision(), revision, "nothing was changed");

    // Once nothing runs it, the subgraph can go.
    s.transact(
        Some(revision),
        vec![
            command(json!({"op": "remove_nodes", "nodes": ["scale", "again"]})),
            command(json!({"op": "remove_subgraph", "id": "scale"})),
        ],
    )
    .unwrap();
    assert!(s.workflow().subgraphs.is_empty());
    assert!(s.state().valid);
}

#[test]
fn changing_an_interface_is_reported_where_the_subgraph_is_used() {
    let mut s = session();
    build(&mut s);
    s.apply(within(
        "scale",
        json!({"op": "remove_workflow_input", "id": "factor"}),
    ))
    .unwrap();
    let state = s.state();
    assert!(!state.valid);
    let found: Vec<_> = state
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.location.subgraph.as_ref().map(SubgraphId::as_str),
                d.location.node.as_ref().map(NodeId::as_str),
                d.code,
            )
        })
        .collect();
    // The caller still binds the input that is gone; inside, the node that
    // read it has lost its binding.
    assert_eq!(
        found,
        [
            (None, Some("again"), "unknown-input-port"),
            (Some("scale"), Some("times"), "missing-input"),
        ]
    );
    s.undo().unwrap();
    assert!(s.state().valid);
}

#[test]
fn candidates_and_expressions_are_checked_inside_a_subgraph() {
    let mut s = session();
    build(&mut s);
    s.apply(within(
        "scale",
        json!({"op": "add_node", "node_type": "std.math.add", "id": "plus", "position": null}),
    ))
    .unwrap();
    let scale = subgraph("scale");
    let from_times = s.connection_candidates_in(
        Some(&scale),
        &node("times"),
        &PortId::from_static("result"),
        PortDirection::Output,
    );
    let ports: Vec<_> = from_times
        .iter()
        .map(|p| format!("{}.{}", p.node, p.port))
        .collect();
    assert_eq!(ports, ["plus.a", "plus.b"]);
    // In the workflow's own graph the call nodes take part with the ports
    // of the subgraph.
    let from_call = s.connection_candidates(
        &node("scale"),
        &PortId::from_static("y"),
        PortDirection::Output,
    );
    let ports: Vec<_> = from_call
        .iter()
        .map(|p| format!("{}.{}", p.node, p.port))
        .collect();
    assert_eq!(ports, ["again.factor", "again.x"]);

    let target = ExpressionTarget::Input {
        node: node("plus"),
        port: PortId::from_static("a"),
    };
    let good = s
        .check_expression_in(Some(&scale), &target, "@x * @factor + $times.result")
        .unwrap();
    assert!(good.valid, "{:?}", good.problems);
    assert_eq!(good.ty, Some(core_types::FLOAT.into()));
    // `value` is an input of the workflow, not of the subgraph.
    let bad = s
        .check_expression_in(Some(&scale), &target, "@value + $again.y")
        .unwrap();
    let codes: Vec<_> = bad.problems.iter().map(|p| p.code.as_str()).collect();
    assert_eq!(codes, ["unknown-workflow-input", "unknown-source-node"]);
    assert!(matches!(
        s.check_expression_in(Some(&subgraph("ghost")), &target, "1"),
        Err(SessionError::Edit(EditError::UnknownSubgraph(_)))
    ));
}

#[test]
fn an_order_between_nodes_is_set_and_follows_removals() {
    let mut s = session();
    for id in ["a", "b", "c"] {
        s.apply(command(
            json!({"op": "add_node", "node_type": "std.math.add", "id": id,
            "position": null}),
        ))
        .unwrap();
    }
    s.apply(command(
        json!({"op": "set_order", "node": "a", "after": ["b", "c"]}),
    ))
    .unwrap();
    assert_eq!(s.workflow().nodes[&node("a")].after.len(), 2);
    assert!(matches!(
        s.apply(command(
            json!({"op": "set_order", "node": "a", "after": ["ghost"]})
        )),
        Err(SessionError::Edit(EditError::UnknownNode(_)))
    ));
    s.apply(command(json!({"op": "remove_nodes", "nodes": ["b"]})))
        .unwrap();
    let after: Vec<_> = s.workflow().nodes[&node("a")].after.iter().collect();
    assert_eq!(after, [&node("c")]);
    // A circular order is a cycle like any other.
    s.apply(command(
        json!({"op": "set_order", "node": "c", "after": ["a"]}),
    ))
    .unwrap();
    let codes: Vec<_> = s.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"cycle"), "{codes:?}");
}

#[test]
fn subgraphs_are_indexed_as_functions_with_their_uses_and_dependencies() {
    let mut s = session();
    build(&mut s);
    // `twice` runs `scale` inside its own graph.
    s.transact(
        None,
        vec![
            command(json!({"op": "set_subgraph", "id": "twice", "name": "Twice",
                "description": ""})),
            within(
                "twice",
                json!({"op": "insert_node", "id": "inner", "position": null,
                    "node": {"call": "scale", "inputs": {"x": {"const": 1.0}}}}),
            ),
            command(json!({"op": "insert_node", "id": "outer", "position": null,
                "node": {"call": "twice", "inputs": {}}})),
        ],
    )
    .unwrap();
    let state = s.state();
    let scale = &state.functions[&subgraph("scale")];
    let uses: Vec<(Option<&str>, &str, &str)> = scale
        .used_by
        .iter()
        .map(|u| {
            (
                u.scope.as_ref().map(SubgraphId::as_str),
                u.node.as_str(),
                u.role.as_str(),
            )
        })
        .collect();
    assert_eq!(
        uses,
        [
            (None, "again", "body"),
            (None, "scale", "body"),
            (Some("twice"), "inner", "body"),
        ],
        "every node that runs it, at any depth"
    );
    assert!(scale.calls.is_empty() && scale.depends_on.is_empty());
    assert_eq!(scale.node_types.len(), 1);
    assert_eq!(scale.node_types[0].as_str(), "std.math.multiply");
    assert_eq!(scale.nodes, 1);
    assert!(!scale.recursive);

    let twice = &state.functions[&subgraph("twice")];
    assert_eq!(twice.calls, [subgraph("scale")]);
    assert_eq!(twice.depends_on, [subgraph("scale")]);
    assert_eq!(twice.used_by.len(), 1);
    assert!(twice.node_types.is_empty());

    // A copy has the same contents, is used by nothing and is one change.
    let revision = s.revision();
    s.apply(command(
        json!({"op": "duplicate_subgraph", "from": "scale", "to": "scale_copy",
        "name": "Scale (copy)"}),
    ))
    .unwrap();
    assert_eq!(s.revision(), revision + 1);
    let state = s.state();
    let copy = &state.workflow.subgraphs[&subgraph("scale_copy")];
    let original = &state.workflow.subgraphs[&subgraph("scale")];
    assert_eq!(copy.name, "Scale (copy)");
    assert_eq!(copy.nodes, original.nodes);
    assert_eq!(copy.inputs, original.inputs);
    assert!(state.functions[&subgraph("scale_copy")].used_by.is_empty());
    assert!(state.valid, "{:?}", state.diagnostics);
    assert!(s.undo().is_ok());
    assert!(!s.workflow().subgraphs.contains_key(&subgraph("scale_copy")));

    // An existing id is never replaced; an unknown source is refused.
    let edit = |s: &mut Session, value: serde_json::Value| match s.apply(command(value)) {
        Err(SessionError::Edit(error)) => error,
        other => panic!("expected an edit error, got {other:?}"),
    };
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "duplicate_subgraph", "from": "scale", "to": "twice"})
        ),
        EditError::DuplicateSubgraph(subgraph("twice"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "duplicate_subgraph", "from": "ghost", "to": "new"})
        ),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
}

#[test]
fn a_function_category_is_set_normalised_kept_and_never_changes_a_run() {
    let mut s = session();
    build(&mut s);
    let before = s.run().unwrap().report.outputs.clone();
    s.transact(
        None,
        vec![command(
            json!({"op": "set_subgraph", "id": "scale", "name": "Scale",
            "description": "Multiplies by a factor.", "category": " Arithmetic / / Scaling "}),
        )],
    )
    .unwrap();
    assert_eq!(
        s.state().workflow.subgraphs[&subgraph("scale")].category,
        "Arithmetic/Scaling"
    );
    // Without a category the command keeps the one there is.
    s.transact(
        None,
        vec![command(
            json!({"op": "set_subgraph", "id": "scale", "name": "Scaled",
            "description": ""}),
        )],
    )
    .unwrap();
    let state = s.state();
    assert_eq!(
        state.workflow.subgraphs[&subgraph("scale")].category,
        "Arithmetic/Scaling"
    );
    let text = state.workflow.to_json().unwrap();
    assert!(text.contains("\"category\": \"Arithmetic/Scaling\""));
    assert!(text.contains("\"format_version\": 4"));
    let after = s.run().unwrap().report.outputs.clone();
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
    // One undo step each.
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(
        s.state().workflow.subgraphs[&subgraph("scale")].category,
        ""
    );
}
