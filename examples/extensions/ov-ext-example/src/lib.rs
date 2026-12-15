//! Example third-party extension.
//!
//! Depends only on `ov-core` (the public SDK). Nothing in the engine, the
//! standard library or the CLI's command logic knows about the node defined
//! here; the host application merely loads the extension into its registry.

pub mod annulus;
pub mod bisect;
pub mod calibration;
pub mod check;
pub mod component_result;
pub mod contrast;
pub mod datasets;
pub mod dimensions;
pub mod force;
pub mod histogram;
pub mod journal;
pub mod margin_decoder;
pub mod reference_backend;
pub mod remote_loopback;
pub mod shift;
pub mod tolerance_file;
pub mod tone;
pub mod training_backend;
pub mod wanted_class;

pub use annulus::ExampleSpatialExtension;
pub use calibration::ExampleCalibrationExtension;
pub use datasets::ExampleDataExtension;
pub use journal::Journal;

use ov_core::learning::{
    Alternative, Figure, FigureAlign, FigureShape, FigureTone, LearningContribution, LearningEntry,
    LearningKind, Mistake, ParameterNote,
};
use ov_core::{
    EnumVariant, ExecContext, Extension, ExtensionCapability, ExtensionId, ExtensionManifest,
    Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition,
    PixelFormat, PortId, Registrar, RegistryError, SDK_VERSION, TypeDefinition, TypeId, VariantId,
    Version, core_types, stateless,
};

/// An enum defined by this extension. Neither the engine nor any frontend
/// knows its variants; both learn them from the registered definition.
pub const FLIP_AXIS: TypeId = TypeId::from_static("example.flip_axis");

pub struct ExampleExtension;

impl Extension for ExampleExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.imaging"),
            name: "Example Imaging Extension".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description:
                "Demonstrates contributing nodes, types and functions through the public SDK."
                    .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let image = PortId::from_static("image");
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static("example.image.invert"), "Invert")
                .with_description("Inverts every colour channel (255 − value). Alpha is preserved.")
                .with_category("Image/Example")
                .with_input(InputDefinition::new(
                    image.clone(),
                    "Image",
                    core_types::IMAGE,
                ))
                .with_output(OutputDefinition::new(image, "Image", core_types::IMAGE)),
            stateless(invert),
        );
        // No setting depends on the size of the picture.
        registrar.register_reduced_preview(
            NodeTypeId::from_static("example.image.invert"),
            std::sync::Arc::new(ov_core::preview::ScaledInputs::default()),
        );
        tone::register(registrar);

        let variant = |id: &'static str, name: &str, description: &str| {
            EnumVariant::new(VariantId::from_static(id), name).with_description(description)
        };
        registrar.register_type(
            TypeDefinition::enumeration(
                FLIP_AXIS,
                "Flip Axis",
                "The direction in which an image is mirrored.",
                vec![
                    variant("horizontal", "Horizontal", "Swap left and right."),
                    variant("vertical", "Vertical", "Swap top and bottom."),
                    variant("both", "Both", "Rotate by 180 degrees."),
                ],
            )
            .with_default_variant(VariantId::from_static("horizontal")),
        );
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static("example.image.flip"), "Flip")
                .with_description("Mirrors an image along the chosen axis.")
                .with_category("Image/Example")
                .with_input(InputDefinition::new(
                    PortId::from_static("image"),
                    "Image",
                    core_types::IMAGE,
                ))
                .with_input(
                    InputDefinition::new(PortId::from_static("axis"), "Axis", FLIP_AXIS)
                        .with_default(Literal::String("horizontal".into())),
                )
                .with_output(OutputDefinition::new(
                    PortId::from_static("image"),
                    "Image",
                    core_types::IMAGE,
                )),
            stateless(flip),
        );
        // What a person reads about it in the window, with `ov learn` or
        // through MCP, beside what others say.
        registrar.register_learning(LearningContribution::new(LearningEntry {
            nodes: vec![NodeTypeId::from_static("example.image.flip")],
            parameters: vec![ParameterNote {
                port: PortId::from_static("axis"),
                controls: "Which side becomes which.".into(),
                more: String::new(),
                less: String::new(),
                mind: "Positions found after it belong to the flipped picture, not to the part."
                    .into(),
            }],
            mistakes: vec![Mistake {
                what: "Flipping the image and keeping regions drawn on the unflipped one.".into(),
                instead: "Draw regions on the flipped image, or flip before anything is placed."
                    .into(),
            }],
            alternatives: vec![Alternative {
                entry: "node:example.image.invert".into(),
                when: "Dark and bright are to be exchanged, not left and right.".into(),
            }],
            figure: Some(flip_figure()),
            related: vec!["node:example.image.invert".into()],
            ..LearningEntry::new(
                "example.flip",
                LearningKind::Node,
                "Flip",
                "For a camera that looks through a mirror.",
            )
        }));
        // A capability this extension can never provide here: it shows how an
        // extension that depends on hardware or a native library declares
        // what it would bring, so that a workflow using it elsewhere is
        // reported with the reason and kept intact.
        registrar.declare_capability(
            ExtensionCapability::unavailable(
                "example-accelerator",
                "Example accelerator",
                "the example extension has no accelerated implementation; use example.image.invert",
            )
            .with_node_types([NodeTypeId::from_static("example.image.invert_accelerated")]),
        );
        journal::register(registrar);
        contrast::register(registrar);
        force::register(registrar)?;
        tolerance_file::register(registrar);
        histogram::register(registrar);
        margin_decoder::register(registrar)?;
        training_backend::register(registrar);
        wanted_class::register(registrar);
        bisect::register(registrar);
        reference_backend::register(registrar);
        dimensions::register(registrar)
    }
}

