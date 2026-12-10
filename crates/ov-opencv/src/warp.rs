//! General affine and perspective warps (M6-D), driven by the standard
//! library's `std.affine2d` and `std.homography` (docs/projective.md).
//!
//! The transform maps coordinates of the image's frame to a target frame
//! (its `to`); the result is a grid in that target frame: pixel (0, 0)
//! starts at Origin, each pixel is Pixel Size units of the target frame.
//! The warp asks OpenCV for the inverse map (result pixel → input pixel), so
//! every result pixel is sampled once, with OpenCV's pixel centres at
//! integer indices and OpenVision's at i + ½ (the half-pixel shifts are part
//! of the map).
//!
//! Spatial metadata: an affine warp keeps the image's source, with the
//! composed affine map to its pixels, so linked views and overlays follow
//! it. A perspective warp cannot be described by an affine map: its result
//! is placed in the target frame and is a new acquisition (its own source);
//! the homography maps between the two. A homography that is affine (no
//! perspective row) is warped as an affine transform.

use opencv::core::{self, Mat, Scalar, Size};
use opencv::imgproc;
use ov_core::{
    Affine2, ExecContext, Image, ImageSpatial, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeId, Value, core_types,
    stateless,
};

use crate::adapter::{float_param, int_param, unknown_variant};
use crate::interop::{image_from_mat, lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Geometry";
const AFFINE: TypeId = TypeId::from_static("std.affine2d");
const HOMOGRAPHY: TypeId = TypeId::from_static("std.homography");
const INTERPOLATION: TypeId = TypeId::from_static("opencv.warp_interpolation");
const BORDER: TypeId = TypeId::from_static("opencv.border");

const FORMATS: [PixelFormat; 5] = [
    PixelFormat::Gray8,
    PixelFormat::Gray16,
    PixelFormat::Gray32F,
    PixelFormat::Rgb8,
    PixelFormat::Rgba8,
];

/// Below this, a perspective coefficient counts as 0.
const AFFINE_TOLERANCE: f64 = 1e-12;

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("the transform has no `{name}`")))
}

fn number(value: &Value, name: &str) -> Result<f64, NodeError> {
    match field(value, name)? {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f64),
        _ => Err(NodeError::internal(format!("`{name}` is not a number"))),
    }
}

fn text(value: &Value, name: &str) -> Result<String, NodeError> {
    match field(value, name)? {
        Value::String(v) => Ok(v.to_string()),
        _ => Err(NodeError::internal(format!("`{name}` is not a frame"))),
    }
}

/// A 3×3 matrix, row-major.
type M3 = [f64; 9];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut m = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            m[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
        }
    }
    m
}

fn of_affine(a: &Affine2) -> M3 {
    [a.a, a.b, a.tx, a.c, a.d, a.ty, 0.0, 0.0, 1.0]
}

fn to_affine(m: &M3) -> Affine2 {
    Affine2 {
        a: m[0] / m[8],
        b: m[1] / m[8],
        tx: m[2] / m[8],
        c: m[3] / m[8],
        d: m[4] / m[8],
        ty: m[5] / m[8],
    }
}

fn invert(m: &M3) -> Option<M3> {
    let det = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6]);
    let scale = m.iter().fold(0.0f64, |s, v| s.max(v.abs()));
    if !det.is_finite() || det.abs() <= 1e-12 * scale.powi(3) {
        return None;
    }
    Some(
        [
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ]
        .map(|v| v / det),
    )
}

fn degenerate(node: &str) -> NodeError {
    NodeError::invalid_input(format!("{node}: the transform is degenerate"))
        .with_code("degenerate-transform")
}

/// The transform (from, to, 3×3 matrix) of an affine transform or a
/// homography value.
fn read_transform(value: &Value, homography: bool) -> Result<(String, String, M3), NodeError> {
    let from = text(value, "from")?;
    let to = text(value, "to")?;
    let m = if homography {
        let mut m = [0.0; 9];
        for (i, name) in [
            "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
        ]
        .iter()
        .enumerate()
        {
            m[i] = number(value, name)?;
        }
        m
    } else {
        let g = |n| number(value, n);
        [
            g("a")?,
            g("b")?,
            g("tx")?,
            g("c")?,
            g("d")?,
            g("ty")?,
            0.0,
            0.0,
            1.0,
        ]
    };
    if m.iter().any(|v| !v.is_finite()) {
        return Err(
            NodeError::invalid_input("the transform is not finite").with_code("invalid-transform")
        );
    }
    Ok((from, to, m))
}

