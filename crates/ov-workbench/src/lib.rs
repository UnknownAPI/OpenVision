//! Engineering work on workflows, as one table of operations: where time
//! goes, what happened in a run, what a change would do, trying something
//! out and taking it over, what a project consists of, and what runs.
//!
//! The command line, MCP and the desktop pass requests on, so each of them
//! can do exactly what the others can. An operation names files and keeps
//! nothing between requests; the desktop uses the same parts of
//! `ov-session` directly where it holds a document open.

mod downloads;
mod evidence;
mod performance;
mod projects;
mod tasks;
mod trials;
mod versions;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::data::DataError;
use ov_core::learning::LearningKind;
use ov_core::{NodeId, Registry, Resources, SubgraphId};
use ov_data::{Result, Watch, error};
use ov_engine::{
    Budget, Moment, PlanDescription, RecordingPolicy, ResourceComparison, TracePage, TraceQuery,
    ValueDifference,
};
use ov_eval::service::{Needs, PathUse};
use ov_git::{Branch, CommitFile, History};
use ov_session::merge::Whose;
use ov_session::{
    Copied, EditCommand, ErrorView, LearningPage, LearningView, PreviewRequest, PreviewView,
    ProjectPage, ProjectQuery, RenamePlan, RunComparison, SessionError, Side, learn,
};
use ov_tasks::{TaskRecord, TaskStatus, Tasks};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use downloads::{DownloadOffer, Downloaded, Downloads, OfferedFile};
pub use evidence::RecordingView;
pub use performance::{Dependencies, NodeReuse, ProfileView, ReuseView, RunValues, Share};
pub use projects::{
    CreatedProject, EMPTY_TEMPLATE, PROJECT_FORMAT_VERSION, ProjectIdentity, ProjectTemplate,
};
pub use tasks::TaskList;
pub use trials::{
    Comparison, ExperimentEntry, ExperimentList, ExperimentView, PromotionView, RanExperiment,
    Usage, User,
};
pub use versions::{CommitProposal, ConflictView, VersionComparison, VersionControl};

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
    /// Pretrained models that can be fetched.
    downloads: Downloads,
    /// It acts for an agent: a person's decisions are refused.
    agent: bool,
}

