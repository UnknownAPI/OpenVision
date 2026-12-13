//! What is different between two versions of a workflow, said by what it
//! means and not by lines of a file, and what a difference may reach.
//!
//! Things are the same by their identifiers: a node that kept its id and
//! moved on the canvas is the same node, one that was deleted and made again
//! under another id is not. [`impact`] follows bindings, variables, orders
//! and calls: what it lists *may* behave differently. Whether it does, only
//! running both shows.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{InterfaceId, Literal, NodeId, PortId, Registry, SubgraphId};
use ov_engine::{Binding, Graph, NodeInstance, NodeKind, Workflow};
use serde::Serialize;
use serde_json::Value;

use crate::layout::Layout;
use crate::patch::summarize;

/// What a difference is about.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangedPart {
    Node,
    /// Where an input of a node gets its value: another output, an input or
    /// a variable.
    Connection,
    /// A value written at an input of a node.
    Parameter,
    Expression,
    /// The file a node loads, or what pins it (its checksum).
    Resource,
    /// What a structured operation runs, how often, and on what.
    Operation,
    /// The type or version of a node, or its type arguments.
    NodeType,
    Order,
    Variable,
    Input,
    Output,
    Function,
    /// Name and description.
    Description,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

/// One difference.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub part: ChangedPart,
    pub kind: ChangeKind,
    /// The function it is in; absent: the workflow's own graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub function: Option<SubgraphId>,
    /// The node, variable, input, output or function.
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub port: Option<PortId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
    pub before: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
    pub after: Option<Value>,
}

/// All differences of two versions.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowComparison {
    /// Nothing that a run depends on differs.
    pub same_meaning: bool,
    /// Where things are on the canvas differs, or their notes and groups.
    /// `None` when the layouts were not compared.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub layout_differs: Option<bool>,
    pub changes: Vec<Change>,
}

impl WorkflowComparison {
    /// Only the picture of the workflow differs.
    pub fn layout_only(&self) -> bool {
        self.changes.is_empty() && self.layout_differs == Some(true)
    }
}

struct Comparing<'a> {
    registry: &'a Registry,
    changes: Vec<Change>,
}

fn json(value: &impl Serialize) -> Option<Value> {
    serde_json::to_value(value).ok()
}

impl Comparing<'_> {
    fn push<T: Serialize>(
        &mut self,
        part: ChangedPart,
        function: Option<&SubgraphId>,
        id: impl ToString,
        port: Option<&PortId>,
        (before, after): (Option<&T>, Option<&T>),
    ) {
        let kind = match (before.is_some(), after.is_some()) {
            (false, _) => ChangeKind::Added,
            (_, false) => ChangeKind::Removed,
            _ => ChangeKind::Changed,
        };
        self.changes.push(Change {
            part,
            kind,
            function: function.cloned(),
            id: id.to_string(),
            port: port.cloned(),
            before: before.and_then(json),
            after: after.and_then(json),
        });
    }

    /// Entries of two maps that differ.
    fn entries<K: Ord + ToString, V: PartialEq + Serialize>(
        &mut self,
        part: ChangedPart,
        function: Option<&SubgraphId>,
        before: &BTreeMap<K, V>,
        after: &BTreeMap<K, V>,
    ) {
        for id in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
            let pair = (before.get(id), after.get(id));
            if pair.0 != pair.1 {
                self.push(part, function, id.to_string(), None, pair);
            }
        }
    }

    fn graphs(&mut self, function: Option<&SubgraphId>, before: Graph<'_>, after: Graph<'_>) {
        use ChangedPart::{Input, Output, Variable};
        self.entries(Input, function, before.inputs, after.inputs);
        self.entries(Output, function, before.outputs, after.outputs);
        self.entries(Variable, function, before.variables, after.variables);
        let ids: BTreeSet<&NodeId> = before.nodes.keys().chain(after.nodes.keys()).collect();
        for id in ids {
            match (before.nodes.get(id), after.nodes.get(id)) {
                (Some(a), Some(b)) if a != b => self.node(function, id, a, b),
                (Some(_), Some(_)) => {}
                pair => self.push(ChangedPart::Node, function, id, None, pair),
            }
        }
    }

    fn node(
        &mut self,
        function: Option<&SubgraphId>,
        id: &NodeId,
        before: &NodeInstance,
        after: &NodeInstance,
    ) {
        if before.kind != after.kind {
            let both_nodes = matches!(
                (&before.kind, &after.kind),
                (NodeKind::Node { .. }, NodeKind::Node { .. })
            );
            let part = if both_nodes {
                ChangedPart::NodeType
            } else {
                ChangedPart::Operation
            };
            // Without the inputs: those are said one by one.
            let only = |node: &NodeInstance| NodeInstance::of(node.kind.clone());
            let pair = (only(before), only(after));
            self.push(part, function, id, None, (Some(&pair.0), Some(&pair.1)));
        }
        if before.after != after.after {
            let pair = (Some(&before.after), Some(&after.after));
            self.push(ChangedPart::Order, function, id, None, pair);
        }
        let ports: BTreeSet<&PortId> = before.inputs.keys().chain(after.inputs.keys()).collect();
        for port in ports {
            let pair = (before.inputs.get(port), after.inputs.get(port));
            if pair.0 == pair.1 {
                continue;
            }
            let part = if self.is_resource(after, port) {
                ChangedPart::Resource
            } else {
                part_of(pair)
            };
            self.push(part, function, id, Some(port), pair);
        }
    }

    fn is_resource(&self, node: &NodeInstance, port: &PortId) -> bool {
        let Some(ty) = node.node_type() else {
            return false;
        };
        (self.registry.resource_formats())
            .filter_map(|f| f.format.loader.as_ref())
            .any(|l| &l.node == ty && (&l.path == port || l.pins.iter().any(|p| &p.port == port)))
    }
}

