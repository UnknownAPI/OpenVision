//! Measurements for `docs/benchmark-results.md` (Milestone 3).
//!
//! ```sh
//! cargo run --release -p ov-cli --example m3_bench
//! ```
//!
//! Prints one Markdown table. Every figure is the median of the measured
//! repetitions; workflows are generated here so that the sizes are stated
//! in one place.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ov_core::{InterfaceId, Registry, Type, Value, core_types};
use ov_engine::{Executor, RunOptions, RunStatus, TraceLevel, Workflow, compile};
use ov_session::{Patch, Session};
use serde_json::json;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
}

/// Median of `repetitions` measurements of `work`, after a tenth as many
/// unmeasured ones.
fn median(repetitions: usize, mut work: impl FnMut()) -> Duration {
    for _ in 0..(repetitions / 10).max(1) {
        work();
    }
    let mut samples: Vec<Duration> = (0..repetitions)
        .map(|_| {
            let started = Instant::now();
            work();
            started.elapsed()
        })
        .collect();
    samples.sort();
    samples[samples.len() / 2]
}

fn show(duration: Duration) -> String {
    let nanos = duration.as_nanos() as f64;
    if nanos < 1_000.0 {
        format!("{nanos:.0} ns")
    } else if nanos < 1_000_000.0 {
        format!("{:.2} µs", nanos / 1e3)
    } else {
        format!("{:.2} ms", nanos / 1e6)
    }
}

fn per(duration: Duration, count: u64) -> String {
    format!("{:.0} ns", duration.as_nanos() as f64 / count as f64)
}

fn workflow(value: serde_json::Value) -> Workflow {
    let mut document =
        json!({"format": "openvision.workflow", "format_version": 3, "name": "bench"});
    for (key, part) in value.as_object().unwrap() {
        document[key] = part.clone();
    }
    Workflow::from_json(&document.to_string()).unwrap()
}

fn executor(workflow: &Workflow, registry: &Registry) -> Executor {
    let compiled = compile(workflow, registry);
    let plan = compiled
        .plan
        .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics));
    Executor::new(plan).unwrap()
}

fn floats(count: usize) -> BTreeMap<InterfaceId, Value> {
    let list = Value::list(
        Type::Named(core_types::FLOAT.clone()),
        (0..count).map(|i| Value::Float(i as f64)).collect(),
    )
    .unwrap();
    [(InterfaceId::new("values").unwrap(), list)]
        .into_iter()
        .collect()
}

fn list_of_float() -> serde_json::Value {
    json!({"type": "core.list", "args": ["core.float"]})
}

/// `add(x, acc) -> acc`: one node.
fn add_body() -> serde_json::Value {
    json!({
        "inputs": {"x": {"type": "core.float"}, "acc": {"type": "core.float", "default": 0.0}},
        "outputs": {"acc": {"type": "core.float", "source": {"node": "sum", "port": "result"}}},
        "nodes": {"sum": {"type": "std.math.add", "type_version": 1,
                          "inputs": {"a": {"input": "x"}, "b": {"input": "acc"}}}}
    })
}

/// A loop over `values` that runs `body` with the item as `x`, carrying `acc`.
fn looping(body: &str, subgraphs: serde_json::Value) -> Workflow {
    workflow(json!({
        "inputs": {"values": {"type": list_of_float()}},
        "outputs": {"total": {"type": "core.float", "source": {"node": "each", "port": "acc"}}},
        "subgraphs": subgraphs,
        "nodes": {"each": {"for_each": {"body": body, "item": "x", "carry": ["acc"],
                                        "max_iterations": 1_000_000},
                           "inputs": {"items": {"input": "values"}}}}
    }))
}

/// A chain of `count` nodes, each adding one to the previous.
fn chain(count: usize) -> Workflow {
    let mut nodes = serde_json::Map::new();
    for index in 0..count {
        let a = if index == 0 {
            json!({"input": "start"})
        } else {
            json!({"connection": {"node": format!("n{}", index - 1), "port": "result"}})
        };
        nodes.insert(
            format!("n{index}"),
            json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": {"const": 1.0}}}),
        );
    }
    workflow(json!({
        "inputs": {"start": {"type": "core.float", "default": 0.0}},
        "outputs": {"end": {"type": "core.float",
                            "source": {"node": format!("n{}", count - 1), "port": "result"}}},
        "nodes": nodes
    }))
}

/// `count` writes of a state variable, each reading it, in a stated order.
fn state_chain(count: usize) -> Workflow {
    let mut nodes = serde_json::Map::new();
    for index in 0..count {
        let mut node =
            json!({"set": "counter", "inputs": {"value": {"expression": "counter + 1.0"}}});
        if index > 0 {
            node["after"] = json!([format!("s{:04}", index - 1)]);
        }
        nodes.insert(format!("s{index:04}"), node);
    }
    workflow(json!({
        "variables": {"counter": {"type": "core.float", "scope": "state", "value": 0.0}},
        "outputs": {"end": {"type": "core.float",
                            "source": {"node": format!("s{:04}", count - 1), "port": "value"}}},
        "nodes": nodes
    }))
}

