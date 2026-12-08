//! Basic image nodes: loading, grayscale conversion, thresholding, counting.

use std::sync::Arc;

use image::DynamicImage;
use ov_core::{
    Capabilities, EnumVariant, ExecContext, Image, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, TypeDefinition,
    TypeId, VariantId, core_types, stateless,
};

const IMAGE: PortId = PortId::from_static("image");
/// How `std.image.threshold` maps pixels on either side of the level.
pub const THRESHOLD_MODE: TypeId = TypeId::from_static("std.image.threshold_mode");
const CATEGORY: &str = "Image";

fn image_error(error: ov_core::ImageError) -> NodeError {
    NodeError::internal(error.to_string())
}

fn require_gray(image: &Image, node: &str) -> Result<(), NodeError> {
    if image.format() == PixelFormat::Gray8 {
        Ok(())
    } else {
        Err(NodeError::invalid_input(format!(
            "{node} requires a gray8 image but received {}; convert it to grayscale first",
            image.format()
        )))
    }
}

/// Reads an image file. 8-bit gray, RGB and RGBA files keep their layout;
/// every other pixel type (16-bit, float, gray+alpha) is converted to 8-bit
/// RGB by the decoder.
fn load(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: Arc<str> = ctx.input("path")?;
    let full_path = ctx.resolve_path(&path);
    let decoded = image::open(&full_path)
        .map_err(|e| NodeError::io(format!("cannot load image `{}`: {e}", full_path.display())))?;
    let (width, height) = (decoded.width(), decoded.height());
    let (format, data) = match decoded {
        DynamicImage::ImageLuma8(buffer) => (PixelFormat::Gray8, buffer.into_raw()),
        DynamicImage::ImageRgb8(buffer) => (PixelFormat::Rgb8, buffer.into_raw()),
        DynamicImage::ImageRgba8(buffer) => (PixelFormat::Rgba8, buffer.into_raw()),
        other => (PixelFormat::Rgb8, other.to_rgb8().into_raw()),
    };
    let image = Image::from_vec(width, height, format, data).map_err(image_error)?;
    ctx.set_output("image", image)
}

/// ITU-R BT.601 luma with 8-bit fixed-point weights (77, 150, 29) / 256.
fn to_grayscale(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let channels = input.format().bytes_per_pixel();
    if input.format() == PixelFormat::Gray8 {
        // Already grayscale: share the buffer instead of copying it.
        return ctx.set_output("image", input);
    }
    let mut data = Vec::with_capacity(input.pixel_count());
    for row in input.rows() {
        data.extend(row.chunks_exact(channels).map(|pixel| {
            let luma =
                77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]);
            ((luma + 128) >> 8) as u8
        }));
    }
    let output = Image::from_vec(input.width(), input.height(), PixelFormat::Gray8, data)
        .map_err(image_error)?;
    ctx.set_output("image", output)
}

fn threshold(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let level: i64 = ctx.input("threshold")?;
    require_gray(&input, "Threshold")?;
    let level = u8::try_from(level).map_err(|_| {
        NodeError::invalid_input(format!("threshold must be within 0..=255 but is {level}"))
    })?;
    let map: fn(u8, u8) -> u8 = match ctx.input_variant("mode")? {
        "binary" => |p, level| if p > level { 255 } else { 0 },
        "binary_inverse" => |p, level| if p > level { 0 } else { 255 },
        "truncate" => |p, level| p.min(level),
        "to_zero" => |p, level| if p > level { p } else { 0 },
        other => {
            return Err(NodeError::internal(format!(
                "unknown threshold mode `{other}`"
            )));
        }
    };
    let mut data = Vec::with_capacity(input.pixel_count());
    for row in input.rows() {
        data.extend(row.iter().map(|&p| map(p, level)));
    }
    let output = Image::from_vec(input.width(), input.height(), PixelFormat::Gray8, data)
        .map_err(image_error)?;
    ctx.set_output("image", output)
}

fn count_nonzero(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    require_gray(&input, "Count Foreground Pixels")?;
    let count: usize = input
        .rows()
        .map(|row| row.iter().filter(|&&p| p != 0).count())
        .sum();
    let to_int = |n: usize| {
        i64::try_from(n).map_err(|_| NodeError::internal("pixel count exceeds the integer range"))
    };
    ctx.set_output("count", to_int(count)?)?;
    ctx.set_output("total", to_int(input.pixel_count())?)
}

