//! Physical measurements of what was found in an image, with their
//! validity and their uncertainty.
//!
//! A position is mapped to the plane first and the measurement is made
//! there: never in pixels times a scale. A result always says whether it is
//! one: a missing feature, a position outside the calibrated region or an
//! impossible geometry gives a status and a reason, and no number.

use std::collections::BTreeMap;

use ov_core::{CancellationToken, Image, Literal, MappingValue, NodeError, PixelFormat};

use crate::fit::quantile;
use crate::record::{Angle, Area, Length, Part, Points, choice, literal_list, record};
use crate::solve::Random;

choice! {
    /// Whether a result is one.
    ResultStatus = "calib.result_status", "Measurement Status", "Whether a measurement has a value, and if not, why." {
        Valid = "valid", "Valid", "The value holds.";
        Outside = "outside_calibration", "Outside Calibration", "A position lies where the calibration is not valid.";
        Unavailable = "unavailable", "Unavailable", "A feature to measure was not found.";
        Invalid = "invalid", "Invalid", "The geometry or the calibration allows no such measurement.";
    }
}

choice! {
    /// How an uncertainty was found.
    Evaluation = "calib.evaluation", "Evaluation", "How a standard uncertainty was found." {
        Evaluated = "evaluated", "Evaluated", "From a statistical analysis of observations (type A).";
        Assumed = "assumed", "Assumed", "From a specification, a certificate, experience or an estimate (type B).";
    }
}

choice! {
    /// The distribution an uncertainty describes.
    Distribution = "calib.distribution", "Distribution", "The shape of the distribution a standard uncertainty describes." {
        Normal = "normal", "Normal", "Gaussian.";
        Rectangular = "rectangular", "Rectangular", "Equally likely within a half width of √3 standard uncertainties.";
        Triangular = "triangular", "Triangular", "Most likely in the middle, within √6 standard uncertainties.";
    }
}

record! {
    /// One line of an uncertainty budget.
    Contribution = "calib.contribution", "Uncertainty Contribution",
        "One source of uncertainty of a measurement." {
        source: String, "Source", "What is uncertain (`localisation`, `temperature`).";
        evaluation: Evaluation, "Evaluation", "How its size was found.";
        distribution: Distribution, "Distribution", "The shape it has.";
        standard: f64, "Standard Uncertainty", "One standard deviation, in Unit.";
        unit: String, "Unit", "Of the standard uncertainty (`px`, `K`, `mm`); for people.", Literal::String(String::new());
        sensitivity: f64, "Sensitivity", "How much the result changes, in the result's unit, per unit of the source. For a relative source: the relative change.", Literal::Float(1.0);
        relative: bool, "Relative", "The effect is a share of the measured value: standard × sensitivity × value.", Literal::Bool(false);
        amount: f64, "Amount", "The resulting uncertainty in the result's unit; computed, what is given here is ignored.", Literal::Float(0.0);
        group: String, "Correlation Group", "Sources of one named group vary together and add up; others are independent.", Literal::String(String::new());
        note: String, "Note", "Where the number comes from.", Literal::String(String::new());
    }
}

choice! {
    /// How uncertainties are carried to the result.
    Propagation = "calib.propagation", "Propagation", "How the uncertainties of the inputs are carried to the result." {
        Linear = "linear", "Linear", "By derivatives at the measured value, added in quadrature: right while the uncertainty is small against the curvature of the model.";
        MonteCarlo = "monte_carlo", "Monte Carlo", "By repeating the measurement with random inputs; gives a 95 % interval too. The seed is recorded.";
        None = "none", "None", "No uncertainty is computed.";
    }
}

macro_rules! result_record {
    ($(#[$m:meta])* $name:ident = $id:literal, $title:literal, $quantity:ty) => {
        record! {
            $(#[$m])*
            $name = $id, $title,
                "A measurement on the calibrated plane: the value, or why there is none, its uncertainty and where it comes from." {
                measurand: String, "Measurand", "What was measured.";
                status: ResultStatus, "Status", "Whether there is a value.";
                reason: String, "Reason", "Why there is none, or what limits it: a stable code, then text.", Literal::String(String::new());
                value: Option<$quantity>, "Value", "None unless the status is valid.";
                uncertainty: Option<$quantity>, "Standard Uncertainty", "Combined, one standard deviation. None: not known.";
                coverage_factor: f64, "Coverage Factor", "What the standard uncertainty is multiplied by for the expanded one.", Literal::Float(2.0);
                expanded: Option<$quantity>, "Expanded Uncertainty", "Coverage factor × standard uncertainty.";
                low: Option<$quantity>, "Interval From", "The lower end of the 95 % interval of a Monte Carlo evaluation.";
                high: Option<$quantity>, "Interval To", "Its upper end.";
                budget: Vec<Contribution>, "Budget", "The sources that were taken into account.", literal_list();
                not_evaluated: Vec<String>, "Not Evaluated", "Sources known to exist whose size is not known. The stated uncertainty does not contain them.", literal_list();
                method: String, "Method", "How it was measured.", Literal::String(String::new());
                calibration: String, "Calibration", "identity@version; empty for a mapping without one.", Literal::String(String::new());
                image_frame: String, "Image Frame", "Where the measured positions were found.", Literal::String(String::new());
                plane: String, "Plane Frame", "Where the measurement was made.", Literal::String(String::new());
                extrapolated: bool, "Extrapolated", "A position outside the calibrated region was allowed.", Literal::Bool(false);
                positions: Points, "Measured Positions", "Where in the image it was measured; at most 256 are kept, for display.", literal_list();
                closed: bool, "Closed", "The positions are a closed outline.", Literal::Bool(false);
            }
        }
    };
}
result_record! {
    /// A measured length.
    LengthResult = "calib.length_result", "Length Measurement", Length
}
result_record! {
    /// A measured area.
    AreaResult = "calib.area_result", "Area Measurement", Area
}
result_record! {
    /// A measured angle.
    AngleResult = "calib.angle_result", "Angle Measurement", Angle
}

/// A quantity a measurement gives.
pub trait Measured: Part + Clone {
    /// How it grows with the size of the plane's unit.
    const POWER: i32;
    type Record: Part;
    /// From SI units, shown to go with a length unit.
    fn of(si: f64, unit: &str) -> Self;
    fn si(&self) -> f64;
    /// The length unit it is shown with; empty for an angle.
    fn unit(&self) -> String;
    /// SI units in one unit it is shown in, and that unit's symbol.
    fn shown(unit: &str) -> (f64, String);
    fn record(body: Body<Self>) -> Self::Record;
}

/// What the three result types have in common.
#[derive(Clone, Debug)]
pub struct Body<Q> {
    pub measurand: String,
    pub status: ResultStatus,
    pub reason: String,
    pub value: Option<Q>,
    pub uncertainty: Option<Q>,
    pub coverage_factor: f64,
    pub expanded: Option<Q>,
    pub low: Option<Q>,
    pub high: Option<Q>,
    pub budget: Vec<Contribution>,
    pub not_evaluated: Vec<String>,
    pub method: String,
    pub calibration: String,
    pub image_frame: String,
    pub plane: String,
    pub extrapolated: bool,
    pub positions: Points,
    pub closed: bool,
}

macro_rules! measured {
    ($q:ty, $record:ident, $power:literal, $of:expr, $si:expr, $unit:expr, $shown:expr) => {
        impl Measured for $q {
            const POWER: i32 = $power;
            type Record = $record;
            fn of(si: f64, unit: &str) -> Self {
                $of(si, unit)
            }
            fn si(&self) -> f64 {
                $si(self)
            }
            fn unit(&self) -> String {
                $unit(self)
            }
            fn shown(unit: &str) -> (f64, String) {
                $shown(unit)
            }
            fn record(b: Body<Self>) -> $record {
                $record {
                    measurand: b.measurand,
                    status: b.status,
                    reason: b.reason,
                    value: b.value,
                    uncertainty: b.uncertainty,
                    coverage_factor: b.coverage_factor,
                    expanded: b.expanded,
                    low: b.low,
                    high: b.high,
                    budget: b.budget,
                    not_evaluated: b.not_evaluated,
                    method: b.method,
                    calibration: b.calibration,
                    image_frame: b.image_frame,
                    plane: b.plane,
                    extrapolated: b.extrapolated,
                    positions: b.positions,
                    closed: b.closed,
                }
            }
        }
        impl $record {
            /// The fields common to every quantity.
            pub fn body(&self) -> Body<$q> {
                let r = self.clone();
                Body {
                    measurand: r.measurand,
                    status: r.status,
                    reason: r.reason,
                    value: r.value,
                    uncertainty: r.uncertainty,
                    coverage_factor: r.coverage_factor,
                    expanded: r.expanded,
                    low: r.low,
                    high: r.high,
                    budget: r.budget,
                    not_evaluated: r.not_evaluated,
                    method: r.method,
                    calibration: r.calibration,
                    image_frame: r.image_frame,
                    plane: r.plane,
                    extrapolated: r.extrapolated,
                    positions: r.positions,
                    closed: r.closed,
                }
            }
            /// The type's invariant.
            pub fn check(&self) -> Result<(), String> {
                if self.value.is_some() != (self.status == ResultStatus::Valid) {
                    return Err("a measurement has a value exactly when it is valid".into());
                }
                let finite = |q: &Option<$q>| q.as_ref().is_none_or(|q| q.si().is_finite());
                if !(finite(&self.value) && finite(&self.uncertainty)) {
                    return Err("the value is not finite".into());
                }
                if self.uncertainty.as_ref().is_some_and(|u| u.si() < 0.0) {
                    return Err("an uncertainty is not negative".into());
                }
                Ok(())
            }
        }
    };
}
measured!(
    Length,
    LengthResult,
    1,
    |si: f64, unit: &str| Length::new(si / Length::new(1.0, unit).factor().unwrap_or(1.0), unit),
    |q: &Length| q.metres().unwrap_or(f64::NAN),
    |q: &Length| q.unit.clone(),
    |unit: &str| (
        Length::new(1.0, unit).factor().unwrap_or(1.0),
        unit.to_owned()
    )
);
measured!(
    Area,
    AreaResult,
    2,
    |si: f64, unit: &str| Area {
        square_metres: si,
        unit: unit.to_owned()
    },
    |q: &Area| q.square_metres,
    |q: &Area| q.unit.clone(),
    |unit: &str| {
        let u = crate::record::area_unit(unit);
        (u.factor, u.symbol)
    }
);
measured!(
    Angle,
    AngleResult,
    0,
    |si: f64, _: &str| Angle(si),
    |q: &Angle| q.0,
    |_: &Angle| String::new(),
    |_: &str| (std::f64::consts::PI / 180.0, "°".to_owned())
);

/// How a measurement is made, whatever it is.
#[derive(Clone, Debug)]
pub struct Measuring<'a> {
    pub mapping: &'a MappingValue,
    pub measurand: String,
    pub method: String,
    /// Positions outside the calibrated region are allowed, and named.
    pub extrapolate: bool,
    pub propagation: Propagation,
    pub trials: u32,
    pub seed: u64,
    pub coverage_factor: f64,
    /// Further sources a person states.
    pub others: &'a [Contribution],
    /// The positions are a closed outline, for display.
    pub closed: bool,
    pub cancel: &'a CancellationToken,
}

/// The most positions a result keeps for display.
const MAX_SHOWN: usize = 256;

/// Why there is no value.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub status: ResultStatus,
    pub reason: String,
}

