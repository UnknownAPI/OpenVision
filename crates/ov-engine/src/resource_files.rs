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

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ov_core::{
    Registry, ResourceDifference, ResourceError, ResourceFile, ResourceFormat,
    ResourceFormatDefinition, ResourceSummary, TypeId, Value, read_resource,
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
        // A companion file that holds exactly what would be written is no
        // conflict: a model file chosen as the source in the resource's own
        // folder becomes its companion unchanged (ADR 0057). The main file
        // always is.
        let identical = |file: &ResourceFile, target: &Path| {
            std::fs::metadata(target).is_ok_and(|m| m.len() == file.bytes.len() as u64)
                && std::fs::read(target).is_ok_and(|bytes| bytes == file.bytes)
        };
        if let Some(existing) = files
            .iter()
            .zip(&targets)
            .enumerate()
            .find(|(i, (file, t))| t.exists() && (*i == 0 || !identical(file, t)))
            .map(|(_, pair)| pair)
            .map(|(_, t)| t)
        {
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

/// Two resource files of one format.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ResourceComparison {
    pub before: ResourceInfo,
    pub after: ResourceInfo,
    pub differences: Vec<ResourceDifference>,
    /// The format compared the values itself. Otherwise only what the
    /// summaries say was compared, and equal summaries do not show equal
    /// values: look at the checksums.
    pub by_format: bool,
}

/// Compares two resource files of one format, read and checked completely.
pub fn compare_resources(
    registry: &Registry,
    before: &Path,
    after: &Path,
) -> Result<ResourceComparison, ResourceError> {
    let codec = &format_for_path(registry, before)?.codec;
    let (first, before) = import_resource(registry, before)?;
    let (second, after) = import_resource(registry, after)?;
    if before.format.format != after.format.format {
        return Err(ResourceError::new(
            "different-formats",
            format!(
                "{} and {} cannot be compared",
                before.format.format, after.format.format
            ),
        ));
    }
    // Code of an extension.
    let own = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        codec.compare(&first, &second)
    }))
    .map_err(|_| {
        ResourceError::new(
            "resource-comparison-panicked",
            format!(
                "comparing {} resources ended by a programming error",
                before.format.format
            ),
        )
    })?;
    let by_format = own.is_some();
    let differences = own.unwrap_or_else(|| summaries(&before.summary, &after.summary));
    Ok(ResourceComparison {
        before,
        after,
        differences,
        by_format,
    })
}

fn summaries(before: &ResourceSummary, after: &ResourceSummary) -> Vec<ResourceDifference> {
    let mut all = Vec::new();
    let mut note = |what: String, before: Option<String>, after: Option<String>| {
        if before != after {
            all.push(ResourceDifference {
                what,
                before,
                after,
                meaning: None,
            });
        }
    };
    note("name".into(), before.name.clone(), after.name.clone());
    let keys: BTreeSet<&String> = before.details.keys().chain(after.details.keys()).collect();
    for key in keys {
        let of = |s: &ResourceSummary| s.details.get(key).cloned();
        note(key.clone(), of(before), of(after));
    }
    let titles: BTreeSet<&String> = (before.tables.iter().chain(&after.tables))
        .map(|t| &t.title)
        .collect();
    for title in titles {
        let of = |s: &ResourceSummary| -> Vec<String> {
            let table = s.tables.iter().find(|t| &t.title == title);
            (table.into_iter().flat_map(|t| &t.rows))
                .map(|row| row.join(" | "))
                .collect()
        };
        let (a, b) = (of(before), of(after));
        for row in 0..a.len().max(b.len()) {
            let what = format!("row {} of {title}", row + 1);
            note(what, a.get(row).cloned(), b.get(row).cloned());
        }
    }
    note(
        "checksum".into(),
        before.checksum.clone(),
        after.checksum.clone(),
    );
    all
}

