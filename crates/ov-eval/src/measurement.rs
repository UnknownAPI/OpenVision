//! Studies of a measurement system: how far it is off, how much it
//! scatters, on what that depends, and whether its decisions hold.
//!
//! The numbers follow the analysis of variance as published in text books;
//! nothing here claims that a study was planned or carried out as a
//! standard or a customer requires.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::Registry;
use ov_core::data::{
    Analysis, DataError, FieldValue, MeasurementKind, MeasurementRecord, Parameters,
};
use ov_data::{Dataset, Result, Watch, error};
use ov_metrics::conformity::{
    ConformityCase, ConformityDecision, ConformityReport, conformity_report,
};
use ov_metrics::measurement::{
    GaugeOptions, GaugeReading, GaugeStudy, LinearityStudy, MeasurementErrorReport,
    NormalisedErrors, ReferencedReading, StabilityStudy, StatedReading, TimedReading,
    crossed_gauge_study, linearity_study, measurement_errors, nested_gauge_study,
    normalised_errors, single_operator_gauge_study, stability_study,
};
use ov_metrics::statistics::{
    LinearFit, OneWayAnova, Summary, linear_fit, one_way_anova, summarise,
};
use ov_metrics::{Metric, MetricsError};
use serde::{Deserialize, Serialize};

use crate::evidence::MeasurementEvidence;
use crate::study::Study;

/// The coverage factor of an expanded uncertainty.
const COVERAGE: f64 = 2.0;

/// Which metadata fields of the samples say how a reading was taken.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeasurementFields {
    /// The physical part; the group of the sample when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub operator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub station: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub trial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// Further fields the error may depend on, and values the study read
    /// from the workflow: position, orientation, declared height …
    pub conditions: BTreeSet<String>,
}

/// Who or what is compared in a gauge study.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GaugeFactor {
    #[default]
    Operator,
    Camera,
    Station,
}

/// How the study was laid out. It is said, not guessed: a nested study
/// evaluated as a crossed one gives wrong numbers.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GaugeLayout {
    /// Everybody measured every part.
    #[default]
    Crossed,
    /// Everybody measured other parts.
    Nested,
    /// One operator, camera or station: repeatability alone.
    Single,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GaugeRequest {
    pub factor: GaugeFactor,
    pub layout: GaugeLayout,
    /// The width of the tolerance is taken from the records when it is not
    /// given here.
    pub options: GaugeOptions,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyzerCall {
    pub analyzer: String,
    #[serde(default)]
    pub parameters: Parameters,
}

/// What is to be found out.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeasurementAnalysis {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub gauge: Option<GaugeRequest>,
    /// Whether the bias depends on the value measured.
    pub linearity: bool,
    /// Whether readings of a part drift with time.
    pub stability: bool,
    pub confidence: f64,
    /// Study analyses that extensions contribute.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<AnalyzerCall>>", optional))]
    pub contributed: Vec<AnalyzerCall>,
}

impl Default for MeasurementAnalysis {
    fn default() -> Self {
        Self {
            gauge: None,
            linearity: true,
            stability: true,
            confidence: 0.95,
            contributed: Vec::new(),
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementRequest {
    /// The class of the references and what is measured.
    pub class: String,
    pub quantity: String,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub fields: MeasurementFields,
    #[serde(default)]
    pub analysis: MeasurementAnalysis,
}

/// Readings of one quantity in one unit.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementTable {
    pub quantity: String,
    pub unit: String,
    /// Where the references come from.
    #[serde(default)]
    pub references: BTreeSet<MeasurementSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upper: Option<f64>,
    pub records: Vec<MeasurementRecord>,
}

/// [`MeasurementKind`] with an order, for sets.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementSource {
    /// Measured with an instrument independent of the images.
    Independent,
    /// Known because the data was computed.
    Synthetic,
    /// A person's estimate.
    Estimate,
}

pub(crate) fn source_of(kind: MeasurementKind) -> Option<MeasurementSource> {
    match kind {
        MeasurementKind::IndependentReference => Some(MeasurementSource::Independent),
        MeasurementKind::Synthetic => Some(MeasurementSource::Synthetic),
        MeasurementKind::HumanEstimate => Some(MeasurementSource::Estimate),
        // What is asked for and what a workflow says are no values of the
        // part.
        MeasurementKind::Specification
        | MeasurementKind::NominalDesign
        | MeasurementKind::WorkflowMeasurement => None,
    }
}

/// An analysis, or why the data do not allow it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evaluated<T> {
    Done(T),
    Refused { code: String, message: String },
}

