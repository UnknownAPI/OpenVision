//! The plane a calibration gives, moved along its normal: the target lay on
//! the table, the surface to measure is the top of the part.
//!
//! A homography alone does not say how the picture changes with the height.
//! With the camera's focal lengths and principal point it does: `G`, the
//! inverse of the homography, is `λ·K·[r₁ r₂ t]`, so the plane `h` nearer to
//! the camera is `G + h·λ·K·n·e₃ᵀ` with the normal `n` towards the camera.

use nalgebra::{DMatrix, Matrix3, Vector3};
use ov_core::MappingError;

use crate::calibration::{Calibration, H_NAMES, Status, through};
use crate::camera::{Camera, Pose3d};
use crate::record::{Grid, Length};

fn invalid(m: impl Into<String>) -> MappingError {
    MappingError::new("invalid-calibration", m)
}

/// `h` (undistorted pixels to the plane) for the plane nearer to the camera
/// by `height`, in units of the plane.
fn raised(h: &Matrix3<f64>, k: &Matrix3<f64>, height: f64) -> Result<Matrix3<f64>, MappingError> {
    let singular = || MappingError::new("singular-mapping", "the homography has no inverse");
    let g = h.try_inverse().ok_or_else(singular)?;
    let m = k.try_inverse().ok_or_else(singular)? * g;
    let (a, b) = (m.column(0).into_owned(), m.column(1).into_owned());
    let scale = 0.5 * (a.norm() + b.norm());
    let mut n = a.cross(&b).normalize();
    // Where the camera's centre lies, as seen from the plane's origin.
    let away = n.dot(&m.column(2)) / scale;
    if away > 0.0 {
        n = -n;
    }
    let distance = away.abs();
    if !(distance.is_finite() && height < distance) {
        return Err(MappingError::new(
            "plane-behind-camera",
            format!("the camera is only {distance:.3} units of the plane away from it"),
        ));
    }
    let mut g = g;
    let shift = k * n * (height * scale);
    for i in 0..3 {
        g[(i, 2)] += shift[i];
    }
    g.try_inverse().ok_or_else(singular)
}

fn matrix(c: &Camera) -> Matrix3<f64> {
    Matrix3::new(c.fx, 0.0, c.cx, 0.0, c.fy, c.cy, 0.0, 0.0, 1.0)
}

