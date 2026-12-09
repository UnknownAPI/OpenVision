//! State variables and `set`: mutable values whose order of access the
//! graph must fix, verified through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use ov_core::{NodeErrorKind, NodeId, Value, VariableId};
use ov_engine::{NodeKind, RunOptions, RunStatus, VariableScope, Workflow, compile};
use serde_json::json;
use structured::*;

fn list_of_int() -> serde_json::Value {
    json!({"type": "core.list", "args": ["core.int"]})
}

/// `total` starts at 0, is set to `x`, read, increased by 10 and read again.
/// `order` says what the second write and the last read run after.
fn sequence(second_after: &[&str], last_after: &[&str]) -> Workflow {
    workflow(json!({
        "inputs": {"x": {"type": "core.int", "default": 5}},
        "variables": {"total": {"type": "core.int", "scope": "state", "value": 0}},
        "outputs": {
            "before": {"type": "core.int", "source": {"node": "start", "port": "sum"}},
            "middle": {"type": "core.int", "source": {"node": "read", "port": "sum"}},
            "written": {"type": "core.int", "source": {"node": "second", "port": "value"}},
            "after": {"type": "core.int", "source": {"node": "last", "port": "sum"}}
        },
        "nodes": {
            "start": {"type": "test.add", "type_version": 1,
                      "inputs": {"a": {"variable": "total"}, "b": {"const": 0}}},
            "first": {"set": "total", "after": ["start"], "inputs": {"value": {"input": "x"}}},
            "read": {"type": "test.add", "type_version": 1, "after": ["first"],
                     "inputs": {"a": {"variable": "total"}, "b": {"const": 0}}},
            "second": {"set": "total", "after": second_after,
                       "inputs": {"value": {"expression": "total + 10"}}},
            "last": {"type": "test.add", "type_version": 1, "after": last_after,
                     "inputs": {"a": {"expression": "total * 2"}, "b": {"const": 0}}}
        }
    }))
}

#[test]
fn state_is_read_and_written_in_the_order_the_graph_fixes() {
    let wf = sequence(&["read"], &["second"]);
    let registry = registry();
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("first")];
    assert_eq!(definition.id.as_str(), "core.set");
    assert_eq!(definition.inputs[0].ty.to_string(), "core.int");
    assert_eq!(definition.outputs[0].id.as_str(), "value");

    let mut executor = executor(&wf, &registry);
    for _ in 0..2 {
        // The second run starts from the initial value again.
        let report = executor.run(&inputs(&[]), &RunOptions::default());
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!(int(&report, "before"), 0, "the initial value");
        assert_eq!(int(&report, "middle"), 5);
        assert_eq!(int(&report, "written"), 15, "a node may read and write");
        assert_eq!(int(&report, "after"), 30);
    }
}

#[test]
fn an_access_that_is_not_ordered_against_a_write_is_rejected() {
    let registry = registry();
    // The second write is not ordered against the read in the middle.
    let result = compile(&sequence(&["first"], &["second"]), &registry);
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["ambiguous-state-access"]);
    let problem = &result.diagnostics[0];
    assert!(
        problem.message.contains("`read`") && problem.message.contains("`second`"),
        "{}",
        problem.message
    );
    assert!(problem.message.contains("`total`"));

    // The last read is ordered against the first write only.
    let result = compile(&sequence(&["read"], &["first"]), &registry);
    assert_eq!(codes(&result.diagnostics), ["ambiguous-state-access"]);
    let message = &result.diagnostics[0].message;
    assert!(
        message.contains("`last`") && message.contains("`second`"),
        "{message}"
    );

    // Two writes that nothing orders.
    let wf = workflow(json!({
        "variables": {"total": {"type": "core.int", "scope": "state", "value": 0}},
        "nodes": {
            "a": {"set": "total", "inputs": {"value": {"const": 1}}},
            "b": {"set": "total", "inputs": {"value": {"const": 2}}}
        }
    }));
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), ["ambiguous-state-access"]);

    // A data connection orders as well as `after` does; reads need no
    // order among themselves.
    let wf = workflow(json!({
        "variables": {"total": {"type": "core.int", "scope": "state", "value": 0}},
        "nodes": {
            "a": {"set": "total", "inputs": {"value": {"const": 1}}},
            "b": {"set": "total", "inputs": {"value": {"connection": {"node": "a", "port": "value"}}}},
            "r1": {"type": "test.add", "type_version": 1, "after": ["b"],
                   "inputs": {"a": {"variable": "total"}, "b": {"const": 0}}},
            "r2": {"type": "test.add", "type_version": 1, "after": ["b"],
                   "inputs": {"a": {"variable": "total"}, "b": {"const": 0}}}
        }
    }));
    assert_eq!(
        codes(&compile(&wf, &registry).diagnostics),
        Vec::<&str>::new()
    );
}

