//! Datasets and batch execution through the public session API.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::{CancellationToken, InterfaceId, Literal, Registry};
use ov_engine::Budget;
use ov_session::{
    BATCH_SCHEMA, BatchRequest, Dataset, DatasetEdit, Expected, OpenDataset, Outcome, SampleFilter,
    SampleId, Session, SessionError,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ov-session-batch-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn example() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/fixtured-inspection")
}

/// The fixtured inspection and its images, copied to a scratch folder.
fn fixtured(test: &str) -> (Session, Scratch) {
    let scratch = Scratch::new(test);
    for entry in std::fs::read_dir(example()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with(".pgm") || name.ends_with(".ovflow.json") {
            std::fs::copy(&path, scratch.0.join(&name)).unwrap();
        }
    }
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    let mut session = Session::new(Arc::new(registry));
    session
        .open(&scratch.0.join("fixtured_inspection.ovflow.json"))
        .unwrap();
    (session, scratch)
}

fn id(name: &str) -> InterfaceId {
    InterfaceId::new(name).unwrap()
}

fn expected(dataset: &mut Dataset) {
    for sample in dataset.samples.clone() {
        let expected = match sample.name.as_str() {
            "nominal" | "translated" | "rotated" => Expected::Good,
            "short_block" | "debris" => Expected::Defective,
            _ => continue,
        };
        dataset.set_expected(&sample.id, expected).unwrap();
    }
}

fn dataset_of(folder: &Path) -> Dataset {
    let mut dataset = Dataset::new("fixtured parts");
    let added = dataset.import_folder(folder, folder).unwrap();
    assert_eq!(added.len(), 7);
    expected(&mut dataset);
    dataset
}

