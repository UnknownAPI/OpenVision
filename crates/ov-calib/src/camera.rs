//! Central camera models and poses.
//!
//! **Pixels.** `u = fx·x″ + cx`, with the platform's convention that a
//! pixel covers `[i, i+1)`: a principal point here is 0.5 larger than the
//! one of a library that puts the first pixel's centre at 0.
//! **Camera frame.** x to the right, y down, z along the optical axis,
//! right-handed. **Undistorted frame.** The pixels of an ideal pinhole
//! camera with the same matrix: `u = fx·X/Z + cx`.

use ov_core::{Literal, MappingError};

use crate::record::{Grid, Length, choice, literal_list, record};

choice! {
    /// How a camera's lens is described.
    CameraModel = "calib.camera_model", "Camera Model", "How light reaches the sensor, as a formula." {
        Pinhole = "pinhole", "Pinhole", "Perspective without distortion.";
        Brown = "radial_tangential", "Radial and Tangential",
            "Perspective with the coefficients k1, k2, p1, p2, k3 (Brown-Conrady).";
        Rational = "rational", "Rational",
            "Perspective with k1, k2, p1, p2, k3, k4, k5, k6: a quotient of two polynomials, for wide-angle lenses.";
        Fisheye = "fisheye", "Fisheye",
            "Equidistant projection with k1 to k4 of the angle to the axis (Kannala-Brandt).";
        Orthographic = "orthographic", "Orthographic Approximation",
            "Parallel projection of constant scale: an approximation for long working distances or a telecentric lens, not a calibration of one.";
    }
}

impl CameraModel {
    /// The names of its distortion coefficients, in order.
    pub fn coefficients(self) -> &'static [&'static str] {
        match self {
            CameraModel::Pinhole | CameraModel::Orthographic => &[],
            CameraModel::Brown => &["k1", "k2", "p1", "p2", "k3"],
            CameraModel::Rational => &["k1", "k2", "p1", "p2", "k3", "k4", "k5", "k6"],
            CameraModel::Fisheye => &["k1", "k2", "k3", "k4"],
        }
    }
}

record! {
    /// Intrinsic parameters: how one camera with one lens setting images.
    Camera = "calib.camera", "Camera Model",
        "The intrinsic parameters of a camera with its lens as it was set: focal lengths, principal point and distortion." {
        model: CameraModel, "Model", "The formula the parameters belong to.";
        image_width: i64, "Image Width", "Of the images the parameters hold for.";
        image_height: i64, "Image Height", "Of the images the parameters hold for.";
        fx: f64, "Focal Length X", "In pixel widths; for an orthographic model, pixels per length unit.";
        fy: f64, "Focal Length Y", "In pixel heights.";
        cx: f64, "Principal Point X", "In pixels, the first pixel covering 0 to 1.";
        cy: f64, "Principal Point Y", "In pixels, the first pixel covering 0 to 1.";
        distortion: Vec<f64>, "Distortion", "The model's coefficients in its order; empty for none.", literal_list();
    }
}

/// How many Newton steps an inversion may take.
const MAX_STEPS: u32 = 50;

impl Camera {
    pub fn pinhole(size: [u32; 2], fx: f64, fy: f64, cx: f64, cy: f64) -> Self {
        Self {
            model: CameraModel::Pinhole,
            image_width: i64::from(size[0]),
            image_height: i64::from(size[1]),
            fx,
            fy,
            cx,
            cy,
            distortion: Vec::new(),
        }
    }

    pub fn with_distortion(mut self, model: CameraModel, coefficients: &[f64]) -> Self {
        self.model = model;
        self.distortion = coefficients.to_vec();
        self
    }

    pub fn check(&self) -> Result<(), String> {
        for (what, v) in [("fx", self.fx), ("fy", self.fy)] {
            if !(v.is_finite() && v > 0.0) {
                return Err(format!("{what} is {v}"));
            }
        }
        if !(self.cx.is_finite() && self.cy.is_finite()) {
            return Err("the principal point is not finite".into());
        }
        if self.image_width < 1 || self.image_height < 1 {
            return Err(format!(
                "the image is {} × {}",
                self.image_width, self.image_height
            ));
        }
        let n = self.model.coefficients().len();
        if self.distortion.len() > n {
            return Err(format!(
                "the model {} has {n} coefficients, not {}",
                self.model.id(),
                self.distortion.len()
            ));
        }
        if self.distortion.iter().any(|v| !v.is_finite()) {
            return Err("a distortion coefficient is not finite".into());
        }
        Ok(())
    }

