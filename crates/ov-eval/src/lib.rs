//! The headless evaluation service (ADR 0068).
//!
//! A [`Study`] runs a workflow on the samples of a frozen dataset version,
//! or takes what another program found, compares every result with the
//! ground truth and keeps all of it: what was asked, with what exactly,
//! each result, and metrics that say what they are out of and how sure they
//! are. A workflow never gets what it is compared with.
//!
//! The command line, agents and the desktop use the same functions.

mod again;
mod browse;
mod carried;
mod compare;
mod definition;
mod drawing;
mod evidence;
mod gate;
mod measure;
mod measurement;
mod report;
pub mod service;
mod study;
mod summary;
mod threshold;

pub use again::SampleInputs;
pub use browse::{MAX_RESULTS, ResultDetail, ResultFilter, ResultOrder, ResultPage, ResultRequest};
pub use carried::{Carried, CarryRequest, ShapeOrigin};
pub use compare::{
    CompareRequest, Difference, MetricComparison, PairedOutcomes, StudyComparison, compare,
    compare_studies, curve,
};
pub use definition::{
    AreaOptions, ConfidenceOptions, ContributedMetric, EvaluationOptions, LandmarkOptions, Level,
    ObjectOptions, OutcomeCosts, PixelScore, Predictions, Readings, StudyDefinition, Sweep,
};
pub use drawing::{DrawRequest, Drawing, DrawnAnnotation};
pub use evidence::{
    AreaEvidence, Evidence, MeasurementEvidence, ObjectEvidence, PoseEvidence, RunState,
    SampleResult,
};
pub use gate::{Gate, GateBasis, GateResult, Verdict};
pub use measure::{Better, Interval, MetricValue};
pub use measurement::{
    AnalyzerCall, ConditionEffect, Evaluated, GaugeFactor, GaugeLayout, GaugeRequest,
    MeasurementAnalysis, MeasurementFields, MeasurementReport, MeasurementRequest,
    MeasurementSource, MeasurementTable, UncertaintyComparison, analyse_measurements,
};
pub use report::{ReportRequest, write_report};
pub use study::{Environment, STUDIES, Study, StudyRecord, StudyStatus, relative_path};
pub use summary::{Details, LevelSummary, PixelDetails, ScoreDetails, StudySummary, summarise};

pub use threshold::{
    ChooseRequest, OperatingPoint, ThresholdAnalysis, ThresholdChoice, ThresholdRequest,
    ThresholdSubject, ThresholdTarget, thresholds,
};

use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

/// Registers what the evaluation service itself contributes, the way any
/// extension does.
pub struct EvalExtension;

impl Extension for EvalExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.eval"),
            name: "OpenVision Evaluation".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Reports of evaluation studies.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> std::result::Result<(), RegistryError> {
        for contribution in report::contributions() {
            registrar.register_data(contribution);
        }
        Ok(())
    }
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