fn warp(ctx: &mut ExecContext<'_>, homography: bool) -> Result<(), NodeError> {
    let node = if homography {
        "Warp Perspective"
    } else {
        "Warp Affine"
    };
    let image: Image = ctx.input("image")?;
    require_format(&image, &FORMATS, node)?;
    let (from, to, t) = read_transform(ctx.input_value("transform")?, homography)?;
    if from != image.frame() {
        return Err(NodeError::invalid_input(format!(
            "{node}: the transform maps from frame `{from}` but the image is in `{}`",
            image.frame()
        ))
        .with_code("frame-mismatch"));
    }
    let width = int_param(ctx, "width", "Width", Some(1.0), Some(32768.0))?;
    let height = int_param(ctx, "height", "Height", Some(1.0), Some(32768.0))?;
    let ox = float_param(ctx, "origin_x", "Origin X", None, None)?;
    let oy = float_param(ctx, "origin_y", "Origin Y", None, None)?;
    let pixel = float_param(ctx, "pixel_size", "Pixel Size", Some(1e-9), Some(1e9))?;
    let interpolation = match ctx.input_variant("interpolation")? {
        "nearest" => imgproc::INTER_NEAREST,
        "linear" => imgproc::INTER_LINEAR,
        "cubic" => imgproc::INTER_CUBIC,
        other => return Err(unknown_variant("interpolation", other)),
    };
    let border = match ctx.input_variant("border")? {
        "reflect_101" => core::BORDER_REFLECT_101,
        "reflect" => core::BORDER_REFLECT,
        "replicate" => core::BORDER_REPLICATE,
        "constant" => core::BORDER_CONSTANT,
        other => return Err(unknown_variant("border", other)),
    };
    let fill = float_param(ctx, "border_value", "Border Value", None, None)?;

    // Result pixel coordinates → target frame.
    let placement = Affine2 {
        a: pixel,
        b: 0.0,
        c: 0.0,
        d: pixel,
        tx: ox,
        ty: oy,
    };
    let frame_to_pixels = image
        .spatial()
        .to_frame
        .inverse()
        .ok_or_else(|| degenerate(node))?;
    let t_inv = invert(&t).ok_or_else(|| degenerate(node))?;
    // Result pixel coordinates → input pixel coordinates (OpenVision's
    // convention), then OpenCV's indices on both sides (centres at i).
    let new_to_old = mul(
        &of_affine(&frame_to_pixels),
        &mul(&t_inv, &of_affine(&placement)),
    );
    let shift = |d: f64| [1.0, 0.0, d, 0.0, 1.0, d, 0.0, 0.0, 1.0];
    let map = mul(&shift(-0.5), &mul(&new_to_old, &shift(0.5)));
    let projective = map[6].abs() > AFFINE_TOLERANCE || map[7].abs() > AFFINE_TOLERANCE;
    let format = image.format();
    let output = lend(&image, |src, _| {
        let mut dst = Mat::default();
        let size = Size::new(width, height);
        let value = Scalar::all(fill);
        if projective {
            let m =
                Mat::from_slice_2d(&[&map[0..3], &map[3..6], &map[6..9]]).map_err(opencv_error)?;
            imgproc::warp_perspective(
                src,
                &mut dst,
                &m,
                size,
                interpolation | imgproc::WARP_INVERSE_MAP,
                border,
                value,
            )
            .map_err(opencv_error)?;
        } else {
            let a = to_affine(&map);
            let m = Mat::from_slice_2d(&[&[a.a, a.b, a.tx], &[a.c, a.d, a.ty]])
                .map_err(opencv_error)?;
            imgproc::warp_affine(
                src,
                &mut dst,
                &m,
                size,
                interpolation | imgproc::WARP_INVERSE_MAP,
                border,
                value,
            )
            .map_err(opencv_error)?;
        }
        image_from_mat(&dst, format)
    })?;
    let spatial = |to_source: Affine2| ImageSpatial {
        frame: to.as_str().into(),
        to_frame: placement,
        to_source,
        // The calibration describes the image's frame, not the target.
        calibration: None,
    };
    let result = if projective {
        // No affine map back to the input's pixels: a new acquisition.
        output.with_spatial(spatial(Affine2::IDENTITY))
    } else {
        let to_input = to_affine(&new_to_old);
        let to_source = to_input.then(&image.spatial().to_source);
        output.derived_from(&image).with_spatial(spatial(to_source))
    };
    ctx.set_output("affine_mapping", Value::Bool(!projective))?;
    ctx.set_output("image", result)
}