    fn k(&self, i: usize) -> f64 {
        self.distortion.get(i).copied().unwrap_or(0.0)
    }

    /// Whether positions before and after the lens differ.
    pub fn is_distorted(&self) -> bool {
        self.model == CameraModel::Fisheye || self.distortion.iter().any(|v| *v != 0.0)
    }

    /// Ideal normalised coordinates (X/Z, Y/Z) to distorted ones.
    pub fn distort(&self, p: [f64; 2]) -> [f64; 2] {
        let [x, y] = p;
        let r2 = x * x + y * y;
        match self.model {
            CameraModel::Pinhole | CameraModel::Orthographic => p,
            CameraModel::Fisheye => {
                let r = r2.sqrt();
                if r < 1e-12 {
                    return p;
                }
                let t = r.atan();
                let t2 = t * t;
                let d = t
                    * (1.0
                        + t2 * (self.k(0) + t2 * (self.k(1) + t2 * (self.k(2) + t2 * self.k(3)))));
                [x * d / r, y * d / r]
            }
            CameraModel::Brown | CameraModel::Rational => {
                let (p1, p2) = (self.k(2), self.k(3));
                let f = self.radial(r2);
                [
                    x * f + 2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x),
                    y * f + p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y,
                ]
            }
        }
    }

    fn radial(&self, r2: f64) -> f64 {
        let top = 1.0 + r2 * (self.k(0) + r2 * (self.k(1) + r2 * self.k(4)));
        if self.model == CameraModel::Rational {
            top / (1.0 + r2 * (self.k(5) + r2 * (self.k(6) + r2 * self.k(7))))
        } else {
            top
        }
    }

    /// `∂(distorted)/∂(ideal)` at an ideal normalised position.
    fn distort_jacobian(&self, p: [f64; 2]) -> [[f64; 2]; 2] {
        let h = 1e-6;
        let (a, b) = (
            self.distort([p[0] + h, p[1]]),
            self.distort([p[0] - h, p[1]]),
        );
        let (c, d) = (
            self.distort([p[0], p[1] + h]),
            self.distort([p[0], p[1] - h]),
        );
        let s = 0.5 / h;
        [
            [(a[0] - b[0]) * s, (c[0] - d[0]) * s],
            [(a[1] - b[1]) * s, (c[1] - d[1]) * s],
        ]
    }

    /// The largest ideal radius up to which the radial part still grows:
    /// beyond it the formula folds back and has no meaning.
    fn fold_radius(&self) -> f64 {
        let limit = 20.0;
        if !matches!(self.model, CameraModel::Brown | CameraModel::Rational) || !self.is_distorted()
        {
            return limit;
        }
        let g = |r: f64| r * self.radial(r * r);
        let steps = 2000;
        let mut previous = 0.0;
        for i in 1..=steps {
            // Finer near the axis, where images are.
            let t = f64::from(i) / f64::from(steps);
            let r = limit * t * t;
            let v = g(r);
            if !v.is_finite() || v <= previous {
                return limit * (f64::from(i - 1) / f64::from(steps)).powi(2);
            }
            previous = v;
        }
        limit
    }

    /// Distorted normalised coordinates back to ideal ones. Refused
    /// (`distortion-not-invertible`) where the formula has no inverse.
    pub fn undistort(&self, d: [f64; 2]) -> Result<[f64; 2], MappingError> {
        self.undistort_below(d, f64::INFINITY)
    }

    fn undistort_below(&self, d: [f64; 2], fold: f64) -> Result<[f64; 2], MappingError> {
        if !d.iter().all(|v| v.is_finite()) {
            return Err(MappingError::non_finite());
        }
        if !self.is_distorted() {
            return Ok(d);
        }
        let failed = || {
            MappingError::new(
                "distortion-not-invertible",
                format!(
                    "the lens model has no inverse at the normalised position ({:.4}, {:.4}): it \
                     lies beyond what the model describes",
                    d[0], d[1]
                ),
            )
        };
        let mut p = d;
        if self.model == CameraModel::Fisheye {
            let r = d[0].hypot(d[1]);
            if r < 1e-12 {
                return Ok(d);
            }
            // The angle, then the radius tan θ.
            let g = |t: f64| {
                let t2 = t * t;
                t * (1.0 + t2 * (self.k(0) + t2 * (self.k(1) + t2 * (self.k(2) + t2 * self.k(3)))))
            };
            let mut t = r.min(1.5);
            for _ in 0..MAX_STEPS {
                let slope = (g(t + 1e-7) - g(t - 1e-7)) / 2e-7;
                let step = (g(t) - r) / slope;
                t -= step;
                if !t.is_finite() {
                    return Err(failed());
                }
                if step.abs() < 1e-14 {
                    break;
                }
            }
            // An inverse beyond a quarter turn is behind the plane.
            if !(t > 0.0 && t < 1.55) || (g(t) - r).abs() > 1e-10 {
                return Err(failed());
            }
            let s = t.tan() / r;
            return Ok([d[0] * s, d[1] * s]);
        }
        for _ in 0..MAX_STEPS {
            let q = self.distort(p);
            let e = [q[0] - d[0], q[1] - d[1]];
            let size = e[0].abs().max(e[1].abs());
            if size < 1e-14 {
                break;
            }
            let j = self.distort_jacobian(p);
            let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
            if det.is_nan() || det <= 1e-9 {
                return Err(failed());
            }
            let mut step = [
                (j[1][1] * e[0] - j[0][1] * e[1]) / det,
                (j[0][0] * e[1] - j[1][0] * e[0]) / det,
            ];
            // A long step would jump over the fold.
            let long = step[0].hypot(step[1]);
            let most = 0.5 * (1.0 + p[0].hypot(p[1]));
            if long > most {
                step = [step[0] * most / long, step[1] * most / long];
            }
            p = [p[0] - step[0], p[1] - step[1]];
        }
        let q = self.distort(p);
        let left = (q[0] - d[0]).abs().max((q[1] - d[1]).abs());
        if !(left < 1e-10 && p[0].hypot(p[1]) < fold) {
            return Err(failed());
        }
        Ok(p)
    }

    /// Refuses positions past the fold of the radial formula too; computing
    /// the fold once makes it cheap for many positions.
    pub fn inverter(
        &self,
    ) -> impl Fn([f64; 2]) -> Result<[f64; 2], MappingError> + Send + Sync + use<> {
        let camera = self.clone();
        let fold = self.fold_radius();
        move |d| camera.undistort_below(d, fold)
    }

    /// Normalised coordinates of a pixel position, the lens not undone.
    pub fn normalise(&self, p: [f64; 2]) -> [f64; 2] {
        [(p[0] - self.cx) / self.fx, (p[1] - self.cy) / self.fy]
    }
    /// The pixel position of normalised coordinates.
    pub fn pixel(&self, p: [f64; 2]) -> [f64; 2] {
        [p[0] * self.fx + self.cx, p[1] * self.fy + self.cy]
    }

    /// Where a point in the camera frame appears in the image; `None`
    /// behind the camera or beyond the lens model.
    pub fn project(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        if self.model == CameraModel::Orthographic {
            let q = self.pixel([p[0], p[1]]);
            return q.iter().all(|v| v.is_finite()).then_some(q);
        }
        if p[2].is_nan() || p[2] <= 1e-12 {
            return None;
        }
        let q = self.pixel(self.distort([p[0] / p[2], p[1] / p[2]]));
        q.iter().all(|v| v.is_finite()).then_some(q)
    }

    /// The camera matrix, row after row.
    pub fn matrix(&self) -> [f64; 9] {
        [self.fx, 0.0, self.cx, 0.0, self.fy, self.cy, 0.0, 0.0, 1.0]
    }

    /// The names of all its parameters: `fx`, `fy`, `cx`, `cy` and the
    /// coefficients.
    pub fn parameter_names(model: CameraModel) -> Vec<&'static str> {
        let mut names = vec!["fx", "fy", "cx", "cy"];
        names.extend(model.coefficients());
        names
    }
    pub fn parameters(&self) -> Vec<f64> {
        let mut p = vec![self.fx, self.fy, self.cx, self.cy];
        p.extend((0..self.model.coefficients().len()).map(|i| self.k(i)));
        p
    }
    pub fn with_parameters(&self, p: &[f64]) -> Camera {
        Camera {
            fx: p[0],
            fy: p[1],
            cx: p[2],
            cy: p[3],
            distortion: p[4..].to_vec(),
            ..self.clone()
        }
    }

    /// The angles of view in radians, horizontal and vertical, of the ideal
    /// camera with this matrix.
    pub fn field_of_view(&self) -> [f64; 2] {
        let angle = |size: f64, c: f64, f: f64| (c / f).atan() + ((size - c) / f).atan();
        [
            angle(self.image_width as f64, self.cx, self.fx),
            angle(self.image_height as f64, self.cy, self.fy),
        ]
    }
}

