//! Studies on drawn pictures. Every expected number is worked out by hand
//! from the table of the pictures.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use ov_core::CancellationToken;
use ov_core::data::SampleId;
use ov_data::{Dataset, RunHost, Watch, unwatched};
use serde_json::json;

use crate::testing::*;
use crate::*;

/// Six pictures. What the finder says: good, bad, bad, bad, good, good.
const PLATES: [Plate; 6] = [
    Plate {
        seen: &[],
        there: &[],
        label: "good",
        part: "",
    },
    // Dust that is no scratch.
    Plate {
        seen: &[(10, 10, 4)],
        there: &[],
        label: "good",
        part: "",
    },
    Plate {
        seen: &[(10, 20, 30)],
        there: &[(10, 20, 30)],
        label: "bad",
        part: "p1",
    },
    Plate {
        seen: &[(10, 20, 30), (70, 40, 10)],
        there: &[(10, 20, 30), (70, 40, 10)],
        label: "bad",
        part: "p1",
    },
    // A scratch too faint to be seen.
    Plate {
        seen: &[],
        there: &[(40, 40, 20)],
        label: "bad",
        part: "",
    },
    Plate {
        seen: &[],
        there: &[],
        label: "good",
        part: "",
    },
];

fn definition(workflow: &str) -> StudyDefinition {
    serde_json::from_value(json!({
        "name": "Finder on plates",
        "objective": "Are scratches found?",
        "version": "v0001",
        "predictions": {
            "from": "workflow",
            "path": workflow,
            "outputs": [
                {"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}},
                {"output": "count", "becomes": {"as": "annotations", "classes": {"0": "good", "1": "bad", "2": "bad"}}},
            ],
            "read": {
                "score": {"output": "count"},
                "pixel_score": {"output": "pixels", "lower": 0.0, "upper": 255.0},
            },
        },
    }))
    .unwrap()
}

fn create(d: &Dataset, definition: StudyDefinition) -> Study {
    let made =
        unwatched(|w| Study::create(d, definition, Path::new("."), &RunHost::default(), &me(), w));
    made.unwrap()
}

fn run(d: &Dataset, study: &mut Study) -> StudySummary {
    unwatched(|w| study.run(d, &RunHost::default(), w)).unwrap()
}

fn number(level: &LevelSummary, id: &str) -> f64 {
    let m = level.metric(id).unwrap_or_else(|| panic!("no `{id}`"));
    m.value.value().unwrap_or_else(|| panic!("{m:?}"))
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

/// The finder with its pixels changed by one more node.
fn other_pixels(root: &Path, nodes: serde_json::Value) -> String {
    let path = finder(root, 128);
    let mut w: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    w["nodes"]["other"] = nodes;
    w["outputs"]["pixels"]["source"]["node"] = json!("other");
    std::fs::write(&path, w.to_string()).unwrap();
    path
}

#[test]
fn scores_of_pixels_count_where_they_lie_in_the_image() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mask = json!({"connection": {"node": "mask", "port": "image"}});
    let seen = |node: serde_json::Value| {
        let mut study = create(&d, definition(&other_pixels(&root, node)));
        let level = run(&d, &mut study).levels.remove(0);
        let auroc = level.metric("pixels.auroc").and_then(|m| m.value.value());
        (number(&level, "execution.invalid"), auroc)
    };
    let sized = |w: u32, h: u32, how: &str| {
        json!({"type": "std.image.resize", "type_version": 1, "inputs": {
            "image": mask, "width": {"const": w}, "height": {"const": h},
            "interpolation": {"const": how}}})
    };
    let (marked, others) = (2300.0, 6.0 * 10800.0 - 2300.0);
    let right = (1900.0 * (others - 16.0) + 0.5 * (1900.0 * 16.0 + 400.0 * (others - 16.0)))
        / (marked * others);
    // Twice the size says the same.
    let (invalid, twice) = seen(sized(240, 180, "nearest"));
    assert_eq!(invalid, 0.0);
    near(twice.unwrap(), right);
    // A third of it says nearly the same.
    let (invalid, small) = seen(sized(40, 30, "area"));
    assert_eq!(invalid, 0.0);
    assert!((small.unwrap() - right).abs() < 0.02, "{small:?} {right}");
}

#[test]
fn a_study_says_what_was_right_and_out_of_how_many() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut study = create(&d, definition(&finder(&root, 128)));
    assert_eq!(study.record().id, "e0001");
    let summary = run(&d, &mut study);
    let level = &summary.levels[0];
    assert_eq!((level.samples, level.independent), (6, 5));

    near(number(level, "labels.accuracy"), 4.0 / 6.0);
    near(number(level, "acceptance.false_acceptance"), 1.0 / 3.0);
    near(number(level, "acceptance.false_rejection"), 1.0 / 3.0);
    near(number(level, "acceptance.defect_recall"), 2.0 / 3.0);
    near(number(level, "labels.precision.good"), 2.0 / 3.0);
    near(number(level, "execution.invalid"), 0.0);
    near(number(level, "objects.recall"), 3.0 / 4.0);
    near(number(level, "objects.precision"), 3.0 / 4.0);
    near(number(level, "objects.false_per_image"), 1.0 / 6.0);
    // Scores of bad plates 1, 2, 0 and of good ones 0, 1, 0: of nine pairs
    // 2.5 + 3 + 1 are in the right order.
    near(number(level, "score.auroc"), 6.5 / 9.0);
    // Pixels: 900 + 900 + 100 bright and marked, 400 marked but dark, 16
    // bright but not marked, of 6 × 10800.
    let (marked, others) = (2300.0, 6.0 * 10800.0 - 2300.0);
    let right = (1900.0 * (others - 16.0) + 0.5 * (1900.0 * 16.0 + 400.0 * (others - 16.0)))
        / (marked * others);
    near(number(level, "pixels.auroc"), right);

    let accuracy = level.metric("labels.accuracy").unwrap();
    assert_eq!(accuracy.counts, Some((4, 6)));
    // Two samples show one part, so that the parts are drawn, not samples.
    let interval = accuracy.interval.as_ref().unwrap();
    assert_eq!(interval.method, "cluster_bootstrap");
    assert_eq!(interval.units, 5);
    assert!(interval.lower < 4.0 / 6.0 && interval.upper > 4.0 / 6.0);
    // Nothing failed, which does not mean that nothing ever will.
    let invalid = level.metric("execution.invalid").unwrap();
    let interval = invalid.interval.as_ref().unwrap();
    near(interval.upper, 1.0 - 0.025f64.powf(1.0 / 5.0));
    assert!(invalid.notes[0].contains("does not mean never"));

    let confusion = level.details.confusion.as_ref().unwrap();
    assert_eq!(confusion.count("bad", "good"), 1);
    assert_eq!(confusion.count("good", "bad"), 1);
    assert_eq!(level.details.acceptance["reject"]["accept"], 1);

    // It is the same when it is read again, and it does not run again.
    let mut again = Study::open(&d, "e0001").unwrap();
    assert_eq!(again.record().status, StudyStatus::Completed);
    assert_eq!(run(&d, &mut again), summary);
    assert_eq!(Study::list(&d).unwrap().0.len(), 1);
}

