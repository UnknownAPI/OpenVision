//! The fixtured-inspection example (`examples/fixtured-inspection`) through
//! the `ov` binary and the editing session: its test suite, one session
//! inspecting image after image, the machine interface, patches and the
//! compact projection of a workflow with spatial values.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use ov_core::{InterfaceId, Literal, Registry};
use ov_session::{LayoutUpdate, Session};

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

fn example_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("fixtured-inspection")
}

fn workflow() -> PathBuf {
    example_dir().join("fixtured_inspection.ovflow.json")
}

fn image(name: &str) -> String {
    example_dir()
        .join(format!("{name}.pgm"))
        .to_str()
        .unwrap()
        .to_owned()
}

fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    Arc::new(registry)
}

/// A copy of the example in a directory of its own, removed when dropped.
struct Copy(PathBuf);

impl Copy {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ov-fixtured-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(workflow(), dir.join("fixtured_inspection.ovflow.json")).unwrap();
        Copy(dir)
    }
    fn workflow(&self) -> PathBuf {
        self.0.join("fixtured_inspection.ovflow.json")
    }
    fn write(&self, file: &str, content: &str) -> PathBuf {
        let path = self.0.join(file);
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_example_suite_passes() {
    let suite = example_dir().join("fixtured_inspection.ovtest.json");
    let output = ov(&["test", suite.to_str().unwrap(), "--json"]);
    let report = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 10);
    assert!(
        cases.iter().all(|case| case["passed"] == true),
        "{report:#}"
    );
}

/// One editing session inspects image after image, as the desktop does:
/// every run gives the result of its own image, a failed localization
/// leaves nothing of the previous part behind, and each result equals what
/// `ov run` reports for that image on its own.
#[test]
fn one_session_inspects_image_after_image_like_the_cli() {
    let mut session = Session::new(registry());
    session.open(&workflow()).unwrap();
    let expected = [
        ("nominal", "completed", Some(true)),
        ("missing", "failed", None),
        ("translated", "completed", Some(true)),
        ("short_block", "completed", Some(false)),
        ("rotated", "completed", Some(true)),
        ("at_edge", "failed", None),
        ("debris", "completed", Some(false)),
        ("nominal", "completed", Some(true)),
    ];
    let mut fixtures = Vec::new();
    for (name, status, pass) in expected {
        session.update_layout(LayoutUpdate::SetRunInput {
            id: InterfaceId::new("image_path").unwrap(),
            value: Some(Literal::String(image(name))),
        });
        let run = session.run().unwrap();
        // Through text, as the CLI's report is: serde_json's default float
        // parser may differ from the in-memory value in the last bit.
        let from_session: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&run.report).unwrap()).unwrap();
        assert_eq!(from_session["status"], status, "{name}: {from_session:#}");
        match pass {
            Some(pass) => assert_eq!(from_session["outputs"]["pass"]["value"], pass, "{name}"),
            None => assert_eq!(
                from_session["outputs"]["pass"]["validity"]["state"], "invalid",
                "{name}"
            ),
        }
        if status == "completed" {
            // The regions where the part was measured are drawn over the
            // image: the session derives their overlays in its frame.
            for call in ["block", "ring"] {
                let outputs = &run.node_outputs[&ov_core::NodeId::new(call).unwrap()];
                let placed = outputs
                    .iter()
                    .find(|o| o.port.as_str() == "placed")
                    .unwrap();
                let overlays = serde_json::to_value(&placed.overlays).unwrap();
                assert_eq!(overlays[0]["frame"], "image", "{name} {call}: {overlays}");
            }
        }
        if name == "missing" {
            // No pose survives from the part before: everything that
            // depends on the fixture is invalid.
            for output in ["fixture", "block_area", "ring_area", "part_pixels"] {
                assert_eq!(
                    from_session["outputs"][output]["validity"]["state"], "invalid",
                    "{output}"
                );
            }
        }
        fixtures.push(from_session["outputs"]["fixture"]["value"].clone());

        let cli = ov(&[
            "run",
            workflow().to_str().unwrap(),
            "--input",
            &format!("image_path={}", image(name)),
            "--json",
        ]);
        let from_cli = stdout_json(&cli);
        assert_eq!(from_cli["status"], from_session["status"], "{name}");
        assert_eq!(from_cli["outputs"], from_session["outputs"], "{name}");
    }
    // Each acquisition has a fixture of its own; the same image again
    // gives the same one.
    assert_ne!(fixtures[0], fixtures[2]);
    assert_ne!(fixtures[2], fixtures[4]);
    assert_eq!(fixtures[0], fixtures[7]);
}

