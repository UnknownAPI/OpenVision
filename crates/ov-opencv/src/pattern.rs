//! Rotation- and scale-aware intensity pattern matching (M6-F, ADR 0041):
//! a `std.pattern_model` (prepared by `std.pattern.train`) searched in an
//! image by normalised cross-correlation (OpenCV `cv::matchTemplate`,
//! TM_CCOEFF_NORMED with a mask) over a bounded grid of angles and scales,
//! with non-maximum suppression, subpixel position and angle refinement.

use opencv::core::{self, Mat, Point, Rect, Scalar, Size};
use opencv::imgproc;
use opencv::prelude::*;
use ov_core::{
    Affine2, ExecContext, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeId, UnitDefinition,
    UnitId, Value, core_types, stateless,
};

use crate::adapter::{float_param, int_param};
use crate::interop::{lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Pattern";
const MODEL: TypeId = TypeId::from_static("std.pattern_model");
const MATCH: TypeId = TypeId::from_static("std.pattern_match");
const POINT: TypeId = TypeId::from_static("std.point2d");
const TRANSFORM: TypeId = TypeId::from_static("std.transform2d");
const ANGLE: TypeId = TypeId::from_static("std.angle");

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("a pattern model without `{name}`")))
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

fn owned(image: &Image) -> Result<Mat, NodeError> {
    lend(image, |m, _| m.try_clone().map_err(opencv_error))
}

/// One template pose: the rotated, scaled template and its mask on a
/// canvas, and where the pattern origin lies on it (OpenCV coordinates).
struct Pose {
    angle: f64,
    scale: f64,
    template: Mat,
    mask: Mat,
    origin: (f64, f64),
}

fn pose(
    template: &Mat,
    mask: &Mat,
    origin: (f64, f64),
    angle: f64,
    scale: f64,
) -> Result<Pose, NodeError> {
    let (w, h) = (f64::from(template.cols()), f64::from(template.rows()));
    let (s, c) = angle.to_radians().sin_cos();
    let (a, b, cc, d) = (scale * c, -scale * s, scale * s, scale * c);
    let map = |x: f64, y: f64| {
        (
            a * (x - origin.0) + b * (y - origin.1),
            cc * (x - origin.0) + d * (y - origin.1),
        )
    };
    let corners = [
        map(-0.5, -0.5),
        map(w - 0.5, -0.5),
        map(w - 0.5, h - 0.5),
        map(-0.5, h - 0.5),
    ];
    let min_x = corners.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let min_y = corners.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max_x = corners.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let max_y = corners.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let (cw, ch) = ((max_x - min_x).ceil() as i32, (max_y - min_y).ceil() as i32);
    let (tx, ty) = (-min_x - 0.5, -min_y - 0.5);
    let m = Mat::from_slice_2d(&[
        [a, b, tx - a * origin.0 - b * origin.1],
        [cc, d, ty - cc * origin.0 - d * origin.1],
    ])
    .map_err(opencv_error)?;
    let size = Size::new(cw.max(1), ch.max(1));
    let mut rotated = Mat::default();
    imgproc::warp_affine(
        template,
        &mut rotated,
        &m,
        size,
        imgproc::INTER_LINEAR,
        core::BORDER_CONSTANT,
        Scalar::all(0.0),
    )
    .map_err(opencv_error)?;
    let mut rotated_mask = Mat::default();
    imgproc::warp_affine(
        mask,
        &mut rotated_mask,
        &m,
        size,
        imgproc::INTER_NEAREST,
        core::BORDER_CONSTANT,
        Scalar::all(0.0),
    )
    .map_err(opencv_error)?;
    Ok(Pose {
        angle,
        scale,
        template: rotated,
        mask: rotated_mask,
        origin: (tx, ty),
    })
}

/// The score map of a pose over `image` (non-finite values set to −1).
fn scores(image: &Mat, pose: &Pose) -> Result<Mat, NodeError> {
    let mut result = Mat::default();
    imgproc::match_template(
        image,
        &pose.template,
        &mut result,
        imgproc::TM_CCOEFF_NORMED,
        &pose.mask,
    )
    .map_err(opencv_error)?;
    let (rows, cols) = (result.rows(), result.cols());
    for y in 0..rows {
        for v in result
            .at_row_mut::<f32>(y)
            .map_err(opencv_error)?
            .iter_mut()
            .take(cols as usize)
        {
            if !v.is_finite() || *v > 1.0001 {
                *v = -1.0;
            }
        }
    }
    Ok(result)
}

