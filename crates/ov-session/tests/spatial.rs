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
    let overlays = session.literal_overlays(&rectangle, &before, None).unwrap();
    let corner = overlays[0]
        .handles
        .iter()
        .find(|h| h.id == "corner")
        .unwrap();
    assert_eq!((corner.x, corner.y), (12.0, 11.0));

    // A drag: the frontend asks for the moved literal, then applies it as
    // one edit command.
    let moved = session
        .move_handle(&rectangle, &before, "corner", 15.0, 13.0, None)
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
            None,
        )
        .unwrap_err();
    assert!(error.to_string().contains("std.circle"), "{error}");
}

/// The whole of a shape is moved, also of one without a handle for all of it,
/// and a vertex is taken out; neither changes the document by itself.
#[test]
fn a_whole_shape_is_moved_and_a_vertex_taken_out() {
    let (session, _scratch) = open("whole", SHAPES);
    let polygon = ty("std.polygon");
    let corners = |literal: &Literal| -> Vec<[f64; 2]> {
        let value = serde_json::to_value(literal).unwrap();
        value["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| [v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap()])
            .collect()
    };
    let drawn = [[1.0, 1.0], [5.0, 1.0], [5.0, 4.0], [1.0, 4.0]];
    let before = session
        .create_geometry(&polygon, "image", &drawn, None)
        .unwrap();
    let revision = session.revision();

    let moved = session
        .move_shape(&polygon, &before, [2.0, 1.0], [12.0, 0.5], None)
        .unwrap();
    assert_eq!(corners(&moved), drawn.map(|[x, y]| [x + 10.0, y - 0.5]));
    let overlays = session.literal_overlays(&polygon, &moved, None).unwrap();
    assert_eq!(overlays[0].frame, "image", "it keeps its frame");

    let triangle = session.remove_handle(&polygon, &before, "v1").unwrap();
    assert_eq!(corners(&triangle), [drawn[0], drawn[2], drawn[3]]);
    assert!(
        session.remove_handle(&polygon, &triangle, "v0").is_err(),
        "two corners make no polygon"
    );
    assert!(session.remove_handle(&polygon, &before, "v9").is_err());

    // A shape with a handle for all of it moves by that one, exactly.
    let rectangle = ty("std.rectangle");
    let rect = constant(&session, "rect", "value");
    let moved = session
        .move_shape(&rectangle, &rect, [8.0, 9.0], [9.0, 11.0], None)
        .unwrap();
    assert_eq!(number(&moved, &["center", "x"]), 11.0);
    assert_eq!(number(&moved, &["center", "y"]), 12.0);
    assert_eq!(number(&moved, &["width"]), 4.0);
    assert!(
        session
            .move_shape(&rectangle, &rect, [0.0, 0.0], [f64::NAN, 0.0], None)
            .is_err()
    );
    assert!(session.remove_handle(&rectangle, &rect, "corner").is_err());
    assert_eq!(session.revision(), revision, "asking changes nothing");
}

/// A shape drawn over an image is created by the backend from the points
/// of its gesture, then applied as one edit: one revision, one undo step.
#[test]
fn geometry_drawn_over_an_image_is_created_and_applied_as_one_edit() {
    let (mut session, _scratch) = open("create", SHAPES);
    let rectangle = ty("std.rectangle");
    let before = constant(&session, "rect", "value");
    let revision = session.revision();
    let created = session
        .create_geometry(&rectangle, "image", &[[2.0, 3.0], [12.0, 9.0]], None)
        .unwrap();
    assert_eq!(session.revision(), revision, "asking changes nothing");
    assert_eq!(
        (number(&created, &["width"]), number(&created, &["height"])),
        (10.0, 6.0)
    );
    session
        .apply(set("rect", "value", created.clone()))
        .unwrap();
    assert_eq!(session.revision(), revision + 1);
    assert_eq!(constant(&session, "rect", "value"), created);
    session.undo().unwrap();
    assert_eq!(constant(&session, "rect", "value"), before);
    session.redo().unwrap();
    assert_eq!(constant(&session, "rect", "value"), created);

    // A polygon is clicked vertex by vertex; too few clicks are refused,
    // like an extension type without a creation gesture would be.
    let polygon = ty("std.polygon");
    let triangle = session
        .create_geometry(
            &polygon,
            "image",
            &[[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]],
            None,
        )
        .unwrap();
    let Literal::Map(fields) = &triangle else {
        panic!()
    };
    assert!(matches!(&fields["vertices"], Literal::List(v) if v.len() == 3));
    let error = session
        .create_geometry(&polygon, "image", &[[0.0, 0.0]], None)
        .unwrap_err();
    assert_eq!(ov_session::ErrorView::from(&error).kind, "overlay");
    // The example extension's annulus is dragged from its centre.
    let ring = session
        .create_geometry(
            &ty("example.annulus"),
            "image",
            &[[5.0, 5.0], [5.0, 9.0]],
            None,
        )
        .unwrap();
    assert_eq!(number(&ring, &["outer_radius"]), 4.0);
    assert_eq!(number(&ring, &["inner_radius"]), 2.0);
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
        .move_handle(&rotated, &literal, "rotate", 0.0, 3.0, None)
        .unwrap();
    assert!((number(&turned, &["angle", "value"]) - 90.0).abs() < 1e-9);
    assert!((number(&turned, &["width"]) - 6.0).abs() < 1e-9);
    let resized = session
        .move_handle(&rotated, &turned, "corner", -1.0, 5.0, None)
        .unwrap();
    assert!((number(&resized, &["height"]) - 2.0).abs() < 1e-9);

    // Circle: centre and radius, applied to the `center` point input of
    // `std.circle.make` and as a whole circle.
    let center = constant(&session, "circle", "center");
    let moved = session
        .move_handle(&ty("std.point2d"), &center, "point", 7.0, 8.0, None)
        .unwrap();
    session.apply(set("circle", "center", moved)).unwrap();
    assert_eq!(number(&constant(&session, "circle", "center"), &["x"]), 7.0);
    session.undo().unwrap();
    assert_eq!(constant(&session, "circle", "center"), center);
    let circle: Literal =
        serde_json::from_str(r#"{"center": {"x": 0, "y": 0}, "radius": 1}"#).unwrap();
    let grown = session
        .move_handle(&ty("std.circle"), &circle, "radius", 0.0, 4.0, None)
        .unwrap();
    assert_eq!(number(&grown, &["radius"]), 4.0);

    // An extension's shape is edited the same way.
    let ring: Literal = serde_json::from_str(
        r#"{"center": {"x": 0, "y": 0}, "inner_radius": 1, "outer_radius": 3}"#,
    )
    .unwrap();
    let annulus = ty("example.annulus");
    let wider = session
        .move_handle(&annulus, &ring, "outer", 5.0, 0.0, None)
        .unwrap();
    assert_eq!(number(&wider, &["outer_radius"]), 5.0);
    let error = session
        .move_handle(&annulus, &ring, "inner", 9.0, 0.0, None)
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
        .move_handle(&rectangle, &value, "corner", 15.0, 12.0, None)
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

const FIXTURED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Fixtured",
  "inputs": {},
  "variables": {
    "roi": {"name": "ROI", "type": "std.rectangle", "scope": "configuration",
            "value": {"center": {"x": 5, "y": 0, "frame": "part"}, "width": 4, "height": 2}}
  },
  "outputs": {},
  "nodes": {
    "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$PART"}}},
    "other": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$OTHER"}}},
    "mask": {"type": "std.image.threshold", "type_version": 1,
             "inputs": {"image": {"connection": {"node": "load", "port": "image"}}, "threshold": {"const": 128}}},
    "locate": {"type": "std.fixture.locate", "type_version": 1,
               "inputs": {"mask": {"connection": {"node": "mask", "port": "image"}}, "min_area": {"const": 200}}}
  }
}"#;

