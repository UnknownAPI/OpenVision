//! The table of operations, asked as a command line or an agent asks it:
//! JSON in, JSON out.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;

use common::*;
use ov_core::CancellationToken;
use ov_data::{Author, RunHost, Watch, error};
use ov_eval::service::Desk;
use ov_train::service::{Installed, Request, TrainingDesk, TrainingNeeds};
use serde_json::{Value, json};

struct Asking {
    desk: Desk,
    training: TrainingDesk,
    path: std::path::PathBuf,
    by: Author,
}

impl Asking {
    fn new(root: &Path) -> Self {
        Self {
            desk: Desk::new(registry(), RunHost::default()),
            training: TrainingDesk::new(Installed::default()),
            path: root.join("sides"),
            by: me(),
        }
    }

    fn ask(&self, request: Value) -> ov_data::Result<Value> {
        let request: Request = match serde_json::from_value(request) {
            Ok(r) => r,
            Err(e) => return error("unreadable", e.to_string()),
        };
        let watch = Watch {
            cancel: &CancellationToken::new(),
            progress: &|_, _| {},
        };
        (self.training).ask(&self.desk, &self.path, request, &self.by, &watch)
    }

    fn ok(&self, request: Value) -> Value {
        let shown = request.to_string();
        self.ask(request).unwrap_or_else(|e| panic!("{shown}: {e}"))
    }

    fn code(&self, request: Value) -> String {
        self.ask(request).unwrap_err().code
    }

