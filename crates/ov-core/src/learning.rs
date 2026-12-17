//! What explains OpenVision to the people who use it: notes on nodes and
//! their parameters, concepts, problems, examples, demonstrations, tutorials.
//!
//! An extension contributes it like everything else
//! ([`crate::Registrar::register_learning`]); the reference of nodes, types
//! and ports is not repeated here, it is in their definitions. All of it is
//! data: text is shown as text, a demonstration is a workflow that the engine
//! runs by itself, and nothing in it is a command that would be carried out.

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Image, NodeTypeId, PortId};

/// The largest file an example may bring along, and all of them together.
pub const MAX_LEARNING_FILE: usize = 4 << 20;
pub const MAX_LEARNING_FILES: usize = 16 << 20;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningKind {
    /// Where to begin and how a part of the application is used.
    Guide,
    /// Steps a person takes in a workflow of their own.
    Tutorial,
    Example,
    /// A word of the trade.
    Concept,
    /// What a node does, in more than its description.
    Node,
    /// What is behind a code of a diagnostic, an error or a status.
    Problem,
    /// Entries to read and do one after the other, towards something.
    Path,
    /// Several ways to the same thing, and what speaks for each.
    Comparison,
    /// One value to change, and what comes out of it.
    Demonstration,
}

/// One thing to read, try or do.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningEntry {
    /// Stable; begins with the first segment of the extension's id:
    /// `openvision.threshold`.
    pub id: String,
    pub kind: LearningKind,
    pub title: String,
    /// One sentence.
    pub summary: String,
    /// What it belongs to, for lists: `Localization`. Nodes have their
    /// category.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub topic: String,
    /// Paragraphs of plain text.
    #[serde(default)]
    pub text: Vec<String>,
    /// A drawing of the principle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub figure: Option<Figure>,
    /// How it works, step by step.
    #[serde(default)]
    pub method: Vec<String>,
    /// When it is the right choice, and when it is not.
    #[serde(default)]
    pub suited: Vec<String>,
    #[serde(default)]
    pub unsuited: Vec<String>,
    #[serde(default)]
    pub mistakes: Vec<Mistake>,
    /// What decides how exact a result is, and what decides how long it takes.
    #[serde(default)]
    pub accuracy: Vec<String>,
    #[serde(default)]
    pub cost: Vec<String>,
    /// What to take instead.
    #[serde(default)]
    pub alternatives: Vec<Alternative>,
    /// Other words people look for it by.
    #[serde(default)]
    pub also: Vec<String>,
    /// The node types it is about.
    #[serde(default)]
    pub nodes: Vec<NodeTypeId>,
    /// What inputs of those nodes do when they are changed.
    #[serde(default)]
    pub parameters: Vec<ParameterNote>,
    /// The codes it explains.
    #[serde(default)]
    pub codes: Vec<String>,
    /// Ids of other entries.
    #[serde(default)]
    pub related: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub example: Option<Example>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub demonstration: Option<Demonstration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tutorial: Option<Tutorial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub path: Option<LearningPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub comparison: Option<Comparison>,
}

impl LearningEntry {
    /// An entry that says only this; the rest is filled in.
    pub fn new(id: &str, kind: LearningKind, title: &str, summary: &str) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            summary: summary.into(),
            topic: String::new(),
            text: Vec::new(),
            figure: None,
            method: Vec::new(),
            suited: Vec::new(),
            unsuited: Vec::new(),
            mistakes: Vec::new(),
            accuracy: Vec::new(),
            cost: Vec::new(),
            alternatives: Vec::new(),
            also: Vec::new(),
            nodes: Vec::new(),
            parameters: Vec::new(),
            codes: Vec::new(),
            related: Vec::new(),
            example: None,
            demonstration: None,
            tutorial: None,
            path: None,
            comparison: None,
        }
    }

    /// The entries and nodes its alternatives, steps and options name.
    pub fn leads(&self) -> impl Iterator<Item = &str> {
        let steps = self.path.iter().flat_map(|p| &p.steps);
        let options = self.comparison.iter().flat_map(|c| &c.options);
        (self.alternatives.iter().map(|a| a.entry.as_str()))
            .chain(steps.map(|s| s.entry.as_str()))
            .chain(options.map(|o| o.entry.as_str()))
    }
}