fn example_image(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/fixtured-inspection")
        .join(name)
        .canonicalize()
        .unwrap()
        .to_str()
        .unwrap()
        .replace('\\', "/")
}

/// A region defined in the part frame is drawn over the camera image
/// through the fixture found in it, and a handle dragged there edits the
/// region in the part frame: the image point is mapped back first.
#[test]
fn a_part_frame_region_is_edited_over_the_image_through_its_fixture() {
    let workflow = FIXTURED
        .replace("$PART", &example_image("rotated.pgm"))
        .replace("$OTHER", &example_image("nominal.pgm"));
    let (mut session, _scratch) = open("fixtured", &workflow);
    let run = session.run().unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    let output = |node: &str| run.node_outputs[&NodeId::new(node).unwrap()].clone();
    let image = output("load")[0].image.clone().unwrap();
    let other = output("other")[0].image.clone().unwrap();
    assert_ne!(image.source, other.source, "two acquisitions");
    // The located fixture is a placement of `part` in `image`, found in
    // the first image.
    let fixture = output("locate")
        .into_iter()
        .find_map(|o| o.placement)
        .expect("the fixture is a placement");
    assert_eq!(
        (fixture.from.as_str(), fixture.to.as_str()),
        ("part", "image")
    );
    assert_eq!(fixture.source, Some(image.source));
    let candidates = session.placements_for(image.handle, "part").unwrap();
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].node.as_str(), "locate");
    assert!(candidates[0].problem.is_none());
    // Over the other image the fixture is listed, and said to be stale.
    let stale = session.placements_for(other.handle, "part").unwrap();
    assert_eq!(stale[0].problem.as_ref().unwrap().code, "stale-fixture");
    // No placement maps `part` into another frame.
    assert!(
        session
            .placements_for(image.handle, "nest")
            .unwrap()
            .is_empty()
    );

    // Overlays of run values in the part frame are drawn over the image
    // through the same placement (`place_overlays`, what the viewer uses
    // for layers of another frame): every point is mapped by the fixture.
    let part_overlays = vec![
        ov_core::Overlay::new("part")
            .with_shape(ov_core::Shape::Point { x: 5.0, y: 0.0 })
            .with_shape(ov_core::Shape::Point { x: -2.0, y: 3.5 }),
    ];
    let placed_run = ov_session::place_overlays(&part_overlays, &fixture).unwrap();
    assert!(placed_run.iter().all(|o| o.frame == "image"));
    for (before, after) in part_overlays.iter().zip(&placed_run) {
        for (a, b) in before.shapes.iter().zip(&after.shapes) {
            if let (ov_core::Shape::Point { x, y }, ov_core::Shape::Point { x: px, y: py }) = (a, b)
            {
                let expected = fixture.apply(*x, *y);
                assert!((px - expected.0).abs() < 1e-9 && (py - expected.1).abs() < 1e-9);
            }
        }
    }

    // Drawn over the image: the centre handle is where the fixture puts
    // (5, 0) of the part.
    let id = ov_core::VariableId::new("roi").unwrap();
    let declared = session.workflow().variables[&id].clone();
    let literal = declared.value.clone().unwrap();
    let rectangle = ty("std.rectangle");
    let placed = session
        .literal_overlays(&rectangle, &literal, Some(&fixture))
        .unwrap();
    assert_eq!(placed[0].frame, "image");
    let center = placed[0].handles.iter().find(|h| h.id == "center").unwrap();
    let expected = fixture.apply(5.0, 0.0);
    assert!((center.x - expected.0).abs() < 1e-9 && (center.y - expected.1).abs() < 1e-9);
    // Dragging the centre to where (8, 1) of the part lies in the image
    // moves the region to (8, 1) in the part frame, which it keeps.
    let (x, y) = fixture.apply(8.0, 1.0);
    let moved = session
        .move_handle(&rectangle, &literal, "center", x, y, Some(&fixture))
        .unwrap();
    assert!((number(&moved, &["center", "x"]) - 8.0).abs() < 1e-9);
    assert!((number(&moved, &["center", "y"]) - 1.0).abs() < 1e-9);
    let Literal::Map(center) = &moved_center(&moved) else {
        panic!()
    };
    assert_eq!(center["frame"], Literal::String("part".into()));
    // Applied as one `set_variable`, undone as one.
    let mut variable = declared.clone();
    variable.value = Some(moved);
    session
        .apply(EditCommand::SetVariable {
            id: id.clone(),
            variable,
        })
        .unwrap();
    session.undo().unwrap();
    assert_eq!(session.workflow().variables[&id], declared);

    // A region dragged over the image is created in the part frame: the
    // corners where the fixture puts (2, -1) and (6, 3) of the part.
    let (ax, ay) = fixture.apply(2.0, -1.0);
    let (bx, by) = fixture.apply(6.0, 3.0);
    let created = session
        .create_geometry(&rectangle, "image", &[[ax, ay], [bx, by]], Some(&fixture))
        .unwrap();
    assert!((number(&created, &["center", "x"]) - 4.0).abs() < 1e-9);
    assert!((number(&created, &["center", "y"]) - 1.0).abs() < 1e-9);
    let Literal::Map(center) = &moved_center(&created) else {
        panic!()
    };
    assert_eq!(center["frame"], Literal::String("part".into()));
    // Points of another image than the placement's are refused.
    assert!(
        session
            .create_geometry(
                &rectangle,
                "other",
                &[[0.0, 0.0], [1.0, 1.0]],
                Some(&fixture)
            )
            .is_err()
    );

    // A shape of another frame is not moved by the fixture.
    let elsewhere: Literal = serde_json::from_str(
        r#"{"center": {"x": 1, "y": 1, "frame": "nest"}, "width": 2, "height": 2}"#,
    )
    .unwrap();
    let error = session
        .literal_overlays(&rectangle, &elsewhere, Some(&fixture))
        .unwrap_err();
    let view = ov_session::ErrorView::from(&error);
    assert_eq!(view.kind, "placement");
    assert_eq!(view.diagnostics[0].code, "frame-mismatch");
    let error = session
        .move_handle(&rectangle, &elsewhere, "center", 1.0, 1.0, Some(&fixture))
        .unwrap_err();
    assert_eq!(
        ov_session::ErrorView::from(&error).diagnostics[0].code,
        "frame-mismatch"
    );
}

