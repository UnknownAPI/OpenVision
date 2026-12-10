//! The nodes that call OpenCV, and the conversions between OpenVision images
//! and OpenCV matrices.
//!
//! Images are immutable: an input is lent to OpenCV read-only (without a
//! copy when its rows are contiguous, else copied once), and every result is
//! a new image. Errors raised by OpenCV become node errors with the code
//! `opencv-error`; nothing of OpenCV's types leaves this module.

use opencv::boxed_ref::BoxedRef;
use opencv::core::Mat;
use opencv::imgproc;
use opencv::prelude::*;
use ov_core::{
    Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition,
    PixelFormat, PortId, Registrar, core_types, stateless,
};

const CATEGORY: &str = "OpenCV/Image Processing";
const IMAGE: PortId = PortId::from_static("image");

/// The version of the OpenCV library linked, e.g. "4.14.0".
pub fn version() -> String {
    opencv::core::get_version_string().unwrap_or_else(|_| "unknown".into())
}

/// An error raised inside OpenCV, as a processing failure with a stable code.
fn opencv_error(error: opencv::Error) -> NodeError {
    NodeError::processing(format!("OpenCV: {}", error.message)).with_code("opencv-error")
}

/// Lends a single-channel 8-bit image to OpenCV and calls `work` with it.
/// The pixels are borrowed (no copy) when the rows are contiguous.
fn with_gray_mat<R>(
    image: &Image,
    node: &str,
    work: impl FnOnce(&BoxedRef<'_, Mat>) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "{node} needs an 8-bit grayscale image, not {}; convert it first (Convert to Grayscale)",
            image.format()
        ))
        .with_code("unsupported-pixel-format"));
    }
    let (width, height) = (image.width() as usize, image.height() as usize);
    let rows = i32::try_from(height).map_err(|_| NodeError::invalid_input("image too tall"))?;
    let cols = i32::try_from(width).map_err(|_| NodeError::invalid_input("image too wide"))?;
    let copied: Vec<u8>;
    let pixels: &[u8] = if image.stride() == width {
        &image.data()[..width * height]
    } else {
        copied = image
            .rows()
            .flat_map(|row| row[..width].iter().copied())
            .collect();
        &copied
    };
    let mat = Mat::new_rows_cols_with_data(rows, cols, pixels).map_err(opencv_error)?;
    work(&mat)
}

/// A single-channel 8-bit matrix of the input's size as a new image that
/// keeps the input's frame, origin and source (a pixel-preserving node).
fn gray_image(mat: &Mat, input: &Image) -> Result<Image, NodeError> {
    let expected = (input.width() as usize, input.height() as usize);
    let actual = (mat.cols() as usize, mat.rows() as usize);
    if actual != expected || mat.typ() != opencv::core::CV_8UC1 {
        return Err(NodeError::internal(format!(
            "OpenCV returned a {}×{} matrix of type {} for a {}×{} image",
            actual.0,
            actual.1,
            mat.typ(),
            expected.0,
            expected.1
        )));
    }
    let bytes = mat.data_bytes().map_err(opencv_error)?.to_vec();
    Image::from_vec(input.width(), input.height(), PixelFormat::Gray8, bytes)
        .map(|image| image.derived_from(input))
        .map_err(|e| NodeError::internal(e.to_string()))
}

