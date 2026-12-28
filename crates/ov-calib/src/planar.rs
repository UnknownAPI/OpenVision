//! Calibration of a measurement plane: an image and a plane related by a
//! similarity, an axis-aligned scale with rotation, an affine mapping, a
//! perspective, or the pose of the plane before a calibrated camera.
//!
//! Every model is fitted from the plane to the image, minimising the
//! distance in the image: that is where the error of localisation is. The
//! calibration stores the inverse.

use nalgebra::DMatrix;
use ov_core::{CancellationToken, NodeError, mapping::invert3, mapping::multiply3};

use crate::calibration::{Calibration, H_NAMES, Setup, Status, through};
use crate::camera::{Camera, Matrix3, Pose3d, Vector3};
use crate::fit::{
    Common, Estimate, Seen, check_spread, circle_centre, common, disc_centre, homography, largest,
    normaliser, positions, region, summarise,
};
use crate::observation::{Correspondence, Observation};
use crate::pose::{PoseFit, planar_pose, plane_homography, predict, refine_pose};
use crate::record::{Grid, Length, Points, choice, record};
use crate::solve::{Problem, Random, Stop, Term, jacobian, refuse};

choice! {
    /// How image and plane are related.
    PlanarModel = "calib.planar_model", "Planar Model", "How the image and the measurement plane are related." {
        Projective = "projective", "Projective",
            "Any plane seen in perspective, whatever the camera's tilt (8 parameters). Without a lens model, distortion stays in the result.";
        Similarity = "similarity", "Similarity",
            "Shift, rotation and one scale (4 parameters): the sensor is parallel to the plane and pixels are square.";
        Anisotropic = "anisotropic", "Separate Scales",
            "Shift, rotation and a scale along each axis of the plane (5 parameters).";
        Affine = "affine", "Affine",
            "Shift, rotation, scales and shear (6 parameters): a tilted plane far away.";
        Camera = "camera_pose", "Camera and Plane",
            "The plane's pose before a calibrated camera (6 parameters); needs a camera model.";
    }
}

choice! {
    /// Whether the plane is seen from its front.
    Handedness = "calib.handedness", "Handedness", "Whether the axes of the plane turn the same way as those of the image." {
        Same = "same", "Same", "Both turn from x to y the same way, as a target seen from its front.";
        Mirrored = "mirrored", "Mirrored", "The plane's y axis points up, or the image comes from a mirror.";
        Auto = "auto", "Whichever Fits", "Both are tried and the better one is taken.";
    }
}

/// Removal of positions that fit nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Robust {
    /// In pixels: a position further from its prediction is an outlier.
    pub threshold: f64,
    pub seed: u64,
}

/// What is fixed before estimating.
#[derive(Clone, Debug)]
pub struct PlanarOptions {
    pub id: String,
    pub version: i64,
    pub model: PlanarModel,
    pub handedness: Handedness,
    /// The name of the plane's frame.
    pub plane: String,
    /// The plane's origin and the direction of its x axis (radians, from
    /// the target's x axis towards its y axis), on the target.
    pub origin: [f64; 2],
    pub angle: f64,
    pub robust: Option<Robust>,
    /// The diameter of the target's discs: their centres are then predicted
    /// as the centres of their images.
    pub disc: Option<Length>,
    /// How far around the observed positions the calibration is taken to
    /// hold, in pixels.
    pub margin: f64,
    /// A calibration with a lens model: its distortion is undone first.
    pub camera: Option<Calibration>,
}

impl Default for PlanarOptions {
    fn default() -> Self {
        Self {
            id: "plane".into(),
            version: 1,
            model: PlanarModel::Projective,
            handedness: Handedness::Auto,
            plane: "plane".into(),
            origin: [0.0, 0.0],
            angle: 0.0,
            robust: None,
            disc: None,
            margin: 10.0,
            camera: None,
        }
    }
}

const MAX_TRIALS: usize = 2000;

impl PlanarModel {
    fn parameters(self) -> usize {
        match self {
            PlanarModel::Similarity => 4,
            PlanarModel::Anisotropic => 5,
            PlanarModel::Affine | PlanarModel::Camera => 6,
            PlanarModel::Projective => 8,
        }
    }
    /// The fewest positions that determine it.
    fn least(self) -> usize {
        self.parameters().div_ceil(2)
    }
    /// Its matrix for parameters in normalised coordinates.
    fn matrix(self, p: &[f64], mirrored: bool) -> [f64; 9] {
        let m = if mirrored { -1.0 } else { 1.0 };
        match self {
            PlanarModel::Similarity => [p[0], -m * p[1], p[2], p[1], m * p[0], p[3], 0.0, 0.0, 1.0],
            PlanarModel::Anisotropic => {
                let (s, c) = p[2].sin_cos();
                [
                    p[0] * c,
                    -m * p[1] * s,
                    p[3],
                    p[0] * s,
                    m * p[1] * c,
                    p[4],
                    0.0,
                    0.0,
                    1.0,
                ]
            }
            PlanarModel::Affine => [p[0], p[1], p[2], p[3], p[4], p[5], 0.0, 0.0, 1.0],
            PlanarModel::Projective | PlanarModel::Camera => {
                [p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7], 1.0]
            }
        }
    }
}

/// A linear least-squares start in normalised coordinates.
fn linear(
    model: PlanarModel,
    mirrored: bool,
    from: &[[f64; 2]],
    to: &[[f64; 2]],
    weights: &[f64],
) -> Result<Vec<f64>, NodeError> {
    let degenerate = || {
        refuse(
            "degenerate-geometry",
            "the positions do not determine the mapping",
        )
    };
    let affine = |from: &[[f64; 2]]| -> Option<Vec<f64>> {
        let mut a = Matrix3::zeros();
        let (mut bx, mut by) = (Vector3::zeros(), Vector3::zeros());
        for ((p, q), w) in from.iter().zip(to).zip(weights) {
            let v = Vector3::new(p[0], p[1], 1.0);
            a += v * v.transpose() * *w;
            bx += v * (q[0] * w);
            by += v * (q[1] * w);
        }
        let c = a.cholesky()?;
        let (x, y) = (c.solve(&bx), c.solve(&by));
        Some(vec![x[0], x[1], x[2], y[0], y[1], y[2]])
    };
    match model {
        PlanarModel::Projective | PlanarModel::Camera => {
            let h = homography(from, to, weights)?;
            if h[8].abs() < 1e-9 {
                return Err(degenerate());
            }
            Ok(h[..8].iter().map(|v| v / h[8]).collect())
        }
        PlanarModel::Affine => affine(from).ok_or_else(degenerate),
        PlanarModel::Anisotropic => {
            let a = affine(from).ok_or_else(degenerate)?;
            let sx = a[0].hypot(a[3]);
            let det = a[0] * a[4] - a[1] * a[3];
            let sy = det / sx * if mirrored { -1.0 } else { 1.0 };
            if !(sx > 0.0 && sy > 0.0) {
                return Err(refuse(
                    "wrong-handedness",
                    "the plane is seen mirrored; allow it with the handedness",
                ));
            }
            Ok(vec![sx, sy, a[3].atan2(a[0]), a[2], a[5]])
        }
        PlanarModel::Similarity => {
            // Closed form: p' = z·p + t with complex numbers, p conjugated
            // when mirrored.
            let m = if mirrored { -1.0 } else { 1.0 };
            let w: f64 = weights.iter().sum();
            let mean = |v: &[[f64; 2]], k: usize| {
                v.iter().zip(weights).map(|(p, w)| p[k] * w).sum::<f64>() / w
            };
            let (fx, fy) = (mean(from, 0), mean(from, 1));
            let (tx, ty) = (mean(to, 0), mean(to, 1));
            let (mut re, mut im, mut size) = (0.0, 0.0, 0.0);
            for ((p, q), w) in from.iter().zip(to).zip(weights) {
                let (x, y) = (p[0] - fx, m * (p[1] - fy));
                let (u, v) = (q[0] - tx, q[1] - ty);
                re += w * (x * u + y * v);
                im += w * (x * v - y * u);
                size += w * (x * x + y * y);
            }
            let (a, b) = (re / size, im / size);
            if a.is_nan() || a.hypot(b) <= 1e-12 {
                return Err(degenerate());
            }
            Ok(vec![
                a,
                b,
                tx - (a * fx - b * m * fy),
                ty - (b * fx + a * m * fy),
            ])
        }
    }
}

