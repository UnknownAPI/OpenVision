//! `for_each` and `repeat`: bounded iteration over subgraphs, verified
//! through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use ov_core::{NodeErrorKind, NodeId, Value};
use ov_engine::{NodeStatus, RunOptions, RunStatus, Validity, Workflow, compile};
use serde_json::json;
use structured::*;

fn list_of_int() -> serde_json::Value {
    json!({"type": "core.list", "args": ["core.int"]})
}

/// `step(item, acc, extra = 10, i) -> (acc, shifted, big)`:
/// `acc + item`, `item + extra`, and whether the item is at least 2.
/// It records every item it sees and fails on a negative one.
fn step() -> serde_json::Value {
    json!({
        "inputs": {
            "item": {"type": "core.int"},
            "acc": {"type": "core.int", "default": 0},
            "extra": {"type": "core.int", "default": 10},
            "i": {"type": "core.int", "default": 0}
        },
        "outputs": {
            "acc": {"type": "core.int", "source": {"node": "sum", "port": "sum"}},
            "shifted": {"type": "core.int", "source": {"node": "shift", "port": "sum"}},
            "big": {"type": "core.bool", "source": {"node": "big", "port": "yes"}},
            "at": {"type": "core.int", "source": {"node": "seen", "port": "x"}}
        },
        "nodes": {
            "check": {"type": "test.positive", "type_version": 1, "inputs": {"x": {"input": "item"}}},
            "seen": {"type": "test.record", "type_version": 1, "after": ["check"],
                     "inputs": {"n": {"input": "item"}, "x": {"input": "i"}}},
            "sum": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"input": "acc"},
                               "b": {"connection": {"node": "check", "port": "x"}}}},
            "shift": {"type": "test.add", "type_version": 1,
                      "inputs": {"a": {"input": "item"}, "b": {"input": "extra"}}},
            "big": {"type": "test.at_least", "type_version": 1,
                    "inputs": {"a": {"input": "item"}, "b": {"const": 2}}}
        }
    })
}

fn each(operation: serde_json::Value) -> Workflow {
    workflow(json!({
        "inputs": {"values": {"type": list_of_int()}, "start": {"type": "core.int", "default": 0}},
        "outputs": {
            "total": {"type": "core.int", "source": {"node": "each", "port": "acc"}},
            "shifted": {"type": list_of_int(), "source": {"node": "each", "port": "shifted"}},
            "big": {"type": {"type": "core.list", "args": ["core.bool"]},
                    "source": {"node": "each", "port": "big"}},
            "at": {"type": list_of_int(), "source": {"node": "each", "port": "at"}}
        },
        "subgraphs": {"step": step()},
        "nodes": {"each": {"for_each": operation, "inputs": {
            "items": {"input": "values"}, "acc": {"input": "start"}, "extra": {"const": 100}}}}
    }))
}

fn standard() -> Workflow {
    each(
        json!({"body": "step", "item": "item", "index": "i", "carry": ["acc"],
                "max_iterations": 5}),
    )
}

// ------------------------------------------------------------- for_each

#[test]
fn for_each_maps_reduces_and_passes_the_index() {
    let (registry, log) = registry_with_log();
    let wf = standard();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());

    let definition = &result.definitions[&NodeId::from_static("each")];
    assert_eq!(definition.id.as_str(), "core.for_each");
    let inputs: Vec<_> = definition
        .inputs
        .iter()
        .map(|p| format!("{}: {}", p.id, p.ty))
        .collect();
    // The item and the index are supplied by the loop, not by the caller.
    assert_eq!(
        inputs,
        [
            "items: core.list<core.int>",
            "acc: core.int",
            "extra: core.int"
        ]
    );
    let outputs: Vec<_> = definition
        .outputs
        .iter()
        .map(|p| format!("{}: {}", p.id, p.ty))
        .collect();
    assert_eq!(
        outputs,
        [
            "acc: core.int",
            "at: core.list<core.int>",
            "big: core.list<core.bool>",
            "shifted: core.list<core.int>"
        ]
    );
    assert!(definition.capabilities.side_effects, "the body has a probe");

    let report = executor(&wf, &registry).run(&inputs_of(&[1, 2, 3], 1000), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "total"), 1006, "reduce: 1000 + 1 + 2 + 3");
    assert_eq!(int_list(&report, "shifted"), [101, 102, 103], "map");
    assert_eq!(int_list(&report, "at"), [0, 1, 2], "the index");
    assert_eq!(*log.lock().unwrap(), ["1", "2", "3"], "in order");

    let nested = &node_report(&report, "each").nested;
    assert_eq!(nested.len(), 3);
    assert_eq!(
        nested.iter().map(|run| run.iteration).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2)]
    );
    assert_eq!(nested[1].subgraph.as_str(), "step");
    assert_eq!(nested[1].nodes.len(), 5);
}

