//! Samples and annotations as they are stored, queried and exchanged.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::id::TypeId;
use crate::value::Literal;

macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident, $letter:literal) => {
        $(#[$doc])*
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
        #[derive(
            Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn numbered(n: u64) -> Self {
                Self(format!(concat!($letter, "{:06}"), n))
            }

            /// The number the identifier was made from.
            pub fn number(&self) -> Option<u64> {
                self.0.strip_prefix($letter)?.parse().ok()
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }
    };
}

// In braces: versions of rustfmt disagree about arguments in parentheses.
identifier! {
    /// A sample within its dataset (`s000001`): given once, never reused, and
    /// independent of file names.
    SampleId, "s"
}
identifier! {
    /// An annotation within its dataset (`a000001`): given once, never
    /// reused, and kept through every later change of the annotation.
    AnnotationId, "a"
}

/// A metadata value. "Not recorded" and "recorded as unknown" differ: the
/// first is a missing entry, the second is [`FieldValue::Unknown`].
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    Boolean(bool),
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    Integer(i64),
    Number(f64),
    Text(String),
    Unknown {
        /// Why it is unknown.
        unknown: String,
    },
}

impl FieldValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            FieldValue::Integer(v) => Some(*v as f64),
            FieldValue::Number(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            FieldValue::Text(v) => Some(v),
            _ => None,
        }
    }

    pub fn is_unknown(&self) -> bool {
        matches!(self, FieldValue::Unknown { .. })
    }
}

impl fmt::Display for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Boolean(v) => write!(f, "{v}"),
            FieldValue::Integer(v) => write!(f, "{v}"),
            FieldValue::Number(v) => write!(f, "{v}"),
            FieldValue::Text(v) => f.write_str(v),
            FieldValue::Unknown { .. } => f.write_str("unknown"),
        }
    }
}

impl From<&str> for FieldValue {
    fn from(v: &str) -> Self {
        FieldValue::Text(v.to_owned())
    }
}
impl From<f64> for FieldValue {
    fn from(v: f64) -> Self {
        FieldValue::Number(v)
    }
}
impl From<i64> for FieldValue {
    fn from(v: i64) -> Self {
        FieldValue::Integer(v)
    }
}
impl From<bool> for FieldValue {
    fn from(v: bool) -> Self {
        FieldValue::Boolean(v)
    }
}

/// What an application does with parts of an outcome. Only a description
/// for people and programs: OpenVision never routes parts.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acceptance {
    Accept,
    Reject,
    Rework,
    Review,
    /// The outcome makes no acceptance decision.
    #[default]
    Undecided,
}

/// An exact version of something a record depends on: a workflow, a model, a
/// calibration, a dataset.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceLink {
    /// `workflow`, `model`, `calibration`, `dataset` …
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
    /// With its algorithm: `sha256:…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checksum: Option<String>,
    /// Where it was found; never what identifies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub path: Option<String>,
}

/// Where an image's bytes are.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImageStorage {
    /// In the dataset's own objects, under its checksum.
    #[default]
    Managed,
    /// A file outside the dataset, relative to the dataset's folder or
    /// absolute. It must still have the recorded checksum to be used.
    Linked { path: String },
}

/// One image of a sample.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRef {
    /// What the image is to the sample: `main`, `left_camera`,
    /// `dark_field`, `reference` … unique within the sample.
    pub role: String,
    /// SHA-256 of the file, in hex: the image's identity.
    pub sha256: String,
    /// The file's name extension, without a dot.
    pub extension: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    /// The pixel format, as OpenVision names it (`gray8`).
    pub format: String,
    #[serde(default)]
    pub storage: ImageStorage,
    /// The file it was imported from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub original: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub calibration: Option<ResourceLink>,
}

/// A file of a sample that is not one of its images: a mask, a profile, a
/// table of measurements, later a depth map or a point cloud.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleResource {
    pub role: String,
    /// What is in it: `mask`, `measurements`, `point_cloud` …
    pub kind: String,
    pub sha256: String,
    pub extension: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// How a sample was made from another one.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derivation {
    pub from: SampleId,
    /// The operation and its parameters, enough to make it again.
    pub operation: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub parameters: serde_json::Value,
}

