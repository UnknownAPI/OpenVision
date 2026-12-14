//! What a plan says about itself (ADR 0073), what runs once for a loop, and
//! where the time of a run went (ADR 0076). Through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::collections::BTreeMap;
use std::path::PathBuf;

use ov_engine::{
    CacheOutcome, NotKept, PlanDescription, Profile, ProfileObserver, RunOptions, Waits, Workflow,
    chrome_trace, compile, trace_events,
};
use serde_json::json;
use structured::*;

fn describe(wf: &Workflow) -> PlanDescription {
    compile(wf, &registry()).plan.unwrap().describe()
}

fn options(threads: usize) -> RunOptions {
    ov_core::threads::set_capacity(64);
    RunOptions {
        threads,
        base_dir: PathBuf::from("note"),
        ..RunOptions::default()
    }
}

fn work(us: i64, x: serde_json::Value) -> serde_json::Value {
    json!({"type": "test.work", "type_version": 1, "inputs": {"us": {"const": us}, "x": x}})
}

fn from(node: &str, port: &str) -> serde_json::Value {
    json!({"connection": {"node": node, "port": port}})
}

/// A long and a short branch that meet.
fn branches() -> Workflow {
    workflow(json!({
        "outputs": {"out": {"type": "core.int", "source": {"node": "end", "port": "sum"}}},
        "nodes": {
            "long1": work(3000, json!({"const": 1})),
            "long2": work(3000, from("long1", "x")),
            "short": work(1000, json!({"const": 2})),
            "end": {"type": "test.add", "type_version": 1,
                    "inputs": {"a": from("long2", "x"), "b": from("short", "x")}}
        }
    }))
}

#[test]
fn a_plan_says_what_waits_for_what_and_why() {
    let plan = describe(&workflow(json!({"nodes": {
        "a": work(1, json!({"const": 1})),
        "b": {"type": "test.record", "type_version": 1, "inputs": {"n": {"const": 1}, "x": from("a", "x")}},
        "c": {"type": "test.record", "type_version": 1, "after": ["b"], "inputs": {"n": {"const": 2}}},
        "t": {"type": "test.tick", "type_version": 1},
        "u": {"type": "test.tick", "type_version": 1}
    }})));
    let step = |id: &str| plan.steps.iter().find(|s| s.node.as_str() == id).unwrap();
    let waits = |id: &str| -> Vec<(String, Waits)> {
        (step(id).waits.iter())
            .map(|wait| (wait.node.to_string(), wait.why))
            .collect()
    };
    assert_eq!(waits("b"), [("a".into(), Waits::Needs)]);
    assert_eq!(waits("c"), [("b".into(), Waits::Needs)]);
    // Two that only look may look at the same time; after effects, not before.
    assert_eq!(waits("t"), [("c".into(), Waits::Effects)]);
    assert_eq!(waits("u"), [("c".into(), Waits::Effects)]);
    assert_eq!((step("t").stage, step("u").stage), (3, 3));
    assert_eq!(plan.widest_stage, 2);
    assert_eq!(step("t").not_kept, Some(NotKept::NotDeterministic));
    assert_eq!(step("a").not_kept, None);
    assert_eq!(step("a").constant_inputs.len(), 2);
    assert!(plan.made_with.contains("test.structured 0.1.0"));
}

#[test]
fn the_identity_of_a_plan_is_what_it_computes() {
    let plain = describe(&branches()).identity;
    assert_eq!(plain, describe(&branches()).identity);
    let mut described = branches();
    described.description = "What it is for".into();
    assert_eq!(plain, describe(&described).identity);
    let mut other = serde_json::to_value(serde_json::json!({})).unwrap();
    other["nodes"] = json!({"long1": work(3001, json!({"const": 1}))});
    assert_ne!(plain, describe(&workflow(other)).identity);
}

fn looped(body: serde_json::Value, carry: bool) -> Workflow {
    let mut repeat = json!({"body": "body", "index": "i", "max_iterations": 10});
    if carry {
        repeat["carry"] = json!(["x"]);
    }
    workflow(json!({
        "inputs": {"given": {"type": "core.int"}},
        "subgraphs": {"body": {
            "inputs": {"i": {"type": "core.int"}, "x": {"type": "core.int"}},
            "outputs": {"x": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}},
            "nodes": body}},
        "nodes": {"loop": {"repeat": repeat,
                           "inputs": {"count": {"const": 5}, "x": {"input": "given"}}}}
    }))
}

