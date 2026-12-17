//! Datasets: named collections of image files with stable sample
//! identities, tags and an expected classification.
//!
//! A dataset is its own file (`name.ovdata.json`), independent of any
//! workflow: a workflow never holds images or sample lists. The manifest
//! refers to image files; it never copies them. A path inside the
//! manifest's folder is stored relative to it (the folder can be moved or
//! shared as a whole), any other path is stored absolute (a linked external
//! file, not portable). A file that is gone stays a sample and is reported
//! as missing.
//!
//! Sample ids (`s000001`, …) are given once and never reused, also after a
//! sample is removed, so results, ground truth and later annotations can
//! refer to them. The expected classification is ground truth entered by a
//! person; nothing a run produces is written into it.
//!
//! Besides the good/defective classification a dataset may define its own
//! inspection outcomes ([`OutcomeDefinition`]: good, to clean, unknown …)
//! and give each sample the outcome expected of it. A batch classifies
//! through a workflow output that names one of them (see `batch`). A
//! manifest that uses outcomes is format version 2; one that does not is
//! still written as version 1, which older builds read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DATASET_FORMAT: &str = "openvision.dataset";
pub const DATASET_FORMAT_VERSION: u32 = 2;
/// Most outcome definitions a dataset holds.
pub const MAX_OUTCOMES: usize = 64;
/// File name suffix of dataset manifests.
pub const DATASET_SUFFIX: &str = ".ovdata.json";
/// Most samples a dataset holds.
pub const MAX_SAMPLES: usize = 100_000;
/// Longest dataset description kept.
pub const MAX_DESCRIPTION: usize = 2000;
/// Longest tag, name or metadata entry kept.
pub const MAX_TEXT: usize = 200;
/// File extensions imported from a folder (lower case).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "bmp", "jpeg", "jpg", "pbm", "pgm", "png", "pnm", "ppm", "tif", "tiff",
];

/// A sample's stable identity within its dataset.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SampleId(pub String);

impl SampleId {
    fn numbered(n: u64) -> Self {
        Self(format!("s{n:06}"))
    }
}

impl std::fmt::Display for SampleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a person says a sample is: ground truth, never a prediction.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expected {
    #[default]
    Unknown,
    Good,
    Defective,
}

impl Expected {
    fn is_unknown(&self) -> bool {
        *self == Expected::Unknown
    }
}

pub use ov_core::data::Acceptance;

/// An inspection outcome an application defines (good, bad, to clean,
/// unknown …). A workflow classifies a part by publishing the outcome's
/// `id`; "unknown" or "manual review" are ordinary, valid outcomes, unlike
/// a failed run.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeDefinition {
    /// Stable identifier: lower-case letters, digits, `_` and `-`.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// A CSS colour (`#rrggbb`) frontends show the outcome in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
    /// Where it is listed; ties keep the definition order.
    #[serde(default)]
    pub order: i32,
    /// Higher is worse; 0 for an outcome that needs nothing done.
    #[serde(default)]
    pub severity: u32,
    /// The code an application routes parts of this outcome by (a reject
    /// bin, a cleaning station). Never interpreted by OpenVision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub routing: Option<String>,
    #[serde(default)]
    pub acceptance: Acceptance,
}

/// Whether `id` may name an outcome.
pub fn valid_outcome_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// One image of a dataset.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub id: SampleId,
    /// Relative to the manifest's folder, with `/`; absolute for a linked
    /// file outside it.
    pub path: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Expected::is_unknown")]
    pub expected: Expected,
    /// The id of the outcome a person says the sample has (ground truth,
    /// one of the dataset's `outcomes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expected_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
    /// [`ov_engine::fnv1a64`] of the file when it was imported: tells that
    /// the file was replaced since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checksum: Option<String>,
}

/// A dataset manifest.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The outcomes this dataset's parts are classified into, if any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<OutcomeDefinition>,
    /// In import order.
    pub samples: Vec<Sample>,
    /// The number the next sample id gets; ids are never reused.
    pub next_id: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DatasetFile {
    format: String,
    format_version: u32,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outcomes: Vec<OutcomeDefinition>,
    next_id: u64,
    samples: Vec<Sample>,
}

/// Largest thumbnail edge ([`OpenDataset::thumbnail`]).
pub const MAX_THUMBNAIL: u32 = 256;

/// Why a dataset could not be read, written or changed.
#[derive(Debug, thiserror::Error)]
pub enum DatasetError {
    #[error("cannot read or write `{path}`: {message}")]
    Io { path: PathBuf, message: String },
    #[error("`{path}` is not a dataset: {message}")]
    Format { path: PathBuf, message: String },
    #[error("there is no sample `{0}`")]
    UnknownSample(SampleId),
    #[error("a dataset holds at most {MAX_SAMPLES} samples")]
    TooManySamples,
    #[error("{0}")]
    Invalid(String),
}

