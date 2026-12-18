//! The training backend contract (ADR 0070): how an extension contributes
//! something that makes models from data. Nothing here assumes a framework,
//! a language, a network or that a backend runs in this process.
//!
//! A backend describes *architectures*; each says which tasks it learns,
//! with which parameters, and what it can give at the end. OpenVision
//! chooses and prepares the data, keeps experiments, checks what comes back
//! and evaluates it; a backend learns and exports.
//!
//! Prepared data is a folder in the format `openvision.prepared-data`
//! ([`PreparedSet`]): pictures exactly as the model will see them, with
//! their annotations in the pixels of those pictures. Samples of a locked
//! partition are never in it.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::data::{DataError, FieldKind, FieldValue, MetadataField, Parameters};
use crate::image::Image;
use crate::tensor::Tensor;

/// What a model learns to do.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrainingTask {
    /// One class of every sample.
    Classification,
    /// Any number of classes of every sample.
    MultiLabel,
    Detection,
    /// Turned rectangles; their direction repeats after half a turn.
    RotatedDetection,
    SemanticSegmentation,
    InstanceSegmentation,
    /// Named points of one thing in the picture.
    Keypoints,
    /// Place and direction of things, over a whole turn.
    Pose,
    Text,
    /// Normal samples to learn from; abnormal ones only to validate with.
    Anomaly,
    /// Vectors that are near each other for the same class.
    Embedding,
}

impl TrainingTask {
    pub const ALL: [Self; 11] = [
        Self::Classification,
        Self::MultiLabel,
        Self::Detection,
        Self::RotatedDetection,
        Self::SemanticSegmentation,
        Self::InstanceSegmentation,
        Self::Keypoints,
        Self::Pose,
        Self::Text,
        Self::Anomaly,
        Self::Embedding,
    ];

    /// As it is written in files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Classification => "classification",
            Self::MultiLabel => "multi_label",
            Self::Detection => "detection",
            Self::RotatedDetection => "rotated_detection",
            Self::SemanticSegmentation => "semantic_segmentation",
            Self::InstanceSegmentation => "instance_segmentation",
            Self::Keypoints => "keypoints",
            Self::Pose => "pose",
            Self::Text => "text",
            Self::Anomaly => "anomaly",
            Self::Embedding => "embedding",
        }
    }
}

/// How the pixels of a prepared picture become numbers: value · `scale`,
/// minus `mean`, divided by `std`, per channel in the order of `channels`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Normalization {
    /// `rgb`, `bgr` or `gray`.
    pub channels: String,
    /// Applied to 0–255.
    pub scale: f64,
    pub mean: Vec<f64>,
    pub std: Vec<f64>,
    /// The value right of pictures that are narrower than others or than
    /// `min_width` (lines of text), after normalisation.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub pad: f64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub min_width: u32,
}

/// A parameter of an architecture, so that any frontend can draw an editor
/// for it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingParameter {
    #[serde(flatten)]
    pub field: Parameter,
    pub default: FieldValue,
}

/// `MetadataField` refuses fields it does not know, and a flattened struct
/// cannot; this one reads the same without refusing.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub kind: FieldKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum: Option<f64>,
    /// The values of a choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub allowed: Vec<String>,
}

impl From<MetadataField> for Parameter {
    fn from(f: MetadataField) -> Self {
        Self {
            id: f.id,
            name: f.name,
            description: f.description,
            kind: f.kind,
            unit: f.unit,
            minimum: f.minimum,
            maximum: f.maximum,
            allowed: f.allowed,
        }
    }
}

impl TrainingParameter {
    pub fn new(field: MetadataField, default: FieldValue) -> Self {
        Self {
            field: field.into(),
            default,
        }
    }

