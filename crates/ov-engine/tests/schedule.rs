//! Running steps at the same time (ADR 0074), a part of a workflow, and
//! without effects: what it changes and what it must not. Through public APIs
//! only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::collections::BTreeMap;

use ov_core::{CancellationToken, NodeId, PortId, Value};
use ov_engine::{
    Budget, EffectPolicy, ExecutionReport, Executor, NodeStatus, RunOptions, RunStatus, SkipReason,
    Workflow, compile,
};
use serde_json::{Value as Json, json};
use structured::*;

fn with_threads(threads: usize) -> RunOptions {
    // Neither how many processors this computer has nor what the other tests
    // of this file run at the moment may matter.
    ov_core::threads::set_capacity(64);
    RunOptions {
        threads,
        ..RunOptions::default()
    }
}

fn executor(wf: &Workflow, registry: &ov_core::Registry) -> Executor {
    let result = compile(wf, registry);
    Executor::new(std::sync::Arc::new(result.plan.unwrap())).unwrap()
}

/// A report without what differs from run to run.
fn lasting(report: &ExecutionReport) -> Json {
    fn strip(value: &mut Json) {
        match value {
            Json::Object(map) => {
                for key in [
                    "ready_ns",
                    "started_ns",
                    "duration_ns",
                    "exclusive_duration_ns",
                    "total_duration_ns",
                    "thread",
                    "copies",
                ] {
                    map.remove(key);
                }
                map.values_mut().for_each(strip);
            }
            Json::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut json = serde_json::to_value(report).unwrap();
    strip(&mut json);
    json
}

fn meet(x: Json) -> Json {
    json!({"type": "test.meet", "type_version": 1, "inputs": {"parties": {"const": 2}, "x": x}})
}

#[test]
fn independent_steps_run_at_the_same_time() {
    // Each of the two waits until the other one is there as well.
    let wf = workflow(
        json!({"nodes": {"a": meet(json!({"const": 1})), "b": meet(json!({"const": 2}))}}),
    );
    let (registry, _) = registry_with_log();
    let report = executor(&wf, &registry).run(&BTreeMap::new(), &with_threads(2));
    assert_eq!(report.status, RunStatus::Completed);
    let threads: Vec<u32> = report.nodes.iter().map(|node| node.thread).collect();
    assert_ne!(threads[0], threads[1]);
    assert!(threads.contains(&0), "the calling thread works too");
    // With one thread they cannot meet.
    let (registry, _) = registry_with_log();
    let report = executor(&wf, &registry).run(&BTreeMap::new(), &with_threads(1));
    assert_eq!(report.status, RunStatus::Failed);
    assert!(report.nodes.iter().all(|node| node.thread == 0));
}

#[test]
fn iterations_that_cannot_see_each_other_run_at_the_same_time() {
    let wf = workflow(json!({
        "outputs": {"out": {"type": {"type": "core.list", "args": ["core.int"]},
                            "source": {"node": "loop", "port": "x"}}},
        "subgraphs": {"body": {
            "inputs": {"i": {"type": "core.int"}},
            "outputs": {"x": {"type": "core.int", "source": {"node": "work", "port": "x"}}},
            "nodes": {"work": {"type": "test.work", "type_version": 1,
                               "inputs": {"us": {"const": 2000}, "x": {"input": "i"}}}}}},
        "nodes": {"loop": {"repeat": {"body": "body", "index": "i", "max_iterations": 64},
                           "inputs": {"count": {"const": 40}}}}
    }));
    let (registry, _) = registry_with_log();
    let one = executor(&wf, &registry).run(&BTreeMap::new(), &with_threads(1));
    let many = executor(&wf, &registry).run(&BTreeMap::new(), &with_threads(4));
    assert_eq!(lasting(&one), lasting(&many));
    let node = &many.nodes[0];
    assert_eq!((node.nested.len(), node.nested_omitted), (32, 8));
    let threads: std::collections::BTreeSet<u32> = node
        .nested
        .iter()
        .flat_map(|run| run.nodes.iter().map(|node| node.thread))
        .collect();
    assert!(threads.len() > 1, "only {threads:?}");
    // Of iterations that overlap, the time from the first to the last counts.
    assert!(node.exclusive_duration < node.duration);
}

#[test]
fn the_first_failing_iteration_is_the_one_that_counts() {
    let wf = workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "subgraphs": {"body": {
            "inputs": {"item": {"type": "core.int"}},
            "outputs": {"x": {"type": "core.int", "source": {"node": "check", "port": "x"}}},
            "nodes": {
                "work": {"type": "test.work", "type_version": 1,
                         "inputs": {"us": {"const": 500}, "x": {"input": "item"}}},
                "check": {"type": "test.positive", "type_version": 1,
                          "inputs": {"x": {"connection": {"node": "work", "port": "x"}}}}}}},
        "nodes": {"each": {"for_each": {"body": "body", "item": "item", "max_iterations": 100},
                           "inputs": {"items": {"input": "values"}}}}
    }));
    let (registry, _) = registry_with_log();
    let values: Vec<i64> = (0..60)
        .map(|n| if n == 17 || n == 23 { -n } else { n })
        .collect();
    let inputs = values_input(&values);
    let one = executor(&wf, &registry).run(&inputs, &with_threads(1));
    for _ in 0..5 {
        let many = executor(&wf, &registry).run(&inputs, &with_threads(6));
        assert_eq!(lasting(&one), lasting(&many));
    }
    let error = one.nodes[0].error.as_ref().unwrap();
    assert_eq!(
        (error.path[0].iteration, &*error.message),
        (Some(17), "-17 is negative")
    );
}

