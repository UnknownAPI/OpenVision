//! Editor layout sidecar.
//!
//! Everything an editor needs to remember about a workflow that has no
//! effect on what the workflow computes lives here, in a file next to the
//! workflow (`name.ovflow.json` → `name.ovflow.layout.json`). Moving a node
//! or panning the canvas therefore never changes the workflow file.
//!
//! The file is written deterministically (sorted keys, integer positions,
//! LF, trailing newline). A missing, outdated or unreadable layout is never
//! an error for opening a workflow: positions are generated instead.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ov_core::{InterfaceId, Literal, NodeId, SubgraphId, VariableId};
use ov_engine::{Graph, VariableScope, Workflow, binding_dependencies};
use serde::{Deserialize, Serialize};

pub const LAYOUT_FORMAT: &str = "openvision.layout";
/// The version this build writes when the content needs it. Version 1 (no
/// `subgraphs`), 2 (no `groups`) and 3 (no `comments`, no group colours)
/// are still read, and a layout is written in the oldest version that holds
/// its content.
pub const LAYOUT_FORMAT_VERSION: u32 = 4;
pub const OLDEST_LAYOUT_FORMAT_VERSION: u32 = 1;

const COLUMN_SPACING: i32 = 280;
const ROW_SPACING: i32 = 160;

/// Editor state for one workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default)]
    pub viewport: Viewport,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeLayout>,
    /// Visual groups of the workflow's own graph, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, NodeGroup>,
    /// Notes on the workflow's own canvas, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comments: BTreeMap<String, CanvasComment>,
    /// The canvas of every subgraph that has been laid out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subgraphs: BTreeMap<SubgraphId, GraphLayout>,
    /// Values the editor supplies for workflow inputs when running. They are
    /// a testing convenience of the editor, not part of the workflow.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub run_inputs: BTreeMap<InterfaceId, Literal>,
    /// Values the editor supplies for configuration variables when running,
    /// in place of their defaults.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub run_variables: BTreeMap<VariableId, Literal>,
}

/// Editor state for the graph of one subgraph.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphLayout {
    #[serde(default)]
    pub viewport: Viewport,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeLayout>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, NodeGroup>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comments: BTreeMap<String, CanvasComment>,
}

/// A note on the canvas: text at a place, for people. Editor state only,
/// like groups: it never reaches the workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasComment {
    pub text: String,
    pub x: i32,
    pub y: i32,
    /// Width in canvas units (the editor's default when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub width: Option<u32>,
    /// A CSS colour name or `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
}

/// Longest comment text that is kept; longer text is cut.
pub const MAX_COMMENT_TEXT: usize = 4000;

impl CanvasComment {
    /// The comment with bounded text and width; `None` when it has no text.
    pub(crate) fn kept(&self) -> Option<Self> {
        let text: String = self.text.chars().take(MAX_COMMENT_TEXT).collect();
        (!text.trim().is_empty()).then(|| Self {
            text,
            x: self.x,
            y: self.y,
            width: self.width.map(|w| w.clamp(80, 4000)),
            color: self.color.as_ref().map(|c| c.chars().take(40).collect()),
        })
    }
}

/// A labelled frame around nodes on the canvas. Groups are editor state:
/// they live in the layout, never in the workflow, so they cannot change
/// what a workflow computes. A node may be in several groups.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeGroup {
    pub label: String,
    pub nodes: BTreeSet<NodeId>,
    /// A CSS colour name or `#rrggbb` for the frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
}

/// Longest group label that is kept; longer ones are cut.
pub const MAX_GROUP_LABEL: usize = 200;

impl NodeGroup {
    /// The group restricted to nodes that exist, with a bounded label;
    /// `None` when no node is left.
    pub(crate) fn kept(&self, exists: impl Fn(&NodeId) -> bool) -> Option<Self> {
        let nodes: BTreeSet<NodeId> = self.nodes.iter().filter(|n| exists(n)).cloned().collect();
        (!nodes.is_empty()).then(|| Self {
            label: self.label.chars().take(MAX_GROUP_LABEL).collect(),
            nodes,
            color: self.color.as_ref().map(|c| c.chars().take(40).collect()),
        })
    }
}