    fn check(&self, value: &FieldValue) -> Result<(), String> {
        let f = &self.field;
        let right = match f.kind {
            FieldKind::Integer => matches!(value, FieldValue::Integer(_)),
            FieldKind::Number => matches!(value, FieldValue::Integer(_) | FieldValue::Number(_)),
            FieldKind::Boolean => matches!(value, FieldValue::Boolean(_)),
            _ => matches!(value, FieldValue::Text(_)),
        };
        if !right {
            return Err(format!("`{}` takes another kind of value", f.id));
        }
        if let FieldValue::Text(text) = value {
            if f.kind == FieldKind::Choice && !f.allowed.contains(text) {
                return Err(format!("`{}` is one of {}", f.id, f.allowed.join(", ")));
            }
        }
        if let Some(v) = value.as_f64() {
            let low = f.minimum.unwrap_or(f64::NEG_INFINITY);
            let high = f.maximum.unwrap_or(f64::INFINITY);
            if !(low..=high).contains(&v) {
                return Err(format!("`{}` is between {low} and {high}", f.id));
            }
        }
        Ok(())
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Better {
    Higher,
    Lower,
}

/// A number a backend computes while it trains. It is the backend's own;
/// what a model is worth is found by an evaluation study.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingMetric {
    pub id: String,
    pub title: String,
    pub better: Better,
}

/// Where the weights begin.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Initialization {
    /// `random`, or the name of a model file the architecture knows.
    pub id: String,
    pub title: String,
    /// Of the weights; empty for random ones.
    #[serde(default)]
    pub licence: String,
    /// Where the file comes from; empty for random weights.
    #[serde(default)]
    pub source: String,
    /// What the weights have to be given.
    pub normalization: Normalization,
    /// The file that lists the characters of a reader, beside its weights.
    /// A reader that begins with these weights keeps them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub characters: Option<String>,
}

impl Initialization {
    pub fn is_random(&self) -> bool {
        self.source.is_empty()
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub initialization: Option<String>,
    pub parameters: Parameters,
}

/// Which picture sizes an architecture takes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureSize {
    /// Width and height are multiples of it.
    pub multiple: u32,
    /// What is usual.
    pub width: u32,
    pub height: u32,
    /// `false`: the width may differ from picture to picture.
    pub fixed: bool,
}

/// A family of models a backend can train.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Architecture {
    /// In the namespace of its extension, unique and stable.
    pub id: String,
    pub version: String,
    pub title: String,
    pub description: String,
    pub tasks: Vec<TrainingTask>,
    pub parameters: Vec<TrainingParameter>,
    /// The first one chooses the best checkpoint unless another is named.
    pub metrics: Vec<TrainingMetric>,
    /// The first one is the usual one.
    pub initializations: Vec<Initialization>,
    /// Whether it learns in epochs. `false`: something is computed once;
    /// there is no loss and none is shown.
    pub learns: bool,
    pub presets: Vec<Preset>,
    /// What the data has to have, in words.
    pub needs: Vec<String>,
    pub size: PictureSize,
    /// `fp32`, `fp16`, `bf16`.
    pub precisions: Vec<String>,
    /// `onnx`, `onnx-fp16`, `onnx-int8` or a format of an extension.
    pub exports: Vec<String>,
    /// Of the implementation.
    pub licence: String,
    pub limitations: Vec<String>,
}

impl Architecture {
    pub fn initialization(&self, id: &str) -> Option<&Initialization> {
        self.initializations.iter().find(|i| i.id == id)
    }

    /// Every parameter with its value: the given ones checked, the others
    /// as usual.
    pub fn complete(&self, given: &Parameters) -> Result<Parameters, DataError> {
        complete(&self.id, &self.parameters, given)
    }
}

