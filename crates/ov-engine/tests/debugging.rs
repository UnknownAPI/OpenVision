//! Debug execution: breakpoints, pausing and stepping inside one real run,
//! verified through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ov_core::{CancellationToken, NodeId, SubgraphId, Value};
use ov_engine::{
    BreakEvent, BreakWhen, Breakpoint, Budget, DebugCommand, DebugControl, DebugSettings,
    ExecutionReport, NodeStatus, PausePoint, PauseReason, RunOptions, RunStatus, Validity,
    Workflow,
};
use serde_json::json;
use structured::*;

/// `first` records 1, `call` runs `add_two` (whose node is `sum`), `last`
/// records 2. Both records are side effects.
fn traced() -> Workflow {
    workflow(json!({
        "inputs": {"start": {"type": "core.int"}},
        "outputs": {"y": {"type": "core.int", "source": {"node": "last", "port": "x"}}},
        "subgraphs": {"add_two": add_two()},
        "nodes": {
            "first": {"type": "test.record", "type_version": 1,
                      "inputs": {"n": {"const": 1}, "x": {"input": "start"}}},
            "call": {"call": "add_two",
                     "inputs": {"x": {"connection": {"node": "first", "port": "x"}}}},
            "last": {"type": "test.record", "type_version": 1,
                     "inputs": {"n": {"const": 2},
                                "x": {"connection": {"node": "call", "port": "total"}}}}
        }
    }))
}

struct Debugged {
    control: Arc<DebugControl>,
    cancel: CancellationToken,
    log: Log,
    run: thread::JoinHandle<ExecutionReport>,
}

fn debug(
    workflow: &Workflow,
    breakpoints: Vec<Breakpoint>,
    pause_at_start: bool,
    budget: Budget,
) -> Debugged {
    let (registry, log) = registry_with_log();
    let mut executor = executor(workflow, &registry);
    let control = DebugControl::new(breakpoints, pause_at_start);
    let cancel = CancellationToken::new();
    let options = RunOptions {
        cancel: cancel.clone(),
        budget,
        debug: Some(Arc::clone(&control)),
        ..RunOptions::default()
    };
    let inputs = inputs(&[("start", Value::Int(5))]);
    let run = thread::spawn(move || executor.run(&inputs, &options));
    Debugged {
        control,
        cancel,
        log,
        run,
    }
}

/// Waits until the run pauses for the `sequence`th time.
fn paused(control: &DebugControl, sequence: u64) -> PausePoint {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(point) = control.paused().filter(|p| p.sequence == sequence) {
            return point;
        }
        assert!(Instant::now() < deadline, "the run did not pause");
        thread::sleep(Duration::from_millis(2));
    }
}

fn breakpoint(node: &'static str, when: BreakWhen) -> Breakpoint {
    Breakpoint::new(NodeId::from_static(node), when)
}

fn value_of<'a>(point: &'a PausePoint, node: &str, port: &str) -> Option<&'a Value> {
    point
        .values
        .outputs
        .iter()
        .find(|(n, p, _)| n.as_str() == node && p.as_str() == port)
        .map(|(_, _, value)| value)
}

#[test]
fn a_breakpoint_pauses_the_one_real_run_and_shows_the_values_computed_so_far() {
    let wf = traced();
    let d = debug(
        &wf,
        vec![
            breakpoint("call", BreakWhen::Before),
            breakpoint("call", BreakWhen::After),
        ],
        false,
        Budget::default(),
    );
    let before = paused(&d.control, 1);
    assert_eq!(before.node.as_str(), "call");
    assert_eq!(before.when, BreakWhen::Before);
    assert_eq!(before.reason, PauseReason::Breakpoint);
    assert!(before.frames.is_empty() && before.subgraph().is_none());
    assert!(matches!(
        value_of(&before, "first", "x"),
        Some(Value::Int(5))
    ));
    assert!(value_of(&before, "call", "total").is_none(), "not run yet");
    // The node before it has executed exactly once; the one after not yet.
    assert_eq!(d.log.lock().unwrap().clone(), ["1"]);

    assert!(d.control.command(DebugCommand::Continue));
    let after = paused(&d.control, 2);
    assert_eq!(after.when, BreakWhen::After);
    assert!(matches!(
        value_of(&after, "call", "total"),
        Some(Value::Int(7))
    ));
    assert_eq!(d.log.lock().unwrap().clone(), ["1"]);

    assert!(d.control.command(DebugCommand::Continue));
    let report = d.run.join().unwrap();
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(int(&report, "y"), 7);
    // Every side effect happened once: nothing was re-run for the debugger.
    assert_eq!(d.log.lock().unwrap().clone(), ["1", "2"]);
    assert!(d.control.paused().is_none());
}

