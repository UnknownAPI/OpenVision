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
    // The origin keeps its fractional position on every canvas, so that
    // the scores of all poses are sampled at the same subpixel phase.
    let phase = |o: f64, min: f64| {
        let least = -min - 0.5;
        let t = least.floor() + (o - o.floor());
        if t < least { t + 1.0 } else { t }
    };
    let (tx, ty) = (phase(origin.0, min_x), phase(origin.1, min_y));
    let (cw, ch) = (
        (max_x - min_x).ceil() as i32 + 1,
        (max_y - min_y).ceil() as i32 + 1,
    );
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

/// A match before conversion: the origin in OpenCV coordinates of the
/// full-resolution image (subpixel), the angle, scale and score.
struct Located {
    x: f64,
    y: f64,
    angle: f64,
    scale: f64,
    score: f64,
}

/// A peak of a score map: where, its score and its subpixel offsets.
type Peak = (Point, f64, f64, f64);

/// Local maxima of a score map, at least `min_score`, at most `count`, each
/// suppressing a square of `radius` around it. The map is overwritten.
fn peaks(map: &mut Mat, min_score: f64, count: usize, radius: f64) -> Result<Vec<Peak>, NodeError> {
    let mut found = Vec::new();
    for _ in 0..count {
        let (mut best, mut at) = (f64::MIN, Point::default());
        core::min_max_loc(
            &*map,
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
        let (dx, dy) = subpixel(map, at, best);
        found.push((at, best, dx, dy));
        let r = radius.ceil().max(1.0) as i32;
        imgproc::rectangle(
            map,
            Rect::new(at.x - r, at.y - r, 2 * r + 1, 2 * r + 1),
            Scalar::all(-2.0),
            -1,
            imgproc::LINE_8,
            0,
        )
        .map_err(opencv_error)?;
    }
    Ok(found)
}

/// Parabolic subpixel offsets of the peak of a score map at `at`.
fn subpixel(map: &Mat, at: Point, best: f64) -> (f64, f64) {
    let sample = |x: i32, y: i32| -> f64 {
        if x < 0 || y < 0 || x >= map.cols() || y >= map.rows() {
            return best;
        }
        map.at_2d::<f32>(y, x)
            .map(|v| f64::from(*v))
            .unwrap_or(best)
    };
    (
        parabola(sample(at.x - 1, at.y), best, sample(at.x + 1, at.y)),
        parabola(sample(at.x, at.y - 1), best, sample(at.x, at.y + 1)),
    )
}

/// Where a window search found a pose: (x, y, score, dx, dy).
type Window = (f64, f64, f64, f64, f64);

/// The best position of a pose with its origin within `r` pixels of
/// (x, y), in OpenCV coordinates of the image: (x, y, score, dx, dy), the
/// subpixel offsets apart. None when the window leaves the image.
fn search_window(
    image: &Mat,
    pose: &Pose,
    x: f64,
    y: f64,
    r: i32,
) -> Result<Option<Window>, NodeError> {
    let (tw, th) = (pose.template.cols(), pose.template.rows());
    let u0 = (x - pose.origin.0).round() as i32 - r;
    let v0 = (y - pose.origin.1).round() as i32 - r;
    let (u, v) = (u0.max(0), v0.max(0));
    let u1 = (u0 + tw + 2 * r).min(image.cols());
    let v1 = (v0 + th + 2 * r).min(image.rows());
    if u1 - u < tw || v1 - v < th {
        return Ok(None);
    }
    let window = Mat::roi(image, Rect::new(u, v, u1 - u, v1 - v))
        .map_err(opencv_error)?
        .try_clone()
        .map_err(opencv_error)?;
    let map = scores(&window, pose)?;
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
    let (dx, dy) = subpixel(&map, at, best);
    Ok(Some((
        f64::from(u + at.x) + pose.origin.0,
        f64::from(v + at.y) + pose.origin.1,
        best,
        dx,
        dy,
    )))
}

/// Evenly spaced values from `lo` to `hi`, both included, at most `step`
/// apart.
fn grid(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    if hi <= lo {
        return vec![lo];
    }
    let n = ((hi - lo) / step - 1e-9).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| lo + (hi - lo) * i as f64 / n as f64)
        .collect()
}

