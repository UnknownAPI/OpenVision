//! Optimizations from outside, on drawn plates whose best settings are known
//! without running anything.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use ov_core::{CancellationToken, Registry};
use ov_data::{DataExtension, Dataset, RunHost, Watch, unwatched};
use ov_eval::{EvalExtension, Study};
use ov_optimize::{
    Definition, Ended, Optimization, OptimizationStatus, OptimizeExtension, Trial, TrialStatus,
};
use serde_json::{Value, json};

struct Bench {
    _folder: Folder,
    data: Dataset,
    workflow: PathBuf,
}

fn bench() -> Bench {
    let folder = folder();
    let data = plates(&folder.0);
    let workflow = workflow(&folder.0);
    Bench {
        _folder: folder,
        data,
        workflow,
    }
}

impl Bench {
    fn try_create(&self, asked: &Value) -> ov_data::Result<Optimization> {
        let definition: Definition = serde_json::from_value(asked.clone()).unwrap();
        let host = RunHost::default();
        unwatched(|w| Optimization::create(&self.data, definition, Path::new("."), &host, &me(), w))
    }

    fn create(&self, asked: &Value) -> Optimization {
        self.try_create(asked).unwrap()
    }

    fn refused(&self, change: impl FnOnce(&mut Value)) -> String {
        let mut asked = asked(&self.workflow);
        change(&mut asked);
        let e = self.try_create(&asked).unwrap_err();
        format!("{}: {}", e.code, e.message)
    }

    fn run(&mut self, o: &Optimization) -> Ended {
        let host = RunHost::default();
        let state = unwatched(|w| o.run(&mut self.data, &host, &me(), w)).unwrap();
        state.ended.unwrap()
    }
}

fn level(t: &Trial) -> i64 {
    match &t.settings["level"] {
        Some(ov_core::Literal::Int(v)) => *v,
        other => panic!("{other:?}"),
    }
}

fn value(t: &Trial) -> f64 {
    t.objectives[0].value.unwrap()
}

#[test]
fn a_search_finds_what_separates_and_leaves_the_workflow_alone() {
    let mut b = bench();
    let before = std::fs::read(&b.workflow).unwrap();
    let o = b.create(&asked(&b.workflow));
    assert_eq!(o.id(), "o0001");
    assert_eq!(o.status().unwrap(), OptimizationStatus::Draft);
    assert_eq!(b.run(&o), Ended::Trials);
    let trials = o.trials().unwrap();
    assert_eq!(trials.len(), 16);
    // The first is what there is: at 30 all dust is a scratch.
    assert!(trials[0].baseline && level(&trials[0]) == 30);
    assert_eq!(value(&trials[0]), 1.0);
    // No setting twice, and each number is what the gray values say.
    for (i, t) in trials.iter().enumerate() {
        assert_eq!(t.status, TrialStatus::Completed, "{t:?}");
        assert!(trials[..i].iter().all(|p| p.settings != t.settings));
        let rejected = (0..10).filter(|k| 40 + 4 * k > level(t)).count();
        let missed = (0..10).filter(|k| 102 + 4 * k <= level(t)).count();
        assert!((value(t) - rejected as f64 / 10.0).abs() < 1e-12, "{t:?}");
        assert_eq!(t.usable(), missed == 0, "{t:?}");
        assert_eq!(t.violation > 0.0, missed > 0);
    }
    let best = trials.iter().filter(|t| t.usable()).map(value);
    assert_eq!(best.fold(1.0, f64::min), 0.0);
    assert_eq!(std::fs::read(&b.workflow).unwrap(), before);
    // Each trial keeps its samples like any study, which are not listed as
    // studies of the dataset.
    assert_eq!(o.study(2).unwrap().record().samples, u64::from(VAL));
    assert!(Study::list(&b.data).unwrap().0.is_empty());
    let draft = b.data.draft();
    let uses = &draft.header().partition("val").unwrap().uses;
    assert!(uses.iter().any(|u| u.detail.contains("o0001")));

    let analysis = unwatched(|w| o.analyse(&b.data, w)).unwrap();
    let best = analysis.best[0].trial;
    assert!((76..=101).contains(&level(&o.trial(best).unwrap())));
    let codes: Vec<&str> = analysis.findings.iter().map(|f| f.code.as_str()).collect();
    for code in [
        "chosen-by-the-same-samples",
        "few-samples",
        "better-than-before",
    ] {
        assert!(codes.contains(&code), "{codes:?}");
    }
}