    fn wait(&self, id: &str) -> Value {
        loop {
            let d = self.ok(json!({"op": "experiment", "experiment": id}));
            let status = d["state"]["status"].as_str().unwrap().to_owned();
            if ["completed", "failed", "cancelled", "interrupted"].contains(&status.as_str()) {
                return d;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[test]
fn from_a_dataset_to_a_released_model() {
    let root = folder();
    drop(dataset(&root.0));
    let mut a = Asking::new(&root.0);

    let backends = a.ok(json!({"op": "backends"}));
    assert_eq!(backends[0]["id"], "example.training");
    assert_eq!(
        backends[0]["architectures"][0]["tasks"][0],
        "classification"
    );
    let e = a.ok(json!({"op": "environment", "backend": "example.training"}));
    assert_eq!(e["environment"]["devices"][0]["id"], "cpu");

    let tasks = a.ok(json!({"op": "tasks"}));
    let of = |task: &str| {
        let all = tasks.as_array().unwrap();
        all.iter().find(|t| t["task"] == task).unwrap().clone()
    };
    assert_eq!(of("classification")["training"], 36);
    assert_eq!(of("classification")["validation"], 12);
    assert!(of("detection")["problem"].is_string(), "{tasks}");

    let mut outline = a.ok(json!({"op": "outline", "task": "classification"}));
    assert_eq!(outline["data"]["test"], json!(["test"]));
    outline["parameters"]["epochs"] = json!(60);
    outline["picture"] = json!({"width": 10, "height": 8, "fit": "stretch"});
    let review = a.ok(json!({"op": "review", "definition": outline}));
    assert!(review["check"].is_null());
    let review = a.ok(json!({"op": "review", "definition": outline, "thorough": true}));
    assert!(review["check"].is_object());

    let made = a.ok(json!({"op": "create", "definition": outline}));
    assert_eq!(made["state"]["status"], "draft");
    let begun = a.ok(json!({"op": "start", "experiment": "t0001"}));
    assert_ne!(begun["status"], "draft");
    let done = a.wait("t0001");
    assert_eq!(done["state"]["status"], "completed", "{done}");
    assert_eq!(
        a.code(json!({"op": "start", "experiment": "t0001"})),
        "experiment-ran"
    );
    let line = &a.ok(json!({"op": "experiments"}))[0];
    assert!(line["best"]["accuracy"].as_f64().unwrap() > 0.9, "{line}");
    let curves = a.ok(json!({"op": "curves", "experiment": "t0001"}));
    assert_eq!(curves["training.loss"].as_array().unwrap().len(), 60);

    let model = a.ok(json!({"op": "export", "experiment": "t0001"}));
    assert_eq!(model["stage"], "compatible");
    assert_eq!(
        a.code(json!({"op": "approve", "model": "m0001"})),
        "not-evaluated"
    );
    let test = json!({"condition": {"is": "partition", "partition": "test"}});
    let evidence = a.ok(json!({"op": "evaluate", "model": "m0001", "query": test}));
    assert_eq!(
        (&evidence["trained_with"], &evidence["chosen_with"]),
        (&json!(0), &json!(0))
    );

    // An agent decides nothing that is for a person.
    a.by = Author::agent("a program");
    for op in [
        json!({"op": "approve", "model": "m0001"}),
        json!({"op": "retire", "model": "m0001"}),
        json!({"op": "delete_model", "model": "m0001"}),
        json!({"op": "delete_experiment", "experiment": "t0001"}),
        json!({"op": "delete_checkpoint", "experiment": "t0001", "file": "x"}),
        json!({"op": "transfer", "experiment": "t0001", "allow": true}),
        json!({"op": "clean", "delete": true}),
    ] {
        assert_eq!(a.code(op), "person-required");
    }
    a.by = me();
    let released = a.ok(json!({"op": "approve", "model": "m0001", "note": "fine"}));
    assert_eq!(released["stage"], "approved");
    let model = released["model"].as_str().unwrap();
    assert_eq!(a.ok(json!({"op": "approved"}))[model]["id"], "m0001");

    let report = a.ok(json!({"op": "report", "experiments": ["t0001"]}));
    let report = report.as_str().unwrap();
    assert!(
        report.contains("partition test was kept for tests"),
        "{report}"
    );
    assert!(report.contains("(12 samples)"), "{report}");
    assert!(
        a.ok(json!({"op": "transfer", "experiment": "t0001"}))
            .is_null()
    );
}

#[test]
fn several_trainings_wait_for_one_another_and_end_with_the_program() {
    let root = folder();
    drop(dataset(&root.0));
    let a = Asking::new(&root.0);
    let d = serde_json::to_value(definition(json!({"epochs": 100_000}))).unwrap();
    for _ in 0..3 {
        a.ok(json!({"op": "create", "definition": d}));
    }
    for id in ["t0001", "t0002", "t0003"] {
        a.ok(json!({"op": "start", "experiment": id}));
    }
    let status = |id: &str| {
        let d = a.ok(json!({"op": "experiment", "experiment": id}));
        d["state"]["status"].as_str().unwrap().to_owned()
    };
    while ["t0001", "t0002", "t0003"]
        .iter()
        .all(|id| status(id) != "running")
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let states: Vec<String> = ["t0001", "t0002", "t0003"].map(status).into();
    assert_eq!(
        states.iter().filter(|s| *s == "queued").count(),
        2,
        "{states:?}"
    );
    let waiting = ["t0001", "t0002", "t0003"]
        .into_iter()
        .find(|id| status(id) == "queued")
        .unwrap();
    a.ok(json!({"op": "cancel", "experiment": waiting}));
    assert_eq!(a.wait(waiting)["state"]["status"], "cancelled");
    // The program closes: whatever it trained is told to stop.
    let path = a.path.clone();
    drop(a);
    let a = Asking {
        path,
        ..Asking::new(&root.0)
    };
    for id in ["t0001", "t0002", "t0003"] {
        assert_eq!(a.wait(id)["state"]["status"], "cancelled");
    }
}

#[test]
fn what_an_operation_needs_is_told_apart() {
    let needs = |r: Value| serde_json::from_value::<Request>(r).unwrap().needs();
    let t = |r: Value| needs(r);
    assert_eq!(t(json!({"op": "experiments"})), TrainingNeeds::Read);
    assert_eq!(
        t(json!({"op": "start", "experiment": "t0001"})),
        TrainingNeeds::Train
    );
    assert_eq!(
        t(json!({"op": "export", "experiment": "t0001"})),
        TrainingNeeds::Train
    );
    assert_eq!(
        t(json!({"op": "approve", "model": "m0001"})),
        TrainingNeeds::Person
    );
    assert_eq!(t(json!({"op": "clean"})), TrainingNeeds::Read);
    assert_eq!(
        t(json!({"op": "clean", "delete": true})),
        TrainingNeeds::Person
    );
    assert!(serde_json::from_value::<Request>(json!({"op": "select", "budgt": 5})).is_err());
}

#[test]
fn an_export_that_ended_with_its_program_leaves_nothing_in_the_way() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 5})));
    // As it is when the program was ended in the middle of an export.
    let begun = d.root().join("experiments/models/m0001");
    std::fs::create_dir_all(begun.join("export")).unwrap();
    std::fs::write(begun.join("export/half.onnx"), [0; 100]).unwrap();
    let file = trial.folder().join("state.json");
    let whole: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let exporting = |beat: u64| {
        let mut state = whole.clone();
        state["status"] = json!("exporting");
        state["beat"] = json!(beat);
        std::fs::write(&file, state.to_string()).unwrap();
    };
    let a = Asking::new(&root.0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // It may still be at work: nothing is taken away from it.
    exporting(now);
    assert_eq!(
        a.ok(json!({"op": "clean", "delete": true}))["folders"],
        json!([])
    );
    assert!(begun.exists());

    exporting(now - 3600);
    let shown = a.ok(json!({"op": "experiment", "experiment": "t0001"}));
    assert_eq!(shown["state"]["status"], "completed", "{shown}");
    assert_eq!(shown["state"]["failure"]["during"], "exporting");
    assert_eq!(a.ok(json!({"op": "models"})), json!([]));
    let cleaned = a.ok(json!({"op": "clean", "delete": true}));
    assert_eq!(cleaned["folders"].as_array().unwrap().len(), 1);
    assert!(cleaned["bytes"].as_u64().unwrap() >= 100);
    assert!(!begun.exists());
    let model = a.ok(json!({"op": "export", "experiment": "t0001"}));
    assert_eq!(model["stage"], "compatible");
}