fn invert(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    if !input.format().is_8bit() {
        return Err(NodeError::invalid_input(format!(
            "inverting needs 8-bit channels; this is {}",
            input.format()
        ))
        .with_code("unsupported-format"));
    }
    let channels = input.format().bytes_per_pixel();
    let has_alpha = input.format() == PixelFormat::Rgba8;
    let mut data = Vec::with_capacity(input.pixel_count() * channels);
    for row in input.rows() {
        for pixel in row.chunks_exact(channels) {
            for (channel, &value) in pixel.iter().enumerate() {
                let is_alpha = has_alpha && channel == channels - 1;
                data.push(if is_alpha { value } else { 255 - value });
            }
        }
    }
    // Every pixel stays where it was: the result keeps the input's frame,
    // origin and source, so fixtures found in it fit the input.
    let output = Image::from_vec(input.width(), input.height(), input.format(), data)
        .map_err(|e| NodeError::internal(e.to_string()))?
        .derived_from(&input);
    ctx.set_output("image", output)
}

fn flip(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (horizontal, vertical) = match ctx.input_variant("axis")? {
        "horizontal" => (true, false),
        "vertical" => (false, true),
        "both" => (true, true),
        other => return Err(NodeError::internal(format!("unknown flip axis `{other}`"))),
    };
    let channels = input.format().bytes_per_pixel();
    let mut rows: Vec<&[u8]> = input.rows().collect();
    if vertical {
        rows.reverse();
    }
    let mut data = Vec::with_capacity(input.pixel_count() * channels);
    for row in rows {
        if horizontal {
            for pixel in row.chunks_exact(channels).rev() {
                data.extend_from_slice(pixel);
            }
        } else {
            data.extend_from_slice(row);
        }
    }
    let output = Image::from_vec(input.width(), input.height(), input.format(), data)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("image", output)
}