/// One part, scene or event: its images and all that is known about it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub id: SampleId,
    pub name: String,
    /// Raised by every change of the sample or of one of its annotations.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// The first one is what is shown and inspected unless another is named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<SampleResource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, FieldValue>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    /// `None`: not assigned to a partition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub partition: Option<String>,
    /// The physical thing seen (a serial number): samples of one group are
    /// not independent, so splits keep them together and intervals resample
    /// them together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<Annotation>,
    /// Where a person set the review of the sample as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub state: Option<ReviewState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub derived: Option<Derivation>,
    /// When it was added, RFC 3339.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub added: String,
    /// Which import or operation added it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

impl Sample {
    pub fn image(&self, role: Option<&str>) -> Option<&ImageRef> {
        match role {
            None => self.images.first(),
            Some(role) => self.images.iter().find(|i| i.role == role),
        }
    }

    pub fn annotation(&self, id: &AnnotationId) -> Option<&Annotation> {
        self.annotations.iter().find(|a| &a.id == id)
    }

    /// The annotations that count as ground truth.
    pub fn truth(&self) -> impl Iterator<Item = &Annotation> {
        self.annotations.iter().filter(|a| a.is_truth())
    }
}

/// Who or what made an annotation. It stays when a person corrects or
/// accepts the annotation.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Human,
    /// Read from a file of another tool or dataset.
    Import,
    /// Proposed by a workflow without a learned model.
    Classical,
    /// Proposed by a learned model.
    Model,
    /// Carried over from another image.
    Propagation,
    /// Measured independently of the images, with an instrument.
    Reference,
}

impl Source {
    /// Whether what it makes is a proposal until a person accepts it.
    pub fn proposes(self) -> bool {
        matches!(
            self,
            Source::Classical | Source::Model | Source::Propagation
        )
    }
}

/// Where an annotation, or a sample as a whole, is in its review.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    /// Made by a workflow, a model or a propagation; not ground truth.
    Proposed,
    #[default]
    InProgress,
    AwaitingReview,
    Accepted,
    Rejected,
    NeedsCorrection,
}

/// A remark or decision of a review.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewNote {
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    pub state: ReviewState,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// A value of a registered type: the place or form an annotation gives.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    #[serde(rename = "type")]
    pub ty: TypeId,
    pub value: Literal,
}

impl Geometry {
    /// The same shape, however its numbers are written: a program without
    /// integers gives `140.0` back as `140`.
    pub fn same_as(&self, other: &Self) -> bool {
        self.ty == other.ty && same_value(&self.value, &other.value)
    }
}

fn same_value(a: &Literal, b: &Literal) -> bool {
    match (a, b) {
        // Only the way the number is written may differ.
        (Literal::Int(int), Literal::Float(float)) | (Literal::Float(float), Literal::Int(int)) => {
            *int as f64 == *float
        }
        (Literal::List(a), Literal::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b))
        }
        (Literal::Map(a), Literal::Map(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same_value(a, b)))
        }
        _ => a == b,
    }
}

/// What a text region says.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextContent {
    /// As it is printed: never normalised (O stays O, 0 stays 0).
    pub text: String,
    /// Too damaged or blurred to transcribe.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreadable: bool,
    /// Place in the reading order, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub order: Option<u32>,
    /// Reading direction in degrees from the image's x axis towards y.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub direction: Option<f64>,
}

/// What an expected measurement is worth. These are not interchangeable.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementKind {
    /// What a drawing or standard asks for.
    Specification,
    /// The value the part was designed with.
    NominalDesign,
    #[default]
    HumanEstimate,
    /// Measured on the part with an instrument independent of the images.
    IndependentReference,
    /// Measured by a workflow: not a reference for that workflow.
    WorkflowMeasurement,
    /// Known because the data was computed.
    Synthetic,
}

/// What a measurement on the sample should give.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementReference {
    /// What is measured: `diameter`, `width`, `angle` …
    pub quantity: String,
    /// The unit of every number here, as OpenVision names it (`mm`, `px`,
    /// `deg`).
    pub unit: String,
    pub kind: MeasurementKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nominal: Option<f64>,
    /// The tolerance interval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upper: Option<f64>,
    /// The value found on this very part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
    /// Standard uncertainty of `value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub uncertainty: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub method: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instrument: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub calibration: Option<ResourceLink>,
}

