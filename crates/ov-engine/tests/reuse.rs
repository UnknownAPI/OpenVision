//! Using results of earlier runs again (ADR 0075): what runs, what does not
//! and why, and that a result is never an old one. Through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use ov_core::{InterfaceId, Registry, Value};
use ov_engine::{
    Cache, CacheOutcome, ExecutionReport, Executor, NotKept, RunOptions, RunStatus, Workflow,
    compile,
};
use serde_json::{Value as Json, json};
use structured::*;

struct Bench {
    registry: Registry,
    log: Log,
    cache: Arc<Cache>,
    threads: usize,
}

impl Bench {
    fn new() -> Self {
        let (registry, log) = registry_with_log();
        Self {
            registry,
            log,
            cache: Arc::new(Cache::new(1 << 24)),
            threads: RunOptions::default().threads,
        }
    }

    fn run(&self, wf: &Workflow, inputs: &BTreeMap<InterfaceId, Value>) -> ExecutionReport {
        self.run_with(wf, inputs, Some(Arc::clone(&self.cache)))
    }

    /// As a preview does.
    fn attempt(&self, wf: &Workflow, inputs: &BTreeMap<InterfaceId, Value>) -> ExecutionReport {
        let cache = Some(Arc::clone(&self.cache));
        self.run_as(wf, inputs, cache, true)
    }

    /// Every run with an executor of its own, as an editor does.
    fn run_with(
        &self,
        wf: &Workflow,
        inputs: &BTreeMap<InterfaceId, Value>,
        cache: Option<Arc<Cache>>,
    ) -> ExecutionReport {
        self.run_as(wf, inputs, cache, false)
    }

    fn run_as(
        &self,
        wf: &Workflow,
        inputs: &BTreeMap<InterfaceId, Value>,
        cache: Option<Arc<Cache>>,
        tentative: bool,
    ) -> ExecutionReport {
        let result = compile(wf, &self.registry);
        let Some(plan) = result.plan else {
            panic!("{:?}", result.diagnostics);
        };
        let options = RunOptions {
            base_dir: PathBuf::from("note"),
            threads: self.threads,
            cache,
            tentative,
            ..RunOptions::default()
        };
        Executor::new(Arc::new(plan)).unwrap().run(inputs, &options)
    }

    fn ran(&self) -> Vec<String> {
        let mut ran = std::mem::take(&mut *self.log.lock().unwrap());
        ran.sort();
        ran
    }
}

fn of<'a>(report: &'a ExecutionReport, node: &str) -> &'a CacheOutcome {
    let node = report.nodes.iter().find(|n| n.node.as_str() == node);
    node.unwrap().cache.as_ref().unwrap()
}

fn work(x: Json) -> Json {
    json!({"type": "test.work", "type_version": 1, "inputs": {"us": {"const": 200}, "x": x}})
}

fn from(node: &str, port: &str) -> Json {
    json!({"connection": {"node": node, "port": port}})
}

fn int(name: &'static str, value: i64) -> (InterfaceId, Value) {
    (InterfaceId::from_static(name), Value::Int(value))
}

/// `a` reads `first`, `b` reads `second`, `c` adds them, `d` works on that.
fn diamond() -> Workflow {
    workflow(json!({
        "inputs": {"first": {"type": "core.int"}, "second": {"type": "core.int"}},
        "outputs": {"out": {"type": "core.int", "source": {"node": "d", "port": "x"}}},
        "nodes": {
            "a": work(json!({"input": "first"})),
            "b": work(json!({"input": "second"})),
            "c": {"type": "test.add", "type_version": 1,
                  "inputs": {"a": from("a", "x"), "b": from("b", "x")}},
            "d": work(from("c", "sum"))
        }
    }))
}

