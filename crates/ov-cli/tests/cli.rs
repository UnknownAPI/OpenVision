//! End-to-end tests of the `ov` binary against the example project. These
//! prove that a saved workflow using standard-library nodes *and* a node from
//! the independent example extension loads, validates, runs, tests and
//! benchmarks headlessly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn example(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/foreground-ratio")
        .join(file)
}

fn ov(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(args)
        .output()
        .unwrap()
}

fn stdout_json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

const WORKFLOW: &str = "foreground_ratio.ovflow.json";

#[test]
fn nodes_lists_definitions_from_every_extension() {
    let output = ov(&["nodes", "--json"]);
    assert!(output.status.success());
    let catalog = stdout_json(&output);
    let nodes = catalog["nodes"].as_array().unwrap();
    let find = |id: &str| nodes.iter().find(|n| n["id"] == id).unwrap();
    assert_eq!(find("std.image.threshold")["extension"], "openvision.std");
    assert_eq!(find("example.image.invert")["extension"], "example.imaging");
    let threshold = find("std.image.threshold");
    assert_eq!(threshold["inputs"][1]["id"], "threshold");
    assert_eq!(threshold["inputs"][1]["type"], "core.int");
    assert_eq!(threshold["inputs"][1]["default"], 128);
}

#[test]
fn validate_reports_execution_order() {
    let workflow = example(WORKFLOW);
    let output = ov(&["validate", workflow.to_str().unwrap()]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("load → gray → invert → threshold → count → ratio → compare"),
        "{text}"
    );
}

#[test]
fn run_produces_published_outputs_and_node_timings() {
    let workflow = example(WORKFLOW);
    let output = ov(&[
        "run",
        workflow.to_str().unwrap(),
        "--input",
        "image_path=sample.ppm",
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = stdout_json(&output);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["outputs"]["foreground_pixels"]["value"], 12);
    assert_eq!(report["outputs"]["foreground_pixels"]["unit"], "px");
    assert_eq!(report["outputs"]["ratio"]["value"], 0.75);
    assert_eq!(report["outputs"]["pass"]["value"], true);
    assert_eq!(report["outputs"]["pass"]["validity"]["state"], "valid");
    let nodes = report["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 7);
    assert!(
        nodes
            .iter()
            .all(|n| n["status"] == "ok" && n["duration_ns"].is_u64())
    );
}

#[test]
fn a_rejected_part_is_a_successful_run_with_pass_false() {
    let workflow = example(WORKFLOW);
    let output = ov(&[
        "run",
        workflow.to_str().unwrap(),
        "-i",
        "image_path=sample.ppm",
        "-i",
        "max_ratio=0.5",
        "--json",
    ]);
    assert!(output.status.success());
    let report = stdout_json(&output);
    assert_eq!(report["outputs"]["pass"]["value"], false);
    assert_eq!(report["outputs"]["pass"]["validity"]["state"], "valid");
}

#[test]
fn a_failed_inspection_exits_1_with_invalid_outputs() {
    let workflow = example(WORKFLOW);
    let output = ov(&[
        "run",
        workflow.to_str().unwrap(),
        "-i",
        "image_path=missing.ppm",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let report = stdout_json(&output);
    assert_eq!(report["status"], "failed");
    assert_eq!(report["outputs"]["pass"]["validity"]["state"], "invalid");
    assert_eq!(report["nodes"][0]["error"]["kind"], "io");
    assert_eq!(report["nodes"][1]["status"], "skipped");
}

#[test]
fn bad_arguments_and_files_exit_2() {
    let workflow = example(WORKFLOW);
    let bad_input = ov(&["run", workflow.to_str().unwrap(), "-i", "threshold=abc"]);
    assert_eq!(bad_input.status.code(), Some(2));
    let missing = ov(&["validate", "no-such-file.ovflow.json"]);
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn test_command_runs_the_example_suite() {
    let suite = example("foreground_ratio.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("4 of 4 cases passed"), "{text}");
}

#[test]
fn test_command_fails_when_an_expectation_is_wrong() {
    let dir = std::env::temp_dir().join(format!("ov-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for file in [WORKFLOW, "sample.ppm"] {
        std::fs::copy(example(file), dir.join(file)).unwrap();
    }
    let suite = dir.join("wrong.ovtest.json");
    std::fs::write(
        &suite,
        r#"{"format": "openvision.test", "format_version": 1,
            "workflow": "foreground_ratio.ovflow.json",
            "cases": [{"name": "wrong", "inputs": {"image_path": "sample.ppm"},
                       "expect": {"foreground_pixels": {"equals": 3}}}]}"#,
    )
    .unwrap();
    let output = ov(&["test", suite.to_str().unwrap()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("expected Int(3) but got 12"), "{text}");
}

#[test]
fn bench_reports_statistics_for_every_node() {
    let workflow = example(WORKFLOW);
    let output = ov(&[
        "bench",
        workflow.to_str().unwrap(),
        "-i",
        "image_path=sample.ppm",
        "--iterations",
        "20",
        "--warmup",
        "2",
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = stdout_json(&output);
    assert_eq!(report["iterations"], 20);
    assert_eq!(report["total"]["samples"], 20);
    assert_eq!(report["nodes"].as_array().unwrap().len(), 7);
}