impl Refusal {
    pub fn new(status: ResultStatus, code: &str, text: impl std::fmt::Display) -> Self {
        Self {
            status,
            reason: format!("{code}: {text}"),
        }
    }
    pub fn missing(what: &str) -> Self {
        Self::new(
            ResultStatus::Unavailable,
            "feature-missing",
            format!("{what} was not found"),
        )
    }
    pub fn geometry(text: impl std::fmt::Display) -> Self {
        Self::new(ResultStatus::Invalid, "degenerate-geometry", text)
    }
}

impl From<ov_core::MappingError> for Refusal {
    fn from(e: ov_core::MappingError) -> Self {
        let status = if e.code == "outside-calibration" {
            ResultStatus::Outside
        } else {
            ResultStatus::Invalid
        };
        Refusal::new(status, e.code, e.message)
    }
}

/// The numbers a measurement starts from (coordinates, a radius) with the
/// standard deviation of each in pixels, where known.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub values: Vec<f64>,
    pub sigma: Option<f64>,
}

impl Inputs {
    pub fn points(points: &[[f64; 2]], sigma: Option<f64>) -> Self {
        Self {
            values: points.iter().flatten().copied().collect(),
            sigma,
        }
    }
}

/// What is measured, as a function of a mapping and the inputs, in units of
/// the plane. Called with slightly different mappings and inputs to find
/// the sensitivities.
pub type Functional<'a> = dyn Fn(&MappingValue, &[f64]) -> Result<f64, Refusal> + 'a;

