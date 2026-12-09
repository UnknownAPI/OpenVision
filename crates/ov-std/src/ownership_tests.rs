//! Image ownership across the spatial nodes: images are immutable and
//! shared, so a node never changes its input, an output that only changes
//! where the pixels are shares them, and an output with new pixels keeps
//! the acquisition it was derived from.

use ov_core::{Image, Literal, PixelFormat, Registry, Type, TypeId, Value};

use crate::StdExtension;
use crate::fixtures::tests::part_image;
use crate::test_support::{output, run_node};

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&StdExtension).unwrap();
    registry
}

fn literal(registry: &Registry, ty: &'static str, json: &str) -> Value {
    let literal: Literal = serde_json::from_str(json).unwrap();
    registry
        .value_from_literal(&literal, &Type::from(TypeId::from_static(ty)))
        .unwrap()
}

/// What the test keeps of an image to see that nothing changed it.
struct Snapshot {
    image: Image,
    bytes: Vec<u8>,
    frame: String,
    origin: (f64, f64),
    source: u64,
}

impl Snapshot {
    fn of(image: &Image) -> Self {
        let spatial = image.spatial();
        Snapshot {
            image: image.clone(),
            bytes: image.data().to_vec(),
            frame: image.frame().to_owned(),
            origin: (spatial.origin_x, spatial.origin_y),
            source: image.source(),
        }
    }

    fn unchanged(&self, image: &Image, node: &str) {
        assert!(
            image.shares_buffer_with(&self.image),
            "{node}: input replaced"
        );
        assert_eq!(
            image.data(),
            &self.bytes[..],
            "{node}: input pixels changed"
        );
        assert_eq!(image.frame(), self.frame, "{node}: input frame changed");
        let spatial = image.spatial();
        assert_eq!(
            (spatial.origin_x, spatial.origin_y),
            self.origin,
            "{node}: input origin changed"
        );
        assert_eq!(image.source(), self.source, "{node}: input source changed");
    }
}

/// The inputs of one node run.
type Inputs = Vec<(&'static str, Value)>;

fn image_out(outputs: &[(ov_core::PortId, Value)], port: &str) -> Image {
    match output(outputs, port) {
        Value::Image(image) => image,
        other => panic!("{port} is {other:?}"),
    }
}

#[test]
fn spatial_nodes_never_change_their_input_images_and_share_pixels_where_they_can() {
    let registry = registry();
    let part = part_image(60.0, 50.0, 0.3);
    let before = Snapshot::of(&part);
    let image = || Value::Image(part.clone());

    let located = run_node("std.fixture.locate", &[("mask", image())]).unwrap();
    before.unchanged(&part, "std.fixture.locate");
    let fixture = output(&located, "fixture");
    let some_fixture = Value::some(fixture.clone());
    let roi = |json: &str| {
        let shape = literal(&registry, "std.rotated_rectangle", json);
        registry
            .conversion(
                &TypeId::from_static("std.rotated_rectangle"),
                &TypeId::from_static("std.region"),
            )
            .unwrap()
            .apply(&shape)
            .unwrap()
    };
    let block = roi(r#"{"center": {"frame": "part", "x": -12.8, "y": -6.1},
                        "width": 10, "height": 10, "angle": {"value": 164.91, "unit": "deg"}}"#);
    let calibration = literal(
        &registry,
        "std.calibration",
        r#"{"pixel_size": {"value": 0.1, "unit": "mm"}}"#,
    );

    // Nodes that only read the image.
    let reading: Vec<(&'static str, Inputs)> = vec![
        (
            "std.fixture.pose_for",
            vec![("fixture", fixture.clone()), ("image", image())],
        ),
        (
            "std.roi.place",
            vec![
                ("roi", block.clone()),
                ("fixture", fixture.clone()),
                ("image", image()),
            ],
        ),
        (
            "std.roi.statistics",
            vec![
                ("image", image()),
                ("roi", block.clone()),
                ("fixture", some_fixture.clone()),
            ],
        ),
        (
            "std.measure.foreground_area",
            vec![
                ("image", image()),
                ("roi", block.clone()),
                ("fixture", some_fixture.clone()),
                ("calibration", calibration),
            ],
        ),
        ("std.image.count_nonzero", vec![("image", image())]),
        ("std.image.placement", vec![("image", image())]),
    ];
    for (node, inputs) in reading {
        let outputs = run_node(node, &inputs).unwrap_or_else(|e| panic!("{node}: {e}"));
        before.unchanged(&part, node);
        assert!(
            outputs.iter().all(|(_, v)| !matches!(v, Value::Image(_))),
            "{node} returns an image"
        );
    }

    // Metadata only: the same pixels, shared.
    let renamed = run_node(
        "std.image.set_frame",
        &[("image", image()), ("frame", Value::from("camera"))],
    )
    .unwrap();
    before.unchanged(&part, "std.image.set_frame");
    let renamed = image_out(&renamed, "image");
    assert!(renamed.shares_buffer_with(&part));
    assert_eq!(renamed.frame(), "camera");
    assert_eq!(renamed.source(), part.source());

    // New pixels: a buffer of their own that keeps the acquisition.
    let crop_rect = literal(
        &registry,
        "std.rectangle",
        r#"{"center": {"x": 60, "y": 50}, "width": 60, "height": 40}"#,
    );
    let derived: Vec<(&'static str, Inputs, &'static str)> = vec![
        (
            "std.roi.mask",
            vec![
                ("image", image()),
                ("roi", block.clone()),
                ("fixture", some_fixture),
            ],
            "mask",
        ),
        (
            "std.image.crop",
            vec![("image", image()), ("rectangle", crop_rect)],
            "image",
        ),
        ("std.image.threshold", vec![("image", image())], "image"),
    ];
    for (node, inputs, port) in derived {
        let outputs = run_node(node, &inputs).unwrap_or_else(|e| panic!("{node}: {e}"));
        before.unchanged(&part, node);
        let result = image_out(&outputs, port);
        assert_eq!(result.source(), part.source(), "{node}: acquisition lost");
        assert_eq!(result.format(), PixelFormat::Gray8);
        if !result.shares_buffer_with(&part) {
            // A fixture of the input still fits the derived image.
            let pose = run_node(
                "std.fixture.pose_for",
                &[
                    ("fixture", fixture.clone()),
                    ("image", Value::Image(result)),
                ],
            );
            assert!(pose.is_ok(), "{node}: {pose:?}");
        }
    }
}
