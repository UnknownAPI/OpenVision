//! An agent works on a dataset: it finds it, proposes annotations, runs a
//! study and reads what went wrong. What only a person decides, and files
//! outside the roots, stay out of its reach.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ov_mcp::{AgentService, Config, Permission};
use serde_json::{Value, json};

struct Agent(AgentService);

impl Agent {
    fn new(root: &Path, profile: Permission) -> Self {
        let config = Config::new(&[root.to_path_buf()], profile).unwrap();
        Self(AgentService::new(ov_mcp::registry().unwrap(), config))
    }

    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let done = self.0.call(tool, args, None);
        done.map(|o| o.json).map_err(|e| e.code)
    }

    fn ask(&mut self, tool: &str, request: Value) -> Result<Value, String> {
        let args = json!({"dataset": "parts", "request": request});
        self.call(tool, args).map(|mut v| v["answer"].take())
    }
}

fn folder(name: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("data-{name}"));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("pictures")).unwrap();
    p
}

/// A dark picture with bright squares of 8 pixels.
fn picture(file: &Path, shade: u8, squares: &[(usize, usize)]) {
    let mut pixels = vec![shade; 40 * 30];
    for (x, y) in squares {
        for v in *y..y + 8 {
            for u in *x..x + 8 {
                pixels[v * 40 + u] = 220;
            }
        }
    }
    let mut bytes = b"P5\n40 30\n255\n".to_vec();
    bytes.extend(pixels);
    std::fs::write(file, bytes).unwrap();
}

fn finder() -> String {
    json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Finder",
        "inputs": {"image": {"type": "core.image"}},
        "outputs": {"blobs": {
            "type": {"type": "core.list", "args": ["std.blob"]},
            "source": {"node": "blobs", "port": "blobs"},
        }},
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {
                "image": {"input": "image"}, "threshold": {"const": 100}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {
                "mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {
                "labels": {"connection": {"node": "label", "port": "labels"}}}},
        },
    })
    .to_string()
}

