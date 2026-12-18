//! What is written down about a dataset: its header, its versions and the
//! journal of its draft.

use std::collections::BTreeMap;

use ov_core::data::{
    AnnotationSchema, FieldValue, ImportProblem, MetadataField, Parameters, ResourceLink, Sample,
    SampleId,
};
use serde::{Deserialize, Serialize};

use crate::query::{Query, Sort};

/// The format of `dataset.ovset.json`.
pub const STORE_FORMAT: &str = "openvision.dataset-store";
pub const STORE_FORMAT_VERSION: u32 = 1;
/// The main file of a dataset's folder.
pub const MAIN_FILE: &str = "dataset.ovset.json";
/// Samples of one shard: those whose numbers fall into one such range.
pub const SHARD_SAMPLES: u64 = 512;

/// What a partition is for. What may use it follows from this and its lock.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartitionRole {
    Training,
    Validation,
    Test,
    Reference,
    Calibration,
    Development,
    #[default]
    Custom,
}

/// What samples are used for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Learning a model's weights.
    Training,
    /// Choosing a threshold or operating point.
    ThresholdSelection,
    /// Trying parameters of a workflow.
    Tuning,
    /// Building a reference model (anomaly references, templates).
    ReferencePreparation,
    /// Measuring how well something works, without changing it.
    Evaluation,
}

impl Purpose {
    /// Whether what is made depends on the samples, so that they are no
    /// longer unseen by it.
    pub fn develops(self) -> bool {
        self != Purpose::Evaluation
    }

    pub fn name(self) -> &'static str {
        match self {
            Purpose::Training => "training",
            Purpose::ThresholdSelection => "threshold selection",
            Purpose::Tuning => "parameter tuning",
            Purpose::ReferencePreparation => "reference preparation",
            Purpose::Evaluation => "evaluation",
        }
    }
}

/// A use of a partition that counts against its independence.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionUse {
    pub at: String,
    pub by: String,
    pub purpose: Purpose,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// A lock put on or taken off a partition.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockChange {
    pub at: String,
    pub by: String,
    pub locked: bool,
    pub reason: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Partition {
    pub id: String,
    pub name: String,
    pub role: PartitionRole,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Its samples cannot change, and it serves evaluation only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<LockChange>,
    /// Uses other than evaluation. A test partition with one is no unseen
    /// data any more, and everything that reports on it says so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<PartitionUse>,
}

impl Partition {
    pub fn new(id: &str, name: &str, role: PartitionRole) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            role,
            ..Self::default()
        }
    }

    /// Whether something was developed with it.
    pub fn exposed(&self) -> bool {
        self.uses.iter().any(|u| u.purpose.develops())
    }

    /// The partitions a new dataset offers.
    pub fn usual() -> Vec<Self> {
        [
            ("train", "Training", PartitionRole::Training),
            ("validation", "Validation", PartitionRole::Validation),
            ("test", "Test", PartitionRole::Test),
            ("reference", "Reference", PartitionRole::Reference),
            ("calibration", "Calibration", PartitionRole::Calibration),
            ("development", "Development", PartitionRole::Development),
        ]
        .map(|(id, name, role)| Self::new(id, name, role))
        .into()
    }
}

/// How samples came to be in partitions.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitRecord {
    pub at: String,
    pub by: String,
    /// The whole request, enough to make the split again.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub request: serde_json::Value,
    /// Samples per partition.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub counts: BTreeMap<String, u64>,
    /// SHA-256 over every sample the split moved and its partition.
    pub membership: String,
}

/// An import as it happened.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRecord {
    /// `i1`, `i2` …: what [`Sample::origin`] of its samples says.
    pub id: String,
    pub at: String,
    pub by: String,
    pub format: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: Parameters,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// The first problems, and how many there were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<ImportProblem>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub problem_count: u64,
}

/// A query under a name.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedView {
    pub id: String,
    pub name: String,
    pub query: Query,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<Sort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group_by: Option<String>,
}

