//! Engineering work on workflows, as one table of operations: where time
//! goes, what happened in a run, what a change would do, trying something
//! out and taking it over, what a project consists of, and what runs.
//!
//! The command line, MCP and the desktop pass requests on, so each of them
//! can do exactly what the others can. An operation names files and keeps
//! nothing between requests; the desktop uses the same parts of
//! `ov-session` directly where it holds a document open.

mod evidence;
mod performance;
mod tasks;
mod trials;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::data::DataError;
use ov_core::{NodeId, Registry, Resources, SubgraphId};
use ov_data::{Result, Watch, error};
use ov_engine::{
    Budget, Moment, PlanDescription, RecordingPolicy, ResourceComparison, TracePage, TraceQuery,
    ValueDifference,
};
use ov_eval::service::{Needs, PathUse};
use ov_session::{
    EditCommand, ErrorView, PreviewRequest, PreviewView, ProjectPage, ProjectQuery, RenamePlan,
    RunComparison, SessionError, Side,
};
use ov_tasks::{TaskRecord, TaskStatus, Tasks};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use evidence::RecordingView;
pub use performance::{Dependencies, NodeReuse, ProfileView, ReuseView, RunValues, Share};
pub use tasks::TaskList;
pub use trials::{Comparison, ExperimentView, PromotionView, RanExperiment, Usage, User};

/// An error of the session as the service gives it.
pub(crate) fn refused(error: &SessionError) -> DataError {
    let view = ErrorView::from(error);
    let code = match error {
        SessionError::Preview { code, .. } => (*code).to_string(),
        _ => view.kind.to_string().replace('_', "-"),
    };
    DataError::new(&code, view.message)
}

pub(crate) fn io(path: &Path) -> impl Fn(std::io::Error) -> DataError {
    let shown = path.display().to_string();
    move |e| {
        let code = match e.kind() {
            std::io::ErrorKind::NotFound => "not-found",
            std::io::ErrorKind::AlreadyExists => "file-exists",
            std::io::ErrorKind::InvalidData => "invalid-file",
            _ => "io",
        };
        DataError::new(code, format!("{shown}: {e}"))
    }
}

/// What operations are carried out with.
pub struct Workbench {
    registry: Arc<Registry>,
    budget: Budget,
    /// What nodes with effects act on.
    resources: Resources,
    /// Where files may be that a file names; empty: anywhere.
    roots: Vec<PathBuf>,
}

impl Workbench {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            budget: Budget::default(),
            resources: Resources::new(),
            roots: Vec::new(),
        }
    }

    /// What every run may use at most.
    pub fn limited(mut self, budget: Budget) -> Self {
        self.budget = budget;
        self
    }

    /// What nodes with effects act on, where they run.
    pub fn with_resources(mut self, resources: Resources) -> Self {
        self.resources = resources;
        self
    }

    /// Refuses workflows outside these folders that an experiment names. What
    /// a request names is the caller's to check ([`Request::paths`]).
    pub fn confined(mut self, roots: Vec<PathBuf>) -> Self {
        self.roots = roots;
        self
    }

    pub(crate) fn may_open(&self, path: &Path) -> Result<()> {
        if self.roots.is_empty() {
            return Ok(());
        }
        let whole = path.canonicalize().map_err(io(path))?;
        if self.roots.iter().any(|root| whole.starts_with(root)) {
            return Ok(());
        }
        error(
            "path-outside-roots",
            "the workflow of the experiment lies outside the allowed folders",
        )
    }

    pub fn registry(&self) -> Arc<Registry> {
        Arc::clone(&self.registry)
    }

    pub(crate) fn budget(&self) -> &Budget {
        &self.budget
    }
}

