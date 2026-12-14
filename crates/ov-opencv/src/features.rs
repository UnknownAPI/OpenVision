//! Feature detection and image registration through OpenCV (M6-F, ADR
//! 0040): ORB, SIFT, AKAZE, BRISK, FAST and GFTT (Shi-Tomasi or Harris)
//! keypoints with their descriptors, phase correlation and ECC.
//!
//! Results are the standard types `std.keypoint`, `std.descriptors` and
//! `std.registration`, built by id: this extension depends on `ov-core`
//! only. Keypoints are in the image's frame; descriptor matrices are
//! copied out of OpenCV into immutable images. Keypoints are ordered by
//! response (strongest first), then position, whatever order OpenCV's
//! threads produced them in.

use opencv::core::{self, KeyPoint, Mat, Ptr, TermCriteria, Vector};
use opencv::features2d;
use opencv::imgproc;
use opencv::prelude::*;
use opencv::video;
use ov_core::{
    Affine2, ExecContext, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PackedField, PackedStructs, PixelFormat, PortId, Registrar, Type,
    TypeId, UnitDefinition, UnitId, Value, VariantId, core_types, stateless,
};

use crate::adapter::{float_param, int_param};
use crate::channels::require_same_placement;
use crate::interop::{lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Features";
const POINT: TypeId = TypeId::from_static("std.point2d");
const KEYPOINT: TypeId = TypeId::from_static("std.keypoint");
const DESCRIPTORS: TypeId = TypeId::from_static("std.descriptors");
const REGISTRATION: TypeId = TypeId::from_static("std.registration");
const HOMOGRAPHY: TypeId = TypeId::from_static("std.homography");
const ELEMENT: TypeId = TypeId::from_static("std.descriptor_element");
const METRIC: TypeId = TypeId::from_static("std.descriptor_metric");
const MODEL: TypeId = TypeId::from_static("std.registration_model");
const ANGLE: TypeId = TypeId::from_static("std.angle");
const PIXEL_LENGTH: TypeId = TypeId::from_static("std.pixel_length");

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn internal(e: impl ToString) -> NodeError {
    NodeError::internal(e.to_string())
}

fn length(v: f64) -> Value {
    Value::quantity(
        PIXEL_LENGTH,
        v,
        &UnitDefinition::new(UnitId::from_static("px"), "px", "Pixel", 1.0),
    )
}

fn degrees(v: f64) -> Value {
    Value::quantity(
        ANGLE,
        v,
        &UnitDefinition::new(
            UnitId::from_static("deg"),
            "°",
            "Degree",
            std::f64::consts::PI / 180.0,
        ),
    )
}

/// A gray8 matrix of an image (rgb8 converted to luma), owned.
fn gray(image: &Image, node: &str) -> Result<Mat, NodeError> {
    require_format(image, &[PixelFormat::Gray8, PixelFormat::Rgb8], node)?;
    lend(image, |src, _| {
        let mut out = Mat::default();
        if image.format() == PixelFormat::Rgb8 {
            imgproc::cvt_color_def(src, &mut out, imgproc::COLOR_RGB2GRAY).map_err(opencv_error)?;
        } else {
            out = src.try_clone().map_err(opencv_error)?;
        }
        Ok(out)
    })
}

/// The detection mask (gray8, non-zero where features may be), or an empty
/// matrix for none.
fn mask_of(ctx: &ExecContext<'_>, image: &Image, node: &str) -> Result<Mat, NodeError> {
    let mask = match ctx.input_value("mask")? {
        Value::Optional(o) => o.value().cloned(),
        other => Some(other.clone()),
    };
    match mask {
        Some(Value::Image(mask)) => {
            require_format(&mask, &[PixelFormat::Gray8], &format!("{node} (mask)"))?;
            require_same_placement(image, &mask, node, "mask")?;
            lend(&mask, |m, _| m.try_clone().map_err(opencv_error))
        }
        _ => Ok(Mat::default()),
    }
}

/// How descriptors of a detector are stored and compared.
#[derive(Clone, Copy)]
enum Kind {
    /// Bits per descriptor (the last byte may be partly padding).
    Binary(usize),
    Float,
}

/// Keypoints from seven numbers each: position, size in pixels, angle in
/// degrees, whether it has one, response and octave.
fn keypoints_value(numbers: Vec<f64>, frame: &str) -> Result<Value, NodeError> {
    let id = FieldId::from_static;
    let quantity = |value: Value| match value {
        Value::Quantity(like) => Ok(like),
        _ => Err(NodeError::internal("not a quantity")),
    };
    let position = vec![
        PackedField::Number(id("x")),
        PackedField::Number(id("y")),
        PackedField::Constant(id("frame"), Value::String(frame.into())),
    ];
    let layout = vec![
        PackedField::Struct(id("position"), POINT, position.into()),
        PackedField::Quantity(id("size"), quantity(length(0.0))?),
        PackedField::Quantity(id("angle"), quantity(degrees(0.0))?),
        PackedField::Flag(id("oriented")),
        PackedField::Number(id("response")),
        PackedField::Integer(id("octave")),
    ];
    PackedStructs::new(KEYPOINT, layout, numbers)
        .map(Value::packed_list)
        .ok_or_else(|| NodeError::internal("a keypoint has seven numbers"))
}

/// Keypoints of `image` as `std.keypoint` values in its frame, and their
/// descriptors, both ordered strongest first.
fn keypoints_and_descriptors(
    image: &Image,
    points: &Vector<KeyPoint>,
    descriptors: Option<(&Mat, &str, Kind)>,
    signed_octave: bool,
) -> Result<(Value, Option<Value>, usize), NodeError> {
    let to = image.spatial().to_frame;
    let scale = (to.a * to.d - to.b * to.c).abs().sqrt();
    let frame = image.frame().to_owned();
    let all: Vec<KeyPoint> = points.iter().collect();
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&all[i], &all[j]);
        b.response()
            .total_cmp(&a.response())
            .then(a.pt().y.total_cmp(&b.pt().y))
            .then(a.pt().x.total_cmp(&b.pt().x))
            .then(i.cmp(&j))
    });
    let mut numbers = Vec::with_capacity(7 * all.len());
    let mut count = 0;
    for &i in &order {
        let k = &all[i];
        // OpenCV puts pixel centres on integers; ours are at i + ½.
        let (x, y) = to.apply(f64::from(k.pt().x) + 0.5, f64::from(k.pt().y) + 0.5);
        let oriented = k.angle() >= 0.0;
        let angle = if oriented {
            let t = f64::from(k.angle()).to_radians();
            let (dx, dy) = (
                to.a * t.cos() + to.b * t.sin(),
                to.c * t.cos() + to.d * t.sin(),
            );
            dy.atan2(dx).to_degrees().rem_euclid(360.0)
        } else {
            0.0
        };
        let octave = if signed_octave {
            i64::from((k.octave() & 255) as u8 as i8)
        } else {
            i64::from(k.octave())
        };
        let size = f64::from(k.size()) * scale;
        let response = f64::from(k.response());
        numbers.extend([x, y, size, angle]);
        numbers.extend([f64::from(u8::from(oriented)), response, octave as f64]);
        count += 1;
    }
    let keypoints = keypoints_value(numbers, &frame)?;
    let descriptors = match descriptors {
        None => None,
        Some((mat, algorithm, kind)) => {
            let (element, metric, format, unit) = match kind {
                Kind::Binary(_) => ("binary", "hamming", PixelFormat::Gray8, 1usize),
                Kind::Float => ("float32", "l2", PixelFormat::Gray32F, 4usize),
            };
            let cols = mat.cols().max(0) as usize;
            let dimension = match kind {
                Kind::Binary(bits) => bits.min(cols * 8),
                Kind::Float => cols,
            };
            let matrix = if count == 0 || cols == 0 {
                Value::none(core_types::IMAGE.into())
            } else {
                if mat.rows() as usize != count {
                    return Err(internal(format!(
                        "{} descriptors for {count} keypoints",
                        mat.rows()
                    )));
                }
                let mut data = Vec::with_capacity(count * cols * unit);
                for &i in &order {
                    match kind {
                        Kind::Binary(_) => data.extend_from_slice(
                            &mat.at_row::<u8>(i as i32).map_err(opencv_error)?[..cols],
                        ),
                        Kind::Float => {
                            for v in &mat.at_row::<f32>(i as i32).map_err(opencv_error)?[..cols] {
                                data.extend_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                }
                Value::some(Value::Image(
                    Image::from_vec(cols as u32, count as u32, format, data).map_err(internal)?,
                ))
            };
            let count_rows = if matches!(matrix, Value::Optional(ref o) if o.value().is_some()) {
                count as i64
            } else {
                0
            };
            Some(Value::structure(
                DESCRIPTORS,
                vec![
                    f("algorithm", Value::String(algorithm.into())),
                    f(
                        "element",
                        Value::enumeration(ELEMENT, VariantId::from_static(element)),
                    ),
                    f(
                        "metric",
                        Value::enumeration(METRIC, VariantId::from_static(metric)),
                    ),
                    f("dimension", Value::Int(dimension as i64)),
                    f("count", Value::Int(count_rows)),
                    f("matrix", matrix),
                ],
            ))
        }
    };
    Ok((keypoints, descriptors, count))
}

fn detect(
    ctx: &mut ExecContext<'_>,
    node: &str,
    mut detector: Ptr<features2d::Feature2D>,
    describe: Option<(&str, Kind)>,
    signed_octave: bool,
) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let src = gray(&image, node)?;
    let mask = mask_of(ctx, &image, node)?;
    let mut points = Vector::<KeyPoint>::new();
    let mut descriptors = Mat::default();
    if describe.is_some() {
        detector
            .detect_and_compute(&src, &mask, &mut points, &mut descriptors, false)
            .map_err(opencv_error)?;
    } else {
        detector
            .detect(&src, &mut points, &mask)
            .map_err(opencv_error)?;
    }
    let (keypoints, descriptors, count) = keypoints_and_descriptors(
        &image,
        &points,
        describe.map(|(a, k)| (&descriptors, a, k)),
        signed_octave,
    )?;
    ctx.set_output("keypoints", keypoints)?;
    if let Some(d) = descriptors {
        ctx.set_output("descriptors", d)?;
    }
    ctx.set_output("count", Value::Int(count as i64))
}

fn orb(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let max = int_param(
        ctx,
        "max_features",
        "Maximum Features",
        Some(1.0),
        Some(100_000.0),
    )?;
    let scale = float_param(ctx, "scale_factor", "Scale Factor", Some(1.01), Some(4.0))?;
    let levels = int_param(ctx, "levels", "Levels", Some(1.0), Some(16.0))?;
    let fast = int_param(
        ctx,
        "fast_threshold",
        "FAST Threshold",
        Some(1.0),
        Some(255.0),
    )?;
    let edge = int_param(ctx, "patch_size", "Patch Size", Some(3.0), Some(255.0))?;
    let detector = features2d::ORB::create(
        max,
        scale as f32,
        levels,
        edge,
        0,
        2,
        features2d::ORB_ScoreType::HARRIS_SCORE,
        edge,
        fast,
    )
    .map_err(opencv_error)?;
    detect(
        ctx,
        "ORB",
        detector.into(),
        Some(("opencv.orb", Kind::Binary(256))),
        false,
    )
}

fn sift(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let max = int_param(
        ctx,
        "max_features",
        "Maximum Features",
        Some(0.0),
        Some(100_000.0),
    )?;
    let layers = int_param(ctx, "octave_layers", "Octave Layers", Some(1.0), Some(10.0))?;
    let contrast = float_param(
        ctx,
        "contrast_threshold",
        "Contrast Threshold",
        Some(0.0),
        None,
    )?;
    let edge = float_param(ctx, "edge_threshold", "Edge Threshold", Some(0.0), None)?;
    let sigma = float_param(ctx, "sigma", "Sigma", Some(0.1), Some(10.0))?;
    let detector = features2d::SIFT::create(max, layers, contrast, edge, sigma, false)
        .map_err(opencv_error)?;
    detect(
        ctx,
        "SIFT",
        detector.into(),
        Some(("opencv.sift", Kind::Float)),
        true,
    )
}

fn akaze(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let threshold = float_param(ctx, "threshold", "Threshold", Some(0.0), None)?;
    let octaves = int_param(ctx, "octaves", "Octaves", Some(1.0), Some(8.0))?;
    let layers = int_param(ctx, "octave_layers", "Octave Layers", Some(1.0), Some(8.0))?;
    let max = int_param(
        ctx,
        "max_features",
        "Maximum Features",
        Some(0.0),
        Some(100_000.0),
    )?;
    let detector = features2d::AKAZE::create(
        features2d::AKAZE_DescriptorType::DESCRIPTOR_MLDB,
        0,
        3,
        threshold as f32,
        octaves,
        layers,
        features2d::KAZE_DiffusivityType::DIFF_PM_G2,
        if max == 0 { -1 } else { max },
    )
    .map_err(opencv_error)?;
    detect(
        ctx,
        "AKAZE",
        detector.into(),
        Some(("opencv.akaze", Kind::Binary(486))),
        false,
    )
}

fn brisk(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let threshold = int_param(ctx, "threshold", "Threshold", Some(1.0), Some(255.0))?;
    let octaves = int_param(ctx, "octaves", "Octaves", Some(0.0), Some(8.0))?;
    let scale = float_param(ctx, "pattern_scale", "Pattern Scale", Some(0.1), Some(10.0))?;
    let detector =
        features2d::BRISK::create(threshold, octaves, scale as f32).map_err(opencv_error)?;
    detect(
        ctx,
        "BRISK",
        detector.into(),
        Some(("opencv.brisk", Kind::Binary(512))),
        false,
    )
}

fn fast(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let threshold = int_param(ctx, "threshold", "Threshold", Some(1.0), Some(255.0))?;
    let nonmax: bool = ctx.input("nonmax_suppression")?;
    let detector = features2d::FastFeatureDetector::create(
        threshold,
        nonmax,
        features2d::FastFeatureDetector_DetectorType::TYPE_9_16,
    )
    .map_err(opencv_error)?;
    detect(ctx, "FAST", detector.into(), None, false)
}

fn gftt(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let max = int_param(
        ctx,
        "max_corners",
        "Maximum Corners",
        Some(1.0),
        Some(100_000.0),
    )?;
    let quality = float_param(ctx, "quality", "Quality Level", Some(1e-6), Some(1.0))?;
    let distance = float_param(ctx, "min_distance", "Minimum Distance", Some(0.0), None)?;
    let block = int_param(ctx, "block_size", "Block Size", Some(2.0), Some(31.0))?;
    let harris = ctx.input_variant("response")? == "harris";
    let k = float_param(ctx, "harris_k", "Harris k", Some(0.0), Some(0.25))?;
    let detector = features2d::GFTTDetector::create(max, quality, distance, block, harris, k)
        .map_err(opencv_error)?;
    detect(ctx, "Corners", detector.into(), None, false)
}

// ---------------------------------------------------------------------
// Registration

type H = [f64; 9];

fn mul(a: &H, b: &H) -> H {
    let mut out = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            out[i * 3 + j] = (0..3).map(|k| a[i * 3 + k] * b[k * 3 + j]).sum();
        }
    }
    out
}

