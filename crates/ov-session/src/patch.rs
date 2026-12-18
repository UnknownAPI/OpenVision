//! Patches: a list of edit commands as a versioned document that a program
//! can write without knowing the identifiers the session will generate.
//!
//! A patch is applied as one transaction: every operation is accepted and
//! the result satisfies the patch's validation policy, or nothing changes.
//! See `docs/transactions.md`.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{Diagnostic, InterfaceId, NodeId, SubgraphId, VariableId};
use ov_engine::{Graph, NodeKind, Workflow, binding_dependencies, compile};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::edit::{EditCommand, EditError};
use crate::session::{Prepared, Session};

pub const PATCH_FORMAT: &str = "openvision.patch";
pub const PATCH_FORMAT_VERSION: u32 = 1;
pub const PATCH_RESULT_SCHEMA: &str = "openvision.patch-result";
pub const PATCH_RESULT_SCHEMA_VERSION: u32 = 1;

/// The key of an operation that names what it creates, and of the object
/// that stands for that name in a later operation.
const REF: &str = "ref";
const REF_USE: &str = "$ref";

/// What the result of a transaction has to satisfy to be committed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationPolicy {
    /// Every operation refers to things that exist. The result may be an
    /// incomplete workflow with errors: a draft.
    Structural,
    /// As `structural`, and the result compiles without errors: it can run.
    Executable,
}

/// A transaction as a document.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    /// Always [`PATCH_FORMAT`].
    pub format: String,
    pub format_version: u32,
    /// The revision of the document the patch was written against. If the
    /// document is at another one, the patch is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub expected_revision: Option<u64>,
    /// The content hash (`ov_engine::content_hash`) of the workflow the
    /// patch was written against. The check for a workflow in a file,
    /// where there is no revision to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expected_content_hash: Option<String>,
    /// Required: whether a draft is acceptable is never assumed.
    pub policy: ValidationPolicy,
    /// For people; not interpreted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub description: String,
    /// Edit commands in the order they are applied, each optionally with
    /// `"ref": "<name>"`. Kept as JSON until references are resolved.
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub operations: Vec<Value>,
}

impl Patch {
    /// A patch of commands that need no references.
    pub fn of(policy: ValidationPolicy, commands: &[EditCommand]) -> Self {
        Self {
            format: PATCH_FORMAT.to_owned(),
            format_version: PATCH_FORMAT_VERSION,
            expected_revision: None,
            expected_content_hash: None,
            policy,
            description: String::new(),
            operations: commands
                .iter()
                .map(|command| serde_json::to_value(command).unwrap_or(Value::Null))
                .collect(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, PatchError> {
        let value: Value =
            serde_json::from_str(text).map_err(|error| PatchError::Syntax(error.to_string()))?;
        let format = value.get("format").and_then(Value::as_str).unwrap_or("");
        if format != PATCH_FORMAT {
            return Err(PatchError::WrongFormat(format.to_owned()));
        }
        match value.get("format_version").and_then(Value::as_u64) {
            Some(version) if version == u64::from(PATCH_FORMAT_VERSION) => {}
            Some(version) => return Err(PatchError::UnsupportedVersion(version)),
            None => return Err(PatchError::Syntax("`format_version` is missing".to_owned())),
        }
        serde_json::from_value(value).map_err(|error| PatchError::Syntax(error.to_string()))
    }
}

/// Why a patch was not applied. In every case the document is unchanged.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PatchError {
    #[error("not a valid patch: {0}")]
    Syntax(String),
    #[error("not a patch: expected format `{PATCH_FORMAT}`, found `{0}`")]
    WrongFormat(String),
    #[error(
        "patch format version {0} is not supported (this version reads {PATCH_FORMAT_VERSION})"
    )]
    UnsupportedVersion(u64),
    #[error("the document is at revision {actual}, not {expected}: it changed since it was read")]
    StaleRevision { expected: u64, actual: u64 },
    #[error(
        "the workflow has the content hash {actual}, not {expected}: it changed since it was read"
    )]
    StaleContent { expected: String, actual: String },
    #[error("the workflow cannot be written as a file: {0}")]
    Unserializable(String),
    #[error("operation {operation}: `{name}` is not a valid reference name")]
    InvalidReferenceName { operation: usize, name: String },
    #[error("operation {operation}: the reference `{name}` is already defined")]
    DuplicateReference { operation: usize, name: String },
    #[error("operation {operation}: no earlier operation defines the reference `{name}`")]
    UnknownReference { operation: usize, name: String },
    #[error("operation {operation}: it creates no node that `{name}` could refer to")]
    NothingToReference { operation: usize, name: String },
    #[error("operation {operation}: not an edit command: {message}")]
    InvalidOperation { operation: usize, message: String },
    #[error("operation {operation}: {source}")]
    Rejected { operation: usize, source: EditError },
    #[error("the result has errors and the patch requires a workflow that can run")]
    NotExecutable { diagnostics: Vec<Diagnostic> },
}

