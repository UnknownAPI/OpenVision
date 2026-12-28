//! What every estimator shares: the direct linear homography, checks of the
//! geometry that was observed, residuals and their summary, the region a
//! calibration holds in, and the comparison with positions that were not
//! used.

use nalgebra::DMatrix;
use ov_core::{CancellationToken, NodeError, mapping::invert3, mapping::multiply3};

use crate::calibration::{Calibration, Quality, Residual, Status, through};
use crate::observation::{Correspondence, Observation};
use crate::record::{At, Length, choice};
use crate::solve::refuse;

/// What an estimator gives: the calibration and every position it looked at.
#[derive(Clone, Debug)]
pub struct Estimate {
    pub calibration: Calibration,
    pub residuals: Vec<Residual>,
}

/// A translation and a uniform scale that bring points to the origin at a
/// mean distance of √2, as a matrix.
pub(crate) fn normaliser(points: &[[f64; 2]]) -> Option<[f64; 9]> {
    let n = points.len() as f64;
    let mean = [0, 1].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n);
    let spread = points
        .iter()
        .map(|p| (p[0] - mean[0]).hypot(p[1] - mean[1]))
        .sum::<f64>()
        / n;
    let s = std::f64::consts::SQRT_2 / spread;
    s.is_finite()
        .then_some([s, 0.0, -s * mean[0], 0.0, s, -s * mean[1], 0.0, 0.0, 1.0])
}

/// Refuses points that do not span a plane: fewer than `least` different
/// ones, or all (nearly) on a line.
pub(crate) fn check_spread(
    points: &[[f64; 2]],
    least: usize,
    planar: bool,
    what: &str,
) -> Result<(), NodeError> {
    let mut distinct: Vec<[u64; 2]> = points.iter().map(|p| p.map(f64::to_bits)).collect();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() < least {
        return Err(refuse(
            "too-few-observations",
            format!(
                "{} different positions {what}; at least {least} are needed",
                distinct.len()
            ),
        ));
    }
    if !planar {
        return Ok(());
    }
    let n = points.len() as f64;
    let m = [0, 1].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for p in points {
        let d = [p[0] - m[0], p[1] - m[1]];
        a += d[0] * d[0];
        b += d[0] * d[1];
        c += d[1] * d[1];
    }
    let root = ((a - c) * (a - c) + 4.0 * b * b).sqrt();
    let (long, short) = (0.5 * (a + c + root), 0.5 * (a + c - root));
    // Standard deviations across and along the main direction.
    if short <= long * 1e-6 {
        return Err(refuse(
            "degenerate-geometry",
            format!("the positions {what} lie on a line: they do not determine a plane"),
        ));
    }
    Ok(())
}

/// The homography taking `from` to `to`, by the normalised direct linear
/// method. Codes: `degenerate-geometry`.
pub fn homography(
    from: &[[f64; 2]],
    to: &[[f64; 2]],
    weights: &[f64],
) -> Result<[f64; 9], NodeError> {
    let degenerate = || {
        refuse(
            "degenerate-geometry",
            "the positions do not determine a perspective: three of four lie on a line, or \
             several coincide",
        )
    };
    let (tf, tt) = (
        normaliser(from).ok_or_else(degenerate)?,
        normaliser(to).ok_or_else(degenerate)?,
    );
    let at = |t: &[f64; 9], p: &[f64; 2]| [t[0] * p[0] + t[2], t[4] * p[1] + t[5]];
    let rows = (2 * from.len()).max(9);
    let mut a = DMatrix::<f64>::zeros(rows, 9);
    for (i, (p, q)) in from.iter().zip(to).enumerate() {
        let ([x, y], [u, v]) = (at(&tf, p), at(&tt, q));
        let w = weights.get(i).copied().unwrap_or(1.0).sqrt();
        let r1 = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, -u];
        let r2 = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, -v];
        for k in 0..9 {
            a[(2 * i, k)] = w * r1[k];
            a[(2 * i + 1, k)] = w * r2[k];
        }
    }
    let svd = a.svd(false, true);
    let s = &svd.singular_values;
    let v = svd.v_t.as_ref().ok_or_else(degenerate)?;
    // Singular values come sorted; the eighth must be far from zero.
    if s[7].is_nan() || s[7] <= 1e-9 * s[0] {
        return Err(degenerate());
    }
    let h: [f64; 9] = std::array::from_fn(|k| v[(8, k)]);
    let back = invert3(&tt).ok_or_else(degenerate)?;
    let mut h = multiply3(&multiply3(&back, &h), &tf);
    if invert3(&h).is_none() {
        return Err(degenerate());
    }
    // The denominator is positive on the side the points are on.
    let side = |h: &[f64; 9], p: &[f64; 2]| h[6] * p[0] + h[7] * p[1] + h[8];
    let first = side(&h, &from[0]);
    if from.iter().any(|p| side(&h, p) * first <= 0.0) {
        return Err(refuse(
            "degenerate-geometry",
            "the positions lie on both sides of the horizon of the best perspective: they do not \
             belong to one plane seen from one side",
        ));
    }
    h = h.map(|v| v / first);
    Ok(h)
}

