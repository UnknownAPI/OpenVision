//! What an extension contributes to datasets and evaluation.
//!
//! Every contribution has an identifier in the extension's namespace, a
//! title, a description and typed parameters, so that the command line, MCP
//! and the desktop list and call it like a built-in one; the built-in ones
//! are registered the same way. Calls are contained: a panic is an error of
//! the contribution, never of the dataset.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::record::{
    Annotation, AnnotationId, Derivation, FieldValue, Geometry, MeasurementRecord, ResourceLink,
    ReviewState, Sample, SampleId,
};
use super::schema::{AnnotationSchema, MetadataField};
use super::shapes::Shapes;
use crate::image::Image;
use crate::mapping::MatrixMapping;
use crate::persistence::SummaryTable;

/// Values of the parameters a contribution declares.
pub type Parameters = BTreeMap<String, FieldValue>;

/// Why a contribution could not do its work.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct DataError {
    /// Stable, kebab-case.
    pub code: String,
    pub message: String,
}

impl DataError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingLevel {
    Error,
    #[default]
    Warning,
    Info,
}

/// Something a check or an analysis found, with what it is about.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// Stable, kebab-case.
    pub code: String,
    pub level: FindingLevel,
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<SampleId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub annotation: Option<AnnotationId>,
}

impl Finding {
    pub fn new(code: &str, level: FindingLevel, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            level,
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn of(mut self, sample: &SampleId) -> Self {
        self.samples.push(sample.clone());
        self
    }

    pub fn on(mut self, annotation: &AnnotationId) -> Self {
        self.annotation = Some(annotation.clone());
        self
    }
}

/// What an analysis says: tables for people, values for programs, findings
/// for both. It shows evidence; it decides nothing.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Analysis {
    pub summary: String,
    pub tables: Vec<SummaryTable>,
    /// Named numbers; `None` where the number is not defined.
    pub values: BTreeMap<String, Option<f64>>,
    pub findings: Vec<Finding>,
}

/// What an analyzer sees: samples as they are stored, one after the other.
pub struct AnalysisInput<'a> {
    pub schema: &'a AnnotationSchema,
    pub fields: &'a [MetadataField],
    pub samples: &'a mut dyn Iterator<Item = Sample>,
    pub shapes: Shapes<'a>,
    pub parameters: &'a Parameters,
}

/// One sample of an evaluation: what is known and what was found. A metric
/// sees both; the inspection that was run saw only the images.
pub struct MetricSample<'a> {
    pub sample: &'a SampleId,
    pub group: Option<&'a str>,
    /// Width and height of the inspected image.
    pub size: (u32, u32),
    pub truth: &'a [Annotation],
    pub predicted: &'a [Annotation],
}

pub struct MetricInput<'a> {
    pub schema: &'a AnnotationSchema,
    pub samples: &'a [MetricSample<'a>],
    pub shapes: Shapes<'a>,
    pub parameters: &'a Parameters,
}

/// A metric's value, or why it has none. An undefined metric is never a
/// plausible number.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MetricResult {
    /// Stable within the metric: `recall`, `recall.scratch`.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
    /// Why there is no value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub undefined: Option<String>,
    /// How many cases it is computed from.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
}

/// The files an import reads, named relative to where it was pointed at.
/// Nothing outside is reachable.
pub trait DataFiles {
    /// Every file, with `/`, sorted.
    fn list(&self) -> &[String];
    fn read(&self, path: &str) -> Result<Vec<u8>, DataError>;
    /// Width and height of an image file.
    fn image_size(&self, path: &str) -> Result<(u32, u32), DataError>;
    /// An image file's pixels.
    fn image(&self, path: &str) -> Result<Image, DataError>;
}

/// The files an export writes, named relative to the target folder.
pub trait DataSink {
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), DataError>;
    /// Copies an image of the dataset into the export, unchanged.
    fn image(&mut self, sample: &Sample, path: &str) -> Result<(), DataError>;
}

/// A record an import could not take as it is: reported, never dropped in
/// silence.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportProblem {
    /// Stable, kebab-case: `missing-image`, `invalid-annotation` …
    pub code: String,
    pub level: FindingLevel,
    /// The file or record it is about.
    pub place: String,
    pub message: String,
}