pub fn register(registrar: &mut Registrar) {
    let variant = |id: &'static str, name: &str, description: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(description)
    };
    registrar.register_type(TypeDefinition::enumeration(
        THRESHOLD_MODE,
        "Threshold Mode",
        "What a threshold does with the pixels above and below the level.",
        vec![
            variant("binary", "Binary", "Above the level 255, otherwise 0."),
            variant(
                "binary_inverse",
                "Binary Inverse",
                "Above the level 0, otherwise 255.",
            ),
            variant(
                "truncate",
                "Truncate",
                "Above the level the level itself, otherwise unchanged.",
            ),
            variant(
                "to_zero",
                "To Zero",
                "Above the level unchanged, otherwise 0.",
            ),
        ],
    ));
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.load"), "Load Image")
            .with_description(
                "Loads a PNG, JPEG, BMP or PNM file. Relative paths resolve against the run's base directory.",
            )
            .with_category(CATEGORY)
            .with_input(
                InputDefinition::new(PortId::from_static("path"), "Path", core_types::STRING)
                    .with_description("File to load."),
            )
            .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            // Reads the file system: results depend on external state.
            .with_capabilities(Capabilities {
                stateful: false,
                deterministic: false,
                side_effects: false,
            }),
        stateless(load),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.to_grayscale"),
            "Convert to Grayscale",
        )
        .with_description(
            "Converts RGB or RGBA to 8-bit grayscale (BT.601 luma). Alpha is ignored.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE)),
        stateless(to_grayscale),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.threshold"), "Threshold")
            .with_description(
                "Compares every pixel of a grayscale image with a level. In the default mode pixels above the level become 255 and all others 0.",
            )
            .with_category(CATEGORY)
            .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            .with_input(
                InputDefinition::new(
                    PortId::from_static("threshold"),
                    "Threshold",
                    core_types::INT,
                )
                .with_default(Literal::Int(128))
                .with_description("Gray level, 0 to 255."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("mode"), "Mode", THRESHOLD_MODE)
                    .with_default(Literal::String("binary".into()))
                    .with_description("How pixels on either side of the level are mapped."),
            )
            .with_output(OutputDefinition::new(IMAGE, "Mask", core_types::IMAGE)),
        stateless(threshold),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.count_nonzero"),
            "Count Foreground Pixels",
        )
        .with_description("Counts the non-zero pixels of a grayscale image.")
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(
            OutputDefinition::new(PortId::from_static("count"), "Count", core_types::INT)
                .with_description("Number of non-zero pixels."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("total"), "Total", core_types::INT)
                .with_description("Number of pixels in the image."),
        ),
        stateless(count_nonzero),
    );
}

#[cfg(test)]
mod tests {
    use ov_core::{NodeErrorKind, Value};

    use super::*;
    use crate::test_support::{output, run_node};

    fn image(format: PixelFormat, width: u32, height: u32, data: Vec<u8>) -> Value {
        Value::Image(Image::from_vec(width, height, format, data).unwrap())
    }

    fn as_image(value: Value) -> Image {
        match value {
            Value::Image(image) => image,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn grayscale_uses_bt601_weights() {
        let rgb = image(
            PixelFormat::Rgb8,
            4,
            1,
            vec![255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        );
        let outputs = run_node("std.image.to_grayscale", &[("image", rgb)]).unwrap();
        let gray = as_image(output(&outputs, "image"));
        assert_eq!(gray.format(), PixelFormat::Gray8);
        assert_eq!(gray.data(), &[255, 77, 149, 29]);
    }

    #[test]
    fn grayscale_of_gray_shares_the_buffer() {
        let source = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2]).unwrap();
        let outputs = run_node(
            "std.image.to_grayscale",
            &[("image", Value::Image(source.clone()))],
        )
        .unwrap();
        assert!(as_image(output(&outputs, "image")).shares_buffer_with(&source));
    }

    #[test]
    fn threshold_is_strictly_greater_than() {
        let gray = image(PixelFormat::Gray8, 3, 1, vec![127, 128, 129]);
        let outputs = run_node(
            "std.image.threshold",
            &[("image", gray), ("threshold", Value::Int(128))],
        )
        .unwrap();
        assert_eq!(as_image(output(&outputs, "image")).data(), &[0, 0, 255]);
    }

    #[test]
    fn threshold_modes_map_pixels_as_documented() {
        let run = |mode: &'static str| {
            let gray = image(PixelFormat::Gray8, 3, 1, vec![100, 128, 200]);
            let outputs = run_node(
                "std.image.threshold",
                &[
                    ("image", gray),
                    ("threshold", Value::Int(128)),
                    (
                        "mode",
                        Value::enumeration(THRESHOLD_MODE, VariantId::from_static(mode)),
                    ),
                ],
            )
            .unwrap();
            as_image(output(&outputs, "image")).data().to_vec()
        };
        assert_eq!(run("binary"), [0, 0, 255]);
        assert_eq!(run("binary_inverse"), [255, 255, 0]);
        assert_eq!(run("truncate"), [100, 128, 128]);
        assert_eq!(run("to_zero"), [0, 0, 200]);
    }

    #[test]
    fn threshold_rejects_colour_images_and_bad_levels() {
        let rgb = image(PixelFormat::Rgb8, 1, 1, vec![0, 0, 0]);
        let error = run_node(
            "std.image.threshold",
            &[("image", rgb), ("threshold", Value::Int(1))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);

        let gray = image(PixelFormat::Gray8, 1, 1, vec![0]);
        let error = run_node(
            "std.image.threshold",
            &[("image", gray), ("threshold", Value::Int(256))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    }

    #[test]
    fn counts_nonzero_pixels_ignoring_row_padding() {
        let padded =
            Image::from_vec_with_stride(2, 2, PixelFormat::Gray8, 3, vec![0, 255, 99, 7, 0, 99])
                .unwrap();
        let outputs = run_node(
            "std.image.count_nonzero",
            &[("image", Value::Image(padded))],
        )
        .unwrap();
        assert!(matches!(output(&outputs, "count"), Value::Int(2)));
        assert!(matches!(output(&outputs, "total"), Value::Int(4)));
    }

    #[test]
    fn loading_a_missing_file_is_an_io_error() {
        let error = run_node(
            "std.image.load",
            &[("path", Value::from("does-not-exist.png"))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Io);
    }
}
