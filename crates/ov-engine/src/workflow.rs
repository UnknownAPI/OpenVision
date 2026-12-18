//! The editable, serializable workflow document.
//!
//! A workflow file holds *semantic* data only: declared inputs, published
//! outputs, node instances and their input bindings. Editor presentation
//! state (node positions, viewport) does not belong here. Maps are ordered by
//! identifier so that saving is deterministic and diffs are stable.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ov_core::{
    ExtensionId, InterfaceId, Literal, NodeId, NodeTypeId, PortId, SubgraphId, Type, TypeVarId,
    VariableId,
};
use serde::{Deserialize, Serialize};

use crate::interface::Interface;

/// Value of the `format` field identifying a workflow document.
pub const WORKFLOW_FORMAT: &str = "openvision.workflow";
/// The format version this build writes. Older versions are migrated when
/// they are read; see [`Workflow::from_json_migrating`].
///
/// - 1: milestone 1. Types are plain identifiers, constants are scalars.
/// - 2: milestone 2. Structured type expressions, composite constants,
///   explicit type arguments on node instances, variables and variable
///   bindings. Every version-1 document is a valid version-2 document, so
///   the migration only restamps the version.
/// - 3: milestone 3. Subgraphs, structured operations on nodes (`call`),
///   explicit ordering (`after`). Every version-2 document is a valid
///   version-3 document, so the migration only restamps the version.
/// - 4: milestone 5. A subgraph's `category` (where a library lists the
///   function). Every version-3 document is a valid version-4 document, so
///   the migration only restamps the version.
/// - 5: milestone 6. `requires`: the extensions the workflow's node types
///   come from, so that an installation without one can name it. Every
///   version-4 document is a valid version-5 document (with nothing
///   recorded), so the migration only restamps the version.
/// - 6: milestone 9.25. `interface`: order and sections of inputs and outputs
///   ([`Interface`]). A document without it is the same document in version 5
///   and is written as one, so that earlier builds still read it.
pub const WORKFLOW_FORMAT_VERSION: u32 = 6;
/// The version of a document that uses nothing of a later one.
const PLAIN_WORKFLOW_FORMAT_VERSION: u32 = 5;
/// The oldest format version this build can still read.
pub const OLDEST_WORKFLOW_FORMAT_VERSION: u32 = 1;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub format: String,
    pub format_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Public inputs, supplied by the caller on every run.
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, WorkflowInput>,
    /// Published outputs. Everything else inside the workflow is private.
    #[serde(default)]
    pub outputs: BTreeMap<InterfaceId, WorkflowOutput>,
    /// Order and sections of the inputs and outputs, for whoever looks at
    /// them. Never affects a run.
    #[serde(default, skip_serializing_if = "Interface::is_empty")]
    pub interface: Interface,
    /// Named, typed values with an explicit scope. See [`Variable`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<VariableId, Variable>,
    /// Reusable graphs the nodes of this workflow (and of its subgraphs)
    /// can run. See [`Subgraph`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subgraphs: BTreeMap<SubgraphId, Subgraph>,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeInstance>,
    /// The extensions the node types of the workflow and its subgraphs come
    /// from. Written on save from the registry (see
    /// [`crate::requirements`]); entries for node types that are not
    /// registered here are kept as they were read. Information only: it
    /// never changes what a run does.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub requires: BTreeMap<ExtensionId, ExtensionRequirement>,
}

/// What a workflow needs of one extension.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionRequirement {
    /// The extension's version when the workflow was saved.
    pub version: String,
    /// The node types of the extension the workflow uses.
    pub node_types: BTreeSet<NodeTypeId>,
}

/// A reusable graph with a typed interface: the body of a visual function.
///
/// A subgraph has the shape of a workflow and a closed scope: its nodes see
/// its own inputs, variables and nodes and nothing of the graph that runs
/// it. It is run by a structured operation on a node (see [`NodeKind`]);
/// the node's ports are the subgraph's inputs and outputs. Subgraphs may
/// run other subgraphs but never, directly or indirectly, themselves.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subgraph {
    /// Display name. References use the identifier.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Where a library lists the subgraph as a function, `/`-separated
    /// (`Measurement/Regions`); documentation only, never affects a run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, WorkflowInput>,
    #[serde(default)]
    pub outputs: BTreeMap<InterfaceId, WorkflowOutput>,
    /// As in [`Workflow::interface`]: the order the ports have on the nodes
    /// that run the subgraph.
    #[serde(default, skip_serializing_if = "Interface::is_empty")]
    pub interface: Interface,
    /// Constant and execution variables local to the subgraph.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<VariableId, Variable>,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeInstance>,
}

/// The parts every graph has, borrowed from a workflow or a subgraph.
#[derive(Clone, Copy, Debug)]
pub struct Graph<'a> {
    pub inputs: &'a BTreeMap<InterfaceId, WorkflowInput>,
    pub outputs: &'a BTreeMap<InterfaceId, WorkflowOutput>,
    pub interface: &'a Interface,
    pub variables: &'a BTreeMap<VariableId, Variable>,
    pub nodes: &'a BTreeMap<NodeId, NodeInstance>,
}

/// Like [`Graph`], for editing.
#[derive(Debug)]
pub struct GraphMut<'a> {
    pub inputs: &'a mut BTreeMap<InterfaceId, WorkflowInput>,
    pub outputs: &'a mut BTreeMap<InterfaceId, WorkflowOutput>,
    pub interface: &'a mut Interface,
    pub variables: &'a mut BTreeMap<VariableId, Variable>,
    pub nodes: &'a mut BTreeMap<NodeId, NodeInstance>,
}

