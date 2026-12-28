//! `ov data` and `ov eval` as a script uses them: from a folder of
//! pictures to a judged and reported evaluation, every command a process
//! of its own.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Self {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("data-{name}"));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_ov"))
            .current_dir(&self.0)
            .env("OV_AUTHOR", "Ada")
            .args(args)
            .output()
            .unwrap()
    }

    /// The exit code and the one JSON document.
    fn ov(&self, args: &[&str]) -> (i32, Value) {
        let o = self.run(&[args, &["--json"]].concat());
        let v = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}\n{}", String::from_utf8_lossy(&o.stderr)));
        (o.status.code().unwrap(), v)
    }

    fn yes(&self, args: &[&str]) -> Value {
        let (code, v) = self.ov(args);
        assert_eq!(code, 0, "{args:?}: {v:#}");
        assert_eq!(v["schema_version"], 1);
        v
    }

    fn no(&self, args: &[&str]) -> Value {
        let (code, v) = self.ov(args);
        assert_eq!(code, 1, "{args:?}: {v:#}");
        v
    }

    fn refused(&self, args: &[&str], why: &str) {
        let (code, v) = self.ov(args);
        assert_eq!(code, 2, "{args:?}: {v:#}");
        assert_eq!(v["error"]["code"], why, "{v:#}");
    }

    fn file(&self, name: &str, value: &Value) -> String {
        std::fs::write(self.0.join(name), value.to_string()).unwrap();
        format!("@{name}")
    }

    /// A dark picture of 40 × 30 with bright squares of 8 pixels.
    fn picture(&self, name: &str, squares: &[(usize, usize)]) {
        let mut pixels = vec![20u8; 40 * 30];
        for (x, y) in squares {
            for v in *y..y + 8 {
                for u in *x..x + 8 {
                    pixels[v * 40 + u] = 220;
                }
            }
        }
        // Every picture differs, or it would be a duplicate.
        pixels[0] = name.bytes().fold(0, |a, b| (a + b) % 20);
        let mut bytes = b"P5\n40 30\n255\n".to_vec();
        bytes.extend(pixels);
        std::fs::create_dir_all(self.0.join("pictures")).unwrap();
        std::fs::write(self.0.join("pictures").join(name), bytes).unwrap();
    }
}

fn finder(threshold: u32) -> Value {
    json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Finder",
        "inputs": {"image": {"type": "core.image"}},
        "outputs": {"blobs": {
            "type": {"type": "core.list", "args": ["std.blob"]},
            "source": {"node": "blobs", "port": "blobs"},
        }},
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {
                "image": {"input": "image"}, "threshold": {"const": threshold}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {
                "mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {
                "labels": {"connection": {"node": "label", "port": "labels"}}}},
        },
    })
}

#[test]
fn what_looks_like_a_labelled_picture_is_proposed_its_label() {
    let d = Desk::new("alike");
    // Two kinds, told apart at a glance; the last of each has no label yet.
    d.picture("a.pgm", &[(4, 4)]);
    d.picture("b.pgm", &[(24, 16)]);
    d.picture("c.pgm", &[(4, 4)]);
    d.picture("d.pgm", &[(24, 16)]);
    d.yes(&["data", "create", "plates", "--name", "Plates"]);
    d.yes(&["data", "import", "plates", "pictures"]);
    let edits = json!({"edit": "batch", "summary": "labels", "edits": [
        {"edit": "set_schema", "schema": {"version": 1, "classes": [
            {"id": "left", "name": "Left", "role": "label"},
            {"id": "right", "name": "Right", "role": "label"}]}},
        {"edit": "label", "samples": ["s000001"], "class": "left", "present": true},
        {"edit": "label", "samples": ["s000002"], "class": "right", "present": true}]});
    d.yes(&["data", "edit", "plates", &d.file("edits.json", &edits)]);

    let before = d.yes(&["data", "info", "plates"])["revision"].clone();
    let ask = |apply: bool| {
        json!({"op": "propose_alike", "request": {"neighbours": 1}, "apply": apply}).to_string()
    };
    let would = d.yes(&["data", "do", "plates", &ask(false)]);
    assert_eq!(would["proposal"]["annotations"], 2, "{would}");
    assert_eq!(d.yes(&["data", "info", "plates"])["revision"], before);

    d.yes(&["data", "do", "plates", &ask(true)]);
    for (id, class) in [("s000003", "left"), ("s000004", "right")] {
        let sample = d.yes(&["data", "show", "plates", id]);
        let made = &sample["annotations"][0];
        assert_eq!(
            (&made["class"], &made["state"]),
            (&json!(class), &json!("proposed")),
            "{sample}"
        );
    }
}

