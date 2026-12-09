//! `try`: handling failures with a fallback and a bounded retry, verified
//! through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use ov_core::{InterfaceId, NodeErrorKind, NodeId, Value};
use ov_engine::{NodeStatus, RunOptions, RunStatus, Validity, Workflow, compile};
use serde_json::json;
use structured::*;

/// `risky(x, failures = 0) -> y`: announces itself, then needs `x` to be
/// positive and a node that fails the first `failures` times to be ready.
fn risky() -> serde_json::Value {
    json!({
        "inputs": {"x": {"type": "core.int"}, "failures": {"type": "core.int", "default": 0}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "ready", "port": "x"}}},
        "nodes": {
            "begin": {"type": "test.probe", "type_version": 1, "inputs": {"tag": {"const": "begin"}}},
            "check": {"type": "test.positive", "type_version": 1, "after": ["begin"],
                      "inputs": {"x": {"input": "x"}}},
            "ready": {"type": "test.flaky", "type_version": 1,
                      "inputs": {"failures": {"input": "failures"},
                                 "x": {"connection": {"node": "check", "port": "x"}}}}
        }
    })
}

/// `safe(error) -> y`: records what went wrong and gives -1.
fn safe() -> serde_json::Value {
    json!({
        "inputs": {"error": {"type": "core.string"}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "note", "port": "x"}}},
        "nodes": {"note": {"type": "test.probe", "type_version": 1,
                           "inputs": {"tag": {"input": "error"}, "x": {"const": -1}}}}
    })
}

fn guarded(operation: serde_json::Value) -> Workflow {
    let recovered = operation.get("fallback").is_some();
    let mut outputs = json!({"y": {"type": "core.int", "source": {"node": "guard", "port": "y"}}});
    if recovered {
        outputs["recovered"] =
            json!({"type": "core.bool", "source": {"node": "guard", "port": "recovered"}});
    }
    workflow(json!({
        "inputs": {"x": {"type": "core.int", "default": 5},
                   "failures": {"type": "core.int", "default": 0}},
        "outputs": outputs,
        "subgraphs": {"risky": risky(), "safe": safe()},
        "nodes": {"guard": {"try": operation,
                            "inputs": {"x": {"input": "x"}, "failures": {"input": "failures"}}}}
    }))
}

fn flag(report: &ov_engine::ExecutionReport, id: &'static str) -> bool {
    matches!(output(report, id), Value::Bool(true))
}

#[test]
fn a_failure_the_workflow_may_handle_runs_the_fallback() {
    let wf = guarded(json!({"body": "risky", "fallback": "safe"}));
    let (registry, log) = registry_with_log();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("guard")];
    assert_eq!(definition.id.as_str(), "core.try");
    // `error` is supplied to the fallback by the node: it is not a port.
    let ports: Vec<&str> = definition.inputs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ports, ["failures", "x"]);
    let ports: Vec<&str> = definition.outputs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ports, ["y", "recovered"]);

    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs(&[]), &RunOptions::default());
    assert_eq!(int(&report, "y"), 5);
    assert!(!flag(&report, "recovered"));
    assert_eq!(*log.lock().unwrap(), ["begin"], "the fallback did not run");
    let nested = &node_report(&report, "guard").nested;
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].label.as_deref(), Some("body"));
    assert_eq!(
        nested[0].iteration, None,
        "a single attempt is not numbered"
    );

    log.lock().unwrap().clear();
    let report = executor.run(&inputs(&[("x", Value::Int(-3))]), &RunOptions::default());
    // The run is valid: the failure was handled and says so in the result.
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(node_report(&report, "guard").status, NodeStatus::Ok);
    assert_eq!(int(&report, "y"), -1);
    assert!(flag(&report, "recovered"));
    // The fallback was told what failed and where.
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].starts_with("risky/check: "), "{}", seen[1]);
    // The report keeps the failed attempt next to the fallback.
    let nested = &node_report(&report, "guard").nested;
    assert_eq!(nested.len(), 2);
    assert_eq!(nested[0].status, RunStatus::Failed);
    assert_eq!(nested[0].nodes[1].status, NodeStatus::Failed);
    assert_eq!(nested[1].label.as_deref(), Some("fallback"));
    assert_eq!(nested[1].status, RunStatus::Completed);
}