/// What is said of a dataset as a whole. It is versioned with the samples.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// An SPDX expression or the name of the licence.
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub owner: String,
    /// Where the data comes from.
    #[serde(default)]
    pub source: String,
    /// How to name the authors.
    #[serde(default)]
    pub attribution: String,
    #[serde(default)]
    pub schema: AnnotationSchema,
    #[serde(default)]
    pub fields: Vec<MetadataField>,
    #[serde(default)]
    pub partitions: Vec<Partition>,
    #[serde(default)]
    pub splits: Vec<SplitRecord>,
    #[serde(default)]
    pub views: Vec<SavedView>,
    #[serde(default)]
    pub imports: Vec<ImportRecord>,
    /// Groups of samples a person said are meant to look alike (repeated
    /// shots), so that the search for duplicates says so.
    #[serde(default)]
    pub repeats: Vec<Vec<SampleId>>,
    /// The numbers the next sample and annotation get; never reused.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub next_sample: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub next_annotation: u64,
}

impl Header {
    pub fn field(&self, id: &str) -> Option<&MetadataField> {
        self.fields.iter().find(|f| f.id == id)
    }

    pub fn partition(&self, id: &str) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.id == id)
    }

    /// The raw name a value of a field is shown with, its unit included.
    pub fn show(&self, field: &str, value: &FieldValue) -> String {
        match self.field(field).and_then(|f| f.unit.as_deref()) {
            Some(unit) if value.as_f64().is_some() => format!("{value} {unit}"),
            _ => value.to_string(),
        }
    }
}

/// Samples of one range of numbers, stored as one object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShardRef {
    pub number: u64,
    pub sha256: String,
    pub samples: u64,
}

/// The exact content of a version: an object named by its checksum.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub header: Header,
    pub shards: Vec<ShardRef>,
}

/// A frozen version. It never changes; whoever names it gets the same
/// samples, annotations and images.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionRecord {
    /// `v0001`, counted per dataset.
    pub id: String,
    pub dataset: String,
    pub created: String,
    pub author: String,
    pub message: String,
    /// The version its draft began from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub parent: Option<String>,
    /// SHA-256 of the manifest, in hex.
    pub manifest: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// Samples whose images are outside the dataset: whether they are still
    /// there is checked when they are used.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub linked: u64,
}

impl VersionRecord {
    /// What a study, a model or a report writes down to name the version.
    pub fn link(&self, name: &str) -> ResourceLink {
        ResourceLink {
            kind: "dataset".into(),
            name: name.into(),
            version: Some(format!("{}/{}", self.dataset, self.id)),
            checksum: Some(format!("sha256:{}", self.manifest)),
            path: None,
        }
    }
}

/// The file that makes a folder a dataset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainFile {
    pub format: String,
    pub format_version: u32,
    /// The dataset's identity: kept when its folder or name changes.
    pub id: String,
    pub created: String,
    /// The version of another dataset it was branched from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branched_from: Option<ResourceLink>,
    /// Where its objects are, when not in its folder: a storage an
    /// extension registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<StorageChoice>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageChoice {
    pub id: String,
    #[serde(default)]
    pub parameters: Parameters,
}

/// Who makes a change. A program acting for someone has fewer rights: it
/// cannot replace what a person confirmed and cannot unlock a partition.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    #[serde(default)]
    pub agent: bool,
}

impl Author {
    pub fn person(name: &str) -> Self {
        Self {
            name: name.into(),
            agent: false,
        }
    }

    pub fn agent(name: &str) -> Self {
        Self {
            name: name.into(),
            agent: true,
        }
    }
}

/// What a line of the journal does.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    #[default]
    Change,
    Undo,
    Redo,
}

/// One change of the draft: what is there afterwards, not how it came
/// about, so that reading the journal needs no code of the operation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub kind: EntryKind,
    pub at: String,
    pub by: Author,
    pub summary: String,
    /// When more of it changed than the two numbers below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<Box<Header>>,
    pub next_sample: u64,
    pub next_annotation: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<Sample>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<SampleId>,
}