#[test]
fn what_does_not_change_in_a_loop_runs_once() {
    let body = json!({
        "prepare": work(300, json!({"input": "x"})),
        "each": work(300, json!({"input": "i"})),
        "sum": {"type": "test.add", "type_version": 1,
                "inputs": {"a": from("prepare", "x"), "b": from("each", "x")}}});
    let (registry, log) = registry_with_log();
    let wf = looped(body, false);
    for threads in [1, 8] {
        let plan = compile(&wf, &registry).plan.unwrap();
        let loops = &plan.describe().steps[0];
        assert_eq!(loops.iterations_apart, Some(true));
        let once: Vec<&str> = loops.bodies[0].once.iter().map(|n| n.as_str()).collect();
        assert_eq!(once, ["prepare"]);
        let mut executor = ov_engine::Executor::new(plan).unwrap();
        let given = inputs(&[("given", ov_core::Value::Int(40))]);
        let report = executor.run(&given, &options(threads));
        let mut ran = std::mem::take(&mut *log.lock().unwrap());
        ran.sort();
        assert_eq!(
            ran,
            ["work 0", "work 1", "work 2", "work 3", "work 4", "work 40"]
        );
        let last = &report.nodes[0].nested[4];
        let prepare = last
            .nodes
            .iter()
            .find(|n| n.node.as_str() == "prepare")
            .unwrap();
        assert_eq!(prepare.cache, Some(CacheOutcome::Invariant));
        // A second run is given something else: it is prepared again.
        let given = inputs(&[("given", ov_core::Value::Int(50))]);
        executor.run(&given, &options(threads));
        assert!(std::mem::take(&mut *log.lock().unwrap()).contains(&"work 50".to_owned()));
    }
}

#[test]
fn a_carried_value_changes_so_what_reads_it_runs_every_time() {
    let body = json!({
        "reads": work(100, json!({"input": "x"})),
        "fixed": work(100, json!({"const": -1})),
        "sum": {"type": "test.add", "type_version": 1, "inputs": {"a": from("reads", "x")}}});
    let (registry, log) = registry_with_log();
    let wf = looped(body, true);
    let mut executor = executor(&wf, &registry);
    let report = executor.run(&inputs(&[("given", ov_core::Value::Int(7))]), &options(0));
    assert_eq!(report.status, ov_engine::RunStatus::Completed);
    let ran = std::mem::take(&mut *log.lock().unwrap());
    let count = |text: &str| ran.iter().filter(|line| *line == text).count();
    assert_eq!(
        (count("work 7"), count("work 11"), count("work -1")),
        (1, 1, 1)
    );
}

#[test]
fn a_profile_tells_time_that_passed_from_work_done() {
    let wf = branches();
    let registry = registry();
    let plan = std::sync::Arc::new(compile(&wf, &registry).plan.unwrap());
    let mut executor = ov_engine::Executor::new(std::sync::Arc::clone(&plan)).unwrap();
    let mut profile = |threads| {
        let mut observer = ProfileObserver::new();
        let report = executor.run_observed(&BTreeMap::new(), &options(threads), &mut observer);
        Profile::new(&plan, &report, Some(&observer))
    };
    let alone = profile(1);
    assert!(alone.work_ns >= 7_000_000 && alone.total_ns >= alone.work_ns);
    assert_eq!((alone.threads, alone.critical_path.len()), (1, 3));
    let together = profile(2);
    assert!(together.work_ns >= 7_000_000);
    // The short branch is not on the way that determined the time.
    let path: Vec<&str> = together
        .critical_path
        .iter()
        .map(|s| s.node.as_str())
        .collect();
    assert_eq!(path, ["long1", "long2", "end"]);
    assert!(together.longest_path_ns >= 6_000_000);
    assert!(together.speedup_limit > 1.0 && together.speedup_limit < 1.4);
    assert!(together.busy_ns <= together.total_ns);
    assert!(together.memory.is_some());
    assert!(
        together
            .not_measured
            .iter()
            .any(|n| n.what.contains("processor time"))
    );
}

#[test]
fn executions_of_one_node_are_told_apart_and_added_up() {
    let body = json!({
        "each": work(200, json!({"input": "i"})),
        "sum": {"type": "test.add", "type_version": 1,
                "inputs": {"a": {"input": "x"}, "b": from("each", "x")}}});
    let (registry, _) = registry_with_log();
    let wf = looped(body, false);
    let plan = std::sync::Arc::new(compile(&wf, &registry).plan.unwrap());
    let mut executor = ov_engine::Executor::new(std::sync::Arc::clone(&plan)).unwrap();
    let report = executor.run(&inputs(&[("given", ov_core::Value::Int(1))]), &options(0));
    let profile = Profile::new(&plan, &report, None);
    let node = profile
        .nodes
        .iter()
        .find(|n| n.path == "loop[body]/each")
        .unwrap();
    assert_eq!(node.executions, 5);
    assert!(node.min_ns <= node.median_ns && node.median_ns <= node.max_ns);
    assert!(node.work_ns >= 1_000_000);
    assert!(node.slowest.starts_with("loop[body#") && node.slowest.ends_with("]/each"));
    assert!(profile.memory.is_none());

    let events = trace_events(&report);
    assert!(
        events
            .iter()
            .any(|e| e.ready_ns.is_some() && e.thread == Some(0))
    );
    let chrome = chrome_trace(&report);
    assert_eq!(chrome["traceEvents"].as_array().unwrap().len(), 11);
}