impl DatasetError {
    pub fn code(&self) -> &'static str {
        match self {
            DatasetError::Io { .. } => "dataset-io",
            DatasetError::Format { .. } => "dataset-format",
            DatasetError::UnknownSample(_) => "unknown-sample",
            DatasetError::TooManySamples => "dataset-too-large",
            DatasetError::Invalid(_) => "dataset-invalid",
        }
    }
}

/// Which samples to list ([`Dataset::filter`]); every condition given must hold.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SampleFilter {
    /// Samples carrying this tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expected: Option<Expected>,
    /// Case-insensitive text in the name or path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<String>,
}

fn bounded(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// `path` as a manifest stores it: relative to `folder` with `/` when it
/// lies inside it, absolute otherwise.
pub fn stored_path(folder: &Path, path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        folder.join(path)
    };
    match absolute.strip_prefix(folder) {
        Ok(relative) => relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => absolute.to_string_lossy().replace('\\', "/"),
    }
}

impl Dataset {
    pub fn new(name: &str) -> Self {
        Self {
            name: bounded(name),
            description: String::new(),
            outcomes: Vec::new(),
            samples: Vec::new(),
            next_id: 1,
        }
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let file: DatasetFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.format != DATASET_FORMAT {
            return Err(format!(
                "expected format `{DATASET_FORMAT}`, found `{}`",
                file.format
            ));
        }
        if !(1..=DATASET_FORMAT_VERSION).contains(&file.format_version) {
            return Err(format!(
                "dataset format version {} is not supported (this build reads version {DATASET_FORMAT_VERSION})",
                file.format_version
            ));
        }
        if file.samples.len() > MAX_SAMPLES {
            return Err(format!("more than {MAX_SAMPLES} samples"));
        }
        let mut seen = BTreeSet::new();
        for sample in &file.samples {
            if !seen.insert(&sample.id) {
                return Err(format!("sample id `{}` appears twice", sample.id));
            }
        }
        let dataset = Self {
            name: file.name,
            description: file.description,
            outcomes: file.outcomes,
            samples: file.samples,
            next_id: file.next_id.max(1),
        };
        dataset.check_outcomes()?;
        Ok(dataset)
    }

    /// Outcome ids are valid and unique, and every expected outcome is defined.
    fn check_outcomes(&self) -> Result<(), String> {
        if self.outcomes.len() > MAX_OUTCOMES {
            return Err(format!("more than {MAX_OUTCOMES} outcomes"));
        }
        let mut ids = BTreeSet::new();
        for outcome in &self.outcomes {
            if !valid_outcome_id(&outcome.id) {
                return Err(format!(
                    "`{}` is not an outcome id (lower-case letters, digits, `_` and `-`)",
                    outcome.id
                ));
            }
            if !ids.insert(outcome.id.as_str()) {
                return Err(format!("outcome `{}` is defined twice", outcome.id));
            }
        }
        for sample in &self.samples {
            if let Some(id) = &sample.expected_outcome {
                if !ids.contains(id.as_str()) {
                    return Err(format!(
                        "sample `{}` expects outcome `{id}`, which the dataset does not define",
                        sample.id
                    ));
                }
            }
        }
        Ok(())
    }

    /// The outcome definitions in the order they are listed.
    pub fn outcomes_in_order(&self) -> Vec<&OutcomeDefinition> {
        let mut sorted: Vec<&OutcomeDefinition> = self.outcomes.iter().collect();
        sorted.sort_by_key(|o| o.order);
        sorted
    }

    /// Whether the manifest needs format version 2.
    fn uses_outcomes(&self) -> bool {
        !self.outcomes.is_empty() || self.samples.iter().any(|s| s.expected_outcome.is_some())
    }

