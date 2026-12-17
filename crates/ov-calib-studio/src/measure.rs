//! Positions and measurements through a calibration, and the comparison of
//! two. Exploratory, for a person or an agent: a workflow measures with
//! its own nodes, which compute the same.

use ov_calib::calibration::{Calibration, Status};
use ov_calib::conform::{Judging, Missing, Recorded, Rule, conform};
use ov_calib::measure::{self, Contribution, Inputs, Measuring, Propagation};
use ov_calib::record::{Angle, Area, Length};
use ov_core::{CancellationToken, MappingValue};
use serde::{Deserialize, Serialize};

use crate::run::{Result, StudioError};

/// What is measured from some positions.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasureTool {
    /// Two positions.
    Distance,
    /// A position, then two on a line.
    PointLine,
    /// Two on one edge, then two on the other, nearly parallel one.
    Width,
    /// Two on each of two lines.
    Angle,
    /// Any number in order.
    Path,
    /// Corners of a polygon.
    Area,
    /// At least three on a circle: its diameter.
    Circle,
}

/// A measurement somebody asks for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureRequest {
    pub tool: MeasureTool,
    /// In the calibration's image frame, in pixels.
    pub points: Vec<[f64; 2]>,
    /// The standard deviation of each coordinate in pixels, if known.
    #[serde(default)]
    pub sigma: Option<f64>,
    /// Accept positions outside the calibrated region.
    #[serde(default)]
    pub extrapolate: bool,
    /// Limits in the unit of the result (degrees for an angle).
    #[serde(default)]
    pub lower: Option<f64>,
    #[serde(default)]
    pub upper: Option<f64>,
    /// How limits are judged (`uncertainty_interval` by default).
    #[serde(default)]
    pub rule: Option<String>,
}

/// One part of an uncertainty.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetLine {
    pub source: String,
    /// In the unit of the measurement.
    pub amount: f64,
}

/// What was measured. Without a value the reason says why.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaneMeasurement {
    /// `valid`, `outside_calibration`, `unavailable` or `invalid`.
    pub status: String,
    pub reason: String,
    pub value: Option<f64>,
    /// The symbol of every number here.
    pub unit: String,
    /// One standard deviation; none when nothing is known of it.
    pub uncertainty: Option<f64>,
    pub expanded: Option<f64>,
    pub coverage_factor: f64,
    pub budget: Vec<BudgetLine>,
    /// Influences nobody stated an uncertainty for.
    pub not_evaluated: Vec<String>,
    pub calibration: String,
    pub extrapolated: bool,
    /// With limits: `pass`, `fail`, `indeterminate` or `invalid`, and why.
    pub outcome: Option<String>,
    pub decision: Option<String>,
}

/// The mapping of a calibration that may be used.
pub(crate) fn mapping(c: &Calibration) -> Result<MappingValue> {
    if c.status == Status::Invalidated {
        return Err(StudioError::new(
            "calibration-invalidated",
            format!(
                "{} must not be used any more: {}",
                c.reference(),
                c.status_note
            ),
        ));
    }
    Ok(c.mapping()
        .map_err(|e| StudioError::from(ov_core::NodeError::from(e)))?
        .into_mapping())
}