/// What often goes wrong, and what to do about it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mistake {
    pub what: String,
    pub instead: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    /// An entry, or `node:` and a node type.
    pub entry: String,
    /// When it is the better choice.
    pub when: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningPath {
    /// What one can do at the end.
    pub outcome: String,
    pub steps: Vec<LearningStep>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningStep {
    /// An entry, or `node:` and a node type.
    pub entry: String,
    /// What it is for on this way.
    pub why: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    /// What one has to decide.
    pub question: String,
    pub options: Vec<ComparedOption>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparedOption {
    pub name: String,
    /// An entry, or `node:` and a node type. A build may not have the node.
    pub entry: String,
    /// What speaks for it, what it needs, where it ends.
    pub choose: String,
    pub needs: String,
    pub limits: String,
}

/// The most shapes of one drawing.
pub const MAX_FIGURE_SHAPES: usize = 400;

/// A drawing as data: shapes in the colours of whoever shows it. It carries
/// nothing that would be interpreted.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Figure {
    pub width: f64,
    pub height: f64,
    /// What it shows, for who cannot see it.
    pub describes: String,
    /// What to notice.
    #[serde(default)]
    pub caption: String,
    /// The later ones over the earlier ones; x to the right, y down.
    pub shapes: Vec<FigureShape>,
}

/// What a shape stands for; the colour follows from the theme.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FigureTone {
    #[default]
    Line,
    /// Axes, guides, what is only there for orientation.
    Faint,
    /// A part or its surface.
    Part,
    /// What is measured or searched.
    Accent,
    /// Something to be told apart from `Accent`.
    Second,
    Good,
    Bad,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FigureAlign {
    Start,
    #[default]
    Middle,
    End,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "draw", rename_all = "snake_case", deny_unknown_fields)]
pub enum FigureShape {
    /// Through points, straight or smooth; `filled` closes it.
    Line {
        points: Vec<[f64; 2]>,
        #[serde(default)]
        tone: FigureTone,
        #[serde(default)]
        smooth: bool,
        #[serde(default)]
        dashed: bool,
        #[serde(default)]
        filled: bool,
        /// An arrow at its end.
        #[serde(default)]
        arrow: bool,
    },
    /// A rectangle around a point, turned by degrees (clockwise as seen).
    Box {
        at: [f64; 2],
        size: [f64; 2],
        #[serde(default)]
        angle: f64,
        #[serde(default)]
        tone: FigureTone,
        #[serde(default)]
        dashed: bool,
        #[serde(default)]
        filled: bool,
    },
    Disc {
        at: [f64; 2],
        radius: f64,
        #[serde(default)]
        tone: FigureTone,
        #[serde(default)]
        dashed: bool,
        #[serde(default)]
        filled: bool,
    },
    /// Arrows at both ends and a text in the middle.
    Measure {
        from: [f64; 2],
        to: [f64; 2],
        text: String,
        #[serde(default)]
        tone: FigureTone,
    },
    Text {
        at: [f64; 2],
        text: String,
        #[serde(default)]
        tone: FigureTone,
        #[serde(default)]
        align: FigureAlign,
    },
    /// Gray values of pixels, row by row from the upper left corner.
    Pixels {
        at: [f64; 2],
        cell: f64,
        rows: Vec<Vec<u8>>,
    },
}