    /// Deterministic: fields in a fixed order, samples in import order,
    /// LF and a trailing newline.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        let file = DatasetFile {
            format: DATASET_FORMAT.to_owned(),
            format_version: if self.uses_outcomes() { 2 } else { 1 },
            name: self.name.clone(),
            description: self.description.clone(),
            outcomes: self.outcomes.clone(),
            next_id: self.next_id,
            samples: self.samples.clone(),
        };
        let mut text = serde_json::to_string_pretty(&file)?;
        text.push('\n');
        Ok(text)
    }

    pub fn load(path: &Path) -> Result<Self, DatasetError> {
        let text = std::fs::read_to_string(path).map_err(|e| DatasetError::Io {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        Self::from_json(&text).map_err(|message| DatasetError::Format {
            path: path.to_path_buf(),
            message,
        })
    }

    /// Writes the manifest; the file is replaced, never left half written.
    pub fn save(&self, path: &Path) -> Result<(), DatasetError> {
        let io = |e: std::io::Error| DatasetError::Io {
            path: path.to_path_buf(),
            message: e.to_string(),
        };
        let text = self
            .to_json()
            .map_err(|e| DatasetError::Invalid(e.to_string()))?;
        ov_engine::write_replacing(path, &text).map_err(io)
    }

    pub fn sample(&self, id: &SampleId) -> Result<&Sample, DatasetError> {
        self.samples
            .iter()
            .find(|sample| &sample.id == id)
            .ok_or_else(|| DatasetError::UnknownSample(id.clone()))
    }

    fn sample_mut(&mut self, id: &SampleId) -> Result<&mut Sample, DatasetError> {
        self.samples
            .iter_mut()
            .find(|sample| &sample.id == id)
            .ok_or_else(|| DatasetError::UnknownSample(id.clone()))
    }

    /// Where a sample's file is: its stored path resolved against `folder`,
    /// the manifest's folder.
    pub fn resolve(folder: &Path, sample: &Sample) -> PathBuf {
        let path = Path::new(&sample.path);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            folder.join(path)
        }
    }

    /// Adds image files as samples, in the order given. A file already in
    /// the dataset (same stored path) is skipped. Files are not copied; a
    /// file that cannot be read is still added, without a checksum.
    /// Returns the ids of the new samples.
    pub fn import_files(
        &mut self,
        folder: &Path,
        files: &[PathBuf],
    ) -> Result<Vec<SampleId>, DatasetError> {
        let mut known: BTreeSet<String> = self.samples.iter().map(|s| s.path.clone()).collect();
        let mut added = Vec::new();
        for file in files {
            let path = stored_path(folder, file);
            if !known.insert(path.clone()) {
                continue;
            }
            if self.samples.len() >= MAX_SAMPLES {
                return Err(DatasetError::TooManySamples);
            }
            let id = SampleId::numbered(self.next_id);
            self.next_id += 1;
            let resolved = if file.is_absolute() {
                file.clone()
            } else {
                folder.join(file)
            };
            let name = resolved
                .file_stem()
                .map(|stem| bounded(&stem.to_string_lossy()))
                .unwrap_or_else(|| id.0.clone());
            let checksum = ov_engine::file_hash(&resolved).ok().flatten();
            self.samples.push(Sample {
                id: id.clone(),
                path,
                name,
                tags: BTreeSet::new(),
                expected: Expected::Unknown,
                expected_outcome: None,
                metadata: BTreeMap::new(),
                checksum,
            });
            added.push(id);
        }
        Ok(added)
    }

    /// Adds the image files directly in `source` (not in its subfolders),
    /// sorted by file name, as [`Dataset::import_files`] does.
    pub fn import_folder(
        &mut self,
        folder: &Path,
        source: &Path,
    ) -> Result<Vec<SampleId>, DatasetError> {
        let entries = std::fs::read_dir(source).map_err(|e| DatasetError::Io {
            path: source.to_path_buf(),
            message: e.to_string(),
        })?;
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .filter(|path| {
                path.extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
            })
            .collect();
        files.sort();
        self.import_files(folder, &files)
    }

    /// Removes samples. Their ids are not given again.
    pub fn remove(&mut self, ids: &[SampleId]) -> Result<(), DatasetError> {
        for id in ids {
            self.sample(id)?;
        }
        self.samples.retain(|sample| !ids.contains(&sample.id));
        Ok(())
    }

    /// Sets what a person says a sample is.
    pub fn set_expected(&mut self, id: &SampleId, expected: Expected) -> Result<(), DatasetError> {
        self.sample_mut(id)?.expected = expected;
        Ok(())
    }

    /// Adds (`present`) or removes a tag. Tags are trimmed and non-empty.
    pub fn set_tag(&mut self, id: &SampleId, tag: &str, present: bool) -> Result<(), DatasetError> {
        let tag = bounded(tag);
        if tag.is_empty() {
            return Err(DatasetError::Invalid("a tag cannot be empty".into()));
        }
        let sample = self.sample_mut(id)?;
        if present {
            sample.tags.insert(tag);
        } else {
            sample.tags.remove(&tag);
        }
        Ok(())
    }

    pub fn rename(&mut self, id: &SampleId, name: &str) -> Result<(), DatasetError> {
        let name = bounded(name);
        if name.is_empty() {
            return Err(DatasetError::Invalid("a name cannot be empty".into()));
        }
        self.sample_mut(id)?.name = name;
        Ok(())
    }

    /// The samples `filter` selects, in dataset order.
    pub fn filter(&self, filter: &SampleFilter) -> Vec<&Sample> {
        let text = filter.text.as_ref().map(|t| t.to_lowercase());
        self.samples
            .iter()
            .filter(|s| filter.tag.as_ref().is_none_or(|tag| s.tags.contains(tag)))
            .filter(|s| filter.expected.is_none_or(|e| s.expected == e))
            .filter(|s| {
                text.as_ref().is_none_or(|t| {
                    s.name.to_lowercase().contains(t) || s.path.to_lowercase().contains(t)
                })
            })
            .collect()
    }

    /// The sample `step` places after (positive) or before `id` in dataset
    /// order, stopping at the ends.
    pub fn neighbour(&self, id: &SampleId, step: isize) -> Result<&Sample, DatasetError> {
        let at = self
            .samples
            .iter()
            .position(|s| &s.id == id)
            .ok_or_else(|| DatasetError::UnknownSample(id.clone()))?;
        let last = self.samples.len().saturating_sub(1);
        let to = at.saturating_add_signed(step).min(last);
        Ok(&self.samples[to])
    }

    /// Samples whose file is gone, and those whose file changed since it
    /// was imported.
    pub fn check_files(&self, folder: &Path) -> FileCheck {
        let mut check = FileCheck::default();
        for sample in &self.samples {
            match ov_engine::file_hash(&Self::resolve(folder, sample)) {
                Ok(Some(hash)) => {
                    if sample.checksum.as_ref().is_some_and(|c| c != &hash) {
                        check.changed.push(sample.id.clone());
                    }
                }
                Ok(None) | Err(_) => check.missing.push(sample.id.clone()),
            }
        }
        check
    }
}

