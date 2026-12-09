//! Overlays and handle editing through the session, as the desktop uses
//! them: overlays of run values (also inside subgraph runs), and handles of
//! constants moved into new literals that are applied as edit commands.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_core::{Literal, NodeId, PortId, Registry, Shape, Type, TypeId};
use ov_engine::Binding;
use ov_session::{EditCommand, Session};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    Session::new(Arc::new(registry))
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ov-session-spatial-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sample_image() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/foreground-ratio/sample.ppm")
        .canonicalize()
        .unwrap()
        .to_str()
        .unwrap()
        .replace('\\', "/")
}

fn open(test: &str, workflow: &str) -> (Session, Scratch) {
    let scratch = Scratch::new(test);
    let path = scratch.0.join("w.ovflow.json");
    std::fs::write(&path, workflow.replace("$IMAGE", &sample_image())).unwrap();
    let mut session = session();
    session.open(&path).unwrap();
    (session, scratch)
}

const SHAPES: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Shapes",
  "inputs": {}, "outputs": {},
  "nodes": {
    "rect": {"type": "std.rectangle.fields", "type_version": 1,
             "inputs": {"value": {"const": {"center": {"x": 10, "y": 10}, "width": 4, "height": 2}}}},
    "turned": {"type": "std.rotated_rectangle.make", "type_version": 1,
               "inputs": {"center": {"const": {"x": 0, "y": 0}}, "width": {"const": 4},
                          "height": {"const": 2}, "angle": {"const": {"value": 0, "unit": "deg"}}}},
    "circle": {"type": "std.circle.make", "type_version": 1,
               "inputs": {"center": {"const": {"x": 5, "y": 5}}, "radius": {"const": 2}}}
  }
}"#;

fn constant(session: &Session, node: &str, port: &str) -> Literal {
    let instance = &session.workflow().nodes[&NodeId::new(node).unwrap()];
    match instance.inputs.get(&PortId::new(port).unwrap()) {
        Some(Binding::Const(literal)) => literal.clone(),
        other => panic!("{node}.{port} is {other:?}"),
    }
}

fn set(node: &str, port: &str, literal: Literal) -> EditCommand {
    EditCommand::SetBinding {
        node: NodeId::new(node).unwrap(),
        port: PortId::new(port).unwrap(),
        binding: Some(Binding::Const(literal)),
    }
}

fn ty(id: &'static str) -> Type {
    Type::from(TypeId::from_static(id))
}

fn number(literal: &Literal, path: &[&str]) -> f64 {
    let mut at = literal;
    for part in path {
        let Literal::Map(map) = at else {
            panic!("{at:?}")
        };
        at = &map[*part];
    }
    match at {
        Literal::Float(v) => *v,
        Literal::Int(v) => *v as f64,
        other => panic!("{other:?}"),
    }
}

#[test]
fn rectangles_are_edited_by_handles_with_undo_and_redo() {
    let (mut session, _scratch) = open("rect", SHAPES);
    let rectangle = ty("std.rectangle");
    let before = constant(&session, "rect", "value");
    let overlays = session.literal_overlays(&rectangle, &before).unwrap();
    let corner = overlays[0]
        .handles
        .iter()
        .find(|h| h.id == "corner")
        .unwrap();
    assert_eq!((corner.x, corner.y), (12.0, 11.0));

    // A drag: the frontend asks for the moved literal, then applies it as
    // one edit command.
    let moved = session
        .move_handle(&rectangle, &before, "corner", 15.0, 13.0)
        .unwrap();
    assert_eq!(
        (number(&moved, &["width"]), number(&moved, &["height"])),
        (10.0, 6.0)
    );
    assert_eq!(
        constant(&session, "rect", "value"),
        before,
        "asking changes nothing"
    );
    let revision = session.revision();
    session.apply(set("rect", "value", moved.clone())).unwrap();
    assert_eq!(constant(&session, "rect", "value"), moved);
    assert_eq!(session.revision(), revision + 1);
    // The run sees the edited rectangle.
    let run = session.run().unwrap();
    let width = run.node_outputs[&NodeId::new("rect").unwrap()]
        .iter()
        .find(|o| o.port.as_str() == "width")
        .unwrap();
    assert_eq!(
        serde_json::to_value(&width.value).unwrap(),
        serde_json::json!(10.0)
    );
    session.undo().unwrap();
    assert_eq!(constant(&session, "rect", "value"), before);
    session.redo().unwrap();
    assert_eq!(constant(&session, "rect", "value"), moved);

    // A literal that is not of the type is refused with a reason (an
    // invariant broken by a move is refused too: see the annulus below).
    let error = session
        .move_handle(
            &ty("std.circle"),
            &constant(&session, "circle", "center"),
            "radius",
            1.0,
            1.0,
        )
        .unwrap_err();
    assert!(error.to_string().contains("std.circle"), "{error}");
}

