//! `for_each` and `repeat` through the session: created, filled, changed
//! and run with commands alone, as a client would send them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{InterfaceId, NodeErrorKind, NodeId, Registry, Value};
use ov_engine::{NodeKind, RunStatus, Validity};
use ov_session::{EditCommand, Session};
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

fn published(run: &ov_session::RunView, id: &str) -> Value {
    let published = &run.report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "output `{id}`");
    published.value.clone().unwrap()
}

fn floats(run: &ov_session::RunView, id: &str) -> Vec<f64> {
    match published(run, id) {
        Value::List(list) => list
            .items()
            .iter()
            .map(|item| match item {
                Value::Float(value) => *value,
                other => panic!("an item of `{id}` is {other:?}"),
            })
            .collect(),
        other => panic!("output `{id}` is {other:?}"),
    }
}

#[test]
fn a_for_each_is_added_filled_extended_and_run() {
    let mut s = session();
    s.transact(
        None,
        vec![
            command(
                json!({"op": "set_workflow_input", "id": "widths", "input": {
                "type": {"type": "core.list", "args": ["core.float"]},
                "default": [10.0, 10.4, 9.1]}}),
            ),
            command(
                json!({"op": "add_operation", "operation": "for_each", "within": null,
                           "id": "each", "position": null}),
            ),
        ],
    )
    .unwrap();
    let state = s.state();
    // The scaffold: an empty body that takes a float `item`, and a bound.
    assert!(matches!(
        &state.workflow.nodes[&node("each")].kind,
        NodeKind::ForEach(operation) if operation.body.as_str() == "each_body"
            && operation.item.as_str() == "item" && operation.max_iterations == 1000
    ));
    assert_eq!(state.bodies[&node("each")][0].role, "body");
    let definition = &state.definitions[&node("each")];
    assert_eq!(definition.id.as_str(), "core.for_each");
    assert_eq!(definition.inputs[0].id.as_str(), "items");
    assert_eq!(definition.inputs[0].ty.to_string(), "core.list<core.float>");
    // `items` is not bound yet: the document says so.
    assert!(!state.valid);

    // Fill the body: deviation from a nominal value, whether it is within
    // tolerance, and the worst deviation so far (carried).
    s.transact(
        None,
        vec![
            within("each_body", json!({"op": "set_workflow_input", "id": "nominal",
                "input": {"type": "core.float", "default": 10.0}})),
            within("each_body", json!({"op": "set_workflow_input", "id": "worst",
                "input": {"type": "core.float", "default": 0.0}})),
            within("each_body", json!({"op": "insert_node", "id": "deviation", "position": null,
                "node": {"type": "std.math.abs", "type_version": 1,
                         "inputs": {"value": {"expression": "@item - @nominal"}}}})),
            within("each_body", json!({"op": "insert_node", "id": "ok", "position": null,
                "node": {"type": "std.logic.and", "type_version": 1,
                         "inputs": {"a": {"expression": "$deviation.result <= 0.5"},
                                    "b": {"const": true}}}})),
            within("each_body", json!({"op": "insert_node", "id": "max", "position": null,
                "node": {"type": "std.math.max", "type_version": 1,
                         "inputs": {"a": {"input": "worst"},
                                    "b": {"connection": {"node": "deviation", "port": "result"}}}}})),
            within("each_body", json!({"op": "set_workflow_output", "id": "deviation",
                "output": {"type": "core.float", "source": {"node": "deviation", "port": "result"}}})),
            within("each_body", json!({"op": "set_workflow_output", "id": "ok",
                "output": {"type": "core.bool", "source": {"node": "ok", "port": "result"}}})),
            within("each_body", json!({"op": "set_workflow_output", "id": "worst",
                "output": {"type": "core.float", "source": {"node": "max", "port": "result"}}})),
            // What the loop does with the body is changed by replacing the node.
            command(json!({"op": "replace_node", "node": "each", "with": {
                "for_each": {"body": "each_body", "item": "item", "carry": ["worst"],
                             "keep": "ok", "max_iterations": 4},
                "inputs": {"items": {"input": "widths"}}}})),
            command(json!({"op": "set_workflow_output", "id": "deviations", "output": {
                "type": {"type": "core.list", "args": ["core.float"]},
                "source": {"node": "each", "port": "deviation"}}})),
            command(json!({"op": "set_workflow_output", "id": "good", "output": {
                "type": {"type": "core.list", "args": ["core.float"]},
                "source": {"node": "each", "port": "kept"}}})),
            command(json!({"op": "set_workflow_output", "id": "worst", "output": {
                "type": "core.float", "source": {"node": "each", "port": "worst"}}})),
            command(json!({"op": "insert_node", "id": "all", "position": null, "node": {
                "type": "std.logic.and", "type_version": 1,
                "inputs": {"a": {"expression": "length($each.kept) == length(@widths)"},
                           "b": {"const": true}}}})),
            command(json!({"op": "set_workflow_output", "id": "all_ok", "output": {
                "type": "core.bool", "source": {"node": "all", "port": "result"}}})),
        ],
    )
    .unwrap();
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    let outputs: Vec<String> = state.definitions[&node("each")]
        .outputs
        .iter()
        .map(|p| format!("{}: {}", p.id, p.ty))
        .collect();
    assert_eq!(
        outputs,
        [
            "deviation: core.list<core.float>",
            "ok: core.list<core.bool>",
            "worst: core.float",
            "kept: core.list<core.float>"
        ]
    );

    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    let deviations = floats(&run, "deviations");
    assert_eq!(deviations.len(), 3);
    assert!((deviations[1] - 0.4).abs() < 1e-9 && (deviations[2] - 0.9).abs() < 1e-9);
    assert_eq!(floats(&run, "good"), [10.0, 10.4]);
    assert!(matches!(published(&run, "worst"), Value::Float(worst) if (worst - 0.9).abs() < 1e-9));
    assert!(
        matches!(published(&run, "all_ok"), Value::Bool(false)),
        "a rejected part, a valid run"
    );
    assert_eq!(run.report.nodes[0].nested.len(), 3);
    assert_eq!(run.report.nodes[0].nested[2].iteration, Some(2));

    // One undo removes everything the second transaction did.
    s.undo().unwrap();
    assert!(matches!(
        &s.state().workflow.nodes[&node("each")].kind,
        NodeKind::ForEach(operation) if operation.carry.is_empty()
    ));
    s.redo().unwrap();

    // A list longer than the loop's bound is an invalid run, not a result.
    s.apply(command(
        json!({"op": "set_workflow_input", "id": "widths", "input": {
        "type": {"type": "core.list", "args": ["core.float"]},
        "default": [1.0, 2.0, 3.0, 4.0, 5.0]}}),
    ))
    .unwrap();
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Failed);
    assert_eq!(
        run.report.nodes[0].error.as_ref().unwrap().kind,
        NodeErrorKind::Budget
    );
    assert!(matches!(
        run.report.outputs[&InterfaceId::from_static("all_ok")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn a_repeat_is_added_and_runs_its_body_a_number_of_times() {
    let mut s = session();
    s.transact(
        None,
        vec![
            command(
                json!({"op": "add_operation", "operation": "repeat", "within": null,
                           "id": "grow", "position": null}),
            ),
            within(
                "grow_body",
                json!({"op": "set_workflow_input", "id": "x",
                "input": {"type": "core.float"}}),
            ),
            within(
                "grow_body",
                json!({"op": "insert_node", "id": "twice", "position": null,
                "node": {"type": "std.math.add", "type_version": 1,
                         "inputs": {"a": {"input": "x"}, "b": {"input": "x"}}}}),
            ),
            within(
                "grow_body",
                json!({"op": "set_workflow_output", "id": "x",
                "output": {"type": "core.float", "source": {"node": "twice", "port": "result"}}}),
            ),
            command(json!({"op": "replace_node", "node": "grow", "with": {
                "repeat": {"body": "grow_body", "carry": ["x"], "max_iterations": 100},
                "inputs": {"count": {"const": 10}, "x": {"const": 1.0}}}})),
            command(json!({"op": "set_workflow_output", "id": "x", "output": {
                "type": "core.float", "source": {"node": "grow", "port": "x"}}})),
        ],
    )
    .unwrap();
    assert!(s.state().valid, "{:?}", s.state().diagnostics);
    let run = s.run().unwrap();
    assert!(matches!(published(&run, "x"), Value::Float(x) if x == 1024.0));

    // A loop that is inconsistent with its body is a diagnostic at the node.
    s.apply(command(
        json!({"op": "replace_node", "node": "grow", "with": {
        "repeat": {"body": "grow_body", "carry": ["x"], "stop": "x", "max_iterations": 100},
        "inputs": {"x": {"const": 1.0}}}}),
    ))
    .unwrap();
    let state = s.state();
    assert!(!state.valid);
    assert!(
        state
            .diagnostics
            .iter()
            .any(|d| d.code == "invalid-loop" && d.location.node == Some(node("grow")))
    );
}
