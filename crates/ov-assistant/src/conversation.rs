//! Conversations belong to the project (ADR 0090): stored under the
//! project's `.openvision/conversations`, in a versioned format, with what
//! the person saw, the tool calls with bounded results, proposals,
//! approvals, the provider and model and the usage. Not stored: keys, the
//! provider's private reasoning, image pixels (references only).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mode::Mode;
use crate::provider::{ProviderInfo, Usage};
use crate::transfer::Transfer;

pub const FORMAT: &str = "openvision.conversation";
pub const FORMAT_VERSION: u32 = 1;
/// The longest result text kept per tool call.
pub const RESULT_LIMIT: usize = 4000;

/// What a statement rests on (spec section 9); from the tool, never from
/// the model's wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// The project was read; nothing ran.
    Read,
    /// A tool ran (a workflow, a test, a study).
    Executed,
    /// A value came from a measurement tool.
    Measured,
    /// An open document was changed.
    Changed,
    /// A proposal: nothing changed until the person accepts it.
    Suggested,
    /// The tool refused or failed.
    Failed,
}

impl Evidence {
    /// The evidence of a successful call of `tool`.
    pub fn of(tool: &str, read_only: bool) -> Self {
        // What the assistant proposes or points at is its own word.
        if tool == "propose_change" || tool == "point_out" {
            return Evidence::Suggested;
        }
        if ["measure", "sample_values", "image_profile"]
            .iter()
            .any(|m| tool.contains(m))
        {
            return Evidence::Measured;
        }
        if tool.starts_with("run_") || tool.ends_with("_run") || tool.contains("benchmark") {
            return Evidence::Executed;
        }
        if read_only {
            Evidence::Read
        } else {
            Evidence::Changed
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    User {
        text: String,
        /// References the person attached (a node, an image region).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<String>,
        /// The context card sent with the message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<String>,
    },
    Assistant {
        text: String,
        /// Each number the answer states and the tool result that backs
        /// it, or none (`claims::check_numbers`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(
            feature = "ts",
            ts(as = "Option<Vec<crate::claims::NumberCheck>>", optional)
        )]
        numbers: Vec<crate::claims::NumberCheck>,
    },
    Tool {
        id: String,
        tool: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        arguments: Value,
        ok: bool,
        evidence: Evidence,
        /// One line for the person.
        summary: String,
        /// The result, cut at [`RESULT_LIMIT`] characters.
        result: String,
        /// Images the model received (their pixels are not kept).
        #[serde(default)]
        images: usize,
        /// The document revision after the call, where it named one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
    },
    /// Regions the assistant pointed out on an image it looked at: shown,
    /// never applied.
    PointedOut {
        reference: String,
        shapes: Vec<crate::assistant::PointedShape>,
        #[serde(default)]
        note: String,
        /// The document and image handle it was shown on: valid in the
        /// session that made it, until a later run replaces the image.
        #[serde(default)]
        document: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        image: Option<u64>,
    },
    Proposal {
        id: String,
        status: String,
    },
    Approval {
        id: String,
        tool: String,
        status: String,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Conversation {
    pub format: String,
    pub format_version: u32,
    pub id: String,
    pub title: String,
    /// Seconds since the Unix epoch.
    pub created: u64,
    pub updated: u64,
    pub mode: Mode,
    pub provider: Option<ProviderInfo>,
    pub model: Option<String>,
    pub entries: Vec<Entry>,
    pub usage: Usage,
    #[serde(default)]
    pub transfers: Vec<Transfer>,
}

impl Conversation {
    pub fn new(id: impl Into<String>, mode: Mode, now: u64) -> Self {
        Self {
            format: FORMAT.into(),
            format_version: FORMAT_VERSION,
            id: id.into(),
            title: "New conversation".into(),
            created: now,
            updated: now,
            mode,
            provider: None,
            model: None,
            entries: vec![],
            usage: Usage::default(),
            transfers: vec![],
        }
    }

    /// An engineering summary in Markdown, with references.
    pub fn export_markdown(&self) -> String {
        let mut out = format!("# {}\n\n", self.title);
        if let (Some(p), Some(m)) = (&self.provider, &self.model) {
            out.push_str(&format!(
                "Model `{m}` through {} ({}).\n\n",
                p.kind, p.endpoint
            ));
        }
        for entry in &self.entries {
            match entry {
                Entry::User {
                    text, attachments, ..
                } => {
                    out.push_str(&format!("**Engineer:** {text}\n"));
                    for a in attachments {
                        out.push_str(&format!("- attached: `{a}`\n"));
                    }
                    out.push('\n');
                }
                Entry::Assistant { text, .. } if !text.is_empty() => {
                    out.push_str(&format!("**Assistant:** {text}\n\n"));
                }
                Entry::Assistant { .. } => {}
                Entry::Tool {
                    tool,
                    summary,
                    evidence,
                    ok,
                    ..
                } => {
                    let state = if *ok {
                        format!("{evidence:?}").to_lowercase()
                    } else {
                        "failed".into()
                    };
                    out.push_str(&format!("- `{tool}` ({state}): {summary}\n"));
                }
                Entry::PointedOut {
                    reference,
                    shapes,
                    note,
                    ..
                } => {
                    out.push_str(&format!(
                        "- pointed out {} on image `{reference}`: {note}\n",
                        shapes.len()
                    ));
                }
                Entry::Proposal { id, status } => {
                    out.push_str(&format!("- proposal {id}: {status}\n"))
                }
                Entry::Approval { id, tool, status } => {
                    out.push_str(&format!("- approval {id} for `{tool}`: {status}\n"));
                }
                Entry::Error { code, message } => {
                    out.push_str(&format!("- error `{code}`: {message}\n"))
                }
            }
        }
        if let Some(cost) = self.usage.cost {
            out.push_str(&format!("\nUsage: USD {cost:.4}.\n"));
        }
        out
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("conversation file: {0}")]
    Format(#[from] serde_json::Error),
    #[error("`{0}` is not a conversation id")]
    BadId(String),
    #[error("conversation format version {0} is newer than this program reads")]
    Newer(u32),
}

/// The conversations of one project.
#[derive(Clone, Debug)]
pub struct ConversationStore {
    dir: PathBuf,
}

/// One line of the listing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Listed {
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub entries: usize,
}

impl ConversationStore {
    /// The store of the project at `root`.
    pub fn of_project(root: &Path) -> Self {
        Self {
            dir: root.join(".openvision").join("conversations"),
        }
    }

    fn path(&self, id: &str) -> Result<PathBuf, StoreError> {
        let valid = !id.is_empty()
            && id.len() <= 64
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid {
            return Err(StoreError::BadId(id.to_owned()));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    pub fn save(&self, conversation: &Conversation) -> Result<(), StoreError> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(&conversation.id)?;
        let text = serde_json::to_string_pretty(conversation)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text + "\n")?;
        std::fs::rename(temporary, path)?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> Result<Conversation, StoreError> {
        let text = std::fs::read_to_string(self.path(id)?)?;
        let value: Value = serde_json::from_str(&text)?;
        let version = value["format_version"].as_u64().unwrap_or(0) as u32;
        if version > FORMAT_VERSION {
            return Err(StoreError::Newer(version));
        }
        Ok(serde_json::from_value(value)?)
    }

    pub fn list(&self) -> Result<Vec<Listed>, StoreError> {
        let mut out = vec![];
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Ok(out);
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            if let Ok(c) = self.load(id) {
                out.push(Listed {
                    id: c.id,
                    title: c.title,
                    updated: c.updated,
                    entries: c.entries.len(),
                });
            }
        }
        out.sort_by(|a, b| b.updated.cmp(&a.updated).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<(), StoreError> {
        let mut c = self.load(id)?;
        c.title = title.trim().chars().take(120).collect();
        self.save(&c)
    }

    /// Deletes the conversation only: no workflow, model, study or
    /// experiment it refers to.
    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        match std::fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

/// Text cut at `limit` characters, saying how much was left out.
pub fn bounded(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{kept}… [{} more characters]", count - limit)
}