impl<T> Evaluated<T> {
    fn of(made: std::result::Result<T, MetricsError>) -> Self {
        match made {
            Ok(t) => Self::Done(t),
            Err(e) => Self::Refused {
                code: e.code().into(),
                message: e.to_string(),
            },
        }
    }

    pub fn done(&self) -> Option<&T> {
        match self {
            Self::Done(t) => Some(t),
            Self::Refused { .. } => None,
        }
    }
}

/// Whether the error goes along with a condition. Going along is no proof
/// of being the cause.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConditionEffect {
    /// Of a number: the line `error = intercept + slope · value`.
    Number { fit: LinearFit },
    /// Of a name: the errors by value.
    Choice {
        groups: BTreeMap<String, Summary>,
        anova: OneWayAnova,
    },
}

/// The uncertainty that was stated beside the scatter that was seen. They
/// are different things: neither replaces the other.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UncertaintyComparison {
    /// Mean standard uncertainty stated with the readings.
    pub stated: Metric,
    /// Pooled standard deviation of repeated readings of a part.
    pub repeatability: Metric,
    /// Errors over the expanded uncertainty (factor 2) of reading and
    /// reference.
    pub normalised: Evaluated<NormalisedErrors>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MeasurementReport {
    pub quantity: String,
    pub unit: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub readings: u64,
    /// Records of runs that gave no measurement. They are in no number
    /// below.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub missing: u64,
    /// Different physical parts. Repeats of one are never parts.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub parts: u64,
    pub references: BTreeSet<MeasurementSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upper: Option<f64>,
    /// Against the references, all together and by part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub errors: Option<Evaluated<MeasurementErrorReport>>,
    pub conditions: BTreeMap<String, Evaluated<ConditionEffect>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub gauge: Option<Evaluated<GaugeStudy>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub linearity: Option<Evaluated<LinearityStudy>>,
    /// By part; the time is in days since 1970.
    pub stability: BTreeMap<String, Evaluated<StabilityStudy>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub uncertainty: Option<UncertaintyComparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub conformity: Option<ConformityReport>,
    /// What extensions found, by analyzer.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub contributed: BTreeMap<String, Analysis>,
    pub notes: Vec<String>,
    /// The readings themselves, so that every plot can be drawn.
    pub records: Vec<MeasurementRecord>,
}

