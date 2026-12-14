//! Learning OpenVision with OpenVision (docs/learning.md): finding what
//! explains something, copying an example, trying what a number does, and
//! seeing which steps of a tutorial are done.
//!
//! The reference of a node is made from its registered definition; entries of
//! extensions ([`ov_core::learning`]) add to it. Nothing here needs a network.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use ov_core::learning::{Goal, LearningEntry, LearningKind, ParameterNote};
use ov_core::{
    ExtensionId, Image, InterfaceId, Literal, NodeDefinition, NodeTypeId, Registry, Value,
};
use ov_engine::{
    Binding, Executor, NodeKind, NodeStatus, RunOptions, RunStatus, Workflow, compile,
};
use serde::Serialize;

use crate::session::Session;

/// The most one answer lists.
const MOST: usize = 60;

/// Something that was found.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    /// Of an entry, or `node:` and the id of a node type.
    pub id: String,
    pub kind: LearningKind,
    pub title: String,
    pub summary: String,
    /// Where it was found, when not in its title: a parameter, a code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub where_: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LearningPage {
    pub found: Vec<Found>,
    pub total: usize,
}

/// What there is to say about a node type beside its definition.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeHelp {
    pub definition: NodeDefinition,
    pub extension: ExtensionId,
    /// What its inputs do when they are changed, by the entries about it.
    pub parameters: Vec<ParameterNote>,
    /// Codes its description says it may fail with, and the entries that
    /// explain them.
    pub codes: Vec<(String, Option<Found>)>,
}

/// One entry, or one node, and where to go from there.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LearningView {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub entry: Option<LearningEntry>,
    /// The extension the entry comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub extension: Option<ExtensionId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub node: Option<NodeHelp>,
    /// The files an example brings along, and their size in bytes.
    pub files: Vec<(String, usize)>,
    /// Why the demonstration cannot be shown here.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unavailable: Option<String>,
    pub related: Vec<Found>,
    /// Examples and tutorials that use the node.
    pub used_in: Vec<Found>,
}

/// An example in a folder of its own.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Copied {
    pub folder: String,
    /// The file to open.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open: Option<String>,
    pub written: Vec<String>,
    /// Were there already and are not as the example has them: left alone.
    pub kept: Vec<String>,
}

/// What a demonstration showed for one value.
#[derive(Clone, Debug)]
pub struct Demonstrated {
    pub before: Image,
    pub after: Image,
    /// The other outputs, as people read them.
    pub values: BTreeMap<String, String>,
}

/// Whether the goals of a step hold now.
pub type Reached = Vec<bool>;

#[derive(Debug, thiserror::Error)]
pub enum LearnError {
    #[error("nothing explains `{0}`")]
    Unknown(String),
    #[error("`{0}` has nothing to copy")]
    NoFiles(String),
    #[error("{0}")]
    NotShown(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl LearnError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown(_) => "unknown-learning-entry",
            Self::NoFiles(_) => "nothing-to-copy",
            Self::NotShown(_) => "demonstration-failed",
            Self::Io(_) => "io",
        }
    }
}

const NODE: &str = "node:";

/// Whether every word is the beginning of one in `text`; better the earlier it stands.
fn hit(text: &str, words: &[String]) -> Option<usize> {
    let text = text.to_lowercase();
    let mut at = 0;
    for word in words {
        let found = text.match_indices(word.as_str()).find(|(i, _)| {
            let before = text[..*i].chars().next_back();
            before.is_none_or(|c| !c.is_alphanumeric())
        });
        at += found?.0;
    }
    Some(at)
}

fn of_entry(e: &LearningEntry) -> Found {
    Found {
        id: e.id.clone(),
        kind: e.kind,
        title: e.title.clone(),
        summary: e.summary.clone(),
        where_: None,
    }
}