fn of_affine(m: &Affine2) -> H {
    [m.a, m.b, m.tx, m.c, m.d, m.ty, 0.0, 0.0, 1.0]
}

/// A map between OpenCV pixel coordinates of two images as a map between
/// their frames.
fn in_frames(cv: &H, from: &Image, to: &Image) -> Result<H, NodeError> {
    let inverse = from
        .spatial()
        .to_frame
        .inverse()
        .ok_or_else(|| NodeError::invalid_input("the image's placement is degenerate"))?;
    let half = [1.0, 0.0, 0.5, 0.0, 1.0, 0.5, 0.0, 0.0, 1.0];
    let minus_half = [1.0, 0.0, -0.5, 0.0, 1.0, -0.5, 0.0, 0.0, 1.0];
    let h = mul(
        &of_affine(&to.spatial().to_frame),
        &mul(&half, &mul(cv, &mul(&minus_half, &of_affine(&inverse)))),
    );
    let k = if h[8].abs() > 1e-12 { h[8] } else { 1.0 };
    Ok(h.map(|v| v / k))
}

fn homography_value(from: &str, to: &str, h: &H) -> Value {
    let names = [
        "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
    ];
    let mut fields = vec![
        f("from", Value::String(from.into())),
        f("to", Value::String(to.into())),
    ];
    for (name, v) in names.iter().zip(h) {
        fields.push((FieldId::from_static(name), Value::Float(*v)));
    }
    Value::structure(HOMOGRAPHY, fields)
}