#[test]
fn what_is_locked_is_never_searched_with() {
    let b = bench();
    let locked = b.refused(|a| a["evaluation"]["query"]["condition"]["partition"] = json!("test"));
    assert!(locked.starts_with("partition-locked"), "{locked}");
    let all = b.refused(|a| a["evaluation"]["query"] = json!({}));
    assert!(all.starts_with("partition-locked"), "{all}");
    assert!(Optimization::list(&b.data).is_empty());
}

#[test]
fn a_stopped_search_goes_on_as_if_it_had_not_been() {
    let mut b = bench();
    let whole = b.create(&asked(&b.workflow));
    b.run(&whole);
    let parts = b.create(&asked(&b.workflow));
    // Stopped after every few trials.
    let mut stops = 0;
    loop {
        let cancel = CancellationToken::new();
        let done = parts.trials().unwrap().len() as u64;
        let watch = Watch {
            cancel: &cancel,
            progress: &|n, _| {
                if n >= done + 5 {
                    cancel.cancel();
                }
            },
        };
        match parts.run(&mut b.data, &RunHost::default(), &me(), &watch) {
            Ok(_) => break,
            Err(e) => assert_eq!(e.code, "cancelled"),
        }
        assert_eq!(parts.status().unwrap(), OptimizationStatus::Stopped);
        stops += 1;
    }
    assert!(stops >= 2);
    let settings = |o: &Optimization| -> Vec<_> {
        (o.trials().unwrap().into_iter())
            .map(|t| (t.settings, t.violation, t.seed))
            .collect()
    };
    assert_eq!(settings(&whole), settings(&parts));
    // More budget is written down and used.
    parts.extend(4, 0.0, &me()).unwrap();
    assert_eq!(parts.status().unwrap(), OptimizationStatus::Stopped);
    b.run(&parts);
    assert_eq!(parts.trials().unwrap().len(), 20);
    assert_eq!(parts.definition().budget.trials, 16);

    // Another workflow is another search.
    parts.extend(4, 0.0, &me()).unwrap();
    let text = std::fs::read_to_string(&b.workflow).unwrap();
    std::fs::write(&b.workflow, text.replace("\"const\": 0", "\"const\": 2")).unwrap();
    let host = RunHost::default();
    let e = unwatched(|w| parts.run(&mut b.data, &host, &me(), w)).unwrap_err();
    assert_eq!(e.code, "optimization-changed", "{e}");
}

#[test]
fn trials_without_a_result_stay_with_their_reason() {
    let mut b = bench();
    let mut a = asked(&b.workflow);
    a["budget"] = json!({"trials": 3, "trial_seconds": 1e-9});
    let o = b.create(&a);
    b.run(&o);
    for t in o.trials().unwrap() {
        assert_eq!(t.status, TrialStatus::TimedOut);
        assert_eq!(t.reason.unwrap().code, "timed-out");
    }
    // A count below 0 is refused by the workflow before anything runs.
    let mut a = asked(&b.workflow);
    a["parameters"] = json!([
        {"id": "offset", "at": {"is": "input", "input": "level"}, "values": {"are": "integer", "minimum": 70, "maximum": 73}},
        {"id": "most", "at": {"is": "constant", "node": "blobs", "input": "max_count"}, "values": {"are": "computed", "expression": "offset - 72"}},
    ]);
    a["search"] = json!({"strategy": "openvision.search.grid"});
    let o = b.create(&a);
    assert_eq!(b.run(&o), Ended::Exhausted);
    let trials = o.trials().unwrap();
    // What there is, and four levels.
    assert_eq!(trials.len(), 5);
    let rejected: Vec<_> = trials
        .iter()
        .filter(|t| t.status == TrialStatus::Rejected)
        .collect();
    assert_eq!(rejected.len(), 2, "{trials:?}");
    for t in rejected {
        assert!(!t.usable() && t.objectives.is_empty() && t.reason.is_some());
    }
    let analysis = unwatched(|w| o.analyse(&b.data, w)).unwrap();
    assert_eq!(analysis.trials["rejected"], 2);
    assert!(
        analysis
            .findings
            .iter()
            .any(|f| f.code == "trials-without-result")
    );
}

