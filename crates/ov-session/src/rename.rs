//! Giving a file of a project another name or folder, together with every
//! file that names it.
//!
//! Only the texts that are the path change: the rest of a file keeps its
//! bytes. What records something that was done (a study, a training) is left
//! as it is, and so is the rename when a file would have to change whose
//! content others pin or that never changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::layout::layout_path;
use crate::project::{Category, ProjectIndex, ProjectProblem, inside};

/// A file that names the renamed one, or is named by it in another way then.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Renaming {
    /// Relative to the project, as it is called before.
    pub path: String,
    /// How many places in it change.
    pub places: u32,
}

/// What renaming a file does.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RenamePlan {
    pub path: String,
    pub to: String,
    /// Files whose content changes. The layout of a workflow counts as its
    /// workflow.
    pub changes: Vec<Renaming>,
    /// Records of what was done with the file. They keep the old name.
    pub records: Vec<String>,
    /// Why it is not possible, with stable kebab-case codes. Empty: it is.
    pub refused: Vec<ProjectProblem>,
    /// It was carried out.
    pub done: bool,
}

/// What is written once everything is known to be possible.
struct Work {
    plan: RenamePlan,
    /// Files that go to another place.
    moves: Vec<(PathBuf, PathBuf)>,
    /// Files by the place they have afterwards: content before, and after.
    writes: Vec<(PathBuf, String, String)>,
}

/// The ending that says what a file is: `.ovflow.json`, `.png`.
fn ending(name: &str) -> &str {
    let name = name.rsplit('/').next().unwrap_or(name);
    let at = name.rfind(".ov").or_else(|| name.rfind('.'));
    at.map_or("", |at| &name[at..])
}

