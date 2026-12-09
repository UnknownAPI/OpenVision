//! Subgraphs, calls, explicit ordering and run limits, verified through
//! public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::collections::BTreeMap;

use ov_core::{InterfaceId, Literal, NodeErrorKind, NodeId, SubgraphId, Value, core_types};
use ov_engine::{
    Budget, Migration, NodeInstance, NodeKind, NodeStatus, RunOptions, RunStatus, Validity,
    WORKFLOW_FORMAT_VERSION, Workflow, compile, operation_definition,
};
use serde_json::json;
use structured::*;

// ------------------------------------------------------------ subgraphs

#[test]
fn a_call_maps_typed_inputs_and_outputs_and_uses_interface_defaults() {
    let wf = workflow(json!({
        "inputs": {"start": {"type": "core.int"}},
        "outputs": {
            "plain": {"type": "core.int", "source": {"node": "first", "port": "total"}},
            "chained": {"type": "core.float", "source": {"node": "second", "port": "total"}}
        },
        "subgraphs": {"add_two": add_two()},
        "nodes": {
            "first": {"call": "add_two", "inputs": {"x": {"input": "start"}}},
            "second": {"call": "add_two", "inputs": {
                "x": {"connection": {"node": "first", "port": "total"}},
                "extra": {"expression": "$first.total * 10"}}}
        }
    }));
    let report = run(&wf, &[("start", Value::Int(5))]);
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "plain"), 7);
    // The published output converts int to float like any other output.
    assert!(matches!(output(&report, "chained"), Value::Float(v) if v == 77.0));
}

#[test]
fn the_ports_of_a_call_are_the_interface_of_its_subgraph() {
    let wf = workflow(json!({
        "subgraphs": {"add_two": add_two()},
        "nodes": {"call": {"call": "add_two", "inputs": {"x": {"const": 1}}}}
    }));
    let result = compile(&wf, &registry());
    let definition = &result.definitions[&NodeId::from_static("call")];
    assert_eq!(definition.display_name, "Add two");
    let ports: Vec<_> = definition.inputs.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ports, ["extra", "x"]);
    assert_eq!(
        definition.input("extra").unwrap().default,
        Some(Literal::Int(2))
    );
    assert_eq!(definition.outputs[0].id.as_str(), "total");
    assert_eq!(
        result.node_types[&NodeId::from_static("call")].outputs[&port("total")],
        ov_core::Type::from(core_types::INT)
    );
    // The same ports are available without compiling.
    let kind = NodeKind::Call {
        subgraph: SubgraphId::from_static("add_two"),
    };
    let derived = operation_definition(&wf.subgraphs, &wf.variables, &registry(), &kind).unwrap();
    assert_eq!(derived.inputs, definition.inputs);
    assert_eq!(derived.outputs, definition.outputs);
}

#[test]
fn arguments_are_checked_against_the_interface() {
    let wf = workflow(json!({
        "subgraphs": {"add_two": add_two()},
        "nodes": {
            "missing": {"call": "add_two"},
            "wrong": {"call": "add_two", "inputs": {"x": {"const": "text"}}},
            "extra_port": {"call": "add_two", "inputs": {"x": {"const": 1}, "y": {"const": 1}}},
            "reader": {"type": "test.add", "type_version": 1,
                "inputs": {"a": {"connection": {"node": "wrong", "port": "nothing"}}}}
        }
    }));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes_at(&result.diagnostics, "missing"), ["missing-input"]);
    assert_eq!(codes_at(&result.diagnostics, "wrong"), ["type-mismatch"]);
    assert_eq!(
        codes_at(&result.diagnostics, "extra_port"),
        ["unknown-input-port"]
    );
    assert_eq!(
        codes_at(&result.diagnostics, "reader"),
        ["unknown-output-port"]
    );
}

