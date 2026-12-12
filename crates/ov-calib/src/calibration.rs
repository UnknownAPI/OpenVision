//! A calibration: how positions in images of one camera set-up map to a
//! physical plane, where that holds, how well it fits, and where it comes
//! from.
//!
//! `raw pixel → undistorted pixel → homography → plane`. Without a lens
//! model the first step is the identity; without a plane only the first
//! step exists.

use std::sync::{Arc, OnceLock};

use ov_core::{
    Literal, MappingClass, MappingError, MappingInfo, MappingReference, MappingValue, PlaneMapping,
    Value,
    mapping::{bits, class_of, invert3},
};

use crate::camera::{Camera, Pose3d};
use crate::record::{Grid, Length, Part, Points, choice, literal_list, record};

record! {
    /// How far predictions were from observations.
    Quality = "calib.quality", "Calibration Quality",
        "How far a calibration's predictions lie from observed positions. Small residuals of the fitted positions do not prove that the calibration is right elsewhere." {
        views: i64, "Views", "Images that took part.";
        points: i64, "Positions", "Positions that took part.";
        excluded: i64, "Excluded", "Positions left out, by a person or as outliers.", Literal::Int(0);
        rms: f64, "RMS", "The root mean square distance between observed and predicted positions, in pixels.";
        mean: f64, "Mean", "The mean distance, in pixels.";
        median: f64, "Median", "The median distance, in pixels.";
        p95: f64, "95th Percentile", "95 % of the distances are smaller, in pixels.";
        max: f64, "Maximum", "The largest distance, in pixels.";
        plane_rms: Option<Length>, "RMS on the Plane", "The same root mean square as a distance on the measurement plane.";
        plane_max: Option<Length>, "Maximum on the Plane", "The largest distance on the measurement plane.";
        freedom: i64, "Degrees of Freedom", "Equations less unknowns; 0 when nothing is left to judge the fit by.", Literal::Int(0);
        sigma: Option<f64>, "Residual Deviation", "The standard deviation of one coordinate in pixels, from the residuals and the degrees of freedom. None: not determined.";
        condition: Option<f64>, "Condition", "How strongly parameters can stand in for one another: near 1 is well determined, above 10⁵ doubtful.";
        warnings: Vec<String>, "Warnings", "What makes the result doubtful.", literal_list();
    }
}

record! {
    /// One position, observed and predicted.
    Residual = "calib.residual", "Residual",
        "One observed position and where the calibration predicts it." {
        view: String, "View", "The image it is in.";
        id: i64, "Feature", "The identity of the feature.";
        observed: crate::record::At, "Observed", "In the image.";
        predicted: crate::record::At, "Predicted", "In the image.";
        dx: f64, "Error X", "Observed less predicted, in pixels.";
        dy: f64, "Error Y", "Observed less predicted, in pixels.";
        error: f64, "Error", "The distance, in pixels.";
        plane_dx: Option<Length>, "Plane Error X", "The observed position mapped to the plane, less the target's.";
        plane_dy: Option<Length>, "Plane Error Y", "The observed position mapped to the plane, less the target's.";
        used: bool, "Used", "It took part in the estimation.";
        reason: String, "Reason", "Why it did not: `excluded`, `outlier`.", Literal::String(String::new());
    }
}

choice! {
    /// How far a calibration has come.
    Status = "calib.status", "Calibration Status", "How far a calibration has come. Fitted is not approved." {
        Fitted = "fitted", "Fitted", "Computed from observations, not checked against others.";
        Validated = "validated", "Validated", "Checked against observations that were not used to compute it, with an error within the limit set for it.";
        Approved = "approved", "Approved", "A person took responsibility for using it.";
        Invalidated = "invalidated", "Invalidated", "Must not be used any more; loading it fails.";
        Recalibrate = "recalibration_recommended", "Recalibration Recommended", "Still usable; a person asks for a new one.";
    }
}

