//! `if` and `match` through the session: created, filled, changed and run
//! with commands alone, as a client would send them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{InterfaceId, Literal, NodeErrorKind, NodeId, Registry, SubgraphId};
use ov_engine::{NodeKind, NodeStatus, RunStatus, Validity};
use ov_session::{EditCommand, EditError, LayoutUpdate, Session, SessionError};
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

fn set_input(s: &mut Session, id: &str, value: Literal) {
    s.update_layout(LayoutUpdate::SetRunInput {
        id: InterfaceId::new(id).unwrap(),
        value: Some(value),
    });
}

fn float(run: &ov_session::RunView, id: &str) -> f64 {
    let published = &run.report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "output `{id}`");
    match published.value.as_ref().unwrap() {
        ov_core::Value::Float(value) => *value,
        other => panic!("output `{id}` is {other:?}"),
    }
}

/// A subgraph `id(a: float, b: float) -> (q: float)` made of one node.
fn arithmetic(id: &str, node_type: &str) -> Vec<EditCommand> {
    let input = |name: &str| {
        within(
            id,
            json!({"op": "set_workflow_input", "id": name, "input": {"type": "core.float"}}),
        )
    };
    vec![
        input("a"),
        input("b"),
        within(
            id,
            json!({"op": "insert_node", "id": "op", "position": null, "node": {
                "type": node_type, "type_version": 1,
                "inputs": {"a": {"input": "a"}, "b": {"input": "b"}}}}),
        ),
        within(
            id,
            json!({"op": "set_workflow_output", "id": "q", "output": {
                "type": "core.float", "source": {"node": "op", "port": "result"}}}),
        ),
    ]
}

/// `safe`: a ÷ b when `b` is not zero, otherwise a × b (which is zero).
fn guarded_division(s: &mut Session) {
    let mut commands = vec![
        command(
            json!({"op": "set_workflow_input", "id": "a", "input": {"type": "core.float", "default": 6.0}}),
        ),
        command(
            json!({"op": "set_workflow_input", "id": "b", "input": {"type": "core.float", "default": 3.0}}),
        ),
        command(
            json!({"op": "add_operation", "operation": "if", "within": null,
                       "id": "safe", "position": {"x": 10.0, "y": 20.0}}),
        ),
    ];
    commands.extend(arithmetic("safe_then", "std.math.divide"));
    commands.extend(arithmetic("safe_else", "std.math.multiply"));
    commands.extend([
        command(
            json!({"op": "set_binding", "node": "safe", "port": "condition",
                       "binding": {"expression": "@b != 0.0"}}),
        ),
        command(
            json!({"op": "set_binding", "node": "safe", "port": "a", "binding": {"input": "a"}}),
        ),
        command(
            json!({"op": "set_binding", "node": "safe", "port": "b", "binding": {"input": "b"}}),
        ),
        command(json!({"op": "set_workflow_output", "id": "q", "output": {
            "type": "core.float", "source": {"node": "safe", "port": "q"}}})),
    ]);
    s.transact(None, commands).unwrap();
}

#[test]
fn an_if_is_added_with_its_subgraphs_filled_and_run() {
    let mut s = session();
    guarded_division(&mut s);
    assert_eq!(s.revision(), 1);
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);

    // The node and one empty subgraph per branch were created together.
    assert!(matches!(
        &state.workflow.nodes[&node("safe")].kind,
        NodeKind::If(operation) if operation.then.as_str() == "safe_then"
            && operation.otherwise.as_ref().is_some_and(|id| id.as_str() == "safe_else")
    ));
    assert_eq!(state.layout.nodes[&node("safe")].x, 10);
    let roles: Vec<(&str, &str)> = state.bodies[&node("safe")]
        .iter()
        .map(|body| (body.role.as_str(), body.subgraph.as_str()))
        .collect();
    assert_eq!(roles, [("then", "safe_then"), ("else", "safe_else")]);
    let definition = &state.definitions[&node("safe")];
    assert_eq!(definition.id.as_str(), "core.if");
    assert_eq!(definition.category, "Control flow");
    let ports: Vec<&str> = definition.inputs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ports, ["condition", "a", "b"]);

    let run = s.run().unwrap();
    assert_eq!(float(&run, "q"), 2.0);
    assert_eq!(run.report.nodes[0].nested[0].label.as_deref(), Some("then"));

    // Dividing by zero would fail; the branch that divides does not run.
    set_input(&mut s, "b", Literal::Float(0.0));
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert_eq!(float(&run, "q"), 0.0);
    assert_eq!(run.report.nodes[0].nested[0].subgraph.as_str(), "safe_else");

    // One undo step takes the node and its subgraphs away again.
    s.undo().unwrap();
    let state = s.state();
    assert!(state.workflow.nodes.is_empty() && state.workflow.subgraphs.is_empty());
}