fn values_input(values: &[i64]) -> BTreeMap<ov_core::InterfaceId, Value> {
    let values = values.iter().map(|n| Value::Int(*n)).collect();
    BTreeMap::from([(
        ov_core::InterfaceId::from_static("values"),
        Value::list(ov_core::core_types::INT.into(), values).unwrap(),
    )])
}

#[test]
fn effects_keep_the_order_of_the_plan() {
    // Nothing connects the probes; what is around them is slow and parallel.
    let mut nodes = serde_json::Map::new();
    for n in 0..12 {
        nodes.insert(
            format!("w{n:02}"),
            json!({"type": "test.work", "type_version": 1,
                   "inputs": {"us": {"const": (n * 7 % 5) * 200}, "x": {"const": n}}}),
        );
        nodes.insert(
            format!("p{n:02}"),
            json!({"type": "test.record", "type_version": 1,
                   "inputs": {"n": {"const": n},
                              "x": {"connection": {"node": format!("w{n:02}"), "port": "x"}}}}),
        );
    }
    let wf = workflow(json!({ "nodes": nodes }));
    let (registry, log) = registry_with_log();
    let mut executor_of_one = executor(&wf, &registry);
    executor_of_one.run(&BTreeMap::new(), &with_threads(1));
    let expected: Vec<String> = std::mem::take(&mut log.lock().unwrap());
    assert_eq!(expected.len(), 12);
    for _ in 0..10 {
        let report = executor(&wf, &registry).run(&BTreeMap::new(), &with_threads(8));
        assert_eq!(report.status, RunStatus::Completed);
        assert_eq!(std::mem::take(&mut *log.lock().unwrap()), expected);
    }
}

/// Numbers that look random and are the same every time (SplitMix64).
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }
}