impl Workbench {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            budget: Budget::default(),
            resources: Resources::new(),
            roots: Vec::new(),
            downloads: Downloads::default(),
            agent: false,
        }
    }

    /// Acts for an agent (a program such as an AI assistant): what only a
    /// person decides ([`Request::person_only`]) is refused with
    /// `person-required`, whatever adapter passes the request on.
    pub fn for_agent(mut self) -> Self {
        self.agent = true;
        self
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

    /// The models offered for fetching, in place of those of the repository.
    pub fn offering(mut self, downloads: Downloads) -> Self {
        self.downloads = downloads;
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
    experiments Experiments { folder: String } -> ExperimentList,
        r#"{"op": "experiments", "folder": "."}"#,
        "The experiments of a project folder, the oldest first, with their size and when they were last written: what could be cleaned up.";
    experiment_delete ExperimentDelete {
        folder: String,
        /// Experiment files, from the folder with `/`.
        paths: Vec<String>,
    } -> ExperimentList,
        r#"{"op": "experiment_delete", "folder": ".", "paths": ["old.ovexp.json"]}"#,
        "Deletes experiment files of the folder for good: all or none, only `*.ovexp.json` files that are experiments and lie inside it. Workflows, recordings and other files are never touched. The answer is what is left.";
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
    git_status GitStatus { folder: String } -> VersionControl,
        r#"{"op": "git_status", "folder": "line"}"#,
        "The branch, what is changed, staged, in conflict, and how many commits the upstream had when it was last fetched. Asks the installed git; a folder without a repository says so.";
    git_history GitHistory {
        folder: String,
        /// Only commits that changed this file, also under earlier names.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        path: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        offset: u32,
        #[serde(default = "page")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        limit: u32,
    } -> History,
        r#"{"op": "git_history", "folder": "line", "path": "part.ovflow.json"}"#,
        "Commits, the newest first.";
    git_files GitFiles { folder: String, commit: String } -> Vec<CommitFile>,
        r#"{"op": "git_files", "folder": "line", "commit": "69eed1c"}"#,
        "What one commit changed in the folder.";
    git_branches GitBranches { folder: String } -> Vec<Branch>,
        r#"{"op": "git_branches", "folder": "line"}"#,
        "The branches of the repository. None is changed or checked out.";
    git_version GitVersion { folder: String, path: String, version: String } -> String,
        r#"{"op": "git_version", "folder": "line", "path": "part.ovflow.json", "version": "69eed1c"}"#,
        "Takes a file as a commit (or `head`, `index`) has it into a temporary folder, to open or compare; the answer is its path.";
    git_compare GitCompare {
        folder: String,
        path: String,
        /// What it was called in `from`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        was: Option<String>,
        /// A commit, `head` or `index`.
        from: String,
        /// Also `working`: the file as it is.
        to: String,
    } -> VersionComparison,
        r#"{"op": "git_compare", "folder": "line", "path": "part.ovflow.json", "from": "head", "to": "working"}"#,
        "What differs in one file between two versions: by meaning for workflows and resources, by lines for other files.";
    git_stage GitStage { folder: String, paths: Vec<String> } -> VersionControl,
        r#"{"op": "git_stage", "folder": "line", "paths": ["part.ovflow.json"]}"#,
        "Takes files as they are into the next commit.";
    git_unstage GitUnstage { folder: String, paths: Vec<String> } -> VersionControl,
        r#"{"op": "git_unstage", "folder": "line", "paths": ["part.ovflow.json"]}"#,
        "Leaves files out of the next commit; the files stay as they are.";
    git_propose GitPropose { folder: String } -> CommitProposal,
        r#"{"op": "git_propose", "folder": "line"}"#,
        "A commit message from what is staged, by what it means. A proposal to be edited; nothing is committed.";
    git_commit GitCommit {
        folder: String,
        message: String,
        /// `index` of the status or proposal one looked at: refused when
        /// something else is staged by now.
        index: String,
    } -> String,
        r#"{"op": "git_commit", "folder": "line", "message": "Raise the threshold", "index": "sha256:…"}"#,
        "Commits what is staged, as git is configured: hooks run and may refuse. Only a person does this. The answer is the id.";
    git_conflict GitConflict { folder: String, path: String } -> ConflictView,
        r#"{"op": "git_conflict", "folder": "line", "path": "part.ovflow.json"}"#,
        "A workflow both sides of a merge changed: what comes from each side by itself, and what has to be decided.";
    git_resolve GitResolve {
        folder: String,
        path: String,
        /// For each conflict whose change stays.
        decided: BTreeMap<String, Whose>,
    } -> Vec<String>,
        r#"{"op": "git_resolve", "folder": "line", "path": "part.ovflow.json", "decided": {"/0/dark/threshold": "theirs"}}"#,
        "Writes the workflow with the changes of both sides and every conflict as decided. Refused when something is undecided or the result cannot run. Nothing is staged.";
    learn Learn {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        text: String,
        /// Only guides, tutorials, examples, concepts, nodes or problems.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        kind: Option<LearningKind>,
    } -> LearningPage,
        r#"{"op": "learn", "text": "region of interest"}"#,
        "What explains something: guides, concepts, nodes and their parameters, codes of errors, examples, tutorials. Without words: all there is but the nodes.";
    learn_about LearnAbout { id: String } -> LearningView,
        r#"{"op": "learn_about", "id": "node:std.image.threshold"}"#,
        "One entry as `learn` names it; `node:` and a node type; or `code:` and the code of a diagnostic.";
    learn_copy LearnCopy { id: String, folder: String } -> Copied,
        r#"{"op": "learn_copy", "id": "openvision.example.part-check", "folder": "part-check"}"#,
        "Writes the files of an example or tutorial into a folder. A file that is there stays as it is.";
    project_identity ProjectIdentity { folder: String } -> Option<ProjectIdentity>,
        r#"{"op": "project_identity", "folder": "line"}"#,
        "What a project is called and what it is for, from `openvision.project.json` at its root; null when the folder is no project yet.";
    project_describe ProjectDescribe {
        folder: String,
        /// Stays as it is when not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        description: Option<String>,
    } -> ProjectIdentity,
        r#"{"op": "project_describe", "folder": "line", "name": "Station A", "description": "Brackets after pressing"}"#,
        "Makes a folder a project, named after the folder, or changes its name and description. Writes `openvision.project.json` only.";
    project_templates ProjectTemplates {} -> Vec<ProjectTemplate>,
        r#"{"op": "project_templates"}"#,
        "What a new project can be made from: an empty project, and every example that brings all it needs along.";
    project_create ProjectCreate {
        template: String,
        /// A folder that does not exist yet, or an empty one.
        folder: String,
        name: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        description: String,
    } -> CreatedProject,
        r#"{"op": "project_create", "template": "openvision.example.part-check", "folder": "station-a", "name": "Station A"}"#,
        "Makes a new project from a template: its files, ordinary and editable, and its identity, which names the template. Nothing is left behind when it fails.";
    downloads Downloads {} -> Vec<DownloadOffer>,
        r#"{"op": "downloads"}"#,
        "Pretrained models that can be fetched on purpose, with licence, source, size and SHA-256 of every file. Fetches nothing.";
    download Download {
        id: String,
        /// The folder the files go to.
        folder: String,
        /// The licence as the offer states it and the person was shown it.
        licence: String,
    } -> Downloaded,
        r#"{"op": "download", "id": "squeezenet1.0-12", "folder": "pretrained/squeezenet1.0-12", "licence": "…"}"#,
        "Fetches one model a person asked for. Every file is checked against its pinned size and SHA-256 before it is kept; one that differs is deleted and the download refused.";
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
    /// A person's decision: taking an experiment over into its workflow,
    /// deleting one, committing, and fetching a model after seeing its
    /// licence. Refused to an agent ([`Workbench::for_agent`]).
    pub fn person_only(&self) -> bool {
        matches!(
            self,
            Self::ExperimentPromote { .. }
                | Self::ExperimentDelete { .. }
                | Self::GitCommit { .. }
                | Self::Download { .. }
        )
    }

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
            | Self::Experiments { .. }
            | Self::Project { .. }
            | Self::Usage { .. }
            | Self::ProjectRename { preview: true, .. }
            | Self::Tasks { .. }
            | Self::Learn { .. }
            | Self::LearnAbout { .. }
            | Self::ProjectIdentity { .. }
            | Self::ProjectTemplates {}
            | Self::Downloads {}
            | Self::GitStatus { .. }
            | Self::GitHistory { .. }
            | Self::GitFiles { .. }
            | Self::GitBranches { .. }
            | Self::GitVersion { .. }
            | Self::GitCompare { .. }
            | Self::GitPropose { .. }
            | Self::GitConflict { .. }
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
            | Self::ExperimentDelete { .. }
            | Self::ProjectRename { .. }
            | Self::LearnCopy { .. }
            | Self::ProjectDescribe { .. }
            | Self::ProjectCreate { .. }
            | Self::Download { .. }
            | Self::GitStage { .. }
            | Self::GitUnstage { .. }
            | Self::GitCommit { .. }
            | Self::GitResolve { .. }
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
            Self::Experiments { folder } => vec![(Read, folder)],
            Self::ExperimentDelete { folder, .. } => vec![(Write, folder)],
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
            Self::ProjectIdentity { folder } => vec![(Read, folder)],
            Self::ProjectRename { folder, .. }
            | Self::LearnCopy { folder, .. }
            | Self::ProjectDescribe { folder, .. }
            | Self::ProjectCreate { folder, .. }
            | Self::Download { folder, .. } => {
                vec![(Write, folder)]
            }
            Self::GitStatus { folder }
            | Self::GitHistory { folder, .. }
            | Self::GitFiles { folder, .. }
            | Self::GitBranches { folder }
            | Self::GitVersion { folder, .. }
            | Self::GitCompare { folder, .. }
            | Self::GitPropose { folder }
            | Self::GitConflict { folder, .. } => vec![(Read, folder)],
            Self::GitStage { folder, .. }
            | Self::GitUnstage { folder, .. }
            | Self::GitCommit { folder, .. }
            | Self::GitResolve { folder, .. } => vec![(Write, folder)],
            Self::Learn { .. }
            | Self::LearnAbout { .. }
            | Self::ProjectTemplates {}
            | Self::Downloads {} => Vec::new(),
        }
    }
}

