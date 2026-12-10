//! Writing and reading persistent resources (ADR 0042).
//!
//! The registry knows how a type's values become files
//! ([`ov_core::persistence`]); this module puts those files on disk and
//! takes them back. Every host (CLI, MCP, the desktop session) goes
//! through it, so the rules are the same everywhere:
//!
//! - The destination is explicit and its folder must exist; the main
//!   file's name ends with the format's suffix.
//! - Nothing is replaced unless the caller says so ([`Overwrite`]).
//! - Files are written to temporary names and renamed into place, the main
//!   file last, so a reader never sees a main file whose companions are
//!   missing.
//! - The written files are read back and decoded, and their checksum
//!   compared with the value's, before the export is reported.
//! - All files of one resource together stay within the format's bound.

use std::path::{Path, PathBuf};

use ov_core::{
    Registry, ResourceError, ResourceFile, ResourceFormat, ResourceFormatDefinition,
    ResourceSummary, TypeId, Value, read_resource,
};
use serde::Serialize;

/// Whether an export may replace existing files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overwrite {
    /// Refuse (`resource-exists`) when any file of the resource exists.
    Refuse,
    /// Replace existing files.
    Replace,
}

/// A resource as written or read: what it is, where its files are and
/// what it holds.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResourceInfo {
    /// The type of the value.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub ty: TypeId,
    pub format: ResourceFormat,
    /// The version of the files (the format's when written here).
    pub version: u32,
    /// Every file, the main file first.
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub files: Vec<PathBuf>,
    /// Their size together.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub summary: ResourceSummary,
}

fn format_for_value<'r>(
    registry: &'r Registry,
    value: &Value,
) -> Result<&'r ResourceFormatDefinition, ResourceError> {
    let ty = value.value_type();
    ty.id()
        .and_then(|id| registry.resource_format(id))
        .ok_or_else(|| {
            ResourceError::new(
                "no-resource-format",
                format!("values of type `{ty}` cannot be saved as files: no resource format is registered for it"),
            )
        })
}

/// The format of a file, from its suffix.
pub fn format_for_path<'r>(
    registry: &'r Registry,
    path: &Path,
) -> Result<&'r ResourceFormatDefinition, ResourceError> {
    registry.resource_format_for_path(path).ok_or_else(|| {
        let known: Vec<_> = registry
            .resource_formats()
            .map(|f| f.format.suffix.clone())
            .collect();
        ResourceError::new(
            "unknown-resource-format",
            format!(
                "`{}` does not end with the suffix of a known resource format ({})",
                path.display(),
                if known.is_empty() {
                    "none is registered".to_owned()
                } else {
                    known.join(", ")
                }
            ),
        )
    })
}

/// Saves `value` with its type's resource format, the main file at `path`.
///
/// Codes: `no-resource-format`, `wrong-file-suffix`,
/// `destination-missing`, `resource-exists`, `resource-too-large`,
/// `invalid-resource-name`, `write-failed`, `verification-failed`, and the
/// codec's own.
pub fn export_resource(
    registry: &Registry,
    value: &Value,
    path: &Path,
    overwrite: Overwrite,
) -> Result<ResourceInfo, ResourceError> {
    let definition = format_for_value(registry, value)?;
    let suffix = &definition.format.suffix;
    if !definition.matches(path) {
        return Err(ResourceError::new(
            "wrong-file-suffix",
            format!(
                "a {} file is named `….{}`; `{}` is not",
                definition.format.format,
                suffix.trim_start_matches('.'),
                path.display()
            ),
        ));
    }
    let folder = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !folder.is_dir() {
        return Err(ResourceError::new(
            "destination-missing",
            format!("the folder `{}` does not exist", folder.display()),
        ));
    }
    let files = definition.codec.encode(value, &definition.stem(path))?;
    check_files(definition, path, &files)?;
    let targets: Vec<PathBuf> = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if i == 0 {
                path.to_path_buf()
            } else {
                folder.join(&f.name)
            }
        })
        .collect();
    if overwrite == Overwrite::Refuse {
        if let Some(existing) = targets.iter().find(|t| t.exists()) {
            return Err(ResourceError::new(
                "resource-exists",
                format!(
                    "`{}` exists already; choose another name or replace it explicitly",
                    existing.display()
                ),
            ));
        }
    }
    write_all(&files, &targets)?;
    // Read back what was written: the same checksum, or the export failed.
    let read = read_resource(definition, path).map_err(|e| {
        ResourceError::new(
            "verification-failed",
            format!("the written files do not read back: {}", e.message),
        )
    })?;
    let summary = definition.codec.summarize(value);
    let reread = definition.codec.summarize(&read.value);
    if summary.checksum != reread.checksum {
        return Err(ResourceError::new(
            "verification-failed",
            format!(
                "the written files read back with checksum {:?}, not {:?}",
                reread.checksum, summary.checksum
            ),
        ));
    }
    Ok(ResourceInfo {
        ty: definition.ty.clone(),
        format: definition.format.clone(),
        version: read.version,
        files: targets,
        bytes: read.bytes,
        summary,
    })
}

