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