/// What a change of an input is: the most telling of both sides.
fn part_of(pair: (Option<&Binding>, Option<&Binding>)) -> ChangedPart {
    let is = |test: fn(&Binding) -> bool| pair.0.is_some_and(test) || pair.1.is_some_and(test);
    if is(|b| matches!(b, Binding::Expression(_))) {
        ChangedPart::Expression
    } else if is(|b| !matches!(b, Binding::Const(_))) {
        ChangedPart::Connection
    } else {
        ChangedPart::Parameter
    }
}

/// Compares two versions of a workflow; with their layouts, when both are
/// given.
pub fn compare_workflows(
    before: &Workflow,
    after: &Workflow,
    layouts: Option<(&Layout, &Layout)>,
    registry: &Registry,
) -> WorkflowComparison {
    let mut comparing = Comparing {
        registry,
        changes: Vec::new(),
    };
    let described = |w: &Workflow| [w.name.clone(), w.description.clone()];
    let pair = (described(before), described(after));
    if pair.0 != pair.1 {
        let pair = (Some(&pair.0), Some(&pair.1));
        comparing.push(ChangedPart::Description, None, "workflow", None, pair);
    }
    comparing.graphs(None, before.graph(), after.graph());
    let functions = before.subgraphs.keys().chain(after.subgraphs.keys());
    for id in functions.collect::<BTreeSet<_>>() {
        match (before.subgraphs.get(id), after.subgraphs.get(id)) {
            (Some(a), Some(b)) => {
                let described = |s: &ov_engine::Subgraph| {
                    [s.name.clone(), s.description.clone(), s.category.clone()]
                };
                let pair = (described(a), described(b));
                if pair.0 != pair.1 {
                    let pair = (Some(&pair.0), Some(&pair.1));
                    comparing.push(ChangedPart::Description, Some(id), id, None, pair);
                }
                comparing.graphs(Some(id), a.graph(), b.graph());
            }
            pair => comparing.push(ChangedPart::Function, None, id, None, pair),
        }
    }
    let changes = comparing.changes;
    WorkflowComparison {
        same_meaning: (changes.iter()).all(|c| c.part == ChangedPart::Description),
        layout_differs: layouts.map(|(a, b)| !same_canvas(a, b)),
        changes,
    }
}

/// Where the view is and what was last run with is no difference.
fn same_canvas(a: &Layout, b: &Layout) -> bool {
    let functions = |l: &Layout| -> Vec<_> {
        (l.subgraphs.iter())
            .map(|(id, g)| {
                let canvas = (g.nodes.clone(), g.groups.clone(), g.comments.clone());
                (id.clone(), canvas)
            })
            .collect()
    };
    a.nodes == b.nodes
        && a.groups == b.groups
        && a.comments == b.comments
        && functions(a) == functions(b)
}

/// What a change of a workflow may reach inside it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Impact {
    /// `node`, or `function/node`.
    pub nodes: Vec<String>,
    /// Outputs of the workflow.
    pub outputs: Vec<InterfaceId>,
    /// Functions something is affected in.
    pub functions: Vec<SubgraphId>,
    /// Files that nodes which may be affected load.
    pub resources: Vec<String>,
}

/// What may behave differently in `after`, by its structure alone.
pub fn impact(before: &Workflow, after: &Workflow, registry: &Registry) -> Impact {
    let summary = summarize(before, after);
    let affected: BTreeSet<&str> = summary.affected.iter().map(String::as_str).collect();
    let outputs = (after.outputs.iter())
        .filter(|(id, output)| {
            before.outputs.get(*id) != Some(*output)
                || affected.contains(output.source.node.as_str())
        })
        .map(|(id, _)| id.clone())
        .collect();
    let functions = (after.subgraphs.keys())
        .filter(|id| {
            let inside = format!("{id}/");
            affected.iter().any(|node| node.starts_with(&inside))
        })
        .cloned()
        .collect();
    let resources: BTreeSet<String> = (resource_paths(after, registry).into_iter())
        .filter(|(node, _)| affected.contains(node.as_str()))
        .map(|(_, path)| path)
        .collect();
    Impact {
        outputs,
        functions,
        resources: resources.into_iter().collect(),
        nodes: summary.affected,
    }
}

/// The files nodes load, as they are written in the workflow, with the node.
pub fn resource_paths(workflow: &Workflow, registry: &Registry) -> Vec<(String, String)> {
    let loaders: Vec<_> = (registry.resource_formats())
        .filter_map(|f| f.format.loader.as_ref())
        .collect();
    let mut found = Vec::new();
    let mut look = |prefix: &str, graph: Graph<'_>| {
        for (id, node) in graph.nodes {
            let loader = (node.node_type()).and_then(|ty| loaders.iter().find(|l| &l.node == ty));
            let path = loader.and_then(|l| node.inputs.get(&l.path));
            let written = match path {
                Some(Binding::Const(literal)) => Some(literal),
                // A path that comes from an input has the input's default.
                Some(Binding::Input(input)) => {
                    graph.inputs.get(input).and_then(|i| i.default.as_ref())
                }
                _ => None,
            };
            if let Some(Literal::String(path)) = written {
                found.push((format!("{prefix}{id}"), path.clone()));
            }
        }
    };
    look("", workflow.graph());
    for (id, function) in &workflow.subgraphs {
        look(&format!("{id}/"), function.graph());
    }
    found
}