impl PatchError {
    /// A stable identifier of the kind of error.
    pub fn code(&self) -> &'static str {
        match self {
            PatchError::Syntax(_) => "invalid-patch",
            PatchError::WrongFormat(_) => "wrong-format",
            PatchError::UnsupportedVersion(_) => "unsupported-version",
            PatchError::StaleRevision { .. } => "stale-revision",
            PatchError::StaleContent { .. } => "stale-content",
            PatchError::Unserializable(_) => "unserializable",
            PatchError::InvalidReferenceName { .. } => "invalid-reference-name",
            PatchError::DuplicateReference { .. } => "duplicate-reference",
            PatchError::UnknownReference { .. } => "unknown-reference",
            PatchError::NothingToReference { .. } => "nothing-to-reference",
            PatchError::InvalidOperation { .. } => "invalid-operation",
            PatchError::Rejected { .. } => "operation-rejected",
            PatchError::NotExecutable { .. } => "not-executable",
        }
    }

    /// The index of the operation the error is about, counted from 0.
    pub fn operation(&self) -> Option<usize> {
        match self {
            PatchError::InvalidReferenceName { operation, .. }
            | PatchError::DuplicateReference { operation, .. }
            | PatchError::UnknownReference { operation, .. }
            | PatchError::NothingToReference { operation, .. }
            | PatchError::InvalidOperation { operation, .. }
            | PatchError::Rejected { operation, .. } => Some(*operation),
            _ => None,
        }
    }

    /// The error as data.
    pub fn view(&self) -> PatchErrorView {
        PatchErrorView {
            code: self.code().to_owned(),
            message: self.to_string(),
            operation: self.operation(),
            reason: match self {
                PatchError::Rejected { source, .. } => Some(source.code().to_owned()),
                _ => None,
            },
            diagnostics: match self {
                PatchError::NotExecutable { diagnostics } => diagnostics.clone(),
                _ => Vec::new(),
            },
        }
    }
}

/// A [`PatchError`] for programs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PatchErrorView {
    pub code: String,
    pub message: String,
    /// Index of the operation, counted from 0, where the error has one.
    pub operation: Option<usize>,
    /// For `operation-rejected`: the code of the edit error.
    pub reason: Option<String>,
    /// For `not-executable`: the errors of the result.
    pub diagnostics: Vec<Diagnostic>,
}

/// What a transaction changes, found by comparing the workflow before and
/// after. Nodes are named by path: `node`, or `subgraph/node`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ChangeSummary {
    pub nodes_added: Vec<String>,
    pub nodes_removed: Vec<String>,
    /// Nodes that exist before and after and differ in kind, bindings or
    /// ordering.
    pub nodes_changed: Vec<String>,
    pub subgraphs_added: Vec<SubgraphId>,
    pub subgraphs_removed: Vec<SubgraphId>,
    /// Subgraphs that exist before and after and differ in anything.
    pub subgraphs_changed: Vec<SubgraphId>,
    /// Inputs of the workflow that were added, removed or redeclared.
    pub inputs_changed: Vec<InterfaceId>,
    pub outputs_changed: Vec<InterfaceId>,
    pub variables_changed: Vec<VariableId>,
    pub metadata_changed: bool,
    /// Nodes of the result whose value may differ: those added or changed,
    /// those that run a subgraph that changed, and everything that depends
    /// on one of them through a binding, a variable or an ordering.
    pub affected: Vec<String>,
}