#[test]
fn without_a_fallback_the_last_failure_fails_the_node() {
    let wf = guarded(json!({"body": "risky"}));
    let registry = registry();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("guard")];
    assert_eq!(
        definition.outputs.len(),
        1,
        "no `recovered` without a fallback"
    );

    let report =
        executor(&wf, &registry).run(&inputs(&[("x", Value::Int(-3))]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "guard").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Processing);
    assert_eq!(error.path_text(), "risky/check");
    assert!(matches!(
        report.outputs[&InterfaceId::from_static("y")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn a_retry_is_bounded_and_every_attempt_is_reported() {
    let (registry, log) = registry_with_log();
    let wf = guarded(json!({"body": "risky", "fallback": "safe", "attempts": 3}));
    let mut executor = executor(&wf, &registry);

    // Two failures, three attempts: the third succeeds.
    let report = executor.run(
        &inputs(&[("failures", Value::Int(2))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "y"), 5);
    assert!(!flag(&report, "recovered"));
    let nested = &node_report(&report, "guard").nested;
    assert_eq!(
        nested
            .iter()
            .map(|run| (run.iteration, run.status))
            .collect::<Vec<_>>(),
        [
            (Some(0), RunStatus::Failed),
            (Some(1), RunStatus::Failed),
            (Some(2), RunStatus::Completed)
        ]
    );
    // What a failed attempt did before it failed has happened: nothing is
    // undone, and the state of its nodes is kept.
    assert_eq!(*log.lock().unwrap(), ["begin", "begin", "begin"]);

    // Five more failures than attempts: the fallback after the third.
    executor.reset();
    log.lock().unwrap().clear();
    let report = executor.run(
        &inputs(&[("failures", Value::Int(8))]),
        &RunOptions::default(),
    );
    assert_eq!(int(&report, "y"), -1);
    assert!(flag(&report, "recovered"));
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[3], "risky[2]/ready: not ready (attempt 3)");
    assert_eq!(node_report(&report, "guard").nested.len(), 4);

    // Retries count as loop iterations of the run.
    executor.reset();
    let mut options = RunOptions::default();
    options.budget.max_loop_iterations = Some(1);
    let report = executor.run(&inputs(&[("failures", Value::Int(8))]), &options);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "guard").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
}

#[test]
fn cancellation_budgets_and_internal_errors_are_never_caught() {
    let (registry, log) = registry_with_log();
    let body = |node: serde_json::Value| {
        json!({
            "outputs": {"y": {"type": "core.int", "source": {"node": "last", "port": "x"}}},
            "nodes": {
                "first": node,
                "last": {"type": "test.probe", "type_version": 1, "after": ["first"],
                         "inputs": {"tag": {"const": "after"}}}
            }
        })
    };
    let wf = |node: serde_json::Value| {
        workflow(json!({
            "outputs": {"y": {"type": "core.int", "source": {"node": "guard", "port": "y"}}},
            "subgraphs": {"body": body(node), "safe": safe()},
            "nodes": {"guard": {"try": {"body": "body", "fallback": "safe", "attempts": 3}}}
        }))
    };

    // A panic is a bug, not a condition of the part.
    let panicking = wf(json!({"type": "test.panic", "type_version": 1}));
    let report = executor(&panicking, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let guard = node_report(&report, "guard");
    assert_eq!(guard.error.as_ref().unwrap().kind, NodeErrorKind::Internal);
    assert_eq!(guard.nested.len(), 1, "one attempt, no retry, no fallback");

    // Cancellation ends the run.
    let cancelling = wf(json!({"type": "test.cancel", "type_version": 1}));
    let report = executor(&cancelling, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Cancelled);
    assert_eq!(node_report(&report, "guard").nested.len(), 1);

    // So does a budget.
    let counting = wf(json!({"type": "test.counter", "type_version": 1}));
    let mut options = RunOptions::default();
    options.budget.max_operations = Some(2);
    let report = executor(&counting, &registry).run(&inputs(&[]), &options);
    assert_eq!(report.status, RunStatus::Failed);
    let guard = node_report(&report, "guard");
    assert_eq!(guard.error.as_ref().unwrap().kind, NodeErrorKind::Budget);
    assert_eq!(guard.nested.len(), 1);

    assert!(log.lock().unwrap().is_empty(), "no fallback ran: {log:?}");
}

#[test]
fn a_failing_fallback_fails_the_node() {
    let wf = workflow(json!({
        "inputs": {"x": {"type": "core.int", "default": -1}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "guard", "port": "y"}}},
        "subgraphs": {
            "risky": risky(),
            "worse": {
                "inputs": {"x": {"type": "core.int"}},
                "outputs": {"y": {"type": "core.int", "source": {"node": "check", "port": "x"}}},
                "nodes": {"check": {"type": "test.positive", "type_version": 1,
                                    "inputs": {"x": {"input": "x"}}}}
            }
        },
        "nodes": {"guard": {"try": {"body": "risky", "fallback": "worse"},
                            "inputs": {"x": {"input": "x"}}}}
    }));
    let report = run(&wf, &[]);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "guard").error.clone().unwrap();
    assert_eq!(error.path_text(), "worse/check");
}