impl Figure {
    fn problem(&self) -> Option<String> {
        let size = |n: f64| n.is_finite() && (1.0..=2000.0).contains(&n);
        if !size(self.width) || !size(self.height) {
            return Some("a drawing is 1 to 2000 units wide and high".into());
        }
        if self.describes.trim().is_empty() {
            return Some("a drawing says in words what it shows".into());
        }
        if self.shapes.is_empty() || self.shapes.len() > MAX_FIGURE_SHAPES {
            return Some(format!("a drawing has 1 to {MAX_FIGURE_SHAPES} shapes"));
        }
        let near = |p: &[f64; 2]| p.iter().all(|n| n.is_finite() && n.abs() <= 10_000.0);
        let fine = self.shapes.iter().all(|s| match s {
            FigureShape::Line { points, .. } => {
                (2..=1000).contains(&points.len()) && points.iter().all(near)
            }
            FigureShape::Box {
                at, size: s, angle, ..
            } => near(at) && near(s) && s.iter().all(|n| *n >= 0.0) && angle.is_finite(),
            FigureShape::Disc { at, radius, .. } => {
                near(at) && near(&[*radius, 0.0]) && *radius >= 0.0
            }
            FigureShape::Measure { from, to, .. } => near(from) && near(to),
            FigureShape::Text { at, .. } => near(at),
            FigureShape::Pixels { at, cell, rows } => {
                near(at) && size(*cell) && rows.len() <= 64 && rows.iter().all(|r| r.len() <= 64)
            }
        });
        (!fine).then(|| "a shape of its drawing has no proper place".into())
    }
}

/// What an input does, beyond what its definition says.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterNote {
    pub port: PortId,
    /// What it controls.
    pub controls: String,
    /// What happens when it is larger.
    #[serde(default)]
    pub more: String,
    /// What happens when it is smaller.
    #[serde(default)]
    pub less: String,
    /// What one gives up for what, and where it stops being useful.
    #[serde(default)]
    pub mind: String,
}

/// What stands behind the pictures and results of an example. Nothing here
/// says that an example is fit for production: none is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExampleLabel {
    /// Pictures made by a program.
    Synthetic,
    /// Photographs.
    RealImages,
    /// Uses a model that was trained.
    TrainedModel,
    /// Shows how something is done; its decisions are no inspection.
    Illustrative,
    /// Its results were checked by somebody who did not make it.
    IndependentlyValidated,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub labels: Vec<ExampleLabel>,
    /// SPDX expression of what it brings along.
    pub license: String,
    /// Where its pictures come from.
    pub source: String,
    /// The file to open first, one of those it brings along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open: Option<String>,
    /// What it needs that does not come with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub obtain: Option<Obtain>,
}

/// Something an example needs and OpenVision does not fetch by itself.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Obtain {
    pub what: String,
    pub license: String,
    /// What is transferred and what it takes on the disk, MiB.
    pub download_mb: u32,
    pub storage_mb: u32,
    /// How one knows it is the right one.
    pub integrity: String,
    /// What a person does to get it.
    pub how: String,
}

/// A small workflow that shows what one input does, carried out by the same
/// nodes as any other. It has an input `image` (the picture of the
/// contribution), the input [`Demonstration::input`], and an output `image`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Demonstration {
    /// A workflow document.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub workflow: serde_json::Value,
    /// The number one changes: an input of the workflow.
    pub input: String,
    pub name: String,
    #[serde(default)]
    pub unit: String,
    pub from: f64,
    pub to: f64,
    pub step: f64,
    pub start: f64,
    /// What to look for.
    pub look: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tutorial {
    /// What one has at the end.
    pub objective: String,
    /// What one should know or have before.
    #[serde(default)]
    pub needs: Vec<String>,
    /// About how long it takes a person, minutes.
    pub minutes: u32,
    /// The workflow it goes on in, one of the files it brings along.
    pub open: String,
    pub steps: Vec<TutorialStep>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TutorialStep {
    pub title: String,
    /// What to do and why.
    pub text: String,
    /// How, by keys as well as by pointer, for who does not find it.
    #[serde(default)]
    pub how: String,
    /// When it is done. All of them hold.
    pub goals: Vec<Goal>,
}

/// Something that is true of a workflow, its last run or what is shown of it:
/// it does not matter how a person got there.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    /// There is a node of this type.
    Node { node: NodeTypeId },
    /// A node of the type `to` reads a node of the type `from`.
    Connected { from: NodeTypeId, to: NodeTypeId },
    /// The input of a node of this type has a value of its own, equal to
    /// `equals` if that is given.
    Value {
        node: NodeTypeId,
        port: PortId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
        equals: Option<serde_json::Value>,
    },
    /// The workflow publishes a result of a node of this type.
    Published { node: NodeTypeId },
    /// A node of this type succeeded in a run of the workflow as it is.
    Succeeded { node: NodeTypeId },
    /// One looks at a node of this type.
    Shown { node: NodeTypeId },
    /// A valid run of the workflow as it is published this yes or no.
    Decided { pass: bool },
    /// The workflow is saved as it is.
    Saved {},
}

