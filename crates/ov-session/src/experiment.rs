//! Trying something out beside a workflow, and taking over what was worth it
//! (ADR 0079).
//!
//! An [`Experiment`] works on a copy of the document ([`Session::fork`]):
//! edits, run values and runs stay in it. There is no second engine — its
//! runs are those of a session, and what the document computed already is
//! used again. Nodes with effects do not run unless resources to act on were
//! given to the experiment itself ([`Experiment::simulate_with`]).
//!
//! Nothing comes back by itself. [`Experiment::promotion`] says what could be
//! taken over, what somebody changed in the document meanwhile and where both
//! changed the same; [`Experiment::promote`] takes over what was chosen, as
//! one step that can be undone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use ov_core::{
    CancellationToken, InterfaceId, Literal, Registry, Resources, SubgraphId, VariableId,
};
use ov_engine::{
    Budget, EffectPolicy, Graph, NodeInstance, NodeKind, RecordedOutput, Recording,
    RecordingPolicy, Workflow, content_hash, recording::RecordedFile, write_replacing,
};
use serde::{Deserialize, Serialize};

use crate::compare::{
    Change, ChangeKind, ChangedPart, Impact, WorkflowComparison, compare_workflows, impact,
};
use crate::edit::EditCommand;
use crate::patch::{Patch, PatchError, PatchOutcome, ValidationPolicy};
use crate::session::{RunRequest, Session, SessionError};

pub const EXPERIMENT_FORMAT: &str = "openvision.experiment";
pub const EXPERIMENT_FORMAT_VERSION: u32 = 1;

/// Which workflow of an experiment ran.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The document as it was when the experiment began.
    Base,
    Experiment,
}

/// One run of an experiment.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentRun {
    /// Counted from 1, never given twice.
    pub number: u32,
    pub side: Side,
    /// Of the workflow that ran.
    pub content_hash: String,
    /// Values for this run, beside those of the document.
    pub inputs: BTreeMap<InterfaceId, Literal>,
    pub variables: BTreeMap<VariableId, Literal>,
    pub status: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration_ns: u64,
    /// Nodes with effects ran, on what the experiment was given to simulate.
    pub simulated_effects: bool,
    pub outputs: BTreeMap<InterfaceId, RecordedOutput>,
    /// The files the run read (images, models, calibrations), as the
    /// workflow names them, with their size and hash after the run. Absent
    /// in runs of experiments written before this was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RecordedFile>>", optional))]
    pub files: Vec<RecordedFile>,
}

/// How an output of two runs differs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct OutputDifference {
    pub output: InterfaceId,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub before: Option<RecordedOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub after: Option<RecordedOutput>,
    /// False when one of them has no identity to compare.
    pub certain: bool,
}

/// Two runs side by side.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct RunComparison {
    pub first: u32,
    pub second: u32,
    pub statuses: (String, String),
    /// Outputs that are not equal.
    pub differing: Vec<OutputDifference>,
    pub equal: Vec<InterfaceId>,
    /// They had the same inputs and variables; otherwise a difference may
    /// come from those.
    pub same_configuration: bool,
}

/// Whether a change of an experiment can be taken over.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Readiness {
    Ready,
    /// The document says the same already.
    Done,
    /// The document changed here too, differently, since the experiment
    /// began.
    Conflict {
        document: Vec<Change>,
    },
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PromotableChange {
    pub change: Change,
    #[serde(flatten)]
    pub readiness: Readiness,
}

/// What taking over an experiment would mean now.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Promotion {
    /// The revision of the document this was worked out for.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// The document changed since the experiment began.
    pub document_moved_on: bool,
    /// In the order [`Experiment::promote`] counts them.
    pub changes: Vec<PromotableChange>,
    /// What all changes that are ready may reach in the document, by its
    /// structure.
    pub impact: Impact,
}