fn moved_center(literal: &Literal) -> Literal {
    let Literal::Map(map) = literal else {
        panic!("{literal:?}")
    };
    map["center"].clone()
}

const DRAWN: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Drawn",
  "inputs": {},
  "outputs": {
    "result": { "type": "std.drawing", "source": { "node": "label", "port": "drawing" } }
  },
  "variables": {
    "limit": { "type": "core.float", "scope": "configuration", "value": 3.0 }
  },
  "nodes": {
    "circle": {"type": "std.circle.make", "type_version": 1,
               "inputs": {"center": {"const": {"x": 5, "y": 5}}, "radius": {"const": 2}}},
    "draw": {"type": "std.draw", "type_version": 1,
             "inputs": {"value": {"connection": {"node": "circle", "port": "value"}},
                        "color": {"expression": "if 2.0 <= limit then \"green\" else \"red\""}}},
    "label": {"type": "std.draw.merge", "type_version": 1,
              "inputs": {"values": {"expression": "[$draw.drawing]"},
                         "label": {"const": "radius 2"}}}
  }
}"#;

/// Overlays built in the workflow: a value drawn in a colour chosen by an
/// expression, merged with a label, published, and drawn by any frontend
/// from the run view without code for the drawing.
#[test]
fn drawings_are_styled_by_expressions_and_published() {
    let (mut session, _scratch) = open("drawn", DRAWN);
    let style = |session: &mut Session| {
        let run = session.run().unwrap();
        let output = &run.node_outputs[&NodeId::new("label").unwrap()][0];
        assert_eq!(output.overlays.len(), 1);
        let overlay = &output.overlays[0];
        assert!(matches!(overlay.shapes[0], Shape::Circle { radius, .. } if radius == 2.0));
        assert!(overlay.handles.is_empty());
        overlay.style.clone().unwrap()
    };
    let passed = style(&mut session);
    assert_eq!(passed.color.as_deref(), Some("green"));
    assert_eq!(passed.label.as_deref(), Some("radius 2"));

    // The same workflow with a stricter limit: the colour follows.
    session.update_layout(ov_session::LayoutUpdate::SetRunVariable {
        id: ov_core::VariableId::new("limit").unwrap(),
        value: Some(Literal::Float(1.0)),
    });
    let failed = style(&mut session);
    assert_eq!(failed.color.as_deref(), Some("red"));
    assert_eq!(failed.label.as_deref(), Some("radius 2"));
}