/// Canvas pan and zoom.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Viewport {
    /// Rounds to the precision that is stored, so that tiny floating-point
    /// differences do not produce file changes. Non-finite values fall back
    /// to the default.
    pub fn normalized(self) -> Self {
        if !(self.x.is_finite() && self.y.is_finite() && self.zoom.is_finite()) || self.zoom <= 0.0
        {
            return Self::default();
        }
        Self {
            x: self.x.round(),
            y: self.y.round(),
            zoom: (self.zoom * 1000.0).round() / 1000.0,
        }
    }
}

/// Position and display state of one node, in whole canvas units.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeLayout {
    pub x: i32,
    pub y: i32,
    /// Whether the node is drawn without its port list.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    format: String,
    format_version: u32,
    #[serde(default)]
    viewport: Viewport,
    #[serde(default)]
    nodes: BTreeMap<NodeId, NodeLayout>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    groups: BTreeMap<String, NodeGroup>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    comments: BTreeMap<String, CanvasComment>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    subgraphs: BTreeMap<SubgraphId, GraphLayout>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    run_inputs: BTreeMap<InterfaceId, Literal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    run_variables: BTreeMap<VariableId, Literal>,
}

/// Outcome of looking for a layout file.
#[derive(Debug, PartialEq)]
pub enum LayoutLoad {
    Loaded(Layout),
    /// There is no layout file.
    Missing,
    /// A file exists but cannot be used; the message says why.
    Unusable(String),
}

/// The sidecar path belonging to a workflow path.
pub fn layout_path(workflow_path: &Path) -> PathBuf {
    let name = workflow_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let layout_name = match name.strip_suffix(".ovflow.json") {
        Some(stem) => format!("{stem}.ovflow.layout.json"),
        None => format!("{name}.layout.json"),
    };
    workflow_path.with_file_name(layout_name)
}