/// The result of applying a patch or of evaluating one without applying it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PatchOutcome {
    /// Always [`PATCH_RESULT_SCHEMA`].
    pub schema: String,
    pub schema_version: u32,
    /// Whether the document was changed by this call.
    pub applied: bool,
    pub dry_run: bool,
    /// Whether the patch changes the workflow at all.
    pub changed: bool,
    pub policy: ValidationPolicy,
    pub revision_before: u64,
    /// The revision of the document with the patch applied.
    pub revision: u64,
    pub content_hash_before: String,
    /// The content hash of the workflow with the patch applied.
    pub content_hash: String,
    /// The identifier every reference of the patch stands for.
    pub resolved: BTreeMap<String, String>,
    pub changes: ChangeSummary,
    /// Diagnostics of the resulting workflow.
    pub diagnostics: Vec<Diagnostic>,
    /// Whether the resulting workflow compiles without errors.
    pub executable: bool,
}

fn valid_reference_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Replaces every `{"$ref": "<name>"}` in `value` by the identifier the
/// name stands for.
fn resolve(
    value: &mut Value,
    resolved: &BTreeMap<String, String>,
    operation: usize,
) -> Result<(), PatchError> {
    match value {
        Value::Object(map) => {
            if map.len() == 1 {
                if let Some(Value::String(name)) = map.get(REF_USE) {
                    let id = resolved
                        .get(name)
                        .ok_or_else(|| PatchError::UnknownReference {
                            operation,
                            name: name.clone(),
                        })?;
                    *value = Value::String(id.clone());
                    return Ok(());
                }
            }
            map.values_mut()
                .try_for_each(|inner| resolve(inner, resolved, operation))
        }
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|inner| resolve(inner, resolved, operation)),
        _ => Ok(()),
    }
}

impl Session {
    /// Evaluates a patch without applying it: whether it would be
    /// accepted, what it would change, and the diagnostics of the result.
    /// Nothing of the session changes and nothing is executed.
    pub fn check_patch(&self, patch: &Patch) -> Result<PatchOutcome, PatchError> {
        let (_, mut outcome) = self.evaluate_patch(patch)?;
        outcome.dry_run = true;
        Ok(outcome)
    }

    /// Applies a patch as one transaction: one revision and one undo step.
    /// On error the document is unchanged.
    pub fn apply_patch(&mut self, patch: &Patch) -> Result<PatchOutcome, PatchError> {
        let (prepared, mut outcome) = self.evaluate_patch(patch)?;
        outcome.applied = self.commit(prepared);
        Ok(outcome)
    }

