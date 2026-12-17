//! What a project is called, and new projects from templates.
//!
//! A project is a folder. What it is called and what it is for stand in one
//! small file at its root ([`PROJECT_FILE`]), versioned like the workflow
//! format and written whole ([`ov_engine::write_replacing`]). It holds nothing
//! of a machine or of a window, so that it can be kept under version control.
//! A template is what an example brings along: a new project made from one
//! is ordinary files, and its identity says where it came from.

use std::path::Path;

use ov_core::Registry;
use ov_core::learning::LearningKind;
use ov_data::{Result, error, now};
use ov_session::{PROJECT_FILE, PROJECT_FORMAT, learn};
use serde::{Deserialize, Serialize};

use crate::io;

/// The version of [`PROJECT_FILE`] this one writes and reads up to.
pub const PROJECT_FORMAT_VERSION: u32 = 1;
/// The template of a project with nothing in it but its identity.
pub const EMPTY_TEMPLATE: &str = "openvision.project.empty";
/// At most this long, in characters.
const MAX_NAME: usize = 120;
const MAX_DESCRIPTION: usize = 4000;

/// What a project is called and what it is for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectIdentity {
    /// `openvision.project`.
    pub format: String,
    pub format_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub description: String,
    /// When it became a project, RFC 3339 in UTC.
    pub created: String,
    /// The template it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub template: Option<String>,
}

/// A project that can be made.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectTemplate {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// The files it brings along.
    pub files: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// SPDX expression of what it brings along; empty for an empty project.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub license: String,
    /// The file to open first.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open: Option<String>,
}

/// A project that was made.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CreatedProject {
    pub folder: String,
    pub identity: ProjectIdentity,
    /// The files written, from the folder, with `/`.
    pub written: Vec<String>,
    /// The file to open first, its whole path.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open: Option<String>,
}

fn file_of(folder: &Path) -> std::path::PathBuf {
    folder.join(PROJECT_FILE)
}

/// The name a folder gives a project before a person names it.
fn folder_name(folder: &Path) -> String {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
    name.filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Project".to_owned())
}

fn checked_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return error("invalid-name", "a project needs a name");
    }
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        let text = format!("a name is one line of at most {MAX_NAME} characters");
        return error("invalid-name", text);
    }
    Ok(name.to_owned())
}

fn checked_description(text: &str) -> Result<String> {
    let text = text.trim();
    if text.chars().count() > MAX_DESCRIPTION {
        let text = format!("a description has at most {MAX_DESCRIPTION} characters");
        return error("invalid-description", text);
    }
    Ok(text.to_owned())
}

impl ProjectIdentity {
    fn new(name: String, description: String, template: Option<String>) -> Self {
        Self {
            format: PROJECT_FORMAT.to_owned(),
            format_version: PROJECT_FORMAT_VERSION,
            name,
            description,
            created: now(),
            template,
        }
    }

    /// The identity of the project in `folder`; `None` when it has none yet.
    pub fn read(folder: &Path) -> Result<Option<Self>> {
        if !folder.is_dir() {
            let text = format!("`{}` is not a folder", folder.display());
            return error("not-found", text);
        }
        let file = file_of(folder);
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io(&file)(e)),
        };
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| ov_core::data::DataError::new("invalid-file", e.to_string()))?;
        if value.get("format").and_then(|f| f.as_str()) != Some(PROJECT_FORMAT) {
            let text = format!("`{PROJECT_FILE}` is not the identity of a project");
            return error("invalid-file", text);
        }
        let version = value.get("format_version").and_then(|v| v.as_u64());
        match version {
            Some(v) if v > u64::from(PROJECT_FORMAT_VERSION) => {
                let text = format!(
                    "`{PROJECT_FILE}` has version {v}; this version of OpenVision reads up to {PROJECT_FORMAT_VERSION}"
                );
                return error("newer-format", text);
            }
            Some(_) => {}
            None => return error("invalid-file", "the identity has no `format_version`"),
        }
        let identity: Self = serde_json::from_value(value).map_err(|e| {
            ov_core::data::DataError::new("invalid-file", format!("`{PROJECT_FILE}`: {e}"))
        })?;
        Ok(Some(identity))
    }

    fn write(&self, folder: &Path) -> Result<()> {
        let file = file_of(folder);
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|e| ov_core::data::DataError::new("internal", e.to_string()))?;
        text.push('\n');
        ov_engine::write_replacing(&file, &text).map_err(io(&file))
    }

    /// Makes a folder a project, or changes what it is called and what it is
    /// for. A folder without an identity gets one named after the folder;
    /// what is not given stays as it is.
    pub fn describe(folder: &Path, name: Option<&str>, description: Option<&str>) -> Result<Self> {
        let mut identity = match Self::read(folder)? {
            Some(identity) => identity,
            None => Self::new(folder_name(folder), String::new(), None),
        };
        if let Some(name) = name {
            identity.name = checked_name(name)?;
        }
        if let Some(description) = description {
            identity.description = checked_description(description)?;
        }
        identity.format_version = PROJECT_FORMAT_VERSION;
        identity.write(folder)?;
        Ok(identity)
    }
}