impl Measuring<'_> {
    fn body<Q>(&self) -> Body<Q> {
        let info = self.mapping.info();
        Body {
            measurand: self.measurand.clone(),
            status: ResultStatus::Valid,
            reason: String::new(),
            value: None,
            uncertainty: None,
            coverage_factor: self.coverage_factor,
            expanded: None,
            low: None,
            high: None,
            budget: Vec::new(),
            not_evaluated: Vec::new(),
            method: self.method.clone(),
            calibration: info
                .reference
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            image_frame: info.from.clone(),
            plane: info.to.clone(),
            extrapolated: false,
            positions: Points::new(info.from.clone(), Vec::new()),
            closed: self.closed,
        }
    }

    /// A result without a value.
    pub fn refused<Q: Measured>(&self, refusal: Refusal) -> Q::Record {
        Q::record(Body {
            status: refusal.status,
            reason: refusal.reason,
            ..self.body()
        })
    }

    /// Checks that the mapping gives physical positions and that `points`
    /// are where it holds; whether they are outside and allowed.
    pub fn check_domain(&self, points: &[[f64; 2]]) -> Result<bool, Refusal> {
        let info = self.mapping.info();
        if info.metres_per_unit.is_none() {
            return Err(Refusal::new(
                ResultStatus::Invalid,
                "not-physical",
                format!(
                    "the mapping from `{}` to `{}` has no physical unit: lengths need a \
                     calibrated plane",
                    info.from, info.to
                ),
            ));
        }
        let outside = points.iter().find(|p| !info.contains(**p));
        match outside {
            Some(p) if !self.extrapolate => {
                Err(ov_core::MappingError::outside(*p, &info.from).into())
            }
            found => Ok(found.is_some()),
        }
    }

    /// Measures, and carries the uncertainties of the inputs, of the
    /// calibration and of whatever else is stated to the result.
    /// `positions` are checked against the calibrated region.
    pub fn measure<Q: Measured>(
        &self,
        inputs: &Inputs,
        positions: &[[f64; 2]],
        f: &Functional<'_>,
    ) -> Result<Q::Record, NodeError> {
        match self.try_measure::<Q>(inputs, positions, f)? {
            Ok(body) => Ok(Q::record(body)),
            Err(refusal) => Ok(self.refused::<Q>(refusal)),
        }
    }

    fn try_measure<Q: Measured>(
        &self,
        inputs: &Inputs,
        positions: &[[f64; 2]],
        f: &Functional<'_>,
    ) -> Result<Result<Body<Q>, Refusal>, NodeError> {
        let mut body = self.body::<Q>();
        match self.check_domain(positions) {
            Ok(outside) => body.extrapolated = outside,
            Err(refusal) => return Ok(Err(refusal)),
        }
        let every = positions.len().div_ceil(MAX_SHOWN).max(1);
        body.positions.xy = positions.iter().step_by(every).copied().collect();
        let info = self.mapping.info();
        let si = info.metres_per_unit.unwrap_or(1.0).powi(Q::POWER);
        let x = &inputs.values;
        let value = match f(self.mapping, x) {
            Ok(v) if v.is_finite() => v,
            Ok(_) => return Ok(Err(Refusal::geometry("the result is not finite"))),
            Err(refusal) => return Ok(Err(refusal)),
        };
        body.value = Some(Q::of(value * si, &info.unit));
        if body.extrapolated {
            body.reason =
                "extrapolated: a position lies outside the calibrated region; the stated \
                 uncertainty does not cover that"
                    .into();
        }
        if self.propagation == Propagation::None {
            body.not_evaluated.push("every source".into());
            return Ok(Ok(body));
        }
        let (unit_si, symbol) = Q::shown(&info.unit);
        // Plane units to the unit results are shown in.
        let shown = si / unit_si;
        let derivative = |lo: Result<f64, Refusal>, hi: Result<f64, Refusal>, span: f64| {
            Some((hi.ok()? - lo.ok()?) / span).filter(|d| d.is_finite())
        };
        // Where positions were found.
        match inputs.sigma {
            None => body
                .not_evaluated
                .push("localisation of the features".into()),
            Some(sigma) => {
                let mut squares = 0.0;
                let mut at = x.clone();
                for k in 0..x.len() {
                    let h = (0.1 * sigma).max(1e-4);
                    at[k] = x[k] + h;
                    let hi = f(self.mapping, &at);
                    at[k] = x[k] - h;
                    let lo = f(self.mapping, &at);
                    at[k] = x[k];
                    if let Some(d) = derivative(lo, hi, 2.0 * h) {
                        squares += d * d;
                    }
                }
                body.budget.push(Contribution {
                    source: "localisation of the features".into(),
                    evaluation: Evaluation::Assumed,
                    distribution: Distribution::Normal,
                    standard: sigma,
                    unit: "px".into(),
                    sensitivity: squares.sqrt() * shown,
                    relative: false,
                    amount: squares.sqrt() * sigma * shown,
                    group: String::new(),
                    note: format!("{} independent coordinates", x.len()),
                });
            }
        }
        body.not_evaluated.extend(self.mapping.0.not_evaluated());
        // The calibration's own parameters, with their correlation.
        match self.mapping.0.sources() {
            None => body.not_evaluated.push("calibration parameters".into()),
            Some(n) => {
                const STEP: f64 = 0.1;
                let mut squares = 0.0;
                let mut whole = true;
                for k in 0..n {
                    let at = |z: f64| {
                        let mut d = vec![0.0; n];
                        d[k] = z;
                        self.mapping.0.perturbed(&d)
                    };
                    let d = match (at(-STEP), at(STEP)) {
                        (Some(lo), Some(hi)) => derivative(f(&lo, x), f(&hi, x), 2.0 * STEP),
                        _ => None,
                    };
                    match d {
                        Some(d) => squares += d * d,
                        None => whole = false,
                    }
                }
                if whole {
                    body.budget.push(Contribution {
                        source: "calibration parameters".into(),
                        evaluation: Evaluation::Evaluated,
                        distribution: Distribution::Normal,
                        standard: 1.0,
                        unit: "standard deviation".into(),
                        sensitivity: squares.sqrt() * shown,
                        relative: false,
                        amount: squares.sqrt() * shown,
                        group: String::new(),
                        note: "from the residuals of the calibration and what is stated about \
                               its target; systematic errors of the model are not in them"
                            .into(),
                    });
                } else {
                    body.not_evaluated.push("calibration parameters".into());
                }
            }
        }
        let display = value * shown;
        for c in self.others {
            let scale = if c.relative { display.abs() } else { 1.0 };
            body.budget.push(Contribution {
                amount: (c.standard * c.sensitivity * scale).abs(),
                ..c.clone()
            });
        }
        if body.budget.is_empty() {
            return Ok(Ok(body));
        }
        let standard = if self.propagation == Propagation::MonteCarlo {
            let Some(samples) = self.sample(inputs, f, shown, &body.budget)? else {
                return Ok(Err(Refusal::new(
                    ResultStatus::Invalid,
                    "propagation-failed",
                    "most random variations of the inputs allow no measurement: the result is \
                     not stable",
                )));
            };
            let n = samples.len() as f64;
            let mean = samples.iter().sum::<f64>() / n;
            let sd = (samples.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
            body.low = Some(Q::of(quantile(&samples, 0.025) * unit_si, &info.unit));
            body.high = Some(Q::of(quantile(&samples, 0.975) * unit_si, &info.unit));
            body.method += &format!(
                "; Monte Carlo with {} trials, seed {}",
                samples.len(),
                self.seed
            );
            sd
        } else {
            combined(&body.budget)
        };
        if !standard.is_finite() {
            return Ok(Err(Refusal::new(
                ResultStatus::Invalid,
                "propagation-failed",
                format!("the uncertainty is not finite (in {symbol})"),
            )));
        }
        body.uncertainty = Some(Q::of(standard * unit_si, &info.unit));
        body.expanded = Some(Q::of(standard * self.coverage_factor * unit_si, &info.unit));
        Ok(Ok(body))
    }

    /// Results of random variations, sorted, in the unit shown.
    fn sample(
        &self,
        inputs: &Inputs,
        f: &Functional<'_>,
        shown: f64,
        budget: &[Contribution],
    ) -> Result<Option<Vec<f64>>, NodeError> {
        let mut random = Random::new(self.seed);
        let trials = self.trials.clamp(100, 1_000_000) as usize;
        let mut out = Vec::with_capacity(trials);
        let sources = self.mapping.0.sources();
        for t in 0..trials {
            if t % 256 == 0 && self.cancel.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            let mut x = inputs.values.clone();
            if let Some(s) = inputs.sigma {
                x.iter_mut().for_each(|x| *x += s * random.normal());
            }
            let mapping = match sources {
                Some(n) => {
                    let z: Vec<f64> = (0..n).map(|_| random.normal()).collect();
                    self.mapping.0.perturbed(&z)
                }
                None => Some(self.mapping.clone()),
            };
            let mut shift = 0.0;
            let mut groups: BTreeMap<&str, f64> = BTreeMap::new();
            // The first lines of the budget are the sources drawn above.
            let own = budget.len() - self.others.len();
            for c in &budget[own..] {
                let z = if c.group.is_empty() {
                    c.distribution.draw(&mut random)
                } else {
                    *groups
                        .entry(&c.group)
                        .or_insert_with(|| c.distribution.draw(&mut random))
                };
                shift += z * c.amount;
            }
            if let Some(v) = mapping.and_then(|m| f(&m, &x).ok())
                && v.is_finite()
            {
                out.push(v * shown + shift);
            }
        }
        out.sort_by(f64::total_cmp);
        Ok((out.len() * 2 > trials).then_some(out))
    }
}

impl Distribution {
    /// A random number of mean 0 and standard deviation 1.
    pub fn draw(self, random: &mut Random) -> f64 {
        match self {
            Distribution::Normal => random.normal(),
            Distribution::Rectangular => (2.0 * random.uniform() - 1.0) * 3f64.sqrt(),
            Distribution::Triangular => (random.uniform() - random.uniform()) * 6f64.sqrt(),
        }
    }
}

/// The combined standard uncertainty of a budget: independent sources in
/// quadrature, sources of one group added first.
pub fn combined(budget: &[Contribution]) -> f64 {
    let mut groups: BTreeMap<&str, f64> = BTreeMap::new();
    let mut squares = 0.0;
    for c in budget {
        if c.group.is_empty() {
            squares += c.amount * c.amount;
        } else {
            *groups.entry(&c.group).or_default() += c.amount;
        }
    }
    (squares + groups.values().map(|g| g * g).sum::<f64>()).sqrt()
}

// --------------------------------------------------------------- geometry

pub(crate) fn pairs(x: &[f64]) -> Vec<[f64; 2]> {
    x.chunks_exact(2).map(|p| [p[0], p[1]]).collect()
}

fn mapped(m: &MappingValue, x: &[f64]) -> Result<Vec<[f64; 2]>, Refusal> {
    x.chunks_exact(2)
        .map(|p| Ok(m.0.map([p[0], p[1]])?))
        .collect()
}

fn minus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// The distance of two positions.
pub fn distance(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    let d = minus(p[1], p[0]);
    Ok(d[0].hypot(d[1]))
}

/// The distance of the first position from the line through the others.
pub fn point_line(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    Ok(from_line(p[0], p[1], p[2])?.abs())
}

