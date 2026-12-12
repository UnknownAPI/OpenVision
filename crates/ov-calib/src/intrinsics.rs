//! Estimating a camera and its lens from several views of a target
//! (Zhang's method: a homography per view gives a first camera matrix,
//! then everything is refined together in the image), and what the views
//! are able to tell.

use nalgebra::{DMatrix, SymmetricEigen};
use ov_core::{CancellationToken, NodeError};

use crate::calibration::{Calibration, Setup, Status};
use crate::camera::{Camera, CameraModel, Matrix3, Pose3d, Vector3, rotation};
use crate::fit::{Estimate, Seen, check_spread, common, homography, positions, summarise};
use crate::observation::{Correspondence, Observation};
use crate::planar::{Robust, software};
use crate::pose::{first_pose, predict, refine_pose};
use crate::record::{Angle, Grid, Length, Points, record};
use crate::solve::{Problem, Stop, Term, refuse};

/// The most views one estimation takes.
pub const MAX_VIEWS: usize = 500;

/// What is fixed before estimating.
#[derive(Clone, Debug)]
pub struct CameraOptions {
    pub id: String,
    pub version: i64,
    pub model: CameraModel,
    /// Parameters that keep their starting value: names of the model's
    /// (`cx`, `k3`, `p1`).
    pub fixed: Vec<String>,
    /// `fy` is `fx` times the ratio of `start`; without one the pixels are
    /// square: a ratio estimated from the views is not a known one.
    pub fixed_aspect: bool,
    /// Where to start; also the values of fixed parameters.
    pub start: Option<Camera>,
    /// The diameter of the target's discs.
    pub disc: Option<Length>,
    /// Positions further from their prediction than the threshold are left
    /// out and everything is estimated again. The seed is not used.
    pub robust: Option<Robust>,
    pub stop: Stop,
}

impl Default for CameraOptions {
    fn default() -> Self {
        Self {
            id: "camera".into(),
            version: 1,
            model: CameraModel::Brown,
            fixed: Vec::new(),
            fixed_aspect: false,
            start: None,
            disc: None,
            robust: None,
            stop: Stop::default(),
        }
    }
}

record! {
    /// One view of an estimation.
    ViewQuality = "calib.view_quality", "View Quality",
        "How one view took part in a camera calibration and where the target was." {
        view: String, "View", "The image.";
        points: i64, "Positions", "Used.";
        excluded: i64, "Excluded", "Not used.";
        rms: f64, "RMS", "Root mean square distance to the predictions, in pixels.";
        max: f64, "Maximum", "The largest distance, in pixels.";
        tilt: Angle, "Tilt", "Between the target's normal and the optical axis.";
        distance: Length, "Distance", "From the camera to the target's centre.";
        pose: Pose3d, "Pose", "The target in the camera frame.";
        sharpness: Option<f64>, "Sharpness", "As the detector reports it.";
    }
}

/// A camera calibration with what each view contributed.
#[derive(Clone, Debug)]
pub struct CameraEstimate {
    pub estimate: Estimate,
    pub views: Vec<ViewQuality>,
}

/// The camera matrix the views' homographies agree on (Zhang 2000), the
/// principal point free. `None` when they do not determine one.
fn zhang(homographies: &[[f64; 9]], size: [u32; 2]) -> Option<[f64; 4]> {
    // In coordinates about the image's centre, in units of its size.
    let s = f64::from(size[0].max(size[1]));
    let (ox, oy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) / 2.0);
    let mut rows: Vec<[f64; 5]> = Vec::new();
    for h in homographies {
        let h = [
            (h[0] - ox * h[6]) / s,
            (h[1] - ox * h[7]) / s,
            0.0,
            (h[3] - oy * h[6]) / s,
            (h[4] - oy * h[7]) / s,
            0.0,
            h[6],
            h[7],
            0.0,
        ];
        let n = (h[0] * h[0] + h[3] * h[3] + h[6] * h[6]).sqrt()
            * (h[1] * h[1] + h[4] * h[4] + h[7] * h[7]).sqrt();
        // Without skew B12 = 0: unknowns B11, B22, B13, B23, B33.
        let v = |i: usize, j: usize| {
            let (a, b) = (|k: usize| h[3 * k + i], |k: usize| h[3 * k + j]);
            [
                a(0) * b(0),
                a(1) * b(1),
                a(2) * b(0) + a(0) * b(2),
                a(2) * b(1) + a(1) * b(2),
                a(2) * b(2),
            ]
        };
        let (v12, v11, v22) = (v(0, 1), v(0, 0), v(1, 1));
        rows.push(v12.map(|x| x / n));
        rows.push(std::array::from_fn(|k| (v11[k] - v22[k]) / n));
    }
    let a = DMatrix::from_fn(rows.len(), 5, |i, j| rows[i][j]);
    let e = SymmetricEigen::new(a.transpose() * &a);
    let (mut order, values) = ((0..5).collect::<Vec<_>>(), &e.eigenvalues);
    order.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    if values[order[1]] < 1e-10 * values[order[4]] {
        return None;
    }
    let b = e.eigenvectors.column(order[0]);
    let (b11, b22, b13, b23, b33) = (b[0], b[1], b[2], b[3], b[4]);
    let lambda = b33 - b13 * b13 / b11 - b23 * b23 / b22;
    let (fx2, fy2) = (lambda / b11, lambda / b22);
    let (cx, cy) = (-b13 / b11, -b23 / b22);
    let good = fx2 > 0.0 && fy2 > 0.0 && cx.abs() < 1.0 && cy.abs() < 1.0;
    good.then(|| [fx2.sqrt() * s, fy2.sqrt() * s, cx * s + ox, cy * s + oy])
}