/// A source file read for a [`ov_core::ResourceSource`], within the
/// format's size bound, and the files it names beside it.
fn create_value(
    registry: &Registry,
    definition: &ResourceFormatDefinition,
    source: &Path,
    options: &serde_json::Value,
) -> Result<Value, ResourceError> {
    let Some(creator) = definition.source.as_ref() else {
        return Err(ResourceError::new(
            "no-resource-source",
            format!(
                "{} resources cannot be created from another file",
                definition.format.format
            ),
        ));
    };
    if let Some(description) = &definition.format.source {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !description.suffixes.is_empty()
            && !description
                .suffixes
                .iter()
                .any(|s| name.ends_with(&s.to_lowercase()))
        {
            return Err(ResourceError::new(
                "wrong-source-file",
                format!(
                    "{} resources are created from files named {}; `{}` is not",
                    definition.format.format,
                    description.suffixes.join(", "),
                    source.display()
                ),
            ));
        }
    }
    if !options.is_object() {
        return Err(ResourceError::new(
            "invalid-resource-options",
            "the options must be a JSON object",
        ));
    }
    let limit = definition.format.max_bytes;
    let used = std::sync::Arc::new(std::sync::Mutex::new(0u64));
    let read = move |file: &Path, used: &std::sync::Mutex<u64>| -> Result<Vec<u8>, ResourceError> {
        let shown = file.display();
        let metadata = std::fs::symlink_metadata(file).map_err(|e| {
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
                format!("`{shown}` is not a plain file (links are not followed)"),
            ));
        }
        let mut used = used
            .lock()
            .map_err(|_| ResourceError::new("resource-unreadable", "the size count is poisoned"))?;
        if used.saturating_add(metadata.len()) > limit {
            return Err(ResourceError::new(
                "resource-too-large",
                format!("`{shown}` would bring the source over the limit of {limit} bytes"),
            ));
        }
        let bytes = std::fs::read(file).map_err(|e| {
            ResourceError::new("resource-unreadable", format!("cannot read `{shown}`: {e}"))
        })?;
        *used += bytes.len() as u64;
        Ok(bytes)
    };
    let bytes = read(source, &used)?;
    let folder = source
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .to_path_buf();
    let file_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let backends = registry.inference_backends();
    let shown = source.display().to_string();
    let companion: ov_core::CompanionFiles = std::sync::Arc::new(move |name: &str| {
        if !ov_core::persistence::is_plain_file_name(name) {
            return Err(ResourceError::new(
                "invalid-resource-name",
                format!("`{name}` is not a file beside `{shown}`"),
            ));
        }
        read(&folder.join(name), &used)
    });
    let mut request = ov_core::SourceRequest {
        file_name: &file_name,
        bytes,
        options,
        companion,
        backends: &backends,
    };
    let creator = creator.clone();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        creator.create(&mut request)
    }))
    .unwrap_or_else(|_| {
        Err(ResourceError::new(
            "extension-panicked",
            format!(
                "the source of {} panicked; the extension has a bug",
                definition.format.format
            ),
        ))
    })
}

/// The format registered under `format` (`openvision.model`).
pub fn format_by_id<'r>(
    registry: &'r Registry,
    format: &str,
) -> Result<&'r ResourceFormatDefinition, ResourceError> {
    registry
        .resource_formats()
        .find(|f| f.format.format == format)
        .ok_or_else(|| {
            ResourceError::new(
                "unknown-resource-format",
                format!("no resource format `{format}` is registered"),
            )
        })
}

/// What creating a resource of `format` from `source` with `options` would
/// give (ADR 0057): the value's summary, nothing written. The same checks
/// as [`create_resource`].
pub fn preview_resource(
    registry: &Registry,
    format: &str,
    source: &Path,
    options: &serde_json::Value,
) -> Result<ResourceSummary, ResourceError> {
    let definition = format_by_id(registry, format)?;
    let value = create_value(registry, definition, source, options)?;
    Ok(definition.codec.summarize(&value))
}

/// Creates a resource from a source file of another kind (a model file
/// becoming a model resource, ADR 0057) with the format's
/// [`ov_core::ResourceSource`], and saves it like [`export_resource`]: the
/// format is the destination's, chosen by its suffix.
///
/// Codes: `unknown-resource-format`, `no-resource-source`,
/// `wrong-source-file`, `invalid-resource-options`, `resource-not-found`,
/// `resource-unreadable`, `resource-too-large`, `invalid-resource-name`,
/// `extension-panicked`, the source's own, and those of [`export_resource`].
pub fn create_resource(
    registry: &Registry,
    source: &Path,
    options: &serde_json::Value,
    path: &Path,
    overwrite: Overwrite,
) -> Result<ResourceInfo, ResourceError> {
    let definition = format_for_path(registry, path)?;
    let value = create_value(registry, definition, source, options)?;
    export_resource(registry, &value, path, overwrite)
}

/// The starter workflow of the resource at `resource` (SDK 0.11, ADR
/// 0058): an ordinary workflow the format's source offers to try the
/// resource on its own, naming it `relative` (its path as the workflow
/// will refer to it). Outputs the source left untyped get the type of the
/// node output they publish, from the registry. Nothing is written.
///
/// Codes: `no-starter`, `extension-panicked`, the format's and the
/// source's own, and those of reading the resource.
pub fn starter_workflow(
    registry: &Registry,
    resource: &Path,
    relative: &str,
) -> Result<serde_json::Value, ResourceError> {
    let definition = format_for_path(registry, resource)?;
    let read = ov_core::read_resource(definition, resource)?;
    let no_starter = || {
        ResourceError::new(
            "no-starter",
            format!(
                "{} resources offer no starter workflow",
                definition.format.format
            ),
        )
    };
    let source = definition.source.as_ref().ok_or_else(no_starter)?;
    let request = ov_core::StarterRequest {
        path: relative,
        value: &read.value,
    };
    let mut workflow =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.starter(&request)))
            .map_err(|_| {
                ResourceError::new(
                    "extension-panicked",
                    format!(
                        "the starter of {} panicked; the extension has a bug",
                        definition.format.format
                    ),
                )
            })?
            .ok_or_else(no_starter)??;
    complete_output_types(registry, &mut workflow)?;
    Ok(workflow)
}