fn of_node(d: &NodeDefinition) -> Found {
    let first = d.description.split_inclusive(['.', ';']).next();
    Found {
        id: format!("{NODE}{}", d.id),
        kind: LearningKind::Node,
        title: d.display_name.clone(),
        summary: first.unwrap_or_default().trim_end_matches(';').to_owned(),
        where_: None,
    }
}

/// Finds entries and nodes by words, of one kind if `kind` says which;
/// without words, all entries that are no notes on a node.
pub fn find(registry: &Registry, text: &str, kind: Option<LearningKind>) -> LearningPage {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let mut all: Vec<((u8, usize, String), Found)> = Vec::new();
    let mut add = |rank: Option<(u8, usize, Option<String>)>, found: Found| {
        if let Some((rank, at, place)) = rank {
            let key = (rank, at, found.title.to_lowercase());
            all.push((
                key,
                Found {
                    where_: place,
                    ..found
                },
            ));
        }
    };
    let wanted = |k: LearningKind| kind.is_none_or(|kind| kind == k);
    for (c, _) in registry.learning() {
        let e = &c.entry;
        // Notes on a node are read where the node is.
        if !wanted(e.kind) || (e.kind == LearningKind::Node && words.is_empty()) {
            continue;
        }
        let whole = || format!("{} {}", e.summary, e.text.join(" "));
        let code = || e.codes.iter().find(|c| hit(c, &words).is_some());
        let rank = if words.is_empty() {
            Some((0, 0, None))
        } else if let Some(at) = hit(&e.title, &words) {
            Some((0, at, None))
        } else if let Some(code) = code() {
            Some((0, 0, Some(code.clone())))
        } else if let Some(at) = hit(&e.also.join(" "), &words) {
            Some((1, at, None))
        } else {
            hit(&whole(), &words).map(|at| (3, at, None))
        };
        add(rank, of_entry(e));
    }
    if wanted(LearningKind::Node) && (!words.is_empty() || kind.is_some()) {
        for node in registry.nodes() {
            let d = &node.definition;
            let name = format!("{} {}", d.display_name, d.id);
            let port = || {
                let port = d
                    .inputs
                    .iter()
                    .find(|p| hit(&p.display_name, &words).is_some());
                port.map(|p| (2, 0, Some(p.display_name.clone())))
            };
            let rank = match hit(&name, &words) {
                Some(at) => Some((1, at, None)),
                None => port().or_else(|| {
                    let text = format!("{} {}", d.category, d.description);
                    hit(&text, &words).map(|at| (4, at, None))
                }),
            };
            add(rank, of_node(d));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let total = all.len();
    let most = if words.is_empty() { total } else { MOST };
    let found = all.into_iter().take(most).map(|(_, f)| f).collect();
    LearningPage { found, total }
}

/// The entry that explains a code, if one does.
pub fn explaining<'a>(registry: &'a Registry, code: &str) -> Option<&'a LearningEntry> {
    let mut entries = registry.learning().map(|(c, _)| &c.entry);
    entries.find(|e| e.codes.iter().any(|c| c == code))
}

/// The node types a workflow file of an example uses.
fn types_in(bytes: &[u8]) -> BTreeSet<NodeTypeId> {
    let workflow = std::str::from_utf8(bytes).ok().map(Workflow::from_json);
    let Some(Ok(workflow)) = workflow else {
        return BTreeSet::new();
    };
    let inner = workflow.subgraphs.values().flat_map(|s| s.nodes.values());
    let nodes = workflow.nodes.values().chain(inner);
    nodes
        .filter_map(|n| match &n.kind {
            NodeKind::Node { ty, .. } => Some(ty.clone()),
            _ => None,
        })
        .collect()
}