/// One focal length with the principal point in the middle: what a few or
/// nearly frontal views can still tell.
fn centred_focal(homographies: &[[f64; 9]], size: [u32; 2]) -> Option<f64> {
    let s = f64::from(size[0].max(size[1]));
    let (ox, oy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) / 2.0);
    // h1ᵀ B h2 = 0 and h1ᵀ B h1 = h2ᵀ B h2 with B = diag(w, w, 1), w = 1/f².
    let (mut ab, mut aa) = (0.0, 0.0);
    for h in homographies {
        let (a, b) = (
            [(h[0] - ox * h[6]) / s, (h[3] - oy * h[6]) / s, h[6]],
            [(h[1] - ox * h[7]) / s, (h[4] - oy * h[7]) / s, h[7]],
        );
        let n = (a[0] * a[0] + a[1] * a[1]).sqrt() * (b[0] * b[0] + b[1] * b[1]).sqrt();
        let pairs = [
            ((a[0] * b[0] + a[1] * b[1]) / n, a[2] * b[2] / n),
            (
                (a[0] * a[0] + a[1] * a[1] - b[0] * b[0] - b[1] * b[1]) / n,
                (a[2] * a[2] - b[2] * b[2]) / n,
            ),
        ];
        for (p, q) in pairs {
            ab -= p * q;
            aa += p * p;
        }
    }
    let w = ab / aa;
    let f = (1.0 / w).sqrt() * s;
    (w > 0.0 && f.is_finite() && f < 1e4 * s).then_some(f)
}

fn first_camera(
    views: &[Vec<Correspondence>],
    size: [u32; 2],
    options: &CameraOptions,
) -> Result<Camera, NodeError> {
    let n = options.model.coefficients().len();
    if let Some(c) = &options.start {
        c.check()
            .map_err(|e| NodeError::invalid_input(format!("the starting camera: {e}")))?;
        if [c.image_width, c.image_height] != size.map(i64::from) {
            return Err(
                NodeError::invalid_input("the starting camera is for another image size")
                    .with_code("incompatible-calibration"),
            );
        }
        let mut k = if c.model == options.model {
            c.distortion.clone()
        } else {
            Vec::new()
        };
        k.resize(n, 0.0);
        return Ok(Camera {
            model: options.model,
            distortion: k,
            ..c.clone()
        });
    }
    let (ox, oy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) / 2.0);
    let homographies: Vec<[f64; 9]> = views
        .iter()
        .filter_map(|v| {
            let from: Vec<_> = v.iter().map(|c| c.target).collect();
            let to: Vec<_> = v.iter().map(|c| c.image).collect();
            homography(&from, &to, &[]).ok()
        })
        .collect();
    let f = if options.model == CameraModel::Fisheye {
        // A circular image of half a turn fills the longer side.
        let f = f64::from(size[0].max(size[1])) / std::f64::consts::PI;
        [f, f, ox, oy]
    } else if let Some(k) = zhang(&homographies, size) {
        k
    } else {
        let f = centred_focal(&homographies, size).unwrap_or(1.2 * ox.max(oy) * 2.0);
        [f, f, ox, oy]
    };
    Ok(Camera::pinhole(size, f[0], f[1], f[2], f[3]).with_distortion(options.model, &vec![0.0; n]))
}

struct Joint<'a> {
    points: &'a [(usize, Correspondence)],
    poses: Vec<(Matrix3, Vector3)>,
    radius: f64,
    fixed: Vec<usize>,
    aspect: Option<f64>,
}