#[test]
fn a_number_leads_back_to_its_samples() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut study = create(&d, definition(&finder(&root, 128)));
    run(&d, &mut study);
    let names = |filter: serde_json::Value| -> Vec<u64> {
        let request = ResultRequest {
            filters: serde_json::from_value(filter).unwrap(),
            ..ResultRequest::default()
        };
        let page = study.page(&request).unwrap();
        assert_eq!(page.total as usize, page.results.len());
        let number = |e: Evidence| e.sample.number().unwrap();
        page.results.into_iter().map(number).collect()
    };
    assert_eq!(names(json!([{"is": "false_acceptance"}])), [5]);
    assert_eq!(names(json!([{"is": "false_rejection"}])), [2]);
    assert_eq!(names(json!([{"is": "missed"}])), [5]);
    assert_eq!(names(json!([{"is": "false_finding"}])), [2]);
    assert_eq!(names(json!([{"is": "wrong_label"}])), [2, 5]);
    assert_eq!(
        names(json!([{"is": "expected", "class": "bad"}, {"is": "predicted", "class": "bad"}])),
        [3, 4]
    );
    assert_eq!(names(json!([{"is": "group", "group": "p1"}])), [3, 4]);

    // As many as the number itself counts, where it counts samples.
    let level = study.summary().unwrap().levels.remove(0);
    for (metric, of) in [
        ("acceptance.false_acceptance", [5].as_slice()),
        ("acceptance.false_rejection", &[2]),
        ("labels.accuracy", &[2, 5]),
        ("objects.recall", &[5]),
        ("objects.precision", &[2]),
        ("execution.invalid", &[]),
    ] {
        let found = level.metric(metric).unwrap();
        let (part, all) = found.counts.unwrap();
        let wrong = if found.better == Better::Higher {
            all - part
        } else {
            part
        };
        assert_eq!(wrong as usize, of.len(), "{metric}");
        assert_eq!(names(json!([ResultFilter::behind(metric)])), of, "{metric}");
    }
    assert_eq!(ResultFilter::behind("labels.precision.good"), None);

    let detail = study.detail(&d, &SampleId::numbered(4), 0).unwrap();
    assert_eq!(detail.truth.len(), 3);
    assert_eq!(detail.evidence.objects.unwrap().found, 2);
    assert_eq!(detail.result.predicted.len(), 3);
    assert!(detail.result.predicted.iter().all(|a| !a.is_truth()));
}

#[test]
fn an_interrupted_study_goes_on_with_the_same_things_only() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let workflow = finder(&root, 128);
    let mut whole = definition(&workflow);
    if let Predictions::Workflow { setup, .. } = &mut whole.predictions {
        setup.workers = Some(1);
    }
    let mut first = create(&d, whole.clone());
    let expected = run(&d, &mut first);

    let mut study = create(&d, whole);
    let cancel = CancellationToken::new();
    let runs = AtomicU64::new(0);
    let stop = |done: u64, _| {
        runs.store(done, Ordering::Relaxed);
        if done == 2 {
            cancel.cancel();
        }
    };
    let watch = Watch {
        cancel: &cancel,
        progress: &stop,
    };
    let stopped = study.run(&d, &RunHost::default(), &watch).unwrap_err();
    assert_eq!(stopped.code, "cancelled");
    assert_eq!(study.results().unwrap().len(), 2);
    assert_eq!(study.summary().unwrap_err().code, "study-incomplete");
    // The program was stopped while it wrote a line.
    let file = study.folder().join("results.jsonl");
    let mut text = std::fs::read(&file).unwrap();
    text.extend(b"{\"sample\": \"s");
    std::fs::write(&file, text).unwrap();

    finder(&root, 60);
    let mut study = Study::open(&d, "e0002").unwrap();
    let refused = unwatched(|w| study.run(&d, &RunHost::default(), w)).unwrap_err();
    assert_eq!(refused.code, "study-changed");
    finder(&root, 128);
    let mut summary = run(&d, &mut study);
    assert_eq!(study.record().continued.len(), 1);
    assert_eq!(study.results().unwrap().len(), 6);
    // Only the times differ.
    let mut expected = expected;
    for s in [&mut summary, &mut expected] {
        s.levels[0].metrics.retain(|m| !m.id.starts_with("time."));
    }
    assert_eq!(summary, expected);
}