record! {
    /// What is known about the optical set-up.
    Setup = "calib.setup", "Camera Set-up",
        "The camera and lens as they were set when the calibration was made. Empty: not recorded, which is not the same as unchanged." {
        camera: String, "Camera", "Model and serial number.", Literal::String(String::new());
        lens: String, "Lens", "Model and serial number.", Literal::String(String::new());
        focus: String, "Focus", "The focus setting.", Literal::String(String::new());
        aperture: String, "Aperture", "The aperture setting.", Literal::String(String::new());
        focal_setting: String, "Focal Setting", "Of a zoom lens.", Literal::String(String::new());
        binning: i64, "Binning", "Sensor pixels per image pixel along a side; 0: unknown.", Literal::Int(0);
        orientation: String, "Orientation", "How the image is turned against the sensor.", Literal::String(String::new());
        working_distance: Option<Length>, "Working Distance", "From the lens to the measurement plane.";
        notes: String, "Notes", "Lighting, mounting, anything else.", Literal::String(String::new());
    }
}

impl Setup {
    pub fn unknown() -> Self {
        Self {
            camera: String::new(),
            lens: String::new(),
            focus: String::new(),
            aperture: String::new(),
            focal_setting: String::new(),
            binning: 0,
            orientation: String::new(),
            working_distance: None,
            notes: String::new(),
        }
    }
}

record! {
    /// See the module documentation.
    Calibration = "calib.calibration", "Calibration",
        "How positions in images of one camera set-up map to a physical plane: the model, the region it holds in, how well it fits and where it comes from." {
        id: String, "Identity", "Names the calibrated set-up; a new calibration of it is a new version.";
        version: i64, "Version", "Workflows name an exact version.", Literal::Int(1);
        name: String, "Name", "For people.", Literal::String(String::new());
        method: String, "Method", "How it was computed (`planar.projective`).";
        assumptions: Vec<String>, "Assumptions", "What has to hold for it to be right.", literal_list();
        frame: String, "Image Frame", "The frame of the positions it takes.", Literal::String("image".into());
        plane: String, "Plane Frame", "The frame of the physical positions it gives; empty without a plane.", Literal::String(String::new());
        unit: Length, "Plane Unit", "The length of one unit of the plane frame.", Literal::Map(
            [("value".to_owned(), Literal::Float(1.0)), ("unit".to_owned(), Literal::String("mm".into()))].into()
        );
        image_width: i64, "Image Width", "Of the images it was made from.";
        image_height: i64, "Image Height", "Of the images it was made from.";
        homography: Option<Grid>, "Homography", "Undistorted pixels to the plane, 3 × 3; None without a plane.";
        camera: Option<Camera>, "Camera", "The lens model; None when none was estimated.";
        pose: Option<Pose3d>, "Pose", "Where the plane is in the camera frame, when known.";
        domain: Points, "Valid Region", "The polygon in the image frame it holds in.", literal_list();
        parameters: Vec<String>, "Parameters", "The names of the parameters the covariance is of: h11 to h33 and those of the camera.", literal_list();
        covariance: Option<Grid>, "Covariance", "Of these parameters, from the residuals or the stated localisation deviation. None: not determined.";
        fit: Quality, "Fit", "Residuals of the positions it was computed from.";
        validation: Option<Quality>, "Validation", "Residuals of positions that were not used. None: not validated.";
        target: String, "Target", "The target, identity@version; or what else was used.", Literal::String(String::new());
        target_uncertainty: Option<Length>, "Target Uncertainty", "The standard uncertainty of the target's positions, as stated. None: unknown.";
        views: Vec<String>, "Fitting Views", "The images it was computed from.", literal_list();
        setup: Setup, "Set-up", "The camera and lens as they were set.", Literal::Map(Default::default());
        software: String, "Software", "What computed it.", Literal::String(String::new());
        created: String, "Created", "The date, as given by whoever made it.", Literal::String(String::new());
        author: String, "Author", "Who made it.", Literal::String(String::new());
        checksum: String, "Checksum", "Of everything above; the fields below may change without a new version.", Literal::String(String::new());
        status: Status, "Status", "How far it has come.";
        status_note: String, "Status Note", "Who set the status, when and why.", Literal::String(String::new());
        notes: String, "Notes", "Anything else.", Literal::String(String::new());
    }
}

/// The names of the homography's entries in a covariance.
pub const H_NAMES: [&str; 9] = [
    "h11", "h12", "h13", "h21", "h22", "h23", "h31", "h32", "h33",
];