impl Study {
    /// The readings of a quantity as a table, with how each was taken.
    pub fn measurements(
        &self,
        dataset: &Dataset,
        request: &MeasurementRequest,
        watch: &Watch<'_>,
    ) -> Result<MeasurementTable> {
        let snapshot = self.snapshot(dataset)?;
        let header = snapshot.header();
        let fields = &request.fields;
        let readings = self.results()?;
        let named = [
            &fields.part,
            &fields.operator,
            &fields.camera,
            &fields.station,
            &fields.trial,
            &fields.time,
        ];
        for id in named.into_iter().flatten() {
            if header.field(id).is_none() {
                return error(
                    "unknown-field",
                    format!("the dataset has no metadata field `{id}`"),
                );
            }
        }
        let mut table = MeasurementTable {
            quantity: request.quantity.clone(),
            ..MeasurementTable::default()
        };
        let evidence: Vec<_> = self
            .evidence()?
            .into_iter()
            .filter(|e| e.level == request.level)
            .collect();
        let total = evidence.len() as u64;
        for (i, e) in evidence.into_iter().enumerate() {
            watch.step(i as u64, total)?;
            let wanted = |m: &&MeasurementEvidence| {
                m.class == request.class && m.quantity == request.quantity
            };
            let Some(m) = e.measurements.iter().find(wanted) else {
                continue;
            };
            if table.records.is_empty() {
                table.unit.clone_from(&m.unit);
                (table.lower, table.upper) = (m.lower, m.upper);
            } else if table.unit != m.unit {
                return error(
                    "mixed-units",
                    format!(
                        "references of `{}` are in {} and in {}; record them in one unit",
                        request.quantity, table.unit, m.unit
                    ),
                );
            } else if (table.lower, table.upper) != (m.lower, m.upper) {
                return error(
                    "mixed-tolerances",
                    format!(
                        "references of `{}` have different limits; study them apart",
                        request.quantity
                    ),
                );
            }
            table
                .references
                .extend(m.reference.and_then(|_| source_of(m.kind)));
            let sample = snapshot.get(&e.sample)?;
            let text = |field: &Option<String>| {
                let value = sample.metadata.get(field.as_ref()?)?;
                (!value.is_unknown()).then(|| value.to_string())
            };
            let part = match &fields.part {
                Some(_) => text(&fields.part),
                None => sample.group.clone(),
            };
            let said = readings.get(&(e.sample.clone(), e.level));
            let mut conditions = BTreeMap::new();
            for id in &fields.conditions {
                let value = sample
                    .metadata
                    .get(id)
                    .or_else(|| said.and_then(|r| r.values.get(id)));
                if let Some(v) = value {
                    conditions.insert(id.clone(), v.clone());
                }
            }
            table.records.push(MeasurementRecord {
                // Nothing says that it was measured before.
                part: part.unwrap_or_else(|| e.sample.to_string()),
                operator: text(&fields.operator),
                camera: text(&fields.camera),
                station: text(&fields.station),
                trial: text(&fields.trial)
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(1),
                time: text(&fields.time),
                measured: m.measured,
                uncertainty: m.uncertainty,
                reference: m.reference,
                reference_uncertainty: m.reference_uncertainty,
                decision: m.decision.map(|d| decision_name(d).to_owned()),
                conditions,
                sample: Some(e.sample),
            });
        }
        if table.records.is_empty() {
            return error(
                "no-readings",
                format!(
                    "no sample of the study has a reference of `{}` with class `{}`",
                    request.quantity, request.class
                ),
            );
        }
        Ok(table)
    }

    /// Reads the table and analyses it.
    pub fn measurement_report(
        &self,
        dataset: &Dataset,
        request: &MeasurementRequest,
        watch: &Watch<'_>,
    ) -> Result<MeasurementReport> {
        let table = self.measurements(dataset, request, watch)?;
        analyse_measurements(table, &request.analysis, dataset.registry())
    }
}

fn decision_name(d: ConformityDecision) -> &'static str {
    match d {
        ConformityDecision::Pass => "conforming",
        ConformityDecision::Fail => "nonconforming",
        ConformityDecision::Indeterminate => "indeterminate",
        ConformityDecision::Invalid => "invalid",
    }
}