ov_eval::operations! {
    in "workbench/";
    plan Plan { workflow: String } -> PlanDescription,
        r#"{"op": "plan", "workflow": "part.ovflow.json"}"#,
        "What will run in which order, what waits for what and why, what may run at the same time, what is never used again.";
    profile Profile {
        workflow: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<RunValues>", optional))]
        values: RunValues,
        /// Runs before the one that is measured.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        warmup: u32,
        /// How many nodes are listed; 0: 50.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        nodes: u32,
    } -> ProfileView,
        r#"{"op": "profile", "workflow": "part.ovflow.json", "values": {"inputs": {"image_path": "a.png"}}, "warmup": 3}"#,
        "Runs the workflow, effects included, and says where its time and memory went: nodes by work, the critical path, copies, how much more threads could help.";
    reuse Reuse {
        workflow: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<RunValues>", optional))]
        values: RunValues,
    } -> ReuseView,
        r#"{"op": "reuse", "workflow": "part.ovflow.json"}"#,
        "Runs the workflow twice with the same values and says for every node whether its result was used again, and if not, why. Nodes with effects do not run.";
    dependencies Dependencies {
        workflow: String,
        node: NodeId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        function: Option<SubgraphId>,
    } -> Dependencies,
        r#"{"op": "dependencies", "workflow": "part.ovflow.json", "node": "threshold"}"#,
        "What a node waits for, what waits for it, directly and altogether, and which outputs it may change.";
    record Record {
        workflow: String,
        /// A new folder for the recording.
        to: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<RunValues>", optional))]
        values: RunValues,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<RecordingPolicy>", optional))]
        policy: RecordingPolicy,
    } -> RecordingView,
        r#"{"op": "record", "workflow": "part.ovflow.json", "to": "recordings/one", "policy": {"values": "around_failures"}}"#,
        "Runs the workflow, effects included, and keeps what happened within a budget.";
    recording Recording { recording: String } -> RecordingView,
        r#"{"op": "recording", "recording": "recordings/one"}"#,
        "What a recorded run was: workflow, values, files, versions, outputs, what was left out. Executes nothing.";
    events Events {
        recording: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<TraceQuery>", optional))]
        query: TraceQuery,
    } -> TracePage,
        r#"{"op": "events", "recording": "recordings/one", "query": {"status": "failed", "limit": 20}}"#,
        "Events of a recorded run by path, node, function, status, iteration and depth, in pages.";
    moment Moment {
        recording: String,
        /// The path of an event (`each[2]/positive`) or its number; without
        /// one the first failure.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        at: Option<String>,
    } -> Moment,
        r#"{"op": "moment", "recording": "recordings/one", "at": "each[2]/positive"}"#,
        "One event of a recorded run with what was around it and the values that were there. Executes nothing; what was not kept is named.";
    repeat Repeat { recording: String } -> Vec<ValueDifference>,
        r#"{"op": "repeat", "recording": "recordings/one"}"#,
        "Runs the recorded workflow again with the recorded values, without effects, and lists the values that came out differently.";
    compare_recordings CompareRecordings { first: String, second: String } -> Vec<ValueDifference>,
        r#"{"op": "compare_recordings", "first": "recordings/one", "second": "recordings/two"}"#,
        "Where two recorded runs made different values.";
    preview Preview {
        workflow: String,
        /// `revision` is 0 for a file.
        preview: PreviewRequest,
        /// A new PNG file for the first image the node made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<String>,
    } -> PreviewView,
        r#"{"op": "preview", "workflow": "part.ovflow.json", "preview": {"revision": 0, "level": "exact", "node": "threshold", "changes": [{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 90}}]}}"#,
        "Shows what changes would do without making them. Only `full` that left nothing out is what the workflow would say.";
    compare_workflows CompareWorkflows { before: String, after: String } -> Comparison,
        r#"{"op": "compare_workflows", "before": "old.ovflow.json", "after": "new.ovflow.json"}"#,
        "What is different between two workflows by what they mean, whether only the canvas differs, and what the differences may reach. Whether results differ only running both shows.";
    compare_resources CompareResources { before: String, after: String } -> ResourceComparison,
        r#"{"op": "compare_resources", "before": "old.ovpattern.json", "after": "new.ovpattern.json"}"#,
        "What is different between two saved resources of one format: as the format says, or else by their summaries.";
    experiment_create ExperimentCreate {
        workflow: String,
        name: String,
        /// The file of the experiment.
        to: String,
    } -> ExperimentView,
        r#"{"op": "experiment_create", "workflow": "part.ovflow.json", "name": "other filter", "to": "part.ovexp.json"}"#,
        "Begins an experiment: a copy of the workflow in a file of its own. The workflow stays as it is.";
    experiment Experiment { experiment: String } -> ExperimentView,
        r#"{"op": "experiment", "experiment": "part.ovexp.json"}"#,
        "What an experiment changed, its values and its runs.";
    experiment_change ExperimentChange {
        experiment: String,
        /// Edits of the copy, all or none.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<EditCommand>>", optional))]
        changes: Vec<EditCommand>,
        /// Values for its runs, in place of those it had.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        values: Option<RunValues>,
    } -> ExperimentView,
        r#"{"op": "experiment_change", "experiment": "part.ovexp.json", "changes": [{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 90}}]}"#,
        "Changes the copy of an experiment, or the values its runs have.";
    experiment_run ExperimentRun {
        experiment: String,
        side: Side,
        /// A new folder to keep the recording in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        record: Option<String>,
    } -> RanExperiment,
        r#"{"op": "experiment_run", "experiment": "part.ovexp.json", "side": "experiment"}"#,
        "Runs the copy, or the workflow as it was when the experiment began (`base`), without effects, and keeps the outputs in the experiment.";
    experiment_compare ExperimentCompare { experiment: String, first: u32, second: u32 } -> RunComparison,
        r#"{"op": "experiment_compare", "experiment": "part.ovexp.json", "first": 1, "second": 2}"#,
        "The outputs of two runs of an experiment side by side.";
    experiment_promotion ExperimentPromotion {
        experiment: String,
        /// Which changes, by their place in the list; without it all that
        /// are ready.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        changes: Option<Vec<usize>>,
    } -> PromotionView,
        r#"{"op": "experiment_promotion", "experiment": "part.ovexp.json", "changes": [0]}"#,
        "What could be taken over into the workflow as it is now, what conflicts with changes made there meanwhile, and the patch for the chosen ones. Changes nothing.";
    experiment_promote ExperimentPromote {
        experiment: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        changes: Option<Vec<usize>>,
        /// The content hash of the workflow the promotion was looked at for.
        expected_content_hash: String,
    } -> PromotionView,
        r#"{"op": "experiment_promote", "experiment": "part.ovexp.json", "changes": [0], "expected_content_hash": "fnv1a64:0000000000000000"}"#,
        "Takes the chosen changes over into the workflow file: all or none, and only if it is as it was looked at.";
    project Project {
        folder: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<ProjectQuery>", optional))]
        query: ProjectQuery,
    } -> ProjectPage,
        r#"{"op": "project", "folder": ".", "query": {"text": "threshold", "category": "workflow"}}"#,
        "The files of a project that mean something here, by text, kind and problems, in pages.";
    usage Usage {
        folder: String,
        /// From the folder, with `/`.
        path: String,
    } -> Usage,
        r#"{"op": "usage", "folder": ".", "path": "models/part.ovmodel.json"}"#,
        "What names a file of a project, and what a change of it may concern.";
    project_rename ProjectRename {
        folder: String,
        /// From the folder, with `/`.
        path: String,
        /// The name it gets, from the folder too.
        to: String,
        /// Only says what would change.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        preview: bool,
    } -> RenamePlan,
        r#"{"op": "project_rename", "folder": ".", "path": "models/part.ovpattern.json", "to": "models/bracket.ovpattern.json", "preview": true}"#,
        "Gives a file of a project another name or folder and changes the workflows, tests and datasets that name it: all or nothing. Records of what was done keep the old name; `refused` says why it is not possible.";
    tasks Tasks {
        folder: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        status: Option<TaskStatus>,
    } -> TaskList,
        r#"{"op": "tasks", "folder": "parts.ovset", "status": "running"}"#,
        "Work that takes long in a dataset or project, of every program that uses it: what it is, how far, why it waits, how it ended.";
    task Task { folder: String, task: String } -> TaskRecord,
        r#"{"op": "task", "folder": "parts.ovset", "task": "k0001"}"#,
        "One task.";
    task_cancel TaskCancel { folder: String, task: String } -> TaskRecord,
        r#"{"op": "task_cancel", "folder": "parts.ovset", "task": "k0001"}"#,
        "Asks a task to stop. It is `cancelling` until it has.";
}

