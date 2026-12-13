//! The example workflows, the first written before Milestone 5, still open,
//! validate and save unchanged: they and their layouts are the reference.
//! One that needs OpenCV is checked too in a build without it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::Registry;
use ov_session::Session;
use serde_json::Value;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&ov_opencv::OpenCvExtension).unwrap();
    registry.load(&ov_codes::CodesExtension).unwrap();
    registry.load(&ov_ai::AiExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_example_workflow_opens_validates_and_saves_unchanged() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut checked = Vec::new();
    for entry in std::fs::read_dir(&examples).unwrap() {
        let folder = entry.unwrap().path();
        let Ok(files) = std::fs::read_dir(&folder) else {
            continue;
        };
        for file in files {
            let original = file.unwrap().path();
            let name = original.file_name().unwrap().to_string_lossy().to_string();
            if !name.ends_with(".ovflow.json") {
                continue;
            }
            let scratch = Scratch(std::env::temp_dir().join(format!(
                "ov-session-compat-{}-{}",
                name.trim_end_matches(".ovflow.json"),
                std::process::id()
            )));
            let _ = std::fs::remove_dir_all(&scratch.0);
            std::fs::create_dir_all(&scratch.0).unwrap();
            let copy = scratch.0.join(&name);
            std::fs::copy(&original, &copy).unwrap();
            let layout_name = name.replace(".ovflow.json", ".ovflow.layout.json");
            let layout = folder.join(&layout_name);
            if layout.exists() {
                std::fs::copy(&layout, scratch.0.join(&layout_name)).unwrap();
            }

            let mut s = session();
            s.open(&copy).unwrap();
            let state = s.state();
            // A workflow with OpenCV nodes in a build without OpenCV: its
            // nodes are reported as needing the capability, and it still saves
            // unchanged.
            let source = std::fs::read_to_string(&original).unwrap();
            if source.contains("\"opencv.") && ov_opencv::backend().is_none() {
                assert!(!state.diagnostics.is_empty(), "{name}");
                assert!(
                    state
                        .diagnostics
                        .iter()
                        .all(|d| d.code == "capability-unavailable"
                            && d.missing.as_ref().and_then(|m| m.capability.as_deref())
                                == Some("opencv")),
                    "{name}: {:?}",
                    state.diagnostics
                );
            } else {
                assert!(state.valid, "{name}: {:?}", state.diagnostics);
            }
            assert_eq!(state.migrated_from, None, "{name} needed no migration");
            assert_eq!(state.layout_warning, None, "{name}");

            // Saving under another name writes both files afresh: the same
            // semantic document and the same layout.
            let saved = scratch.0.join("saved.ovflow.json");
            s.save(Some(&saved)).unwrap();
            assert_eq!(json(&saved), json(&original), "{name}");
            let saved_layout = scratch.0.join("saved.ovflow.layout.json");
            assert!(saved.exists());
            if layout.exists() {
                assert!(saved_layout.exists(), "{layout_name} was written");
                assert_eq!(json(&saved_layout), json(&layout), "{layout_name}");
            }
            checked.push(name);
        }
    }
    checked.sort();
    assert_eq!(
        checked,
        [
            "ai_localized_measurement.ovflow.json",
            "align_board.ovflow.json",
            "camera.ovflow.json",
            "classify_brightness.ovflow.json",
            "compare_precision.ovflow.json",
            "component_inspection.ovflow.json",
            "crop_marking.ovflow.json",
            "decide_by_margin.ovflow.json",
            "decisions.ovflow.json",
            "defect_area.ovflow.json",
            "detect_parts.ovflow.json",
            "dimensional_inspection.ovflow.json",
            "edge_localization.ovflow.json",
            "fixtured_inspection.ovflow.json",
            "foreground_ratio.ovflow.json",
            "guarded_log.ovflow.json",
            "import_model.ovflow.json",
            "industrial_inspection.ovflow.json",
            "industrial_localization.ovflow.json",
            "inspect_anomalies.ovflow.json",
            "inspect_matches.ovflow.json",
            "inspection_outcomes.ovflow.json",
            "letterbox_boxes.ovflow.json",
            "locate_marks.ovflow.json",
            "match_parts.ovflow.json",
            "multi_component.ovflow.json",
            "onnx_inference.ovflow.json",
            "opencv_edges.ovflow.json",
            "part_check.ovflow.json",
            "part_inspection.ovflow.json",
            "planar.ovflow.json",
            "precision_measurement.ovflow.json",
            "propose_components.ovflow.json",
            "raster_overlays.ovflow.json",
            "real_camera.ovflow.json",
            "reference_inference.ovflow.json",
            "refusal.ovflow.json",
            "segment_and_measure.ovflow.json",
            "segment_at_points.ovflow.json",
            "segment_parts.ovflow.json",
            "tensor_preprocessing.ovflow.json",
            "thick_part.ovflow.json",
            "train_anomaly.ovflow.json",
            "train_bracket.ovflow.json",
            "use_model.ovflow.json",
            "width_tolerances.ovflow.json",
        ]
    );
}