#[test]
fn stepping_over_into_and_out_of_a_subgraph_moves_forward_through_the_run() {
    let wf = traced();
    let d = debug(&wf, Vec::new(), true, Budget::default());
    let start = paused(&d.control, 1);
    assert_eq!(
        (start.node.as_str(), start.reason),
        ("first", PauseReason::Pause)
    );
    assert!(d.control.command(DebugCommand::StepOver));

    let over = paused(&d.control, 2);
    assert_eq!(
        (over.node.as_str(), over.reason),
        ("call", PauseReason::Step)
    );
    assert!(d.control.command(DebugCommand::StepInto));

    let inside = paused(&d.control, 3);
    assert_eq!(inside.node.as_str(), "sum");
    assert_eq!(inside.frames.len(), 1);
    assert_eq!(inside.frames[0].node.as_str(), "call");
    assert_eq!(inside.subgraph(), Some(&SubgraphId::from_static("add_two")));
    assert!(d.control.command(DebugCommand::StepOut));

    let out = paused(&d.control, 4);
    assert_eq!(out.node.as_str(), "last");
    assert!(out.frames.is_empty());
    assert!(matches!(
        value_of(&out, "call", "total"),
        Some(Value::Int(7))
    ));
    // Stepping out of the outermost graph runs to the end.
    assert!(d.control.command(DebugCommand::StepOut));
    let report = d.run.join().unwrap();
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(d.log.lock().unwrap().clone(), ["1", "2"]);
    // A step or continue applies only while paused; pause always does.
    // Checked once the run has ended: while it runs, it may already have
    // reached its next pause.
    assert!(!d.control.command(DebugCommand::StepOver));
    assert!(!d.control.command(DebugCommand::Continue));
    assert!(d.control.command(DebugCommand::Pause));
}

#[test]
fn step_over_runs_a_subgraph_without_pausing_inside_it_and_breakpoints_hold_in_subgraphs() {
    let wf = traced();
    let inner = Breakpoint::new(NodeId::from_static("sum"), BreakWhen::After)
        .within(SubgraphId::from_static("add_two"));
    let d = debug(&wf, vec![inner], true, Budget::default());
    paused(&d.control, 1);
    assert!(d.control.command(DebugCommand::StepOver));
    paused(&d.control, 2);
    // Stepping over `call` still stops at the breakpoint inside it.
    assert!(d.control.command(DebugCommand::StepOver));
    let hit = paused(&d.control, 3);
    assert_eq!(
        (hit.node.as_str(), hit.when, hit.reason),
        ("sum", BreakWhen::After, PauseReason::Breakpoint)
    );
    assert!(matches!(value_of(&hit, "sum", "sum"), Some(Value::Int(7))));
    // Breakpoints change while paused; without any, the run goes to its end.
    d.control.set_breakpoints(Vec::new());
    assert!(d.control.breakpoints().is_empty());
    assert!(d.control.command(DebugCommand::Continue));
    assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
}

#[test]
fn cancelling_a_paused_run_ends_it_invalid_without_running_the_paused_node() {
    let wf = traced();
    let d = debug(
        &wf,
        vec![breakpoint("last", BreakWhen::Before)],
        false,
        Budget::default(),
    );
    paused(&d.control, 1);
    d.cancel.cancel();
    let report = d.run.join().unwrap();
    assert_eq!(report.status, RunStatus::Cancelled);
    assert!(matches!(
        report.outputs[&ov_core::InterfaceId::from_static("y")].validity,
        Validity::Invalid { .. }
    ));
    assert_ne!(node_report(&report, "last").status, NodeStatus::Ok);
    assert_eq!(d.log.lock().unwrap().clone(), ["1"]);
    assert!(d.control.paused().is_none());
}

