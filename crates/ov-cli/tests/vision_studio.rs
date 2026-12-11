//! The vision-studio demonstration (`examples/vision-studio`), headless:
//! the dataset runs as a batch in which accepted, rejected and invalid
//! samples stay apart and every invalid one says why, and a single run
//! publishes its drawing layers. Paths are given relative to the
//! repository root, as a person types them there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ov(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ov"))
        .current_dir(repository())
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

const WORKFLOW: &str = "examples/vision-studio/part_check.ovflow.json";
const DATASET: &str = "examples/vision-studio/parts.ovdata.json";

#[test]
fn the_demonstration_dataset_keeps_accepted_rejected_and_invalid_apart() {
    let output = ov(&[
        "batch",
        WORKFLOW,
        DATASET,
        "--input",
        "image_path",
        "--verdict",
        "pass",
        "--json",
    ]);
    // Carried out; some samples could not be judged: the answer is no.
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = stdout_json(&output);
    assert_eq!(
        report["counts"],
        serde_json::json!({"accepted": 3, "rejected": 2, "classified": 0, "invalid": 4, "cancelled": 0, "by_outcome": {}}),
        "{report:#}"
    );
    assert_eq!(report["agreement"]["good_accepted"], 3);
    assert_eq!(report["agreement"]["defective_rejected"], 2);
    assert_eq!(report["agreement"]["good_rejected"], 0);
    assert_eq!(report["agreement"]["defective_accepted"], 0);

    let result = |name: &str| {
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap_or_else(|| panic!("no result for {name}"))
            .clone()
    };
    for name in ["nominal", "translated", "rotated"] {
        assert_eq!(result(name)["outcome"], "accepted", "{name}");
    }
    for name in ["short_block", "debris"] {
        assert_eq!(result(name)["outcome"], "rejected", "{name}");
    }
    // Every invalid sample says why: the node and the code, or the file.
    for (name, why) in [
        ("missing", "locate (localization-failed)"),
        ("round", "locate (localization-ambiguous)"),
        ("at_edge", "ring (roi-outside-image)"),
        ("gone", "is missing"),
    ] {
        let r = result(name);
        assert_eq!(r["outcome"], "invalid", "{name}");
        let reason = r["reason"].as_str().unwrap();
        assert!(reason.contains(why), "{name}: {reason}");
        // An inspection that could not judge the part does not count for or
        // against an expectation.
        assert!(r["agrees"].is_null(), "{name}");
    }
}

#[test]
fn a_run_of_the_demonstration_publishes_its_measurements_and_layers() {
    let output = ov(&["run", WORKFLOW, "-i", "image_path=rotated.pgm", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let run = stdout_json(&output);
    assert_eq!(run["status"], "completed");
    let outputs = &run["outputs"];
    assert_eq!(outputs["pass"]["value"], true);
    for (layer, label) in [
        ("part_layer", "part"),
        ("block_layer", "block"),
        ("ring_layer", "ring"),
    ] {
        let value = &outputs[layer]["value"];
        assert_eq!(value["type"], "std.drawing", "{layer}");
        let fields = value["fields"].as_array().unwrap();
        assert!(
            fields
                .iter()
                .any(|f| f["name"] == "label" && f["value"] == label),
            "{layer}: {value}"
        );
    }
    // The measuring function ran once per region.
    let nested: Vec<&str> = run["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["nested"].as_array().is_some_and(|runs| !runs.is_empty()))
        .map(|n| n["node"].as_str().unwrap())
        .collect();
    assert_eq!(nested, ["block", "ring"]);
}

/// `examples/inspection-outcomes`: the same inspection classifying parts
/// into the dataset's outcomes; unknown is an outcome, a failed run is not.
#[test]
fn a_batch_by_outcome_counts_each_outcome_and_keeps_invalid_runs_apart() {
    let output = ov(&[
        "batch",
        "examples/inspection-outcomes/inspection_outcomes.ovflow.json",
        "examples/inspection-outcomes/parts.ovdata.json",
        "--input",
        "image_path",
        "--outcome",
        "outcome",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1), "two samples are invalid");
    let report = stdout_json(&output);
    assert_eq!(report["schema"], "openvision.batch");
    assert_eq!(report["schema_version"], 3);
    assert_eq!(
        report["by_expected"],
        serde_json::json!({"good": {"good": 3}, "defective": {"bad": 1}}),
        "{report:#}"
    );
    assert_eq!(report["agreement"]["good_accepted"], 3);
    assert_eq!(
        report["counts"]["by_outcome"],
        serde_json::json!({"good": 3, "to_clean": 1, "unknown": 1, "bad": 1}),
        "{report:#}"
    );
    assert_eq!(report["counts"]["invalid"], 2);
    assert!(
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["agrees"] != false),
        "every classification agrees with its expected outcome"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("3 good, 1 to_clean, 1 unknown, 1 bad; 2 invalid"),
        "{stderr}"
    );

    assert!(stderr.contains("expected good: 3 good"), "{stderr}");

    // An input for every sample (G8): nothing is too close to the limit any
    // more, so the marginal part is good; the report says what was given.
    let decided = ov(&[
        "batch",
        "examples/inspection-outcomes/inspection_outcomes.ovflow.json",
        "examples/inspection-outcomes/parts.ovdata.json",
        "--input",
        "image_path",
        "--outcome",
        "outcome",
        "-i",
        "review_below=0",
        "--json",
    ]);
    let report = stdout_json(&decided);
    assert_eq!(
        report["counts"]["by_outcome"]["unknown"],
        serde_json::Value::Null,
        "{report:#}"
    );
    assert_eq!(report["counts"]["by_outcome"]["good"], 4, "{report:#}");
    assert_eq!(report["inputs"]["review_below"], 0);
    // The sample input is not an override.
    let refused = ov(&[
        "batch",
        "examples/inspection-outcomes/inspection_outcomes.ovflow.json",
        "examples/inspection-outcomes/parts.ovdata.json",
        "--input",
        "image_path",
        "--outcome",
        "outcome",
        "-i",
        "image_path=nominal.pgm",
        "--json",
    ]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(stdout_json(&refused)["error"]["code"], "invalid-input");

    // A verdict and an outcome together are refused (by the arguments).
    let both = ov(&[
        "batch",
        "examples/inspection-outcomes/inspection_outcomes.ovflow.json",
        "examples/inspection-outcomes/parts.ovdata.json",
        "--input",
        "image_path",
        "--outcome",
        "outcome",
        "--verdict",
        "pass",
    ]);
    assert_eq!(both.status.code(), Some(2));
}
