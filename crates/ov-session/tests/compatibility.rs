//! Workflows written before Milestone 5 still open, validate and save
//! unchanged: the example workflows and their layouts are the reference.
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
    registry.load(&ov_opencv::OpenCvExtension).unwrap();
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
            // nodes are unknown, and it still saves unchanged.
            let source = std::fs::read_to_string(&original).unwrap();
            if source.contains("\"opencv.") && ov_opencv::backend().is_none() {
                assert!(!state.diagnostics.is_empty(), "{name}");
                assert!(
                    state
                        .diagnostics
                        .iter()
                        .all(|d| d.code == "unknown-node-type"),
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
            "component_inspection.ovflow.json",
            "dimensional_inspection.ovflow.json",
            "fixtured_inspection.ovflow.json",
            "foreground_ratio.ovflow.json",
            "guarded_log.ovflow.json",
            "inspection_outcomes.ovflow.json",
            "opencv_edges.ovflow.json",
            "part_check.ovflow.json",
            "raster_overlays.ovflow.json",
            "width_tolerances.ovflow.json",
        ]
    );
}