impl Layout {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let file: LayoutFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.format != LAYOUT_FORMAT {
            return Err(format!(
                "expected format `{LAYOUT_FORMAT}`, found `{}`",
                file.format
            ));
        }
        if !(OLDEST_LAYOUT_FORMAT_VERSION..=LAYOUT_FORMAT_VERSION).contains(&file.format_version) {
            return Err(format!(
                "layout format version {} is not supported (this build supports versions {OLDEST_LAYOUT_FORMAT_VERSION} to {LAYOUT_FORMAT_VERSION})",
                file.format_version
            ));
        }
        let mut subgraphs = file.subgraphs;
        for graph in subgraphs.values_mut() {
            graph.viewport = graph.viewport.normalized();
        }
        Ok(Self {
            viewport: file.viewport.normalized(),
            nodes: file.nodes,
            groups: file.groups,
            comments: file.comments,
            subgraphs,
            run_inputs: file.run_inputs,
            run_variables: file.run_variables,
        })
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        let file = LayoutFile {
            format: LAYOUT_FORMAT.to_owned(),
            // The oldest version that holds the content: a layout without
            // groups stays readable by builds that predate them.
            format_version: if self.has_comments_or_colours() {
                LAYOUT_FORMAT_VERSION
            } else if self.has_groups() {
                3
            } else {
                2
            },
            viewport: self.viewport.normalized(),
            nodes: self.nodes.clone(),
            groups: self.groups.clone(),
            comments: self.comments.clone(),
            subgraphs: self.subgraphs.clone(),
            run_inputs: self.run_inputs.clone(),
            run_variables: self.run_variables.clone(),
        };
        let mut text = serde_json::to_string_pretty(&file)?;
        text.push('\n');
        Ok(text)
    }

    fn has_groups(&self) -> bool {
        !self.groups.is_empty() || self.subgraphs.values().any(|g| !g.groups.is_empty())
    }

    fn has_comments_or_colours(&self) -> bool {
        let coloured =
            |groups: &BTreeMap<String, NodeGroup>| groups.values().any(|g| g.color.is_some());
        !self.comments.is_empty()
            || coloured(&self.groups)
            || self
                .subgraphs
                .values()
                .any(|g| !g.comments.is_empty() || coloured(&g.groups))
    }

    /// The comments of the workflow's own graph (`None`) or of a subgraph,
    /// creating the entry of a subgraph.
    pub fn comments_mut(
        &mut self,
        subgraph: Option<&SubgraphId>,
    ) -> &mut BTreeMap<String, CanvasComment> {
        match subgraph {
            None => &mut self.comments,
            Some(id) => &mut self.subgraphs.entry(id.clone()).or_default().comments,
        }
    }

    pub fn load(path: &Path) -> LayoutLoad {
        match std::fs::read_to_string(path) {
            Ok(text) => match Self::from_json(&text) {
                Ok(layout) => LayoutLoad::Loaded(layout),
                Err(reason) => LayoutLoad::Unusable(reason),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => LayoutLoad::Missing,
            Err(error) => LayoutLoad::Unusable(error.to_string()),
        }
    }

    /// A copy restricted to what `workflow` still contains: entries for
    /// removed nodes, undeclared inputs and variables that are not
    /// configuration variables are dropped. This is what is
    /// written to disk.
    pub fn pruned_for(&self, workflow: &Workflow) -> Layout {
        Layout {
            viewport: self.viewport.normalized(),
            nodes: self
                .nodes
                .iter()
                .filter(|(id, _)| workflow.nodes.contains_key(*id))
                .map(|(id, node)| (id.clone(), *node))
                .collect(),
            groups: kept_groups(&self.groups, |n| workflow.nodes.contains_key(n)),
            comments: self.comments.clone(),
            subgraphs: self
                .subgraphs
                .iter()
                .filter_map(|(id, graph)| {
                    let subgraph = workflow.subgraphs.get(id)?;
                    let pruned = GraphLayout {
                        viewport: graph.viewport.normalized(),
                        nodes: graph
                            .nodes
                            .iter()
                            .filter(|(node, _)| subgraph.nodes.contains_key(*node))
                            .map(|(node, placed)| (node.clone(), *placed))
                            .collect(),
                        groups: kept_groups(&graph.groups, |n| subgraph.nodes.contains_key(n)),
                        comments: graph.comments.clone(),
                    };
                    // A canvas nobody has touched is not worth a file entry.
                    (pruned != GraphLayout::default()).then(|| (id.clone(), pruned))
                })
                .collect(),
            run_inputs: self
                .run_inputs
                .iter()
                .filter(|(id, _)| workflow.inputs.contains_key(*id))
                .map(|(id, value)| (id.clone(), value.clone()))
                .collect(),
            run_variables: self
                .run_variables
                .iter()
                .filter(|(id, _)| {
                    workflow
                        .variables
                        .get(*id)
                        .is_some_and(|variable| variable.scope == VariableScope::Configuration)
                })
                .map(|(id, value)| (id.clone(), value.clone()))
                .collect(),
        }
    }

    /// The node positions of the workflow's own graph (`None`) or of a
    /// subgraph, if it has been laid out.
    pub fn nodes_of(&self, subgraph: Option<&SubgraphId>) -> Option<&BTreeMap<NodeId, NodeLayout>> {
        match subgraph {
            None => Some(&self.nodes),
            Some(id) => self.subgraphs.get(id).map(|graph| &graph.nodes),
        }
    }

    /// The groups of the workflow's own graph (`None`) or of a subgraph.
    pub fn groups_of(&self, subgraph: Option<&SubgraphId>) -> Option<&BTreeMap<String, NodeGroup>> {
        match subgraph {
            None => Some(&self.groups),
            Some(id) => self.subgraphs.get(id).map(|graph| &graph.groups),
        }
    }

    /// Like [`Layout::groups_of`], creating the entry of a subgraph.
    pub fn groups_mut(
        &mut self,
        subgraph: Option<&SubgraphId>,
    ) -> &mut BTreeMap<String, NodeGroup> {
        match subgraph {
            None => &mut self.groups,
            Some(id) => &mut self.subgraphs.entry(id.clone()).or_default().groups,
        }
    }

    /// Like [`Layout::nodes_of`], creating the entry of a subgraph.
    pub fn nodes_mut(
        &mut self,
        subgraph: Option<&SubgraphId>,
    ) -> &mut BTreeMap<NodeId, NodeLayout> {
        match subgraph {
            None => &mut self.nodes,
            Some(id) => &mut self.subgraphs.entry(id.clone()).or_default().nodes,
        }
    }

    /// Gives every node of `workflow` and of its subgraphs that has no
    /// position one, arranged in columns by dependency depth. Existing
    /// positions are kept.
    ///
    /// `ports` is the number of ports a node's definition has (0 when
    /// unknown): a node is drawn with a row for each, bound or not.
    pub fn place_missing_nodes(
        &mut self,
        workflow: &Workflow,
        ports: &dyn Fn(&ov_engine::NodeInstance) -> usize,
    ) {
        place_missing(&mut self.nodes, workflow.graph(), ports);
        for (id, subgraph) in &workflow.subgraphs {
            if subgraph.nodes.is_empty() {
                continue;
            }
            place_missing(self.nodes_mut(Some(id)), subgraph.graph(), ports);
        }
    }
}

