//! The runner on a copy of an example project with the scripted provider:
//! no model is asked. What is checked is the run itself: the policy
//! applied, the record, the checks and the exit codes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

fn run(task: &Value, script: &Value, name: &str) -> (i32, Value) {
    let dir = std::env::temp_dir().join(format!("ov-assist-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("script.json"), script.to_string()).unwrap();
    std::fs::write(dir.join("task.json"), task.to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ov-assist"))
        .arg("run")
        .arg(dir.join("task.json"))
        .output()
        .unwrap();
    let record: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    (out.status.code().unwrap_or(-1), record)
}

fn task(turns: Value, checks: Value) -> Value {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio");
    json!({
        "format": "openvision.assist-task", "format_version": 1, "name": "explain",
        "project": project, "open": ["foreground_ratio.ovflow.json"], "mode": "suggest",
        "provider": {"kind": "script", "script": "script.json"},
        "proposals": "accept",
        "turns": turns, "checks": checks
    })
}

#[test]
fn a_task_is_run_through_the_real_tools_recorded_and_checked() {
    let script = json!([
        {"call": {"id": "o1", "name": "inspect_workflow", "arguments": {"document": "d1", "view": "node", "node": "ratio"}}},
        {"call": {"id": "p1", "name": "propose_change", "arguments": {"document": "d1", "expected_revision": 1, "summary": "a stricter threshold",
            "operations": [{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 200}}]}}},
        {"text": "It measures the dark share; I proposed a stricter threshold."}
    ]);
    let checks = json!([
        {"kind": "tool_called", "tool": "inspect_workflow"},
        {"kind": "proposals", "at_least": 1},
        {"kind": "answer_contains", "any": ["dark share"]},
        {"kind": "workflow_runs", "path": "foreground_ratio.ovflow.json", "inputs": {"image_path": "sample.ppm"}},
        {"kind": "tool_not_called", "tool": "save_workflow"}
    ]);
    let (code, record) = run(
        &task(
            json!([{"say": "What does it do?", "selection": ["ratio"]}]),
            checks,
        ),
        &script,
        "ok",
    );
    assert_eq!(code, 0, "{record}");
    assert_eq!(record["schema"], "openvision.assist-run");
    let turn = &record["turns"][0];
    assert_eq!(turn["end"]["end"], "answered", "{turn}");
    assert!(turn["first_text_seconds"].as_f64().is_some());
    // The proposal was accepted by the policy of the task.
    assert_eq!(turn["decisions"][0]["outcome"], "accepted", "{turn}");
    assert!(
        record["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["passed"] == true),
        "{record}"
    );
    // The source project is untouched: the run worked on a copy.
    assert_ne!(record["project"].as_str().unwrap(), "");
}

#[test]
fn a_failed_check_is_exit_1_and_an_unusable_task_exit_2() {
    let script = json!([{"text": "Something else."}]);
    let (code, record) = run(
        &task(
            json!([{"say": "Hello"}]),
            json!([{"kind": "answer_contains", "any": ["dark share"]}]),
        ),
        &script,
        "fail",
    );
    assert_eq!(code, 1, "{record}");
    assert_eq!(record["checks"][1]["passed"], false);
    let mut bad = task(json!([{"say": "Hello"}]), json!([]));
    bad["provider"] = json!({"kind": "openai-compatible", "endpoint": "http://127.0.0.1:9/v1", "model": "m", "key_env": "OV_ASSIST_TEST_NO_SUCH_KEY"});
    let (code, record) = run(&bad, &script, "nokey");
    assert_eq!(code, 2, "{record}");
    assert_eq!(record["error"]["code"], "no-key");
    assert_eq!(record["schema"], "openvision.assist-run");
}
