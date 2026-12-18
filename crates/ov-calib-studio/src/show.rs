//! What can be looked at: overlays of a view, plots of a calibration and
//! corrected images.

use std::collections::BTreeMap;

use ov_calib::calibration::{Calibration, Residual};
use ov_calib::camera::Pose3d;
use ov_calib::nodes::{ResidualSet, ViewSet};
use ov_calib::record::{Length, Part};
use ov_core::{
    CancellationToken, Image, Overlay, Plot, PlotAxis, PlotSeries, PortId, SeriesKind, Shape, Value,
};
use serde::{Deserialize, Serialize};

use crate::project::{Fit, Studio, coverage};
use crate::run::{Result, Source, StudioError};

/// A group of overlays that is shown or hidden together.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StudioLayer {
    /// `features`, `expected`, `residuals`, `axes`, `grid`, `distortion`,
    /// `coverage`.
    pub id: String,
    pub title: String,
    pub overlays: Vec<Overlay>,
}

/// A corrected image of a view.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Correction {
    /// Without lens distortion, every pixel of the original kept.
    Undistorted,
    /// The measurement plane seen straight.
    Plane,
    /// Which pixels of the undistorted image were seen.
    UndistortedMask,
    /// Which pixels of the rectified image were seen.
    PlaneMask,
}

impl Studio {
    /// The overlays of a view, from what was found and the last
    /// calibration.
    pub fn layers(&self, view: &str) -> Result<Vec<StudioLayer>> {
        let p = self.project();
        let seen = p.view(view)?;
        let mut out = Vec::new();
        let mut add = |id: &str, title: &str, overlays: Vec<Overlay>| {
            if overlays.iter().any(|o| !o.shapes.is_empty()) {
                out.push(StudioLayer {
                    id: id.into(),
                    title: title.into(),
                    overlays,
                });
            }
        };
        let draw = |v: &Value| {
            self.registry()
                .overlays_of(v)
                .map_err(|e| StudioError::new("overlay-failed", e))
        };
        add("features", "Features found", draw(&seen.to_value())?);
        let Some(f) = &p.fit else {
            return Ok(out);
        };
        let c = &f.calibration;
        if seen.image_points.frame != c.frame
            || [seen.image_width, seen.image_height] != [c.image_width, c.image_height]
        {
            return Ok(out);
        }
        let own: Vec<Residual> = f
            .residuals
            .iter()
            .chain(&f.checked)
            .filter(|r| r.view == view)
            .cloned()
            .collect();
        if !own.is_empty() {
            let mut expected = Overlay::new(c.frame.clone());
            for r in &own {
                expected = expected.with_shape(Shape::Circle {
                    x: r.predicted.x,
                    y: r.predicted.y,
                    radius: 4.0,
                });
            }
            add("expected", "Expected positions", vec![expected]);
            let set = ResidualSet::of(c, own);
            add("residuals", "Residuals, enlarged", draw(&set.to_value())?);
        }
        if let Some(axes) = pose_of(f, view).and_then(|pose| axes(c, &pose)) {
            add("axes", "Target axes", vec![axes]);
        }
        if c.homography.is_some() {
            add("grid", "Calibrated region and plane", draw(&c.to_value())?);
        }
        if let Some(d) = distortion(c) {
            add("distortion", "Lens distortion", vec![d]);
        }
        add(
            "coverage",
            "Coverage of all views",
            draw(&coverage(f).to_value())?,
        );
        Ok(out)
    }