/// Gives every output without a `type` the type of the node output it
/// publishes, as the compiler resolves it (generic nodes included).
fn complete_output_types(
    registry: &Registry,
    workflow: &mut serde_json::Value,
) -> Result<(), ResourceError> {
    let invalid = |m: String| ResourceError::new("invalid-starter", m);
    let Some(outputs) = workflow
        .get("outputs")
        .and_then(serde_json::Value::as_object)
    else {
        return Ok(());
    };
    let untyped: Vec<(String, String, String)> = outputs
        .iter()
        .filter(|(_, o)| o.get("type").is_none())
        .map(|(name, o)| {
            let field = |k: &str| {
                o.get("source")
                    .and_then(|s| s.get(k))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (name.clone(), field("node"), field("port"))
        })
        .collect();
    if untyped.is_empty() {
        return Ok(());
    }
    // Compile the workflow without the untyped outputs to resolve types.
    let mut probe = workflow.clone();
    if let Some(o) = probe
        .get_mut("outputs")
        .and_then(serde_json::Value::as_object_mut)
    {
        o.retain(|_, v| v.get("type").is_some());
    }
    let parsed = crate::Workflow::from_json(&probe.to_string())
        .map_err(|e| invalid(format!("the starter is not a workflow: {e}")))?;
    let compiled = crate::compile(&parsed, registry);
    for (name, node, port) in untyped {
        let ty = ov_core::NodeId::new(&node)
            .ok()
            .and_then(|id| compiled.node_types.get(&id))
            .and_then(|t| {
                t.outputs
                    .iter()
                    .find(|(p, _)| p.as_str() == port)
                    .map(|(_, ty)| ty.clone())
            })
            .ok_or_else(|| {
                invalid(format!(
                    "output `{name}` publishes `{node}.{port}`, whose type is not known"
                ))
            })?;
        let ty = serde_json::to_value(&ty).map_err(|e| invalid(e.to_string()))?;
        if let Some(o) = workflow
            .get_mut("outputs")
            .and_then(|o| o.get_mut(&name))
            .and_then(serde_json::Value::as_object_mut)
        {
            o.insert("type".into(), ty);
        }
    }
    Ok(())
}

/// Writes the starter workflow of `resource` to `to` ([`starter_workflow`]),
/// naming the resource relative to `to`'s folder. It must compile against
/// the registry; an existing `to` is replaced only with
/// [`Overwrite::Replace`]. Written with [`crate::write_replacing`].
///
/// Codes: `workflow-exists`, `invalid-starter`, `resource-unwritable`
/// and those of [`starter_workflow`].
pub fn create_starter(
    registry: &Registry,
    resource: &Path,
    to: &Path,
    overwrite: Overwrite,
) -> Result<std::path::PathBuf, ResourceError> {
    create_starter_with(registry, resource, to, overwrite, Ok)
}

/// Like [`create_starter`], with the starter changed by `change` before it
/// is checked and written: what a host adds to it (a decision, say) is
/// held to the same checks.
pub fn create_starter_with(
    registry: &Registry,
    resource: &Path,
    to: &Path,
    overwrite: Overwrite,
    change: impl FnOnce(serde_json::Value) -> Result<serde_json::Value, ResourceError>,
) -> Result<std::path::PathBuf, ResourceError> {
    let fail = |code: &'static str, m: String| ResourceError::new(code, m);
    let relative = relative_path(to.parent().unwrap_or(Path::new("")), resource);
    let workflow = change(starter_workflow(registry, resource, &relative)?)?;
    let text = serde_json::to_string_pretty(&workflow)
        .map_err(|e| fail("invalid-starter", e.to_string()))?;
    let parsed = crate::Workflow::from_json(&text).map_err(|e| {
        fail(
            "invalid-starter",
            format!("the starter is not a workflow: {e}"),
        )
    })?;
    let compiled = crate::compile(&parsed, registry);
    if let Some(d) = compiled.diagnostics.iter().find(|d| d.is_error()) {
        return Err(fail(
            "invalid-starter",
            format!("the starter does not compile: {}: {}", d.code, d.message),
        ));
    }
    if overwrite == Overwrite::Refuse && to.exists() {
        return Err(fail(
            "workflow-exists",
            format!("`{}` exists; replace it explicitly", to.display()),
        ));
    }
    crate::write_replacing(to, &(text + "\n")).map_err(|e| {
        fail(
            "resource-unwritable",
            format!("cannot write `{}`: {e}", to.display()),
        )
    })?;
    Ok(to.to_path_buf())
}

/// `target` relative to the folder `base`, with `/`; absolute when they
/// share no prefix (another drive).
fn relative_path(base: &Path, target: &Path) -> String {
    let base: Vec<_> = base.components().collect();
    let parts: Vec<_> = target.components().collect();
    let common = base.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return target.to_string_lossy().replace('\\', "/");
    }
    let mut out: Vec<String> = vec!["..".to_string(); base.len() - common];
    out.extend(
        parts[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().to_string()),
    );
    out.join("/")
}