fn kept_groups(
    groups: &BTreeMap<String, NodeGroup>,
    exists: impl Fn(&NodeId) -> bool,
) -> BTreeMap<String, NodeGroup> {
    groups
        .iter()
        .filter_map(|(id, group)| Some((id.clone(), group.kept(&exists)?)))
        .collect()
}

/// The room a node needs below its position, estimated from its bound
/// inputs and the `ports` of its definition: at least one ordinary row.
pub(crate) fn row_height(node: &ov_engine::NodeInstance, ports: usize) -> i32 {
    let rows = (node.inputs.len() + 1).max(ports) + node.kind.bodies().len();
    let drawn = 74_i32.saturating_add(
        i32::try_from(rows)
            .unwrap_or(i32::MAX / 20)
            .saturating_mul(20),
    );
    drawn.max(ROW_SPACING)
}

fn place_missing(
    placed: &mut BTreeMap<NodeId, NodeLayout>,
    workflow: Graph<'_>,
    ports: &dyn Fn(&ov_engine::NodeInstance) -> usize,
) {
    if workflow.nodes.keys().all(|id| placed.contains_key(id)) {
        return;
    }
    let depths = dependency_depths(workflow);
    // The next free height of every column. A node that lists many bound
    // inputs or subgraphs is drawn taller and gets more room.
    let mut rows_used: BTreeMap<usize, i32> = BTreeMap::new();
    for (id, depth) in &depths {
        let row = rows_used.entry(*depth).or_insert(0);
        let height = workflow
            .nodes
            .get(*id)
            .map_or(ROW_SPACING, |node| row_height(node, ports(node)));
        if !placed.contains_key(*id) {
            let column = i32::try_from(*depth).unwrap_or(i32::MAX / COLUMN_SPACING);
            placed.insert(
                (*id).clone(),
                NodeLayout {
                    x: column.saturating_mul(COLUMN_SPACING),
                    y: *row,
                    collapsed: false,
                },
            );
        }
        *row = row.saturating_add(height);
    }
}

