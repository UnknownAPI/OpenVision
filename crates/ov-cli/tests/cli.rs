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

/// Discovery is useless to a tool if an entry does not say what it is. Every
/// node, type, enum variant, structure field and function of every loaded
/// extension has a description, and the catalog describes the expression
/// language next to the functions.
#[test]
fn everything_in_the_catalog_is_described() {
    let catalog = stdout_json(&ov(&["nodes", "--json"]));
    let blank =
        |value: &serde_json::Value| value.as_str().is_none_or(|text| text.trim().is_empty());
    let mut missing = Vec::new();
    for node in catalog["nodes"].as_array().unwrap() {
        if blank(&node["description"]) {
            missing.push(format!("node {}", node["id"]));
        }
        for param in node["type_params"].as_array().unwrap() {
            if blank(&param["description"]) {
                missing.push(format!("type parameter {} of {}", param["id"], node["id"]));
            }
        }
    }
    for ty in catalog["types"].as_array().unwrap() {
        if blank(&ty["description"]) {
            missing.push(format!("type {}", ty["id"]));
        }
        for part in ["variants", "fields"] {
            for item in ty[part].as_array().into_iter().flatten() {
                if blank(&item["description"]) {
                    missing.push(format!("{part} {} of {}", item["id"], ty["id"]));
                }
            }
        }
    }
    for function in catalog["functions"].as_array().unwrap() {
        if blank(&function["description"]) {
            missing.push(format!("function {}", function["signature"]));
        }
    }
    for extension in catalog["extensions"].as_array().unwrap() {
        if blank(&extension["description"]) {
            missing.push(format!("extension {}", extension["id"]));
        }
    }
    for tool in catalog["agent_tools"].as_array().unwrap() {
        if blank(&tool["description"]) || blank(&tool["title"]) {
            missing.push(format!("agent tool {}", tool["id"]));
        }
    }
    for contribution in catalog["data"].as_array().unwrap() {
        if blank(&contribution["description"]) || blank(&contribution["title"]) {
            missing.push(format!("data contribution {}", contribution["id"]));
        }
        for parameter in contribution["parameters"].as_array().unwrap() {
            if blank(&parameter["description"]) {
                missing.push(format!(
                    "parameter {} of {}",
                    parameter["id"], contribution["id"]
                ));
            }
        }
    }
    assert!(
        catalog["agent_tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["id"] == "example.annulus.describe"),
        "the example extension's agent tool is listed"
    );
    assert!(missing.is_empty(), "without a description: {missing:#?}");

    let operations = catalog["operations"].as_array().unwrap();
    assert_eq!(operations.len(), 7);
    for operation in operations {
        if blank(&operation["description"]) || blank(&operation["display_name"]) {
            missing.push(format!("operation {}", operation["id"]));
        }
    }
    assert!(missing.is_empty(), "without a description: {missing:#?}");

    let language = &catalog["expression_language"];
    assert!(language["operators"].as_array().unwrap().len() >= 20);
    assert_eq!(language["limits"]["max_nesting"], 32);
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
fn a_published_image_is_saved_as_a_new_file() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-cli-save");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let source = example(WORKFLOW).with_file_name("sample.ppm");
    std::fs::copy(source, folder.join("sample.ppm")).unwrap();
    let workflow = folder.join("gray.ovflow.json");
    std::fs::write(
        &workflow,
        serde_json::json!({
            "format": "openvision.workflow", "format_version": 5, "name": "Gray",
            "outputs": {
                "gray": {"type": "core.image", "source": {"node": "gray", "port": "image"}},
            },
            "nodes": {
                "load": {"type": "std.image.load", "type_version": 1,
                         "inputs": {"path": {"const": "sample.ppm"}}},
                "gray": {"type": "std.image.to_grayscale", "type_version": 1,
                         "inputs": {"image": {"connection": {"node": "load", "port": "image"}}}},
            },
        })
        .to_string(),
    )
    .unwrap();
    let to = folder.join("gray.png");
    let save = |what: &str| {
        let assignment = format!("{what}={}", to.display());
        let output = ov(&[
            "run",
            workflow.to_str().unwrap(),
            "--save",
            &assignment,
            "--json",
        ]);
        (output.status.code(), stdout_json(&output))
    };
    let (code, report) = save("gray");
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(&std::fs::read(&to).unwrap()[1..4], b"PNG");
    // Nothing is replaced, and only what is published can be saved.
    let (code, refusal) = save("gray");
    assert_eq!(code, Some(2));
    assert_eq!(refusal["error"]["code"], "resource-exists");
    let (code, refusal) = save("grey");
    assert_eq!(code, Some(2));
    assert_eq!(refusal["error"]["code"], "unknown-output");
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
    assert!(text.contains("expected 3 but got 12"), "{text}");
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

/// The editing session (what the desktop application drives) and the CLI
/// must agree: a workflow modified, run and saved through the session gives
/// the same published results when the saved file is run with `ov`.
#[test]
fn a_workflow_edited_and_saved_by_the_session_runs_identically_in_the_cli() {
    use ov_session::{EditCommand, Session};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("ov-cli-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for file in [
        WORKFLOW,
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        std::fs::copy(example(file), dir.join(file)).unwrap();
    }
    let path = dir.join(WORKFLOW);

    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));

    // Open, modify the threshold to a constant, validate, execute, save.
    session.open(&path).unwrap();
    let command: EditCommand = serde_json::from_str(
        r#"{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 200}}"#,
    )
    .unwrap();
    session.apply(command).unwrap();
    assert!(session.state().valid);
    let run = session.run().unwrap();
    let session_report = serde_json::to_value(&run.report).unwrap();
    session.save(None).unwrap();

    let output = ov(&[
        "run",
        path.to_str().unwrap(),
        "-i",
        "image_path=sample.ppm",
        "--json",
    ]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cli_report = stdout_json(&output);

    assert_eq!(cli_report["status"], session_report["status"]);
    assert_eq!(cli_report["outputs"], session_report["outputs"]);
    assert_eq!(cli_report["outputs"]["foreground_pixels"]["value"], 11);
    let statuses = |report: &serde_json::Value| -> Vec<(String, String)> {
        report["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (n["node"].to_string(), n["status"].to_string()))
            .collect()
    };
    assert_eq!(statuses(&cli_report), statuses(&session_report));
}

// -------------------------------------------------- dimensional inspection

fn dimensional(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/dimensional-inspection")
        .join(file)
}

const DIMENSIONAL: &str = "dimensional_inspection.ovflow.json";

#[test]
fn the_dimensional_inspection_suite_passes() {
    let suite = dimensional("dimensional_inspection.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let report = stdout_json(&output);
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6);
    assert!(cases.iter().all(|case| case["passed"] == true), "{report}");
}

#[test]
fn the_dimensional_inspection_publishes_structured_and_opaque_values() {
    let workflow = dimensional(DIMENSIONAL);
    let output = ov(&["run", workflow.to_str().unwrap(), "--json"]);
    assert!(output.status.success());
    let report = stdout_json(&output);
    let outputs = &report["outputs"];
    assert_eq!(outputs["pass"]["value"], true);
    assert_eq!(outputs["reason"]["value"], "within limits");
    let text = outputs.to_string();
    for part in [
        "worst_deviation",
        "example.dimension_report",
        "example.limits",
        "[9.75, 10.25]",
    ] {
        assert!(text.contains(part), "missing {part}: {text}");
    }
}

/// The demonstration workflow behaves the same in the editing session (what
/// the desktop application drives) and in `ov`: accepted, rejected and
/// invalid, each with the same published outputs.
#[test]
fn the_dimensional_inspection_agrees_between_the_session_and_the_cli() {
    use ov_session::{EditCommand, LayoutUpdate, Session};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("ov-cli-dimensional-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for file in [DIMENSIONAL, "dimensional_inspection.ovflow.layout.json"] {
        std::fs::copy(dimensional(file), dir.join(file)).unwrap();
    }
    let path = dir.join(DIMENSIONAL);
    let path_text = path.to_str().unwrap().to_owned();

    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    session.open(&path).unwrap();
    assert!(session.state().valid);

    let layout = |session: &mut Session, json: &str| {
        session.update_layout(serde_json::from_str::<LayoutUpdate>(json).unwrap());
    };
    let outputs = |session: &mut Session| {
        let run = session.run().unwrap();
        let report = serde_json::to_value(&run.report).unwrap();
        (report["status"].clone(), report["outputs"].clone())
    };
    let cli = |extra: &[&str]| {
        let mut args = vec!["run", path_text.as_str(), "--json"];
        args.extend_from_slice(extra);
        let report = stdout_json(&ov(&args));
        (report["status"].clone(), report["outputs"].clone())
    };

    // Accepted, with the file as it is.
    let accepted = outputs(&mut session);
    assert_eq!(accepted, cli(&[]));
    assert_eq!(accepted.1["pass"]["value"], true);

    // Rejected: a guard band supplied for this run only.
    layout(
        &mut session,
        r#"{"op": "set_run_variable", "id": "guard_band", "value": 0.125}"#,
    );
    let rejected = outputs(&mut session);
    assert_eq!(rejected, cli(&["--set", "guard_band=0.125"]));
    assert_eq!(rejected.0, "completed");
    assert_eq!(rejected.1["pass"]["value"], false);
    assert_eq!(rejected.1["reason"]["value"], "below lower limit");

    // Invalid: nothing was measured.
    layout(
        &mut session,
        r#"{"op": "set_run_input", "id": "measurements", "value": []}"#,
    );
    let invalid = outputs(&mut session);
    assert_eq!(
        invalid,
        cli(&["--set", "guard_band=0.125", "-i", "measurements=[]"])
    );
    assert_eq!(invalid.0, "failed");
    assert_eq!(invalid.1["pass"]["validity"]["state"], "invalid");

    // An edit of the specification, saved by the session, is what `ov` runs.
    layout(
        &mut session,
        r#"{"op": "set_run_input", "id": "measurements", "value": null}"#,
    );
    let command: EditCommand = serde_json::from_str(
        r#"{"op": "set_variable", "id": "spec", "variable": {
              "name": "Specification", "type": "example.tolerance", "scope": "constant",
              "value": {"nominal": 10.0, "minus": 0.5, "plus": 0.5}, "unit": "mm"}}"#,
    )
    .unwrap();
    session.apply(command).unwrap();
    assert!(session.state().valid);
    let widened = outputs(&mut session);
    session.save(None).unwrap();
    assert_eq!(widened, cli(&["--set", "guard_band=0.125"]));
    assert_eq!(widened.1["pass"]["value"], true);

    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------- migration

fn milestone_1_workflow() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../ov-engine/tests/data/milestone-1/foreground_ratio.ovflow.json")
}

