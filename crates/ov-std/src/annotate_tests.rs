#![allow(clippy::unwrap_used, clippy::expect_used)]
use ov_core::data::{Geometry, Shapes, plane_map};
use ov_core::{ImageSpatial, Registry};

use super::*;
use crate::test_support::{output as out, registry, run_node};

fn geometry(ty: &str, json: &str) -> Geometry {
    Geometry {
        ty: TypeId::new(ty).unwrap(),
        value: serde_json::from_str(json).unwrap(),
    }
}

fn mapped(registry: &Registry, g: &Geometry, h: [f64; 9]) -> Geometry {
    Shapes::new(registry)
        .mapped(g, &plane_map(h).unwrap(), Some((200, 100)))
        .unwrap()
}

/// A turn by `degrees` with a scale, then a shift.
fn turn(degrees: f64, scale: f64, x: f64, y: f64) -> [f64; 9] {
    let (s, c) = degrees.to_radians().sin_cos();
    let (s, c) = (s * scale, c * scale);
    [c, -s, x, s, c, y, 0.0, 0.0, 1.0]
}

const PERSPECTIVE: [f64; 9] = [1.0, 0.1, 3.0, 0.0, 1.1, 2.0, 0.001, 0.0005, 1.0];
const BOX: &str = r#"{"center": {"x": 50, "y": 40}, "width": 20, "height": 10}"#;
const DISC: &str = r#"{"center": {"x": 50, "y": 40}, "radius": 8}"#;

#[test]
fn shapes_keep_their_type_or_become_more_general() {
    let registry = registry();
    let rectangle = geometry("std.rectangle", BOX);
    let kind = |g: &Geometry, h| mapped(&registry, g, h).ty.as_str().to_owned();
    assert_eq!(kind(&rectangle, turn(0.0, 2.0, 5.0, 6.0)), "std.rectangle");
    assert_eq!(
        kind(&rectangle, turn(30.0, 1.0, 60.0, 0.0)),
        "std.rotated_rectangle"
    );
    assert_eq!(kind(&rectangle, PERSPECTIVE), "std.polygon");
    // Scaled by axis: still upright.
    let stretched = [2.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0];
    assert_eq!(kind(&rectangle, stretched), "std.rectangle");
    // A quarter turn exchanges the sides.
    let quarter = mapped(&registry, &rectangle, turn(90.0, 1.0, 100.0, 0.0));
    let found = Shapes::new(&registry).bounds(&quarter).unwrap();
    for (found, expected) in found.into_iter().zip([55.0, 40.0, 65.0, 60.0]) {
        assert!((found - expected).abs() < 1e-9, "{found} {expected}");
    }
    assert_eq!(quarter.ty.as_str(), "std.rectangle");
    let circle = geometry("std.circle", DISC);
    assert_eq!(kind(&circle, turn(30.0, 1.5, 9.0, 0.0)), "std.circle");
    assert_eq!(kind(&circle, PERSPECTIVE), "std.ellipse");
}

#[test]
fn a_pose_turns_with_the_image_but_has_no_perspective() {
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let pose = geometry(
        "std.transform2d",
        r#"{"from": "part", "to": "image", "x": 3, "y": 4, "angle": {"value": 10, "unit": "deg"}}"#,
    );
    let turned = shapes
        .value(&mapped(&registry, &pose, turn(30.0, 2.0, 0.0, 0.0)))
        .unwrap();
    let turned = Tf::read(&turned).unwrap();
    assert!((turned.theta.to_degrees() - 40.0).abs() < 1e-9);
    assert!((turned.scale - 2.0).abs() < 1e-9);
    let map = plane_map(PERSPECTIVE).unwrap();
    assert!(shapes.mapped(&pose, &map, None).is_err());
    let drawn = registry
        .create_value(
            &TypeId::from_static("std.transform2d"),
            "image",
            &[[10.0, 10.0], [10.0, 30.0]],
        )
        .unwrap();
    assert!((Tf::read(&drawn).unwrap().theta.to_degrees() - 90.0).abs() < 1e-9);
    let moved = registry.move_handle(&drawn, "axis", 5.0, 10.0).unwrap();
    assert!((Tf::read(&moved).unwrap().theta.to_degrees() - 180.0).abs() < 1e-9);
}

#[test]
fn a_mapped_shape_covers_the_mapped_pixels() {
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let map = plane_map(turn(20.0, 1.3, 20.0, -10.0)).unwrap();
    for g in [
        geometry(
            "std.rectangle",
            r#"{"center": {"x": 50, "y": 40}, "width": 30, "height": 14}"#,
        ),
        geometry(
            "std.polygon",
            r#"{"vertices": [{"x": 30, "y": 20}, {"x": 70, "y": 25}, {"x": 50, "y": 45}]}"#,
        ),
        geometry(
            "std.circle",
            r#"{"center": {"x": 50, "y": 40}, "radius": 12}"#,
        ),
        geometry(
            "std.ellipse",
            r#"{"center": {"x": 50, "y": 40}, "semi_major": 15, "semi_minor": 8, "angle": {"value": 25, "unit": "deg"}}"#,
        ),
    ] {
        let exact = shapes.mapped(&g, &map, None).unwrap();
        let exact = shapes.mask(&exact, 200, 100).unwrap();
        let pixels = shapes
            .painted(&MASK, "image", &shapes.mask(&g, 200, 100).unwrap())
            .unwrap();
        let moved = shapes.mapped(&pixels, &map, Some((200, 100))).unwrap();
        let moved = shapes.mask(&moved, 200, 100).unwrap();
        // Pixels of the edge differ, nothing else.
        let iou = moved.iou(&exact).unwrap().unwrap();
        assert!(iou > 0.9, "{} {iou}", g.ty);
    }
}