/// The centre of the image of a circle of radius `radius` about `p` under
/// a homography: not the image of its centre once there is perspective.
pub fn circle_centre(h: &[f64; 9], p: [f64; 2], radius: f64) -> Option<[f64; 2]> {
    // The image's centre is the image of the pole of the line that goes to
    // infinity.
    let w = h[6] * p[0] + h[7] * p[1] + h[8];
    let s = radius * radius / w;
    through(h, [p[0] - s * h[6], p[1] - s * h[7]]).ok()
}

/// The centre of gravity of the image of a disc under any smooth mapping
/// (a lens included), by Green's theorem over its outline. A detector that
/// weighs pixels finds this point.
pub fn disc_centre(
    map: impl Fn([f64; 2]) -> Option<[f64; 2]>,
    p: [f64; 2],
    radius: f64,
) -> Option<[f64; 2]> {
    // The sums converge faster than any power of the number of points;
    // the derivative is taken to fourth order.
    const N: usize = 32;
    let mut q = [[0.0; 2]; N];
    for (i, q) in q.iter_mut().enumerate() {
        let (s, c) = (std::f64::consts::TAU * i as f64 / N as f64).sin_cos();
        *q = map([p[0] + radius * c, p[1] + radius * s])?;
    }
    let o = [0, 1].map(|k| q.iter().map(|v| v[k]).sum::<f64>() / N as f64);
    let q = q.map(|v| [v[0] - o[0], v[1] - o[1]]);
    let (mut area, mut x, mut y) = (0.0, 0.0, 0.0);
    for i in 0..N {
        let at = |k: usize| q[(i + k) % N];
        let d =
            [0, 1].map(|k| (8.0 * (at(1)[k] - at(N - 1)[k]) - (at(2)[k] - at(N - 2)[k])) / 12.0);
        let v = q[i];
        area += 0.5 * (v[0] * d[1] - v[1] * d[0]);
        x += 0.5 * v[0] * v[0] * d[1];
        y -= 0.5 * v[1] * v[1] * d[0];
    }
    let c = [o[0] + x / area, o[1] + y / area];
    c.iter().all(|v| v.is_finite()).then_some(c)
}

/// An observed position with its prediction, for [`summarise`].
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub view: String,
    pub at: Correspondence,
    pub predicted: [f64; 2],
    /// Observed, mapped to the plane.
    pub on_plane: Option<[f64; 2]>,
    /// Empty when it was used.
    pub reason: &'static str,
}

