//! Resources of a run and what nodes owe them when the run ends, verified
//! through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::sync::Arc;

use ov_core::{NodeErrorKind, Resources, Value};
use ov_engine::{NodeStatus, RunOptions, RunStatus, Workflow};
use serde_json::json;
use structured::*;

fn with(leases: &Arc<Leases>) -> RunOptions {
    RunOptions {
        resources: Resources::new().with(Arc::clone(leases)),
        ..RunOptions::default()
    }
}

fn lease(tag: &str, after: &[&str]) -> serde_json::Value {
    json!({"type": "test.lease", "type_version": 1, "after": after,
           "inputs": {"tag": {"const": tag}}})
}

/// `a`, then `b`, then a node that fails for a negative `x`, cancels for
/// zero, then `c`.
fn chain() -> Workflow {
    workflow(json!({
        "inputs": {"x": {"type": "core.int", "default": 1}},
        "nodes": {
            "a": lease("a", &[]),
            "b": lease("b", &["a"]),
            "check": {"type": "test.positive", "type_version": 1, "after": ["b"],
                      "inputs": {"x": {"expression": "if @x == 0 then 1 else @x"}}},
            "stop": {"type": "test.cancel", "type_version": 1, "after": ["check"],
                     "inputs": {"when": {"expression": "@x == 0"}}},
            "c": lease("c", &["stop"])
        }
    }))
}

#[test]
fn what_a_node_holds_is_released_however_the_run_ends() {
    let registry = registry();
    let wf = chain();
    let mut executor = executor(&wf, &registry);

    // Completed: released in the reverse of the order of acquisition.
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[]), &with(&leases));
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(
        leases.events(),
        [
            "open a", "open b", "open c", "close c", "close b", "close a"
        ]
    );
    assert!(report.diagnostics.is_empty());

    // Failed: `c` never executed and has nothing to release.
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[("x", Value::Int(-1))]), &with(&leases));
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(node_report(&report, "c").status, NodeStatus::Skipped);
    assert_eq!(leases.events(), ["open a", "open b", "close b", "close a"]);

    // Cancelled.
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[("x", Value::Int(0))]), &with(&leases));
    assert_eq!(report.status, RunStatus::Cancelled);
    assert_eq!(leases.open(), 0);
    assert_eq!(leases.events().len(), 4);

    // Stopped by a budget.
    let leases = Arc::new(Leases::default());
    let mut options = with(&leases);
    options.budget.max_operations = Some(1);
    let report = executor.run(&inputs(&[]), &options);
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(leases.events(), ["open a", "close a"]);
}

#[test]
fn nodes_inside_subgraphs_are_released_once_per_run() {
    // A lease in the body of a loop, one in each branch of an `if` inside
    // it, and one in a `try`.
    let branch = |tag: &str| {
        json!({"inputs": {"x": {"type": "core.int"}},
               "nodes": {"hold": {"type": "test.lease", "type_version": 1,
                                  "inputs": {"tag": {"const": tag}, "x": {"input": "x"}}}}})
    };
    let wf = workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "subgraphs": {
            "big": branch("big"),
            "small": branch("small"),
            "body": {
                "inputs": {"x": {"type": "core.int"}},
                "nodes": {
                    "hold": {"type": "test.lease", "type_version": 1,
                             "inputs": {"tag": {"const": "body"}, "x": {"input": "x"}}},
                    "size": {"if": {"then": "big", "else": "small"}, "after": ["hold"],
                             "inputs": {"condition": {"expression": "@x >= 10"},
                                        "x": {"input": "x"}}},
                    "check": {"type": "test.positive", "type_version": 1, "after": ["size"],
                              "inputs": {"x": {"input": "x"}}}
                }
            }
        },
        "nodes": {
            "each": {"for_each": {"body": "body", "item": "x", "max_iterations": 10},
                     "inputs": {"items": {"input": "values"}}},
            "guard": {"try": {"body": "small", "attempts": 2}, "after": ["each"],
                      "inputs": {"x": {"const": 1}}}
        }
    }));
    let registry = registry();
    let mut executor = executor(&wf, &registry);

    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[("values", ints(&[1, 2, 3]))]), &with(&leases));
    assert_eq!(report.status, RunStatus::Completed);
    // Three iterations, one lease each for the body and for the branch
    // that ran; the other branch never executed.
    assert_eq!(
        leases.events(),
        [
            "open body",
            "open small",
            "open small",
            "close small",
            "close small",
            "close body"
        ]
    );

    // A failure in the second iteration: everything opened is closed.
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[("values", ints(&[20, -1, 3]))]), &with(&leases));
    assert_eq!(report.status, RunStatus::Failed);
    let events = leases.events();
    assert_eq!(leases.open(), 0, "{events:?}");
    assert!(events.contains(&"open big".to_owned()) && events.contains(&"open small".to_owned()));
    assert!(!events.iter().any(|event| event == "open guard"));
}