#[derive(Debug, thiserror::Error)]
pub enum PromotionError {
    #[error("the document is at revision {actual}, not {expected}: look at the changes again")]
    Stale { expected: u64, actual: u64 },
    #[error("there is no change {0}")]
    NoSuchChange(usize),
    #[error("nothing to take over was chosen")]
    Nothing,
    #[error("{} of the chosen changes conflict with the document", .0.len())]
    Conflicts(Vec<usize>),
    #[error(transparent)]
    Patch(#[from] PatchError),
}

impl PromotionError {
    /// A stable identifier of the kind of error.
    pub fn code(&self) -> &'static str {
        match self {
            PromotionError::Stale { .. } => "stale-revision",
            PromotionError::NoSuchChange(_) => "unknown-change",
            PromotionError::Nothing => "nothing-chosen",
            PromotionError::Conflicts(_) => "promotion-conflict",
            PromotionError::Patch(error) => error.code(),
        }
    }
}

/// A copy of a document something is tried on.
pub struct Experiment {
    name: String,
    /// The document when it began, and its revision in its session.
    base: Workflow,
    base_revision: u64,
    /// The file of the document, if it has one.
    workflow_file: Option<PathBuf>,
    session: Session,
    inputs: BTreeMap<InterfaceId, Literal>,
    variables: BTreeMap<VariableId, Literal>,
    simulated: bool,
    budget: Budget,
    runs: Vec<ExperimentRun>,
}