impl Calibration {
    /// Checks the type's invariant.
    pub fn check(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("the calibration has no identity".into());
        }
        if u32::try_from(self.version).map_or(true, |v| v == 0) {
            return Err(format!("the version is {}", self.version));
        }
        if self.image_width < 1 || self.image_height < 1 {
            return Err("the image size must be positive".into());
        }
        if self.unit.metres()? <= 0.0 {
            return Err("the plane's unit must be positive".into());
        }
        if self.homography.is_none() && self.camera.is_none() {
            return Err("a calibration has a camera, a plane or both".into());
        }
        if self.homography.is_some() == self.plane.is_empty() {
            return Err("a homography and the name of the plane go together".into());
        }
        for name in [&self.frame, &self.plane] {
            let known = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
            if !name.chars().all(known) || name.len() > 64 {
                return Err(format!(
                    "`{name}` is not a frame name: up to 64 letters, digits, `_`, `-` or `.`"
                ));
            }
        }
        if self.plane == self.frame {
            return Err("the plane needs a frame name of its own".into());
        }
        if let Some(h) = &self.homography {
            self.h9(h)?;
        }
        if let Some(c) = &self.camera {
            c.check()?;
            if (c.image_width, c.image_height) != (self.image_width, self.image_height) {
                return Err("the camera model is for another image size".into());
            }
        }
        if let Some(p) = &self.pose {
            p.check()?;
        }
        self.domain.check()?;
        if !self.domain.xy.is_empty()
            && (self.domain.xy.len() < 3 || self.domain.frame != self.frame)
        {
            return Err("the valid region is a polygon in the image frame".into());
        }
        if let Some(c) = &self.covariance {
            let n = self.parameters.len();
            let m = c.matrix()?;
            if m.nrows() != n || m.ncols() != n {
                return Err(format!(
                    "{n} parameters, but a covariance of {} × {}",
                    m.nrows(),
                    m.ncols()
                ));
            }
            if (0..n).any(|i| m[(i, i)] < 0.0) || m.iter().any(|v| !v.is_finite()) {
                return Err("the covariance is not one".into());
            }
        }
        Ok(())
    }

    fn h9(&self, h: &Grid) -> Result<[f64; 9], String> {
        let h9: [f64; 9] = h
            .values
            .as_slice()
            .try_into()
            .map_err(|_| "the homography is not 3 × 3".to_owned())?;
        if h.rows != 3 || h9.iter().any(|v| !v.is_finite()) {
            return Err("the homography is not a finite 3 × 3 matrix".into());
        }
        invert3(&h9).ok_or_else(|| "the homography is singular".to_owned())?;
        Ok(h9)
    }

    /// The checksum of everything but the status, its note, the notes and
    /// the checksum itself: a person can approve or invalidate a version a
    /// workflow names without changing which version that is.
    pub fn computed_checksum(&self) -> String {
        let mut c = self.clone();
        c.checksum = String::new();
        c.status = Status::Fitted;
        c.status_note = String::new();
        c.notes = String::new();
        // Field order is the declaration's, floats print their shortest
        // exact form: the text is the same on every platform.
        let text = serde_json::to_string(&c).unwrap_or_default();
        ov_core::checksum::sha256_text(text.as_bytes())
    }

    pub fn sealed(mut self) -> Self {
        self.checksum = self.computed_checksum();
        self
    }

    pub fn reference(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }

    pub fn size(&self) -> [u32; 2] {
        let n = |v: i64| u32::try_from(v).unwrap_or(0);
        [n(self.image_width), n(self.image_height)]
    }

    /// The name of the frame of undistorted positions.
    pub fn undistorted_frame(&self) -> String {
        undistorted(&self.frame)
    }

    fn info(&self, to: &str, class: MappingClass) -> MappingInfo {
        let mut info = MappingInfo::new(self.frame.clone(), to, class);
        info.domain = (!self.domain.xy.is_empty()).then(|| Arc::from(self.domain.xy.as_slice()));
        info.image_size = Some(self.size());
        info.reference = Some(MappingReference {
            id: self.id.clone(),
            version: u32::try_from(self.version).unwrap_or(0),
            checksum: self.checksum.clone(),
        });
        info.model = match (&self.camera, &self.homography) {
            (Some(c), Some(_)) => format!("{} + plane", c.model.id()),
            (Some(c), None) => c.model.id().to_owned(),
            _ => self.method.clone(),
        };
        info
    }

    /// Image positions to the physical plane. `no-measurement-plane` when
    /// only the camera was calibrated.
    pub fn mapping(&self) -> Result<PlaneCalibration, MappingError> {
        let Some(h) = &self.homography else {
            return Err(MappingError::new(
                "no-measurement-plane",
                format!(
                    "{} describes a camera but no physical plane: positions in its images have \
                     no physical coordinates",
                    self.reference()
                ),
            ));
        };
        let invalid = |m: String| MappingError::new("invalid-calibration", m);
        let h = self.h9(h).map_err(invalid)?;
        let metres = self.unit.metres().map_err(invalid)?;
        let lens = self.camera.clone().filter(Camera::is_distorted);
        let class = if lens.is_some() {
            MappingClass::Nonlinear
        } else {
            class_of(&h)
        };
        let mut info = self.info(&self.plane, class);
        info.metres_per_unit = Some(metres);
        info.unit = self.unit.unit.clone();
        let mut mapping = PlaneCalibration::new(info, h, lens)?;
        mapping.spread = self.spread(true);
        if !self.target.is_empty() {
            match &self.target_uncertainty {
                None => mapping.unknown.push(TARGET_SOURCE.into()),
                Some(u) => {
                    let u = u.in_units_of(&self.unit).map_err(invalid)?;
                    let stretched = mapping.stretched(u);
                    if let Some(spread) = &mut mapping.spread {
                        spread.extend(stretched);
                    }
                }
            }
        }
        Ok(mapping)
    }

    /// Image positions to undistorted pixels of the same camera matrix.
    pub fn undistortion(&self) -> Result<PlaneCalibration, MappingError> {
        let Some(camera) = &self.camera else {
            return Err(MappingError::new(
                "no-camera-model",
                format!("{} has no lens model", self.reference()),
            ));
        };
        let mut info = self.info(&self.undistorted_frame(), MappingClass::Nonlinear);
        // The lens model holds wherever it can be inverted.
        info.domain = None;
        let one = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let mut mapping = PlaneCalibration::new(info, one, Some(camera.clone()))?;
        mapping.spread = self.spread(false);
        Ok(mapping)
    }

    /// The covariance as independent sources: for each, the shift of the
    /// homography's entries and of the camera's parameters for one standard
    /// deviation. `None` when the covariance is not known, or lacks a
    /// parameter the mapping depends on.
    fn spread(&self, with_plane: bool) -> Option<Vec<Shift>> {
        let m = self.covariance.as_ref()?.matrix().ok()?;
        let n = self.parameters.len();
        let position = |name: &str| self.parameters.iter().position(|p| p == name);
        let plane: Option<Vec<usize>> = if with_plane {
            H_NAMES.iter().map(|h| position(h)).collect()
        } else {
            Some(Vec::new())
        };
        let plane = plane?;
        let lens: Vec<usize> = match &self.camera {
            Some(c) if c.is_distorted() || !with_plane => {
                let names = Camera::parameter_names(c.model);
                names.iter().map(|p| position(p)).collect::<Option<_>>()?
            }
            _ => Vec::new(),
        };
        // Parameters differ by many orders of magnitude: decompose the
        // correlations.
        let sd: Vec<f64> = (0..n).map(|i| m[(i, i)].max(0.0).sqrt()).collect();
        let c = nalgebra::DMatrix::from_fn(n, n, |i, j| {
            if sd[i] > 0.0 && sd[j] > 0.0 {
                m[(i, j)] / (sd[i] * sd[j])
            } else {
                0.0
            }
        });
        let e = c.symmetric_eigen();
        let top = e.eigenvalues.max();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| e.eigenvalues[*b].total_cmp(&e.eigenvalues[*a]));
        Some(
            order
                .into_iter()
                .filter(|k| e.eigenvalues[*k] > 1e-12 * top)
                .map(|k| {
                    let s = e.eigenvalues[k].sqrt();
                    // The same sign on every platform.
                    let v = e.eigenvectors.column(k);
                    let big = v.iamax();
                    let s = if v[big] < 0.0 { -s } else { s };
                    Shift {
                        plane: plane.iter().map(|i| v[*i] * s * sd[*i]).collect(),
                        lens: lens.iter().map(|i| v[*i] * s * sd[*i]).collect(),
                    }
                })
                .collect(),
        )
    }

    pub fn from_value_checked(value: &Value) -> Result<Self, String> {
        let c = Self::from_value(value)?;
        c.check()?;
        Ok(c)
    }
}

