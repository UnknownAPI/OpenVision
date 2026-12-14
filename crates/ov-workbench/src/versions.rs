//! Version control of a folder, said by what files mean (ADR 0083). `ov_git`
//! asks git; here its answers are compared as workflows and resources are.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ov_data::Result;
use ov_engine::ResourceComparison;
use ov_git::{
    Branch, ChangedFile, CommitFile, FileState, Folder, GitError, GitStatus, History, Version,
};
use ov_session::layout::{Layout, LayoutLoad, layout_path};
use ov_session::merge::{MergeError, MergeView, Sides, Whose, merge_view, resolve};
use serde::Serialize;

use crate::{Comparison, Workbench, refused};
use ov_core::data::DataError;

const WORKFLOW: &str = ".ovflow.json";
const LAYOUT: &str = ".ovflow.layout.json";
/// Sentences about one file in a proposed message.
const MOST_SENTENCES: usize = 8;

fn said(e: GitError) -> DataError {
    DataError::new(e.code(), e.to_string())
}

fn merge_refused(e: MergeError) -> DataError {
    match e {
        MergeError::Session(e) => refused(&e),
        e => DataError::new(e.code(), e.to_string()),
    }
}

/// Whether a folder has version control, and what is not committed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct VersionControl {
    /// Absent without git or without a repository: the folder is worked in as
    /// well as with one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub status: Option<GitStatus>,
    /// `git-missing`, `no-repository`, or why git does not answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub without: Option<(String, String)>,
}

/// One file in two states.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct VersionComparison {
    /// What differs, one sentence each, where the file is understood.
    pub sentences: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub workflow: Option<Comparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub resource: Option<ResourceComparison>,
    /// The lines that differ, for a file that is not understood.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<String>,
    /// There are more lines than these.
    pub cut: bool,
    /// Why the file could not be compared by what it means.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// What a commit of everything staged would be about. The message is a
/// proposal.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct CommitProposal {
    pub subject: String,
    pub body: String,
    /// What was looked at: `git_commit` wants it back.
    pub index: String,
}

/// A conflicted workflow, by what each side changed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ConflictView {
    pub merge: MergeView,
    /// The sentences of `merge`, by the id of its conflicts: theirs, ours.
    pub conflicts: BTreeMap<String, (String, String)>,
    pub ours: Vec<String>,
    pub theirs: Vec<String>,
}

impl Workbench {
    pub(crate) fn version_control(&self, folder: &str) -> VersionControl {
        let found = Folder::find(Path::new(folder)).and_then(|f| f.status());
        match found {
            Ok(status) => VersionControl {
                status: Some(status),
                without: None,
            },
            Err(e) => VersionControl {
                status: None,
                without: Some((e.code().to_owned(), e.to_string())),
            },
        }
    }

    pub(crate) fn history(
        &self,
        folder: &str,
        path: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> Result<History> {
        let folder = Folder::find(Path::new(folder)).map_err(said)?;
        folder.history(path, offset, limit).map_err(said)
    }

    pub(crate) fn commit_files(&self, folder: &str, commit: &str) -> Result<Vec<CommitFile>> {
        let folder = Folder::find(Path::new(folder)).map_err(said)?;
        folder.files_of(commit).map_err(said)
    }

    pub(crate) fn branches(&self, folder: &str) -> Result<Vec<Branch>> {
        let folder = Folder::find(Path::new(folder)).map_err(said)?;
        folder.branches().map_err(said)
    }

    pub(crate) fn version(&self, folder: &str, path: &str, version: &str) -> Result<String> {
        let folder = Folder::find(Path::new(folder)).map_err(said)?;
        let version = Version::parse(version).map_err(said)?;
        let file = folder.take(path, &version).map_err(said)?;
        Ok(file.to_string_lossy().into_owned())
    }

    pub(crate) fn compare_versions(
        &self,
        folder: &str,
        path: &str,
        was: Option<&str>,
        (from, to): (&str, &str),
    ) -> Result<VersionComparison> {
        let folder = Folder::find(Path::new(folder)).map_err(said)?;
        let (from, to) = (
            Version::parse(from).map_err(said)?,
            Version::parse(to).map_err(said)?,
        );
        self.compared(&folder, path, was.unwrap_or(path), &from, &to)
    }

    fn compared(
        &self,
        folder: &Folder,
        path: &str,
        was: &str,
        from: &Version,
        to: &Version,
    ) -> Result<VersionComparison> {
        let mut answer = VersionComparison {
            sentences: Vec::new(),
            workflow: None,
            resource: None,
            text: None,
            cut: false,
            problem: None,
        };
        let file = |at: &str, version: &Version| match folder.take(at, version) {
            Ok(file) => Ok(Some(file)),
            Err(GitError::NotThere { .. }) => Ok(None),
            Err(e) => Err(said(e)),
        };
        // A layout says what its workflow says: that only the canvas differs.
        let (path, was) = (&of_layout(path, folder, to), &of_layout(was, folder, from));
        let pair = match (file(was, from), file(path, to)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                answer.problem = Some(e.message);
                return Ok(answer);
            }
        };
        let understood = self.understood(&pair, path, &mut answer);
        if !understood {
            // What git has never seen has no lines to compare.
            let (text, whole) = folder.text(path, from, to).map_err(said)?;
            answer.cut = !whole;
            answer.text = Some(text).filter(|t| !t.is_empty());
        }
        Ok(answer)
    }

