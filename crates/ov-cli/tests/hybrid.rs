//! The M6.5 hybrid demonstrations checked part by part against the ground
//! truth of their image generator (`examples/hybrid-ai/generate.mjs`),
//! never against values taken from the implementation.
//!
//! Needs ONNX Runtime: `--features onnx` and `. native/onnxruntime/env.sh`.

#![cfg(feature = "onnx")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn run(workflow: &str, image: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ov"))
        .arg("run")
        .arg(repo(workflow))
        .args(["-i", &format!("image_path={image}"), "--json"])
        .current_dir(repo(workflow).parent().unwrap())
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "completed", "{report:#}");
    report["outputs"].clone()
}

/// A value summary without its wrappers: structures become objects,
/// lists arrays, quantities and optionals their value.
fn plain(v: &Value) -> Value {
    match v {
        Value::Object(map) if map.contains_key("fields") => Value::Object(
            map["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| (f["name"].as_str().unwrap().to_owned(), plain(&f["value"])))
                .collect(),
        ),
        Value::Object(map) if map.contains_key("items") => {
            Value::Array(map["items"].as_array().unwrap().iter().map(plain).collect())
        }
        Value::Object(map) if map.contains_key("value") => plain(&map["value"]),
        other => other.clone(),
    }
}

fn list(outputs: &Value, name: &str) -> Vec<Value> {
    plain(&outputs[name]["value"]).as_array().unwrap().clone()
}

/// A plate as `generate.mjs` draws it: centre, angle (degrees, the
/// direction of its length in image coordinates, y down), length, width,
/// and where the hole is along the length (`None`: no hole).
struct Truth {
    x: f64,
    y: f64,
    angle: f64,
    length: f64,
    width: f64,
    hole: Option<f64>,
    outcome: &'static str,
}

const fn good(x: f64, y: f64, angle: f64) -> Truth {
    Truth {
        x,
        y,
        angle,
        length: 72.0,
        width: 40.0,
        hole: Some(0.0),
        outcome: "good",
    }
}

fn check(image: &str, truths: &[Truth]) {
    let outputs = run(
        "examples/hybrid-ai/ai_localized_measurement.ovflow.json",
        image,
    );
    let rectangles = list(&outputs, "rectangles");
    let holes = list(&outputs, "holes");
    let detected = list(&outputs, "detected");
    let outcomes = list(&outputs, "outcomes");
    assert_eq!(rectangles.len(), truths.len(), "{image}");
    for truth in truths {
        // The measured plate nearest to this one.
        let (i, rect) = rectangles
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let d = |r: &Value| {
                    (r["center"]["x"].as_f64().unwrap() - truth.x)
                        .hypot(r["center"]["y"].as_f64().unwrap() - truth.y)
                };
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let at = format!("{image}, plate at ({}, {})", truth.x, truth.y);
        // The detector only localises: its window centre is on a 32 px grid
        // (stride 8 at a quarter of the image size), within 16 px per axis.
        let (dx, dy) = (
            detected[i]["x"].as_f64().unwrap() - truth.x,
            detected[i]["y"].as_f64().unwrap() - truth.y,
        );
        assert!(
            dx.abs() <= 16.0 && dy.abs() <= 16.0,
            "{at}: detected {:?}",
            detected[i]
        );
        assert_eq!(outcomes[i], truth.outcome, "{at}");
        if truth.length != 72.0 || truth.width != 40.0 || truth.angle.abs() > 45.0 {
            continue;
        }
        // The classical tools measure it: centre and size within 0.05 px,
        // angle within 0.05° (the edges are anti-aliased, 4 × 4 samples).
        let cx = rect["center"]["x"].as_f64().unwrap();
        let cy = rect["center"]["y"].as_f64().unwrap();
        assert!(
            (cx - truth.x).abs() < 0.05 && (cy - truth.y).abs() < 0.05,
            "{at}: {rect}"
        );
        assert!(
            (rect["width"].as_f64().unwrap() - truth.length).abs() < 0.05,
            "{at}: {rect}"
        );
        assert!(
            (rect["height"].as_f64().unwrap() - truth.width).abs() < 0.05,
            "{at}: {rect}"
        );
        assert!(
            (rect["angle"].as_f64().unwrap() - truth.angle).abs() < 0.05,
            "{at}: {rect}"
        );
        match truth.hole {
            None => assert!(holes[i].is_null(), "{at}: {}", holes[i]),
            Some(along) => {
                let t = truth.angle.to_radians();
                let (hx, hy) = (truth.x + along * t.cos(), truth.y + along * t.sin());
                let hole = &holes[i];
                let d = (hole["center"]["x"].as_f64().unwrap() - hx)
                    .hypot(hole["center"]["y"].as_f64().unwrap() - hy);
                // Centred holes within 0.05 px; the hole 6 px off centre is
                // measured 0.25 px from its true centre (its own edge is
                // fully inside the search band): 0.5 px allowed.
                let allowed = if along == 0.0 { 0.05 } else { 0.5 };
                assert!(d < allowed, "{at}: hole {hole} is {d} px from ({hx}, {hy})");
                assert!(
                    (hole["radius"].as_f64().unwrap() - 8.0).abs() < 0.1,
                    "{at}: {hole}"
                );
            }
        }
    }
}

#[test]
fn nominal_plates_are_located_by_the_model_and_measured_classically() {
    check(
        "nominal.pgm",
        &[
            good(70.0, 66.0, 0.0),
            good(186.0, 62.0, 8.0),
            good(64.0, 190.0, -12.0),
            good(190.0, 186.0, 4.0),
        ],
    );
}

#[test]
fn defective_plates_are_measured_and_rejected_for_what_is_wrong() {
    check(
        "defects.pgm",
        &[
            Truth {
                length: 84.0,
                outcome: "bad",
                ..good(70.0, 66.0, 0.0)
            },
            Truth {
                hole: None,
                outcome: "bad",
                ..good(186.0, 62.0, 8.0)
            },
            Truth {
                hole: Some(6.0),
                outcome: "bad",
                ..good(64.0, 190.0, -12.0)
            },
            good(190.0, 186.0, 4.0),
        ],
    );
    // The long plate's length is measured, not guessed from the box.
    let outputs = run(
        "examples/hybrid-ai/ai_localized_measurement.ovflow.json",
        "defects.pgm",
    );
    let lengths = list(&outputs, "lengths");
    assert!(
        lengths
            .iter()
            .any(|l| (l.as_f64().unwrap() - 84.0).abs() < 0.05),
        "{lengths:?}"
    );
}

#[test]
fn a_plate_on_its_side_is_found_but_rejected_for_its_geometry() {
    check(
        "turned.pgm",
        &[
            good(70.0, 66.0, 0.0),
            good(186.0, 62.0, 8.0),
            Truth {
                angle: 90.0,
                outcome: "bad",
                ..good(64.0, 186.0, 0.0)
            },
            good(190.0, 186.0, 4.0),
        ],
    );
}

/// The whole dataset in one batch: every carrier gets its expected
/// outcome, and a missing image is an invalid run, never an outcome.
#[test]
fn a_batch_of_carriers_agrees_with_the_expected_outcomes() {
    let output = Command::new(env!("CARGO_BIN_EXE_ov"))
        .arg("batch")
        .arg(repo(
            "examples/hybrid-ai/ai_localized_measurement.ovflow.json",
        ))
        .arg(repo("examples/hybrid-ai/carriers.ovdata.json"))
        .args([
            "--input",
            "image_path",
            "--outcome",
            "part_outcome",
            "--json",
        ])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["counts"]["classified"], 5, "{report:#}");
    assert_eq!(report["counts"]["invalid"], 1, "{report:#}");
    assert_eq!(report["counts"]["by_outcome"]["good"], 1, "{report:#}");
    for result in report["results"].as_array().unwrap() {
        if result["name"] == "gone" {
            assert_eq!(result["outcome"], "invalid", "{result}");
        } else {
            assert_eq!(result["agrees"], true, "{result}");
        }
    }
}