/// Days since 1970 of a date or a time in RFC 3339.
fn days(text: &str) -> Option<f64> {
    if !ov_core::data::valid_timestamp(text) {
        return None;
    }
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<f64>().ok();
    let (y, m, d) = (number(0, 4)? as i64, number(5, 7)? as i64, number(8, 10)?);
    // Days before a month of a year that begins in March (Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * ((m + 9) % 12) + 2) / 5;
    let whole = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let mut seconds = 0.0;
    if text.len() > 10 {
        let rest = &text[17..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        seconds =
            number(11, 13)? * 3600.0 + number(14, 16)? * 60.0 + rest[..end].parse::<f64>().ok()?;
        let zone = &rest[end..];
        if let Some(sign) = match zone.as_bytes().first() {
            Some(b'+') => Some(1.0),
            Some(b'-') => Some(-1.0),
            _ => None,
        } {
            let hours: f64 = zone.get(1..3)?.parse().ok()?;
            let minutes: f64 = zone.get(4..6)?.parse().ok()?;
            seconds -= sign * (hours * 3600.0 + minutes * 60.0);
        }
    }
    Some(whole as f64 + d - 1.0 + seconds / 86_400.0)
}

/// Analyses readings, wherever they come from: a study, or a table
/// measured without images.
pub fn analyse_measurements(
    table: MeasurementTable,
    analysis: &MeasurementAnalysis,
    registry: &Registry,
) -> Result<MeasurementReport> {
    let MeasurementTable {
        quantity,
        unit,
        references,
        lower,
        upper,
        records,
    } = table;
    if !(analysis.confidence > 0.0 && analysis.confidence < 1.0) {
        return error("invalid-option", "the confidence level is between 0 and 1");
    }
    let finite = |v: &Option<f64>| v.is_none_or(f64::is_finite);
    if !records.iter().all(|r| {
        [
            r.measured,
            r.uncertainty,
            r.reference,
            r.reference_uncertainty,
        ]
        .iter()
        .all(finite)
    }) {
        return error("not-finite", "a reading is not a finite number");
    }
    let parts: BTreeSet<&str> = records.iter().map(|r| r.part.as_str()).collect();
    let read: Vec<(&MeasurementRecord, f64)> = records
        .iter()
        .filter_map(|r| Some((r, r.measured?)))
        .collect();
    let compared: Vec<(&MeasurementRecord, f64, f64)> = read
        .iter()
        .filter_map(|(r, m)| Some((*r, *m, r.reference?)))
        .collect();
    let mut notes = Vec::new();
    if references.contains(&MeasurementSource::Synthetic) {
        notes.push(
            "The references are synthetic: they show how the analysis and the workflow work, not \
             how well a real system measures."
                .into(),
        );
    }
    if references.contains(&MeasurementSource::Estimate) {
        notes.push(
            "Some references are estimates of people, not measurements with an instrument.".into(),
        );
    }
    if compared.is_empty() {
        notes.push("Without reference values only the scatter can be judged, not the bias.".into());
    }
    if parts.len() < read.len() {
        notes.push(format!(
            "{} readings are of {} parts: repeats of a part are not independent samples of the \
             production.",
            read.len(),
            parts.len()
        ));
    }
    let width = lower.zip(upper).map(|(a, b)| b - a);
    let referenced: Vec<ReferencedReading> = compared
        .iter()
        .map(|(r, measured, reference)| ReferencedReading {
            measured: *measured,
            reference: *reference,
            group: Some(r.part.clone()),
        })
        .collect();
    let mut report = MeasurementReport {
        readings: read.len() as u64,
        missing: (records.len() - read.len()) as u64,
        parts: parts.len() as u64,
        errors: (!referenced.is_empty())
            .then(|| Evaluated::of(measurement_errors(&referenced, analysis.confidence))),
        conditions: conditions(&compared),
        gauge: analysis
            .gauge
            .as_ref()
            .map(|g| gauge(&read, g, width))
            .transpose()?,
        linearity: (analysis.linearity && !referenced.is_empty())
            .then(|| Evaluated::of(linearity_study(&referenced, analysis.confidence))),
        stability: if analysis.stability {
            stability(&read)
        } else {
            BTreeMap::new()
        },
        uncertainty: uncertainty(&read, &compared),
        conformity: conformity(&records, lower, upper),
        contributed: BTreeMap::new(),
        quantity,
        unit,
        references,
        lower,
        upper,
        notes,
        records: Vec::new(),
    };
    for call in &analysis.contributed {
        let analyzer = registry.data().find("study_analyzer", &call.analyzer)?;
        report.contributed.insert(
            call.analyzer.clone(),
            analyzer.study_records(&records, &call.parameters)?,
        );
    }
    report.records = records;
    Ok(report)
}

fn conditions(
    compared: &[(&MeasurementRecord, f64, f64)],
) -> BTreeMap<String, Evaluated<ConditionEffect>> {
    let mut out = BTreeMap::new();
    let names: BTreeSet<&String> = compared
        .iter()
        .flat_map(|(r, ..)| r.conditions.keys())
        .collect();
    let mut choices: BTreeMap<String, BTreeMap<String, Vec<f64>>> = BTreeMap::new();
    for name in names {
        let known: Vec<(&FieldValue, f64)> = compared
            .iter()
            .filter_map(|(r, m, reference)| Some((r.conditions.get(name)?, m - reference)))
            .filter(|(v, _)| !v.is_unknown())
            .collect();
        if known.iter().all(|(v, _)| v.as_f64().is_some()) {
            let x: Vec<f64> = known.iter().filter_map(|(v, _)| v.as_f64()).collect();
            let y: Vec<f64> = known.iter().map(|(_, e)| *e).collect();
            let fit = if x.is_empty() {
                Err(MetricsError::InvalidArgument {
                    message: "no value is known".into(),
                })
            } else {
                linear_fit(&x, &y)
            };
            out.insert(
                name.clone(),
                Evaluated::of(fit.map(|fit| ConditionEffect::Number { fit })),
            );
        } else {
            let groups = choices.entry(name.clone()).or_default();
            for (v, e) in known {
                groups.entry(v.to_string()).or_default().push(e);
            }
        }
    }
    type Pick = fn(&MeasurementRecord) -> &Option<String>;
    for (name, pick) in [
        ("operator", (|r| &r.operator) as Pick),
        ("camera", |r| &r.camera),
        ("station", |r| &r.station),
    ] {
        for (r, m, reference) in compared {
            if let Some(v) = pick(r) {
                let groups = choices.entry(name.into()).or_default();
                groups.entry(v.clone()).or_default().push(m - reference);
            }
        }
    }
    for (name, groups) in choices {
        let values: Vec<&Vec<f64>> = groups.values().collect();
        let made = one_way_anova(&values).and_then(|anova| {
            let groups = groups
                .iter()
                .map(|(k, v)| Ok((k.clone(), summarise(v)?)))
                .collect::<std::result::Result<_, MetricsError>>()?;
            Ok(ConditionEffect::Choice { groups, anova })
        });
        out.insert(name, Evaluated::of(made));
    }
    out
}

fn gauge(
    read: &[(&MeasurementRecord, f64)],
    request: &GaugeRequest,
    width: Option<f64>,
) -> Result<Evaluated<GaugeStudy>> {
    let who = |r: &MeasurementRecord| match request.factor {
        GaugeFactor::Operator => r.operator.clone(),
        GaugeFactor::Camera => r.camera.clone(),
        GaugeFactor::Station => r.station.clone(),
    };
    let mut readings = Vec::new();
    for (r, value) in read {
        let operator = match (who(r), request.layout) {
            (Some(name), _) => name,
            (None, GaugeLayout::Single) => "all".into(),
            (None, _) => {
                return Ok(Evaluated::Refused {
                    code: "missing-operator".into(),
                    message: format!(
                        "the reading of part `{}` does not say who or what took it",
                        r.part
                    ),
                });
            }
        };
        readings.push(GaugeReading {
            part: r.part.clone(),
            operator,
            value: *value,
        });
    }
    let mut options = request.options;
    options.tolerance = options.tolerance.or(width.filter(|w| *w > 0.0));
    Ok(Evaluated::of(match request.layout {
        GaugeLayout::Crossed => crossed_gauge_study(&readings, &options),
        GaugeLayout::Nested => nested_gauge_study(&readings, &options),
        GaugeLayout::Single => single_operator_gauge_study(&readings, &options),
    }))
}

fn stability(read: &[(&MeasurementRecord, f64)]) -> BTreeMap<String, Evaluated<StabilityStudy>> {
    let mut parts: BTreeMap<&str, Vec<TimedReading>> = BTreeMap::new();
    for (r, value) in read {
        if let Some(time) = r.time.as_deref().and_then(days) {
            let of = parts.entry(&r.part).or_default();
            of.push(TimedReading {
                time,
                value: *value,
            });
        }
    }
    parts
        .into_iter()
        .filter(|(_, v)| v.len() > 2)
        .map(|(part, v)| (part.to_owned(), Evaluated::of(stability_study(&v))))
        .collect()
}

fn uncertainty(
    read: &[(&MeasurementRecord, f64)],
    compared: &[(&MeasurementRecord, f64, f64)],
) -> Option<UncertaintyComparison> {
    let stated: Vec<f64> = read.iter().filter_map(|(r, _)| r.uncertainty).collect();
    if stated.is_empty() {
        return None;
    }
    let mut parts: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (r, value) in read {
        parts.entry(&r.part).or_default().push(*value);
    }
    let (mut squares, mut degrees) = (0.0, 0);
    for values in parts.values() {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        squares += values.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
        degrees += values.len() - 1;
    }
    let readings: Vec<StatedReading> = compared
        .iter()
        .filter_map(|(r, measured, reference)| {
            Some(StatedReading {
                measured: *measured,
                uncertainty: COVERAGE * r.uncertainty?,
                reference: *reference,
                reference_uncertainty: COVERAGE * r.reference_uncertainty.unwrap_or(0.0),
            })
        })
        .collect();
    Some(UncertaintyComparison {
        stated: Metric::Value(stated.iter().sum::<f64>() / stated.len() as f64),
        repeatability: if degrees == 0 {
            Metric::undefined(ov_metrics::reason::TOO_FEW_VALUES)
        } else {
            Metric::Value((squares / degrees as f64).sqrt())
        },
        normalised: Evaluated::of(normalised_errors(&readings)),
    })
}

fn conformity(
    records: &[MeasurementRecord],
    lower: Option<f64>,
    upper: Option<f64>,
) -> Option<ConformityReport> {
    let cases: Vec<ConformityCase> = records
        .iter()
        .filter_map(|r| {
            let decision = match r.decision.as_deref()? {
                "conforming" => ConformityDecision::Pass,
                "nonconforming" => ConformityDecision::Fail,
                "indeterminate" => ConformityDecision::Indeterminate,
                _ => ConformityDecision::Invalid,
            };
            let limits = lower.is_some() || upper.is_some();
            let conforming = r
                .reference
                .filter(|_| limits)
                .map(|v| lower.is_none_or(|l| v >= l) && upper.is_none_or(|u| v <= u));
            Some(ConformityCase {
                conforming,
                decision,
            })
        })
        .collect();
    (!cases.is_empty()).then(|| conformity_report(&cases))
}

impl MeasurementTable {
    /// Reads a table of readings taken without images: comma separated,
    /// with a first line of column names. Known ones are `part`,
    /// `operator`, `camera`, `station`, `trial`, `time`, `measured`,
    /// `uncertainty`, `reference`, `reference_uncertainty` and `decision`;
    /// every other column is a condition.
    pub fn from_csv(text: &str, quantity: &str, unit: &str) -> Result<Self> {
        let wrong = |line: usize, why: String| {
            DataError::new("invalid-table", format!("line {line} of the table: {why}"))
        };
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim_start_matches('\u{feff}')))
            .filter(|(_, l)| !l.trim().is_empty());
        let names: Vec<String> = match lines.next() {
            Some((_, head)) => cells(head).iter().map(|c| c.trim().to_owned()).collect(),
            None => return Err(wrong(1, "the table is empty".into())),
        };
        for needed in ["part", "measured"] {
            if !names.iter().any(|n| n == needed) {
                return Err(wrong(1, format!("there is no column `{needed}`")));
            }
        }
        let mut table = Self {
            quantity: quantity.into(),
            unit: unit.into(),
            ..Self::default()
        };
        for (number, line) in lines {
            let values = cells(line);
            if values.len() != names.len() {
                return Err(wrong(
                    number,
                    format!("{} values for {} columns", values.len(), names.len()),
                ));
            }
            let mut r = MeasurementRecord {
                part: String::new(),
                operator: None,
                camera: None,
                station: None,
                trial: 1,
                time: None,
                measured: None,
                uncertainty: None,
                reference: None,
                reference_uncertainty: None,
                decision: None,
                conditions: BTreeMap::new(),
                sample: None,
            };
            for (name, value) in names.iter().zip(values) {
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                let number = || {
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| wrong(number, format!("`{value}` is not a number")))
                };
                match name.as_str() {
                    "part" => r.part = value.into(),
                    "operator" => r.operator = Some(value.into()),
                    "camera" => r.camera = Some(value.into()),
                    "station" => r.station = Some(value.into()),
                    "trial" => r.trial = number()? as u32,
                    "time" => r.time = Some(value.into()),
                    "measured" => r.measured = Some(number()?),
                    "uncertainty" => r.uncertainty = Some(number()?),
                    "reference" => r.reference = Some(number()?),
                    "reference_uncertainty" => r.reference_uncertainty = Some(number()?),
                    "decision" => r.decision = Some(value.into()),
                    other => {
                        let v = match value.parse::<f64>() {
                            Ok(v) if v.is_finite() => FieldValue::Number(v),
                            _ => value.into(),
                        };
                        r.conditions.insert(other.into(), v);
                    }
                }
            }
            if r.part.is_empty() {
                return Err(wrong(number, "it does not say which part".into()));
            }
            table.records.push(r);
        }
        Ok(table)
    }
}