impl Joint<'_> {
    fn camera(&self, base: &Camera, p: &[f64]) -> Camera {
        let mut p = p.to_vec();
        if let Some(a) = self.aspect {
            p[1] = p[0] * a;
        }
        base.with_parameters(&p)
    }

    /// Refines the camera and every pose; gives the camera, the poses and
    /// the solution.
    #[allow(clippy::type_complexity)]
    fn refine(
        &self,
        base: &Camera,
        stop: Stop,
        cancel: &CancellationToken,
    ) -> Result<(Camera, Vec<(Matrix3, Vector3)>, crate::solve::Solution), NodeError> {
        let shared = base.parameters().len();
        let terms: Vec<Term> = self
            .points
            .iter()
            .enumerate()
            .map(|(index, (v, c))| Term {
                group: *v,
                index,
                weight: c.weight,
            })
            .collect();
        let place = |v: usize, g: &[f64]| {
            let far = self.poses[v].1.norm();
            (
                rotation([g[0], g[1], g[2]]) * self.poses[v].0,
                self.poses[v].1 + Vector3::new(g[3], g[4], g[5]) * far,
            )
        };
        let mut steps = vec![base.fx * 1e-6, base.fy * 1e-6, 1e-3, 1e-3];
        steps.resize(shared, 1e-6);
        let mut start = base.parameters();
        start.resize(shared + 6 * self.poses.len(), 0.0);
        let problem = Problem {
            shared,
            per_group: 6,
            groups: self.poses.len(),
            terms: &terms,
            residual: &|t, s, g| {
                let (v, c) = &self.points[t.index];
                let camera = self.camera(base, s);
                let (r, t) = place(*v, g);
                let q = predict(&camera, &r, &t, c.target, self.radius)?;
                Some([c.image[0] - q[0], c.image[1] - q[1]])
            },
            shared_steps: &steps,
            group_steps: &[1e-6; 6],
            fixed: &self.fixed,
        };
        let s = problem.solve(start, stop, cancel)?;
        let camera = self.camera(base, &s.parameters[..shared]);
        let poses = (0..self.poses.len())
            .map(|v| place(v, &s.parameters[shared + 6 * v..shared + 6 * v + 6]))
            .collect();
        Ok((camera, poses, s))
    }
}

