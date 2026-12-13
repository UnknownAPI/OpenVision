//! Persistent resources: values saved as files and read back (ADR 0042).
//!
//! An extension that owns a type can register a [`ResourceFormatDefinition`]
//! for it: an identity and version for its files, a file suffix, a size
//! bound, optionally the node that loads such a file in a workflow, and a
//! [`ResourceCodec`] that turns a value into named files and back.
//!
//! A codec never touches the file system. It encodes into memory and
//! decodes from bytes it is handed; the host does the reading and writing
//! (`ov_engine::export_resource`, [`read_resource`]). Only the host decides
//! where files go, whether one may be replaced and how large they may be,
//! and a file never names another file outside its own folder.
//!
//! What is persistent is a value. A run's resources ([`crate::Resources`]),
//! images retained for inspection and caches derived at run time are not:
//! they belong to a host or a run and are never written by this module.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use crate::id::{NodeTypeId, PortId, TypeId};
use crate::value::Value;

/// A file of an encoded resource: a plain file name (no folder) and its
/// content. The first file of an encoding is the main one, the file a
/// person or a workflow names; the others sit beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Why a resource could not be written, read or checked, with a stable
/// kebab-case code (listed in docs/execution-model.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceError {
    pub code: &'static str,
    pub message: String,
}

impl ResourceError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ResourceError {}

/// What a person or program learns about a resource without using it:
/// its name, a checksum of its content and a few facts, as text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checksum: Option<String>,
    /// Facts for people, in a stable order (`template: 76×76 gray8`).
    pub details: BTreeMap<String, String>,
    /// Facts with rows (a model's inputs and outputs, labels …), shown as
    /// tables by any frontend without knowing the type (SDK 0.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<SummaryTable>>"))]
    pub tables: Vec<SummaryTable>,
}

/// The most rows one [`SummaryTable`] keeps; a longer table says how many
/// rows it had in `total_rows`.
pub const MAX_SUMMARY_ROWS: usize = 2048;

/// Something two resources of one format differ in, for people.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ResourceDifference {
    /// `plus`, `template`, `row 3 of Inputs`.
    pub what: String,
    /// Absent: only the other one has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub after: Option<String>,
    /// What it means, where the format knows: `accepts more`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub meaning: Option<String>,
}

/// A table of a [`ResourceSummary`]: text cells, one row per item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SummaryTable {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// How many rows there were before [`MAX_SUMMARY_ROWS`] cut them.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total_rows: u64,
}

impl SummaryTable {
    /// A table of `rows`, at most [`MAX_SUMMARY_ROWS`] of them kept.
    pub fn new(
        title: impl Into<String>,
        columns: &[&str],
        rows: impl IntoIterator<Item = Vec<String>>,
    ) -> Self {
        let mut kept = Vec::new();
        let mut total = 0u64;
        for row in rows {
            total += 1;
            if kept.len() < MAX_SUMMARY_ROWS {
                kept.push(row);
            }
        }
        Self {
            title: title.into(),
            columns: columns.iter().map(|c| (*c).to_string()).collect(),
            rows: kept,
            total_rows: total,
        }
    }
}

/// What a source file must look like for a format to be created from it
/// ([`ResourceSource`]) and the options it takes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceSourceDescription {
    /// What source file names end with (`.onnx`); empty: any.
    pub suffixes: Vec<String>,
    pub description: String,
    /// A JSON Schema (`"type": "object"`) of the options; frontends build
    /// their form from it.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub options: serde_json::Value,
    /// Named sets of options an extension offers (SDK 0.11): a starting
    /// point a person sees in full and edits, never a hidden default.
    pub presets: Vec<SourcePreset>,
}

// JSON from serde_json holds no NaN: equality is total.
impl Eq for ResourceSourceDescription {}

/// A named set of options for a [`ResourceSource`] (SDK 0.11): for example
/// the verified preprocessing of a model family. Applying one fills the
/// options; what is created records the options, not the preset.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SourcePreset {
    /// Stable within the format (`squeezenet_caffe`).
    pub id: String,
    pub name: String,
    /// What it is for and where its values come from.
    pub description: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub options: serde_json::Value,
}

impl SourcePreset {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        options: serde_json::Value,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            options,
        }
    }
}

/// What [`ResourceSource::starter`] is handed: the resource as the
/// workflow will name it, and its value.
pub struct StarterRequest<'a> {
    /// The resource file's path relative to the workflow (`models/x.ovmodel.json`).
    pub path: &'a str,
    pub value: &'a Value,
}

/// What a [`ResourceSource`] is handed: the source file's name and bytes,
/// the options, a bounded reader of plain-named files beside the source,
/// and the inference backends (a model is described through one).
pub struct SourceRequest<'a> {
    pub file_name: &'a str,
    pub bytes: Vec<u8>,
    pub options: &'a serde_json::Value,
    /// Reads a plain-named file beside the source; the host bounds what it
    /// reads in total by the format's `max_bytes`.
    pub companion: CompanionFiles,
    pub backends: &'a crate::InferenceBackends,
}