/// Parabolic offset of a peak from three samples, within ±½.
fn parabola(l: f64, c: f64, r: f64) -> f64 {
    let denominator = l - 2.0 * c + r;
    if denominator >= 0.0 {
        0.0
    } else {
        (0.5 * (l - r) / denominator).clamp(-0.5, 0.5)
    }
}

struct Found {
    /// Origin in OpenCV pixel coordinates of the image.
    x: f64,
    y: f64,
    score: f64,
    pose: usize,
}

/// The best score of `pose` with its origin within one pixel of (x, y).
fn score_near(image: &Mat, pose: &Pose, x: f64, y: f64) -> Result<Option<f64>, NodeError> {
    let (u, v) = (
        (x - pose.origin.0).round() as i32 - 1,
        (y - pose.origin.1).round() as i32 - 1,
    );
    let (w, h) = (pose.template.cols() + 2, pose.template.rows() + 2);
    if u < 0 || v < 0 || u + w > image.cols() || v + h > image.rows() {
        return Ok(None);
    }
    let window = Mat::roi(image, Rect::new(u, v, w, h)).map_err(opencv_error)?;
    let map = scores(&window.try_clone().map_err(opencv_error)?, pose)?;
    let mut best = f64::MIN;
    core::min_max_loc(&map, None, Some(&mut best), None, None, &core::no_array())
        .map_err(opencv_error)?;
    Ok(Some(best))
}