/// A workflow of `count` nodes connected at random, with failures, effects,
/// state, loops, branches and recovery.
fn random_workflow(seed: u64, count: u64) -> Workflow {
    let mut numbers = Numbers(seed);
    let mut nodes = serde_json::Map::new();
    for n in 0..count {
        let mut from = |nodes: &serde_json::Map<String, Json>| {
            let earlier: Vec<&String> = nodes.keys().collect();
            match numbers.below(4) {
                0 => json!({"const": numbers.below(9) as i64 - 1}),
                _ if earlier.is_empty() => json!({"const": 3}),
                _ => {
                    let source = earlier[numbers.below(earlier.len() as u64) as usize];
                    let port = if source.starts_with("add") {
                        "sum"
                    } else {
                        "x"
                    };
                    json!({"connection": {"node": source, "port": port}})
                }
            }
        };
        let a = from(&nodes);
        let b = from(&nodes);
        let (name, node) = match numbers.below(8) {
            0 | 1 => (
                "add",
                json!({"type": "test.add", "type_version": 1,
                                     "inputs": {"a": a, "b": b}}),
            ),
            2 => (
                "work",
                json!({"type": "test.work", "type_version": 1,
                                 "inputs": {"us": {"const": numbers.below(300)}, "x": a}}),
            ),
            3 => (
                "positive",
                json!({"type": "test.positive", "type_version": 1,
                                     "inputs": {"x": a}}),
            ),
            4 => (
                "record",
                json!({"type": "test.record", "type_version": 1,
                                   "inputs": {"n": {"const": n}, "x": a}}),
            ),
            5 => (
                "sum",
                json!({"repeat": {"body": "inner", "index": "i", "carry": ["x"],
                                           "max_iterations": 4},
                                "inputs": {"count": {"const": 3}, "x": a}}),
            ),
            6 => ("call", json!({"call": "inner", "inputs": {"x": a, "i": b}})),
            _ => (
                "try",
                json!({"try": {"body": "inner", "fallback": "safe", "attempts": 2},
                                "inputs": {"x": a, "i": b}}),
            ),
        };
        nodes.insert(format!("{name}{n:03}"), node);
    }
    workflow(json!({
        "subgraphs": {
            "inner": {
                "inputs": {"x": {"type": "core.int"}, "i": {"type": "core.int", "default": 0}},
                "outputs": {"x": {"type": "core.int", "source": {"node": "end", "port": "sum"}}},
                "nodes": {
                    "left": {"type": "test.work", "type_version": 1,
                             "inputs": {"us": {"const": 120}, "x": {"input": "x"}}},
                    "right": {"type": "test.positive", "type_version": 1,
                              "inputs": {"x": {"input": "i"}}},
                    "end": {"type": "test.add", "type_version": 1,
                            "inputs": {"a": {"connection": {"node": "left", "port": "x"}},
                                       "b": {"connection": {"node": "right", "port": "x"}}}}}},
            "safe": {
                "inputs": {"error": {"type": "core.string"}},
                "outputs": {"x": {"type": "core.int", "source": {"node": "zero", "port": "sum"}}},
                "nodes": {"zero": {"type": "test.add", "type_version": 1,
                                   "inputs": {"a": {"const": 0}, "b": {"const": 0}}}}}
        },
        "nodes": nodes
    }))
}

#[test]
fn any_number_of_threads_gives_the_same_report() {
    let mut failed = 0;
    for seed in 0..60 {
        let wf = random_workflow(seed, 40);
        let (registry, log) = registry_with_log();
        // Once to learn what the steps take, then again: both ways of
        // deciding what is worth a thread are used.
        let mut one = executor(&wf, &registry);
        let mut many = executor(&wf, &registry);
        for threads in [8, 3] {
            let expected = one.run(&BTreeMap::new(), &with_threads(1));
            let order: Vec<String> = std::mem::take(&mut log.lock().unwrap());
            let report = many.run(&BTreeMap::new(), &with_threads(threads));
            assert_eq!(lasting(&report), lasting(&expected), "seed {seed}");
            assert_eq!(
                std::mem::take(&mut *log.lock().unwrap()),
                order,
                "seed {seed}"
            );
            failed += usize::from(expected.status == RunStatus::Failed);
        }
    }
    assert!(failed > 20 && failed < 120, "{failed} of 120 failed");
}

#[test]
fn a_panic_on_another_thread_fails_its_node_only() {
    let mut nodes = serde_json::Map::new();
    for n in 0..8 {
        nodes.insert(
            format!("w{n}"),
            json!({"type": "test.work", "type_version": 1, "inputs": {"us": {"const": 300}}}),
        );
        nodes.insert(
            format!("x{n}"),
            json!({"type": "test.panic", "type_version": 1}),
        );
    }
    let wf = workflow(json!({ "nodes": nodes }));
    let (registry, _) = registry_with_log();
    let mut executor = executor(&wf, &registry);
    for _ in 0..3 {
        let report = executor.run(&BTreeMap::new(), &with_threads(4));
        for node in &report.nodes {
            let panics = node.node.as_str().starts_with('x');
            let expected = if panics {
                NodeStatus::Failed
            } else {
                NodeStatus::Ok
            };
            assert_eq!(node.status, expected);
        }
    }
}