/// A bounded reader of plain-named files beside a source file.
pub type CompanionFiles = Arc<dyn Fn(&str) -> Result<Vec<u8>, ResourceError> + Send + Sync>;

/// Creates a value of a format's type from a source file of another kind
/// (a model file becoming a model resource, ADR 0057). Like a codec it
/// never touches the file system: the host reads the source and the files
/// it names, within the format's size bound, and writes the result with
/// the format's codec. Must refuse what it cannot use rather than guess.
pub trait ResourceSource: Send + Sync {
    fn create(&self, request: &mut SourceRequest<'_>) -> Result<Value, ResourceError>;

    /// A workflow (canonical JSON) that uses a resource of this format on
    /// its own, to test it: for a model, preprocessing, inference and the
    /// decoder its resource records (SDK 0.11). `None`: the format offers
    /// none. It is an ordinary workflow the host validates and the person
    /// saves and edits; it carries no permission.
    fn starter(
        &self,
        request: &StarterRequest<'_>,
    ) -> Option<Result<serde_json::Value, ResourceError>> {
        let _ = request;
        None
    }
}

/// Turns values of one type into files and back. Implementations must be
/// deterministic (the same value encodes to the same bytes), must refuse
/// what they cannot read with a [`ResourceError`] rather than guess, and
/// must verify any integrity information the files carry.
pub trait ResourceCodec: Send + Sync {
    /// Encodes `value` (of the format's type). `stem` is the main file's
    /// name without the format's suffix, for naming companion files
    /// (`bracket` → `bracket.template.png`). The main file comes first.
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError>;

    /// The format version a main file declares, read without decoding the
    /// rest. The host refuses files newer than the format's version.
    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError>;

    /// Decodes a main file. `companion` reads a file beside it by plain
    /// file name; the host bounds what it reads.
    fn decode(
        &self,
        main: &[u8],
        companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError>;

    /// What to show about a value of the type.
    fn summarize(&self, value: &Value) -> ResourceSummary;

    /// What is different between two values of this format, where it can say
    /// more than its summaries do (SDK 0.15). `None`: the summaries are
    /// compared.
    fn compare(&self, _before: &Value, _after: &Value) -> Option<Vec<ResourceDifference>> {
        None
    }
}

/// The node that loads a resource file in a workflow and the input that
/// takes its path. Frontends add it to reference a saved resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceLoader {
    pub node: NodeTypeId,
    pub path: PortId,
    /// Inputs of the loader that a reference fixes to what the file held
    /// when it was referenced (a model's version and checksum), so that a
    /// workflow keeps using exactly that resource (SDK 0.10, ADR 0057).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<ResourcePin>>"))]
    pub pins: Vec<ResourcePin>,
}

/// An input of a loader fixed from a resource's summary: `from` is
/// `checksum` (the summary's checksum) or a key of its details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourcePin {
    pub port: PortId,
    pub from: String,
}

impl ResourcePin {
    /// The value a summary gives the pinned input.
    pub fn value(&self, summary: &ResourceSummary) -> Option<String> {
        if self.from == "checksum" {
            summary.checksum.clone()
        } else {
            summary.details.get(&self.from).cloned()
        }
    }
}

/// What the catalog says about a type's resource format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceFormat {
    /// Identity of the file format (`openvision.pattern`).
    pub format: String,
    /// The newest version this build writes and reads.
    pub version: u32,
    /// What a main file's name ends with (`.ovpattern.json`).
    pub suffix: String,
    pub description: String,
    /// The most bytes all files of one resource may have together.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub loader: Option<ResourceLoader>,
    /// The files a resource of this format can be created from (SDK 0.10).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<ResourceSourceDescription>,
}

/// A resource format as registered (`Registrar::register_resource_format`).
#[derive(Clone)]
pub struct ResourceFormatDefinition {
    pub ty: TypeId,
    pub format: ResourceFormat,
    pub codec: Arc<dyn ResourceCodec>,
    /// Creates values from source files, when the format has a source.
    pub source: Option<Arc<dyn ResourceSource>>,
}

/// The default bound on the files of one resource: 256 MiB.
pub const DEFAULT_MAX_RESOURCE_BYTES: u64 = 256 * 1024 * 1024;

impl ResourceFormatDefinition {
    /// A format for values of `ty` in files ending with `suffix`, of at
    /// most [`DEFAULT_MAX_RESOURCE_BYTES`].
    pub fn new(
        ty: TypeId,
        format: impl Into<String>,
        version: u32,
        suffix: impl Into<String>,
        description: impl Into<String>,
        codec: Arc<dyn ResourceCodec>,
    ) -> Self {
        Self {
            ty,
            format: ResourceFormat {
                format: format.into(),
                version,
                suffix: suffix.into(),
                description: description.into(),
                max_bytes: DEFAULT_MAX_RESOURCE_BYTES,
                loader: None,
                source: None,
            },
            codec,
            source: None,
        }
    }

