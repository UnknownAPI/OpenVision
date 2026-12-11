//! Results inside subgraph runs and inside values (D2, D3 of the
//! real-world showcase): the plots of a node in a called subgraph are
//! reached by its path like a top-level node's by its id, and images
//! inside optional and list values are listed with their typed paths.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_core::{PortId, Registry};
use ov_session::{ErrorView, Session};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Session::new(Arc::new(registry))
}

/// A dark disc of radius 10 at (30, 30) on a bright 60 × 60 image.
fn disc(dir: &std::path::Path) -> PathBuf {
    let (w, h) = (60usize, 60usize);
    let mut data = format!("P5\n{w} {h}\n255\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f64 + 0.5 - 30.0).powi(2) + (y as f64 + 0.5 - 30.0).powi(2)).sqrt();
            data.push(if d < 10.0 { 30 } else { 220 });
        }
    }
    let path = dir.join("disc.pgm");
    std::fs::write(&path, data).unwrap();
    path
}

fn open(test: &str, workflow: &str) -> (Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ov-session-nested-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let image = disc(&dir);
    let text = workflow.replace("$IMAGE", &image.to_string_lossy().replace('\\', "/"));
    let file = dir.join("nested.ovflow.json");
    std::fs::write(&file, text).unwrap();
    let mut s = session();
    s.open(&file).unwrap();
    (s, dir)
}

/// The showcase's plot probe (`scripts/plot-probe.mjs`): the same find
/// tool at the top level and inside a called subgraph.
const PROBE: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Plot probe",
  "inputs": {},
  "outputs": {
    "valid": {"type": "core.bool", "source": {"node": "hole", "port": "valid"}},
    "inner_valid": {"type": "core.bool", "source": {"node": "inner", "port": "valid"}}
  },
  "subgraphs": {"nested": {
    "inputs": {"image": {"type": "core.image"}},
    "outputs": {"valid": {"type": "core.bool", "source": {"node": "hole", "port": "valid"}}},
    "nodes": {
      "hole": {"type": "std.find.circle", "type_version": 1, "inputs": {
        "image": {"input": "image"},
        "region": {"const": {"center": {"x": 30, "y": 30, "frame": "image"}, "radius": 10}}}}
    }
  }},
  "nodes": {
    "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$IMAGE"}}},
    "hole": {"type": "std.find.circle", "type_version": 1, "inputs": {
      "image": {"connection": {"node": "load", "port": "image"}},
      "region": {"const": {"center": {"x": 30, "y": 30, "frame": "image"}, "radius": 10}}}},
    "inner": {"call": "nested", "inputs": {"image": {"connection": {"node": "load", "port": "image"}}}}
  }
}"#;

#[test]
fn plots_of_nodes_inside_subgraph_runs_are_reached_by_their_path() {
    let (mut s, dir) = open("plots", PROBE);
    let run = s.run().unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    let profiles = PortId::new("profiles").unwrap();
    let top = run.node_outputs[&ov_core::NodeId::new("hole").unwrap()]
        .iter()
        .find(|o| o.port == profiles)
        .unwrap();
    let nested = run.nested_outputs["inner/0/hole"]
        .iter()
        .find(|o| o.port == profiles)
        .unwrap();
    // Both list their plots, one per caliper.
    assert!(!top.plots.is_empty());
    assert_eq!(nested.plots.len(), top.plots.len());
    // The nested plot is the same as the top-level one: same image, same
    // region.
    let a = s.output_plot("hole", &profiles, 3).unwrap();
    let b = s.output_plot("inner/0/hole", &profiles, 3).unwrap();
    assert_eq!(
        serde_json::to_value(&a).unwrap(),
        serde_json::to_value(&b).unwrap()
    );
    // A path that names no node of the run is refused with a stable code.
    let error = s.output_plot("inner/1/hole", &profiles, 0).unwrap_err();
    let view = ErrorView::from(&error);
    assert_eq!(view.diagnostics[0].code, "plot-unavailable");
    std::fs::remove_dir_all(dir).ok();
}

/// An optional image and a list of optional images (the PCB workflow's
/// `difference` is `core.optional<core.image>`).
const WRAPPED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Wrapped images",
  "inputs": {},
  "outputs": {
    "difference": {"type": {"type": "core.optional", "args": [{"type": "core.image"}]},
                   "source": {"node": "some", "port": "optional"}}
  },
  "nodes": {
    "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$IMAGE"}}},
    "some": {"type": "std.optional.some", "type_version": 1,
             "inputs": {"value": {"connection": {"node": "load", "port": "image"}}}},
    "empty": {"type": "std.list.empty", "type_version": 1, "inputs": {},
              "type_args": {"t": {"type": "core.optional", "args": [{"type": "core.image"}]}}},
    "first": {"type": "std.list.append", "type_version": 1, "inputs": {
      "list": {"connection": {"node": "empty", "port": "list"}},
      "item": {"connection": {"node": "some", "port": "optional"}}}},
    "both": {"type": "std.list.append", "type_version": 1, "inputs": {
      "list": {"connection": {"node": "first", "port": "result"}},
      "item": {"connection": {"node": "some", "port": "optional"}}}}
  }
}"#;

#[test]
fn images_inside_optional_and_list_values_are_listed_with_their_path() {
    let (mut s, dir) = open("wrapped", WRAPPED);
    let run = s.run().unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    let out = |node: &str| run.node_outputs[&ov_core::NodeId::new(node).unwrap()][0].clone();
    let some = out("some");
    assert!(some.image.is_none(), "an optional is not an image");
    let paths: Vec<&str> = some.images.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["?"]);
    let both = out("both");
    let paths: Vec<&str> = both.images.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["[0]?", "[1]?"]);
    assert_eq!(both.images_omitted, 0);
    // Each is an image of the run, fetched by handle like any other.
    let info = &some.images[0].image;
    assert_eq!((info.width, info.height), (60, 60));
    let pixels = s.image(info.handle).unwrap();
    assert_eq!(pixels.width(), 60);
    // Serialized as metadata and a handle, never as pixels.
    let json = serde_json::to_value(&both).unwrap();
    assert!(json["images"][1]["image"]["handle"].is_number());
    assert!(json.to_string().len() < 4000);
    std::fs::remove_dir_all(dir).ok();
}