/// Estimates a camera. Codes: `too-few-views`, `too-few-observations`,
/// `degenerate-geometry`, `rank-deficient` (the views are too alike),
/// `unsupported-camera-model`, `incompatible-observations`,
/// `estimation-did-not-converge`.
pub fn calibrate_camera(
    views: &[Observation],
    options: &CameraOptions,
    cancel: &CancellationToken,
) -> Result<CameraEstimate, NodeError> {
    if options.model == CameraModel::Orthographic {
        return Err(refuse(
            "unsupported-camera-model",
            "an orthographic approximation is a plane calibration: use a similarity or an affine \
             mapping",
        ));
    }
    let common = common(views)?;
    let bad = |m: String| NodeError::invalid_input(m);
    let radius = match &options.disc {
        Some(d) => 0.5 * d.in_units_of(&common.unit).map_err(bad)?,
        None => 0.0,
    };
    let names = Camera::parameter_names(options.model);
    let mut fixed = Vec::new();
    for f in &options.fixed {
        let k = names.iter().position(|n| n == f).ok_or_else(|| {
            bad(format!(
                "`{f}` is not a parameter of the model {}; it has {}",
                options.model.id(),
                names.join(", ")
            ))
        })?;
        if !fixed.contains(&k) {
            fixed.push(k);
        }
    }
    if options.fixed_aspect && !fixed.contains(&1) {
        fixed.push(1);
    }
    let mut all = positions(views);
    let mean = {
        let w: Vec<f64> = all
            .iter()
            .filter(|p| p.2.is_empty())
            .map(|p| p.1.weight)
            .collect();
        w.iter().sum::<f64>() / w.len().max(1) as f64
    };
    for p in &mut all {
        p.1.weight /= mean;
    }
    loop {
        // The views that take part, renumbered.
        let mut numbers: Vec<usize> = all.iter().filter(|p| p.2.is_empty()).map(|p| p.0).collect();
        numbers.dedup();
        // A similarity's four numbers of a homography go into the pose; the
        // other two constrain the camera.
        let free = names.len() - fixed.len();
        let intrinsic = free - options.model.coefficients().len().min(free);
        let least = intrinsic.div_ceil(2).max(1);
        if numbers.len() < least || numbers.len() > MAX_VIEWS {
            return Err(refuse(
                "too-few-views",
                format!(
                    "{} usable views; {least} to {MAX_VIEWS} are possible for {free} free \
                     parameters",
                    numbers.len()
                ),
            ));
        }
        let points: Vec<(usize, Correspondence)> = all
            .iter()
            .filter(|p| p.2.is_empty())
            .filter_map(|p| Some((numbers.binary_search(&p.0).ok()?, p.1)))
            .collect();
        let mut by_view = vec![Vec::new(); numbers.len()];
        for (v, c) in &points {
            by_view[*v].push(*c);
        }
        for (v, p) in by_view.iter().enumerate() {
            let target: Vec<_> = p.iter().map(|c| c.target).collect();
            check_spread(
                &target,
                4,
                true,
                &format!("in view `{}`", views[numbers[v]].view),
            )?;
        }
        let mut base = first_camera(&by_view, common.size, options)?;
        if options.fixed_aspect && options.start.is_none() {
            let f = (base.fx * base.fy).sqrt();
            (base.fx, base.fy) = (f, f);
        }
        let aspect = options.fixed_aspect.then_some(base.fy / base.fx);
        // First without distortion, so that a rough start cannot be mended
        // with impossible coefficients.
        let mut poses = Vec::new();
        for p in &by_view {
            let (r, t) = first_pose(&base, p)?;
            let fit = refine_pose(&base, p, 0.0, (r, t), Stop::default(), cancel)?;
            poses.push((fit.r, fit.t));
        }
        let mut joint = Joint {
            points: &points,
            poses,
            radius,
            fixed: fixed.clone(),
            aspect,
        };
        let coefficients = 4..names.len();
        let rough = Stop {
            iterations: 30,
            tolerance: 1e-6,
        };
        joint
            .fixed
            .extend(coefficients.filter(|k| !fixed.contains(k)));
        let (camera, poses, _) = joint.refine(&base, rough, cancel)?;
        joint.poses = poses;
        joint.fixed.clone_from(&fixed);
        let (camera, poses, solution) = joint.refine(&camera, options.stop, cancel)?;
        if !solution.converged {
            return Err(refuse(
                "estimation-did-not-converge",
                format!(
                    "after {} iterations the estimate was still changing",
                    solution.iterations
                ),
            ));
        }
        // Leave out what fits nothing and begin again; the last estimate
        // decides what that is.
        if let Some(robust) = options.robust {
            let mut changed = false;
            let camera_of = |v: usize| numbers.binary_search(&v).ok();
            let total = all.iter().filter(|p| p.2 != "excluded").count();
            for p in &mut all {
                if p.2.is_empty()
                    && let Some(v) = camera_of(p.0)
                {
                    let q = predict(&camera, &poses[v].0, &poses[v].1, p.1.target, radius);
                    let d = q.map_or(f64::INFINITY, |q| {
                        (q[0] - p.1.image[0]).hypot(q[1] - p.1.image[1])
                    });
                    if d > robust.threshold {
                        p.2 = "outlier";
                        changed = true;
                    }
                }
            }
            let left = all.iter().filter(|p| p.2.is_empty()).count();
            if left * 2 < total {
                return Err(refuse(
                    "too-many-outliers",
                    format!(
                        "only {left} of {total} positions agree with one camera within {} px",
                        robust.threshold
                    ),
                ));
            }
            if changed {
                continue;
            }
        }
        return finish(Finished {
            views,
            all,
            numbers,
            camera,
            poses,
            solution,
            fixed,
            radius,
            options,
            common,
        });
    }
}

struct Finished<'a> {
    views: &'a [Observation],
    all: Vec<(usize, Correspondence, &'static str)>,
    numbers: Vec<usize>,
    camera: Camera,
    poses: Vec<(Matrix3, Vector3)>,
    solution: crate::solve::Solution,
    fixed: Vec<usize>,
    radius: f64,
    options: &'a CameraOptions,
    common: crate::fit::Common,
}