impl Experiment {
    /// Begins one from the document as it is, saved or not.
    pub fn begin(document: &Session, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            base: document.workflow().clone(),
            base_revision: document.revision(),
            workflow_file: document.path().map(Path::to_path_buf),
            session: document.fork(),
            inputs: BTreeMap::new(),
            variables: BTreeMap::new(),
            simulated: false,
            budget: Budget::default(),
            runs: Vec::new(),
        }
    }

    /// One that holds what the document has that its file has not: it began
    /// from the file as the document last read or wrote it, with the values
    /// the document runs with. The document stays as it is.
    pub fn set_aside(document: &Session, name: impl Into<String>) -> Self {
        let layout = document.layout();
        Self {
            base: document.saved_workflow().clone(),
            inputs: layout.run_inputs.clone(),
            variables: layout.run_variables.clone(),
            ..Self::begin(document, name)
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The copy: edited, undone and looked at like any document.
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    pub fn base(&self) -> &Workflow {
        &self.base
    }

    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }

    /// The file the document was read from.
    pub fn workflow_file(&self) -> Option<&Path> {
        self.workflow_file.as_deref()
    }

    /// Values of inputs and configuration variables for every run from here
    /// on; neither the workflow nor the document's run values change.
    pub fn set_values(
        &mut self,
        inputs: BTreeMap<InterfaceId, Literal>,
        variables: BTreeMap<VariableId, Literal>,
    ) {
        self.inputs = inputs;
        self.variables = variables;
    }

    pub fn inputs(&self) -> &BTreeMap<InterfaceId, Literal> {
        &self.inputs
    }

    pub fn variables(&self) -> &BTreeMap<VariableId, Literal> {
        &self.variables
    }

    /// What each run from here on may use at most.
    pub fn limit_runs(&mut self, budget: Budget) {
        self.budget = budget;
    }

    /// Gives nodes with effects something to act on that is not the real
    /// thing, and lets them run. Without this they do not.
    ///
    /// The caller answers for `resources` being a simulation. A node that
    /// asks for something else fails, as nothing else is there.
    pub fn simulate_with(&mut self, resources: Resources) {
        self.session.set_resources(resources);
        self.simulated = true;
    }

    /// What the experiment changed.
    pub fn changes(&self) -> WorkflowComparison {
        compare_workflows(
            &self.base,
            self.session.workflow(),
            None,
            self.session.registry(),
        )
    }

    pub fn runs(&self) -> &[ExperimentRun] {
        &self.runs
    }

    /// Runs one side and keeps its outputs; the whole recording is handed
    /// out, to look into or to save.
    pub fn run(
        &mut self,
        side: Side,
        policy: RecordingPolicy,
        cancel: CancellationToken,
    ) -> Result<(ExperimentRun, Recording), SessionError> {
        let request = RunRequest {
            inputs: self.inputs.clone(),
            variables: self.variables.clone(),
            cancel: Some(cancel),
            budget: self.budget.clone(),
            reuse: true,
            effects: if self.simulated {
                EffectPolicy::Allow
            } else {
                EffectPolicy::Refuse
            },
            record: Some(policy),
            ..RunRequest::default()
        };
        let job = match side {
            Side::Experiment => self.session.begin_run_with(&request)?,
            Side::Base => {
                let mut base = self.session.fork();
                base.put_workflow(self.base.clone());
                base.set_resources(self.session.resources());
                base.begin_run_with(&request)?
            }
        };
        let mut outcome = job.execute();
        let Some(recording) = outcome.recording() else {
            return Err(SessionError::Superseded);
        };
        if side == Side::Experiment {
            self.session.finish_run(outcome)?;
        }
        let run = ExperimentRun {
            number: self.runs.last().map_or(1, |run| run.number + 1),
            side,
            content_hash: recording.content_hash.clone(),
            inputs: self.inputs.clone(),
            variables: self.variables.clone(),
            status: recording.status.clone(),
            duration_ns: recording.duration_ns,
            simulated_effects: self.simulated,
            outputs: recording.outputs.clone(),
            files: recording.files.clone(),
        };
        self.runs.push(run.clone());
        Ok((run, recording))
    }

    /// Two runs by their numbers.
    pub fn compare(&self, first: u32, second: u32) -> Option<RunComparison> {
        let find = |number| self.runs.iter().find(|run| run.number == number);
        let (a, b) = (find(first)?, find(second)?);
        let mut comparison = RunComparison {
            first,
            second,
            statuses: (a.status.clone(), b.status.clone()),
            differing: Vec::new(),
            equal: Vec::new(),
            same_configuration: a.inputs == b.inputs && a.variables == b.variables,
        };
        let ids: BTreeSet<_> = a.outputs.keys().chain(b.outputs.keys()).collect();
        for id in ids {
            let (before, after) = (a.outputs.get(id), b.outputs.get(id));
            let key = |output: Option<&RecordedOutput>| {
                let output = output?;
                let value = output.value.as_ref().map(|v| v.key.clone());
                Some((output.validity.clone(), value))
            };
            let unknown = |output: Option<&RecordedOutput>| {
                (output.and_then(|o| o.value.as_ref())).is_some_and(|v| v.key.is_none())
            };
            let certain = !unknown(before) && !unknown(after);
            if certain && key(before) == key(after) {
                comparison.equal.push(id.clone());
            } else {
                comparison.differing.push(OutputDifference {
                    output: id.clone(),
                    before: before.cloned(),
                    after: after.cloned(),
                    certain,
                });
            }
        }
        Some(comparison)
    }

    /// What can be taken over into `document` as it is now.
    pub fn promotion(&self, document: &Session) -> Promotion {
        let registry = document.registry();
        let current = document.workflow();
        let theirs = compare_workflows(&self.base, current, None, registry).changes;
        let changes: Vec<PromotableChange> = (self.changes().changes.into_iter())
            .map(|change| PromotableChange {
                readiness: readiness(&change, &theirs),
                change,
            })
            .collect();
        let ready: Vec<&Change> = (changes.iter())
            .filter(|c| c.readiness == Readiness::Ready)
            .map(|c| &c.change)
            .collect();
        let commands = commands(&ready, self.session.workflow(), current);
        let impact = (document.prepare(commands))
            .map(|prepared| impact(current, &prepared.workflow, registry))
            .unwrap_or_default();
        Promotion {
            revision: document.revision(),
            document_moved_on: !theirs.is_empty(),
            changes,
            impact,
        }
    }

    /// The chosen changes of `promotion` (all that are ready without a
    /// choice) as a patch: nothing is changed yet.
    pub fn patch(
        &self,
        document: &Session,
        promotion: &Promotion,
        chosen: Option<&BTreeSet<usize>>,
    ) -> Result<Patch, PromotionError> {
        if promotion.revision != document.revision() {
            return Err(PromotionError::Stale {
                expected: promotion.revision,
                actual: document.revision(),
            });
        }
        if let Some(unknown) =
            chosen.and_then(|c| c.iter().find(|index| **index >= promotion.changes.len()))
        {
            return Err(PromotionError::NoSuchChange(*unknown));
        }
        let mut conflicts = Vec::new();
        let mut taken = Vec::new();
        for (index, change) in promotion.changes.iter().enumerate() {
            if chosen.is_some_and(|c| !c.contains(&index)) {
                continue;
            }
            match change.readiness {
                Readiness::Ready => taken.push(&change.change),
                Readiness::Done => {}
                // Without a choice a conflict is left for a person.
                Readiness::Conflict { .. } if chosen.is_none() => {}
                Readiness::Conflict { .. } => conflicts.push(index),
            }
        }
        if !conflicts.is_empty() {
            return Err(PromotionError::Conflicts(conflicts));
        }
        if taken.is_empty() {
            return Err(PromotionError::Nothing);
        }
        let commands = commands(&taken, self.session.workflow(), document.workflow());
        let mut patch = Patch::of(ValidationPolicy::Executable, &commands);
        patch.expected_revision = Some(promotion.revision);
        patch.description = format!("From the experiment \"{}\"", self.name);
        Ok(patch)
    }

    /// Takes the chosen changes over: all of them or none, as one step of
    /// the document's history. Saving it stays with the person.
    pub fn promote(
        &self,
        document: &mut Session,
        promotion: &Promotion,
        chosen: Option<&BTreeSet<usize>>,
    ) -> Result<PatchOutcome, PromotionError> {
        let patch = self.patch(document, promotion, chosen)?;
        Ok(document.apply_patch(&patch)?)
    }
}