#[test]
fn a_mask_survives_storage_and_lies_where_its_image_did() {
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let mut data = vec![0u8; 12];
    data[5] = 255;
    data[6] = 9;
    let gray = |w, h, data| Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap();
    let crop = gray(4, 3, data).with_spatial(ImageSpatial::at("image", 100.0, 50.0));
    let outputs = run_node("std.mask.from_image", &[("image", Value::Image(crop))]).unwrap();
    let value = out(&outputs, "mask");
    let g = shapes.geometry(&value).unwrap();
    let mask = shapes.mask(&g, 200, 100).unwrap();
    assert_eq!((mask.area(), mask.bounds()), (2, Some([101, 51, 103, 52])));
    assert_eq!(shapes.bounds(&g).unwrap(), [101.0, 51.0, 103.0, 52.0]);
    // Back to pixels.
    let whole = gray(200, 100, vec![0; 20_000]);
    let outputs = run_node(
        "std.mask.to_image",
        &[("mask", value), ("image", Value::Image(whole))],
    )
    .unwrap();
    let Value::Image(image) = out(&outputs, "image") else {
        panic!()
    };
    assert_eq!(Mask::from_image(&image).unwrap(), mask);
    let shifted = gray(1, 1, vec![1]).with_spatial(ImageSpatial::at("image", 0.5, 0.0));
    let error = run_node("std.mask.from_image", &[("image", Value::Image(shifted))]);
    assert_eq!(error.unwrap_err().code.as_deref(), Some("mask-not-aligned"));
}

#[test]
fn paths_and_landmarks_are_drawn_moved_and_reduced() {
    let registry = registry();
    let path = registry
        .create_value(&POLYLINE, "image", &[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]])
        .unwrap();
    let path = registry.move_handle(&path, "e0", 4.0, 1.0).unwrap();
    assert_eq!(points(&path).unwrap().len(), 4);
    let path = registry.remove_handle(&path, "v0").unwrap();
    let path = registry.remove_handle(&path, "v0").unwrap();
    assert!(registry.remove_handle(&path, "v0").is_err());
    let marks = registry
        .create_value(&LANDMARKS, "image", &[[1.0, 2.0], [150.0, 4.0]])
        .unwrap();
    let moved = registry.move_handle(&marks, "v1", 190.0, 8.0).unwrap();
    let shapes = Shapes::new(&registry);
    // Shifted right by 20: the second one leaves a 200 pixel wide image.
    let shifted = mapped(
        &registry,
        &shapes.geometry(&moved).unwrap(),
        turn(0.0, 1.0, 20.0, 0.0),
    );
    let (_, marks) = landmarks(&shapes.value(&shifted).unwrap()).unwrap();
    assert_eq!((marks[0].at.x, &marks[0].visibility), (21.0, &VISIBLE));
    assert_eq!(marks[1].visibility, MISSING);
    let twice = geometry(
        "std.landmarks",
        r#"{"points": [{"name": "a", "position": {"x": 1, "y": 1}},
            {"name": "a", "position": {"x": 2, "y": 1}}]}"#,
    );
    assert!(shapes.value(&twice).unwrap_err().contains("twice"));
}

#[test]
fn an_ellipse_is_drawn_in_a_box_and_its_axes_exchange() {
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let drawn = registry
        .create_value(&ELLIPSE, "image", &[[10.0, 10.0], [20.0, 50.0]])
        .unwrap();
    let bounds = |v: &Value| shapes.bounds(&shapes.geometry(v).unwrap()).unwrap();
    for (found, expected) in bounds(&drawn).into_iter().zip([10.0, 10.0, 20.0, 50.0]) {
        assert!((found - expected).abs() < 0.1, "{found} {expected}");
    }
    // The minor axis is pulled to 30, past the major one of 20.
    let wide = registry.move_handle(&drawn, "minor", 45.0, 30.0).unwrap();
    for (found, expected) in bounds(&wide).into_iter().zip([-15.0, 10.0, 45.0, 50.0]) {
        assert!((found - expected).abs() < 0.1, "{found} {expected}");
    }
}

#[test]
fn visible_shares_are_of_the_area() {
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let half = geometry(
        "std.rectangle",
        r#"{"center": {"x": 0, "y": 20}, "width": 20, "height": 10}"#,
    );
    assert!((shapes.visible(&half, 200, 100).unwrap() - 0.5).abs() < 1e-9);
    let outside = geometry(
        "std.circle",
        r#"{"center": {"x": -50, "y": 20}, "radius": 5}"#,
    );
    assert_eq!(shapes.visible(&outside, 200, 100).unwrap(), 0.0);
}