#[test]
fn a_state_without_an_initial_value_must_be_written_before_it_is_read() {
    let registry = registry();
    let wf = |reader_after: &[&str]| {
        workflow(json!({
            "variables": {"seen": {"type": "core.int", "scope": "state"}},
            "outputs": {"n": {"type": "core.int", "source": {"node": "reader", "port": "sum"}}},
            "nodes": {
                "reader": {"type": "test.add", "type_version": 1, "after": reader_after,
                           "inputs": {"a": {"variable": "seen"}, "b": {"const": 0}}},
                "writer": {"set": "seen", "inputs": {"value": {"const": 7}}}
            }
        }))
    };
    // Unordered: both problems are reported.
    let result = compile(&wf(&[]), &registry);
    let found = codes_at(&result.diagnostics, "writer");
    assert_eq!(found, ["ambiguous-state-access"]);
    assert_eq!(
        codes_at(&result.diagnostics, "reader"),
        ["state-read-before-write"]
    );
    assert!(result.plan.is_none());

    let ordered = wf(&["writer"]);
    assert_eq!(
        codes(&compile(&ordered, &registry).diagnostics),
        Vec::<&str>::new()
    );
    assert_eq!(int(&run(&ordered, &[]), "n"), 7);

    // Reader first, explicitly: ordered, but there is nothing to read.
    let backwards = workflow(json!({
        "variables": {"seen": {"type": "core.int", "scope": "state"}},
        "nodes": {
            "reader": {"type": "test.add", "type_version": 1,
                       "inputs": {"a": {"variable": "seen"}, "b": {"const": 0}}},
            "writer": {"set": "seen", "after": ["reader"], "inputs": {"value": {"const": 7}}}
        }
    }));
    assert_eq!(
        codes(&compile(&backwards, &registry).diagnostics),
        ["state-read-before-write"]
    );
}

#[test]
fn state_belongs_to_one_execution_of_its_graph() {
    // The workflow and the subgraph both have a state `n`. The subgraph
    // adds its input to its own, which starts at 0 in every iteration.
    let wf = workflow(json!({
        "inputs": {"values": {"type": list_of_int()}},
        "variables": {"n": {"type": "core.int", "scope": "state", "value": 100}},
        "outputs": {
            "each": {"type": list_of_int(), "source": {"node": "loop", "port": "n"}},
            "outer": {"type": "core.int", "source": {"node": "read", "port": "sum"}}
        },
        "subgraphs": {"count_up": {
            "inputs": {"x": {"type": "core.int"}},
            "variables": {"n": {"type": "core.int", "scope": "state", "value": 0}},
            "outputs": {"n": {"type": "core.int", "source": {"node": "read", "port": "sum"}}},
            "nodes": {
                "add": {"set": "n", "inputs": {"value": {"expression": "n + @x"}}},
                "again": {"set": "n", "after": ["add"], "inputs": {"value": {"expression": "n + @x"}}},
                "read": {"type": "test.add", "type_version": 1, "after": ["again"],
                         "inputs": {"a": {"variable": "n"}, "b": {"const": 0}}}
            }
        }},
        "nodes": {
            "loop": {"for_each": {"body": "count_up", "item": "x", "max_iterations": 10},
                     "inputs": {"items": {"input": "values"}}},
            "read": {"type": "test.add", "type_version": 1, "after": ["loop"],
                     "inputs": {"a": {"variable": "n"}, "b": {"const": 0}}}
        }
    }));
    let registry = registry();
    assert_eq!(
        codes(&compile(&wf, &registry).diagnostics),
        Vec::<&str>::new()
    );
    let mut executor = executor(&wf, &registry);
    for _ in 0..2 {
        let report = executor.run(
            &inputs(&[("values", ints(&[1, 2, 3]))]),
            &RunOptions::default(),
        );
        assert_eq!(report.status, RunStatus::Completed);
        // Not 2, 6, 12: nothing is carried from one iteration to the next.
        assert_eq!(int_list(&report, "each"), [2, 4, 6]);
        // The subgraph cannot reach the variable of the workflow.
        assert_eq!(int(&report, "outer"), 100);
    }
}