/// Parts of a node.
fn of_node(part: ChangedPart) -> bool {
    use ChangedPart::*;
    matches!(
        part,
        Node | Connection | Parameter | Expression | Resource | Operation | NodeType | Order
    )
}

/// Whether two changes are about the same thing, or one is about what the
/// other is in.
fn touch(a: &Change, b: &Change) -> bool {
    use ChangedPart::{Function, Node};
    let holds = |outer: &Change, inner: &Change| {
        outer.part == Function
            && (inner.function.as_ref()).is_some_and(|f| f.as_str() == outer.id.as_str())
    };
    if holds(a, b) || holds(b, a) {
        return true;
    }
    if a.function != b.function || a.id != b.id {
        return false;
    }
    if of_node(a.part) && of_node(b.part) {
        // A node that came or went, or the same aspect of it.
        let kind = |c: &Change| matches!(c.part, ChangedPart::Operation | ChangedPart::NodeType);
        return a.part == Node
            || b.part == Node
            || (a.port.is_some() && a.port == b.port)
            || (kind(a) && kind(b))
            || (a.part == ChangedPart::Order && b.part == ChangedPart::Order);
    }
    a.part == b.part
}

fn readiness(change: &Change, theirs: &[Change]) -> Readiness {
    let touching: Vec<&Change> = theirs.iter().filter(|t| touch(change, t)).collect();
    if touching.is_empty() {
        return Readiness::Ready;
    }
    let same = |t: &&Change| t.kind == change.kind && t.after == change.after && t.id == change.id;
    if touching.iter().all(same) {
        return Readiness::Done;
    }
    Readiness::Conflict {
        document: touching.into_iter().cloned().collect(),
    }
}

/// The order commands are given in, so that each finds what it names.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// Before the node they come from, which would take them with it.
    RetractOutputs,
    RemoveNodes,
    Functions,
    Declare,
    Nodes,
    Kinds,
    Bindings,
    Orders,
    Outputs,
    Retract,
    RemoveFunctions,
    Describe,
}

struct Building<'a> {
    experiment: &'a Workflow,
    current: &'a Workflow,
    commands: Vec<(Stage, EditCommand)>,
}