#[test]
fn subgraphs_nest_and_a_failure_names_the_path_to_its_origin() {
    let wf = workflow(json!({
        "inputs": {"value": {"type": "core.int"}},
        "outputs": {"result": {"type": "core.int", "source": {"node": "outer", "port": "out"}}},
        "subgraphs": {
            "check": {
                "inputs": {"x": {"type": "core.int"}},
                "outputs": {"x": {"type": "core.int", "source": {"node": "positive", "port": "x"}}},
                "nodes": {"positive": {"type": "test.positive", "type_version": 1,
                    "inputs": {"x": {"input": "x"}}}}
            },
            "wrap": {
                "inputs": {"v": {"type": "core.int"}},
                "outputs": {"out": {"type": "core.int", "source": {"node": "plus", "port": "sum"}}},
                "nodes": {
                    "inner": {"call": "check", "inputs": {"x": {"input": "v"}}},
                    "plus": {"type": "test.add", "type_version": 1,
                        "inputs": {"a": {"connection": {"node": "inner", "port": "x"}}}}
                }
            }
        },
        "nodes": {"outer": {"call": "wrap", "inputs": {"v": {"input": "value"}}}}
    }));
    let good = run(&wf, &[("value", Value::Int(4))]);
    assert_eq!(int(&good, "result"), 5);
    // The trace has one level per subgraph.
    let outer = node_report(&good, "outer");
    assert_eq!(outer.node_type.as_str(), "core.call");
    assert_eq!(outer.nested.len(), 1);
    assert_eq!(outer.nested[0].subgraph.as_str(), "wrap");
    let inner = &outer.nested[0].nodes[0];
    assert_eq!(inner.node.as_str(), "inner");
    assert_eq!(inner.nested[0].nodes[0].node.as_str(), "positive");

    let bad = run(&wf, &[("value", Value::Int(-4))]);
    assert_eq!(bad.status, RunStatus::Failed);
    let outer = node_report(&bad, "outer");
    assert_eq!(outer.status, NodeStatus::Failed);
    let error = outer.error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Processing);
    assert_eq!(error.message, "-4 is negative");
    assert_eq!(error.path_text(), "wrap/inner/check/positive");
    // Inside, the node behind the failure did not run.
    let wrap = &outer.nested[0];
    assert_eq!(wrap.status, RunStatus::Failed);
    assert_eq!(wrap.nodes[1].status, NodeStatus::Skipped);
    assert!(matches!(
        bad.outputs[&InterfaceId::from_static("result")].validity,
        Validity::Invalid { .. }
    ));
}

#[test]
fn every_place_a_subgraph_is_used_has_its_own_node_state() {
    let wf = workflow(json!({
        "outputs": {
            "a": {"type": "core.int", "source": {"node": "a", "port": "count"}},
            "b": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}
        },
        "subgraphs": {"tick": {
            "outputs": {"count": {"type": "core.int",
                "source": {"node": "counter", "port": "count"}}},
            "nodes": {"counter": {"type": "test.counter", "type_version": 1}}
        }},
        "nodes": {
            "a": {"call": "tick"},
            "b": {"call": "tick"},
            "sum": {"type": "test.add", "type_version": 1, "inputs": {
                "a": {"connection": {"node": "b", "port": "count"}}, "b": {"const": 100}}}
        }
    }));
    let registry = registry();
    // The call reports what the nodes inside it are.
    let compiled = compile(&wf, &registry);
    assert!(
        compiled.definitions[&NodeId::from_static("a")]
            .capabilities
            .stateful
    );
    let mut executor = executor(&wf, &registry);
    let options = RunOptions::default();
    let first = executor.run(&BTreeMap::new(), &options);
    assert_eq!((int(&first, "a"), int(&first, "b")), (1, 101));
    let second = executor.run(&BTreeMap::new(), &options);
    assert_eq!((int(&second, "a"), int(&second, "b")), (2, 102));
    executor.reset();
    let third = executor.run(&BTreeMap::new(), &options);
    assert_eq!((int(&third, "a"), int(&third, "b")), (1, 101));
}

