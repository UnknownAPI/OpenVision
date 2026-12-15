//! What is different between two versions of a workflow, said by what it
//! means and not by lines of a file, and what a difference may reach.
//!
//! Things are the same by their identifiers: a node that kept its id and
//! moved on the canvas is the same node, one that was deleted and made again
//! under another id is not. [`impact`] follows bindings, variables, orders
//! and calls: what it lists *may* behave differently. Whether it does, only
//! running both shows.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{InterfaceId, Literal, NodeId, PortId, Registry, SubgraphId, VariableId};
use ov_engine::{Binding, Graph, Interface, InterfaceSection, NodeInstance, NodeKind, Workflow};
use serde::Serialize;
use serde_json::Value;

use crate::edit::{EditCommand, Position};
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
    /// The order and sections of inputs and outputs. Nothing a run computes
    /// depends on it.
    Arrangement,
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
        // Compared as far as both have the names, so that a new input is not
        // told twice.
        let common = |sections: Vec<InterfaceSection>, known: &dyn Fn(&InterfaceId) -> bool| {
            sections
                .into_iter()
                .map(|s| InterfaceSection {
                    members: s.members.into_iter().filter(|id| known(id)).collect(),
                    ..s
                })
                .filter(|s| !s.members.is_empty())
                .collect::<Vec<_>>()
        };
        let inputs =
            |id: &InterfaceId| before.inputs.contains_key(id) && after.inputs.contains_key(id);
        let outputs =
            |id: &InterfaceId| before.outputs.contains_key(id) && after.outputs.contains_key(id);
        let shown = |graph: Graph<'_>| {
            let all = graph.interface.resolved(graph);
            Interface {
                inputs: common(all.inputs, &inputs),
                outputs: common(all.outputs, &outputs),
            }
        };
        let pair = (shown(before), shown(after));
        if pair.0 != pair.1 {
            let pair = (Some(&pair.0), Some(&pair.1));
            self.push(ChangedPart::Arrangement, function, "interface", None, pair);
        }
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
        same_meaning: (changes.iter())
            .all(|c| matches!(c.part, ChangedPart::Description | ChangedPart::Arrangement)),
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

/// One difference of the open document, and what takes it back.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DocumentChange {
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub change: Change,
    /// The command that makes this one as it was, an ordinary edit. Absent
    /// where no single command does (a function that was removed). It may be
    /// refused when it needs something else that was taken away as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub restore: Option<EditCommand>,
}

/// What the open document has that an earlier state had not, and the other
/// way round.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DocumentChanges {
    /// The revision of the document that was compared.
    pub revision: u64,
    /// The file it was compared with; absent: a document never saved, with
    /// an empty one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub with: Option<String>,
    /// Nothing that a run depends on differs.
    pub same_meaning: bool,
    /// Places, groups or notes on the canvas differ.
    pub layout_differs: bool,
    pub changes: Vec<DocumentChange>,
    /// What may behave differently, by the structure alone. Whether it does,
    /// only running both shows.
    pub impact: Impact,
    /// The graphs of the open document that differ, as a canvas draws the
    /// earlier version over the open one.
    pub graphs: Vec<ComparedGraph>,
}

/// One graph of two versions drawn over each other: what only the earlier
/// version has (where it stood there), what only the open one has, and the
/// nodes both have that are not alike. Nodes are the same by their id.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ComparedGraph {
    /// The function; absent: the workflow's own graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub function: Option<SubgraphId>,
    pub added_nodes: Vec<NodeId>,
    pub changed_nodes: Vec<NodeId>,
    pub removed_nodes: Vec<RemovedNode>,
    pub added_connections: Vec<ComparedConnection>,
    pub removed_connections: Vec<ComparedConnection>,
}

impl ComparedGraph {
    fn is_empty(&self) -> bool {
        self.added_nodes.is_empty()
            && self.changed_nodes.is_empty()
            && self.removed_nodes.is_empty()
            && self.added_connections.is_empty()
            && self.removed_connections.is_empty()
    }
}

/// A node only the earlier version has, and where it stood on its canvas.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemovedNode {
    pub id: NodeId,
    /// The name of its type (or of the operation), as the catalog says it.
    pub title: String,
    pub x: i32,
    pub y: i32,
}

/// A connection from an output of one node to an input of another.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ComparedConnection {
    pub from_node: NodeId,
    pub from_port: PortId,
    pub to_node: NodeId,
    pub to_port: PortId,
}