impl Building<'_> {
    fn push(&mut self, stage: Stage, function: Option<&SubgraphId>, command: EditCommand) {
        let command = match function {
            Some(subgraph) => EditCommand::Within {
                subgraph: subgraph.clone(),
                command: Box::new(command),
            },
            None => command,
        };
        self.commands.push((stage, command));
    }

    /// A node as the experiment has it, in steps that name nothing that may
    /// not be there yet.
    fn add_node(
        &mut self,
        function: Option<&SubgraphId>,
        id: &ov_core::NodeId,
        node: &NodeInstance,
    ) {
        let bare = NodeInstance {
            after: BTreeSet::new(),
            ..node.clone()
        };
        let insert = EditCommand::InsertNode {
            id: Some(id.clone()),
            node: bare,
            position: None,
        };
        self.push(Stage::Nodes, function, insert);
        if !node.after.is_empty() {
            let order = EditCommand::SetOrder {
                node: id.clone(),
                after: node.after.clone(),
            };
            self.push(Stage::Orders, function, order);
        }
    }

    fn describe_function(&mut self, id: &SubgraphId, stage: Stage) {
        if let Some(function) = self.experiment.subgraphs.get(id) {
            let set = EditCommand::SetSubgraph {
                id: id.clone(),
                name: function.name.clone(),
                description: function.description.clone(),
                category: Some(function.category.clone()),
            };
            self.push(stage, None, set);
        }
    }

    fn add_function(&mut self, id: &SubgraphId) {
        let Some(function) = self.experiment.subgraphs.get(id) else {
            return;
        };
        self.describe_function(id, Stage::Functions);
        let within = Some(id);
        for (id, input) in &function.inputs {
            let (id, input) = (id.clone(), input.clone());
            self.push(
                Stage::Declare,
                within,
                EditCommand::SetWorkflowInput { id, input },
            );
        }
        for (id, variable) in &function.variables {
            let (id, variable) = (id.clone(), variable.clone());
            self.push(
                Stage::Declare,
                within,
                EditCommand::SetVariable { id, variable },
            );
        }
        for (id, node) in &function.nodes {
            self.add_node(within, id, node);
        }
        for (id, output) in &function.outputs {
            let (id, output) = (id.clone(), output.clone());
            self.push(
                Stage::Outputs,
                within,
                EditCommand::SetWorkflowOutput { id, output },
            );
        }
        self.arrange(within);
    }

    /// After everything that is arranged exists.
    fn arrange(&mut self, within: Option<&SubgraphId>) {
        if let Some(graph) = self.experiment.graph_of(within) {
            let interface = graph.interface.clone();
            let set = EditCommand::ArrangeInterface { interface };
            self.push(Stage::Describe, within, set);
        }
    }

    fn change(&mut self, change: &Change) {
        let within = change.function.as_ref();
        let Some(there) = self.experiment.graph_of(within) else {
            return;
        };
        if of_node(change.part) {
            if let Ok(id) = ov_core::NodeId::new(&change.id) {
                self.node(change, within, there, id);
            }
            return;
        }
        match change.part {
            ChangedPart::Variable => {
                let Ok(id) = VariableId::new(&change.id) else {
                    return;
                };
                match there.variables.get(&id).cloned() {
                    Some(variable) => {
                        let set = EditCommand::SetVariable { id, variable };
                        self.push(Stage::Declare, within, set);
                    }
                    None => {
                        let remove = EditCommand::RemoveVariable { id };
                        self.push(Stage::Retract, within, remove);
                    }
                }
            }
            ChangedPart::Input | ChangedPart::Output => {
                let Ok(id) = InterfaceId::new(&change.id) else {
                    return;
                };
                let (stage, command) = if change.part == ChangedPart::Input {
                    match there.inputs.get(&id).cloned() {
                        Some(input) => {
                            (Stage::Declare, EditCommand::SetWorkflowInput { id, input })
                        }
                        None => (Stage::Retract, EditCommand::RemoveWorkflowInput { id }),
                    }
                } else {
                    match there.outputs.get(&id).cloned() {
                        Some(output) => (
                            Stage::Outputs,
                            EditCommand::SetWorkflowOutput { id, output },
                        ),
                        None => (
                            Stage::RetractOutputs,
                            EditCommand::RemoveWorkflowOutput { id },
                        ),
                    }
                };
                self.push(stage, within, command);
            }
            ChangedPart::Arrangement => self.arrange(within),
            ChangedPart::Function => {
                let Ok(id) = SubgraphId::new(&change.id) else {
                    return;
                };
                if self.experiment.subgraphs.contains_key(&id) {
                    self.add_function(&id);
                } else {
                    let remove = EditCommand::RemoveSubgraph { id };
                    self.push(Stage::RemoveFunctions, None, remove);
                }
            }
            _ => match within {
                Some(id) => self.describe_function(id, Stage::Describe),
                None => {
                    let set = EditCommand::SetMetadata {
                        name: self.experiment.name.clone(),
                        description: self.experiment.description.clone(),
                    };
                    self.push(Stage::Describe, None, set);
                }
            },
        }
    }

    fn node(
        &mut self,
        change: &Change,
        within: Option<&SubgraphId>,
        there: Graph<'_>,
        id: ov_core::NodeId,
    ) {
        let Some(wanted) = there.nodes.get(&id) else {
            let remove = EditCommand::RemoveNodes { nodes: vec![id] };
            self.push(Stage::RemoveNodes, within, remove);
            return;
        };
        match change.part {
            ChangedPart::Node => self.add_node(within, &id, wanted),
            ChangedPart::Order => {
                let after = wanted.after.clone();
                self.push(
                    Stage::Orders,
                    within,
                    EditCommand::SetOrder { node: id, after },
                );
            }
            ChangedPart::NodeType | ChangedPart::Operation => {
                let here = (self.current.graph_of(within)).and_then(|graph| graph.nodes.get(&id));
                if let Some(here) = here {
                    let with = NodeInstance {
                        kind: wanted.kind.clone(),
                        ..here.clone()
                    };
                    let replace = EditCommand::ReplaceNode { node: id, with };
                    self.push(Stage::Kinds, within, replace);
                }
            }
            _ => {
                if let Some(port) = change.port.clone() {
                    let binding = wanted.inputs.get(&port).cloned();
                    let set = EditCommand::SetBinding {
                        node: id,
                        port,
                        binding,
                    };
                    self.push(Stage::Bindings, within, set);
                }
            }
        }
    }
}