#[test]
fn select_computes_both_values_where_if_runs_one_subgraph() {
    // The same guard written with the eager `Select`: the division is a
    // node of the graph, so it runs, and fails, whatever the condition is.
    let mut s = session();
    s.transact(
        None,
        vec![
            command(json!({"op": "set_workflow_input", "id": "a", "input": {"type": "core.float", "default": 6.0}})),
            command(json!({"op": "set_workflow_input", "id": "b", "input": {"type": "core.float", "default": 0.0}})),
            command(json!({"op": "insert_node", "id": "quotient", "position": null, "node": {
                "type": "std.math.divide", "type_version": 1,
                "inputs": {"a": {"input": "a"}, "b": {"input": "b"}}}})),
            command(json!({"op": "insert_node", "id": "pick", "position": null, "node": {
                "type": "std.logic.select", "type_version": 1, "inputs": {
                    "condition": {"expression": "@b != 0.0"},
                    "if_true": {"connection": {"node": "quotient", "port": "result"}},
                    "if_false": {"const": 0.0}}}})),
            command(json!({"op": "set_workflow_output", "id": "q", "output": {
                "type": "core.float", "source": {"node": "pick", "port": "result"}}})),
        ],
    )
    .unwrap();
    assert!(s.state().valid, "{:?}", s.state().diagnostics);
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Failed);
    let quotient = &run.report.nodes[0];
    assert_eq!(quotient.status, NodeStatus::Failed);
    assert_eq!(
        quotient.error.as_ref().unwrap().kind,
        NodeErrorKind::Processing
    );
    assert_eq!(run.report.nodes[1].status, NodeStatus::Skipped);
    assert!(matches!(
        run.report.outputs[&InterfaceId::new("q").unwrap()].validity,
        Validity::Invalid { .. }
    ));

    // With `if` the same inputs give a result (see the test above).
    let mut lazy = session();
    guarded_division(&mut lazy);
    set_input(&mut lazy, "b", Literal::Float(0.0));
    assert_eq!(lazy.run().unwrap().report.status, RunStatus::Completed);
}

#[test]
fn a_match_is_added_then_changed_by_replacing_the_node() {
    let mut s = session();
    s.transact(
        None,
        vec![
            command(json!({"op": "set_subgraph", "id": "inner", "name": "", "description": ""})),
            command(
                json!({"op": "add_operation", "operation": "match", "within": "inner",
                           "id": null, "position": null}),
            ),
        ],
    )
    .unwrap();
    let state = s.state();
    assert!(state.workflow.nodes.is_empty());
    let inner = &state.workflow.subgraphs[&subgraph("inner")];
    let NodeKind::Match(operation) = &inner.nodes[&node("match")].kind else {
        panic!("not a match");
    };
    assert_eq!(operation.cases.len(), 2);
    assert!(
        state
            .workflow
            .subgraphs
            .contains_key(&subgraph("match_true"))
    );
    assert!(
        state
            .workflow
            .subgraphs
            .contains_key(&subgraph("match_false"))
    );
    assert!(
        state.layout.subgraphs[&subgraph("inner")]
            .nodes
            .contains_key(&node("match"))
    );
    let roles: Vec<&str> = state.subgraphs[&subgraph("inner")].bodies[&node("match")]
        .iter()
        .map(|body| body.role.as_str())
        .collect();
    assert_eq!(roles, ["case true", "case false"]);
    // Only the selector is unbound.
    let codes: Vec<&str> = state.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["missing-input"]);

    // Match on the threshold mode instead, keeping the node and its place.
    s.apply(within(
        "inner",
        json!({"op": "replace_node", "node": "match", "with": {
            "match": {"type": "std.image.threshold_mode",
                      "cases": [{"when": "binary", "run": "match_true"}],
                      "default": "match_false"},
            "inputs": {"value": {"const": "binary"}}}}),
    ))
    .unwrap();
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    let definition = &state.subgraphs[&subgraph("inner")].definitions[&node("match")];
    assert_eq!(
        definition.inputs[0].ty.to_string(),
        "std.image.threshold_mode"
    );

    // Without the default the enumeration is not covered.
    s.apply(within(
        "inner",
        json!({"op": "replace_node", "node": "match", "with": {
            "match": {"type": "std.image.threshold_mode",
                      "cases": [{"when": "binary", "run": "match_true"}]},
            "inputs": {"value": {"const": "binary"}}}}),
    ))
    .unwrap();
    let codes: Vec<&str> = s.state().diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["match-not-exhaustive"]);
    assert_eq!(
        s.state().diagnostics[0].location.subgraph,
        Some(subgraph("inner"))
    );
}

