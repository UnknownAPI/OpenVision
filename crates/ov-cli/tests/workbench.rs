//! Recorded runs, previews, experiments, comparisons, projects and tasks from
//! the command line, with the programs that are shipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// Exit code and answer of a command with `--json`.
fn ov(folder: &Path, args: &[&str]) -> (i32, Value) {
    let done = Command::new(env!("CARGO_BIN_EXE_ov"))
        .current_dir(folder)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let text = String::from_utf8(done.stdout).unwrap();
    let answer = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}\n{text}"));
    (done.status.code().unwrap(), answer)
}

/// The dark-area example in a folder of its own.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("ov-workbench-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio");
        for file in [
            "foreground_ratio.ovflow.json",
            "foreground_ratio.ovtest.json",
            "sample.ppm",
        ] {
            std::fs::copy(example.join(file), folder.join(file)).unwrap();
        }
        Self(folder)
    }

    fn workflow(&self) -> Value {
        let text = std::fs::read_to_string(self.0.join(WORKFLOW)).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const WORKFLOW: &str = "foreground_ratio.ovflow.json";

#[test]
fn a_run_is_recorded_looked_at_and_repeated() {
    let at = Folder::new("record");
    let image = "image_path=sample.ppm";
    let (code, made) = ov(&at.0, &["record", "run", WORKFLOW, "good", "-i", image]);
    assert_eq!(code, 0, "{made}");
    assert_eq!(made["schema"], "openvision.workbench.record");
    assert_eq!(made["status"], "completed");
    assert_eq!(made["first_failure"], Value::Null);

    let (code, again) = ov(&at.0, &["record", "again", "good"]);
    assert_eq!((code, &again["answer"]), (0, &json!([])), "{again}");
    // The second recording is in a folder that exists: it is not replaced.
    let (code, no) = ov(&at.0, &["record", "run", WORKFLOW, "good", "-i", image]);
    assert_eq!(
        (code, &no["error"]["code"]),
        (2, &json!("file-exists")),
        "{no}"
    );

    let args = [
        "record",
        "run",
        WORKFLOW,
        "bad",
        "-i",
        "image_path=none.ppm",
    ];
    let (code, bad) = ov(&at.0, &args);
    assert_eq!((code, &bad["first_failure"]), (1, &json!("load")));
    let (_, page) = ov(&at.0, &["record", "events", "bad", "--status", "failed"]);
    assert_eq!(page["total"], 1);
    let (code, moment) = ov(&at.0, &["record", "at", "bad"]);
    assert_eq!(
        (code, &moment["event"]["path"]),
        (0, &json!("load")),
        "{moment}"
    );
    let (code, none) = ov(&at.0, &["record", "at", "good"]);
    assert_eq!((code, &none["error"]["code"]), (2, &json!("no-failure")));

    let args = [
        "record",
        "run",
        WORKFLOW,
        "other",
        "-i",
        image,
        "-i",
        "threshold=255",
    ];
    assert_eq!(ov(&at.0, &args).0, 0);
    let (code, different) = ov(&at.0, &["record", "compare", "good", "other"]);
    assert_eq!(code, 1);
    assert!(!different["answer"].as_array().unwrap().is_empty());
}

#[test]
fn a_change_is_tried_and_taken_over_only_where_it_was_looked_at() {
    let at = Folder::new("experiment");
    let before = std::fs::read(at.0.join(WORKFLOW)).unwrap();
    let file = "ratio.ovexp.json";
    let (code, made) = ov(
        &at.0,
        &["experiment", "create", WORKFLOW, file, "--name", "stricter"],
    );
    assert_eq!(code, 0, "{made}");
    let (code, changed) = ov(
        &at.0,
        &[
            "experiment",
            "change",
            file,
            "--set",
            "threshold.threshold=255",
            "-i",
            "image_path=sample.ppm",
        ],
    );
    assert_eq!(code, 0, "{changed}");
    assert_eq!(changed["changes"].as_array().unwrap().len(), 1);
    assert_eq!(changed["impact"]["outputs"].as_array().unwrap().len(), 3);

    assert_eq!(ov(&at.0, &["experiment", "run", file, "--base"]).0, 0);
    let (code, ran) = ov(&at.0, &["experiment", "run", file]);
    assert_eq!(code, 0, "{ran}");
    let (_, both) = ov(&at.0, &["experiment", "compare", file, "1", "2"]);
    assert!(both["differing"].to_string().contains("ratio"), "{both}");
    assert_eq!(std::fs::read(at.0.join(WORKFLOW)).unwrap(), before);

    let (code, proposed) = ov(&at.0, &["experiment", "promotion", file]);
    assert_eq!(code, 0, "{proposed}");
    assert_eq!(proposed["applied"], false);
    let hash = proposed["content_hash"].as_str().unwrap();
    let promote = |hash: &str| {
        let args = ["experiment", "promote", file, "--expect-hash", hash];
        ov(&at.0, &args)
    };
    let (code, stale) = promote("fnv1a64:0000000000000000");
    assert_eq!(
        (code, &stale["error"]["code"]),
        (2, &json!("stale-content"))
    );
    assert_eq!(std::fs::read(at.0.join(WORKFLOW)).unwrap(), before);

    // A preview of the file as it is, with the change for the preview only.
    let (code, seen) = ov(
        &at.0,
        &[
            "preview",
            WORKFLOW,
            "--node",
            "threshold",
            "--set",
            "threshold.threshold=255",
            "-i",
            "image_path=sample.ppm",
            "--to",
            "seen.png",
        ],
    );
    assert_eq!((code, &seen["authoritative"]), (0, &json!(false)), "{seen}");
    assert!(at.0.join("seen.png").is_file());

    // What the change does, node output by node output, up to one node.
    let compared = [
        "preview",
        WORKFLOW,
        "--level",
        "downstream",
        "--set",
        "threshold.threshold=255",
        "-i",
        "image_path=sample.ppm",
        "--compare",
    ];
    let (code, seen) = ov(&at.0, &compared);
    assert_eq!(code, 0, "{seen}");
    let nodes = seen["difference"]["nodes"].as_array().unwrap();
    let of = |id: &str| nodes.iter().find(|n| n["node"] == id).unwrap();
    assert_eq!(of("load")["outputs"][0]["same"], "same");
    assert_eq!(of("count")["outputs"][0]["same"], "changed");
    let (code, limited) = ov(&at.0, &[&compared[..], &["--up-to", "threshold"]].concat());
    assert_eq!((code, &limited["left_out"]), (0, &json!(3)), "{limited}");
    assert!(
        !limited["difference"]["not_asked"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // The same workflow twice, and with the change in a file of its own.
    let mut other = at.workflow();
    other["nodes"]["threshold"]["inputs"]["threshold"] = json!({"const": 255});
    std::fs::write(at.0.join("other.ovflow.json"), other.to_string()).unwrap();
    let results = |after: &str| {
        let args = [
            "compare",
            WORKFLOW,
            after,
            "--results",
            "-i",
            "image_path=sample.ppm",
        ];
        ov(&at.0, &args)
    };
    let (code, same) = results(WORKFLOW);
    assert_eq!((code, &same["differing"]), (0, &json!([])), "{same}");
    let (code, differs) = results("other.ovflow.json");
    assert_eq!(code, 1, "{differs}");
    assert_eq!(differs["same_configuration"], true);

    let (code, done) = promote(hash);
    assert_eq!((code, &done["applied"]), (0, &json!(true)), "{done}");
    let port = &at.workflow()["nodes"]["threshold"]["inputs"]["threshold"];
    assert_eq!(
        port["const"].as_i64().or(port.as_i64()),
        Some(255),
        "{port}"
    );
    // Nothing is left to take over.
    assert_eq!(ov(&at.0, &["experiment", "promotion", file]).0, 1);

    std::fs::write(at.0.join("old.ovflow.json"), &before).unwrap();
    let (code, compared) = ov(&at.0, &["compare", "old.ovflow.json", WORKFLOW]);
    assert_eq!(code, 1);
    assert_eq!(compared["changes"].as_array().unwrap().len(), 1);
    assert_eq!(ov(&at.0, &["compare", WORKFLOW, WORKFLOW]).0, 0);
}

#[test]
fn a_project_says_what_uses_what() {
    let at = Folder::new("project");
    let (code, page) = ov(&at.0, &["project", "find", ".", "--category", "workflow"]);
    assert_eq!((code, &page["total"]), (0, &json!(1)), "{page}");
    let (_, usage) = ov(&at.0, &["project", "usage", ".", WORKFLOW]);
    assert_eq!(usage["used_by"][0]["path"], "foreground_ratio.ovtest.json");
    let (code, no) = ov(&at.0, &["project", "usage", ".", "none.json"]);
    assert_eq!((code, &no["error"]["code"]), (2, &json!("not-found")));
    let rename = ["project", "rename", ".", "sample.ppm", "pictures/part.ppm"];
    let (code, plan) = ov(&at.0, &[&rename[..], &["--preview"]].concat());
    assert_eq!((code, &plan["done"]), (0, &json!(false)), "{plan}");
    assert!(!plan["changes"].as_array().unwrap().is_empty() && at.0.join("sample.ppm").exists());
    let (code, no) = ov(&at.0, &["project", "rename", ".", "sample.ppm", "part.png"]);
    assert_eq!(
        (code, &no["refused"][0]["code"]),
        (1, &json!("other-ending"))
    );

    let args = ["dependencies", WORKFLOW, "threshold"];
    let (_, found) = ov(&at.0, &args);
    assert_eq!(found["waited_for_by"], json!(["count"]));
    assert_eq!(
        found["everything_before"],
        json!(["gray", "invert", "load"])
    );
    let (_, reuse) = ov(&at.0, &["reuse", WORKFLOW, "-i", "image_path=sample.ppm"]);
    assert_eq!(reuse["nodes"].as_array().unwrap().len(), 7);
}

#[test]
fn a_folder_without_tasks_has_none() {
    let at = Folder::new("tasks");
    let (code, list) = ov(&at.0, &["tasks", "list", "."]);
    assert_eq!((code, &list["tasks"]), (0, &json!([])));
    let (code, no) = ov(&at.0, &["tasks", "cancel", ".", "k0001"]);
    assert_eq!((code, &no["error"]["code"]), (2, &json!("unknown-task")));
    // Looking leaves nothing behind.
    assert!(!at.0.join(".openvision").exists());
}

#[test]
fn every_example_of_an_operation_is_one() {
    let at = Folder::new("operations");
    let (_, all) = ov(&at.0, &["workbench", "operations"]);
    let all = all["operations"].as_array().unwrap();
    assert!(all.len() > 20);
    for one in all {
        let example = one["example"].as_str().unwrap();
        let (code, answer) = ov(&at.0, &["workbench", "do", example]);
        // The files do not exist; the request itself is understood.
        assert_ne!(
            answer["error"]["code"], "invalid-argument",
            "{code} {example}"
        );
    }
}