impl Request {
    /// What it does beside answering.
    pub fn needs(&self) -> Needs {
        match self {
            Self::Plan { .. }
            | Self::Dependencies { .. }
            | Self::Recording { .. }
            | Self::Events { .. }
            | Self::Moment { .. }
            | Self::CompareRecordings { .. }
            | Self::CompareWorkflows { .. }
            | Self::CompareResources { .. }
            | Self::Experiment { .. }
            | Self::ExperimentCompare { .. }
            | Self::ExperimentPromotion { .. }
            | Self::Project { .. }
            | Self::Usage { .. }
            | Self::ProjectRename { preview: true, .. }
            | Self::Tasks { .. }
            | Self::Task { .. } => Needs::Read,
            Self::Profile { .. }
            | Self::Reuse { .. }
            | Self::Repeat { .. }
            | Self::Preview { to: None, .. } => Needs::Run,
            Self::Preview { .. }
            | Self::Record { .. }
            | Self::ExperimentCreate { .. }
            | Self::ExperimentChange { .. }
            | Self::ExperimentRun { .. }
            | Self::ExperimentPromote { .. }
            | Self::ProjectRename { .. }
            | Self::TaskCancel { .. } => Needs::Write,
        }
    }

    /// Files and folders it names, for a caller that says where files may be.
    pub fn paths(&mut self) -> Vec<(PathUse, &mut String)> {
        use PathUse::{Read, Write};
        match self {
            Self::Plan { workflow }
            | Self::Profile { workflow, .. }
            | Self::Reuse { workflow, .. }
            | Self::Dependencies { workflow, .. } => vec![(Read, workflow)],
            Self::Record { workflow, to, .. } | Self::ExperimentCreate { workflow, to, .. } => {
                vec![(Read, workflow), (Write, to)]
            }
            Self::Preview { workflow, to, .. } => {
                let mut all = vec![(Read, workflow)];
                all.extend(to.iter_mut().map(|to| (Write, to)));
                all
            }
            Self::Recording { recording }
            | Self::Events { recording, .. }
            | Self::Moment { recording, .. }
            | Self::Repeat { recording } => vec![(Read, recording)],
            Self::CompareRecordings { first, second } => vec![(Read, first), (Read, second)],
            Self::CompareWorkflows { before, after } | Self::CompareResources { before, after } => {
                vec![(Read, before), (Read, after)]
            }
            Self::Experiment { experiment }
            | Self::ExperimentCompare { experiment, .. }
            | Self::ExperimentPromotion { experiment, .. } => vec![(Read, experiment)],
            Self::ExperimentChange { experiment, .. }
            | Self::ExperimentPromote { experiment, .. } => vec![(Write, experiment)],
            Self::ExperimentRun {
                experiment, record, ..
            } => {
                let mut all = vec![(Write, experiment)];
                all.extend(record.iter_mut().map(|to| (Write, to)));
                all
            }
            Self::Project { folder, .. }
            | Self::Usage { folder, .. }
            | Self::Tasks { folder, .. }
            | Self::Task { folder, .. }
            | Self::TaskCancel { folder, .. }
            | Self::ProjectRename {
                folder,
                preview: true,
                ..
            } => vec![(Read, folder)],
            Self::ProjectRename { folder, .. } => vec![(Write, folder)],
        }
    }
}