/// A fitted mapping from the plane to undistorted pixels.
struct Fitted {
    g: [f64; 9],
    pose: Option<PoseFit>,
    /// Alternative poses, worse ones.
    other: Option<PoseFit>,
    squares: f64,
    freedom: i64,
    condition: f64,
    converged: bool,
    /// The covariance of `h`'s nine entries for unit variance of an image
    /// coordinate.
    cofactor: DMatrix<f64>,
    /// Where the inverse's denominator is one.
    anchor: [f64; 2],
}

/// The lens a plane is seen through: none, or a calibrated camera.
struct Lens {
    camera: Option<Camera>,
}

impl Lens {
    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        match &self.camera {
            Some(c) => c.pixel(c.distort(c.normalise(p))),
            None => p,
        }
    }
    fn undo(&self, p: &[Correspondence]) -> Result<Vec<[f64; 2]>, NodeError> {
        match &self.camera {
            Some(c) => {
                let undo = c.inverter();
                p.iter()
                    .map(|p| Ok(c.pixel(undo(c.normalise(p.image))?)))
                    .collect()
            }
            None => Ok(p.iter().map(|p| p.image).collect()),
        }
    }
}

fn centroid(points: &[[f64; 2]]) -> [f64; 2] {
    [0, 1].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len().max(1) as f64)
}

/// The inverse of `g`, its denominator 1 at `anchor`.
fn inverse_at(g: &[f64; 9], anchor: [f64; 2]) -> Option<[f64; 9]> {
    let h = invert3(g)?;
    let w = h[6] * anchor[0] + h[7] * anchor[1] + h[8];
    let h = h.map(|v| v / w);
    h.iter().all(|v| v.is_finite()).then_some(h)
}

struct Task<'a> {
    model: PlanarModel,
    mirrored: bool,
    radius: f64,
    lens: &'a Lens,
    cancel: &'a CancellationToken,
}

impl Task<'_> {
    fn check(&self, points: &[Correspondence], undistorted: &[[f64; 2]]) -> Result<(), NodeError> {
        let planar = !matches!(self.model, PlanarModel::Similarity);
        let target: Vec<_> = points.iter().map(|c| c.target).collect();
        check_spread(&target, self.model.least(), planar, "on the target")?;
        check_spread(undistorted, self.model.least(), planar, "in the image")
    }

    fn fit(&self, points: &[Correspondence], start: Option<[f64; 9]>) -> Result<Fitted, NodeError> {
        let undistorted = self.lens.undo(points)?;
        self.check(points, &undistorted)?;
        let anchor = centroid(&undistorted);
        if self.model == PlanarModel::Camera {
            return self.fit_pose(points, anchor);
        }
        let target: Vec<_> = points.iter().map(|c| c.target).collect();
        let weights: Vec<f64> = points.iter().map(|c| c.weight).collect();
        let degenerate = || refuse("degenerate-geometry", "all positions coincide");
        let tf = normaliser(&target).ok_or_else(degenerate)?;
        let ti = normaliser(&undistorted).ok_or_else(degenerate)?;
        let back = invert3(&ti).ok_or_else(degenerate)?;
        let untf = invert3(&tf).ok_or_else(degenerate)?;
        let p0 = match start {
            None => {
                let at = |t: &[f64; 9], p: &[f64; 2]| [t[0] * p[0] + t[2], t[4] * p[1] + t[5]];
                let from: Vec<_> = target.iter().map(|p| at(&tf, p)).collect();
                let to: Vec<_> = undistorted.iter().map(|p| at(&ti, p)).collect();
                linear(self.model, self.mirrored, &from, &to, &weights)?
            }
            Some(g) => {
                let n = multiply3(&multiply3(&ti, &g), &untf);
                n[..8].iter().map(|v| v / n[8]).collect()
            }
        };
        let full =
            |p: &[f64]| multiply3(&multiply3(&back, &self.model.matrix(p, self.mirrored)), &tf);
        let terms: Vec<Term> = weights
            .iter()
            .enumerate()
            .map(|(index, weight)| Term {
                group: 0,
                index,
                weight: *weight,
            })
            .collect();
        let steps = vec![1e-5; self.model.parameters()];
        let problem = Problem {
            shared: p0.len(),
            per_group: 0,
            groups: 1,
            terms: &terms,
            residual: &|t, p, _| {
                let c = &points[t.index];
                let q = self.predict(&full(p), c.target)?;
                Some([c.image[0] - q[0], c.image[1] - q[1]])
            },
            shared_steps: &steps,
            group_steps: &[],
            fixed: &[],
        };
        let s = problem.solve(p0, Stop::default(), self.cancel)?;
        let singular = || refuse("singular-mapping", "the fitted mapping has no inverse");
        let j = jacobian(&s.parameters, &steps, &|p| {
            inverse_at(&full(p), anchor).map(|h| h.to_vec())
        })
        .ok_or_else(singular)?;
        Ok(Fitted {
            g: full(&s.parameters),
            pose: None,
            other: None,
            squares: s.squares,
            freedom: s.freedom,
            condition: s.condition,
            converged: s.converged,
            cofactor: &j * &s.cofactor * j.transpose(),
            anchor,
        })
    }

    fn fit_pose(&self, points: &[Correspondence], anchor: [f64; 2]) -> Result<Fitted, NodeError> {
        let camera = self.lens.camera.as_ref().ok_or_else(|| {
            NodeError::invalid_input("the model Camera and Plane needs a calibrated camera")
                .with_code("no-camera-model")
        })?;
        let mut poses = planar_pose(camera, points, self.radius, self.cancel)?.into_iter();
        let Some(best) = poses.next() else {
            return Err(refuse("degenerate-geometry", "the view gives no pose"));
        };
        let singular = || refuse("singular-mapping", "the plane is seen edge on");
        let h = plane_homography(camera, &best.r, &best.t, anchor).ok_or_else(singular)?;
        let step = best.t.norm() * 1e-6;
        let p = [0.0, 0.0, 0.0, best.t[0], best.t[1], best.t[2]];
        let j = jacobian(&p, &[1e-6, 1e-6, 1e-6, step, step, step], &|p| {
            let r = crate::camera::rotation([p[0], p[1], p[2]]) * best.r;
            plane_homography(camera, &r, &Vector3::new(p[3], p[4], p[5]), anchor)
                .map(|h| h.to_vec())
        })
        .ok_or_else(singular)?;
        Ok(Fitted {
            g: invert3(&h).ok_or_else(singular)?,
            squares: best.solution.squares,
            freedom: best.solution.freedom,
            condition: best.solution.condition,
            converged: best.solution.converged,
            cofactor: &j * &best.solution.cofactor * j.transpose(),
            anchor,
            other: poses.next(),
            pose: Some(best),
        })
    }

    fn predict(&self, g: &[f64; 9], p: [f64; 2]) -> Option<[f64; 2]> {
        if self.radius > 0.0 && self.lens.camera.as_ref().is_some_and(Camera::is_distorted) {
            return disc_centre(
                |p| Some(self.lens.apply(through(g, p).ok()?)),
                p,
                self.radius,
            );
        }
        let q = if self.radius > 0.0 {
            circle_centre(g, p, self.radius)?
        } else {
            through(g, p).ok()?
        };
        Some(self.lens.apply(q))
    }

    fn distance(&self, g: &[f64; 9], c: &Correspondence) -> f64 {
        self.predict(g, c.target).map_or(f64::INFINITY, |q| {
            (q[0] - c.image[0]).hypot(q[1] - c.image[1])
        })
    }

    /// The positions that agree with one mapping, by random sampling with a
    /// recorded seed, then refitting until the set no longer changes.
    fn inliers(&self, points: &[Correspondence], robust: Robust) -> Result<Vec<bool>, NodeError> {
        if robust.threshold.is_nan() || robust.threshold <= 0.0 {
            return Err(NodeError::invalid_input(format!(
                "the outlier threshold is {} px",
                robust.threshold
            )));
        }
        // Sampling needs the linear models only.
        let model = match self.model {
            PlanarModel::Camera => PlanarModel::Projective,
            m => m,
        };
        let sampler = Task { model, ..*self };
        let undistorted = self.lens.undo(points)?;
        self.check(points, &undistorted)?;
        let k = model.least();
        let mut random = Random::new(robust.seed);
        let mut best: Option<(usize, f64, Vec<bool>)> = None;
        let mut trials = MAX_TRIALS;
        let mut trial = 0;
        while trial < trials {
            if trial % 64 == 0 && self.cancel.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            trial += 1;
            let chosen = random.sample(points.len(), k);
            let from: Vec<_> = chosen.iter().map(|i| points[*i].target).collect();
            let to: Vec<_> = chosen.iter().map(|i| undistorted[*i]).collect();
            let Ok(p) = linear(model, sampler.mirrored, &from, &to, &vec![1.0; k]) else {
                continue;
            };
            let g = model.matrix(&p, sampler.mirrored);
            let mut sum = 0.0;
            let agree: Vec<bool> = points
                .iter()
                .map(|c| {
                    let d = self.distance(&g, c);
                    let ok = d <= robust.threshold;
                    sum += if ok { d * d } else { 0.0 };
                    ok
                })
                .collect();
            let count = agree.iter().filter(|a| **a).count();
            if best
                .as_ref()
                .is_none_or(|(n, s, _)| count > *n || (count == *n && sum < *s))
            {
                best = Some((count, sum, agree));
                // Enough trials for one clean sample with certainty 1 − 10⁻⁶.
                let clean = (count as f64 / points.len() as f64).powi(k as i32);
                let need = (1e-6f64).ln() / (1.0 - clean).max(1e-300).ln();
                trials = trials.min((need.ceil().max(1.0) as usize).max(trial));
            }
        }
        let too_many = |n: usize| {
            refuse(
                "too-many-outliers",
                format!(
                    "only {n} of {} positions agree with one mapping within {} px",
                    points.len(),
                    robust.threshold
                ),
            )
        };
        let Some((_, _, mut agree)) = best else {
            return Err(too_many(0));
        };
        for _ in 0..10 {
            let kept: Vec<_> = points
                .iter()
                .zip(&agree)
                .filter(|(_, a)| **a)
                .map(|(c, _)| *c)
                .collect();
            if kept.len() < k + 2 || kept.len() * 2 < points.len() {
                return Err(too_many(kept.len()));
            }
            let fitted = self.fit(&kept, None)?;
            let next: Vec<bool> = points
                .iter()
                .map(|c| self.distance(&fitted.g, c) <= robust.threshold)
                .collect();
            if next == agree {
                break;
            }
            agree = next;
        }
        Ok(agree)
    }
}