fn find_pattern(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Find Pattern";
    let image: Image = ctx.input("image")?;
    require_format(&image, &[PixelFormat::Gray8], node)?;
    let model = ctx.input_value("model")?.clone();
    let name = match field(&model, "name")? {
        Value::String(s) => s.to_string(),
        _ => return Err(NodeError::internal("a model name that is not text")),
    };
    let Value::Image(template) = field(&model, "template")? else {
        return Err(NodeError::internal("a template that is not an image"));
    };
    let model_frame = template.frame().to_owned();
    let min_angle = float_param(ctx, "min_angle", "Minimum Angle", Some(-360.0), Some(360.0))?;
    let max_angle = float_param(ctx, "max_angle", "Maximum Angle", Some(-360.0), Some(360.0))?;
    let angle_step = float_param(ctx, "angle_step", "Angle Step", Some(0.05), Some(90.0))?;
    let min_scale = float_param(ctx, "min_scale", "Minimum Scale", Some(0.1), Some(10.0))?;
    let max_scale = float_param(ctx, "max_scale", "Maximum Scale", Some(0.1), Some(10.0))?;
    let scale_step = float_param(ctx, "scale_step", "Scale Step", Some(0.001), Some(1.0))?;
    let min_score = float_param(ctx, "min_score", "Minimum Score", Some(-1.0), Some(1.0))?;
    let max_matches = int_param(
        ctx,
        "max_matches",
        "Maximum Matches",
        Some(1.0),
        Some(1000.0),
    )? as usize;
    let max_poses = int_param(
        ctx,
        "max_poses",
        "Maximum Poses",
        Some(1.0),
        Some(100_000.0),
    )? as usize;
    if max_angle < min_angle || max_scale < min_scale {
        return Err(
            NodeError::invalid_input(format!("{node}: a maximum is below its minimum"))
                .with_code("invalid-range"),
        );
    }
    let steps = |lo: f64, hi: f64, step: f64| -> Vec<f64> {
        let n = ((hi - lo) / step + 1e-9).floor() as usize;
        (0..=n).map(|i| lo + i as f64 * step).collect()
    };
    let angles = steps(min_angle, max_angle, angle_step);
    let scales = steps(min_scale, max_scale, scale_step);
    if angles.len() * scales.len() > max_poses {
        return Err(NodeError::invalid_input(format!(
            "{node}: {} angles × {} scales are {} poses, more than Maximum Poses ({max_poses})",
            angles.len(),
            scales.len(),
            angles.len() * scales.len()
        ))
        .with_code("too-many-poses"));
    }
    let tmat = owned(template)?;
    let mask = match field(&model, "mask")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(m)) => owned(m)?,
            _ => Mat::new_rows_cols_with_default(
                tmat.rows(),
                tmat.cols(),
                core::CV_8UC1,
                Scalar::all(255.0),
            )
            .map_err(opencv_error)?,
        },
        _ => return Err(NodeError::internal("a mask that is not optional")),
    };
    // The origin in template OpenCV coordinates: (0, 0) of the model frame.
    let to_model = template.spatial().to_frame;
    let back = to_model.inverse().ok_or_else(|| {
        NodeError::invalid_input(format!("{node}: the model's placement is degenerate"))
    })?;
    let (ox, oy) = back.apply(0.0, 0.0);
    let origin = (ox - 0.5, oy - 0.5);
    let src = owned(&image)?;
    let min_distance = {
        let v = float_param(ctx, "min_distance", "Minimum Distance", Some(0.0), None)?;
        if v > 0.0 {
            v
        } else {
            f64::from(tmat.cols().min(tmat.rows())) / 2.0
        }
    };
    let mut poses = Vec::with_capacity(angles.len() * scales.len());
    let mut candidates: Vec<Found> = Vec::new();
    let mut subpixel: Vec<(f64, f64)> = Vec::new();
    for &scale in &scales {
        for &angle in &angles {
            if ctx.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            let p = pose(&tmat, &mask, origin, angle, scale)?;
            if p.template.cols() > src.cols() || p.template.rows() > src.rows() {
                continue;
            }
            let mut map = scores(&src, &p)?;
            let index = poses.len();
            for _ in 0..max_matches {
                let (mut best, mut at) = (f64::MIN, Point::default());
                core::min_max_loc(
                    &map,
                    None,
                    Some(&mut best),
                    None,
                    Some(&mut at),
                    &core::no_array(),
                )
                .map_err(opencv_error)?;
                if best < min_score {
                    break;
                }
                let sample = |x: i32, y: i32| -> f64 {
                    if x < 0 || y < 0 || x >= map.cols() || y >= map.rows() {
                        return best;
                    }
                    map.at_2d::<f32>(y, x)
                        .map(|v| f64::from(*v))
                        .unwrap_or(best)
                };
                let dx = parabola(sample(at.x - 1, at.y), best, sample(at.x + 1, at.y));
                let dy = parabola(sample(at.x, at.y - 1), best, sample(at.x, at.y + 1));
                candidates.push(Found {
                    x: f64::from(at.x) + p.origin.0,
                    y: f64::from(at.y) + p.origin.1,
                    score: best,
                    pose: index,
                });
                subpixel.push((dx, dy));
                let r = min_distance.ceil() as i32;
                imgproc::rectangle(
                    &mut map,
                    Rect::new(at.x - r, at.y - r, 2 * r + 1, 2 * r + 1),
                    Scalar::all(-2.0),
                    -1,
                    imgproc::LINE_8,
                    0,
                )
                .map_err(opencv_error)?;
            }
            poses.push(p);
        }
    }
    // Non-maximum suppression across poses: best first, deterministic.
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&candidates[i], &candidates[j]);
        b.score
            .total_cmp(&a.score)
            .then(a.pose.cmp(&b.pose))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    });
    let mut accepted: Vec<usize> = Vec::new();
    for i in order {
        let c = &candidates[i];
        if accepted
            .iter()
            .all(|&j| (candidates[j].x - c.x).hypot(candidates[j].y - c.y) >= min_distance)
        {
            accepted.push(i);
            if accepted.len() == max_matches {
                break;
            }
        }
    }
    let to_image = image.spatial().to_frame;
    let frame = image.frame().to_owned();
    let mut values = Vec::with_capacity(accepted.len());
    for (rank, &i) in accepted.iter().enumerate() {
        let c = &candidates[i];
        let p = &poses[c.pose];
        let (x, y) = (c.x + subpixel[i].0, c.y + subpixel[i].1);
        // Angle refinement between the neighbouring angle steps.
        let mut angle = p.angle;
        if angles.len() > 1 {
            let near = |delta: f64| -> Result<Option<f64>, NodeError> {
                let q = pose(&tmat, &mask, origin, p.angle + delta, p.scale)?;
                score_near(&src, &q, x, y)
            };
            if let (Some(l), Some(r)) = (near(-angle_step)?, near(angle_step)?) {
                angle += parabola(l, c.score, r) * angle_step;
            }
        }
        // Model frame → image frame: template pixel → (pose) → image pixel
        // → image frame.
        let (s, co) = angle.to_radians().sin_cos();
        let pixel = Affine2 {
            a: p.scale * co,
            b: -p.scale * s,
            c: p.scale * s,
            d: p.scale * co,
            tx: x + 0.5 - p.scale * (co * (origin.0 + 0.5) - s * (origin.1 + 0.5)),
            ty: y + 0.5 - p.scale * (s * (origin.0 + 0.5) + co * (origin.1 + 0.5)),
        };
        let full = back.then(&pixel).then(&to_image);
        let (px, py) = full.apply(0.0, 0.0);
        let theta = full.c.atan2(full.a);
        let scale = (full.a * full.d - full.b * full.c).abs().sqrt();
        let pose_value = Value::structure(
            TRANSFORM,
            vec![
                f("from", Value::String(model_frame.as_str().into())),
                f("to", Value::String(frame.as_str().into())),
                f("x", Value::Float(px)),
                f("y", Value::Float(py)),
                f("angle", degrees(theta.to_degrees())),
                f("scale", Value::Float(scale)),
            ],
        );
        values.push(Value::structure(
            MATCH,
            vec![
                f("model", Value::String(name.as_str().into())),
                f(
                    "position",
                    Value::structure(
                        POINT,
                        vec![
                            f("x", Value::Float(px)),
                            f("y", Value::Float(py)),
                            f("frame", Value::String(frame.as_str().into())),
                        ],
                    ),
                ),
                f("angle", degrees(theta.to_degrees())),
                f("scale", Value::Float(scale)),
                f("score", Value::Float(c.score)),
                f("pose", pose_value),
                f("rank", Value::Int(rank as i64)),
            ],
        ));
    }
    let count = values.len() as i64;
    let best = values.first().cloned();
    ctx.set_output(
        "matches",
        Value::list(MATCH.into(), values).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("count", Value::Int(count))?;
    ctx.set_output("found", Value::Bool(count > 0))?;
    ctx.set_output(
        "best",
        match best {
            Some(b) => Value::some(b),
            None => Value::none(MATCH.into()),
        },
    )
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn float_in(id: &'static str, name: &str, default: f64) -> InputDefinition {
    input(id, name, core_types::FLOAT).with_default(Literal::Float(default))
}

pub fn register(r: &mut Registrar) {
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.find_pattern"),
            "Find Pattern",
        )
        .with_description(
            "Searches a gray8 image for a pattern model (Train Pattern) by normalised \
                 cross-correlation (OpenCV `cv::matchTemplate`, TM_CCOEFF_NORMED with the \
                 model's mask) at every angle from Minimum to Maximum Angle by Angle Step and \
                 every scale from Minimum to Maximum Scale by Scale Step. The poses are \
                 bounded by Maximum Poses (`too-many-poses`) and cancellation is checked per \
                 pose. Matches scoring at least Minimum Score are kept best first, at least \
                 Minimum Distance pixels apart (0: half the template's smaller side), at most \
                 Maximum Matches; positions are refined to subpixel by a parabola on the score \
                 map, angles by a parabola over the neighbouring angle steps. Each match gives \
                 the pattern origin, angle, scale, score (not a probability) and the pose from \
                 the model's frame to the image's, for a fixture. Finding nothing is a result \
                 (Found false). To search a region, crop the image first: positions stay in \
                 its frame.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("model", "Model", MODEL))
        .with_input(float_in("min_angle", "Minimum Angle", 0.0).with_description("Degrees."))
        .with_input(float_in("max_angle", "Maximum Angle", 0.0).with_description("Degrees."))
        .with_input(float_in("angle_step", "Angle Step", 1.0).with_description("Degrees."))
        .with_input(float_in("min_scale", "Minimum Scale", 1.0).advanced())
        .with_input(float_in("max_scale", "Maximum Scale", 1.0).advanced())
        .with_input(float_in("scale_step", "Scale Step", 0.05).advanced())
        .with_input(float_in("min_score", "Minimum Score", 0.7))
        .with_input(
            input("max_matches", "Maximum Matches", core_types::INT)
                .with_default(Literal::Int(1))
                .with_range(Some(1.0), Some(1000.0)),
        )
        .with_input(float_in("min_distance", "Minimum Distance", 0.0).advanced())
        .with_input(
            input("max_poses", "Maximum Poses", core_types::INT)
                .with_default(Literal::Int(3600))
                .advanced(),
        )
        .with_output(output("matches", "Matches", Type::list(MATCH.into())))
        .with_output(output("best", "Best", Type::optional(MATCH.into())))
        .with_output(output("found", "Found", core_types::BOOL))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(find_pattern),
    );
}