fn canny(ctx: &mut ov_core::ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let low: f64 = ctx.input("low_threshold")?;
    let high: f64 = ctx.input("high_threshold")?;
    let aperture: i64 = ctx.input("aperture")?;
    let l2: bool = ctx.input("l2_gradient")?;
    if !(low.is_finite() && high.is_finite() && low >= 0.0 && high >= 0.0) {
        return Err(NodeError::invalid_input(format!(
            "the thresholds must be finite and not negative, but are {low} and {high}"
        ))
        .with_code("invalid-threshold"));
    }
    if low > high {
        return Err(NodeError::invalid_input(format!(
            "the low threshold ({low}) is above the high threshold ({high})"
        ))
        .with_code("invalid-threshold"));
    }
    let aperture = match aperture {
        3 | 5 | 7 => aperture as i32,
        other => {
            return Err(NodeError::invalid_input(format!(
                "the Sobel aperture must be 3, 5 or 7, not {other}"
            ))
            .with_code("invalid-aperture"));
        }
    };
    let edges = with_gray_mat(&input, "Canny Edges", |mat| {
        let mut edges = Mat::default();
        imgproc::canny(mat, &mut edges, low, high, aperture, l2).map_err(opencv_error)?;
        gray_image(&edges, &input)
    })?;
    ctx.set_output("edges", edges)
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.canny"),
            "Canny Edges",
        )
        .with_description(
            "Edges of a grayscale image by the Canny detector (OpenCV `cv::Canny`): \
                 gradients by a Sobel operator, thinned to one pixel, kept where the \
                 gradient magnitude exceeds the high threshold or exceeds the low one and \
                 connects to such an edge. The result is a mask of the same size, 255 on \
                 edges and 0 elsewhere; frame, origin and source are kept.",
        )
        .with_category(CATEGORY)
        .with_input(
            InputDefinition::new(IMAGE, "Image", core_types::IMAGE)
                .with_description("8-bit grayscale; other formats are refused."),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("low_threshold"),
                "Low Threshold",
                core_types::FLOAT,
            )
            .with_default(Literal::Float(50.0))
            .with_description(
                "Gradient magnitude above which a pixel connected to a strong edge is an \
                     edge (hysteresis).",
            ),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("high_threshold"),
                "High Threshold",
                core_types::FLOAT,
            )
            .with_default(Literal::Float(150.0))
            .with_description("Gradient magnitude above which a pixel is a strong edge."),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("aperture"), "Aperture", core_types::INT)
                .with_default(Literal::Int(3))
                .with_description("Size of the Sobel operator: 3, 5 or 7."),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("l2_gradient"),
                "L2 Gradient",
                core_types::BOOL,
            )
            .with_default(Literal::Bool(false))
            .with_description(
                "Measure the gradient by its Euclidean norm instead of the sum of \
                     absolute values (more accurate, slower).",
            ),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("edges"), "Edges", core_types::IMAGE)
                .with_description("Gray8 mask: 255 on edges, 0 elsewhere."),
        ),
        stateless(canny),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::path::Path;

    use ov_core::{
        CancellationToken, ExecContext, Image, NodeError, NodeTypeId, PixelFormat, PortId,
        Registry, Value,
    };

    use crate::OpenCvExtension;

    fn run(inputs: &[(&'static str, Value)]) -> Result<Image, NodeError> {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&OpenCvExtension).unwrap();
        let registered = registry
            .node(&NodeTypeId::from_static("opencv.imgproc.canny"))
            .unwrap();
        let mut node = registered.factory.create()?;
        let mut values: Vec<(PortId, Value)> = inputs
            .iter()
            .map(|(p, v)| (PortId::from_static(p), v.clone()))
            .collect();
        for input in &registered.definition.inputs {
            if !values.iter().any(|(p, _)| p == &input.id)
                && let Some(default) = &input.default
            {
                values.push((
                    input.id.clone(),
                    registry.value_from_literal(default, &input.ty).unwrap(),
                ));
            }
        }
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&values, &mut outputs, &cancel, Path::new("."));
        node.execute(&mut ctx)?;
        match outputs
            .into_iter()
            .find(|(p, _)| p.as_str() == "edges")
            .unwrap()
            .1
        {
            Value::Image(image) => Ok(image),
            other => panic!("{other:?}"),
        }
    }

    /// A dark image with a bright square from (8, 8) to (23, 23).
    fn square() -> Image {
        let (w, h) = (32u32, 32u32);
        let data = (0..h)
            .flat_map(|y| {
                (0..w).map(move |x| {
                    if (8..24).contains(&x) && (8..24).contains(&y) {
                        200
                    } else {
                        20
                    }
                })
            })
            .collect();
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    #[test]
    fn edges_lie_on_the_border_of_the_square_and_nowhere_else() {
        let input = square();
        let edges = run(&[("image", Value::Image(input.clone()))]).unwrap();
        assert_eq!(
            (edges.width(), edges.height(), edges.format()),
            (32, 32, PixelFormat::Gray8)
        );
        let at = |x: usize, y: usize| edges.row(y)[x];
        let mut on = 0;
        for y in 0..32 {
            for x in 0..32 {
                let v = at(x, y);
                assert!(v == 0 || v == 255, "a mask: {v}");
                if v == 255 {
                    on += 1;
                    // Within one pixel of the square's border.
                    let near = |c: usize| (7..=8).contains(&c) || (23..=24).contains(&c);
                    let inside = |c: usize| (7..=24).contains(&c);
                    assert!(
                        (near(x) && inside(y)) || (near(y) && inside(x)),
                        "edge at ({x}, {y})"
                    );
                }
            }
        }
        // The four sides, each about 16 pixels long.
        assert!((56..=72).contains(&on), "{on} edge pixels");
        // Interior and background carry no edges.
        assert_eq!(at(16, 16), 0);
        assert_eq!(at(2, 2), 0);
        // The input is untouched and the output is a new image of the same frame.
        assert_eq!(input.row(10)[10], 200);
        assert!(!edges.shares_buffer_with(&input));
        assert_eq!(edges.frame(), input.frame());
        assert_eq!(edges.source(), input.source());
    }

    #[test]
    fn a_uniform_image_has_no_edges_and_a_padded_one_gives_the_same_result() {
        let flat = Image::from_vec(16, 8, PixelFormat::Gray8, vec![90; 128]).unwrap();
        let edges = run(&[("image", Value::Image(flat))]).unwrap();
        assert!(edges.data().iter().all(|&v| v == 0));

        // The square again, stored with 4 bytes of padding per row.
        let plain = square();
        let mut padded = Vec::new();
        for row in plain.rows() {
            padded.extend_from_slice(&row[..32]);
            padded.extend_from_slice(&[0xAB; 4]);
        }
        let padded = Image::from_vec_with_stride(32, 32, PixelFormat::Gray8, 36, padded).unwrap();
        let a = run(&[("image", Value::Image(plain))]).unwrap();
        let b = run(&[("image", Value::Image(padded))]).unwrap();
        assert_eq!(a.rows().collect::<Vec<_>>(), b.rows().collect::<Vec<_>>());
    }

    #[test]
    fn invalid_parameters_and_formats_are_refused_with_codes() {
        let image = Value::Image(square());
        let code = |inputs: &[(&'static str, Value)]| run(inputs).unwrap_err().code;
        assert_eq!(
            code(&[("image", image.clone()), ("aperture", Value::Int(4))]).as_deref(),
            Some("invalid-aperture")
        );
        assert_eq!(
            code(&[
                ("image", image.clone()),
                ("low_threshold", Value::Float(200.0)),
                ("high_threshold", Value::Float(100.0))
            ])
            .as_deref(),
            Some("invalid-threshold")
        );
        assert_eq!(
            code(&[("image", image), ("low_threshold", Value::Float(-1.0))]).as_deref(),
            Some("invalid-threshold")
        );
        let rgb = Image::from_vec(2, 2, PixelFormat::Rgb8, vec![0; 12]).unwrap();
        assert_eq!(
            code(&[("image", Value::Image(rgb))]).as_deref(),
            Some("unsupported-pixel-format")
        );
    }

    #[test]
    fn the_linked_opencv_is_version_four() {
        assert!(super::version().starts_with("4."), "{}", super::version());
    }
}