    pub(crate) fn evaluate_patch(
        &self,
        patch: &Patch,
    ) -> Result<(Prepared, PatchOutcome), PatchError> {
        if patch.format != PATCH_FORMAT {
            return Err(PatchError::WrongFormat(patch.format.clone()));
        }
        if patch.format_version != PATCH_FORMAT_VERSION {
            return Err(PatchError::UnsupportedVersion(u64::from(
                patch.format_version,
            )));
        }
        let revision = self.revision();
        if let Some(expected) = patch.expected_revision {
            if expected != revision {
                return Err(PatchError::StaleRevision {
                    expected,
                    actual: revision,
                });
            }
        }
        let hash = |workflow: &Workflow| {
            ov_engine::content_hash(workflow)
                .map_err(|error| PatchError::Unserializable(error.to_string()))
        };
        let content_hash_before = hash(self.workflow())?;
        if let Some(expected) = &patch.expected_content_hash {
            if *expected != content_hash_before {
                return Err(PatchError::StaleContent {
                    expected: expected.clone(),
                    actual: content_hash_before,
                });
            }
        }
        let mut prepared = self
            .prepare(Vec::new())
            .map_err(|source| PatchError::Rejected {
                operation: 0,
                source,
            })?;
        let mut resolved: BTreeMap<String, String> = BTreeMap::new();
        for (operation, value) in patch.operations.iter().enumerate() {
            let mut value = value.clone();
            let name = match value.as_object_mut().and_then(|map| map.remove(REF)) {
                None => None,
                Some(Value::String(name)) if valid_reference_name(&name) => {
                    if resolved.contains_key(&name) {
                        return Err(PatchError::DuplicateReference { operation, name });
                    }
                    Some(name)
                }
                Some(other) => {
                    return Err(PatchError::InvalidReferenceName {
                        operation,
                        name: other
                            .as_str()
                            .map_or_else(|| other.to_string(), str::to_owned),
                    });
                }
            };
            resolve(&mut value, &resolved, operation)?;
            let command: EditCommand =
                serde_json::from_value(value).map_err(|error| PatchError::InvalidOperation {
                    operation,
                    message: error.to_string(),
                })?;
            let effect = prepared
                .apply(self.registry(), command)
                .map_err(|source| PatchError::Rejected { operation, source })?;
            if let Some(name) = name {
                let Some((_, node, _)) = &effect.added else {
                    return Err(PatchError::NothingToReference { operation, name });
                };
                for (role, subgraph) in &effect.created {
                    resolved.insert(format!("{name}.{role}"), subgraph.to_string());
                }
                resolved.insert(name, node.to_string());
            }
        }

        let diagnostics = compile(&prepared.workflow, self.registry()).diagnostics;
        let executable = !diagnostics.iter().any(Diagnostic::is_error);
        if patch.policy == ValidationPolicy::Executable && !executable {
            return Err(PatchError::NotExecutable {
                diagnostics: diagnostics
                    .into_iter()
                    .filter(Diagnostic::is_error)
                    .collect(),
            });
        }
        let changed = prepared.workflow != *self.workflow();
        let outcome = PatchOutcome {
            schema: PATCH_RESULT_SCHEMA.to_owned(),
            schema_version: PATCH_RESULT_SCHEMA_VERSION,
            applied: false,
            dry_run: false,
            changed,
            policy: patch.policy,
            revision_before: revision,
            revision: if changed { revision + 1 } else { revision },
            content_hash: hash(&prepared.workflow)?,
            content_hash_before,
            resolved,
            changes: summarize(self.workflow(), &prepared.workflow),
            diagnostics,
            executable,
        };
        Ok((prepared, outcome))
    }
}

fn path(subgraph: Option<&SubgraphId>, node: &NodeId) -> String {
    match subgraph {
        Some(subgraph) => format!("{subgraph}/{node}"),
        None => node.to_string(),
    }
}

/// The keys of two maps whose entries differ, including keys only one has.
fn differing<K: Ord + Clone, V: PartialEq>(
    before: &BTreeMap<K, V>,
    after: &BTreeMap<K, V>,
) -> Vec<K> {
    let keys: BTreeSet<&K> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|key| before.get(key) != after.get(key))
        .cloned()
        .collect()
}