/// Moves target coordinates into the plane's axes.
fn into_plane(p: [f64; 2], origin: [f64; 2], angle: f64) -> [f64; 2] {
    let (s, c) = angle.sin_cos();
    let d = [p[0] - origin[0], p[1] - origin[1]];
    [c * d[0] + s * d[1], -s * d[0] + c * d[1]]
}

/// Calibrates a plane from views of a target lying in it. Several views
/// must show the target at the same place (repeated shots). Codes:
/// `too-few-observations`, `degenerate-geometry`, `rank-deficient`,
/// `too-many-outliers`, `wrong-handedness`, `incompatible-observations`,
/// `incompatible-calibration`, `no-camera-model`.
pub fn calibrate(
    views: &[Observation],
    options: &PlanarOptions,
    cancel: &CancellationToken,
) -> Result<Estimate, NodeError> {
    let common = common(views)?;
    let bad = |m: String| NodeError::invalid_input(m);
    if options.model == PlanarModel::Camera && options.handedness == Handedness::Mirrored {
        return Err(bad(
            "a plane before a camera is never mirrored: give the target as seen from its front"
                .into(),
        ));
    }
    let camera = match &options.camera {
        None => None,
        Some(c) => {
            if c.size() != common.size || c.frame != common.frame {
                return Err(bad(format!(
                    "the camera was calibrated for {} × {} pixels in `{}`, the views are {} × {} \
                     in `{}`",
                    c.image_width,
                    c.image_height,
                    c.frame,
                    common.size[0],
                    common.size[1],
                    common.frame
                ))
                .with_code("incompatible-calibration"));
            }
            Some(c.camera.clone().ok_or_else(|| {
                bad(format!("{} has no lens model", c.reference())).with_code("no-camera-model")
            })?)
        }
    };
    let radius = match &options.disc {
        Some(d) => 0.5 * d.in_units_of(&common.unit).map_err(bad)?,
        None => 0.0,
    };
    let mut all = positions(views);
    for (_, c, _) in &mut all {
        c.target = into_plane(c.target, options.origin, options.angle);
    }
    let used: Vec<usize> = (0..all.len()).filter(|i| all[*i].2.is_empty()).collect();
    if used.is_empty() {
        return Err(refuse("too-few-observations", "every position is excluded"));
    }
    // Weights only compare positions with one another.
    let mean = used.iter().map(|i| all[*i].1.weight).sum::<f64>() / used.len() as f64;
    let mut points: Vec<Correspondence> = used
        .iter()
        .map(|i| Correspondence {
            weight: all[*i].1.weight / mean,
            ..all[*i].1
        })
        .collect();
    let lens = Lens {
        camera: camera.clone(),
    };
    let run = |mirrored: bool| -> Result<(Vec<bool>, Fitted), NodeError> {
        let task = Task {
            model: options.model,
            mirrored,
            radius,
            lens: &lens,
            cancel,
        };
        let agree = match options.robust {
            Some(robust) => task.inliers(&points, robust)?,
            None => vec![true; points.len()],
        };
        let kept: Vec<_> = points
            .iter()
            .zip(&agree)
            .filter(|(_, a)| **a)
            .map(|(c, _)| *c)
            .collect();
        task.fit(&kept, None).map(|f| (agree, f))
    };
    let fixed_sense = matches!(
        options.model,
        PlanarModel::Affine | PlanarModel::Projective | PlanarModel::Camera
    );
    let (agree, fitted) = match options.handedness {
        Handedness::Same => run(false)?,
        Handedness::Mirrored => run(true)?,
        Handedness::Auto if fixed_sense => run(false)?,
        Handedness::Auto => {
            let score = |r: &Result<(Vec<bool>, Fitted), NodeError>| match r {
                Ok((a, f)) => (a.iter().filter(|v| !**v).count(), f.squares),
                Err(_) => (usize::MAX, f64::INFINITY),
            };
            let (a, b) = (run(false), run(true));
            let (sa, sb) = (score(&a), score(&b));
            if sb.0 < sa.0 || (sb.0 == sa.0 && sb.1 < sa.1) {
                b?
            } else {
                a?
            }
        }
    };
    let g = fitted.g;
    let w = through(
        &g,
        centroid(&points.iter().map(|p| p.target).collect::<Vec<_>>()),
    )?;
    let turned = (g[0] * g[4] - g[1] * g[3]) - w[0] * (g[6] * g[4] - g[3] * g[7])
        + w[1] * (g[6] * g[1] - g[0] * g[7])
        < 0.0;
    if turned && options.handedness == Handedness::Same {
        return Err(refuse(
            "wrong-handedness",
            "the plane is seen mirrored: its axes turn the other way than the image's",
        ));
    }
    for (slot, ok) in used.iter().zip(&agree) {
        if !ok {
            all[*slot].2 = "outlier";
        }
    }
    points.retain({
        let mut i = 0;
        move |_| {
            i += 1;
            agree[i - 1]
        }
    });
    finish(Finish {
        views,
        all,
        points,
        fitted,
        common,
        camera,
        radius,
        options,
        cancel,
        mirrored: turned,
    })
}

