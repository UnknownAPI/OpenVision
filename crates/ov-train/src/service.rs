//! Everything that can be asked of training and of the choice of samples,
//! as one table of operations, like `ov_eval::service` for datasets. The
//! command line, MCP and the desktop pass requests to it and compute
//! nothing themselves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLockReadGuard};
use std::time::{Duration, Instant};

use ov_core::data::{DataError, SampleId, Shapes};
use ov_core::selection::SelectorDescription;
use ov_core::training::{
    Architecture, MetricValues, TrainingBackendDescription, TrainingBackends, TrainingEnvironment,
    TrainingTask, contained,
};
use ov_core::{CancellationToken, Registry, RegistryError};
use ov_data::{
    Author, Condition, DataChoice, Dataset, PartitionRole, Result, TrainingContract, Watch, error,
};
use ov_eval::operations;
use ov_eval::service::{Desk, PathUse};
use ov_tasks::{Long, tracked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::active::{Asked, Decided, Queue, SelectRequest, Selection, SelectionLine};
use crate::compare::{
    Change, Configuration, ExperimentComparison, SweepRequest, compare, configuration, duplicate,
    from_configuration, history, sweep,
};
use crate::experiment::{
    Definition, Experiment, Origin, Progress, Review, State, Status, Trial, unused_pictures,
};
use crate::journey::{Journey, journey};
use crate::models::{
    Candidate, EvaluateRequest, Evidence, ExportRequest, Trained, VariantRequest, approved,
};
use crate::remote::{Remote, RemoteExtension, remotes};
use crate::transfer::{Transfer, allowed, forbid, transfer};
use crate::worker::{Setup, Worker, WorkerExtension, workers};

/// What an operation does beside answering. A host that asks for others
/// decides about each of them on its own.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrainingNeeds {
    /// Nothing.
    Read,
    /// It writes something down that uses no resources: a configuration, a
    /// decision about a sample.
    Write,
    /// It runs a model on samples.
    Run,
    /// It trains or exports: minutes to days of the processor or the
    /// graphics card.
    Train,
    /// A person decides it: what is released, deleted, or sent elsewhere.
    Person,
}

/// A backend, without the details of its architectures.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BackendLine {
    #[serde(flatten)]
    pub about: TrainingBackendDescription,
    pub architectures: Vec<ArchitectureLine>,
    /// Why they cannot be listed.
    pub problem: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArchitectureLine {
    pub id: String,
    pub title: String,
    pub tasks: Vec<TrainingTask>,
    /// `false`: it is computed once and has no epochs.
    pub learns: bool,
}

/// Whether a backend can work here, and what to do when it cannot.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EnvironmentReport {
    pub backend: String,
    /// `None` while something is missing.
    pub environment: Option<TrainingEnvironment>,
    pub problem: Option<String>,
    /// The folder its setup commands are run in.
    pub folder: Option<String>,
    /// Ways to install what it needs. Nothing is installed by asking.
    pub setup: Vec<Setup>,
}

/// What a dataset can be used to learn.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskFit {
    pub task: TrainingTask,
    /// Samples to learn from and to validate with.
    pub training: u64,
    pub validation: u64,
    /// How often every class is shown in the training part.
    pub classes: BTreeMap<String, u64>,
    /// Why it cannot be learned from this data.
    pub problem: Option<String>,
    /// `backend/architecture`
    pub architectures: Vec<String>,
}

