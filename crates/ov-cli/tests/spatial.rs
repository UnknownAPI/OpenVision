//! Spatial values (geometry, regions, frames, fixtures) through the `ov`
//! binary: bindings, the machine interface and patches.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

/// A directory of its own for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ov-spatial-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn write(&self, file: &str, content: &str) -> PathBuf {
        let path = self.0.join(file);
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const ROI_BINDINGS: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 3,
  "name": "ROI bindings",
  "inputs": {},
  "variables": {
    "roi": {"name": "Region", "type": "std.rectangle", "scope": "configuration",
            "value": {"center": {"x": 5, "y": 5}, "width": 4, "height": 2},
            "description": "The inspected region."}
  },
  "outputs": {
    "configured_area": {"type": "core.float", "source": {"node": "configured", "port": "area"}},
    "fitted_area": {"type": "core.float", "source": {"node": "fitted", "port": "area"}}
  },
  "nodes": {
    "configured": {"type": "std.roi.properties", "type_version": 1,
                   "inputs": {"roi": {"variable": "roi"}}},
    "circle": {"type": "std.geometry.circle_through_points", "type_version": 1,
               "inputs": {"a": {"const": {"x": 0, "y": 0}}, "b": {"const": {"x": 2, "y": 0}},
                          "c": {"const": {"x": 1, "y": 1}}}},
    "fitted": {"type": "std.roi.properties", "type_version": 1,
               "inputs": {"roi": {"connection": {"node": "circle", "port": "circle"}}}}
  }
}"#;

fn run_json(workflow: &Path, extra: &[&str]) -> serde_json::Value {
    let mut args = vec!["run", workflow.to_str().unwrap(), "--json"];
    args.extend_from_slice(extra);
    let output = ov(&args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout_json(&output)
}

fn float_output(report: &serde_json::Value, id: &str) -> f64 {
    report["outputs"][id]["value"].as_f64().unwrap()
}

#[test]
fn a_region_binds_to_a_variable_and_to_an_upstream_value() {
    let scratch = Scratch::new("roi-bindings");
    let workflow = scratch.write("roi.ovflow.json", ROI_BINDINGS);
    // A rectangle variable and a fitted circle both feed a region port
    // through the implicit conversion.
    let report = run_json(&workflow, &[]);
    assert_eq!(float_output(&report, "configured_area"), 8.0);
    let fitted = float_output(&report, "fitted_area");
    assert!((fitted - std::f64::consts::PI).abs() < 1e-3, "{fitted}");
    // The variable is configuration: a run can set another region.
    let report = run_json(
        &workflow,
        &[
            "--set",
            r#"roi={"center": {"x": 5, "y": 5}, "width": 10, "height": 2}"#,
        ],
    );
    assert_eq!(float_output(&report, "configured_area"), 20.0);
    // A region that breaks an invariant is refused before the run.
    let output = ov(&[
        "run",
        workflow.to_str().unwrap(),
        "--json",
        "--set",
        r#"roi={"center": {"x": 5, "y": 5}, "width": -1, "height": 2}"#,
    ]);
    assert_eq!(output.status.code(), Some(2));
    let report = stdout_json(&output);
    assert!(report.to_string().contains("not negative"), "{report}");
}

const ANNULUS: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 3,
  "name": "Annulus region",
  "inputs": {},
  "variables": {
    "ring": {"name": "Ring", "type": "example.annulus", "scope": "configuration",
             "value": {"center": {"x": 50, "y": 50}, "inner_radius": 10, "outer_radius": 20},
             "description": "A ring-shaped region from the example extension."}
  },
  "outputs": {
    "area": {"type": "core.float", "source": {"node": "properties", "port": "area"}},
    "contours": {"type": "core.int", "source": {"node": "properties", "port": "contours"}}
  },
  "nodes": {
    "properties": {"type": "std.roi.properties", "type_version": 1,
                   "inputs": {"roi": {"variable": "ring"}}}
  }
}"#;

#[test]
fn an_extension_shape_is_a_region_for_the_standard_nodes() {
    let scratch = Scratch::new("annulus");
    let workflow = scratch.write("annulus.ovflow.json", ANNULUS);
    // `example.annulus` converts to `std.region` through the conversion
    // the example extension registers; the region has a hole.
    let report = run_json(&workflow, &[]);
    let area = float_output(&report, "area");
    let exact = std::f64::consts::PI * (400.0 - 100.0);
    assert!((area - exact).abs() / exact < 1e-3, "{area}");
    assert_eq!(report["outputs"]["contours"]["value"].as_i64(), Some(2));
    // A ring without a hole is a single contour.
    let report = run_json(
        &workflow,
        &[
            "--set",
            r#"ring={"center": {"x": 50, "y": 50}, "inner_radius": 0, "outer_radius": 20}"#,
        ],
    );
    assert_eq!(report["outputs"]["contours"]["value"].as_i64(), Some(1));
    // The extension's invariant is checked like any other.
    let output = ov(&[
        "run",
        workflow.to_str().unwrap(),
        "--json",
        "--set",
        r#"ring={"center": {"x": 50, "y": 50}, "inner_radius": 30, "outer_radius": 20}"#,
    ]);
    assert_eq!(output.status.code(), Some(2));
}