fn inputs_of(
    values: &[i64],
    start: i64,
) -> std::collections::BTreeMap<ov_core::InterfaceId, Value> {
    inputs(&[("values", ints(values)), ("start", Value::Int(start))])
}

#[test]
fn an_empty_list_runs_nothing_and_gives_empty_lists_and_initial_values() {
    let (registry, log) = registry_with_log();
    let report = executor(&standard(), &registry).run(&inputs_of(&[], 7), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(node_report(&report, "each").status, NodeStatus::Ok);
    assert!(node_report(&report, "each").nested.is_empty());
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(
        int(&report, "total"),
        7,
        "the carried value is the initial one"
    );
    assert_eq!(int_list(&report, "shifted"), Vec::<i64>::new());
    // An empty collected list still has its element type.
    assert_eq!(
        output(&report, "big").value_type().to_string(),
        "core.list<core.bool>"
    );
}

#[test]
fn keep_filters_the_items() {
    let wf = workflow(json!({
        "inputs": {"values": {"type": list_of_int()}},
        "outputs": {
            "kept": {"type": list_of_int(), "source": {"node": "each", "port": "kept"}},
            "big": {"type": {"type": "core.list", "args": ["core.bool"]},
                    "source": {"node": "each", "port": "big"}}
        },
        "subgraphs": {"step": step()},
        "nodes": {"each": {"for_each": {"body": "step", "item": "item", "keep": "big",
                                         "max_iterations": 10},
                           "inputs": {"items": {"input": "values"}}}}
    }));
    let report = run(&wf, &[("values", ints(&[5, 1, 2, 0, 9]))]);
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int_list(&report, "kept"), [5, 2, 9]);
    // The flag itself is collected like every other output.
    assert_eq!(
        format!("{:?}", output(&report, "big").summary())
            .matches("true")
            .count(),
        3
    );
    let report = run(&wf, &[("values", ints(&[]))]);
    assert_eq!(int_list(&report, "kept"), Vec::<i64>::new());
}