/// The source named when a calibration does not know how good its target was.
const TARGET_SOURCE: &str = "dimensions of the calibration target";

/// The frame of the ideal image of the camera that takes images in `frame`.
pub fn undistorted(frame: &str) -> String {
    format!("{frame}.undistorted")
}

/// The mapping of a calibration: the lens undone, then a homography.
pub struct PlaneCalibration {
    info: MappingInfo,
    h: [f64; 9],
    back: [f64; 9],
    lens: Option<Lens>,
    print: OnceLock<String>,
    spread: Option<Vec<Shift>>,
    unknown: Vec<String>,
}

/// What one standard deviation of one uncertainty source changes.
#[derive(Clone, Debug)]
struct Shift {
    plane: Vec<f64>,
    lens: Vec<f64>,
}

struct Lens {
    camera: Camera,
    #[allow(clippy::type_complexity)]
    undo: Box<dyn Fn([f64; 2]) -> Result<[f64; 2], MappingError> + Send + Sync>,
}

impl std::fmt::Debug for PlaneCalibration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlaneCalibration")
            .field("info", &self.info)
            .field("h", &self.h)
            .field("camera", &self.lens.as_ref().map(|l| &l.camera))
            .finish()
    }
}

pub(crate) fn through(h: &[f64; 9], p: [f64; 2]) -> Result<[f64; 2], MappingError> {
    let w = h[6] * p[0] + h[7] * p[1] + h[8];
    let scale = (h[6] * p[0]).abs() + (h[7] * p[1]).abs() + h[8].abs();
    if w.is_nan() || w <= 1e-12 * scale {
        return Err(MappingError::new(
            "beyond-the-horizon",
            format!(
                "({:.3}, {:.3}) does not see the plane: it lies on or past the horizon",
                p[0], p[1]
            ),
        ));
    }
    let q = [
        (h[0] * p[0] + h[1] * p[1] + h[2]) / w,
        (h[3] * p[0] + h[4] * p[1] + h[5]) / w,
    ];
    if q.iter().all(|v| v.is_finite()) {
        Ok(q)
    } else {
        Err(MappingError::non_finite())
    }
}