#[test]
fn only_what_a_change_reaches_runs_again() {
    let bench = Bench::new();
    let wf = diamond();
    let first = bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 2)]));
    assert_eq!(bench.ran(), ["work 1", "work 2", "work 3"]);
    assert_eq!(of(&first, "a"), &CacheOutcome::First);

    let again = bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 2)]));
    assert_eq!(bench.ran(), Vec::<String>::new());
    assert_eq!(out(&again, "out"), 3);
    assert_eq!(lasting(&again), lasting(&first));
    assert_eq!(of(&again, "d"), &CacheOutcome::Reused);

    let changed = bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 5)]));
    assert_eq!(bench.ran(), ["work 5", "work 6"]);
    assert_eq!(of(&changed, "a"), &CacheOutcome::Reused);
    assert_eq!(
        of(&changed, "b"),
        &CacheOutcome::InputChanged {
            ports: vec![port("x")]
        }
    );
    assert_eq!(out(&changed, "out"), 6);

    // Both earlier states are still there.
    bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 2)]));
    assert_eq!(bench.ran(), Vec::<String>::new());
    let statistics = bench.cache.statistics();
    assert!(statistics.reused >= 7 && statistics.saved_ns > 1_000_000);
}

/// What was only tried gives its results, and is no reason why a run computes.
#[test]
fn a_run_is_explained_by_the_run_before_and_not_by_what_was_tried() {
    let bench = Bench::new();
    let wf = diamond();
    bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 2)]));
    bench.attempt(&wf, &BTreeMap::from([int("first", 7), int("second", 8)]));
    bench.ran();

    let run = bench.run(&wf, &BTreeMap::from([int("first", 1), int("second", 5)]));
    assert_eq!(
        of(&run, "c"),
        &CacheOutcome::InputChanged {
            ports: vec![port("b")]
        }
    );
    bench.ran();
    bench.run(&wf, &BTreeMap::from([int("first", 7), int("second", 8)]));
    assert_eq!(bench.ran(), Vec::<String>::new());
}

fn out(report: &ExecutionReport, name: &'static str) -> i64 {
    structured::int(report, name)
}

#[test]
fn renaming_changes_nothing_and_another_constant_does() {
    let bench = Bench::new();
    let inputs = BTreeMap::from([int("first", 1), int("second", 2)]);
    bench.run(&diamond(), &inputs);
    bench.ran();
    let mut named = diamond();
    named.name = "Another name".into();
    named.description = "What it is for".into();
    bench.run(&named, &inputs);
    assert_eq!(bench.ran(), Vec::<String>::new());

    let wf = |time: i64| {
        workflow(
            json!({"nodes": {"a": {"type": "test.work", "type_version": 1,
                                        "inputs": {"us": {"const": time}, "x": {"const": 9}}}}}),
        )
    };
    bench.run(&wf(200), &BTreeMap::new());
    let report = bench.run(&wf(201), &BTreeMap::new());
    assert_eq!(bench.ran(), ["work 9", "work 9"]);
    assert_eq!(
        of(&report, "a"),
        &CacheOutcome::InputChanged {
            ports: vec![port("us")]
        }
    );
}

#[test]
fn effects_state_and_chance_are_never_taken_from_the_cache() {
    let bench = Bench::new();
    let wf = workflow(json!({
        "outputs": {"count": {"type": "core.int", "source": {"node": "count", "port": "count"}},
                    "after": {"type": "core.int", "source": {"node": "after", "port": "x"}}},
        "nodes": {
            "effect": {"type": "test.record", "type_version": 1, "inputs": {"n": {"const": 7}}},
            "count": {"type": "test.counter", "type_version": 1},
            "tick": {"type": "test.tick", "type_version": 1},
            "after": work(from("tick", "x")),
            "call": {"call": "inner"}
        },
        "subgraphs": {"inner": {"nodes": {
            "inside": {"type": "test.record", "type_version": 1, "inputs": {"n": {"const": 8}}}}}}
    }));
    let first = bench.run(&wf, &BTreeMap::new());
    let second = bench.run(&wf, &BTreeMap::new());
    assert_eq!(bench.ran(), ["7", "7", "8", "8", "work 0", "work 1"]);
    assert_eq!((out(&first, "after"), out(&second, "after")), (0, 1));
    let not = |reason| CacheOutcome::NotKept { reason };
    assert_eq!(of(&second, "effect"), &not(NotKept::Effects));
    assert_eq!(of(&second, "call"), &not(NotKept::Effects));
    assert_eq!(of(&second, "count"), &not(NotKept::State));
    assert_eq!(of(&second, "tick"), &not(NotKept::NotDeterministic));
    // What an unforeseeable node gave is an input like any other.
    assert!(matches!(
        of(&second, "after"),
        CacheOutcome::InputChanged { .. }
    ));
}