/// A workflow with a node from an extension that is not installed opens,
/// is reported with what is missing, can be edited elsewhere and saves with
/// everything of that node intact: its identifier, type and version,
/// constants, connections in and out, the published output it feeds, its
/// position, and the requirement recorded for it.
#[test]
fn a_node_of_a_missing_extension_survives_editing_and_saving() {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "ov-session-missing-extension-{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&scratch.0);
    std::fs::create_dir_all(&scratch.0).unwrap();
    let path = scratch.0.join("needs_acme.ovflow.json");
    let original = r#"{
  "format": "openvision.workflow",
  "format_version": 5,
  "name": "Needs Acme",
  "inputs": { "image_path": { "type": "core.string" } },
  "outputs": {
    "blob_count": { "type": "core.int", "source": { "node": "blobs", "port": "count" } }
  },
  "nodes": {
    "blobs": {
      "type": "acme.vision.blobs",
      "type_version": 3,
      "inputs": {
        "image": { "connection": { "node": "load", "port": "image" } },
        "min_area": { "const": 12 },
        "polarity": { "const": "dark" }
      }
    },
    "load": { "type": "std.image.load", "type_version": 1, "inputs": { "path": { "input": "image_path" } } },
    "twice": {
      "type": "std.math.multiply",
      "type_version": 1,
      "inputs": { "a": { "connection": { "node": "blobs", "port": "count" } }, "b": { "const": 2 } }
    }
  },
  "requires": {
    "acme.vision": { "version": "2.1.0", "node_types": ["acme.vision.blobs"] },
    "openvision.std": { "version": "0.3.0", "node_types": ["std.image.load", "std.math.multiply"] }
  }
}"#;
    std::fs::write(&path, original).unwrap();
    let layout = r#"{ "format": "openvision.layout", "format_version": 2,
      "nodes": { "blobs": { "x": 300, "y": 40 }, "load": { "x": 0, "y": 0 }, "twice": { "x": 600, "y": 0 } } }"#;
    std::fs::write(scratch.0.join("needs_acme.ovflow.layout.json"), layout).unwrap();

    let mut s = session();
    s.open(&path).unwrap();
    let state = s.state();
    assert!(!state.valid);
    let missing: Vec<_> = state
        .diagnostics
        .iter()
        .filter(|d| d.code == "extension-missing")
        .collect();
    assert_eq!(missing.len(), 1, "{:?}", state.diagnostics);
    assert_eq!(missing[0].location.node.as_ref().unwrap().as_str(), "blobs");
    assert_eq!(
        missing[0]
            .missing
            .as_ref()
            .unwrap()
            .extension
            .as_ref()
            .unwrap()
            .as_str(),
        "acme.vision"
    );

    s.apply(ov_session::EditCommand::SetMetadata {
        name: "Needs Acme, renamed".into(),
        description: String::new(),
    })
    .unwrap();
    s.save(None).unwrap();

    let mut expected = json_text(original);
    expected["name"] = "Needs Acme, renamed".into();
    assert_eq!(json(&path), expected);
    let saved_layout = json(&scratch.0.join("needs_acme.ovflow.layout.json"));
    assert_eq!(
        saved_layout["nodes"]["blobs"],
        json_text(r#"{ "x": 300, "y": 40 }"#)
    );
}

fn json_text(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}