/// What [`Dataset::check_files`] found.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FileCheck {
    pub missing: Vec<SampleId>,
    pub changed: Vec<SampleId>,
}

/// One change to a dataset, as a frontend sends it ([`Dataset::apply`]).
/// A dataset has no undo history: each change is saved as it is made.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DatasetEdit {
    ImportFiles {
        files: Vec<String>,
    },
    ImportFolder {
        folder: String,
    },
    Remove {
        samples: Vec<SampleId>,
    },
    SetExpected {
        sample: SampleId,
        expected: Expected,
    },
    /// Replaces the outcome definitions; fails if a sample expects an
    /// outcome that is no longer defined.
    SetOutcomes {
        outcomes: Vec<OutcomeDefinition>,
    },
    /// Sets or clears the outcome a sample is expected to have.
    SetExpectedOutcome {
        sample: SampleId,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        outcome: Option<String>,
    },
    SetTag {
        sample: SampleId,
        tag: String,
        present: bool,
    },
    Rename {
        sample: SampleId,
        name: String,
    },
    Describe {
        name: String,
        description: String,
    },
}

/// An open dataset as a frontend shows it: the manifest, where each sample's
/// file is, and which files are missing or changed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DatasetView {
    pub path: String,
    pub dataset: Dataset,
    /// Each sample's file, absolute, as a workflow input receives it.
    pub files: BTreeMap<SampleId, String>,
    pub check: FileCheck,
}

/// The folder a manifest's relative paths start from, absolute: a sample's
/// file is handed to a workflow, which resolves relative paths against its
/// own directory, not against the current one.
pub fn dataset_folder(manifest: &Path) -> PathBuf {
    let folder = manifest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    std::path::absolute(&folder).unwrap_or(folder)
}

impl Dataset {
    /// Applies one change; on error nothing has changed. Returns the ids
    /// of samples added.
    pub fn apply(
        &mut self,
        folder: &Path,
        edit: DatasetEdit,
    ) -> Result<Vec<SampleId>, DatasetError> {
        let mut changed = self.clone();
        let added = match edit {
            DatasetEdit::ImportFiles { files } => {
                let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
                changed.import_files(folder, &files)?
            }
            DatasetEdit::ImportFolder { folder: source } => {
                changed.import_folder(folder, Path::new(&source))?
            }
            DatasetEdit::Remove { samples } => {
                changed.remove(&samples)?;
                Vec::new()
            }
            DatasetEdit::SetExpected { sample, expected } => {
                changed.set_expected(&sample, expected)?;
                Vec::new()
            }
            DatasetEdit::SetOutcomes { outcomes } => {
                changed.outcomes = outcomes;
                changed.check_outcomes().map_err(DatasetError::Invalid)?;
                Vec::new()
            }
            DatasetEdit::SetExpectedOutcome { sample, outcome } => {
                changed.sample_mut(&sample)?.expected_outcome = outcome;
                changed.check_outcomes().map_err(DatasetError::Invalid)?;
                Vec::new()
            }
            DatasetEdit::SetTag {
                sample,
                tag,
                present,
            } => {
                changed.set_tag(&sample, &tag, present)?;
                Vec::new()
            }
            DatasetEdit::Rename { sample, name } => {
                changed.rename(&sample, &name)?;
                Vec::new()
            }
            DatasetEdit::Describe { name, description } => {
                let name = bounded(&name);
                if name.is_empty() {
                    return Err(DatasetError::Invalid("a dataset needs a name".into()));
                }
                changed.name = name;
                changed.description = description.chars().take(MAX_DESCRIPTION).collect();
                Vec::new()
            }
        };
        *self = changed;
        Ok(added)
    }