/// How an annotation that no person drew came to be.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// The workflow, model, calibration and other exact resources used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<ResourceLink>,
    /// The workflow output and the item of it that became the annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub item: Option<u32>,
    /// The inputs and settings it was made with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub configuration: BTreeMap<String, serde_json::Value>,
    /// For a propagation: the annotation it was carried over from and the
    /// transformation, as a 3 × 3 matrix by rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from_sample: Option<SampleId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from_annotation: Option<AnnotationId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub transformation: Option<[f64; 9]>,
    /// For an import: the format and the identifier it had there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub external_id: Option<String>,
    /// The geometry as proposed, once a person changed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub proposed: Option<Geometry>,
}

/// Something said about a sample: a class, with a place or form if the class
/// has one.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    pub id: AnnotationId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// The role of the image it is on; `None` for the first image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub image: Option<String>,
    /// The class's stable identifier.
    pub class: String,
    /// `None`: it is about the whole sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub geometry: Option<Geometry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, FieldValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<TextContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub measurement: Option<MeasurementReference>,
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub state: ReviewState,
    /// The score of a model or match, 0 to 1 unless the producer says
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<f64>,
    /// Hard to judge: evaluations leave it out instead of counting a miss.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub difficult: bool,
    /// Not to be changed by editing tools until unlocked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub modified: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ReviewNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub provenance: Option<Provenance>,
}

impl Annotation {
    /// Whether an evaluation may compare with it. A proposal becomes ground
    /// truth only when a person accepts it; what a person, an import or an
    /// instrument said is ground truth unless it was rejected or sent back.
    pub fn is_truth(&self) -> bool {
        match self.state {
            ReviewState::Accepted => true,
            ReviewState::Proposed | ReviewState::Rejected | ReviewState::NeedsCorrection => false,
            ReviewState::InProgress | ReviewState::AwaitingReview => !self.source.proposes(),
        }
    }

    /// A proposal a person changed before accepting it.
    pub fn corrected(&self) -> bool {
        self.provenance
            .as_ref()
            .is_some_and(|p| p.proposed.is_some())
    }
}

/// One measured value of a measurement study.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementRecord {
    /// The physical part. Two records of one part are repeats, never two
    /// parts.
    pub part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub operator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub camera: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub station: Option<String>,
    /// Which repetition under the same conditions.
    pub trial: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// What the system measured; `None` when the run was invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub measured: Option<f64>,
    /// Standard uncertainty the system stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub uncertainty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reference: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reference_uncertainty: Option<f64>,
    /// What the system decided: `conforming`, `nonconforming`,
    /// `indeterminate` or `invalid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decision: Option<String>,
    /// Anything else recorded: position, orientation, declared height …
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub conditions: BTreeMap<String, FieldValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample: Option<SampleId>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn a_proposal_is_ground_truth_only_once_accepted() {
        let mut a = Annotation {
            source: Source::Model,
            state: ReviewState::Proposed,
            ..Annotation::default()
        };
        assert!(!a.is_truth());
        // Editing a proposal does not accept it.
        a.state = ReviewState::InProgress;
        assert!(!a.is_truth());
        a.state = ReviewState::Accepted;
        assert!(a.is_truth());
        a.source = Source::Human;
        a.state = ReviewState::InProgress;
        assert!(a.is_truth());
        a.state = ReviewState::Rejected;
        assert!(!a.is_truth());
    }

    #[test]
    fn unknown_and_typed_values_survive_json() {
        for (value, text) in [
            (FieldValue::from(3i64), "3"),
            (FieldValue::from(2.5), "2.5"),
            (FieldValue::from(true), "true"),
            (FieldValue::from("3"), "\"3\""),
            (
                FieldValue::Unknown {
                    unknown: "label torn off".into(),
                },
                "{\"unknown\":\"label torn off\"}",
            ),
        ] {
            assert_eq!(serde_json::to_string(&value).unwrap(), text);
            assert_eq!(serde_json::from_str::<FieldValue>(text).unwrap(), value);
        }
    }

    #[test]
    fn identifiers_carry_their_number() {
        assert_eq!(SampleId::numbered(12).0, "s000012");
        assert_eq!(SampleId::from("s1234567").number(), Some(1_234_567));
        assert_eq!(AnnotationId::from("s000001").number(), None);
    }
}