fn to_json<T: Serialize>(answer: &T) -> Result<Value> {
    serde_json::to_value(answer).map_err(|e| DataError::new("internal", e.to_string()))
}

impl Workbench {
    /// Carries an operation out.
    pub fn ask(&self, request: Request, watch: &Watch<'_>) -> Result<Value> {
        match request {
            Request::Plan { workflow } => to_json::<answers::plan>(&self.plan(&workflow)?),
            Request::Profile {
                workflow,
                values,
                warmup,
                nodes,
            } => to_json::<answers::profile>(&self.profile(
                &workflow,
                &values,
                warmup,
                nodes as usize,
                watch,
            )?),
            Request::Reuse { workflow, values } => {
                to_json::<answers::reuse>(&self.reuse(&workflow, &values)?)
            }
            Request::Dependencies {
                workflow,
                node,
                function,
            } => {
                let found = self.dependencies(&workflow, &node, function.as_ref())?;
                to_json::<answers::dependencies>(&found)
            }
            Request::Record {
                workflow,
                to,
                values,
                policy,
            } => to_json::<answers::record>(&self.record(&workflow, &to, &values, policy, watch)?),
            Request::Recording { recording } => {
                to_json::<answers::recording>(&RecordingView::of(&self.recording(&recording)?))
            }
            Request::Events { recording, query } => {
                let recording = self.recording(&recording)?;
                to_json::<answers::events>(&ov_engine::find_events(&recording.events, &query))
            }
            Request::Moment { recording, at } => {
                to_json::<answers::moment>(&self.moment(&recording, at.as_deref())?)
            }
            Request::Repeat { recording } => {
                to_json::<answers::repeat>(&self.repeat(&recording, watch)?)
            }
            Request::CompareRecordings { first, second } => {
                let (first, second) = (self.recording(&first)?, self.recording(&second)?);
                to_json::<answers::compare_recordings>(&first.differences(&second))
            }
            Request::Preview {
                workflow,
                preview,
                to,
            } => to_json::<answers::preview>(&self.preview(&workflow, preview, to.as_deref())?),
            Request::CompareWorkflows { before, after } => {
                to_json::<answers::compare_workflows>(&self.compare_workflows(&before, &after)?)
            }
            Request::CompareResources { before, after } => {
                let compared = ov_engine::compare_resources(
                    &self.registry,
                    Path::new(&before),
                    Path::new(&after),
                );
                match compared {
                    Ok(comparison) => to_json::<answers::compare_resources>(&comparison),
                    Err(e) => error(e.code, e.message),
                }
            }
            Request::ExperimentCreate { workflow, name, to } => {
                to_json::<answers::experiment_create>(&self.begin(&workflow, name, &to)?)
            }
            Request::Experiment { experiment } => {
                let opened = self.experiment(&experiment)?;
                to_json::<answers::experiment>(&ExperimentView::of(&opened)?)
            }
            Request::ExperimentChange {
                experiment,
                changes,
                values,
            } => {
                to_json::<answers::experiment_change>(&self.change(&experiment, changes, values)?)
            }
            Request::ExperimentRun {
                experiment,
                side,
                record,
            } => {
                let ran = self.run(&experiment, side, record.as_deref(), watch)?;
                to_json::<answers::experiment_run>(&ran)
            }
            Request::ExperimentCompare {
                experiment,
                first,
                second,
            } => match self.experiment(&experiment)?.compare(first, second) {
                Some(comparison) => to_json::<answers::experiment_compare>(&comparison),
                None => error("unknown-run", format!("no runs {first} and {second}")),
            },
            Request::ExperimentPromotion {
                experiment,
                changes,
            } => {
                let view = self.promotion(&experiment, changes, None)?;
                to_json::<answers::experiment_promotion>(&view)
            }
            Request::ExperimentPromote {
                experiment,
                changes,
                expected_content_hash,
            } => {
                let view = self.promotion(&experiment, changes, Some(&expected_content_hash))?;
                to_json::<answers::experiment_promote>(&view)
            }
            Request::Project { folder, query } => {
                to_json::<answers::project>(&self.index(&folder)?.find(&query))
            }
            Request::Usage { folder, path } => {
                to_json::<answers::usage>(&self.usage(&folder, &path)?)
            }
            Request::ProjectRename {
                folder,
                path,
                to,
                preview,
            } => {
                let index = self.index(&folder)?;
                let plan = if preview {
                    index.plan_rename(&path, &to)
                } else {
                    index.rename(&path, &to)
                };
                to_json::<answers::project_rename>(&plan.map_err(io(Path::new(&folder)))?)
            }
            Request::Tasks { folder, status } => {
                let tasks = Tasks::existing(Path::new(&folder))?;
                let all = tasks.map(|t| t.list()).unwrap_or_default();
                to_json::<answers::tasks>(&TaskList::of(all, status))
            }
            Request::Task { folder, task } => {
                to_json::<answers::task>(&self.tasks_of(&folder, &task)?.get(&task)?)
            }
            Request::TaskCancel { folder, task } => {
                to_json::<answers::task_cancel>(&self.tasks_of(&folder, &task)?.cancel(&task)?)
            }
        }
    }

    fn tasks_of(&self, folder: &str, task: &str) -> Result<Tasks> {
        match Tasks::existing(Path::new(folder))? {
            Some(tasks) => Ok(tasks),
            None => error("unknown-task", format!("there is no task `{task}`")),
        }
    }
}