#[test]
fn a_run_without_a_result_is_wrong_and_not_left_out() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let label = |s: u32, class: &str| {
        json!({"sample": format!("{}", SampleId::numbered(s.into())), "predicted": [
            {"id": "a000001", "revision": 1, "class": class, "state": "proposed", "source": "model"},
        ]})
    };
    let lines = [
        label(1, "good"),
        label(2, "good"),
        label(3, "bad"),
        json!({"sample": SampleId::numbered(4), "state": "failed"}),
        label(5, "unsure"),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let file = root.join("found.jsonl");
    std::fs::write(&file, text).unwrap();
    let mut definition = definition("");
    definition.predictions = Predictions::File {
        path: file.to_string_lossy().into_owned(),
    };
    definition.options.abstentions.insert("unsure".into());
    let mut study = create(&d, definition);
    let summary = run(&d, &mut study);
    let level = &summary.levels[0];
    // 1, 2 and 3 are right; 4 failed, 5 declined, 6 is not in the file.
    near(number(level, "labels.accuracy"), 3.0 / 6.0);
    near(number(level, "labels.accuracy_decided"), 1.0);
    near(number(level, "labels.balanced_accuracy_decided"), 1.0);
    near(number(level, "acceptance.false_rejection_decided"), 0.0);
    near(number(level, "execution.invalid"), 2.0 / 6.0);
    near(number(level, "acceptance.defect_recall"), 1.0 / 3.0);
    near(number(level, "acceptance.false_acceptance"), 0.0);
    assert_eq!(level.states[&RunState::NoPrediction], 1);
    assert_eq!(level.states[&RunState::Failed], 1);
    let report = level.details.classification.as_ref().unwrap();
    assert_eq!((report.invalid, report.abstained), (2, 1));
    // What was not looked at was not found either.
    near(number(level, "objects.recall"), 0.0);
}

#[test]
fn what_an_inspection_does_not_look_for_is_undefined_and_not_zero() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut asked = definition(&finder(&root, 128));
    let Predictions::Workflow { outputs, .. } = &mut asked.predictions else {
        panic!()
    };
    let things = outputs.remove(0);
    let labels = std::mem::replace(outputs, vec![things]);
    // Things only: nothing is said about the part.
    let mut study = create(&d, asked.clone());
    let level = run(&d, &mut study).levels.remove(0);
    near(number(&level, "objects.recall"), 0.75);
    for id in ["labels.accuracy", "acceptance.defect_recall"] {
        let known = level.metric(id).and_then(|m| m.value.value());
        assert_eq!(known, None, "{id}");
    }
    // The label only: nothing is said about things.
    let Predictions::Workflow { outputs, .. } = &mut asked.predictions else {
        panic!()
    };
    *outputs = labels;
    let mut study = create(&d, asked);
    let level = run(&d, &mut study).levels.remove(0);
    assert!(number(&level, "labels.accuracy") > 0.0);
    let known = level.metric("objects.recall").and_then(|m| m.value.value());
    assert_eq!(known, None);
}

#[test]
fn an_inspection_that_decides_nothing_accepts_nothing() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut asked = definition(&finder(&root, 128));
    asked.options.abstentions.insert("unsure".into());
    let Predictions::Workflow { outputs, .. } = &mut asked.predictions else {
        panic!()
    };
    outputs[1] = serde_json::from_value(json!({"output": "count", "becomes": {
        "as": "annotations", "classes": {"0": "unsure", "1": "unsure", "2": "unsure"},
    }}))
    .unwrap();
    let mut study = create(&d, asked);
    let level = run(&d, &mut study).levels.remove(0);
    near(number(&level, "acceptance.undecided"), 1.0);
    near(number(&level, "acceptance.false_acceptance"), 0.0);
    near(number(&level, "acceptance.defect_recall"), 0.0);
}

