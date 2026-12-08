//! `if` and `match`: exactly one subgraph runs, the others are not touched.
//! Verified through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use ov_core::{Literal, NodeErrorKind, NodeId, Value, core_types};
use ov_engine::{NodeKind, NodeStatus, RunOptions, RunStatus, Workflow, compile};
use serde_json::json;
use structured::*;

/// `probe(tag)(x: int) -> (x: int)`: records that it ran and adds `plus`.
fn probing(tag: &str, plus: i64) -> serde_json::Value {
    json!({
        "inputs": {"x": {"type": "core.int"}},
        "outputs": {"x": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}},
        "nodes": {
            "seen": {"type": "test.probe", "type_version": 1,
                     "inputs": {"tag": {"const": tag}, "x": {"input": "x"}}},
            "sum": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"connection": {"node": "seen", "port": "x"}},
                               "b": {"const": plus}}}
        }
    })
}

fn choose() -> Workflow {
    workflow(json!({
        "inputs": {"flag": {"type": "core.bool"}, "x": {"type": "core.int", "default": 10}},
        "outputs": {"x": {"type": "core.int", "source": {"node": "choose", "port": "x"}}},
        "subgraphs": {"up": probing("up", 1), "down": probing("down", -1)},
        "nodes": {
            "choose": {"if": {"then": "up", "else": "down"},
                       "inputs": {"condition": {"input": "flag"}, "x": {"input": "x"}}}
        }
    }))
}

// ------------------------------------------------------------------- if

