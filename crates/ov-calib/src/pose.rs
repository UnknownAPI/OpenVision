//! Where a planar target is in front of a calibrated camera.
//!
//! One view of a plane has two poses that predict nearly the same image
//! when the plane is small or far away. Both are computed; the second is
//! reported with how much worse it fits, and a caller decides.

use nalgebra::DMatrix;
use ov_core::{CancellationToken, NodeError};

use crate::calibration::through;
use crate::camera::{
    Camera, CameraModel, Matrix3, Pose3d, Vector3, nearest_rotation, rotation, rotation_vector,
};
use crate::fit::{check_spread, circle_centre, disc_centre, homography};
use crate::observation::Correspondence;
use crate::record::Length;
use crate::solve::{Problem, Solution, Stop, Term, refuse};

/// One pose that explains a view.
#[derive(Clone, Debug)]
pub struct PoseFit {
    pub r: Matrix3,
    pub t: Vector3,
    /// Root mean square distance in pixels.
    pub rms: f64,
    pub solution: Solution,
}

impl PoseFit {
    pub fn pose(&self, from: &str, to: &str, unit: Length) -> Pose3d {
        Pose3d::new(from, to, &self.r, &self.t, unit)
    }

    /// The covariance of the pose as `rotation vector, translation`, for
    /// the variance of one image coordinate. The rotation part is of a
    /// small turn applied after the pose.
    pub fn covariance(&self, variance: f64) -> DMatrix<f64> {
        &self.solution.cofactor * variance
    }
}

/// Where a target position appears: its image, or the centre of the image
/// of a circle of `radius` around it.
pub(crate) fn predict(
    camera: &Camera,
    r: &Matrix3,
    t: &Vector3,
    p: [f64; 2],
    radius: f64,
) -> Option<[f64; 2]> {
    if radius > 0.0 {
        let h = [
            r[(0, 0)],
            r[(0, 1)],
            t[0],
            r[(1, 0)],
            r[(1, 1)],
            t[1],
            r[(2, 0)],
            r[(2, 1)],
            t[2],
        ];
        if camera.is_distorted() {
            return disc_centre(
                |p| {
                    let q = through(&h, p).ok()?;
                    camera.project([q[0], q[1], 1.0])
                },
                p,
                radius,
            );
        }
        let q = circle_centre(&h, p, radius)?;
        return camera.project([q[0], q[1], 1.0]);
    }
    let q = r * Vector3::new(p[0], p[1], 0.0) + t;
    camera.project(q.into())
}

/// A first pose from the homography of the undistorted view.
pub(crate) fn first_pose(
    camera: &Camera,
    points: &[Correspondence],
) -> Result<(Matrix3, Vector3), NodeError> {
    let undo = camera.inverter();
    let mut from = Vec::with_capacity(points.len());
    let mut to = Vec::with_capacity(points.len());
    for c in points {
        // Positions the lens model cannot explain only miss the start.
        if let Ok(q) = undo(camera.normalise(c.image)) {
            from.push(c.target);
            to.push(q);
        }
    }
    check_spread(&from, 4, true, "on the target")?;
    let h = homography(&from, &to, &[])?;
    let column = |k: usize| Vector3::new(h[k], h[k + 3], h[k + 6]);
    let (a, b, t) = (column(0), column(1), column(2));
    let s = 2.0 / (a.norm() + b.norm());
    let (a, b, t) = (a * s, b * s, t * s);
    let m = Matrix3::from_columns(&[a, b, a.cross(&b)]);
    let r = nearest_rotation(&m)
        .filter(|r| r.iter().all(|v| v.is_finite()))
        .ok_or_else(|| refuse("degenerate-geometry", "the view gives no pose"))?;
    Ok((r, t))
}