/// Diagnostic levels never change what ONNX Runtime and the classical
/// tools compute: the hybrid workflow's published outputs are identical
/// at off, summary and full (ADR 0045, M6.5 row 87).
#[test]
fn hybrid_results_do_not_depend_on_the_diagnostic_level() {
    let outputs = |level: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_ov"))
            .arg("run")
            .arg(repo(
                "examples/hybrid-ai/ai_localized_measurement.ovflow.json",
            ))
            .args([
                "-i",
                "image_path=defects.pgm",
                "--diagnostics",
                level,
                "--json",
            ])
            .current_dir(repo("examples/hybrid-ai"))
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["status"], "completed", "{report:#}");
        report["outputs"].clone()
    };
    let full = outputs("full");
    assert_eq!(outputs("off"), full);
    assert_eq!(outputs("summary"), full);
}

/// The same for every ONNX example workflow (M6.5 row 87): classification,
/// detection, segmentation, anomaly, localisation, matching, precision,
/// the extension's decoder and the hybrid workflows, each run with its
/// default inputs at off, summary and full, give identical outputs.
#[test]
fn no_onnx_example_depends_on_the_diagnostic_level() {
    let workflows = [
        "examples/onnx-inference/onnx_inference.ovflow.json",
        "examples/onnx-inference/classify_brightness.ovflow.json",
        "examples/onnx-inference/detect_parts.ovflow.json",
        "examples/onnx-inference/segment_parts.ovflow.json",
        "examples/onnx-inference/inspect_anomalies.ovflow.json",
        "examples/onnx-inference/locate_marks.ovflow.json",
        "examples/onnx-inference/match_parts.ovflow.json",
        "examples/onnx-inference/compare_precision.ovflow.json",
        "examples/extension-decoder/decide_by_margin.ovflow.json image_path=parts.pgm",
        "examples/hybrid-ai/ai_localized_measurement.ovflow.json image_path=defects.pgm",
    ];
    let mut compared = 0;
    for entry in workflows {
        let mut words = entry.split(' ');
        let workflow = words.next().unwrap();
        let inputs: Vec<&str> = words.flat_map(|i| ["-i", i]).collect();
        let path = repo(workflow);
        if !path.exists() {
            continue;
        }
        let outputs = |level: &str| {
            let output = Command::new(env!("CARGO_BIN_EXE_ov"))
                .arg("run")
                .arg(&path)
                .args(&inputs)
                .args(["--diagnostics", level, "--json"])
                .current_dir(path.parent().unwrap())
                .output()
                .unwrap();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["status"], "completed", "{workflow}: {report:#}");
            report["outputs"].clone()
        };
        let full = outputs("full");
        assert_eq!(outputs("off"), full, "{workflow}");
        assert_eq!(outputs("summary"), full, "{workflow}");
        compared += 1;
    }
    assert!(compared >= 9, "{compared} workflows compared");
}

