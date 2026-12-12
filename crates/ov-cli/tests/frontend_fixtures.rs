//! Keeps the desktop frontend's test fixtures identical to what the real
//! backend produces.
//!
//! The frontend unit tests render nodes, results and images from the files in
//! `apps/desktop/src/test/fixtures`. Those files are generated here from the
//! real registry (standard library plus the independent example extension)
//! and the real example workflow, so the frontend is tested against genuine
//! backend output rather than hand-written approximations.
//!
//! The test fails when a fixture is out of date. Regenerate with:
//!
//! ```sh
//! OV_UPDATE_FIXTURES=1 cargo test -p ov-cli --test frontend_fixtures
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_session::{
    DEFAULT_MAX_PREVIEW_DIMENSION, EditCommand, ExpressionTarget, LayoutUpdate, Session,
    encode_preview,
};
use serde_json::Value;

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

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn session() -> Session {
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    Session::new(Arc::new(registry))
}

/// Timings differ on every run; fixtures store zero instead.
fn zero_durations(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if key.ends_with("duration_ns") {
                    *child = Value::from(0);
                } else {
                    zero_durations(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(zero_durations),
        _ => {}
    }
}

fn json(value: &impl serde::Serialize) -> Vec<u8> {
    let mut value = serde_json::to_value(value).unwrap();
    zero_durations(&mut value);
    let mut text = serde_json::to_string_pretty(&value).unwrap();
    text.push('\n');
    text.into_bytes()
}

fn check(name: &str, expected: &[u8], stale: &mut Vec<String>) {
    let path = repo("apps/desktop/src/test/fixtures").join(name);
    if std::env::var_os("OV_UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, expected).unwrap();
        return;
    }
    if std::fs::read(&path).ok().as_deref() != Some(expected) {
        stale.push(name.to_owned());
    }
}

#[test]
fn frontend_fixtures_match_the_backend() {
    let dir = std::env::temp_dir().join(format!("ov-fixtures-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for file in [
        "foreground_ratio.ovflow.json",
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        std::fs::copy(repo("examples/foreground-ratio").join(file), dir.join(file)).unwrap();
    }
    let mut stale = Vec::new();
    let mut session = session();

    check("catalog.json", &json(&session.catalog()), &mut stale);
    check("empty-document.json", &json(&session.state()), &mut stale);

    session
        .open(&dir.join("foreground_ratio.ovflow.json"))
        .unwrap();
    session.update_layout(LayoutUpdate::SetRunInput {
        id: ov_core::InterfaceId::new("image_path").unwrap(),
        value: Some(ov_core::Literal::String("sample.ppm".into())),
    });
    let mut document = serde_json::to_value(session.state()).unwrap();
    // The temporary directory is not part of the fixture.
    document["path"] = Value::from("foreground_ratio.ovflow.json");
    check("document.json", &json(&document), &mut stale);

    let run = session.run().unwrap();
    check("run.json", &json(&run), &mut stale);

    // The pixels of the first image of the run, exactly as the desktop
    // application's preview channel serves them.
    let first = run
        .node_outputs
        .values()
        .flatten()
        .filter_map(|output| output.image.as_ref())
        .min_by_key(|info| info.handle.0)
        .unwrap();
    let image = session.image(first.handle).unwrap();
    check(
        "preview.bin",
        &encode_preview(&image, DEFAULT_MAX_PREVIEW_DIMENSION),
        &mut stale,
    );

    // A document with problems: an unbound required input, a connection
    // between incompatible types, a node whose type is not registered and
    // one from an extension that is not installed, whose output is published.
    let mut broken = self::session();
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 5, "name": "Broken",
      "inputs": {},
      "outputs": {"blob_count": {"type": "core.int", "source": {"node": "blobs", "port": "count"}}},
      "requires": {"acme.vision": {"version": "2.1.0", "node_types": ["acme.vision.blobs"]}},
      "nodes": {
        "gray": {"type": "std.image.to_grayscale", "type_version": 1},
        "ghost": {"type": "missing.vendor.node", "type_version": 1,
                  "inputs": {"x": {"const": 1}}},
        "blobs": {"type": "acme.vision.blobs", "type_version": 3,
                  "inputs": {"min_area": {"const": 12}}},
        "compare": {"type": "std.math.less_or_equal", "type_version": 1,
                    "inputs": {"a": {"connection": {"node": "gray", "port": "image"}},
                               "b": {"const": 1.0}}}
      }
    }"#;
    let broken_path = dir.join("broken.ovflow.json");
    std::fs::write(&broken_path, workflow).unwrap();
    broken.open(&broken_path).unwrap();
    let mut document = serde_json::to_value(broken.state()).unwrap();
    document["path"] = Value::from("broken.ovflow.json");
    check("broken-document.json", &json(&document), &mut stale);

    // Spatial values: an editable rectangle constant and variable, a circle and a
    // rectangle in another frame, and an image and overlays inside a
    // subgraph run.
    let mut spatial = self::session();
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 3, "name": "Spatial",
      "inputs": {}, "outputs": {},
      "variables": {"roi": {"name": "Region", "type": "std.rectangle", "scope": "configuration",
                            "value": {"center": {"x": 4, "y": 3}, "width": 4, "height": 2}}},
      "subgraphs": {"inner": {
        "inputs": {}, "outputs": {},
        "nodes": {
          "load": {"type": "std.image.load", "type_version": 1,
                   "inputs": {"path": {"const": "sample.ppm"}}},
          "spot": {"type": "std.circle.make", "type_version": 1,
                   "inputs": {"center": {"const": {"x": 2, "y": 2}}, "radius": {"const": 1}}}
        }
      }},
      "nodes": {
        "load": {"type": "std.image.load", "type_version": 1,
                 "inputs": {"path": {"const": "sample.ppm"}}},
        "box": {"type": "std.rectangle.fields", "type_version": 1,
                "inputs": {"value": {"const": {"center": {"x": 4, "y": 3}, "width": 4, "height": 2}}}},
        "ring": {"type": "std.circle.make", "type_version": 1,
                 "inputs": {"center": {"const": {"x": 3, "y": 3}}, "radius": {"const": 2}}},
        "part": {"type": "std.rectangle.fields", "type_version": 1,
                 "inputs": {"value": {"const": {"center": {"x": 0, "y": 0, "frame": "part"}, "width": 1, "height": 1}}}},
        "zone": {"type": "std.rectangle.fields", "type_version": 1,
                 "inputs": {"value": {"variable": "roi"}}},
        "call": {"call": "inner", "inputs": {}}
      }
    }"#;
    let spatial_path = dir.join("spatial.ovflow.json");
    std::fs::write(&spatial_path, workflow).unwrap();
    spatial.open(&spatial_path).unwrap();
    let mut document = serde_json::to_value(spatial.state()).unwrap();
    document["path"] = Value::from("spatial.ovflow.json");
    check("spatial-document.json", &json(&document), &mut stale);
    let run = spatial.run().unwrap();
    assert!(run.nested_outputs.contains_key("call/0/load"));
    check("spatial-run.json", &json(&run), &mut stale);
    // What the backend answers while the rectangle of `box` is dragged by
    // its corner.
    let rectangle = ov_core::Type::from(ov_core::TypeId::from_static("std.rectangle"));
    let literal: ov_core::Literal =
        serde_json::from_str(r#"{"center": {"x": 4, "y": 3}, "width": 4, "height": 2}"#).unwrap();
    let moved = spatial
        .move_handle(&rectangle, &literal, "corner", 7.0, 5.0, None)
        .unwrap();
    let handles = serde_json::json!({
        "type": rectangle,
        "literal": literal,
        "overlays": spatial.literal_overlays(&rectangle, &literal, None).unwrap(),
        "handle": "corner", "x": 7.0, "y": 5.0,
        "moved": moved,
        "moved_overlays": spatial.literal_overlays(&rectangle, &moved, None).unwrap(),
    });
    check("spatial-handles.json", &json(&handles), &mut stale);

    // A document with variables of every scope, a run value and a
    // declaration the compiler rejects.
    let mut variables = self::session();
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 2, "name": "Limits",
      "outputs": {
        "within": {"type": "core.bool", "source": {"node": "check", "port": "result"}}
      },
      "variables": {
        "nominal": {"name": "Nominal", "type": "core.float", "scope": "constant",
                    "value": 10.0, "unit": "mm"},
        "tolerance": {"name": "Tolerance", "type": "core.float",
                      "scope": "configuration", "value": 0.5},
        "upper": {"type": "core.float", "scope": "execution",
                  "source": {"connection": {"node": "sum", "port": "result"}}},
        "pending": {"type": "core.int", "scope": "execution"}
      },
      "nodes": {
        "sum": {"type": "std.math.add", "type_version": 1,
                "inputs": {"a": {"variable": "nominal"}, "b": {"variable": "tolerance"}}},
        "check": {"type": "std.math.less_or_equal", "type_version": 1,
                  "inputs": {"a": {"const": 10.2}, "b": {"variable": "upper"}}}
      }
    }"#;
    let variables_path = dir.join("variables.ovflow.json");
    std::fs::write(&variables_path, workflow).unwrap();
    variables.open(&variables_path).unwrap();
    variables.update_layout(LayoutUpdate::SetRunVariable {
        id: ov_core::VariableId::from_static("tolerance"),
        value: Some(ov_core::Literal::Float(0.1)),
    });
    let mut document = serde_json::to_value(variables.state()).unwrap();
    document["path"] = Value::from("variables.ovflow.json");
    check("variables-document.json", &json(&document), &mut stale);

    // Expression bindings: one valid on a port, one computing a variable and
    // one with an error, plus what the backend answers while one is edited.
    let mut expressions = self::session();
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 2, "name": "Expressions",
      "inputs": {"measured": {"type": "core.float", "default": 10.2}},
      "outputs": {
        "within": {"type": "core.bool", "source": {"node": "check", "port": "result"}}
      },
      "variables": {
        "nominal": {"name": "Nominal", "type": "core.float", "scope": "constant",
                    "value": 10.0, "unit": "mm"},
        "tolerance": {"name": "Tolerance", "type": "core.float",
                      "scope": "configuration", "value": 0.5},
        "upper": {"type": "core.float", "scope": "execution",
                  "source": {"expression": "nominal + tolerance"}}
      },
      "nodes": {
        "check": {"type": "std.math.less_or_equal", "type_version": 1,
                  "inputs": {"a": {"expression": "abs(@measured - nominal)"},
                             "b": {"variable": "tolerance"}}},
        "scaled": {"type": "std.math.add", "type_version": 1,
                   "inputs": {"a": {"expression": "upper * factor"}, "b": {"const": 1.0}}}
      }
    }"#;
    let expressions_path = dir.join("expressions.ovflow.json");
    std::fs::write(&expressions_path, workflow).unwrap();
    expressions.open(&expressions_path).unwrap();
    let mut document = serde_json::to_value(expressions.state()).unwrap();
    document["path"] = Value::from("expressions.ovflow.json");
    check("expressions-document.json", &json(&document), &mut stale);

    let on_port = ExpressionTarget::Input {
        node: ov_core::NodeId::from_static("check"),
        port: ov_core::PortId::from_static("a"),
    };
    let on_variable = ExpressionTarget::Variable {
        variable: ov_core::VariableId::from_static("upper"),
    };
    let checks: Vec<Value> = [
        (&on_port, "abs(@measured - nominal)"),
        (&on_port, "abs(@measured - nominal) * 2"),
        (&on_port, "abs(@measured - nominl)"),
        (&on_port, "abs(@measured - "),
        (&on_port, "nominal > 1"),
        (&on_port, ""),
        (&on_variable, "nominal + tolerance"),
        (&on_variable, "nominal - tolerance"),
        (&on_variable, "upper + 1"),
    ]
    .into_iter()
    .map(|(target, text)| {
        serde_json::json!({
            "target": target,
            "text": text,
            "result": expressions.check_expression(target, text).unwrap(),
        })
    })
    .collect();
    check(
        "expression-checks.json",
        &json(&Value::from(checks)),
        &mut stale,
    );

    // The dimensional-inspection example: structures, an enum, a list and
    // an opaque extension value, as the editor receives them.
    let dimensional = repo("examples/dimensional-inspection");
    for file in [
        "dimensional_inspection.ovflow.json",
        "dimensional_inspection.ovflow.layout.json",
    ] {
        std::fs::copy(dimensional.join(file), dir.join(file)).unwrap();
    }
    let mut inspection = self::session();
    inspection
        .open(&dir.join("dimensional_inspection.ovflow.json"))
        .unwrap();
    let mut document = serde_json::to_value(inspection.state()).unwrap();
    document["path"] = Value::from("dimensional_inspection.ovflow.json");
    check("dimensional-document.json", &json(&document), &mut stale);
    check(
        "dimensional-run.json",
        &json(&inspection.run().unwrap()),
        &mut stale,
    );

    // A subgraph called twice, with its own canvas layout, and the run that
    // reports what happened inside each call; then the same document with
    // a problem inside the subgraph.
    let mut nested = self::session();
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 3, "name": "Scaled",
      "inputs": {"value": {"type": "core.float", "default": 1.5}},
      "outputs": {
        "result": {"type": "core.float", "source": {"node": "again", "port": "y"}}
      },
      "subgraphs": {
        "scale": {
          "name": "Scale", "description": "Multiplies by a factor.",
          "inputs": {"x": {"type": "core.float"},
                     "factor": {"type": "core.float", "default": 2.0}},
          "outputs": {"y": {"type": "core.float",
                            "source": {"node": "times", "port": "result"}}},
          "nodes": {
            "times": {"type": "std.math.multiply", "type_version": 1,
                      "inputs": {"a": {"input": "x"}, "b": {"input": "factor"}}}
          }
        }
      },
      "nodes": {
        "first": {"call": "scale", "inputs": {"x": {"input": "value"}}},
        "again": {"call": "scale", "after": ["first"],
                  "inputs": {"x": {"connection": {"node": "first", "port": "y"}},
                             "factor": {"const": 10.0}}}
      }
    }"#;
    let nested_path = dir.join("scaled.ovflow.json");
    std::fs::write(&nested_path, workflow).unwrap();
    nested.open(&nested_path).unwrap();
    let mut document = serde_json::to_value(nested.state()).unwrap();
    document["path"] = Value::from("scaled.ovflow.json");
    check("subgraphs-document.json", &json(&document), &mut stale);
    check(
        "subgraphs-run.json",
        &json(&nested.run().unwrap()),
        &mut stale,
    );
    nested
        .apply(
            serde_json::from_value(serde_json::json!({
                "op": "within", "subgraph": "scale",
                "command": {"op": "set_binding", "node": "times", "port": "b",
                            "binding": {"expression": "@factor + missing"}}
            }))
            .unwrap(),
        )
        .unwrap();
    let mut document = serde_json::to_value(nested.state()).unwrap();
    document["path"] = Value::from("scaled.ovflow.json");
    check(
        "subgraphs-broken-document.json",
        &json(&document),
        &mut stale,
    );

    // An `if` and a `match`: drawn from derived definitions, with the
    // subgraphs each can run, and a run that says which one ran.
    let mut branches = self::session();
    let branches_path = dir.join("guarded.ovflow.json");
    std::fs::write(&branches_path, GUARDED).unwrap();
    branches.open(&branches_path).unwrap();
    let mut document = serde_json::to_value(branches.state()).unwrap();
    document["path"] = Value::from("guarded.ovflow.json");
    check("branches-document.json", &json(&document), &mut stale);
    check(
        "branches-run.json",
        &json(&branches.run().unwrap()),
        &mut stale,
    );

    // A loop: its ports, its body and a run with one nested run per item.
    let mut loops = self::session();
    loops
        .open(&repo(
            "examples/width-tolerances/width_tolerances.ovflow.json",
        ))
        .unwrap();
    let mut document = serde_json::to_value(loops.state()).unwrap();
    document["path"] = Value::from("width_tolerances.ovflow.json");
    check("loops-document.json", &json(&document), &mut stale);
    check("loops-run.json", &json(&loops.run().unwrap()), &mut stale);

    // A `try` with a fallback, `set` nodes and nodes with effects; run so
    // that the body fails and the fallback produces the result.
    let mut effects = self::session();
    effects.set_resources(ov_core::Resources::new().with(ov_ext_example::Journal::new()));
    effects
        .open(&repo("examples/guarded-log/guarded_log.ovflow.json"))
        .unwrap();
    effects.update_layout(LayoutUpdate::SetRunInput {
        id: ov_core::InterfaceId::new("value").unwrap(),
        value: Some(ov_core::Literal::Float(-4.0)),
    });
    let mut document = serde_json::to_value(effects.state()).unwrap();
    document["path"] = Value::from("guarded_log.ovflow.json");
    check("effects-document.json", &json(&document), &mut stale);
    check(
        "effects-run.json",
        &json(&effects.run().unwrap()),
        &mut stale,
    );

    // Calls inside iterations: three levels of nested runs, once with every
    // component good and once with a width that is not a measurement.
    let mut components = self::session();
    components
        .open(&repo(
            "examples/component-inspection/component_inspection.ovflow.json",
        ))
        .unwrap();
    let mut document = serde_json::to_value(components.state()).unwrap();
    document["path"] = Value::from("component_inspection.ovflow.json");
    check("components-document.json", &json(&document), &mut stale);
    check(
        "components-run.json",
        &json(&components.run().unwrap()),
        &mut stale,
    );
    components.update_layout(LayoutUpdate::SetRunInput {
        id: ov_core::InterfaceId::new("widths").unwrap(),
        value: Some(serde_json::from_str("[10.0, -1.0, 9.875]").unwrap()),
    });
    check(
        "components-failed-run.json",
        &json(&components.run().unwrap()),
        &mut stale,
    );

    // A run in which a node fails: later nodes are skipped and the published
    // outputs are invalid, which is not the same as a rejected part.
    let mut failing = self::session();
    failing
        .open(&dir.join("foreground_ratio.ovflow.json"))
        .unwrap();
    failing.update_layout(LayoutUpdate::SetRunInput {
        id: ov_core::InterfaceId::new("image_path").unwrap(),
        value: Some(ov_core::Literal::String("does-not-exist.ppm".into())),
    });
    let mut failed = serde_json::to_value(failing.run().unwrap()).unwrap();
    // The real message names the temporary directory and ends with the
    // operating system's localised error text; neither belongs in a fixture.
    for node in failed["report"]["nodes"].as_array_mut().unwrap() {
        if let Some(message) = node["error"]["message"].as_str() {
            assert!(message.contains("does-not-exist.ppm"), "{message}");
            node["error"]["message"] =
                Value::from("cannot load image `does-not-exist.ppm`: file not found");
        }
    }
    check("failed-run.json", &json(&failed), &mut stale);

    // One of every edit command, as the frontend sends them.
    let commands: Vec<EditCommand> = serde_json::from_str(
        &std::fs::read_to_string(repo("apps/desktop/src/test/fixtures/edit-commands.json"))
            .unwrap(),
    )
    .unwrap();
    let kinds: std::collections::BTreeSet<String> = commands
        .iter()
        .map(|command| {
            serde_json::to_value(command).unwrap()["op"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        kinds.len(),
        20,
        "every command kind should be covered: {kinds:?}"
    );

    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        stale.is_empty(),
        "frontend fixtures are out of date: {stale:?}. Regenerate them with \
         `OV_UPDATE_FIXTURES=1 cargo test -p ov-cli --test frontend_fixtures`.",
    );
}