fn page() -> u32 {
    30
}

fn not_learned(e: learn::LearnError) -> DataError {
    DataError::new(e.code(), e.to_string())
}

fn to_json<T: Serialize>(answer: &T) -> Result<Value> {
    serde_json::to_value(answer).map_err(|e| DataError::new("internal", e.to_string()))
}

impl Workbench {
    /// Carries an operation out.
    pub fn ask(&self, request: Request, watch: &Watch<'_>) -> Result<Value> {
        if self.agent && request.person_only() {
            return error(
                "person-required",
                "only a person takes an experiment over, deletes one, commits or fetches a model",
            );
        }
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
            Request::Experiments { folder } => {
                to_json::<answers::experiments>(&self.experiments(&folder, Vec::new())?)
            }
            Request::ExperimentDelete { folder, paths } => {
                let deleted = self.delete_experiments(&folder, &paths)?;
                to_json::<answers::experiment_delete>(&self.experiments(&folder, deleted)?)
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
            Request::GitStatus { folder } => {
                to_json::<answers::git_status>(&self.version_control(&folder))
            }
            Request::GitHistory {
                folder,
                path,
                offset,
                limit,
            } => {
                let history = self.history(&folder, path.as_deref(), offset, limit)?;
                to_json::<answers::git_history>(&history)
            }
            Request::GitFiles { folder, commit } => {
                to_json::<answers::git_files>(&self.commit_files(&folder, &commit)?)
            }
            Request::GitBranches { folder } => {
                to_json::<answers::git_branches>(&self.branches(&folder)?)
            }
            Request::GitVersion {
                folder,
                path,
                version,
            } => to_json::<answers::git_version>(&self.version(&folder, &path, &version)?),
            Request::GitCompare {
                folder,
                path,
                was,
                from,
                to,
            } => {
                let versions = (from.as_str(), to.as_str());
                let compared = self.compare_versions(&folder, &path, was.as_deref(), versions)?;
                to_json::<answers::git_compare>(&compared)
            }
            Request::GitStage { folder, paths } => {
                to_json::<answers::git_stage>(&self.stage(&folder, &paths, true)?)
            }
            Request::GitUnstage { folder, paths } => {
                to_json::<answers::git_unstage>(&self.stage(&folder, &paths, false)?)
            }
            Request::GitPropose { folder } => {
                to_json::<answers::git_propose>(&self.propose_commit(&folder)?)
            }
            Request::GitCommit {
                folder,
                message,
                index,
            } => to_json::<answers::git_commit>(&self.commit(&folder, &message, &index)?),
            Request::GitConflict { folder, path } => {
                to_json::<answers::git_conflict>(&self.conflict(&folder, &path)?)
            }
            Request::GitResolve {
                folder,
                path,
                decided,
            } => {
                let written = self.resolve_conflict(&folder, &path, &decided)?;
                to_json::<answers::git_resolve>(&written)
            }
            Request::Learn { text, kind } => {
                to_json::<answers::learn>(&learn::find(&self.registry, &text, kind))
            }
            Request::LearnAbout { id } => {
                let view = learn::about(&self.registry, &id).map_err(not_learned)?;
                to_json::<answers::learn_about>(&view)
            }
            Request::LearnCopy { id, folder } => {
                let copied = learn::copy(&self.registry, &id, Path::new(&folder));
                to_json::<answers::learn_copy>(&copied.map_err(not_learned)?)
            }
            Request::ProjectIdentity { folder } => {
                let identity = ProjectIdentity::read(Path::new(&folder))?;
                to_json::<answers::project_identity>(&identity)
            }
            Request::ProjectDescribe {
                folder,
                name,
                description,
            } => {
                let identity = ProjectIdentity::describe(
                    Path::new(&folder),
                    name.as_deref(),
                    description.as_deref(),
                )?;
                to_json::<answers::project_describe>(&identity)
            }
            Request::ProjectTemplates {} => {
                to_json::<answers::project_templates>(&projects::templates(&self.registry))
            }
            Request::ProjectCreate {
                template,
                folder,
                name,
                description,
            } => {
                let made = projects::create(
                    &self.registry,
                    &template,
                    Path::new(&folder),
                    &name,
                    &description,
                )?;
                to_json::<answers::project_create>(&made)
            }
            Request::Downloads {} => {
                to_json::<answers::downloads>(&self.downloads.offers().to_vec())
            }
            Request::Download {
                id,
                folder,
                licence,
            } => {
                let done = self
                    .downloads
                    .fetch(&id, Path::new(&folder), &licence, watch)?;
                to_json::<answers::download>(&done)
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