const RING_CHECK: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Ring check",
  "inputs": {}, "outputs": {},
  "nodes": {
    "check": {"type": "example.ring_check.make", "type_version": 1,
              "inputs": {"ring": {"const": {"center": {"x": 5, "y": 5}, "inner_radius": 1, "outer_radius": 3}},
                         "passed": {"const": false}}}
  }
}"#;

/// An extension's own visualisation: the example's ring check declares a
/// composite overlay, drawn through the annulus's overlay in the colour of
/// its result, with no frontend code for it.
#[test]
fn an_extension_type_draws_itself_through_a_composite_overlay() {
    let (mut session, _scratch) = open("ring-check", RING_CHECK);
    let run = session.run().unwrap();
    let output = &run.node_outputs[&NodeId::new("check").unwrap()][0];
    assert!(!output.overlays.is_empty());
    for overlay in &output.overlays {
        let style = overlay.style.as_ref().unwrap();
        assert_eq!(style.color.as_deref(), Some("red"));
        assert_eq!(style.label.as_deref(), Some("fail"));
        assert!(overlay.handles.is_empty());
    }
    assert!(
        output.overlays[0]
            .shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Circle { radius, .. } if *radius == 3.0))
    );
}

/// Two images of different acquisitions in different frames are related
/// through a pose of the run that places one frame in the other, when it
/// was found in the image it maps into; any other pose is refused.
#[test]
fn images_of_different_frames_relate_through_a_pose_found_in_one_of_them() {
    let workflow = FIXTURED
        .replace("$PART", &example_image("rotated.pgm"))
        .replace("$OTHER", &example_image("nominal.pgm"))
        .replace(
            r#"    "locate":"#,
            r#"    "in_part": {"type": "std.image.map_frame", "type_version": 1,
                "inputs": {"image": {"connection": {"node": "other", "port": "image"}},
                           "transform": {"const": {"from": "image", "to": "part", "x": -10, "y": 0, "angle": {"value": 0, "unit": "deg"}, "scale": 1}}}},
    "load_in_part": {"type": "std.image.map_frame", "type_version": 1,
                "inputs": {"image": {"connection": {"node": "load", "port": "image"}},
                           "transform": {"const": {"from": "image", "to": "part", "x": 0, "y": 0, "angle": {"value": 0, "unit": "deg"}, "scale": 1}}}},
    "locate":"#,
        );
    let (mut session, _scratch) = open("placed", &workflow);
    let run = session.run().unwrap();
    assert_eq!(
        run.report.status,
        ov_engine::RunStatus::Completed,
        "{:?}",
        run.report
    );
    let output = |node: &str| run.node_outputs[&NodeId::new(node).unwrap()].clone();
    let image = output("load")[0].image.clone().unwrap();
    let part = output("in_part")[0].image.clone().unwrap();
    let other = output("other")[0].image.clone().unwrap();
    let load_in_part = output("load_in_part")[0].image.clone().unwrap();
    let fixture = output("locate")
        .into_iter()
        .find_map(|o| o.placement)
        .unwrap();

    // `part` (frame part, the other acquisition) → `image` (frame image):
    // through the fixture found in `image`, exactly.
    let relation = session.relate_images(part.handle, image.handle).unwrap();
    assert_eq!(
        relation.kind,
        ov_session::RelationKind::Placed,
        "{relation:?}"
    );
    let via = relation.via.clone().unwrap();
    assert_eq!((via.node.as_str(), via.index), ("locate", None));
    let map = relation.a_to_b.unwrap();
    // Pixel (x, y) of `part` is (x - 10, y) in the part frame (the map
    // moved it by -10), then placed by the fixture.
    let (px, py) = fixture.apply(3.0 - 10.0, 4.0);
    let (mx, my) = map.apply(3.0, 4.0);
    assert!(
        (mx - px).abs() < 1e-9 && (my - py).abs() < 1e-9,
        "({mx}, {my}) ≠ ({px}, {py})"
    );
    // The other way round it is the inverse.
    let back = session.relate_images(image.handle, part.handle).unwrap();
    let (x, y) = back.a_to_b.unwrap().apply(mx, my);
    assert!((x - 3.0).abs() < 1e-9 && (y - 4.0).abs() < 1e-9);
    assert!(
        !back.view.unwrap().exact || fixture.angle.abs() < 1e-12,
        "a turned pose is approximate in views"
    );

    // Chosen explicitly, the same; a pose that is not there, or not
    // between these images, relates nothing.
    let chosen = session
        .relate_images_through(
            part.handle,
            image.handle,
            &NodeId::new("locate").unwrap(),
            &ov_core::PortId::new("fixture").unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(chosen.a_to_b, Some(map));
    let missing = session
        .relate_images_through(
            part.handle,
            image.handle,
            &NodeId::new("locate").unwrap(),
            &ov_core::PortId::new("nothing").unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(missing.problem.unwrap().code, "unknown-placement");

    // The fixture was found in `image`, not in `other`: relating `part`
    // with `other` (frame image too) through it would claim a pose that
    // was never measured there.
    let stale = session
        .relate_images(load_in_part.handle, other.handle)
        .unwrap();
    assert_eq!(stale.kind, ov_session::RelationKind::Unrelated);
    assert_eq!(stale.problem.unwrap().code, "no-frame-relationship");
    assert_eq!(
        stale.candidates[0].problem.as_ref().unwrap().code,
        "stale-fixture"
    );
    let forced = session
        .relate_images_through(
            load_in_part.handle,
            other.handle,
            &NodeId::new("locate").unwrap(),
            &ov_core::PortId::new("fixture").unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(forced.problem.unwrap().code, "stale-fixture");
    // Same frame, different acquisitions: no pose between frames applies.
    let same = session.relate_images(image.handle, other.handle).unwrap();
    assert_eq!(same.problem.unwrap().code, "images-not-registered");
}

/// What was measured can be used as a value: of the types that draw exactly
/// that shape, and of no other.
#[test]
fn a_measured_shape_is_a_value_of_the_types_that_draw_it() {
    use ov_session::MeasureShape;
    let workflow = r#"{
      "format": "openvision.workflow", "format_version": 3, "name": "One picture", "inputs": {}, "outputs": {},
      "nodes": {"load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$IMAGE"}}}}
    }"#;
    let (mut session, _scratch) = open("shape-values", workflow);
    let run = session.run().unwrap();
    let image = run.node_outputs[&NodeId::new("load").unwrap()][0]
        .image
        .clone();
    let handle = image.unwrap().handle;
    let revision = session.revision();
    let types = |shape: &MeasureShape| -> Vec<String> {
        let values = session.shape_values(handle, shape).unwrap();
        for v in &values {
            let ty = Type::from(v.ty.clone());
            let [overlay] = &session.literal_overlays(&ty, &v.value, None).unwrap()[..] else {
                panic!("one overlay");
            };
            assert_eq!(overlay.frame, "image");
        }
        values.iter().map(|v| v.ty.to_string()).collect()
    };
    let circle = types(&MeasureShape::Circle {
        center: [3.0, 2.0],
        radius: 1.5,
    });
    assert_eq!(circle, ["std.circle"]);
    let rectangle = types(&MeasureShape::Rectangle {
        x: 1.0,
        y: 1.0,
        width: 3.0,
        height: 2.0,
    });
    // The corners of a rectangle are a polygon; a circle is none.
    assert_eq!(
        rectangle,
        ["std.polygon", "std.rectangle", "std.rotated_rectangle"]
    );
    let segment = types(&MeasureShape::Segment {
        from: [0.0, 1.0],
        to: [3.0, 1.0],
    });
    assert!(segment.contains(&"std.segment2d".to_owned()), "{segment:?}");
    assert!(!segment.contains(&"std.rectangle".to_owned()));
    // An angle is no place.
    assert!(
        types(&MeasureShape::Angle {
            vertex: [0.0, 0.0],
            from: [1.0, 0.0],
            to: [0.0, 1.0],
        })
        .is_empty()
    );
    assert_eq!(session.revision(), revision, "asking changes nothing");
}