/// A dense registration (no correspondences) as `std.registration`: the
/// same layout as ov-std's (checked by a test).
fn registration_value(
    model: &'static str,
    transform: Value,
    failure: Option<&str>,
    score: f64,
) -> Result<Value, NodeError> {
    Ok(Value::structure(
        REGISTRATION,
        vec![
            f("valid", Value::Bool(failure.is_none())),
            f("failure", Value::String(failure.unwrap_or("").into())),
            f(
                "model",
                Value::enumeration(MODEL, VariantId::from_static(model)),
            ),
            f("transform", transform),
            f("correspondences", Value::Int(0)),
            f("inliers", Value::Int(0)),
            f("inlier_ratio", Value::Float(0.0)),
            f("rms_residual", length(0.0)),
            f("max_residual", length(0.0)),
            f("score", Value::Float(score)),
            f("iterations", Value::Int(0)),
            f(
                "inlier_mask",
                Value::list(core_types::BOOL.into(), Vec::new()).map_err(internal)?,
            ),
        ],
    ))
}

const IDENTITY: H = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// A single-channel float matrix of a gray8 or gray32f image.
fn float_mat(image: &Image, node: &str) -> Result<Mat, NodeError> {
    require_format(image, &[PixelFormat::Gray8, PixelFormat::Gray32F], node)?;
    lend(image, |src, _| {
        let mut out = Mat::default();
        src.convert_to(&mut out, core::CV_32F, 1.0, 0.0)
            .map_err(opencv_error)?;
        Ok(out)
    })
}