impl Calibration {
    /// This calibration for a plane parallel to its own, `height` nearer to
    /// the camera (negative: further away), known to `uncertainty`. The axes
    /// of the plane stay above one another.
    ///
    /// It is a calibration of its own (`station.up_5mm`): nobody validated or
    /// approved it at that height.
    pub fn at_height(
        &self,
        height: &Length,
        uncertainty: &Length,
    ) -> Result<Calibration, MappingError> {
        let Some(h) = &self.homography else {
            return Err(MappingError::new(
                "no-measurement-plane",
                format!("{} describes no physical plane", self.reference()),
            ));
        };
        let Some(camera) = &self.camera else {
            return Err(MappingError::new(
                "no-camera-model",
                format!(
                    "{} knows the plane but not the camera: how the picture changes with the \
                     height takes the focal length. Estimate the plane with a camera",
                    self.reference()
                ),
            ));
        };
        if self.status == Status::Invalidated {
            return Err(invalid(format!(
                "{} is invalidated: {}",
                self.reference(),
                self.status_note
            )));
        }
        let up = height.in_units_of(&self.unit).map_err(invalid)?;
        let u = uncertainty.in_units_of(&self.unit).map_err(invalid)?;
        if !(up.is_finite() && u.is_finite() && u >= 0.0) {
            return Err(invalid(
                "the height and its uncertainty must be numbers, the uncertainty not below zero",
            ));
        }
        if h.values.len() != 9 || h.rows != 3 {
            return Err(invalid("the homography is not 3 × 3"));
        }
        let h = Matrix3::from_row_slice(&h.values);
        let new = raised(&h, &matrix(camera), up)?;
        let row = |m: &Matrix3<f64>| -> [f64; 9] { std::array::from_fn(|i| m[(i / 3, i % 3)]) };

        let mut c = self.clone();
        c.homography = Some(Grid {
            rows: 3,
            columns: 3,
            values: row(&new).to_vec(),
        });
        // The whole region has to see the new plane.
        let undo = camera.inverter();
        for p in &self.domain.xy {
            let q = if camera.is_distorted() {
                camera.pixel(undo(camera.normalise(*p))?)
            } else {
                *p
            };
            through(&row(&new), q)?;
        }
        c.covariance = self.raised_covariance(&h, camera, up, u)?;
        if c.covariance.is_none() {
            c.parameters = Vec::new();
        }
        if let Some(p) = &self.pose {
            let k = self.unit.in_units_of(&p.unit).map_err(invalid)?;
            let mut n: Vector3<f64> = p.r().column(2).into_owned();
            if n.dot(&p.t()) > 0.0 {
                n = -n;
            }
            c.pose = Some(Pose3d::new(
                &p.from,
                &p.to,
                &p.r(),
                &(p.t() + n * (up * k)),
                p.unit.clone(),
            ));
        }
        // Letters, digits and `_-.` only: it names a frame.
        let way = if height.value < 0.0 { "down" } else { "up" };
        let suffix = format!(".{way}_{}{}", height.value.abs(), height.unit);
        c.id = format!("{}{suffix}", self.id);
        c.plane = format!("{}{suffix}", self.plane);
        c.method = format!("{}, moved by height", self.method);
        c.assumptions.push(format!(
            "the measured surface is parallel to the plane of {} and {} {} nearer to the camera \
             (negative: further away), known to {} {}",
            self.reference(),
            height.value,
            height.unit,
            uncertainty.value,
            uncertainty.unit
        ));
        // These were found on the other plane.
        c.fit.plane_rms = None;
        c.fit.plane_max = None;
        c.validation = None;
        c.status = Status::Fitted;
        c.status_note = format!("moved from {} ({})", self.reference(), self.checksum);
        c.check().map_err(invalid)?;
        Ok(c.sealed())
    }