/// A file of an example or tutorial.
#[derive(Clone)]
pub struct LearningFile {
    /// A name without folders, or with folders below the example's.
    pub path: String,
    pub bytes: Cow<'static, [u8]>,
}

/// An entry as an extension registers it, with what is not text.
#[derive(Clone)]
pub struct LearningContribution {
    pub entry: LearningEntry,
    pub files: Vec<LearningFile>,
    /// Makes the picture of the demonstration.
    pub picture: Option<fn() -> Image>,
}

impl LearningContribution {
    pub fn new(entry: LearningEntry) -> Self {
        Self {
            entry,
            files: Vec::new(),
            picture: None,
        }
    }

    pub fn with_file(
        mut self,
        path: impl Into<String>,
        bytes: impl Into<Cow<'static, [u8]>>,
    ) -> Self {
        self.files.push(LearningFile {
            path: path.into(),
            bytes: bytes.into(),
        });
        self
    }

    pub fn with_picture(mut self, picture: fn() -> Image) -> Self {
        self.picture = Some(picture);
        self
    }

    /// Why it cannot be registered by extension `extension`.
    pub(crate) fn problem(&self, extension: &str) -> Option<String> {
        let e = &self.entry;
        let namespace = extension.split('.').next().unwrap_or(extension);
        let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c);
        if !e.id.starts_with(&format!("{namespace}.")) || !e.id.chars().all(fine) {
            return Some(format!(
                "its id is lowercase and begins with `{namespace}.`"
            ));
        }
        if e.title.trim().is_empty() || e.summary.trim().is_empty() {
            return Some("it needs a title and a summary".into());
        }
        let plain = |f: &LearningFile| {
            !f.path.is_empty()
                && f.path.split('/').all(|part| {
                    !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':'])
                })
        };
        if let Some(f) = self.files.iter().find(|f| !plain(f)) {
            return Some(format!("`{}` is not a path below its folder", f.path));
        }
        let size: usize = self.files.iter().map(|f| f.bytes.len()).sum();
        if size > MAX_LEARNING_FILES || self.files.iter().any(|f| f.bytes.len() > MAX_LEARNING_FILE)
        {
            return Some("its files are too large: say where they are obtained instead".into());
        }
        if let Some(x) = &e.example {
            if x.license.trim().is_empty() || x.source.trim().is_empty() || x.labels.is_empty() {
                return Some("an example says its licence, its source and what it is".into());
            }
            if let Some(open) = &x.open
                && !self.files.iter().any(|f| f.path == *open)
            {
                return Some(format!("`{open}` is not one of its files"));
            }
            if x.open.is_none() && x.obtain.is_none() {
                return Some("an example opens something or says how it is obtained".into());
            }
        }
        if let Some(d) = &e.demonstration {
            if self.picture.is_none() {
                return Some("a demonstration needs a picture".into());
            }
            let range = [d.from, d.to, d.step, d.start]
                .iter()
                .all(|n| n.is_finite());
            if !range || d.from >= d.to || d.step <= 0.0 || !(d.from..=d.to).contains(&d.start) {
                return Some("its range is not one".into());
            }
        }
        if let Some(problem) = e.figure.as_ref().and_then(Figure::problem) {
            return Some(problem);
        }
        if e.path.as_ref().is_some_and(|p| p.steps.is_empty()) {
            return Some("a learning path has steps".into());
        }
        if e.comparison.as_ref().is_some_and(|c| c.options.len() < 2) {
            return Some("a comparison has at least two options".into());
        }
        match &e.tutorial {
            Some(t) if !self.files.iter().any(|f| f.path == t.open) => {
                Some(format!("`{}` is not one of its files", t.open))
            }
            Some(t) if t.steps.is_empty() || t.steps.iter().any(|s| s.goals.is_empty()) => {
                Some("a tutorial has steps, and a step says when it is done".into())
            }
            _ => None,
        }
    }
}

impl fmt::Debug for LearningContribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LearningContribution({})", self.entry.id)
    }
}