#[test]
fn a_try_is_checked_against_its_subgraphs() {
    let registry = registry();
    let at_guard = |wf: &Workflow| {
        let result = compile(wf, &registry);
        assert!(result.plan.is_none());
        codes_at(&result.diagnostics, "guard")
    };
    assert_eq!(
        at_guard(&guarded(json!({"body": "risky", "attempts": 0}))),
        ["invalid-try"]
    );
    assert_eq!(
        at_guard(&guarded(json!({"body": "gone", "fallback": "also_gone"}))),
        ["unknown-subgraph", "unknown-subgraph"]
    );
    // The fallback must produce what the body produces.
    let mut wf = guarded(json!({"body": "risky", "fallback": "safe"}));
    let fallback = wf
        .subgraphs
        .get_mut(&ov_core::SubgraphId::from_static("safe"))
        .unwrap();
    fallback.outputs.clear();
    assert!(at_guard(&wf).contains(&"branch-output-mismatch"));
    // The body cannot ask for the failure, and nothing may be called `recovered`.
    let wf = guarded(json!({"body": "safe", "fallback": "safe"}));
    assert!(at_guard(&wf).contains(&"invalid-try"));
    let mut wf = guarded(json!({"body": "risky", "fallback": "safe"}));
    for id in ["risky", "safe"] {
        let subgraph = wf
            .subgraphs
            .get_mut(&ov_core::SubgraphId::new(id).unwrap())
            .unwrap();
        let y = subgraph
            .outputs
            .remove(&InterfaceId::from_static("y"))
            .unwrap();
        subgraph
            .outputs
            .insert(InterfaceId::from_static("recovered"), y);
    }
    assert!(at_guard(&wf).contains(&"invalid-try"));
}

#[test]
fn a_try_round_trips_and_a_single_attempt_is_not_written() {
    let wf = guarded(json!({"body": "risky", "fallback": "safe"}));
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert!(text.contains("\"try\": {") && !text.contains("attempts"));
    assert_eq!(wf.nodes[&NodeId::from_static("guard")].kind.name(), "try");
    let roles: Vec<String> = wf.nodes[&NodeId::from_static("guard")]
        .kind
        .bodies()
        .into_iter()
        .map(|(role, _)| role)
        .collect();
    assert_eq!(roles, ["body", "fallback"]);

    let wf = guarded(json!({"body": "risky", "attempts": 4}));
    let text = wf.to_json().unwrap();
    assert!(text.contains("\"attempts\": 4"));
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
}