impl ImportProblem {
    pub fn new(
        code: &str,
        level: FindingLevel,
        place: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            level,
            place: place.into(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedImage {
    pub role: String,
    /// The file, as [`DataFiles::list`] names it, or an absolute path.
    pub path: String,
    pub calibration: Option<ResourceLink>,
    /// Width and height the files say it has; annotations that were made
    /// for an image of another size do not fit.
    pub size: Option<(u32, u32)>,
}

/// A sample an import found. The dataset gives it its identity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedSample {
    /// What the files call it: other samples of the import refer to it by
    /// this name. An empty dataset keeps it as the id when it is one.
    pub id: Option<String>,
    pub name: String,
    pub images: Vec<ImportedImage>,
    pub metadata: BTreeMap<String, FieldValue>,
    pub tags: Vec<String>,
    pub partition: Option<String>,
    pub group: Option<String>,
    /// Their revisions and dates are given by the dataset, and their ids
    /// unless the sample keeps its own.
    pub annotations: Vec<Annotation>,
    pub state: Option<ReviewState>,
    /// What it was made from, by the name the files give that sample.
    pub derived: Option<Derivation>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedData {
    /// Classes and fields the files define; merged with the dataset's.
    pub schema: AnnotationSchema,
    pub fields: Vec<MetadataField>,
    pub samples: Vec<ImportedSample>,
    pub problems: Vec<ImportProblem>,
    /// What is said of the data as a whole: licence, description, source.
    pub info: BTreeMap<String, String>,
}

/// What an export writes: exact samples of an exact version.
pub struct ExportData<'a> {
    pub name: &'a str,
    /// The dataset version, or `draft` for unfrozen data.
    pub version: &'a str,
    pub schema: &'a AnnotationSchema,
    pub fields: &'a [MetadataField],
    pub samples: &'a [Sample],
    pub shapes: Shapes<'a>,
    /// Copy the images too.
    pub images: bool,
    pub parameters: &'a Parameters,
}

/// What an export wrote and what its format could not keep.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// Each kind of loss once, with how often it happened.
    pub losses: Vec<ImportProblem>,
}

impl ExportReport {
    /// Counts a loss of one kind; its first place is kept as the example.
    pub fn lose(&mut self, code: &str, place: impl Into<String>, message: impl Into<String>) {
        if !self.losses.iter().any(|l| l.code == code) {
            self.losses.push(ImportProblem::new(
                code,
                FindingLevel::Warning,
                place,
                message,
            ));
        }
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FormatInfo {
    pub imports: bool,
    pub exports: bool,
}

/// A file format datasets are read from or written to.
pub trait DatasetFormat: Send + Sync {
    fn info(&self) -> FormatInfo;

    fn import(
        &self,
        files: &dyn DataFiles,
        parameters: &Parameters,
        shapes: Shapes<'_>,
    ) -> Result<ImportedData, DataError> {
        let _ = (files, parameters, shapes);
        Err(DataError::new(
            "format-unsupported",
            "the format is not read",
        ))
    }

    fn export(
        &self,
        data: &ExportData<'_>,
        sink: &mut dyn DataSink,
    ) -> Result<ExportReport, DataError> {
        let _ = (data, sink);
        Err(DataError::new(
            "format-unsupported",
            "the format is not written",
        ))
    }
}

/// Where a dataset keeps its immutable objects: bytes under their SHA-256.
/// An object is never changed, so two datasets or versions may share it.
pub trait ObjectStore: Send + Sync + fmt::Debug {
    fn contains(&self, sha256: &str, extension: &str) -> bool;
    fn read(&self, sha256: &str, extension: &str) -> Result<Vec<u8>, DataError>;
    /// Stores bytes whose checksum the caller computed. Storing what is
    /// there already does nothing.
    fn write(&self, sha256: &str, extension: &str, bytes: &[u8]) -> Result<(), DataError>;
    /// The object as a file, for programs that read files. A store that has
    /// none makes a copy it keeps.
    fn file(&self, sha256: &str, extension: &str) -> Result<std::path::PathBuf, DataError>;
}

/// An image after a transformation, with the mapping from the old positions
/// to the new ones.
#[derive(Clone, Debug)]
pub struct Transformed {
    pub image: Image,
    /// `None`: positions did not change.
    pub mapping: Option<MatrixMapping>,
    /// Areas that no longer show the scene, in the new image: an annotation
    /// under one is occluded.
    pub occluded: Vec<Geometry>,
}

/// What a transformation does to what an image says. An application may
/// forbid one: mirroring where there is text, colour where the colour is
/// inspected.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformEffect {
    /// Things are elsewhere.
    Position,
    /// Things have another direction.
    Rotation,
    /// Left and right are exchanged: text and handed parts change.
    Mirroring,
    /// Things have another size in pixels.
    Size,
    /// Brighter, darker, flatter.
    Intensity,
    Colour,
    /// Fine structure is lost or added.
    Detail,
    /// Parts of the scene are no longer seen.
    Hiding,
}

impl TransformEffect {
    pub fn name(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::Rotation => "direction",
            Self::Mirroring => "handedness",
            Self::Size => "size",
            Self::Intensity => "intensity",
            Self::Colour => "colour",
            Self::Detail => "detail",
            Self::Hiding => "visibility",
        }
    }
}

pub type RuleFn =
    dyn Fn(&Sample, &AnnotationSchema, Shapes<'_>, &Parameters) -> Vec<Finding> + Send + Sync;
pub type AnalyzerFn = dyn Fn(AnalysisInput<'_>) -> Result<Analysis, DataError> + Send + Sync;
pub type MetricFn = dyn Fn(&MetricInput<'_>) -> Result<Vec<MetricResult>, DataError> + Send + Sync;
/// The image, the parameters and a seed for anything random.
pub type TransformFn =
    dyn Fn(&Image, &Parameters, u64) -> Result<Transformed, DataError> + Send + Sync;
pub type StudyFn =
    dyn Fn(&[MeasurementRecord], &Parameters) -> Result<Analysis, DataError> + Send + Sync;
/// A report, as the JSON document it is made from, to a file's content.
pub type ReportFn = dyn Fn(&serde_json::Value) -> Result<String, DataError> + Send + Sync;
pub type StorageFn =
    dyn Fn(&std::path::Path, &Parameters) -> Result<Arc<dyn ObjectStore>, DataError> + Send + Sync;

#[derive(Clone)]
enum Kind {
    Field(MetadataField),
    Rule(Arc<RuleFn>),
    Analyzer(Arc<AnalyzerFn>),
    Metric(Arc<MetricFn>),
    Transform(Arc<TransformFn>),
    Study(Arc<StudyFn>),
    Report(String, Arc<ReportFn>),
    Format(Arc<dyn DatasetFormat>),
    Storage(Arc<StorageFn>),
}

impl Kind {
    fn name(&self) -> &'static str {
        match self {
            Kind::Field(_) => "metadata_field",
            Kind::Rule(_) => "rule",
            Kind::Analyzer(_) => "analyzer",
            Kind::Metric(_) => "metric",
            Kind::Transform(_) => "transformation",
            Kind::Study(_) => "study_analyzer",
            Kind::Report(..) => "report",
            Kind::Format(_) => "format",
            Kind::Storage(_) => "storage",
        }
    }
}

/// Something an extension adds to working with datasets.
#[derive(Clone)]
pub struct DataContribution {
    /// Stable, lower case, dot-separated, beginning with the first segment
    /// of the extension's id.
    pub id: String,
    pub title: String,
    pub description: String,
    pub parameters: Vec<MetadataField>,
    /// Of a transformation: what it changes.
    pub effects: Vec<TransformEffect>,
    kind: Kind,
}

impl DataContribution {
    fn new(id: &str, title: &str, description: &str, kind: Kind) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            parameters: Vec::new(),
            effects: Vec::new(),
            kind,
        }
    }

    /// A metadata field datasets can add by its id. The field's own id is
    /// the contribution's.
    pub fn field(field: MetadataField) -> Self {
        let (id, name, description) = (
            field.id.clone(),
            field.name.clone(),
            field.description.clone(),
        );
        Self::new(&id, &name, &description, Kind::Field(field))
    }

    /// A check of one sample and its annotations.
    pub fn rule<F>(id: &str, title: &str, description: &str, check: F) -> Self
    where
        F: Fn(&Sample, &AnnotationSchema, Shapes<'_>, &Parameters) -> Vec<Finding>
            + Send
            + Sync
            + 'static,
    {
        Self::new(id, title, description, Kind::Rule(Arc::new(check)))
    }

    /// An analysis of many samples.
    pub fn analyzer<F>(id: &str, title: &str, description: &str, analyze: F) -> Self
    where
        F: Fn(AnalysisInput<'_>) -> Result<Analysis, DataError> + Send + Sync + 'static,
    {
        Self::new(id, title, description, Kind::Analyzer(Arc::new(analyze)))
    }

    /// Numbers comparing what was found with what is known.
    pub fn metric<F>(id: &str, title: &str, description: &str, compute: F) -> Self
    where
        F: Fn(&MetricInput<'_>) -> Result<Vec<MetricResult>, DataError> + Send + Sync + 'static,
    {
        Self::new(id, title, description, Kind::Metric(Arc::new(compute)))
    }

    /// A controlled change of an image.
    pub fn transformation<F>(id: &str, title: &str, description: &str, apply: F) -> Self
    where
        F: Fn(&Image, &Parameters, u64) -> Result<Transformed, DataError> + Send + Sync + 'static,
    {
        Self::new(id, title, description, Kind::Transform(Arc::new(apply)))
    }

    /// An analysis of the records of a measurement study.
    pub fn study<F>(id: &str, title: &str, description: &str, analyze: F) -> Self
    where
        F: Fn(&[MeasurementRecord], &Parameters) -> Result<Analysis, DataError>
            + Send
            + Sync
            + 'static,
    {
        Self::new(id, title, description, Kind::Study(Arc::new(analyze)))
    }

    /// A report written as text; `extension` is that of its files.
    pub fn report<F>(id: &str, title: &str, description: &str, extension: &str, write: F) -> Self
    where
        F: Fn(&serde_json::Value) -> Result<String, DataError> + Send + Sync + 'static,
    {
        let kind = Kind::Report(extension.into(), Arc::new(write));
        Self::new(id, title, description, kind)
    }

    pub fn format(
        id: &str,
        title: &str,
        description: &str,
        format: impl DatasetFormat + 'static,
    ) -> Self {
        Self::new(id, title, description, Kind::Format(Arc::new(format)))
    }

    /// A place for the objects of datasets, opened for a dataset's folder.
    pub fn storage<F>(id: &str, title: &str, description: &str, open: F) -> Self
    where
        F: Fn(&std::path::Path, &Parameters) -> Result<Arc<dyn ObjectStore>, DataError>
            + Send
            + Sync
            + 'static,
    {
        Self::new(id, title, description, Kind::Storage(Arc::new(open)))
    }

    pub fn with_parameters(mut self, parameters: Vec<MetadataField>) -> Self {
        self.parameters = parameters;
        self
    }

    /// Says what a transformation changes.
    pub fn with_effects(mut self, effects: &[TransformEffect]) -> Self {
        self.effects = effects.to_vec();
        self
    }

    /// What kind of contribution it is: `rule`, `metric`, `format` …
    pub fn kind(&self) -> &'static str {
        self.kind.name()
    }

    /// Checks parameters against the declared ones.
    pub fn check(&self, parameters: &Parameters) -> Result<(), DataError> {
        let wrong = |m: String| Err(DataError::new("invalid-parameter", m));
        for (id, value) in parameters {
            let Some(field) = self.parameters.iter().find(|p| &p.id == id) else {
                return wrong(format!("`{}` has no parameter `{id}`", self.id));
            };
            if let Err(m) = field.check(value) {
                return wrong(m);
            }
        }
        match self
            .parameters
            .iter()
            .find(|p| p.required && !parameters.contains_key(&p.id))
        {
            Some(p) => wrong(format!("`{}` needs `{}`", self.id, p.id)),
            None => Ok(()),
        }
    }

    fn contained<T>(&self, call: impl FnOnce() -> Result<T, DataError>) -> Result<T, DataError> {
        catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|_| {
            Err(DataError::new(
                "contribution-panicked",
                format!("`{}` panicked", self.id),
            ))
        })
    }

    fn other<T>(&self, wanted: &str) -> Result<T, DataError> {
        Err(DataError::new(
            "wrong-contribution",
            format!("`{}` is a {}, not a {wanted}", self.id, self.kind()),
        ))
    }

    pub fn as_field(&self) -> Option<&MetadataField> {
        match &self.kind {
            Kind::Field(field) => Some(field),
            _ => None,
        }
    }

    pub fn as_format(&self) -> Option<FormatInfo> {
        match &self.kind {
            Kind::Format(format) => Some(format.info()),
            _ => None,
        }
    }

    pub fn report_extension(&self) -> Option<&str> {
        match &self.kind {
            Kind::Report(extension, _) => Some(extension),
            _ => None,
        }
    }

    pub fn check_sample(
        &self,
        sample: &Sample,
        schema: &AnnotationSchema,
        shapes: Shapes<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<Finding>, DataError> {
        let Kind::Rule(check) = &self.kind else {
            return self.other("rule");
        };
        self.contained(|| Ok(check(sample, schema, shapes, parameters)))
    }

    pub fn analyze(&self, input: AnalysisInput<'_>) -> Result<Analysis, DataError> {
        let Kind::Analyzer(analyze) = &self.kind else {
            return self.other("analyzer");
        };
        self.check(input.parameters)?;
        self.contained(|| analyze(input))
    }

    pub fn compute(&self, input: &MetricInput<'_>) -> Result<Vec<MetricResult>, DataError> {
        let Kind::Metric(compute) = &self.kind else {
            return self.other("metric");
        };
        self.check(input.parameters)?;
        self.contained(|| compute(input))
    }

    pub fn transform(
        &self,
        image: &Image,
        parameters: &Parameters,
        seed: u64,
    ) -> Result<Transformed, DataError> {
        let Kind::Transform(apply) = &self.kind else {
            return self.other("transformation");
        };
        self.check(parameters)?;
        self.contained(|| apply(image, parameters, seed))
    }

    pub fn study_records(
        &self,
        records: &[MeasurementRecord],
        parameters: &Parameters,
    ) -> Result<Analysis, DataError> {
        let Kind::Study(analyze) = &self.kind else {
            return self.other("study analyzer");
        };
        self.check(parameters)?;
        self.contained(|| analyze(records, parameters))
    }

    pub fn write_report(&self, document: &serde_json::Value) -> Result<String, DataError> {
        let Kind::Report(_, write) = &self.kind else {
            return self.other("report");
        };
        self.contained(|| write(document))
    }

    pub fn import(
        &self,
        files: &dyn DataFiles,
        parameters: &Parameters,
        shapes: Shapes<'_>,
    ) -> Result<ImportedData, DataError> {
        let Kind::Format(format) = &self.kind else {
            return self.other("format");
        };
        self.check(parameters)?;
        self.contained(|| format.import(files, parameters, shapes))
    }

    pub fn export(
        &self,
        data: &ExportData<'_>,
        sink: &mut dyn DataSink,
    ) -> Result<ExportReport, DataError> {
        let Kind::Format(format) = &self.kind else {
            return self.other("format");
        };
        self.check(data.parameters)?;
        self.contained(|| format.export(data, sink))
    }

    pub fn open_storage(
        &self,
        folder: &std::path::Path,
        parameters: &Parameters,
    ) -> Result<Arc<dyn ObjectStore>, DataError> {
        let Kind::Storage(open) = &self.kind else {
            return self.other("storage");
        };
        self.check(parameters)?;
        self.contained(|| open(folder, parameters))
    }

    /// Why the contribution cannot be registered by extension `extension`.
    pub(crate) fn problem(&self, extension: &str) -> Option<String> {
        let namespace = extension.split('.').next().unwrap_or(extension);
        if !super::schema::valid_id(&self.id) || !self.id.starts_with(&format!("{namespace}.")) {
            return Some(format!(
                "it is named `{namespace}.…` in lower-case letters, digits, `_` and `-`"
            ));
        }
        if self.title.trim().is_empty() || self.description.trim().is_empty() {
            return Some("it needs a title and a description".into());
        }
        self.parameters
            .iter()
            .chain(self.as_field())
            .find_map(MetadataField::problem)
    }

    pub fn describe(&self, extension: &str) -> DataContributionDescription {
        DataContributionDescription {
            id: self.id.clone(),
            kind: self.kind().into(),
            title: self.title.clone(),
            description: self.description.clone(),
            parameters: self.parameters.clone(),
            format: self.as_format(),
            field: self.as_field().cloned(),
            effects: self.effects.clone(),
            extension: extension.into(),
        }
    }
}

impl fmt::Debug for DataContribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DataContribution({} {})", self.kind(), self.id)
    }
}

/// A contribution as the catalog describes it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DataContributionDescription {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub parameters: Vec<MetadataField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<FormatInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub field: Option<MetadataField>,
    /// Of a transformation: what it changes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<TransformEffect>>", optional))]
    pub effects: Vec<TransformEffect>,
    pub extension: String,
}

/// Every registered contribution, by id.
#[derive(Clone, Debug, Default)]
pub struct DataContributions {
    pub(crate) all: BTreeMap<String, (DataContribution, String)>,
}

impl DataContributions {
    pub fn get(&self, id: &str) -> Option<&DataContribution> {
        self.all.get(id).map(|(c, _)| c)
    }

    /// The contribution `id` of kind `kind`, or an error naming those there
    /// are.
    pub fn find(&self, kind: &str, id: &str) -> Result<&DataContribution, DataError> {
        self.get(id).filter(|c| c.kind() == kind).ok_or_else(|| {
            let known: Vec<&str> = self.of_kind(kind).map(|c| c.id.as_str()).collect();
            DataError::new(
                "unknown-contribution",
                format!(
                    "there is no {} `{id}` (there are: {})",
                    kind.replace('_', " "),
                    known.join(", ")
                ),
            )
        })
    }

    pub fn of_kind<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a DataContribution> {
        self.all
            .values()
            .map(|(c, _)| c)
            .filter(move |c| c.kind() == kind)
    }

    pub fn describe(&self) -> Vec<DataContributionDescription> {
        self.all.values().map(|(c, e)| c.describe(e)).collect()
    }
}