pub(crate) fn complete(
    owner: &str,
    parameters: &[TrainingParameter],
    given: &Parameters,
) -> Result<Parameters, DataError> {
    let refused = |m: String| DataError::new("invalid-parameter", m);
    let mut all: Parameters = (parameters.iter())
        .map(|p| (p.field.id.clone(), p.default.clone()))
        .collect();
    for (id, value) in given {
        let Some(p) = parameters.iter().find(|p| &p.field.id == id) else {
            return Err(refused(format!("`{owner}` has no parameter `{id}`")));
        };
        p.check(value).map_err(refused)?;
        all.insert(id.clone(), value.clone());
    }
    Ok(all)
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingBackendDescription {
    /// In the extension's namespace.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// Of the backend and the framework it uses.
    pub licence: String,
    /// Whether pictures leave this computer. Such a backend is used only
    /// after a person has allowed the transfer.
    pub remote: bool,
    /// Whether it can go on from a checkpoint.
    pub resumes: bool,
    pub limitations: Vec<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingDevice {
    /// `cpu`, `cuda:0`, `mps` …: what a job names.
    pub id: String,
    /// `cpu`, `cuda`, `mps` …
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub memory_mb: Option<u64>,
    pub precisions: Vec<String>,
}

/// What a backend runs with, as it found it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainingEnvironment {
    pub worker: String,
    pub worker_version: String,
    /// Empty when none is used.
    #[serde(default)]
    pub python: String,
    pub system: String,
    /// `null`: wanted and missing.
    #[serde(default)]
    pub packages: BTreeMap<String, Option<String>>,
    /// The CUDA version the framework was built with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cuda: Option<String>,
    #[serde(default)]
    pub threads: u32,
    pub devices: Vec<TrainingDevice>,
}

/// A thing in a prepared picture, in pixels; the centre of the first pixel
/// is at 0.5.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PreparedObject {
    /// The number of its class.
    pub class: u32,
    /// Left, top, right, bottom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub r#box: Option<[f64; 4]>,
    /// Centre x and y, width, height, and the angle in radians from x
    /// towards y.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rotated: Option<[f64; 5]>,
    /// x, y and 2 if it is seen, 1 if it is hidden, 0 if it is not known;
    /// in the order of [`PreparedSet::points`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<[f64; 3]>>", optional))]
    pub points: Vec<[f64; 3]>,
    /// A picture of its area: 0 outside.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub mask: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreparedSample {
    /// Of the dataset; a variation has its own after a `~`.
    pub id: String,
    /// The sample a variation was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub of: Option<String>,
    /// A PNG file, from the folder.
    pub image: String,
    /// Height and width.
    pub size: [u32; 2],
    /// Numbers of the classes of the whole sample.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<u32>>", optional))]
    pub labels: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PreparedObject>>", optional))]
    pub objects: Vec<PreparedObject>,
    /// A picture with the number of the class of every pixel plus one, 0
    /// for none of them and 255 for pixels that do not count.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub mask: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub text: String,
    /// Whether an anomaly task calls it good.
    #[serde(default = "yes")]
    pub normal: bool,
    /// Less than 1 for labels that are trusted less.
    #[serde(default = "one")]
    pub weight: f64,
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PreparedParts {
    pub training: Vec<PreparedSample>,
    #[serde(default)]
    pub validation: Vec<PreparedSample>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreparedClass {
    /// Of the dataset's schema.
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// The file `data.json` of prepared data.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreparedSet {
    pub format: String,
    pub format_version: u32,
    pub task: TrainingTask,
    pub classes: Vec<PreparedClass>,
    /// Names of the points of a keypoint task.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<String>,
    /// What a reader of text knows, in the order of its answers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub characters: Vec<String>,
    /// Width and height.
    pub size: [u32; 2],
    pub normalization: Normalization,
    pub parts: PreparedParts,
}

pub const PREPARED_FORMAT: &str = "openvision.prepared-data";
pub const PREPARED_VERSION: u32 = 1;
pub const PREPARED_FILE: &str = "data.json";

/// Prepared data for a backend in this process; one that runs elsewhere
/// reads the files of [`PreparedData::folder`].
pub trait PreparedData: Sync {
    fn folder(&self) -> &Path;
    fn about(&self) -> &PreparedSet;
    /// A picture or mask, by its path from the folder.
    fn picture(&self, path: &str) -> Result<Image, DataError>;
    /// What the model gets: 1 × channels × height × width, as
    /// `ai.preprocess` computes it in an inspection.
    fn tensor(&self, sample: &PreparedSample) -> Result<Tensor, DataError>;
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingBudget {
    /// The training ends after so long, with what it has learned until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seconds: Option<f64>,
    /// More memory than this ends the training with an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub memory_mb: Option<u32>,
    /// Of pictures kept in memory instead of read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub data_memory_mb: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub threads: Option<u32>,
    /// How many checkpoints stay; the best one always does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checkpoints: Option<u32>,
    /// The folder of the experiment may not grow beyond it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub disk_mb: Option<u32>,
}

/// A file with weights, named by what is in it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsFile {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sha256: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChosenInitialization {
    pub id: String,
    /// `None` for random weights.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub weights: Option<WeightsFile>,
}

/// What a backend is asked to train. Every path is absolute.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingJob {
    pub architecture: String,
    /// The folder of the prepared data.
    pub data: String,
    /// The folder everything it writes belongs in.
    pub out: String,
    /// Complete: a value for every parameter.
    pub parameters: Parameters,
    pub initialization: ChosenInitialization,
    pub seed: u64,
    /// A device of the environment; never replaced by another one.
    pub device: String,
    pub precision: String,
    /// The metric that chooses the best checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<WeightsFile>,
    #[serde(default)]
    pub budget: TrainingBudget,
}

/// What is to become of a checkpoint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportJob {
    /// As it was trained; `out` is where the model goes.
    #[serde(flatten)]
    pub job: TrainingJob,
    pub checkpoint: WeightsFile,
    /// `fp16` or `int8`: made from the model in `source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Training pictures that tell the ranges of an `int8` variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration: Option<u32>,
}