fn from_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Result<f64, Refusal> {
    let d = minus(b, a);
    let length = d[0].hypot(d[1]);
    if length <= 0.0 {
        return Err(Refusal::geometry("a line needs two different positions"));
    }
    let e = minus(p, a);
    Ok((d[0] * e[1] - d[1] * e[0]) / length)
}

/// The mean distance of two roughly parallel edges (four positions): of
/// each one's middle from the other's line.
pub fn gap(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    let middle = |a: [f64; 2], b: [f64; 2]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let one = from_line(middle(p[0], p[1]), p[2], p[3])?.abs();
    let two = from_line(middle(p[2], p[3]), p[0], p[1])?.abs();
    Ok(0.5 * (one + two))
}

/// The angle between two directions (two segments), 0 to π.
pub fn angle(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    let (a, b) = (minus(p[1], p[0]), minus(p[3], p[2]));
    if a[0].hypot(a[1]) <= 0.0 || b[0].hypot(b[1]) <= 0.0 {
        return Err(Refusal::geometry("a segment has no length"));
    }
    Ok((a[0] * b[1] - a[1] * b[0])
        .atan2(a[0] * b[0] + a[1] * b[1])
        .abs())
}

/// How finely curves are followed, as a share of the plane's size of a
/// pixel.
fn tolerance(m: &MappingValue, at: [f64; 2]) -> f64 {
    let j =
        m.0.jacobian(at)
            .map(|j| (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt())
            .unwrap_or(1.0);
    1e-3 * j
}

/// The length of a polyline, its straight image edges followed as the
/// curves they are on the plane.
pub fn path(m: &MappingValue, x: &[f64], closed: bool) -> Result<f64, Refusal> {
    let points = pairs(x);
    if points.len() < 2 {
        return Err(Refusal::geometry("a path has at least two positions"));
    }
    let q = m.map_outline(&points, closed, tolerance(m, points[0]), true)?;
    let edges = if closed { q.len() } else { q.len() - 1 };
    Ok((0..edges)
        .map(|i| {
            let d = minus(q[(i + 1) % q.len()], q[i]);
            d[0].hypot(d[1])
        })
        .sum())
}

/// The area of a polygon.
pub fn polygon_area(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let points = pairs(x);
    if points.len() < 3 {
        return Err(Refusal::geometry("a polygon has at least three positions"));
    }
    let q = m.map_outline(&points, true, tolerance(m, points[0]), true)?;
    let o = q[0];
    let twice: f64 = (0..q.len())
        .map(|i| {
            let (a, b) = (minus(q[i], o), minus(q[(i + 1) % q.len()], o));
            a[0] * b[1] - a[1] * b[0]
        })
        .sum();
    Ok(0.5 * twice.abs())
}

/// A circle on the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneCircle {
    pub centre: [f64; 2],
    pub radius: f64,
    /// Root mean square and largest distance of the positions from it.
    pub rms: f64,
    pub max: f64,
}

/// The circle with the least sum of squared distances from positions.
pub fn fit_circle(p: &[[f64; 2]]) -> Result<PlaneCircle, Refusal> {
    if p.len() < 3 {
        return Err(Refusal::geometry("a circle needs three positions"));
    }
    let n = p.len() as f64;
    let m = [0, 1].map(|k| p.iter().map(|p| p[k]).sum::<f64>() / n);
    let q: Vec<[f64; 2]> = p.iter().map(|p| minus(*p, m)).collect();
    let s = (q.iter().map(|q| q[0] * q[0] + q[1] * q[1]).sum::<f64>() / n).sqrt();
    if s.is_nan() || s <= 0.0 {
        return Err(Refusal::geometry("all positions coincide"));
    }
    // x² + y² = 2ax + 2by + c, linear, in coordinates of size one.
    let mut a = nalgebra::Matrix3::<f64>::zeros();
    let mut b = nalgebra::Vector3::<f64>::zeros();
    for v in &q {
        let (x, y) = (v[0] / s, v[1] / s);
        let r = nalgebra::Vector3::new(2.0 * x, 2.0 * y, 1.0);
        a += r * r.transpose();
        b += r * (x * x + y * y);
    }
    let on_line = || Refusal::geometry("the positions lie on a line, not on a circle");
    let e = a.symmetric_eigen();
    if e.eigenvalues.min() < 1e-12 * e.eigenvalues.max() {
        return Err(on_line());
    }
    let c = a.try_inverse().ok_or_else(on_line)? * b;
    let mut centre = [c[0] * s, c[1] * s];
    let mut radius = (c[2] + c[0] * c[0] + c[1] * c[1]).max(0.0).sqrt() * s;
    // Gauss-Newton for the geometric distance.
    for _ in 0..50 {
        let mut a = nalgebra::Matrix3::<f64>::zeros();
        let mut b = nalgebra::Vector3::<f64>::zeros();
        for v in &q {
            let d = minus(*v, centre);
            let r = d[0].hypot(d[1]);
            if r <= 0.0 {
                continue;
            }
            let j = nalgebra::Vector3::new(-d[0] / r, -d[1] / r, -1.0);
            a += j * j.transpose();
            b -= j * (r - radius);
        }
        let Some(step) = a.try_inverse().map(|i| i * b) else {
            return Err(on_line());
        };
        centre = [centre[0] + step[0], centre[1] + step[1]];
        radius += step[2];
        if step.amax() < 1e-14 * s.max(radius.abs()) {
            break;
        }
    }
    if !(radius.is_finite() && radius > 0.0 && radius < 1e6 * s) {
        return Err(on_line());
    }
    let off: Vec<f64> = q
        .iter()
        .map(|v| {
            let d = minus(*v, centre);
            d[0].hypot(d[1]) - radius
        })
        .collect();
    Ok(PlaneCircle {
        centre: [centre[0] + m[0], centre[1] + m[1]],
        radius,
        rms: (off.iter().map(|o| o * o).sum::<f64>() / n).sqrt(),
        max: off.iter().fold(0.0, |a: f64, o| a.max(o.abs())),
    })
}

/// The circle through positions found on its edge: mapped first, then
/// fitted on the plane.
pub fn circle_of_points(m: &MappingValue, x: &[f64]) -> Result<PlaneCircle, Refusal> {
    fit_circle(&mapped(m, x)?)
}

fn range(v: impl Iterator<Item = f64>) -> f64 {
    let (lo, hi) = v.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    hi - lo
}

/// How far positions are from round: the largest less the smallest distance
/// from the centre of the circle fitted to them.
pub fn roundness(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    if p.len() < 4 {
        return Err(Refusal::geometry(
            "three positions always lie on a circle: roundness needs more",
        ));
    }
    let c = fit_circle(&p)?;
    Ok(range(p.iter().map(|p| {
        let d = minus(*p, c.centre);
        d[0].hypot(d[1])
    })))
}

/// How far positions are from a line: the width of the strip along the line
/// fitted to them that holds them all.
pub fn straightness(m: &MappingValue, x: &[f64]) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    if p.len() < 3 {
        return Err(Refusal::geometry(
            "two positions always lie on a line: straightness needs more",
        ));
    }
    let n = p.len() as f64;
    let c = [0, 1].map(|k| p.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for q in &p {
        let d = minus(*q, c);
        xx += d[0] * d[0];
        xy += d[0] * d[1];
        yy += d[1] * d[1];
    }
    let spread = (xx - yy).hypot(2.0 * xy);
    if spread.is_nan() || spread <= 1e-9 * (xx + yy) {
        return Err(Refusal::geometry("the positions have no direction"));
    }
    let (sin, cos) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
    Ok(range(p.iter().map(|q| {
        let d = minus(*q, c);
        d[1] * cos - d[0] * sin
    })))
}

