//! State, effects and error handling through the session: everything is
//! created with commands, as a client would send them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{InterfaceId, Literal, NodeErrorKind, NodeId, Registry, Resources, Value};
use ov_engine::{NodeKind, RunStatus, Validity};
use ov_ext_example::Journal;
use ov_session::{EditCommand, EditError, LayoutUpdate, Session, SessionError};
use serde_json::json;

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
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

fn codes(s: &Session) -> Vec<(&'static str, Option<String>)> {
    s.state()
        .diagnostics
        .iter()
        .map(|d| (d.code, d.location.node.as_ref().map(ToString::to_string)))
        .collect()
}

#[test]
fn a_state_variable_is_declared_written_and_ordered_with_commands() {
    let mut s = session();
    s.transact(
        None,
        vec![
            command(json!({"op": "set_workflow_input", "id": "x",
                           "input": {"type": "core.float", "default": 2.0}})),
            command(json!({"op": "set_variable", "id": "total", "variable": {
                "type": "core.float", "scope": "state", "value": 1.0}})),
            command(json!({"op": "insert_node", "id": "add", "position": null,
                           "node": {"set": "total", "inputs": {"value": {"expression": "total + @x"}}}})),
            command(json!({"op": "insert_node", "id": "double", "position": null,
                           "node": {"set": "total", "inputs": {"value": {"expression": "total * 2.0"}}}})),
            command(json!({"op": "insert_node", "id": "read", "position": null,
                           "node": {"type": "std.value.identity", "type_version": 1,
                                    "inputs": {"value": {"variable": "total"}}}})),
            command(json!({"op": "set_workflow_output", "id": "total", "output": {
                "type": "core.float", "source": {"node": "read", "port": "result"}}})),
        ],
    )
    .unwrap();

    // Nothing says which write comes first, or when the read happens.
    let state = s.state();
    assert!(!state.valid);
    assert!(
        codes(&s)
            .iter()
            .all(|(code, _)| *code == "ambiguous-state-access"),
        "{:?}",
        codes(&s)
    );
    assert_eq!(codes(&s).len(), 3, "every unordered pair");
    assert!(matches!(s.run(), Err(SessionError::Invalid { .. })));
    // The node is drawn from a derived definition like every operation.
    let definition = &state.definitions[&node("add")];
    assert_eq!(definition.id.as_str(), "core.set");
    assert_eq!(definition.category, "State");
    assert!(matches!(
        &state.workflow.nodes[&node("add")].kind,
        NodeKind::Set { variable } if variable.as_str() == "total"
    ));

    // The order is stated: (1 + 2) × 2.
    s.transact(
        None,
        vec![
            command(json!({"op": "set_order", "node": "double", "after": ["add"]})),
            command(json!({"op": "set_order", "node": "read", "after": ["double"]})),
        ],
    )
    .unwrap();
    assert!(s.state().valid, "{:?}", s.state().diagnostics);
    for _ in 0..2 {
        // Every run starts from the initial value.
        let run = s.run().unwrap();
        assert!(matches!(published(&run, "total"), Value::Float(v) if v == 6.0));
    }

    // The other order gives the other result: 1 × 2 + 2.
    s.transact(
        None,
        vec![
            command(json!({"op": "set_order", "node": "double", "after": []})),
            command(json!({"op": "set_order", "node": "add", "after": ["double"]})),
            command(json!({"op": "set_order", "node": "read", "after": ["add"]})),
        ],
    )
    .unwrap();
    let run = s.run().unwrap();
    assert!(matches!(published(&run, "total"), Value::Float(v) if v == 4.0));

    // A `set` is checked referentially like every other node.
    let error = s
        .apply(command(
            json!({"op": "insert_node", "id": "lost", "position": null,
                              "node": {"set": "nowhere", "inputs": {"value": {"const": 1.0}}}}),
        ))
        .unwrap_err();
    assert!(matches!(
        error,
        SessionError::Edit(EditError::UnknownVariable(id)) if id.as_str() == "nowhere"
    ));
}