/// Values from `center` by `step` to either side, up to `reach` away and
/// within `lo`..=`hi`, the centre included.
fn around(center: f64, reach: f64, step: f64, lo: f64, hi: f64) -> Vec<f64> {
    let n = (reach / step + 1e-9).ceil() as i64;
    (-n..=n)
        .map(|i| center + i as f64 * step)
        .filter(|v| *v >= lo - 1e-9 && *v <= hi + 1e-9)
        .collect()
}

/// The values of the input grid: from `lo` by `step` up to `hi`.
fn grid_steps(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let n = ((hi - lo) / step + 1e-9).floor() as usize;
    (0..=n).map(|i| lo + i as f64 * step).collect()
}

/// Suppression across poses: best first (ties by position, angle and
/// scale), at least `distance` apart, at most `limit`.
fn suppress(mut found: Vec<Located>, distance: f64, limit: usize) -> Vec<Located> {
    found.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
            .then(a.angle.total_cmp(&b.angle))
            .then(a.scale.total_cmp(&b.scale))
    });
    let mut kept: Vec<Located> = Vec::new();
    for c in found {
        if kept.len() == limit {
            break;
        }
        if kept
            .iter()
            .all(|k| (k.x - c.x).hypot(k.y - c.y) >= distance)
        {
            kept.push(c);
        }
    }
    kept
}

/// The automatic number of pyramid levels: halve while the template's
/// smaller side stays at least 12 pixels, at most 4 times.
fn automatic_levels(template: &Mat) -> usize {
    let side = template.cols().min(template.rows());
    let mut levels = 0;
    while levels < 4 && side >> (levels + 1) >= 12 {
        levels += 1;
    }
    levels
}

/// What the search needs from the node's inputs.
struct Search<'a> {
    src: &'a Mat,
    template: &'a Mat,
    mask: &'a Mat,
    origin: (f64, f64),
    min_angle: f64,
    max_angle: f64,
    angle_step: f64,
    min_scale: f64,
    max_scale: f64,
    scale_step: f64,
    min_score: f64,
    max_matches: usize,
    min_distance: f64,
}

