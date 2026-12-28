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

#[path = "../../ov-optimize/tests/common/mod.rs"]
mod searching;
#[path = "../../ov-train/tests/common/mod.rs"]
mod training;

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

fn standard_registry() -> ov_core::Registry {
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
}

/// Timings differ on every run; fixtures store zero instead.
fn zero_durations(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                // Nor on which thread a step ran, nor when.
                if key.ends_with("_ns") || key == "thread" {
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

use json as json_of;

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
    // What an editor is told when an Invert is taken from the library.
    let offer = session.insertion_offer(ov_session::EditCommand::AddNode {
        node_type: ov_core::NodeTypeId::new("example.image.invert").unwrap(),
        id: None,
        position: None,
    });
    check("insertion-offer.json", &json(&offer.unwrap()), &mut stale);
    // What was changed since the file was read, and what takes it back.
    let mut edited = self::session();
    edited
        .open(&dir.join("foreground_ratio.ovflow.json"))
        .unwrap();
    for command in [
        serde_json::json!({"op": "set_workflow_input", "id": "threshold", "input": {"type": "core.int", "default": 90}}),
        serde_json::json!({"op": "remove_nodes", "nodes": ["invert"]}),
        serde_json::json!({"op": "set_binding", "node": "compare", "port": "b", "binding": {"const": 0.5}}),
    ] {
        edited
            .apply(serde_json::from_value(command).unwrap())
            .unwrap();
    }
    let mut changes = serde_json::to_value(edited.changes(None).unwrap()).unwrap();
    changes["with"] = Value::from("foreground_ratio.ovflow.json");
    check("document-changes.json", &json(&changes), &mut stale);

    // A chain of additions as interaction.mjs builds it, before and after the
    // connection it draws (n0.result into n2.b): the page that checks wiring
    // in large graphs repeats these nodes, and answers with what the session
    // answered here.
    let chain_path = dir.join("chain.ovflow.json");
    let chain_nodes: serde_json::Map<String, Value> = (0..4)
        .map(|i| {
            let a = if i == 0 {
                serde_json::json!({"const": 1.0})
            } else {
                serde_json::json!({"connection": {"node": format!("n{}", i - 1), "port": "result"}})
            };
            (format!("n{i}"), serde_json::json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": {"const": 1.0}}}))
        })
        .collect();
    let chain = serde_json::json!({"format": "openvision.workflow", "format_version": 5, "name": "Chain",
        "outputs": {"sum": {"type": "core.float", "source": {"node": "n3", "port": "result"}}}, "nodes": chain_nodes});
    std::fs::write(&chain_path, chain.to_string()).unwrap();
    let mut chained = self::session();
    chained.open(&chain_path).unwrap();
    let mut before = serde_json::to_value(chained.state()).unwrap();
    before["path"] = Value::from("chain.ovflow.json");
    check("chain-document.json", &json(&before), &mut stale);
    // Where a connection from each port of the chain may end.
    let mut asked = serde_json::Map::new();
    for i in 0..4 {
        let id = ov_core::NodeId::new(format!("n{i}")).unwrap();
        for (port, direction, name) in [
            ("result", ov_session::PortDirection::Output, "output"),
            ("a", ov_session::PortDirection::Input, "input"),
            ("b", ov_session::PortDirection::Input, "input"),
        ] {
            let port = ov_core::PortId::new(port).unwrap();
            let found = chained.connection_candidates(&id, &port, direction);
            asked.insert(
                format!("{id}.{port} {name}"),
                serde_json::to_value(found).unwrap(),
            );
        }
    }
    check(
        "chain-candidates.json",
        &json(&Value::Object(asked)),
        &mut stale,
    );
    let revision = chained.state().revision;
    chained
        .transact(
            Some(revision),
            vec![serde_json::from_value(serde_json::json!({"op": "connect", "from_node": "n0", "from_port": "result", "to_node": "n2", "to_port": "b"})).unwrap()],
        )
        .unwrap();
    let mut after = serde_json::to_value(chained.state()).unwrap();
    after["path"] = Value::from("chain.ovflow.json");
    check("chain-connected.json", &json(&after), &mut stale);

    let run = session.run().unwrap();
    check("run.json", &json(&run), &mut stale);

    // A change that leads to that run, with what was there before it; and a
    // look at the value it had, which leaves the document alone.
    let mut changed = self::session();
    changed
        .open(&dir.join("foreground_ratio.ovflow.json"))
        .unwrap();
    let darker: ov_session::EditCommand = serde_json::from_value(serde_json::json!(
        {"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 250}}
    ))
    .unwrap();
    changed.apply(darker.clone()).unwrap();
    changed.run().unwrap();
    changed.undo().unwrap();
    changed.run().unwrap();
    let change = changed.begin_last_change().unwrap().compare().unwrap();
    assert!(!change.difference.differing.is_empty());
    check("last-change.json", &json(&change), &mut stale);
    let look = ov_session::PreviewRequest {
        node: Some(ov_core::NodeId::new("threshold").unwrap()),
        changes: vec![darker],
        compare: true,
        ..ov_session::PreviewRequest::new(changed.revision(), ov_session::PreviewLevel::Exact)
    };
    let look = changed.preview(&look).unwrap();
    assert!(look.difference.is_some());
    check("preview-exact.json", &json(&look), &mut stale);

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

/// Finds bright things.
const FINDER: &str = r#"{
  "format": "openvision.workflow", "format_version": 5, "name": "Finder",
  "inputs": { "image": { "type": "core.image" } },
  "variables": { "threshold": { "scope": "configuration", "type": "core.int", "value": 100, "description": "Grey value things begin at." } },
  "outputs": {
    "blobs": { "type": { "type": "core.list", "args": ["std.blob"] }, "source": { "node": "blobs", "port": "blobs" } },
    "count": { "type": "core.int", "source": { "node": "blobs", "port": "count" } }
  },
  "nodes": {
    "mask": { "type": "std.image.threshold", "type_version": 1, "inputs": {
      "image": { "input": "image" }, "threshold": { "variable": "threshold" } } },
    "label": { "type": "std.segment.label", "type_version": 1, "inputs": {
      "mask": { "connection": { "node": "mask", "port": "image" } } } },
    "blobs": { "type": "std.segment.blobs", "type_version": 1, "inputs": {
      "labels": { "connection": { "node": "label", "port": "labels" } } } }
  }
}"#;

/// The bright pixels of the box a person drew.
const IN_BOX: &str = r#"{
  "format": "openvision.workflow", "format_version": 5, "name": "Bright in the box",
  "inputs": { "image": { "type": "core.image" },
              "box": { "type": { "type": "core.optional", "args": ["std.rectangle"] } } },
  "outputs": { "mask": { "type": "core.image", "source": { "node": "mask", "port": "image" } } },
  "nodes": {
    "box": { "type": "std.optional.require", "type_version": 1, "inputs": { "optional": { "input": "box" } } },
    "crop": { "type": "std.image.crop", "type_version": 1, "inputs": {
      "image": { "input": "image" }, "rectangle": { "connection": { "node": "box", "port": "value" } } } },
    "mask": { "type": "std.image.threshold", "type_version": 1, "inputs": {
      "image": { "connection": { "node": "crop", "port": "image" } }, "threshold": { "const": 100 } } }
  }
}"#;

/// What differs from run to run says nothing in a test.
fn steady(value: &mut Value, dir: &str) {
    const TIMES: [&str; 6] = [
        "at",
        "added",
        "created",
        "modified",
        "completed",
        "duration_ms",
    ];
    const SUMS: [&str; 5] = ["manifest", "checksum", "dataset", "membership", "original"];
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v {
                    Value::String(_) if TIMES.contains(&key.as_str()) => {
                        *v = "2026-12-12T08:00:00Z".into();
                    }
                    Value::String(_) if SUMS.contains(&key.as_str()) => *v = "0f".repeat(32).into(),
                    Value::Number(_) if key == "duration_ms" || key == "seconds" => *v = 2.into(),
                    _ if key == "environment" => {
                        *v = serde_json::json!({"software": {"OpenVision": "0"}, "os": "", "architecture": "", "processor": "a processor", "logical_processors": 8});
                    }
                    _ => steady(v, dir),
                }
            }
        }
        Value::Array(items) => {
            items.retain(|v| v["id"].as_str().is_none_or(|id| !id.starts_with("time.")));
            items.iter_mut().for_each(|v| steady(v, dir));
        }
        Value::String(s) => {
            let plain = s.replace('\\', "/");
            if plain.contains(dir) {
                *s = plain.replace(dir, "C:/sets");
            }
            // The dataset's own identifier is drawn at random.
            if let Some((_, rest)) = s.split_once("ds-").filter(|(before, _)| before.is_empty()) {
                let version = rest.split_once('/').map(|(_, v)| format!("/{v}"));
                *s = format!("ds-00{}", version.unwrap_or_default());
            }
        }
        _ => {}
    }
}