use check as check_file;

fn to_json(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// A distance judged, and one outside the calibrated region.
const MEASURED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Physical results", "inputs": {}, "outputs": {},
  "nodes": {
    "bench": { "type": "calib.calibration.load", "type_version": 1, "inputs": { "path": { "const": "plane.ovcalib.json" } } },
    "distance": { "type": "calib.measure.distance", "type_version": 1, "inputs": {
      "from": { "const": { "x": 150.0, "y": 120.0, "frame": "image" } },
      "to": { "const": { "x": 300.0, "y": 200.0, "frame": "image" } },
      "mapping": { "connection": { "node": "bench", "port": "calibration" } },
      "measurand": { "const": "hole pitch" }, "sigma": { "const": 0.1 } } },
    "outside": { "type": "calib.measure.distance", "type_version": 1, "inputs": {
      "from": { "const": { "x": 1.0, "y": 1.0, "frame": "image" } },
      "to": { "const": { "x": 300.0, "y": 200.0, "frame": "image" } },
      "mapping": { "connection": { "node": "bench", "port": "calibration" } } } },
    "judge": { "type": "calib.conform.length", "type_version": 1, "inputs": {
      "measurement": { "connection": { "node": "distance", "port": "measurement" } },
      "lower": { "const": { "value": 35.0, "unit": "mm" } },
      "upper": { "const": { "value": 35.72, "unit": "mm" } } } }
  }
}"#;