impl Subgraph {
    pub fn graph(&self) -> Graph<'_> {
        Graph {
            inputs: &self.inputs,
            outputs: &self.outputs,
            interface: &self.interface,
            variables: &self.variables,
            nodes: &self.nodes,
        }
    }

    pub fn graph_mut(&mut self) -> GraphMut<'_> {
        GraphMut {
            inputs: &mut self.inputs,
            outputs: &mut self.outputs,
            interface: &mut self.interface,
            variables: &mut self.variables,
            nodes: &mut self.nodes,
        }
    }

    /// Every subgraph the nodes of this one run directly.
    pub fn runs(&self) -> BTreeSet<&SubgraphId> {
        self.nodes
            .values()
            .flat_map(|instance| instance.kind.subgraphs())
            .collect()
    }
}

/// When a variable gets its value and how long that value lives.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableScope {
    /// Fixed in the workflow file. The same in every run of every
    /// deployment; changing it is an edit of the workflow.
    Constant,
    /// A parameter of the workflow: has a default in the file and may be
    /// set from outside for a run (a recipe or line setting). Fixed for the
    /// duration of one run.
    Configuration,
    /// Computed once in every run from its `source`, then read-only until
    /// the run ends. Nothing survives into the next run.
    Execution,
    /// Mutable: starts every execution of its graph with `value` (or with
    /// no value) and is written by `set` nodes. Every read and write must
    /// be ordered against every write of the same variable, so that the
    /// value a reader sees does not depend on scheduling. Nothing survives
    /// into the next execution of the graph.
    State,
}

/// A named, typed value that inputs can be bound to.
///
/// Three scopes are single-assignment: the value comes from the file
/// (`constant`), from the caller (`configuration`) or from exactly one
/// source evaluated once per run (`execution`). The fourth, `state`, is
/// mutable: `set` nodes write it, and the compiler rejects a graph in
/// which the order of a write relative to another access is not fixed.
///
/// A variable is referred to by its identifier, never by its `name`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    /// Display name. May be changed freely; references use the identifier.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
    pub scope: VariableScope,
    /// `constant`: the value (required). `configuration`: the default, used
    /// when the caller sets nothing (if absent the caller must set it,
    /// unless the type is optional). `state`: the value every execution of
    /// the graph starts with (if absent, the variable must be written
    /// before it is read). Not allowed for `execution`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Literal>,
    /// `execution` only: where the value comes from in each run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Binding>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Physical unit of the value, if any (informational).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

impl Variable {
    pub fn constant(ty: impl Into<Type>, value: Literal) -> Self {
        Self::new(ty, VariableScope::Constant, Some(value), None)
    }

    pub fn configuration(ty: impl Into<Type>, default: Option<Literal>) -> Self {
        Self::new(ty, VariableScope::Configuration, default, None)
    }

    pub fn execution(ty: impl Into<Type>, source: Binding) -> Self {
        Self::new(ty, VariableScope::Execution, None, Some(source))
    }

    pub fn state(ty: impl Into<Type>, initial: Option<Literal>) -> Self {
        Self::new(ty, VariableScope::State, initial, None)
    }

    fn new(
        ty: impl Into<Type>,
        scope: VariableScope,
        value: Option<Literal>,
        source: Option<Binding>,
    ) -> Self {
        Self {
            name: String::new(),
            ty: ty.into(),
            scope,
            value,
            source,
            description: String::new(),
            unit: None,
        }
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInput {
    #[serde(rename = "type")]
    pub ty: Type,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Used when the caller does not supply the input. An input of optional
    /// type without a default is absent when not supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Literal>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowOutput {
    #[serde(rename = "type")]
    pub ty: Type,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Physical unit of the value, if any (informational in this version).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub source: OutputSource,
}

/// The node output a published workflow output takes its value from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputSource {
    pub node: NodeId,
    pub port: PortId,
}

/// One node of a graph: what it is, where its inputs come from and what
/// must have run before it.
///
/// In a file a node is one object: a registered node has `type` and
/// `type_version`, a structured operation has the key that names it
/// (`call`). See [`NodeDocument`].
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(as = "NodeDocument"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "NodeDocument", into = "NodeDocument")]
pub struct NodeInstance {
    pub kind: NodeKind,
    /// Where each input port gets its value. Unbound ports use the
    /// definition's default.
    pub inputs: BTreeMap<PortId, Binding>,
    /// Nodes of the same graph that must have run successfully before this
    /// one, in addition to those it reads from. This is how an order
    /// between nodes that exchange no data is stated.
    pub after: BTreeSet<NodeId>,
}

/// What a node does when it runs.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    /// An instance of a registered node definition.
    Node {
        /// The node definition this instance refers to.
        ty: NodeTypeId,
        /// Version of the definition the instance was authored against.
        type_version: u32,
        /// Explicit choices for type parameters of a generic node type.
        /// Needed only where the compiler cannot infer a parameter from
        /// the inputs.
        type_args: BTreeMap<TypeVarId, Type>,
    },
    /// Runs a subgraph once. The node's input ports are the subgraph's
    /// inputs and its output ports the subgraph's outputs.
    Call { subgraph: SubgraphId },
    /// Runs one of two subgraphs, chosen by the input `condition`. The
    /// other one does not run.
    If(IfOperation),
    /// Runs the subgraph of the case that equals the input `value`. The
    /// others do not run.
    Match(MatchOperation),
    /// Runs a subgraph once for every item of the input `items`, in order.
    ForEach(ForEachOperation),
    /// Runs a subgraph a given number of times, or until it says to stop.
    Repeat(RepeatOperation),
    /// Runs a subgraph and, if it fails recoverably, tries again or runs
    /// another one instead.
    Try(TryOperation),
    /// Writes its input `value` to a state variable of the graph it is in
    /// and passes it on as its output `value`.
    Set { variable: VariableId },
}

