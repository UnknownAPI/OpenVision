//! The whole way of a model, with the training backend of the example
//! extension: a dataset, an experiment, a model that is proven, evaluated
//! and approved. No framework, no Python and no graphics card take part.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use ov_core::CancellationToken;
use ov_core::data::SampleId;
use ov_data::{Author, Condition, DataEdit, Dataset, RunHost, Watch, unwatched};
use ov_train::experiment::{Definition, Status, Trial};
use ov_train::models::{Candidate, ExportRequest, Stage, VariantRequest};
use serde_json::{Value, json};

#[test]
fn a_model_is_trained_proven_evaluated_and_approved() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 30})));
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Completed);
    let used = state.data.as_ref().unwrap();
    assert_eq!((used.training, used.validation), (36, 12));
    assert_eq!(used.classes["left"], 18);
    let outcome = state.outcome.as_ref().unwrap();
    assert_eq!(outcome.best.values["accuracy"], Some(1.0));
    assert_eq!(outcome.selected_by.as_deref(), Some("accuracy"));
    // Everything that was left out is written down.
    let full = trial.definition();
    assert_eq!(full.device.as_deref(), Some("cpu"));
    assert_eq!(full.parameters.len(), 3);
    let events = trial.events().unwrap();
    assert!(events.len() > 30);
    // The loss falls: it learned.
    let losses: Vec<f64> = events
        .iter()
        .filter_map(|e| match &e.event {
            ov_core::training::TrainingEvent::Metrics { part, values, .. }
                if part == "training" =>
            {
                values["loss"]
            }
            _ => None,
        })
        .collect();
    assert!(losses[losses.len() - 1] < losses[0] / 2.0, "{losses:?}");

    let mut model = export(&d, &trial).unwrap();
    let check = model.model.verification.clone().unwrap();
    assert_eq!(check.problems, Vec::<String>::new());
    assert_eq!(
        (model.id(), model.model.stage),
        ("m0001", Stage::Compatible)
    );
    assert_eq!((check.pictures, check.from_files), (8, 8));
    assert_eq!(check.input.unwrap().largest, 0.0);
    assert!(check.outputs["scores"].largest <= check.outputs["scores"].allowed.unwrap());
    assert_eq!(model.model.model, "trained.sides_2");
    assert_eq!(trial.state().unwrap().status, Status::Exported);

    // Nobody can approve what nobody evaluated.
    let early = model.approve(&d, &me(), "").unwrap_err();
    assert_eq!(early.code, "not-evaluated");
    // Samples it was chosen with prove nothing.
    let host = RunHost::default();
    let own = unwatched(|w| {
        model.evaluate(
            &d,
            &evaluation(&model.clone(), "validation"),
            &host,
            &me(),
            w,
        )
    })
    .unwrap();
    assert_eq!((own.chosen_with, own.independent()), (12, false));
    assert_eq!(model.model.stage, Stage::Compatible);
    let other =
        unwatched(|w| model.evaluate(&d, &evaluation(&model.clone(), "test"), &host, &me(), w))
            .unwrap();
    assert!(other.independent() && other.model_only);
    assert_eq!(model.model.stage, Stage::Evaluated);
    let study = ov_eval::Study::open(&d, &other.study).unwrap();
    let summary = study.summary().unwrap();
    let accuracy = summary.levels[0].metric("labels.accuracy").unwrap();
    assert_eq!(accuracy.counts, Some((12, 12)));

    let agent = Author::agent("a program");
    assert_eq!(
        model.approve(&d, &agent, "").unwrap_err().code,
        "person-required"
    );
    model.approve(&d, &me(), "released").unwrap();

    // Another version takes its place, and the first one can come back.
    let mut second = export(&d, &trial).unwrap();
    assert_eq!(second.model.version, "2");
    unwatched(|w| second.evaluate(&d, &evaluation(&second.clone(), "test"), &host, &me(), w))
        .unwrap();
    second.approve(&d, &me(), "").unwrap();
    let mut first = Candidate::open(&d, "m0001").unwrap();
    assert_eq!(first.model.stage, Stage::Retired);
    first.approve(&d, &me(), "back again").unwrap();
    assert_eq!(
        ov_train::models::approved(&d)["trained.sides_2"].id(),
        "m0001"
    );
    assert_eq!(first.delete(&me()).unwrap_err().code, "model-approved");
}