struct Finish<'a> {
    views: &'a [Observation],
    all: Vec<(usize, Correspondence, &'static str)>,
    points: Vec<Correspondence>,
    fitted: Fitted,
    common: Common,
    camera: Option<Camera>,
    radius: f64,
    options: &'a PlanarOptions,
    cancel: &'a CancellationToken,
    mirrored: bool,
}

fn finish(f: Finish<'_>) -> Result<Estimate, NodeError> {
    let Finish {
        views,
        all,
        points,
        fitted,
        common,
        camera,
        radius,
        options,
        cancel,
        mirrored,
    } = f;
    let lens = Lens {
        camera: camera.clone(),
    };
    let task = Task {
        model: options.model,
        mirrored,
        radius,
        lens: &lens,
        cancel,
    };
    let h = inverse_at(&fitted.g, fitted.anchor)
        .ok_or_else(|| refuse("singular-mapping", "the fitted mapping has no inverse"))?;
    // The variance of one coordinate: from the residuals when there are
    // some to spare, else as the detector states it.
    let stated = views.iter().filter_map(|v| v.sigma).reduce(f64::max);
    let sigma = if fitted.freedom > 0 {
        Some((fitted.squares / fitted.freedom as f64).sqrt())
    } else {
        None
    };
    let variance = sigma.or(stated).map(|s| s * s);
    let mut names: Vec<String> = H_NAMES.iter().map(|n| (*n).to_owned()).collect();
    let mut covariance = variance.map(|v| &fitted.cofactor * v);
    if let (Some(own), Some(c), Some(lens_model)) = (&covariance, &options.camera, &camera)
        && let Some((joint, all_names)) = with_camera(
            own, c, lens_model, &fitted, &points, options, radius, cancel,
        )?
    {
        covariance = Some(joint);
        names.extend(all_names);
    }
    let undistorted_points = lens.undo(&points)?;
    let mut seen = Vec::with_capacity(all.len());
    for (v, c, reason) in &all {
        let predicted = task.predict(&fitted.g, c.target).ok_or_else(|| {
            refuse(
                "beyond-the-horizon",
                format!("feature {} cannot be seen by the fitted mapping", c.id),
            )
        })?;
        // Compare centres with centres: a disc's bias is not an error.
        let centre = through(&fitted.g, c.target).map(|q| lens.apply(q))?;
        let image = [
            c.image[0] - predicted[0] + centre[0],
            c.image[1] - predicted[1] + centre[1],
        ];
        let on_plane = match &camera {
            Some(m) => m
                .undistort(m.normalise(image))
                .ok()
                .and_then(|q| through(&h, m.pixel(q)).ok()),
            None => through(&h, image).ok(),
        };
        seen.push(Seen {
            view: views[*v].view.clone(),
            at: *c,
            predicted,
            on_plane,
            reason,
        });
    }
    let (mut quality, residuals) = summarise(
        &seen,
        &common.frame,
        &common.unit,
        fitted.freedom,
        sigma,
        Some(fitted.condition),
    );
    let warn = &mut quality.warnings;
    warn.extend(common.blurred.iter().cloned());
    if fitted.freedom == 0 {
        warn.push(
            "no more positions than the model needs: the residuals are zero whatever the truth"
                .into(),
        );
    }
    if !fitted.converged {
        warn.push("the estimation stopped before it had settled".into());
    }
    if fitted.condition > 1e4 {
        warn.push(format!(
            "the positions hardly determine the model (condition {:.1e})",
            fitted.condition
        ));
    }
    if let (Some(s), Some(e)) = (sigma, stated)
        && s > 3.0 * e
    {
        warn.push(format!(
            "the residuals ({s:.3} px) are larger than the localisation explains ({e:.3} px): the \
             model does not describe the set-up, or an identity is wrong"
        ));
    }
    if let (Some(best), Some(other)) = (&fitted.pose, &fitted.other)
        && other.rms < best.rms * 2.0 + 1e-3
    {
        warn.push(format!(
            "a second pose of the plane fits almost as well ({:.3} px, this one {:.3} px)",
            other.rms, best.rms
        ));
    }
    let images: Vec<[f64; 2]> = points.iter().map(|c| c.image).collect();
    debug_assert_eq!(undistorted_points.len(), images.len());
    let mut assumptions = vec![
        "every measured point lies in the plane the target lay in".to_owned(),
        "camera, lens and plane have not moved since".to_owned(),
    ];
    assumptions.push(match (options.model, &camera) {
        (PlanarModel::Camera, _) => "the camera model still holds".to_owned(),
        (_, Some(_)) => "the lens model still holds".to_owned(),
        (PlanarModel::Projective, None) => "the lens does not distort".to_owned(),
        _ => "the sensor is parallel to the plane and the lens does not distort".to_owned(),
    });
    let mut names_of_views: Vec<String> = all
        .iter()
        .filter(|(_, _, r)| r.is_empty())
        .map(|(v, _, _)| views[*v].view.clone())
        .collect();
    names_of_views.dedup();
    let calibration = Calibration {
        id: options.id.clone(),
        version: options.version,
        name: String::new(),
        method: format!("planar.{}", options.model.id()),
        assumptions,
        frame: common.frame.clone(),
        plane: options.plane.clone(),
        unit: common.unit.clone(),
        image_width: i64::from(common.size[0]),
        image_height: i64::from(common.size[1]),
        homography: Some(Grid {
            rows: 3,
            columns: 3,
            values: h.to_vec(),
        }),
        pose: fitted
            .pose
            .as_ref()
            .map(|p| -> Pose3d { p.pose(&options.plane, "camera", common.unit.clone()) }),
        camera,
        domain: Points::new(
            common.frame.clone(),
            region(&images, options.margin, common.size),
        ),
        parameters: if covariance.is_some() {
            names
        } else {
            Vec::new()
        },
        covariance: covariance.as_ref().map(Grid::from_matrix),
        fit: quality,
        validation: None,
        target: common.target,
        target_uncertainty: common.target_uncertainty,
        views: names_of_views,
        setup: options
            .camera
            .as_ref()
            .map_or_else(Setup::unknown, |c| c.setup.clone()),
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
    Ok(Estimate {
        calibration: calibration.sealed(),
        residuals,
    })
}

pub(crate) fn software() -> String {
    format!("openvision.calibration {}", env!("CARGO_PKG_VERSION"))
}

/// The joint covariance of the plane and of the camera it was found with:
/// how the plane follows when the camera's parameters move.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn with_camera(
    own: &DMatrix<f64>,
    calibration: &Calibration,
    camera: &Camera,
    fitted: &Fitted,
    points: &[Correspondence],
    options: &PlanarOptions,
    radius: f64,
    cancel: &CancellationToken,
) -> Result<Option<(DMatrix<f64>, Vec<String>)>, NodeError> {
    let names = Camera::parameter_names(camera.model);
    let Some(c) = camera_covariance(calibration, &names) else {
        return Ok(None);
    };
    let x = camera.parameters();
    let steps: Vec<f64> = (0..x.len()).map(|k| 1e-2 * c[(k, k)].sqrt()).collect();
    let refit = |p: &[f64]| -> Option<Vec<f64>> {
        let lens = Lens {
            camera: Some(camera.with_parameters(p)),
        };
        if options.model == PlanarModel::Camera {
            let cam = lens.camera.as_ref()?;
            let best = fitted.pose.as_ref()?;
            let fit = refine_pose(
                cam,
                points,
                radius,
                (best.r, best.t),
                Stop::default(),
                cancel,
            )
            .ok()?;
            return plane_homography(cam, &fit.r, &fit.t, fitted.anchor).map(|h| h.to_vec());
        }
        let task = Task {
            model: options.model,
            mirrored: options.handedness == Handedness::Mirrored,
            radius,
            lens: &lens,
            cancel,
        };
        let fit = task.fit(points, None).ok()?;
        inverse_at(&fit.g, fitted.anchor).map(|h| h.to_vec())
    };
    let Some(j) = jacobian(&x, &steps, &refit) else {
        return Ok(None);
    };
    let n = x.len();
    let mut joint = DMatrix::zeros(9 + n, 9 + n);
    let cross = &j * &c;
    joint
        .view_mut((0, 0), (9, 9))
        .copy_from(&(own + &cross * j.transpose()));
    joint.view_mut((0, 9), (9, n)).copy_from(&cross);
    joint.view_mut((9, 0), (n, 9)).copy_from(&cross.transpose());
    joint.view_mut((9, 9), (n, n)).copy_from(&c);
    Ok(Some((
        joint,
        names.iter().map(|s| (*s).to_owned()).collect(),
    )))
}