#[test]
fn parameters_are_typed_and_rules_keep_combinations_out() {
    let mut b = bench();
    let wrong = |change: &dyn Fn(&mut Value), says: &str| {
        let found = b.refused(change);
        assert!(found.contains(says), "`{found}` does not say `{says}`");
    };
    let p = |v: Value| move |a: &mut Value| a["parameters"][0]["values"] = v.clone();
    wrong(
        &p(json!({"are": "number", "minimum": 20.5, "maximum": 40.5})),
        "cannot be 20.5",
    );
    wrong(
        &p(json!({"are": "integer", "minimum": 20, "maximum": 20})),
        "below its maximum",
    );
    wrong(
        &p(json!({"are": "choice", "values": [20, "high"]})),
        "cannot be \"high\"",
    );
    wrong(
        &p(json!({"are": "integer", "minimum": 0, "maximum": 20, "logarithmic": true})),
        "above 0",
    );
    wrong(
        &|a| a["parameters"][0]["at"]["input"] = json!("image"),
        "cannot be",
    );
    wrong(
        &|a| a["parameters"][0]["at"]["input"] = json!("nothing"),
        "no input `nothing`",
    );
    wrong(&|a| a["rules"] = json!(["level + 1"]), "level + 1");
    wrong(
        &|a| a["rules"] = json!(["level < size"]),
        "no parameter `size`",
    );
    wrong(&|a| a["objectives"] = json!([]), "at least one objective");
    wrong(
        &|a| a["search"] = json!({"strategy": "nobody.knows"}),
        "unknown-strategy",
    );
    wrong(
        &|a| {
            a["parameters"][0]["at"] =
                json!({"is": "constant", "node": "mask", "input": "threshold"})
        },
        "computed, not a constant",
    );
    wrong(
        &|a| {
            a["parameters"][0]["at"] =
                json!({"is": "constant", "node": "blobs", "input": "max_count"});
            a["parameters"][0]["values"] = json!({"are": "integer", "minimum": -3, "maximum": 5});
        },
        "outside what the node takes",
    );

    let mut a = asked(&b.workflow);
    a["parameters"] = json!([
        {"id": "strict", "at": {"is": "constant", "node": "blobs", "input": "max_count"}, "values": {"are": "choice", "values": [0, 3]}},
        {"id": "level", "at": {"is": "input", "input": "level"}, "values": {"are": "integer", "minimum": 20, "maximum": 80, "step": 10}, "when": "strict == 3"},
    ]);
    a["rules"] = json!(["level % 20 == 10"]);
    a["search"] = json!({"strategy": "openvision.search.random"});
    let o = b.create(&a);
    assert_eq!(b.run(&o), Ended::Exhausted);
    let trials = o.trials().unwrap();
    // `strict` at 0 is what there is; at 3 the levels 30, 50 and 70.
    let mut seen: Vec<_> = trials[1..].iter().map(level).collect();
    seen.sort_unstable();
    assert_eq!(seen, [30, 50, 70], "{trials:?}");
}

#[test]
fn a_choice_is_a_patch_and_the_final_test_is_apart() {
    let mut b = bench();
    let mut a = asked(&b.workflow);
    a["parameters"][0]["values"] =
        json!({"are": "integer", "minimum": 80, "maximum": 100, "step": 10});
    a["parameters"].as_array_mut().unwrap().push(json!(
        {"id": "most", "at": {"is": "constant", "node": "blobs", "input": "max_count"}, "values": {"are": "choice", "values": [0, 3]}}
    ));
    a["search"] = json!({"strategy": "openvision.search.grid"});
    let o = b.create(&a);
    b.run(&o);
    let trials = o.trials().unwrap();
    let chosen = trials.iter().find(|t| !t.baseline && t.usable()).unwrap();
    let query =
        serde_json::from_value(json!({"condition": {"is": "partition", "partition": "test"}}));
    let query: ov_data::Query = query.unwrap();
    let host = RunHost::default();
    let last = |o: &Optimization, d: &Dataset| {
        unwatched(|w| o.final_study(d, chosen.number, query.clone(), None, &host, &me(), w))
    };
    assert_eq!(last(&o, &b.data).unwrap_err().code, "trial-not-chosen");
    assert!(o.select(&b.data, chosen.number, " ", &me()).is_err());
    let (selection, patch) = o.select(&b.data, chosen.number, "no dust", &me()).unwrap();
    assert!(!selection.warnings.is_empty());

    // Applied by whoever decides, it is the trial's workflow.
    let text = std::fs::read_to_string(&b.workflow).unwrap();
    let mut session = ov_session::Session::new(registry());
    session.open(&b.workflow).unwrap();
    session.apply_patch(&patch).unwrap();
    let changed = session.workflow();
    let level = changed.inputs.get("level").unwrap().default.clone();
    assert_eq!(Some(level), Some(chosen.settings["level"].clone()));
    assert_eq!(std::fs::read_to_string(&b.workflow).unwrap(), text);

    let mut study = last(&o, &b.data).unwrap();
    let summary = unwatched(|w| study.run(&b.data, &host, w)).unwrap();
    assert_eq!(study.record().samples, u64::from(TEST));
    assert_eq!(
        summary.levels[0]
            .metric("acceptance.false_rejection")
            .unwrap()
            .value
            .value(),
        Some(0.0)
    );
    let state = o.state().unwrap();
    assert_eq!((state.finals.len(), state.finals[0].seen_before), (1, 0));
    assert!(state.notes.is_empty());
    // Who goes on searching now knows the result.
    o.extend(1, 0.0, &me()).unwrap();
    b.run(&o);
    let notes = o.state().unwrap().notes;
    assert!(
        notes.len() == 1 && notes[0].contains("no longer independent"),
        "{notes:?}"
    );
}