/// The width of the strip along (or `across`) a datum line that holds all
/// positions. The last two positions are on the datum.
pub fn strip(m: &MappingValue, x: &[f64], across: bool) -> Result<f64, Refusal> {
    let p = mapped(m, x)?;
    let Some((datum, p)) = p.split_last_chunk::<2>().map(|(p, d)| (d, p)) else {
        return Err(Refusal::geometry("a datum has two positions"));
    };
    if p.len() < 2 {
        return Err(Refusal::geometry("an edge needs two positions"));
    }
    let [a, mut b] = *datum;
    if across {
        let d = minus(b, a);
        b = [a[0] - d[1], a[1] + d[0]];
    }
    let off: Result<Vec<f64>, Refusal> = p.iter().map(|p| from_line(*p, a, b)).collect();
    Ok(range(off?.into_iter()))
}

/// What the range of `n` positions on a perfect shape is expected to be when
/// each is off by a normal deviation of 1 (Blom's approximation of the
/// largest of `n`).
pub fn expected_range(n: usize) -> f64 {
    if n < 2 {
        return 0.0;
    }
    let n = n as f64;
    // The normal quantile: Abramowitz and Stegun 26.2.23.
    let t = (-2.0 * (1.0 - (n - 0.375) / (n + 0.25)).ln()).sqrt();
    2.0 * (t
        - (2.515517 + t * (0.802853 + t * 0.010328))
            / (1.0 + t * (1.432788 + t * (0.189269 + t * 0.001308))))
}

/// The outline of an image ellipse (centre x, y, half axes, angle).
pub fn ellipse_outline(x: &[f64], n: usize) -> Vec<[f64; 2]> {
    let (sin, cos) = x[4].sin_cos();
    (0..n)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            let (u, v) = (x[2] * c, x[3] * s);
            [x[0] + u * cos - v * sin, x[1] + u * sin + v * cos]
        })
        .collect()
}

/// The circle on the plane nearest to what an image ellipse shows.
pub fn circle_of_ellipse(m: &MappingValue, x: &[f64]) -> Result<PlaneCircle, Refusal> {
    let p: Vec<[f64; 2]> = ellipse_outline(x, 64)
        .into_iter()
        .map(|p| m.0.map(p))
        .collect::<Result<_, _>>()?;
    fit_circle(&p)
}

/// An ellipse on the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneEllipse {
    pub centre: [f64; 2],
    pub semi_major: f64,
    pub semi_minor: f64,
    /// Of the major axis, from x towards y, in (−90°, 90°].
    pub angle: f64,
    /// Root mean square and largest distance of the positions from it, to
    /// first order.
    pub rms: f64,
    pub max: f64,
}

/// The ellipse nearest to positions: the direct algebraic fit of
/// Fitzgibbon, Pilu and Fisher (1999), then least squares of the distance
/// to first order. The matrix A with |A (p − c)| = 1 is the unknown, which
/// stays well defined for a circle, where an angle is not.
pub fn fit_ellipse(p: &[[f64; 2]]) -> Result<PlaneEllipse, Refusal> {
    use nalgebra::{Matrix2, Matrix3, SMatrix, SVector, Vector2, Vector3};
    if p.len() < 5 {
        return Err(Refusal::geometry("an ellipse needs five positions"));
    }
    let n = p.len() as f64;
    let none = || Refusal::geometry("no ellipse runs through the positions");
    let m = [0, 1].map(|k| p.iter().map(|p| p[k]).sum::<f64>() / n);
    let s = (p
        .iter()
        .map(|q| (q[0] - m[0]).powi(2) + (q[1] - m[1]).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    if s.is_nan() || s <= 0.0 {
        return Err(Refusal::geometry("all positions coincide"));
    }
    let q: Vec<Vector2<f64>> = p
        .iter()
        .map(|q| Vector2::new((q[0] - m[0]) / s, (q[1] - m[1]) / s))
        .collect();
    let (mut s1, mut s2, mut s3) = (Matrix3::zeros(), Matrix3::zeros(), Matrix3::zeros());
    for v in &q {
        let a = Vector3::new(v.x * v.x, v.x * v.y, v.y * v.y);
        let b = Vector3::new(v.x, v.y, 1.0);
        s1 += a * a.transpose();
        s2 += a * b.transpose();
        s3 += b * b.transpose();
    }
    let t = -s3.try_inverse().ok_or_else(none)? * s2.transpose();
    let r: Matrix3<f64> = s1 + s2 * t;
    let r = (r + r.transpose()) * 0.5 + Matrix3::identity() * (1e-13 * s1.trace());
    // Minimise aᵀRa with 4 a₀a₂ − a₁² = 1: the positive eigenvalue of a
    // symmetric problem after a Cholesky factorisation of R.
    let l = nalgebra::Cholesky::new(r).ok_or_else(none)?.l();
    let li = l.try_inverse().ok_or_else(none)?;
    let c = Matrix3::new(0.0, 0.0, 2.0, 0.0, -1.0, 0.0, 2.0, 0.0, 0.0);
    let e = (li * c * li.transpose()).symmetric_eigen();
    let a = li.transpose() * e.eigenvectors.column(e.eigenvalues.imax());
    let b = t * a;
    let a = if a[0] < 0.0 { [-a, -b] } else { [a, b] };
    let quad = Matrix2::new(a[0][0], 0.5 * a[0][1], 0.5 * a[0][1], a[0][2]);
    let mut centre = quad.try_inverse().ok_or_else(none)? * Vector2::new(a[1][0], a[1][1]) * -0.5;
    let scale = centre.dot(&(quad * centre)) - a[1][2];
    let root = |q: Matrix2<f64>| -> Option<Matrix2<f64>> {
        let e = q.symmetric_eigen();
        (e.eigenvalues.min() > 0.0).then(|| {
            e.eigenvectors
                * Matrix2::from_diagonal(&e.eigenvalues.map(f64::sqrt))
                * e.eigenvectors.transpose()
        })
    };
    if !(scale.is_finite() && scale != 0.0) {
        return Err(none());
    }
    let mut shape = root(quad / scale).ok_or_else(none)?;
    let distance = |c: &Vector2<f64>, a: &Matrix2<f64>, v: &Vector2<f64>| {
        let u = a * (v - c);
        (u.norm_squared() - 1.0) / (2.0 * (a * u).norm()).max(1e-300)
    };
    let sum = |c: &Vector2<f64>, a: &Matrix2<f64>| -> f64 {
        q.iter().map(|v| distance(c, a, v).powi(2)).sum()
    };
    let moved = |c: &Vector2<f64>, a: &Matrix2<f64>, d: &SVector<f64, 5>| {
        (
            c + Vector2::new(d[0], d[1]),
            a + Matrix2::new(d[2], d[3], d[3], d[4]),
        )
    };
    let mut best = sum(&centre, &shape);
    let mut damping = 1e-6;
    for _ in 0..60 {
        let mut a = SMatrix::<f64, 5, 5>::zeros();
        let mut b = SVector::<f64, 5>::zeros();
        for v in &q {
            let mut j = SVector::<f64, 5>::zeros();
            for k in 0..5 {
                let mut d = SVector::<f64, 5>::zeros();
                d[k] = 1e-6;
                let (c1, s1) = moved(&centre, &shape, &d);
                let (c0, s0) = moved(&centre, &shape, &-d);
                j[k] = (distance(&c1, &s1, v) - distance(&c0, &s0, v)) / 2e-6;
            }
            a += j * j.transpose();
            b -= j * distance(&centre, &shape, v);
        }
        let mut damped = a;
        for k in 0..5 {
            damped[(k, k)] *= 1.0 + damping;
        }
        let Some(step) = damped.try_inverse().map(|i| i * b) else {
            return Err(none());
        };
        let (c, s) = moved(&centre, &shape, &step);
        let now = sum(&c, &s);
        if now <= best {
            (centre, shape, best) = (c, s, now);
            damping *= 0.1;
            if step.amax() < 1e-13 {
                break;
            }
        } else {
            damping *= 10.0;
            if damping > 1e6 || step.amax() < 1e-13 {
                break;
            }
        }
    }
    let e = shape.symmetric_eigen();
    let (small, large) = if e.eigenvalues[0] < e.eigenvalues[1] {
        (0, 1)
    } else {
        (1, 0)
    };
    let semi_major = s / e.eigenvalues[small];
    let semi_minor = s / e.eigenvalues[large];
    if !(semi_minor > 0.0 && semi_major.is_finite() && semi_major < 1e4 * s) {
        return Err(none());
    }
    let axis = e.eigenvectors.column(small);
    let mut angle = axis[1].atan2(axis[0]);
    if angle <= -std::f64::consts::FRAC_PI_2 {
        angle += std::f64::consts::PI;
    } else if angle > std::f64::consts::FRAC_PI_2 {
        angle -= std::f64::consts::PI;
    }
    Ok(PlaneEllipse {
        centre: [m[0] + s * centre.x, m[1] + s * centre.y],
        semi_major,
        semi_minor,
        angle,
        rms: s * (best / n).sqrt(),
        max: s * q
            .iter()
            .map(|v| distance(&centre, &shape, v).abs())
            .fold(0.0, f64::max),
    })
}

/// The ellipse through positions found on its edge: mapped first, then
/// fitted on the plane.
pub fn ellipse_of_points(m: &MappingValue, x: &[f64]) -> Result<PlaneEllipse, Refusal> {
    fit_ellipse(&mapped(m, x)?)
}

// ---------------------------------------------------------------- regions

/// The boundary of the pixels of one region: edges between pixel corners,
/// the region on a fixed side, holes the other way round.
#[derive(Clone, Debug, Default)]
pub struct Boundary {
    pub pixels: u64,
    edges: Vec<[[f64; 2]; 2]>,
}

/// The boundaries of every label of an image (0 is background). For a mask
/// every pixel above zero is region 1.
pub fn boundaries(image: &Image, mask: bool) -> Result<BTreeMap<i64, Boundary>, NodeError> {
    let ok = match image.format() {
        PixelFormat::Gray8 | PixelFormat::Gray16 | PixelFormat::Gray32S => true,
        PixelFormat::Gray32F => mask,
        _ => false,
    };
    if !ok {
        return Err(NodeError::invalid_input(format!(
            "a {:?} image is not a {}",
            image.format(),
            if mask { "mask" } else { "label map" }
        ))
        .with_code("unsupported-pixel-format"));
    }
    let (w, h) = (image.width(), image.height());
    let label = |x: i64, y: i64| -> i64 {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return 0;
        };
        let v = image.scalar_at(x, y).unwrap_or(0.0);
        if mask { i64::from(v > 0.0) } else { v as i64 }
    };
    let corner = |x: i64, y: i64| {
        let (a, b) = image.spatial().pixel_to_frame(x as f64, y as f64);
        [a, b]
    };
    let mut out: BTreeMap<i64, Boundary> = BTreeMap::new();
    for y in 0..=i64::from(h) {
        for x in 0..=i64::from(w) {
            let here = label(x, y);
            let (left, above) = (label(x - 1, y), label(x, y - 1));
            if here != 0 {
                out.entry(here).or_default().pixels += 1;
            }
            // The region on the right hand of every edge (y down).
            if here != left {
                let (a, b) = (corner(x, y), corner(x, y + 1));
                if here != 0 {
                    out.entry(here).or_default().edges.push([b, a]);
                }
                if left != 0 {
                    out.entry(left).or_default().edges.push([a, b]);
                }
            }
            if here != above {
                let (a, b) = (corner(x, y), corner(x + 1, y));
                if here != 0 {
                    out.entry(here).or_default().edges.push([a, b]);
                }
                if above != 0 {
                    out.entry(above).or_default().edges.push([b, a]);
                }
            }
        }
    }
    Ok(out)
}

/// Area and centre of gravity on the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneRegion {
    pub area: f64,
    pub centre: [f64; 2],
    /// Of the rectangle around it along the plane's axes.
    pub low: [f64; 2],
    pub high: [f64; 2],
    /// Second central moments over the area: xx, xy, yy.
    pub moments: [f64; 3],
}