#[test]
fn a_subgraph_sees_nothing_of_the_graph_that_runs_it() {
    let wf = workflow(json!({
        "inputs": {"outside": {"type": "core.int", "default": 1}},
        "variables": {"limit": {"type": "core.int", "scope": "constant", "value": 3}},
        "subgraphs": {"closed": {
            "inputs": {"x": {"type": "core.int"}},
            "outputs": {"y": {"type": "core.int", "source": {"node": "d", "port": "sum"}}},
            "nodes": {
                "a": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"input": "outside"}}},
                "b": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"variable": "limit"}}},
                "c": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"connection": {"node": "source", "port": "sum"}}}},
                "d": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"expression": "@outside + limit + $source.sum"}}}
            }
        }},
        "nodes": {
            "source": {"type": "test.add", "type_version": 1, "inputs": {"a": {"const": 1}}},
            "call": {"call": "closed", "inputs": {"x": {"const": 1}}}
        }
    }));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    let closed = SubgraphId::from_static("closed");
    let mut found: Vec<(&str, &str)> = result
        .diagnostics
        .iter()
        .map(|d| {
            assert_eq!(d.location.subgraph.as_ref(), Some(&closed), "{d}");
            (d.location.node.as_ref().unwrap().as_str(), d.code)
        })
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            ("a", "unknown-workflow-input"),
            ("b", "unknown-variable"),
            ("c", "unknown-source-node"),
            ("d", "unknown-source-node"),
            ("d", "unknown-variable"),
            ("d", "unknown-workflow-input"),
        ]
    );
    let first = result.diagnostics[0].to_string();
    assert!(
        first.starts_with("error[unknown-workflow-input] subgraph `closed` node `a`"),
        "{first}"
    );
}

#[test]
fn a_subgraph_has_constants_and_execution_variables_but_no_configuration() {
    let body = |scope: &str| {
        json!({
            "inputs": {"x": {"type": "core.int"}},
            "outputs": {"y": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}},
            "variables": {
                "offset": {"type": "core.int", "scope": scope, "value": 10},
                "doubled": {"type": "core.int", "scope": "execution",
                    "source": {"expression": "@x * 2"}}
            },
            "nodes": {"sum": {"type": "test.add", "type_version": 1,
                "inputs": {"a": {"variable": "doubled"}, "b": {"variable": "offset"}}}}
        })
    };
    let caller = |scope: &str| {
        workflow(json!({
            "outputs": {
                "one": {"type": "core.int", "source": {"node": "one", "port": "y"}},
                "two": {"type": "core.int", "source": {"node": "two", "port": "y"}}
            },
            "subgraphs": {"scaled": body(scope)},
            "nodes": {
                "one": {"call": "scaled", "inputs": {"x": {"const": 1}}},
                "two": {"call": "scaled", "inputs": {"x": {"const": 2}}}
            }
        }))
    };
    // An execution variable is computed anew for every run of the subgraph.
    let report = run(&caller("constant"), &[]);
    assert_eq!((int(&report, "one"), int(&report, "two")), (12, 14));

    let result = compile(&caller("configuration"), &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["invalid-variable"]);
    assert_eq!(
        result.diagnostics[0].location.subgraph,
        Some(SubgraphId::from_static("scaled"))
    );
}

#[test]
fn a_subgraph_with_an_invalid_output_is_reported_once_where_it_is() {
    let wf = workflow(json!({
        "subgraphs": {"broken": {
            "outputs": {"y": {"type": "core.int", "source": {"node": "nowhere", "port": "sum"}}}
        }},
        "nodes": {
            "one": {"call": "broken"},
            "two": {"call": "broken"}
        }
    }));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["unknown-source-node"]);
    let location = &result.diagnostics[0].location;
    assert_eq!(location.subgraph, Some(SubgraphId::from_static("broken")));
    assert_eq!(location.interface, Some(InterfaceId::from_static("y")));
    // The callers are still typed from the interface.
    assert!(result.node_types.contains_key(&NodeId::from_static("one")));
}