pub(crate) fn summarise(
    seen: &[Seen],
    frame: &str,
    unit: &Length,
    freedom: i64,
    sigma: Option<f64>,
    condition: Option<f64>,
) -> (Quality, Vec<Residual>) {
    let length = |v: f64| Length::new(v * unit.value, &unit.unit);
    let residuals: Vec<Residual> = seen
        .iter()
        .map(|s| {
            let d = [
                s.at.image[0] - s.predicted[0],
                s.at.image[1] - s.predicted[1],
            ];
            Residual {
                view: s.view.clone(),
                id: s.at.id,
                observed: At::new(s.at.image, frame),
                predicted: At::new(s.predicted, frame),
                dx: d[0],
                dy: d[1],
                error: d[0].hypot(d[1]),
                plane_dx: s.on_plane.map(|p| length(p[0] - s.at.target[0])),
                plane_dy: s.on_plane.map(|p| length(p[1] - s.at.target[1])),
                used: s.reason.is_empty(),
                reason: s.reason.into(),
            }
        })
        .collect();
    let used: Vec<&Residual> = residuals.iter().filter(|r| r.used).collect();
    let mut errors: Vec<f64> = used.iter().map(|r| r.error).collect();
    errors.sort_by(f64::total_cmp);
    let n = errors.len().max(1) as f64;
    let plane: Vec<f64> = used
        .iter()
        .filter_map(|r| Some(r.plane_dx.as_ref()?.value.hypot(r.plane_dy.as_ref()?.value)))
        .collect();
    let whole = !plane.is_empty() && plane.len() == used.len();
    let rms = |v: &[f64]| (v.iter().map(|e| e * e).sum::<f64>() / v.len().max(1) as f64).sqrt();
    let mut views: Vec<&str> = used.iter().map(|r| r.view.as_str()).collect();
    views.sort_unstable();
    views.dedup();
    let quality = Quality {
        views: views.len() as i64,
        points: used.len() as i64,
        excluded: (residuals.len() - used.len()) as i64,
        rms: rms(&errors),
        mean: errors.iter().sum::<f64>() / n,
        median: quantile(&errors, 0.5),
        p95: quantile(&errors, 0.95),
        max: errors.last().copied().unwrap_or(0.0),
        plane_rms: whole.then(|| Length::new(rms(&plane), &unit.unit)),
        plane_max: whole
            .then(|| Length::new(plane.iter().fold(0.0, |a: f64, b| a.max(*b)), &unit.unit)),
        freedom,
        sigma,
        condition,
        warnings: Vec::new(),
    };
    (quality, residuals)
}

/// Linear interpolation between order statistics of sorted values.
pub(crate) fn quantile(sorted: &[f64], q: f64) -> f64 {
    let Some(last) = sorted.len().checked_sub(1) else {
        return 0.0;
    };
    let at = q * last as f64;
    let i = at.floor() as usize;
    let f = at - i as f64;
    sorted[i] + f * (sorted[(i + 1).min(last)] - sorted[i])
}

/// The convex hull, counter-clockwise in a frame with y up.
pub fn hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        for &q in &p {
            while out.len() >= start + 2 && cross(out[out.len() - 2], out[out.len() - 1], q) <= 0.0
            {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        if pass == 0 {
            p.reverse();
        }
    }
    out
}

/// The region a calibration made from `points` is taken to hold in: their
/// convex hull, `margin` pixels wider, within the image.
pub(crate) fn region(points: &[[f64; 2]], margin: f64, size: [u32; 2]) -> Vec<[f64; 2]> {
    let d = margin.max(0.0);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let wide: Vec<[f64; 2]> = points
        .iter()
        .flat_map(|p| [[-d, -d], [d, -d], [d, d], [-d, d]].map(|o| [p[0] + o[0], p[1] + o[1]]))
        .collect();
    // Clip the convex polygon at the four sides of the image.
    let mut polygon = hull(&wide);
    for (axis, limit, keep_below) in [(0, 0.0, false), (0, w, true), (1, 0.0, false), (1, h, true)]
    {
        let inside = |p: &[f64; 2]| {
            if keep_below {
                p[axis] <= limit
            } else {
                p[axis] >= limit
            }
        };
        let mut next = Vec::with_capacity(polygon.len() + 1);
        for i in 0..polygon.len() {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            if inside(&a) {
                next.push(a);
            }
            if inside(&a) != inside(&b) {
                let t = (limit - a[axis]) / (b[axis] - a[axis]);
                let mut q = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                q[axis] = limit;
                next.push(q);
            }
        }
        polygon = next;
    }
    polygon.dedup();
    polygon
}