/// One line about an experiment.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExperimentLine {
    pub id: String,
    pub name: String,
    pub created: String,
    pub by: Author,
    pub task: TrainingTask,
    pub backend: String,
    pub architecture: String,
    pub version: String,
    pub status: Status,
    pub progress: Option<Progress>,
    /// The code of what went wrong.
    pub failure: Option<String>,
    pub seconds: f64,
    /// Of the best checkpoint.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number | null>"))]
    pub best: MetricValues,
    pub origin: Origin,
    /// Models made of it.
    pub models: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExperimentDetail {
    pub experiment: Experiment,
    pub state: State,
    pub models: Vec<String>,
    /// Its folder, which holds the checkpoints.
    pub folder: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cleaned {
    /// Prepared pictures no experiment needs, and what interrupted exports
    /// left behind.
    pub folders: Vec<String>,
    pub bytes: u64,
    pub deleted: bool,
}

fn lines() -> u32 {
    100
}

operations! {
    in "training/";
    backends Backends {} -> Vec<BackendLine>, r#"{"op": "backends"}"#,
        "Training backends with their architectures, licences and limitations; starts none of them.";
    environment Environment { backend: String } -> EnvironmentReport,
        r#"{"op": "environment", "backend": "openvision.torch"}"#,
        "What a backend found here: versions and devices, or what is missing and how it is installed. Installs nothing.";
    architecture Architecture {
        backend: String,
        architecture: String,
    } -> Architecture,
        r#"{"op": "architecture", "backend": "openvision.torch", "architecture": "openvision.torch.classifier"}"#,
        "Everything an architecture can be told: parameters with their limits, weights to begin with, sizes, exports, presets.";
    journey Journey {} -> Journey, r#"{"op": "journey"}"#,
        "Where the work on the dataset stands, from pictures to what is annotated next: what is done, what waits and which samples are meant.";
    selectors Selectors {} -> Vec<SelectorDescription>, r#"{"op": "selectors"}"#,
        "Ways to rate which samples are worth a review, and what each of them needs.";
    tasks Tasks {
        /// The newest version when left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        version: Option<String>,
    } -> Vec<TaskFit>, r#"{"op": "tasks"}"#,
        "What can be learned from a frozen version with its annotations, and why something cannot.";
    outline Outline {
        task: TrainingTask,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        architecture: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        version: Option<String>,
    } -> Definition, r#"{"op": "outline", "task": "classification"}"#,
        "A definition to begin with: the partitions by their roles and the usual values. Nothing is written down.";
    review Review {
        definition: Definition,
        /// Prepare the pictures and ask the backend, too.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        thorough: bool,
    } -> Review,
        r#"{"op": "review", "definition": {"name": "First", "backend": "openvision.torch", "architecture": "openvision.torch.classifier", "data": {"task": "classification", "version": "v0001", "training": {"condition": {"is": "partition", "partition": "training"}}}}}"#,
        "Checks a definition against the data and completes it; with `thorough` the backend looks at the prepared pictures as well.";
    create Create { definition: Definition } -> ExperimentDetail,
        r#"{"op": "create", "definition": {"name": "First", "backend": "openvision.torch", "architecture": "openvision.torch.classifier", "data": {"task": "classification", "version": "v0001", "training": {"condition": {"is": "partition", "partition": "training"}}}}}"#,
        "Writes an experiment down; nothing runs yet.";
    duplicate Duplicate {
        experiment: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Change>>", optional))]
        changes: Vec<Change>,
    } -> ExperimentDetail,
        r#"{"op": "duplicate", "experiment": "t0001", "changes": [{"path": "parameters.epochs", "value": 60}]}"#,
        "Copies an experiment with some values changed and remembers which.";
    sweep Sweep(SweepRequest) -> Vec<String>,
        r#"{"op": "sweep", "experiment": "t0001", "vary": [{"path": "parameters.learning_rate", "values": [0.001, 0.01]}]}"#,
        "Writes one experiment down per combination of values; none runs yet.";
    experiments Experiments {} -> Vec<ExperimentLine>, r#"{"op": "experiments"}"#,
        "Every experiment of the dataset with its state and best numbers.";
    experiment Experiment { experiment: String } -> ExperimentDetail,
        r#"{"op": "experiment", "experiment": "t0001"}"#,
        "One experiment: its definition, state, progress, environment, checkpoints and failure.";
    curves Curves { experiment: String } -> BTreeMap<String, Vec<[f64; 2]>>,
        r#"{"op": "curves", "experiment": "t0001"}"#,
        "Every metric over the epochs, thinned out when there are many. A method without epochs has none.";
    log Log {
        experiment: String,
        #[serde(default = "lines")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        lines: u32,
    } -> Vec<String>, r#"{"op": "log", "experiment": "t0001", "lines": 20}"#,
        "The last lines the training wrote.";
    contract Contract { experiment: String } -> TrainingContract,
        r#"{"op": "contract", "experiment": "t0001"}"#,
        "Which data it learned from: version, queries, classes, counts, trust and checksums.";
    configuration Configuration {
        experiment: String,
        /// A file to write; the answer is what is in it in any case.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<String>,
    } -> Configuration,
        r#"{"op": "configuration", "experiment": "t0001"}"#,
        "The experiment as a file that says everything it takes to repeat it.";
    read_configuration ReadConfiguration { file: String } -> Configuration,
        r#"{"op": "read_configuration", "file": "t0001.ovtraining.json"}"#,
        "Reads such a file, for `repeat`.";
    repeat Repeat { configuration: Configuration } -> ExperimentDetail,
        r#"{"op": "repeat", "configuration": {"format": "openvision.training-configuration", "format_version": 1, "definition": {"name": "First", "backend": "openvision.torch", "architecture": "openvision.torch.classifier", "data": {"task": "classification", "version": "v0001", "training": {}}}}}"#,
        "Makes an experiment of a configuration.";
    run Run { experiment: String } -> State, r#"{"op": "run", "experiment": "t0001"}"#,
        "Trains and answers when it is done. A second training of the dataset waits for the first.";
    start Start { experiment: String } -> State, r#"{"op": "start", "experiment": "t0001"}"#,
        "Trains while this program goes on; `experiment` says how far it is. It ends with this program.";
    cancel Cancel { experiment: String } -> State, r#"{"op": "cancel", "experiment": "t0001"}"#,
        "Asks whoever trains it to stop; its checkpoints stay.";
    delete_checkpoint DeleteCheckpoint { experiment: String, file: String } -> State,
        r#"{"op": "delete_checkpoint", "experiment": "t0001", "file": "checkpoints/last.pt"}"#,
        "Deletes one checkpoint. Only a person can.";
    delete_experiment DeleteExperiment { experiment: String } -> (),
        r#"{"op": "delete_experiment", "experiment": "t0001"}"#,
        "Deletes an experiment with its checkpoints; models made of it stay. Only a person can.";
    clean Clean {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        delete: bool,
    } -> Cleaned, r#"{"op": "clean"}"#,
        "Prepared pictures no experiment needs any more and unfinished exports; with `delete` they are deleted.";
    transfers Transfers {} -> Vec<Transfer>, r#"{"op": "transfers"}"#,
        "Which data a person allowed to leave this computer, and for which backend.";
    transfer Transfer {
        experiment: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        allow: bool,
    } -> Option<Transfer>, r#"{"op": "transfer", "experiment": "t0001"}"#,
        "What a training elsewhere would send; with `allow` a person allows it. Nothing for a backend of this computer.";
    forbid_transfer ForbidTransfer { backend: String, data: String } -> Vec<Transfer>,
        r#"{"op": "forbid_transfer", "backend": "openvision.remote.workstation", "data": "sha256:0"}"#,
        "Takes back the leave to send data.";
    compare Compare { experiments: Vec<String> } -> ExperimentComparison,
        r#"{"op": "compare", "experiments": ["t0001", "t0002"]}"#,
        "What was set differently, the numbers and curves, and the models with their studies.";
    report Report {
        experiments: Vec<String>,
        /// A file to write; the answer is the text in any case.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<String>,
    } -> String, r#"{"op": "report", "experiments": ["t0001"]}"#,
        "Experiments, their models and what is known about those, as Markdown.";
    models Models {} -> Vec<Trained>, r#"{"op": "models"}"#,
        "Every model made of an experiment: where it comes from, how it was proven, its studies and its stage.";
    model Model { model: String } -> Trained, r#"{"op": "model", "model": "m0001"}"#,
        "One model with its origin, proof, studies and stage.";
    approved Approved {} -> BTreeMap<String, Trained>, r#"{"op": "approved"}"#,
        "The released version of every model.";
    export Export(ExportRequest) -> Trained, r#"{"op": "export", "experiment": "t0001"}"#,
        "Makes a model of a checkpoint, compares it with the network and runs it through a workflow of OpenVision.";
    variant Variant(VariantRequest) -> Trained,
        r#"{"op": "variant", "model": "m0001", "variant": "int8"}"#,
        "Makes a smaller or faster variant of a model. Its ranges come from training pictures only.";
    verify Verify { model: String } -> Trained, r#"{"op": "verify", "model": "m0001"}"#,
        "Proves a model again, as after installing a runtime.";
    evaluate Evaluate(EvaluateRequest) -> Evidence,
        r#"{"op": "evaluate", "model": "m0001", "query": {"condition": {"is": "partition", "partition": "test"}}}"#,
        "Makes and runs a study of a model on samples, and says whether it has seen them.";
    add_evidence AddEvidence { model: String, study: String } -> Evidence,
        r#"{"op": "add_evidence", "model": "m0001", "study": "e0001"}"#,
        "Counts a study of an inspection that uses the model as evidence for it.";
    approve Approve {
        model: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        note: String,
    } -> Trained, r#"{"op": "approve", "model": "m0001", "note": "tested on line 2"}"#,
        "Releases a model; the version released before is retired. Only a person can, also back to a retired one.";
    retire Retire {
        model: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        note: String,
    } -> Trained, r#"{"op": "retire", "model": "m0001"}"#,
        "Takes a model out of use. Only a person can.";
    delete_model DeleteModel { model: String } -> (), r#"{"op": "delete_model", "model": "m0001"}"#,
        "Deletes a model that is not released. Only a person can.";
    select Select(SelectRequest) -> Queue,
        r#"{"op": "select", "budget": 50, "by": "openvision.margin", "asked": {"from": "model", "model": "m0001"}}"#,
        "Chooses samples worth a review by what a model says of them, by variety or at random; nearly equal pictures count once. Locked and test partitions are never chosen.";
    selections Selections {} -> Vec<SelectionLine>, r#"{"op": "selections"}"#,
        "Every selection and how much of it is still to review.";
    queue Queue { selection: String } -> Queue, r#"{"op": "queue", "selection": "s0001"}"#,
        "One selection: the samples in their order, why each was chosen, and where its review stands.";
    decide Decide {
        selection: String,
        samples: Vec<SampleId>,
        /// `None`: take an earlier decision back.
        #[serde(default)]
        decided: Option<Decided>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        note: String,
    } -> Queue,
        r#"{"op": "decide", "selection": "s0001", "samples": ["s000001"], "decided": "deferred"}"#,
        "Skips or defers samples of a selection. Annotations are changed with the dataset's own operations.";
    propose Propose { selection: String } -> Queue, r#"{"op": "propose", "selection": "s0001"}"#,
        "Stores what the model says about the chosen samples as proposals, which a person accepts, corrects or rejects.";
    delete_selection DeleteSelection { selection: String } -> (),
        r#"{"op": "delete_selection", "selection": "s0001"}"#,
        "Deletes a selection; annotations stay. Only a person can.";
}

impl Request {
    pub fn needs(&self) -> TrainingNeeds {
        use TrainingNeeds as N;
        match self {
            Self::Backends {}
            | Self::Environment { .. }
            | Self::Architecture { .. }
            | Self::Selectors {}
            | Self::Journey {}
            | Self::Tasks { .. }
            | Self::Outline { .. }
            | Self::Review {
                thorough: false, ..
            }
            | Self::Experiments {}
            | Self::Experiment { .. }
            | Self::Curves { .. }
            | Self::Log { .. }
            | Self::Contract { .. }
            | Self::Configuration { to: None, .. }
            | Self::ReadConfiguration { .. }
            | Self::Clean { delete: false }
            | Self::Transfers {}
            | Self::Compare { .. }
            | Self::Report { to: None, .. }
            | Self::Models {}
            | Self::Model { .. }
            | Self::Approved {}
            | Self::Selections {}
            | Self::Queue { .. } => N::Read,
            Self::Create { .. }
            | Self::Duplicate { .. }
            | Self::Sweep(_)
            | Self::Repeat { .. }
            | Self::Cancel { .. }
            | Self::Report { .. }
            | Self::Configuration { .. }
            | Self::AddEvidence { .. }
            | Self::Decide { .. } => N::Write,
            Self::Evaluate(_)
            | Self::Select(_)
            | Self::Propose { .. }
            | Self::Transfer { allow: false, .. }
            | Self::Verify { .. } => N::Run,
            Self::Review { .. }
            | Self::Run { .. }
            | Self::Start { .. }
            | Self::Export(_)
            | Self::Variant(_) => N::Train,
            Self::DeleteCheckpoint { .. }
            | Self::DeleteExperiment { .. }
            | Self::DeleteSelection { .. }
            | Self::Clean { .. }
            | Self::Transfer { .. }
            | Self::ForbidTransfer { .. }
            | Self::Approve { .. }
            | Self::Retire { .. }
            | Self::DeleteModel { .. } => N::Person,
        }
    }

    /// Every path it names, so that a host can resolve and confine them.
    pub fn paths(&mut self) -> Vec<(PathUse, &mut String)> {
        match self {
            Self::Review { definition, .. }
            | Self::Create { definition }
            | Self::Repeat {
                configuration: Configuration { definition, .. },
            } => (definition.initialization.iter_mut())
                .filter_map(|i| i.file.as_mut())
                .map(|f| (PathUse::Read, f))
                .collect(),
            Self::ReadConfiguration { file } => vec![(PathUse::Read, file)],
            Self::Report { to, .. } | Self::Configuration { to, .. } => {
                to.iter_mut().map(|p| (PathUse::Write, p)).collect()
            }
            Self::Select(r) => {
                let asked = [&mut r.asked, &mut r.second].into_iter().flatten();
                let mut all: Vec<_> = asked
                    .filter_map(|a| match a {
                        Asked::Workflow { path, .. } => Some((PathUse::Read, path)),
                        Asked::Model { .. } => None,
                    })
                    .collect();
                let space = r.space.workflow.as_mut();
                all.extend(space.map(|w| (PathUse::Read, &mut w.path)));
                all
            }
            _ => Vec::new(),
        }
    }
}

/// The training backends of this installation that are not linked into the
/// program: worker processes and other computers.
#[derive(Clone, Default)]
pub struct Installed {
    pub workers: Vec<Arc<Worker>>,
    pub remotes: Vec<Arc<Remote>>,
}

impl Installed {
    /// Looks for them; starts none.
    pub fn find() -> Self {
        Self {
            workers: workers().into_iter().map(Arc::new).collect(),
            remotes: remotes().into_iter().map(Arc::new).collect(),
        }
    }

    pub fn load(&self, registry: &mut Registry) -> std::result::Result<(), RegistryError> {
        for w in &self.workers {
            registry.load(&WorkerExtension::new(w.clone()))?;
        }
        for r in &self.remotes {
            registry.load(&RemoteExtension::new(r.clone()))?;
        }
        Ok(())
    }
}

type Running = BTreeMap<(PathBuf, String), CancellationToken>;

/// The operations on training, over the open datasets of a program.
pub struct TrainingDesk {
    installed: Installed,
    running: Arc<Mutex<Running>>,
}

fn read(dataset: &std::sync::RwLock<Dataset>) -> RwLockReadGuard<'_, Dataset> {
    dataset.read().unwrap_or_else(PoisonError::into_inner)
}

