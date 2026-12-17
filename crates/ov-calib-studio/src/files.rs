//! Calibrations as files: read, checked with other views, marked.

use std::path::Path;

use ov_calib::calibration::{Calibration, Residual, Status};
use ov_calib::observation::ObservationSet;
use ov_calib::record::Part;
use ov_core::{CancellationToken, PortId, Registry, Value};
use ov_engine::{Overwrite, export_resource, import_resource};
use serde::Serialize;

use crate::project::{Decider, MethodChoice, SavedCalibration, may_set_status, with_status};
use crate::run::{Result, Runner, Source, StudioError};

fn read<T: Part>(registry: &Registry, path: &Path) -> Result<T> {
    let (value, _) = import_resource(registry, path)?;
    T::from_value(&value).map_err(|e| StudioError::new("wrong-resource-type", e))
}

/// Reads a calibration file and verifies its checksum. One that was
/// invalidated is read too: what uses it refuses it.
pub fn read_calibration(registry: &Registry, path: &Path) -> Result<Calibration> {
    read(registry, path)
}

/// Reads an observation file.
pub fn read_observations(registry: &Registry, path: &Path) -> Result<ObservationSet> {
    read(registry, path)
}

/// Which views of an observation file judge a calibration.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JudgingViews {
    /// Those kept apart for it.
    #[default]
    Validation,
    /// All: only for a file whose views took no part in the calibration.
    All,
}

/// What other views say of a calibration.
#[derive(Clone, Debug, Serialize)]
pub struct ValidationReport {
    pub reference: String,
    pub views: i64,
    pub points: i64,
    /// In pixels.
    pub rms: f64,
    pub max: f64,
    /// On the plane, with the unit.
    pub plane_rms: Option<String>,
    pub plane_max: Option<String>,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub calibration: Calibration,
    #[serde(skip)]
    pub residuals: Vec<Residual>,
}

/// Validates a calibration with the views of an observation file.
pub fn validate_with(
    runner: &Runner,
    calibration: &Calibration,
    set: &ObservationSet,
    which: JudgingViews,
    cancel: &CancellationToken,
) -> Result<ValidationReport> {
    let mut views = set.validation.clone();
    if which == JudgingViews::All {
        views.extend(set.fitting.iter().cloned());
    }
    views.retain(|v| v.detected && v.included);
    if views.is_empty() {
        return Err(StudioError::new(
            "too-few-views",
            "the file has no usable view that was kept apart for validation",
        ));
    }
    let estimator = MethodChoice::from_recipe(&set.estimation)?;
    let validator = MethodChoice::from_recipe(&set.checking)?;
    let (c, residuals) =
        crate::project::validate(runner, calibration, &views, &validator, &estimator, cancel)?;
    let q = c
        .validation
        .clone()
        .ok_or_else(|| StudioError::new("internal", "no validation was recorded"))?;
    let text = |l: &Option<ov_calib::record::Length>| {
        l.as_ref().map(|l| format!("{:.5} {}", l.value, l.unit))
    };
    Ok(ValidationReport {
        reference: c.reference(),
        views: q.views,
        points: q.points,
        rms: q.rms,
        max: q.max,
        plane_rms: text(&q.plane_rms),
        plane_max: text(&q.plane_max),
        warnings: q.warnings,
        calibration: c,
        residuals,
    })
}

/// Saves a calibration.
pub fn save_calibration(
    registry: &Registry,
    c: &Calibration,
    path: &Path,
    overwrite: Overwrite,
) -> Result<SavedCalibration> {
    export_resource(registry, &c.to_value(), path, overwrite)?;
    Ok(SavedCalibration {
        path: path.to_owned(),
        reference: c.reference(),
        checksum: c.checksum.clone(),
    })
}

/// Changes the status in a calibration file. Its checksum stays: a
/// workflow that names this version sees the new status.
pub fn mark_calibration(
    runner: &Runner,
    path: &Path,
    status: &str,
    note: &str,
    by: Decider,
) -> Result<SavedCalibration> {
    let status = Status::from_id(status)
        .ok_or_else(|| StudioError::new("unknown-status", format!("`{status}` is no status")))?;
    may_set_status(by, status)?;
    let c = read_calibration(runner.registry(), path)?;
    let c = with_status(runner, &c, status, note)?;
    save_calibration(runner.registry(), &c, path, Overwrite::Replace)
}

/// Why an image cannot be one the calibration was made for; none: nothing
/// speaks against it. A moved camera cannot be seen this way.
pub fn check_image(
    runner: &Runner,
    c: &Calibration,
    image: &Path,
    cancel: &CancellationToken,
) -> Result<Option<String>> {
    let port = |p: &str| PortId::new(p).map_err(|e| StudioError::new("internal", e.to_string()));
    let out = runner.run(
        "calib.calibration.check_image",
        &[
            (port("calibration")?, Source::Value(c.to_value())),
            (
                port("image")?,
                Source::Value(Value::Image(runner.image(image, cancel)?)),
            ),
        ]
        .into(),
        cancel,
    )?;
    Ok(out
        .get(&port("reason")?)
        .and_then(|v| String::from_value(v).ok())
        .filter(|r| !r.is_empty()))
}