/// The templates there are: an empty project, then every example that brings
/// all it needs along, by title.
pub fn templates(registry: &Registry) -> Vec<ProjectTemplate> {
    let mut found: Vec<ProjectTemplate> = (registry.learning())
        .map(|(c, _)| c)
        .filter(|c| c.entry.kind == LearningKind::Example && !c.files.is_empty())
        .filter_map(|c| {
            let example = c.entry.example.as_ref()?;
            // What needs more than it brings is no template.
            if example.obtain.is_some() {
                return None;
            }
            Some(ProjectTemplate {
                id: c.entry.id.clone(),
                title: c.entry.title.clone(),
                summary: c.entry.summary.clone(),
                files: c.files.len() as u32,
                bytes: c.files.iter().map(|f| f.bytes.len() as u64).sum(),
                license: example.license.clone(),
                open: example.open.clone(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.title.cmp(&b.title));
    found.insert(
        0,
        ProjectTemplate {
            id: EMPTY_TEMPLATE.to_owned(),
            title: "Empty project".to_owned(),
            summary: "A folder with nothing in it but what it is called.".to_owned(),
            files: 0,
            bytes: 0,
            license: String::new(),
            open: None,
        },
    );
    found
}

/// Makes a new project in `folder`, which must not exist or be empty, from a
/// template. Nothing is left behind when it fails.
pub fn create(
    registry: &Registry,
    template: &str,
    folder: &Path,
    name: &str,
    description: &str,
) -> Result<CreatedProject> {
    let name = checked_name(name)?;
    let description = checked_description(description)?;
    let known = templates(registry);
    let Some(chosen) = known.iter().find(|t| t.id == template) else {
        return error(
            "unknown-template",
            format!("there is no template `{template}`"),
        );
    };
    let existed = folder.exists();
    if existed {
        let mut inside = std::fs::read_dir(folder).map_err(io(folder))?;
        if inside.next().is_some() {
            let text = format!(
                "`{}` is not empty: a new project needs a folder of its own",
                folder.display()
            );
            return error("folder-not-empty", text);
        }
    }
    std::fs::create_dir_all(folder).map_err(io(folder))?;
    let made = || -> Result<CreatedProject> {
        let (written, open) = if chosen.id == EMPTY_TEMPLATE {
            (Vec::new(), None)
        } else {
            let copied = learn::copy(registry, &chosen.id, folder)
                .map_err(|e| ov_core::data::DataError::new(e.code(), e.to_string()))?;
            (copied.written, copied.open)
        };
        let identity = ProjectIdentity::new(name, description, Some(chosen.id.clone()));
        identity.write(folder)?;
        Ok(CreatedProject {
            folder: folder.display().to_string(),
            identity,
            written,
            open,
        })
    };
    made().inspect_err(|_| {
        if existed {
            // It was empty: it is emptied again.
            if let Ok(entries) = std::fs::read_dir(folder) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let _ = if path.is_dir() {
                        std::fs::remove_dir_all(&path)
                    } else {
                        std::fs::remove_file(&path)
                    };
                }
            }
        } else {
            let _ = std::fs::remove_dir_all(folder);
        }
    })
}