#[test]
fn commands_about_operations_are_checked_referentially() {
    let mut s = session();
    guarded_division(&mut s);
    let revision = s.revision();
    let edit = |s: &mut Session, value: serde_json::Value| match s.apply(command(value)) {
        Err(SessionError::Edit(error)) => error,
        other => panic!("expected an edit error, got {other:?}"),
    };
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "add_operation", "operation": "while", "within": null,
                            "id": null, "position": null})
        ),
        EditError::UnknownOperation("while".into())
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "add_operation", "operation": "if", "within": "ghost",
                            "id": null, "position": null})
        ),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "add_operation", "operation": "if", "within": null,
                            "id": "safe", "position": null})
        ),
        EditError::DuplicateNode(node("safe"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "replace_node", "node": "ghost", "with": {"call": "safe_then"}})
        ),
        EditError::UnknownNode(node("ghost"))
    );
    assert_eq!(
        edit(
            &mut s,
            json!({"op": "replace_node", "node": "safe",
                            "with": {"if": {"then": "safe_then", "else": "ghost"}}})
        ),
        EditError::UnknownSubgraph(subgraph("ghost"))
    );
    assert_eq!(
        edit(&mut s, json!({"op": "remove_subgraph", "id": "safe_else"})),
        EditError::SubgraphInUse {
            subgraph: subgraph("safe_else"),
            user: "node `safe`".into()
        }
    );
    assert_eq!(s.revision(), revision, "a rejected command changes nothing");

    // A second `if` gets its own node id and its own subgraphs.
    s.apply(command(
        json!({"op": "add_operation", "operation": "if", "within": null,
                           "id": null, "position": null}),
    ))
    .unwrap();
    let state = s.state();
    assert!(state.workflow.nodes.contains_key(&node("if")));
    assert!(state.workflow.subgraphs.contains_key(&subgraph("if_then")));
}

#[test]
fn the_catalog_lists_the_structured_operations() {
    let catalog = session().catalog();
    let ids: Vec<&str> = catalog.operations.iter().map(|o| o.operation.id).collect();
    assert_eq!(
        ids,
        ["call", "if", "match", "for_each", "repeat", "try", "set"]
    );
    for operation in &catalog.operations {
        let described = &operation.operation;
        assert!(!described.display_name.is_empty() && described.description.len() > 20);
    }
    // Every operation that claims it can be added with empty subgraphs can.
    for operation in catalog.operations.iter().filter(|o| o.scaffold) {
        let mut s = session();
        s.apply(command(
            json!({"op": "add_operation", "operation": operation.operation.id,
                               "within": null, "id": null, "position": null}),
        ))
        .unwrap();
        assert_eq!(s.state().workflow.nodes.len(), 1);
    }
}