#[test]
fn ground_truth_moves_with_the_picture_and_levels_stay_apart() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut asked = definition(&finder(&root, 128));
    asked.levels = Sweep {
        transformation: "openvision.translate".into(),
        parameter: "x".into(),
        values: vec![15.0, 60.0],
        parameters: Default::default(),
        seed: 1,
    }
    .levels();
    asked.levels.push(
        serde_json::from_value(json!({
            "name": "dark",
            "recipe": {"steps": [{"transformation": "openvision.brightness", "parameters": {"offset": -0.5}}]},
        }))
        .unwrap(),
    );
    asked.gates = serde_json::from_value(json!([
        {"metric": "objects.recall", "minimum": 0.7},
        {"metric": "objects.recall", "minimum": 0.7, "level": "dark"},
        {"metric": "objects.recall", "minimum": 0.7, "level": "bright"},
        {"metric": "acceptance.false_acceptance", "maximum": 0.4, "basis": "interval"},
    ]))
    .unwrap();
    let mut study = create(&d, asked);
    let summary = run(&d, &mut study);
    let found: Vec<(&str, f64, u64)> = summary
        .levels
        .iter()
        .map(|l| (l.name.as_str(), number(l, "objects.recall"), l.samples))
        .collect();
    // Moved by 60, the square at 70 has left the picture and is no longer
    // asked for: two found, the faint one missed.
    assert_eq!(
        found,
        [
            ("unchanged", 0.75, 6),
            ("x 15", 0.75, 6),
            ("x 60", 2.0 / 3.0, 6),
            ("dark", 0.0, 6),
        ]
    );
    assert_eq!(summary.levels[2].left_out["not-visible"], 1);
    let verdicts: Vec<Verdict> = summary.gates.iter().map(|g| g.verdict).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Pass,
            Verdict::Fail,
            Verdict::NotApplicable,
            Verdict::InsufficientEvidence
        ]
    );
    // The picture can be made again as the workflow saw it.
    let image = study.image(&d, &SampleId::numbered(3), 1).unwrap();
    assert_eq!(image.scalar_at(26, 30), Some(200.0));
    // What was beyond the border is the border repeated.
    assert_eq!(image.scalar_at(12, 30), Some(10.0));
}

#[test]
fn a_study_needs_a_frozen_version_and_known_names() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let good = definition(&finder(&root, 128));
    let refused = |change: &dyn Fn(&mut StudyDefinition)| {
        let mut asked = good.clone();
        change(&mut asked);
        let made =
            unwatched(|w| Study::create(&d, asked, Path::new("."), &RunHost::default(), &me(), w));
        made.unwrap_err().code
    };
    assert_eq!(refused(&|a| a.version = "draft".into()), "not-frozen");
    assert_eq!(
        refused(&|a| {
            a.options.abstentions.insert("nobody".into());
        }),
        "unknown-class"
    );
    assert_eq!(
        refused(&|a| a.query = ov_data::Condition::partition("test").into()),
        "no-samples"
    );
    assert_eq!(
        refused(&|a| a.gates = vec![Gate::default()]),
        "invalid-gate"
    );
    assert_eq!(
        refused(
            &|a| if let Predictions::Workflow { read, .. } = &mut a.predictions {
                read.score = serde_json::from_value(json!({"output": "nothing"})).unwrap();
            }
        ),
        "unknown-output"
    );
    assert_eq!(
        refused(&|a| {
            a.options.contributed = vec![ContributedMetric {
                metric: "nobody.metric".into(),
                parameters: Default::default(),
            }];
        }),
        "unknown-contribution"
    );
    // Nothing was left behind by them.
    assert!(Study::list(&d).unwrap().0.is_empty());
}

#[test]
fn two_studies_are_compared_on_what_they_share() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut first = create(&d, definition(&finder(&root, 128)));
    run(&d, &mut first);
    // Blind: nothing is as bright as 250.
    let mut asked = definition(&finder(&root, 250));
    asked.query = ov_data::Condition::listed((1..=5).map(SampleId::numbered)).into();
    let mut second = create(&d, asked);
    run(&d, &mut second);
    let request = CompareRequest {
        first: "e0001".into(),
        second: "e0002".into(),
        first_level: 0,
        second_level: 0,
    };
    let c = unwatched(|w| compare(&d, &request, w)).unwrap();
    assert_eq!((c.common, c.only_first, c.only_second), (5, 1, 0));
    assert!(c.warnings[0].contains("not about the same samples"));
    assert!(c.differs.iter().any(|t| t.contains("`Finder` changed")));
    let of = |id: &str| c.metrics.iter().find(|m| m.id == id).unwrap();
    // Of the five: right 1, 3, 4 and then 1, 2.
    near(of("labels.accuracy").difference.value().unwrap(), -0.2);
    assert_eq!(of("labels.accuracy").verdict, Difference::NotShown);
    near(of("objects.recall").difference.value().unwrap(), -0.75);
    let outcomes = c.outcomes.unwrap();
    assert_eq!((outcomes.both_right, outcomes.both_wrong), (1, 1));
    assert_eq!(outcomes.lost, [3, 4].map(SampleId::numbered));
    assert_eq!(outcomes.gained, [SampleId::numbered(2)]);
    // Two of the samples show one part.
    assert!(outcomes.test.is_none());
    // With itself there is no difference to show.
    let same = CompareRequest {
        second: "e0001".into(),
        ..request
    };
    let c = unwatched(|w| compare(&d, &same, w)).unwrap();
    assert!(
        c.metrics
            .iter()
            .all(|m| m.verdict != Difference::Better && m.verdict != Difference::Worse)
    );
}

