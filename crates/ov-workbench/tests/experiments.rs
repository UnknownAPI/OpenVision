//! Old experiments are listed and cleaned up inside their folder only; a
//! profile or a recording that is stopped ends as stopped and keeps nothing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_core::{CancellationToken, Registry};
use ov_data::{Watch, unwatched};
use ov_workbench::{Request, Workbench};
use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("ov-bench-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn file(&self, name: &str, content: &[u8]) -> String {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bench() -> Workbench {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Workbench::new(Arc::new(registry))
}

fn ask(request: Value) -> Result<Value, ov_core::data::DataError> {
    let request: Request = serde_json::from_value(request).unwrap();
    unwatched(|watch| bench().ask(request, watch))
}

fn stopped(request: Value) -> Result<Value, ov_core::data::DataError> {
    let request: Request = serde_json::from_value(request).unwrap();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let watch = Watch {
        cancel: &cancel,
        progress: &|_, _| {},
    };
    bench().ask(request, &watch)
}

fn workflow() -> Vec<u8> {
    json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Sum",
        "inputs": {}, "outputs": {"sum": {"type": "core.float", "source": {"node": "sum", "port": "result"}}},
        "nodes": {"sum": {"type": "std.math.add", "type_version": 1,
                          "inputs": {"a": {"const": 1.0}, "b": {"const": 2.0}}}}
    })
    .to_string()
    .into_bytes()
}

fn listed(list: &Value) -> Vec<String> {
    let all = list["experiments"].as_array().unwrap();
    all.iter()
        .map(|e| e["path"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn old_experiments_are_listed_and_deleted_inside_their_folder_only() {
    let at = Folder::new("cleanup");
    let outside = Folder::new("cleanup-outside");
    let flow = at.file("sum.ovflow.json", &workflow());
    let original = std::fs::read(&flow).unwrap();
    for (name, to) in [
        ("first", "first.ovexp.json"),
        ("second", "tries/second.ovexp.json"),
    ] {
        std::fs::create_dir_all(at.0.join("tries")).unwrap();
        ask(json!({"op": "experiment_create", "workflow": flow, "name": name, "to": at.path(to)}))
            .unwrap();
    }
    // Named like one, but a workflow; and one of another folder.
    at.file("fake.ovexp.json", &workflow());
    let elsewhere = outside.file(
        "away.ovexp.json",
        &std::fs::read(at.path("first.ovexp.json")).unwrap(),
    );
    let folder = at.0.to_string_lossy().into_owned();

    let list = ask(json!({"op": "experiments", "folder": folder})).unwrap();
    let mut paths = listed(&list);
    paths.sort();
    assert_eq!(paths, ["first.ovexp.json", "tries/second.ovexp.json"]);
    let first = &list["experiments"][0];
    assert!(first["bytes"].as_u64().unwrap() > 0 && first["modified"].as_u64().is_some());
    assert!(["first", "second"].contains(&first["name"].as_str().unwrap()));
    assert_eq!(
        list["bytes"].as_u64().unwrap(),
        (list["experiments"].as_array().unwrap().iter())
            .map(|e| e["bytes"].as_u64().unwrap())
            .sum::<u64>()
    );

    // Refused, and then nothing at all is deleted.
    let away = format!("../{}", outside.0.file_name().unwrap().to_string_lossy());
    for (paths, code) in [
        (
            json!(["first.ovexp.json", format!("{away}/away.ovexp.json")]),
            "not-an-experiment",
        ),
        (
            json!(["first.ovexp.json", "fake.ovexp.json"]),
            "not-an-experiment",
        ),
        (
            json!(["first.ovexp.json", "sum.ovflow.json"]),
            "not-an-experiment",
        ),
        (json!([elsewhere]), "not-an-experiment"),
        (json!(["first.ovexp.json", "gone.ovexp.json"]), "not-found"),
        (json!([]), "nothing-chosen"),
    ] {
        let refused = ask(json!({"op": "experiment_delete", "folder": folder, "paths": paths}));
        assert_eq!(refused.unwrap_err().code, code, "{paths}");
        assert!(at.0.join("first.ovexp.json").exists());
    }
    assert!(PathBuf::from(&elsewhere).exists());

    let left =
        ask(json!({"op": "experiment_delete", "folder": folder, "paths": ["first.ovexp.json"]}))
            .unwrap();
    assert_eq!(left["deleted"], json!(["first.ovexp.json"]));
    assert_eq!(listed(&left), ["tries/second.ovexp.json"]);
    assert!(!at.0.join("first.ovexp.json").exists());
    assert!(at.0.join("fake.ovexp.json").exists());
    assert_eq!(
        std::fs::read(&flow).unwrap(),
        original,
        "the workflow is untouched"
    );
}

#[test]
fn a_stopped_profile_or_recording_says_so_and_keeps_nothing() {
    let at = Folder::new("stopped");
    let flow = at.file("sum.ovflow.json", &workflow());
    let profile = stopped(json!({"op": "profile", "workflow": flow, "warmup": 2}));
    assert_eq!(profile.unwrap_err().code, "cancelled");
    let to = at.path("run.ovrecording");
    let recording = stopped(json!({"op": "record", "workflow": flow, "to": to}));
    assert_eq!(recording.unwrap_err().code, "cancelled");
    assert!(!PathBuf::from(&to).exists(), "nothing was kept");
    // Not stopped, both answer.
    assert!(ask(json!({"op": "profile", "workflow": flow})).is_ok());
    assert!(ask(json!({"op": "record", "workflow": flow, "to": to})).is_ok());
}

/// A person's decisions are refused by the service to an agent, whatever
/// adapter passes the request on, and nothing is touched.
#[test]
fn an_agent_is_refused_what_only_a_person_decides() {
    let folder = Folder::new("agent");
    let old = folder.file("old.ovexp.json", b"{}");
    let requests = [
        json!({"op": "experiment_promote", "experiment": folder.path("part.ovexp.json"),
            "expected_content_hash": "fnv1a64:0000000000000000"}),
        json!({"op": "experiment_delete", "folder": folder.path(""), "paths": ["old.ovexp.json"]}),
        json!({"op": "git_commit", "folder": folder.path(""), "message": "x", "index": "x"}),
        json!({"op": "download", "id": "squeezenet1.0-12", "folder": folder.path("pretrained"),
            "licence": "x"}),
    ];
    for request in requests {
        let parsed: Request = serde_json::from_value(request.clone()).unwrap();
        assert!(parsed.person_only(), "{request}");
        let e = unwatched(|watch| bench().for_agent().ask(parsed, watch)).unwrap_err();
        assert_eq!(e.code, "person-required", "{request}");
    }
    assert_eq!(std::fs::read(&old).unwrap(), b"{}");
    assert!(!folder.0.join("pretrained").exists());
    // An agent still reads and tries things.
    let listed: Request =
        serde_json::from_value(json!({"op": "experiments", "folder": folder.path("")})).unwrap();
    assert!(!listed.person_only());
    assert!(unwatched(|watch| bench().for_agent().ask(listed, watch)).is_ok());
}