/// The views' common frame, image size and unit; refused when they differ.
pub(crate) struct Common {
    pub frame: String,
    pub size: [u32; 2],
    pub unit: Length,
    pub target: String,
    /// The largest any view's target states; `None` if one states nothing.
    pub target_uncertainty: Option<Length>,
    /// One line for every blurred view.
    pub blurred: Vec<String>,
}

/// A view whose edges are smeared over more than this many pixels (one
/// standard deviation) is named. The detectors stay unbiased for an even
/// blur, but focus and movement seldom blur evenly.
const BLUR: f64 = 3.0;

/// The blur a sharpness stands for: the steepest step of an edge smeared by
/// a normal distribution is contrast / (σ·√2π).
fn blur(sharpness: f64) -> f64 {
    1.0 / (sharpness * std::f64::consts::TAU.sqrt())
}

fn blurred(views: &[Observation]) -> Vec<String> {
    views
        .iter()
        .filter(|v| v.detected && v.included)
        .filter_map(|v| Some((v, blur(v.sharpness.filter(|s| *s > 0.0)?))))
        .filter(|(_, b)| *b > BLUR)
        .map(|(v, b)| {
            format!(
                "view `{}` is blurred by about {b:.1} px: check the focus and that nothing moved",
                v.view
            )
        })
        .collect()
}

pub(crate) fn common(views: &[Observation]) -> Result<Common, NodeError> {
    let Some(first) = views.iter().find(|v| v.detected) else {
        return Err(refuse(
            "too-few-observations",
            "no view shows the target: nothing can be estimated",
        ));
    };
    for v in views.iter().filter(|v| v.detected) {
        v.check().map_err(|e| {
            NodeError::invalid_input(format!("view `{}`: {e}", v.view))
                .with_code("invalid-observation")
        })?;
        let same = v.image_width == first.image_width
            && v.image_height == first.image_height
            && v.image_points.frame == first.image_points.frame
            && v.unit.metres() == first.unit.metres();
        if !same {
            return Err(NodeError::invalid_input(format!(
                "the views `{}` and `{}` differ in image size, frame or unit: they were not \
                 taken by one unchanged set-up",
                first.view, v.view
            ))
            .with_code("incompatible-observations"));
        }
    }
    let n = |v: i64| u32::try_from(v).unwrap_or(0);
    Ok(Common {
        frame: first.image_points.frame.clone(),
        size: [n(first.image_width), n(first.image_height)],
        unit: first.unit.clone(),
        target: first.target.clone(),
        target_uncertainty: largest(
            views
                .iter()
                .filter(|v| v.detected)
                .map(|v| v.target_uncertainty.as_ref()),
        ),
        blurred: blurred(views),
    })
}

/// The largest of lengths that are all known.
pub(crate) fn largest<'a>(all: impl Iterator<Item = Option<&'a Length>>) -> Option<Length> {
    let mut worst: Option<(f64, &Length)> = None;
    for length in all {
        let length = length?;
        let metres = length.metres().ok()?;
        if worst.is_none_or(|(w, _)| metres > w) {
            worst = Some((metres, length));
        }
    }
    worst.map(|(_, l)| l.clone())
}

/// Every position of every detected view, with why it is not used.
pub(crate) fn positions(views: &[Observation]) -> Vec<(usize, Correspondence, &'static str)> {
    let mut out = Vec::new();
    for (v, view) in views.iter().enumerate().filter(|(_, v)| v.detected) {
        for i in 0..view.ids.len() {
            let c = view.at(i);
            let left_out = !view.included || view.excluded_ids.contains(&c.id) || c.weight <= 0.0;
            out.push((v, c, if left_out { "excluded" } else { "" }));
        }
    }
    out
}

choice! {
    /// Where the target is in validation views.
    Placement = "calib.placement", "Target Placement", "Where the target lies in views that validate a plane." {
        Fixed = "fixed", "Not Moved", "It has not been moved since the calibration: positions are judged as they are.";
        Moved = "moved", "Moved on the Plane", "It was put down elsewhere on the plane: where is found from the view itself, and only shape and size are judged.";
    }
}