fn phase_correlate(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Phase Correlation";
    let reference: Image = ctx.input("reference")?;
    let image: Image = ctx.input("image")?;
    if (reference.width(), reference.height()) != (image.width(), image.height()) {
        return Err(NodeError::invalid_input(format!(
            "{node}: the reference is {}×{}, the image {}×{}; they must have the same size",
            reference.width(),
            reference.height(),
            image.width(),
            image.height()
        ))
        .with_code("size-mismatch"));
    }
    let window: bool = ctx.input("window")?;
    let min_response = float_param(
        ctx,
        "min_response",
        "Minimum Response",
        Some(0.0),
        Some(1.0),
    )?;
    let a = float_mat(&reference, node)?;
    let b = float_mat(&image, node)?;
    let mut hann = Mat::default();
    if window {
        imgproc::create_hanning_window(&mut hann, a.size().map_err(opencv_error)?, core::CV_32F)
            .map_err(opencv_error)?;
    }
    let mut response = 0.0;
    let shift =
        imgproc::phase_correlate(&a, &b, &hann, Some(&mut response)).map_err(opencv_error)?;
    let cv = [1.0, 0.0, shift.x, 0.0, 1.0, shift.y, 0.0, 0.0, 1.0];
    let failure = (!response.is_finite() || response < min_response).then_some("low-score");
    let h = if failure.is_some() {
        IDENTITY
    } else {
        in_frames(&cv, &reference, &image)?
    };
    let transform = homography_value(reference.frame(), image.frame(), &h);
    ctx.set_output("valid", Value::Bool(failure.is_none()))?;
    ctx.set_output(
        "registration",
        registration_value("translation", transform.clone(), failure, response)?,
    )?;
    ctx.set_output("transform", transform)
}