/// The nodes each node reads: through connections, expressions, the sources
/// of the variables it reads and the order that was asked for.
pub(crate) fn sources(workflow: Graph<'_>) -> BTreeMap<&NodeId, BTreeSet<NodeId>> {
    let mut sources: BTreeMap<&NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for (id, instance) in workflow.nodes {
        let nodes = sources.entry(id).or_default();
        nodes.extend(instance.after.iter().cloned());
        for binding in instance.inputs.values() {
            let read = binding_dependencies(binding);
            for variable in &read.variables {
                let source = workflow
                    .variables
                    .get(variable)
                    .and_then(|declaration| declaration.source.as_ref());
                if let Some(source) = source {
                    nodes.extend(binding_dependencies(source).nodes);
                }
            }
            nodes.extend(read.nodes);
        }
    }
    sources
}

/// Longest connection path leading to each node. Bounded iteration keeps
/// this finite for (invalid) cyclic workflows.
fn dependency_depths(workflow: Graph<'_>) -> BTreeMap<&NodeId, usize> {
    let sources = sources(workflow);
    let mut depths: BTreeMap<&NodeId, usize> = workflow.nodes.keys().map(|id| (id, 0)).collect();
    for _ in 0..workflow.nodes.len() {
        let mut changed = false;
        for id in workflow.nodes.keys() {
            let Some(sources) = sources.get(id) else {
                continue;
            };
            for node in sources {
                let Some(source_depth) = depths.get(node).copied() else {
                    continue;
                };
                if let Some(depth) = depths.get_mut(id) {
                    if *depth < source_depth + 1 {
                        *depth = source_depth + 1;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    depths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_path_follows_the_workflow_name() {
        assert_eq!(
            layout_path(Path::new("dir/part.ovflow.json")),
            Path::new("dir/part.ovflow.layout.json")
        );
        assert_eq!(
            layout_path(Path::new("dir/other.json")),
            Path::new("dir/other.json.layout.json")
        );
    }

    #[test]
    fn round_trips_deterministically_with_lf_and_trailing_newline() {
        let mut layout = Layout {
            viewport: Viewport {
                x: 10.4,
                y: -3.6,
                zoom: 1.23456,
            },
            ..Layout::default()
        };
        layout.nodes.insert(
            NodeId::from_static("b"),
            NodeLayout {
                x: 5,
                y: 6,
                collapsed: true,
            },
        );
        layout
            .nodes
            .insert(NodeId::from_static("a"), NodeLayout::default());
        let text = layout.to_json().unwrap();
        assert!(text.ends_with("}\n") && !text.contains('\r'));
        assert!(text.find("\"a\"").unwrap() < text.find("\"b\"").unwrap());
        let parsed = Layout::from_json(&text).unwrap();
        assert_eq!(
            parsed.viewport,
            Viewport {
                x: 10.0,
                y: -4.0,
                zoom: 1.235
            }
        );
        assert_eq!(parsed.to_json().unwrap(), text);
    }

    #[test]
    fn rejects_other_formats_and_versions_with_a_reason() {
        let wrong = r#"{"format": "x", "format_version": 1}"#;
        assert!(
            Layout::from_json(wrong)
                .unwrap_err()
                .contains("expected format")
        );
        let newer = r#"{"format": "openvision.layout", "format_version": 5}"#;
        assert!(Layout::from_json(newer).unwrap_err().contains("version 5"));
        let older = r#"{"format": "openvision.layout", "format_version": 1}"#;
        assert_eq!(Layout::from_json(older).unwrap(), Layout::default());
        assert!(Layout::from_json("not json").is_err());
    }

    #[test]
    fn non_finite_viewports_fall_back_to_the_default() {
        let broken = Viewport {
            x: f64::NAN,
            y: 0.0,
            zoom: 1.0,
        };
        assert_eq!(broken.normalized(), Viewport::default());
        let zero_zoom = Viewport {
            x: 1.0,
            y: 1.0,
            zoom: 0.0,
        };
        assert_eq!(zero_zoom.normalized(), Viewport::default());
    }
}