record! {
    /// A rigid placement in space.
    Pose3d = "calib.pose3d", "Pose in Space",
        "Where one right-handed frame is in another: a position p of From is at R·p + t in To." {
        from: String, "From", "The frame that is placed (`target`).";
        to: String, "To", "The frame it is placed in (`camera`).";
        rotation: Grid, "Rotation", "A 3 × 3 rotation matrix.";
        translation: Vec<f64>, "Translation", "The origin of From in To, three numbers in Unit.";
        unit: Length, "Unit", "The length of one unit of the translation and of both frames.", Literal::Map(
            [("value".to_owned(), Literal::Float(1.0)), ("unit".to_owned(), Literal::String("mm".into()))].into()
        );
    }
}

pub type Matrix3 = nalgebra::Matrix3<f64>;
pub type Vector3 = nalgebra::Vector3<f64>;

impl Pose3d {
    pub fn new(from: &str, to: &str, r: &Matrix3, t: &Vector3, unit: Length) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            rotation: Grid {
                rows: 3,
                columns: 3,
                values: r.transpose().iter().copied().collect(),
            },
            translation: t.iter().copied().collect(),
            unit,
        }
    }
    pub fn check(&self) -> Result<(), String> {
        if self.rotation.values.len() != 9 || self.rotation.rows != 3 || self.translation.len() != 3
        {
            return Err("a pose has a 3 × 3 rotation and three coordinates".into());
        }
        if self
            .rotation
            .values
            .iter()
            .chain(&self.translation)
            .any(|v| !v.is_finite())
        {
            return Err("the pose is not finite".into());
        }
        let r = self.r();
        if (r * r.transpose() - Matrix3::identity()).amax() > 1e-6 || r.determinant() < 0.0 {
            return Err("the rotation is not a proper orthogonal matrix".into());
        }
        if self.unit.metres()? <= 0.0 {
            return Err("the unit must be positive".into());
        }
        Ok(())
    }
    pub fn r(&self) -> Matrix3 {
        Matrix3::from_row_slice(&self.rotation.values)
    }
    pub fn t(&self) -> Vector3 {
        Vector3::from_column_slice(&self.translation)
    }
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        (self.r() * Vector3::from(p) + self.t()).into()
    }
    pub fn inverse(&self) -> Pose3d {
        let r = self.r().transpose();
        Pose3d::new(
            &self.to,
            &self.from,
            &r,
            &-(r * self.t()),
            self.unit.clone(),
        )
    }
    /// The angle between the target's normal and the optical axis.
    pub fn tilt(&self) -> f64 {
        self.r()[(2, 2)].abs().min(1.0).acos()
    }
}