/// `try`: runs `body`; a recoverable failure is retried up to `attempts`
/// times in total and then handed to `fallback`.
///
/// Only failures a workflow may handle are caught
/// ([`ov_core::NodeErrorKind::is_recoverable`]): cancellation, an exceeded
/// budget and internal errors always fail the node.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TryOperation {
    pub body: SubgraphId,
    /// Runs when every attempt failed. It must produce the outputs of the
    /// body. A string input `error` of it receives what went wrong.
    /// Without a fallback the node fails with the last failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fallback: Option<SubgraphId>,
    /// How often the body runs at most, 1 if absent. This is the bound of
    /// the retry: there is no unbounded one.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub attempts: u32,
}

fn one() -> u32 {
    1
}

fn is_one(value: &u32) -> bool {
    *value == 1
}

/// `for_each`: one run of `body` per item of a list.
///
/// Every output of the body that is not carried is collected into a list
/// with one element per iteration. An empty list runs nothing: collected
/// outputs are empty lists and carried values keep their initial value.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForEachOperation {
    pub body: SubgraphId,
    /// The input of the body that receives the item. Its type is the
    /// element type of the node's input `items`.
    pub item: InterfaceId,
    /// An integer input of the body that receives the position of the
    /// item, counted from zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub index: Option<InterfaceId>,
    /// Values handed from one iteration to the next. Each names an input
    /// and an output of the body with the same type: the first iteration
    /// reads the node's input of that name, every later one the output of
    /// the iteration before, and the node's output is the last value.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub carry: BTreeSet<InterfaceId>,
    /// A boolean output of the body. The node then has an output `kept`:
    /// the items for which it was true, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub keep: Option<InterfaceId>,
    /// The most items the loop accepts. A longer list fails the node
    /// before anything runs. Required: a loop always states its bound.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_iterations: u64,
}

/// `repeat`: runs `body` a number of times.
///
/// Without `stop` the input `count` says how often. With `stop` the body
/// runs at least once and until its output of that name is true; reaching
/// `max_iterations` first fails the node.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatOperation {
    pub body: SubgraphId,
    /// An integer input of the body that receives the number of the
    /// iteration, counted from zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub index: Option<InterfaceId>,
    /// Values handed from one iteration to the next, as in `for_each`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub carry: BTreeSet<InterfaceId>,
    /// A boolean output of the body that ends the loop when true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stop: Option<InterfaceId>,
    /// The most iterations the loop may run. Required.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_iterations: u64,
}

/// `if`: the subgraph to run when the condition is true and, optionally,
/// the one to run when it is false.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IfOperation {
    pub then: SubgraphId,
    /// Without it nothing runs when the condition is false, and `then`
    /// must not have outputs.
    #[serde(rename = "else", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub otherwise: Option<SubgraphId>,
}

/// `match`: one subgraph per value of a boolean, integer, string or
/// enumeration.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchOperation {
    /// The type of the value that is matched.
    #[serde(rename = "type")]
    pub ty: Type,
    /// Tried in order; no two may have the same value.
    pub cases: Vec<MatchCase>,
    /// Runs when no case matches. Required unless the cases cover every
    /// value of the type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub default: Option<SubgraphId>,
}

/// One case of a `match`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchCase {
    /// A literal of the matched type; for an enumeration its variant id.
    pub when: Literal,
    pub run: SubgraphId,
}

/// A role in which a structured operation runs a subgraph: `then`, `else`,
/// `body`, `fallback`, `default` by name, or a case of a `match` by its
/// value. In JSON a name is a string and a case `{"case": <literal>}`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BodyRole {
    Case { case: Literal },
    Named(String),
}

impl std::fmt::Display for BodyRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BodyRole::Named(name) => f.write_str(name),
            BodyRole::Case { case } => write!(
                f,
                "case {}",
                serde_json::to_string(case).unwrap_or_default()
            ),
        }
    }
}

/// What an editor may change about the subgraphs of a structured
/// operation, so that it needs no knowledge of the kinds of operation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BodyChoices {
    /// Optional roles the node does not use now and could be given.
    pub unused: Vec<String>,
    /// Optional roles in use that can be left without a subgraph.
    pub removable: Vec<String>,
    /// For a node with cases: the type of their values. Cases can then be
    /// added, given another subgraph and removed.
    pub case_type: Option<Type>,
}

/// Why [`NodeKind::set_body`] refused.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum BodyEditError {
    #[error("a `{kind}` node has no role `{role}`")]
    UnknownRole { role: String, kind: &'static str },
    #[error("the role `{role}` cannot be left without a subgraph")]
    Required { role: String },
    #[error("the node has no {case}")]
    UnknownCase { case: String },
}

impl NodeKind {
    /// Every subgraph the node can run, with the role it has for the node:
    /// `body`, `then`, `else`, `case <value>`, `default`. A run reports
    /// the subgraph it ran under the same name.
    pub fn bodies(&self) -> Vec<(String, &SubgraphId)> {
        match self {
            NodeKind::Node { .. } | NodeKind::Set { .. } => Vec::new(),
            NodeKind::Call { subgraph } => vec![("body".to_owned(), subgraph)],
            NodeKind::ForEach(operation) => vec![("body".to_owned(), &operation.body)],
            NodeKind::Repeat(operation) => vec![("body".to_owned(), &operation.body)],
            NodeKind::Try(operation) => std::iter::once(("body".to_owned(), &operation.body))
                .chain(
                    operation
                        .fallback
                        .as_ref()
                        .map(|fallback| ("fallback".to_owned(), fallback)),
                )
                .collect(),
            NodeKind::If(operation) => std::iter::once(("then".to_owned(), &operation.then))
                .chain(
                    operation
                        .otherwise
                        .iter()
                        .map(|subgraph| ("else".to_owned(), subgraph)),
                )
                .collect(),
            NodeKind::Match(operation) => operation
                .cases
                .iter()
                .map(|case| {
                    let value = match &case.when {
                        Literal::Bool(value) => value.to_string(),
                        Literal::Int(value) => value.to_string(),
                        Literal::String(value) => value.clone(),
                        other => serde_json::to_string(other).unwrap_or_default(),
                    };
                    (format!("case {value}"), &case.run)
                })
                .chain(
                    operation
                        .default
                        .iter()
                        .map(|subgraph| ("default".to_owned(), subgraph)),
                )
                .collect(),
        }
    }