fn finish(f: Finished<'_>) -> Result<CameraEstimate, NodeError> {
    let (w, h) = (f64::from(f.common.size[0]), f64::from(f.common.size[1]));
    let c = &f.camera;
    c.check().map_err(|e| refuse("implausible-camera", e))?;
    // A minimum that is no camera is not a result.
    if !(c.cx > -w && c.cx < 2.0 * w && c.cy > -h && c.cy < 2.0 * h && c.fx < 1e3 * w) {
        return Err(refuse(
            "implausible-camera",
            format!(
                "the best fit has focal length {:.0} px and principal point ({:.0}, {:.0}): the \
                 views do not determine a camera",
                c.fx, c.cx, c.cy
            ),
        ));
    }
    let names = Camera::parameter_names(f.options.model);
    let n = names.len();
    let sigma = (f.solution.freedom > 0)
        .then(|| (f.solution.squares / f.solution.freedom as f64).sqrt())
        .or_else(|| f.views.iter().filter_map(|v| v.sigma).reduce(f64::max));
    let mut cofactor = f.solution.cofactor.view((0, 0), (n, n)).into_owned();
    if f.options.fixed_aspect {
        // fy moves with fx.
        let a = c.fy / c.fx;
        let mut j = DMatrix::<f64>::identity(n, n);
        j[(1, 0)] = a;
        j[(1, 1)] = 0.0;
        cofactor = &j * cofactor * j.transpose();
    }
    let covariance = sigma.map(|s| cofactor * (s * s));
    let mut seen = Vec::new();
    for (v, p, reason) in &f.all {
        let Ok(k) = f.numbers.binary_search(v) else {
            continue;
        };
        let (r, t) = &f.poses[k];
        let Some(predicted) = predict(c, r, t, p.target, f.radius) else {
            continue;
        };
        seen.push(Seen {
            view: f.views[*v].view.clone(),
            at: *p,
            predicted,
            on_plane: None,
            reason,
        });
    }
    let (mut quality, residuals) = summarise(
        &seen,
        &f.common.frame,
        &f.common.unit,
        f.solution.freedom,
        sigma,
        Some(f.solution.condition),
    );
    let mut views = Vec::new();
    for (k, number) in f.numbers.iter().enumerate() {
        let view = &f.views[*number];
        let (r, t) = &f.poses[k];
        let mine: Vec<_> = residuals.iter().filter(|r| r.view == view.view).collect();
        let used: Vec<f64> = mine.iter().filter(|r| r.used).map(|r| r.error).collect();
        let centre = view.used();
        let m = centre.len().max(1) as f64;
        let centre = r * Vector3::new(
            centre.iter().map(|c| c.target[0]).sum::<f64>() / m,
            centre.iter().map(|c| c.target[1]).sum::<f64>() / m,
            0.0,
        ) + t;
        let pose = Pose3d::new("target", "camera", r, t, f.common.unit.clone());
        views.push(ViewQuality {
            view: view.view.clone(),
            points: used.len() as i64,
            excluded: (mine.len() - used.len()) as i64,
            rms: (used.iter().map(|e| e * e).sum::<f64>() / used.len().max(1) as f64).sqrt(),
            max: used.iter().fold(0.0, |a: f64, b| a.max(*b)),
            tilt: Angle(pose.tilt()),
            distance: Length::new(centre.norm() * f.common.unit.value, &f.common.unit.unit),
            pose,
            sharpness: view.sharpness,
        });
    }
    let images: Vec<[f64; 2]> = seen
        .iter()
        .filter(|s| s.reason.is_empty())
        .map(|s| s.at.image)
        .collect();
    let coverage = Coverage::of(&images, f.common.size);
    warnings(
        &mut quality.warnings,
        &views,
        &coverage,
        &names,
        c,
        covariance.as_ref(),
        &f,
    );
    let calibration = Calibration {
        id: f.options.id.clone(),
        version: f.options.version,
        name: String::new(),
        method: format!("camera.{}", f.options.model.id()),
        assumptions: vec![
            "the target is flat and its features are where its description says".into(),
            "focus, aperture and focal length have not changed since".into(),
        ],
        frame: f.common.frame.clone(),
        plane: String::new(),
        unit: f.common.unit.clone(),
        image_width: i64::from(f.common.size[0]),
        image_height: i64::from(f.common.size[1]),
        homography: None,
        camera: Some(f.camera.clone()),
        pose: None,
        // Where features were seen: outside, the distortion is a guess.
        domain: Points::new(
            f.common.frame.clone(),
            crate::fit::region(&images, 0.0, f.common.size),
        ),
        parameters: if covariance.is_some() {
            names.iter().map(|s| (*s).to_owned()).collect()
        } else {
            Vec::new()
        },
        covariance: covariance.as_ref().map(Grid::from_matrix),
        fit: quality,
        validation: None,
        target: f.common.target.clone(),
        target_uncertainty: f.common.target_uncertainty.clone(),
        views: views.iter().map(|v| v.view.clone()).collect(),
        setup: Setup::unknown(),
        software: software(),
        created: String::new(),
        author: String::new(),
        checksum: String::new(),
        status: Status::Fitted,
        status_note: String::new(),
        notes: String::new(),
    };
    calibration
        .check()
        .map_err(|e| refuse("invalid-calibration", e))?;
    Ok(CameraEstimate {
        estimate: Estimate {
            calibration: calibration.sealed(),
            residuals,
        },
        views,
    })
}

/// How much of the image the positions cover.
#[derive(Clone, Debug)]
pub struct Coverage {
    pub columns: usize,
    pub rows: usize,
    /// Positions in each cell, row after row.
    pub counts: Vec<u32>,
    /// The share of the image inside the convex hull.
    pub hull: f64,
}