#[test]
fn a_locked_partition_is_never_learned_from() {
    let root = folder();
    let d = dataset(&root.0);
    let mut wrong = definition(json!({}));
    wrong.data.training = Condition::partition("test").into();
    wrong.data.test = Vec::new();
    let review = |d: &Dataset, x: &Definition, thorough| {
        unwatched(|w| Trial::review(d, x.clone(), &backends(d), thorough, &me(), w))
    };
    assert_eq!(
        review(&d, &wrong, true).unwrap_err().code,
        "partition-locked"
    );
    let good = review(&d, &definition(json!({"epochs": 2})), true).unwrap();
    assert_eq!(good.data.training.samples, 36);
    assert_eq!(
        good.check.unwrap().facts["weights"],
        json!(2 * (3 * 80 + 1))
    );
    // Not one file of the test partition was prepared.
    let prepared = std::fs::read_dir(d.root().join("experiments/prepared")).unwrap();
    let folder = prepared.flatten().next().unwrap().path();
    let about: Value =
        serde_json::from_slice(&std::fs::read(folder.join("data.json")).unwrap()).unwrap();
    for part in ["training", "validation"] {
        for s in about["parts"][part].as_array().unwrap() {
            let id = s["id"].as_str().unwrap();
            let sample = d
                .version("v0001")
                .unwrap()
                .get(&SampleId::from(id))
                .unwrap();
            assert_ne!(sample.partition.as_deref(), Some("test"));
        }
    }
}

fn lock(d: &mut Dataset, partition: &str) {
    let lock = DataEdit::LockPartition {
        partition: partition.into(),
        locked: true,
        reason: "for a test".into(),
    };
    d.apply(&lock, &me(), None).unwrap();
}

fn variant(d: &Dataset, model: &Candidate) -> ov_data::Result<Candidate> {
    let request = VariantRequest {
        model: model.id().into(),
        variant: "int8".into(),
        calibration: None,
    };
    unwatched(|w| Candidate::variant(d, d.registry(), &request, &me(), w))
}

/// The lock is younger than the version, the training and the model.
#[test]
fn what_was_locked_since_reaches_no_worker() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 5})));
    let model = export(&d, &trial).unwrap();
    lock(&mut d, "validation");
    let x = definition(json!({"epochs": 5}));
    let all = backends(&d);
    let review = unwatched(|w| Trial::review(&d, x.clone(), &all, true, &me(), w));
    assert_eq!(review.unwrap_err().code, "partition-locked");
    let next = Trial::create(&d, x, Default::default(), &all, &me()).unwrap();
    let run = unwatched(|w| next.run(&mut d, &all, &me(), w));
    assert_eq!(run.unwrap_err().code, "partition-locked");
    assert!(next.state().unwrap().data.is_none());
    assert_eq!(export(&d, &trial).unwrap_err().code, "partition-locked");
    assert_eq!(variant(&d, &model).unwrap_err().code, "partition-locked");
    assert_eq!(trial.state().unwrap().status, Status::Exported);
}

#[test]
fn a_version_is_no_way_to_another_folder() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 5})));
    for (model, version) in [
        (None, Some("/../../../evil")),
        (None, Some("..")),
        (None, Some("1\\..\\evil")),
        (Some("a/../../evil"), None),
    ] {
        let request = ExportRequest {
            experiment: trial.id().into(),
            checkpoint: None,
            model: model.map(String::from),
            version: version.map(String::from),
        };
        let made = unwatched(|w| Candidate::export(&d, d.registry(), &request, &me(), w));
        assert_eq!(made.unwrap_err().code, "invalid-name");
    }
    assert!(Candidate::list(&d).is_empty());
}