/// Annotation helped by a promptable ONNX model, as `examples/onnx-inference/
/// segment_at_points.ovflow.json` uses one. `parts.pgm` is 128 × 96, grey 20
/// with two squares of 32 × 32 at 230: the constructed model answers with
/// every pixel as bright as the one pointed at.
#[test]
fn a_promptable_model_proposes_the_area_pointed_at() {
    let dir = std::env::temp_dir().join(format!("ov-prompts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pictures")).unwrap();
    std::fs::copy(
        repo("examples/onnx-inference/parts.pgm"),
        dir.join("pictures/parts.pgm"),
    )
    .unwrap();
    let dataset = dir.join("set");
    let ov = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_ov"))
            .args(["data", args[0]])
            .arg(&dataset)
            .args(&args[1..])
            .args(["--by", "Ada", "--json"])
            .output()
            .unwrap();
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{args:?}: {answer:#}");
        answer
    };
    let ask = |request: Value| {
        let file = dir.join("request.json");
        std::fs::write(&file, request.to_string()).unwrap();
        ov(&["do", &format!("@{}", file.display())])
    };
    ov(&["create", "--name", "Parts"]);
    ask(
        serde_json::json!({"op": "edit", "edit": {"edit": "set_schema", "schema": {"version": 1, "classes": [
        {"id": "part", "name": "Part", "role": "region", "types": ["std.mask"]}]}}}),
    );
    ov(&["import", dir.join("pictures").to_str().unwrap()]);
    let workflow = repo("examples/onnx-inference/segment_at_points.ovflow.json");
    let assist = |positive: Value, negative: Value| {
        ask(serde_json::json!({
            "op": "assist",
            "workflow": {"path": workflow, "setup": {"inputs": {
                "image": {"from": "image"}, "positive": {"from": "positive_points"},
                "negative": {"from": "negative_points"}, "box": {"from": "box"}}}},
            "request": {"sample": "s000001", "prompts": {"positive": positive, "negative": negative},
                "rules": [{"output": "mask", "becomes": {"as": "annotations", "class": "part"}}]},
        }))
    };
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let area = |answer: &Value| -> u64 {
        assert_eq!(answer["problems"], serde_json::json!([]), "{answer:#}");
        let found = answer["annotations"].as_array().unwrap();
        assert_eq!(found.len(), 1);
        let geometry: ov_core::data::Geometry =
            serde_json::from_value(found[0]["geometry"].clone()).unwrap();
        let mask = ov_core::data::Shapes::new(&registry)
            .mask(&geometry, 128, 96)
            .unwrap();
        mask.area()
    };
    use serde_json::json;
    assert_eq!(area(&assist(json!([[64.0, 48.0]]), json!([]))), 2 * 32 * 32);
    // Everything else, without the margins the model saw.
    assert_eq!(
        area(&assist(json!([[5.0, 5.0]]), json!([]))),
        128 * 96 - 2 * 32 * 32
    );
    // A point beside it that looks the same leaves nothing.
    let nothing = assist(json!([[64.0, 48.0]]), json!([[10.0, 80.0]]));
    assert_eq!(nothing["annotations"], json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}
