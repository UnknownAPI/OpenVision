//! What a project allows the assistant (spec section 13): kept in the
//! project's `.openvision/assistant.json`, which only the person changes,
//! through the window. Tools never write in `.openvision`
//! (`path-reserved`), so no model can loosen it. A file that cannot be read
//! forbids remote models: the project stays closed until a person looks.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "openvision.assistant-policy";
pub const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ProjectPolicy {
    /// No model outside this computer is sent anything of the project.
    pub remote_forbidden: bool,
    /// Why the policy is what it is, when it is not what the file says
    /// (a file that cannot be read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    format_version: u32,
    remote_forbidden: bool,
}

fn path(root: &Path) -> PathBuf {
    root.join(".openvision").join("assistant.json")
}

/// The project's policy: none written allows remote models (each still
/// needs the person's consent); one that cannot be read forbids them.
pub fn load(root: &Path) -> ProjectPolicy {
    let file = path(root);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ProjectPolicy {
                remote_forbidden: false,
                problem: None,
            };
        }
        Err(e) => return closed(format!("`{}` cannot be read: {e}", file.display())),
    };
    match serde_json::from_str::<File>(&text) {
        Ok(f) if f.format == FORMAT && f.format_version <= FORMAT_VERSION => ProjectPolicy {
            remote_forbidden: f.remote_forbidden,
            problem: None,
        },
        Ok(f) => closed(format!(
            "`{}` is `{}` version {}, which this version does not read",
            file.display(),
            f.format,
            f.format_version
        )),
        Err(e) => closed(format!("`{}` is not a policy: {e}", file.display())),
    }
}

fn closed(problem: String) -> ProjectPolicy {
    ProjectPolicy {
        remote_forbidden: true,
        problem: Some(format!(
            "{problem}; remote models stay forbidden until it is set again"
        )),
    }
}

/// Keeps the person's choice for the project.
pub fn save(root: &Path, remote_forbidden: bool) -> std::io::Result<()> {
    let file = path(root);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(&File {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        remote_forbidden,
    })
    .map_err(std::io::Error::other)?;
    let temporary = file.with_extension("json.tmp");
    std::fs::write(&temporary, text + "\n")?;
    std::fs::rename(temporary, file)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_project_allows_until_the_person_forbids_and_an_unreadable_policy_forbids() {
        let root = std::env::temp_dir().join(format!("ov-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert!(!load(&root).remote_forbidden);
        save(&root, true).unwrap();
        assert_eq!(
            load(&root),
            ProjectPolicy {
                remote_forbidden: true,
                problem: None
            }
        );
        save(&root, false).unwrap();
        assert!(!load(&root).remote_forbidden);
        // Something else in its place: closed, and said why.
        std::fs::write(path(&root), "{\"format\": \"openvision.workflow\"}").unwrap();
        let p = load(&root);
        assert!(p.remote_forbidden && p.problem.is_some());
        std::fs::write(
            path(&root),
            format!(
                "{{\"format\": \"{FORMAT}\", \"format_version\": 9, \"remote_forbidden\": false}}"
            ),
        )
        .unwrap();
        assert!(load(&root).remote_forbidden);
    }
}