/// Compares two versions of a workflow.
pub fn summarize(before: &Workflow, after: &Workflow) -> ChangeSummary {
    let mut summary = ChangeSummary {
        inputs_changed: differing(&before.inputs, &after.inputs),
        outputs_changed: differing(&before.outputs, &after.outputs),
        variables_changed: differing(&before.variables, &after.variables),
        metadata_changed: before.name != after.name || before.description != after.description,
        ..ChangeSummary::default()
    };
    for id in differing(&before.subgraphs, &after.subgraphs) {
        match (
            before.subgraphs.contains_key(&id),
            after.subgraphs.contains_key(&id),
        ) {
            (false, _) => summary.subgraphs_added.push(id),
            (_, false) => summary.subgraphs_removed.push(id),
            _ => summary.subgraphs_changed.push(id),
        }
    }
    // A subgraph also behaves differently when one it runs does.
    let mut differs: BTreeSet<&SubgraphId> = after
        .subgraphs
        .iter()
        .filter(|(id, subgraph)| before.subgraphs.get(*id) != Some(*subgraph))
        .map(|(id, _)| id)
        .collect();
    loop {
        let more: Vec<&SubgraphId> = after
            .subgraphs
            .iter()
            .filter(|(id, subgraph)| {
                !differs.contains(*id) && subgraph.runs().iter().any(|run| differs.contains(*run))
            })
            .map(|(id, _)| id)
            .collect();
        if more.is_empty() {
            break;
        }
        differs.extend(more);
    }

    let empty = BTreeMap::new();
    let graphs = std::iter::once((None, Some(before.graph()), after.graph())).chain(
        after.subgraphs.iter().map(|(id, subgraph)| {
            (
                Some(id),
                before.subgraphs.get(id).map(|earlier| earlier.graph()),
                subgraph.graph(),
            )
        }),
    );
    for (subgraph, earlier, graph) in graphs {
        let earlier_nodes = earlier.map_or(&empty, |earlier| earlier.nodes);
        let mut seeds: BTreeSet<NodeId> = BTreeSet::new();
        for id in differing(earlier_nodes, graph.nodes) {
            let name = path(subgraph, &id);
            match (
                earlier_nodes.contains_key(&id),
                graph.nodes.contains_key(&id),
            ) {
                (false, _) => summary.nodes_added.push(name),
                (_, false) => {
                    summary.nodes_removed.push(name);
                    continue;
                }
                _ => summary.nodes_changed.push(name),
            }
            seeds.insert(id);
        }
        for (id, instance) in graph.nodes {
            if instance
                .kind
                .subgraphs()
                .iter()
                .any(|run| differs.contains(*run))
            {
                seeds.insert(id.clone());
            }
        }
        let variables = match earlier {
            Some(earlier) => differing(earlier.variables, graph.variables),
            None => Vec::new(),
        };
        let inputs = match earlier {
            Some(earlier) => differing(earlier.inputs, graph.inputs),
            None => Vec::new(),
        };
        summary.affected.extend(
            dependents(graph, seeds, variables, inputs)
                .iter()
                .map(|id| path(subgraph, id)),
        );
    }
    // Nodes of subgraphs that were removed.
    for (id, subgraph) in &before.subgraphs {
        if !after.subgraphs.contains_key(id) {
            summary
                .nodes_removed
                .extend(subgraph.nodes.keys().map(|node| path(Some(id), node)));
        }
    }
    summary.nodes_added.sort();
    summary.nodes_removed.sort();
    summary.nodes_changed.sort();
    summary.affected.sort();
    summary
}

/// The nodes of `graph` that are in `nodes` or depend, directly or not, on
/// one of them or on one of the given variables or inputs.
fn dependents(
    graph: Graph<'_>,
    mut nodes: BTreeSet<NodeId>,
    variables: Vec<VariableId>,
    inputs: Vec<InterfaceId>,
) -> BTreeSet<NodeId> {
    let mut variables: BTreeSet<VariableId> = variables.into_iter().collect();
    let inputs: BTreeSet<InterfaceId> = inputs.into_iter().collect();
    let reads = |binding: &ov_engine::Binding,
                 nodes: &BTreeSet<NodeId>,
                 variables: &BTreeSet<VariableId>| {
        let read = binding_dependencies(binding);
        !read.nodes.is_disjoint(nodes)
            || !read.variables.is_disjoint(variables)
            || !read.inputs.is_disjoint(&inputs)
    };
    loop {
        let mut grew = false;
        for (id, variable) in graph.variables {
            if variables.contains(id) {
                continue;
            }
            if variable
                .source
                .as_ref()
                .is_some_and(|source| reads(source, &nodes, &variables))
            {
                grew |= variables.insert(id.clone());
            }
        }
        for (id, instance) in graph.nodes {
            let depends = nodes.contains(id)
                || !instance.after.is_disjoint(&nodes)
                || instance
                    .inputs
                    .values()
                    .any(|binding| reads(binding, &nodes, &variables));
            if !depends {
                continue;
            }
            grew |= nodes.insert(id.clone());
            // What an affected node writes is affected for its readers.
            if let NodeKind::Set { variable } = &instance.kind {
                grew |= variables.insert(variable.clone());
            }
        }
        if !grew {
            break;
        }
    }
    nodes.retain(|id| graph.nodes.contains_key(id));
    nodes
}