#[test]
fn time_spent_paused_does_not_count_against_the_budget_or_the_durations() {
    let wf = traced();
    let budget = Budget {
        max_duration: Some(Duration::from_millis(500)),
        ..Budget::default()
    };
    let d = debug(&wf, Vec::new(), true, budget);
    paused(&d.control, 1);
    assert!(d.control.command(DebugCommand::StepInto));
    paused(&d.control, 2);
    assert!(d.control.command(DebugCommand::StepInto));
    paused(&d.control, 3);
    thread::sleep(Duration::from_millis(700));
    assert!(d.control.command(DebugCommand::Continue));
    let report = d.run.join().unwrap();
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(report.total_duration < Duration::from_millis(500));
    assert!(node_report(&report, "call").duration < Duration::from_millis(500));
}

#[test]
fn a_pause_asked_for_while_running_stops_before_the_next_node() {
    let wf = traced();
    let d = debug(
        &wf,
        vec![breakpoint("first", BreakWhen::After)],
        false,
        Budget::default(),
    );
    paused(&d.control, 1);
    // Pause while paused changes nothing; a continue then a pause stops at
    // the next node.
    assert!(d.control.command(DebugCommand::Pause));
    assert!(d.control.command(DebugCommand::Continue));
    // The run may already be past `call` by the time the pause is asked;
    // whatever it stops at, it stops before a node.
    let report = if d.control.command(DebugCommand::Pause) {
        let deadline = Instant::now() + Duration::from_millis(200);
        while d.control.paused().is_none() && !d.run.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        if let Some(point) = d.control.paused() {
            assert_eq!(point.when, BreakWhen::Before);
            assert_eq!(point.reason, PauseReason::Pause);
            d.control.command(DebugCommand::Continue);
        }
        d.run.join().unwrap()
    } else {
        d.run.join().unwrap()
    };
    assert_eq!(report.status, RunStatus::Completed);
}

#[test]
fn a_pause_inside_a_subgraph_shows_its_local_variables_and_iteration() {
    let wf = workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "subgraphs": {"body": {
            "inputs": {"item": {"type": "core.int"}},
            "variables": {
                "k": {"type": "core.int", "scope": "constant", "value": 3},
                "next": {"type": "core.int", "scope": "execution", "source": {"expression": "@item + k"}}
            },
            "nodes": {"sum": {"type": "test.add", "type_version": 1,
                              "inputs": {"a": {"input": "item"}, "b": {"variable": "next"}}}}
        }},
        "nodes": {"each": {"for_each": {"body": "body", "item": "item", "max_iterations": 10},
                           "inputs": {"items": {"input": "values"}}}}
    }));
    let (registry, _log) = registry_with_log();
    let mut executor = executor(&wf, &registry);
    let control = DebugControl::new(
        [
            Breakpoint::new(NodeId::from_static("sum"), BreakWhen::After)
                .within(SubgraphId::from_static("body")),
        ],
        false,
    );
    let options = RunOptions {
        debug: Some(Arc::clone(&control)),
        ..RunOptions::default()
    };
    let inputs = inputs(&[("values", ints(&[10, 20]))]);
    let run = thread::spawn(move || executor.run(&inputs, &options));
    let first = paused(&control, 1);
    assert_eq!(first.frames.len(), 1);
    assert_eq!(first.frames[0].node.as_str(), "each");
    let variable = |point: &PausePoint, id: &str| {
        point
            .values
            .variables
            .iter()
            .find(|(v, _)| v.as_str() == id)
            .map(|(_, value)| value.clone())
    };
    // Constants are part of the file, not of the run: only values computed
    // in this run of the subgraph are listed.
    assert!(matches!(variable(&first, "next"), Some(Value::Int(13))));
    assert!(matches!(
        value_of(&first, "sum", "sum"),
        Some(Value::Int(23))
    ));
    assert!(control.command(DebugCommand::Continue));
    let second = paused(&control, 2);
    assert_ne!(first.frames[0].iteration, second.frames[0].iteration);
    assert!(matches!(variable(&second, "next"), Some(Value::Int(23))));
    assert!(control.command(DebugCommand::Continue));
    assert_eq!(
        run.join().unwrap().status,
        RunStatus::Completed,
        "the loop ends"
    );
}