#[test]
fn a_threshold_is_looked_at_freely_and_chosen_on_the_record() {
    let root = folder();
    let mut d = dataset(&root, &PLATES);
    let place = ov_data::DataEdit::SetPartition {
        samples: ov_data::Selection::Found {
            query: Default::default(),
        },
        partition: Some("test".into()),
    };
    d.apply(&place, &me(), None).unwrap();
    freeze(&mut d);
    let mut asked = definition(&finder(&root, 128));
    asked.version = "v0002".into();
    let mut study = create(&d, asked);
    run(&d, &mut study);
    let request = ThresholdRequest {
        subject: ThresholdSubject::Score,
        level: 0,
        costs: Some(ov_metrics::curves::ErrorCosts {
            false_acceptance: 10.0,
            false_rejection: 1.0,
            defective_share: None,
        }),
        also: vec![],
    };
    let a = thresholds(&study, &request).unwrap();
    // Scores 0, 1, 2: below, two between, above.
    assert_eq!(a.points.len(), 4);
    let half = &a.points[1];
    near(half.threshold, 0.5);
    assert_eq!(
        (half.counts.true_positives, half.counts.false_positives),
        (2, 1)
    );
    // Half of the parts are bad: ½·10·⅓ + ½·1·⅓.
    near(half.cost.as_ref().unwrap().value().unwrap(), 11.0 / 6.0);
    // A missed defect is so dear that rejecting everything is cheapest.
    assert_eq!(a.cheapest, Some(0));

    let objects = thresholds(
        &study,
        &ThresholdRequest {
            subject: ThresholdSubject::Objects { class: None },
            level: 0,
            costs: None,
            also: vec![],
        },
    )
    .unwrap();
    near(objects.points[0].recall.value().unwrap(), 0.75);
    near(objects.points.last().unwrap().recall.value().unwrap(), 0.0);

    let choose = ChooseRequest {
        subject: ThresholdSubject::Score,
        level: 0,
        threshold: 90.0,
        reason: "dust is darker".into(),
        target: Some(ThresholdTarget::Input {
            input: ov_core::InterfaceId::new("level").unwrap(),
        }),
    };
    let chosen = unwatched(|w| study.choose(&mut d, choose.clone(), &me(), w)).unwrap();
    assert!(!chosen.warnings.is_empty());
    let patch = serde_json::to_value(chosen.patch.unwrap()).unwrap();
    assert_eq!(patch["operations"][0]["input"]["default"], json!(90));
    assert!(patch["expected_content_hash"].is_string());
    assert!(d.draft().header().partition("test").unwrap().exposed());
    assert_eq!(study.choices().unwrap().len(), 1);

    let lock = ov_data::DataEdit::LockPartition {
        partition: "test".into(),
        locked: true,
        reason: "final".into(),
    };
    d.apply(&lock, &me(), None).unwrap();
    let refused = unwatched(|w| study.choose(&mut d, choose, &me(), w)).unwrap_err();
    assert_eq!(refused.code, "partition-locked");
    assert_eq!(study.choices().unwrap().len(), 1);
}

#[test]
fn a_measurement_study_knows_parts_operators_and_references() {
    let root = folder();
    // How many squares there are stands for a length. Two parts, two
    // operators, two readings each; the second part shows one too many.
    const ONE: Squares = &[(10, 10, 10)];
    const THREE: Squares = &[(10, 10, 10), (30, 10, 10), (50, 10, 10)];
    let seen = [ONE, ONE, THREE, THREE, ONE, ONE, THREE, THREE];
    let mut d = empty(&root, seen.into_iter());
    let ids = unwatched(|w| d.draft().select(&Default::default(), w)).unwrap();
    let mut edits = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let part = (i / 2) % 2;
        let reference = [1.0, 2.0][part];
        edits.push(ov_data::DataEdit::SetGroup {
            samples: id.into(),
            group: Some(format!("part {part}")),
        });
        edits.push(ov_data::DataEdit::SetField {
            samples: id.into(),
            field: "operator".into(),
            value: Some(["Ada", "Bob"][i / 4].into()),
        });
        let annotation = json!({"class": "width", "measurement": {
            "quantity": "width", "unit": "mm", "kind": "synthetic",
            "value": reference, "uncertainty": 0.01, "lower": 0.5, "upper": 2.5,
        }});
        edits.push(ov_data::DataEdit::Annotate {
            sample: id.clone(),
            annotations: vec![serde_json::from_value(annotation).unwrap()],
        });
    }
    let all = ov_data::DataEdit::Batch {
        summary: "references".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    freeze(&mut d);
    let mut asked = definition(&finder(&root, 128));
    if let Predictions::Workflow { outputs, read, .. } = &mut asked.predictions {
        // Measured in centimetres, so that the unit has to be minded.
        *outputs = serde_json::from_value(json!([{"output": "count", "becomes": {
            "as": "measurement", "class": "width", "quantity": "width", "unit": "cm",
        }}]))
        .unwrap();
        *read = Readings::default();
    }
    let mut study = create(&d, asked);
    let summary = run(&d, &mut study);
    // 10, 10, 30, 30 mm against 1, 1, 2, 2 mm, twice.
    near(number(&summary.levels[0], "measurement.width.bias"), 18.5);
    let request: MeasurementRequest = serde_json::from_value(json!({
        "class": "width", "quantity": "width", "fields": {"operator": "operator"},
        "analysis": {"gauge": {"factor": "operator", "layout": "crossed"}},
    }))
    .unwrap();
    let report = unwatched(|w| study.measurement_report(&d, &request, w)).unwrap();
    assert_eq!((report.readings, report.parts), (8, 2));
    assert_eq!(report.unit, "mm");
    assert!(report.notes[0].contains("synthetic"));
    let gauge = report.gauge.as_ref().unwrap().done().unwrap();
    assert_eq!((gauge.parts, gauge.operators, gauge.repeats), (2, 2, 2));
    // All of it is the parts: the readings repeat exactly.
    let parts = gauge
        .component(ov_metrics::measurement::VarianceSource::PartToPart)
        .unwrap();
    near(parts.percent_contribution.value().unwrap(), 100.0);

    let asked = ReportRequest {
        measurements: vec![report],
        ..ReportRequest::default()
    };
    let document = study.report(&d, &asked).unwrap();
    let text = write_report(d.registry(), "openvision.report.markdown", &document).unwrap();
    assert!(text.contains("## Measurement system: width in mm"));
    assert!(text.contains("No compliance with a standard or manual is claimed."));
}