/// The rotation of a vector whose direction is the axis and whose length is
/// the angle (Rodrigues).
pub fn rotation(v: [f64; 3]) -> Matrix3 {
    let v = Vector3::from(v);
    let a = v.norm();
    let k = v.cross_matrix();
    if a < 1e-8 {
        return Matrix3::identity() + k + k * k * 0.5;
    }
    Matrix3::identity() + k * (a.sin() / a) + k * k * ((1.0 - a.cos()) / (a * a))
}

/// The inverse of [`rotation`].
pub fn rotation_vector(r: &Matrix3) -> [f64; 3] {
    let q = nalgebra::UnitQuaternion::from_matrix(r);
    q.scaled_axis().into()
}

/// The proper rotation nearest to `m`.
pub fn nearest_rotation(m: &Matrix3) -> Option<Matrix3> {
    let svd = m.svd(true, true);
    let (u, v) = (svd.u?, svd.v_t?);
    let mut r = u * v;
    if r.determinant() < 0.0 {
        let mut u = u;
        u.column_mut(2).neg_mut();
        r = u * v;
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(model: CameraModel, k: &[f64]) -> Camera {
        Camera::pinhole([640, 480], 500.0, 505.0, 322.0, 238.0).with_distortion(model, k)
    }

    #[test]
    fn distortion_matches_its_published_formula() {
        // By hand for (0.3, 0.2): r² = 0.13.
        let c = camera(CameraModel::Brown, &[-0.2, 0.05, 0.001, -0.002, 0.01]);
        let r2: f64 = 0.13;
        let f = 1.0 - 0.2 * r2 + 0.05 * r2 * r2 + 0.01 * r2 * r2 * r2;
        let x = 0.3 * f + 2.0 * 0.001 * 0.06 - 0.002 * (r2 + 0.18);
        let y = 0.2 * f + 0.001 * (r2 + 0.08) - 2.0 * 0.002 * 0.06;
        let d = c.distort([0.3, 0.2]);
        assert!((d[0] - x).abs() < 1e-15 && (d[1] - y).abs() < 1e-15);
        // An ideal fisheye maps the angle to the radius.
        let f = camera(CameraModel::Fisheye, &[]);
        let d = f.distort([1.0, 0.0]);
        assert!((d[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-15);
    }

    #[test]
    fn every_model_is_undone_over_the_image() {
        for c in [
            camera(CameraModel::Pinhole, &[]),
            camera(CameraModel::Brown, &[-0.28, 0.09, 0.0008, -0.0005, 0.0]),
            camera(CameraModel::Brown, &[0.15, 0.02, 0.0, 0.0, 0.0]),
            camera(
                CameraModel::Rational,
                &[0.5, 0.1, 1e-4, 1e-4, 0.0, 0.8, 0.2, 0.01],
            ),
            camera(CameraModel::Fisheye, &[-0.02, 0.004, -0.001, 0.0]),
        ] {
            let inverse = c.inverter();
            for i in 0..=8 {
                for j in 0..=6 {
                    let p = [f64::from(i) * 80.0, f64::from(j) * 80.0];
                    let ideal = inverse(c.normalise(p)).unwrap();
                    let back = c.pixel(c.distort(ideal));
                    assert!(
                        (back[0] - p[0]).abs() < 1e-7 && (back[1] - p[1]).abs() < 1e-7,
                        "{:?} {p:?} {back:?}",
                        c.model
                    );
                }
            }
        }
    }

    #[test]
    fn beyond_the_fold_there_is_no_inverse() {
        // r(1 − 0.5 r²) is largest, 0.544, at r = 0.816.
        let c = camera(CameraModel::Brown, &[-0.5]);
        assert!((c.fold_radius() - (2.0f64 / 3.0).sqrt()).abs() < 0.02);
        assert!(c.undistort([0.5, 0.0]).is_ok());
        let e = c.undistort([0.6, 0.0]).unwrap_err();
        assert_eq!(e.code, "distortion-not-invertible");
        assert!(c.undistort([f64::NAN, 0.0]).is_err());
        let f = camera(CameraModel::Fisheye, &[]);
        assert!(f.undistort([1.7, 0.0]).is_err(), "behind the camera");
        assert!(f.project([0.0, 0.0, -1.0]).is_none());
    }

    #[test]
    fn rotations_and_poses_are_undone() {
        for v in [[0.0, 0.0, 0.0], [0.1, -0.4, 2.0], [1e-10, 0.0, 0.0]] {
            let back = rotation_vector(&rotation(v));
            assert!(v.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-12));
        }
        // A quarter turn about z takes x to y.
        let r = rotation([0.0, 0.0, std::f64::consts::FRAC_PI_2]);
        assert!((r * Vector3::x() - Vector3::y()).norm() < 1e-15);
        let pose = Pose3d::new(
            "target",
            "camera",
            &rotation([0.3, 0.2, -0.1]),
            &Vector3::new(1.0, 2.0, 300.0),
            Length::mm(1.0),
        );
        pose.check().unwrap();
        let there = pose.apply([10.0, 20.0, 0.0]);
        let back = pose.inverse().apply(there);
        assert!((back[0] - 10.0).abs() < 1e-12 && (back[2]).abs() < 1e-12);
        let mut broken = pose;
        broken.rotation.values[0] = 2.0;
        assert!(broken.check().is_err());
    }
}