#[test]
fn an_agent_proposes_evaluates_and_leaves_decisions_to_people() {
    let root = folder("agent");
    picture(&root.join("pictures/a.pgm"), 20, &[(4, 4)]);
    picture(&root.join("pictures/b.pgm"), 21, &[(4, 4), (24, 16)]);
    std::fs::write(root.join("find.ovflow.json"), finder()).unwrap();
    let mut a = Agent::new(&root, Permission::Write);

    let listed = a.call("data_operations", json!({"op": "propose"})).unwrap();
    assert_eq!(listed["operations"][0]["tool"], "data_change");
    a.ask("data_change", json!({"op": "create", "name": "Parts"}))
        .unwrap();
    a.ask("data_change", json!({"op": "import", "source": "pictures"}))
        .unwrap();
    let classes = json!({"op": "edit", "edit": {"edit": "set_schema", "schema": {
        "version": 1, "classes": [{"id": "dirt", "name": "Dirt", "role": "object"}]}}});
    a.ask("data_change", classes).unwrap();

    let rules = json!([{"output": "blobs",
        "becomes": {"as": "annotations", "class": "dirt", "type": "std.rectangle"}}]);
    let looks = json!({"op": "workflow", "path": "find.ovflow.json"});
    let looks = a.ask("data_ask", looks).unwrap();
    assert_eq!(looks["inputs"][0]["usual"]["from"], "image");
    assert_eq!(looks["outputs"][0]["placed"], true);
    let propose = |apply: bool| {
        json!({"op": "propose", "workflow": {"path": "find.ovflow.json"},
        "request": {"rules": rules}, "apply": apply})
    };
    // Looking first is a run, storing is a change.
    assert_eq!(a.ask("data_run", propose(true)).unwrap_err(), "wrong-tool");
    let would = a.ask("data_run", propose(false)).unwrap();
    assert_eq!(would["proposal"]["annotations"], 3);
    // Running a workflow on samples is a run, and says what each gave.
    let ran = a
        .ask("data_run", json!({"op": "run_samples", "workflow": {"path": "find.ovflow.json"}, "request": {"limit": 5}}))
        .unwrap();
    assert_eq!(ran["failed"], 0, "{ran}");
    assert!(
        ran["samples"].as_u64().unwrap() > 0 && ran["runs"][0]["outputs"].is_object(),
        "{ran}"
    );
    assert_eq!(
        a.ask(
            "data_ask",
            json!({"op": "run_samples", "workflow": {"path": "find.ovflow.json"}, "request": {}})
        )
        .unwrap_err(),
        "wrong-tool"
    );
    assert!(
        would["proposal"]["edit"].is_string(),
        "the change itself is not sent"
    );
    a.ask("data_change", propose(true)).unwrap();
    let sample = a
        .ask("data_ask", json!({"op": "sample", "sample": "s000001"}))
        .unwrap();
    assert_eq!(sample["annotations"][0]["state"], "proposed");

    // Its own annotation is a proposal as well, and it cannot confirm any.
    let accept = json!({"op": "edit", "edit": {"edit": "review_proposals",
        "samples": ["s000001"], "state": "accepted"}});
    assert_eq!(a.ask("data_change", accept).unwrap_err(), "person-required");

    a.ask(
        "data_change",
        json!({"op": "freeze", "message": "proposals"}),
    )
    .unwrap();
    let study = json!({"op": "create_study", "run": true, "definition": {
        "name": "Finder", "version": "v0001",
        "predictions": {"from": "workflow", "path": "find.ovflow.json", "outputs": rules}}});
    let ran = a.ask("data_change", study).unwrap();
    assert_eq!(ran["record"]["status"], "completed");
    assert_eq!(ran["record"]["by"]["agent"], true);
    // Proposals are no ground truth: everything found is said of nothing.
    let page = a
        .ask("data_ask", json!({"op": "results", "study": "e0001"}))
        .unwrap();
    assert_eq!(page["total"], 2);
    let delete = json!({"op": "delete_study", "study": "e0001"});
    assert_eq!(a.ask("data_change", delete).unwrap_err(), "person-required");

    let found = a.call("data_find", json!({})).unwrap();
    assert_eq!(found["datasets"][0]["path"], "parts/dataset.ovset.json");
    let image = json!({"dataset": "parts", "sample": "s000002", "study": "e0001"});
    let seen = a.0.call("data_image", image, None).unwrap();
    assert_eq!(
        (seen.images.len(), &seen.json["source_width"]),
        (1, &json!(40))
    );
    // A detail at full resolution, and several samples as thumbnails.
    let detail = json!({"dataset": "parts", "sample": "s000002", "region": {"x": 4, "y": 2, "width": 10, "height": 8}});
    let seen = a.0.call("data_image", detail, None).unwrap();
    assert_eq!(
        (
            seen.json["preview_width"].clone(),
            seen.json["full_resolution"].clone()
        ),
        (json!(10), json!(true))
    );
    let sheet = json!({"dataset": "parts", "samples": ["s000001", "s000002"], "max_dimension": 16});
    let seen = a.0.call("data_image", sheet, None).unwrap();
    assert_eq!(seen.images.len(), 2);
    assert_eq!(seen.json["images"][1]["sample"], "s000002");
}

#[test]
fn files_outside_the_roots_are_out_of_reach() {
    let root = folder("roots");
    let elsewhere = folder("elsewhere");
    picture(&elsewhere.join("pictures/secret.pgm"), 30, &[]);
    let outside = elsewhere.join("pictures").to_string_lossy().into_owned();
    let mut a = Agent::new(&root, Permission::Write);
    a.ask("data_change", json!({"op": "create", "name": "Parts"}))
        .unwrap();
    let import = json!({"op": "import", "source": outside});
    assert_eq!(
        a.ask("data_change", import).unwrap_err(),
        "path-outside-roots"
    );
    let import = json!({"op": "import", "source": "pictures", "outside": true});
    assert_eq!(
        a.ask("data_change", import).unwrap_err(),
        "path-not-allowed"
    );
    let export =
        json!({"op": "export", "format": "openvision.format.coco", "target": outside + "/x"});
    assert_eq!(
        a.ask("data_change", export).unwrap_err(),
        "path-outside-roots"
    );

    // A server that may only read has no tool that changes anything.
    let mut reader = Agent::new(&root, Permission::Read);
    let edit = json!({"op": "undo"});
    assert_eq!(
        reader.ask("data_change", edit.clone()).unwrap_err(),
        "permission-denied"
    );
    assert_eq!(
        reader.ask("data_ask", edit).unwrap_err(),
        "permission-denied"
    );
    reader.ask("data_ask", json!({"op": "overview"})).unwrap();
    assert!(
        reader
            .0
            .tools()
            .iter()
            .all(|t| t.name != "data_change" && t.name != "data_run")
    );
}