    /// The plots of the last calibration: those the methods' results come
    /// with, then the studio's own.
    pub fn plots(&self) -> Vec<Plot> {
        let Some(f) = &self.project().fit else {
            return Vec::new();
        };
        let mut plots: Vec<Plot> = Vec::new();
        let mut of = |v: &Value, title: Option<&str>| {
            for i in 0..8 {
                let Ok(mut p) = self.registry().plot_of(v, i) else {
                    break;
                };
                if let Some(t) = title {
                    p.title = t.into();
                }
                plots.push(p);
            }
        };
        of(&per_view(f).to_value(), None);
        of(
            &ResidualSet::of(&f.calibration, f.residuals.clone()).to_value(),
            Some("Residuals of the fit"),
        );
        if !f.checked.is_empty() {
            of(
                &ResidualSet::of(&f.calibration, f.checked.clone()).to_value(),
                Some("Residuals of the validation"),
            );
        }
        let mut spatial = Plot::new(
            "Error by distance from the image centre",
            PlotAxis::new("Distance", Some("px")),
            PlotAxis::new("Error", Some("px")),
        );
        let c = &f.calibration;
        let centre = [0.5 * c.image_width as f64, 0.5 * c.image_height as f64];
        for (id, name, list) in [
            ("fit", "Fit", &f.residuals),
            ("validation", "Validation", &f.checked),
        ] {
            let mut points: Vec<(f64, f64)> = list
                .iter()
                .filter(|r| r.used)
                .map(|r| {
                    let d = (r.observed.x - centre[0]).hypot(r.observed.y - centre[1]);
                    (d, r.error)
                })
                .collect();
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            // A plot is for looking at: at most 2000 points.
            let every = points.len().div_ceil(2000).max(1);
            let (x, y): (Vec<f64>, Vec<Option<f64>>) = points
                .into_iter()
                .step_by(every)
                .map(|(d, e)| (d, Some(e)))
                .unzip();
            if !x.is_empty() {
                spatial
                    .series
                    .push(PlotSeries::new(id, name, x, y).kind(SeriesKind::Points));
            }
        }
        plots.push(spatial);
        plots
    }

    /// A corrected image of a view, computed by the workflow nodes.
    pub fn corrected(
        &mut self,
        view: &str,
        what: Correction,
        cancel: &CancellationToken,
    ) -> Result<Image> {
        let image = self.image(view, cancel)?;
        let c = self
            .calibration()
            .cloned()
            .ok_or_else(|| StudioError::new("no-calibration", "compute the calibration first"))?;
        correct(self.runner(), &c, image, what, cancel)
    }
}

/// Resamples an image as a calibration says.
pub fn correct(
    runner: &crate::run::Runner,
    c: &Calibration,
    image: Image,
    what: Correction,
    cancel: &CancellationToken,
) -> Result<Image> {
    let port = |p: &str| PortId::new(p).map_err(|e| StudioError::new("internal", e.to_string()));
    let (node, mask) = match what {
        Correction::Undistorted => ("calib.view.undistorted", false),
        Correction::UndistortedMask => ("calib.view.undistorted", true),
        Correction::Plane => ("calib.view.plane", false),
        Correction::PlaneMask => ("calib.view.plane", true),
    };
    let mut inputs: BTreeMap<PortId, Source> =
        [(port("calibration")?, Source::Value(c.to_value()))].into();
    if node == "calib.view.undistorted" {
        inputs.insert(
            port("keep")?,
            Source::Constant(ov_core::Literal::String("all".into())),
        );
    }
    let grid = runner.run(node, &inputs, cancel)?;
    let mut inputs: BTreeMap<PortId, Source> =
        [(port("image")?, Source::Value(Value::Image(image)))].into();
    for p in ["mapping", "origin_x", "origin_y", "step", "width", "height"] {
        let id = port(p)?;
        let v = grid
            .get(&id)
            .cloned()
            .ok_or_else(|| StudioError::new("internal", format!("no {p}")))?;
        inputs.insert(id, Source::Value(v));
    }
    let out = runner.run("std.image.warp", &inputs, cancel)?;
    match out.get(&port(if mask { "mask" } else { "image" })?) {
        Some(Value::Image(i)) => Ok(i.clone()),
        _ => Err(StudioError::new("internal", "no image was computed")),
    }
}