#[test]
fn from_pictures_to_a_judged_evaluation() {
    let d = Desk::new("flow");
    d.picture("a.pgm", &[(4, 4)]);
    d.picture("b.pgm", &[(4, 4), (24, 16)]);
    d.picture("c.pgm", &[]);
    d.picture("d.pgm", &[(16, 8)]);
    d.file("find.ovflow.json", &finder(100));
    d.file("blind.ovflow.json", &finder(250));

    let made = d.yes(&["data", "create", "plates", "--name", "Plates"]);
    assert_eq!(made["schema"], "openvision.data.create");
    d.refused(&["data", "create", "plates"], "folder-not-empty");
    let would = d.yes(&["data", "import", "plates", "pictures", "--dry-run"]);
    assert_eq!(would["added"], 4);
    assert_eq!(d.yes(&["data", "info", "plates"])["samples"], 0);
    d.yes(&["data", "import", "plates", "pictures", "--tag", "line-1"]);

    let schema = d.file(
        "schema.json",
        &json!({"edit": "set_schema", "schema": {
        "version": 1, "classes": [{"id": "dirt", "name": "Dirt", "role": "object"}]}}),
    );
    let applied = d.yes(&["data", "edit", "plates", &schema]);
    let before = (applied["revision"].as_u64().unwrap() - 1).to_string();
    d.refused(
        &["data", "edit", "plates", &schema, "--revision", &before],
        "revision-conflict",
    );

    // Undone by one process, done again by another.
    d.yes(&["data", "do", "plates", r#"{"op":"undo"}"#]);
    assert_eq!(
        d.yes(&["data", "info", "plates"])["header"]["schema"]["classes"],
        json!([])
    );
    d.yes(&["data", "do", "plates", r#"{"op":"redo"}"#]);

    // Proposals of a workflow, accepted by a person; a program may not.
    let rule = r#"{"output":"blobs","becomes":{"as":"annotations","class":"dirt","type":"std.rectangle"}}"#;
    let would = d.yes(&[
        "data",
        "propose",
        "plates",
        "find.ovflow.json",
        "--rule",
        rule,
        "--dry-run",
    ]);
    assert_eq!(
        (&would["proposal"]["annotations"], &would["applied"]),
        (&json!(4), &Value::Null)
    );
    d.yes(&[
        "data",
        "propose",
        "plates",
        "find.ovflow.json",
        "--rule",
        rule,
    ]);
    let accept = r#"{"edit":"review_proposals","samples":{"query":{"condition":{"is":"tag","tag":"line-1"}}},"state":"accepted"}"#;
    let (code, refusal) = d.ov(&["data", "edit", "plates", accept, "--agent"]);
    assert_eq!(code, 2);
    assert_eq!(refusal["error"]["code"], "person-required");
    d.yes(&["data", "edit", "plates", accept]);
    let found = d.yes(&[
        "data",
        "query",
        "plates",
        "--where",
        r#"{"is":"annotations","filter":{"class":"dirt"},"minimum":2}"#,
    ]);
    assert_eq!(found["total"], 1);
    let id = found["rows"][0]["id"].as_str().unwrap();
    let sample = d.yes(&["data", "show", "plates", id]);
    assert_eq!(sample["annotations"].as_array().unwrap().len(), 2);
    let history = d.yes(&["data", "show", "plates", id, "--history"]);
    assert_eq!(history["answer"][0]["by"]["name"], "Ada");

    assert_eq!(d.yes(&["data", "check", "plates"])["errors"], 0);
    d.yes(&["data", "freeze", "plates", "-m", "first"]);
    assert_eq!(
        d.yes(&["data", "verify", "plates", "--version", "v0001"])["images"],
        4
    );
    d.yes(&[
        "data",
        "split",
        "plates",
        "train=0.5",
        "test=0.5",
        "--seed",
        "3",
    ]);
    let diff = d.yes(&["data", "diff", "plates", "v0001"]);
    assert_eq!(diff["changed_count"], 4);
    d.yes(&["data", "duplicates", "plates"]);
    d.yes(&["data", "quality", "plates", "--by", "partition"]);
    let out = d.yes(&[
        "data",
        "export",
        "plates",
        "--format",
        "openvision.format.coco",
        "--to",
        "coco",
        "--version",
        "v0001",
    ]);
    assert_eq!(out["version"], "v0001");
    assert_eq!(d.yes(&["data", "list"])["datasets"][0]["samples"], 4);

    // Two studies: one finds everything, one nothing.
    let study = |workflow: &str| {
        json!({
            "name": workflow, "version": "v0001",
            "predictions": {"from": "workflow", "path": workflow, "outputs": [
                {"output": "blobs", "becomes": {"as": "annotations", "class": "dirt", "type": "std.rectangle"}}]},
            "gates": [{"metric": "objects.recall", "minimum": 0.9}],
        })
    };
    let good = d.file("good.json", &study("find.ovflow.json"));
    let bad = d.file("bad.json", &study("blind.ovflow.json"));
    let ran = d.yes(&["eval", "run", "plates", &good]);
    assert_eq!(
        ran["summary"]["gates"][0]["verdict"], "pass",
        "{:#}",
        ran["summary"]
    );
    let ran = d.no(&["eval", "run", "plates", &bad]);
    assert_eq!(ran["summary"]["gates"][0]["verdict"], "fail");
    d.no(&["eval", "show", "plates", "e0002"]);
    assert_eq!(
        d.yes(&["eval", "list", "plates"])["studies"][0]["id"],
        "e0002"
    );
    let missed = d.yes(&["eval", "results", "plates", "e0002", "--filter", "missed"]);
    assert_eq!(missed["total"], 3);
    let both = d.yes(&["eval", "compare", "plates", "e0001", "e0002"]);
    assert_eq!(both["common"], 4);
    d.yes(&[
        "eval",
        "report",
        "plates",
        "e0001",
        "--format",
        "html",
        "--to",
        "report.html",
        "--against",
        "e0002",
    ]);
    assert!(
        std::fs::read_to_string(d.0.join("report.html"))
            .unwrap()
            .contains("<html")
    );
    let o = d.run(&[
        "eval",
        "report",
        "plates",
        "e0001",
        "--format",
        "example.report.verdict",
    ]);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "find.ovflow.json: 4 samples, 1 of 1 criteria met\n"
    );

    // Text for people names what there is.
    let o = d.run(&["data", "info", "plates"]);
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(text.contains("Plates") && text.contains("v0001"), "{text}");
}

#[test]
fn readings_from_a_table_are_analysed() {
    let d = Desk::new("gauge");
    // Parts 10 and 20, two operators, twice each, 0.1 apart.
    let mut csv = String::from("part,operator,trial,measured,reference\n");
    for (part, size) in [("a", 10.0), ("b", 20.0)] {
        for (operator, off) in [("A", 0.0), ("B", 0.2)] {
            for trial in 1..=2 {
                let value = size + off + 0.1 * f64::from(trial);
                csv.push_str(&format!("{part},{operator},{trial},{value},{size}\n"));
            }
        }
    }
    std::fs::write(d.0.join("readings.csv"), csv).unwrap();
    let report = d.yes(&[
        "eval",
        "measure",
        "--csv",
        "readings.csv",
        "--quantity",
        "width",
        "--analysis",
        r#"{"gauge":{"factor":"operator"}}"#,
    ]);
    assert_eq!(report["schema"], "openvision.data.analyze-measurements");
    assert!(report["gauge"].is_object(), "{report:#}");
    d.refused(
        &[
            "eval",
            "measure",
            "--csv",
            "none.csv",
            "--quantity",
            "width",
        ],
        "unreadable-file",
    );
}

#[test]
fn what_is_not_there_is_refused_with_a_code() {
    let d = Desk::new("refusals");
    d.refused(&["data", "info", "nothing"], "dataset-not-found");
    d.yes(&["data", "create", "one"]);
    d.refused(
        &["data", "do", "one", r#"{"op":"fly"}"#],
        "invalid-argument",
    );
    d.refused(&["data", "do", "one", "{"], "invalid-argument");
    d.refused(
        &["data", "info", "one", "--version", "v0009"],
        "unknown-version",
    );
    let all = d.yes(&["data", "operations"]);
    assert!(all["operations"].as_array().unwrap().len() > 40);
    let there = d.yes(&["data", "contributions"]);
    let ids: Vec<&str> = there["answer"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"example.metric.cost") && ids.contains(&"openvision.format.yolo"));
}