/// An entry, `node:` and a node type, or `code:` and a code.
pub fn about(registry: &Registry, id: &str) -> Result<LearningView, LearnError> {
    let unknown = || LearnError::Unknown(id.to_owned());
    if let Some(code) = id.strip_prefix("code:") {
        let entry = explaining(registry, code).ok_or_else(unknown)?;
        return about(registry, &entry.id.clone());
    }
    if let Some(node) = id.strip_prefix(NODE) {
        let ty = NodeTypeId::new(node).map_err(|_| unknown())?;
        let node = registry.node(&ty).ok_or_else(unknown)?;
        let mut view = LearningView {
            id: id.to_owned(),
            entry: None,
            extension: None,
            files: Vec::new(),
            unavailable: None,
            related: Vec::new(),
            used_in: Vec::new(),
            node: Some(NodeHelp {
                definition: node.definition.clone(),
                extension: node.extension.clone(),
                parameters: Vec::new(),
                codes: codes_in(registry, &node.definition.description),
            }),
        };
        for (c, by) in registry.learning() {
            let e = &c.entry;
            let names = e.nodes.contains(&ty);
            let uses = || {
                c.files
                    .iter()
                    .any(|f| f.path.ends_with(".ovflow.json") && types_in(&f.bytes).contains(&ty))
            };
            let in_steps = || e.tutorial.is_some() && names;
            if e.kind == LearningKind::Node && names {
                let has = |n: &&ParameterNote| node.definition.input(n.port.as_str()).is_some();
                if let Some(help) = &mut view.node {
                    help.parameters
                        .extend(e.parameters.iter().filter(has).cloned());
                }
                // The first that is about it speaks for it; more are related.
                if view.entry.is_none() {
                    view.entry = Some(e.clone());
                    view.extension = Some(by.clone());
                    view.unavailable = cannot_show(registry, c);
                } else {
                    view.related.push(of_entry(e));
                }
            } else if in_steps() || uses() {
                view.used_in.push(of_entry(e));
            } else if names {
                view.related.push(of_entry(e));
            }
        }
        if let Some(e) = &view.entry {
            let more = listed(registry, &e.related);
            view.related.extend(more);
        }
        once(&mut view.related);
        return Ok(view);
    }
    let (c, by) = registry.learning_entry(id).ok_or_else(unknown)?;
    let nodes = c.entry.nodes.iter().filter_map(|n| registry.node(n));
    let mut related: Vec<Found> = nodes.map(|n| of_node(&n.definition)).collect();
    related.extend(listed(registry, &c.entry.related));
    once(&mut related);
    Ok(LearningView {
        id: id.to_owned(),
        entry: Some(c.entry.clone()),
        extension: Some(by.clone()),
        node: None,
        files: c
            .files
            .iter()
            .map(|f| (f.path.clone(), f.bytes.len()))
            .collect(),
        unavailable: cannot_show(registry, c),
        related,
        used_in: Vec::new(),
    })
}

/// Each thing once, where it stands first.
fn once(all: &mut Vec<Found>) {
    let mut seen = BTreeSet::new();
    all.retain(|f| seen.insert(f.id.clone()));
}

fn listed(registry: &Registry, ids: &[String]) -> Vec<Found> {
    let one = |id: &String| match id.strip_prefix(NODE) {
        Some(node) => {
            let node = registry.node(&NodeTypeId::new(node).ok()?)?;
            Some(of_node(&node.definition))
        }
        None => registry.learning_entry(id).map(|(c, _)| of_entry(&c.entry)),
    };
    ids.iter().filter_map(one).collect()
}

/// The codes a description names: `like-this`.
fn codes_in(registry: &Registry, text: &str) -> Vec<(String, Option<Found>)> {
    let quoted = text.split('`').skip(1).step_by(2);
    let code = |s: &&str| {
        s.contains(['-', '_'])
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || "-_".contains(c))
    };
    let mut seen = BTreeSet::new();
    quoted
        .filter(code)
        .filter(|c| seen.insert((*c).to_owned()))
        .map(|c| (c.to_owned(), explaining(registry, c).map(of_entry)))
        .collect()
}