#[test]
fn only_the_chosen_branch_runs() {
    let (registry, log) = registry_with_log();
    let wf = choose();
    let mut executor = executor(&wf, &registry);

    let report = executor.run(
        &inputs(&[("flag", Value::Bool(true))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "x"), 11);
    assert_eq!(*log.lock().unwrap(), ["up"]);
    let nested = &node_report(&report, "choose").nested;
    assert_eq!(nested.len(), 1, "one branch is reported: the one that ran");
    assert_eq!(nested[0].subgraph.as_str(), "up");
    assert_eq!(nested[0].label.as_deref(), Some("then"));
    assert_eq!(nested[0].nodes.len(), 2);

    let report = executor.run(
        &inputs(&[("flag", Value::Bool(false))]),
        &RunOptions::default(),
    );
    assert_eq!(int(&report, "x"), 9);
    assert_eq!(*log.lock().unwrap(), ["up", "down"]);
    assert_eq!(
        node_report(&report, "choose").nested[0].label.as_deref(),
        Some("else")
    );
}

#[test]
fn the_branch_that_is_not_chosen_can_neither_fail_nor_count() {
    // `risky` panics and `counted` keeps state: neither may be touched
    // while the condition is false.
    let wf = workflow(json!({
        "inputs": {"flag": {"type": "core.bool"}},
        "outputs": {"n": {"type": "core.int", "source": {"node": "choose", "port": "n"}}},
        "subgraphs": {
            "risky": {
                "outputs": {"n": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}},
                "nodes": {
                    "boom": {"type": "test.panic", "type_version": 1},
                    "count": {"type": "test.counter", "type_version": 1},
                    "sum": {"type": "test.add", "type_version": 1, "inputs": {
                        "a": {"connection": {"node": "boom", "port": "out"}},
                        "b": {"connection": {"node": "count", "port": "count"}}}}
                }
            },
            "safe": {
                "outputs": {"n": {"type": "core.int", "source": {"node": "count", "port": "count"}}},
                "nodes": {"count": {"type": "test.counter", "type_version": 1}}
            }
        },
        "nodes": {"choose": {"if": {"then": "risky", "else": "safe"},
                             "inputs": {"condition": {"input": "flag"}}}}
    }));
    let mut executor = executor(&wf, &registry());
    for expected in 1..=3 {
        let report = executor.run(
            &inputs(&[("flag", Value::Bool(false))]),
            &RunOptions::default(),
        );
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!(int(&report, "n"), expected);
    }
    // Chosen, it fails the node, with the place of the failure.
    let report = executor.run(
        &inputs(&[("flag", Value::Bool(true))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "choose").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Internal);
    assert_eq!(error.path_text(), "risky/boom");
    // The state of the other branch is untouched by that.
    let report = executor.run(
        &inputs(&[("flag", Value::Bool(false))]),
        &RunOptions::default(),
    );
    assert_eq!(int(&report, "n"), 4);
}

#[test]
fn the_ports_of_an_if_are_the_condition_and_what_the_branches_declare() {
    let wf = workflow(json!({
        "subgraphs": {
            "a": {"inputs": {"x": {"type": "core.int", "default": 1},
                             "only_a": {"type": "core.float", "default": 0.5},
                             "shared": {"type": "core.int", "default": 3}},
                  "outputs": {"y": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                  "nodes": {"n": {"type": "test.add", "type_version": 1,
                                  "inputs": {"a": {"input": "x"}}}}},
            "b": {"inputs": {"x": {"type": "core.int", "default": 2},
                             "condition": {"type": "core.bool"},
                             "shared": {"type": "core.int", "default": 3}},
                  "outputs": {"y": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                  "nodes": {"n": {"type": "test.add", "type_version": 1,
                                  "inputs": {"a": {"input": "x"}}}}}
        },
        "nodes": {"choose": {"if": {"then": "a", "else": "b"},
                             "inputs": {"condition": {"const": true}}}}
    }));
    let result = compile(&wf, &registry());
    let definition = &result.definitions[&NodeId::from_static("choose")];
    assert_eq!(definition.id.as_str(), "core.if");
    let ports: Vec<_> = definition
        .inputs
        .iter()
        .map(|input| {
            (
                input.id.as_str(),
                input.ty.to_string(),
                input.default.clone(),
            )
        })
        .collect();
    assert_eq!(
        ports,
        [
            ("condition", "core.bool".to_owned(), None),
            ("only_a", "core.float".to_owned(), Some(Literal::Float(0.5))),
            // The same default in both branches is the default of the port.
            ("shared", "core.int".to_owned(), Some(Literal::Int(3))),
            // Different defaults: the caller has to say which value is meant.
            ("x", "core.int".to_owned(), None),
        ]
    );
    assert_eq!(definition.outputs.len(), 1);
    assert_eq!(codes(&result.diagnostics), ["missing-input"]);
    assert!(!definition.capabilities.side_effects);
}

#[test]
fn a_branch_may_read_the_condition_and_capabilities_are_those_of_all_branches() {
    let wf = workflow(json!({
        "inputs": {"flag": {"type": "core.bool"}},
        "outputs": {"same": {"type": "core.bool", "source": {"node": "choose", "port": "flag"}}},
        "subgraphs": {
            "echo": {"inputs": {"condition": {"type": "core.bool"}},
                     "outputs": {"flag": {"type": "core.bool", "source": {"node": "n", "port": "x"}}},
                     "variables": {"seen": {"type": "core.bool", "scope": "execution",
                                            "source": {"input": "condition"}}},
                     "nodes": {"n": {"type": "test.probe", "type_version": 1,
                                     "inputs": {"tag": {"const": "echo"}}},
                               "pass": {"type": "test.probe", "type_version": 1,
                                        "inputs": {"tag": {"const": "pass"}}}}}
        },
        "nodes": {"choose": {"if": {"then": "echo", "else": "echo"},
                             "inputs": {"condition": {"input": "flag"}}}}
    }));
    let result = compile(&wf, &registry());
    // `n.x` is an integer but the output says boolean: reported inside.
    assert_eq!(codes(&result.diagnostics), ["type-mismatch"]);
    let definition = &result.definitions[&NodeId::from_static("choose")];
    assert!(definition.capabilities.side_effects, "a probe has effects");
    assert_eq!(
        definition.inputs.len(),
        1,
        "the condition is not listed twice"
    );
}

#[test]
fn branches_must_agree_on_inputs_and_outputs() {
    let wf = workflow(json!({
        "subgraphs": {
            "a": {"inputs": {"x": {"type": "core.int"}},
                  "outputs": {"y": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                  "nodes": {"n": {"type": "test.add", "type_version": 1,
                                  "inputs": {"a": {"input": "x"}}}}},
            "b": {"inputs": {"x": {"type": "core.float"}},
                  "outputs": {"y": {"type": "core.float", "source": {"node": "n", "port": "y"}}},
                  "nodes": {"n": {"type": "test.half", "type_version": 1,
                                  "inputs": {"x": {"input": "x"}}}}},
            "c": {"inputs": {"condition": {"type": "core.int"}}},
            "nothing": {}
        },
        "nodes": {
            "types": {"if": {"then": "a", "else": "b"}, "inputs": {
                "condition": {"const": true}, "x": {"const": 1}}},
            "missing": {"if": {"then": "a", "else": "nothing"}, "inputs": {
                "condition": {"const": true}, "x": {"const": 1}}},
            "no_else": {"if": {"then": "a"}, "inputs": {
                "condition": {"const": true}, "x": {"const": 1}}},
            "selector": {"if": {"then": "c", "else": "nothing"},
                         "inputs": {"condition": {"const": true}}},
            "fine": {"if": {"then": "nothing"}, "inputs": {"condition": {"const": false}}},
            "unknown": {"if": {"then": "nope", "else": "neither"},
                        "inputs": {"condition": {"const": true}}}
        }
    }));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    let d = &result.diagnostics;
    assert_eq!(
        codes_at(d, "types"),
        ["branch-input-mismatch", "branch-output-mismatch"]
    );
    assert_eq!(codes_at(d, "missing"), ["branch-output-mismatch"]);
    assert_eq!(codes_at(d, "no_else"), ["branch-output-mismatch"]);
    assert_eq!(codes_at(d, "selector"), ["branch-input-mismatch"]);
    assert_eq!(codes_at(d, "fine"), Vec::<&str>::new());
    assert_eq!(
        codes_at(d, "unknown"),
        ["unknown-subgraph", "unknown-subgraph"]
    );
    let message = &d
        .iter()
        .find(|d| d.code == "branch-output-mismatch")
        .unwrap()
        .message;
    assert!(
        message.contains("`y`: `core.int`") && message.contains("nothing"),
        "{message}"
    );
}

#[test]
fn an_if_without_else_runs_nothing_when_the_condition_is_false() {
    let (registry, log) = registry_with_log();
    let wf = workflow(json!({
        "inputs": {"flag": {"type": "core.bool"}},
        "subgraphs": {"note": {"nodes": {"seen": {"type": "test.probe", "type_version": 1,
                                                   "inputs": {"tag": {"const": "noted"}}}}}},
        "nodes": {
            "maybe": {"if": {"then": "note"}, "inputs": {"condition": {"input": "flag"}}},
            "later": {"type": "test.probe", "type_version": 1, "after": ["maybe"],
                      "inputs": {"tag": {"const": "later"}}}
        }
    }));
    let mut executor = executor(&wf, &registry);
    let report = executor.run(
        &inputs(&[("flag", Value::Bool(false))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(node_report(&report, "maybe").status, NodeStatus::Ok);
    assert!(node_report(&report, "maybe").nested.is_empty());
    let report = executor.run(
        &inputs(&[("flag", Value::Bool(true))]),
        &RunOptions::default(),
    );
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(*log.lock().unwrap(), ["later", "noted", "later"]);
}

#[test]
fn branches_nest_and_cancellation_and_budgets_reach_into_them() {
    let wf = workflow(json!({
        "inputs": {"outer": {"type": "core.bool"}, "inner": {"type": "core.bool"}},
        "outputs": {"x": {"type": "core.int", "source": {"node": "choose", "port": "x"}}},
        "subgraphs": {
            "up": probing("up", 1),
            "down": probing("down", -1),
            "stop": {
                "inputs": {"x": {"type": "core.int"}},
                "outputs": {"x": {"type": "core.int", "source": {"node": "c", "port": "out"}}},
                "nodes": {"c": {"type": "test.cancel", "type_version": 1},
                          "never": {"type": "test.probe", "type_version": 1, "after": ["c"],
                                    "inputs": {"tag": {"const": "never"}}}}
            },
            "again": {
                "inputs": {"x": {"type": "core.int"}, "inner": {"type": "core.bool"}},
                "outputs": {"x": {"type": "core.int", "source": {"node": "choose", "port": "x"}}},
                "nodes": {"choose": {"if": {"then": "up", "else": "stop"}, "inputs": {
                    "condition": {"input": "inner"}, "x": {"input": "x"}}}}
            }
        },
        "nodes": {"choose": {"if": {"then": "again", "else": "down"}, "inputs": {
            "condition": {"input": "outer"}, "x": {"const": 5}, "inner": {"input": "inner"}}}}
    }));
    let registry = registry();
    let both =
        |outer, inner| inputs(&[("outer", Value::Bool(outer)), ("inner", Value::Bool(inner))]);
    let mut executor = executor(&wf, &registry);

    let report = executor.run(&both(true, true), &RunOptions::default());
    assert_eq!(int(&report, "x"), 6);
    let outer = &node_report(&report, "choose").nested[0];
    assert_eq!(outer.subgraph.as_str(), "again");
    assert_eq!(outer.nodes[0].nested[0].subgraph.as_str(), "up");

    let report = executor.run(&both(true, false), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Cancelled);
    let error = node_report(&report, "choose").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Cancelled);

    // choose, again.choose, up.seen: the fourth node is over the limit.
    let mut options = RunOptions::default();
    options.budget.max_operations = Some(3);
    let report = executor.run(&both(true, true), &options);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "choose").error.clone().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert_eq!(error.path_text(), "again/choose/up/sum");
}

// ---------------------------------------------------------------- match

fn sized(default: Option<&str>, cases: serde_json::Value) -> Workflow {
    let mut operation = json!({"type": "test.size", "cases": cases});
    if let Some(default) = default {
        operation["default"] = json!(default);
    }
    workflow(json!({
        "inputs": {"size": {"type": "test.size"}, "x": {"type": "core.int", "default": 100}},
        "outputs": {"x": {"type": "core.int", "source": {"node": "route", "port": "x"}}},
        "subgraphs": {
            "s": probing("small", 1), "m": probing("medium", 2),
            "l": probing("large", 3), "other": probing("other", 0)
        },
        "nodes": {"route": {"match": operation,
                            "inputs": {"value": {"input": "size"}, "x": {"input": "x"}}}}
    }))
}

fn size(variant: &str) -> Value {
    registry()
        .value_from_literal(
            &Literal::String(variant.into()),
            &ov_core::Type::from(ov_core::TypeId::from_static("test.size")),
        )
        .unwrap()
}

#[test]
fn a_match_on_an_enum_runs_the_case_of_the_variant() {
    let (registry, log) = registry_with_log();
    let wf = sized(
        None,
        json!([{"when": "small", "run": "s"}, {"when": "medium", "run": "m"},
               {"when": "large", "run": "l"}]),
    );
    let result = compile(&wf, &registry);
    assert_eq!(codes(&result.diagnostics), Vec::<&str>::new());
    let definition = &result.definitions[&NodeId::from_static("route")];
    assert_eq!(definition.id.as_str(), "core.match");
    assert_eq!(definition.inputs[0].id.as_str(), "value");
    assert_eq!(definition.inputs[0].ty.to_string(), "test.size");

    let mut executor = executor(&wf, &registry);
    for (variant, expected) in [("medium", 102), ("large", 103), ("small", 101)] {
        let report = executor.run(&inputs(&[("size", size(variant))]), &RunOptions::default());
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!(int(&report, "x"), expected);
        let nested = &node_report(&report, "route").nested;
        assert_eq!(nested.len(), 1);
        assert_eq!(
            nested[0].label.as_deref(),
            Some(format!("case {variant}").as_str())
        );
    }
    assert_eq!(*log.lock().unwrap(), ["medium", "large", "small"]);
}

#[test]
fn a_match_must_cover_its_type_or_have_a_default() {
    let registry = registry();
    let partial = json!([{"when": "small", "run": "s"}, {"when": "large", "run": "l"}]);
    let result = compile(&sized(None, partial.clone()), &registry);
    assert_eq!(codes(&result.diagnostics), ["match-not-exhaustive"]);
    assert!(result.diagnostics[0].message.contains("`medium`"));
    assert!(result.plan.is_none());

    let wf = sized(Some("other"), partial);
    assert_eq!(
        codes(&compile(&wf, &registry).diagnostics),
        Vec::<&str>::new()
    );
    let (registry, log) = registry_with_log();
    let report =
        executor(&wf, &registry).run(&inputs(&[("size", size("medium"))]), &RunOptions::default());
    assert_eq!(int(&report, "x"), 100);
    assert_eq!(*log.lock().unwrap(), ["other"]);
    assert_eq!(
        node_report(&report, "route").nested[0].label.as_deref(),
        Some("default")
    );
}

#[test]
fn cases_are_checked_against_the_matched_type() {
    let registry = registry();
    let check = |default, cases| codes(&compile(&sized(default, cases), &registry).diagnostics);
    assert_eq!(
        check(
            Some("other"),
            json!([{"when": "small", "run": "s"}, {"when": "small", "run": "m"}])
        ),
        ["duplicate-case"]
    );
    assert_eq!(
        check(
            Some("other"),
            json!([{"when": "tiny", "run": "s"}, {"when": 3, "run": "m"}])
        ),
        ["unknown-case", "unknown-case"]
    );
    assert_eq!(
        check(Some("nope"), json!([{"when": "small", "run": "gone"}])),
        ["unknown-subgraph", "unknown-subgraph"]
    );

    // Types whose values cannot be listed need a default; others cannot be
    // matched at all.
    let on = |ty: serde_json::Value, cases: serde_json::Value, default: Option<&str>| {
        let mut operation = json!({"type": ty, "cases": cases});
        if let Some(default) = default {
            operation["default"] = json!(default);
        }
        let wf = workflow(json!({
            "subgraphs": {"a": {}, "b": {}},
            "nodes": {"route": {"match": operation}}
        }));
        codes(&compile(&wf, &registry).diagnostics)
    };
    let unbound = "missing-input";
    assert_eq!(
        on(json!("core.int"), json!([{"when": 1, "run": "a"}]), None),
        ["match-not-exhaustive", unbound]
    );
    assert_eq!(
        on(
            json!("core.int"),
            json!([{"when": 1, "run": "a"}, {"when": 1, "run": "b"}]),
            Some("b")
        ),
        ["duplicate-case", unbound]
    );
    assert_eq!(
        on(
            json!("core.string"),
            json!([{"when": "x", "run": "a"}]),
            Some("b")
        ),
        [unbound]
    );
    assert_eq!(
        on(
            json!("core.bool"),
            json!([{"when": true, "run": "a"}]),
            None
        ),
        ["match-not-exhaustive", unbound]
    );
    assert_eq!(
        on(
            json!("core.bool"),
            json!([{"when": true, "run": "a"}, {"when": false, "run": "b"}]),
            None
        ),
        [unbound]
    );
    assert_eq!(
        on(
            json!("core.float"),
            json!([{"when": 1.0, "run": "a"}]),
            Some("b")
        ),
        ["type-mismatch", unbound]
    );
    assert_eq!(
        on(
            json!({"type": "core.list", "args": ["core.int"]}),
            json!([]),
            Some("b")
        ),
        ["type-mismatch", unbound]
    );
    assert_eq!(on(json!("no.such"), json!([]), Some("b")), ["unknown-type"]);
}

#[test]
fn integers_and_strings_are_matched_and_a_case_receives_the_value() {
    // `scaled` reads the matched value itself through its input `value`.
    let wf = workflow(json!({
        "inputs": {"n": {"type": "core.int"}, "word": {"type": "core.string"}},
        "outputs": {
            "n": {"type": "core.int", "source": {"node": "numbers", "port": "out"}},
            "w": {"type": "core.int", "source": {"node": "words", "port": "out"}}
        },
        "subgraphs": {
            "zero": {"outputs": {"out": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                     "nodes": {"n": {"type": "test.add", "type_version": 1,
                                     "inputs": {"a": {"const": 0}, "b": {"const": 0}}}}},
            "scaled": {"inputs": {"value": {"type": "core.int"}},
                       "outputs": {"out": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                       "nodes": {"n": {"type": "test.add", "type_version": 1,
                                       "inputs": {"a": {"input": "value"}, "b": {"input": "value"}}}}},
            "seven": {"outputs": {"out": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                      "nodes": {"n": {"type": "test.add", "type_version": 1,
                                      "inputs": {"a": {"const": 7}, "b": {"const": 0}}}}}
        },
        "nodes": {
            "numbers": {"match": {"type": "core.int",
                                  "cases": [{"when": 0, "run": "zero"}, {"when": -1, "run": "seven"}],
                                  "default": "scaled"},
                        "inputs": {"value": {"input": "n"}}},
            "words": {"match": {"type": "core.string",
                                "cases": [{"when": "seven", "run": "seven"}],
                                "default": "zero"},
                      "inputs": {"value": {"input": "word"}}}
        }
    }));
    for (n, word, expected) in [
        (0, "seven", (0, 7)),
        (-1, "Seven", (7, 0)),
        (21, "", (42, 0)),
    ] {
        let report = run(
            &wf,
            &[("n", Value::Int(n)), ("word", Value::String(word.into()))],
        );
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!((int(&report, "n"), int(&report, "w")), expected);
    }
}

#[test]
fn branches_round_trip_through_the_file_format() {
    let wf = sized(
        Some("other"),
        json!([{"when": "small", "run": "s"}, {"when": "large", "run": "l"}]),
    );
    let text = wf.to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), wf);
    assert!(text.contains("\"match\": {"));
    let NodeKind::Match(operation) = &wf.nodes[&NodeId::from_static("route")].kind else {
        panic!("not a match");
    };
    assert_eq!(
        operation.ty,
        ov_core::Type::from(ov_core::TypeId::from_static("test.size"))
    );
    assert_eq!(wf.nodes[&NodeId::from_static("route")].kind.name(), "match");
    let roles: Vec<String> = wf.nodes[&NodeId::from_static("route")]
        .kind
        .bodies()
        .into_iter()
        .map(|(role, subgraph)| format!("{role}={subgraph}"))
        .collect();
    assert_eq!(roles, ["case small=s", "case large=l", "default=other"]);

    let text = choose().to_json().unwrap();
    assert_eq!(Workflow::from_json(&text).unwrap(), choose());
    assert!(text.contains("\"if\": {") && text.contains("\"else\": \"down\""));

    // A node is one thing only.
    let both = text.replace("\"if\": {", "\"call\": \"up\",\n      \"if\": {");
    assert!(
        Workflow::from_json(&both)
            .unwrap_err()
            .to_string()
            .contains("exactly one operation")
    );
    let _ = core_types::BOOL;
}

#[test]
fn a_recursive_branch_is_rejected() {
    let wf = workflow(json!({
        "subgraphs": {
            "loop": {"inputs": {"go": {"type": "core.bool"}},
                     "nodes": {"again": {"if": {"then": "loop"},
                                         "inputs": {"condition": {"input": "go"}}}}}
        },
        "nodes": {"start": {"call": "loop", "inputs": {"go": {"const": true}}}}
    }));
    let result = compile(&wf, &registry());
    assert!(codes(&result.diagnostics).contains(&"recursive-subgraph"));
    assert!(result.plan.is_none());
}