    /// Every subgraph the node can run.
    pub fn subgraphs(&self) -> Vec<&SubgraphId> {
        self.bodies()
            .into_iter()
            .map(|(_, subgraph)| subgraph)
            .collect()
    }

    /// The value of each case of a `match`, in the order of
    /// [`NodeKind::bodies`]; `None` for every other role.
    pub fn body_cases(&self) -> Vec<Option<&Literal>> {
        match self {
            NodeKind::Match(operation) => operation
                .cases
                .iter()
                .map(|case| Some(&case.when))
                .chain(operation.default.iter().map(|_| None))
                .collect(),
            other => other.bodies().iter().map(|_| None).collect(),
        }
    }

    /// What can be changed about the subgraphs a structured operation runs;
    /// `None` for a node that runs none.
    pub fn body_choices(&self) -> Option<BodyChoices> {
        let optional = |role: &str, present: bool| (role.to_owned(), present);
        let (roles, case_type): (Vec<(String, bool)>, Option<Type>) = match self {
            NodeKind::Node { .. } | NodeKind::Set { .. } => return None,
            NodeKind::Call { .. } | NodeKind::ForEach(_) | NodeKind::Repeat(_) => {
                (Vec::new(), None)
            }
            NodeKind::If(operation) => {
                (vec![optional("else", operation.otherwise.is_some())], None)
            }
            NodeKind::Try(operation) => (
                vec![optional("fallback", operation.fallback.is_some())],
                None,
            ),
            NodeKind::Match(operation) => (
                vec![optional("default", operation.default.is_some())],
                Some(operation.ty.clone()),
            ),
        };
        Some(BodyChoices {
            unused: roles
                .iter()
                .filter(|(_, present)| !present)
                .map(|(role, _)| role.clone())
                .collect(),
            removable: roles
                .into_iter()
                .filter(|(_, present)| *present)
                .map(|(role, _)| role)
                .collect(),
            case_type,
        })
    }

    /// Makes the node run `subgraph` in `role`, or with `None` no longer
    /// run anything in it. A case of a `match` that does not exist yet is
    /// added after the others; removing one removes the case. Whether the
    /// subgraph exists and fits is for the caller and the compiler.
    pub fn set_body(
        &mut self,
        role: &BodyRole,
        subgraph: Option<SubgraphId>,
    ) -> Result<(), BodyEditError> {
        let kind = self.name();
        let unknown = || BodyEditError::UnknownRole {
            role: role.to_string(),
            kind,
        };
        let required = |subgraph: Option<SubgraphId>| {
            subgraph.ok_or_else(|| BodyEditError::Required {
                role: role.to_string(),
            })
        };
        match (&mut *self, role) {
            (NodeKind::Match(operation), BodyRole::Case { case }) => {
                let position = operation.cases.iter().position(|c| &c.when == case);
                match (position, subgraph) {
                    (Some(index), Some(subgraph)) => operation.cases[index].run = subgraph,
                    (Some(index), None) => {
                        operation.cases.remove(index);
                    }
                    (None, Some(subgraph)) => operation.cases.push(MatchCase {
                        when: case.clone(),
                        run: subgraph,
                    }),
                    (None, None) => {
                        return Err(BodyEditError::UnknownCase {
                            case: role.to_string(),
                        });
                    }
                }
            }
            (_, BodyRole::Case { .. }) => return Err(unknown()),
            (kind, BodyRole::Named(name)) => match (kind, name.as_str()) {
                (NodeKind::Call { subgraph: body }, "body") => *body = required(subgraph)?,
                (NodeKind::ForEach(operation), "body") => operation.body = required(subgraph)?,
                (NodeKind::Repeat(operation), "body") => operation.body = required(subgraph)?,
                (NodeKind::Try(operation), "body") => operation.body = required(subgraph)?,
                (NodeKind::Try(operation), "fallback") => operation.fallback = subgraph,
                (NodeKind::If(operation), "then") => operation.then = required(subgraph)?,
                (NodeKind::If(operation), "else") => operation.otherwise = subgraph,
                (NodeKind::Match(operation), "default") => operation.default = subgraph,
                _ => return Err(unknown()),
            },
        }
        Ok(())
    }

    /// Stable name of the kind of operation: `node` or the key the
    /// operation has in a file.
    pub fn name(&self) -> &'static str {
        match self {
            NodeKind::Node { .. } => "node",
            NodeKind::Call { .. } => "call",
            NodeKind::If(_) => "if",
            NodeKind::Match(_) => "match",
            NodeKind::ForEach(_) => "for_each",
            NodeKind::Repeat(_) => "repeat",
            NodeKind::Try(_) => "try",
            NodeKind::Set { .. } => "set",
        }
    }
}

impl NodeInstance {
    /// An instance of the registered node type `ty` with nothing bound.
    pub fn node(ty: NodeTypeId, type_version: u32) -> Self {
        Self::of(NodeKind::Node {
            ty,
            type_version,
            type_args: BTreeMap::new(),
        })
    }

    /// A node that runs `subgraph` once.
    pub fn call(subgraph: SubgraphId) -> Self {
        Self::of(NodeKind::Call { subgraph })
    }