#[test]
fn a_report_says_all_of_it_and_no_text_becomes_markup() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    let mut asked = definition(&finder(&root, 128));
    asked.name = "<b>Plates</b> | 1".into();
    asked.gates = vec![Gate {
        metric: "acceptance.defect_recall".into(),
        minimum: Some(0.9),
        ..Gate::default()
    }];
    let mut study = create(&d, asked);
    run(&d, &mut study);
    let request = ReportRequest {
        limitations: vec!["One lamp only.".into()],
        conclusion: "Not good enough.".into(),
        ..ReportRequest::default()
    };
    let document = study.report(&d, &request).unwrap();
    let write = |format: &str| write_report(d.registry(), format, &document).unwrap();

    let html = write("openvision.report.html");
    assert!(html.contains("<h1>&lt;b&gt;Plates&lt;/b&gt; | 1</h1>"));
    assert!(!html.contains("<b>"));
    for part in [
        "Not good enough.",
        "One lamp only.",
        "False accepts (1)",
        "v0001",
        "sha256:",
        "fnv1a64:",
        "<polyline",
    ] {
        assert!(html.contains(part), "no `{part}`");
    }
    // Two of three defective plates are found; 0.9 was asked for.
    assert!(html.contains("<td>0.6667</td><td>fail</td>"));
    let markdown = write("openvision.report.markdown");
    assert!(markdown.starts_with("# \\<b\\>Plates\\</b\\> \\| 1"));
    let csv = write("openvision.report.csv");
    let row = csv
        .lines()
        .find(|l| l.contains("labels.accuracy,"))
        .unwrap();
    assert!(row.starts_with("unchanged,,labels.accuracy,"));
    assert!(row.contains(",4,6,"));
    let json: serde_json::Value = serde_json::from_str(&write("openvision.report.json")).unwrap();
    assert_eq!(json["study"]["id"], "e0001");
    let rows = study.results_csv().unwrap();
    assert_eq!(rows.lines().count(), 7);
    let fifth = rows.lines().nth(5).unwrap();
    assert!(
        fifth.starts_with(&format!("{},0,", SampleId::numbered(5))),
        "{fifth}"
    );
}

/// Counted by hand: a region with a part that does not count, landmarks, a
/// pose and a text, all predicted by a file.
#[test]
fn regions_landmarks_poses_and_texts_are_counted_as_by_hand() {
    let root = folder();
    let mut d = empty(&root, [&[] as Squares].into_iter());
    let id = unwatched(|w| d.draft().select(&Default::default(), w))
        .unwrap()
        .remove(0);
    let mut classes = schema();
    let mut code =
        ov_core::data::ClassDefinition::new("code", "Code", ov_core::data::ClassRole::Object);
    code.text = true;
    classes.classes.push(code);
    let points = |list: &[(&str, f64, f64)]| {
        let points: Vec<_> = list
            .iter()
            .map(|(name, x, y)| json!({"name": name, "position": {"x": x, "y": y}}))
            .collect();
        json!({"type": "std.landmarks", "value": {"points": points}})
    };
    let turned = |x: f64, y: f64, angle: f64| {
        json!({"type": "std.rotated_rectangle", "value": {
            "center": {"x": x, "y": y}, "width": 20.0, "height": 6.0,
            "angle": {"value": angle, "unit": "deg"},
        }})
    };
    // 20 × 20 pixels, of which 10 × 10 are not judged.
    let truth = json!([
        {"class": "stain", "geometry": square(10, 10, 20)},
        {"class": "edge", "geometry": square(20, 10, 10)},
        {"class": "scratch", "geometry": points(&[("a", 10.0, 40.0), ("b", 40.0, 80.0), ("c", 10.0, 80.0)])},
        {"class": "width", "geometry": turned(60.0, 40.0, 5.0)},
        {"class": "code", "geometry": square(80, 10, 20), "text": {"text": "LOT 42"}},
    ]);
    let edits = vec![
        ov_data::DataEdit::SetSchema {
            schema: classes,
            migrate: Default::default(),
        },
        ov_data::DataEdit::Annotate {
            sample: id.clone(),
            annotations: serde_json::from_value(truth).unwrap(),
        },
    ];
    let all = ov_data::DataEdit::Batch {
        summary: "truth".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    freeze(&mut d);
    let found = json!({"sample": id, "predicted": [
        {"class": "stain", "geometry": square(20, 10, 20)},
        {"class": "scratch", "geometry": points(&[("a", 10.0, 42.0), ("b", 43.0, 80.0)])},
        {"class": "width", "geometry": turned(63.0, 44.0, -5.0)},
        {"class": "code", "geometry": square(82, 10, 20), "text": {"text": "L0T 42"}},
    ]});
    let file = root.join("found.jsonl");
    std::fs::write(&file, format!("{found}\n")).unwrap();
    let asked: StudyDefinition = serde_json::from_value(json!({
        "name": "from a file", "version": "v0001",
        "predictions": {"from": "file", "path": file},
    }))
    .unwrap();
    let mut study = create(&d, asked);
    let level = run(&d, &mut study).levels.remove(0);
    // Both: 10 × 10 below the part that does not count. Only real: the left
    // 10 × 20. Only found: the right 10 × 20.
    near(number(&level, "areas.iou.stain"), 100.0 / 500.0);
    near(number(&level, "areas.dice.stain"), 200.0 / 600.0);
    near(number(&level, "areas.false_area"), 200.0);
    near(number(&level, "areas.missed_area"), 200.0);
    // A region counts as seen from half of it on; this is a third.
    near(number(&level, "areas.region_recall"), 0.0);
    // The three points span 30 × 40: 50 across, so 2.5 pixels are near.
    near(number(&level, "landmarks.correct"), 1.0 / 3.0);
    near(number(&level, "landmarks.undetected"), 1.0 / 3.0);
    near(number(&level, "landmarks.mean_error"), 2.5);
    // 3 and 4 pixels aside; from 5° to -5°.
    near(number(&level, "poses.position_median"), 5.0);
    near(number(&level, "poses.angle_median"), 10.0);
    // One of six characters.
    near(number(&level, "text.exact"), 0.0);
    near(number(&level, "text.character_error_rate"), 1.0 / 6.0);
}

/// What a person plans for a physical measurement is not a measurement.
#[test]
fn an_empty_plan_of_a_physical_study_is_refused() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/dataset-validation/physical-studies");
    for (table, analysis, planned) in [
        ("gauge", "gauge", 90),
        ("accuracy", "accuracy", 200),
        ("height", "accuracy", 45),
        ("stability", "accuracy", 60),
    ] {
        let csv = std::fs::read_to_string(folder.join(format!("{table}.csv"))).unwrap();
        let analysis: MeasurementAnalysis =
            ov_data::read_json(&folder.join(format!("{analysis}.analysis.json"))).unwrap();
        let table = MeasurementTable::from_csv(&csv, "diameter", "mm").unwrap();
        let report = analyse_measurements(table, &analysis, &registry()).unwrap();
        assert_eq!((report.readings, report.missing), (0, planned));
        assert!(report.errors.is_none() || report.errors.unwrap().done().is_none());
        assert!(report.gauge.is_none_or(|g| g.done().is_none()));
    }
}