pub fn register(r: &mut Registrar) {
    for homography in [false, true] {
        let (id, name, ty, what) = if homography {
            (
                "opencv.imgproc.warp_perspective",
                "Warp Perspective",
                HOMOGRAPHY,
                "a homography (OpenCV `cv::warpPerspective`): rectifies a plane seen at an \
                 angle. Affine transforms and Transforms convert to it. A truly projective \
                 warp makes the result a new acquisition in the target frame (its own source): \
                 map geometry back with the homography",
            )
        } else {
            (
                "opencv.imgproc.warp_affine",
                "Warp Affine",
                AFFINE,
                "an affine transform (OpenCV `cv::warpAffine`): rotation, scale, shear, \
                 translation. A Transform converts to it. The result keeps the image's source \
                 with the composed map, so overlays and linked views follow",
            )
        };
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static(id), name)
                .with_description(format!(
                    "Resamples the image through {what}. The transform maps the image's frame \
                     (`frame-mismatch` otherwise) to its target frame; the result is a Width × \
                     Height grid in the target frame starting at Origin, Pixel Size target \
                     units per pixel. Pixels from outside the image follow Border. The \
                     calibration is not carried over (it describes the image's frame)."
                ))
                .with_category(CATEGORY)
                .with_input(input("image", "Image", core_types::IMAGE))
                .with_input(
                    input("transform", "Transform", ty)
                        .with_description("From the image's frame to the target frame."),
                )
                .with_input(
                    input("width", "Width", core_types::INT)
                        .with_default(Literal::Int(640))
                        .with_description("Result width in pixels, 1 to 32768."),
                )
                .with_input(
                    input("height", "Height", core_types::INT)
                        .with_default(Literal::Int(480))
                        .with_description("Result height in pixels, 1 to 32768."),
                )
                .with_input(
                    input("origin_x", "Origin X", core_types::FLOAT)
                        .with_default(Literal::Float(0.0))
                        .with_description(
                            "Where the result's pixel (0, 0) starts, in the target frame.",
                        ),
                )
                .with_input(
                    input("origin_y", "Origin Y", core_types::FLOAT)
                        .with_default(Literal::Float(0.0))
                        .with_description(
                            "Where the result's pixel (0, 0) starts, in the target frame.",
                        ),
                )
                .with_input(
                    input("pixel_size", "Pixel Size", core_types::FLOAT)
                        .with_default(Literal::Float(1.0))
                        .with_description("Target-frame units per result pixel."),
                )
                .with_input(
                    input("interpolation", "Interpolation", INTERPOLATION)
                        .with_default(Literal::String("linear".into())),
                )
                .with_input(
                    input("border", "Border", BORDER)
                        .with_default(Literal::String("constant".into()))
                        .advanced(),
                )
                .with_input(
                    input("border_value", "Border Value", core_types::FLOAT)
                        .with_default(Literal::Float(0.0))
                        .advanced()
                        .with_description(
                            "The value of pixels from outside with a constant border.",
                        ),
                )
                .with_output(output("image", "Image", core_types::IMAGE))
                .with_output(
                    output("affine_mapping", "Affine Mapping", core_types::BOOL).with_description(
                        "Whether the result is still related to the image by an affine map \
                         (same source); false for a projective warp.",
                    ),
                ),
            stateless(move |ctx| warp(ctx, homography)),
        );
    }
}