    /// Lets resources of this format be created from source files
    /// (`ov_engine::create_resource`).
    pub fn with_source(
        mut self,
        description: ResourceSourceDescription,
        source: Arc<dyn ResourceSource>,
    ) -> Self {
        self.format.source = Some(description);
        self.source = Some(source);
        self
    }

    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.format.max_bytes = max_bytes;
        self
    }

    /// The node that loads such a file in a workflow, and its path input.
    pub fn with_loader(mut self, node: NodeTypeId, path: PortId) -> Self {
        self.format.loader = Some(ResourceLoader {
            node,
            path,
            pins: Vec::new(),
        });
        self
    }

    /// An input of the loader that a reference fixes from the summary
    /// (`checksum` or a details key); after [`Self::with_loader`].
    pub fn with_pinned_input(mut self, port: PortId, from: impl Into<String>) -> Self {
        if let Some(loader) = self.format.loader.as_mut() {
            loader.pins.push(ResourcePin {
                port,
                from: from.into(),
            });
        }
        self
    }

    /// Whether a file name ends with the format's suffix (letter case
    /// ignored).
    pub fn matches(&self, path: &Path) -> bool {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let suffix = self.format.suffix.to_lowercase();
        name.len() > suffix.len() && name.ends_with(&suffix)
    }

    /// The file name of `path` without the format's suffix.
    pub fn stem(&self, path: &Path) -> String {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cut = name.len().saturating_sub(self.format.suffix.len());
        if self.matches(path) && name.is_char_boundary(cut) {
            name[..cut].to_owned()
        } else {
            name
        }
    }
}

impl fmt::Debug for ResourceFormatDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResourceFormatDefinition")
            .field("ty", &self.ty)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

/// Whether `name` is a plain file name: no folder, no parent, no drive.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && Path::new(name).file_name().is_some_and(|n| n == name)
}

/// A resource read from files ([`read_resource`]).
#[derive(Clone, Debug)]
pub struct ReadResource {
    pub value: Value,
    /// The version the main file declares.
    pub version: u32,
    /// Every file read, the main file first.
    pub files: Vec<PathBuf>,
    /// Their size together.
    pub bytes: u64,
}

/// Reads the resource whose main file is `path` with its format's codec:
/// files beside it only, all of them together at most the format's
/// `max_bytes`, and no main file newer than the format's version.
///
/// Codes: `resource-not-found`, `resource-unreadable`,
/// `resource-too-large`, `invalid-resource-name` (a file named a file
/// outside its folder), `incompatible-resource-version`, and whatever the
/// codec reports.
pub fn read_resource(
    definition: &ResourceFormatDefinition,
    path: &Path,
) -> Result<ReadResource, ResourceError> {
    let limit = definition.format.max_bytes;
    let mut used = 0u64;
    let mut files = Vec::new();
    let mut read = |file: &Path, used: &mut u64| -> Result<Vec<u8>, ResourceError> {
        let shown = file.display();
        let metadata = std::fs::metadata(file).map_err(|e| {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                "resource-not-found"
            } else {
                "resource-unreadable"
            };
            ResourceError::new(code, format!("cannot read `{shown}`: {e}"))
        })?;
        if !metadata.is_file() {
            return Err(ResourceError::new(
                "resource-unreadable",
                format!("`{shown}` is not a file"),
            ));
        }
        if used.saturating_add(metadata.len()) > limit {
            return Err(ResourceError::new(
                "resource-too-large",
                format!(
                    "`{shown}` would bring the resource over its limit of {limit} bytes ({})",
                    definition.format.format
                ),
            ));
        }
        let bytes = std::fs::read(file).map_err(|e| {
            ResourceError::new("resource-unreadable", format!("cannot read `{shown}`: {e}"))
        })?;
        *used += bytes.len() as u64;
        files.push(file.to_path_buf());
        Ok(bytes)
    };
    let main = read(path, &mut used)?;
    let version = definition.codec.version_of(&main)?;
    if version > definition.format.version {
        return Err(ResourceError::new(
            "incompatible-resource-version",
            format!(
                "`{}` is {} version {version}; this build reads up to version {}",
                path.display(),
                definition.format.format,
                definition.format.version
            ),
        ));
    }
    let folder = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    let value = definition.codec.decode(&main, &mut |name: &str| {
        if !is_plain_file_name(name) {
            return Err(ResourceError::new(
                "invalid-resource-name",
                format!(
                    "`{}` names `{name}`, which is not a file beside it",
                    path.display()
                ),
            ));
        }
        read(&folder.join(name), &mut used)
    })?;
    Ok(ReadResource {
        value,
        version,
        files,
        bytes: used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_file_names_have_no_folder() {
        for good in ["a.png", "bracket.template.png", "x"] {
            assert!(is_plain_file_name(good), "{good}");
        }
        for bad in [
            "", ".", "..", "../a.png", "a/b.png", "a\\b.png", "C:a.png", "/a.png",
        ] {
            assert!(!is_plain_file_name(bad), "{bad}");
        }
    }
}
