//! What is in a project folder, what uses what, and what is missing.
//!
//! An index, not a registry: everything in it is read from the files
//! themselves and can be thrown away. What a file is comes from the format it
//! names; formats of resources come from the [`Registry`], so that those of
//! extensions are found like the built-in ones. Reading again
//! ([`ProjectIndex::refresh`]) opens only files that have changed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use ov_core::Registry;
use ov_engine::{Workflow, compile};
use serde::Serialize;
use serde_json::Value;

use crate::compare::resource_paths;

/// Files looked at; a folder with more is not a project.
pub const MAX_FILES: usize = 50_000;
/// A larger JSON file is listed but not read for references.
const MAX_JSON: u64 = 32 << 20;
/// The file at the root of a project that says what it is called.
pub const PROJECT_FILE: &str = "openvision.project.json";
/// The format of [`PROJECT_FILE`].
pub const PROJECT_FORMAT: &str = "openvision.project";

/// What a file is to a person.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Workflow,
    /// Saved values a workflow loads: models, patterns, calibrations, tensors.
    Resource,
    Dataset,
    Test,
    /// Studies, optimizations, trainings: what was found out.
    Evidence,
    Image,
    /// Another document of OpenVision.
    Other,
}

/// One file that another names.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Reference {
    /// Relative to the project, with `/`; as it is written when it is
    /// outside.
    pub path: String,
    /// Where it is named: a node (`load_model`, `function/node`) or a key of
    /// the document (`workflow`).
    pub from: String,
    pub missing: bool,
    /// Named by its full path, or not in the folder of the project: where
    /// the folder is copied to, it is not found.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub outside: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectEntry {
    /// Relative to the project, with `/`: what a file is called here.
    pub path: String,
    pub category: Category,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format_version: Option<u32>,
    /// The name it has inside.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub references: Vec<Reference>,
    /// Functions of a workflow.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub functions: Vec<String>,
    /// Node types a workflow uses.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub node_types: Vec<String>,
    /// Why this version cannot use it as it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ProjectProblem>>", optional))]
    pub problems: Vec<ProjectProblem>,
    /// When the file was written and how large it was then.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    stamp: Stamp,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectProblem {
    /// Stable, kebab-case: `unreadable`, `newer-format`, or the code of a
    /// diagnostic of the workflow.
    pub code: String,
    pub message: String,
}

/// What [`ProjectIndex::refresh`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Refreshed {
    pub files: usize,
    /// Opened, because they are new or have changed.
    pub read: usize,
    pub removed: usize,
}

#[derive(Debug, Default)]
pub struct ProjectIndex {
    root: PathBuf,
    entries: BTreeMap<String, ProjectEntry>,
    /// Files that are nothing to OpenVision, so as not to open them again.
    others: BTreeMap<String, Stamp>,
    /// There are more than [`MAX_FILES`].
    truncated: bool,
}

/// What is asked for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectQuery {
    /// In the path, the name, a function or a node type, whatever the case.
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub category: Option<Category>,
    /// Only what has a problem or misses a file.
    pub problems: bool,
    pub offset: u32,
    /// 0: 100.
    pub limit: u32,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectPage {
    /// How many there are in all.
    pub total: u32,
    pub entries: Vec<ProjectEntry>,
    /// The folder has more files than are looked at.
    pub truncated: bool,
}

type Stamp = Option<(std::time::SystemTime, u64)>;