#[test]
fn running_to_a_node_inside_a_subgraph_pauses_there_once_with_the_callers_values() {
    let wf = traced();
    let d = debug(&wf, Vec::new(), true, Budget::default());
    paused(&d.control, 1);
    // From the first pause, on to `sum` inside the call.
    d.control.run_to(
        Breakpoint::new(NodeId::from_static("sum"), BreakWhen::After)
            .within(SubgraphId::from_static("add_two")),
    );
    let there = paused(&d.control, 2);
    assert_eq!(
        (there.node.as_str(), there.when, there.reason),
        ("sum", BreakWhen::After, PauseReason::RunTo)
    );
    assert!(matches!(
        value_of(&there, "sum", "sum"),
        Some(Value::Int(7))
    ));
    // The graph around: `first` has run and recorded once; `last` has not.
    assert_eq!(there.around.len(), 1);
    let outer = &there.around[0].outputs;
    assert!(
        outer.iter().any(|(n, p, v)| n.as_str() == "first"
            && p.as_str() == "x"
            && matches!(v, Value::Int(5)))
    );
    assert!(!outer.iter().any(|(n, _, _)| n.as_str() == "last"));
    assert_eq!(d.log.lock().unwrap().clone(), ["1"]);
    // The target is gone once reached: continuing runs to the end, and
    // every side effect happened once.
    assert!(d.control.command(DebugCommand::Continue));
    assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
    assert_eq!(d.log.lock().unwrap().clone(), ["1", "2"]);
}

#[test]
fn a_breakpoint_before_the_node_run_to_pauses_first_and_ends_the_run_to() {
    let wf = traced();
    let d = debug(
        &wf,
        vec![breakpoint("call", BreakWhen::Before)],
        true,
        Budget::default(),
    );
    paused(&d.control, 1);
    d.control.run_to(breakpoint("last", BreakWhen::Before));
    let hit = paused(&d.control, 2);
    assert_eq!(
        (hit.node.as_str(), hit.reason),
        ("call", PauseReason::Breakpoint)
    );
    // The run to `last` ended with that pause: no further pause.
    d.control.set_breakpoints(Vec::new());
    assert!(d.control.command(DebugCommand::Continue));
    let report = d.run.join().unwrap();
    assert_eq!(report.status, RunStatus::Completed);
    assert!(d.control.paused().is_none());
    assert_eq!(d.log.lock().unwrap().clone(), ["1", "2"]);
}

#[test]
fn a_pause_in_a_loop_inside_a_function_shows_both_callers_and_repeats_no_side_effect() {
    let wf = workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "subgraphs": {
            "body": {
                "inputs": {"item": {"type": "core.int"}},
                "nodes": {"rec": {"type": "test.record", "type_version": 1,
                                  "inputs": {"n": {"const": 4}, "x": {"input": "item"}}}}
            },
            "outer_fn": {
                "inputs": {"items": {"type": {"type": "core.list", "args": ["core.int"]}}},
                "nodes": {
                    "pre": {"type": "test.record", "type_version": 1,
                            "inputs": {"n": {"const": 3}, "x": {"const": 7}}},
                    "each": {"for_each": {"body": "body", "item": "item", "max_iterations": 10},
                             "inputs": {"items": {"input": "items"}},
                             "after": ["pre"]}
                }
            }
        },
        "nodes": {
            "first": {"type": "test.record", "type_version": 1,
                      "inputs": {"n": {"const": 1}, "x": {"const": 5}}},
            "call": {"call": "outer_fn", "inputs": {"items": {"input": "values"}},
                     "after": ["first"]}
        }
    }));
    let (registry, log) = registry_with_log();
    let mut executor = executor(&wf, &registry);
    let control = DebugControl::new(
        [
            Breakpoint::new(NodeId::from_static("rec"), BreakWhen::After)
                .within(SubgraphId::from_static("body")),
        ],
        false,
    );
    let options = RunOptions {
        debug: Some(Arc::clone(&control)),
        ..RunOptions::default()
    };
    let inputs = inputs(&[("values", ints(&[10, 20]))]);
    let run = thread::spawn(move || executor.run(&inputs, &options));
    let has = |values: &ov_engine::FrameValues, node: &str, expected: i64| {
        values.outputs.iter().any(|(n, p, v)| {
            n.as_str() == node && p.as_str() == "x" && matches!(v, Value::Int(x) if *x == expected)
        })
    };

    let first = paused(&control, 1);
    assert_eq!(
        first
            .frames
            .iter()
            .map(|f| f.node.as_str())
            .collect::<Vec<_>>(),
        ["call", "each"]
    );
    // One graph around per frame, outermost first, as far as each had run.
    assert_eq!(first.around.len(), 2);
    assert!(has(&first.around[0], "first", 5));
    assert!(
        !first.around[0]
            .outputs
            .iter()
            .any(|(n, _, _)| n.as_str() == "call")
    );
    assert!(has(&first.around[1], "pre", 7));
    assert!(matches!(value_of(&first, "rec", "x"), Some(Value::Int(10))));
    assert_eq!(log.lock().unwrap().clone(), ["1", "3", "4"]);

    assert!(control.command(DebugCommand::Continue));
    let second = paused(&control, 2);
    assert!(matches!(
        value_of(&second, "rec", "x"),
        Some(Value::Int(20))
    ));
    assert_eq!(second.around.len(), 2);
    assert!(control.command(DebugCommand::Continue));
    assert_eq!(run.join().unwrap().status, RunStatus::Completed);
    // Inspecting the pauses ran nothing again: every record happened once.
    assert_eq!(log.lock().unwrap().clone(), ["1", "3", "4", "4"]);
}