#[test]
fn a_result_list_of_another_program_is_read_as_it_is_defined() {
    let root = folder();
    let d = dataset(&root, &PLATES);
    // Image numbers are those of the samples; a box is corner and size. The
    // third and fourth plate have the scratch at 10, 20; the fourth one more.
    let scratch = {
        let placed = d.draft().header().schema.clone();
        let of = placed.classes.iter().filter(|c| {
            !matches!(
                c.role,
                ov_core::data::ClassRole::Label | ov_core::data::ClassRole::Ignore
            )
        });
        1 + of.take_while(|c| c.id != "scratch").count()
    };
    let list = json!([
        {"image_id": 3, "category_id": scratch, "bbox": [10, 20, 30, 30], "score": 0.9},
        {"image_id": 4, "category_id": scratch, "bbox": [10, 20, 30, 30], "score": 0.8},
        {"image_id": 5, "category_id": scratch, "bbox": [0, 0, 5, 5], "score": 0.3},
        {"image_id": 99, "category_id": scratch, "bbox": [0, 0, 5, 5], "score": 0.3},
    ]);
    let file = root.join("results.json");
    std::fs::write(&file, list.to_string()).unwrap();
    let asked: StudyDefinition = serde_json::from_value(json!({
        "name": "a list", "version": "v0001",
        "predictions": {"from": "file", "path": file},
    }))
    .unwrap();
    let mut study = create(&d, asked);
    let warnings = study.record().warnings.join(" ");
    assert!(
        warnings.contains("1 results of the file could not be used"),
        "{warnings}"
    );
    let level = run(&d, &mut study).levels.remove(0);
    // Two of four scratches; one of three boxes is at no scratch.
    near(number(&level, "objects.recall"), 0.5);
    near(number(&level, "objects.precision"), 2.0 / 3.0);
}