    /// What a frontend shows of this dataset, saved at `path`.
    pub fn view(&self, path: &Path) -> DatasetView {
        let folder = dataset_folder(path);
        DatasetView {
            path: path.to_string_lossy().into_owned(),
            files: self
                .samples
                .iter()
                .map(|s| {
                    (
                        s.id.clone(),
                        Self::resolve(&folder, s).to_string_lossy().into_owned(),
                    )
                })
                .collect(),
            check: self.check_files(&folder),
            dataset: self.clone(),
        }
    }
}

/// A dataset open in a frontend, kept in step with its manifest: every
/// change is saved as it is made, and a change that cannot be saved is not
/// made.
#[derive(Clone, Debug)]
pub struct OpenDataset {
    path: PathBuf,
    dataset: Dataset,
}

impl OpenDataset {
    /// Creates a manifest at `path`. An existing file is not replaced.
    pub fn create(path: &Path, name: &str) -> Result<Self, DatasetError> {
        if path.exists() {
            return Err(DatasetError::Io {
                path: path.to_path_buf(),
                message: "a file of that name exists; open it instead".into(),
            });
        }
        let dataset = Dataset::new(name);
        if dataset.name.is_empty() {
            return Err(DatasetError::Invalid("a dataset needs a name".into()));
        }
        dataset.save(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            dataset,
        })
    }

    pub fn open(path: &Path) -> Result<Self, DatasetError> {
        Ok(Self {
            path: path.to_path_buf(),
            dataset: Dataset::load(path)?,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn folder(&self) -> PathBuf {
        dataset_folder(&self.path)
    }

    pub fn dataset(&self) -> &Dataset {
        &self.dataset
    }

    pub fn view(&self) -> DatasetView {
        self.dataset.view(&self.path)
    }

    /// A small picture of a sample's file: the image read by `read` (the
    /// host's reader, as the session knows no file format), reduced to at
    /// most `max` pixels on its longer edge and encoded as a preview
    /// ([`crate::encode_preview`]).
    pub fn thumbnail(
        &self,
        sample: &SampleId,
        max: u32,
        read: &dyn Fn(&Path) -> Result<ov_core::Image, String>,
    ) -> Result<Vec<u8>, DatasetError> {
        thumbnail(&self.sample_file(sample)?, max, read)
    }

    /// The file of a sample, absolute.
    pub fn sample_file(&self, sample: &SampleId) -> Result<PathBuf, DatasetError> {
        let found = self
            .dataset
            .samples
            .iter()
            .find(|s| &s.id == sample)
            .ok_or_else(|| DatasetError::UnknownSample(sample.clone()))?;
        Ok(Dataset::resolve(&self.folder(), found))
    }
}

/// A thumbnail of an image file ([`OpenDataset::thumbnail`]), for hosts
/// that resolve the file first and read it without holding the dataset.
pub fn thumbnail(
    path: &Path,
    max: u32,
    read: &dyn Fn(&Path) -> Result<ov_core::Image, String>,
) -> Result<Vec<u8>, DatasetError> {
    let image = read(path).map_err(|message| DatasetError::Io {
        path: path.to_path_buf(),
        message,
    })?;
    Ok(crate::encode_preview(&image, max.clamp(1, MAX_THUMBNAIL)))
}

impl OpenDataset {
    /// Applies and saves one change; on error neither the dataset nor the
    /// file has changed.
    pub fn edit(&mut self, edit: DatasetEdit) -> Result<Vec<SampleId>, DatasetError> {
        let mut changed = self.dataset.clone();
        let added = changed.apply(&self.folder(), edit)?;
        changed.save(&self.path)?;
        self.dataset = changed;
        Ok(added)
    }
}