/// How a validation looks at its views.
#[derive(Clone, Debug)]
pub struct Validation {
    pub placement: Placement,
    /// The diameter of the discs of a circle target: their images' centres
    /// are predicted.
    pub disc: Option<Length>,
    /// The largest root mean square error, in pixels, with which the
    /// calibration counts as validated.
    pub max_rms: f64,
}

impl Default for Validation {
    fn default() -> Self {
        Self {
            placement: Placement::Fixed,
            disc: None,
            max_rms: 0.5,
        }
    }
}

/// The turn and shift, without a change of size, that bring `from` nearest
/// to `to`: cosine, sine, x, y.
fn rigid(from: &[[f64; 2]], to: &[[f64; 2]]) -> [f64; 4] {
    let n = from.len() as f64;
    let mean = |p: &[[f64; 2]]| [0, 1].map(|k| p.iter().map(|p| p[k]).sum::<f64>() / n);
    let (a, b) = (mean(from), mean(to));
    let (mut dot, mut cross) = (0.0, 0.0);
    for (p, q) in from.iter().zip(to) {
        let (p, q) = ([p[0] - a[0], p[1] - a[1]], [q[0] - b[0], q[1] - b[1]]);
        dot += p[0] * q[0] + p[1] * q[1];
        cross += p[0] * q[1] - p[1] * q[0];
    }
    let r = dot.hypot(cross).max(f64::MIN_POSITIVE);
    let (c, s) = (dot / r, cross / r);
    [c, s, b[0] - c * a[0] + s * a[1], b[1] - s * a[0] - c * a[1]]
}

/// Compares a calibration with positions that were not used to make it,
/// and records the result in it. Refuses (`validation-not-independent`)
/// views it was computed from.
///
/// With a plane the predictions are the calibration's. Without one (a
/// camera alone) the target's pose is found from every view with the
/// camera held fixed, and what remains judges the camera model.
pub fn validate(
    calibration: &Calibration,
    views: &[Observation],
    how: &Validation,
    cancel: &CancellationToken,
) -> Result<Estimate, NodeError> {
    let common = common(views)?;
    if let Some(v) = views
        .iter()
        .find(|v| v.detected && !v.view.is_empty() && calibration.views.contains(&v.view))
    {
        return Err(NodeError::invalid_input(format!(
            "the calibration was computed from the view `{}`: agreement with it says nothing \
             about other positions",
            v.view
        ))
        .with_code("validation-not-independent"));
    }
    if common.frame != calibration.frame || common.size != calibration.size() {
        return Err(NodeError::invalid_input(format!(
            "the views are {} × {} pixels in frame `{}`, the calibration is for {} × {} in `{}`",
            common.size[0],
            common.size[1],
            common.frame,
            calibration.image_width,
            calibration.image_height,
            calibration.frame
        ))
        .with_code("incompatible-calibration"));
    }
    let radius = match &how.disc {
        Some(d) => {
            0.5 * d
                .in_units_of(&common.unit)
                .map_err(NodeError::invalid_input)?
        }
        None => 0.0,
    };
    let (seen, unknowns) = if calibration.homography.is_some() {
        on_the_plane(calibration, views, how.placement, radius, &common)?
    } else {
        before_the_camera(calibration, views, how, radius, cancel)?
    };
    let n = seen.iter().filter(|s| s.reason.is_empty()).count();
    if n == 0 {
        return Err(refuse(
            "too-few-observations",
            "no validation position lies in the calibration's valid region",
        ));
    }
    let (mut quality, residuals) = summarise(
        &seen,
        &calibration.frame,
        &calibration.unit,
        2 * n as i64 - unknowns,
        None,
        None,
    );
    let outside = residuals
        .iter()
        .filter(|r| r.reason == "outside-calibration")
        .count();
    if outside > 0 {
        quality.warnings.push(format!(
            "{outside} positions lie outside the valid region and were not judged"
        ));
    }
    if unknowns > 0 {
        quality.warnings.push(
            "where the target was is found from each view itself: a shift or a turn of the whole \
             target would not be seen"
                .into(),
        );
    }
    if calibration.fit.rms > 0.0 && quality.rms > 2.0 * calibration.fit.rms {
        quality.warnings.push(format!(
            "the RMS of {:.3} px is more than twice that of the fit ({:.3} px)",
            quality.rms, calibration.fit.rms
        ));
    }
    let holds = quality.rms <= how.max_rms;
    if !holds {
        quality.warnings.push(format!(
            "not validated: the RMS of {:.3} px exceeds the limit of {} px",
            quality.rms, how.max_rms
        ));
        // Say what would explain it; whether it is so only a person knows.
        if calibration.homography.is_some() && how.placement == Placement::Fixed {
            let moved = on_the_plane(calibration, views, Placement::Moved, radius, &common)
                .map(|(seen, _)| root_mean_square(&seen));
            if let Ok(rms) = moved
                && rms <= how.max_rms
            {
                quality.warnings.push(format!(
                    "with the target put down elsewhere on the plane it would be {rms:.3} px: if \
                     it was moved, say so with Target Placement `moved`"
                ));
            }
        }
    }
    let mut calibration = calibration.clone();
    calibration.validation = Some(quality);
    calibration.status = if holds {
        Status::Validated
    } else {
        Status::Fitted
    };
    Ok(Estimate {
        calibration: calibration.sealed(),
        residuals,
    })
}