fn ecc(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "ECC Registration";
    let template: Image = ctx.input("template")?;
    let image: Image = ctx.input("image")?;
    let (model, motion) = match ctx.input_variant("model")? {
        "translation" => ("translation", video::MOTION_TRANSLATION),
        "rigid" => ("rigid", video::MOTION_EUCLIDEAN),
        "affine" => ("affine", video::MOTION_AFFINE),
        "homography" => ("homography", video::MOTION_HOMOGRAPHY),
        other => {
            return Err(NodeError::invalid_input(format!(
                "{node}: ECC estimates translation, rigid, affine or homography, not {other}"
            ))
            .with_code("unsupported-model"));
        }
    };
    let iterations = int_param(
        ctx,
        "max_iterations",
        "Maximum Iterations",
        Some(1.0),
        Some(1000.0),
    )?;
    let epsilon = float_param(ctx, "epsilon", "Epsilon", Some(1e-12), Some(1.0))?;
    let smoothing = int_param(ctx, "smoothing", "Smoothing", Some(1.0), Some(31.0))?;
    let min_correlation = float_param(
        ctx,
        "min_correlation",
        "Minimum Correlation",
        Some(-1.0),
        Some(1.0),
    )?;
    if smoothing % 2 == 0 {
        return Err(
            NodeError::invalid_input(format!("{node}: Smoothing must be odd"))
                .with_code("invalid-kernel-size"),
        );
    }
    let t = float_mat(&template, node)?;
    let i = float_mat(&image, node)?;
    let rows = if motion == video::MOTION_HOMOGRAPHY {
        3
    } else {
        2
    };
    let mut warp = Mat::eye(rows, 3, core::CV_32F)
        .map_err(opencv_error)?
        .to_mat()
        .map_err(opencv_error)?;
    let criteria = TermCriteria::new(
        core::TermCriteria_COUNT + core::TermCriteria_EPS,
        iterations,
        epsilon,
    )
    .map_err(opencv_error)?;
    let result = video::find_transform_ecc(
        &t,
        &i,
        &mut warp,
        motion,
        criteria,
        &Mat::default(),
        smoothing,
    );
    let (failure, correlation) = match result {
        Ok(rho) if rho.is_finite() && rho >= min_correlation => (None, rho),
        Ok(rho) => (Some("low-score"), rho),
        // OpenCV signals divergence and non-convergence by an exception
        // (StsNoConv); that is a result, not a failed run.
        Err(e) if e.code == core::StsNoConv => (Some("not-converged"), 0.0),
        Err(e) => return Err(opencv_error(e)),
    };
    let h = if failure.is_some() {
        IDENTITY
    } else {
        let mut cv = IDENTITY;
        for r in 0..rows {
            for c in 0..3 {
                cv[(r * 3 + c) as usize] =
                    f64::from(*warp.at_2d::<f32>(r, c).map_err(opencv_error)?);
            }
        }
        in_frames(&cv, &template, &image)?
    };
    let transform = homography_value(template.frame(), image.frame(), &h);
    ctx.set_output("valid", Value::Bool(failure.is_none()))?;
    ctx.set_output(
        "registration",
        registration_value(model, transform.clone(), failure, correlation)?,
    )?;
    ctx.set_output("transform", transform)
}