/// What each view contributed: the estimator's own account or, where it
/// gives none (a plane), the errors by view.
fn per_view(f: &Fit) -> ViewSet {
    let own = f
        .outputs
        .values()
        .find(|v| v.value_type() == ViewSet::ty())
        .and_then(|v| ViewSet::from_value(v).ok());
    own.unwrap_or_else(|| {
        let mut errors: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for r in f.residuals.iter().filter(|r| r.used) {
            errors.entry(&r.view).or_default().push(r.error);
        }
        ViewSet {
            items: errors
                .into_iter()
                .map(|(view, e)| ov_calib::intrinsics::ViewQuality {
                    view: view.to_owned(),
                    points: e.len() as i64,
                    excluded: 0,
                    rms: (e.iter().map(|e| e * e).sum::<f64>() / e.len() as f64).sqrt(),
                    max: e.iter().copied().fold(0.0, f64::max),
                    tilt: ov_calib::record::Angle(0.0),
                    distance: Length::mm(0.0),
                    pose: Pose3d::new(
                        "target",
                        "camera",
                        &ov_calib::camera::Matrix3::identity(),
                        &ov_calib::camera::Vector3::zeros(),
                        Length::mm(1.0),
                    ),
                    sharpness: None,
                })
                .collect(),
        }
    })
}

/// Where the target is before the camera in a view, if the estimator says.
fn pose_of(f: &Fit, view: &str) -> Option<Pose3d> {
    f.outputs
        .values()
        .find(|v| v.value_type() == ViewSet::ty())
        .and_then(|v| ViewSet::from_value(v).ok())
        .and_then(|s| s.items.into_iter().find(|i| i.view == view))
        .map(|i| i.pose)
}

/// The target's axes as the camera sees them, a fifth of the distance
/// long.
fn axes(c: &Calibration, pose: &Pose3d) -> Option<Overlay> {
    let camera = c.camera.as_ref()?;
    let length = 0.1 * pose.t().norm();
    let origin = camera.project(pose.apply([0.0; 3]))?;
    let mut out = Overlay::new(c.frame.clone());
    for (k, name) in ["x", "y", "z"].into_iter().enumerate() {
        let mut end = [0.0; 3];
        // The z axis points away from the viewer: drawn towards it.
        end[k] = if k == 2 { -length } else { length };
        let Some(p) = camera.project(pose.apply(end)) else {
            continue;
        };
        out = out
            .with_shape(Shape::Polyline {
                points: vec![origin, p],
                closed: false,
            })
            .with_shape(Shape::Label {
                x: p[0],
                y: p[1],
                text: if k == 2 { "−z".into() } else { name.into() },
            });
    }
    Some(out)
}

/// Straight lines of the scene as this lens shows them.
fn distortion(c: &Calibration) -> Option<Overlay> {
    let camera = c.camera.as_ref()?;
    if camera.distortion.iter().all(|d| *d == 0.0) {
        return None;
    }
    let m = c.undistortion().ok()?.into_mapping();
    let (w, h) = (c.image_width as f64, c.image_height as f64);
    let mut out = Overlay::new(c.frame.clone());
    let inside = |p: &[f64; 2]| p[0] >= 0.0 && p[1] >= 0.0 && p[0] <= w && p[1] <= h;
    for k in 0..2 {
        let (across, along) = if k == 0 { (w, h) } else { (h, w) };
        for i in 0..=12 {
            let at = across * f64::from(i) / 12.0;
            let mut run = Vec::new();
            for j in 0..=48 {
                let t = along * f64::from(j) / 48.0;
                let p = if k == 0 { [at, t] } else { [t, at] };
                match m.0.unmap(p) {
                    Ok(q) if inside(&q) => run.push(q),
                    _ => {}
                }
            }
            if run.len() > 1 {
                out = out.with_shape(Shape::Polyline {
                    points: run,
                    closed: false,
                });
            }
        }
    }
    Some(out)
}