/// A number, or none where a computation gave none.
pub type MetricValues = BTreeMap<String, Option<f64>>;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    /// From the folder of the experiment.
    pub file: String,
    /// `None` for a method without epochs.
    #[serde(default)]
    pub epoch: Option<u32>,
    pub sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// What was computed for it, on the validation data if there is any.
    pub values: MetricValues,
    #[serde(default)]
    pub best: bool,
}

/// What a backend says while it works.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrainingEvent {
    Progress {
        /// `training`, or a stage of a method without epochs.
        stage: String,
        #[serde(default)]
        epoch: Option<u32>,
        #[serde(default)]
        epochs: Option<u32>,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        done: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        of: u64,
    },
    Metrics {
        /// `training` or `validation`.
        part: String,
        #[serde(default)]
        epoch: Option<u32>,
        values: MetricValues,
    },
    Checkpoint(Checkpoint),
    CheckpointRemoved {
        file: String,
    },
    Resources {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        memory_mb: Option<u64>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        peak_memory_mb: Option<u64>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        gpu_memory_mb: Option<u64>,
    },
    Log {
        /// `info`, `warning` or `error`.
        level: String,
        text: String,
    },
    /// What the work really runs with, before its first step.
    Effective {
        parameters: Parameters,
        device: String,
        precision: String,
        environment: TrainingEnvironment,
    },
}

/// Where a backend reports to, and where it learns that it should stop.
pub trait TrainingHost: Sync {
    fn event(&self, event: TrainingEvent);
    /// Asked at least once a second; the work then ends with the error
    /// `cancelled`.
    fn cancelled(&self) -> bool;
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingWarning {
    pub code: String,
    pub message: String,
}

/// What is known before the first step.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainingCheck {
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub facts: BTreeMap<String, Json>,
    pub warnings: Vec<TrainingWarning>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingOutcome {
    pub best: Checkpoint,
    pub last: Checkpoint,
    /// The metric that chose the best one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub selected_by: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub facts: BTreeMap<String, Json>,
    pub seconds: f64,
    /// `done`, `patience` or `time`.
    pub stopped: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportedFile {
    /// From the folder of the export.
    pub file: String,
    pub sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Of a tensor file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<u32>>", optional))]
    pub shape: Vec<u64>,
}

/// How much two computations of the same may differ.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportTolerance {
    pub absolute: f64,
    /// Of the largest value of an output.
    pub relative: f64,
}

/// What the trained network itself said to one picture: tensor files, for
/// OpenVision to compare the exported model with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReferenceAnswer {
    pub sample: String,
    pub input: ExportedFile,
    pub outputs: BTreeMap<String, ExportedFile>,
}

/// A model made of a checkpoint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportedModel {
    pub model: ExportedFile,
    /// The name of the input that takes the picture.
    pub input: String,
    pub outputs: Vec<String>,
    /// Further inputs, the same for every picture (a memory of good
    /// pictures, means, covariances): a tensor file for each.
    #[serde(default)]
    pub resources: BTreeMap<String, ExportedFile>,
    /// How the answers are read: the `postprocessing` of a model resource.
    pub decoder: Json,
    /// Thresholds it suggests, and what they come from.
    #[serde(default)]
    pub thresholds: BTreeMap<String, Json>,
    pub tolerance: ExportTolerance,
    /// The output whose scores order the rows of the others; rows of equal
    /// scores may change places.
    #[serde(default)]
    pub ranked: String,
    /// How far the model is from the network, as the backend found it.
    #[serde(default)]
    pub comparison: Json,
    /// Samples that told the ranges of a quantised model.
    #[serde(default)]
    pub calibration: Json,
    #[serde(default)]
    pub references: Vec<ReferenceAnswer>,
    pub seconds: f64,
}