/// The covariance of the named parameters, `None` when one is missing.
pub(crate) fn camera_covariance(c: &Calibration, names: &[&str]) -> Option<DMatrix<f64>> {
    let m = c.covariance.as_ref()?.matrix().ok()?;
    let at: Vec<usize> = names
        .iter()
        .map(|n| c.parameters.iter().position(|p| p == n))
        .collect::<Option<_>>()?;
    Some(DMatrix::from_fn(at.len(), at.len(), |i, j| {
        m[(at[i], at[j])]
    }))
}

/// The pose of a target seen in one view by a calibrated camera.
pub fn target_pose(
    view: &Observation,
    calibration: &Calibration,
    disc: Option<&Length>,
    cancel: &CancellationToken,
) -> Result<Vec<PoseFit>, NodeError> {
    let camera = calibration.camera.as_ref().ok_or_else(|| {
        NodeError::invalid_input(format!("{} has no camera model", calibration.reference()))
            .with_code("no-camera-model")
    })?;
    let common = common(std::slice::from_ref(view))?;
    if common.size != calibration.size() || common.frame != calibration.frame {
        return Err(NodeError::invalid_input(
            "the view and the camera calibration differ in image size or frame",
        )
        .with_code("incompatible-calibration"));
    }
    let radius = match disc {
        Some(d) => {
            0.5 * d
                .in_units_of(&common.unit)
                .map_err(NodeError::invalid_input)?
        }
        None => 0.0,
    };
    planar_pose(camera, &view.used(), radius, cancel)
}

/// Predicted positions of target points for a pose, for display.
pub fn reproject(camera: &Camera, fit: &PoseFit, p: [f64; 2], radius: f64) -> Option<[f64; 2]> {
    predict(camera, &fit.r, &fit.t, p, radius)
}

record! {
    /// A distance somebody knows.
    KnownDistance = "calib.known_distance", "Known Distance",
        "Two positions in an image whose distance on the plane is known." {
        from: crate::record::At, "From", "In the image.";
        to: crate::record::At, "To", "In the image.";
        length: Length, "Length", "The distance on the plane.";
        uncertainty: Option<Length>, "Uncertainty", "The standard uncertainty of the length. None: unknown.";
        weight: f64, "Weight", "Compared with the other distances.", ov_core::Literal::Float(1.0);
    }
}

/// What a scale calibration is told besides the distances.
#[derive(Clone, Debug)]
pub struct ScaleOptions {
    pub id: String,
    pub version: i64,
    /// A scale along each plane axis instead of one for both.
    pub separate: bool,
    pub size: [u32; 2],
    pub frame: String,
    pub plane: String,
    pub unit: Length,
    /// Where the plane's origin is in the image, and the direction of its
    /// x axis there (radians, from the image's x axis towards its y axis).
    pub origin: [f64; 2],
    pub angle: f64,
    /// The plane's y axis points up in an unrotated image.
    pub y_up: bool,
    /// The region it holds in; empty: the whole image.
    pub region: Vec<[f64; 2]>,
    /// The standard deviation of one coordinate of a marked position.
    pub sigma: Option<f64>,
}

/// The homography for scales in pixels per unit.
fn scale_matrix(o: &ScaleOptions, kx: f64, ky: f64) -> [f64; 9] {
    let (s, c) = o.angle.sin_cos();
    let m = if o.y_up { -1.0 } else { 1.0 };
    let (x, y) = (o.origin[0], o.origin[1]);
    [
        c / kx,
        s / kx,
        -(c * x + s * y) / kx,
        -m * s / ky,
        m * c / ky,
        -m * (-s * x + c * y) / ky,
        0.0,
        0.0,
        1.0,
    ]
}