/// Numbers to six digits: the last ones differ between platforms.
fn rounded(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(rounded),
        Value::Array(items) => items.iter_mut().for_each(rounded),
        Value::Number(n) if n.is_f64() => {
            let v = n.as_f64().unwrap();
            let short: f64 = format!("{v:.5e}").parse().unwrap();
            // Noise about zero has no digits worth keeping.
            *value = Value::from(if short.abs() < 1e-9 { 0.0 } else { short });
        }
        _ => {}
    }
}

/// The Calibration Studio's state, pictures and plots after calibrating a
/// simulated plane, from the service the desktop uses.
#[test]
fn studio_fixtures_match_the_backend() {
    use ov_calib_studio::scenes::{SceneSet, write_scenes};
    use ov_calib_studio::{MeasureRequest, MethodChoice, Studio, StudioCommand, Task, measure_on};
    let dir = std::env::temp_dir().join(format!("ov-studio-fixtures-{}", std::process::id()));
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    let registry = Arc::new(registry);
    let cancel = ov_core::CancellationToken::new();
    write_scenes(&registry, &dir, SceneSet::Plane, [480, 360], 0.0, &cancel).unwrap();
    let mut stale = Vec::new();
    let mut check = |name: &str, value: Value| {
        let mut value = value;
        rounded(&mut value);
        check_file(name, &json(&value), &mut stale);
    };
    let mut s = Studio::new(Arc::clone(&registry));
    check("studio-methods.json", to_json(&s.methods()));
    let moved = MethodChoice {
        node: "calib.calibration.validate".into(),
        inputs: [(
            "placement".to_owned(),
            ov_core::Literal::String("moved".into()),
        )]
        .into(),
        ..MethodChoice::default()
    };
    let commands = [
        StudioCommand::LoadTarget {
            path: dir.join("board.ovtarget.json"),
        },
        StudioCommand::SetValidator { method: moved },
    ];
    s.apply_all(&commands, 0, false).unwrap();
    for (file, validation) in [("plane.png", false), ("plane_check.png", true)] {
        let images = vec![dir.join(file)];
        s.run(Task::AddViews { images, validation }, &cancel)
            .unwrap();
    }
    s.run(Task::Estimate, &cancel).unwrap();
    s.save(
        &dir.join("bench.ovobservations.json"),
        ov_engine::Overwrite::Refuse,
    )
    .unwrap();
    let mut view = to_json(&s.view());
    view["file"] = Value::from("bench.ovobservations.json");
    check("studio-view.json", view);
    check("studio-layers.json", to_json(&s.layers("plane").unwrap()));
    check("studio-plots.json", to_json(&s.plots()));
    let request: MeasureRequest = serde_json::from_value(serde_json::json!({
        "tool": "distance", "points": [[150.0, 120.0], [300.0, 200.0]], "sigma": 0.1,
        "lower": 10.0, "upper": 60.0
    }))
    .unwrap();
    let m = measure_on(s.calibration().unwrap(), &request, &cancel).unwrap();
    check("studio-measurement.json", to_json(&m));
    // Physical results as a workflow gives them, for their inspectors.
    let file = dir.join("plane.ovcalib.json");
    let about = ov_calib_studio::About::default();
    s.save_calibration(&file, &about, ov_engine::Overwrite::Refuse)
        .unwrap();
    let workflow = dir.join("measure.ovflow.json");
    std::fs::write(&workflow, MEASURED).unwrap();
    let mut session = Session::new(registry);
    session.open(&workflow).unwrap();
    let run = session.run().unwrap();
    let results: serde_json::Map<String, Value> = run
        .node_outputs
        .iter()
        .filter(|(node, _)| node.as_str() != "bench")
        .map(|(node, outputs)| (node.to_string(), to_json(&outputs[0].value)))
        .collect();
    check("physical-results.json", results.into());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(stale.is_empty(), "out of date: {stale:?}; see above");
}

/// The frontend decoder is tested against these same bytes
/// (`apps/desktop/src/lib/backend/preview.test.ts`).
#[test]
fn preview_encoding_matches_the_documented_bytes() {
    let image = ov_core::Image::from_vec(2, 1, ov_core::PixelFormat::Gray8, vec![7, 200]).unwrap();
    let hex: String = encode_preview(&image, DEFAULT_MAX_PREVIEW_DIMENSION)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        hex,
        "4f56494d0100000002000000010000000200000001000000070707ffc8c8c8ff"
    );
}