/// The connections of a graph.
fn connections(nodes: &BTreeMap<NodeId, NodeInstance>) -> BTreeSet<ComparedConnection> {
    let mut found = BTreeSet::new();
    for (id, node) in nodes {
        for (port, binding) in &node.inputs {
            if let Binding::Connection {
                node: from,
                port: out,
            } = binding
            {
                found.insert(ComparedConnection {
                    from_node: from.clone(),
                    from_port: out.clone(),
                    to_node: id.clone(),
                    to_port: port.clone(),
                });
            }
        }
    }
    found
}

/// What a node is called: its type's name, or the operation's.
fn title_of(node: &NodeInstance, registry: &Registry) -> String {
    match node.node_type() {
        Some(ty) => (registry.node(ty))
            .map_or_else(|| ty.to_string(), |n| n.definition.display_name.clone()),
        None => (ov_engine::operations().into_iter())
            .find(|o| o.id == node.kind.name())
            .map_or_else(
                || node.kind.name().to_owned(),
                |o| o.display_name.to_owned(),
            ),
    }
}

/// Every graph of `after` that differs from the same graph of `before`, for
/// a canvas that draws both. A removed node stands where `places` had it;
/// one it had no place for stands in a column left of everything.
pub fn compare_graphs(
    (before, places): (&Workflow, &Layout),
    (after, layout): (&Workflow, &Layout),
    registry: &Registry,
) -> Vec<ComparedGraph> {
    let none = BTreeMap::new();
    let mut graphs = Vec::new();
    let functions = std::iter::once(None).chain(after.subgraphs.keys().map(Some));
    for function in functions {
        let Some(is) = after.graph_of(function) else {
            continue;
        };
        let was = before.graph_of(function).map_or(&none, |g| g.nodes);
        let mut graph = ComparedGraph {
            function: function.cloned(),
            ..ComparedGraph::default()
        };
        for (id, node) in is.nodes {
            match was.get(id) {
                None => graph.added_nodes.push(id.clone()),
                Some(other) if other != node => graph.changed_nodes.push(id.clone()),
                Some(_) => {}
            }
        }
        let stood = places.nodes_of(function);
        let all = (stood.into_iter().flat_map(BTreeMap::values)).chain(
            layout
                .nodes_of(function)
                .into_iter()
                .flat_map(BTreeMap::values),
        );
        let left = all.map(|n| n.x).min().unwrap_or(0) - 320;
        let mut unplaced = 0;
        for (id, node) in was.iter().filter(|(id, _)| !is.nodes.contains_key(*id)) {
            let (x, y) = match stood.and_then(|s| s.get(id)) {
                Some(place) => (place.x, place.y),
                None => {
                    unplaced += 1;
                    (left, 140 * (unplaced - 1))
                }
            };
            let title = title_of(node, registry);
            graph.removed_nodes.push(RemovedNode {
                id: id.clone(),
                title,
                x,
                y,
            });
        }
        let (a, b) = (connections(was), connections(is.nodes));
        graph.removed_connections = a.difference(&b).cloned().collect();
        graph.added_connections = b.difference(&a).cloned().collect();
        if !graph.is_empty() {
            graphs.push(graph);
        }
    }
    graphs
}

/// The arrangement of `there` for what `here` declares.
pub(crate) fn arranged_as(there: Graph<'_>, here: Graph<'_>) -> Interface {
    there.interface.resolved(there).normalized(here)
}