#[test]
fn one_program_at_a_time_and_another_can_stop_it() {
    let mut b = bench();
    let mut a = asked(&b.workflow);
    a["budget"] = json!({"trials": 200, "concurrent": 3});
    a["search"] = json!({"strategy": "openvision.search.random"});
    let o = b.create(&a);
    let other = o.clone();
    let root = b.data.root().to_path_buf();
    let stopper = std::thread::spawn(move || {
        while other.trials().unwrap_or_default().len() < 6 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut data = Dataset::open(&root, registry()).unwrap();
        let host = RunHost::default();
        let busy = unwatched(|w| other.run(&mut data, &host, &me(), w)).unwrap_err();
        assert_eq!(busy.code, "optimization-busy");
        other.stop().unwrap();
    });
    let host = RunHost::default();
    let ended = unwatched(|w| o.run(&mut b.data, &host, &me(), w));
    stopper.join().unwrap();
    assert_eq!(ended.unwrap_err().code, "cancelled");
    assert_eq!(o.status().unwrap(), OptimizationStatus::Stopped);
    assert!(o.trials().unwrap().len() < 200);
}

/// The registry with the example extension, which knows `ov-core` alone.
fn extended() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    for e in [
        &ov_std::StdExtension as &dyn ov_core::Extension,
        &DataExtension,
        &EvalExtension,
        &OptimizeExtension,
        &ov_ext_example::ExampleExtension,
        &ov_ext_example::ExampleDataExtension,
    ] {
        registry.load(e).unwrap();
    }
    Arc::new(registry)
}

/// An extension brings the search and the objective.
#[test]
fn an_extension_searches_for_its_own_objective() {
    let mut b = bench();
    let root = b.data.root().to_path_buf();
    b.data = Dataset::open(&root, extended()).unwrap();
    let mut a = asked(&b.workflow);
    a["evaluation"]["options"] = json!({"contributed": [
        {"metric": "example.metric.cost", "parameters": {"missed": 50.0, "wrong": 1.0}},
    ]});
    a["objectives"] = json!([{"metric": "example.metric.cost.per_part", "aim": "lowest"}]);
    a["requirements"] = json!([]);
    a["search"] = json!({"strategy": "example.search.bisect"});
    a["budget"] = json!({"trials": 12});
    let o = b.create(&a);
    b.run(&o);
    let trials = o.trials().unwrap();
    let unit = trials[0].objectives[0].unit.as_deref();
    assert_eq!(unit, Some("EUR"));
    // 10 of 20 parts: the good class missed (50) and a wrong one said (1).
    assert!((value(&trials[0]) - 25.5).abs() < 1e-9, "{:?}", trials[0]);
    assert_eq!(
        trials[1..3].iter().map(level).collect::<Vec<_>>(),
        [20, 220]
    );
    let best = trials.iter().map(value).fold(f64::INFINITY, f64::min);
    assert_eq!(
        best,
        0.0,
        "{:?}",
        trials
            .iter()
            .map(|t| (level(t), value(t)))
            .collect::<Vec<_>>()
    );
    // It says itself what it cannot do.
    a["parameters"].as_array_mut().unwrap().push(json!(
        {"id": "most", "at": {"is": "constant", "node": "blobs", "input": "max_count"}, "values": {"are": "flag"}}
    ));
    a["parameters"][1]["values"] = json!({"are": "choice", "values": [0, 3]});
    let e = b.try_create(&a).unwrap_err();
    assert!(e.message.contains("one ordered parameter"), "{e}");
}