#[test]
fn a_milestone_1_workflow_runs_unchanged_and_gives_the_same_results() {
    let base = example("");
    let run = |workflow: &std::path::Path| {
        let output = ov(&[
            "run",
            workflow.to_str().unwrap(),
            "-i",
            "image_path=sample.ppm",
            "--base-dir",
            base.to_str().unwrap(),
            "--json",
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout_json(&output)["outputs"].clone()
    };
    let old = run(&milestone_1_workflow());
    assert_eq!(old["foreground_pixels"]["value"], 12);
    assert_eq!(old, run(&example(WORKFLOW)));
}

#[test]
fn migrate_reports_first_and_rewrites_only_when_asked_keeping_a_backup() {
    let dir = std::env::temp_dir().join(format!("ov-cli-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("part.ovflow.json");
    let original = std::fs::read(milestone_1_workflow()).unwrap();
    std::fs::write(&file, &original).unwrap();
    let path = file.to_str().unwrap();
    let backup = dir.join("part.ovflow.json.v1.bak");

    // Without --write nothing changes on disk.
    let report = ov(&["migrate", path]);
    assert!(report.status.success());
    assert!(String::from_utf8_lossy(&report.stdout).contains("format version 1"));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    assert!(!backup.exists());

    let written = ov(&["migrate", path, "--write"]);
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        std::fs::read(example(WORKFLOW)).unwrap(),
        "the upgraded file is the committed current-format example"
    );

    // Already current: nothing to do, the backup stays.
    let again = ov(&["migrate", path, "--write"]);
    assert!(again.status.success());
    assert!(String::from_utf8_lossy(&again.stdout).contains("nothing to do"));

    // An existing backup is never overwritten.
    std::fs::write(&file, &original).unwrap();
    let refused = ov(&["migrate", path, "--write"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("already exists"));
    assert_eq!(std::fs::read(&file).unwrap(), original);

    let _ = std::fs::remove_dir_all(&dir);
}

// --------------------------------------------------------- documentation

#[test]
fn every_standard_node_is_documented() {
    let catalog = stdout_json(&ov(&["nodes", "--json"]));
    let doc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/standard-library.md"),
    )
    .unwrap();
    let missing: Vec<&str> = catalog["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["extension"] == "openvision.std")
        .map(|node| node["id"].as_str().unwrap())
        .filter(|id| !doc.contains(&format!("| `{id}` |")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/standard-library.md does not list {missing:?}"
    );
}

// ------------------------------------------------------------- variables

const LIMITS: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 2,
  "name": "limits",
  "outputs": {
    "upper": { "type": "core.float", "source": { "node": "add", "port": "result" } }
  },
  "variables": {
    "nominal": { "name": "Nominal", "type": "core.float", "scope": "constant", "value": 10.0 },
    "tolerance": { "type": "core.float", "scope": "configuration", "value": 0.5 },
    "upper": { "type": "core.float", "scope": "execution",
               "source": { "connection": { "node": "sum", "port": "result" } } }
  },
  "nodes": {
    "sum": { "type": "std.math.add", "type_version": 1,
             "inputs": { "a": { "variable": "nominal" }, "b": { "variable": "tolerance" } } },
    "add": { "type": "std.math.add", "type_version": 1,
             "inputs": { "a": { "variable": "upper" }, "b": { "const": 0.0 } } }
  }
}"#;

fn limits_project(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-cli-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("limits.ovflow.json"), LIMITS).unwrap();
    dir
}

#[test]
fn configuration_variables_are_set_from_the_command_line() {
    let dir = limits_project("set");
    let workflow = dir.join("limits.ovflow.json");
    let path = workflow.to_str().unwrap();
    let default = ov(&["run", path, "--json"]);
    let set = ov(&["run", path, "--set", "tolerance=2", "--json"]);
    let constant = ov(&["run", path, "--set", "nominal=1"]);
    let unknown = ov(&["run", path, "--set", "nope=1"]);
    let malformed = ov(&["run", path, "--set", "tolerance=wide"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(stdout_json(&default)["outputs"]["upper"]["value"], 10.5);
    assert_eq!(stdout_json(&set)["outputs"]["upper"]["value"], 12.0);
    for (output, expected) in [
        (&constant, "not a configuration variable"),
        (&unknown, "declares no variable `nope`"),
        (&malformed, "variable `tolerance`"),
    ] {
        assert_eq!(output.status.code(), Some(2));
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn test_cases_set_configuration_variables() {
    let dir = limits_project("suite");
    let suite = dir.join("limits.ovtest.json");
    std::fs::write(
        &suite,
        r#"{"format": "openvision.test", "format_version": 1,
            "workflow": "limits.ovflow.json",
            "cases": [
              {"name": "default", "expect": {"upper": {"equals": 10.5}}},
              {"name": "wide", "variables": {"tolerance": 3},
               "expect": {"upper": {"equals": 13.0}}},
              {"name": "default again", "expect": {"upper": {"equals": 10.5}}},
              {"name": "not configurable", "variables": {"nominal": 1}}
            ]}"#,
    )
    .unwrap();
    let output = ov(&["test", suite.to_str().unwrap()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("3 of 4 cases passed"), "{text}");
    assert!(
        text.contains("variable `nominal` is not a configuration variable"),
        "{text}"
    );
}

/// Variables behave the same in the editing session and in the CLI: the
/// same file and the same run values give the same report.
#[test]
fn variables_give_the_same_results_in_the_session_and_the_cli() {
    use ov_session::{LayoutUpdate, Session};
    use std::sync::Arc;

    let dir = limits_project("equivalence");
    let path = dir.join("limits.ovflow.json");
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    session.open(&path).unwrap();
    session.update_layout(LayoutUpdate::SetRunVariable {
        id: ov_core::VariableId::from_static("tolerance"),
        value: Some(ov_core::Literal::Float(0.125)),
    });
    let run = session.run().unwrap();
    let session_report = serde_json::to_value(&run.report).unwrap();

    let output = ov(&[
        "run",
        path.to_str().unwrap(),
        "--set",
        "tolerance=0.125",
        "--json",
    ]);
    std::fs::remove_dir_all(&dir).unwrap();
    let cli_report = stdout_json(&output);
    assert_eq!(cli_report["status"], session_report["status"]);
    assert_eq!(cli_report["outputs"], session_report["outputs"]);
    assert_eq!(cli_report["outputs"]["upper"]["value"], 10.125);
}

// ----------------------------------------------------------- expressions

const DEVIATION: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 2,
  "name": "deviation",
  "inputs": { "measured": { "type": "core.float", "default": 10.2 } },
  "outputs": {
    "deviation": { "type": "core.float", "source": { "node": "value", "port": "result" } },
    "within": { "type": "core.bool", "source": { "node": "check", "port": "result" } }
  },
  "variables": {
    "nominal": { "type": "core.float", "scope": "constant", "value": 10.0 },
    "tolerance": { "type": "core.float", "scope": "configuration", "value": 0.5 },
    "deviation": { "type": "core.float", "scope": "execution",
                   "source": { "expression": "abs(@measured - nominal)" } }
  },
  "nodes": {
    "value": { "type": "std.value.identity", "type_version": 1,
               "inputs": { "value": { "expression": "round(deviation * 1000) / 1000" } } },
    "check": { "type": "std.value.identity", "type_version": 1,
               "inputs": { "value": { "expression": "deviation >= 0\n  and tolerance / @measured > 0 and deviation <= tolerance" } } }
  }
}"#;

fn deviation_project(test: &str, workflow: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-cli-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("deviation.ovflow.json"), workflow).unwrap();
    dir
}

#[test]
fn expression_bindings_are_validated_and_executed_from_the_command_line() {
    let dir = deviation_project("expr", DEVIATION);
    let workflow = dir.join("deviation.ovflow.json");
    let path = workflow.to_str().unwrap();
    let validate = ov(&["validate", path]);
    let default = ov(&["run", path, "--json"]);
    let rejected = ov(&["run", path, "-i", "measured=10.75", "--json"]);
    let widened = ov(&[
        "run",
        path,
        "-i",
        "measured=10.75",
        "--set",
        "tolerance=1",
        "--json",
    ]);
    // Dividing by a measured value of zero cannot be computed: the run
    // fails, which is not the same as a part that is out of tolerance.
    let failed = ov(&["run", path, "-i", "measured=0", "--json"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(validate.status.success(), "{validate:?}");
    let report = stdout_json(&default);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["outputs"]["deviation"]["value"], 0.2);
    assert_eq!(report["outputs"]["within"]["value"], true);
    let report = stdout_json(&rejected);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["outputs"]["within"]["value"], false);
    assert_eq!(stdout_json(&widened)["outputs"]["within"]["value"], true);

    let report = stdout_json(&failed);
    assert_eq!(report["status"], "failed");
    assert_eq!(report["outputs"]["within"]["validity"]["state"], "invalid");
    assert_eq!(
        report["outputs"]["within"]["validity"]["reason"]
            .as_str()
            .map(|reason| reason.contains("check")),
        Some(true),
        "{report}"
    );
    let text = report.to_string();
    assert!(text.contains("division by zero"), "{text}");
    assert!(text.contains("2:7"), "{text}");
}

#[test]
fn expression_errors_are_printed_with_their_position() {
    let broken = DEVIATION
        .replace("abs(@measured - nominal)", "abs(@measured - nominl)")
        .replace("round(deviation * 1000) / 1000", "round(deviation *");
    let dir = deviation_project("exprerr", &broken);
    let path = dir.join("deviation.ovflow.json");
    let text_output = ov(&["validate", path.to_str().unwrap()]);
    let json_output = ov(&["validate", path.to_str().unwrap(), "--json"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(text_output.status.code(), Some(2));
    let text = String::from_utf8_lossy(&text_output.stdout);
    assert!(
        text.contains(
            "error[unknown-variable] variable `deviation`: variable `nominl` is not declared \
             (at 1:17, `nominl`)"
        ),
        "{text}"
    );
    assert!(
        text.contains("error[expression-syntax] node `value` port `value`:"),
        "{text}"
    );
    assert!(text.contains("(at 1:18)"), "{text}");

    let report = stdout_json(&json_output);
    assert_eq!(report["valid"], false);
    let spans: Vec<&serde_json::Value> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| &diagnostic["location"]["span"])
        .filter(|span| !span.is_null())
        .collect();
    assert!(
        spans.contains(&&serde_json::json!({"start": 16, "end": 22})),
        "{report}"
    );
}

/// The same file gives the same report in the editing session and the CLI.
#[test]
fn expressions_give_the_same_results_in_the_session_and_the_cli() {
    use ov_session::Session;
    use std::sync::Arc;

    let dir = deviation_project("exprequiv", DEVIATION);
    let path = dir.join("deviation.ovflow.json");
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    session.open(&path).unwrap();
    let state = serde_json::to_value(session.state().diagnostics).unwrap();
    let run = session.run().unwrap();
    let session_report = serde_json::to_value(&run.report).unwrap();
    let cli_run = ov(&["run", path.to_str().unwrap(), "--json"]);
    let cli_validate = ov(&["validate", path.to_str().unwrap(), "--json"]);
    std::fs::remove_dir_all(&dir).unwrap();

    let cli_report = stdout_json(&cli_run);
    assert_eq!(cli_report["status"], session_report["status"]);
    assert_eq!(cli_report["outputs"], session_report["outputs"]);
    assert_eq!(stdout_json(&cli_validate)["diagnostics"], state);
}

#[test]
fn every_standard_function_is_documented() {
    let catalog = stdout_json(&ov(&["nodes", "--json"]));
    let doc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/standard-library.md"),
    )
    .unwrap();
    let functions = catalog["functions"].as_array().unwrap();
    assert!(functions.len() > 20, "the standard functions are listed");
    let missing: Vec<&str> = functions
        .iter()
        .filter(|function| function["extension"] == "openvision.std")
        .map(|function| function["signature"].as_str().unwrap())
        .filter(|signature| !doc.contains(&format!("| `{signature}` |")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/standard-library.md does not list {missing:?}"
    );
}

const SCALED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Scaled",
  "inputs": { "value": { "type": "core.float", "default": 1.5 } },
  "outputs": { "result": { "type": "core.float", "source": { "node": "again", "port": "y" } } },
  "subgraphs": {
    "scale": {
      "name": "Scale", "description": "Multiplies by a factor.",
      "inputs": { "x": { "type": "core.float" },
                  "factor": { "type": "core.float", "default": 2.0 } },
      "outputs": { "y": { "type": "core.float",
                          "source": { "node": "times", "port": "result" } } },
      "nodes": {
        "times": { "type": "std.math.multiply", "type_version": 1,
                   "inputs": { "a": { "input": "x" }, "b": { "input": "factor" } } }
      }
    }
  },
  "nodes": {
    "first": { "call": "scale", "inputs": { "x": { "input": "value" } } },
    "again": { "call": "scale",
               "inputs": { "x": { "connection": { "node": "first", "port": "y" } },
                           "factor": { "const": 10.0 } } }
  }
}"#;

fn scaled_project(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-cli-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("scaled.ovflow.json"), SCALED).unwrap();
    dir
}

#[test]
fn a_workflow_with_subgraphs_runs_and_reports_what_happened_inside_each_call() {
    let dir = scaled_project("subgraphs");
    let workflow = dir.join("scaled.ovflow.json");
    let path = workflow.to_str().unwrap();
    let validated = ov(&["validate", path]);
    let json = ov(&["run", path, "--input", "value=2", "--json"]);
    let text = ov(&["run", path]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(validated.status.success());
    assert!(json.status.success());
    let report = stdout_json(&json);
    assert_eq!(report["outputs"]["result"]["value"], 40.0);
    let first = &report["nodes"][0];
    assert_eq!(first["node"], "first");
    assert_eq!(first["node_type"], "core.call");
    assert_eq!(first["nested"][0]["subgraph"], "scale");
    assert_eq!(first["nested"][0]["status"], "completed");
    assert_eq!(first["nested"][0]["nodes"][0]["node"], "times");

    assert!(text.status.success());
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("[scale]"), "{text}");
    assert!(text.contains("std.math.multiply"), "{text}");
}

#[test]
fn a_subgraph_runs_on_its_own_from_the_command_line() {
    let dir = scaled_project("subgraph-alone");
    let workflow = dir.join("scaled.ovflow.json");
    let path = workflow.to_str().unwrap();
    let alone = ov(&[
        "run",
        path,
        "--subgraph",
        "scale",
        "--input",
        "x=4",
        "--json",
    ]);
    let required = ov(&["run", path, "--subgraph", "scale"]);
    let unknown = ov(&["run", path, "--subgraph", "nope"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(alone.status.success());
    assert_eq!(stdout_json(&alone)["outputs"]["y"]["value"], 8.0);
    // Its input `x` has no default: without it the run is not valid.
    assert_ne!(required.status.code(), Some(0));
    assert_eq!(unknown.status.code(), Some(2));
    let text = String::from_utf8_lossy(&unknown.stderr);
    assert!(text.contains("no subgraph `nope`"), "{text}");
}

#[test]
fn budgets_are_set_from_the_command_line_and_stop_a_run_as_invalid() {
    let dir = scaled_project("budget");
    let workflow = dir.join("scaled.ovflow.json");
    let path = workflow.to_str().unwrap();
    let enough = ov(&["run", path, "--max-operations", "4", "--json"]);
    let short = ov(&["run", path, "--max-operations", "3", "--json"]);
    let text = ov(&["run", path, "--max-operations", "3"]);
    let no_time = ov(&["run", path, "--max-duration-ms", "0", "--json"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(enough.status.success());
    // Two calls and one node inside each: the fourth operation is refused.
    assert_eq!(short.status.code(), Some(1));
    let report = stdout_json(&short);
    assert_eq!(report["outputs"]["result"]["validity"]["state"], "invalid");
    let again = &report["nodes"][1];
    assert_eq!(again["status"], "failed");
    assert_eq!(again["error"]["kind"], "budget");
    assert_eq!(again["error"]["path"][0]["subgraph"], "scale");
    assert_eq!(again["error"]["path"][0]["node"], "times");
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("(in scale/times)"), "{text}");

    assert_eq!(no_time.status.code(), Some(1));
    assert_eq!(stdout_json(&no_time)["nodes"][0]["error"]["kind"], "budget");
}

const GUARDED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Guarded division",
  "inputs": { "a": { "type": "core.float", "default": 6.0 },
              "b": { "type": "core.float", "default": 3.0 },
              "mode": { "type": "std.image.threshold_mode", "default": "binary" } },
  "outputs": { "q": { "type": "core.float", "source": { "node": "safe", "port": "q" } },
               "m": { "type": "core.float", "source": { "node": "by_mode", "port": "q" } } },
  "subgraphs": {
    "divide": {
      "inputs": { "a": { "type": "core.float" }, "b": { "type": "core.float" } },
      "outputs": { "q": { "type": "core.float", "source": { "node": "op", "port": "result" } } },
      "nodes": { "op": { "type": "std.math.divide", "type_version": 1,
                         "inputs": { "a": { "input": "a" }, "b": { "input": "b" } } } }
    },
    "multiply": {
      "inputs": { "a": { "type": "core.float" }, "b": { "type": "core.float" } },
      "outputs": { "q": { "type": "core.float", "source": { "node": "op", "port": "result" } } },
      "nodes": { "op": { "type": "std.math.multiply", "type_version": 1,
                         "inputs": { "a": { "input": "a" }, "b": { "input": "b" } } } }
    }
  },
  "nodes": {
    "safe": { "if": { "then": "divide", "else": "multiply" },
              "inputs": { "condition": { "expression": "@b != 0.0" },
                          "a": { "input": "a" }, "b": { "input": "b" } } },
    "by_mode": { "match": { "type": "std.image.threshold_mode",
                            "cases": [ { "when": "binary", "run": "multiply" } ],
                            "default": "divide" },
                 "inputs": { "value": { "input": "mode" },
                             "a": { "input": "a" }, "b": { "const": 2.0 } } }
  }
}"#;

#[test]
fn branches_run_lazily_from_the_command_line_and_say_which_one_ran() {
    let dir = std::env::temp_dir().join(format!("ov-cli-branches-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let workflow = dir.join("guarded.ovflow.json");
    std::fs::write(&workflow, GUARDED).unwrap();
    let path = workflow.to_str().unwrap();
    let divided = ov(&["run", path, "--json"]);
    let guarded = ov(&[
        "run",
        path,
        "--input",
        "b=0",
        "--input",
        "mode=binary_inverse",
        "--json",
    ]);
    let text = ov(&["run", path, "--input", "b=0"]);
    let broken = std::fs::read_to_string(&workflow)
        .unwrap()
        .replace(r#""default": "divide" }"#, r#""default": "nowhere" }"#);
    std::fs::write(&workflow, broken).unwrap();
    let invalid = ov(&["validate", path]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(divided.status.success());
    let report = stdout_json(&divided);
    assert_eq!(report["outputs"]["q"]["value"], 2.0);
    assert_eq!(report["outputs"]["m"]["value"], 12.0);
    let by = |report: &serde_json::Value, node: &str| {
        report["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["node"] == node)
            .unwrap()
            .clone()
    };
    assert_eq!(by(&report, "safe")["node_type"], "core.if");
    assert_eq!(by(&report, "safe")["nested"][0]["label"], "then");
    assert_eq!(by(&report, "by_mode")["nested"][0]["label"], "case binary");

    // b = 0: the division is not chosen and therefore cannot fail.
    assert!(guarded.status.success());
    let report = stdout_json(&guarded);
    assert_eq!(report["outputs"]["q"]["value"], 0.0);
    assert_eq!(by(&report, "safe")["nested"].as_array().unwrap().len(), 1);
    assert_eq!(by(&report, "safe")["nested"][0]["subgraph"], "multiply");
    assert_eq!(by(&report, "by_mode")["nested"][0]["label"], "default");
    assert_eq!(report["outputs"]["m"]["value"], 3.0);
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("[else: multiply]"), "{text}");

    assert_eq!(invalid.status.code(), Some(2));
    let text = String::from_utf8_lossy(&invalid.stderr).into_owned()
        + &String::from_utf8_lossy(&invalid.stdout);
    assert!(
        text.contains("unknown-subgraph") && text.contains("nowhere"),
        "{text}"
    );
}

#[test]
fn loops_run_from_the_command_line_within_their_bounds() {
    let workflow = example("../width-tolerances/width_tolerances.ovflow.json");
    let path = workflow.to_str().unwrap();
    let ran = ov(&["run", path, "--json"]);
    let empty = ov(&["run", path, "--input", "widths=[]", "--json"]);
    let limited = ov(&["run", path, "--max-loop-iterations", "2", "--json"]);
    let too_long = ov(&["run", path, "--max-collection-size", "2", "--json"]);
    let text = ov(&["run", path]);
    let suite = ov(&[
        "test",
        example("../width-tolerances/width_tolerances.ovtest.json")
            .to_str()
            .unwrap(),
    ]);

    assert!(ran.status.success());
    let report = stdout_json(&ran);
    assert_eq!(
        report["outputs"]["deviations"]["value"]["items"],
        serde_json::json!([0.0, 0.25, 1.0])
    );
    assert_eq!(
        report["outputs"]["good"]["value"]["items"],
        serde_json::json!([10.0, 10.25])
    );
    assert_eq!(report["outputs"]["worst"]["value"], 1.0);
    assert_eq!(report["outputs"]["all_ok"]["value"], false);
    let each = &report["nodes"][0];
    assert_eq!(each["node_type"], "core.for_each");
    assert_eq!(each["nested"].as_array().unwrap().len(), 3);
    assert_eq!(each["nested"][2]["iteration"], 2);

    assert!(empty.status.success());
    let report = stdout_json(&empty);
    assert_eq!(
        report["outputs"]["good"]["value"]["items"],
        serde_json::json!([])
    );
    assert_eq!(report["outputs"]["all_ok"]["value"], true);
    assert!(report["nodes"][0].get("nested").is_none());

    // A run stopped by a budget is invalid: exit code 1 and no values.
    for (output, expected) in [(&limited, "2 loop iterations"), (&too_long, "lists of 2")] {
        assert_eq!(output.status.code(), Some(1));
        let report = stdout_json(output);
        assert_eq!(report["status"], "failed");
        assert_eq!(report["nodes"][0]["error"]["kind"], "budget");
        let message = report["nodes"][0]["error"]["message"].as_str().unwrap();
        assert!(message.contains(expected), "{message}");
        assert_eq!(report["outputs"]["all_ok"]["validity"]["state"], "invalid");
    }

    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("[check_width #2]"), "{text}");
    assert!(suite.status.success());
}

/// A counter in a state variable, a `try` around a requirement, and two
/// journal entries whose order is stated.
const GUARDED_LOG: &str = include_str!("../../../examples/guarded-log/guarded_log.ovflow.json");

#[test]
fn state_handled_failures_and_effects_run_from_the_command_line() {
    let dir = std::env::temp_dir().join(format!("ov-cli-effects-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let workflow = dir.join("guarded_log.ovflow.json");
    std::fs::write(&workflow, GUARDED_LOG).unwrap();
    let path = workflow.to_str().unwrap();
    let valid = ov(&["validate", path]);
    let ran = ov(&["run", path, "--json"]);
    let recovered = ov(&["run", path, "--input", "value=-4", "--json"]);
    let text = ov(&["run", path, "--input", "value=-4"]);
    // Without the order between the two writes the workflow is rejected.
    let mut ambiguous: serde_json::Value = serde_json::from_str(GUARDED_LOG).unwrap();
    ambiguous["nodes"]["count_end"]["after"] = serde_json::json!(["guard"]);
    let ambiguous = serde_json::to_string(&ambiguous).unwrap();
    std::fs::write(&workflow, ambiguous).unwrap();
    let rejected = ov(&["validate", path]);
    // Without the order between the effects it is accepted with a warning.
    let mut unordered: serde_json::Value = serde_json::from_str(GUARDED_LOG).unwrap();
    unordered["nodes"]["end"]
        .as_object_mut()
        .unwrap()
        .remove("after");
    let unordered = serde_json::to_string(&unordered).unwrap();
    std::fs::write(&workflow, unordered).unwrap();
    let warned = ov(&["validate", path]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    assert!(ran.status.success());
    let report = stdout_json(&ran);
    assert_eq!(
        report["outputs"]["result"]["value"]
            .as_f64()
            .unwrap()
            .round(),
        2.0
    );
    assert_eq!(report["outputs"]["recovered"]["value"], false);
    assert_eq!(report["outputs"]["steps"]["value"], 2);

    // The failure is handled: a completed run that says it was recovered.
    assert!(recovered.status.success());
    let report = stdout_json(&recovered);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["outputs"]["result"]["value"], 0.0);
    assert_eq!(report["outputs"]["recovered"]["value"], true);
    let guard = report["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node"] == "guard")
        .unwrap();
    assert_eq!(guard["node_type"], "core.try");
    assert_eq!(guard["nested"][0]["status"], "failed");
    assert_eq!(guard["nested"][1]["label"], "fallback");

    // The effects, in the stated order, with what the fallback was told.
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    let journal = text
        .split("journal:")
        .nth(1)
        .unwrap_or_else(|| panic!("{text}"));
    let entries: Vec<&str> = journal
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        entries,
        ["begin", "root/positive: no root of a negative value", "end"]
    );
    assert!(text.contains("[fallback: zero]"), "{text}");

    assert_eq!(rejected.status.code(), Some(2));
    let said = String::from_utf8_lossy(&rejected.stderr).into_owned()
        + &String::from_utf8_lossy(&rejected.stdout);
    assert!(said.contains("ambiguous-state-access"), "{said}");

    assert!(warned.status.success());
    let said = String::from_utf8_lossy(&warned.stderr).into_owned()
        + &String::from_utf8_lossy(&warned.stdout);
    assert!(said.contains("unordered-effects"), "{said}");
}

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

#[test]
fn a_workflow_and_the_catalog_are_described_for_programs() {
    let workflow = repo("examples/guarded-log/guarded_log.ovflow.json");
    let path = workflow.to_str().unwrap();
    let inspected = ov(&["inspect", path, "--json"]);
    assert!(inspected.status.success());
    let inspection = stdout_json(&inspected);
    assert_eq!(inspection["schema"], "openvision.inspection");
    assert_eq!(inspection["schema_version"], 1);
    assert_eq!(inspection["valid"], true);
    assert_eq!(
        inspection["order"],
        serde_json::json!(["begin", "count_begin", "guard", "count_end", "end"])
    );
    assert_eq!(inspection["counts"]["nodes"], 9);
    // Types the compiler resolved and the ports of a structured operation.
    let guard = &inspection["nodes"]["guard"];
    assert_eq!(guard["kind"], "core.try");
    assert_eq!(guard["operation"]["fallback"], "zero");
    assert_eq!(guard["outputs"]["recovered"], "core.bool");
    assert_eq!(guard["inputs"]["value"]["binding"]["input"], "value");
    assert_eq!(guard["capabilities"]["side_effects"], true);
    assert_eq!(
        inspection["subgraphs"]["root"]["nodes"]["positive"]["outputs"]["value"],
        "core.float"
    );

    // The content hash is of what the file says, not of how it is written.
    let hash = inspection["content_hash"].as_str().unwrap();
    assert!(hash.starts_with("fnv1a64:") && hash.len() == 24, "{hash}");
    let dir = std::env::temp_dir().join(format!("ov-cli-inspect-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let minified = dir.join("minified.ovflow.json");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&workflow).unwrap()).unwrap();
    std::fs::write(&minified, serde_json::to_string(&value).unwrap()).unwrap();
    let again = stdout_json(&ov(&["inspect", minified.to_str().unwrap(), "--json"]));
    let validated = stdout_json(&ov(&["validate", minified.to_str().unwrap(), "--json"]));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(again["content_hash"], hash);
    assert_eq!(validated["content_hash"], hash);
    assert_eq!(validated["schema"], "openvision.validation");

    // A limit leaves nodes out and says so; the counts stay whole.
    let limited = stdout_json(&ov(&["inspect", path, "--json", "--max-nodes", "2"]));
    assert_eq!(limited["nodes"].as_object().unwrap().len(), 2);
    assert_eq!(limited["nodes_omitted"], 3);
    assert_eq!(limited["counts"]["nodes"], 9);

    // The compact projection: one line per thing, and much smaller.
    let compact = ov(&["inspect", path, "--compact"]);
    let text = String::from_utf8(compact.stdout).unwrap();
    assert!(text.starts_with("workflow \"Guarded log\"\n"), "{text}");
    assert!(
        text.contains(
            "\nguard = try {\"body\":\"root\",\"fallback\":\"zero\"}(value=@value) after begin\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("\n  root = std.math.abs(value={sqrt($positive.value)})\n"),
        "{text}"
    );
    assert!(text.contains("\nstate steps: core.int = 0\n"), "{text}");
    let sizes = &inspection["sizes"];
    assert_eq!(sizes["compact"], text.len());
    assert_eq!(
        sizes["canonical"],
        std::fs::read_to_string(&workflow).unwrap().len()
    );
    assert!(
        sizes["compact"].as_u64().unwrap() * 2 < sizes["canonical_minified"].as_u64().unwrap(),
        "{sizes}"
    );

    let types = stdout_json(&ov(&["types", "--json"]));
    assert_eq!(types["schema"], "openvision.types");
    assert!(
        types["types"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == "core.float")
    );
    let functions = stdout_json(&ov(&["functions", "--json"]));
    assert_eq!(functions["schema"], "openvision.functions");
    assert!(
        functions["functions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "sqrt")
    );
    assert!(functions["expression_language"].is_object());
    assert_eq!(
        stdout_json(&ov(&["nodes", "--json"]))["schema"],
        "openvision.catalog"
    );
    assert_eq!(
        stdout_json(&ov(&["run", path, "--json"]))["schema"],
        "openvision.run"
    );
}

#[test]
fn a_patch_is_applied_to_a_workflow_file_or_refused_without_writing() {
    let dir = std::env::temp_dir().join(format!("ov-cli-patch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let workflow = dir.join("guarded_log.ovflow.json");
    let original =
        std::fs::read_to_string(repo("examples/guarded-log/guarded_log.ovflow.json")).unwrap();
    std::fs::write(&workflow, &original).unwrap();
    let path = workflow.to_str().unwrap();
    let patch = repo("examples/guarded-log/publish_doubled.ovpatch.json");
    let patch = patch.to_str().unwrap();
    let on_disk = || std::fs::read_to_string(&workflow).unwrap();
    let hash = stdout_json(&ov(&["inspect", path, "--json"]))["content_hash"]
        .as_str()
        .unwrap()
        .to_owned();

    // A dry run answers everything and writes nothing.
    let dry = ov(&[
        "patch",
        path,
        patch,
        "--dry-run",
        "--expect-hash",
        &hash,
        "--json",
    ]);
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry = stdout_json(&dry);
    assert_eq!(dry["schema"], "openvision.patch-result");
    assert_eq!(
        (
            &dry["dry_run"],
            &dry["applied"],
            &dry["written"],
            &dry["changed"]
        ),
        (&true.into(), &false.into(), &false.into(), &true.into())
    );
    assert_eq!(dry["resolved"]["double"], "multiply");
    assert_eq!(
        dry["changes"]["nodes_added"],
        serde_json::json!(["multiply"])
    );
    assert_eq!(dry["content_hash_before"], hash.as_str());
    assert_eq!(on_disk(), original);

    // A patch that is refused: exit code 1, the reason as data, no write.
    let refused = |args: &[&str], code: &str| {
        let output = ov(args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = stdout_json(&output);
        assert_eq!(result["schema"], "openvision.patch-result");
        assert_eq!(
            (&result["applied"], &result["written"]),
            (&false.into(), &false.into())
        );
        assert_eq!(result["error"]["code"], code);
        assert!(!output.stderr.is_empty(), "people are told on stderr");
        result
    };
    refused(
        &[
            "patch",
            path,
            patch,
            "--expect-hash",
            "fnv1a64:0000000000000000",
            "--json",
        ],
        "stale-content",
    );
    let bad = dir.join("bad.ovpatch.json");
    std::fs::write(&bad, r#"{"format": "openvision.patch", "format_version": 1, "policy": "executable",
        "operations": [
          {"op": "remove_nodes", "nodes": ["end"]},
          {"op": "connect", "from_node": "nowhere", "from_port": "x", "to_node": "begin", "to_port": "entry"}]}"#).unwrap();
    let result = refused(
        &["patch", path, bad.to_str().unwrap(), "--json"],
        "operation-rejected",
    );
    assert_eq!(
        (&result["error"]["operation"], &result["error"]["reason"]),
        (&1.into(), &"unknown-node".into())
    );
    // A draft where a workflow that runs is required.
    std::fs::write(&bad, r#"{"format": "openvision.patch", "format_version": 1, "policy": "executable",
        "operations": [{"op": "add_node", "node_type": "std.math.add", "id": null, "position": null}]}"#).unwrap();
    let result = refused(
        &["patch", path, bad.to_str().unwrap(), "--json"],
        "not-executable",
    );
    assert_eq!(result["error"]["diagnostics"][0]["code"], "missing-input");
    refused(&["patch", path, path, "--json"], "wrong-format");
    assert_eq!(on_disk(), original);

    // What cannot be carried out at all: exit code 2 and an error document.
    let missing = ov(&[
        "patch",
        dir.join("none.json").to_str().unwrap(),
        patch,
        "--json",
    ]);
    assert_eq!(missing.status.code(), Some(2));
    let error = stdout_json(&missing);
    assert_eq!(error["schema"], "openvision.error");
    assert_eq!(error["error"]["code"], "unreadable-file");
    let invalid = ov(&["inspect", patch, "--json"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        stdout_json(&invalid)["error"]["code"],
        "invalid-workflow-file"
    );

    // To another file: the original stays.
    let copy = dir.join("patched.ovflow.json");
    let output = ov(&[
        "patch",
        path,
        patch,
        "--output",
        copy.to_str().unwrap(),
        "--json",
    ]);
    assert!(output.status.success());
    assert_eq!(on_disk(), original);
    assert!(copy.exists());

    // In place, guarded by the hash that was read.
    let applied = ov(&["patch", path, patch, "--expect-hash", &hash, "--json"]);
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied = stdout_json(&applied);
    assert_eq!(
        (
            &applied["applied"],
            &applied["written"],
            &applied["executable"]
        ),
        (&true.into(), &true.into(), &true.into())
    );
    assert_eq!(applied["changes"], dry["changes"]);
    assert_eq!(applied["content_hash"], dry["content_hash"]);
    assert_eq!(
        on_disk(),
        std::fs::read_to_string(&copy).unwrap(),
        "the same patch, the same file"
    );
    let now = stdout_json(&ov(&["inspect", path, "--json"]));
    assert_eq!(now["content_hash"], applied["content_hash"]);
    assert!(on_disk().ends_with("}\n") && !on_disk().contains('\r'));
    // Only the workflow was written: no layout, no temporary file.
    let files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 3, "{files:?}");

    // The patched workflow runs.
    let run = stdout_json(&ov(&["run", path, "--input", "value=16", "--json"]));
    assert_eq!(run["outputs"]["doubled"]["value"], 8.0);

    // The patch was written against the file as it was: applying it again
    // with that hash is refused.
    let patched = on_disk();
    refused(
        &["patch", path, patch, "--expect-hash", &hash, "--json"],
        "stale-content",
    );
    assert_eq!(on_disk(), patched);

    // Without --json the answer is for people.
    let text = ov(&["patch", path, patch, "--dry-run"]);
    let said = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(
        said.contains("dry run: nothing written") && said.contains("double = multiply_2"),
        "{said}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------ the component inspection example

const COMPONENTS: &str = "examples/component-inspection/component_inspection.ovflow.json";

#[test]
fn the_component_inspection_suite_passes() {
    let suite = repo("examples/component-inspection/component_inspection.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["cases"].as_array().unwrap().len(), 10);
}

#[test]
fn a_test_case_states_the_kind_of_error_it_expects() {
    let dir = std::env::temp_dir().join(format!("ov-cli-kind-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        repo(COMPONENTS),
        dir.join("component_inspection.ovflow.json"),
    )
    .unwrap();
    let suite = dir.join("kind.ovtest.json");
    std::fs::write(
        &suite,
        r#"{"format": "openvision.test", "format_version": 1,
            "workflow": "component_inspection.ovflow.json",
            "cases": [{"name": "stopped by the budget", "status": "failed",
                       "budget": {"max_loop_iterations": 2}, "error_kind": "cancelled"}]}"#,
    )
    .unwrap();
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report = stdout_json(&output);
    let failure = report["cases"][0]["failures"][0].as_str().unwrap();
    assert!(
        failure.contains("`cancelled`") && failure.contains("budget"),
        "{failure}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_nested_run_is_reported_as_a_tree_and_as_events_at_the_level_asked_for() {
    let workflow = repo(COMPONENTS);
    let path = workflow.to_str().unwrap();

    let report = stdout_json(&ov(&["run", path, "--json"]));
    assert_eq!(report["schema"], "openvision.run");
    assert_eq!(report["trace_level"], "normal");
    let each = report["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node"] == "each")
        .unwrap();
    assert_eq!(each["nested"].as_array().unwrap().len(), 4);
    assert!(each["exclusive_duration_ns"].as_u64() <= each["duration_ns"].as_u64());
    // A call inside an iteration: three levels.
    let judge = &each["nested"][2]["nodes"][1];
    assert_eq!(judge["node"], "judge");
    assert_eq!(judge["nested"][0]["subgraph"], "judge");
    assert!(judge.get("outputs").is_none(), "values only at level debug");

    let debug = stdout_json(&ov(&["run", path, "--trace", "debug", "--json"]));
    let each = debug["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node"] == "each")
        .unwrap();
    assert_eq!(each["nested"][1]["nodes"][1]["outputs"]["ok"], "true");

    let minimal = stdout_json(&ov(&["run", path, "--trace", "minimal", "--json"]));
    assert_eq!(minimal["status"], "completed");
    assert_eq!(minimal["nodes"].as_array().unwrap().len(), 0);
    assert_eq!(minimal["outputs"]["accepted"]["value"], true);

    let trace = stdout_json(&ov(&["run", path, "--events", "--json"]));
    assert_eq!(trace["schema"], "openvision.trace");
    let events = trace["events"].as_array().unwrap();
    let at = |path: &str| {
        events
            .iter()
            .find(|event| event["path"] == path)
            .unwrap_or_else(|| panic!("no event at {path}"))
    };
    let inner = at("each[2]/judge[judge]/ok");
    assert_eq!(inner["kind"], "node");
    assert_eq!(inner["depth"], 2);
    assert_eq!(inner["parent"], at("each[2]/judge[judge]")["id"]);
    assert_eq!(
        at("each[2]/judge[judge]")["parent"],
        at("each[2]/judge")["id"]
    );
    assert_eq!(at("verdict[case every]")["subgraph"], "every_within");
    assert_eq!(at("stats[body]")["status"], "completed");

    // The bound on the trace is set from the command line and reported.
    let bounded = stdout_json(&ov(&["run", path, "--max-trace-entries", "6", "--json"]));
    assert_eq!(bounded["status"], "completed");
    assert_eq!(bounded["trace_truncated"], true);
}

#[test]
fn the_component_inspection_is_patched_validated_and_rerun_without_a_gui() {
    let dir = std::env::temp_dir().join(format!("ov-cli-components-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let workflow = dir.join("component_inspection.ovflow.json");
    std::fs::copy(repo(COMPONENTS), &workflow).unwrap();
    let path = workflow.to_str().unwrap();
    let patch = repo("examples/component-inspection/publish_inspected.ovpatch.json");
    let patch = patch.to_str().unwrap();

    let before = stdout_json(&ov(&["run", path, "--json"]));
    assert!(before["outputs"].get("inspected").is_none());
    let hash = stdout_json(&ov(&["inspect", path, "--json"]))["content_hash"]
        .as_str()
        .unwrap()
        .to_owned();

    let applied = ov(&["patch", path, patch, "--expect-hash", &hash, "--json"]);
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied = stdout_json(&applied);
    assert_eq!(
        (&applied["applied"], &applied["written"]),
        (&true.into(), &true.into())
    );
    let node = applied["resolved"]["count"].as_str().unwrap().to_owned();

    let validation = stdout_json(&ov(&["validate", path, "--json"]));
    assert_eq!(validation["valid"], true);
    assert_eq!(validation["content_hash"], applied["content_hash"]);

    let after = stdout_json(&ov(&["run", path, "--json"]));
    assert_eq!(after["status"], "completed");
    assert_eq!(after["outputs"]["inspected"]["value"], 4);
    assert_eq!(after["outputs"]["accepted"], before["outputs"]["accepted"]);
    assert!(
        after["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["node"] == node.as_str()),
        "the node the patch added ran"
    );

    // The patch was written against the workflow as it was: applying it
    // again with the hash that was read then is refused.
    let again = ov(&["patch", path, patch, "--expect-hash", &hash, "--json"]);
    assert_eq!(again.status.code(), Some(1));
    assert_eq!(stdout_json(&again)["error"]["code"], "stale-content");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cancelled_component_inspection_is_invalid_and_says_so() {
    use ov_engine::{Executor, RunOptions, RunStatus, Validity, Workflow, compile};

    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let text = std::fs::read_to_string(repo(COMPONENTS)).unwrap();
    let workflow = Workflow::from_json(&text).unwrap();
    let mut executor = Executor::new(compile(&workflow, &registry).plan.unwrap()).unwrap();

    let options = RunOptions::default();
    options.cancel.cancel();
    let report = executor.run(&Default::default(), &options);
    assert_eq!(report.status, RunStatus::Cancelled);
    for (id, output) in &report.outputs {
        assert!(
            matches!(output.validity, Validity::Invalid { .. }),
            "`{id}` of a cancelled run is not a result"
        );
    }

    // The same executor runs again once nothing asks it to stop.
    let report = executor.run(&Default::default(), &RunOptions::default());
    assert_eq!(report.status, RunStatus::Completed);
}

#[test]
fn every_example_has_one_canonical_form_and_one_content_hash() {
    use ov_engine::{Workflow, content_hash};

    for file in [
        "examples/foreground-ratio/foreground_ratio.ovflow.json",
        "examples/dimensional-inspection/dimensional_inspection.ovflow.json",
        "examples/width-tolerances/width_tolerances.ovflow.json",
        "examples/guarded-log/guarded_log.ovflow.json",
        COMPONENTS,
    ] {
        let text = std::fs::read_to_string(repo(file)).unwrap();
        let workflow = Workflow::from_json(&text).unwrap();
        let canonical = workflow.to_json().unwrap();
        let again = Workflow::from_json(&canonical).unwrap();
        assert_eq!(
            again, workflow,
            "{file}: the canonical form reads back as the same workflow"
        );
        assert_eq!(
            again.to_json().unwrap(),
            canonical,
            "{file}: writing it again changes nothing"
        );
        assert_eq!(
            content_hash(&again).unwrap(),
            content_hash(&workflow).unwrap(),
            "{file}"
        );
        assert!(!canonical.contains('\r'), "{file}: line endings");
        // The command line reports the same hash for the file as it is written.
        let inspected = stdout_json(&ov(&["inspect", repo(file).to_str().unwrap(), "--json"]));
        assert_eq!(
            inspected["content_hash"],
            content_hash(&workflow).unwrap().as_str()
        );
    }
}

/// `ov patch` and an open desktop document edit the same file: the patch
/// is not lost to an ordinary save of the document, the document can show
/// it without losing its own unsaved edit, and only an explicit overwrite
/// replaces it.
#[test]
fn a_patch_applied_by_ov_is_not_silently_overwritten_by_a_session_save() {
    use ov_session::{DiskStatus, EditCommand, Session, SessionError};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("ov-cli-conflict-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in [WORKFLOW, "foreground_ratio.ovflow.layout.json"] {
        std::fs::copy(example(file), dir.join(file)).unwrap();
    }
    let path = dir.join(WORKFLOW);
    let patch = dir.join("rename.ovpatch.json");
    std::fs::write(
        &patch,
        r#"{"format": "openvision.patch", "format_version": 1, "policy": "executable",
            "operations": [{"op": "set_binding", "node": "threshold", "port": "threshold",
                            "binding": {"const": 77}}]}"#,
    )
    .unwrap();

    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    session.open(&path).unwrap();
    // An unsaved edit in the document ...
    let edit: EditCommand =
        serde_json::from_str(r#"{"op": "set_metadata", "name": "local edit", "description": ""}"#)
            .unwrap();
    session.apply(edit).unwrap();

    // ... while `ov patch` changes the file.
    let output = ov(&[
        "patch",
        path.to_str().unwrap(),
        patch.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let patched = std::fs::read(&path).unwrap();
    assert!(matches!(
        session.disk_status().unwrap(),
        DiskStatus::Modified { .. }
    ));

    // The ordinary save refuses and the patched file is untouched.
    assert!(matches!(
        session.save(None),
        Err(SessionError::ExternallyModified { .. })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), patched);

    // Reloading shows the patch; undo brings the local edit back on top
    // of the version before the patch, as the person had it.
    session.reload().unwrap();
    let threshold = |session: &Session| {
        serde_json::to_value(&session.workflow().nodes[&ov_core::NodeId::new("threshold").unwrap()])
            .unwrap()["inputs"]["threshold"]
            .clone()
    };
    assert_eq!(threshold(&session), serde_json::json!({"const": 77}));
    session.undo().unwrap();
    assert_eq!(session.workflow().name, "local edit");

    // Saving now is a decision made after the patch was shown: the file
    // is the one the session read when reloading, so nothing is refused.
    session.save(None).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(saved["name"], "local edit");
}

// ------------------------------------------ the multi-component example

#[test]
fn the_multi_component_suite_passes_with_one_outcome_per_component() {
    let suite = repo("examples/multi-component/multi_component.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["cases"].as_array().unwrap().len(), 6);
    let run = ov(&[
        "run",
        repo("examples/multi-component/multi_component.ovflow.json")
            .to_str()
            .unwrap(),
        "--input",
        "image_path=sizes.pgm",
        "--json",
    ]);
    let report = stdout_json(&run);
    assert!(run.status.success(), "{report:#}");
    assert!(report.to_string().contains("hole_centred"), "{report:#}");
}

// ------------------------------------- the industrial-localization example

#[test]
fn the_industrial_localization_suite_passes_with_opencv_and_is_refused_without() {
    let suite = repo("examples/industrial-localization/industrial_localization.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    if cfg!(feature = "opencv") {
        assert!(output.status.success(), "{report:#}");
        assert_eq!(report["cases"].as_array().unwrap().len(), 10, "{report:#}");
        let run = ov(&[
            "run",
            repo("examples/industrial-localization/industrial_localization.ovflow.json")
                .to_str()
                .unwrap(),
            "--input",
            "image_path=rotated_far.pgm",
            "--json",
        ]);
        let report = stdout_json(&run);
        assert!(run.status.success(), "{report:#}");
        let outputs = &report["outputs"];
        assert_eq!(outputs["outcome"]["value"], "good", "{report:#}");
        let angle = outputs["angle"]["value"].as_f64().unwrap();
        assert!((angle + 71.0).abs() < 1.0, "{report:#}");
    } else {
        // Exit 2: the inspection could not be carried out in this build.
        assert_eq!(output.status.code(), Some(2), "{report:#}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("capability-unavailable"), "{stderr}");
    }
}

/// The same localization with the edge matcher runs in every build.
#[test]
fn the_edge_localization_suite_passes_without_opencv() {
    let suite = repo("examples/industrial-localization/edge_localization.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["cases"].as_array().unwrap().len(), 11, "{report:#}");
}

/// The precision-measurement example (find tools, calipers) runs in
/// every build.
#[test]
fn the_precision_measurement_suite_passes() {
    let suite = repo("examples/precision-measurement/precision_measurement.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["cases"].as_array().unwrap().len(), 8, "{report:#}");
}

/// `ov pattern save` writes the model a training workflow publishes; the
/// example's committed model is what it writes, byte for byte in content
/// (same checksum), and a model file loads back in a run.
#[test]
fn a_trained_pattern_model_is_saved_as_the_example_s_model_file() {
    let folder = repo("examples/industrial-localization");
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-cli-pattern-save");
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).unwrap();
    let to = target.join("bracket.ovpattern.json");
    let output = ov(&[
        "pattern",
        "save",
        folder.join("train_bracket.ovflow.json").to_str().unwrap(),
        "--output",
        "model",
        "--to",
        to.to_str().unwrap(),
        "--json",
    ]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["schema"], "openvision.pattern-save");
    assert_eq!(report["files"].as_array().unwrap().len(), 2, "{report:#}");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&to).unwrap()).unwrap();
    let committed: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(folder.join("bracket.ovpattern.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(written, committed);
    assert_eq!(
        std::fs::read(target.join("bracket.template.png")).unwrap(),
        std::fs::read(folder.join("bracket.template.png")).unwrap()
    );
    // An output that does not exist cannot be saved (exit 2, stable code).
    let output = ov(&[
        "pattern",
        "save",
        folder.join("train_bracket.ovflow.json").to_str().unwrap(),
        "--output",
        "nothing",
        "--to",
        to.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_json(&output)["error"]["code"], "unknown-output");
}

#[test]
fn resources_are_exported_inspected_and_never_replaced_silently() {
    let folder = repo("examples/industrial-localization");
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-cli-resource");
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).unwrap();
    let to = target.join("bracket.ovpattern.json");
    let training = folder.join("train_bracket.ovflow.json");
    let export = |to: &std::path::Path, extra: &[&str]| {
        let mut args = vec![
            "resource",
            "export",
            training.to_str().unwrap(),
            "--output",
            "model",
            "--to",
            to.to_str().unwrap(),
            "--json",
        ];
        args.extend_from_slice(extra);
        ov(&args)
    };
    let output = export(&to, &[]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["schema"], "openvision.resource-export");
    assert_eq!(report["ty"], "std.pattern_model");
    assert_eq!(report["format"]["format"], "openvision.pattern");
    assert_eq!(report["format"]["loader"]["node"], "std.pattern.load");
    assert_eq!(report["version"], 1);
    assert_eq!(report["summary"]["checksum"], "925fccbb83c882f6");
    assert_eq!(report["summary"]["details"]["template"], "76×76 gray8");
    assert_eq!(report["files"].as_array().unwrap().len(), 2);

    // The same file again is refused unless replacing is asked for.
    let output = export(&to, &[]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_json(&output)["error"]["code"], "resource-exists");
    let output = export(&to, &["--overwrite"]);
    assert!(output.status.success(), "{:#}", stdout_json(&output));
    // No temporary file is left behind.
    let left: Vec<_> = std::fs::read_dir(&target)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // A destination without the format's suffix, or in a missing folder.
    let output = export(&target.join("bracket.json"), &[]);
    assert_eq!(stdout_json(&output)["error"]["code"], "wrong-file-suffix");
    let output = export(&target.join("absent").join("b.ovpattern.json"), &[]);
    assert_eq!(stdout_json(&output)["error"]["code"], "destination-missing");

    // Inspect reads and verifies the files.
    let output = ov(&["resource", "inspect", to.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["schema"], "openvision.resource-inspect");
    assert_eq!(report["summary"]["name"], "bracket");
    assert_eq!(report["summary"]["checksum"], "925fccbb83c882f6");
    let tampered = std::fs::read_to_string(&to)
        .unwrap()
        .replace("925fccbb83c882f6", "925fccbb83c882f7");
    std::fs::write(&to, tampered).unwrap();
    let output = ov(&["resource", "inspect", to.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_json(&output)["error"]["code"], "checksum-mismatch");
    let output = ov(&[
        "resource",
        "inspect",
        target.join("x.txt").to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        stdout_json(&output)["error"]["code"],
        "unknown-resource-format"
    );

    let output = ov(&["resource", "formats", "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success());
    let formats = report["formats"].as_array().unwrap();
    assert!(
        formats
            .iter()
            .any(|f| f["type"] == "std.pattern_model" && f["format"]["suffix"] == ".ovpattern.json"),
        "{report:#}"
    );
}

// ------------------------------------- the industrial-inspection example

/// The M6 demonstration through the CLI: the suite passes, a broken bead
/// is reported as a missing segment, the label's raw bytes are its data
/// codewords, and the results do not depend on the diagnostic level.
#[test]
fn the_industrial_demonstration_reports_its_evidence() {
    let suite = repo("examples/industrial-inspection/industrial_inspection.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let flow = repo("examples/industrial-inspection/industrial_inspection.ovflow.json");
    let run = |image: &str, level: &str| -> serde_json::Value {
        let input = format!("image_path={image}");
        let output = ov(&[
            "run",
            flow.to_str().unwrap(),
            "--json",
            "--diagnostics",
            level,
            "-i",
            &input,
        ]);
        stdout_json(&output)
    };
    let bead = run("broken_bead.pgm", "full");
    let outputs = &bead["outputs"];
    assert_eq!(outputs["outcome"]["value"], "bad");
    let missing = outputs["bead_missing"]["value"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(missing.len(), 1, "{missing:?}");
    let codes = outputs["codes"]["value"].to_string();
    // Data Matrix raw bytes are its data codewords: digit pairs as 130 + n,
    // the last digit as ASCII + 1, then padding (129).
    let raw = &outputs["codes"]["value"]["items"][0]["fields"][2]["value"]["items"];
    assert_eq!(
        raw,
        &serde_json::json!([170, 136, 168, 143, 163, 223, 50, 129]),
        "{codes}"
    );
    let off = run("broken_bead.pgm", "off");
    assert_eq!(bead["outputs"], off["outputs"]);
}

// --------------------------------------------------------------- tensors

/// A run reports a tensor as metadata and a bounded preview; `ov resource`
/// saves it as `.ovtensor.json` plus `.npy` and inspects it with its
/// statistics, without a tensor-specific command (ADR 0046).
#[test]
fn tensors_are_reported_compactly_and_exported_as_resources() {
    let workflow = repo("examples/tensors/tensor_preprocessing.ovflow.json");
    let image = repo("examples/tensors/sample.ppm");
    let input = format!("image_path={}", image.display());
    let run = ov(&["run", workflow.to_str().unwrap(), "-i", &input, "--json"]);
    let report = stdout_json(&run);
    assert!(run.status.success(), "{report:#}");
    let pixels = &report["outputs"]["pixels"]["value"];
    assert_eq!(pixels["type"], "core.tensor");
    assert_eq!(pixels["element"], "f32");
    assert_eq!(pixels["shape"], serde_json::json!([1, 3, 4, 4]));
    assert_eq!(pixels["bytes"], 192);
    assert_eq!(pixels["preview"].as_array().unwrap().len(), 8, "bounded");
    assert_eq!(pixels["axes"][1], "channel");

    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-cli-tensor");
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).unwrap();
    let to = target.join("pixels.ovtensor.json");
    let export = ov(&[
        "resource",
        "export",
        workflow.to_str().unwrap(),
        "-i",
        &input,
        "--output",
        "pixels",
        "--to",
        to.to_str().unwrap(),
        "--json",
    ]);
    let exported = stdout_json(&export);
    assert!(export.status.success(), "{exported:#}");
    assert_eq!(exported["format"]["format"], "openvision.tensor");
    assert_eq!(exported["format"]["loader"]["node"], "core.tensor.load");
    // The .npy file: a 128-byte header (format 1.0, 64-byte aligned) and
    // 48 little-endian f32 values.
    let npy = std::fs::read(target.join("pixels.npy")).unwrap();
    assert_eq!(&npy[..8], b"\x93NUMPY\x01\x00");
    assert_eq!(npy.len(), 128 + 48 * 4);
    let first = f32::from_le_bytes([npy[128], npy[129], npy[130], npy[131]]);
    assert_eq!(first, 1.0, "white normalises to 1");

    let inspect = ov(&["resource", "inspect", to.to_str().unwrap(), "--json"]);
    let inspected = stdout_json(&inspect);
    assert!(inspect.status.success(), "{inspected:#}");
    let details = &inspected["summary"]["details"];
    assert_eq!(details["shape"], "[1, 3, 4, 4]");
    assert_eq!(details["min"], "-1");
    assert_eq!(details["max"], "1");
    // (red mean + 2 × green mean) ÷ 3 = (−1310 − 2 × 1820) ÷ (3 × 4080).
    let mean: f64 = details["mean"].as_str().unwrap().parse().unwrap();
    assert!((mean - (-4950.0 / 12240.0)).abs() < 1e-6, "{mean}");
}

// ------------------------------------------------------------- inference

/// `ov backends` lists the registered inference backends with their
/// formats, availability and devices, and runs nothing (ADR 0047).
#[test]
fn backends_are_listed_with_their_devices() {
    let output = ov(&["backends", "--json"]);
    let report = stdout_json(&output);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["schema"], "openvision.backends");
    let reference = report["backends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "example.reference")
        .unwrap();
    assert_eq!(reference["availability"]["state"], "available");
    assert_eq!(reference["formats"][0]["suffixes"][0], ".exmodel.json");
    assert_eq!(reference["devices"][1]["available"], false);
    let text = ov(&["backends"]);
    assert!(String::from_utf8_lossy(&text.stdout).contains("example.reference"));
}

/// `ov backends --check` answers whether a model can run on a device
/// without running it: yes (0) with the device, provider and the schema
/// read there; no (1) with the code of the refusal (a device that is not
/// available, no fallback); not answerable (2) for a missing or changed
/// model.
#[test]
fn a_model_is_checked_against_a_device() {
    let model = repo("examples/inference/models/affine.ovmodel.json");
    let model = model.to_str().unwrap();
    let output = ov(&["backends", "--check", model, "--json"]);
    let answer = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{answer:#}");
    assert_eq!(answer["schema"], "openvision.model-check");
    assert_eq!(answer["compatible"], true);
    assert_eq!(answer["backend"], "example.reference");
    assert_eq!(answer["device"], "cpu");
    assert_eq!(answer["version"], "1.0.0");
    assert_eq!(answer["model_schema"]["inputs"][0]["name"], "x");
    let output = ov(&[
        "backends",
        "--check",
        model,
        "--device",
        "example-accelerator:0",
        "--json",
    ]);
    let answer = stdout_json(&output);
    assert_eq!(output.status.code(), Some(1), "{answer:#}");
    assert_eq!(answer["compatible"], false);
    assert_eq!(answer["code"], "device-unavailable");
    let missing = repo("examples/inference/models/none.ovmodel.json");
    let output = ov(&["backends", "--check", missing.to_str().unwrap(), "--json"]);
    let answer = stdout_json(&output);
    assert_eq!(output.status.code(), Some(2), "{answer:#}");
    assert_eq!(answer["error"]["code"], "resource-not-found");
}

/// Diagnostic levels never change what a model computes: the published
/// outputs of an inference run are identical with diagnostics off,
/// summary and full (ADR 0045, M6.5 row 87).
#[test]
fn inference_results_do_not_depend_on_the_diagnostic_level() {
    let workflow = repo("examples/inference/reference_inference.ovflow.json");
    let run = |level: &str| {
        let out = ov(&[
            "run",
            workflow.to_str().unwrap(),
            "--diagnostics",
            level,
            "--json",
        ]);
        let report = stdout_json(&out);
        assert!(out.status.success(), "{report:#}");
        report["outputs"].clone()
    };
    let full = run("full");
    assert!(full["totals"].to_string().contains("322.5"), "{full:#}");
    assert_eq!(run("off"), full);
    assert_eq!(run("summary"), full);
}

/// `ov tensor` shows a bounded window of a tensor file: statistics of the
/// selection and a few elements, never the whole tensor (ADR 0056).
#[test]
fn a_tensor_file_is_inspected_through_a_bounded_window() {
    // anomaly_mean: [1, 1, 12, 16] cell means of the good images; row 11
    // holds the second square in columns 0–3 (230/255) and background
    // elsewhere (20/255), mean (4 · 230 + 12 · 20) / 16 / 255.
    let file = repo("examples/onnx-inference/anomaly_mean.ovtensor.json");
    let out = ov(&[
        "tensor",
        file.to_str().unwrap(),
        "--index",
        "0,0,11",
        "--limit",
        "3",
        "--json",
    ]);
    let w = stdout_json(&out);
    assert!(out.status.success(), "{w:#}");
    assert_eq!(
        (w["schema"].as_str(), w["shape"][0].as_u64()),
        (Some("openvision.tensor-window"), Some(16))
    );
    assert_eq!(
        (
            w["values"].as_array().unwrap().len(),
            w["truncated"].as_bool()
        ),
        (3, Some(true))
    );
    let mean = w["statistics"]["mean"].as_f64().unwrap();
    assert!(
        (mean - (4.0 * 230.0 + 12.0 * 20.0) / 16.0 / 255.0).abs() < 1e-6,
        "{mean}"
    );
    assert_eq!(w["summary"]["shape"], serde_json::json!([1, 1, 12, 16]));
    // An index outside the tensor cannot be carried out: exit 2.
    let bad = ov(&["tensor", file.to_str().unwrap(), "--index", "3", "--json"]);
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(stdout_json(&bad)["error"]["code"], "invalid-index");
}

/// A model resource is inspected with its identity and checksum, and the
/// typed function of a model comes from `ov tool` (ADR 0049).
#[test]
fn model_resources_are_inspected_and_their_functions_generated() {
    let resource = repo("examples/inference/models/affine.ovmodel.json");
    let inspect = ov(&["resource", "inspect", resource.to_str().unwrap(), "--json"]);
    let inspected = stdout_json(&inspect);
    assert!(inspect.status.success(), "{inspected:#}");
    assert_eq!(inspected["format"]["format"], "openvision.model");
    assert_eq!(inspected["format"]["loader"]["node"], "ai.model.open");
    let summary = &inspected["summary"];
    assert_eq!(summary["details"]["id"], "example.affine");
    assert_eq!(summary["details"]["external_data"], "bias.npy");
    let args = serde_json::json!({
        "path": "models/affine.ovmodel.json",
        "id": summary["details"]["id"], "version": summary["details"]["version"],
        "sha256": summary["checksum"], "schema": summary["details"]["schema"],
    })
    .to_string();
    let tool = ov(&["tool", "openvision.ai.model_function", "--args", &args]);
    let result = stdout_json(&tool);
    assert!(tool.status.success(), "{result:#}");
    assert_eq!(result["schema"], "openvision.tool-result");
    assert_eq!(result["result"]["subgraph"], "model_example_affine_v1_0_0");
    let unknown = ov(&["tool", "nobody.nothing"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(stdout_json(&unknown)["error"]["code"], "unknown-tool");
}

/// G6 of the real-world showcase: text, list, enum and quantity functions
/// in expressions, checked by the type checker before a run.
#[test]
fn text_list_enum_and_quantity_functions_in_expressions() {
    const TEXT: &str = r#"{
      "format": "openvision.workflow",
      "format_version": 2,
      "name": "text",
      "inputs": {
        "reading": { "type": "core.string", "default": " lot O8-a " },
        "mode": { "type": "std.image.threshold_mode", "default": "to_zero" },
        "width": { "type": "std.length", "default": { "value": 2.5, "unit": "mm" } }
      },
      "outputs": {
        "code": { "type": "core.string", "source": { "node": "code", "port": "result" } },
        "mode_name": { "type": "core.string", "source": { "node": "mode_name", "port": "result" } },
        "zeros": { "type": "core.int", "source": { "node": "zeros", "port": "result" } },
        "all": { "type": "core.int", "source": { "node": "all", "port": "result" } },
        "width_text": { "type": "core.string", "source": { "node": "width_text", "port": "result" } }
      },
      "nodes": {
        "code": { "type": "std.value.identity", "type_version": 1,
                  "inputs": { "value": { "expression": "upper(replace(trim(@reading), \"O\", \"0\"))" } } },
        "mode_name": { "type": "std.value.identity", "type_version": 1,
                  "inputs": { "value": { "expression": "to_string(@mode) + \"/\" + lower(\"ABC\")" } } },
        "zeros": { "type": "std.value.identity", "type_version": 1,
                  "inputs": { "value": { "expression": "count([\"0\", \"O\", \"0\", \"o\"], \"0\")" } } },
        "all": { "type": "std.value.identity", "type_version": 1,
                  "inputs": { "value": { "expression": "length(concat([1, 2], [3]))" } } },
        "width_text": { "type": "std.value.identity", "type_version": 1,
                  "inputs": { "value": { "expression": "to_string(magnitude(@width)) + \" \" + unit(@width)" } } }
      }
    }"#;
    let dir = deviation_project("text-functions", TEXT);
    let workflow = dir.join("deviation.ovflow.json");
    let run = ov(&["run", workflow.to_str().unwrap(), "--json"]);
    let report = stdout_json(&run);
    assert!(run.status.success(), "{report}");
    let out = |id: &str| report["outputs"][id]["value"].clone();
    // `replace` touches exactly the character named: "a" stays, nothing
    // else is taken for a 0.
    assert_eq!(out("code"), "LOT 08-A");
    assert_eq!(out("mode_name"), "to_zero/abc");
    assert_eq!(out("zeros"), 2);
    assert_eq!(out("all"), 3);
    assert_eq!(out("width_text"), "2.5 mm");

    // `to_string` takes an enum, not a structure: refused before a run.
    let refused = TEXT
        .replace(
            r#""default": "to_zero" }"#,
            r#""default": "to_zero" }, "p": { "type": "std.point2d", "default": {"x": 1, "y": 2} }"#,
        )
        .replace("to_string(@mode)", "to_string(@p)");
    std::fs::write(&workflow, refused).unwrap();
    let invalid = ov(&["validate", workflow.to_str().unwrap()]);
    assert!(!invalid.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&invalid.stdout),
        String::from_utf8_lossy(&invalid.stderr)
    );
    assert!(
        text.contains("to_string")
            && text.contains("std.point2d")
            && !text.contains("unknown type"),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