// ---------------------------------------------------------------------

fn detector(
    id: &'static str,
    name: &str,
    description: &str,
    with_descriptors: bool,
) -> NodeDefinition {
    let mut d = NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
        .with_input(
            input("image", "Image", core_types::IMAGE)
                .with_description("gray8 or rgb8 (luma used)."),
        )
        .with_input(
            input("mask", "Mask", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null)
                .with_description(
                    "gray8 of the image's size and placement; features only where non-zero.",
                ),
        )
        .with_output(output(
            "keypoints",
            "Keypoints",
            Type::list(KEYPOINT.into()),
        ));
    if with_descriptors {
        d = d.with_output(output("descriptors", "Descriptors", DESCRIPTORS));
    }
    d.with_output(output("count", "Count", core_types::INT))
}

fn int_in(id: &'static str, name: &str, default: i64, lo: f64, hi: f64) -> InputDefinition {
    input(id, name, core_types::INT)
        .with_default(Literal::Int(default))
        .with_range(Some(lo), Some(hi))
}

fn float_in(id: &'static str, name: &str, default: f64) -> InputDefinition {
    input(id, name, core_types::FLOAT).with_default(Literal::Float(default))
}

const COMMON: &str = " Keypoints are `std.keypoint` values in the image's frame, strongest \
                      first; descriptor rows follow the keypoints.";