/// Functions that others run before those, as their outputs have to be there
/// when something reads them.
fn rank(workflow: &Workflow) -> BTreeMap<SubgraphId, usize> {
    fn visit(workflow: &Workflow, id: &SubgraphId, ranks: &mut BTreeMap<SubgraphId, usize>) {
        if ranks.contains_key(id) {
            return;
        }
        ranks.insert(id.clone(), usize::MAX);
        let nodes = workflow.subgraphs.get(id).map(|s| s.nodes.values());
        for node in nodes.into_iter().flatten() {
            for (_, inner) in NodeKind::bodies(&node.kind) {
                visit(workflow, inner, ranks);
            }
        }
        let next = ranks.values().filter(|rank| **rank != usize::MAX).count();
        ranks.insert(id.clone(), next);
    }
    let mut ranks = BTreeMap::new();
    for id in workflow.subgraphs.keys() {
        visit(workflow, id, &mut ranks);
    }
    ranks
}

/// The commands that bring `changes` of `experiment` into `current`.
fn commands(changes: &[&Change], experiment: &Workflow, current: &Workflow) -> Vec<EditCommand> {
    let mut building = Building {
        experiment,
        current,
        commands: Vec::new(),
    };
    for change in changes {
        building.change(change);
    }
    let ranks = rank(experiment);
    // Within a stage, inner functions first and the workflow's graph last.
    building.commands.sort_by_key(|(stage, command)| {
        let rank = match command {
            EditCommand::Within { subgraph, .. } => ranks.get(subgraph).copied().unwrap_or(0),
            _ => usize::MAX,
        };
        (*stage, rank)
    });
    building.commands.into_iter().map(|(_, c)| c).collect()
}

/// An experiment as a file beside the workflow it is about.
#[derive(Serialize, Deserialize)]
struct ExperimentFile {
    format: String,
    format_version: u32,
    name: String,
    /// The workflow's file, from the folder of this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workflow_file: Option<String>,
    /// Of `base`, for people who compare it with the file.
    base_hash: String,
    base: Workflow,
    experiment: Workflow,
    inputs: BTreeMap<InterfaceId, Literal>,
    variables: BTreeMap<VariableId, Literal>,
    runs: Vec<ExperimentRun>,
}