#[test]
fn a_failed_write_leaves_the_variable_and_fails_its_readers() {
    let wf = workflow(json!({
        "inputs": {"x": {"type": "core.int", "default": -1}},
        "variables": {"last_good": {"type": "core.int", "scope": "state", "value": 1}},
        "outputs": {"n": {"type": "core.int", "source": {"node": "read", "port": "sum"}}},
        "nodes": {
            "check": {"type": "test.positive", "type_version": 1, "inputs": {"x": {"input": "x"}}},
            "keep": {"set": "last_good",
                     "inputs": {"value": {"connection": {"node": "check", "port": "x"}}}},
            "read": {"type": "test.add", "type_version": 1, "after": ["keep"],
                     "inputs": {"a": {"variable": "last_good"}, "b": {"const": 0}}}
        }
    }));
    let report = run(&wf, &[]);
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(
        node_report(&report, "check").error.as_ref().unwrap().kind,
        NodeErrorKind::Processing
    );
    // The write did not happen and what is ordered after it did not run.
    assert_eq!(
        node_report(&report, "keep").status,
        ov_engine::NodeStatus::Skipped
    );
    assert_eq!(
        node_report(&report, "read").status,
        ov_engine::NodeStatus::Skipped
    );
    assert_eq!(int(&run(&wf, &[("x", Value::Int(4))]), "n"), 4);
}

#[test]
fn state_declarations_and_writes_are_validated() {
    let registry = registry();
    let wf = workflow(json!({
        "variables": {
            "fixed": {"type": "core.int", "scope": "constant", "value": 1},
            "sourced": {"type": "core.int", "scope": "state", "source": {"const": 1}},
            "wrong": {"type": "core.int", "scope": "state", "value": "text"},
            "total": {"type": "core.int", "scope": "state", "value": 0},
            "frozen": {"type": "core.int", "scope": "execution",
                       "source": {"expression": "total + 1"}}
        },
        "nodes": {
            "a": {"set": "fixed", "inputs": {"value": {"const": 2}}},
            "b": {"set": "nowhere", "inputs": {"value": {"const": 2}}},
            "c": {"set": "total", "inputs": {"value": {"const": "text"}}},
            "d": {"set": "total", "after": ["c"]}
        }
    }));
    let result = compile(&wf, &registry);
    assert!(result.plan.is_none());
    assert_eq!(codes_at(&result.diagnostics, "a"), ["not-writable"]);
    assert_eq!(codes_at(&result.diagnostics, "b"), ["unknown-variable"]);
    assert_eq!(codes_at(&result.diagnostics, "c"), ["type-mismatch"]);
    assert_eq!(codes_at(&result.diagnostics, "d"), ["missing-input"]);
    let at_variable = |id: &str| {
        result
            .diagnostics
            .iter()
            .filter(|d| d.location.variable == Some(VariableId::new(id).unwrap()))
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };
    assert_eq!(at_variable("sourced"), ["invalid-variable"]);
    assert_eq!(at_variable("wrong"), ["type-mismatch"]);
    // Computed once per run: what it saw would depend on who asks first.
    assert_eq!(at_variable("frozen"), ["invalid-variable"]);

    // A state variable is not a parameter of a run.
    let wf = sequence(&["read"], &["second"]);
    let mut options = RunOptions::default();
    options
        .variables
        .insert(VariableId::from_static("total"), Value::Int(3));
    let report = executor(&wf, &registry).run(&inputs(&[]), &options);
    assert_eq!(report.status, RunStatus::Failed);
}