/// What a program needs to work with the spatial parts of the workflow
/// is in the JSON of `inspect`, `types` and `run`.
#[test]
fn spatial_values_are_described_by_the_machine_interface() {
    let path = workflow();
    let inspect = stdout_json(&ov(&["inspect", path.to_str().unwrap(), "--json"]));
    let text = inspect.to_string();
    for expected in [
        "std.rotated_rectangle",
        "example.annulus",
        "std.calibration",
        "std.region",
        "std.fixture",
    ] {
        assert!(text.contains(expected), "`{expected}` missing from inspect");
    }

    let types = stdout_json(&ov(&["types", "--json"]));
    let ty = |id: &str| {
        types["types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap_or_else(|| panic!("no type {id}"))
            .clone()
    };
    assert_eq!(ty("std.rotated_rectangle")["overlay"], "editable");
    assert_eq!(ty("example.annulus")["overlay"], "editable");
    assert!(
        !ty("std.calibration")["invariants"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let run = stdout_json(&ov(&[
        "run",
        path.to_str().unwrap(),
        "--input",
        &format!("image_path={}", image("rotated")),
        "--json",
    ]));
    let fixture = &run["outputs"]["fixture"]["value"];
    assert_eq!(fixture["type"], "std.fixture");
    let pose = fixture["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "pose")
        .unwrap();
    let field = |name: &str| {
        pose["value"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()["value"]
            .clone()
    };
    assert_eq!(field("from"), "part");
    assert_eq!(field("to"), "image");
    assert_eq!(field("angle")["unit"], "deg");
}

/// Regions are edited by structured patches like anything else, and a
/// region that breaks its invariant is refused without touching the file.
#[test]
fn spatial_edits_are_applied_through_patches() {
    let copy = Copy::new("patch");
    let path = copy.workflow();
    let before = std::fs::read(&path).unwrap();

    // A ring that reaches into the part finds foreground: rejected.
    let narrower = copy.write(
        "narrower.ovpatch.json",
        r#"{
          "format": "openvision.patch", "format_version": 1, "policy": "executable",
          "description": "Move the inner edge of the ring onto the part.",
          "operations": [{
            "op": "set_variable", "id": "ring_roi",
            "variable": {"name": "Ring ROI", "type": "example.annulus", "scope": "configuration",
                         "value": {"center": {"frame": "part", "x": 0.0, "y": 0.0},
                                   "inner_radius": 15.0, "outer_radius": 34.0}}
          }]
        }"#,
    );
    let impossible = copy.write(
        "impossible.ovpatch.json",
        r#"{
          "format": "openvision.patch", "format_version": 1, "policy": "executable",
          "operations": [{
            "op": "set_variable", "id": "ring_roi",
            "variable": {"name": "Ring ROI", "type": "example.annulus", "scope": "configuration",
                         "value": {"center": {"frame": "part", "x": 0.0, "y": 0.0},
                                   "inner_radius": 40.0, "outer_radius": 34.0}}
          }]
        }"#,
    );
    let refused = ov(&[
        "patch",
        path.to_str().unwrap(),
        impossible.to_str().unwrap(),
        "--json",
    ]);
    assert_ne!(refused.status.code(), Some(0));
    let refusal = stdout_json(&refused).to_string();
    assert!(refusal.contains("inner < outer"), "{refusal}");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let applied = ov(&[
        "patch",
        path.to_str().unwrap(),
        narrower.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        applied.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&applied.stdout)
    );
    let run = stdout_json(&ov(&[
        "run",
        path.to_str().unwrap(),
        "--input",
        &format!("image_path={}", image("nominal")),
        "--json",
    ]));
    assert_eq!(run["outputs"]["ring_ok"]["value"], false);
    assert_eq!(run["outputs"]["pass"]["value"], false);
    assert!(run["outputs"]["ring_area"]["value"].as_f64().unwrap() > 0.5);
}

/// The compact projection keeps the frames and units of spatial values.
#[test]
fn the_compact_projection_shows_spatial_values() {
    let output = ov(&["inspect", workflow().to_str().unwrap(), "--compact"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "config block_roi: std.rotated_rectangle = {\"angle\":{\"unit\":\"deg\",\"value\":164.91},\"center\":{\"frame\":\"part\"",
        "config ring_roi: example.annulus = {\"center\":{\"frame\":\"part\"",
        "config calibration: std.calibration = {\"frame\":\"image\",\"pixel_size\":{\"unit\":\"mm\",\"value\":0.1}}",
        "in roi: std.region",
        "block = call measure(",
        "clipping=\"require_inside\"",
    ] {
        assert!(text.contains(expected), "`{expected}` missing:\n{text}");
    }
}

const PER_REGION: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 3,
  "name": "Foreground per region",
  "inputs": {"image_path": {"type": "core.string"}},
  "variables": {
    "regions": {"name": "Regions", "scope": "configuration",
      "type": {"type": "core.list", "args": ["std.rotated_rectangle"]},
      "value": [
        {"center": {"frame": "part", "x": -12.8, "y": -6.1}, "width": 10, "height": 10,
         "angle": {"value": 164.91, "unit": "deg"}},
        {"center": {"frame": "part", "x": 0.0, "y": 0.0}, "width": 4, "height": 4},
        {"center": {"frame": "part", "x": 0.0, "y": 30.0}, "width": 4, "height": 4}
      ],
      "description": "Regions in the part frame."}
  },
  "outputs": {
    "pixels": {"type": {"type": "core.list", "args": ["core.int"]},
               "source": {"node": "each", "port": "pixels"}}
  },
  "subgraphs": {
    "count": {
      "inputs": {"region": {"type": "std.rotated_rectangle"},
                 "mask": {"type": "core.image"},
                 "fixture": {"type": {"type": "core.optional", "args": ["std.fixture"]}}},
      "outputs": {"pixels": {"type": "core.int", "source": {"node": "stats", "port": "nonzero"}}},
      "nodes": {
        "stats": {"type": "std.roi.statistics", "type_version": 1,
                  "inputs": {"image": {"input": "mask"}, "roi": {"input": "region"},
                             "fixture": {"input": "fixture"}}}
      }
    }
  },
  "nodes": {
    "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"input": "image_path"}}},
    "mask": {"type": "std.image.threshold", "type_version": 1,
             "inputs": {"image": {"connection": {"node": "load", "port": "image"}}}},
    "locate": {"type": "std.fixture.locate", "type_version": 1,
               "inputs": {"mask": {"connection": {"node": "mask", "port": "image"}}}},
    "placed": {"type": "std.optional.some", "type_version": 1,
               "inputs": {"value": {"connection": {"node": "locate", "port": "fixture"}}}},
    "each": {"for_each": {"body": "count", "item": "region", "max_iterations": 16},
             "inputs": {"items": {"variable": "regions"},
                        "mask": {"connection": {"node": "mask", "port": "image"}},
                        "fixture": {"connection": {"node": "placed", "port": "optional"}}}}
  }
}"#;

/// A list of regions in the part frame, each measured by a loop body that
/// receives the fixture: spatial values in collections and subgraphs.
#[test]
fn a_list_of_regions_is_measured_in_a_loop() {
    let copy = Copy::new("list");
    let path = copy.write("per_region.ovflow.json", PER_REGION);
    for name in ["nominal", "rotated"] {
        let run = stdout_json(&ov(&[
            "run",
            path.to_str().unwrap(),
            "--input",
            &format!("image_path={}", image(name)),
            "--json",
        ]));
        assert_eq!(run["status"], "completed", "{run:#}");
        let pixels: Vec<i64> = run["outputs"]["pixels"]["value"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        // The block, the middle of the bar (on the part), a square off the part.
        assert!((97..=103).contains(&pixels[0]), "{name}: {pixels:?}");
        assert!((14..=18).contains(&pixels[1]), "{name}: {pixels:?}");
        assert_eq!(pixels[2], 0, "{name}: {pixels:?}");
    }
}

#[test]
fn the_example_dataset_runs_as_a_batch_with_rejected_parts_and_invalid_inspections_apart() {
    let dataset = example_dir().join("parts.ovdata.json");
    let output = ov(&[
        "batch",
        workflow().to_str().unwrap(),
        dataset.to_str().unwrap(),
        "--input",
        "image_path",
        "--verdict",
        "pass",
        "--json",
    ]);
    // Carried out; two samples could not be judged: the answer is no.
    assert_eq!(output.status.code(), Some(1));
    let report = stdout_json(&output);
    assert_eq!(report["schema"], "openvision.batch");
    assert_eq!(report["counts"]["accepted"], 3);
    assert_eq!(report["counts"]["rejected"], 2);
    assert_eq!(report["counts"]["invalid"], 2);
    assert_eq!(report["agreement"]["good_accepted"], 3);
    assert_eq!(report["agreement"]["defective_rejected"], 2);
    let outcome = |name: &str| {
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()["outcome"]
            .clone()
    };
    assert_eq!(outcome("missing"), "invalid");
    assert_eq!(outcome("at_edge"), "invalid");
    assert_eq!(outcome("debris"), "rejected");

    // Only the samples that can be judged: every answer agrees.
    let workflow = workflow();
    let mut args = vec![
        "batch",
        workflow.to_str().unwrap(),
        dataset.to_str().unwrap(),
        "--input",
        "image_path",
        "--verdict",
        "pass",
        "--json",
    ];
    for sample in ["s000002", "s000004", "s000005", "s000006", "s000007"] {
        args.extend(["--sample", sample]);
    }
    let output = ov(&args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    // A verdict that is not a boolean output cannot be carried out.
    let output = ov(&[
        "batch",
        workflow.to_str().unwrap(),
        dataset.to_str().unwrap(),
        "--input",
        "image_path",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_json(&output)["error"]["code"], "batch-refused");
}