#[test]
fn rotated_rectangles_and_circles_are_edited_by_handles() {
    let (mut session, _scratch) = open("rotated", SHAPES);
    // A rotated rectangle given field by field is edited through the run
    // value's overlay; its handles tell where to drag.
    let run = session.run().unwrap();
    let turned = &run.node_outputs[&NodeId::new("turned").unwrap()][0];
    let rotate = turned.overlays[0]
        .handles
        .iter()
        .find(|h| h.id == "rotate")
        .unwrap();
    assert_eq!((rotate.x, rotate.y), (2.0, 0.0));

    // A whole rotated rectangle constant.
    let literal: Literal = serde_json::from_str(
        r#"{"center": {"x": 0, "y": 0}, "width": 4, "height": 2, "angle": {"value": 0, "unit": "deg"}}"#,
    )
    .unwrap();
    let rotated = ty("std.rotated_rectangle");
    let turned = session
        .move_handle(&rotated, &literal, "rotate", 0.0, 3.0)
        .unwrap();
    assert!((number(&turned, &["angle", "value"]) - 90.0).abs() < 1e-9);
    assert!((number(&turned, &["width"]) - 6.0).abs() < 1e-9);
    let resized = session
        .move_handle(&rotated, &turned, "corner", -1.0, 5.0)
        .unwrap();
    assert!((number(&resized, &["height"]) - 2.0).abs() < 1e-9);

    // Circle: centre and radius, applied to the `center` point input of
    // `std.circle.make` and as a whole circle.
    let center = constant(&session, "circle", "center");
    let moved = session
        .move_handle(&ty("std.point2d"), &center, "point", 7.0, 8.0)
        .unwrap();
    session.apply(set("circle", "center", moved)).unwrap();
    assert_eq!(number(&constant(&session, "circle", "center"), &["x"]), 7.0);
    session.undo().unwrap();
    assert_eq!(constant(&session, "circle", "center"), center);
    let circle: Literal =
        serde_json::from_str(r#"{"center": {"x": 0, "y": 0}, "radius": 1}"#).unwrap();
    let grown = session
        .move_handle(&ty("std.circle"), &circle, "radius", 0.0, 4.0)
        .unwrap();
    assert_eq!(number(&grown, &["radius"]), 4.0);

    // An extension's shape is edited the same way.
    let ring: Literal = serde_json::from_str(
        r#"{"center": {"x": 0, "y": 0}, "inner_radius": 1, "outer_radius": 3}"#,
    )
    .unwrap();
    let annulus = ty("example.annulus");
    let wider = session
        .move_handle(&annulus, &ring, "outer", 5.0, 0.0)
        .unwrap();
    assert_eq!(number(&wider, &["outer_radius"]), 5.0);
    let error = session
        .move_handle(&annulus, &ring, "inner", 9.0, 0.0)
        .unwrap_err();
    assert!(
        error.to_string().contains("inner radius < outer radius"),
        "{error}"
    );
}

const NESTED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Nested",
  "inputs": {}, "outputs": {
    "ring": {"type": "std.circle", "source": {"node": "call", "port": "ring"}}
  },
  "subgraphs": {"inspect": {
    "inputs": {},
    "outputs": {"ring": {"type": "std.circle", "source": {"node": "ring", "port": "value"}}},
    "nodes": {
      "load": {"type": "std.image.load", "type_version": 1,
               "inputs": {"path": {"const": "$IMAGE"}, "frame": {"const": "camera"}}},
      "ring": {"type": "std.circle.make", "type_version": 1,
               "inputs": {"center": {"const": {"x": 3, "y": 4, "frame": "camera"}}, "radius": {"const": 2}}}
    }
  }},
  "nodes": {"call": {"call": "inspect", "inputs": {}}}
}"#;

#[test]
fn images_and_overlays_of_subgraph_runs_are_available() {
    let (mut session, _scratch) = open("nested", NESTED);
    let run = session.run().unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    // The path follows `NodeReport::nested`: node, run index, node.
    let load = &run.nested_outputs["call/0/load"];
    let image = load[0].image.as_ref().expect("an image handle");
    assert_eq!(image.frame, "camera");
    let pixels = session.image(image.handle).unwrap();
    assert_eq!(pixels.frame(), "camera");
    let bounds = &run.nested_outputs["call/0/ring"][0].overlays;
    assert_eq!(bounds[0].frame, "camera");
    assert_eq!(
        bounds[0].shapes[0],
        Shape::Circle {
            x: 3.0,
            y: 4.0,
            radius: 2.0
        }
    );
    // The top-level output carries the same overlay.
    let call = &run.node_outputs[&NodeId::new("call").unwrap()][0];
    assert_eq!(call.overlays, *bounds);
    // Serialized for the frontend; values never appear in the report.
    let json = serde_json::to_value(&run).unwrap();
    assert!(json["nested_outputs"]["call/0/load"][0]["image"]["handle"].is_number());
    assert!(json["report"].to_string().find("\"values\"").is_none());
}

const REGION_VARIABLE: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Region variable",
  "inputs": {},
  "variables": {
    "roi": {"name": "Region", "type": "std.rectangle", "scope": "configuration",
            "value": {"center": {"x": 10, "y": 10}, "width": 4, "height": 2}}
  },
  "outputs": {"width": {"type": "core.float", "source": {"node": "rect", "port": "width"}}},
  "nodes": {
    "rect": {"type": "std.rectangle.fields", "type_version": 1,
             "inputs": {"value": {"variable": "roi"}}}
  }
}"#;

/// The value of a variable is edited by its handles like a constant: the
/// moved literal replaces the declared value with one `set_variable`.
#[test]
fn a_region_variable_is_edited_by_handles_with_undo() {
    let (mut session, _scratch) = open("variable", REGION_VARIABLE);
    let id = ov_core::VariableId::new("roi").unwrap();
    let declared = session.workflow().variables[&id].clone();
    let rectangle = Type::from(TypeId::from_static("std.rectangle"));
    let value = declared.value.clone().unwrap();
    let moved = session
        .move_handle(&rectangle, &value, "corner", 15.0, 12.0)
        .unwrap();
    let mut variable = declared.clone();
    variable.value = Some(moved.clone());
    session
        .apply(EditCommand::SetVariable {
            id: id.clone(),
            variable,
        })
        .unwrap();
    assert_eq!(session.workflow().variables[&id].value, Some(moved));
    let run = serde_json::to_value(session.run().unwrap().report).unwrap();
    assert_eq!(run["outputs"]["width"]["value"], 10.0);
    session.undo().unwrap();
    assert_eq!(session.workflow().variables[&id], declared);
}