#[test]
fn a_dataset_keeps_stable_ids_relative_paths_and_survives_a_round_trip() {
    let scratch = Scratch::new("round-trip");
    let folder = scratch.0.as_path();
    for name in ["b.png", "a.pgm", "c.txt"] {
        std::fs::write(folder.join(name), name).unwrap();
    }
    let mut dataset = Dataset::new("parts");
    let added = dataset.import_folder(folder, folder).unwrap();
    // Sorted by file name; only image files.
    assert_eq!(
        added,
        [SampleId("s000001".into()), SampleId("s000002".into())]
    );
    assert_eq!(dataset.samples[0].path, "a.pgm");
    assert_eq!(dataset.samples[0].name, "a");
    assert!(dataset.samples[0].checksum.is_some());
    // Importing again adds nothing.
    assert!(dataset.import_folder(folder, folder).unwrap().is_empty());

    // A removed id is never given again.
    dataset.remove(&[added[1].clone()]).unwrap();
    let again = dataset
        .import_files(folder, &[folder.join("b.png")])
        .unwrap();
    assert_eq!(again, [SampleId("s000003".into())]);

    dataset.set_tag(&added[0], "night shift", true).unwrap();
    dataset
        .set_expected(&added[0], Expected::Defective)
        .unwrap();
    dataset.rename(&added[0], "first part").unwrap();
    let file = folder.join("parts.ovdata.json");
    dataset.save(&file).unwrap();
    let loaded = Dataset::load(&file).unwrap();
    assert_eq!(loaded, dataset);

    let tagged = loaded.filter(&SampleFilter {
        tag: Some("night shift".into()),
        ..Default::default()
    });
    assert_eq!(tagged.len(), 1);
    assert_eq!(
        loaded
            .filter(&SampleFilter {
                expected: Some(Expected::Good),
                ..Default::default()
            })
            .len(),
        0
    );
    assert_eq!(loaded.neighbour(&added[0], 1).unwrap().id, again[0]);
    assert!(matches!(
        loaded.sample(&added[1]),
        Err(e) if e.code() == "unknown-sample"
    ));

    // Changed and missing files are reported, never silently replaced.
    std::fs::write(folder.join("a.pgm"), "changed").unwrap();
    std::fs::remove_file(folder.join("b.png")).unwrap();
    let check = loaded.check_files(folder);
    assert_eq!(check.changed, [added[0].clone()]);
    assert_eq!(check.missing, [again[0].clone()]);

    // Not a dataset: a structured error.
    std::fs::write(&file, r#"{"format":"something.else","format_version":1}"#).unwrap();
    assert!(matches!(Dataset::load(&file), Err(e) if e.code() == "dataset-format"));
}

#[test]
fn a_batch_keeps_rejected_parts_and_invalid_inspections_apart() {
    let (session, scratch) = fixtured("outcomes");
    let folder = scratch.0.clone();
    let dataset = dataset_of(&folder);
    let request = BatchRequest {
        input: id("image_path"),
        verdict: Some(id("pass")),
        outcome: None,
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    let job = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .unwrap();
    assert_eq!(job.len(), 7);
    let mut seen = Vec::new();
    let report = job.execute(&CancellationToken::new(), |result| {
        seen.push(result.sample.clone())
    });
    assert_eq!(report.schema, BATCH_SCHEMA);
    assert_eq!(seen.len(), 7);
    let outcome = |name: &str| {
        report
            .results
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.outcome)
            .unwrap()
    };
    assert_eq!(outcome("nominal"), Outcome::Accepted);
    assert_eq!(outcome("translated"), Outcome::Accepted);
    assert_eq!(outcome("rotated"), Outcome::Accepted);
    assert_eq!(outcome("short_block"), Outcome::Rejected);
    assert_eq!(outcome("debris"), Outcome::Rejected);
    // No part: the inspection says nothing about it.
    assert_eq!(outcome("missing"), Outcome::Invalid);
    let missing = report.results.iter().find(|r| r.name == "missing").unwrap();
    assert!(
        missing
            .reason
            .as_deref()
            .unwrap()
            .contains("(localization-failed)"),
        "{missing:?}"
    );
    assert_eq!(report.counts.accepted, 3);
    assert_eq!(report.counts.rejected, 2);
    assert_eq!(
        report.counts.invalid + report.counts.accepted + report.counts.rejected,
        7
    );
    assert_eq!(report.agreement.good_accepted, 3);
    assert_eq!(report.agreement.defective_rejected, 2);
    assert_eq!(report.agreement.good_rejected, 0);
    assert_eq!(report.agreement.defective_accepted, 0);
    // The batch does not change the document or mark a run as in progress.
    assert!(!session.is_dirty());
}

#[test]
fn every_sample_of_a_batch_runs_within_the_budget() {
    let (session, scratch) = fixtured("budget");
    let folder = scratch.0.clone();
    let dataset = dataset_of(&folder);
    let request = BatchRequest {
        input: id("image_path"),
        verdict: Some(id("pass")),
        outcome: None,
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    // Two operations are far too few for the inspection: every sample
    // stops, and a stopped run is an invalid inspection, never a verdict.
    let budget = Budget {
        max_operations: Some(2),
        ..Budget::default()
    };
    let report = session
        .begin_batch(&dataset, &folder, &request, budget)
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    assert_eq!(report.results.len(), 7);
    assert_eq!(report.counts.invalid, 7, "{:?}", report.counts);
    assert_eq!(report.counts.accepted + report.counts.rejected, 0);
    assert!(report.results.iter().all(|r| r.agrees.is_none()));
}

#[test]
fn a_missing_file_is_invalid_and_a_cancelled_batch_says_so() {
    let (session, scratch) = fixtured("cancel");
    let folder = scratch.0.clone();
    let dataset = dataset_of(&folder);
    std::fs::remove_file(folder.join("debris.pgm")).unwrap();
    let request = BatchRequest {
        input: id("image_path"),
        verdict: None,
        outcome: None,
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    // The workflow has several boolean outputs: the verdict must be chosen.
    let error = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .err()
        .unwrap();
    assert!(matches!(error, SessionError::Batch(_)), "{error}");

    let debris = dataset
        .samples
        .iter()
        .find(|s| s.name == "debris")
        .unwrap()
        .id
        .clone();
    let nominal = dataset
        .samples
        .iter()
        .find(|s| s.name == "nominal")
        .unwrap()
        .id
        .clone();
    let request = BatchRequest {
        input: id("image_path"),
        verdict: Some(id("pass")),
        outcome: None,
        samples: vec![debris.clone(), nominal.clone()],
        inputs: Default::default(),
        variables: Default::default(),
    };
    let report = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    assert_eq!(report.results[0].sample, debris);
    assert_eq!(report.results[0].outcome, Outcome::Invalid);
    assert!(
        report.results[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("missing")
    );
    // An invalid inspection does not count against the expectation.
    assert_eq!(report.results[0].agrees, None);
    assert_eq!(report.results[1].agrees, Some(true));

    let cancel = CancellationToken::new();
    let report = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .unwrap()
        .execute(&cancel, |_| cancel.cancel());
    assert_eq!(report.results[0].outcome, Outcome::Invalid);
    assert_eq!(report.results[1].outcome, Outcome::Cancelled);
    assert_eq!(report.counts.cancelled, 1);

    // Requests that cannot be carried out change nothing.
    let wrong_input = BatchRequest {
        input: id("threshold"),
        ..request.clone()
    };
    assert!(matches!(
        session.begin_batch(&dataset, &folder, &wrong_input, Budget::default()),
        Err(SessionError::RunInput { .. })
    ));
    let wrong_verdict = BatchRequest {
        verdict: Some(id("block_area")),
        outcome: None,
        ..request.clone()
    };
    assert!(matches!(
        session.begin_batch(&dataset, &folder, &wrong_verdict, Budget::default()),
        Err(SessionError::Batch(_))
    ));
    let unknown = BatchRequest {
        samples: vec![SampleId("s999999".into())],
        ..request
    };
    assert!(matches!(
        session.begin_batch(&dataset, &folder, &unknown, Budget::default()),
        Err(SessionError::Dataset(e)) if e.code() == "unknown-sample"
    ));
}

#[test]
fn dataset_edits_are_all_or_nothing_and_the_view_resolves_every_file() {
    let scratch = Scratch::new("edits");
    let folder = scratch.0.as_path();
    std::fs::write(folder.join("a.png"), "a").unwrap();
    let manifest = folder.join("d.ovdata.json");
    let mut dataset = Dataset::new("d");
    let added = dataset
        .apply(
            folder,
            DatasetEdit::ImportFolder {
                folder: folder.to_string_lossy().into_owned(),
            },
        )
        .unwrap();
    assert_eq!(added.len(), 1);
    let before = dataset.clone();
    // An unknown sample among known ones: nothing is removed.
    let error = dataset
        .apply(
            folder,
            DatasetEdit::Remove {
                samples: vec![added[0].clone(), SampleId("s000099".into())],
            },
        )
        .unwrap_err();
    assert_eq!(error.code(), "unknown-sample");
    assert_eq!(dataset, before);
    let error = dataset
        .apply(
            folder,
            DatasetEdit::Describe {
                name: "  ".into(),
                description: String::new(),
            },
        )
        .unwrap_err();
    assert_eq!(error.code(), "dataset-invalid");
    dataset
        .apply(
            folder,
            DatasetEdit::SetExpected {
                sample: added[0].clone(),
                expected: Expected::Good,
            },
        )
        .unwrap();
    let view = dataset.view(&manifest);
    assert_eq!(
        Path::new(&view.files[&added[0]]),
        folder.join("a.png").as_path()
    );
    assert!(view.check.missing.is_empty());
    // The edit arrives as JSON from a frontend.
    let edit: DatasetEdit =
        serde_json::from_str(r#"{"op":"set_tag","sample":"s000001","tag":"left","present":true}"#)
            .unwrap();
    dataset.apply(folder, edit).unwrap();
    assert!(dataset.samples[0].tags.contains("left"));
}

#[test]
fn an_open_dataset_saves_every_change_and_never_replaces_an_existing_file() {
    let scratch = Scratch::new("open");
    let manifest = scratch.0.join("d.ovdata.json");
    std::fs::write(scratch.0.join("a.png"), "a").unwrap();
    let mut open = OpenDataset::create(&manifest, "Parts").unwrap();
    assert_eq!(
        OpenDataset::create(&manifest, "again").unwrap_err().code(),
        "dataset-io"
    );
    open.edit(DatasetEdit::ImportFiles {
        files: vec!["a.png".into()],
    })
    .unwrap();
    let reopened = OpenDataset::open(&manifest).unwrap();
    assert_eq!(reopened.dataset(), open.dataset());
    assert_eq!(reopened.view().dataset.samples.len(), 1);
}

#[test]
fn a_thumbnail_is_the_sample_image_reduced_through_the_hosts_reader() {
    let (_session, scratch) = fixtured("thumbnail");
    let folder = scratch.0.as_path();
    let manifest = folder.join("parts.ovdata.json");
    let mut open = OpenDataset::create(&manifest, "parts").unwrap();
    open.edit(DatasetEdit::ImportFolder {
        folder: folder.to_string_lossy().into_owned(),
    })
    .unwrap();
    let first = open.dataset().samples[0].id.clone();
    let read = |path: &Path| ov_std::read_image(path).map_err(|e| e.to_string());
    let bytes = open.thumbnail(&first, 64, &read).unwrap();
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    assert_eq!(&bytes[..4], b"OVIM");
    let (width, height, source_width, source_height) =
        (u32_at(8), u32_at(12), u32_at(16), u32_at(20));
    assert!(width.max(height) <= 64 && width.max(height) > 32);
    assert!(source_width > 64, "the source is reduced");
    assert_eq!(bytes.len(), 24 + (width * height * 4) as usize);
    let _ = source_height;
    // An edge larger than the maximum is limited.
    let big = open.thumbnail(&first, 100_000, &read).unwrap();
    assert!(u32::from_le_bytes(big[8..12].try_into().unwrap()) <= ov_session::MAX_THUMBNAIL);
    // Unknown samples and unreadable files are errors with codes.
    assert_eq!(
        open.thumbnail(&SampleId("s999999".into()), 64, &read)
            .unwrap_err()
            .code(),
        "unknown-sample"
    );
    std::fs::remove_file(Dataset::resolve(folder, &open.dataset().samples[0])).unwrap();
    assert_eq!(
        open.thumbnail(&first, 64, &read).unwrap_err().code(),
        "dataset-io"
    );
}

fn outcomes_example() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/inspection-outcomes")
}

fn outcomes_session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    let mut session = Session::new(Arc::new(registry));
    session
        .open(&outcomes_example().join("inspection_outcomes.ovflow.json"))
        .unwrap();
    session
}

#[test]
fn a_batch_classifies_parts_into_application_defined_outcomes() {
    let session = outcomes_session();
    let folder = outcomes_example();
    let dataset = Dataset::load(&folder.join("parts.ovdata.json")).unwrap();
    assert_eq!(
        dataset
            .outcomes_in_order()
            .iter()
            .map(|o| o.id.as_str())
            .collect::<Vec<_>>(),
        ["good", "to_clean", "unknown", "bad"]
    );
    let request = BatchRequest {
        input: id("image_path"),
        verdict: None,
        outcome: Some(id("outcome")),
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    let report = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    let by_name = |name: &str| {
        report
            .results
            .iter()
            .find(|r| r.name == name)
            .unwrap()
            .clone()
    };
    for (name, outcome) in [
        ("nominal", "good"),
        ("rotated", "good"),
        ("debris", "to_clean"),
        ("marginal", "unknown"),
        ("short_block", "bad"),
    ] {
        let result = by_name(name);
        assert_eq!(result.outcome, Outcome::Classified, "{name}");
        assert_eq!(result.classification.as_deref(), Some(outcome), "{name}");
        assert_eq!(result.agrees, Some(true), "{name}");
    }
    // "unknown" is a valid outcome; a run that cannot judge the part is not.
    let round = by_name("round");
    assert_eq!(round.outcome, Outcome::Invalid);
    assert!(round.classification.is_none());
    assert!(round.reason.unwrap().contains("localization-ambiguous"));
    assert_eq!(by_name("gone").outcome, Outcome::Invalid);

    let counts = &report.counts;
    assert_eq!((counts.classified, counts.invalid), (6, 2));
    assert_eq!((counts.accepted, counts.rejected), (0, 0));
    assert_eq!(counts.by_outcome["good"], 3);
    assert_eq!(counts.by_outcome["unknown"], 1);
    assert_eq!(report.confusion["to_clean"]["to_clean"], 1);
    assert_eq!(report.verdict, None);
    assert_eq!(report.outcome, Some(id("outcome")));
    assert_eq!(report.outcomes.len(), 4);

    // Outcomes agree with the expected class by their acceptance.
    assert_eq!(report.by_expected["good"]["good"], 3);
    assert_eq!(report.by_expected["defective"]["bad"], 1);
    assert_eq!(
        (
            report.agreement.good_accepted,
            report.agreement.defective_rejected
        ),
        (3, 1)
    );

    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["schema_version"], 3);
    assert!(json.get("verdict").is_none());
    assert!(json.get("inputs").is_none());
    assert_eq!(json["results"][4]["classification"], "unknown");
}

/// D6 of the real-world showcase: a dataset labelled only good/defective
/// (no expected outcomes) and classified by outcome. Outcomes that accept
/// or reject agree or disagree with the label; rework, review and
/// undecided decide nothing; `by_expected` keeps every result apart, the
/// invalid one included. One function for the CLI, the desktop and MCP.
#[test]
fn outcomes_agree_with_good_and_defective_labels_by_their_acceptance() {
    let session = outcomes_session();
    let folder = outcomes_example();
    let mut dataset = Dataset::load(&folder.join("parts.ovdata.json")).unwrap();
    for sample in &mut dataset.samples {
        sample.expected_outcome = None;
        sample.expected = match sample.name.as_str() {
            "nominal" | "rotated" | "marginal" => Expected::Good,
            "translated" | "debris" | "short_block" | "round" => Expected::Defective,
            _ => Expected::Unknown,
        };
    }
    let request = BatchRequest {
        input: id("image_path"),
        verdict: None,
        outcome: Some(id("outcome")),
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    let report = session
        .begin_batch(&dataset, &folder, &request, Budget::default())
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    let agrees = |name: &str| {
        report
            .results
            .iter()
            .find(|r| r.name == name)
            .unwrap()
            .agrees
    };
    assert_eq!(agrees("nominal"), Some(true)); // good, accepted
    assert_eq!(agrees("translated"), Some(false)); // defective, accepted: an escape
    assert_eq!(agrees("short_block"), Some(true)); // defective, rejected
    assert_eq!(agrees("debris"), None); // to_clean: rework decides nothing
    assert_eq!(agrees("marginal"), None); // unknown: review decides nothing
    assert_eq!(agrees("round"), None); // invalid
    let a = &report.agreement;
    assert_eq!(
        (
            a.good_accepted,
            a.good_rejected,
            a.defective_accepted,
            a.defective_rejected
        ),
        (2, 0, 1, 1)
    );
    assert_eq!(report.by_expected["good"]["good"], 2);
    assert_eq!(report.by_expected["good"]["unknown"], 1);
    assert_eq!(report.by_expected["defective"]["good"], 1);
    assert_eq!(report.by_expected["defective"]["to_clean"], 1);
    assert_eq!(report.by_expected["defective"]["bad"], 1);
    assert_eq!(report.by_expected["defective"]["invalid"], 1);
    assert!(report.confusion.is_empty());
}

/// G8 of the real-world showcase: inputs for every sample of a batch, over
/// the workflow's defaults; the sample input cannot be overridden.
#[test]
fn a_batch_takes_input_overrides_over_the_defaults() {
    let session = outcomes_session();
    let folder = outcomes_example();
    let dataset = Dataset::load(&folder.join("parts.ovdata.json")).unwrap();
    let marginal = dataset
        .samples
        .iter()
        .find(|s| s.name == "marginal")
        .unwrap()
        .id
        .clone();
    let run = |inputs: BTreeMap<InterfaceId, Literal>| {
        let request = BatchRequest {
            input: id("image_path"),
            verdict: None,
            outcome: Some(id("outcome")),
            samples: vec![marginal.clone()],
            inputs,
            variables: Default::default(),
        };
        session
            .begin_batch(&dataset, &folder, &request, Budget::default())
            .map(|job| job.execute(&CancellationToken::new(), |_| {}))
    };
    let default = run(BTreeMap::new()).unwrap();
    assert_eq!(
        default.results[0].classification.as_deref(),
        Some("unknown")
    );
    // Nothing is too close to the limit to decide any more.
    let decided = run(BTreeMap::from([(id("review_below"), Literal::Float(0.0))])).unwrap();
    assert_eq!(decided.results[0].classification.as_deref(), Some("good"));
    assert_eq!(decided.inputs[&id("review_below")], Literal::Float(0.0));
    let json = serde_json::to_value(&decided).unwrap();
    assert_eq!(json["inputs"]["review_below"], 0.0);
    // The sample's path always comes from the dataset.
    let refused = run(BTreeMap::from([(
        id("image_path"),
        Literal::String("nominal.pgm".into()),
    )]));
    assert!(refused.is_err());
    // An undeclared input is refused as for a run.
    assert!(run(BTreeMap::from([(id("nothing"), Literal::Int(1))])).is_err());
}

#[test]
fn an_undefined_outcome_or_a_wrong_output_is_refused_never_counted() {
    let session = outcomes_session();
    let folder = outcomes_example();
    let mut dataset = Dataset::load(&folder.join("parts.ovdata.json")).unwrap();
    let run = |dataset: &Dataset, request: &BatchRequest| {
        session.begin_batch(dataset, &folder, request, Budget::default())
    };
    let request = |verdict: Option<&str>, outcome: Option<&str>| BatchRequest {
        input: id("image_path"),
        verdict: verdict.map(id),
        outcome: outcome.map(id),
        samples: vec![SampleId("s000004".into())],
        inputs: Default::default(),
        variables: Default::default(),
    };
    // Both, or a non-string output: refused before anything runs.
    assert!(matches!(
        run(&dataset, &request(Some("pass"), Some("outcome"))),
        Err(SessionError::Batch(_))
    ));
    assert!(matches!(
        run(&dataset, &request(None, Some("block_area"))),
        Err(SessionError::Batch(m)) if m.contains("core.string")
    ));
    // The boolean verdict still works on the same workflow.
    let report = run(&dataset, &request(Some("pass"), None))
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    assert_eq!(report.results[0].outcome, Outcome::Rejected);

    // An outcome the dataset does not define makes the sample invalid.
    dataset
        .apply(
            &folder,
            DatasetEdit::SetOutcomes {
                outcomes: dataset
                    .outcomes
                    .iter()
                    .filter(|o| o.id != "to_clean")
                    .cloned()
                    .collect(),
            },
        )
        .unwrap_err();
    dataset
        .apply(
            &folder,
            DatasetEdit::SetExpectedOutcome {
                sample: SampleId("s000004".into()),
                outcome: None,
            },
        )
        .unwrap();
    dataset
        .apply(
            &folder,
            DatasetEdit::SetOutcomes {
                outcomes: dataset
                    .outcomes
                    .iter()
                    .filter(|o| o.id != "to_clean")
                    .cloned()
                    .collect(),
            },
        )
        .unwrap();
    let report = run(&dataset, &request(None, Some("outcome")))
        .unwrap()
        .execute(&CancellationToken::new(), |_| {});
    assert_eq!(report.results[0].outcome, Outcome::Invalid);
    assert!(
        report.results[0]
            .reason
            .as_ref()
            .unwrap()
            .contains("to_clean")
    );
    assert!(report.counts.by_outcome.is_empty());
}

#[test]
fn outcome_definitions_are_checked_and_a_manifest_without_them_stays_version_one() {
    let scratch = Scratch::new("outcome-format");
    let folder = scratch.0.as_path();
    let mut dataset = Dataset::new("plain");
    let file = folder.join("plain.ovdata.json");
    dataset.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"format_version\": 1"), "{text}");

    let loaded = Dataset::load(&outcomes_example().join("parts.ovdata.json")).unwrap();
    dataset.outcomes = loaded.outcomes.clone();
    dataset.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"format_version\": 2"));
    assert_eq!(Dataset::load(&file).unwrap(), dataset);

    let bad = |patch: &str| {
        let text = std::fs::read_to_string(outcomes_example().join("parts.ovdata.json"))
            .unwrap()
            .replacen("\"id\": \"to_clean\"", patch, 1);
        Dataset::from_json(&text).unwrap_err()
    };
    assert!(bad("\"id\": \"good\"").contains("defined twice"));
    assert!(bad("\"id\": \"To Clean\"").contains("is not an outcome id"));
    // A sample expecting an undefined outcome.
    assert!(bad("\"id\": \"to_wash\"").contains("does not define"));
    // A newer format is refused with a clear message.
    let newer = std::fs::read_to_string(outcomes_example().join("parts.ovdata.json"))
        .unwrap()
        .replace("\"format_version\": 2", "\"format_version\": 3");
    assert!(
        Dataset::from_json(&newer)
            .unwrap_err()
            .contains("version 3")
    );
}