impl PlaneCalibration {
    fn new(info: MappingInfo, h: [f64; 9], camera: Option<Camera>) -> Result<Self, MappingError> {
        let back = invert3(&h).ok_or_else(|| {
            MappingError::new("singular-mapping", "the homography has no inverse")
        })?;
        Ok(Self {
            info,
            h,
            back,
            lens: camera.map(|camera| Lens {
                undo: Box::new(camera.inverter()),
                camera,
            }),
            print: OnceLock::new(),
            spread: None,
            unknown: Vec::new(),
        })
    }

    pub fn into_mapping(self) -> MappingValue {
        MappingValue::new(self)
    }

    /// What a target whose features are known to `u` (one standard
    /// deviation, in units of the plane) adds. Errors of single features
    /// show in the residuals; one all features share, a board printed too
    /// large, does not. The worst of that is assumed: along each axis the
    /// whole plane stretched about the middle of the calibrated region so
    /// that its edge moves by `u`.
    fn stretched(&self, u: f64) -> Vec<Shift> {
        let outline = self.info.domain.iter().flat_map(|d| d.iter());
        let on_plane: Vec<[f64; 2]> = outline.filter_map(|p| self.map(*p).ok()).collect();
        let mut out = Vec::new();
        for axis in 0..2 {
            let (lo, hi) = on_plane.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                (lo.min(p[axis]), hi.max(p[axis]))
            });
            if u > 0.0 && hi > lo {
                let (k, middle) = (2.0 * u / (hi - lo), 0.5 * (lo + hi));
                let mut plane = vec![0.0; 9];
                for j in 0..3 {
                    plane[3 * axis + j] = k * (self.h[3 * axis + j] - middle * self.h[6 + j]);
                }
                let lens = self
                    .lens
                    .as_ref()
                    .map_or(0, |l| l.camera.parameters().len());
                out.push(Shift {
                    plane,
                    lens: vec![0.0; lens],
                });
            }
        }
        out
    }

    /// The mapping with its parameters shifted; its own uncertainty is
    /// dropped.
    fn shifted(&self, deviations: impl Iterator<Item = (usize, f64)>) -> Option<MappingValue> {
        let spread = self.spread.as_ref()?;
        let mut h = self.h;
        let mut lens = self.lens.as_ref().map(|l| l.camera.parameters());
        for (k, z) in deviations {
            let s = &spread[k];
            for (h, d) in h.iter_mut().zip(&s.plane) {
                *h += z * d;
            }
            if let Some(p) = &mut lens {
                for (p, d) in p.iter_mut().zip(&s.lens) {
                    *p += z * d;
                }
            }
        }
        let camera = match (&self.lens, lens) {
            (Some(l), Some(p)) => Some(l.camera.with_parameters(&p)),
            _ => None,
        };
        PlaneCalibration::new(self.info.clone(), h, camera)
            .ok()
            .map(|mut m| {
                m.unknown.clone_from(&self.unknown);
                m.into_mapping()
            })
    }
}