fn cannot_show(registry: &Registry, c: &ov_core::learning::LearningContribution) -> Option<String> {
    let d = c.entry.demonstration.as_ref()?;
    let workflow = Workflow::from_json(&d.workflow.to_string());
    let Ok(workflow) = workflow else {
        return Some("its workflow cannot be read".into());
    };
    let made = compile(&workflow, registry);
    let mut errors = made.diagnostics.into_iter().filter(|d| d.is_error());
    errors.next().map(|d| d.message)
}

/// Carries out a demonstration with one value. Its workflow has nothing to
/// do with any document.
pub fn demonstrate(registry: &Registry, id: &str, value: f64) -> Result<Demonstrated, LearnError> {
    let unknown = || LearnError::Unknown(id.to_owned());
    let not = |why: &str| LearnError::NotShown(why.to_owned());
    let (c, _) = registry.learning_entry(id).ok_or_else(unknown)?;
    let (Some(d), Some(picture)) = (&c.entry.demonstration, c.picture) else {
        return Err(not("the entry has no demonstration"));
    };
    let workflow = Workflow::from_json(&d.workflow.to_string()).map_err(|e| not(&e.to_string()))?;
    let made = compile(&workflow, registry);
    let Some(plan) = made.plan else {
        let why = made.diagnostics.first().map(|d| d.message.clone());
        return Err(LearnError::NotShown(why.unwrap_or_default()));
    };
    let mut executor = Executor::new(plan).map_err(|e| not(&e.to_string()))?;
    let before = std::panic::catch_unwind(picture).map_err(|_| not("its picture failed"))?;
    let value = value.clamp(d.from, d.to);
    let name = |s: &str| InterfaceId::new(s).map_err(|_| not("an input has no valid name"));
    let input = name(&d.input)?;
    // A whole number where the workflow wants one.
    let whole = workflow.inputs.get(&input).map(|i| i.ty.to_string()) == Some("core.int".into());
    let number = if whole {
        Value::Int(value.round() as i64)
    } else {
        Value::Float(value)
    };
    let inputs = BTreeMap::from([
        (name("image")?, Value::Image(before.clone())),
        (input, number),
    ]);
    let options = RunOptions {
        effects: ov_engine::EffectPolicy::Refuse,
        ..RunOptions::default()
    };
    let report = executor.run(&inputs, &options);
    if report.status != RunStatus::Completed {
        let mut failed = report
            .nodes
            .iter()
            .filter_map(|n| Some(n.error.as_ref()?.message.clone()));
        return Err(LearnError::NotShown(
            failed.next().unwrap_or_else(|| "it did not run".into()),
        ));
    }
    let mut after = None;
    let mut values = BTreeMap::new();
    for (id, output) in &report.outputs {
        match &output.value {
            Some(Value::Image(image)) if id.as_str() == "image" => after = Some(image.clone()),
            Some(value) => {
                let shown = workflow.outputs.get(id).map(|o| o.description.clone());
                values.insert(
                    shown
                        .filter(|d| !d.is_empty())
                        .unwrap_or_else(|| id.to_string()),
                    plain(value),
                );
            }
            None => {}
        }
    }
    let after = after.ok_or_else(|| not("it published no picture"))?;
    Ok(Demonstrated {
        before,
        after,
        values,
    })
}