#[test]
fn a_failing_iteration_fails_the_loop_and_names_itself() {
    let (registry, log) = registry_with_log();
    let report =
        executor(&standard(), &registry).run(&inputs_of(&[4, -1, 6], 0), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let each = node_report(&report, "each");
    let error = each.error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Processing);
    assert_eq!(error.path_text(), "step[1]/check");
    assert_eq!(error.path[0].iteration, Some(1));
    // Nothing runs after the failure, and nothing partial is published.
    assert_eq!(*log.lock().unwrap(), ["4"]);
    assert_eq!(each.nested.len(), 2);
    assert_eq!(each.nested[1].status, RunStatus::Failed);
    assert!(matches!(
        report.outputs[&ov_core::InterfaceId::from_static("shifted")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn every_loop_is_bounded_by_its_own_limit_and_by_the_run() {
    let (registry, log) = registry_with_log();
    let wf = standard();
    let mut executor = executor(&wf, &registry);

    // Its own limit: checked before anything runs.
    let report = executor.run(&inputs_of(&[1, 2, 3, 4, 5, 6], 0), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "each").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(error.message.contains("6 items") && error.message.contains("limited to 5"));
    assert!(log.lock().unwrap().is_empty(), "no iteration ran");
    assert!(error.path.is_empty(), "the loop itself refused");

    // The run's limit on iterations: the third is refused.
    let mut options = RunOptions::default();
    options.budget.max_loop_iterations = Some(2);
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    let error = node_report(&report, "each").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(error.message.contains("2 loop iterations"));
    assert_eq!(*log.lock().unwrap(), ["1", "2"]);

    // The run's limit on the size of lists: the input of the loop.
    let mut options = RunOptions::default();
    options.budget.max_collection_size = Some(2);
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    let error = node_report(&report, "each").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(
        error.message.contains("`items` has 3 items"),
        "{}",
        error.message
    );

    // The operation budget counts the nodes of every iteration.
    let mut options = RunOptions::default();
    options.budget.max_operations = Some(1 + 5 + 2);
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    let error = node_report(&report, "each").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert_eq!(error.path[0].iteration, Some(1));
    assert_eq!(report.status, RunStatus::Failed, "a stopped run is invalid");
}

#[test]
fn a_report_keeps_a_bounded_number_of_iterations() {
    let wf =
        each(json!({"body": "step", "item": "item", "carry": ["acc"], "max_iterations": 1000}));
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let many: Vec<i64> = (0..100).collect();

    let report = executor.run(&inputs_of(&many, 0), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "total"), 4950, "all hundred ran");
    let each = node_report(&report, "each");
    assert_eq!(each.nested.len(), 32);
    assert_eq!(each.nested_omitted, 68);

    let mut options = RunOptions::default();
    options.trace.max_iterations_per_node = 0;
    let report = executor.run(&inputs_of(&many, 0), &options);
    assert_eq!(node_report(&report, "each").nested.len(), 0);
    assert_eq!(node_report(&report, "each").nested_omitted, 100);

    // The iteration that fails is reported even beyond the bound.
    let mut failing = many.clone();
    failing[50] = -1;
    let report = executor.run(&inputs_of(&failing, 0), &options);
    let each = node_report(&report, "each");
    assert_eq!(each.nested.len(), 1);
    assert_eq!(each.nested[0].iteration, Some(50));
    assert_eq!(each.nested_omitted, 50);
}

#[test]
fn loops_nest_and_node_state_in_a_body_lasts_across_iterations() {
    // `rows` goes through a list of lists; for every row `cells` runs
    // `step`. A counter in `row` counts every row it has seen.
    let wf = workflow(json!({
        "inputs": {"table": {"type": {"type": "core.list", "args": [list_of_int()]}}},
        "outputs": {
            "sums": {"type": list_of_int(), "source": {"node": "rows", "port": "sum"}},
            "seen": {"type": list_of_int(), "source": {"node": "rows", "port": "seen"}}
        },
        "subgraphs": {
            "step": step(),
            "row": {
                "inputs": {"cells": {"type": list_of_int()}},
                "outputs": {
                    "sum": {"type": "core.int", "source": {"node": "cells", "port": "acc"}},
                    "seen": {"type": "core.int", "source": {"node": "count", "port": "count"}}
                },
                "nodes": {
                    "count": {"type": "test.counter", "type_version": 1},
                    "cells": {"for_each": {"body": "step", "item": "item", "carry": ["acc"],
                                           "max_iterations": 10},
                              "inputs": {"items": {"input": "cells"}}}
                }
            }
        },
        "nodes": {"rows": {"for_each": {"body": "row", "item": "cells", "max_iterations": 10},
                           "inputs": {"items": {"input": "table"}}}}
    }));
    let table = |rows: &[&[i64]]| {
        Value::list(
            ov_core::Type::list(ov_core::Type::from(ov_core::core_types::INT)),
            rows.iter().map(|row| ints(row)).collect(),
        )
        .unwrap()
    };
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let report = executor.run(
        &inputs(&[("table", table(&[&[1, 2], &[], &[10, 20, 30]]))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int_list(&report, "sums"), [3, 0, 60]);
    assert_eq!(
        int_list(&report, "seen"),
        [1, 2, 3],
        "one counter for the loop"
    );
    let rows = &node_report(&report, "rows").nested;
    assert_eq!(
        rows[2].nodes[0].nested.len(),
        3,
        "iterations inside an iteration"
    );

    // The state lasts until the executor is reset, like any node state.
    let report = executor.run(
        &inputs(&[("table", table(&[&[1]]))]),
        &RunOptions::default(),
    );
    assert_eq!(int_list(&report, "seen"), [4]);
    executor.reset();
    let report = executor.run(
        &inputs(&[("table", table(&[&[1]]))]),
        &RunOptions::default(),
    );
    assert_eq!(int_list(&report, "seen"), [1]);

    // A failure deep inside names every level.
    let report = executor.run(
        &inputs(&[("table", table(&[&[1], &[2, -3]]))]),
        &RunOptions::default(),
    );
    let error = node_report(&report, "rows").error.clone().unwrap();
    assert_eq!(error.path_text(), "row[1]/cells/step[1]/check");
}

// --------------------------------------------------------------- repeat

/// `double(x, i, limit = 100) -> (x, done, was)`: `x + x`; done when the
/// result is at least `limit`.
fn double() -> serde_json::Value {
    json!({
        "inputs": {"x": {"type": "core.int"}, "i": {"type": "core.int", "default": 0},
                   "limit": {"type": "core.int", "default": 100}},
        "outputs": {
            "x": {"type": "core.int", "source": {"node": "twice", "port": "sum"}},
            "done": {"type": "core.bool", "source": {"node": "enough", "port": "yes"}},
            "was": {"type": "core.int", "source": {"node": "seen", "port": "x"}}
        },
        "nodes": {
            "seen": {"type": "test.record", "type_version": 1,
                     "inputs": {"n": {"input": "i"}, "x": {"input": "x"}}},
            "twice": {"type": "test.add", "type_version": 1,
                      "inputs": {"a": {"input": "x"}, "b": {"input": "x"}}},
            "enough": {"type": "test.at_least", "type_version": 1,
                       "inputs": {"a": {"connection": {"node": "twice", "port": "sum"}},
                                  "b": {"input": "limit"}}}
        }
    })
}

fn repeat(operation: serde_json::Value, bound: serde_json::Value) -> Workflow {
    let mut bindings = json!({"x": {"input": "start"}, "limit": {"input": "limit"}});
    for (key, value) in bound.as_object().unwrap() {
        bindings[key] = value.clone();
    }
    workflow(json!({
        "inputs": {"start": {"type": "core.int", "default": 1},
                   "times": {"type": "core.int", "default": 5},
                   "limit": {"type": "core.int", "default": 100}},
        "outputs": {
            "x": {"type": "core.int", "source": {"node": "again", "port": "x"}},
            "was": {"type": list_of_int(), "source": {"node": "again", "port": "was"}}
        },
        "subgraphs": {"double": double()},
        "nodes": {"again": {"repeat": operation, "inputs": bindings}}
    }))
}

#[test]
fn repeat_runs_a_given_number_of_times() {
    let wf = repeat(
        json!({"body": "double", "carry": ["x"], "index": "i", "max_iterations": 10}),
        json!({"count": {"input": "times"}}),
    );
    let (registry, log) = registry_with_log();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("again")];
    assert_eq!(definition.id.as_str(), "core.repeat");
    let ports: Vec<&str> = definition.inputs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ports, ["count", "limit", "x"]);

    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs(&[]), &RunOptions::default());
    assert_eq!(int(&report, "x"), 32);
    assert_eq!(int_list(&report, "was"), [1, 2, 4, 8, 16]);
    assert_eq!(*log.lock().unwrap(), ["0", "1", "2", "3", "4"]);

    // Zero times: the carried value is the initial one, lists are empty.
    let report = executor.run(&inputs(&[("times", Value::Int(0))]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "x"), 1);
    assert_eq!(int_list(&report, "was"), Vec::<i64>::new());

    let report = executor.run(
        &inputs(&[("times", Value::Int(-1))]),
        &RunOptions::default(),
    );
    let error = node_report(&report, "again").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::InvalidInput);

    let report = executor.run(
        &inputs(&[("times", Value::Int(11))]),
        &RunOptions::default(),
    );
    let error = node_report(&report, "again").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(error.message.contains("11 iterations") && error.message.contains("limited to 10"));
}

#[test]
fn repeat_until_stops_or_fails_at_its_limit() {
    let wf = repeat(
        json!({"body": "double", "carry": ["x"], "stop": "done", "max_iterations": 10}),
        json!({}),
    );
    let registry = registry();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("again")];
    let ports: Vec<&str> = definition.inputs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ports, ["i", "limit", "x"], "no count: the body decides");

    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "x"), 128);
    assert_eq!(node_report(&report, "again").nested.len(), 7);

    // Already large enough: the body still runs once (it decides).
    let report = executor.run(
        &inputs(&[("start", Value::Int(500))]),
        &RunOptions::default(),
    );
    assert_eq!(int(&report, "x"), 1000);

    // Never reaches the limit within ten iterations: an invalid run.
    let report = executor.run(
        &inputs(&[("limit", Value::Int(1_000_000))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "again").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(
        error.message.contains("did not stop within 10"),
        "{}",
        error.message
    );
    assert!(matches!(
        report.outputs[&ov_core::InterfaceId::from_static("x")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn cancellation_ends_a_loop_between_iterations() {
    // The body requests cancellation in the iteration with index 1.
    let wf = workflow(json!({
        "outputs": {"n": {"type": list_of_int(), "source": {"node": "again", "port": "n"}}},
        "subgraphs": {"body": {
            "inputs": {"i": {"type": "core.int"}},
            "outputs": {"n": {"type": "core.int", "source": {"node": "seen", "port": "x"}}},
            "nodes": {
                "seen": {"type": "test.record", "type_version": 1,
                         "inputs": {"n": {"input": "i"}, "x": {"input": "i"}}},
                "second": {"type": "test.at_least", "type_version": 1,
                           "inputs": {"a": {"input": "i"}, "b": {"const": 1}}},
                "stop": {"type": "test.cancel", "type_version": 1, "after": ["seen"],
                         "inputs": {"when": {"connection": {"node": "second", "port": "yes"}}}}
            }
        }},
        "nodes": {"again": {"repeat": {"body": "body", "index": "i", "max_iterations": 100},
                            "inputs": {"count": {"const": 50}}}}
    }));
    let (registry, log) = registry_with_log();
    let report = executor(&wf, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Cancelled);
    let error = node_report(&report, "again").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Cancelled);
    assert_eq!(
        *log.lock().unwrap(),
        ["0", "1"],
        "no iteration starts after it"
    );
}

// ----------------------------------------------------------- validation

#[test]
fn a_loop_must_use_the_interface_of_its_body_consistently() {
    let registry = registry();
    let problems = |operation: serde_json::Value| {
        let result = compile(&each(operation), &registry);
        assert!(result.plan.is_none());
        result
            .diagnostics
            .iter()
            .filter(|d| d.code == "invalid-loop")
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
    };
    let one = |operation: serde_json::Value, expected: &str| {
        let found = problems(operation);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains(expected), "{}", found[0]);
    };
    one(
        json!({"body": "step", "item": "nope", "carry": ["acc"], "max_iterations": 5}),
        "no input `nope` to receive the item",
    );
    one(
        json!({"body": "step", "item": "item", "carry": ["acc"], "max_iterations": 0}),
        "at least 1",
    );
    one(
        json!({"body": "step", "item": "item", "index": "big", "carry": ["acc"], "max_iterations": 5}),
        "no input `big` to receive the index",
    );
    one(
        json!({"body": "step", "item": "item", "index": "item", "carry": ["acc"], "max_iterations": 5}),
        "both the item and the index",
    );
    one(
        json!({"body": "step", "item": "item", "carry": ["acc", "shifted"], "max_iterations": 5}),
        "lacks one of them for `shifted`",
    );
    one(
        json!({"body": "step", "item": "item", "carry": ["acc", "item"], "max_iterations": 5}),
        "cannot be carried as well",
    );
    one(
        json!({"body": "step", "item": "item", "carry": ["acc"], "keep": "shifted", "max_iterations": 5}),
        "names a boolean output",
    );
    one(
        json!({"body": "step", "item": "item", "carry": ["acc"], "keep": "gone", "max_iterations": 5}),
        "no output `gone` for `keep`",
    );

    // Names the loop needs for itself.
    let reserved = workflow(json!({
        "subgraphs": {
            "takes_items": {"inputs": {"x": {"type": "core.int"}, "items": {"type": "core.int"}}},
            "gives_kept": {"inputs": {"x": {"type": "core.int"}},
                           "outputs": {"kept": {"type": "core.bool",
                                                "source": {"node": "n", "port": "yes"}}},
                           "nodes": {"n": {"type": "test.at_least", "type_version": 1,
                                           "inputs": {"a": {"input": "x"}, "b": {"const": 0}}}}},
            "takes_count": {"inputs": {"count": {"type": "core.int"}}},
            "mixed": {"inputs": {"v": {"type": "core.int"}},
                      "outputs": {"v": {"type": "core.bool", "source": {"node": "n", "port": "yes"}}},
                      "nodes": {"n": {"type": "test.at_least", "type_version": 1,
                                      "inputs": {"a": {"input": "v"}, "b": {"const": 0}}}}}
        },
        "nodes": {
            "a": {"for_each": {"body": "takes_items", "item": "x", "max_iterations": 1},
                  "inputs": {"items": {"const": []}}},
            "b": {"for_each": {"body": "gives_kept", "item": "x", "keep": "kept", "max_iterations": 1},
                  "inputs": {"items": {"const": []}}},
            "c": {"repeat": {"body": "takes_count", "max_iterations": 1},
                  "inputs": {"count": {"const": 1}}},
            "d": {"repeat": {"body": "mixed", "carry": ["v"], "max_iterations": 1},
                  "inputs": {"count": {"const": 1}, "v": {"const": 1}}},
            "e": {"repeat": {"body": "gone", "max_iterations": 1}}
        }
    }));
    let result = compile(&reserved, &registry);
    for node in ["a", "b", "c", "d"] {
        assert_eq!(
            codes_at(&result.diagnostics, node),
            ["invalid-loop"],
            "{node}"
        );
    }
    assert_eq!(codes_at(&result.diagnostics, "e"), ["unknown-subgraph"]);
}

#[test]
fn loops_round_trip_and_a_loop_without_a_bound_is_not_a_workflow() {
    let wf = standard();
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert!(text.contains("\"for_each\": {") && text.contains("\"max_iterations\": 5"));
    let unbounded = text.replace("\"max_iterations\": 5", "\"note\": 5");
    assert!(Workflow::from_json(&unbounded).is_err());
    let unbounded = text.replace(",\n        \"max_iterations\": 5", "");
    let error = Workflow::from_json(&unbounded).unwrap_err().to_string();
    assert!(error.contains("max_iterations"), "{error}");

    let wf = repeat(
        json!({"body": "double", "carry": ["x"], "stop": "done", "max_iterations": 10}),
        json!({}),
    );
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert_eq!(
        wf.nodes[&NodeId::from_static("again")].kind.name(),
        "repeat"
    );
}

#[test]
fn a_loop_cannot_run_the_subgraph_it_is_in() {
    let wf = workflow(json!({
        "subgraphs": {"again": {
            "inputs": {"x": {"type": "core.int"}},
            "nodes": {"inner": {"repeat": {"body": "again", "max_iterations": 3},
                                "inputs": {"count": {"const": 2}, "x": {"input": "x"}}}}
        }},
        "nodes": {"start": {"call": "again", "inputs": {"x": {"const": 1}}}}
    }));
    let result = compile(&wf, &registry());
    assert!(codes(&result.diagnostics).contains(&"recursive-subgraph"));
    assert!(result.plan.is_none());
}

// ---------------------------------------------------------------- traces

fn all_nodes(nodes: &[ov_engine::NodeReport], into: &mut Vec<ov_engine::NodeReport>) {
    for node in nodes {
        into.push(node.clone());
        for run in &node.nested {
            all_nodes(&run.nodes, into);
        }
    }
}

#[test]
fn exclusive_time_counts_nothing_twice() {
    let wf = standard();
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);

    let each = node_report(&report, "each");
    let inside: std::time::Duration = each.nested.iter().map(|run| run.duration).sum();
    assert_eq!(
        each.exclusive_duration,
        each.duration.saturating_sub(inside)
    );
    assert!(each.exclusive_duration <= each.duration);

    // A node that runs no subgraph cost what it took.
    let mut nodes = Vec::new();
    all_nodes(&report.nodes, &mut nodes);
    assert_eq!(nodes.len(), 1 + 3 * 5);
    for node in nodes.iter().filter(|node| node.nested.is_empty()) {
        assert_eq!(node.exclusive_duration, node.duration);
    }
    // The sum over every node at every depth stays within the run.
    let exclusive: std::time::Duration = nodes.iter().map(|node| node.exclusive_duration).sum();
    assert!(exclusive <= report.total_duration);
    // The inclusive sum would count the body nodes twice.
    let inclusive: std::time::Duration = nodes.iter().map(|node| node.duration).sum();
    assert!(inclusive >= exclusive);
}

#[test]
fn trace_levels_decide_how_much_a_report_describes() {
    let wf = standard();
    let registry = registry();
    let mut executor = executor(&wf, &registry);

    let mut options = RunOptions::default();
    options.trace.level = ov_engine::TraceLevel::Minimal;
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(
        int(&report, "total"),
        6,
        "the result does not depend on the level"
    );
    assert!(report.nodes.is_empty(), "nothing failed");
    assert_eq!(report.trace_level, ov_engine::TraceLevel::Minimal);
    assert!(!report.trace_truncated, "nothing was asked for");

    // What fails is described at every level.
    let report = executor.run(&inputs_of(&[1, -2, 3], 0), &options);
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.nodes.len(), 1);
    let each = &report.nodes[0];
    assert_eq!(each.nested.len(), 1, "only the iteration that failed");
    assert_eq!(each.nested[0].iteration, Some(1));
    assert_eq!(each.nested_omitted, 1);
    assert_eq!(each.nested[0].nodes.len(), 1);
    assert_eq!(each.nested[0].nodes[0].node, NodeId::new("check").unwrap());

    options.trace.level = ov_engine::TraceLevel::Normal;
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    let each = node_report(&report, "each");
    assert_eq!(each.nested.len(), 3);
    assert!(each.outputs.is_empty());
    assert!(
        each.nested[0]
            .nodes
            .iter()
            .all(|node| node.outputs.is_empty())
    );

    options.trace.level = ov_engine::TraceLevel::Debug;
    options.trace.max_value_chars = 6;
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    let each = node_report(&report, "each");
    assert_eq!(each.outputs["acc"], "6");
    assert_eq!(
        each.outputs["shifted"], "[101, …",
        "values are cut, not kept whole"
    );
    let sum = each.nested[2]
        .nodes
        .iter()
        .find(|node| node.node.as_str() == "sum")
        .unwrap();
    assert_eq!(sum.outputs["sum"], "6", "the third iteration is told apart");
}

#[test]
fn a_trace_is_bounded_over_the_whole_run() {
    // Two levels of loops: 20 rows of 20 cells would be 2000 node entries.
    let wf = workflow(json!({
        "inputs": {"table": {"type": {"type": "core.list", "args": [list_of_int()]}}},
        "outputs": {"sums": {"type": list_of_int(), "source": {"node": "rows", "port": "sum"}}},
        "subgraphs": {
            "step": step(),
            "row": {
                "inputs": {"row": {"type": list_of_int()}},
                "outputs": {"sum": {"type": "core.int", "source": {"node": "cells", "port": "acc"}}},
                "nodes": {"cells": {"for_each": {"body": "step", "item": "item", "carry": ["acc"],
                                                  "max_iterations": 100},
                                    "inputs": {"items": {"input": "row"}}}}
            }
        },
        "nodes": {"rows": {"for_each": {"body": "row", "item": "row", "max_iterations": 100},
                           "inputs": {"items": {"input": "table"}}}}
    }));
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let table = Value::list(
        ov_core::Type::list(ov_core::Type::Named(ov_core::core_types::INT.clone())),
        (0..20)
            .map(|_| {
                Value::list(
                    ov_core::Type::Named(ov_core::core_types::INT.clone()),
                    (0..20).map(Value::Int).collect(),
                )
                .unwrap()
            })
            .collect(),
    )
    .unwrap();
    let inputs = [(ov_core::InterfaceId::new("table").unwrap(), table)]
        .into_iter()
        .collect();

    let mut options = RunOptions::default();
    options.trace.max_entries = 150;
    let report = executor.run(&inputs, &options);
    assert_eq!(
        report.status,
        RunStatus::Completed,
        "the bound is on the report"
    );
    assert!(report.trace_truncated);
    let mut nodes = Vec::new();
    all_nodes(&report.nodes, &mut nodes);
    assert!(nodes.len() <= 1 + 150, "{} entries", nodes.len());
    let omitted: u64 = nodes.iter().map(|node| node.nested_omitted).sum();
    assert!(omitted > 0);

    // Without the bound everything the per-node bound admits is there.
    let report = executor.run(&inputs, &RunOptions::default());
    assert!(!report.trace_truncated);
}

#[test]
fn trace_events_give_every_execution_an_identity_and_a_parent() {
    let wf = standard();
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs_of(&[1, 2], 0), &RunOptions::default());
    let events = ov_engine::trace_events(&report);

    assert_eq!(events.len(), 1 + 2 * (1 + 5));
    for (index, event) in events.iter().enumerate() {
        assert_eq!(event.id, index);
        if let Some(parent) = event.parent {
            assert!(parent < index, "parents come first");
            assert_eq!(
                events[parent].depth + usize::from(event.kind == ov_engine::TraceEventKind::Run),
                event.depth
            );
        }
    }
    let paths: std::collections::BTreeSet<&str> =
        events.iter().map(|event| event.path.as_str()).collect();
    assert_eq!(paths.len(), events.len(), "paths are unique");
    assert!(paths.contains("each"));
    assert!(paths.contains("each[0]"));
    assert!(paths.contains("each[0]/sum"));
    assert!(
        paths.contains("each[1]/sum"),
        "the same node in another iteration"
    );

    let run = events.iter().find(|event| event.path == "each[1]").unwrap();
    assert_eq!(run.kind, ov_engine::TraceEventKind::Run);
    assert_eq!(run.iteration, Some(1));
    assert_eq!(run.parent, Some(0));
    assert_eq!(run.status, "completed");
    assert!(run.exclusive_ns <= run.inclusive_ns);
    let sum = events
        .iter()
        .find(|event| event.path == "each[1]/sum")
        .unwrap();
    assert_eq!(sum.parent, Some(run.id));
    assert_eq!(sum.status, "ok");
    assert_eq!(sum.depth, 1);
}

#[test]
fn a_run_reports_how_far_it_has_come() {
    let wf = standard();
    let registry = registry();
    let mut executor = executor(&wf, &registry);
    let progress = std::sync::Arc::new(ov_engine::RunProgress::default());
    let options = RunOptions {
        progress: Some(std::sync::Arc::clone(&progress)),
        ..RunOptions::default()
    };
    assert_eq!((progress.operations(), progress.iterations()), (0, 0));
    let report = executor.run(&inputs_of(&[1, 2, 3], 0), &options);
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(progress.operations(), 1 + 3 * 5);
    assert_eq!(progress.iterations(), 3);
}