    pub fn of(kind: NodeKind) -> Self {
        Self {
            kind,
            inputs: BTreeMap::new(),
            after: BTreeSet::new(),
        }
    }

    pub fn with_input(mut self, port: PortId, binding: Binding) -> Self {
        self.inputs.insert(port, binding);
        self
    }

    pub fn with_inputs(mut self, inputs: BTreeMap<PortId, Binding>) -> Self {
        self.inputs = inputs;
        self
    }

    pub fn after(mut self, node: NodeId) -> Self {
        self.after.insert(node);
        self
    }

    /// The registered node type, unless the node is a structured operation.
    pub fn node_type(&self) -> Option<&NodeTypeId> {
        match &self.kind {
            NodeKind::Node { ty, .. } => Some(ty),
            _ => None,
        }
    }

    /// The explicit type arguments of an instance of a generic node type.
    pub fn type_args(&self) -> Option<&BTreeMap<TypeVarId, Type>> {
        match &self.kind {
            NodeKind::Node { type_args, .. } => Some(type_args),
            _ => None,
        }
    }

    pub fn type_args_mut(&mut self) -> Option<&mut BTreeMap<TypeVarId, Type>> {
        match &mut self.kind {
            NodeKind::Node { type_args, .. } => Some(type_args),
            _ => None,
        }
    }
}

/// A node as it is written in a workflow file. Exactly one of `type` and
/// the operation keys is present.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NodeInstance"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDocument {
    /// A registered node: the definition this instance refers to.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ty: Option<NodeTypeId>,
    /// A registered node: the version of the definition the instance was
    /// authored against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub type_version: Option<u32>,
    /// A registered node: explicit choices for type parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub type_args: BTreeMap<TypeVarId, Type>,
    /// Structured operation: run this subgraph once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub call: Option<SubgraphId>,
    /// Structured operation: run one of two subgraphs.
    #[serde(rename = "if", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub branch: Option<IfOperation>,
    /// Structured operation: run the subgraph of the matching case.
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub select: Option<MatchOperation>,
    /// Structured operation: run a subgraph for every item of a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub for_each: Option<ForEachOperation>,
    /// Structured operation: run a subgraph a number of times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub repeat: Option<RepeatOperation>,
    /// Structured operation: run a subgraph and handle its failure.
    #[serde(default, rename = "try", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub attempt: Option<TryOperation>,
    /// Structured operation: write a state variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub set: Option<VariableId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<PortId, Binding>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub after: BTreeSet<NodeId>,
}

const ONE_KIND: &str = "a node has either a registered `type` or exactly one operation (`call`, `if`, `match`, `for_each`, `repeat`, `try`, `set`)";

impl TryFrom<NodeDocument> for NodeInstance {
    type Error = String;

    fn try_from(document: NodeDocument) -> Result<Self, String> {
        let NodeDocument {
            ty,
            type_version,
            type_args,
            call,
            branch,
            select,
            for_each,
            repeat,
            attempt,
            set,
            inputs,
            after,
        } = document;
        let mut operations: Vec<NodeKind> = call
            .map(|subgraph| NodeKind::Call { subgraph })
            .into_iter()
            .chain(branch.map(NodeKind::If))
            .chain(select.map(NodeKind::Match))
            .chain(for_each.map(NodeKind::ForEach))
            .chain(repeat.map(NodeKind::Repeat))
            .chain(attempt.map(NodeKind::Try))
            .chain(set.map(|variable| NodeKind::Set { variable }))
            .collect();
        if operations.len() > 1 {
            return Err(ONE_KIND.into());
        }
        let operation = operations.pop();
        let kind = match (ty, operation) {
            (Some(ty), None) => NodeKind::Node {
                ty,
                type_version: type_version
                    .ok_or("a node of a registered `type` needs a `type_version`")?,
                type_args,
            },
            (None, Some(operation)) => {
                if type_version.is_some() || !type_args.is_empty() {
                    return Err(
                        "`type_version` and `type_args` belong to a node of a registered `type`"
                            .into(),
                    );
                }
                operation
            }
            _ => return Err(ONE_KIND.into()),
        };
        Ok(Self {
            kind,
            inputs,
            after,
        })
    }
}

impl From<NodeInstance> for NodeDocument {
    fn from(instance: NodeInstance) -> Self {
        let mut document = NodeDocument {
            ty: None,
            type_version: None,
            type_args: BTreeMap::new(),
            call: None,
            branch: None,
            select: None,
            for_each: None,
            repeat: None,
            attempt: None,
            set: None,
            inputs: instance.inputs,
            after: instance.after,
        };
        match instance.kind {
            NodeKind::Node {
                ty,
                type_version,
                type_args,
            } => {
                document.ty = Some(ty);
                document.type_version = Some(type_version);
                document.type_args = type_args;
            }
            NodeKind::Call { subgraph } => document.call = Some(subgraph),
            NodeKind::If(operation) => document.branch = Some(operation),
            NodeKind::Match(operation) => document.select = Some(operation),
            NodeKind::ForEach(operation) => document.for_each = Some(operation),
            NodeKind::Repeat(operation) => document.repeat = Some(operation),
            NodeKind::Try(operation) => document.attempt = Some(operation),
            NodeKind::Set { variable } => document.set = Some(variable),
        }
        document
    }
}

/// The single source of an input port's value.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// A constant stored in the workflow.
    Const(Literal),
    /// The output port of another node.
    Connection { node: NodeId, port: PortId },
    /// A declared workflow input.
    Input(InterfaceId),
    /// A workflow variable, by identifier.
    Variable(VariableId),
    /// A typed expression over variables, workflow inputs and node outputs
    /// (see `docs/expressions.md`). The text is stored as written.
    Expression(String),
}