impl Search<'_> {
    /// The refined angle at a located position: a parabola over the scores
    /// one Angle Step to either side.
    fn refine_angle(&self, c: &Located) -> Result<f64, NodeError> {
        if self.max_angle <= self.min_angle {
            return Ok(c.angle);
        }
        let near = |delta: f64| -> Result<Option<f64>, NodeError> {
            let q = pose(
                self.template,
                self.mask,
                self.origin,
                c.angle + delta,
                c.scale,
            )?;
            Ok(search_window(self.src, &q, c.x, c.y, 1)?.map(|r| r.2))
        };
        Ok(match (near(-self.angle_step)?, near(self.angle_step)?) {
            (Some(l), Some(r)) => c.angle + parabola(l, c.score, r) * self.angle_step,
            _ => c.angle,
        })
    }

    /// Every pose of the input grid correlated over the whole image.
    fn exhaustive(&self, ctx: &ExecContext<'_>) -> Result<Vec<Located>, NodeError> {
        let mut candidates = Vec::new();
        for &scale in &grid_steps(self.min_scale, self.max_scale, self.scale_step) {
            for &angle in &grid_steps(self.min_angle, self.max_angle, self.angle_step) {
                if ctx.is_cancelled() {
                    return Err(NodeError::cancelled());
                }
                let p = pose(self.template, self.mask, self.origin, angle, scale)?;
                if p.template.cols() > self.src.cols() || p.template.rows() > self.src.rows() {
                    continue;
                }
                let mut map = scores(self.src, &p)?;
                for (at, score, dx, dy) in peaks(
                    &mut map,
                    self.min_score,
                    self.max_matches,
                    self.min_distance,
                )? {
                    candidates.push(Located {
                        x: f64::from(at.x) + p.origin.0 + dx,
                        y: f64::from(at.y) + p.origin.1 + dy,
                        angle,
                        scale,
                        score,
                    });
                }
            }
        }
        let mut out = suppress(candidates, self.min_distance, self.max_matches);
        for c in &mut out {
            c.angle = self.refine_angle(c)?;
        }
        Ok(out)
    }

    /// Coarse to fine over an image pyramid of `levels` levels above the
    /// full resolution: every pose at the top level (angle and scale steps
    /// set by the template's size there, never finer than the inputs'),
    /// then each candidate refined level by level in a window of two pixels
    /// and one coarser step around it.
    fn pyramid(&self, levels: usize, ctx: &ExecContext<'_>) -> Result<Vec<Located>, NodeError> {
        let mut images = vec![self.src.try_clone().map_err(opencv_error)?];
        let mut templates = vec![self.template.try_clone().map_err(opencv_error)?];
        let mut masks = vec![self.mask.try_clone().map_err(opencv_error)?];
        let mut origins = vec![self.origin];
        for k in 1..=levels {
            let mut image = Mat::default();
            imgproc::pyr_down(
                &images[k - 1],
                &mut image,
                Size::default(),
                core::BORDER_DEFAULT,
            )
            .map_err(opencv_error)?;
            let mut template = Mat::default();
            imgproc::pyr_down(
                &templates[k - 1],
                &mut template,
                Size::default(),
                core::BORDER_DEFAULT,
            )
            .map_err(opencv_error)?;
            let mut mask = Mat::default();
            imgproc::resize(
                &masks[k - 1],
                &mut mask,
                template.size().map_err(opencv_error)?,
                0.0,
                0.0,
                imgproc::INTER_NEAREST,
            )
            .map_err(opencv_error)?;
            let o = origins[k - 1];
            origins.push(((o.0 + 0.5) / 2.0 - 0.5, (o.1 + 0.5) / 2.0 - 0.5));
            images.push(image);
            templates.push(template);
            masks.push(mask);
        }
        // The template's reach from its origin sets the steps per level.
        let (w, h) = (
            f64::from(self.template.cols()),
            f64::from(self.template.rows()),
        );
        let reach = [
            (-0.5, -0.5),
            (w - 0.5, -0.5),
            (-0.5, h - 0.5),
            (w - 0.5, h - 0.5),
        ]
        .iter()
        .map(|(x, y)| (x - self.origin.0).hypot(y - self.origin.1))
        .fold(1.0, f64::max);
        let step = |k: usize| {
            let r = (reach / f64::from(1u32 << k)).max(1.0);
            (
                self.angle_step.max((1.0 / r).to_degrees()),
                self.scale_step.max(1.0 / r),
            )
        };
        let top = levels;
        let (angle_step, scale_step) = step(top);
        let factor = f64::from(1u32 << top);
        // Scores on the reduced image are lower between grid steps.
        let relaxed = (self.min_score - 0.25).max(-1.0);
        let mut candidates = Vec::new();
        for &scale in &grid(self.min_scale, self.max_scale, scale_step) {
            for &angle in &grid(self.min_angle, self.max_angle, angle_step) {
                if ctx.is_cancelled() {
                    return Err(NodeError::cancelled());
                }
                let p = pose(&templates[top], &masks[top], origins[top], angle, scale)?;
                if p.template.cols() > images[top].cols() || p.template.rows() > images[top].rows()
                {
                    continue;
                }
                let mut map = scores(&images[top], &p)?;
                for (at, score, _, _) in peaks(
                    &mut map,
                    relaxed,
                    self.max_matches + 2,
                    self.min_distance / factor,
                )? {
                    candidates.push(Located {
                        x: f64::from(at.x) + p.origin.0,
                        y: f64::from(at.y) + p.origin.1,
                        angle,
                        scale,
                        score,
                    });
                }
            }
        }
        let candidates = suppress(
            candidates,
            (self.min_distance / factor).max(1.0),
            3 * self.max_matches + 5,
        );
        let mut refined = Vec::new();
        'candidates: for mut c in candidates {
            let mut offsets = (0.0, 0.0);
            for k in (0..top).rev() {
                let (coarse_angle, coarse_scale) = step(k + 1);
                let (angle_step, scale_step) = step(k);
                let (x, y) = (2.0 * c.x + 0.5, 2.0 * c.y + 0.5);
                let angles = around(
                    c.angle,
                    coarse_angle,
                    angle_step,
                    self.min_angle,
                    self.max_angle,
                );
                let scales = around(
                    c.scale,
                    coarse_scale,
                    scale_step,
                    self.min_scale,
                    self.max_scale,
                );
                let mut best: Option<(Located, (f64, f64))> = None;
                for &scale in &scales {
                    for &angle in &angles {
                        if ctx.is_cancelled() {
                            return Err(NodeError::cancelled());
                        }
                        let p = pose(&templates[k], &masks[k], origins[k], angle, scale)?;
                        if let Some((x, y, score, dx, dy)) = search_window(&images[k], &p, x, y, 2)?
                            && best.as_ref().is_none_or(|(b, _)| score > b.score)
                        {
                            best = Some((
                                Located {
                                    x,
                                    y,
                                    angle,
                                    scale,
                                    score,
                                },
                                (dx, dy),
                            ));
                        }
                    }
                }
                match best {
                    Some((b, o)) => {
                        c = b;
                        offsets = o;
                    }
                    None => continue 'candidates,
                }
            }
            if c.score < self.min_score {
                continue;
            }
            c.x += offsets.0;
            c.y += offsets.1;
            c.angle = self.refine_angle(&c)?;
            refined.push(c);
        }
        Ok(suppress(refined, self.min_distance, self.max_matches))
    }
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
    let levels = int_param(ctx, "levels", "Pyramid Levels", Some(-1.0), Some(6.0))?;
    if max_angle < min_angle || max_scale < min_scale {
        return Err(
            NodeError::invalid_input(format!("{node}: a maximum is below its minimum"))
                .with_code("invalid-range"),
        );
    }
    let angles = grid_steps(min_angle, max_angle, angle_step).len();
    let scales = grid_steps(min_scale, max_scale, scale_step).len();
    if angles * scales > max_poses {
        return Err(NodeError::invalid_input(format!(
            "{node}: {angles} angles × {scales} scales are {} poses, more than Maximum Poses ({max_poses})",
            angles * scales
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
    let search = Search {
        src: &src,
        template: &tmat,
        mask: &mask,
        origin,
        min_angle,
        max_angle,
        angle_step,
        min_scale,
        max_scale,
        scale_step,
        min_score,
        max_matches,
        min_distance,
    };
    let levels = if levels < 0 {
        automatic_levels(&tmat)
    } else {
        levels as usize
    };
    let located = if levels == 0 {
        search.exhaustive(ctx)?
    } else {
        search.pyramid(levels, ctx)?
    };
    let to_image = image.spatial().to_frame;
    let frame = image.frame().to_owned();
    let source = image.source();
    let mut values = Vec::with_capacity(located.len());
    for (rank, c) in located.iter().enumerate() {
        // Model frame → image frame: template pixel → (pose) → image pixel
        // → image frame.
        let (s, co) = c.angle.to_radians().sin_cos();
        let pixel = Affine2 {
            a: c.scale * co,
            b: -c.scale * s,
            c: c.scale * s,
            d: c.scale * co,
            tx: c.x + 0.5 - c.scale * (co * (origin.0 + 0.5) - s * (origin.1 + 0.5)),
            ty: c.y + 0.5 - c.scale * (s * (origin.0 + 0.5) + co * (origin.1 + 0.5)),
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
                f("source", Value::Int(source as i64)),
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
                 pose. With Pyramid Levels above 0 (automatic by default) the poses are first \
                 searched on a reduced image, with steps set by the template's size there, and \
                 each candidate is refined level by level around its position. Matches scoring at least Minimum Score are kept best first, at least \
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
        .with_input(
            input("levels", "Pyramid Levels", core_types::INT)
                .with_default(Literal::Int(-1))
                .with_range(Some(-1.0), Some(6.0))
                .with_description(
                    "-1: automatic (halving while the template's smaller side stays at \
                     least 12 pixels, at most 4 times); 0: every pose over the full image.",
                )
                .advanced(),
        )
        .with_output(output("matches", "Matches", Type::list(MATCH.into())))
        .with_output(output("best", "Best", Type::optional(MATCH.into())))
        .with_output(output("found", "Found", core_types::BOOL))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(find_pattern),
    );
}