/// Of the positions that count, in pixels.
fn root_mean_square(seen: &[Seen]) -> f64 {
    let squares: Vec<f64> = seen
        .iter()
        .filter(|s| s.reason.is_empty())
        .map(|s| {
            let [u, v] = s.at.image;
            (s.predicted[0] - u).powi(2) + (s.predicted[1] - v).powi(2)
        })
        .collect();
    (squares.iter().sum::<f64>() / squares.len() as f64).sqrt()
}

type Predicted = (Vec<Seen>, i64);

/// Predictions of a calibrated plane, and how many unknowns were found from
/// the views themselves.
fn on_the_plane(
    calibration: &Calibration,
    views: &[Observation],
    placement: Placement,
    radius: f64,
    common: &Common,
) -> Result<Predicted, NodeError> {
    let mapping = calibration.mapping()?.into_mapping();
    // Target coordinates in units of the calibration's plane.
    let ratio = common
        .unit
        .in_units_of(&calibration.unit)
        .map_err(NodeError::invalid_input)?;
    let radius = radius * ratio;
    let mut all = positions(views);
    for (_, c, _) in &mut all {
        c.target = c.target.map(|t| t * ratio);
    }
    let mut unknowns = 0;
    if placement == Placement::Moved {
        for v in 0..views.len() {
            let (mut from, mut to) = (Vec::new(), Vec::new());
            for (_, c, _) in all
                .iter()
                .filter(|(i, c, r)| *i == v && r.is_empty() && mapping.info().contains(c.image))
            {
                from.push(c.target);
                to.push(mapping.0.map(c.image)?);
            }
            if from.len() < 2 {
                continue;
            }
            unknowns += 3;
            let [c, s, x, y] = rigid(&from, &to);
            for (_, p, _) in all.iter_mut().filter(|(i, _, _)| *i == v) {
                let [u, w] = p.target;
                p.target = [c * u - s * w + x, s * u + c * w + y];
            }
        }
    }
    let mut seen = Vec::new();
    for (v, c, reason) in all {
        let centre = || disc_centre(|p| mapping.0.unmap(p).ok(), c.target, radius);
        let predicted = if radius > 0.0 { centre() } else { None };
        let inside = mapping.info().contains(c.image);
        seen.push(Seen {
            view: views[v].view.clone(),
            at: c,
            predicted: match predicted {
                Some(p) => p,
                None => mapping.0.unmap(c.target)?,
            },
            on_plane: mapping.0.map(c.image).ok(),
            reason: match (reason, inside) {
                ("", false) => "outside-calibration",
                (r, _) => r,
            },
        });
    }
    Ok((seen, unknowns))
}