/// Measures on the plane of a calibration.
pub fn measure_on(
    c: &Calibration,
    request: &MeasureRequest,
    cancel: &CancellationToken,
) -> Result<PlaneMeasurement> {
    let m = mapping(c)?;
    let n = request.points.len();
    let needs = |ok: bool, text: &str| {
        if ok {
            Ok(())
        } else {
            Err(StudioError::new(
                "measure-too-few-points",
                format!("{text}; {n} were given"),
            ))
        }
    };
    if request.sigma.is_some_and(|s| !(s.is_finite() && s >= 0.0)) {
        return Err(StudioError::new(
            "invalid-uncertainty",
            "a standard deviation is a number not below zero",
        ));
    }
    if !request.points.iter().flatten().all(|v| v.is_finite()) {
        return Err(StudioError::new(
            "measure-invalid-shape",
            "a position is not finite",
        ));
    }
    let none: &[Contribution] = &[];
    let how = |method: &str, closed: bool| Measuring {
        mapping: &m,
        measurand: method.to_owned(),
        method: method.to_owned(),
        extrapolate: request.extrapolate,
        propagation: Propagation::Linear,
        trials: 10_000,
        seed: 1,
        coverage_factor: 2.0,
        others: none,
        closed,
        cancel,
    };
    let inputs = Inputs::points(&request.points, request.sigma);
    let p = &request.points;
    match request.tool {
        MeasureTool::Distance => {
            needs(n == 2, "a distance needs two positions")?;
            let r = how("distance", false).measure::<Length>(&inputs, p, &measure::distance)?;
            finish::<Length>(&r, request, &c.unit.unit)
        }
        MeasureTool::PointLine => {
            needs(n == 3, "a position and two on the line are needed")?;
            let r =
                how("point to line", false).measure::<Length>(&inputs, p, &measure::point_line)?;
            finish::<Length>(&r, request, &c.unit.unit)
        }
        MeasureTool::Width => {
            needs(n == 4, "two positions on each edge are needed")?;
            let r = how("width", false).measure::<Length>(&inputs, p, &measure::gap)?;
            finish::<Length>(&r, request, &c.unit.unit)
        }
        MeasureTool::Path => {
            needs(n >= 2, "a path needs two positions")?;
            let r = how("path length", false)
                .measure::<Length>(&inputs, p, &|m, x| measure::path(m, x, false))?;
            finish::<Length>(&r, request, &c.unit.unit)
        }
        MeasureTool::Circle => {
            needs(n >= 3, "a circle needs three positions")?;
            let r = how("diameter", true).measure::<Length>(&inputs, p, &|m, x| {
                Ok(2.0 * measure::circle_of_points(m, x)?.radius)
            })?;
            finish::<Length>(&r, request, &c.unit.unit)
        }
        MeasureTool::Area => {
            needs(n >= 3, "an area needs three corners")?;
            let r = how("area", true).measure::<Area>(&inputs, p, &measure::polygon_area)?;
            finish::<Area>(&r, request, &c.unit.unit)
        }
        MeasureTool::Angle => {
            needs(n == 4, "two positions on each line are needed")?;
            let r = how("angle", false).measure::<Angle>(&inputs, p, &|m, x| {
                let a = measure::angle(m, x)?;
                Ok(a.min(std::f64::consts::PI - a))
            })?;
            finish::<Angle>(&r, request, "")
        }
    }
}

/// The record in one unit, judged where limits are given.
fn finish<Q: Recorded>(
    record: &Q::Record,
    request: &MeasureRequest,
    length: &str,
) -> Result<PlaneMeasurement> {
    let b = Q::body(record);
    // An area is shown in the square of the plane's unit.
    let unit = b.value.as_ref().map_or_else(|| length.to_owned(), Q::unit);
    let (per, symbol) = Q::shown(&unit);
    let number = |q: &Option<Q>| q.as_ref().map(|q| q.si() / per);
    let (mut outcome, mut decision) = (None, None);
    if request.lower.is_some() || request.upper.is_some() {
        let rule = match &request.rule {
            None => Rule::Interval,
            Some(id) => Rule::from_id(id).ok_or_else(|| {
                StudioError::new("invalid-limits", format!("`{id}` is no decision rule"))
            })?,
        };
        let limit = |v: Option<f64>| v.map(|v| Q::of(v * per, &unit));
        let how = Judging {
            rule,
            inclusive: true,
            guard_factor: 1.0,
            missing: Missing::Indeterminate,
            complete: false,
        };
        let (d, _) = conform(
            &b,
            limit(request.lower).as_ref(),
            limit(request.upper).as_ref(),
            &how,
            &unit,
        )
        .map_err(|(code, text)| StudioError::new(code, text))?;
        outcome = Some(d.outcome.id().to_owned());
        decision = Some(d.reason);
    }
    Ok(PlaneMeasurement {
        status: b.status.id().to_owned(),
        reason: b.reason.clone(),
        value: number(&b.value),
        unit: symbol,
        uncertainty: number(&b.uncertainty),
        expanded: number(&b.expanded),
        coverage_factor: b.coverage_factor,
        budget: b
            .budget
            .iter()
            .map(|c| BudgetLine {
                source: c.source.clone(),
                amount: c.amount,
            })
            .collect(),
        not_evaluated: b.not_evaluated.clone(),
        calibration: b.calibration.clone(),
        extrapolated: b.extrapolated,
        outcome,
        decision,
    })
}

/// Which way positions are transformed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformDirection {
    #[default]
    ImageToPlane,
    PlaneToImage,
    /// To the image of a camera without distortion.
    ImageToUndistorted,
    UndistortedToImage,
}

/// A position and where it goes, or why nowhere.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransformedPoint {
    pub from: [f64; 2],
    pub to: Option<[f64; 2]>,
    /// `outside-calibration`, `beyond-the-horizon` …
    pub problem: Option<StudioError>,
}