impl PlaneMapping for PlaneCalibration {
    fn info(&self) -> &MappingInfo {
        &self.info
    }
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let p = match &self.lens {
            Some(l) => l.camera.pixel((l.undo)(l.camera.normalise(p))?),
            None => p,
        };
        through(&self.h, p)
    }
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let q = through(&self.back, p)?;
        Ok(match &self.lens {
            Some(l) => l.camera.pixel(l.camera.distort(l.camera.normalise(q))),
            None => q,
        })
    }
    fn matrix(&self) -> Option<[f64; 9]> {
        self.lens.is_none().then_some(self.h)
    }
    fn perturbed(&self, deviations: &[f64]) -> Option<MappingValue> {
        (deviations.len() == self.sources()?)
            .then(|| self.shifted(deviations.iter().copied().enumerate()))?
    }
    fn sources(&self) -> Option<usize> {
        self.spread.as_ref().map(Vec::len)
    }
    fn not_evaluated(&self) -> Vec<String> {
        self.unknown.clone()
    }
    fn fingerprint(&self) -> Option<String> {
        Some(
            self.print
                .get_or_init(|| {
                    let mut text = format!(
                        "calibration {}>{} {}",
                        self.info.from,
                        self.info.to,
                        bits(self.h)
                    );
                    if let Some(l) = &self.lens {
                        text += l.camera.model.id();
                        text += &bits(l.camera.parameters());
                    }
                    if let Some(d) = &self.info.domain {
                        text += &bits(d.iter().flatten().copied());
                    }
                    text
                })
                .clone(),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::camera::CameraModel;

    pub(crate) fn quality() -> Quality {
        Quality {
            views: 1,
            points: 4,
            excluded: 0,
            rms: 0.0,
            mean: 0.0,
            median: 0.0,
            p95: 0.0,
            max: 0.0,
            plane_rms: None,
            plane_max: None,
            freedom: 0,
            sigma: None,
            condition: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn the_dimensions_of_the_target_reach_the_mapping_or_are_named() {
        let mut c = sample();
        c.camera = None;
        c.target = "board@1".into();
        let m = c.mapping().unwrap();
        assert_eq!(m.not_evaluated(), [TARGET_SOURCE]);
        // Known, with parameters known exactly: 62 mm of plane, 31 µm at
        // its edge. 20 mm in the middle are then uncertain by 20 µm.
        c.target_uncertainty = Some(Length::new(31.0, "um"));
        c.parameters = H_NAMES.iter().map(|n| (*n).to_owned()).collect();
        c.covariance = Some(Grid {
            rows: 9,
            columns: 9,
            values: vec![0.0; 81],
        });
        let m = c.mapping().unwrap();
        assert!(m.not_evaluated().is_empty());
        assert_eq!(m.sources(), Some(2));
        let moved = m.perturbed(&[1.0, 0.0]).unwrap();
        let length = |m: &dyn PlaneMapping| {
            m.map([420.0, 100.0]).unwrap()[0] - m.map([220.0, 100.0]).unwrap()[0]
        };
        assert!((length(&m) - 20.0).abs() < 1e-12);
        assert!((length(&*moved.0) - 20.02).abs() < 1e-9);
    }

    /// 0.1 mm per pixel, origin at pixel (100, 50), behind a distorting lens.
    pub(crate) fn sample() -> Calibration {
        Calibration {
            id: "station".into(),
            version: 3,
            name: String::new(),
            method: "test".into(),
            assumptions: Vec::new(),
            frame: "image".into(),
            plane: "plane".into(),
            unit: Length::mm(1.0),
            image_width: 640,
            image_height: 480,
            homography: Some(Grid {
                rows: 3,
                columns: 3,
                values: vec![0.1, 0.0, -10.0, 0.0, 0.1, -5.0, 0.0, 0.0, 1.0],
            }),
            camera: Some(
                Camera::pinhole([640, 480], 600.0, 600.0, 320.0, 240.0)
                    .with_distortion(CameraModel::Brown, &[-0.1, 0.0, 0.0, 0.0, 0.0]),
            ),
            pose: None,
            domain: Points::new(
                "image",
                vec![[10.0, 10.0], [630.0, 10.0], [630.0, 470.0], [10.0, 470.0]],
            ),
            parameters: Vec::new(),
            covariance: None,
            fit: quality(),
            validation: None,
            target: String::new(),
            target_uncertainty: None,
            views: Vec::new(),
            setup: Setup::unknown(),
            software: String::new(),
            created: String::new(),
            author: String::new(),
            checksum: String::new(),
            status: Status::Fitted,
            status_note: String::new(),
            notes: String::new(),
        }
        .sealed()
    }

    #[test]
    fn a_calibration_maps_there_and_back_within_its_region() {
        let c = sample();
        c.check().unwrap();
        let m = c.mapping().unwrap().into_mapping();
        assert_eq!(m.info().class, MappingClass::Nonlinear);
        assert_eq!(m.info().metres_per_unit, Some(1e-3));
        // On the axis the lens does nothing: (320, 240) → (22, 19) mm.
        let q = m.map_within([320.0, 240.0]).unwrap();
        assert!((q[0] - 22.0).abs() < 1e-12 && (q[1] - 19.0).abs() < 1e-12);
        let p = m.0.unmap(m.map_within([600.0, 400.0]).unwrap()).unwrap();
        assert!((p[0] - 600.0).abs() < 1e-8 && (p[1] - 400.0).abs() < 1e-8);
        assert_eq!(
            m.map_within([5.0, 240.0]).unwrap_err().code,
            "outside-calibration"
        );
        // Barrel distortion: the border shows more than the ideal lens.
        assert!(m.0.map([600.0, 240.0]).unwrap()[0] > 50.0);
    }

    #[test]
    fn the_checksum_covers_the_model_but_not_the_status() {
        let mut c = sample();
        c.status = Status::Approved;
        c.status_note = "checked".into();
        assert_eq!(c.computed_checksum(), c.checksum);
        c.unit = Length::mm(1.0000001);
        assert_ne!(c.computed_checksum(), c.checksum);
        assert_eq!(Calibration::from_value(&c.to_value()).unwrap(), c);
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Calibration>(&text).unwrap(), c);
    }

    #[test]
    fn a_camera_alone_gives_no_physical_coordinates() {
        let mut c = sample();
        c.homography = None;
        c.plane = String::new();
        c.check().unwrap();
        assert_eq!(c.mapping().unwrap_err().code, "no-measurement-plane");
        let u = c.undistortion().unwrap();
        assert_eq!(u.info().to, "image.undistorted");
        assert_eq!(u.info().metres_per_unit, None);
        let mut c = sample();
        c.camera = None;
        assert_eq!(c.undistortion().unwrap_err().code, "no-camera-model");
        assert_eq!(c.mapping().unwrap().info().class, MappingClass::Similarity);
        c.homography = Some(Grid {
            rows: 3,
            columns: 3,
            values: vec![0.0; 9],
        });
        assert!(c.check().is_err(), "a zero matrix is not a calibration");
        let mut c = sample();
        c.plane = "the plane".into();
        assert!(c.check().unwrap_err().contains("not a frame name"));
    }
}