/// A path as the index writes it: relative to the root, with `/`, without
/// `..`; `None` when it leaves the root.
pub(crate) fn inside(root: &Path, path: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for part in path.strip_prefix(root).ok()?.components() {
        match part {
            Component::Normal(p) => parts.push(p.to_str()?.to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn is_image(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "pgm" | "ppm" | "pbm" | "webp"
    )
}

/// Keys whose value is always a file.
const FILE_KEYS: [&str; 4] = ["workflow", "path", "file", "dataset"];

impl ProjectIndex {
    /// Reads a folder.
    pub fn open(root: &Path, registry: &Registry) -> std::io::Result<Self> {
        std::fs::read_dir(root)?;
        let mut index = Self {
            root: root.to_path_buf(),
            ..Self::default()
        };
        index.refresh(registry);
        Ok(index)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Brings the index up to date.
    pub fn refresh(&mut self, registry: &Registry) -> Refreshed {
        let mut found = Vec::new();
        self.truncated = !walk(&self.root, &mut found);
        let mut before = std::mem::take(&mut self.entries);
        let others = std::mem::take(&mut self.others);
        let mut did = Refreshed {
            files: found.len(),
            ..Refreshed::default()
        };
        for (file, stamp) in found {
            let Some(path) = inside(&self.root, &file) else {
                continue;
            };
            if stamp.is_some() && others.get(&path) == Some(&stamp) {
                self.others.insert(path, stamp);
                continue;
            }
            let known = before.remove(&path);
            let known = known.filter(|e| stamp.is_some() && e.stamp == stamp);
            let entry = known.or_else(|| {
                did.read += 1;
                read(&self.root, &file, &path, stamp, registry)
            });
            match entry {
                Some(entry) => {
                    self.entries.insert(path, entry);
                }
                None => {
                    self.others.insert(path, stamp);
                }
            }
        }
        did.removed = before.len();
        // What is missing may have come, and what was there may have gone.
        let mut there: BTreeMap<String, bool> = BTreeMap::new();
        for entry in self.entries.values_mut() {
            let folder = self.root.join(&entry.path);
            let folder = folder.parent().unwrap_or(&self.root);
            for reference in &mut entry.references {
                let exists = there.entry(reference.path.clone()).or_insert_with(|| {
                    self.root.join(&reference.path).exists()
                        || folder.join(&reference.path).exists()
                });
                reference.missing = !*exists;
            }
        }
        did
    }

    /// The folder has more files than are looked at.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    pub fn entry(&self, path: &str) -> Option<&ProjectEntry> {
        self.entries.get(path)
    }

    pub fn entries(&self) -> impl Iterator<Item = &ProjectEntry> {
        self.entries.values()
    }

    pub fn find(&self, query: &ProjectQuery) -> ProjectPage {
        let text = query.text.to_lowercase();
        let has = |s: &String| s.to_lowercase().contains(&text);
        let found: Vec<&ProjectEntry> = (self.entries.values())
            .filter(|e| query.category.is_none_or(|c| c == e.category))
            .filter(|e| {
                !query.problems || !e.problems.is_empty() || e.references.iter().any(|r| r.missing)
            })
            .filter(|e| {
                has(&e.path)
                    || has(&e.name)
                    || e.functions.iter().any(has)
                    || e.node_types.iter().any(has)
            })
            .collect();
        let limit = if query.limit == 0 { 100 } else { query.limit };
        ProjectPage {
            total: found.len() as u32,
            entries: (found.into_iter())
                .skip(query.offset as usize)
                .take(limit as usize)
                .cloned()
                .collect(),
            truncated: self.truncated,
        }
    }

    /// Files that name this one, with where they do.
    pub fn used_by(&self, path: &str) -> Vec<(String, Reference)> {
        (self.entries.values())
            .flat_map(|e| e.references.iter().map(move |r| (e, r)))
            .filter(|(_, r)| r.path == path)
            .map(|(e, r)| (e.path.clone(), r.clone()))
            .collect()
    }

    /// Every file that needs this one, through others too: what a change of
    /// it may concern. By what files name, not by what happens when they run.
    pub fn may_concern(&self, path: &str) -> Vec<String> {
        let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for entry in self.entries.values() {
            for reference in &entry.references {
                (users.entry(&reference.path).or_default()).push(&entry.path);
            }
        }
        let mut reached: BTreeSet<&str> = BTreeSet::new();
        let mut next = vec![path];
        while let Some(path) = next.pop() {
            for user in users.get(path).into_iter().flatten() {
                if reached.insert(user) {
                    next.push(user);
                }
            }
        }
        reached.remove(path);
        reached.into_iter().map(str::to_owned).collect()
    }
}

/// The files of a folder and those in it, in order; false when there are
/// too many. What tools keep for themselves is left out: folders whose name
/// begins with a dot, build results, and the insides of dataset stores.
fn walk(folder: &Path, found: &mut Vec<(PathBuf, Stamp)>) -> bool {
    const LEFT_OUT: [&str; 5] = ["target", "node_modules", "objects", "cache", "dist"];
    let Ok(entries) = std::fs::read_dir(folder) else {
        return true;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Links are not followed: they can lead round in a circle.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.starts_with('.') || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if !LEFT_OUT.contains(&name.as_ref()) && !walk(&entry.path(), found) {
                return false;
            }
        } else if name.ends_with(".json") || is_image(&name) || name.ends_with(".onnx") {
            if found.len() >= MAX_FILES {
                return false;
            }
            let stamp = entry.metadata().ok();
            let stamp = stamp.and_then(|m| Some((m.modified().ok()?, m.len())));
            found.push((entry.path(), stamp));
        }
    }
    true
}

fn problem(code: &str, message: String) -> ProjectProblem {
    ProjectProblem {
        code: code.to_owned(),
        message,
    }
}

/// What a file is and names; `None` for one that is nothing to OpenVision.
fn read(
    root: &Path,
    file: &Path,
    path: &str,
    stamp: Stamp,
    registry: &Registry,
) -> Option<ProjectEntry> {
    let bytes = stamp.map_or(0, |(_, bytes)| bytes);
    let mut entry = ProjectEntry {
        path: path.to_owned(),
        category: Category::Image,
        format: None,
        format_version: None,
        name: String::new(),
        bytes,
        references: Vec::new(),
        functions: Vec::new(),
        node_types: Vec::new(),
        problems: Vec::new(),
        stamp,
    };
    if is_image(path) {
        return Some(entry);
    }
    let known = registry.resource_formats().find(|f| f.matches(file));
    if !path.ends_with(".json") || bytes > MAX_JSON {
        entry.category = Category::Resource;
        entry.format = known.map(|f| f.format.format.clone());
        return (known.is_some() || !path.ends_with(".json")).then_some(entry);
    }
    let text = std::fs::read_to_string(file).ok()?;
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(e) => {
            // Only what claims by its name to be ours is worth a complaint.
            let ours = known.is_some() || path.contains(".ov");
            entry.category = Category::Other;
            entry.problems = vec![problem("unreadable", e.to_string())];
            return ours.then_some(entry);
        }
    };
    let format = value.get("format")?.as_str()?.to_owned();
    let version = value.get("format_version").and_then(Value::as_u64);
    entry.format_version = version.and_then(|v| u32::try_from(v).ok());
    entry.name = (value.get("name").or_else(|| value.get("title")))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let resource = (registry.resource_formats()).find(|f| f.format.format == format);
    entry.category = match format.as_str() {
        ov_engine::WORKFLOW_FORMAT => Category::Workflow,
        // It belongs to its workflow and is nothing by itself.
        crate::layout::LAYOUT_FORMAT => return None,
        // What the project is called: its title, not one of its files.
        PROJECT_FORMAT => return None,
        crate::dataset::DATASET_FORMAT | "openvision.dataset-store" => Category::Dataset,
        "openvision.test" => Category::Test,
        "openvision.study" | "openvision.optimization" | "openvision.training-experiment" => {
            Category::Evidence
        }
        _ if resource.is_some() => Category::Resource,
        _ if format.starts_with("openvision.") => Category::Other,
        _ => return None,
    };
    entry.format = Some(format);
    if let (Some(resource), Some(version)) = (resource, entry.format_version) {
        let most = resource.format.version;
        if version > most {
            let text = format!("version {version}; this one reads up to {most}");
            entry.problems.push(problem("newer-format", text));
        }
    }
    let folder = file.parent().unwrap_or(root);
    let refer = |written: &str, from: String| {
        let place = folder.join(written);
        let within = inside(root, &place);
        Reference {
            outside: within.is_none() || Path::new(written).is_absolute(),
            path: within.unwrap_or_else(|| written.to_owned()),
            from,
            missing: !place.exists(),
        }
    };
    let mut references = BTreeSet::new();
    if entry.category == Category::Workflow {
        match Workflow::from_json(&text) {
            Ok(workflow) => {
                describe(&mut entry, &workflow, registry);
                for (node, path) in resource_paths(&workflow, registry) {
                    references.insert(refer(&path, node));
                }
            }
            Err(e) => entry.problems.push(problem("unreadable", e.to_string())),
        }
    }
    named(&value, "", &mut |key, written| {
        let plausible = written.len() < 1024 && !written.contains('\n') && written.contains('.');
        let always = FILE_KEYS.contains(&key) && is_document(written);
        if plausible && (always || folder.join(written).is_file()) {
            let reference = refer(written, key.to_owned());
            if !references.iter().any(|r| r.path == reference.path) {
                references.insert(reference);
            }
        }
    });
    references.retain(|r| r.path != entry.path);
    entry.references = references.into_iter().collect();
    Some(entry)
}

/// What is in a workflow, and what this version cannot do with it.
fn describe(entry: &mut ProjectEntry, workflow: &Workflow, registry: &Registry) {
    let errors = compile(workflow, registry).diagnostics;
    let errors = errors.into_iter().filter(ov_core::Diagnostic::is_error);
    (entry.problems).extend(errors.map(|d| problem(d.code, d.message)).take(20));
    entry.functions = (workflow.subgraphs.keys())
        .map(ToString::to_string)
        .collect();
    let functions = workflow.subgraphs.values().map(ov_engine::Subgraph::graph);
    let types: BTreeSet<String> = std::iter::once(workflow.graph())
        .chain(functions)
        .flat_map(|g| g.nodes.values())
        .filter_map(|n| n.node_type().map(ToString::to_string))
        .collect();
    entry.node_types = types.into_iter().collect();
}

/// Written so that it can only be a file of ours.
fn is_document(written: &str) -> bool {
    written.ends_with(".json") || written.ends_with(".onnx")
}

/// Every text of a document with the key it stands at.
fn named(value: &Value, key: &str, see: &mut impl FnMut(&str, &str)) {
    match value {
        Value::String(text) => see(key, text),
        Value::Array(items) => items.iter().for_each(|v| named(v, key, see)),
        Value::Object(map) => map.iter().for_each(|(k, v)| named(v, k, see)),
        _ => {}
    }
}