impl Coverage {
    pub fn of(points: &[[f64; 2]], size: [u32; 2]) -> Self {
        let (columns, rows) = (8, 6);
        let mut counts = vec![0u32; columns * rows];
        for p in points {
            let c = (p[0] / f64::from(size[0]) * columns as f64).floor();
            let r = (p[1] / f64::from(size[1]) * rows as f64).floor();
            if (0.0..columns as f64).contains(&c) && (0.0..rows as f64).contains(&r) {
                counts[r as usize * columns + c as usize] += 1;
            }
        }
        let h = crate::fit::hull(points);
        let area: f64 = (0..h.len())
            .map(|i| {
                let (a, b) = (h[i], h[(i + 1) % h.len()]);
                0.5 * (a[0] * b[1] - a[1] * b[0])
            })
            .sum();
        Self {
            columns,
            rows,
            counts,
            hull: area.abs() / (f64::from(size[0]) * f64::from(size[1])),
        }
    }
    /// The share of cells with a position in them.
    pub fn cells(&self) -> f64 {
        self.counts.iter().filter(|c| **c > 0).count() as f64 / self.counts.len() as f64
    }
}

/// What makes the estimate doubtful although its residuals are small.
fn warnings(
    out: &mut Vec<String>,
    views: &[ViewQuality],
    coverage: &Coverage,
    names: &[&str],
    camera: &Camera,
    covariance: Option<&DMatrix<f64>>,
    f: &Finished<'_>,
) {
    let steepest = views.iter().map(|v| v.tilt.0).fold(0.0, f64::max);
    if steepest < 10f64.to_radians() {
        out.push(format!(
            "no view is tilted by more than {:.0}°: focal length and distance can stand in for \
             one another",
            steepest.to_degrees()
        ));
    }
    if views.len() < 5 {
        out.push(format!(
            "{} views leave little to judge the camera by",
            views.len()
        ));
    }
    if coverage.hull < 0.5 {
        out.push(format!(
            "the positions cover {:.0} % of the image: elsewhere the distortion is a guess",
            100.0 * coverage.hull
        ));
    }
    let (c, r) = (coverage.columns, coverage.rows);
    let empty = [0, c - 1, (r - 1) * c, r * c - 1]
        .iter()
        .filter(|i| coverage.counts[**i] == 0)
        .count();
    if empty > 0 && camera.is_distorted() {
        out.push(format!(
            "{empty} of the image's four corners have no position: the lens distorts most there"
        ));
    }
    out.extend(f.common.blurred.iter().cloned());
    // The same place twice adds no geometry.
    let alike = (0..views.len())
        .flat_map(|i| (0..i).map(move |j| (i, j)))
        .filter(|(i, j)| {
            let (a, b) = (&views[*i].pose, &views[*j].pose);
            let turn = (a.r().transpose() * b.r()).trace();
            (a.t() - b.t()).norm() < 0.01 * a.t().norm() && turn > 3.0 - 1e-3
        })
        .count();
    if alike > 0 {
        out.push(format!(
            "{alike} pairs of views show the target at nearly the same place"
        ));
    }
    if let Some(c) = covariance {
        let sd = |k: usize| c[(k, k)].sqrt();
        if sd(0) > 0.01 * camera.fx {
            out.push(format!(
                "the focal length is only known to {:.1} %",
                100.0 * sd(0) / camera.fx
            ));
        }
        for (k, name) in names.iter().enumerate().skip(4) {
            if f.fixed.contains(&k) {
                continue;
            }
            let v = camera.parameters()[k];
            if v != 0.0 && sd(k) > v.abs() {
                out.push(format!(
                    "{name} ({v:.2e}) is not told apart from zero (±{:.1e})",
                    sd(k)
                ));
            }
        }
    }
    let mut errors: Vec<f64> = views.iter().map(|v| v.rms).collect();
    errors.sort_by(f64::total_cmp);
    let middle = crate::fit::quantile(&errors, 0.5);
    for v in views
        .iter()
        .filter(|v| v.rms > 3.0 * middle && v.rms > 0.05)
    {
        out.push(format!(
            "view `{}` fits much worse than the others ({:.2} px)",
            v.view, v.rms
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::Random;
    use crate::target::{Target, TargetKind};

    const SIZE: [u32; 2] = [1280, 960];

    /// Twelve views of a 12 × 9 board around the image, as a person would
    /// take them.
    fn views(camera: &Camera, noise: f64, seed: u64, distance: f64) -> Vec<Observation> {
        let target =
            Target::grid("board", TargetKind::Checkerboard, 12, 9, Length::mm(10.0)).unwrap();
        let mut random = Random::new(seed);
        let mut out = Vec::new();
        let tilts = [
            [0.0, 0.0],
            [0.5, 0.0],
            [-0.5, 0.0],
            [0.0, 0.5],
            [0.0, -0.5],
            [0.4, 0.4],
            [-0.4, 0.4],
            [0.4, -0.4],
            [-0.4, -0.4],
            [0.2, 0.6],
            [0.6, -0.1],
            [-0.3, -0.6],
        ];
        for (k, [a, b]) in tilts.into_iter().enumerate() {
            let turn = 0.1 * k as f64;
            let r = rotation([a, b, 0.0]) * rotation([0.0, 0.0, turn]);
            let (px, py) = (
                [-0.22, 0.0, 0.22][k % 3] * distance,
                [-0.15, 0.0, 0.15, 0.0][k % 4] * distance,
            );
            let t = Vector3::new(px, py, distance) - r * Vector3::new(55.0, 40.0, 0.0);
            let features: Vec<_> = (0..target.points.xy.len())
                .filter_map(|i| {
                    let q = predict(camera, &r, &t, target.points.xy[i], 0.0)?;
                    let q = [
                        q[0] + noise * random.normal(),
                        q[1] + noise * random.normal(),
                    ];
                    let inside = q[0] > 0.0 && q[1] > 0.0 && q[0] < 1280.0 && q[1] < 960.0;
                    inside.then_some((i as i64, q))
                })
                .collect();
            let mut o = Observation::found(&target, "image", SIZE, &features).unwrap();
            o.view = format!("v{k}");
            out.push(o);
        }
        out
    }

    fn truth(model: CameraModel) -> (Camera, f64) {
        let (f, k, d): (f64, &[f64], f64) = match model {
            CameraModel::Pinhole => (1500.0, &[], 220.0),
            CameraModel::Brown => (1500.0, &[-0.21, 0.08, 0.0008, -0.0006, -0.01], 220.0),
            CameraModel::Rational => (800.0, &[0.6, 0.05, 2e-4, 1e-4, 0.0, 0.95, 0.15, 0.0], 110.0),
            _ => (450.0, &[-0.02, 0.005, -0.002, 0.0004], 70.0),
        };
        let c = Camera::pinhole(SIZE, f, f * 1.003, 651.0, 471.0).with_distortion(model, k);
        (c, d)
    }

    fn run(v: &[Observation], o: &CameraOptions) -> Result<CameraEstimate, NodeError> {
        calibrate_camera(v, o, &CancellationToken::new())
    }

    fn with(model: CameraModel) -> CameraOptions {
        CameraOptions {
            model,
            ..CameraOptions::default()
        }
    }

    #[test]
    fn exact_views_give_back_every_model() {
        for model in [
            CameraModel::Pinhole,
            CameraModel::Brown,
            CameraModel::Rational,
            CameraModel::Fisheye,
        ] {
            let (c, d) = truth(model);
            let mut options = with(model);
            if model == CameraModel::Rational {
                // With all eight coefficients free the numerator and the
                // denominator stand in for one another: that is refused.
                let e = run(&views(&c, 0.0, 1, d), &options).unwrap_err();
                assert_eq!(e.code.as_deref(), Some("rank-deficient"));
                options.fixed = vec!["k3".into(), "k6".into()];
            }
            let e = run(&views(&c, 0.0, 1, d), &options).unwrap();
            let got = e.estimate.calibration.camera.clone().unwrap();
            // The rational form can stand in for itself: compare what it
            // does, for the others the numbers too.
            for i in 0..=16 {
                for j in 0..=12 {
                    let ideal = [
                        (f64::from(i) - 8.0) * 0.045 * 1500.0 / c.fx,
                        (f64::from(j) - 6.0) * 0.045 * 1500.0 / c.fx,
                    ];
                    let p = [ideal[0], ideal[1], 1.0];
                    let (a, b) = (c.project(p).unwrap(), got.project(p).unwrap());
                    let off = (a[0] - b[0]).hypot(a[1] - b[1]);
                    assert!(off < 1e-3, "{model:?} {ideal:?} {off}");
                }
            }
            if model != CameraModel::Rational {
                for (a, b) in got.parameters().iter().zip(c.parameters()) {
                    assert!((a - b).abs() < 1e-5 * (1.0 + b.abs()), "{model:?} {a} {b}");
                }
            }
            assert!(e.estimate.calibration.fit.rms < 1e-7, "{model:?}");
            assert_eq!(e.views.len(), 12);
        }
    }

    #[test]
    fn noise_moves_the_parameters_as_the_covariance_says() {
        // Over 40 noisy sets the parameters deviate from the truth by about
        // their stated standard deviation.
        let (c, d) = truth(CameraModel::Brown);
        let mut ratio = [0.0; 6];
        for seed in 0..40 {
            let e = run(&views(&c, 0.1, seed, d), &with(CameraModel::Brown)).unwrap();
            let k = &e.estimate.calibration;
            assert!((0.09..0.11).contains(&k.fit.sigma.unwrap()));
            let cov = k.covariance.as_ref().unwrap().matrix().unwrap();
            let got = k.camera.as_ref().unwrap().parameters();
            for (i, r) in ratio.iter_mut().enumerate() {
                *r += (got[i] - c.parameters()[i]).powi(2) / cov[(i, i)] / 40.0;
            }
        }
        for r in ratio {
            // χ²₄₀/40 is within 0.5 to 1.8 with 99.5 %.
            assert!((0.45..1.9).contains(&r), "{ratio:?}");
        }
    }

    #[test]
    fn weak_configurations_are_named_or_refused() {
        let (c, d) = truth(CameraModel::Brown);
        let v = views(&c, 0.05, 3, d);
        // A single frontal view determines no camera.
        let e = run(&v[..1], &with(CameraModel::Brown)).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("too-few-views"));
        let same: Vec<_> = (0..4)
            .map(|i| Observation {
                view: format!("copy{i}"),
                ..v[0].clone()
            })
            .collect();
        match run(&same, &with(CameraModel::Brown)) {
            Err(e) => assert!(
                ["rank-deficient", "implausible-camera"].contains(&e.code.as_deref().unwrap()),
                "{e:?}"
            ),
            Ok(e) => {
                let w = e.estimate.calibration.fit.warnings.join("; ");
                assert!(w.contains("tilted") && w.contains("same place"), "{w}");
            }
        }
        let e = run(&v[..4], &with(CameraModel::Brown)).unwrap();
        let w = e.estimate.calibration.fit.warnings.join("; ");
        assert!(w.contains("4 views"), "{w}");
        // A target always in the middle, and one view out of focus.
        let mut v: Vec<_> = v
            .iter()
            .map(|o| Observation {
                excluded_ids: (0..o.ids.len())
                    .filter(|i| {
                        let p = o.image_points.xy[*i];
                        !((300.0..980.0).contains(&p[0]) && (200.0..760.0).contains(&p[1]))
                    })
                    .map(|i| o.ids[i])
                    .collect(),
                sharpness: Some(0.35),
                ..o.clone()
            })
            .collect();
        v[2].sharpness = Some(0.1);
        let e = run(&v, &with(CameraModel::Brown)).unwrap();
        let w = e.estimate.calibration.fit.warnings.join("; ");
        assert!(w.contains("4 of the image's four corners"), "{w}");
        assert!(w.contains("is blurred by about 4.0 px"), "{w}");
        assert_eq!(w.matches("blurred").count(), 1, "{w}");
    }

    #[test]
    fn parameters_can_be_held() {
        let (c, d) = truth(CameraModel::Brown);
        let v = views(&c, 0.05, 4, d);
        let o = CameraOptions {
            fixed: vec!["k3".into(), "p1".into(), "p2".into()],
            fixed_aspect: true,
            start: Some(Camera::pinhole(SIZE, 1000.0, 1003.0, 640.0, 480.0)),
            ..with(CameraModel::Brown)
        };
        let e = run(&v, &o).unwrap();
        let got = e.estimate.calibration.camera.unwrap();
        assert_eq!(&got.distortion[2..], [0.0, 0.0, 0.0]);
        assert!((got.fy / got.fx - 1.003).abs() < 1e-12);
        assert!((got.fx - 1500.0).abs() < 10.0, "{got:?}");
        // Without a camera to start from the pixels are square.
        let o = CameraOptions {
            fixed_aspect: true,
            ..with(CameraModel::Brown)
        };
        let got = run(&v, &o).unwrap().estimate.calibration.camera.unwrap();
        assert_eq!(got.fx, got.fy);
        let o = CameraOptions {
            fixed: vec!["k9".into()],
            ..with(CameraModel::Brown)
        };
        assert!(run(&v, &o).unwrap_err().message.contains("k1, k2"));
    }

    #[test]
    fn wrong_positions_and_bad_views_are_seen() {
        let (c, d) = truth(CameraModel::Brown);
        let mut v = views(&c, 0.05, 5, d);
        v[2].image_points.xy[30][0] += 12.0;
        v[7].image_points.xy[11][1] -= 9.0;
        let plain = run(&v, &with(CameraModel::Brown)).unwrap();
        let w = plain.estimate.calibration.fit.warnings.join("; ");
        assert!(w.contains("view `v2`"), "{w}");
        let o = CameraOptions {
            robust: Some(Robust {
                threshold: 1.0,
                seed: 0,
            }),
            ..with(CameraModel::Brown)
        };
        let e = run(&v, &o).unwrap();
        let out: Vec<_> = e
            .estimate
            .residuals
            .iter()
            .filter(|r| !r.used)
            .map(|r| (r.view.as_str(), r.reason.as_str()))
            .collect();
        assert!(out.contains(&("v2", "outlier")) && out.contains(&("v7", "outlier")));
        assert!(e.estimate.calibration.fit.rms < 0.1, "{out:?}");
    }
}