/// The same with conditions, events and watches.
fn debug_with(workflow: &Workflow, settings: DebugSettings, start: i64) -> Debugged {
    let (registry, log) = registry_with_log();
    let mut executor = executor(workflow, &registry);
    let control = DebugControl::with(settings, Arc::new(registry)).unwrap();
    let cancel = CancellationToken::new();
    let options = RunOptions {
        cancel: cancel.clone(),
        debug: Some(Arc::clone(&control)),
        ..RunOptions::default()
    };
    let inputs = inputs(&[("start", Value::Int(start))]);
    let run = thread::spawn(move || executor.run(&inputs, &options));
    Debugged {
        control,
        cancel,
        log,
        run,
    }
}

#[test]
fn a_condition_decides_whether_a_breakpoint_pauses() {
    let wf = traced();
    let at = |condition: &str| DebugSettings {
        breakpoints: vec![breakpoint("call", BreakWhen::After).only_if(condition)],
        ..DebugSettings::default()
    };
    // It does not hold: the run never pauses.
    let d = debug_with(&wf, at("$call.total > 100"), 5);
    assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
    assert!(d.control.paused().is_none());
    // It reads outputs and inputs of this graph.
    let d = debug_with(&wf, at("$call.total > @start and @start == 5"), 5);
    let point = paused(&d.control, 1);
    assert_eq!(point.reason, PauseReason::Breakpoint);
    assert_eq!(point.problem, None);
    d.control.command(DebugCommand::Continue);
    d.run.join().unwrap();
    // One that cannot be evaluated pauses and says why.
    for (text, why) in [("$last.x > 1", "last"), ("$call.total", "core.int")] {
        let d = debug_with(&wf, at(text), 5);
        let problem = paused(&d.control, 1).problem.unwrap();
        assert!(problem.contains(text) && problem.contains(why), "{problem}");
        d.control.command(DebugCommand::Continue);
        assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
    }
    // One that is no expression is refused before the run.
    let (registry, _) = registry_with_log();
    let refused = DebugControl::with(at("1 +"), Arc::new(registry)).unwrap_err();
    assert!(refused.contains("call"), "{refused}");
}