/// `to` as seen from the folder `from`, with `..` where needed; `to` itself
/// where there is no way (another drive).
fn seen_from(from: &Path, to: &Path) -> PathBuf {
    let absolute = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let (from, to) = (absolute(from), absolute(to));
    let (a, b): (Vec<Component<'_>>, Vec<_>) =
        (from.components().collect(), to.components().collect());
    let shared = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if shared == 0 {
        return to;
    }
    let up = a[shared..].iter().map(|_| Component::ParentDir);
    up.chain(b[shared..].iter().copied()).collect()
}

impl Experiment {
    /// Writes it down: the copy, its values and its runs, not the pixels of
    /// their outputs.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let invalid = |e: ov_engine::WorkflowFileError| std::io::Error::other(e.to_string());
        let folder = path.parent().unwrap_or(Path::new(""));
        let file = ExperimentFile {
            format: EXPERIMENT_FORMAT.to_owned(),
            format_version: EXPERIMENT_FORMAT_VERSION,
            name: self.name.clone(),
            workflow_file: (self.workflow_file.as_deref())
                .map(|to| seen_from(folder, to).to_string_lossy().replace('\\', "/")),
            base_hash: content_hash(&self.base).map_err(invalid)?,
            base: self.base.clone(),
            experiment: self.session.workflow().clone(),
            inputs: self.inputs.clone(),
            variables: self.variables.clone(),
            runs: self.runs.clone(),
        };
        write_replacing(path, &serde_json::to_string_pretty(&file)?)
    }

    pub fn open(path: &Path, registry: Arc<Registry>) -> std::io::Result<Self> {
        let bad = |text: String| std::io::Error::new(std::io::ErrorKind::InvalidData, text);
        let file: ExperimentFile = serde_json::from_slice(&std::fs::read(path)?)?;
        if file.format != EXPERIMENT_FORMAT {
            return Err(bad("this is no experiment".to_owned()));
        }
        if file.format_version > EXPERIMENT_FORMAT_VERSION {
            let version = file.format_version;
            return Err(bad(format!("version {version} is newer than this program")));
        }
        let folder = path.parent().unwrap_or(Path::new(""));
        let workflow_file = file.workflow_file.map(|to| folder.join(to));
        // Files a workflow names are found from the workflow's folder.
        let origin = (workflow_file.as_deref())
            .and_then(Path::parent)
            .unwrap_or(folder)
            .to_path_buf();
        Ok(Self {
            name: file.name,
            base: file.base,
            base_revision: 0,
            workflow_file,
            session: Session::of_workflow(registry, file.experiment, Some(origin)),
            inputs: file.inputs,
            variables: file.variables,
            simulated: false,
            budget: Budget::default(),
            runs: file.runs,
        })
    }

    /// The copy of the experiment in `path` as a document of its own, to be
    /// edited like any other: edit commands, undo, runs of the ordinary
    /// engine. It has no file, so saving it as a workflow cannot replace
    /// the one the experiment began from, and it is given no resources, so
    /// nodes with effects act on nothing. [`Experiment::keep_copy`] writes
    /// it back.
    pub fn edit_copy(path: &Path, registry: Arc<Registry>) -> std::io::Result<Session> {
        let experiment = Self::open(path, registry)?;
        let mut copy = experiment.session;
        // It runs with the values the experiment's runs have.
        copy.start_with_values(experiment.inputs, experiment.variables);
        Ok(copy)
    }

    /// Writes `copy`, opened with [`Experiment::edit_copy`], back into the
    /// experiment in `path` in place of its copy, with the values the copy
    /// runs with. Its base and runs stay as the file has them now; the
    /// workflow it began from is not touched. `copy` has then nothing unsaved.
    pub fn keep_copy(path: &Path, copy: &mut Session) -> std::io::Result<()> {
        let mut experiment = Self::open(path, copy.shared_registry())?;
        experiment.session.put_workflow(copy.workflow().clone());
        // The values its runs are given are those the copy runs with.
        let layout = copy.layout();
        experiment.set_values(layout.run_inputs.clone(), layout.run_variables.clone());
        experiment.save(path)?;
        copy.mark_kept();
        Ok(())
    }
}

impl ChangeKind {
    /// For a line of text.
    pub fn verb(self) -> &'static str {
        match self {
            ChangeKind::Added => "added",
            ChangeKind::Removed => "removed",
            ChangeKind::Changed => "changed",
        }
    }
}