/// A drawing with its page, as data: the window draws it in its own colours.
fn flip_figure() -> Figure {
    let arrow = |from: [f64; 2], to: [f64; 2]| FigureShape::Line {
        points: vec![from, to],
        tone: FigureTone::Accent,
        smooth: false,
        dashed: false,
        filled: false,
        arrow: true,
    };
    let part = |x: f64, flip: f64| FigureShape::Line {
        points: [
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 14.0],
            [14.0, 14.0],
            [14.0, 50.0],
            [0.0, 50.0],
        ]
        .map(|[u, v]| [x + flip * u, 20.0 + v])
        .to_vec(),
        tone: FigureTone::Part,
        smooth: false,
        dashed: false,
        filled: true,
        arrow: false,
    };
    let label = |x: f64, text: &str| FigureShape::Text {
        at: [x, 90.0],
        text: text.into(),
        tone: FigureTone::Line,
        align: FigureAlign::Middle,
    };
    Figure {
        width: 240.0,
        height: 96.0,
        describes: "An angle, and the same angle mirrored about the vertical axis.".into(),
        caption: "Horizontal flipping exchanges left and right.".into(),
        shapes: vec![
            part(40.0, 1.0),
            arrow([100.0, 45.0], [140.0, 45.0]),
            part(200.0, -1.0),
            label(60.0, "Image"),
            label(180.0, "Flipped"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ov_core::{CancellationToken, Registry, Value};

    use super::*;

    fn run(input: Image) -> Image {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        let registered = registry
            .node(&NodeTypeId::from_static("example.image.invert"))
            .unwrap();
        let mut node = registered.factory.create().unwrap();
        let inputs = vec![(PortId::from_static("image"), Value::Image(input))];
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        node.execute(&mut ctx).unwrap();
        match outputs.pop() {
            Some((_, Value::Image(image))) => image,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn the_accelerated_variant_is_declared_unavailable_with_its_reason() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        let ty = NodeTypeId::from_static("example.image.invert_accelerated");
        assert!(registry.node(&ty).is_none());
        let missing = registry.unavailable_node(&ty).unwrap();
        assert_eq!(missing.extension.as_str(), "example.imaging");
        assert_eq!(missing.capability.id, "example-accelerator");
        assert!(missing.capability.detail.contains("example.image.invert"));
    }

    fn run_flip(axis: &'static str) -> Vec<u8> {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        let registered = registry
            .node(&NodeTypeId::from_static("example.image.flip"))
            .unwrap();
        let mut node = registered.factory.create().unwrap();
        let image = Image::from_vec(2, 2, PixelFormat::Gray8, vec![1, 2, 3, 4]).unwrap();
        let axis = registry
            .value_from_literal(&Literal::String(axis.into()), &FLIP_AXIS.into())
            .unwrap();
        let inputs = vec![
            (PortId::from_static("image"), Value::Image(image)),
            (PortId::from_static("axis"), axis),
        ];
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        node.execute(&mut ctx).unwrap();
        match outputs.pop() {
            Some((_, Value::Image(image))) => image.data().to_vec(),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn flips_along_the_chosen_axis() {
        assert_eq!(run_flip("horizontal"), [2, 1, 4, 3]);
        assert_eq!(run_flip("vertical"), [3, 4, 1, 2]);
        assert_eq!(run_flip("both"), [4, 3, 2, 1]);
    }

    #[test]
    fn the_enum_is_registered_with_labels_and_a_default() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        let definition = registry.type_def(&FLIP_AXIS).unwrap();
        let labels: Vec<&str> = definition
            .variants()
            .iter()
            .map(|variant| variant.display_name.as_str())
            .collect();
        assert_eq!(labels, ["Horizontal", "Vertical", "Both"]);
        assert!(
            registry
                .value_from_literal(&Literal::String("diagonal".into()), &FLIP_AXIS.into())
                .is_err()
        );
    }

    #[test]
    fn inverts_gray() {
        let input = Image::from_vec(3, 1, PixelFormat::Gray8, vec![0, 100, 255]).unwrap();
        assert_eq!(run(input).data(), &[255, 155, 0]);
    }

    #[test]
    fn inverting_keeps_the_spatial_metadata() {
        let input = Image::from_vec(2, 1, PixelFormat::Gray8, vec![0, 9])
            .unwrap()
            .with_frame("camera");
        let output = run(input.clone());
        assert_eq!(output.frame(), "camera");
        assert_eq!(output.source(), input.source());
    }

    #[test]
    fn preserves_alpha() {
        let input = Image::from_vec(1, 1, PixelFormat::Rgba8, vec![10, 20, 30, 40]).unwrap();
        assert_eq!(run(input).data(), &[245, 235, 225, 40]);
    }
}