/// `log`: a `try` whose body writes two journal entries and requires the
/// measured value to be positive; its fallback writes one entry.
fn journalled(s: &mut Session) {
    let append = |id: &str, entry: serde_json::Value, after: &[&str]| {
        json!({"op": "insert_node", "id": id, "position": null, "node": {
            "type": "example.journal.append", "type_version": 1, "after": after,
            "inputs": {"entry": entry}}})
    };
    s.transact(
        None,
        vec![
            command(json!({"op": "set_workflow_input", "id": "value",
                           "input": {"type": "core.float", "default": 3.0}})),
            command(
                json!({"op": "add_operation", "operation": "try", "within": null,
                           "id": "log", "position": null}),
            ),
            within(
                "log_body",
                json!({"op": "set_workflow_input", "id": "value",
                                      "input": {"type": "core.float"}}),
            ),
            within("log_body", append("begin", json!({"const": "begin"}), &[])),
            within(
                "log_body",
                json!({"op": "insert_node", "id": "positive", "position": null,
                "node": {"type": "std.control.require", "type_version": 1, "after": ["begin"],
                         "inputs": {"condition": {"expression": "@value > 0.0"},
                                    "value": {"input": "value"},
                                    "message": {"const": "the value must be positive"}}}}),
            ),
            within(
                "log_body",
                append(
                    "measured",
                    json!({"expression": "\"measured \" + to_string($positive.value)"}),
                    &["begin"],
                ),
            ),
            within(
                "log_body",
                json!({"op": "set_workflow_output", "id": "entries", "output": {
                "type": "core.int", "source": {"node": "measured", "port": "count"}}}),
            ),
            within(
                "log_fallback",
                json!({"op": "set_workflow_input", "id": "error",
                                          "input": {"type": "core.string"}}),
            ),
            within(
                "log_fallback",
                append(
                    "failed",
                    json!({"expression": "\"failed: \" + @error"}),
                    &[],
                ),
            ),
            within(
                "log_fallback",
                json!({"op": "set_workflow_output", "id": "entries", "output": {
                "type": "core.int", "source": {"node": "failed", "port": "count"}}}),
            ),
            command(json!({"op": "set_binding", "node": "log", "port": "value",
                           "binding": {"input": "value"}})),
            command(
                json!({"op": "set_workflow_output", "id": "entries", "output": {
                "type": "core.int", "source": {"node": "log", "port": "entries"}}}),
            ),
            command(
                json!({"op": "set_workflow_output", "id": "recovered", "output": {
                "type": "core.bool", "source": {"node": "log", "port": "recovered"}}}),
            ),
        ],
    )
    .unwrap();
}