#[test]
fn branches_and_cases_of_an_existing_node_are_changed_with_set_body() {
    let mut s = session();
    guarded_division(&mut s);
    let choices = &s.state().body_choices[&node("safe")];
    assert!(choices.unused.is_empty());
    assert_eq!(choices.removable, ["else"]);
    assert_eq!(choices.case_type, None);

    // Without `else` the `if` cannot produce its output: a diagnostic, not
    // a refusal. One undo step brings the branch back.
    s.apply(command(
        json!({"op": "set_body", "node": "safe", "role": "else", "subgraph": null}),
    ))
    .unwrap();
    let state = s.state();
    assert!(!state.valid);
    assert_eq!(state.body_choices[&node("safe")].unused, ["else"]);
    s.undo().unwrap();
    assert!(s.state().valid);

    // Refused, without any change: `then` is required, `if` has no `body`,
    // the subgraph must exist.
    let revision = s.revision();
    let refused = |s: &mut Session, value: serde_json::Value| match s.apply(command(value)) {
        Err(SessionError::Edit(error)) => error.code(),
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(
        refused(
            &mut s,
            json!({"op": "set_body", "node": "safe", "role": "then", "subgraph": null})
        ),
        "invalid-body"
    );
    assert_eq!(
        refused(
            &mut s,
            json!({"op": "set_body", "node": "safe", "role": "body", "subgraph": "safe_then"})
        ),
        "invalid-body"
    );
    assert_eq!(
        refused(
            &mut s,
            json!({"op": "set_body", "node": "safe", "role": "else", "subgraph": "nowhere"})
        ),
        "unknown-subgraph"
    );
    assert_eq!(s.revision(), revision);

    // Swapping the branches runs the multiplication when `b` is not zero.
    s.transact(
        None,
        vec![
            command(
                json!({"op": "set_body", "node": "safe", "role": "then", "subgraph": "safe_else"}),
            ),
            command(
                json!({"op": "set_body", "node": "safe", "role": "else", "subgraph": "safe_then"}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(float(&s.run().unwrap(), "q"), 18.0);
}

#[test]
fn cases_of_a_match_are_added_changed_and_removed_by_value() {
    let mut s = session();
    s.apply(command(
        json!({"op": "add_operation", "operation": "match", "within": null, "id": "pick", "position": null}),
    ))
    .unwrap();
    let state = s.state();
    let cases: Vec<Option<Literal>> = state.bodies[&node("pick")]
        .iter()
        .map(|body| body.case.clone())
        .collect();
    assert_eq!(
        cases,
        [Some(Literal::Bool(true)), Some(Literal::Bool(false))]
    );
    let choices = &state.body_choices[&node("pick")];
    assert_eq!(choices.case_type.as_ref().unwrap().to_string(), "core.bool");
    assert_eq!(choices.unused, ["default"]);

    // Removing a case leaves `false` uncovered.
    s.apply(command(
        json!({"op": "set_body", "node": "pick", "role": {"case": false}, "subgraph": null}),
    ))
    .unwrap();
    let codes: Vec<&str> = s.state().diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"match-not-exhaustive"), "{codes:?}");

    // A case added back with a new subgraph is one change and one undo step.
    s.transact(
        None,
        vec![
            command(json!({"op": "set_subgraph", "id": "when_false", "name": "", "description": ""})),
            command(json!({"op": "set_body", "node": "pick", "role": {"case": false}, "subgraph": "when_false"})),
        ],
    )
    .unwrap();
    let state = s.state();
    let roles: Vec<(&str, &str)> = state.bodies[&node("pick")]
        .iter()
        .map(|body| (body.role.as_str(), body.subgraph.as_str()))
        .collect();
    assert_eq!(
        roles,
        [("case true", "pick_true"), ("case false", "when_false")]
    );
    assert!(
        !state
            .diagnostics
            .iter()
            .any(|d| d.code == "match-not-exhaustive")
    );
    s.undo().unwrap();
    assert!(
        !s.state()
            .workflow
            .subgraphs
            .contains_key(&subgraph("when_false"))
    );
    s.redo().unwrap();

    // A case value must be of the matched type, and only cases that exist
    // can be removed.
    for (role, code) in [
        (json!({"case": "yes"}), "invalid-case"),
        (json!({"case": 3}), "invalid-case"),
    ] {
        match s.apply(command(
            json!({"op": "set_body", "node": "pick", "role": role, "subgraph": "pick_true"}),
        )) {
            Err(SessionError::Edit(error)) => assert_eq!(error.code(), code),
            other => panic!("not refused: {other:?}"),
        }
    }
    s.apply(command(
        json!({"op": "set_body", "node": "pick", "role": {"case": true}, "subgraph": null}),
    ))
    .unwrap();
    match s.apply(command(
        json!({"op": "set_body", "node": "pick", "role": {"case": true}, "subgraph": null}),
    )) {
        Err(SessionError::Edit(error)) => assert_eq!(error.code(), "invalid-body"),
        other => panic!("not refused: {other:?}"),
    }

    // The default covers what no case does.
    s.apply(command(
        json!({"op": "set_body", "node": "pick", "role": "default", "subgraph": "pick_true"}),
    ))
    .unwrap();
    let state = s.state();
    assert!(
        !state
            .diagnostics
            .iter()
            .any(|d| d.code == "match-not-exhaustive")
    );
    assert_eq!(state.body_choices[&node("pick")].removable, ["default"]);
}