#[test]
fn a_dataset_stays_as_small_as_what_is_kept_in_it() {
    let root = folder();
    drop(dataset(&root.0));
    let a = Asking::new(&root.0);
    let d = serde_json::to_value(definition(json!({"epochs": 12}))).unwrap();
    let experiments = a.path.join("experiments");
    let mut sizes = Vec::new();
    let reading = std::sync::atomic::AtomicBool::new(true);
    std::thread::scope(|scope| {
        // Whoever looks on disturbs nothing and is never told nonsense.
        let readers: Vec<_> = (0..3)
            .map(|_| {
                scope.spawn(|| {
                    let mut asked = 0;
                    while reading.load(std::sync::atomic::Ordering::Relaxed) {
                        a.ok(json!({"op": "experiments"}));
                        a.ok(json!({"op": "models"}));
                        asked += 1;
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    asked
                })
            })
            .collect();
        // Also when a check below fails.
        let end = Ended(&reading);
        for round in 1..=12 {
            let id = format!("t{round:04}");
            a.ok(json!({"op": "create", "definition": d}));
            a.ok(json!({"op": "start", "experiment": id}));
            // Every third one is stopped, if that is still possible.
            let stopped = round % 3 == 0;
            if stopped {
                a.ok(json!({"op": "cancel", "experiment": id}));
            }
            let done = a.wait(&id);
            let status = done["state"]["status"].as_str().unwrap();
            assert!(status == "completed" || stopped, "{done}");
            let kept = done["state"]["checkpoints"].as_array().unwrap().len();
            assert!(kept <= 4, "{kept} checkpoints are kept");
            let on_disk = std::fs::read_dir(experiments.join(&id).join("checkpoints"))
                .map_or(0, Iterator::count);
            assert_eq!(on_disk, kept, "what is written down is what there is");
            if status == "completed" {
                let model = a.ok(json!({"op": "export", "experiment": id}));
                a.ok(json!({"op": "delete_model", "model": model["id"]}));
            }
            a.ok(json!({"op": "delete_experiment", "experiment": id}));
            a.ok(json!({"op": "clean", "delete": true}));
            sizes.push(size(&experiments));
        }
        drop(end);
        for r in readers {
            assert!(r.join().unwrap() > 0);
        }
    });
    assert_eq!(sizes.first(), sizes.last(), "{sizes:?}");
    assert!(!experiments.join("running").exists());
}

struct Ended<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

fn size(path: &Path) -> u64 {
    (std::fs::read_dir(path).into_iter().flatten().flatten())
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// What waits is what is there, and leads to the samples meant.
#[test]
fn the_journey_says_what_waits_and_where() {
    let root = folder();
    drop(dataset(&root.0));
    let mut a = Asking::new(&root.0);
    let step = |journey: &Value, id: &str| {
        let all = journey["steps"].as_array().unwrap();
        all.iter().find(|s| s["step"] == id).unwrap().clone()
    };
    let asked = |a: &Asking, request: Value| {
        let request = serde_json::from_value(request).unwrap();
        ov_data::unwatched(|w| a.desk.ask(&a.path, None, request, &a.by, w)).unwrap()
    };

    let frozen = a.ok(json!({"op": "journey"}));
    for id in [
        "images", "classes", "annotate", "review", "divide", "freeze",
    ] {
        assert_eq!(step(&frozen, id)["standing"], "done", "{id}: {frozen}");
    }
    assert_eq!(step(&frozen, "train")["standing"], "optional");
    assert_eq!(frozen["next"], "evaluate");

    // A sample that is known no more, and in no partition.
    let page = asked(&a, json!({"op": "page", "limit": 1}));
    let sample = &page["rows"][0];
    let whole = asked(&a, json!({"op": "sample", "sample": sample["id"]}));
    let class = &whole["annotations"][0]["class"];
    asked(
        &a,
        json!({"op": "edit", "edit": {"edit": "label", "samples": [sample["id"]], "class": class, "present": false}}),
    );
    let left = a.ok(json!({"op": "journey"}));
    let annotate = step(&left, "annotate");
    assert_eq!(
        (&annotate["standing"], &annotate["count"]),
        (&json!("open"), &json!(1))
    );
    let found = asked(&a, json!({"op": "page", "query": annotate["samples"]}));
    assert_eq!(
        (&found["total"], &found["rows"][0]["id"]),
        (&json!(1), &sample["id"])
    );
    assert_eq!(step(&left, "freeze")["standing"], "open");
    assert_eq!(left["next"], "annotate");

    // Nothing yet: pictures first, and what needs them waits for them.
    let empty = root.0.join("empty");
    let create = serde_json::from_value(json!({"op": "create", "name": "New"})).unwrap();
    ov_data::unwatched(|w| a.desk.ask(&empty, None, create, &a.by, w)).unwrap();
    a.path = empty;
    let new = a.ok(json!({"op": "journey"}));
    assert_eq!(new["next"], "images");
    for id in [
        "annotate", "divide", "leakage", "freeze", "train", "evaluate", "improve",
    ] {
        assert_eq!(step(&new, id)["standing"], "later", "{id}");
    }
}