/// Something that trains models. Calls are contained: a panic is an error
/// of the backend.
pub trait TrainingBackend: Send + Sync {
    fn describe(&self) -> TrainingBackendDescription;
    /// Whether and with what it can work now. An error says what is missing
    /// and how to get it.
    fn environment(&self) -> Result<TrainingEnvironment, DataError>;
    fn architectures(&self) -> Result<Vec<Architecture>, DataError>;
    /// Looks at a job without training.
    fn check(
        &self,
        job: &TrainingJob,
        data: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingCheck, DataError>;
    fn train(
        &self,
        job: &TrainingJob,
        data: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingOutcome, DataError>;
    fn export(
        &self,
        job: &ExportJob,
        data: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<ExportedModel, DataError>;
}

/// The training backends of every loaded extension.
#[derive(Clone, Default)]
pub struct TrainingBackends(pub(crate) BTreeMap<String, Arc<dyn TrainingBackend>>);

impl TrainingBackends {
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub fn get(&self, id: &str) -> Result<&Arc<dyn TrainingBackend>, DataError> {
        self.0.get(id).ok_or_else(|| {
            let known: Vec<&str> = self.ids().collect();
            DataError::new(
                "unknown-training-backend",
                format!(
                    "there is no training backend `{id}`; there is {}",
                    known.join(", ")
                ),
            )
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<dyn TrainingBackend>)> {
        self.0.iter().map(|(id, b)| (id.as_str(), b))
    }
}

/// Calls a backend; a panic in it becomes an error.
pub fn contained<T>(id: &str, work: impl FnOnce() -> Result<T, DataError>) -> Result<T, DataError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(DataError::new(
            "training-backend-panicked",
            format!("`{id}` panicked"),
        ))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn architecture() -> Architecture {
        serde_json::from_value(json!({
            "id": "t.a", "version": "1", "title": "A", "description": "",
            "tasks": ["classification"],
            "parameters": [
                {"id": "rate", "name": "Rate", "kind": "number", "default": 0.1,
                 "minimum": 0.0, "maximum": 1.0},
                {"id": "epochs", "name": "Epochs", "kind": "integer", "default": 3,
                 "minimum": 1, "maximum": 9},
                {"id": "how", "name": "How", "kind": "choice", "default": "a",
                 "allowed": ["a", "b"]},
                {"id": "on", "name": "On", "kind": "boolean", "default": true},
            ],
            "metrics": [], "initializations": [], "learns": true, "presets": [], "needs": [],
            "size": {"multiple": 1, "width": 8, "height": 8, "fixed": true},
            "precisions": ["fp32"], "exports": [], "licence": "MIT", "limitations": [],
        }))
        .unwrap()
    }

    #[test]
    fn parameters_are_completed_and_checked() {
        let a = architecture();
        let given = |v: Json| serde_json::from_value::<Parameters>(v).unwrap();
        let all = a.complete(&given(json!({"rate": 1, "how": "b"}))).unwrap();
        let expected = json!({"rate": 1, "epochs": 3, "how": "b", "on": true});
        assert_eq!(serde_json::to_value(&all).unwrap(), expected);
        for wrong in [
            json!({"rate": 2.0}),
            json!({"epochs": 1.5}),
            json!({"how": "c"}),
            json!({"on": 1}),
            json!({"of": 1}),
        ] {
            let refused = a.complete(&given(wrong.clone())).unwrap_err();
            assert_eq!(refused.code, "invalid-parameter", "{wrong}");
        }
    }

    #[test]
    fn events_are_read_as_a_worker_writes_them() {
        let line = r#"{"type":"checkpoint","best":true,"file":"checkpoints/e.pt","epoch":3,
            "sha256":"00","bytes":5,"values":{"loss":null,"accuracy":0.5}}"#;
        let TrainingEvent::Checkpoint(c) = serde_json::from_str(line).unwrap() else {
            panic!("another event");
        };
        assert_eq!((c.epoch, c.best), (Some(3), true));
        assert_eq!((c.values["loss"], c.values["accuracy"]), (None, Some(0.5)));
    }

    #[test]
    fn every_task_has_the_name_it_is_written_with() {
        for task in TrainingTask::ALL {
            assert_eq!(serde_json::to_value(task).unwrap(), task.name());
        }
    }

    #[test]
    fn a_panic_in_a_backend_is_its_error() {
        let refused = contained::<()>("t", || panic!("no")).unwrap_err();
        assert_eq!(refused.code, "training-backend-panicked");
    }
}