#[test]
fn effects_reach_the_resource_the_application_provides_and_failures_are_handled() {
    let mut s = session();
    let journal = Journal::new();
    s.set_resources(Resources::new().with(Arc::clone(&journal)));
    journalled(&mut s);
    let state = s.state();
    assert!(state.valid, "{:?}", state.diagnostics);
    assert!(state.diagnostics.is_empty(), "the effects are ordered");
    assert!(matches!(
        &state.workflow.nodes[&node("log")].kind,
        NodeKind::Try(operation) if operation.body.as_str() == "log_body"
            && operation.fallback.as_ref().is_some_and(|id| id.as_str() == "log_fallback")
    ));
    // A node that runs subgraphs with effects has effects.
    assert!(state.definitions[&node("log")].capabilities.side_effects);

    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert!(matches!(published(&run, "entries"), Value::Int(2)));
    assert!(matches!(published(&run, "recovered"), Value::Bool(false)));
    assert_eq!(journal.entries(), ["begin", "measured 3"]);
    assert_eq!(journal.open_sessions(), 0, "released when the run ended");

    // A failure after the first effect: the entry stays (nothing is undone),
    // the fallback runs, and the run is valid.
    s.update_layout(LayoutUpdate::SetRunInput {
        id: InterfaceId::from_static("value"),
        value: Some(Literal::Float(-1.0)),
    });
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert!(matches!(published(&run, "recovered"), Value::Bool(true)));
    assert_eq!(
        journal.entries()[2..],
        [
            "begin".to_owned(),
            "failed: log_body/positive: the value must be positive".to_owned()
        ]
    );
    assert_eq!(journal.open_sessions(), 0);

    // Without a journal the body and then the fallback fail: an invalid run.
    s.set_resources(Resources::new());
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Failed);
    let error = run.report.nodes[0].error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Io);
    assert_eq!(error.path_text(), "log_fallback/failed");
    assert!(matches!(
        run.report.outputs[&InterfaceId::from_static("entries")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn effects_whose_order_is_not_stated_are_a_warning_in_the_document() {
    let mut s = session();
    let journal = Journal::new();
    s.set_resources(Resources::new().with(Arc::clone(&journal)));
    let append = |id: &str, entry: &str| {
        command(
            json!({"op": "insert_node", "id": id, "position": null, "node": {
            "type": "example.journal.append", "type_version": 1,
            "inputs": {"entry": {"const": entry}}}}),
        )
    };
    s.transact(None, vec![append("second", "2"), append("first", "1")])
        .unwrap();
    // Valid, but the document says that the order is an accident.
    assert!(s.state().valid);
    assert_eq!(
        codes(&s),
        [("unordered-effects", Some("second".to_owned()))]
    );
    s.run().unwrap();
    assert_eq!(journal.entries(), ["1", "2"], "the order of the plan");

    s.apply(command(
        json!({"op": "set_order", "node": "first", "after": ["second"]}),
    ))
    .unwrap();
    assert!(s.state().diagnostics.is_empty());
    s.run().unwrap();
    assert_eq!(journal.entries()[2..], ["2".to_owned(), "1".to_owned()]);
}

#[test]
fn an_assertion_that_does_not_hold_is_an_invalid_run_not_a_rejected_part() {
    let mut s = session();
    s.transact(
        None,
        vec![
            command(json!({"op": "set_workflow_input", "id": "count",
                           "input": {"type": "core.int", "default": 0}})),
            command(
                json!({"op": "insert_node", "id": "found", "position": null, "node": {
                "type": "std.control.assert", "type_version": 1,
                "inputs": {"condition": {"expression": "@count > 0"},
                           "message": {"const": "no part in view"}}}}),
            ),
            command(
                json!({"op": "insert_node", "id": "pass", "position": null, "node": {
                "type": "std.logic.and", "type_version": 1, "after": ["found"],
                "inputs": {"a": {"expression": "@count == 4"}, "b": {"const": true}}}}),
            ),
            command(
                json!({"op": "set_workflow_output", "id": "pass", "output": {
                "type": "core.bool", "source": {"node": "pass", "port": "result"}}}),
            ),
        ],
    )
    .unwrap();
    assert!(s.state().valid, "{:?}", s.state().diagnostics);

    // Nothing to judge: failed, and `pass` has no value at all.
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Failed);
    let error = run.report.nodes[0].error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    assert_eq!(error.message, "no part in view");
    assert!(matches!(
        run.report.outputs[&InterfaceId::from_static("pass")].validity,
        Validity::Invalid { .. }
    ));

    // Something to judge, and it is wrong: a completed run that says no.
    s.update_layout(LayoutUpdate::SetRunInput {
        id: InterfaceId::from_static("count"),
        value: Some(Literal::Int(3)),
    });
    let run = s.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    assert!(matches!(published(&run, "pass"), Value::Bool(false)));
}

#[test]
fn a_run_in_progress_reports_counts_and_the_session_keeps_values_inside_subgraphs() {
    let mut s = session();
    let workflow = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/component-inspection/component_inspection.ovflow.json");
    s.open(&workflow).unwrap();
    assert_eq!(s.run_progress(), None, "nothing is running");

    let job = s.begin_run().unwrap();
    let before = s.run_progress().unwrap();
    assert_eq!((before.operations, before.iterations), (0, 0));
    assert!(!before.cancelling);
    s.cancel_run();
    assert!(s.run_progress().unwrap().cancelling);

    // The run was cancelled before it started: nothing executed.
    let outcome = job.execute();
    assert_eq!(s.run_progress().unwrap().operations, 0);
    let view = s.finish_run(outcome).unwrap();
    assert_eq!(view.report.status, RunStatus::Cancelled);
    assert_eq!(s.run_progress(), None, "the run is over");

    // A run that executes counts its nodes at every depth and its iterations.
    let job = s.begin_run().unwrap();
    let outcome = job.execute();
    let during = s.run_progress().unwrap();
    assert_eq!(during.iterations, 4);
    assert_eq!(during.operations, 7 + 4 * (3 + 2) + 3 + 2);
    let view = s.finish_run(outcome).unwrap();
    assert_eq!(view.report.status, RunStatus::Completed);

    // An editor shows values inside subgraphs: the session runs at level debug.
    assert_eq!(view.report.trace_level, ov_engine::TraceLevel::Debug);
    let each = view
        .report
        .nodes
        .iter()
        .find(|report| report.node == node("each"))
        .unwrap();
    let measured = &each.nested[1].nodes[0];
    assert_eq!(measured.node, node("measured"));
    assert_eq!(
        measured.outputs[&ov_core::PortId::new("value").unwrap()],
        "10.1"
    );
}

#[test]
fn only_a_workflow_without_state_or_effects_is_recomputed_automatically() {
    let mut s = session();
    s.apply(command(
        json!({"op": "insert_node", "id": "load", "position": null,
                            "node": {"type": "std.image.load", "type_version": 1}}),
    ))
    .unwrap();
    // Reading a file is not deterministic, but running it again does no harm.
    assert!(s.state().recompute.automatic, "{:?}", s.state().recompute);

    s.apply(command(
        json!({"op": "insert_node", "id": "log", "position": null,
                            "node": {"type": "example.journal.append", "type_version": 1}}),
    ))
    .unwrap();
    let policy = s.state().recompute;
    assert!(!policy.automatic);
    assert_eq!(policy.blockers[0].code, "side-effect-node");
    assert_eq!(policy.blockers[0].node, Some(node("log")));

    s.apply(command(json!({"op": "remove_nodes", "nodes": ["log"]})))
        .unwrap();
    assert!(s.state().recompute.automatic);
    // Resources alone do not block (the desktop always offers one): only a
    // node that acts on them, and it declares side effects.
    s.set_resources(Resources::new().with(Journal::new()));
    assert!(s.state().recompute.automatic, "{:?}", s.state().recompute);
    s.apply(command(
        json!({"op": "insert_node", "id": "log", "position": null,
                            "node": {"type": "example.journal.append", "type_version": 1}}),
    ))
    .unwrap();
    assert_eq!(s.state().recompute.blockers[0].code, "side-effect-node");
}

#[test]
fn a_run_of_other_inputs_is_out_of_date_and_an_obsolete_run_is_never_stored() {
    let mut s = session();
    let before = s.state().inputs_revision;
    s.update_layout(LayoutUpdate::SetRunInput {
        id: InterfaceId::new("x").unwrap(),
        value: Some(Literal::Int(1)),
    });
    assert_eq!(s.state().inputs_revision, before + 1);
    let revision = s.state().revision;

    let first = s.begin_run().unwrap();
    let second = s.begin_run().unwrap();
    // The newer run stopped the older one, whose result is discarded even
    // when it arrives first.
    let late = first.execute();
    assert!(matches!(s.finish_run(late), Err(SessionError::Superseded)));
    assert!(s.last_run().is_none());
    let run = s.finish_run(second.execute()).unwrap();
    assert_eq!(run.revision, revision);
    assert_eq!(run.inputs_revision, before + 1);
    s.update_layout(LayoutUpdate::SetRunInput {
        id: InterfaceId::new("x").unwrap(),
        value: None,
    });
    assert_ne!(s.state().inputs_revision, run.inputs_revision);
}