/// Two programs are asked to run the same experiment while a third one
/// trains.
#[test]
fn an_experiment_is_run_once() {
    let root = folder();
    let mut d = dataset(&root.0);
    let all = backends(&d);
    let create = |d: &Dataset, epochs: u32| {
        let x = definition(json!({"epochs": epochs}));
        Trial::create(d, x, Default::default(), &all, &me()).unwrap()
    };
    let (long, short) = (create(&d, 100_000), create(&d, 3));
    let path = d.root().to_path_buf();
    let in_thread = |trial: &Trial| {
        let (trial, path, all) = (trial.clone(), path.clone(), all.clone());
        std::thread::spawn(move || {
            let mut d = Dataset::open(&path, registry()).unwrap();
            unwatched(|w| trial.run(&mut d, &all, &me(), w))
        })
    };
    let until = |trial: &Trial, status: Status| {
        while trial.state().unwrap().status != status {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let first = in_thread(&long);
    until(&long, Status::Running);
    let both = [in_thread(&short), in_thread(&short)];
    until(&short, Status::Queued);
    let third = unwatched(|w| short.run(&mut d, &all, &me(), w));
    assert_eq!(third.unwrap_err().code, "experiment-busy");
    long.cancel().unwrap();
    assert_eq!(first.join().unwrap().unwrap_err().code, "cancelled");
    let done = both.map(|t| t.join().unwrap().map_err(|e| e.code));
    assert_eq!(done.iter().filter(|r| r.is_ok()).count(), 1, "{done:?}");
    assert!(
        done.iter()
            .any(|r| matches!(r, Err(c) if c == "experiment-busy"))
    );
    assert_eq!(short.state().unwrap().status, Status::Completed);
}

#[test]
fn too_much_on_the_disk_is_told_as_that() {
    let root = folder();
    let mut d = dataset(&root.0);
    let all = backends(&d);
    let mut x = definition(json!({"epochs": 100_000}));
    x.budget.disk_mb = Some(1);
    let trial = Trial::create(&d, x, Default::default(), &all, &me()).unwrap();
    std::fs::write(trial.folder().join("large"), vec![0; 3 << 20]).unwrap();
    let failed = unwatched(|w| trial.run(&mut d, &all, &me(), w)).unwrap_err();
    assert_eq!(failed.code, "disk-budget-exceeded");
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Failed);
    assert_eq!(state.failure.unwrap().code, "disk-budget-exceeded");
}

#[test]
fn what_cannot_be_is_refused_before_anything_runs() {
    let root = folder();
    let d = dataset(&root.0);
    let refused = |change: &dyn Fn(&mut Definition)| {
        let mut x = definition(json!({}));
        change(&mut x);
        let made = Trial::create(&d, x, Default::default(), &backends(&d), &me());
        made.unwrap_err().code
    };
    assert_eq!(
        refused(&|x| x.backend = "none".into()),
        "unknown-training-backend"
    );
    assert_eq!(
        refused(&|x| x.architecture = "a".into()),
        "unknown-architecture"
    );
    assert_eq!(refused(&|x| x.name = " ".into()), "invalid-parameter");
    assert_eq!(
        refused(&|x| x.precision = Some("fp16".into())),
        "unsupported-precision"
    );
    assert_eq!(refused(&|x| x.picture.width = Some(4)), "invalid-size");
    assert_eq!(
        refused(&|x| x.select = Some("luck".into())),
        "invalid-parameter"
    );
    assert_eq!(
        refused(&|x| x.data.task = ov_core::training::TrainingTask::Text),
        "wrong-task"
    );
    assert!(Trial::list(&d).is_empty());
}

#[test]
fn another_device_is_an_error_and_not_the_processor() {
    let root = folder();
    let mut d = dataset(&root.0);
    let mut x = definition(json!({}));
    x.device = Some("cuda:0".into());
    let all = backends(&d);
    let trial = Trial::create(&d, x, Default::default(), &all, &me()).unwrap();
    let failed = unwatched(|w| trial.run(&mut d, &all, &me(), w)).unwrap_err();
    assert_eq!(failed.code, "device-unavailable");
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Failed);
    assert_eq!(state.failure.unwrap().code, "device-unavailable");
    assert!(state.checkpoints.is_empty());
    // It stays as it is.
    let again = unwatched(|w| trial.run(&mut d, &all, &me(), w)).unwrap_err();
    assert_eq!(again.code, "experiment-ran");
}