const CROPPED: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Cropped", "inputs": {}, "outputs": {},
  "nodes": {
    "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "$IMAGE"}}},
    "crop": {"type": "std.image.crop", "type_version": 1, "inputs": {
      "image": {"connection": {"node": "load", "port": "image"}},
      "rectangle": {"const": {"center": {"x": 2.5, "y": 1.5, "frame": "image"}, "width": 3, "height": 3}}}}
  }
}"#;

/// What is drawn on a crop is in the frame of the crop, and so on the
/// picture it was cut from where it was seen, not at the same numbers.
#[test]
fn a_shape_is_carried_by_what_pictures_show_not_by_their_size() {
    use ov_session::{Assumption, MeasureShape, PictureSpace, RelationKind};
    let (mut session, _scratch) = open("carried", CROPPED);
    let at = |node: &str, port: &str| (NodeId::new(node).unwrap(), PortId::new(port).unwrap());
    let (crop, rectangle) = at("crop", "rectangle");
    let into = (&crop, &rectangle);
    let drawn = MeasureShape::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 2.0,
        height: 1.0,
    };
    let rectangle_on = |session: &Session, handle| {
        let values = session.shape_values(handle, &drawn).unwrap();
        values
            .into_iter()
            .find(|v| v.ty.as_str() == "std.rectangle")
            .unwrap()
    };
    let centre = |shape: &ov_session::ShapeValue| {
        let value = serde_json::to_value(&shape.value).unwrap();
        (
            value["center"]["x"].as_f64().unwrap(),
            value["center"]["y"].as_f64().unwrap(),
        )
    };
    let image_of = |session: &Session, node: &str| {
        let run = session.last_run().unwrap();
        run.node_outputs[&NodeId::new(node).unwrap()][0]
            .image
            .clone()
            .unwrap()
    };

    session.run().unwrap();
    let (whole, cut) = (image_of(&session, "load"), image_of(&session, "crop"));
    assert_eq!((cut.origin_x, cut.origin_y), (1.0, 0.0));
    let on_cut = rectangle_on(&session, cut.handle);
    assert_eq!(centre(&on_cut), (2.0, 0.5), "one pixel further right");
    let carry = session
        .place_shape(None, into, &on_cut, &PictureSpace::from(&cut), None)
        .unwrap();
    assert_eq!(carry.relation, RelationKind::SameAcquisition);
    assert_eq!(carry.shape.as_ref(), Some(&on_cut));
    assert!(!carry.moved && carry.problem.is_none());

    // A picture of the same size that shows something else.
    let on_whole = rectangle_on(&session, whole.handle);
    let mut other = PictureSpace::from(&whole);
    other.source += 1;
    let place = |from: &PictureSpace, assume| {
        session
            .place_shape(None, into, &on_whole, from, assume)
            .unwrap()
    };
    let unknown = place(&other, None);
    assert_eq!(unknown.shape, None);
    assert_eq!(unknown.problem.unwrap().code, "images-not-registered");
    assert_eq!(unknown.choices, [Assumption::SamePixels]);
    let assumed = place(&other, Some(Assumption::SamePixels));
    assert_eq!(assumed.assumed, Some(Assumption::SamePixels));
    assert_eq!(assumed.shape.as_ref(), Some(&on_whole));
    assert!(assumed.problem.is_some(), "it stays unknown");
    // Twice the resolution: only as the whole picture, and then half as big.
    let mut finer = other.clone();
    (finer.width, finer.height) = (whole.width * 2, whole.height * 2);
    assert_eq!(place(&finer, None).choices, [Assumption::WholePicture]);
    assert_eq!(place(&finer, Some(Assumption::SamePixels)).shape, None);
    let scaled = place(&finer, Some(Assumption::WholePicture));
    assert!(scaled.moved);
    assert_eq!(centre(scaled.shape.as_ref().unwrap()), (0.5, 0.25));
    // Other proportions: nothing can be assumed.
    finer.height += whole.height;
    let refused = place(&finer, Some(Assumption::WholePicture));
    assert!(refused.shape.is_none() && refused.choices.is_empty());
    // A frame of another run that is only called the same is not the same.
    let mut named = other.clone();
    named.frame = "part".into();
    let refused = ov_session::carry_shape(session.registry(), &on_whole, &named, &other, None);
    assert_eq!(refused.problem.unwrap().code, "shape-in-another-frame");

    // Before a run there is nothing to compare with.
    let (fresh, _scratch) = open("carried-fresh", CROPPED);
    let from = PictureSpace::from(&whole);
    let place = |assume| {
        fresh
            .place_shape(None, into, &on_whole, &from, assume)
            .unwrap()
    };
    let unknown = place(None);
    assert_eq!(unknown.problem.unwrap().code, "no-picture-to-compare");
    assert_eq!(unknown.choices, [Assumption::SameFrame]);
    assert_eq!(
        place(Some(Assumption::SameFrame)).shape.as_ref(),
        Some(&on_whole)
    );
}