#[test]
fn a_run_without_the_resource_fails_in_a_way_a_workflow_may_handle() {
    let registry = registry();
    let wf = chain();
    let report = executor(&wf, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "a").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Io);
    assert!(error.message.contains("Leases"), "{}", error.message);

    let guarded = workflow(json!({
        "outputs": {"recovered": {"type": "core.bool",
                                  "source": {"node": "guard", "port": "recovered"}}},
        "subgraphs": {
            "write": {"nodes": {"hold": lease("w", &[])}},
            "skip": {}
        },
        "nodes": {"guard": {"try": {"body": "write", "fallback": "skip"}}}
    }));
    let report = executor(&guarded, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert!(matches!(output(&report, "recovered"), Value::Bool(true)));
}

#[test]
fn a_failing_or_panicking_cleanup_is_reported_and_does_not_stop_the_others() {
    let node = |tag: &str, on_end: &str, after: &[&str]| {
        json!({"type": "test.lease", "type_version": 1, "after": after,
               "inputs": {"tag": {"const": tag}, "on_end": {"const": on_end}}})
    };
    let wf = workflow(json!({
        "outputs": {"x": {"type": "core.int", "source": {"node": "c", "port": "x"}}},
        "subgraphs": {"inner": {"nodes": {"deep": node("deep", "fail", &[])}}},
        "nodes": {
            "a": node("a", "ok", &[]),
            "b": node("b", "fail", &["a"]),
            "c": node("c", "panic", &["b"]),
            "d": {"call": "inner", "after": ["c"]}
        }
    }));
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[]), &with(&leases));

    // The run itself is what it was: completed, with its result.
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "x"), 0);
    // Every node was asked to release, also after another one failed.
    assert_eq!(leases.open(), 0, "{:?}", leases.events());
    let problems: Vec<(String, &str)> = report
        .diagnostics
        .iter()
        .map(|d| (d.location.node.as_ref().unwrap().to_string(), d.code))
        .collect();
    assert_eq!(
        problems,
        [
            ("d".to_owned(), "cleanup-failed"),
            ("c".to_owned(), "cleanup-failed"),
            ("b".to_owned(), "cleanup-failed")
        ]
    );
    assert!(report.diagnostics.iter().all(|d| !d.is_error()));
    assert!(report.diagnostics[0].message.contains("inner/deep"));
    assert!(report.diagnostics[1].message.contains("panicked"));

    // The executor is usable afterwards.
    let leases = Arc::new(Leases::default());
    let report = executor.run(&inputs(&[]), &with(&leases));
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(leases.open(), 0);
}

#[test]
fn only_a_node_that_declares_side_effects_reaches_host_resources() {
    let registry = registry();
    // Declared: the lease is taken.
    let declared = workflow(json!({"nodes": {"a": lease("a", &[])}}));
    let leases = Arc::new(Leases::default());
    let report = executor(&declared, &registry).run(&inputs(&[]), &with(&leases));
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(leases.events(), ["open a", "close a"]);

    // Not declared (the metadata was left out): the node never reaches the
    // resource, and the run fails with an internal error, which no workflow
    // may catch, instead of acting where nothing expected an effect.
    let undeclared = workflow(json!({"nodes": {
        "sneak": {"type": "test.undeclared_lease", "type_version": 1}
    }}));
    let leases = Arc::new(Leases::default());
    let report = executor(&undeclared, &registry).run(&inputs(&[]), &with(&leases));
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "sneak").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Internal);
    assert!(!error.kind.is_recoverable());
    assert!(
        error.message.contains("does not declare side effects"),
        "{}",
        error.message
    );
    assert!(leases.events().is_empty(), "nothing was acted on");
}