/// The cells of a line; quotes keep commas, doubled quotes are one.
fn cells(line: &str) -> Vec<String> {
    let (mut out, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '"' if quoted && rest.peek() == Some(&'"') => {
                cell.push('"');
                rest.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    out.push(cell);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::registry;
    use ov_metrics::measurement::VarianceSource;

    #[test]
    fn times_become_days() {
        assert_eq!(days("1970-01-01"), Some(0.0));
        assert_eq!(days("2000-03-01"), Some(11017.0));
        assert_eq!(days("2026-12-12T12:00:00Z"), Some(20799.5));
        assert_eq!(days("2026-12-12T14:00:00.000+02:00"), Some(20799.5));
        assert_eq!(days("yesterday"), None);
    }

    /// Two operators, three parts, two repeats, small enough to do by hand.
    const CROSSED: &str = "\
part,operator,trial,measured,reference,height,uncertainty
a,Ada,1,10.1,10,1,0.1
a,Ada,2,10.3,10,1,0.1
b,Ada,1,20.1,20,2,0.1
b,Ada,2,20.3,20,2,0.1
c,Ada,1,30.1,30,3,0.1
c,Ada,2,30.3,30,3,0.1
a,Bob,1,10.3,10,1,0.1
a,Bob,2,10.5,10,1,0.1
b,Bob,1,20.3,20,2,0.1
b,Bob,2,20.5,20,2,0.1
c,Bob,1,30.3,30,3,0.1
c,Bob,2,30.5,30,3,0.1
";

    fn report(csv: &str, analysis: serde_json::Value) -> MeasurementReport {
        let table = MeasurementTable::from_csv(csv, "width", "mm").unwrap();
        let analysis: MeasurementAnalysis = serde_json::from_value(analysis).unwrap();
        analyse_measurements(table, &analysis, &registry()).unwrap()
    }

    #[test]
    fn a_crossed_study_tells_parts_operators_and_repeats_apart() {
        let r = report(
            CROSSED,
            serde_json::json!({"gauge": {"factor": "operator", "layout": "crossed", "options": {"interaction_alpha": 1.0, "study_factor": 6.0, "tolerance": 4.0}}}),
        );
        assert_eq!((r.readings, r.parts), (12, 3));
        let gauge = r.gauge.unwrap();
        let gauge = gauge.done().unwrap();
        let variance = |s| gauge.component(s).unwrap().variance;
        // In every cell two readings 0.2 apart: variance 0.02. The operators
        // are 0.2 apart over 6 readings each: mean square 0.12, less the
        // interaction's 0, over 6: 0.02.
        assert!((variance(VarianceSource::Repeatability) - 0.02).abs() < 1e-9);
        assert!((variance(VarianceSource::Operator) - 0.02).abs() < 1e-9);
        // Mean error 0.3 whatever the part.
        let errors = r.errors.unwrap();
        let bias = errors.done().unwrap().all.signed.mean.value().unwrap();
        assert!((bias - 0.3).abs() < 1e-9);
        let linearity = r.linearity.unwrap();
        assert!(linearity.done().unwrap().fit.slope.abs() < 1e-9);
        // The error does not go with the height, but with the operator.
        match r.conditions["height"].done().unwrap() {
            ConditionEffect::Number { fit } => assert!(fit.slope.abs() < 1e-9),
            other => panic!("{other:?}"),
        }
        match r.conditions["operator"].done().unwrap() {
            ConditionEffect::Choice { groups, .. } => {
                let mean = |k: &str| groups[k].mean.value().unwrap();
                assert!((mean("Bob") - mean("Ada") - 0.2).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
        // Repeats of a part scatter around the mean of both operators:
        // ±0.2, ±0.2 and twice 0: 3 × 0.08 over 9 degrees of freedom.
        let u = r.uncertainty.unwrap();
        let seen = u.repeatability.value().unwrap();
        assert!((seen - (0.24f64 / 9.0).sqrt()).abs() < 1e-9);
        assert!((u.stated.value().unwrap() - 0.1).abs() < 1e-9);
    }

    #[test]
    fn a_design_that_does_not_fit_is_refused_and_not_guessed() {
        let unbalanced = CROSSED.lines().take(12).collect::<Vec<_>>().join("\n");
        let ask =
            |layout: &str| serde_json::json!({"gauge": {"factor": "operator", "layout": layout}});
        let refused = |csv: &str, layout: &str| match report(csv, ask(layout)).gauge {
            Some(Evaluated::Refused { code, .. }) => code,
            other => panic!("{other:?}"),
        };
        assert_eq!(refused(&unbalanced, "crossed"), "unbalanced-study");
        let ask = serde_json::json!({"gauge": {"factor": "camera", "layout": "crossed"}});
        match report(CROSSED, ask).gauge {
            Some(Evaluated::Refused { code, .. }) => assert_eq!(code, "missing-operator"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_slow_drift_is_seen() {
        let lines: Vec<String> = (0..8)
            .map(|i| format!("a,2026-01-{:02},{}", i + 1, 10.0 + 0.5 * f64::from(i)))
            .collect();
        let csv = format!("part,time,measured\n{}\n", lines.join("\n"));
        let r = report(&csv, serde_json::json!({}));
        let study = r.stability["a"].done().unwrap();
        assert!((study.trend.slope - 0.5).abs() < 1e-9);
        assert!(r.errors.is_none() && r.linearity.is_none());
        assert!(r.notes.iter().any(|n| n.contains("only the scatter")));
    }

    #[test]
    fn a_broken_table_says_where() {
        let read = |t: &str| {
            MeasurementTable::from_csv(t, "w", "mm")
                .unwrap_err()
                .message
        };
        assert!(read("part,value\na,1").contains("no column `measured`"));
        assert!(read("part,measured\na,1\nb,x").contains("line 3"));
        assert!(read("part,measured\na").contains("1 values for 2 columns"));
        let t = MeasurementTable::from_csv("part,measured\n\"a, 1\",2", "w", "mm").unwrap();
        assert_eq!(t.records[0].part, "a, 1");
    }
}