#[derive(Debug, thiserror::Error)]
pub enum WorkflowFileError {
    #[error("cannot read `{path}`: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot write `{path}`: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not valid JSON: {0}")]
    Syntax(serde_json::Error),
    #[error("not a workflow document: expected format `{WORKFLOW_FORMAT}`, found `{0}`")]
    WrongFormat(String),
    #[error(
        "workflow format version {found} is not supported (this build reads versions {OLDEST_WORKFLOW_FORMAT_VERSION} to {WORKFLOW_FORMAT_VERSION})"
    )]
    UnsupportedVersion { found: u32 },
    #[error("invalid workflow document: {0}")]
    Invalid(serde_json::Error),
    #[error("cannot serialize workflow: {0}")]
    Serialize(serde_json::Error),
}

/// Records that a document was upgraded while it was read.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Migration {
    pub from: u32,
    pub to: u32,
}

/// Where the original of a migrated workflow file is kept:
/// `part.ovflow.json` → `part.ovflow.json.v1.bak`.
pub fn backup_path(workflow_path: &Path, version: u32) -> PathBuf {
    let mut name = workflow_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(format!(".v{version}.bak"));
    workflow_path.with_file_name(name)
}

/// Upgrades a JSON document from `version` to `version + 1`.
fn migrate_one(document: &mut serde_json::Value, version: u32) {
    // 1 -> 2: version 2 only adds to version 1 (structured types where a
    // type identifier was the only form, composite constants, `type_args`).
    // 2 -> 3: version 3 only adds to version 2 (`subgraphs`, operations on
    // nodes, `after`).
    // 3 -> 4: version 4 only adds a subgraph's `category`.
    // 4 -> 5: version 5 only adds `requires`.
    // 5 -> 6: version 6 only adds `interface`.
    // Nothing has to be rewritten.
    if let Some(object) = document.as_object_mut() {
        object.insert("format_version".into(), (version + 1).into());
    }
}

#[derive(Deserialize)]
struct Header {
    format: String,
    format_version: u32,
}

impl Workflow {
    /// An empty workflow in the current format version.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format: WORKFLOW_FORMAT.to_owned(),
            format_version: WORKFLOW_FORMAT_VERSION,
            name: name.into(),
            description: String::new(),
            inputs: BTreeMap::new(),
            outputs: BTreeMap::new(),
            interface: Interface::default(),
            variables: BTreeMap::new(),
            subgraphs: BTreeMap::new(),
            nodes: BTreeMap::new(),
            requires: BTreeMap::new(),
        }
    }

    /// The workflow's own graph.
    pub fn graph(&self) -> Graph<'_> {
        Graph {
            inputs: &self.inputs,
            outputs: &self.outputs,
            interface: &self.interface,
            variables: &self.variables,
            nodes: &self.nodes,
        }
    }

    /// The workflow's own graph (`None`) or that of a subgraph.
    pub fn graph_of(&self, subgraph: Option<&SubgraphId>) -> Option<Graph<'_>> {
        match subgraph {
            None => Some(self.graph()),
            Some(id) => self.subgraphs.get(id).map(Subgraph::graph),
        }
    }

    /// Like [`Workflow::graph_of`], for editing.
    pub fn graph_mut(&mut self, subgraph: Option<&SubgraphId>) -> Option<GraphMut<'_>> {
        match subgraph {
            None => Some(GraphMut {
                inputs: &mut self.inputs,
                outputs: &mut self.outputs,
                interface: &mut self.interface,
                variables: &mut self.variables,
                nodes: &mut self.nodes,
            }),
            Some(id) => self.subgraphs.get_mut(id).map(Subgraph::graph_mut),
        }
    }

    /// A workflow that consists of one subgraph of this one: its interface,
    /// variables and nodes become the workflow's own, and the subgraphs it
    /// runs, directly or indirectly, come along. This is how a subgraph is
    /// run or tested on its own. `None` if there is no such subgraph.
    pub fn standalone(&self, subgraph: &SubgraphId) -> Option<Workflow> {
        let root = self.subgraphs.get(subgraph)?;
        let mut needed: BTreeSet<&SubgraphId> = BTreeSet::new();
        let mut pending: Vec<&SubgraphId> = root.runs().into_iter().collect();
        while let Some(id) = pending.pop() {
            let Some((key, other)) = self.subgraphs.get_key_value(id) else {
                continue;
            };
            if needed.insert(key) {
                pending.extend(other.runs());
            }
        }
        let mut workflow = Workflow::new(if root.name.is_empty() {
            subgraph.as_str()
        } else {
            root.name.as_str()
        });
        workflow.description = root.description.clone();
        workflow.inputs = root.inputs.clone();
        workflow.outputs = root.outputs.clone();
        workflow.interface = root.interface.clone();
        workflow.variables = root.variables.clone();
        workflow.nodes = root.nodes.clone();
        workflow.subgraphs = needed
            .into_iter()
            .filter_map(|id| Some((id.clone(), self.subgraphs.get(id)?.clone())))
            .collect();
        Some(workflow)
    }

    /// Parses a workflow document, migrating it from an older format
    /// version if necessary. See [`Workflow::from_json_migrating`].
    pub fn from_json(text: &str) -> Result<Self, WorkflowFileError> {
        Self::from_json_migrating(text).map(|(workflow, _)| workflow)
    }

    /// Parses a workflow document and reports whether it was migrated.
    ///
    /// The format header is checked first so that a file from a newer
    /// version is reported as such rather than as a confusing schema error.
    /// A document in an older version is upgraded step by step in memory;
    /// the file it came from is not touched. The returned workflow is always
    /// in the current version.
    pub fn from_json_migrating(text: &str) -> Result<(Self, Option<Migration>), WorkflowFileError> {
        let header: Header = serde_json::from_str(text).map_err(|e| {
            if e.is_syntax() || e.is_eof() {
                WorkflowFileError::Syntax(e)
            } else {
                WorkflowFileError::Invalid(e)
            }
        })?;
        if header.format != WORKFLOW_FORMAT {
            return Err(WorkflowFileError::WrongFormat(header.format));
        }
        let found = header.format_version;
        if !(OLDEST_WORKFLOW_FORMAT_VERSION..=WORKFLOW_FORMAT_VERSION).contains(&found) {
            return Err(WorkflowFileError::UnsupportedVersion { found });
        }
        if found >= PLAIN_WORKFLOW_FORMAT_VERSION {
            let mut workflow: Self =
                serde_json::from_str(text).map_err(WorkflowFileError::Invalid)?;
            workflow.format_version = WORKFLOW_FORMAT_VERSION;
            return Ok((workflow, None));
        }
        let mut document: serde_json::Value =
            serde_json::from_str(text).map_err(WorkflowFileError::Syntax)?;
        for version in found..WORKFLOW_FORMAT_VERSION {
            migrate_one(&mut document, version);
        }
        let workflow = serde_json::from_value(document).map_err(WorkflowFileError::Invalid)?;
        Ok((
            workflow,
            Some(Migration {
                from: found,
                to: WORKFLOW_FORMAT_VERSION,
            }),
        ))
    }

    /// The version [`Workflow::to_json`] writes: the oldest one that holds
    /// the content.
    pub fn written_version(&self) -> u32 {
        let plain = self.interface.is_empty()
            && (self.subgraphs.values()).all(|subgraph| subgraph.interface.is_empty());
        match plain {
            true => self.format_version.min(PLAIN_WORKFLOW_FORMAT_VERSION),
            false => self.format_version,
        }
    }

    /// Serializes deterministically: pretty-printed, keys in a fixed order,
    /// terminated by a newline, in [`Workflow::written_version`].
    pub fn to_json(&self) -> Result<String, WorkflowFileError> {
        let version = self.written_version();
        let mut text = if version != self.format_version {
            let older = Self {
                format_version: version,
                ..self.clone()
            };
            serde_json::to_string_pretty(&older)
        } else {
            serde_json::to_string_pretty(self)
        }
        .map_err(WorkflowFileError::Serialize)?;
        text.push('\n');
        Ok(text)
    }

    pub fn load(path: &Path) -> Result<Self, WorkflowFileError> {
        let text = std::fs::read_to_string(path).map_err(|source| WorkflowFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json(&text)
    }

    /// Writes the workflow to `path` with [`write_replacing`]: a reader
    /// sees either the old file or the new one, never half of it.
    pub fn save(&self, path: &Path) -> Result<(), WorkflowFileError> {
        write_replacing(path, &self.to_json()?).map_err(|source| WorkflowFileError::Write {
            path: path.to_path_buf(),
            source,
        })
    }
}