/// `file` as it is written in a file of `folder`; both relative, with `/`.
fn relative(folder: &str, file: &str) -> String {
    let from: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    let to: Vec<&str> = file.split('/').collect();
    let names = to.len() - 1;
    let same = (from.iter().zip(&to[..names]))
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts = vec![".."; from.len() - same];
    parts.extend(&to[same..]);
    parts.join("/")
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The text with every string value of its JSON that `change` answers to
/// replaced; everything else keeps its bytes.
fn replaced(text: &str, change: impl Fn(&str) -> Option<String>) -> (String, u32) {
    let bytes = text.as_bytes();
    let (mut out, mut kept, mut count) = (String::new(), 0, 0);
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'"' {
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        while at < bytes.len() && bytes[at] != b'"' {
            at += if bytes[at] == b'\\' { 2 } else { 1 };
        }
        at = (at + 1).min(bytes.len());
        // A key is followed by a colon.
        let key = (bytes[at..].iter())
            .find(|b| !b.is_ascii_whitespace())
            .is_some_and(|b| *b == b':');
        let Some(written) = text.get(start..at).filter(|_| !key) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<String>(written) else {
            continue;
        };
        if let Some(new) = change(&value)
            && let Ok(new) = serde_json::to_string(&new)
        {
            out.push_str(&text[kept..start]);
            out.push_str(&new);
            kept = at;
            count += 1;
        }
    }
    out.push_str(&text[kept..]);
    (out, count)
}

impl ProjectIndex {
    /// What renaming `path` to `to` would do; changes nothing.
    pub fn plan_rename(&self, path: &str, to: &str) -> std::io::Result<RenamePlan> {
        Ok(self.rename_work(path, to)?.plan)
    }

    /// Renames a file and changes the files that name it: all of it, or
    /// nothing when a file cannot be written. Nothing happens either when the
    /// plan says why it is not possible. The index is out of date afterwards
    /// ([`ProjectIndex::refresh`]).
    pub fn rename(&self, path: &str, to: &str) -> std::io::Result<RenamePlan> {
        let mut work = self.rename_work(path, to)?;
        if !work.plan.refused.is_empty() {
            return Ok(work.plan);
        }
        let mut moved = Vec::new();
        let mut written = Vec::new();
        let mut all = || -> std::io::Result<()> {
            for (from, to) in &work.moves {
                if let Some(folder) = to.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::rename(from, to)?;
                moved.push((from, to));
            }
            for (file, before, after) in &work.writes {
                ov_engine::write_replacing(file, after)?;
                written.push((file, before));
            }
            Ok(())
        };
        if let Err(e) = all() {
            for (file, before) in written {
                let _ = ov_engine::write_replacing(file, before);
            }
            for (from, to) in moved.into_iter().rev() {
                let _ = std::fs::rename(to, from);
            }
            return Err(e);
        }
        work.plan.done = true;
        Ok(work.plan)
    }

    fn rename_work(&self, path: &str, to: &str) -> std::io::Result<Work> {
        let root = self.root();
        let mut refused = Vec::new();
        let mut refuse = |code: &str, message: String| {
            refused.push(ProjectProblem {
                code: code.to_owned(),
                message,
            });
        };
        let mut plan = RenamePlan {
            path: path.to_owned(),
            to: to.to_owned(),
            changes: Vec::new(),
            records: Vec::new(),
            refused: Vec::new(),
            done: false,
        };
        let (mut moves, mut writes) = (Vec::new(), Vec::new());
        let plain = !to.is_empty()
            && !to.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            && !to.chars().any(char::is_control)
            && to.split('/').all(|part| {
                !part.is_empty() && !part.starts_with('.') && !part.ends_with(['.', ' '])
            });
        let entry = self.entry(path);
        if entry.is_none() {
            refuse("not-found", format!("the project has no file `{path}`"));
        }
        if !plain {
            refuse(
                "invalid-name",
                format!("`{to}` is not the name of a file in the project"),
            );
        } else if ending(path) != ending(to) {
            refuse(
                "other-ending",
                format!("the name has to end in `{}`", ending(path)),
            );
        } else if path == to {
            refuse("same-name", "it has that name already".to_owned());
        } else if root.join(to).exists() && path.to_lowercase() != to.to_lowercase() {
            refuse("file-exists", format!("`{to}` exists already"));
        }
        if self.is_truncated() {
            let text = "the folder has more files than are looked at: not every file that names it is known";
            refuse("too-many-files", text.to_owned());
        }
        let Some(entry) = entry.filter(|_| plain) else {
            plan.refused = refused;
            return Ok(Work {
                plan,
                moves,
                writes,
            });
        };

        moves.push((root.join(path), root.join(to)));
        let (old_layout, new_layout) = (layout_path(&root.join(path)), layout_path(&root.join(to)));
        if entry.category == Category::Workflow && old_layout.exists() {
            moves.push((old_layout, new_layout));
        }

        let elsewhere = folder_of(path) != folder_of(to);
        let mut changes: BTreeMap<String, u32> = BTreeMap::new();
        for other in self.entries() {
            let itself = other.path == path;
            let names_it = other.references.iter().any(|r| r.path == path);
            let workflow = other.category == Category::Workflow;
            // A layout names files too: what the editor last ran with.
            if !(names_it || workflow || (itself && elsewhere && !other.references.is_empty())) {
                continue;
            }
            match other.category {
                Category::Evidence if !itself => {
                    plan.records.push(other.path.clone());
                    continue;
                }
                Category::Workflow | Category::Test => {}
                Category::Dataset
                    if other.format.as_deref() == Some(crate::dataset::DATASET_FORMAT) => {}
                _ => {
                    let text = if itself {
                        format!(
                            "`{path}` names files from where it is, and its content must not change"
                        )
                    } else {
                        format!("`{}` names it, and its content must not change", other.path)
                    };
                    refuse("pinned-content", text);
                    continue;
                }
            }
            let file = root.join(&other.path);
            let after = if itself { to } else { other.path.as_str() };
            let folder = file.parent().unwrap_or(root);
            let change = |written: &str| {
                if written.len() >= 1024 || !written.contains('.') || written.contains('\n') {
                    return None;
                }
                let place = folder.join(written);
                let named = inside(root, &place)?;
                if named == path {
                    return Some(relative(folder_of(after), to));
                }
                // A file that goes elsewhere finds the others from there.
                (itself && elsewhere && Path::new(written).is_relative() && place.is_file())
                    .then(|| relative(folder_of(after), &named))
            };
            let mut files = vec![(file.clone(), root.join(after))];
            if workflow {
                files.push((layout_path(&file), layout_path(&root.join(after))));
            }
            for (from, at) in files {
                let Ok(before) = std::fs::read_to_string(&from) else {
                    continue;
                };
                let (text, count) = replaced(&before, change);
                if count > 0 {
                    *changes.entry(other.path.clone()).or_default() += count;
                    writes.push((at, before, text));
                }
            }
        }
        plan.changes = (changes.into_iter())
            .map(|(path, places)| Renaming { path, places })
            .collect();
        plan.refused = refused;
        Ok(Work {
            plan,
            moves,
            writes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_as_seen_from_a_folder() {
        assert_eq!(relative("", "a/b.png"), "a/b.png");
        assert_eq!(relative("a", "a/b.png"), "b.png");
        assert_eq!(relative("a/c", "a/b.png"), "../b.png");
        assert_eq!(relative("x", "a/b.png"), "../a/b.png");
        assert_eq!(ending("a.b/part.v2.ovflow.json"), ".ovflow.json");
        assert_eq!(ending("a/part.png"), ".png");
    }

    #[test]
    fn only_values_are_replaced_and_the_rest_keeps_its_bytes() {
        let text =
            "{ \"a.png\" : [\"a.png\",  \"\\u0061.png\", \"say \\\"a.png\\\"\"],\n\"n\":1.50 }";
        let (new, count) = replaced(text, |v| (v == "a.png").then(|| "ü.png".to_owned()));
        assert_eq!(count, 2);
        assert_eq!(
            new,
            "{ \"a.png\" : [\"ü.png\",  \"ü.png\", \"say \\\"a.png\\\"\"],\n\"n\":1.50 }"
        );
    }
}