fn to_json<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| DataError::new("internal", e.to_string()))
}

fn person(by: &Author, what: &str) -> Result<()> {
    if by.agent {
        return error("person-required", format!("only a person {what}"));
    }
    Ok(())
}

impl Drop for TrainingDesk {
    fn drop(&mut self) {
        // Nobody would hear of them any more.
        for cancel in self.trainings().values() {
            cancel.cancel();
        }
    }
}

impl TrainingDesk {
    pub fn new(installed: Installed) -> Self {
        Self {
            installed,
            running: Arc::default(),
        }
    }

    fn trainings(&self) -> std::sync::MutexGuard<'_, Running> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a training started here is still at work.
    pub fn busy(&self) -> bool {
        !self.trainings().is_empty()
    }

    pub fn installed(&self) -> &Installed {
        &self.installed
    }

    /// Carries an operation out on the dataset at `path`.
    pub fn ask(
        &self,
        desk: &Desk,
        path: &Path,
        request: Request,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Value> {
        if request.needs() == TrainingNeeds::Person {
            person(by, "decides this")?;
        }
        let registry = desk.registry();
        let backends = registry.training_backends();
        match request {
            Request::Backends {} => to_json::<answers::backends>(&list(backends)?),
            Request::Environment { backend } => {
                to_json::<answers::environment>(&self.environment(backends, &backend)?)
            }
            Request::Architecture {
                backend,
                architecture,
            } => to_json::<answers::architecture>(
                &crate::experiment::architecture(backends, &backend, &architecture)?.1,
            ),
            Request::Selectors {} => {
                to_json::<answers::selectors>(&registry.sample_selectors().describe())
            }
            Request::Run { experiment } => {
                let mut dataset = desk.separate(path)?;
                let trial = checked(desk, &dataset, &experiment)?;
                let state = tracked(path, training(&trial, by), watch, |watch| {
                    trial.run(&mut dataset, backends, by, watch)
                })?;
                to_json::<answers::run>(&state)
            }
            Request::Start { experiment } => {
                to_json::<answers::start>(&self.start(desk, path, &experiment, by)?)
            }
            other => {
                // Nobody who only looks should wait for what takes long.
                let long = matches!(other.needs(), TrainingNeeds::Run | TrainingNeeds::Train)
                    || matches!(other, Request::Transfer { .. });
                if long {
                    let mut dataset = desk.separate(path)?;
                    let Some(long) = task_of(&other, by) else {
                        return work(desk, &mut dataset, other, by, watch);
                    };
                    return tracked(path, long, watch, |watch| {
                        work(desk, &mut dataset, other, by, watch)
                    });
                }
                let shared = desk.dataset(path)?;
                let dataset = read(&shared);
                look(desk, &dataset, other, by, watch)
            }
        }
    }

    fn environment(&self, backends: &TrainingBackends, id: &str) -> Result<EnvironmentReport> {
        let backend = backends.get(id)?;
        let workers = &self.installed.workers;
        let worker = workers.iter().find(|w| w.manifest().id == id);
        if let Some(w) = worker {
            // Something may have been installed since.
            w.changed();
        }
        let found = contained(id, || backend.environment());
        let (environment, problem) = match found {
            Ok(e) => (Some(e), None),
            Err(e) => (None, Some(e.message)),
        };
        Ok(EnvironmentReport {
            backend: id.to_owned(),
            environment,
            problem,
            folder: worker.map(|w| w.folder().display().to_string()),
            setup: worker.map_or_else(Vec::new, |w| w.manifest().setup.clone()),
        })
    }

    fn start(&self, desk: &Desk, path: &Path, experiment: &str, by: &Author) -> Result<State> {
        let mut dataset = desk.separate(path)?;
        let trial = checked(desk, &dataset, experiment)?;
        let key = (dataset.root().to_path_buf(), experiment.to_owned());
        if trial.state()?.status != Status::Draft {
            return error(
                "experiment-ran",
                format!("`{experiment}` was run already: duplicate it to run it again"),
            );
        }
        let cancel = CancellationToken::new();
        {
            let mut running = self.trainings();
            if running.contains_key(&key) {
                return error("experiment-busy", "it was started already");
            }
            running.insert(key.clone(), cancel.clone());
        }
        let (registry, by, running) = (desk.registry().clone(), by.clone(), self.running.clone());
        let (id, worker) = (key.clone(), trial.clone());
        let thread = std::thread::Builder::new().name(format!("training {experiment}"));
        let begun = thread.spawn(move || {
            let watch = Watch {
                cancel: &cancel,
                progress: &|_, _| {},
            };
            // What goes wrong is in the state and the log of the experiment.
            let _ = tracked(&id.0, training(&worker, &by), &watch, |watch| {
                worker.run(&mut dataset, registry.training_backends(), &by, watch)
            });
            let mut running = running.lock().unwrap_or_else(PoisonError::into_inner);
            running.remove(&id);
        });
        if let Err(e) = begun {
            self.trainings().remove(&key);
            return error("internal", format!("no thread for the training: {e}"));
        }
        // So that whoever asks next sees that it has begun.
        let asked = Instant::now();
        loop {
            let state = trial.state()?;
            if state.status != Status::Draft || asked.elapsed() > Duration::from_secs(5) {
                return Ok(state);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Refuses a file outside the folders this program may read.
fn may_begin(desk: &Desk, dataset: &Dataset, definition: &Definition) -> Result<()> {
    let start = definition.initialization.as_ref();
    match start.and_then(|s| s.file.as_ref()) {
        Some(file) if !desk.allows(&dataset.root().join(file)) => error(
            "path-not-allowed",
            "the experiment begins with a file outside the folders this program may read",
        ),
        _ => Ok(()),
    }
}

/// An experiment whose files this program may read.
fn checked(desk: &Desk, dataset: &Dataset, id: &str) -> Result<Trial> {
    let trial = Trial::open(dataset, id)?;
    may_begin(desk, dataset, trial.definition())?;
    Ok(trial)
}

fn list(backends: &TrainingBackends) -> Result<Vec<BackendLine>> {
    let mut all = Vec::new();
    for (id, backend) in backends.iter() {
        let about = contained(id, || Ok(backend.describe()))?;
        // Another computer is not asked just to make a list.
        let found = if about.remote {
            error("not-asked", "ask for its environment to connect to it")
        } else {
            contained(&about.id, || backend.architectures())
        };
        let (architectures, problem) = match found {
            Ok(all) => (all, None),
            Err(e) => (Vec::new(), Some(e.message)),
        };
        let line = |a: Architecture| ArchitectureLine {
            id: a.id,
            title: a.title,
            tasks: a.tasks,
            learns: a.learns,
        };
        all.push(BackendLine {
            about,
            architectures: architectures.into_iter().map(line).collect(),
            problem,
        });
    }
    Ok(all)
}

fn latest(dataset: &Dataset, version: Option<String>) -> Result<String> {
    if let Some(v) = version {
        return Ok(dataset.record(&v)?.id.clone());
    }
    match dataset.versions().last() {
        Some(v) => Ok(v.id.clone()),
        None => error(
            "not-frozen",
            "a model learns from a frozen version, and the dataset has none: freeze it first",
        ),
    }
}

/// Writes a file that is not there yet.
fn write_new(to: &str, text: &str) -> Result<()> {
    if Path::new(to).exists() {
        return error("file-exists", format!("`{to}` exists already"));
    }
    ov_data::replace(Path::new(to), text.as_bytes())
}

/// The partitions by their roles.
fn usual_choice(dataset: &Dataset, task: TrainingTask, version: String) -> Result<DataChoice> {
    let snapshot = dataset.version(&version)?;
    let of = |role: PartitionRole| -> Vec<String> {
        (snapshot.header().partitions.iter())
            .filter(|p| p.role == role)
            .map(|p| p.id.clone())
            .collect()
    };
    let within = |ids: Vec<String>| -> Option<Condition> {
        let mut all: Vec<Condition> = ids.iter().map(|p| Condition::partition(p)).collect();
        match all.len() {
            0 | 1 => all.pop(),
            _ => Some(Condition::Any { of: all }),
        }
    };
    let Some(training) = within(of(PartitionRole::Training)) else {
        return error(
            "missing-partition",
            "no partition has the role `training`: divide the samples first",
        );
    };
    Ok(DataChoice {
        task,
        version,
        training: training.into(),
        validation: within(of(PartitionRole::Validation)).map(Into::into),
        test: of(PartitionRole::Test),
        classes: BTreeMap::new(),
        trust: Default::default(),
        unmarked: Default::default(),
        augmentation: None,
    })
}

/// Every architecture of this computer that learns a task.
fn suited(backends: &[BackendLine], task: TrainingTask) -> Vec<(String, String)> {
    let of = |b: &BackendLine| -> Vec<(String, String)> {
        (b.architectures.iter())
            .filter(|a| a.tasks.contains(&task))
            .map(|a| (b.about.id.clone(), a.id.clone()))
            .collect()
    };
    backends.iter().flat_map(of).collect()
}

fn outline(
    dataset: &Dataset,
    backends: &TrainingBackends,
    task: TrainingTask,
    architecture: Option<String>,
    version: Option<String>,
) -> Result<Definition> {
    let all = suited(&list(backends)?, task);
    let found = match &architecture {
        Some(wanted) => all.iter().find(|(_, a)| a == wanted),
        // What was installed for the purpose before an example.
        None => (all.iter().find(|(b, _)| b.starts_with("openvision."))).or(all.first()),
    };
    let Some((backend, architecture)) = found.cloned() else {
        return error(
            "unknown-architecture",
            format!(
                "no architecture {}learns `{}`",
                architecture.map_or_else(String::new, |a| format!("`{a}` ")),
                task.name()
            ),
        );
    };
    let (_, a) = crate::experiment::architecture(backends, &backend, &architecture)?;
    let version = latest(dataset, version)?;
    let definition = Definition {
        name: format!("{} {version}", a.title),
        description: String::new(),
        data: usual_choice(dataset, task, version)?,
        backend,
        architecture,
        picture: Default::default(),
        initialization: None,
        parameters: Default::default(),
        seed: 1,
        device: None,
        precision: None,
        select: None,
        budget: Default::default(),
        resume: None,
    };
    definition.complete(&a)
}

fn tasks(
    dataset: &Dataset,
    backends: &TrainingBackends,
    version: Option<String>,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<Vec<TaskFit>> {
    let version = latest(dataset, version)?;
    let backends = list(backends)?;
    let mut all = Vec::new();
    for task in TrainingTask::ALL {
        let chosen = usual_choice(dataset, task, version.clone())?;
        let found = dataset.select_training(&chosen, by, watch);
        let mut fit = TaskFit {
            task,
            training: 0,
            validation: 0,
            classes: BTreeMap::new(),
            problem: None,
            architectures: (suited(&backends, task).into_iter())
                .map(|(b, a)| format!("{b}/{a}"))
                .collect(),
        };
        match found {
            Ok(data) => {
                let c = data.contract;
                fit.training = c.training.samples;
                fit.validation = c.validation.map_or(0, |v| v.samples);
                if fit.training == 0 {
                    fit.problem = Some("no sample has annotations this task learns from".into());
                }
                fit.classes = c.training.classes;
            }
            Err(e) if e.code == "cancelled" => return Err(e),
            Err(e) => fit.problem = Some(e.message),
        }
        all.push(fit);
    }
    Ok(all)
}

fn detail(dataset: &Dataset, trial: &Trial) -> Result<ExperimentDetail> {
    Ok(ExperimentDetail {
        experiment: trial.experiment.clone(),
        state: trial.state()?,
        models: (Candidate::list(dataset).iter())
            .filter(|m| m.model.from.experiment == trial.id())
            .map(|m| m.id().to_owned())
            .collect(),
        folder: trial.folder().display().to_string(),
    })
}

fn experiments(dataset: &Dataset) -> Vec<ExperimentLine> {
    let models = Candidate::list(dataset);
    let line = |t: Trial| {
        let state = t.state().ok()?;
        let e = t.experiment;
        Some(ExperimentLine {
            task: e.definition.data.task,
            backend: e.definition.backend,
            architecture: e.definition.architecture,
            version: e.definition.data.version,
            name: e.definition.name,
            created: e.created,
            by: e.by,
            status: state.status,
            progress: state.progress,
            failure: state.failure.map(|f| f.code),
            seconds: state.seconds,
            best: state.outcome.map(|o| o.best.values).unwrap_or_default(),
            origin: e.origin,
            models: (models.iter())
                .filter(|m| m.model.from.experiment == e.id)
                .map(|m| m.id().to_owned())
                .collect(),
            id: e.id,
        })
    };
    Trial::list(dataset).into_iter().filter_map(line).collect()
}

/// What takes a moment only.
fn look(
    desk: &Desk,
    dataset: &Dataset,
    request: Request,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<Value> {
    let backends = desk.registry().training_backends();
    let trial = |id: &str| Trial::open(dataset, id);
    match request {
        Request::Tasks { version } => {
            to_json::<answers::tasks>(&tasks(dataset, backends, version, by, watch)?)
        }
        Request::Outline {
            task,
            architecture,
            version,
        } => {
            let outline = outline(dataset, backends, task, architecture, version)?;
            to_json::<answers::outline>(&outline)
        }
        Request::Review { definition, .. } => {
            may_begin(desk, dataset, &definition)?;
            let review = Trial::review(dataset, definition, backends, false, by, watch)?;
            to_json::<answers::review>(&review)
        }
        Request::Create { definition } => {
            let trial = Trial::create(dataset, definition, Origin::default(), backends, by)?;
            to_json::<answers::create>(&detail(dataset, &trial)?)
        }
        Request::Duplicate {
            experiment,
            changes,
        } => {
            let trial = duplicate(dataset, &experiment, &changes, backends, by)?;
            to_json::<answers::duplicate>(&detail(dataset, &trial)?)
        }
        Request::Sweep(r) => {
            let made = sweep(dataset, &r, backends, by)?;
            to_json::<answers::sweep>(&made.iter().map(|t| t.id().to_owned()).collect())
        }
        Request::Journey {} => {
            let shapes = Shapes::new(desk.registry());
            to_json::<answers::journey>(&journey(dataset, shapes, watch)?)
        }
        Request::Experiments {} => to_json::<answers::experiments>(&experiments(dataset)),
        Request::Experiment { experiment } => {
            to_json::<answers::experiment>(&detail(dataset, &trial(&experiment)?)?)
        }
        Request::Curves { experiment } => {
            to_json::<answers::curves>(&history(dataset, &experiment)?)
        }
        Request::Log { experiment, lines } => {
            let lines = lines.min(5000) as usize;
            to_json::<answers::log>(&trial(&experiment)?.log(lines))
        }
        Request::Contract { experiment } => {
            to_json::<answers::contract>(&trial(&experiment)?.contract()?)
        }
        Request::Configuration { experiment, to } => {
            let file = configuration(dataset, &experiment)?;
            if let Some(to) = to {
                let text = serde_json::to_string_pretty(&file)
                    .map_err(|e| DataError::new("internal", e.to_string()))?;
                write_new(&to, &text)?;
            }
            to_json::<answers::configuration>(&file)
        }
        Request::ReadConfiguration { file } => {
            let unreadable =
                |e: String| DataError::new("unreadable-file", format!("`{file}`: {e}"));
            let bytes = std::fs::read(&file).map_err(|e| unreadable(e.to_string()))?;
            let found: Configuration =
                serde_json::from_slice(&bytes).map_err(|e| unreadable(e.to_string()))?;
            to_json::<answers::read_configuration>(&found)
        }
        Request::Repeat { configuration } => {
            let definition = from_configuration(configuration)?;
            let trial = Trial::create(dataset, definition, Origin::default(), backends, by)?;
            to_json::<answers::repeat>(&detail(dataset, &trial)?)
        }
        Request::Cancel { experiment } => {
            to_json::<answers::cancel>(&trial(&experiment)?.cancel()?)
        }
        Request::DeleteCheckpoint { experiment, file } => {
            to_json::<answers::delete_checkpoint>(&trial(&experiment)?.delete_checkpoint(&file)?)
        }
        Request::DeleteExperiment { experiment } => {
            trial(&experiment)?.delete()?;
            to_json::<answers::delete_experiment>(&())
        }
        Request::Clean { delete } => {
            let mut found = unused_pictures(dataset);
            found.extend(Candidate::unfinished(dataset));
            let bytes = (found.iter())
                .map(|f| crate::experiment::folder_bytes(f))
                .sum();
            if delete {
                for folder in &found {
                    crate::prepare::remove(folder)?;
                }
            }
            to_json::<answers::clean>(&Cleaned {
                folders: found.iter().map(|f| f.display().to_string()).collect(),
                bytes,
                deleted: delete,
            })
        }
        Request::Transfers {} => to_json::<answers::transfers>(&allowed(dataset)?),
        Request::ForbidTransfer { backend, data } => {
            to_json::<answers::forbid_transfer>(&forbid(dataset, &backend, &data)?)
        }
        Request::Compare { experiments } => {
            to_json::<answers::compare>(&compare(dataset, &experiments)?)
        }
        Request::Report { experiments, to } => {
            let text = crate::report::markdown(dataset, &experiments)?;
            if let Some(to) = to {
                write_new(&to, &text)?;
            }
            to_json::<answers::report>(&text)
        }
        Request::Models {} => to_json::<answers::models>(
            &(Candidate::list(dataset).into_iter())
                .map(|c| c.model)
                .collect(),
        ),
        Request::Model { model } => {
            to_json::<answers::model>(&Candidate::open(dataset, &model)?.model)
        }
        Request::Approved {} => to_json::<answers::approved>(
            &(approved(dataset).into_iter())
                .map(|(id, c)| (id, c.model))
                .collect(),
        ),
        Request::AddEvidence { model, study } => {
            let mut model = Candidate::open(dataset, &model)?;
            to_json::<answers::add_evidence>(&model.add_evidence(dataset, &study, by)?)
        }
        Request::Approve { model, note } => {
            let mut model = Candidate::open(dataset, &model)?;
            model.approve(dataset, by, &note)?;
            to_json::<answers::approve>(&model.model)
        }
        Request::Retire { model, note } => {
            let mut model = Candidate::open(dataset, &model)?;
            model.retire(by, &note)?;
            to_json::<answers::retire>(&model.model)
        }
        Request::DeleteModel { model } => {
            Candidate::open(dataset, &model)?.delete(by)?;
            to_json::<answers::delete_model>(&())
        }
        Request::Selections {} => to_json::<answers::selections>(
            &(Selection::list(dataset).into_iter())
                .map(|s| s.line(dataset))
                .collect(),
        ),
        Request::Queue { selection } => {
            to_json::<answers::queue>(&Selection::open(dataset, &selection)?.queue(dataset))
        }
        Request::Decide {
            selection,
            samples,
            decided,
            note,
        } => {
            let mut selection = Selection::open(dataset, &selection)?;
            selection.decide(dataset, &samples, decided, &note, by)?;
            to_json::<answers::decide>(&selection.queue(dataset))
        }
        Request::DeleteSelection { selection } => {
            Selection::open(dataset, &selection)?.delete(dataset)?;
            to_json::<answers::delete_selection>(&())
        }
        other => error("internal", format!("`{}` is not a look", other.name())),
    }
}

/// A training as a task: others see that it runs and can stop it.
fn training<'a>(trial: &Trial, by: &'a Author) -> Long<'a> {
    let definition = trial.definition();
    Long {
        kind: "training.run",
        title: format!("Training {} {}", trial.id(), definition.name),
        by,
        backend: Some(definition.backend.clone()),
        // One training of a dataset after the other, whichever program runs it.
        own_queue: Some("its turn among the trainings"),
        result: json!({ "experiment": trial.id() }),
    }
}

/// The same for other work that writes something others wait for.
fn task_of<'a>(request: &Request, by: &'a Author) -> Option<Long<'a>> {
    let (kind, title, result) = match request {
        Request::Export(r) => (
            "training.export",
            format!("Model from {}", r.experiment),
            json!({ "experiment": r.experiment }),
        ),
        Request::Variant(r) => (
            "model.variant",
            format!("Variant of {}", r.model),
            json!({ "model": r.model }),
        ),
        Request::Evaluate(r) => (
            "model.evaluate",
            format!("Evaluation of {}", r.model),
            json!({ "model": r.model }),
        ),
        Request::Select(_) => (
            "samples.select",
            "Choice of samples".to_owned(),
            Value::Null,
        ),
        _ => return None,
    };
    Some(Long {
        kind,
        title,
        by,
        backend: None,
        own_queue: None,
        result,
    })
}

/// What runs a model or a training.
fn work(
    desk: &Desk,
    dataset: &mut Dataset,
    request: Request,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<Value> {
    let (registry, host) = (desk.registry(), desk.host());
    let backends = registry.training_backends();
    match request {
        Request::Review { definition, .. } => {
            may_begin(desk, dataset, &definition)?;
            let review = Trial::review(dataset, definition, backends, true, by, watch)?;
            to_json::<answers::review>(&review)
        }
        Request::Export(r) => {
            checked(desk, dataset, &r.experiment)?;
            let made = Candidate::export(dataset, registry, &r, by, watch)?;
            to_json::<answers::export>(&made.model)
        }
        Request::Variant(r) => {
            let made = Candidate::variant(dataset, registry, &r, by, watch)?;
            to_json::<answers::variant>(&made.model)
        }
        Request::Verify { model } => {
            let model = Candidate::open(dataset, &model)?;
            let proven = model.verify_again(dataset, registry, watch)?;
            to_json::<answers::verify>(&proven.model)
        }
        Request::Evaluate(r) => {
            let mut model = Candidate::open(dataset, &r.model)?;
            to_json::<answers::evaluate>(&model.evaluate(dataset, &r, host, by, watch)?)
        }
        Request::Transfer { experiment, allow } => {
            let found = transfer(dataset, &experiment, allow, backends, by, watch)?;
            to_json::<answers::transfer>(&found)
        }
        Request::Select(r) => {
            let made = Selection::make(dataset, r, registry, host, by, watch)?;
            to_json::<answers::select>(&made.queue(dataset))
        }
        Request::Propose { selection } => {
            let mut selection = Selection::open(dataset, &selection)?;
            selection.propose(dataset, registry, host, by, watch)?;
            to_json::<answers::propose>(&selection.queue(dataset))
        }
        other => error("internal", format!("`{}` is no work", other.name())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_has_an_example_that_can_be_read() {
        for o in OPERATIONS {
            let request: Request = serde_json::from_str(o.example)
                .unwrap_or_else(|e| panic!("example of `{}`: {e}", o.name));
            assert_eq!(request.name(), o.name);
            assert!(o.about.ends_with('.'), "{}", o.name);
            let written = serde_json::to_value(&request).unwrap();
            assert_eq!(written["op"], o.name);
        }
    }
}