/// What the dataset and evaluation service answers the Dataset Studio, for
/// a small dataset made, annotated, frozen and evaluated here.
#[test]
fn dataset_fixtures_match_the_service() {
    use ov_data::{Author, RunHost, unwatched};
    use ov_eval::service::Desk;
    use serde_json::json;
    let dir = std::env::temp_dir().join(format!("ov-data-fixtures-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("pictures")).unwrap();
    for (i, squares) in [
        vec![(4, 4)],
        vec![(4, 4), (24, 16)],
        vec![],
        vec![(16, 8)],
        vec![(30, 20)],
        vec![],
    ]
    .iter()
    .enumerate()
    {
        let mut pixels = vec![20u8; 40 * 30];
        pixels[0] = 20 + i as u8;
        for (x, y) in squares {
            for v in *y..y + 8 {
                pixels[v * 40 + x..v * 40 + x + 8].fill(220);
            }
        }
        let mut bytes = b"P5\n40 30\n255\n".to_vec();
        bytes.extend(pixels);
        std::fs::write(dir.join(format!("pictures/plate_{i}.pgm")), bytes).unwrap();
    }
    let workflow = dir.join("find.ovflow.json");
    std::fs::write(&workflow, FINDER).unwrap();
    let in_box = dir.join("in_box.ovflow.json");
    std::fs::write(&in_box, IN_BOX).unwrap();

    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_data::DataExtension).unwrap();
    registry.load(&ov_eval::EvalExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleDataExtension)
        .unwrap();
    let desk = Desk::new(Arc::new(registry), RunHost::default());
    let (path, by) = (dir.join("plates"), Author::person("Ada"));
    let ask = |version: Option<&str>, request: Value| {
        let name = request.to_string();
        let request = serde_json::from_value(request).unwrap();
        unwatched(|watch| desk.ask(&path, version, request, &by, watch))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let finds = json!({"path": workflow});
    let rules = json!([{"output": "blobs", "becomes": {"as": "annotations", "class": "dirt", "type": "std.rectangle"}}]);

    ask(
        None,
        json!({"op": "create", "name": "Plates", "license": "CC0-1.0"}),
    );
    ask(
        None,
        json!({"op": "edit", "edit": {"edit": "set_schema", "schema": {"version": 1, "classes": [
            {"id": "good", "name": "Good", "role": "label", "acceptance": "accept", "color": "#009e73"},
            {"id": "bad", "name": "Bad", "role": "label", "acceptance": "reject", "color": "#d55e00"},
            {"id": "dirt", "name": "Dirt", "role": "object", "types": ["std.rectangle", "std.polygon"], "color": "#e69f00",
             "attributes": [{"id": "size", "name": "Size", "kind": "choice", "allowed": ["small", "large"]}]},
            {"id": "print", "name": "Print", "role": "region", "types": ["std.mask"], "color": "#56b4e9"},
            {"id": "serial", "name": "Serial number", "role": "object", "types": ["std.rectangle"], "text": true}
        ]}}}),
    );
    ask(
        None,
        json!({"op": "edit", "edit": {"edit": "set_fields", "fields": [
        {"id": "camera", "name": "Camera", "kind": "choice", "allowed": ["left", "right"]},
        {"id": "exposure", "name": "Exposure", "kind": "number", "unit": "ms", "minimum": 0.0}]}}),
    );
    let mut answers = serde_json::Map::new();
    let mut keep = |name: &str, answer: Value| {
        answers.insert(name.to_owned(), answer);
    };
    let pictures = json!({"source": dir.join("pictures"), "tags": ["line-1"]});
    let with = |op: &str, mut request: Value| {
        request["op"] = op.into();
        request
    };
    keep(
        "preview_import",
        ask(None, with("preview_import", pictures.clone())),
    );
    keep("import", ask(None, with("import", pictures)));
    let id = |n: u32| format!("s{n:06}");
    let edit = |edit: Value| ask(None, json!({"op": "edit", "edit": edit}));
    edit(
        json!({"edit": "label", "samples": [id(1), id(2), id(4), id(5)], "class": "bad", "present": true}),
    );
    edit(json!({"edit": "label", "samples": [id(3), id(6)], "class": "good", "present": true}));
    edit(
        json!({"edit": "set_field", "samples": [id(1), id(2), id(3)], "field": "camera", "value": "left"}),
    );
    edit(json!({"edit": "set_partition", "samples": [id(1), id(2), id(3)], "partition": "train"}));
    edit(json!({"edit": "set_partition", "samples": [id(4), id(5), id(6)], "partition": "test"}));
    let propose = |apply: bool| json!({"op": "propose", "workflow": finds, "request": {"rules": rules}, "apply": apply});
    keep("propose", ask(None, propose(false)));
    ask(None, propose(true));
    edit(json!({"edit": "review_proposals", "samples": {"query": {}}, "state": "accepted"}));
    // One that is drawn by hand, and an area.
    edit(
        json!({"edit": "draw", "sample": id(1), "class": "dirt", "type": "std.rectangle", "points": [[20.0, 4.0], [30.0, 10.0]]}),
    );
    edit(
        json!({"edit": "draw_mask", "sample": id(1), "class": "print", "path": [[10.0, 20.0], [20.0, 22.0]], "radius": 3.0, "exclusive": false}),
    );
    edit(json!({"edit": "lock_partition", "partition": "test", "locked": true, "reason": "final"}));
    keep(
        "freeze",
        ask(None, json!({"op": "freeze", "message": "first"})),
    );
    keep("overview", ask(None, json!({"op": "overview"})));
    keep("contributions", ask(None, json!({"op": "contributions"})));
    keep(
        "page",
        ask(None, json!({"op": "page", "group_by": "partition"})),
    );
    keep(
        "sample",
        ask(None, json!({"op": "sample", "sample": id(1)})),
    );
    keep(
        "draw",
        ask(None, json!({"op": "draw", "of": "sample", "sample": id(1)})),
    );
    keep(
        "history",
        ask(None, json!({"op": "history", "sample": id(1)})),
    );
    keep(
        "workflow",
        ask(None, json!({"op": "workflow", "path": workflow})),
    );
    keep(
        "assist",
        ask(
            None,
            json!({"op": "assist",
        "workflow": {"path": in_box, "setup": {"inputs": {"image": {"from": "image"}, "box": {"from": "box"}}}},
        "request": {"sample": id(2), "prompts": {"corners": [[22.0, 14.0], [36.0, 28.0]]},
            "rules": [{"output": "mask", "becomes": {"as": "annotations", "class": "print", "type": "std.mask"}}]}}),
        ),
    );
    keep("check", ask(None, json!({"op": "check"})));
    keep("quality", ask(None, json!({"op": "quality"})));
    keep("associations", ask(None, json!({"op": "associations"})));
    keep(
        "agreement",
        ask(
            None,
            json!({"op": "agreement", "first": {"author": "ann"}, "second": {"author": "bob"}}),
        ),
    );
    keep("propose_alike", ask(None, json!({"op": "propose_alike"})));
    keep(
        "duplicates",
        ask(None, json!({"op": "duplicates", "near": {}})),
    );
    keep(
        "explore",
        ask(
            None,
            json!({"op": "explore", "request": {"vectors": {"kind": "picture"}}}),
        ),
    );
    keep(
        "preview_split",
        ask(
            None,
            json!({"op": "preview_split", "method": {"method": "random", "seed": 1}, "reassign": true,
        "shares": [{"partition": "train", "share": 2.0}, {"partition": "validation", "share": 1.0}]}),
        ),
    );
    keep("leakage", ask(None, json!({"op": "leakage"})));
    keep("verify", ask(Some("v0001"), json!({"op": "verify"})));
    keep(
        "compare_versions",
        ask(None, json!({"op": "compare_versions", "from": "v0001"})),
    );
    keep(
        "may_use",
        ask(
            Some("v0001"),
            json!({"op": "may_use", "purpose": "evaluation"}),
        ),
    );
    for (name, threshold) in [("Finder", 100), ("Blinder", 230)] {
        let definition = json!({
            "name": name, "version": "v0001", "objective": "Is dirt found?",
            "predictions": {"from": "workflow", "path": workflow, "outputs": rules,
                "setup": {"variables": {"threshold": threshold}}, "read": {"score": {"output": "count"}}},
            "options": {"confidence": {"resamples": 200, "seed": 1}},
            "gates": [{"metric": "objects.recall", "minimum": 0.9}],
        });
        keep(
            "study",
            ask(
                None,
                json!({"op": "create_study", "definition": definition, "run": true}),
            ),
        );
    }
    keep("studies", ask(None, json!({"op": "studies"})));
    keep("study", ask(None, json!({"op": "study", "study": "e0001"})));
    keep(
        "results",
        ask(None, json!({"op": "results", "study": "e0001"})),
    );
    keep(
        "result",
        ask(
            None,
            json!({"op": "result", "study": "e0001", "sample": id(1)}),
        ),
    );
    keep(
        "result_drawing",
        ask(
            None,
            json!({"op": "draw", "of": "result", "study": "e0001", "sample": id(1)}),
        ),
    );
    keep(
        "thresholds",
        ask(
            None,
            json!({"op": "thresholds", "study": "e0001", "request": {"subject": {"on": "score"}, "costs": {"false_acceptance": 10.0, "false_rejection": 1.0}}}),
        ),
    );
    keep(
        "compare_studies",
        ask(
            None,
            json!({"op": "compare_studies", "first": "e0001", "second": "e0002"}),
        ),
    );
    let mut csv = "part,operator,trial,measured\n".to_owned();
    for part in 1..=5 {
        for (operator, offset) in [("A", 0.0), ("B", 0.02)] {
            for trial in 1..=3 {
                let noise = f64::from((part * 7 + trial * 5) % 4) * 0.01;
                csv += &format!(
                    "{part},{operator},{trial},{}\n",
                    10.0 + f64::from(part) * 0.1 + offset + noise
                );
            }
        }
    }
    keep(
        "analyze_measurements",
        ask(
            None,
            json!({"op": "analyze_measurements", "csv": csv, "quantity": "width", "unit": "mm",
        "analysis": {"gauge": {"factor": "operator", "layout": "crossed", "options": {"tolerance": 1.0}}}}),
        ),
    );
    let mut answers = Value::Object(answers);
    steady(&mut answers, &dir.to_string_lossy().replace('\\', "/"));
    rounded(&mut answers);
    let mut stale = Vec::new();
    check_file("data-answers.json", &json_of(&answers), &mut stale);
    drop(desk);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(stale.is_empty(), "out of date: {stale:?}; see above");
}

/// What is true only on this computer or on this day, in answers about
/// training.
fn steady_training(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match key.as_str() {
                    "peak_memory_mb" | "bytes" | "pictures_mb" if v.is_number() => *v = 1000.into(),
                    "beat" | "started" | "ended" if !v.is_null() => *v = 1_797_000_000.into(),
                    "seconds" | "milliseconds" | "remaining_seconds" | "training_seconds"
                        if v.is_number() =>
                    {
                        *v = 2.into();
                    }
                    "largest" | "difference" => *v = 0.into(),
                    "threads" if v.is_number() => *v = 8.into(),
                    "process" if v.is_number() => *v = 4242.into(),
                    // Named by what is in it, the dataset's identifier too.
                    "folder" if v.as_str().is_some_and(|f| f.starts_with("prepared/")) => {
                        *v = "prepared/0f0f0f0f0f0f0f0f".into();
                    }
                    "host" | "system" => *v = "a computer".into(),
                    _ => steady_training(v),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(steady_training),
        Value::String(s) if s.starts_with("sha256:") || (s.len() == 64 && s.is_ascii()) => {
            *s = format!("sha256:{}", "0f".repeat(32));
        }
        Value::Number(n) if n.is_f64() => {
            // Not every mathematical library ends with the same digit.
            let v = n.as_f64().unwrap();
            *value = format!("{v:.2e}").parse::<f64>().unwrap().into();
        }
        _ => {}
    }
}

/// What the training service answers the Training Studio: two experiments
/// of the example backend, a proven model with a study, and a choice of
/// samples.
#[test]
fn training_fixtures_match_the_service() {
    use ov_data::{RunHost, unwatched};
    use ov_eval::service::Desk;
    use ov_train::service::{Installed, TrainingDesk};
    use serde_json::json;
    let root = training::folder();
    drop(training::dataset(&root.0));
    let (path, by) = (root.0.join("sides"), training::me());
    let desk = Desk::new(training::registry(), RunHost::default());
    let trainer = TrainingDesk::new(Installed::default());
    let ask = |request: Value| {
        let name = request.to_string();
        let request = serde_json::from_value(request).unwrap();
        unwatched(|watch| trainer.ask(&desk, &path, request, &by, watch))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let of_data = |request: Value| {
        let request = serde_json::from_value(request).unwrap();
        unwatched(|watch| desk.ask(&path, None, request, &by, watch)).unwrap()
    };
    let mut answers = serde_json::Map::new();
    let mut keep = |name: &str, answer: Value| {
        answers.insert(name.to_owned(), answer);
    };
    for op in ["backends", "selectors", "tasks"] {
        keep(op, ask(json!({"op": op})));
    }
    keep(
        "environment",
        ask(json!({"op": "environment", "backend": "example.training"})),
    );
    keep(
        "architecture",
        ask(
            json!({"op": "architecture", "backend": "example.training", "architecture": "example.linear"}),
        ),
    );
    let mut definition = ask(json!({"op": "outline", "task": "classification"}));
    keep("outline", definition.clone());
    definition["parameters"]["epochs"] = json!(8);
    definition["picture"] = json!({"width": 10, "height": 8, "fit": "stretch"});
    keep(
        "review",
        ask(json!({"op": "review", "definition": definition, "thorough": true})),
    );
    keep(
        "create",
        ask(json!({"op": "create", "definition": definition})),
    );
    ask(json!({"op": "run", "experiment": "t0001"}));
    let faster = json!([{"path": "parameters.learning_rate", "value": 0.1}]);
    ask(json!({"op": "duplicate", "experiment": "t0001", "changes": faster}));
    ask(json!({"op": "run", "experiment": "t0002"}));
    ask(json!({"op": "export", "experiment": "t0001"}));
    let test = json!({"condition": {"is": "partition", "partition": "test"}});
    ask(json!({"op": "evaluate", "model": "m0001", "query": test}));
    ask(json!({"op": "duplicate", "experiment": "t0001", "changes": []}));
    for op in ["experiments", "models"] {
        keep(op, ask(json!({"op": op})));
    }
    for op in ["experiment", "curves", "configuration"] {
        keep(op, ask(json!({"op": op, "experiment": "t0001"})));
    }
    keep("log", json!(["epoch 1 of 8", "epoch 2 of 8"]));
    keep("model", ask(json!({"op": "model", "model": "m0001"})));
    let both = ["t0001", "t0002"];
    keep(
        "compare",
        ask(json!({"op": "compare", "experiments": both})),
    );
    // Samples nobody has looked at, for the choice of what to look at next.
    let free = json!([
        "s000001", "s000002", "s000003", "s000004", "s000005", "s000006"
    ]);
    for class in ["left", "right"] {
        of_data(json!({"op": "edit", "edit": {
            "edit": "label", "samples": free, "class": class, "present": false}}));
    }
    keep(
        "select",
        ask(json!({"op": "select", "name": "First look", "budget": 3, "seed": 1})),
    );
    keep("selections", ask(json!({"op": "selections"})));
    keep("journey", ask(json!({"op": "journey"})));
    keep("overview", of_data(json!({"op": "overview"})));

    let mut answers = Value::Object(answers);
    steady(&mut answers, &root.0.to_string_lossy().replace('\\', "/"));
    steady_training(&mut answers);
    rounded(&mut answers);
    let mut stale = Vec::new();
    check_file("training-answers.json", &json_of(&answers), &mut stale);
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

/// What differs between two searches for the same thing.
fn steady_search(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match key.as_str() {
                    "seconds" | "beat" | "started" | "ended" | "created" if v.is_number() => {
                        *v = 2.into();
                    }
                    "latency_ms" | "elapsed_seconds" | "process" if v.is_number() => {
                        *v = 2.into();
                    }
                    "started" | "ended" if v.is_string() => *v = "2026-12-12T08:00:00Z".into(),
                    // Lists grow by what the allocator gives.
                    "backing_bytes" if v.as_u64().is_some_and(|b| b < 1000) => *v = 64.into(),
                    "software" | "processor" | "system" | "os" | "host" if v.is_string() => {
                        *v = "a computer".into();
                    }
                    _ => steady_search(v),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(steady_search),
        Value::String(s)
            if s.starts_with("sha256:")
                || (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())) =>
        {
            *s = format!("sha256:{}", "0f".repeat(32));
        }
        Value::String(s) => {
            if let Some(at) = s.find("`ds-") {
                s.replace_range(at + 4..at + 24, "00");
            }
        }
        _ => {}
    }
}

/// What a search for better settings answers: a finished one, whose best
/// settings were chosen.
#[test]
fn optimization_fixtures_match_the_service() {
    use ov_data::{RunHost, unwatched};
    use ov_eval::service::Desk;
    use serde_json::json;
    let root = searching::folder();
    drop(searching::plates(&root.0));
    let (path, by) = (root.0.join("plates"), searching::me());
    let workflow = searching::workflow(&root.0);
    let desk = Desk::new(searching::registry(), RunHost::default());
    let ask = |request: Value| {
        let name = request.to_string();
        let request = serde_json::from_value(request).unwrap();
        unwatched(|watch| ov_optimize::service::ask(&desk, &path, request, &by, watch))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let mut answers = serde_json::Map::new();
    let mut keep = |request: Value| {
        let answer = ask(request.clone());
        answers.insert(request["op"].as_str().unwrap().to_owned(), answer.clone());
        answer
    };
    keep(json!({"op": "strategies"}));
    keep(json!({"op": "adjustable", "path": workflow}));
    keep(json!({"op": "create", "definition": searching::asked(&workflow)}));
    keep(json!({"op": "run", "optimization": "o0001"}));
    keep(json!({"op": "optimizations"}));
    for op in ["optimization", "trials"] {
        keep(json!({"op": op, "optimization": "o0001"}));
    }
    let found = keep(json!({"op": "analyze", "optimization": "o0001"}));
    let best = found["best"][0]["trial"].clone();
    keep(json!({"op": "trial", "optimization": "o0001", "trial": best}));
    keep(json!({"op": "compare_trials", "optimization": "o0001", "first": 1, "second": best}));
    keep(json!({"op": "select", "optimization": "o0001", "trial": best, "reason": "no dust"}));

    let mut answers = Value::Object(answers);
    steady(&mut answers, &root.0.to_string_lossy().replace('\\', "/"));
    steady_search(&mut answers);
    rounded(&mut answers);
    let mut stale = Vec::new();
    check("optimization-answers.json", &json_of(&answers), &mut stale);
    assert!(stale.is_empty(), "out of date: {stale:?}; see above");
}

/// What a profile and a recording of the example say, and a run that failed.
#[test]
fn workbench_fixtures_match_the_operations() {
    use ov_data::unwatched;
    use serde_json::json;
    let root = searching::folder();
    let example = repo("examples/foreground-ratio/foreground_ratio.ovflow.json");
    let failing = root.0.join("divided.ovflow.json");
    std::fs::write(&failing, GUARDED.replace("@b != 0.0", "true")).unwrap();
    let registry = Arc::new(standard_registry());
    let files = ov_workbench::Workbench::new(registry);
    let ask = |request: Value| {
        let name = request.to_string();
        let request = serde_json::from_value(request).unwrap();
        unwatched(|watch| files.ask(request, watch)).unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let kept = root.0.join("run.ovrecording");
    let calibration = repo("examples/calibration");
    // A change that was set aside, run on both sides and looked at again.
    let mut tried = session();
    let part = root.0.join("part.ovflow.json");
    std::fs::copy(&example, &part).unwrap();
    std::fs::copy(
        example.with_file_name("sample.ppm"),
        root.0.join("sample.ppm"),
    )
    .unwrap();
    tried.open(&part).unwrap();
    let path = ov_core::Literal::String("sample.ppm".into());
    tried.update_layout(LayoutUpdate::SetRunInput {
        id: ov_core::InterfaceId::new("image_path").unwrap(),
        value: Some(path),
    });
    let limit =
        json!({"op": "set_binding", "node": "compare", "port": "b", "binding": {"const": 0.1}});
    tried.apply(serde_json::from_value(limit).unwrap()).unwrap();
    let aside = root.0.join("stricter.ovexp.json");
    (ov_session::Experiment::set_aside(&tried, "stricter").save(&aside)).unwrap();
    for side in ["base", "experiment"] {
        ask(json!({"op": "experiment_run", "experiment": aside, "side": side}));
    }
    let mut answers = json!({
        "experiment": ask(json!({"op": "experiment", "experiment": aside})),
        "experiment_compare": ask(json!({"op": "experiment_compare", "experiment": aside, "first": 1, "second": 2})),
        "experiment_promotion": ask(json!({"op": "experiment_promotion", "experiment": aside})),
        "profile": ask(json!({"op": "profile", "workflow": example})),
        "record": ask(json!({"op": "record", "workflow": failing, "to": kept, "values": {"inputs": {"b": 0.0}}})),
        "recording": ask(json!({"op": "recording", "recording": kept})),
        "events": ask(json!({"op": "events", "recording": kept, "query": {"status": "failed"}})),
        "moment": ask(json!({"op": "moment", "recording": kept})),
        "tasks": ask(json!({"op": "tasks", "folder": root.0})),
        "project": ask(json!({"op": "project", "folder": calibration})),
        "usage": ask(json!({"op": "usage", "folder": calibration, "path": "bench.ovcalib.json"})),
        "project_rename": ask(json!({"op": "project_rename", "folder": calibration, "path": "bench.ovcalib.json", "to": "line/bench.ovcalib.json", "preview": true})),
    });
    // The size of a text file depends on how it was checked out.
    for entry in answers["project"]["entries"].as_array_mut().unwrap() {
        entry["bytes"] = json!(1000);
    }
    steady(&mut answers, &root.0.to_string_lossy().replace('\\', "/"));
    steady_search(&mut answers);
    // Shares of a time differ from run to run.
    answers["profile"]["most_work"] = json!([
        {"path": "threshold", "share": 0.6, "on_critical_path": true},
        {"path": "count", "share": 0.3, "on_critical_path": false},
    ]);
    for what in ["parallelism", "speedup_limit"] {
        answers["profile"]["profile"][what] = json!(1.5);
    }
    answers["profile"]["profile"]["threads"] = json!(16);
    answers["profile"]["optimized_build"] = json!(false);
    // So does the order by work, and what the longest way is.
    let nodes = answers["profile"]["profile"]["nodes"]
        .as_array_mut()
        .unwrap();
    nodes.sort_by_key(|n| n["path"].as_str().unwrap().to_owned());
    for node in nodes {
        if node.get("on_critical_path").is_some() {
            node["on_critical_path"] = json!(false);
        }
    }
    let path = ["load", "gray", "threshold", "count"];
    answers["profile"]["profile"]["critical_path"] = path
        .map(|node| json!({"node": node, "duration_ns": 0}))
        .to_vec()
        .into();
    let mut stale = Vec::new();
    check("workbench-answers.json", &json_of(&answers), &mut stale);
    assert!(stale.is_empty(), "out of date: {stale:?}; see above");
}

/// What the Learn view shows: the list, the first tutorial, a node, a code, an
/// example and a demonstration.
#[test]
fn learning_answers_are_up_to_date() {
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_learn::LearnExtension).unwrap();
    let page = |id: &str| {
        let view = ov_session::learn::about(&registry, id).unwrap();
        serde_json::to_value(view).unwrap()
    };
    let pages: std::collections::BTreeMap<&str, serde_json::Value> = [
        "openvision.tutorial.first",
        "openvision.demo.area",
        "openvision.example.part-check",
        "openvision.path.measure",
        "openvision.comparison.defects",
        "openvision.concept.caliper",
        "node:std.image.threshold",
        "node:std.inspect.surface",
        "code:image-not-found",
    ]
    .map(|id| (id, page(id)))
    .into();
    let answers = serde_json::json!({
        "list": ov_session::learn::find(&registry, "", None),
        "nodes": ov_session::learn::find(&registry, "", Some(ov_core::learning::LearningKind::Node)),
        "pages": pages,
    });
    let mut stale = Vec::new();
    check("learning-answers.json", &json_of(&answers), &mut stale);
    assert!(stale.is_empty(), "out of date: {stale:?}; see above");
}