#[test]
fn a_training_is_stopped_and_gone_on_with() {
    let root = folder();
    let mut d = dataset(&root.0);
    let all = backends(&d);
    let long = definition(json!({"epochs": 100_000}));
    let trial = Trial::create(&d, long, Default::default(), &all, &me()).unwrap();
    let other = trial.clone();
    // Somebody else asks for it, as another program would.
    let asked = std::thread::spawn(move || {
        while other.state().unwrap().checkpoints.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        other.cancel().unwrap();
    });
    let token = CancellationToken::new();
    let watch = Watch {
        cancel: &token,
        progress: &|_, _| {},
    };
    let stopped = trial.run(&mut d, &all, &me(), &watch).unwrap_err();
    asked.join().unwrap();
    assert_eq!(stopped.code, "cancelled");
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Cancelled);
    assert!(!state.checkpoints.is_empty());
    assert_eq!(export(&d, &trial).unwrap_err().code, "not-trained");

    let mut on = definition(json!({"epochs": 3}));
    on.resume = Some(ov_train::experiment::Resume {
        experiment: trial.id().into(),
        checkpoint: None,
    });
    let next = trained(&mut d, on.clone());
    let state = next.state().unwrap();
    assert!(state.data.unwrap().reused);
    assert_eq!(state.status, Status::Completed);
    // Other data, another picture: nothing to go on from.
    on.picture.width = Some(20);
    let trial = Trial::create(&d, on, Default::default(), &all, &me()).unwrap();
    let refused = unwatched(|w| trial.run(&mut d, &all, &me(), w)).unwrap_err();
    assert_eq!(refused.code, "incompatible-checkpoint");
}

#[test]
fn a_changed_checkpoint_or_model_is_noticed() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 5})));
    let mut model = export(&d, &trial).unwrap();
    let request = VariantRequest {
        model: model.id().into(),
        variant: "int8".into(),
        calibration: None,
    };
    let none = unwatched(|w| Candidate::variant(&d, d.registry(), &request, &me(), w));
    assert_eq!(none.unwrap_err().code, "unsupported-variant");
    assert_eq!(trial.state().unwrap().status, Status::Exported);

    unwatched(|w| {
        model.evaluate(
            &d,
            &evaluation(&model.clone(), "test"),
            &RunHost::default(),
            &me(),
            w,
        )
    })
    .unwrap();
    let folder = d.root().join("experiments/models/m0001");
    let file = folder.join("sides_2-1.exmodel.json");
    assert!(
        file.is_file(),
        "{:?}",
        std::fs::read_dir(&folder).unwrap().collect::<Vec<_>>()
    );
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        text.replace("linear classifier", "linear Classifier"),
    )
    .unwrap();
    assert_eq!(
        model.approve(&d, &me(), "").unwrap_err().code,
        "model-changed"
    );

    let best = trial.state().unwrap().outcome.unwrap().best.file;
    std::fs::write(trial.folder().join(&best), "{}").unwrap();
    assert_eq!(export(&d, &trial).unwrap_err().code, "checkpoint-changed");
    // The failed export left nothing, and the training is still one.
    assert_eq!(Candidate::list(&d).len(), 1);
    assert_eq!(trial.state().unwrap().status, Status::Exported);
}

#[test]
fn prepared_pictures_are_what_an_inspection_sees() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 1})));
    let contract = trial.contract().unwrap();
    assert_eq!(contract.test[0].partition, "test");
    assert!(contract.test[0].locked);
    let samples = trial.samples().unwrap();
    assert_eq!((samples.training.len(), samples.validation.len()), (36, 12));
}