pub(crate) fn refine_pose(
    camera: &Camera,
    points: &[Correspondence],
    radius: f64,
    start: (Matrix3, Vector3),
    stop: Stop,
    cancel: &CancellationToken,
) -> Result<PoseFit, NodeError> {
    let (r0, t0) = start;
    let terms: Vec<Term> = points
        .iter()
        .enumerate()
        .map(|(index, c)| Term {
            group: 0,
            index,
            weight: c.weight,
        })
        .collect();
    let place = |g: &[f64]| {
        (
            rotation([g[0], g[1], g[2]]) * r0,
            Vector3::new(g[3], g[4], g[5]),
        )
    };
    let far = t0.norm().max(1e-9);
    let problem = Problem {
        shared: 0,
        per_group: 6,
        groups: 1,
        terms: &terms,
        residual: &|term, _, g| {
            let c = &points[term.index];
            let (r, t) = place(g);
            let q = predict(camera, &r, &t, c.target, radius)?;
            Some([c.image[0] - q[0], c.image[1] - q[1]])
        },
        shared_steps: &[],
        group_steps: &[1e-6, 1e-6, 1e-6, far * 1e-6, far * 1e-6, far * 1e-6],
        fixed: &[],
    };
    let solution = problem.solve(vec![0.0, 0.0, 0.0, t0[0], t0[1], t0[2]], stop, cancel)?;
    let (r, t) = place(&solution.parameters);
    let weight: f64 = points.iter().map(|c| c.weight).sum();
    Ok(PoseFit {
        r,
        t,
        rms: (solution.squares / weight).sqrt(),
        solution,
    })
}

/// The poses that explain a view, best first: one, or two when the second
/// is a different minimum. Codes: `unsupported-camera-model`,
/// `too-few-observations`, `degenerate-geometry`, `target-behind-camera`.
pub fn planar_pose(
    camera: &Camera,
    points: &[Correspondence],
    radius: f64,
    cancel: &CancellationToken,
) -> Result<Vec<PoseFit>, NodeError> {
    if camera.model == CameraModel::Orthographic {
        return Err(refuse(
            "unsupported-camera-model",
            "parallel projection does not show how far away something is: it gives no pose",
        ));
    }
    let start = first_pose(camera, points)?;
    if start.1[2] <= 0.0 {
        return Err(refuse(
            "target-behind-camera",
            "the target would be behind the camera: the identities or the order of the \
             positions are wrong",
        ));
    }
    let best = refine_pose(camera, points, radius, start, Stop::default(), cancel)?;
    // The other minimum: the plane's normal mirrored at the line of sight,
    // keeping the target's centre and its direction in the image.
    let n = points.len() as f64;
    let centre = [0, 1].map(|k| points.iter().map(|c| c.target[k]).sum::<f64>() / n);
    let centre = Vector3::new(centre[0], centre[1], 0.0);
    let there = best.r * centre + best.t;
    let half = std::f64::consts::PI;
    let sight = there.normalize() * half;
    let r = rotation(sight.into()) * best.r * rotation([0.0, 0.0, half]);
    let t = there - r * centre;
    let mut found = vec![best];
    if let Ok(other) = refine_pose(camera, points, radius, (r, t), Stop::default(), cancel) {
        let turn = Vector3::from(rotation_vector(&(other.r * found[0].r.transpose()))).norm();
        if turn > 2e-3 && other.t[2] > 0.0 {
            if other.rms < found[0].rms {
                found.insert(0, other);
            } else {
                found.push(other);
            }
        }
    }
    Ok(found)
}