/// Transforms positions; every one that cannot be says why. With
/// `extrapolate` the calibrated region is no limit.
pub fn transform(
    c: &Calibration,
    points: &[[f64; 2]],
    direction: TransformDirection,
    extrapolate: bool,
) -> Result<Vec<TransformedPoint>> {
    use TransformDirection as D;
    let m = match direction {
        D::ImageToPlane | D::PlaneToImage => mapping(c)?,
        D::ImageToUndistorted | D::UndistortedToImage => {
            if c.status == Status::Invalidated {
                mapping(c)?;
            }
            c.undistortion()
                .map_err(|e| StudioError::from(ov_core::NodeError::from(e)))?
                .into_mapping()
        }
    };
    let forward = matches!(direction, D::ImageToPlane | D::ImageToUndistorted);
    Ok(points
        .iter()
        .map(|p| {
            let there = if forward {
                if extrapolate {
                    m.0.map(*p)
                } else {
                    m.map_within(*p)
                }
            } else {
                m.0.unmap(*p).and_then(|q| {
                    if extrapolate {
                        Ok(q)
                    } else {
                        m.map_within(q).map(|_| q)
                    }
                })
            };
            let (to, problem) = match there {
                Ok(q) => (Some(q), None),
                Err(e) => (None, Some(StudioError::from(ov_core::NodeError::from(e)))),
            };
            TransformedPoint {
                from: *p,
                to,
                problem,
            }
        })
        .collect())
}

/// A parameter in two calibrations.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ParameterDifference {
    pub name: String,
    pub first: f64,
    pub second: f64,
    /// The difference in combined standard deviations, when both are known.
    pub deviations: Option<f64>,
}

/// How two calibrations differ.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalibrationComparison {
    pub first: String,
    pub second: String,
    /// Why one cannot simply stand in for the other.
    pub differences: Vec<String>,
    /// Distances between where both put the same image positions, over the
    /// region both hold in, after `unit`. None without a common plane unit
    /// or region.
    pub plane_rms: Option<f64>,
    pub plane_max: Option<f64>,
    pub unit: String,
    pub positions: u32,
    pub parameters: Vec<ParameterDifference>,
}

/// Compares two calibrations.
pub fn compare(a: &Calibration, b: &Calibration) -> CalibrationComparison {
    let mut differences = Vec::new();
    let mut say = |what: &str, x: &str, y: &str| {
        if x != y {
            differences.push(format!("{what}: {x} — {y}"));
        }
    };
    say("identity", &a.id, &b.id);
    say("method", &a.method, &b.method);
    say(
        "image size",
        &format!("{} × {}", a.image_width, a.image_height),
        &format!("{} × {}", b.image_width, b.image_height),
    );
    say("image frame", &a.frame, &b.frame);
    say("plane frame", &a.plane, &b.plane);
    say("target", &a.target, &b.target);
    let s = |c: &Calibration| {
        let s = &c.setup;
        [
            &s.camera,
            &s.lens,
            &s.focus,
            &s.aperture,
            &s.focal_setting,
            &s.orientation,
        ]
        .map(String::as_str)
        .join(" / ")
    };
    say("set-up", &s(a), &s(b));
    let mut out = CalibrationComparison {
        first: a.reference(),
        second: b.reference(),
        differences,
        plane_rms: None,
        plane_max: None,
        unit: a.unit.unit.clone(),
        positions: 0,
        parameters: Vec::new(),
    };
    if let (Ok(ma), Ok(mb), Ok(ratio)) = (a.mapping(), b.mapping(), b.unit.in_units_of(&a.unit))
        && a.size() == b.size()
        && a.frame == b.frame
    {
        let (ma, mb) = (ma.into_mapping(), mb.into_mapping());
        let mut errors = Vec::new();
        for i in 0..24 {
            for j in 0..24 {
                let p = [
                    (f64::from(i) + 0.5) / 24.0 * a.image_width as f64,
                    (f64::from(j) + 0.5) / 24.0 * a.image_height as f64,
                ];
                if let (Ok(x), Ok(y)) = (ma.map_within(p), mb.map_within(p)) {
                    errors.push((x[0] - ratio * y[0]).hypot(x[1] - ratio * y[1]) * a.unit.value);
                }
            }
        }
        if !errors.is_empty() {
            let n = errors.len();
            out.positions = n as u32;
            out.plane_rms = Some((errors.iter().map(|e| e * e).sum::<f64>() / n as f64).sqrt());
            out.plane_max = Some(errors.iter().copied().fold(0.0, f64::max));
        }
    }
    if let (Some(ca), Some(cb)) = (&a.camera, &b.camera)
        && ca.model == cb.model
    {
        let deviation = |c: &Calibration, name: &str| {
            let i = c.parameters.iter().position(|p| p == name)?;
            let m = c.covariance.as_ref()?;
            Some(m.values.get(i * (m.columns + 1))?.max(0.0).sqrt())
        };
        let names = ov_calib::camera::Camera::parameter_names(ca.model);
        for ((name, x), y) in names.iter().zip(ca.parameters()).zip(cb.parameters()) {
            out.parameters.push(ParameterDifference {
                name: (*name).to_owned(),
                first: x,
                second: y,
                deviations: deviation(a, name)
                    .zip(deviation(b, name))
                    .map(|(s, t)| s.hypot(t))
                    .filter(|s| *s > 0.0)
                    .map(|s| (x - y).abs() / s),
            });
        }
    }
    out
}