fn scale_calibration(
    o: &ScaleOptions,
    method: &str,
    k: [f64; 2],
    covariance: Option<[[f64; 2]; 2]>,
) -> Result<Calibration, NodeError> {
    let h = scale_matrix(o, k[0], k[1]);
    let covariance = covariance.and_then(|c| {
        let j = jacobian(&k, &[k[0] * 1e-6, k[1] * 1e-6], &|k| {
            Some(scale_matrix(o, k[0], k[1]).to_vec())
        })?;
        let c = DMatrix::from_fn(2, 2, |i, j| c[i][j]);
        Some(Grid::from_matrix(&(&j * c * j.transpose())))
    });
    let [w, hh] = o.size.map(f64::from);
    let domain = if o.region.is_empty() {
        vec![[0.0, 0.0], [w, 0.0], [w, hh], [0.0, hh]]
    } else {
        o.region.clone()
    };
    let calibration = Calibration {
        id: o.id.clone(),
        version: o.version,
        name: String::new(),
        method: method.into(),
        assumptions: vec![
            "every measured point lies in the plane of the known distances".into(),
            "the sensor is parallel to that plane and the lens does not distort: the scale is \
             the same everywhere, which a few distances do not show"
                .into(),
            "camera, lens and plane have not moved since".into(),
        ],
        frame: o.frame.clone(),
        plane: o.plane.clone(),
        unit: o.unit.clone(),
        image_width: i64::from(o.size[0]),
        image_height: i64::from(o.size[1]),
        homography: Some(Grid {
            rows: 3,
            columns: 3,
            values: h.to_vec(),
        }),
        camera: None,
        pose: None,
        domain: Points::new(o.frame.clone(), domain),
        parameters: if covariance.is_some() {
            H_NAMES.iter().map(|n| (*n).to_owned()).collect()
        } else {
            Vec::new()
        },
        covariance,
        fit: summarise(&[], &o.frame, &o.unit, 0, None, None).0,
        validation: None,
        target: String::new(),
        target_uncertainty: None,
        views: Vec::new(),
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
        .map_err(|e| NodeError::invalid_input(e).with_code("invalid-calibration"))?;
    Ok(calibration)
}

/// A stated scale: `length` on the plane per pixel along each axis, with
/// its relative standard uncertainty when known. Nothing was measured.
pub fn stated_scale(
    o: &ScaleOptions,
    per_pixel: [&Length; 2],
    relative: Option<f64>,
) -> Result<Calibration, NodeError> {
    let mut k = [0.0; 2];
    for (k, length) in k.iter_mut().zip(per_pixel) {
        let v = length
            .in_units_of(&o.unit)
            .map_err(NodeError::invalid_input)?;
        if !(v.is_finite() && v > 0.0) {
            return Err(NodeError::invalid_input(format!(
                "the scale is {v} units per pixel"
            )));
        }
        *k = 1.0 / v;
    }
    // One uncertain factor for both axes.
    let c = relative.map(|r| {
        let u = [k[0] * r, k[1] * r];
        [[u[0] * u[0], u[0] * u[1]], [u[0] * u[1], u[1] * u[1]]]
    });
    let mut calibration = scale_calibration(o, "planar.stated_scale", k, c)?;
    calibration
        .fit
        .warnings
        .push("the scale was stated, not measured: there are no residuals".into());
    Ok(calibration.sealed())
}

/// A scale from distances somebody knows. Codes: `too-few-observations`,
/// `rank-deficient` (all distances run along one axis, but two scales were
/// asked for), `degenerate-geometry` (a distance of no length).
pub fn known_distances(
    o: &ScaleOptions,
    distances: &[KnownDistance],
    cancel: &CancellationToken,
) -> Result<Estimate, NodeError> {
    if distances.is_empty() {
        return Err(refuse("too-few-observations", "no known distance"));
    }
    let (s, c) = o.angle.sin_cos();
    let mut rows = Vec::new();
    for d in distances {
        if d.from.frame != o.frame || d.to.frame != o.frame {
            return Err(NodeError::invalid_input(format!(
                "a distance is in frame `{}`, the calibration in `{}`",
                d.from.frame, o.frame
            ))
            .with_code("frame-mismatch"));
        }
        let v = [d.to.x - d.from.x, d.to.y - d.from.y];
        let v = [c * v[0] + s * v[1], -s * v[0] + c * v[1]];
        let length = d
            .length
            .in_units_of(&o.unit)
            .map_err(NodeError::invalid_input)?;
        let usable = length.is_finite() && length > 0.0 && v[0].hypot(v[1]) > 0.0;
        if !usable || !(d.weight.is_finite() && d.weight >= 0.0) {
            return Err(refuse(
                "degenerate-geometry",
                format!(
                    "a known distance of {} {} over {:.3} pixels with weight {}",
                    d.length.value,
                    d.length.unit,
                    v[0].hypot(v[1]),
                    d.weight
                ),
            ));
        }
        rows.push((v, length, d.weight));
    }
    let kept = rows.iter().filter(|r| r.2 > 0.0).count();
    let mean = rows.iter().map(|r| r.2).sum::<f64>() / kept.max(1) as f64;
    // The error is that of the marked distance in the image: along the
    // line, |v| against what the scales make of the length.
    let predicted = |k: [f64; 2], v: [f64; 2], length: f64| {
        let units = (v[0] / k[0]).hypot(v[1] / k[1]);
        v[0].hypot(v[1]) * length / units
    };
    let terms: Vec<Term> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.2 > 0.0)
        .map(|(index, r)| Term {
            group: 0,
            index,
            weight: r.2 / mean,
        })
        .collect();
    let first = rows
        .iter()
        .map(|(v, l, w)| w * v[0].hypot(v[1]) * l)
        .sum::<f64>()
        / rows.iter().map(|(_, l, w)| w * l * l).sum::<f64>();
    let p = if o.separate { 2 } else { 1 };
    if terms.len() < p {
        return Err(refuse(
            "too-few-observations",
            format!("{} distances for {p} scales", terms.len()),
        ));
    }
    let both = |p: &[f64]| [p[0], *p.last().unwrap_or(&p[0])];
    let problem = Problem {
        shared: p,
        per_group: 0,
        groups: 1,
        terms: &terms,
        residual: &|t, p, _| {
            let k = both(p);
            if k[0] <= 0.0 || k[1] <= 0.0 {
                return None;
            }
            let (v, l, _) = rows[t.index];
            Some([v[0].hypot(v[1]) - predicted(k, v, l), 0.0])
        },
        shared_steps: &vec![first * 1e-6; p],
        group_steps: &[],
        fixed: &[],
    };
    let solution = problem.solve(vec![first; p], Stop::default(), cancel)?;
    let k = both(&solution.parameters);
    // One equation per distance, not two.
    let freedom = terms.len() as i64 - p as i64;
    let spread = (freedom > 0).then(|| (solution.squares / freedom as f64).sqrt());
    // What is stated about marking and lengths. Residuals show how well the
    // ends were marked, not that every length is off in the same way.
    let marking = o.sigma.or(spread.map(|_| 0.0));
    let stated = marking.and_then(|marking| {
        let mut worst = 0.0f64;
        for (d, (v, l, _)) in distances.iter().zip(&rows) {
            let length = match &d.uncertainty {
                Some(u) => u.in_units_of(&o.unit).ok()? / l * v[0].hypot(v[1]),
                None => 0.0,
            };
            worst = worst.max((2.0 * marking * marking + length * length).sqrt());
        }
        Some(worst)
    });
    let covariance = spread.into_iter().chain(stated).reduce(f64::max).map(|s| {
        let c = |i: usize, j: usize| solution.cofactor[(i.min(p - 1), j.min(p - 1))] * s * s;
        [[c(0, 0), c(0, 1)], [c(1, 0), c(1, 1)]]
    });
    let mut calibration = scale_calibration(
        o,
        if o.separate {
            "planar.known_distances_xy"
        } else {
            "planar.known_distances"
        },
        k,
        covariance,
    )?;
    // Shown as the far end's error along the line.
    let seen: Vec<Seen> = distances
        .iter()
        .zip(&rows)
        .enumerate()
        .map(|(i, (d, (v, l, w)))| {
            let f = predicted(k, *v, *l) / v[0].hypot(v[1]);
            Seen {
                view: format!("distance {}", i + 1),
                at: Correspondence {
                    id: i as i64,
                    target: [*l, 0.0],
                    image: d.to.xy(),
                    weight: *w,
                },
                predicted: [
                    d.from.x + f * (d.to.x - d.from.x),
                    d.from.y + f * (d.to.y - d.from.y),
                ],
                on_plane: Some([(v[0] / k[0]).hypot(v[1] / k[1]), 0.0]),
                reason: if *w > 0.0 { "" } else { "excluded" },
            }
        })
        .collect();
    let (mut quality, residuals) = summarise(
        &seen,
        &o.frame,
        &o.unit,
        freedom,
        spread,
        Some(solution.condition),
    );
    quality.views = 1;
    if freedom == 0 {
        quality.warnings.push(
            "no more distances than scales: the residuals are zero whatever the truth".into(),
        );
    }
    calibration.fit = quality;
    calibration.target = format!("{} known distances", terms.len());
    calibration.target_uncertainty = largest(distances.iter().map(|d| d.uncertainty.as_ref()));
    Ok(Estimate {
        calibration: calibration.sealed(),
        residuals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraModel, rotation};
    use crate::fit::{Placement, Validation, validate};
    use crate::record::At;
    use crate::target::{Target, TargetKind};

    const SIZE: [u32; 2] = [1280, 960];

    fn board() -> Target {
        Target::grid("board", TargetKind::Checkerboard, 9, 7, Length::mm(10.0)).unwrap()
    }

    /// The board seen through `f`, with normal noise.
    fn see(f: impl Fn([f64; 2]) -> [f64; 2], noise: f64, seed: u64) -> Observation {
        let t = board();
        let mut random = Random::new(seed);
        let features: Vec<_> = (0..t.points.xy.len())
            .map(|i| {
                let q = f(t.points.xy[i]);
                (
                    i as i64,
                    [
                        q[0] + noise * random.normal(),
                        q[1] + noise * random.normal(),
                    ],
                )
            })
            .collect();
        let mut o = Observation::found(&t, "image", SIZE, &features).unwrap();
        o.view = format!("view{seed}");
        o
    }

    fn fit(o: &Observation, options: &PlanarOptions) -> Result<Estimate, NodeError> {
        calibrate(std::slice::from_ref(o), options, &CancellationToken::new())
    }

    fn with(model: PlanarModel) -> PlanarOptions {
        PlanarOptions {
            model,
            ..PlanarOptions::default()
        }
    }

    /// The largest error of the calibration over the board, in mm.
    fn worst(c: &Calibration, f: impl Fn([f64; 2]) -> [f64; 2]) -> f64 {
        let m = c.mapping().unwrap().into_mapping();
        board()
            .points
            .xy
            .iter()
            .map(|p| {
                let q = m.map_within(f(*p)).unwrap();
                (q[0] - p[0]).hypot(q[1] - p[1])
            })
            .fold(0.0, f64::max)
    }

    const PERSPECTIVE: [f64; 9] = [9.0, 0.6, 200.0, -0.4, 9.5, 150.0, 4e-4, -3e-4, 1.0];

    fn perspective(p: [f64; 2]) -> [f64; 2] {
        through(&PERSPECTIVE, p).unwrap()
    }

    #[test]
    fn every_model_recovers_its_own_mapping() {
        let turn = |p: [f64; 2]| {
            let (s, c) = 0.3f64.sin_cos();
            [
                300.0 + 9.0 * (c * p[0] - s * p[1]),
                100.0 + 9.0 * (s * p[0] + c * p[1]),
            ]
        };
        let two = |p: [f64; 2]| {
            let (s, c) = (-0.2f64).sin_cos();
            let (x, y) = (9.0 * p[0], 8.0 * p[1]);
            [100.0 + c * x - s * y, 250.0 + s * x + c * y]
        };
        let shear = |p: [f64; 2]| [100.0 + 9.0 * p[0] + p[1], 90.0 + 0.5 * p[0] + 8.0 * p[1]];
        let up = |p: [f64; 2]| [100.0 + 9.0 * p[0], 800.0 - 9.0 * p[1]];
        #[allow(clippy::type_complexity)]
        let cases: [(PlanarModel, &dyn Fn([f64; 2]) -> [f64; 2]); 6] = [
            (PlanarModel::Similarity, &turn),
            (PlanarModel::Similarity, &up),
            (PlanarModel::Anisotropic, &two),
            (PlanarModel::Anisotropic, &up),
            (PlanarModel::Affine, &shear),
            (PlanarModel::Projective, &perspective),
        ];
        for (model, f) in cases {
            let e = fit(&see(f, 0.0, 1), &with(model)).unwrap();
            assert!(e.calibration.fit.rms < 1e-9, "{model:?}");
            assert!(worst(&e.calibration, f) < 1e-9, "{model:?}");
            assert_eq!(e.residuals.len(), 63);
            assert_eq!(e.calibration.fit.freedom, 126 - model.parameters() as i64);
        }
        // A model too simple shows in its residuals.
        let e = fit(&see(perspective, 0.0, 1), &with(PlanarModel::Similarity)).unwrap();
        assert!(e.calibration.fit.rms > 1.0);
        let mut o = with(PlanarModel::Similarity);
        o.handedness = Handedness::Same;
        assert!(fit(&see(up, 0.0, 1), &o).unwrap().calibration.fit.rms > 10.0);
        o.model = PlanarModel::Affine;
        let e = fit(&see(up, 0.0, 1), &o).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("wrong-handedness"));
    }

    #[test]
    fn the_stated_covariance_is_that_of_repeated_fits() {
        // Map one pixel with 400 calibrations from noisy views and compare
        // the spread with the one a single calibration states.
        let at = perspective([75.0, 10.0]);
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        let mut stated = [0.0; 2];
        for seed in 0..400 {
            let e = fit(&see(perspective, 0.1, seed), &with(PlanarModel::Projective)).unwrap();
            let c = &e.calibration;
            let h = c.homography.as_ref().unwrap().values.clone();
            let q = through(&h.clone().try_into().unwrap(), at).unwrap();
            xs.push(q[0]);
            ys.push(q[1]);
            let cov = c.covariance.as_ref().unwrap().matrix().unwrap();
            let j = jacobian(&h, &[1e-7; 9], &|h| {
                through(&h.to_vec().try_into().ok()?, at)
                    .ok()
                    .map(|q| q.to_vec())
            })
            .unwrap();
            let own = &j * cov * j.transpose();
            stated[0] += own[(0, 0)] / 400.0;
            stated[1] += own[(1, 1)] / 400.0;
        }
        for (v, s) in [(xs, stated[0]), (ys, stated[1])] {
            let m = v.iter().sum::<f64>() / v.len() as f64;
            let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64;
            // 400 samples give a variance to about 7 %.
            assert!((var / s - 1.0).abs() < 0.2, "{var:e} {s:e}");
        }
    }

    #[test]
    fn outliers_are_found_named_and_left_out() {
        let mut o = see(perspective, 0.05, 5);
        for i in [3usize, 17, 40, 41, 50] {
            o.image_points.xy[i][0] += 15.0 + i as f64;
        }
        let plain = fit(&o, &with(PlanarModel::Projective)).unwrap();
        assert!(plain.calibration.fit.max > 5.0);
        let options = PlanarOptions {
            robust: Some(Robust {
                threshold: 0.5,
                seed: 1,
            }),
            ..with(PlanarModel::Projective)
        };
        let e = fit(&o, &options).unwrap();
        let out: Vec<i64> = e
            .residuals
            .iter()
            .filter(|r| r.reason == "outlier")
            .map(|r| r.id)
            .collect();
        assert_eq!(out, [3, 17, 40, 41, 50]);
        assert_eq!(e.calibration.fit.points, 58);
        assert!(e.calibration.fit.rms < 0.1);
        assert!(worst(&e.calibration, perspective) < 0.02);
        let again = fit(&o, &options).unwrap();
        assert_eq!(again.calibration, e.calibration, "sampling is seeded");
        // A person's exclusions are another reason.
        o.exclude(&[0], "glare").unwrap();
        let e = fit(&o, &options).unwrap();
        assert_eq!(e.residuals[0].reason, "excluded");
        // Noise alone is no mapping.
        let mut random = Random::new(3);
        for p in &mut o.image_points.xy {
            *p = [random.uniform() * 1000.0, random.uniform() * 900.0];
        }
        let e = fit(&o, &options).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("too-many-outliers"));
    }

    #[test]
    fn weights_say_which_positions_count() {
        let mut o = see(perspective, 0.0, 1);
        o.image_points.xy[10][0] += 8.0;
        o.weights = vec![1.0; 63];
        let even = fit(&o, &with(PlanarModel::Projective)).unwrap();
        o.weights[10] = 1e-6;
        let e = fit(&o, &with(PlanarModel::Projective)).unwrap();
        assert!(worst(&e.calibration, perspective) < 1e-4);
        assert!(worst(&even.calibration, perspective) > 1e-2);
        o.weights[10] = 0.0;
        let e = fit(&o, &with(PlanarModel::Projective)).unwrap();
        assert!(worst(&e.calibration, perspective) < 1e-9);
        assert_eq!(e.calibration.fit.excluded, 1);
    }

    #[test]
    fn views_that_cannot_calibrate_are_refused() {
        let code = |o: &Observation, m| fit(o, &with(m)).unwrap_err().code.unwrap();
        let mut o = see(perspective, 0.0, 1);
        let rest: Vec<i64> = (3..63).collect();
        o.exclude(&rest, "").unwrap();
        assert_eq!(code(&o, PlanarModel::Projective), "too-few-observations");
        // One row of the board.
        let mut o = see(perspective, 0.0, 1);
        let rest: Vec<i64> = (9..63).collect();
        o.exclude(&rest, "").unwrap();
        assert_eq!(code(&o, PlanarModel::Projective), "degenerate-geometry");
        assert_eq!(code(&o, PlanarModel::Affine), "degenerate-geometry");
        // A row does determine a similarity.
        assert!(fit(&o, &with(PlanarModel::Similarity)).is_ok());
        // Four corners, three of them on a line.
        let mut o = see(perspective, 0.0, 1);
        let rest: Vec<i64> = (0..63).filter(|i| ![0, 4, 8, 62].contains(i)).collect();
        o.exclude(&rest, "").unwrap();
        assert_eq!(code(&o, PlanarModel::Projective), "degenerate-geometry");
        // Exactly enough: it fits, and says that this proves nothing.
        let mut o = see(perspective, 0.3, 1);
        let rest: Vec<i64> = (0..63).filter(|i| ![0, 8, 54, 62].contains(i)).collect();
        o.exclude(&rest, "").unwrap();
        let e = fit(&o, &with(PlanarModel::Projective)).unwrap();
        assert!(e.calibration.fit.rms < 1e-6 && e.calibration.fit.freedom == 0);
        assert!(!e.calibration.fit.warnings.is_empty());
        assert!(e.calibration.covariance.is_none(), "nothing is known");
    }

    fn lens() -> Calibration {
        let camera = Camera::pinhole(SIZE, 1400.0, 1400.0, 640.0, 480.0)
            .with_distortion(CameraModel::Brown, &[-0.15, 0.03, 0.0, 0.0, 0.0]);
        let names = Camera::parameter_names(CameraModel::Brown);
        let n = names.len();
        let mut c = DMatrix::zeros(n, n);
        for (k, s) in [1.0, 1.0, 0.8, 0.8, 1e-3, 1e-3, 1e-5, 1e-5, 1e-3]
            .iter()
            .enumerate()
        {
            c[(k, k)] = s * s;
        }
        Calibration {
            id: "lens".into(),
            homography: None,
            plane: String::new(),
            image_width: 1280,
            image_height: 960,
            camera: Some(camera),
            domain: Points::default(),
            parameters: names.iter().map(|s| (*s).to_owned()).collect(),
            covariance: Some(Grid::from_matrix(&c)),
            ..crate::calibration::tests::sample()
        }
        .sealed()
    }

    #[test]
    fn a_plane_is_found_through_a_lens_with_and_without_its_pose() {
        let l = lens();
        l.check().unwrap();
        let camera = l.camera.clone().unwrap();
        let (r, t) = (
            rotation([0.35, -0.2, 0.1]),
            Vector3::new(-38.0, -28.0, 160.0),
        );
        for radius in [0.0, 3.0] {
            let f = |p: [f64; 2]| predict(&camera, &r, &t, p, 0.0).unwrap();
            let seen = see(|p| predict(&camera, &r, &t, p, radius).unwrap(), 0.0, 2);
            for model in [PlanarModel::Projective, PlanarModel::Camera] {
                let options = PlanarOptions {
                    camera: Some(l.clone()),
                    disc: (radius > 0.0).then_some(Length::mm(2.0 * radius)),
                    ..with(model)
                };
                let e = fit(&seen, &options).unwrap();
                assert!(worst(&e.calibration, f) < 1e-7, "{model:?} {radius}");
                assert_eq!(e.calibration.pose.is_some(), model == PlanarModel::Camera);
                // The plane follows the camera: both are in the covariance.
                assert_eq!(e.calibration.parameters.len(), 18);
                e.calibration.check().unwrap();
                if radius > 0.0 {
                    // Ignoring the discs' perspective leaves an error.
                    let plain = PlanarOptions {
                        disc: None,
                        ..options
                    };
                    let e = fit(&seen, &plain).unwrap();
                    assert!(worst(&e.calibration, f) > 1e-4);
                }
            }
            // Ignoring the lens leaves an error in the residuals.
            let e = fit(&seen, &with(PlanarModel::Projective)).unwrap();
            assert!(e.calibration.fit.rms > 0.1, "{}", e.calibration.fit.rms);
        }
    }

    #[test]
    fn the_plane_can_have_its_own_axes() {
        let options = PlanarOptions {
            origin: [40.0, 30.0],
            angle: std::f64::consts::FRAC_PI_2,
            ..with(PlanarModel::Projective)
        };
        let e = fit(&see(perspective, 0.0, 1), &options).unwrap();
        let m = e.calibration.mapping().unwrap().into_mapping();
        // 10 mm along the target's y axis is now along x.
        let q = m.map_within(perspective([40.0, 40.0])).unwrap();
        assert!((q[0] - 10.0).abs() < 1e-9 && q[1].abs() < 1e-9, "{q:?}");
    }

    #[test]
    fn validation_uses_other_views_only() {
        let e = fit(&see(perspective, 0.1, 1), &with(PlanarModel::Projective)).unwrap();
        let same = validate(
            &e.calibration,
            &[see(perspective, 0.1, 1)],
            &Validation::default(),
            &CancellationToken::new(),
        )
        .unwrap_err();
        assert_eq!(same.code.as_deref(), Some("validation-not-independent"));
        let v = validate(
            &e.calibration,
            &[see(perspective, 0.1, 2)],
            &Validation::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(v.calibration.status, Status::Validated);
        let q = v.calibration.validation.as_ref().unwrap();
        // One coordinate has 0.1 px, a distance √2 of it; on the plane a
        // ninth of that.
        assert!((0.10..0.19).contains(&q.rms), "{}", q.rms);
        let mm = q.plane_rms.as_ref().unwrap().value;
        assert!((0.010..0.022).contains(&mm), "{mm}");
        // A plane that has moved shows.
        let moved = |p: [f64; 2]| perspective([p[0] * 1.01, p[1]]);
        let v = validate(
            &e.calibration,
            &[see(moved, 0.1, 3)],
            &Validation::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        let q = v.calibration.validation.as_ref().unwrap();
        assert!(q.rms > 2.0 && !q.warnings.is_empty());
        // The target put down elsewhere: only its shape is judged.
        let elsewhere = |p: [f64; 2]| {
            let (s, c) = 0.3f64.sin_cos();
            perspective([6.0 + c * p[0] - s * p[1], -4.0 + s * p[0] + c * p[1]])
        };
        let mut view = see(elsewhere, 0.1, 4);
        view.view = "elsewhere".into();
        let how = |placement| Validation {
            placement,
            ..Validation::default()
        };
        let check = |placement| {
            validate(
                &e.calibration,
                &[view.clone()],
                &how(placement),
                &CancellationToken::new(),
            )
            .unwrap()
            .calibration
            .validation
            .unwrap()
        };
        assert!(check(Placement::Fixed).rms > 20.0);
        let q = check(Placement::Moved);
        assert!((0.10..0.19).contains(&q.rms), "{}", q.rms);
        assert_eq!(q.freedom, 2 * q.points - 3);
    }

    fn scale_options(separate: bool) -> ScaleOptions {
        ScaleOptions {
            id: "scale".into(),
            version: 1,
            separate,
            size: SIZE,
            frame: "image".into(),
            plane: "plane".into(),
            unit: Length::mm(1.0),
            origin: [100.0, 200.0],
            angle: 0.0,
            y_up: true,
            region: Vec::new(),
            sigma: None,
        }
    }

    fn known(from: [f64; 2], to: [f64; 2], mm: f64) -> KnownDistance {
        KnownDistance {
            from: At::new(from, "image"),
            to: At::new(to, "image"),
            length: Length::mm(mm),
            uncertainty: None,
            weight: 1.0,
        }
    }

    #[test]
    fn scales_come_from_known_distances() {
        let none = CancellationToken::new();
        let one = known_distances(
            &scale_options(false),
            &[known([100.0, 100.0], [600.0, 100.0], 25.0)],
            &none,
        )
        .unwrap();
        let m = one.calibration.mapping().unwrap().into_mapping();
        let q = m.map_within([300.0, 100.0]).unwrap();
        assert!(
            (q[0] - 10.0).abs() < 1e-12 && (q[1] - 5.0).abs() < 1e-12,
            "{q:?}"
        );
        assert!(one.calibration.covariance.is_none());
        assert_eq!(one.calibration.fit.warnings.len(), 1);

        // 20 px/mm along x, 10 px/mm along y, one of them oblique.
        let several = [
            known([0.0, 0.0], [200.0, 0.0], 10.0),
            known([0.0, 0.0], [0.0, 300.0], 30.0),
            known([0.0, 0.0], [60.0, 40.0], 5.0),
        ];
        let e = known_distances(&scale_options(true), &several, &none).unwrap();
        let m = e.calibration.mapping().unwrap().into_mapping();
        let q = m.map_within([120.0, 190.0]).unwrap();
        assert!(
            (q[0] - 1.0).abs() < 1e-9 && (q[1] - 1.0).abs() < 1e-9,
            "{q:?}"
        );
        assert!(e.calibration.fit.rms < 1e-9 && e.calibration.fit.freedom == 1);
        // One scale for both does not fit, and says so.
        let e = known_distances(&scale_options(false), &several, &none).unwrap();
        assert!(e.calibration.fit.rms > 10.0);
        let e = known_distances(&scale_options(true), &several[..1], &none).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("too-few-observations"));
        let along = [several[0].clone(), known([0.0, 9.0], [400.0, 9.0], 20.0)];
        let e = known_distances(&scale_options(true), &along, &none).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("rank-deficient"));
        let e = known_distances(
            &scale_options(false),
            &[known([1.0, 1.0], [1.0, 1.0], 5.0)],
            &none,
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("degenerate-geometry"));
    }

    #[test]
    fn a_stated_scale_says_that_it_is_stated() {
        let um = Length::new(50.0, "um");
        let c = stated_scale(&scale_options(false), [&um, &um], Some(0.01)).unwrap();
        let m = c.mapping().unwrap().into_mapping();
        let q = m.map_within([300.0, 200.0]).unwrap();
        assert!((q[0] - 10.0).abs() < 1e-12);
        assert!(c.fit.warnings[0].contains("stated") && c.fit.points == 0);
        let var = c.covariance.unwrap().matrix().unwrap()[(0, 0)];
        assert!((var.sqrt() - 0.0005).abs() < 1e-9);
    }
}
