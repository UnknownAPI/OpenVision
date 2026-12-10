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
}

/// The node that loads a resource file in a workflow and the input that
/// takes its path. Frontends add it to reference a saved resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceLoader {
    pub node: NodeTypeId,
    pub path: PortId,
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
}

/// A resource format as registered (`Registrar::register_resource_format`).
#[derive(Clone)]
pub struct ResourceFormatDefinition {
    pub ty: TypeId,
    pub format: ResourceFormat,
    pub codec: Arc<dyn ResourceCodec>,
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
            },
            codec,
        }
    }

    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.format.max_bytes = max_bytes;
        self
    }

    /// The node that loads such a file in a workflow, and its path input.
    pub fn with_loader(mut self, node: NodeTypeId, path: PortId) -> Self {
        self.format.loader = Some(ResourceLoader { node, path });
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