/// The same reads through an expression, without the write.
fn expression_chain(count: usize) -> Workflow {
    let mut nodes = serde_json::Map::new();
    for index in 0..count {
        let value = if index == 0 {
            "@start + 1.0".to_owned()
        } else {
            format!("$n{}.result + 1.0", index - 1)
        };
        nodes.insert(
            format!("n{index}"),
            json!({"type": "std.value.identity", "type_version": 1,
                   "inputs": {"value": {"expression": value}}}),
        );
    }
    workflow(json!({
        "inputs": {"start": {"type": "core.float", "default": 0.0}},
        "outputs": {"end": {"type": "core.float",
                            "source": {"node": format!("n{}", count - 1), "port": "result"}}},
        "nodes": nodes
    }))
}

fn run(executor: &mut Executor, inputs: &BTreeMap<InterfaceId, Value>, options: &RunOptions) {
    let report = executor.run(inputs, options);
    assert_eq!(
        report.status,
        RunStatus::Completed,
        "{:?}",
        report.diagnostics
    );
}

fn main() {
    let registry = registry();
    let none = BTreeMap::new();
    let normal = RunOptions::default();
    let level = |level: TraceLevel| {
        let mut options = RunOptions::default();
        options.trace.level = level;
        options
    };
    let mut rows: Vec<(String, String, String)> = Vec::new();
    let mut row = |what: &str, value: String, note: &str| {
        rows.push((what.to_owned(), value, note.to_owned()));
    };

    // ------------------------------------------------------------ flat
    let flat = chain(100);
    let mut flat_executor = executor(&flat, &registry);
    let flat_run = median(2000, || run(&mut flat_executor, &none, &normal));
    row(
        "Flat workflow, 100 nodes in a chain: run",
        show(flat_run),
        &format!("{} per node", per(flat_run, 100)),
    );

    // ------------------------------------------------- loops and calls
    const N: usize = 1000;
    let items = floats(N);
    let direct = looping("add", json!({"add": add_body()}));
    let mut direct_executor = executor(&direct, &registry);
    let direct_run = median(500, || run(&mut direct_executor, &items, &normal));
    row(
        "`for_each` over 1000 items, body of one node",
        show(direct_run),
        &format!("{} per iteration", per(direct_run, N as u64)),
    );

    let called = looping(
        "outer",
        json!({
            "add": add_body(),
            "outer": {
                "inputs": {"x": {"type": "core.float"}, "acc": {"type": "core.float", "default": 0.0}},
                "outputs": {"acc": {"type": "core.float", "source": {"node": "call", "port": "acc"}}},
                "nodes": {"call": {"call": "add", "inputs": {"x": {"input": "x"}, "acc": {"input": "acc"}}}}
            }
        }),
    );
    let mut called_executor = executor(&called, &registry);
    let called_run = median(500, || run(&mut called_executor, &items, &normal));
    row(
        "The same with the node behind a `call`",
        show(called_run),
        &format!(
            "{} per call more than the body directly",
            per(called_run.saturating_sub(direct_run), N as u64)
        ),
    );

    let branching = looping(
        "outer",
        json!({
            "add": add_body(),
            "skip": {
                "inputs": {"x": {"type": "core.float"}, "acc": {"type": "core.float", "default": 0.0}},
                "outputs": {"acc": {"type": "core.float", "source": {"node": "same", "port": "result"}}},
                "nodes": {"same": {"type": "std.value.identity", "type_version": 1,
                                   "inputs": {"value": {"input": "acc"}}}}
            },
            "outer": {
                "inputs": {"x": {"type": "core.float"}, "acc": {"type": "core.float", "default": 0.0}},
                "outputs": {"acc": {"type": "core.float", "source": {"node": "choose", "port": "acc"}}},
                "nodes": {"choose": {"if": {"then": "add", "else": "skip"},
                                     "inputs": {"condition": {"expression": "@x >= 500.0"},
                                                "x": {"input": "x"}, "acc": {"input": "acc"}}}}
            }
        }),
    );
    let mut branching_executor = executor(&branching, &registry);
    let branching_run = median(500, || run(&mut branching_executor, &items, &normal));
    row(
        "The same behind an `if` (half of the items take each branch)",
        show(branching_run),
        &format!(
            "{} per decision more than the body directly",
            per(branching_run.saturating_sub(direct_run), N as u64)
        ),
    );

    const LARGE: usize = 100_000;
    let many = floats(LARGE);
    let large_run = median(20, || run(&mut direct_executor, &many, &normal));
    row(
        "`for_each` over 100 000 items, body of one node",
        show(large_run),
        &format!(
            "{} per iteration; the report keeps 32 iterations",
            per(large_run, LARGE as u64)
        ),
    );

    // ------------------------------------------------------- variables
    const WRITES: usize = 200;
    let state = state_chain(WRITES);
    let mut state_executor = executor(&state, &registry);
    let state_run = median(1000, || run(&mut state_executor, &none, &normal));
    let reads = expression_chain(WRITES);
    let mut reads_executor = executor(&reads, &registry);
    let reads_run = median(1000, || run(&mut reads_executor, &none, &normal));
    row(
        "200 `set` nodes, each reading and writing a state variable",
        show(state_run),
        &format!("{} per read and write", per(state_run, WRITES as u64)),
    );
    row(
        "200 nodes, each evaluating an expression that reads the previous one",
        show(reads_run),
        &format!("{} per node, for comparison", per(reads_run, WRITES as u64)),
    );

    // ----------------------------------------------------------- traces
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/component-inspection/component_inspection.ovflow.json");
    let text = std::fs::read_to_string(&example).unwrap();
    let components = Workflow::from_json(&text).unwrap();
    let mut components_executor = executor(&components, &registry);
    for (name, trace) in [
        ("minimal", TraceLevel::Minimal),
        ("normal", TraceLevel::Normal),
        ("debug", TraceLevel::Debug),
    ] {
        let options = level(trace);
        let time = median(5000, || run(&mut components_executor, &none, &options));
        row(
            &format!("`component-inspection`: run, trace level {name}"),
            show(time),
            "32 node executions in 10 subgraph runs",
        );
    }
    for (name, trace) in [
        ("minimal", TraceLevel::Minimal),
        ("normal", TraceLevel::Normal),
        ("debug", TraceLevel::Debug),
    ] {
        let mut options = level(trace);
        // Record every iteration, to measure what recording costs.
        options.trace.max_iterations_per_node = N;
        let time = median(300, || run(&mut called_executor, &items, &options));
        row(
            &format!("1000 iterations with a call, every one recorded, level {name}"),
            show(time),
            &format!("{} per iteration", per(time, N as u64)),
        );
    }
    let report = components_executor.run(&none, &normal);
    let events = median(5000, || {
        std::hint::black_box(ov_engine::trace_events(&report));
    });
    row(
        "`component-inspection`: events from a finished report",
        show(events),
        "42 events",
    );

    // ------------------------------------------- validation, projection
    let parse = median(2000, || {
        std::hint::black_box(Workflow::from_json(&text).unwrap());
    });
    row(
        "`component-inspection`: parse the file",
        show(parse),
        "7 nodes, 6 subgraphs",
    );
    let validate = median(2000, || {
        std::hint::black_box(compile(&components, &registry));
    });
    row(
        "`component-inspection`: validate and plan",
        show(validate),
        "",
    );
    let big = chain(1000);
    let validate_big = median(100, || {
        std::hint::black_box(compile(&big, &registry));
    });
    row(
        "1000 nodes in a chain: validate and plan",
        show(validate_big),
        &format!("{} per node", per(validate_big, 1000)),
    );
    let compact = median(5000, || {
        std::hint::black_box(ov_engine::compact(&components));
    });
    row(
        "`component-inspection`: compact projection",
        show(compact),
        "",
    );
    let inspect = median(1000, || {
        std::hint::black_box(ov_engine::inspect(&components, &registry, None).unwrap());
    });
    row(
        "`component-inspection`: `inspect` (compiles, hashes, measures sizes)",
        show(inspect),
        "",
    );
    let compact_big = median(200, || {
        std::hint::black_box(ov_engine::compact(&big));
    });
    row(
        "1000 nodes in a chain: compact projection",
        show(compact_big),
        "",
    );
    let hash = median(2000, || {
        std::hint::black_box(ov_engine::content_hash(&components).unwrap());
    });
    row("`component-inspection`: content hash", show(hash), "");

    // ----------------------------------------------------- transactions
    let patch_text =
        std::fs::read_to_string(example.with_file_name("publish_inspected.ovpatch.json")).unwrap();
    let patch: Patch = serde_json::from_str(&patch_text).unwrap();
    let mut session = Session::new(Arc::new(self::registry()));
    session.open(&example).unwrap();
    let dry = median(1000, || {
        std::hint::black_box(session.check_patch(&patch).unwrap());
    });
    row(
        "`component-inspection`: dry run of a patch of 3 operations",
        show(dry),
        "validation policy `executable`",
    );
    let apply = median(1000, || {
        session.apply_patch(&patch).unwrap();
        session.undo().unwrap();
    });
    row(
        "The same applied and undone",
        show(apply),
        "two changes of the document",
    );
    let state_time = median(1000, || {
        std::hint::black_box(session.state());
    });
    row(
        "`component-inspection`: document snapshot for a frontend",
        show(state_time),
        "compiles the workflow",
    );

    println!("| Measure | Median | |");
    println!("| --- | ---: | --- |");
    for (what, value, note) in rows {
        println!("| {what} | {value} | {note} |");
    }
}
