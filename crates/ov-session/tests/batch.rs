//! Datasets and batch execution through the public session API.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::{CancellationToken, InterfaceId, Registry};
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
        samples: Vec::new(),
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
        samples: Vec::new(),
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
        samples: Vec::new(),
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
        samples: vec![debris.clone(), nominal.clone()],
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