/// The homography from undistorted pixels to the target's plane, its
/// denominator 1 at `at` (an undistorted pixel that sees the plane).
pub(crate) fn plane_homography(
    camera: &Camera,
    r: &Matrix3,
    t: &Vector3,
    at: [f64; 2],
) -> Option<[f64; 9]> {
    let k = Matrix3::from_row_slice(&camera.matrix());
    let m = k * Matrix3::from_columns(&[r.column(0).into(), r.column(1).into(), *t]);
    let h = m.try_inverse()?;
    let h: [f64; 9] = std::array::from_fn(|i| h[(i / 3, i % 3)]);
    let w = h[6] * at[0] + h[7] * at[1] + h[8];
    let h = h.map(|v| v / w);
    through(&h, at).ok().map(|_| h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(camera: &Camera, r: &Matrix3, t: &Vector3, radius: f64) -> Vec<Correspondence> {
        let mut out = Vec::new();
        for j in 0..6 {
            for i in 0..9 {
                let target = [f64::from(i) * 10.0, f64::from(j) * 10.0];
                out.push(Correspondence {
                    id: i64::from(j * 9 + i),
                    target,
                    image: predict(camera, r, t, target, radius).unwrap(),
                    weight: 1.0,
                });
            }
        }
        out
    }

    fn camera() -> Camera {
        Camera::pinhole([1280, 960], 1400.0, 1405.0, 645.0, 478.0)
            .with_distortion(CameraModel::Brown, &[-0.2, 0.05, 0.0005, -0.0003, 0.0])
    }

    #[test]
    fn a_known_pose_is_found_again() {
        for (v, t) in [
            ([0.3, -0.4, 0.2], [-30.0, -20.0, 250.0]),
            ([0.0, 0.0, 0.0], [-40.0, -25.0, 300.0]),
            ([-0.6, 0.2, 2.5], [40.0, 30.0, 400.0]),
        ] {
            let (r, t) = (rotation(v), Vector3::from(t));
            for radius in [0.0, 4.0] {
                let seen = view(&camera(), &r, &t, radius);
                let fits =
                    planar_pose(&camera(), &seen, radius, &CancellationToken::new()).unwrap();
                assert!((fits[0].r - r).amax() < 1e-9, "{}", fits[0].r);
                assert!((fits[0].t - t).amax() < 1e-6);
                assert!(fits[0].rms < 1e-9);
                let pose = fits[0].pose("target", "camera", Length::mm(1.0));
                pose.check().unwrap();
            }
        }
    }

    #[test]
    fn the_second_pose_of_a_tilted_plane_is_reported() {
        let (r, t) = (rotation([0.5, 0.0, 0.0]), Vector3::new(-40.0, -25.0, 900.0));
        let seen = view(&camera(), &r, &t, 0.0);
        let fits = planar_pose(&camera(), &seen, 0.0, &CancellationToken::new()).unwrap();
        assert_eq!(fits.len(), 2);
        assert!((fits[0].r - r).amax() < 1e-8);
        assert!(
            fits[1].rms > fits[0].rms && fits[1].rms < 3.0,
            "{}",
            fits[1].rms
        );
        // Tilted the other way.
        assert!(fits[1].r[(2, 1)] * r[(2, 1)] < 0.0);
    }

    #[test]
    fn the_plane_of_a_pose_is_the_inverse_of_projection() {
        let ideal = Camera::pinhole([1280, 960], 1400.0, 1405.0, 645.0, 478.0);
        let (r, t) = (
            rotation([0.3, -0.4, 0.2]),
            Vector3::new(-30.0, -20.0, 250.0),
        );
        let at = predict(&ideal, &r, &t, [40.0, 25.0], 0.0).unwrap();
        let h = plane_homography(&ideal, &r, &t, at).unwrap();
        let q = through(&h, predict(&ideal, &r, &t, [12.0, 34.0], 0.0).unwrap()).unwrap();
        assert!((q[0] - 12.0).abs() < 1e-9 && (q[1] - 34.0).abs() < 1e-9);
    }

    #[test]
    fn views_without_a_pose_are_refused() {
        let c = Camera {
            model: CameraModel::Orthographic,
            distortion: vec![],
            ..camera()
        };
        let (r, t) = (rotation([0.1, 0.0, 0.0]), Vector3::new(0.0, 0.0, 300.0));
        let seen = view(&camera(), &r, &t, 0.0);
        let none = CancellationToken::new();
        let e = planar_pose(&c, &seen, 0.0, &none).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("unsupported-camera-model"));
        let e = planar_pose(&camera(), &seen[..9], 0.0, &none).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("degenerate-geometry"));
    }
}