#[test]
fn watches_show_values_here_or_in_the_graphs_around_and_change_nothing() {
    let wf = traced();
    let within = SubgraphId::from_static("add_two");
    let settings = DebugSettings {
        breakpoints: vec![breakpoint("sum", BreakWhen::After).within(within)],
        watches: vec![
            "$sum.sum * 2".into(),
            "$first.x".into(),
            "$nowhere.x".into(),
        ],
        ..DebugSettings::default()
    };
    let d = debug_with(&wf, settings, 5);
    let point = paused(&d.control, 1);
    let seen: Vec<_> = (point.watches.iter())
        .map(|w| (w.depth, w.value.as_ref().ok().map(ToString::to_string)))
        .collect();
    // `$first.x` is a value of the graph that calls this one.
    assert!(
        matches!(point.watches[0].value, Ok(Value::Int(14))),
        "{seen:?}"
    );
    assert!(
        matches!(point.watches[1].value, Ok(Value::Int(5))),
        "{seen:?}"
    );
    assert_eq!((point.watches[0].depth, point.watches[1].depth), (1, 0));
    assert!(
        point.watches[2]
            .value
            .as_ref()
            .unwrap_err()
            .contains("nowhere")
    );
    // Others can be asked for while it waits.
    let asked = d.control.evaluate("$sum.sum + 1").unwrap();
    assert!(matches!(asked.value, Ok(Value::Int(8))));
    d.control.set_watches(vec!["$sum.sum > 3".into()]).unwrap();
    let again = d.control.paused().unwrap();
    assert!(matches!(again.watches[0].value, Ok(Value::Bool(true))));
    assert!(d.control.set_watches(vec!["(".into()]).is_err());
    let many = vec!["1".to_owned(); ov_engine::MAX_WATCHES + 1];
    assert!(d.control.set_watches(many).is_err());
    d.control.command(DebugCommand::Continue);
    assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
    assert_eq!(d.log.lock().unwrap().clone(), ["1", "2"]);
}

#[test]
fn a_run_can_pause_where_anything_fails_or_the_part_is_rejected() {
    // `positive` refuses negative numbers.
    let wf = workflow(json!({
        "inputs": {"start": {"type": "core.int"}},
        "outputs": {"good": {"type": "core.bool", "source": {"node": "check", "port": "yes"}}},
        "nodes": {
            "check": {"type": "test.at_least", "type_version": 1,
                      "inputs": {"a": {"input": "start"}, "b": {"const": 0}}},
            "positive": {"type": "test.positive", "type_version": 1,
                         "inputs": {"x": {"input": "start"}}}
        }
    }));
    let anything = || DebugSettings {
        events: [BreakEvent::Failure, BreakEvent::Rejection].into(),
        ..DebugSettings::default()
    };
    let d = debug_with(&wf, anything(), -3);
    let mut seen = Vec::new();
    for n in 1..=2 {
        let point = paused(&d.control, n);
        assert_eq!(point.error.is_some(), point.reason == PauseReason::Failure);
        seen.push((point.node.to_string(), point.reason));
        d.control.command(DebugCommand::Continue);
    }
    assert_eq!(
        seen,
        [
            ("check".to_owned(), PauseReason::Rejection),
            ("positive".to_owned(), PauseReason::Failure)
        ]
    );
    assert_eq!(d.run.join().unwrap().status, RunStatus::Failed);
    // A good part pauses nowhere.
    let d = debug_with(&wf, anything(), 4);
    assert_eq!(d.run.join().unwrap().status, RunStatus::Completed);
    // Without the settings a failure does not pause, as before.
    let d = debug_with(&wf, DebugSettings::default(), -3);
    assert_eq!(d.run.join().unwrap().status, RunStatus::Failed);
}

#[test]
fn a_breakpoint_can_name_the_iteration() {
    let wf = workflow(json!({
        "inputs": {"values": {"type": {"type": "core.list", "args": ["core.int"]}}},
        "subgraphs": {"body": {
            "inputs": {"item": {"type": "core.int"}},
            "nodes": {"sum": {"type": "test.add", "type_version": 1,
                              "inputs": {"a": {"input": "item"}, "b": {"const": 1}}}}
        }},
        "nodes": {"each": {"for_each": {"body": "body", "item": "item", "max_iterations": 1000},
                           "inputs": {"items": {"input": "values"}}}}
    }));
    let (registry, _) = registry_with_log();
    let mut executor = executor(&wf, &registry);
    let at = breakpoint("sum", BreakWhen::After)
        .within(SubgraphId::from_static("body"))
        .at_iteration(700);
    let control = DebugControl::new([at], false);
    let options = RunOptions {
        debug: Some(Arc::clone(&control)),
        ..RunOptions::default()
    };
    let values: Vec<i64> = (0..1000).collect();
    let inputs = inputs(&[("values", ints(&values))]);
    let run = thread::spawn(move || executor.run(&inputs, &options));
    let point = paused(&control, 1);
    assert_eq!(point.frames[0].iteration, Some(700));
    assert!(matches!(
        value_of(&point, "sum", "sum"),
        Some(Value::Int(701))
    ));
    control.command(DebugCommand::Continue);
    assert_eq!(run.join().unwrap().status, RunStatus::Completed);
    assert!(control.paused().is_none());
}