#[test]
fn recursion_is_rejected_whether_direct_or_indirect() {
    let calling = |target: &str| {
        json!({
            "outputs": {"y": {"type": "core.int", "source": {"node": "next", "port": "y"}}},
            "nodes": {"next": {"call": target}}
        })
    };
    let direct = workflow(json!({
        "subgraphs": {"me": calling("me")},
        "nodes": {"start": {"call": "me"}}
    }));
    let result = compile(&direct, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["recursive-subgraph"]);
    assert_eq!(
        result.diagnostics[0].location.subgraph,
        Some(SubgraphId::from_static("me"))
    );

    let indirect = workflow(json!({
        "subgraphs": {
            "a": calling("b"),
            "b": calling("c"),
            "c": calling("a"),
            "leaf": {
                "outputs": {"y": {"type": "core.int", "source": {"node": "n", "port": "sum"}}},
                "nodes": {"n": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": {"const": 1}}}}
            },
            "user": calling("a")
        },
        "nodes": {"start": {"call": "user"}, "fine": {"call": "leaf"}}
    }));
    let result = compile(&indirect, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["recursive-subgraph"; 3]);
    let named: Vec<_> = result
        .diagnostics
        .iter()
        .map(|d| d.location.subgraph.as_ref().unwrap().as_str())
        .collect();
    assert_eq!(named, ["a", "b", "c"]);
    assert!(result.diagnostics[0].message.contains("`a`, `b`, `c`"));
}

#[test]
fn a_call_of_a_subgraph_that_does_not_exist_is_an_error() {
    let wf = workflow(json!({"nodes": {"start": {"call": "nothing"}}}));
    let result = compile(&wf, &registry());
    assert!(result.plan.is_none());
    assert_eq!(codes(&result.diagnostics), ["unknown-subgraph"]);
    assert!(
        !result
            .definitions
            .contains_key(&NodeId::from_static("start"))
    );
}

#[test]
fn subgraphs_and_operations_round_trip_through_the_file_format() {
    let wf = workflow(json!({
        "subgraphs": {"add_two": add_two()},
        "nodes": {
            "a": {"call": "add_two", "inputs": {"x": {"const": 1}}},
            "b": {"type": "test.add", "type_version": 1, "after": ["a"],
                "inputs": {"a": {"const": 1}}}
        }
    }));
    let text = wf.to_json().unwrap();
    assert!(text.contains(r#""call": "add_two""#), "{text}");
    assert!(text.contains(r#""after": ["#), "{text}");
    let again = Workflow::from_json(&text).unwrap();
    assert_eq!(again, wf);
    assert_eq!(again.to_json().unwrap(), text);
    assert!(matches!(
        &again.nodes[&NodeId::from_static("a")].kind,
        NodeKind::Call { subgraph } if subgraph.as_str() == "add_two"
    ));

    // A node is one thing only.
    let node = |body: serde_json::Value| serde_json::from_value::<NodeInstance>(body);
    let both = node(json!({"type": "test.add", "type_version": 1, "call": "add_two"}));
    assert!(both.unwrap_err().to_string().contains("either"));
    assert!(node(json!({"inputs": {}})).is_err());
    let unversioned = node(json!({"type": "test.add"}));
    assert!(
        unversioned
            .unwrap_err()
            .to_string()
            .contains("type_version")
    );
    assert!(node(json!({"call": "add_two", "type_version": 1})).is_err());
    assert!(node(json!({"call": "add_two", "bogus": 1})).is_err());
}

#[test]
fn files_of_every_earlier_format_version_are_migrated() {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    let read = |folder: &str, file: &str| {
        let text = std::fs::read_to_string(data.join(folder).join(file)).unwrap();
        Workflow::from_json_migrating(&text).unwrap()
    };
    for (folder, file, from) in [
        ("milestone-1", "foreground_ratio.ovflow.json", 1),
        ("milestone-2", "foreground_ratio.ovflow.json", 2),
        ("milestone-2", "dimensional_inspection.ovflow.json", 2),
        ("milestone-3", "foreground_ratio.ovflow.json", 3),
    ] {
        let (migrated, migration) = read(folder, file);
        assert_eq!(
            migration,
            Some(Migration {
                from,
                to: WORKFLOW_FORMAT_VERSION
            }),
            "{folder}/{file}"
        );
        assert_eq!(migrated.format_version, WORKFLOW_FORMAT_VERSION);
        assert!(migrated.subgraphs.is_empty());
        assert!(!migrated.nodes.is_empty());
        assert!(migrated.nodes.values().all(|node| node.after.is_empty()));
        // What is written is the current version and reads back unchanged.
        let (again, migration) =
            Workflow::from_json_migrating(&migrated.to_json().unwrap()).unwrap();
        assert_eq!(migration, None);
        assert_eq!(again, migrated);
    }
    // Every version of the same workflow migrates to the same nodes.
    assert_eq!(
        read("milestone-1", "foreground_ratio.ovflow.json").0.nodes,
        read("milestone-2", "foreground_ratio.ovflow.json").0.nodes
    );
    assert_eq!(
        read("milestone-2", "foreground_ratio.ovflow.json").0.nodes,
        read("milestone-3", "foreground_ratio.ovflow.json").0.nodes
    );
    // A version-3 file with subgraphs: only the version changes (3 -> 4
    // adds the optional ).
    let text = std::fs::read_to_string(
        data.join("milestone-3")
            .join("component_inspection.ovflow.json"),
    )
    .unwrap();
    let (migrated, migration) = Workflow::from_json_migrating(&text).unwrap();
    assert_eq!(migration.map(|m| m.from), Some(3));
    assert!(!migrated.subgraphs.is_empty());
    assert!(migrated.subgraphs.values().all(|s| s.category.is_empty()));
    let restamped =
        Workflow::from_json(&text.replacen("\"format_version\": 3", "\"format_version\": 4", 1))
            .unwrap();
    assert_eq!(
        migrated, restamped,
        "the migration only restamps the version"
    );
}

#[test]
fn a_subgraph_runs_on_its_own_as_a_workflow() {
    let wf = workflow(json!({
        "subgraphs": {
            "add_two": add_two(),
            "twice": {
                "inputs": {"x": {"type": "core.int"}},
                "outputs": {"y": {"type": "core.int", "source": {"node": "b", "port": "total"}}},
                "nodes": {
                    "a": {"call": "add_two", "inputs": {"x": {"input": "x"}}},
                    "b": {"call": "add_two",
                        "inputs": {"x": {"connection": {"node": "a", "port": "total"}}}}
                }
            },
            "unrelated": {}
        },
        "nodes": {"broken": {"type": "not.registered", "type_version": 1}}
    }));
    assert!(compile(&wf, &registry()).plan.is_none());
    let alone = wf.standalone(&SubgraphId::from_static("twice")).unwrap();
    assert_eq!(alone.name, "twice");
    let kept: Vec<_> = alone.subgraphs.keys().map(SubgraphId::as_str).collect();
    assert_eq!(kept, ["add_two"]);
    let report = run(&alone, &[("x", Value::Int(1))]);
    assert_eq!(int(&report, "y"), 5);
    assert!(wf.standalone(&SubgraphId::from_static("nothing")).is_none());
}

// ---------------------------------------------------------------- order

#[test]
fn after_orders_nodes_that_exchange_no_data() {
    let (registry, log) = registry_with_log();
    let probe = |tag: &str, after: &[&str]| {
        json!({"type": "test.probe", "type_version": 1, "after": after,
            "inputs": {"tag": {"const": tag}}})
    };
    // Identifier order would be a, b, c.
    let wf = workflow(json!({"nodes": {
        "a": probe("a", &["c"]),
        "b": probe("b", &["a"]),
        "c": probe("c", &[])
    }}));
    let mut executor = executor(&wf, &registry);
    let report = executor.run(&BTreeMap::new(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(*log.lock().unwrap(), ["c", "a", "b"]);
    let order: Vec<_> = executor.plan().order().map(NodeId::as_str).collect();
    assert_eq!(order, ["c", "a", "b"]);
}

#[test]
fn a_node_does_not_run_after_a_node_that_failed() {
    let (registry, log) = registry_with_log();
    let wf = workflow(json!({"nodes": {
        "check": {"type": "test.positive", "type_version": 1, "inputs": {"x": {"const": -1}}},
        "effect": {"type": "test.probe", "type_version": 1, "after": ["check"],
            "inputs": {"tag": {"const": "effect"}}}
    }}));
    let report = executor(&wf, &registry).run(&BTreeMap::new(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(node_report(&report, "effect").status, NodeStatus::Skipped);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn ordering_is_validated_like_a_connection() {
    let probe = |after: &[&str]| {
        json!({"type": "test.probe", "type_version": 1, "after": after,
            "inputs": {"tag": {"const": "x"}}})
    };
    let unknown = workflow(json!({"nodes": {"a": probe(&["ghost"])}}));
    assert_eq!(
        codes(&compile(&unknown, &registry()).diagnostics),
        ["unknown-predecessor"]
    );
    let circular = workflow(json!({"nodes": {
        "a": probe(&["b"]),
        "b": {"type": "test.probe", "type_version": 1,
            "inputs": {"tag": {"const": "x"}, "x": {"connection": {"node": "a", "port": "x"}}}}
    }}));
    assert_eq!(
        codes(&compile(&circular, &registry()).diagnostics),
        ["cycle"]
    );
}

// ----------------------------------------------------- limits and stops

fn nested_twice() -> Workflow {
    workflow(json!({
        "outputs": {"y": {"type": "core.int", "source": {"node": "outer", "port": "y"}}},
        "subgraphs": {
            "leaf": {
                "outputs": {"y": {"type": "core.int", "source": {"node": "b", "port": "sum"}}},
                "nodes": {
                    "a": {"type": "test.add", "type_version": 1, "inputs": {"a": {"const": 1}}},
                    "b": {"type": "test.add", "type_version": 1,
                        "inputs": {"a": {"connection": {"node": "a", "port": "sum"}}}}
                }
            },
            "middle": {
                "outputs": {"y": {"type": "core.int", "source": {"node": "inner", "port": "y"}}},
                "nodes": {"inner": {"call": "leaf"}}
            }
        },
        "nodes": {"outer": {"call": "middle"}}
    }))
}

fn run_within(workflow: &Workflow, budget: Budget) -> ov_engine::ExecutionReport {
    let options = RunOptions {
        budget,
        ..RunOptions::default()
    };
    executor(workflow, &registry()).run(&BTreeMap::new(), &options)
}

#[test]
fn the_operation_budget_counts_nodes_in_subgraphs() {
    let wf = nested_twice();
    let limited = |max_operations| Budget {
        max_operations: Some(max_operations),
        ..Budget::default()
    };
    // outer, inner, a, b.
    assert_eq!(int(&run_within(&wf, limited(4)), "y"), 3);
    let report = run_within(&wf, limited(3));
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "outer").error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert_eq!(error.path_text(), "middle/inner/leaf/b");
    assert!(
        error.message.contains("3 node executions"),
        "{}",
        error.message
    );
}

#[test]
fn the_call_depth_is_limited() {
    let wf = nested_twice();
    let limited = |max_call_depth| Budget {
        max_call_depth,
        ..Budget::default()
    };
    assert_eq!(run_within(&wf, limited(2)).status, RunStatus::Completed);
    let report = run_within(&wf, limited(1));
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "outer").error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert_eq!(error.path_text(), "middle/inner");
}

#[test]
fn a_duration_budget_of_zero_stops_before_the_first_node() {
    let budget = Budget {
        max_duration: Some(std::time::Duration::ZERO),
        ..Budget::default()
    };
    let report = run_within(&nested_twice(), budget);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "outer").error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Budget);
    assert!(error.path.is_empty());
}

#[test]
fn cancellation_inside_a_subgraph_cancels_the_run() {
    let (registry, log) = registry_with_log();
    let wf = workflow(json!({
        "subgraphs": {"stops": {
            "outputs": {"y": {"type": "core.int", "source": {"node": "late", "port": "x"}}},
            "nodes": {
                "cancel": {"type": "test.cancel", "type_version": 1},
                "late": {"type": "test.probe", "type_version": 1, "after": ["cancel"],
                    "inputs": {"tag": {"const": "inside"}}}
            }
        }},
        "nodes": {
            "call": {"call": "stops"},
            "later": {"type": "test.probe", "type_version": 1, "after": ["call"],
                "inputs": {"tag": {"const": "outside"}}},
            "unrelated": {"type": "test.probe", "type_version": 1,
                "inputs": {"tag": {"const": "unrelated"}}}
        }
    }));
    let report = executor(&wf, &registry).run(&BTreeMap::new(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Cancelled);
    let call = node_report(&report, "call");
    assert_eq!(call.error.as_ref().unwrap().kind, NodeErrorKind::Cancelled);
    assert_eq!(call.nested[0].status, RunStatus::Cancelled);
    assert_eq!(call.nested[0].nodes[1].status, NodeStatus::Skipped);
    // Nothing ran after the request, inside or outside.
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(
        node_report(&report, "unrelated").status,
        NodeStatus::Skipped
    );
}

#[test]
fn a_panic_inside_a_subgraph_fails_the_call_and_nothing_else() {
    let wf = workflow(json!({
        "outputs": {"fine": {"type": "core.int", "source": {"node": "other", "port": "sum"}}},
        "subgraphs": {"fragile": {
            "outputs": {"y": {"type": "core.int", "source": {"node": "bang", "port": "out"}}},
            "nodes": {"bang": {"type": "test.panic", "type_version": 1}}
        }},
        "nodes": {
            "call": {"call": "fragile"},
            "other": {"type": "test.add", "type_version": 1, "inputs": {"a": {"const": 1}}}
        }
    }));
    let report = run(&wf, &[]);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "call").error.as_ref().unwrap();
    assert_eq!(error.kind, NodeErrorKind::Internal);
    assert_eq!(error.path_text(), "fragile/bang");
    assert_eq!(int(&report, "fine"), 2);
}
