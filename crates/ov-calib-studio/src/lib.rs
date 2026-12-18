//! The headless calibration studio (ADR 0064).
//!
//! [`Studio`] holds one calibration project: a target, the views of it, how
//! they are detected and how the calibration is estimated. Every change is
//! a [`StudioCommand`], every computation a [`Task`] that runs as an
//! ordinary workflow, and what a frontend shows is the [`StudioView`] that
//! comes back. The command line, agents and the desktop use the same
//! functions.
//!
//! Targets, detectors and estimators are not named here: they are found in
//! the registry by what they take and give, so that an extension's take
//! part ([`methods`]).

mod files;
pub mod measure;
pub mod methods;
mod project;
pub mod run;
pub mod scenes;
mod show;

pub use files::{
    JudgingViews, ValidationReport, check_image, mark_calibration, read_calibration,
    read_observations, save_calibration, validate_with,
};
pub use measure::{
    BudgetLine, CalibrationComparison, MeasureRequest, MeasureTool, ParameterDifference,
    PlaneMeasurement, TransformDirection, TransformedPoint, compare, measure_on, transform,
};
pub use methods::{Method, MethodInput, MethodKind, methods};
pub use project::{
    About, Decider, Done, FitView, MethodChoice, Prepared, Progress, SavedCalibration, SetupView,
    Studio, StudioCommand, StudioView, TargetView, Task, ViewState, may_set_status,
};
pub use run::{Runner, Source, StudioError, save_png};
pub use show::{Correction, StudioLayer, correct};