fn plain(value: &Value) -> String {
    match value {
        Value::Float(x) => format!("{:.2}", x),
        Value::Int(x) => x.to_string(),
        Value::Bool(x) => if *x { "yes" } else { "no" }.to_owned(),
        Value::String(s) => s.to_string(),
        Value::Enum(e) => e.variant().as_str().replace('_', " "),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Writes what an example or tutorial brings along into `folder`. A file
/// that is there stays as it is: one may have worked on it.
pub fn copy(registry: &Registry, id: &str, folder: &Path) -> Result<Copied, LearnError> {
    let (c, _) = (registry.learning_entry(id)).ok_or_else(|| LearnError::Unknown(id.to_owned()))?;
    if c.files.is_empty() {
        return Err(LearnError::NoFiles(id.to_owned()));
    }
    let (mut written, mut kept) = (Vec::new(), Vec::new());
    for file in &c.files {
        let to: PathBuf = file
            .path
            .split('/')
            .fold(folder.to_owned(), |at, part| at.join(part));
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::read(&to) {
            Ok(there) if there == *file.bytes => {}
            Ok(_) => kept.push(file.path.clone()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::write(&to, &file.bytes)?;
                written.push(file.path.clone());
            }
            Err(e) => return Err(e.into()),
        }
    }
    let example = c.entry.example.as_ref().and_then(|e| e.open.as_ref());
    let open = example.or(c.entry.tutorial.as_ref().map(|t| &t.open));
    Ok(Copied {
        folder: folder.display().to_string(),
        open: open.map(|o| folder.join(o).display().to_string()),
        written,
        kept,
    })
}

impl Session {
    /// Which steps of a tutorial are done in this document: for each of them,
    /// whether all its goals hold. `shown` is the type of the node one looks at.
    pub fn steps_reached(
        &self,
        id: &str,
        shown: Option<&NodeTypeId>,
    ) -> Result<Reached, LearnError> {
        let entry = self.registry().learning_entry(id).map(|(c, _)| &c.entry);
        let Some(tutorial) = entry.and_then(|e| e.tutorial.as_ref()) else {
            return Err(LearnError::Unknown(id.to_owned()));
        };
        let reached = |goal: &Goal| self.holds(goal, shown);
        Ok(tutorial
            .steps
            .iter()
            .map(|s| s.goals.iter().all(reached))
            .collect())
    }

    fn holds(&self, goal: &Goal, shown: Option<&NodeTypeId>) -> bool {
        let workflow = self.workflow();
        let of = |wanted: &NodeTypeId| {
            let wanted = wanted.clone();
            workflow
                .nodes
                .iter()
                .filter(move |(_, n)| matches!(&n.kind, NodeKind::Node { ty, .. } if *ty == wanted))
        };
        // A run of something else says nothing about the workflow as it is.
        let run = self.last_run().filter(|r| r.revision == self.revision());
        match goal {
            Goal::Node { node } => of(node).next().is_some(),
            Goal::Connected { from, to } => of(to).any(|(_, n)| {
                n.inputs.values().any(|b| {
                    matches!(b, Binding::Connection { node, .. } if of(from).any(|(id, _)| id == node))
                })
            }),
            Goal::Value { node, port, equals } => of(node).any(|(_, n)| match n.inputs.get(port) {
                None => false,
                Some(Binding::Const(value)) => match equals {
                    Some(wanted) => same(value, wanted),
                    None => true,
                },
                Some(_) => equals.is_none(),
            }),
            Goal::Published { node } => {
                let mut all = workflow.outputs.values();
                all.any(|o| of(node).any(|(id, _)| *id == o.source.node))
            }
            Goal::Succeeded { node } => run.is_some_and(|r| {
                let done = |n: &&ov_engine::NodeReport| matches!(n.status, NodeStatus::Ok);
                r.report.nodes.iter().filter(done).any(|n| n.node_type == *node)
            }),
            Goal::Shown { node } => shown == Some(node),
            Goal::Decided { pass } => run.is_some_and(|r| {
                let mut all = r.report.outputs.values();
                r.report.status == RunStatus::Completed
                    && all.any(|o| matches!(o.value, Some(Value::Bool(b)) if b == *pass))
            }),
            Goal::Saved {} => self.path().is_some() && !self.is_dirty(),
        }
    }
}

fn same(value: &Literal, wanted: &serde_json::Value) -> bool {
    match (value, wanted.as_f64()) {
        (Literal::Int(a), Some(b)) => *a as f64 == b,
        (Literal::Float(a), Some(b)) => *a == b,
        _ => serde_json::to_value(value).is_ok_and(|v| v == *wanted),
    }
}