    /// The covariance of the moved homography and the camera. `None` when
    /// what it depends on is not known: the camera's parameters count even
    /// without distortion.
    fn raised_covariance(
        &self,
        h: &Matrix3<f64>,
        camera: &Camera,
        up: f64,
        u: f64,
    ) -> Result<Option<Grid>, MappingError> {
        let Some(c) = &self.covariance else {
            return Ok(None);
        };
        let c = c.matrix().map_err(invalid)?;
        let place = |name: &str| self.parameters.iter().position(|p| p == name);
        let names = H_NAMES.iter().chain(&["fx", "fy", "cx", "cy"]);
        let Some(at) = names.map(|n| place(n)).collect::<Option<Vec<_>>>() else {
            return Ok(None);
        };
        let start: Vec<f64> = (0..9)
            .map(|i| h[(i / 3, i % 3)])
            .chain([camera.fx, camera.fy, camera.cx, camera.cy])
            .collect();
        let eval = |p: &[f64], up: f64| {
            let k = Matrix3::new(p[9], 0.0, p[11], 0.0, p[10], p[12], 0.0, 0.0, 1.0);
            raised(&Matrix3::from_row_slice(&p[..9]), &k, up)
        };
        let n = self.parameters.len();
        // New entries of the homography against old parameters and height.
        let mut j = DMatrix::<f64>::identity(n, n);
        for a in &at[..9] {
            j[(*a, *a)] = 0.0;
        }
        for (i, column) in at.iter().enumerate() {
            let step = 1e-6 * start[i].abs().max(1e-6 * h.amax());
            let mut p = start.clone();
            p[i] = start[i] + step;
            let hi = eval(&p, up)?;
            p[i] = start[i] - step;
            let lo = eval(&p, up)?;
            for (e, row) in at[..9].iter().enumerate() {
                let d = (hi[(e / 3, e % 3)] - lo[(e / 3, e % 3)]) / (2.0 * step);
                j[(*row, *column)] = d;
            }
        }
        let mut moved = &j * c * j.transpose();
        if u > 0.0 {
            let step = 1e-4 * u;
            let d = (eval(&start, up + step)? - eval(&start, up - step)?) / (2.0 * step) * u;
            for (a, i) in at[..9].iter().enumerate() {
                for (b, k) in at[..9].iter().enumerate() {
                    moved[(*i, *k)] += d[(a / 3, a % 3)] * d[(b / 3, b % 3)];
                }
            }
        }
        // Symmetric in spite of rounding.
        let moved = (&moved + moved.transpose()) * 0.5;
        Ok(Some(Grid::from_matrix(&moved)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraModel, rotation};
    use crate::measure::distance;
    use ov_core::PlaneMapping;

    const VIEW: [f64; 3] = [0.35, -0.2, 0.1];

    /// The station's calibration as its camera and pose make it, not as an
    /// estimate.
    fn station() -> (Calibration, Camera, Pose3d) {
        let camera = Camera::pinhole([1280, 960], 1400.0, 1390.0, 650.0, 470.0)
            .with_distortion(CameraModel::Brown, &[-0.12, 0.05, 0.0, 0.001, -0.0005]);
        let pose = Pose3d::new(
            "plane",
            "camera",
            &rotation(VIEW),
            &Vector3::new(-40.0, -30.0, 300.0),
            Length::mm(1.0),
        );
        let (r, t) = (pose.r(), pose.t());
        let g =
            matrix(&camera) * Matrix3::from_columns(&[r.column(0).into(), r.column(1).into(), t]);
        let h = g.try_inverse().unwrap();
        let mut c = crate::calibration::tests::sample();
        c.image_width = 1280;
        c.image_height = 960;
        c.homography = Some(Grid {
            rows: 3,
            columns: 3,
            values: h.transpose().iter().copied().collect(),
        });
        c.camera = Some(camera.clone());
        c.pose = Some(pose.clone());
        c.domain.xy = vec![
            [100.0, 100.0],
            [1180.0, 100.0],
            [1180.0, 860.0],
            [100.0, 860.0],
        ];
        (c.sealed(), camera, pose)
    }

    /// The image of a position over the plane, nearer to the camera.
    fn seen(camera: &Camera, pose: &Pose3d, p: [f64; 2], height: f64) -> [f64; 2] {
        // The z axis of this pose points away from the camera.
        assert!(pose.r()[(2, 2)] > 0.0);
        camera.project(pose.apply([p[0], p[1], -height])).unwrap()
    }

    #[test]
    fn a_raised_part_is_measured_at_its_height() {
        let (c, camera, pose) = station();
        for height in [5.0, 25.0, -12.0] {
            let at = c.at_height(&Length::mm(height), &Length::mm(0.0)).unwrap();
            let m = at.mapping().unwrap();
            for p in [[0.0, 0.0], [60.0, 10.0], [20.0, 50.0], [80.0, 45.0]] {
                let q = m.map(seen(&camera, &pose, p, height)).unwrap();
                assert!(
                    (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-8,
                    "{height}: {q:?} for {p:?}"
                );
            }
            assert!(at.id.starts_with("station.") && at.check().is_ok());
            let moved = at.pose.unwrap().apply([3.0, 4.0, 0.0]);
            let truth = pose.apply([3.0, 4.0, -height]);
            assert!((0..3).all(|i| (moved[i] - truth[i]).abs() < 1e-9));
        }
        // Without it, 5 mm of height of 300 make 60 mm a millimetre too long.
        let m = c.mapping().unwrap().into_mapping();
        let ends = [[0.0, 20.0], [60.0, 20.0]].map(|p| seen(&camera, &pose, p, 5.0));
        let wrong = distance(&m, ends.as_flattened()).unwrap();
        assert!((0.8..1.6).contains(&(wrong - 60.0)), "{wrong}");
    }

    #[test]
    fn the_height_is_as_uncertain_as_stated() {
        let (mut c, camera, pose) = station();
        c.parameters = H_NAMES
            .iter()
            .chain(&Camera::parameter_names(CameraModel::Brown)[..])
            .map(|n| (*n).to_owned())
            .collect();
        let n = c.parameters.len();
        c.covariance = Some(Grid {
            rows: n,
            columns: n,
            values: vec![0.0; n * n],
        });
        let at = c.at_height(&Length::mm(10.0), &Length::mm(0.2)).unwrap();
        let m = at.mapping().unwrap();
        assert_eq!(m.sources(), Some(1), "only the height is uncertain");
        let ends = [[0.0, 20.0], [60.0, 20.0]].map(|p| seen(&camera, &pose, p, 10.0));
        let ends = ends.as_flattened();
        let one = distance(&m.perturbed(&[1.0]).unwrap(), ends).unwrap();
        // The same from calibrations of two heights.
        let length = |h: f64| {
            let c = c.at_height(&Length::mm(h), &Length::mm(0.0)).unwrap();
            distance(&c.mapping().unwrap().into_mapping(), ends).unwrap()
        };
        let slope = (length(10.2) - length(9.8)) / 2.0;
        assert!((length(10.0) - 60.0).abs() < 1e-8);
        assert!(slope.abs() > 0.03, "{slope}");
        assert!(((one - 60.0).abs() - slope.abs()).abs() < 1e-3 * slope.abs());
        // A camera known only to 1 % matters although the plane is exact.
        let fx = c.parameters.iter().position(|p| p == "fx").unwrap();
        let mut values = vec![0.0; n * n];
        values[fx * n + fx] = 14.0f64.powi(2);
        c.covariance.as_mut().unwrap().values = values;
        c.camera = Some(Camera::pinhole([1280, 960], 1400.0, 1390.0, 650.0, 470.0));
        let flat = c.mapping().unwrap();
        let raised = c.at_height(&Length::mm(10.0), &Length::mm(0.0)).unwrap();
        let raised = raised.mapping().unwrap();
        let spread = |m: &dyn PlaneMapping| {
            let d = m.perturbed(&vec![1.0; m.sources().unwrap()]).unwrap();
            let base = distance(&MappingOf(m).value(), ends).unwrap();
            (distance(&d, ends).unwrap() - base).abs()
        };
        assert!(spread(&raised) > 1e-4, "{}", spread(&raised));
        assert!(spread(&flat) < 1e-9);
    }

    /// The mapping itself, as a value: perturbed by nothing.
    struct MappingOf<'a>(&'a dyn PlaneMapping);
    impl MappingOf<'_> {
        fn value(&self) -> ov_core::MappingValue {
            let n = self.0.sources().unwrap();
            self.0.perturbed(&vec![0.0; n]).unwrap()
        }
    }

    #[test]
    fn what_cannot_be_raised_is_refused() {
        let (c, ..) = station();
        let up = |c: &Calibration, h: f64| {
            c.at_height(&Length::mm(h), &Length::mm(0.1))
                .map(|_| ())
                .unwrap_err()
                .code
        };
        assert_eq!(up(&c, 400.0), "plane-behind-camera");
        let mut blind = c.clone();
        blind.camera = None;
        assert_eq!(up(&blind, 5.0), "no-camera-model");
        let mut lost = c.clone();
        lost.status = Status::Invalidated;
        assert_eq!(up(&lost, 5.0), "invalid-calibration");
        assert!(c.at_height(&Length::mm(5.0), &Length::mm(-1.0)).is_err());
        // Nothing known about the parameters: said so, not zero.
        let at = c.at_height(&Length::mm(5.0), &Length::mm(0.1)).unwrap();
        assert!(at.covariance.is_none() && at.mapping().unwrap().sources().is_none());
        assert!(at.validation.is_none() && at.status == Status::Fitted);
    }
}