/// Several objectives under several conditions, with costs, memory and the
/// same inference used again.
#[test]
fn objectives_stay_apart_and_conditions_are_weighted_openly() {
    let mut b = bench();
    let mut a = asked(&b.workflow);
    a["evaluation"]["levels"] = json!([
        {"name": "as they are"},
        {"name": "dark", "recipe": {"steps": [{"transformation": "openvision.brightness", "parameters": {"offset": -0.1}}]}},
    ]);
    a["evaluation"]["options"] = json!({"costs": {
        "false_acceptance": 100.0, "false_rejection": 2.0, "review": 5.0, "invalid": 5.0,
        "defective_share": 0.01, "unit": "EUR",
    }});
    a["requirements"] = json!([]);
    a["objectives"] = json!([
        {"metric": "cost.mean"},
        {"metric": "cost.mean", "over": {"is": "worst"}},
        {"metric": "cost.mean", "over": {"is": "mean", "weights": {"dark": 3.0}}},
        {"metric": "acceptance.false_acceptance", "over": {"is": "level", "name": "dark"}},
        {"metric": "memory.max"},
    ]);
    a["search"] = json!({"strategy": "openvision.search.evolution"});
    a["budget"] = json!({"trials": 24});
    let o = b.create(&a);
    b.run(&o);
    let trials = o.trials().unwrap();
    for t in &trials {
        let l = level(t);
        // Gray values as they are, and 25.5 less.
        let cost = |less: f64| {
            let over = |from: i64| {
                (0..10)
                    .filter(|k| (from + 4 * k) as f64 - less > l as f64)
                    .count()
            };
            let rejected = over(40) as f64 / 10.0;
            let missed = 1.0 - over(102) as f64 / 10.0;
            0.01 * missed * 100.0 + 0.99 * rejected * 2.0
        };
        let (plain, dark) = (
            t.objectives[0].value.unwrap(),
            t.objectives[0].conditions[1].1.unwrap(),
        );
        assert!(
            (plain - cost(0.0)).abs() < 1e-9,
            "{l}: {plain} is not {}",
            cost(0.0)
        );
        assert!(
            (dark - cost(25.5)).abs() < 0.25,
            "{l}: {dark} is not {}",
            cost(25.5)
        );
        assert_eq!(t.objectives[1].value.unwrap(), plain.max(dark));
        assert!((t.objectives[2].value.unwrap() - (plain + 3.0 * dark) / 4.0).abs() < 1e-9);
        assert!(t.objectives[4].value.unwrap() > 0.0);
    }
    let analysis = unwatched(|w| o.analyse(&b.data, w)).unwrap();
    // Nothing on the front is worse than another everywhere.
    let losses = |n: u32| o.trial(n).unwrap().losses().unwrap();
    for c in &analysis.front {
        for t in &trials {
            let (c, t) = (losses(c.trial), t.losses().unwrap());
            assert!(!(t.iter().zip(&c).all(|(t, c)| t <= c) && t != c));
        }
    }
    assert_eq!(analysis.best.len(), 5);
}

#[test]
fn an_objective_nobody_gave_a_direction_ends_the_search_at_once() {
    let mut b = bench();
    let mut a = asked(&b.workflow);
    a["objectives"] = json!([{"metric": "acceptance.undecided"}]);
    let o = b.create(&a);
    let e = unwatched(|w| o.run(&mut b.data, &RunHost::default(), &me(), w)).unwrap_err();
    assert_eq!(e.code, "objective-without-aim", "{e:?}");
    assert_eq!(o.trials().unwrap().len(), 1);
    // Said, it is an objective like any other.
    a["name"] = json!("with an aim");
    a["objectives"] = json!([{"metric": "acceptance.undecided", "aim": "lowest"}]);
    let o = b.create(&a);
    b.run(&o);
    assert!(o.trials().unwrap().iter().all(|t| t.losses().is_some()));
}