#[test]
fn a_failure_is_tried_again() {
    let bench = Bench::new();
    let wf = workflow(json!({"nodes": {
        "w": work(json!({"const": -3})),
        "f": {"type": "test.positive", "type_version": 1, "inputs": {"x": from("w", "x")}}}}));
    for _ in 0..2 {
        let report = bench.run(&wf, &BTreeMap::new());
        assert_eq!(report.status, RunStatus::Failed);
        assert_eq!(report.nodes.iter().filter(|n| n.error.is_some()).count(), 1);
    }
}

#[test]
fn a_changed_file_is_read_again_and_so_is_what_depends_on_it() {
    let folder = std::env::temp_dir().join(format!("ov-reuse-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("length.txt");
    let write = |text: &str| {
        std::fs::write(&file, text).unwrap();
        // As if it had been written a while ago.
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let handle = std::fs::File::options().write(true).open(&file).unwrap();
        handle.set_modified(then).unwrap();
    };
    write("four");
    let mut bench = Bench::new();
    bench.threads = 1;
    let wf = workflow(json!({
        "outputs": {"out": {"type": "core.int", "source": {"node": "after", "port": "x"}}},
        "nodes": {
            "read": {"type": "test.length", "type_version": 1,
                     "inputs": {"path": {"const": file.to_str().unwrap()}}},
            "after": work(from("read", "x")),
            // Runs after `read` and has nothing to do with it.
            "s_cheap": {"type": "test.add", "type_version": 1, "after": ["read"],
                        "inputs": {"a": {"const": 1}, "b": {"const": 2}}},
            "t_apart": work(from("s_cheap", "sum"))}
    }));
    // A file created a moment ago may still be changing unseen: not kept.
    let report = bench.run(&wf, &BTreeMap::new());
    assert_eq!(out(&report, "out"), 4);
    assert_eq!(
        of(&report, "read"),
        &CacheOutcome::NotKept {
            reason: NotKept::FileInMotion
        }
    );
    std::thread::sleep(std::time::Duration::from_millis(2100));
    bench.run(&wf, &BTreeMap::new());
    let report = bench.run(&wf, &BTreeMap::new());
    assert_eq!(of(&report, "read"), &CacheOutcome::Reused);
    assert_eq!(of(&report, "after"), &CacheOutcome::Reused);
    write("longer");
    let report = bench.run(&wf, &BTreeMap::new());
    assert_eq!(
        of(&report, "read"),
        &CacheOutcome::FileChanged { file: file.clone() }
    );
    assert_eq!(out(&report, "out"), 6);
    assert_eq!(of(&report, "t_apart"), &CacheOutcome::Reused);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_file_put_in_the_place_of_another_with_its_size_and_times_is_noticed() {
    let folder = std::env::temp_dir().join(format!("ov-same-times-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("number.txt");
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let write = |text: &str| {
        std::fs::write(&file, text).unwrap();
        let handle = std::fs::File::options().write(true).open(&file).unwrap();
        handle.set_modified(then).unwrap();
    };
    write("41");
    std::thread::sleep(std::time::Duration::from_millis(2100));
    let bench = Bench::new();
    let wf = workflow(json!({
        "outputs": {"out": {"type": "core.int", "source": {"node": "after", "port": "x"}}},
        "nodes": {
            "read": {"type": "test.number", "type_version": 1,
                     "inputs": {"path": {"const": file.to_str().unwrap()}}},
            "after": work(from("read", "x"))}
    }));
    bench.run(&wf, &BTreeMap::new());
    let report = bench.run(&wf, &BTreeMap::new());
    assert_eq!(of(&report, "read"), &CacheOutcome::Reused);
    assert_eq!(out(&report, "out"), 41);
    let was = std::fs::metadata(&file).unwrap();
    write("42");
    let is = std::fs::metadata(&file).unwrap();
    assert_eq!(
        (was.len(), was.modified().unwrap()),
        (is.len(), is.modified().unwrap())
    );
    let report = bench.run(&wf, &BTreeMap::new());
    assert_eq!(
        of(&report, "read"),
        &CacheOutcome::FileChanged { file: file.clone() }
    );
    assert_eq!(out(&report, "out"), 42);
    std::fs::remove_dir_all(&folder).unwrap();
}

fn each() -> Workflow {
    workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "outputs": {"out": {"type": {"type": "core.list", "args": ["core.int"]},
                            "source": {"node": "each", "port": "x"}}},
        "subgraphs": {"body": {
            "inputs": {"item": {"type": "core.int"}},
            "outputs": {"x": {"type": "core.int", "source": {"node": "work", "port": "x"}}},
            "nodes": {"work": work(json!({"input": "item"}))}}},
        "nodes": {"each": {"for_each": {"body": "body", "item": "item", "max_iterations": 100},
                           "inputs": {"items": {"input": "values"}}}}
    }))
}

fn list(values: &[i64]) -> BTreeMap<InterfaceId, Value> {
    let values = values.iter().map(|n| Value::Int(*n)).collect();
    BTreeMap::from([(
        InterfaceId::from_static("values"),
        Value::list(ov_core::core_types::INT.into(), values).unwrap(),
    )])
}

#[test]
fn of_a_list_only_the_items_that_changed_are_worked_on_again() {
    let bench = Bench::new();
    bench.run(&each(), &list(&[1, 2, 3, 4]));
    assert_eq!(bench.ran().len(), 4);
    let report = bench.run(&each(), &list(&[1, 2, 30, 4]));
    assert_eq!(bench.ran(), ["work 30"]);
    let shown: Vec<_> = report.nodes[0]
        .nested
        .iter()
        .map(|run| run.nodes[0].cache.as_ref().unwrap() == &CacheOutcome::Reused)
        .collect();
    assert_eq!(shown, [true, true, false, true]);
    assert_eq!(int_list(&report, "out"), [1, 2, 30, 4]);
}

#[test]
fn what_the_subgraph_does_is_part_of_the_step_that_runs_it() {
    let bench = Bench::new();
    let wf = |offset: i64| {
        workflow(json!({
            "outputs": {"out": {"type": "core.int", "source": {"node": "call", "port": "x"}}},
            "subgraphs": {"inner": {
                "outputs": {"x": {"type": "core.int", "source": {"node": "add", "port": "sum"}}},
                "nodes": {"work": work(json!({"const": 5})),
                          "add": {"type": "test.add", "type_version": 1,
                                  "inputs": {"a": from("work", "x"), "b": {"const": offset}}}}}},
            "nodes": {"call": {"call": "inner"}}
        }))
    };
    bench.run(&wf(1), &BTreeMap::new());
    let report = bench.run(&wf(2), &BTreeMap::new());
    assert_eq!(of(&report, "call"), &CacheOutcome::StepChanged);
    assert_eq!(out(&report, "out"), 7);
    // The part of it that stayed the same did not run again.
    assert_eq!(bench.ran(), ["work 5"]);
}

#[test]
fn a_state_variable_is_known_by_what_wrote_it() {
    let bench = Bench::new();
    let wf = |value: i64| {
        workflow(json!({
            "variables": {"seen": {"type": "core.int", "scope": "state", "value": 0}},
            "outputs": {"out": {"type": "core.int", "source": {"node": "read", "port": "x"}}},
            "nodes": {
                "write": {"set": "seen", "inputs": {"value": {"const": value}}},
                "read": {"after": ["write"], "type": "test.work", "type_version": 1,
                         "inputs": {"us": {"const": 200}, "x": {"variable": "seen"}}}}
        }))
    };
    for value in [3, 4, 3] {
        let report = bench.run(&wf(value), &BTreeMap::new());
        assert_eq!(out(&report, "out"), value);
    }
    assert_eq!(bench.ran(), ["work 3", "work 4"]);
}

/// A report without times and without where a result came from.
fn lasting(report: &ExecutionReport) -> Json {
    fn strip(value: &mut Json) {
        match value {
            Json::Object(map) => {
                map.retain(|key, _| {
                    !key.ends_with("_ns") && !["thread", "copies", "cache"].contains(&key.as_str())
                });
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

#[test]
fn with_a_cache_every_run_gives_what_it_would_without_one() {
    // The workflow changes a little from run to run, as it does in an editor.
    let bench = Bench::new();
    let mut state = 1u64;
    let mut below = |limit: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % limit
    };
    let mut constants: Vec<i64> = (0..12).map(|n| n % 5).collect();
    let mut reused = 0;
    for step in 0..150 {
        let at = below(12) as usize;
        constants[at] = below(6) as i64 - 1;
        let mut nodes = serde_json::Map::new();
        for (n, constant) in constants.iter().enumerate() {
            let before = |back: usize| match n.checked_sub(back) {
                Some(m) if n % 4 != 0 => from(&format!("n{m:02}"), "x"),
                _ => json!({"const": constant}),
            };
            let node = match n % 4 {
                0 => work(json!({"const": constant})),
                1 => json!({"call": "inner", "inputs": {"x": before(1), "i": {"const": constant}}}),
                2 => json!({"try": {"body": "inner", "fallback": "safe", "attempts": 1},
                            "inputs": {"x": before(2), "i": {"const": constant}}}),
                _ => json!({"repeat": {"body": "inner", "index": "i", "carry": ["x"],
                                       "max_iterations": 8},
                            "inputs": {"count": {"const": constant + 1}, "x": before(2)}}),
            };
            nodes.insert(format!("n{n:02}"), node);
        }
        let wf = workflow(json!({
            "subgraphs": {
                "inner": {
                    "inputs": {"x": {"type": "core.int"}, "i": {"type": "core.int"}},
                    "outputs": {"x": {"type": "core.int", "source": {"node": "work", "port": "x"}}},
                    "nodes": {
                        "check": {"type": "test.positive", "type_version": 1,
                                  "inputs": {"x": {"input": "i"}}},
                        "sum": {"type": "test.add", "type_version": 1,
                                "inputs": {"a": {"input": "x"}, "b": from("check", "x")}},
                        "work": {"type": "test.work", "type_version": 1,
                                 "inputs": {"us": {"const": 70}, "x": from("sum", "sum")}}}},
                "safe": {
                    "inputs": {"error": {"type": "core.string"}},
                    "outputs": {"x": {"type": "core.int", "source": {"node": "zero", "port": "sum"}}},
                    "nodes": {"zero": {"type": "test.add", "type_version": 1,
                                       "inputs": {"a": {"const": 0}, "b": {"const": 0}}}}}},
            "nodes": nodes
        }));
        let with = bench.run(&wf, &BTreeMap::new());
        let without = bench.run_with(&wf, &BTreeMap::new(), None);
        assert_eq!(lasting(&with), lasting(&without), "step {step}");
        assert!(without.nodes.iter().all(|node| node.cache.is_none()));
        reused += with
            .nodes
            .iter()
            .filter(|node| node.cache == Some(CacheOutcome::Reused))
            .count();
    }
    assert!(reused > 600, "only {reused} of 1800 were used again");
}