/// FNV-1a (64 bit) over `bytes`, written `fnv1a64:` and 16 hexadecimal
/// digits. Detects that something changed; it is not a cryptographic hash
/// and proves nothing about who changed it.
pub fn fnv1a64(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}

/// The hash of a file's bytes as [`fnv1a64`] gives it, `None` if the file
/// does not exist. Unlike [`crate::content_hash`] it changes with the
/// formatting too: it answers "is this still the file I read?".
pub fn file_hash(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(fnv1a64(&bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replaces `target` with `text` without ever leaving half a file: the
/// text goes to a new file next to it, which then takes its place with a
/// rename. Another process sees the old content or the new one. This is
/// not a compare-and-swap: a writer that checked the file before calling
/// this can still lose a change made between its check and the rename.
pub fn write_replacing(target: &Path, text: &str) -> std::io::Result<()> {
    let mut name = target
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = target.with_file_name(name);
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Workflow {
        let mut workflow = Workflow::new("sample");
        workflow.inputs.insert(
            InterfaceId::from_static("limit"),
            WorkflowInput {
                ty: ov_core::core_types::FLOAT.into(),
                description: "Upper limit".into(),
                default: Some(Literal::Float(0.5)),
            },
        );
        let mut inputs = BTreeMap::new();
        inputs.insert(PortId::from_static("a"), Binding::Const(Literal::Int(2)));
        inputs.insert(
            PortId::from_static("b"),
            Binding::Input(InterfaceId::from_static("limit")),
        );
        workflow.nodes.insert(
            NodeId::from_static("sum"),
            NodeInstance::node(NodeTypeId::from_static("std.math.add"), 1).with_inputs(inputs),
        );
        workflow.outputs.insert(
            InterfaceId::from_static("total"),
            WorkflowOutput {
                ty: ov_core::core_types::FLOAT.into(),
                description: String::new(),
                unit: Some("mm".into()),
                source: OutputSource {
                    node: NodeId::from_static("sum"),
                    port: PortId::from_static("result"),
                },
            },
        );
        workflow
    }

    #[test]
    fn round_trips_and_is_deterministic() {
        let workflow = sample();
        let text = workflow.to_json().unwrap();
        let parsed = Workflow::from_json(&text).unwrap();
        assert_eq!(parsed, workflow);
        assert_eq!(parsed.to_json().unwrap(), text);
        assert!(text.ends_with("}\n"));
    }

    #[test]
    fn binding_json_shapes_are_stable() {
        let text = sample().to_json().unwrap();
        assert!(text.contains(r#""const": 2"#), "{text}");
        assert!(text.contains(r#""input": "limit""#), "{text}");
        let connection: Binding =
            serde_json::from_str(r#"{"connection": {"node": "a", "port": "out"}}"#).unwrap();
        assert_eq!(
            connection,
            Binding::Connection {
                node: NodeId::from_static("a"),
                port: PortId::from_static("out")
            }
        );
    }

    #[test]
    fn reports_wrong_format_and_version_precisely() {
        let wrong = r#"{"format": "something.else", "format_version": 1, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(wrong),
            Err(WorkflowFileError::WrongFormat(_))
        ));
        let newer = r#"{"format": "openvision.workflow", "format_version": 99, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(newer),
            Err(WorkflowFileError::UnsupportedVersion { found: 99 })
        ));
        assert!(matches!(
            Workflow::from_json("{ not json"),
            Err(WorkflowFileError::Syntax(_))
        ));
        let unknown_field =
            r#"{"format": "openvision.workflow", "format_version": 1, "name": "x", "bogus": 1}"#;
        assert!(matches!(
            Workflow::from_json(unknown_field),
            Err(WorkflowFileError::Invalid(_))
        ));
        let ancient = r#"{"format": "openvision.workflow", "format_version": 0, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(ancient),
            Err(WorkflowFileError::UnsupportedVersion { found: 0 })
        ));
    }

    #[test]
    fn version_1_documents_are_migrated_in_memory() {
        let v1 = r#"{
            "format": "openvision.workflow", "format_version": 1, "name": "old",
            "inputs": {"limit": {"type": "core.float", "default": 1}},
            "nodes": {"sum": {"type": "std.math.add", "type_version": 1,
                "inputs": {"a": {"const": 2.0}, "b": {"input": "limit"}}}}
        }"#;
        let (workflow, migration) = Workflow::from_json_migrating(v1).unwrap();
        assert_eq!(
            migration,
            Some(Migration {
                from: 1,
                to: WORKFLOW_FORMAT_VERSION
            })
        );
        assert_eq!(workflow.format_version, WORKFLOW_FORMAT_VERSION);
        let limit = &workflow.inputs[&InterfaceId::from_static("limit")];
        assert_eq!(limit.ty, Type::from(ov_core::core_types::FLOAT));
        // Scalar constants keep their exact spelling: an integer stays an
        // integer, a float stays a float.
        assert_eq!(limit.default, Some(Literal::Int(1)));
        let sum = &workflow.nodes[&NodeId::from_static("sum")];
        assert_eq!(
            sum.inputs[&PortId::from_static("a")],
            Binding::Const(Literal::Float(2.0))
        );
        // Saving writes the current version; reading that back migrates nothing.
        let (again, migration) =
            Workflow::from_json_migrating(&workflow.to_json().unwrap()).unwrap();
        assert_eq!(migration, None);
        assert_eq!(again, workflow);
    }

    #[test]
    fn structured_types_and_composite_constants_round_trip() {
        let mut workflow = sample();
        workflow.inputs.insert(
            InterfaceId::from_static("values"),
            WorkflowInput {
                ty: Type::list(Type::optional(ov_core::core_types::FLOAT.into())),
                description: String::new(),
                default: Some(Literal::List(vec![Literal::Float(1.5), Literal::Null])),
            },
        );
        let text = workflow.to_json().unwrap();
        assert_eq!(Workflow::from_json(&text).unwrap(), workflow);
        assert!(text.contains(r#""type": "core.list""#), "{text}");
    }
}

/// A kind of structured operation: what a node can be instead of an
/// instance of a registered node type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OperationDescription {
    /// The key the operation has in a workflow file: `call`, `if`, `match`.
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
}

/// Every kind of structured operation the engine provides. They are part of
/// the workflow format, not registered by extensions.
pub fn operations() -> Vec<OperationDescription> {
    vec![
        OperationDescription {
            id: "call",
            display_name: "Call",
            description: "Runs a subgraph once. The ports of the node are the inputs and \
                          outputs of the subgraph.",
        },
        OperationDescription {
            id: "if",
            display_name: "If",
            description: "Runs one subgraph when the input `condition` is true and, if an \
                          `else` is given, another when it is false. The subgraph that is \
                          not chosen does not run. Every input a branch declares is an input \
                          of the node; all branches produce the same outputs.",
        },
        OperationDescription {
            id: "match",
            display_name: "Match",
            description: "Runs the subgraph of the first case whose value equals the input \
                          `value` (a boolean, integer, string or enumeration), or the \
                          `default`. The other subgraphs do not run. Without a default the \
                          cases must cover every value of the type.",
        },
        OperationDescription {
            id: "for_each",
            display_name: "For Each",
            description: "Runs a subgraph once for every item of the input `items`, in \
                          order. Outputs of the subgraph are collected into lists (map); \
                          `carry` hands values from one iteration to the next (reduce); \
                          `keep` names a boolean output that selects the items of the \
                          output `kept` (filter). An empty list runs nothing. \
                          `max_iterations` is required and bounds the length of the list.",
        },
        OperationDescription {
            id: "repeat",
            display_name: "Repeat",
            description: "Runs a subgraph `count` times, or with `stop` until a boolean \
                          output of the subgraph is true. `carry` hands values from one \
                          iteration to the next; other outputs are collected into lists. \
                          `max_iterations` is required; reaching it without stopping fails \
                          the node.",
        },
        OperationDescription {
            id: "try",
            display_name: "Try",
            description: "Runs a subgraph. If it fails in a way a workflow may handle \
                          (invalid input, input/output, processing), it runs again up to \
                          `attempts` times in total, and then `fallback` runs instead, if \
                          given: it produces the same outputs and may read the failure from \
                          a string input `error`. Cancellation, exceeded budgets and \
                          internal errors are never caught.",
        },
        OperationDescription {
            id: "set",
            display_name: "Set",
            description: "Writes its input `value` to a state variable of the same graph \
                          and passes it on. Every other node that reads or writes the \
                          variable must be ordered before or after it, by a connection or \
                          with `after`; otherwise the workflow is rejected.",
        },
    ]
}