/// The command that gives what `change` is about the state it had in `before`.
fn restoring(
    change: &Change,
    before: &Workflow,
    after: &Workflow,
    places: &Layout,
) -> Option<EditCommand> {
    let function = change.function.as_ref();
    let graph = |w: &'_ Workflow| match function {
        Some(id) => w.subgraphs.get(id).cloned(),
        None => None,
    };
    let (inner_before, inner_after) = (graph(before), graph(after));
    let was = match (function, &inner_before) {
        (Some(_), inner) => inner.as_ref()?.graph(),
        (None, _) => before.graph(),
    };
    let is = match (function, &inner_after) {
        (Some(_), inner) => inner.as_ref()?.graph(),
        (None, _) => after.graph(),
    };
    let id = change.id.as_str();
    let command = match change.part {
        ChangedPart::Connection
        | ChangedPart::Parameter
        | ChangedPart::Expression
        | ChangedPart::Resource => {
            let node = NodeId::new(id).ok()?;
            let port = change.port.clone()?;
            let binding = was.nodes.get(&node)?.inputs.get(&port).cloned();
            EditCommand::SetBinding {
                node,
                port,
                binding,
            }
        }
        ChangedPart::Node => {
            let node = NodeId::new(id).ok()?;
            match was.nodes.get(&node) {
                None => EditCommand::RemoveNodes { nodes: vec![node] },
                Some(instance) => {
                    let placed = match function {
                        Some(f) => places.subgraphs.get(f).and_then(|g| g.nodes.get(&node)),
                        None => places.nodes.get(&node),
                    };
                    EditCommand::InsertNode {
                        node: instance.clone(),
                        position: placed.map(|at| Position {
                            x: f64::from(at.x),
                            y: f64::from(at.y),
                        }),
                        id: Some(node),
                    }
                }
            }
        }
        ChangedPart::NodeType | ChangedPart::Operation => {
            let node = NodeId::new(id).ok()?;
            let with = NodeInstance {
                kind: was.nodes.get(&node)?.kind.clone(),
                ..is.nodes.get(&node)?.clone()
            };
            EditCommand::ReplaceNode { node, with }
        }
        ChangedPart::Order => {
            let node = NodeId::new(id).ok()?;
            let after = was.nodes.get(&node)?.after.clone();
            EditCommand::SetOrder { node, after }
        }
        ChangedPart::Variable => {
            let id = VariableId::new(id).ok()?;
            match was.variables.get(&id).cloned() {
                Some(variable) => EditCommand::SetVariable { id, variable },
                None => EditCommand::RemoveVariable { id },
            }
        }
        ChangedPart::Input => {
            let id = InterfaceId::new(id).ok()?;
            match was.inputs.get(&id).cloned() {
                Some(input) => EditCommand::SetWorkflowInput { id, input },
                None => EditCommand::RemoveWorkflowInput { id },
            }
        }
        ChangedPart::Output => {
            let id = InterfaceId::new(id).ok()?;
            match was.outputs.get(&id).cloned() {
                Some(output) => EditCommand::SetWorkflowOutput { id, output },
                None => EditCommand::RemoveWorkflowOutput { id },
            }
        }
        ChangedPart::Arrangement => EditCommand::ArrangeInterface {
            interface: arranged_as(was, is),
        },
        ChangedPart::Function => {
            let id = SubgraphId::new(id).ok()?;
            return match before.subgraphs.contains_key(&id) {
                true => None,
                false => Some(EditCommand::RemoveSubgraph { id }),
            };
        }
        ChangedPart::Description => {
            return Some(match &inner_before {
                Some(s) => EditCommand::SetSubgraph {
                    id: function?.clone(),
                    name: s.name.clone(),
                    description: s.description.clone(),
                    category: Some(s.category.clone()),
                },
                None => EditCommand::SetMetadata {
                    name: before.name.clone(),
                    description: before.description.clone(),
                },
            });
        }
    };
    Some(match function {
        Some(id) => EditCommand::Within {
            subgraph: id.clone(),
            command: Box::new(command),
        },
        None => command,
    })
}

/// [`compare_workflows`], [`impact`], [`compare_graphs`] and what takes
/// each change back.
pub(crate) fn document_changes(
    (before, places): (&Workflow, &Layout),
    (after, layout): (&Workflow, &Layout),
    registry: &Registry,
) -> DocumentChanges {
    let mut compared = compare_workflows(before, after, Some((places, layout)), registry);
    // Taken back from the first to the last, each finds what it refers to.
    compared.changes.sort_by_key(|c| match (c.part, c.kind) {
        (ChangedPart::Input | ChangedPart::Variable, ChangeKind::Removed) => 0,
        (ChangedPart::Node, ChangeKind::Removed) => 1,
        (ChangedPart::Output, _) => 3,
        (ChangedPart::Function, _) => 4,
        _ => 2,
    });
    DocumentChanges {
        revision: 0,
        with: None,
        same_meaning: compared.same_meaning,
        layout_differs: compared.layout_differs == Some(true),
        impact: impact(before, after, registry),
        graphs: compare_graphs((before, places), (after, layout), registry),
        changes: (compared.changes.into_iter())
            .map(|change| DocumentChange {
                restore: restoring(&change, before, after, places),
                change,
            })
            .collect(),
    }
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