    /// Compares by meaning where that is known. False: the lines say more.
    fn understood(
        &self,
        pair: &(Option<PathBuf>, Option<PathBuf>),
        path: &str,
        answer: &mut VersionComparison,
    ) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (before, after) = match pair {
            (Some(a), Some(b)) => (a, b),
            (None, Some(_)) => {
                answer.sentences = vec![format!("Added {name}")];
                return true;
            }
            (Some(_), None) => {
                answer.sentences = vec![format!("Removed {name}")];
                return true;
            }
            (None, None) => return true,
        };
        let text = |p: &Path| p.to_string_lossy().into_owned();
        if path.ends_with(WORKFLOW) {
            match self.compare_workflows(&text(before), &text(after)) {
                Ok(comparison) => {
                    answer.sentences = comparison.comparison.sentences(&self.registry);
                    answer.workflow = Some(comparison);
                    return true;
                }
                Err(e) => answer.problem = Some(e.message),
            }
            return false;
        }
        if ov_engine::format_for_path(&self.registry, after).is_err() {
            return false;
        }
        match ov_engine::compare_resources(&self.registry, before, after) {
            Ok(comparison) => {
                answer.sentences = (comparison.differences.iter())
                    .map(|d| format!("{}: {} → {}", d.what, shown(&d.before), shown(&d.after)))
                    .collect();
                answer.resource = Some(comparison);
                true
            }
            Err(e) => {
                answer.problem = Some(e.to_string());
                false
            }
        }
    }

    pub(crate) fn stage(&self, folder: &str, paths: &[String], on: bool) -> Result<VersionControl> {
        let at = Folder::find(Path::new(folder)).map_err(said)?;
        if on {
            at.stage(paths)
        } else {
            at.unstage(paths)
        }
        .map_err(said)?;
        Ok(self.version_control(folder))
    }

    pub(crate) fn commit(&self, folder: &str, message: &str, index: &str) -> Result<String> {
        if message.trim().is_empty() {
            return Err(DataError::new("no-message", "a commit needs a message"));
        }
        let at = Folder::find(Path::new(folder)).map_err(said)?;
        at.commit(message, index).map_err(said)
    }

    /// A message from what is staged: the same files always give the same one.
    pub(crate) fn propose_commit(&self, folder: &str) -> Result<CommitProposal> {
        let at = Folder::find(Path::new(folder)).map_err(said)?;
        let status = at.status().map_err(said)?;
        let staged: Vec<&ChangedFile> = (status.files.iter())
            .filter(|f| f.staged.is_some())
            .collect();
        let mut about: Vec<(String, Vec<String>)> = Vec::new();
        for file in &staged {
            if let Some(stem) = file.path.strip_suffix(LAYOUT) {
                let workflow = format!("{stem}{WORKFLOW}");
                if staged.iter().any(|f| f.path == workflow) {
                    continue;
                }
            }
            let name = file.path.clone();
            let lines = match file.staged {
                Some(FileState::Added) => vec![format!("Added {}", last(&name))],
                Some(FileState::Deleted) => vec![format!("Removed {}", last(&name))],
                _ => {
                    let was = file.from.as_deref().unwrap_or(&name);
                    let found = self.compared(&at, &name, was, &Version::Head, &Version::Index);
                    let mut lines = found.map(|c| c.sentences).unwrap_or_default();
                    if let Some(from) = &file.from {
                        lines.insert(0, format!("Renamed {} to {}", last(from), last(&name)));
                    }
                    if lines.is_empty() {
                        lines.push(format!("Changed {}", last(&name)));
                    }
                    lines
                }
            };
            about.push((name, lines));
        }
        let (subject, body) = message_of(&about);
        Ok(CommitProposal {
            subject,
            body,
            index: status.index,
        })
    }

    fn sides(&self, folder: &str, path: &str) -> Result<[PathBuf; 3]> {
        if !path.ends_with(WORKFLOW) {
            return Err(DataError::new(
                "conflict-not-a-workflow",
                "only the two sides of a workflow are compared here; decide about this file with git",
            ));
        }
        let at = Folder::find(Path::new(folder)).map_err(said)?;
        let take = |stage: u8| at.take(path, &Version::Stage(stage)).map_err(said);
        Ok([take(1)?, take(2)?, take(3)?])
    }

    pub(crate) fn conflict(&self, folder: &str, path: &str) -> Result<ConflictView> {
        let files = self.sides(folder, path)?;
        self.with_sides(&files, |sides| {
            let merge = merge_view(sides, &self.registry);
            let said = |c: &ov_session::Change| c.sentence(&self.registry);
            Ok(ConflictView {
                conflicts: (merge.conflicts.iter())
                    .map(|c| {
                        let ours = c.ours.as_ref().map(said).unwrap_or_default();
                        (c.id.clone(), (said(&c.theirs), ours))
                    })
                    .collect(),
                ours: merge.ours.iter().map(said).collect(),
                theirs: merge.theirs.iter().map(said).collect(),
                merge,
            })
        })
    }

    fn with_sides<T>(
        &self,
        files: &[PathBuf; 3],
        what: impl FnOnce(&Sides<'_>) -> Result<T>,
    ) -> Result<T> {
        let open = |file: &PathBuf| self.open(&file.to_string_lossy());
        let [base, ours, theirs] = [open(&files[0])?, open(&files[1])?, open(&files[2])?];
        let layout = |file: &PathBuf| match Layout::load(&layout_path(file)) {
            LayoutLoad::Loaded(layout) => layout,
            LayoutLoad::Missing | LayoutLoad::Unusable(_) => Layout::default(),
        };
        let [l0, l1, l2] = [layout(&files[0]), layout(&files[1]), layout(&files[2])];
        what(&Sides {
            base: (base.workflow(), &l0),
            ours: (ours.workflow(), &l1),
            theirs: (theirs.workflow(), &l2),
        })
    }

    /// Writes the workflow with both sides' changes, and each conflict as
    /// decided; refused when it could not run. Nothing is staged by that.
    pub(crate) fn resolve_conflict(
        &self,
        folder: &str,
        path: &str,
        decided: &BTreeMap<String, Whose>,
    ) -> Result<Vec<String>> {
        let files = self.sides(folder, path)?;
        let session = self.open(&files[1].to_string_lossy())?;
        let mut done = self.with_sides(&files, |sides| {
            resolve(session, sides, &self.registry, decided).map_err(merge_refused)
        })?;
        let to = Path::new(folder).join(path);
        done.save_overwriting(Some(&to)).map_err(|e| refused(&e))?;
        let ours = self.open(&files[1].to_string_lossy())?;
        let compared =
            ov_session::compare_workflows(ours.workflow(), done.workflow(), None, &self.registry);
        Ok(compared.sentences(&self.registry))
    }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn shown(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("nothing")
}

/// The workflow a layout belongs to, when there is one in that state.
fn of_layout(path: &str, folder: &Folder, version: &Version) -> String {
    path.strip_suffix(LAYOUT)
        .map(|stem| format!("{stem}{WORKFLOW}"))
        .filter(|workflow| folder.take(workflow, version).is_ok())
        .unwrap_or_else(|| path.to_owned())
}

fn message_of(about: &[(String, Vec<String>)]) -> (String, String) {
    let name = |path: &str| {
        let name = last(path);
        name.split('.').next().unwrap_or(name).to_owned()
    };
    match about {
        [] => (String::new(), String::new()),
        [(path, lines)] => {
            let first = lines.first().map(String::as_str).unwrap_or_default();
            if let [only] = &lines[..] {
                let subject = match only.contains(last(path)) {
                    true => only.clone(),
                    false => format!("{}: {only}", name(path)),
                };
                return (subject, String::new());
            }
            let subject = format!("{}: {first} and {} more", name(path), lines.len() - 1);
            (subject, list(lines))
        }
        several => {
            let names: Vec<String> = several.iter().map(|(path, _)| name(path)).collect();
            let subject = match names.len() {
                n if n <= 3 => format!("Change {}", names.join(", ")),
                n => format!("Change {}, {} and {} more", names[0], names[1], n - 2),
            };
            let body: Vec<String> = (several.iter())
                .map(|(path, lines)| format!("{path}\n{}", list(lines)))
                .collect();
            (subject, body.join("\n\n"))
        }
    }
}

fn list(lines: &[String]) -> String {
    let mut all: Vec<String> = (lines.iter().take(MOST_SENTENCES))
        .map(|l| format!("- {l}"))
        .collect();
    if lines.len() > MOST_SENTENCES {
        all.push(format!("- {} more", lines.len() - MOST_SENTENCES));
    }
    all.join("\n")
}