/// Predictions of a camera for the pose each view itself gives.
fn before_the_camera(
    calibration: &Calibration,
    views: &[Observation],
    how: &Validation,
    radius: f64,
    cancel: &CancellationToken,
) -> Result<Predicted, NodeError> {
    let Some(camera) = &calibration.camera else {
        return Err(refuse(
            "invalid-calibration",
            "the calibration has neither a plane nor a camera",
        ));
    };
    let mut seen = Vec::new();
    let mut unknowns = 0;
    for (v, view) in views.iter().enumerate() {
        if view.used().is_empty() {
            continue;
        }
        let fits = crate::planar::target_pose(view, calibration, how.disc.as_ref(), cancel)
            .map_err(|mut e| {
                e.message = format!("view `{}`: {}", view.view, e.message);
                e
            })?;
        let Some(pose) = fits.first() else { continue };
        unknowns += 6;
        for (i, c, reason) in positions(std::slice::from_ref(view)) {
            debug_assert_eq!(i, 0);
            let Some(predicted) = crate::planar::reproject(camera, pose, c.target, radius) else {
                continue;
            };
            seen.push(Seen {
                view: views[v].view.clone(),
                at: c,
                predicted,
                on_plane: None,
                reason,
            });
        }
    }
    Ok((seen, unknowns))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ov_core::mapping::Conic;

    #[test]
    fn the_hull_and_the_region() {
        let h = hull(&[[0.0, 0.0], [4.0, 0.0], [2.0, 1.0], [4.0, 4.0], [0.0, 4.0]]);
        assert_eq!(h, [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]);
        let r = region(&[[2.0, 2.0], [50.0, 2.0], [50.0, 60.0]], 5.0, [52, 100]);
        assert!(
            r.iter()
                .all(|p| (0.0..=52.0).contains(&p[0]) && (0.0..=100.0).contains(&p[1])),
            "{r:?}"
        );
        assert!(ov_core::mapping::in_polygon(&r, [51.9, 64.9]));
        assert!(!ov_core::mapping::in_polygon(&r, [20.0, 60.0]));
    }

    #[test]
    fn a_homography_is_recovered_from_four_points() {
        // Worked example: the unit square to a known quadrilateral.
        let h = [2.0, 0.3, 5.0, -0.1, 1.5, 7.0, 0.01, 0.02, 1.0];
        let from = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]];
        let to = from.map(|p| through(&h, p).unwrap());
        let got = homography(&from, &to, &[]).unwrap();
        for (a, b) in got.iter().zip(h) {
            assert!((a - b).abs() < 1e-10, "{got:?}");
        }
        let line = [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0], [0.0, 8.0]];
        let e = homography(&line, &to, &[]).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("degenerate-geometry"));
    }

    #[test]
    fn the_centre_of_a_mapped_circle_is_that_of_its_ellipse() {
        let h = [2.0, 0.3, 5.0, -0.1, 1.5, 7.0, 0.01, 0.02, 1.0];
        let conic = Conic {
            center: [6.0, 3.0],
            a: 1.5,
            b: 1.5,
            angle: 0.0,
        };
        let exact = conic.mapped(&h).unwrap().center;
        let ours = circle_centre(&h, [6.0, 3.0], 1.5).unwrap();
        assert!((exact[0] - ours[0]).abs() < 1e-12 && (exact[1] - ours[1]).abs() < 1e-12);
        let green = disc_centre(|p| through(&h, p).ok(), [6.0, 3.0], 1.5).unwrap();
        assert!((exact[0] - green[0]).abs() < 1e-5 && (exact[1] - green[1]).abs() < 1e-5);
        let image_of_centre = through(&h, [6.0, 3.0]).unwrap();
        assert!((exact[0] - image_of_centre[0]).abs() > 0.01);
    }

    #[test]
    fn positions_on_a_line_are_refused() {
        let line: Vec<[f64; 2]> = (0..9).map(|i| [f64::from(i), 2.0 * f64::from(i)]).collect();
        let e = check_spread(&line, 4, true, "on the target").unwrap_err();
        assert_eq!(e.code.as_deref(), Some("degenerate-geometry"));
        let same = vec![[1.0, 1.0]; 9];
        let e = check_spread(&same, 2, false, "on the target").unwrap_err();
        assert_eq!(e.code.as_deref(), Some("too-few-observations"));
    }
}