impl PlaneRegion {
    /// The direction of its longest extent, in (−90°, 90°]; none for a
    /// region without one, such as a disc or a square.
    pub fn orientation(&self) -> Option<f64> {
        let [a, b, c] = self.moments;
        let apart = (a - c).hypot(2.0 * b);
        (apart > 1e-3 * (a + c)).then(|| 0.5 * (2.0 * b).atan2(a - c))
    }
}

impl Boundary {
    /// The corners, to check against the calibrated region.
    pub fn corners(&self) -> Vec<[f64; 2]> {
        self.edges.iter().map(|e| e[0]).collect()
    }

    /// The centre of gravity in the image.
    pub fn centre(&self) -> [f64; 2] {
        let Some(first) = self.edges.first() else {
            return [f64::NAN; 2];
        };
        let o = first[0];
        let (mut twice, mut s) = (0.0, [0.0; 2]);
        for [a, b] in &self.edges {
            let (p, q) = (minus(*a, o), minus(*b, o));
            let c = p[0] * q[1] - p[1] * q[0];
            twice += c;
            for k in 0..2 {
                s[k] += (p[k] + q[k]) * c;
            }
        }
        [0, 1].map(|k| o[k] + s[k] / (3.0 * twice))
    }

    /// The length of the boundary in pixels, along the pixels' sides.
    pub fn sides(&self) -> usize {
        self.edges.len()
    }

    /// The exact sum of the areas of the mapped pixels, by Green's theorem
    /// over the boundary: pixels of different size on the plane count as
    /// what they are. A mapped pixel side is taken as straight; under a
    /// lens it bends by less than a thousandth of a pixel.
    pub fn on_plane(&self, m: &MappingValue) -> Result<PlaneRegion, Refusal> {
        let Some(first) = self.edges.first() else {
            return Err(Refusal::missing("the region"));
        };
        let o = m.0.map(first[0])?;
        let (mut twice, mut sx, mut sy) = (0.0, 0.0, 0.0);
        let mut second = [0.0; 3];
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for [a, b] in &self.edges {
            let (p, q) = (m.0.map(*a)?, m.0.map(*b)?);
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
            let (p, q) = (minus(p, o), minus(q, o));
            let c = p[0] * q[1] - p[1] * q[0];
            twice += c;
            sx += (p[0] + q[0]) * c;
            sy += (p[1] + q[1]) * c;
            second[0] += (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) * c;
            second[1] += (2.0 * (p[0] * p[1] + q[0] * q[1]) + p[0] * q[1] + q[0] * p[1]) * c;
            second[2] += (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) * c;
        }
        if twice == 0.0 || !twice.is_finite() {
            return Err(Refusal::geometry("the region has no area on the plane"));
        }
        let (cx, cy) = (sx / (3.0 * twice), sy / (3.0 * twice));
        Ok(PlaneRegion {
            area: 0.5 * twice.abs(),
            centre: [o[0] + cx, o[1] + cy],
            low,
            high,
            moments: [
                second[0] / (6.0 * twice) - cx * cx,
                second[1] / (12.0 * twice) - cx * cy,
                second[2] / (6.0 * twice) - cy * cy,
            ],
        })
    }