fn check_files(
    definition: &ResourceFormatDefinition,
    path: &Path,
    files: &[ResourceFile],
) -> Result<(), ResourceError> {
    let main_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0u64;
    if files.is_empty() {
        return Err(ResourceError::new(
            "invalid-resource-name",
            "the format encoded no file",
        ));
    }
    for (i, file) in files.iter().enumerate() {
        let name = if i == 0 {
            main_name.as_str()
        } else {
            file.name.as_str()
        };
        if i > 0 && !ov_core::persistence::is_plain_file_name(name) {
            return Err(ResourceError::new(
                "invalid-resource-name",
                format!("the format names a companion file `{name}` outside the folder"),
            ));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(ResourceError::new(
                "invalid-resource-name",
                format!("the format writes `{name}` twice"),
            ));
        }
        total += file.bytes.len() as u64;
    }
    if total > definition.format.max_bytes {
        return Err(ResourceError::new(
            "resource-too-large",
            format!(
                "the resource has {total} bytes; {} allows at most {}",
                definition.format.format, definition.format.max_bytes
            ),
        ));
    }
    Ok(())
}

/// Writes every file under a temporary name, then renames them into place,
/// companions first and the main file last. Temporary files are removed
/// on failure.
fn write_all(files: &[ResourceFile], targets: &[PathBuf]) -> Result<(), ResourceError> {
    let temporary = |target: &Path| {
        let mut name = target
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(format!(".{}.tmp", std::process::id()));
        target.with_file_name(name)
    };
    let staged: Vec<PathBuf> = targets.iter().map(|t| temporary(t)).collect();
    let clean = |paths: &[PathBuf]| {
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
    };
    for (file, path) in files.iter().zip(&staged) {
        if let Err(e) = std::fs::write(path, &file.bytes) {
            clean(&staged);
            return Err(ResourceError::new(
                "write-failed",
                format!("cannot write `{}`: {e}", path.display()),
            ));
        }
    }
    let order: Vec<usize> = (1..files.len()).chain(std::iter::once(0)).collect();
    for i in order {
        if let Err(e) = std::fs::rename(&staged[i], &targets[i]) {
            clean(&staged);
            return Err(ResourceError::new(
                "write-failed",
                format!("cannot write `{}`: {e}", targets[i].display()),
            ));
        }
    }
    Ok(())
}

/// Reads the resource whose main file is `path`, its format chosen by the
/// file's suffix; see [`ov_core::read_resource`] for the checks.
pub fn import_resource(
    registry: &Registry,
    path: &Path,
) -> Result<(Value, ResourceInfo), ResourceError> {
    let definition = format_for_path(registry, path)?;
    let read = read_resource(definition, path)?;
    let info = ResourceInfo {
        ty: definition.ty.clone(),
        format: definition.format.clone(),
        version: read.version,
        files: read.files,
        bytes: read.bytes,
        summary: definition.codec.summarize(&read.value),
    };
    Ok((read.value, info))
}

/// What a resource file holds, after reading and checking it completely
/// (integrity included); the value itself is dropped.
pub fn inspect_resource(registry: &Registry, path: &Path) -> Result<ResourceInfo, ResourceError> {
    import_resource(registry, path).map(|(_, info)| info)
}