#[test]
fn a_sample_with_several_labels_is_judged_by_all_of_them() {
    let root = folder();
    let mut d = empty(&root, [&[] as Squares, &[]].into_iter());
    let ids = unwatched(|w| d.draft().select(&Default::default(), w)).unwrap();
    let mut classes = schema();
    classes.single_label = false;
    for id in ["dusty", "bent"] {
        classes.classes.push(ov_core::data::ClassDefinition::new(
            id,
            id,
            ov_core::data::ClassRole::Label,
        ));
    }
    let mut edits = vec![ov_data::DataEdit::SetSchema {
        schema: classes,
        migrate: Default::default(),
    }];
    for class in ["dusty", "bent"] {
        edits.push(ov_data::DataEdit::Label {
            samples: (&ids[0]).into(),
            class: class.into(),
            present: true,
        });
    }
    edits.push(ov_data::DataEdit::Label {
        samples: (&ids[1]).into(),
        class: "dusty".into(),
        present: true,
    });
    let all = ov_data::DataEdit::Batch {
        summary: "labels".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    let first = d.draft().get(&ids[0]).unwrap();
    assert_eq!(first.annotations.len(), 2, "neither replaces the other");
    freeze(&mut d);
    // All of the second sample, and half of what is true of the first.
    let found: String = ids
        .iter()
        .map(|id| json!({"sample": id, "predicted": [{"class": "dusty"}]}).to_string() + "\n")
        .collect();
    let file = root.join("found.jsonl");
    std::fs::write(&file, found).unwrap();
    let asked: StudyDefinition = serde_json::from_value(json!({
        "name": "several labels", "version": "v0001",
        "predictions": {"from": "file", "path": file},
    }))
    .unwrap();
    let mut study = create(&d, asked);
    let level = run(&d, &mut study).levels.remove(0);
    near(number(&level, "labels.exact_match"), 0.5);
    near(number(&level, "labels.recall.dusty"), 1.0);
    near(number(&level, "labels.recall.bent"), 0.0);
    // Two right of three true ones, nothing false: 2 · 2 / (2 + 3).
    near(number(&level, "labels.micro_f1"), 0.8);
}

/// Two plates of one size are two parts: what is drawn on one means nothing
/// on the other until somebody says so, and then that is written down.
#[test]
fn a_shape_of_another_picture_needs_a_relation_or_a_named_assumption() {
    use ov_session::PictureSpace;
    let root = folder();
    drop(dataset(&root, &PLATES));
    let place = root.join("plates");
    let desk = crate::service::Desk::new(registry(), RunHost::default());
    let ask = |request: serde_json::Value| {
        let request = serde_json::from_value(request).unwrap();
        unwatched(|w| desk.ask(&place, None, request, &me(), w))
    };
    let id = |n: u32| format!("s{n:06}");
    let space = |n: u32| {
        let sample = SampleId::numbered(n.into());
        PictureSpace::of(&desk.pixels(&place, None, &sample, None).unwrap())
    };
    let known = ask(json!({"op": "sample", "sample": id(3)})).unwrap();
    let drawn = &known["annotations"].as_array().unwrap();
    let scratch = drawn.iter().find(|a| a["class"] == "scratch").unwrap();
    let carry = |to: u32, more: serde_json::Value| {
        let mut request = json!({"op": "carry", "sample": id(to), "class": "scratch", "shape": scratch["geometry"],
            "from": {"name": "plate 3", "picture": space(3), "sample": id(3), "annotation": scratch["id"]}});
        let all = request.as_object_mut().unwrap();
        all.extend(more.as_object().unwrap().clone());
        ask(request)
    };

    let unknown = carry(5, json!({})).unwrap();
    assert_eq!(unknown["carry"]["problem"]["code"], "images-not-registered");
    assert_eq!(unknown["carry"]["choices"], json!(["same_pixels"]));
    assert!(unknown["carry"]["shape"].is_null());
    let refused = carry(5, json!({"apply": true})).unwrap_err();
    assert_eq!(refused.code, "images-not-registered");

    let made = carry(5, json!({"apply": true, "assume": "same_pixels"})).unwrap();
    let new = &made["applied"]["annotations"][0];
    let sample = ask(json!({"op": "sample", "sample": id(5)})).unwrap();
    let all = sample["annotations"].as_array().unwrap();
    let proposal = all.iter().find(|a| &a["id"] == new).unwrap();
    assert_eq!(proposal["state"], "proposed", "a person confirms it");
    assert_eq!(proposal["geometry"], scratch["geometry"]);
    let provenance = &proposal["provenance"];
    assert_eq!(provenance["from_sample"], id(3));
    assert_eq!(provenance["from_annotation"], scratch["id"]);
    let said = &provenance["configuration"];
    assert_eq!(
        (&said["relation"], &said["assumed"]),
        (&json!("unrelated"), &json!("same_pixels"))
    );

    // The same picture needs no word; a source that is not what it says is refused.
    let same = carry(3, json!({})).unwrap();
    assert_eq!(same["carry"]["relation"], "same_acquisition");
    assert!(same["carry"]["problem"].is_null());
    let wrong = carry(
        5,
        json!({"from": {"name": "plate 4", "picture": space(3), "sample": id(4)}}),
    );
    assert_eq!(wrong.unwrap_err().code, "source-changed");
    let mut shape = scratch["geometry"].clone();
    shape["value"]["width"] = json!(1.0);
    let changed = carry(5, json!({"shape": shape}));
    assert_eq!(changed.unwrap_err().code, "source-changed");
    // A window gives `70.0` back as `70`: it is the same shape.
    fn as_a_window_writes(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Number(n) => {
                let x = n.as_f64().unwrap();
                if x.fract() == 0.0 {
                    *value = json!(x as i64);
                }
            }
            serde_json::Value::Object(all) => all.values_mut().for_each(as_a_window_writes),
            serde_json::Value::Array(all) => all.iter_mut().for_each(as_a_window_writes),
            _ => {}
        }
    }
    let mut rewritten = scratch["geometry"].clone();
    as_a_window_writes(&mut rewritten);
    assert_ne!(rewritten, scratch["geometry"]);
    let again = carry(5, json!({"shape": rewritten})).unwrap();
    assert_eq!(again["carry"]["choices"], json!(["same_pixels"]));
    // Off the picture it is nothing.
    shape["value"]["center"]["x"] = json!(900.0);
    let outside = carry(
        3,
        json!({"shape": shape, "from": {"name": "elsewhere", "picture": space(3)}}),
    );
    let outside = outside.unwrap();
    assert_eq!(outside["carry"]["problem"]["code"], "outside-picture");
}
