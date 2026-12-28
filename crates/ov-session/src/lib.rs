//! OpenVision headless editing session.
//!
//! Sits between the engine and any editor shell. It owns the open
//! [`ov_engine::Workflow`], applies [`EditCommand`]s to it, keeps undo
//! history, persists the editor [`Layout`] in a sidecar file, runs the
//! workflow with the engine and hands out [`ImageHandle`]s for image results.
//! It depends on no GUI toolkit and is tested without one. See
//! `docs/editing-session.md`.

pub mod analysis;
pub mod arrange;
pub mod batch;
pub mod candidates;
pub mod carry;
pub mod clipboard;
pub mod compare;
pub mod dataset;
mod difference;
pub mod edit;
pub mod experiment;
pub mod functions;
pub mod images;
pub mod insertion;
pub mod layout;
pub mod learn;
pub mod merge;
pub mod patch;
mod preview;
mod project;
pub mod recompute;
mod refactor;
mod rename;
mod sentences;
pub mod session;
pub mod spatial;

pub use analysis::{
    AnalysisError, ChannelHistogram, Histogram, MAX_PROFILE_SAMPLES, PixelRect, Profile,
    ProfileSample, histogram, profile,
};
pub use arrange::Size;
pub use batch::{
    Agreement, BATCH_SCHEMA, BATCH_SCHEMA_VERSION, BatchCounts, BatchJob, BatchProgress,
    BatchReport, BatchRequest, Outcome, SampleResult,
};
pub use carry::{Assumption, Carry, PictureSpace, carry_shape};
pub use clipboard::Fragment;
pub use compare::{
    Change, ChangeKind, ChangedPart, ComparedConnection, ComparedGraph, DocumentChange,
    DocumentChanges, Impact, RemovedNode, WorkflowComparison, compare_graphs, compare_workflows,
    impact,
};
pub use dataset::{
    Acceptance, DATASET_FORMAT, DATASET_FORMAT_VERSION, DATASET_SUFFIX, Dataset, DatasetEdit,
    DatasetError, DatasetView, Expected, FileCheck, MAX_OUTCOMES, MAX_SAMPLES, MAX_THUMBNAIL,
    OpenDataset, OutcomeDefinition, Sample, SampleFilter, SampleId, dataset_folder, thumbnail,
    valid_outcome_id,
};
pub use difference::{
    NodeDifference, NodeFacts, NodeState, PixelDifference, PortDifference, RunDifference, Sameness,
};
pub use edit::{EditCommand, EditError, Position};
pub use experiment::{
    EXPERIMENT_FORMAT, EXPERIMENT_FORMAT_VERSION, Experiment, ExperimentRun, OutputDifference,
    PromotableChange, Promotion, PromotionError, Readiness, RunComparison, Side,
};
pub use functions::{FunctionSummary, FunctionUse, function_index};
pub use images::{
    DEFAULT_MAX_PREVIEW_DIMENSION, ImageHandle, ImageInfo, ImageRequest, ImageStore,
    MAX_PINNED_BYTES, MAX_PINNED_IMAGES, MAX_RASTER_BYTES, MAX_RASTER_OVERLAYS, MAX_REGION_LEVEL,
    MAX_REGION_PIXELS, PREVIEW_HEADER_LEN, PREVIEW_MAGIC, PREVIEW_VERSION, PinError, PinnedImage,
    REGION_HEADER_LEN, REGION_MAGIC, REGION_VERSION, RegionError, RegionRequest, encode_preview,
    encode_region, float_range, parse_image_request, parse_preview_request, sample_values,
};
pub use insertion::{Between, Conversion, InsertionOffer, Reach, WireEnd};
pub use layout::{
    CanvasComment, LAYOUT_FORMAT, LAYOUT_FORMAT_VERSION, Layout, LayoutLoad, MAX_COMMENT_TEXT,
    MAX_GROUP_LABEL, NodeGroup, NodeLayout, Viewport, layout_path,
};
pub use learn::{
    Copied, Demonstrated, Found, LearningPage, LearningView, NodeDemonstration, NodeHelp, Reached,
};
/// The debugger of `ov-engine`, as a frontend drives it through a session.
pub use ov_engine::{
    BreakWhen, Breakpoint, DebugCommand, DebugControl, DebugFrame, DebugSettings, Overwrite,
    PauseReason, ResourceInfo,
};
pub use patch::{
    ChangeSummary, PATCH_FORMAT, PATCH_FORMAT_VERSION, PATCH_RESULT_SCHEMA,
    PATCH_RESULT_SCHEMA_VERSION, Patch, PatchError, PatchErrorView, PatchOutcome, ValidationPolicy,
    summarize,
};
pub use preview::{
    PreviewJob, PreviewLevel, PreviewOutcome, PreviewRequest, PreviewView, Reduction,
};
pub use project::{
    Category, PROJECT_FILE, PROJECT_FORMAT, ProjectEntry, ProjectIndex, ProjectPage,
    ProjectProblem, ProjectQuery, Reference, Refreshed,
};
pub use recompute::{RecomputeBlocker, RecomputePolicy, recompute_policy};
pub use rename::{RenamePlan, Renaming};
pub use session::{
    Catalog, CatalogCapability, CatalogFunction, CatalogNode, CatalogOperation,
    CatalogResourceFormat, DiskStatus, DocumentState, ErrorView, ExpressionAnswer, ExpressionCheck,
    ExpressionProblem, ExpressionTarget, ItemImage, ItemPlacement, LastChange, LastChangeJob,
    LayoutUpdate, MAX_BEFORE_BYTES, OutputView, PauseView, PausedGraph, PausedVariable,
    PlacementCandidate, PlacementRef, PortDirection, PortRef, ResourcePinState, ResourceReference,
    ResourceUse, ResultBefore, RunJob, RunOutcome, RunProgressView, RunRequest, RunView, Session,
    SessionError, UNDO_LIMIT, WatchView, place_overlays,
};
pub use spatial::{
    CalibrationQuery, CalibrationStatus, ImageRelation, LengthUnit, MappingKind, MappingUse,
    MeasureError, MeasureShape, MeasuredValue, Measurement, OutputRef, PhysicalSupport,
    RelationKind, RelationProblem, ShapeValue, ViewLink, calibration_of, length_units, mapping_use,
    measure, measure_through, relate, relate_pictures,
};

/// Types of `ov-engine` and `ov-core` that frontends send but no exported type of the
/// session contains: generated with the session's bindings.
#[cfg(all(test, feature = "ts"))]
mod bindings {
    use ts_rs::TS;

    #[test]
    fn export_bindings_debugger() {
        let config = ts_rs::Config::from_env();
        ov_engine::Breakpoint::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        ov_engine::DebugCommand::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        ov_engine::DebugSettings::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        // Recorded runs (ADR 0078).
        ov_engine::Recording::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        ov_engine::Moment::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        // Plots are fetched on their own (`Session::output_plot`, ADR 0043).
        ov_core::Plot::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        // Tensor windows too (`Session::tensor_window`, ADR 0056).
        ov_core::TensorWindow::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        ov_core::FeatureMap::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
    }
}
