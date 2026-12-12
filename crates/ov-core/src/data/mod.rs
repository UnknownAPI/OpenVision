//! Datasets and annotations: the records every part of OpenVision agrees on,
//! and what an extension can contribute to working with them.
//!
//! - [`record`]: samples, images, annotations and where they come from.
//! - [`schema`]: metadata fields and annotation classes.
//! - [`shapes`]: the geometry of an annotation, read through the overlay of
//!   its type. An annotation's geometry is a value of a registered type
//!   (a rectangle, a mask, a type of an extension), never a format of its
//!   own, so a new type needs no code here.
//! - [`contribution`]: rules, analyzers, metrics, formats, transformations,
//!   report writers and storage an extension registers with
//!   [`Registrar::register_data`](crate::Registrar::register_data).
//!
//! Storage, versions, queries, evaluation and everything else that does
//! something with these records lives in the services (`ov-data`, `ov-eval`).
//! Ground truth and predictions are the same record with a different
//! [`Source`] and [`ReviewState`]; [`Annotation::is_truth`] is the one place
//! that tells them apart.

pub mod contribution;
pub mod record;
pub mod schema;
pub mod shapes;

pub use contribution::{
    Analysis, AnalysisInput, AnalyzerFn, DataContribution, DataContributionDescription,
    DataContributions, DataError, DataFiles, DataSink, DatasetFormat, ExportData, ExportReport,
    Finding, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage, ImportedSample,
    MetricFn, MetricInput, MetricResult, MetricSample, ObjectStore, Parameters, ReportFn, RuleFn,
    StorageFn, StudyFn, TransformEffect, TransformFn, Transformed,
};
pub use record::{
    Acceptance, Annotation, AnnotationId, Derivation, FieldValue, Geometry, ImageRef, ImageStorage,
    MeasurementKind, MeasurementRecord, MeasurementReference, Provenance, ResourceLink, ReviewNote,
    ReviewState, Sample, SampleId, SampleResource, Source, TextContent,
};
pub use schema::{
    AnnotationSchema, ClassDefinition, ClassRole, FieldKind, MetadataField, Skeleton,
    SkeletonPoint, valid_id, valid_timestamp,
};
pub use shapes::{Shapes, plane_map};