    /// The length on the plane of the line through the middles of the
    /// pixels' sides, holes included. It cuts every corner, so that a slanted edge is
    /// at most 8 % too long (an edge along the pixels' sides: 41 %).
    pub fn perimeter(&self, m: &MappingValue) -> Result<f64, Refusal> {
        let mut middles = Vec::with_capacity(self.edges.len());
        let mut starts = BTreeMap::new();
        for (i, [a, b]) in self.edges.iter().enumerate() {
            middles.push(m.0.map([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])])?);
            starts.insert(a.map(f64::to_bits), i);
        }
        // Where two pixels touch at a corner two sides start there; both
        // are as far from the one that ends there.
        let mut sum = 0.0;
        for (i, e) in self.edges.iter().enumerate() {
            if let Some(next) = starts.get(&e[1].map(f64::to_bits)) {
                let d = minus(middles[i], middles[*next]);
                sum += d[0].hypot(d[1]);
            }
        }
        Ok(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calibration::Calibration;
    use crate::planar::{PlanarModel, PlanarOptions, calibrate};
    use crate::record::Grid;
    use ov_core::PlaneMapping;

    const H: [f64; 9] = [9.0, 0.6, 200.0, -0.4, 9.5, 150.0, 4e-4, -3e-4, 1.0];

    /// A calibration from a noisy board; `σ` px on every coordinate.
    fn calibrated(noise: f64, seed: u64) -> Calibration {
        use crate::observation::Observation;
        use crate::target::{Target, TargetKind};
        let t = Target::grid("b", TargetKind::Checkerboard, 9, 7, Length::mm(10.0)).unwrap();
        let mut r = Random::new(seed);
        let seen: Vec<_> = t
            .points
            .xy
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let q = crate::calibration::through(&H, *p).unwrap();
                (
                    i as i64,
                    [q[0] + noise * r.normal(), q[1] + noise * r.normal()],
                )
            })
            .collect();
        let o = Observation::found(&t, "image", [1280, 960], &seen).unwrap();
        let options = PlanarOptions {
            model: PlanarModel::Projective,
            ..PlanarOptions::default()
        };
        calibrate(&[o], &options, &CancellationToken::new())
            .unwrap()
            .calibration
    }

    fn see(p: [f64; 2]) -> [f64; 2] {
        crate::calibration::through(&H, p).unwrap()
    }

    fn how<'a>(
        m: &'a MappingValue,
        others: &'a [Contribution],
        cancel: &'a CancellationToken,
    ) -> Measuring<'a> {
        Measuring {
            mapping: m,
            measurand: "width".into(),
            method: "point to point".into(),
            extrapolate: false,
            propagation: Propagation::Linear,
            trials: 20_000,
            seed: 11,
            coverage_factor: 2.0,
            others,
            closed: false,
            cancel,
        }
    }

    #[test]
    fn an_ellipse_is_found_from_a_part_of_it_and_as_a_circle() {
        let on = |a: f64, b: f64, angle: f64, share: f64| -> Vec<[f64; 2]> {
            (0..60)
                .map(|i| {
                    let (s, c) = (std::f64::consts::TAU * share * f64::from(i) / 60.0).sin_cos();
                    let (u, v) = (a * c, b * s);
                    let (s, c) = angle.sin_cos();
                    [100.0 + u * c - v * s, -40.0 + u * s + v * c]
                })
                .collect()
        };
        for (a, b, angle, share) in [
            (12.0, 5.0, 0.4, 1.0),
            (12.0, 5.0, -1.2, 0.55),
            (9.0, 8.999, 0.0, 1.0),
        ] {
            let e = fit_ellipse(&on(a, b, angle, share)).unwrap();
            assert!((e.semi_major - a).abs() < 1e-5, "{e:?}");
            assert!((e.semi_minor - b).abs() < 1e-5, "{e:?}");
            assert!((e.centre[0] - 100.0).hypot(e.centre[1] + 40.0) < 1e-5);
            if a - b > 1.0 {
                assert!((e.angle - angle).abs() < 1e-5, "{e:?}");
            }
        }
        // Noise averages out without a bias.
        let mut r = Random::new(3);
        let mut mean = 0.0;
        for _ in 0..200 {
            let mut p = on(12.0, 5.0, 0.4, 1.0);
            for q in &mut p {
                *q = [q[0] + 0.05 * r.normal(), q[1] + 0.05 * r.normal()];
            }
            mean += fit_ellipse(&p).unwrap().semi_minor / 200.0;
        }
        assert!((mean - 5.0).abs() < 3e-3, "{mean}");
        let line: Vec<_> = (0..9).map(|i| [f64::from(i), 2.0 * f64::from(i)]).collect();
        assert!(fit_ellipse(&line).is_err());
    }

    #[test]
    fn a_region_has_a_perimeter_and_a_direction_on_the_plane() {
        let (w, h) = (200u32, 160u32);
        let (sin, cos) = 0.5f64.sin_cos();
        let data: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (f64::from(x) - 99.5, f64::from(y) - 79.5)))
            .map(|(x, y)| {
                let (u, v) = (x * cos + y * sin, -x * sin + y * cos);
                u8::from(u.abs() < 70.0 && v.abs() < 15.0)
            })
            .collect();
        let image = Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap();
        let all = boundaries(&image, true).unwrap();
        let m = MappingValue::new(
            ov_core::MatrixMapping::new(
                ov_core::MappingInfo::new("image", "plane", ov_core::MappingClass::Similarity),
                [0.1, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 1.0],
            )
            .unwrap(),
        );
        let r = all[&1].on_plane(&m).unwrap();
        assert!((r.orientation().unwrap() - 0.5).abs() < 0.005, "{r:?}");
        let p = all[&1].perimeter(&m).unwrap();
        assert!(p > 34.0 && p < 34.0 * 1.085, "{p}");
    }

    #[test]
    fn lengths_angles_and_areas_are_those_of_the_plane() {
        let m = calibrated(0.0, 1).mapping().unwrap().into_mapping();
        let at = |p: &[[f64; 2]]| -> Vec<f64> { p.iter().flat_map(|p| see(*p)).collect() };
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} {b}");
        near(
            distance(&m, &at(&[[10.0, 10.0], [40.0, 50.0]])).unwrap(),
            50.0,
        );
        near(
            point_line(&m, &at(&[[10.0, 15.0], [0.0, 0.0], [70.0, 0.0]])).unwrap(),
            15.0,
        );
        near(
            gap(
                &m,
                &at(&[[5.0, 5.0], [60.0, 5.0], [55.0, 17.5], [3.0, 17.5]]),
            )
            .unwrap(),
            12.5,
        );
        near(
            angle(
                &m,
                &at(&[[0.0, 0.0], [10.0, 0.0], [20.0, 20.0], [30.0, 30.0]]),
            )
            .unwrap(),
            std::f64::consts::FRAC_PI_4,
        );
        let l = at(&[
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 10.0],
            [10.0, 10.0],
            [10.0, 30.0],
            [0.0, 30.0],
        ]);
        near(polygon_area(&m, &l).unwrap(), 500.0);
        near(path(&m, &l, true).unwrap(), 120.0);
        near(path(&m, &l, false).unwrap(), 90.0);
        // A circle of 24 mm: its image is an ellipse.
        let edge: Vec<f64> = (0..40)
            .flat_map(|i| {
                let (s, c) = (f64::from(i) * 0.157).sin_cos();
                see([30.0 + 12.0 * c, 25.0 + 12.0 * s])
            })
            .collect();
        let c = circle_of_points(&m, &edge).unwrap();
        near(c.radius, 12.0);
        near(c.centre[0], 30.0);
        let e = fit_circle(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).unwrap_err();
        assert!(e.reason.starts_with("degenerate-geometry"));
    }

    #[test]
    fn linear_and_random_propagation_agree_with_the_truth() {
        // The spread of measured lengths over many calibrations with
        // measurement noise is what one measurement states.
        let none = CancellationToken::new();
        let ends = [[10.0, 20.0], [70.0, 40.0]];
        let x: Vec<f64> = ends.iter().flat_map(|p| see(*p)).collect();
        let mut random = Random::new(99);
        let lengths: Vec<f64> = (0..400)
            .map(|seed| {
                let m = calibrated(0.2, seed).mapping().unwrap().into_mapping();
                let noisy: Vec<f64> = x.iter().map(|v| v + 0.15 * random.normal()).collect();
                distance(&m, &noisy).unwrap()
            })
            .collect();
        let mean = lengths.iter().sum::<f64>() / 400.0;
        let true_sd = (lengths.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / 399.0).sqrt();

        let m = calibrated(0.2, 7).mapping().unwrap().into_mapping();
        let inputs = Inputs {
            values: x.clone(),
            sigma: Some(0.15),
        };
        let mut h = how(&m, &[], &none);
        let linear = h.measure::<Length>(&inputs, &pairs(&x), &distance).unwrap();
        let u = linear.uncertainty.clone().unwrap().value;
        assert!((u / true_sd - 1.0).abs() < 0.2, "{u} {true_sd}");
        assert_eq!(linear.budget.len(), 2);
        assert_eq!(
            linear.not_evaluated,
            ["dimensions of the calibration target"]
        );
        assert_eq!(linear.expanded.as_ref().unwrap().value, 2.0 * u);
        linear.check().unwrap();
        h.propagation = Propagation::MonteCarlo;
        let mc = h.measure::<Length>(&inputs, &pairs(&x), &distance).unwrap();
        let v = mc.uncertainty.unwrap().value;
        assert!((v / u - 1.0).abs() < 0.03, "{u} {v}");
        let (lo, hi) = (mc.low.unwrap().value, mc.high.unwrap().value);
        assert!(((hi - lo) / (2.0 * 1.96 * u) - 1.0).abs() < 0.05);
        assert!(mc.method.contains("seed 11"));
    }

    #[test]
    fn near_zero_the_linear_rule_fails_and_the_random_one_does_not() {
        // The distance of two noisy copies of one position is not normal:
        // its mean is σ·√π, its smallest value zero.
        let none = CancellationToken::new();
        let m = calibrated(0.2, 7).mapping().unwrap().into_mapping();
        let p = see([30.0, 30.0]);
        let x = vec![p[0], p[1], p[0] + 1e-6, p[1]];
        let inputs = Inputs {
            values: x.clone(),
            sigma: Some(0.5),
        };
        let mut h = how(&m, &[], &none);
        h.propagation = Propagation::MonteCarlo;
        let r = h.measure::<Length>(&inputs, &pairs(&x), &distance).unwrap();
        assert!(r.low.unwrap().value > r.value.unwrap().value, "biased");
    }

    #[test]
    fn stated_sources_combine_as_declared() {
        let none = CancellationToken::new();
        let source = |standard: f64, group: &str| Contribution {
            source: "x".into(),
            evaluation: Evaluation::Assumed,
            distribution: Distribution::Rectangular,
            standard,
            unit: "mm".into(),
            sensitivity: 1.0,
            relative: false,
            amount: 0.0,
            group: group.into(),
            note: String::new(),
        };
        let mut c = calibrated(0.0, 1);
        c.covariance = None;
        c.parameters.clear();
        let m = c.mapping().unwrap().into_mapping();
        let x: Vec<f64> = [see([0.0, 10.0]), see([80.0, 10.0])].concat();
        let run = |others: &[Contribution], p: Propagation| {
            let mut h = how(&m, others, &none);
            h.propagation = p;
            let i = Inputs {
                values: x.clone(),
                sigma: None,
            };
            let r = h.measure::<Length>(&i, &pairs(&x), &distance).unwrap();
            assert_eq!(r.not_evaluated.len(), 3, "all are unknown, not zero");
            r.uncertainty.map(|u| u.value)
        };
        assert_eq!(run(&[], Propagation::Linear), None);
        for p in [Propagation::Linear, Propagation::MonteCarlo] {
            let near = |a: Option<f64>, b: f64| {
                let a = a.unwrap();
                assert!((a / b - 1.0).abs() < 0.03, "{p:?} {a} {b}");
            };
            near(run(&[source(3.0, ""), source(4.0, "")], p), 5.0);
            near(run(&[source(3.0, "t"), source(4.0, "t")], p), 7.0);
            let share = Contribution {
                relative: true,
                ..source(0.01, "")
            };
            near(run(&[share], p), 0.8);
        }
    }

    #[test]
    fn what_cannot_be_measured_has_a_reason_and_no_number() {
        let none = CancellationToken::new();
        let c = calibrated(0.0, 1);
        let m = c.mapping().unwrap().into_mapping();
        let x: Vec<f64> = vec![20.0, 20.0, 400.0, 300.0];
        let i = Inputs {
            values: x.clone(),
            sigma: None,
        };
        let mut h = how(&m, &[], &none);
        let r = h.measure::<Length>(&i, &pairs(&x), &distance).unwrap();
        assert_eq!(r.status, ResultStatus::Outside);
        assert!(r.value.is_none() && r.reason.starts_with("outside-calibration"));
        r.check().unwrap();
        h.extrapolate = true;
        let r = h.measure::<Length>(&i, &pairs(&x), &distance).unwrap();
        assert!(r.extrapolated && r.value.is_some() && r.reason.contains("extrapolated"));
        // A lens alone has no millimetres.
        let mut lens = crate::calibration::tests::sample();
        lens.homography = None;
        lens.plane = String::new();
        let u = lens.undistortion().unwrap().into_mapping();
        let h = how(&u, &[], &none);
        let r = h.measure::<Length>(&i, &pairs(&x), &distance).unwrap();
        assert!(r.status == ResultStatus::Invalid && r.reason.starts_with("not-physical"));
    }

    fn mask(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Image {
        let data = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y));
        Image::from_vec(w, h, PixelFormat::Gray8, data.collect()).unwrap()
    }

    #[test]
    fn a_region_has_the_sum_of_its_mapped_pixels() {
        let m = calibrated(0.0, 1).mapping().unwrap().into_mapping();
        // A ring with a notch: concave, with a hole, touching diagonally.
        let i = mask(400, 400, |x, y| {
            let d = (f64::from(x) - 320.0).hypot(f64::from(y) - 300.0);
            u8::from((d < 60.0 && d > 22.0 && !(x > 320 && y == 300)) || (x, y) == (390, 390))
        });
        let b = &boundaries(&i, true).unwrap()[&1];
        let got = b.on_plane(&m).unwrap();
        let (mut area, mut cx) = (0.0, 0.0);
        let mut n = 0;
        for y in 0..400 {
            for x in 0..400 {
                if i.scalar_at(x, y) == Some(1.0) {
                    let (x, y) = (f64::from(x), f64::from(y));
                    let cell = [x, y, x + 1.0, y, x + 1.0, y + 1.0, x, y + 1.0];
                    let a = polygon_area(&m, &cell).unwrap();
                    area += a;
                    cx += a * m.0.map([x + 0.5, y + 0.5]).unwrap()[0];
                    n += 1;
                }
            }
        }
        assert_eq!(b.pixels, n);
        assert!((got.area / area - 1.0).abs() < 1e-9, "{} {area}", got.area);
        assert!((got.centre[0] - cx / area).abs() < 1e-5);
        // One global scale would be wrong by percents.
        let j = m.0.jacobian([640.0, 480.0]).unwrap();
        let global = (j[0][0] * j[1][1] - j[0][1] * j[1][0]) * n as f64;
        assert!((global / area - 1.0).abs() > 0.01);
    }

    #[test]
    fn labels_are_measured_apart_and_thin_ones_have_an_area() {
        let m = calibrated(0.0, 1).mapping().unwrap().into_mapping();
        let i = mask(400, 400, |x, y| match (x, y) {
            (250..300, 200) => 7,
            (250..300, 201..210) => 9,
            _ => 0,
        });
        let b = boundaries(&i, false).unwrap();
        assert_eq!(b.keys().copied().collect::<Vec<_>>(), [7, 9]);
        assert_eq!((b[&7].pixels, b[&7].sides()), (50, 102));
        let thin = b[&7].on_plane(&m).unwrap().area;
        let j = m.0.jacobian([275.0, 200.5]).unwrap();
        let want = 50.0 * (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs();
        assert!((thin / want - 1.0).abs() < 1e-3);
        assert!(
            boundaries(&i, false).unwrap()[&9]
                .on_plane(&m)
                .unwrap()
                .area
                > 8.0 * thin
        );
        assert!(Boundary::default().on_plane(&m).is_err());
    }

    #[test]
    fn a_perturbed_calibration_keeps_the_correlation() {
        let c = calibrated(0.3, 5);
        let m = c.mapping().unwrap();
        let n = m.sources().unwrap();
        assert_eq!(n, 8, "a homography has eight parameters, not nine");
        assert!(m.perturbed(&vec![0.0; n + 1]).is_none());
        let same = m.perturbed(&vec![0.0; n]).unwrap();
        let p = [500.0, 400.0];
        let (a, b) = (m.map(p).unwrap(), same.0.map(p).unwrap());
        assert!((a[0] - b[0]).abs() < 1e-12);
        let mut without = c.clone();
        without.covariance = None;
        without.parameters.clear();
        assert!(without.mapping().unwrap().sources().is_none());
        let exact = Calibration {
            covariance: Some(Grid {
                rows: 0,
                columns: 0,
                values: vec![],
            }),
            parameters: vec![],
            ..c
        };
        assert!(
            exact.mapping().unwrap().sources().is_none(),
            "names missing"
        );
    }
}