#[test]
fn state_round_trips_through_the_file_format() {
    let wf = sequence(&["read"], &["second"]);
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert!(text.contains("\"scope\": \"state\"") && text.contains("\"set\": \"total\""));
    assert_eq!(
        wf.variables[&VariableId::from_static("total")].scope,
        VariableScope::State
    );
    let first = &wf.nodes[&NodeId::from_static("first")];
    assert!(matches!(&first.kind, NodeKind::Set { variable } if variable.as_str() == "total"));
    assert_eq!(first.kind.name(), "set");
    assert!(first.kind.bodies().is_empty());
}

// ----------------------------------------------------- effects and order

#[test]
fn effects_without_a_stated_order_are_reported_and_run_in_a_fixed_order() {
    let probes = |b_after: &[&str], c_after: &[&str]| {
        workflow(json!({
            "nodes": {
                "c": {"type": "test.probe", "type_version": 1, "after": c_after,
                      "inputs": {"tag": {"const": "c"}}},
                "a": {"type": "test.probe", "type_version": 1, "inputs": {"tag": {"const": "a"}}},
                "pure": {"type": "test.add", "type_version": 1,
                         "inputs": {"a": {"const": 1}, "b": {"const": 2}}},
                "b": {"type": "test.probe", "type_version": 1, "after": b_after,
                      "inputs": {"tag": {"const": "b"}}}
            }
        }))
    };
    let (registry, log) = registry_with_log();

    // Nothing is said: a warning at every node that follows another.
    let wf = probes(&[], &[]);
    let result = compile(&wf, &registry);
    assert_eq!(
        codes(&result.diagnostics),
        ["unordered-effects", "unordered-effects"]
    );
    assert!(result.diagnostics.iter().all(|d| !d.is_error()));
    assert_eq!(codes_at(&result.diagnostics, "a"), Vec::<&str>::new());
    assert_eq!(codes_at(&result.diagnostics, "pure"), Vec::<&str>::new());
    let c = result
        .diagnostics
        .iter()
        .find(|d| d.location.node == Some(NodeId::from_static("c")))
        .unwrap();
    assert!(
        c.message.contains("`a`") && c.message.contains("`b`"),
        "{}",
        c.message
    );
    // It still runs, and always in the same order.
    for _ in 0..3 {
        log.lock().unwrap().clear();
        let report = executor(&wf, &registry).run(&inputs(&[]), &RunOptions::default());
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!(*log.lock().unwrap(), ["a", "b", "c"]);
    }

    // The order is stated: no warning, and it is the stated one.
    let wf = probes(&["c"], &["a"]);
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    log.lock().unwrap().clear();
    executor(&wf, &registry).run(&inputs(&[]), &RunOptions::default());
    assert_eq!(*log.lock().unwrap(), ["a", "c", "b"]);

    // A node that runs a subgraph with effects has effects.
    let wf = workflow(json!({
        "subgraphs": {"noisy": {"nodes": {
            "p": {"type": "test.probe", "type_version": 1, "inputs": {"tag": {"const": "p"}}}}}},
        "nodes": {
            "one": {"call": "noisy"},
            "two": {"call": "noisy"}
        }
    }));
    let result = compile(&wf, &registry);
    assert_eq!(codes_at(&result.diagnostics, "two"), ["unordered-effects"]);
}