pub fn register(r: &mut Registrar) {
    r.register_type(ov_core::TypeDefinition::enumeration(
        TypeId::from_static("opencv.corner_response"),
        "Corner Response",
        "Which corner measure Corners ranks by.",
        vec![
            ov_core::EnumVariant::new(VariantId::from_static("shi_tomasi"), "Shi-Tomasi")
                .with_description("The smaller eigenvalue of the structure tensor."),
            ov_core::EnumVariant::new(VariantId::from_static("harris"), "Harris")
                .with_description("det − k · trace² of the structure tensor."),
        ],
    ));
    r.register_node(
        detector(
            "opencv.features2d.orb",
            "ORB Features",
            &format!(
                "Oriented FAST keypoints with rotated BRIEF descriptors (OpenCV `cv::ORB`, \
                 Harris score, WTA_K 2): binary, 256 bits, Hamming, algorithm `opencv.orb`. \
                 Rotation invariant, scale invariant over the pyramid levels.{COMMON}"
            ),
            true,
        )
        .with_input(int_in(
            "max_features",
            "Maximum Features",
            500,
            1.0,
            100_000.0,
        ))
        .with_input(float_in("scale_factor", "Scale Factor", 1.2).advanced())
        .with_input(int_in("levels", "Levels", 8, 1.0, 16.0).advanced())
        .with_input(int_in("fast_threshold", "FAST Threshold", 20, 1.0, 255.0))
        .with_input(int_in("patch_size", "Patch Size", 31, 3.0, 255.0).advanced()),
        stateless(orb),
    );
    r.register_node(
        detector(
            "opencv.features2d.sift",
            "SIFT Features",
            &format!(
                "Scale-invariant keypoints with gradient-histogram descriptors (OpenCV \
                 `cv::SIFT`, in the main module since the patent expired): float, 128 \
                 components, L2, algorithm `opencv.sift`. Maximum Features 0 keeps all.\
                 {COMMON}"
            ),
            true,
        )
        .with_input(int_in(
            "max_features",
            "Maximum Features",
            0,
            0.0,
            100_000.0,
        ))
        .with_input(int_in("octave_layers", "Octave Layers", 3, 1.0, 10.0).advanced())
        .with_input(float_in("contrast_threshold", "Contrast Threshold", 0.04))
        .with_input(float_in("edge_threshold", "Edge Threshold", 10.0).advanced())
        .with_input(float_in("sigma", "Sigma", 1.6).advanced()),
        stateless(sift),
    );
    r.register_node(
        detector(
            "opencv.features2d.akaze",
            "AKAZE Features",
            &format!(
                "Keypoints in a nonlinear scale space with modified-LDB descriptors (OpenCV \
                 `cv::AKAZE`, MLDB, 3 channels, full size): binary, 486 bits, Hamming, \
                 algorithm `opencv.akaze`. Maximum Features 0 keeps all.{COMMON}"
            ),
            true,
        )
        .with_input(float_in("threshold", "Threshold", 0.001))
        .with_input(int_in("octaves", "Octaves", 4, 1.0, 8.0).advanced())
        .with_input(int_in("octave_layers", "Octave Layers", 4, 1.0, 8.0).advanced())
        .with_input(int_in(
            "max_features",
            "Maximum Features",
            0,
            0.0,
            100_000.0,
        )),
        stateless(akaze),
    );
    r.register_node(
        detector(
            "opencv.features2d.brisk",
            "BRISK Features",
            &format!(
                "Binary robust invariant scalable keypoints (OpenCV `cv::BRISK`): binary, 512 \
                 bits, Hamming, algorithm `opencv.brisk`.{COMMON}"
            ),
            true,
        )
        .with_input(int_in("threshold", "Threshold", 30, 1.0, 255.0))
        .with_input(int_in("octaves", "Octaves", 3, 0.0, 8.0).advanced())
        .with_input(float_in("pattern_scale", "Pattern Scale", 1.0).advanced()),
        stateless(brisk),
    );
    r.register_node(
        detector(
            "opencv.features2d.fast",
            "FAST Corners",
            &format!(
                "Corners by the FAST segment test (OpenCV `cv::FastFeatureDetector`, 9 of 16): \
                 keypoints only, without orientation or descriptors. Non-maximum Suppression keeps \
                 a corner only if its score is strictly above all eight neighbours: on \
                 perfectly sharp synthetic corners whole plateaus of equal score vanish.{COMMON}"
            ),
            false,
        )
        .with_input(int_in("threshold", "Threshold", 10, 1.0, 255.0))
        .with_input(
            input(
                "nonmax_suppression",
                "Non-maximum Suppression",
                core_types::BOOL,
            )
            .with_default(Literal::Bool(true)),
        ),
        stateless(fast),
    );
    r.register_node(
        detector(
            "opencv.features2d.corners",
            "Corners",
            &format!(
                "Strong corners by the Shi-Tomasi or Harris measure (OpenCV `cv::GFTTDetector`, \
                 as `goodFeaturesToTrack`): at most Maximum Corners, each at least Minimum \
                 Distance (pixels) from a stronger one, at least Quality Level × the strongest \
                 response. Response is the corner measure; Size is Block Size. Keypoints \
                 only.{COMMON}"
            ),
            false,
        )
        .with_input(int_in(
            "max_corners",
            "Maximum Corners",
            100,
            1.0,
            100_000.0,
        ))
        .with_input(float_in("quality", "Quality Level", 0.01))
        .with_input(float_in("min_distance", "Minimum Distance", 10.0))
        .with_input(int_in("block_size", "Block Size", 3, 2.0, 31.0).advanced())
        .with_input(
            input(
                "response",
                "Response",
                TypeId::from_static("opencv.corner_response"),
            )
            .with_default(Literal::String("shi_tomasi".into())),
        )
        .with_input(float_in("harris_k", "Harris k", 0.04).advanced()),
        stateless(gftt),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.phase_correlate"),
            "Phase Correlation",
        )
        .with_description(
            "The translation between two images of the same size from the peak of their \
             normalised cross-power spectrum (OpenCV `cv::phaseCorrelate`, subpixel), as a \
             registration from the reference's frame to the image's: where content of the \
             reference appears in the image. Score is the peak response (0–1; not a \
             probability); below Minimum Response the result is invalid (`low-score`). Window \
             applies a Hann window against edge effects. gray8 or gray32f. Shifts beyond half \
             the image size wrap around.",
        )
        .with_category(CATEGORY)
        .with_input(input("reference", "Reference", core_types::IMAGE))
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("window", "Window", core_types::BOOL).with_default(Literal::Bool(true)))
        .with_input(float_in("min_response", "Minimum Response", 0.1))
        .with_output(output("valid", "Valid", core_types::BOOL))
        .with_output(output("registration", "Registration", REGISTRATION))
        .with_output(output("transform", "Transform", HOMOGRAPHY)),
        stateless(phase_correlate),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.video.find_transform_ecc"),
            "ECC Registration",
        )
        .with_description(
            "Intensity-based alignment maximising the enhanced correlation coefficient \
             (OpenCV `cv::findTransformECC`), starting from the identity: the transform from \
             the template's frame to the image's for translation, rigid, affine or homography \
             (similarity is not an ECC model: `unsupported-model`). Iterative and bounded by \
             Maximum Iterations and Epsilon; it converges for small misalignments only. Not \
             converging is a result (`not-converged`), as is a correlation below Minimum \
             Correlation (`low-score`). Score is the correlation coefficient (−1 to 1). gray8 \
             or gray32f, smoothed by a Gaussian of size Smoothing first.",
        )
        .with_category(CATEGORY)
        .with_input(input("template", "Template", core_types::IMAGE))
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("model", "Model", MODEL).with_default(Literal::String("affine".into())))
        .with_input(int_in(
            "max_iterations",
            "Maximum Iterations",
            100,
            1.0,
            1000.0,
        ))
        .with_input(float_in("epsilon", "Epsilon", 1e-6).advanced())
        .with_input(int_in("smoothing", "Smoothing", 5, 1.0, 31.0).advanced())
        .with_input(float_in("min_correlation", "Minimum Correlation", 0.8))
        .with_output(output("valid", "Valid", core_types::BOOL))
        .with_output(output("registration", "Registration", REGISTRATION))
        .with_output(output("transform", "Transform", HOMOGRAPHY)),
        stateless(ecc),
    );
}