#[test]
fn cancelling_stops_every_thread() {
    let mut nodes = serde_json::Map::new();
    for n in 0..200 {
        nodes.insert(
            format!("w{n:03}"),
            json!({"type": "test.work", "type_version": 1, "inputs": {"us": {"const": 20_000}}}),
        );
    }
    let wf = workflow(json!({ "nodes": nodes }));
    let (registry, _) = registry_with_log();
    let cancel = CancellationToken::new();
    let options = RunOptions {
        cancel: cancel.clone(),
        ..with_threads(4)
    };
    /// Cancels as soon as the first node is done, however slow the machine.
    struct CancelFirst(CancellationToken);
    impl ov_engine::RunObserver for CancelFirst {
        fn node_finished(&mut self, _: &ov_engine::NodeReport, _: &[(&PortId, &Value)]) {
            self.0.cancel();
        }
    }
    let mut executor = executor(&wf, &registry);
    let report = executor.run_observed(&BTreeMap::new(), &options, &mut CancelFirst(cancel));
    assert_eq!(report.status, RunStatus::Cancelled);
    let skipped = (report.nodes.iter())
        .filter(|node| node.skipped == Some(SkipReason::Cancelled))
        .count();
    assert!(skipped > 100, "{skipped}");
}

#[test]
fn a_limit_is_reached_in_parallel_exactly_when_it_is_in_turn() {
    for seed in 0..10 {
        let wf = random_workflow(seed, 30);
        let (registry, _) = registry_with_log();
        for limit in [20, 60, 100, 1000] {
            let budget = Budget {
                max_operations: Some(limit),
                ..Budget::default()
            };
            let run = |threads| {
                let options = RunOptions {
                    budget: budget.clone(),
                    ..with_threads(threads)
                };
                executor(&wf, &registry).run(&BTreeMap::new(), &options)
            };
            let over = |report: &ExecutionReport| {
                fn any(nodes: &[ov_engine::NodeReport]) -> bool {
                    nodes.iter().any(|node| {
                        node.error
                            .as_ref()
                            .is_some_and(|e| e.message.contains("limited to"))
                            || node.nested.iter().any(|run| any(&run.nodes))
                    })
                }
                any(&report.nodes)
            };
            assert_eq!(over(&run(1)), over(&run(6)), "seed {seed}, limit {limit}");
        }
    }
}

// ------------------------------------------------------- a part of a workflow

fn chain() -> Workflow {
    workflow(json!({
        "outputs": {"out": {"type": "core.int", "source": {"node": "d", "port": "sum"}}},
        "nodes": {
            "a": {"type": "test.add", "type_version": 1, "inputs": {"a": {"const": 1}}},
            "b": {"type": "test.add", "type_version": 1,
                  "inputs": {"a": {"connection": {"node": "a", "port": "sum"}}}},
            "c": {"type": "test.record", "type_version": 1,
                  "inputs": {"n": {"const": 1}, "x": {"connection": {"node": "b", "port": "sum"}}}},
            "d": {"type": "test.add", "type_version": 1,
                  "inputs": {"a": {"connection": {"node": "c", "port": "x"}}}}
        }
    }))
}

#[test]
fn only_what_is_asked_for_runs_and_the_report_says_so() {
    let (registry, log) = registry_with_log();
    let mut executor = executor(&chain(), &registry);
    let options = RunOptions {
        target: Some([NodeId::from_static("b")].into()),
        ..with_threads(0)
    };
    let report = executor.run(&BTreeMap::new(), &options);
    assert!(report.partial);
    let said: Vec<_> = report
        .nodes
        .iter()
        .map(|n| (n.node.as_str(), n.skipped))
        .collect();
    let not = Some(SkipReason::NotRequested);
    assert_eq!(said, [("a", None), ("b", None), ("c", not), ("d", not)]);
    assert!(log.lock().unwrap().is_empty());
    // What was not computed is not a result.
    assert!(matches!(
        report.outputs.values().next().unwrap().validity,
        ov_engine::Validity::Invalid { .. }
    ));
    let options = RunOptions {
        target: Some([NodeId::from_static("nowhere")].into()),
        ..with_threads(0)
    };
    let report = executor.run(&BTreeMap::new(), &options);
    assert_eq!(codes(&report.diagnostics), ["unknown-target"]);
}

#[test]
fn a_run_that_only_looks_leaves_effects_out() {
    let (registry, log) = registry_with_log();
    let options = RunOptions {
        effects: EffectPolicy::Refuse,
        ..with_threads(0)
    };
    let report = executor(&chain(), &registry).run(&BTreeMap::new(), &options);
    let said: Vec<_> = report
        .nodes
        .iter()
        .map(|n| (n.node.as_str(), n.skipped))
        .collect();
    assert_eq!(
        said,
        [
            ("a", None),
            ("b", None),
            ("c", Some(SkipReason::EffectsRefused)),
            ("d", Some(SkipReason::Dependency))
        ]
    );
    assert!(report.partial && log.lock().unwrap().is_empty());
}
