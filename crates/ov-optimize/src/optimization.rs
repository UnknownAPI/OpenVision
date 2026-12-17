//! Optimizations as they are kept: what was asked, every trial, and what
//! somebody decided.
//!
//! An optimization is a folder `optimizations/o0001` of its dataset:
//!
//! - `optimization.json`: the definition, the workflow and the version with
//!   their checksums, computer and software; it never changes;
//! - `workflow.json`: the workflow as it was;
//! - `state.json`: time used, more budget that was given, decisions;
//! - `trials/0001`: a trial, with the evaluation it is (`study.json`,
//!   `results.jsonl`, …, as of any study) and `trial.json`.
//!
//! What is tried next depends on the seed and the trials before only, and a
//! trial is written down before it runs: a search that was stopped goes on
//! as if it had not been.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ov_core::CancellationToken;
use ov_core::data::{DataError, ResourceLink};
use ov_core::search::{Observation, SearchDescription, SearchPoint, SearchState};
use ov_data::{
    Author, Dataset, Numbered, PreparedWorkflow, Purpose, Query, Result, RunHost, Watch,
    WorkflowSetup, WorkflowSource, error, now, pretty, read, read_json, replace,
};
use ov_engine::{Cache, EffectPolicy};
use ov_eval::{Environment, GateResult, Predictions, Study, StudyDefinition, relative_path};
use ov_session::Patch;
use serde::{Deserialize, Serialize};

use crate::definition::{Achieved, Definition, MOST_TRIALS, violation};
use crate::pareto::better;
use crate::space::{Setting, Space};

/// The folder of a dataset with its optimizations.
pub const OPTIMIZATIONS: &str = "optimizations";
const FORMAT: &str = "openvision.optimization";
const FORMAT_VERSION: u32 = 1;
const NUMBERS: Numbered = Numbered {
    letter: 'o',
    extension: "",
};
/// Whoever works on an optimization says so more often than this.
const ALIVE: Duration = Duration::from_secs(30);
const BEAT: Duration = Duration::from_secs(3);

/// The file `optimization.json`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export_to = "optimization/", rename = "OptimizationRecord")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub format: String,
    pub format_version: u32,
    /// `o0001`, counted per dataset.
    pub id: String,
    pub created: String,
    pub by: Author,
    pub definition: Definition,
    /// What searches, with its version and every parameter it ran with.
    pub strategy: SearchDescription,
    pub dataset: ResourceLink,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// The workflow, then the files it names.
    pub resources: Vec<ResourceLink>,
    pub environment: Environment,
    /// Whether the first trial is the workflow with the settings it has.
    pub baseline: bool,
    pub warnings: Vec<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialStatus {
    /// Written down and not evaluated completely.
    Pending,
    Completed,
    /// The workflow cannot run with these settings; nothing was run.
    Rejected,
    Failed,
    TimedOut,
}

impl TrialStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Completed => "completed",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::TimedOut => "timed out",
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    /// Stable, kebab-case.
    pub code: String,
    pub message: String,
}

impl From<DataError> for Reason {
    fn from(e: DataError) -> Self {
        Self {
            code: e.code,
            message: e.message,
        }
    }
}

/// One combination of settings and what it gave. Failed ones stay.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    /// From 1, in the order they were proposed.
    pub number: u32,
    pub created: String,
    /// The workflow with the settings it has, for comparison.
    #[serde(default)]
    pub baseline: bool,
    /// What every parameter was set to; `null` where it did not matter.
    pub settings: Setting,
    /// The same as a place in the space.
    pub point: SearchPoint,
    /// What its proposal was drawn with.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
    pub status: TrialStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reason: Option<Reason>,
    #[serde(default)]
    pub objectives: Vec<Achieved>,
    #[serde(default)]
    pub requirements: Vec<GateResult>,
    /// How far it is from meeting the requirements; 0: it meets them.
    #[serde(default)]
    pub violation: f64,
    #[serde(default)]
    pub seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ended: Option<String>,
}

impl Trial {
    /// It was evaluated, every objective has a number and every requirement
    /// is met.
    pub fn usable(&self) -> bool {
        self.losses().is_some() && self.violation <= 0.0
    }

    pub fn losses(&self) -> Option<Vec<f64>> {
        if self.status != TrialStatus::Completed || self.objectives.is_empty() {
            return None;
        }
        self.objectives.iter().map(|o| o.loss).collect()
    }

    pub(crate) fn observation(&self, space: &Space) -> Observation {
        Observation {
            point: self.point.clone(),
            idle: space.idle(&self.settings),
            losses: self.losses(),
            violation: self.violation,
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// Every trial of the budget was made.
    Trials,
    Time,
    /// Nothing better came for as long as the patience says.
    Patience,
    /// The strategy has nothing left to try.
    Exhausted,
}

/// More budget than the definition has.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extension {
    pub at: String,
    pub by: Author,
    #[serde(default)]
    pub trials: u32,
    #[serde(default)]
    pub seconds: f64,
}

/// That somebody decided for a trial, and why. It changes no workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub at: String,
    pub by: Author,
    pub trial: u32,
    pub reason: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// An evaluation of a chosen trial on samples of its own: a study like any
/// other, among those of the dataset.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinalEvaluation {
    pub at: String,
    pub by: Author,
    pub trial: u32,
    /// `e0007`.
    pub study: String,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// Samples, or parts with a sample, the search had seen.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seen_before: u64,
}

/// The file `state.json`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct State {
    /// How long it ran, all in all.
    pub seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ended: Option<Ended>,
    pub extensions: Vec<Extension>,
    pub selections: Vec<Selection>,
    pub finals: Vec<FinalEvaluation>,
    /// What has to be known when the results are read.
    pub notes: Vec<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationStatus {
    /// No trial was made.
    Draft,
    /// Somebody works on it now.
    Running,
    /// It was asked to stop, and what runs is not over yet.
    Stopping,
    /// It can go on.
    Stopped,
    Ended,
}

/// An optimization and where it is.
#[derive(Clone, Debug)]
pub struct Optimization {
    folder: PathBuf,
    record: Record,
}

fn io(what: &str, path: &Path) -> impl FnOnce(std::io::Error) -> DataError {
    let text = format!("cannot {what} `{}`", path.display());
    move |e| DataError::new("io", format!("{text}: {e}"))
}

fn mix(seed: u64, n: u64) -> u64 {
    let mut rng = ov_metrics::statistics::Rng::new(seed ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    // Numbers of JSON are exact up to here.
    rng.next_u64() >> 11
}

/// The workflow of an evaluation and how it is run.
fn workflow_of(evaluation: &StudyDefinition) -> Result<(&String, &WorkflowSetup)> {
    match &evaluation.predictions {
        Predictions::Workflow { path, setup, .. } => Ok((path, setup)),
        Predictions::File { .. } => error(
            "invalid-search",
            "there is nothing to vary in a file of predictions; an optimization needs a workflow",
        ),
    }
}

impl Optimization {
    /// Writes an optimization down without trying anything. `base`: where
    /// the relative path of its workflow begins.
    ///
    /// Refused for samples of a locked partition: what is chosen by them is
    /// not evaluated by them.
    pub fn create(
        dataset: &Dataset,
        mut definition: Definition,
        base: &Path,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        definition.check()?;
        let registry = dataset.registry();
        if let Predictions::Workflow { path, .. } = &mut definition.evaluation.predictions {
            *path = relative_path(&base.join(&*path), dataset.root());
        }
        let version = dataset.record(&definition.evaluation.version)?;
        let snapshot = dataset.version(&definition.evaluation.version)?;
        let used = snapshot.may_use(&definition.evaluation.query, Purpose::Tuning, watch)?;
        if used.samples == 0 {
            return error("no-samples", "no sample of the version fits the query");
        }
        let (path, setup) = workflow_of(&definition.evaluation)?;
        let file = dataset.root().join(path);
        let source = WorkflowSource::load(&file)?;
        let space = Space::new(&definition, &source, setup, registry)?;
        let strategies = registry.search_strategies();
        let (strategy, parameters) = strategies.check(
            &definition.search.strategy,
            space.axes(),
            &definition.search.parameters,
        )?;
        let mut warnings = used.warnings;
        if definition.objectives.len() > 1 && !strategy.several_objectives {
            warnings.push(format!(
                "`{}` looks at the first objective; the others count where it is equal. Every \
                 trial still has all of them.",
                strategy.id
            ));
        }
        let baseline = space.start().is_some();
        let resources = if baseline {
            PreparedWorkflow::new(&source, setup, registry, host)?.resources
        } else {
            warnings.push(
                "A parameter has no value in the workflow: there is no first trial with the \
                 settings there are to compare with."
                    .into(),
            );
            let mut all = vec![source.link.clone()];
            all.extend(source.files(setup, registry));
            all
        };
        definition.search.parameters = parameters;
        let text = read(&file)?;
        let (id, folder) = NUMBERS.take(&dataset.root().join(OPTIMIZATIONS))?;
        replace(&folder.join("workflow.json"), &text)?;
        let made = Self {
            record: Record {
                format: FORMAT.into(),
                format_version: FORMAT_VERSION,
                id,
                created: now(),
                by: by.clone(),
                strategy,
                dataset: version.link(&snapshot.header().name),
                samples: used.samples,
                partitions: used.partitions,
                resources,
                environment: Environment::here(registry),
                baseline,
                warnings,
                definition,
            },
            folder,
        };
        replace(
            &made.folder.join("optimization.json"),
            &pretty(&made.record)?,
        )?;
        Ok(made)
    }

    pub fn open(dataset: &Dataset, id: &str) -> Result<Self> {
        let folder = dataset.root().join(OPTIMIZATIONS).join(id);
        let file = folder.join("optimization.json");
        if !NUMBERS.is(id) || !file.is_file() {
            return error(
                "unknown-optimization",
                format!("there is no optimization `{id}`"),
            );
        }
        let record: Record = read_json(&file)?;
        if record.format != FORMAT || record.format_version > FORMAT_VERSION {
            return error(
                "unsupported-format-version",
                format!(
                    "optimization `{id}` was written by a later OpenVision (version {} of the \
                     format)",
                    record.format_version
                ),
            );
        }
        Ok(Self { folder, record })
    }

    /// Those of a dataset in their order; one that cannot be read is an
    /// error in its place.
    pub fn list(dataset: &Dataset) -> Vec<(String, Result<Self>)> {
        let ids = NUMBERS.ids(&dataset.root().join(OPTIMIZATIONS));
        ids.into_iter()
            .map(|id| {
                let found = Self::open(dataset, &id);
                (id, found)
            })
            .collect()
    }

    pub fn id(&self) -> &str {
        &self.record.id
    }

    pub fn record(&self) -> &Record {
        &self.record
    }

    pub fn definition(&self) -> &Definition {
        &self.record.definition
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn state(&self) -> Result<State> {
        let file = self.folder.join("state.json");
        if file.is_file() {
            read_json(&file)
        } else {
            Ok(State::default())
        }
    }

    fn change(&self, with: impl FnOnce(&mut State)) -> Result<State> {
        let mut state = self.state()?;
        with(&mut state);
        replace(&self.folder.join("state.json"), &pretty(&state)?)?;
        Ok(state)
    }

    pub fn status(&self) -> Result<OptimizationStatus> {
        if Claim::held(&self.folder) {
            return Ok(if self.folder.join("stop").exists() {
                OptimizationStatus::Stopping
            } else {
                OptimizationStatus::Running
            });
        }
        if self.state()?.ended.is_some() {
            return Ok(OptimizationStatus::Ended);
        }
        Ok(if self.folder.join("trials").is_dir() {
            OptimizationStatus::Stopped
        } else {
            OptimizationStatus::Draft
        })
    }

    fn place(&self, number: u32) -> PathBuf {
        self.folder.join("trials").join(format!("{number:04}"))
    }

    /// Every trial in its order.
    pub fn trials(&self) -> Result<Vec<Trial>> {
        let mut all = Vec::new();
        for number in 1..=MOST_TRIALS {
            let file = self.place(number).join("trial.json");
            if !file.is_file() {
                break;
            }
            all.push(read_json(&file)?);
        }
        Ok(all)
    }

    pub fn trial(&self, number: u32) -> Result<Trial> {
        let file = self.place(number).join("trial.json");
        if !file.is_file() {
            return error(
                "unknown-trial",
                format!("optimization `{}` has no trial {number}", self.id()),
            );
        }
        read_json(&file)
    }

    /// The evaluation of a trial: every sample, as of any study.
    pub fn study(&self, number: u32) -> Result<Study> {
        self.trial(number)?;
        let folder = self.place(number);
        if !folder.join("study.json").is_file() {
            return error(
                "trial-not-evaluated",
                format!("trial {number} was not evaluated; its reason says why"),
            );
        }
        Study::open_in(folder)
    }

    fn keep(&self, trial: &Trial) -> Result<()> {
        replace(
            &self.place(trial.number).join("trial.json"),
            &pretty(trial)?,
        )
    }

    /// The space as it was when the optimization was made.
    pub fn space(&self, dataset: &Dataset) -> Result<Space> {
        let source = WorkflowSource::load(&self.folder.join("workflow.json"))?;
        let (_, setup) = workflow_of(&self.definition().evaluation)?;
        Space::new(self.definition(), &source, setup, dataset.registry())
    }

    /// How a trial's workflow is run.
    pub fn setup(&self, space: &Space, trial: &Trial) -> Result<WorkflowSetup> {
        let (_, base) = workflow_of(&self.definition().evaluation)?;
        let mut setup = if trial.baseline {
            base.clone()
        } else {
            space.setup(&trial.settings, base)?
        };
        if self.definition().measures_time() {
            // Others at work would be measured too.
            setup.workers = Some(1);
        }
        Ok(setup)
    }

    fn evaluation(&self, space: &Space, trial: &Trial) -> Result<StudyDefinition> {
        let mut evaluation = self.definition().evaluation.clone();
        if let Predictions::Workflow { setup, .. } = &mut evaluation.predictions {
            *setup = self.setup(space, trial)?;
        }
        evaluation.gates = self.definition().gates();
        evaluation.options.memory |= self.definition().measures_memory();
        Ok(evaluation)
    }

    /// Goes on searching until the budget is used, and keeps every trial.
    /// What was found before a cancellation stays, and the next call
    /// continues.
    pub fn run(
        &self,
        dataset: &mut Dataset,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<State> {
        let claim = Claim::take(&self.folder)?;
        self.unchanged(dataset)?;
        // Refused once a partition is locked; written down for who reads the
        // dataset later.
        let definition = self.definition();
        let snapshot = dataset.version(&definition.evaluation.version)?;
        dataset.record_use(
            &snapshot,
            &definition.evaluation.query,
            Purpose::Tuning,
            &format!("optimization {}", self.id()),
            by,
            // Progress is that of the trials.
            &Watch {
                cancel: watch.cancel,
                progress: &|_, _| {},
            },
        )?;
        let state = self.state()?;
        if let Some(f) = state.finals.iter().find(|f| f.seen_before == 0) {
            let note = format!(
                "The search went on when the results of study {} on other samples were known: \
                 they are no longer independent of it.",
                f.study
            );
            self.change(|s| {
                if !s.notes.contains(&note) {
                    s.notes.push(note);
                }
            })?;
        }
        let budget = Budget::of(definition, &state);
        let host = RunHost {
            // A trial looks; it must not act.
            effects: EffectPolicy::Refuse,
            cache: (!definition.measures_time() && definition.budget.cache_mb > 0)
                .then(|| Arc::new(Cache::new(u64::from(definition.budget.cache_mb) << 20))),
            ..host.clone()
        };
        let begin = Instant::now();
        let used = state.seconds;
        let cancel = CancellationToken::new();
        let over = AtomicBool::new(false);
        let found = std::thread::scope(|scope| {
            scope.spawn(|| claim.watched(&cancel, watch.cancel, &over));
            let found = self.search(dataset, &host, &budget, &cancel, watch, &|| {
                used + begin.elapsed().as_secs_f64()
            });
            over.store(true, Ordering::Relaxed);
            found
        });
        let state = self.change(|s| {
            s.seconds = used + begin.elapsed().as_secs_f64();
            s.ended = found.as_ref().ok().copied();
        })?;
        drop(claim);
        found.map(|_| state)
    }

    /// Refuses to mix trials of different workflows, files or software.
    fn unchanged(&self, dataset: &Dataset) -> Result<()> {
        let mut changed = Vec::new();
        for link in &self.record.resources {
            let Some(path) = &link.path else { continue };
            let found = if link.kind == "workflow" {
                WorkflowSource::load(Path::new(&path_of(self, dataset)))
                    .map(|s| s.link.checksum)
                    .ok()
            } else {
                let folder = path_of(self, dataset);
                let file = folder.parent().unwrap_or(Path::new("")).join(path);
                ov_data::resource_link(&file, path.clone(), dataset.registry())
                    .map(|l| l.checksum)
                    .ok()
            };
            if found.flatten() != link.checksum {
                changed.push(format!("{} `{}`", link.kind, link.name));
            }
        }
        let version = &self.definition().evaluation.version;
        let link = dataset.record(version)?.link(&self.record.dataset.name);
        if link.checksum != self.record.dataset.checksum {
            changed.push(format!("version `{version}`"));
        }
        let here = Environment::here(dataset.registry());
        if here.software != self.record.environment.software {
            changed.push("the software".into());
        }
        if self.definition().measures_time()
            && (&here.processor, here.logical_processors)
                != (
                    &self.record.environment.processor,
                    self.record.environment.logical_processors,
                )
        {
            changed.push("the computer, and time is measured".into());
        }
        if changed.is_empty() {
            return Ok(());
        }
        error(
            "optimization-changed",
            format!(
                "optimization `{}` cannot go on: {} changed since it began, and trials before \
                 and after could not be compared; make a new one",
                self.id(),
                changed.join(", ")
            ),
        )
    }

    fn search(
        &self,
        dataset: &Dataset,
        host: &RunHost,
        budget: &Budget,
        cancel: &CancellationToken,
        watch: &Watch<'_>,
        seconds: &dyn Fn() -> f64,
    ) -> Result<Ended> {
        let definition = self.definition();
        let space = self.space(dataset)?;
        let strategies = dataset.registry().search_strategies();
        let mut trials = self.trials()?;
        let concurrent = definition.budget.concurrent as usize;
        loop {
            let todo: Vec<usize> = (0..trials.len())
                .filter(|i| trials[*i].status == TrialStatus::Pending)
                .collect();
            let done = trials.len() - todo.len();
            (watch.progress)(done as u64, u64::from(budget.trials));
            if cancel.is_cancelled() {
                return error("cancelled", "the search was stopped; it can go on later");
            }
            if !todo.is_empty() {
                self.together(dataset, host, &space, &mut trials, &todo, cancel)?;
                continue;
            }
            if trials.len() >= budget.trials as usize {
                return Ok(Ended::Trials);
            }
            if budget.seconds.is_some_and(|most| seconds() >= most) {
                return Ok(Ended::Time);
            }
            if (definition.budget.patience).is_some_and(|p| idle(&trials, &space) >= p as usize) {
                return Ok(Ended::Patience);
            }
            let next = trials.len() as u32 + 1;
            let mut made = Vec::new();
            if next == 1 && self.record.baseline {
                let Some((settings, point)) = space.start() else {
                    return error("internal", "a setting lost its value");
                };
                made.push((settings, point, true, 0));
            } else {
                let tried: BTreeSet<String> =
                    trials.iter().map(|t| space.key(&t.settings)).collect();
                let observations: Vec<Observation> =
                    trials.iter().map(|t| t.observation(&space)).collect();
                let allowed = |p: &SearchPoint| {
                    let setting = space.setting(p);
                    setting.is_ok_and(|s| !tried.contains(&space.key(&s)))
                };
                let seed = mix(definition.search.seed, u64::from(next));
                let left = budget.trials as usize - trials.len();
                let points = strategies.propose(
                    &definition.search.strategy,
                    &SearchState {
                        axes: space.axes(),
                        objectives: definition.objectives.len(),
                        observations: &observations,
                        seed,
                        count: concurrent.min(left),
                        budget: u64::from(budget.trials),
                        allowed: &allowed,
                    },
                    &definition.search.parameters,
                )?;
                let mut batch = BTreeSet::new();
                for point in points {
                    let setting = space.setting(&point);
                    let Ok(setting) = setting else { continue };
                    // They may differ only in what does not matter.
                    if batch.insert(space.key(&setting)) {
                        made.push((setting, point, false, seed));
                    }
                }
            }
            if made.is_empty() {
                return Ok(Ended::Exhausted);
            }
            for (i, (settings, point, baseline, seed)) in made.into_iter().enumerate() {
                let trial = Trial {
                    number: next + i as u32,
                    created: now(),
                    baseline,
                    settings,
                    point,
                    seed,
                    status: TrialStatus::Pending,
                    reason: None,
                    objectives: Vec::new(),
                    requirements: Vec::new(),
                    violation: 0.0,
                    seconds: 0.0,
                    ended: None,
                };
                let folder = self.place(trial.number);
                std::fs::create_dir_all(&folder).map_err(io("make", &folder))?;
                self.keep(&trial)?;
                trials.push(trial);
            }
        }
    }

    /// Runs some trials at the same time.
    fn together(
        &self,
        dataset: &Dataset,
        host: &RunHost,
        space: &Space,
        trials: &mut [Trial],
        todo: &[usize],
        cancel: &CancellationToken,
    ) -> Result<()> {
        let next = AtomicU64::new(0);
        let results = Mutex::new(Vec::new());
        let work = || {
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed) as usize;
                let Some(i) = todo.get(at) else { return };
                let mut trial = trials[*i].clone();
                let found = self
                    .attempt(dataset, host, space, &mut trial, cancel)
                    .and_then(|()| self.keep(&trial))
                    .map(|()| trial);
                let mut all = results.lock().unwrap_or_else(PoisonError::into_inner);
                all.push((*i, found));
            }
        };
        let threads = (self.definition().budget.concurrent as usize).min(todo.len());
        std::thread::scope(|scope| {
            for _ in 1..threads {
                scope.spawn(work);
            }
            work();
        });
        let results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
        let mut first = None;
        for (i, found) in results {
            match found {
                Ok(trial) => trials[i] = trial,
                Err(e) => first = first.or(Some(e)),
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// Evaluates one trial. An error means that the search cannot go on;
    /// that of a trial is part of the trial.
    fn attempt(
        &self,
        dataset: &Dataset,
        host: &RunHost,
        space: &Space,
        trial: &mut Trial,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let begin = Instant::now();
        let limit = self.definition().budget.trial_seconds;
        let limit = limit.map(|s| Duration::from_secs_f64((s - trial.seconds).max(0.0)));
        let own = CancellationToken::new();
        let (over, late) = (AtomicBool::new(false), AtomicBool::new(false));
        let found = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    if limit.is_some_and(|l| begin.elapsed() >= l) {
                        late.store(true, Ordering::Relaxed);
                        own.cancel();
                    }
                    if cancel.is_cancelled() {
                        own.cancel();
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let watch = Watch {
                cancel: &own,
                progress: &|_, _| {},
            };
            let found = self.evaluate(dataset, host, space, trial, &watch);
            over.store(true, Ordering::Relaxed);
            found
        });
        trial.seconds += begin.elapsed().as_secs_f64();
        let settled = match found {
            Ok(()) => TrialStatus::Completed,
            Err((_, e)) if e.code == "cancelled" => {
                if !late.load(Ordering::Relaxed) {
                    // It goes on with the search.
                    self.keep(trial)?;
                    return Err(e);
                }
                trial.reason = Some(Reason {
                    code: "timed-out".into(),
                    message: "it took longer than one trial may".into(),
                });
                TrialStatus::TimedOut
            }
            Err((_, e))
                if matches!(
                    e.code.as_str(),
                    "io" | "study-changed"
                        | "optimization-changed"
                        | "objective-without-aim"
                        | "internal"
                ) =>
            {
                return Err(e);
            }
            Err((begun, e)) => {
                trial.reason = Some(e.into());
                if begun {
                    TrialStatus::Failed
                } else {
                    TrialStatus::Rejected
                }
            }
        };
        trial.status = settled;
        trial.ended = Some(now());
        Ok(())
    }

    /// The error comes with whether anything had been run.
    fn evaluate(
        &self,
        dataset: &Dataset,
        host: &RunHost,
        space: &Space,
        trial: &mut Trial,
        watch: &Watch<'_>,
    ) -> std::result::Result<(), (bool, DataError)> {
        let folder = self.place(trial.number);
        let study = if folder.join("study.json").is_file() {
            Study::open_in(folder)
        } else {
            self.evaluation(space, trial).and_then(|definition| {
                Study::create_in(
                    &folder,
                    &format!("{}-{:04}", self.id(), trial.number),
                    dataset,
                    definition,
                    dataset.root(),
                    host,
                    &self.record.by,
                    watch,
                )
            })
        };
        let mut study = study.map_err(|e| (false, e))?;
        // Somebody may save the workflow while the search runs.
        let began = self.record.resources.first().map(|l| &l.checksum);
        if study.record().resources.first().map(|l| &l.checksum) != began {
            let _ = std::fs::remove_file(study.folder().join("study.json"));
            let why = "the workflow file changed while the search ran; undo the change and go on, \
                       or make a new optimization";
            return Err((false, DataError::new("optimization-changed", why)));
        }
        let summary = study.run(dataset, host, watch).map_err(|e| (true, e))?;
        // Every other trial would have the same to say.
        if let Some(o) = (self.definition().objectives.iter()).find(|o| o.without_aim(&summary)) {
            let why = format!(
                "more or less `{}` is neither better nor worse by itself: say the aim of this \
                 objective (`lowest`, `highest` or near a number) in a new optimization",
                o.metric
            );
            return Err((true, DataError::new("objective-without-aim", why)));
        }
        trial.objectives = (self.definition().objectives.iter())
            .map(|o| o.achieved(&summary))
            .collect();
        trial.violation = violation(&summary);
        trial.requirements = summary.gates;
        if let Some(o) = trial.objectives.iter().find(|o| o.loss.is_none()) {
            trial.reason = Some(Reason {
                code: "objective-undefined".into(),
                message: format!(
                    "`{}`: {}",
                    o.metric,
                    o.undefined.as_deref().unwrap_or("no number")
                ),
            });
        }
        Ok(())
    }

    /// Asks whoever runs it to stop. It may take until the end of a node.
    pub fn stop(&self) -> Result<OptimizationStatus> {
        if Claim::held(&self.folder) {
            let file = self.folder.join("stop");
            std::fs::write(&file, b"").map_err(io("write", &file))?;
        }
        self.status()
    }

    /// Gives it more budget. The definition stays; what was added is said.
    pub fn extend(&self, trials: u32, seconds: f64, by: &Author) -> Result<State> {
        let budget = Budget::of(self.definition(), &self.state()?);
        if trials == 0 && seconds == 0.0 {
            return error("invalid-option", "say how many trials or seconds more");
        }
        if !(seconds.is_finite() && seconds >= 0.0)
            || budget.trials.saturating_add(trials) > MOST_TRIALS
        {
            return error(
                "invalid-option",
                format!("an optimization has at most {MOST_TRIALS} trials, and time only grows"),
            );
        }
        let _claim = Claim::take(&self.folder)?;
        self.change(|s| {
            s.ended = None;
            s.extensions.push(Extension {
                at: now(),
                by: by.clone(),
                trials,
                seconds,
            });
        })
    }

    /// Writes down that somebody chose a trial, and gives the change of the
    /// workflow that it is. The workflow is not changed.
    pub fn select(
        &self,
        dataset: &Dataset,
        number: u32,
        reason: &str,
        by: &Author,
    ) -> Result<(Selection, Patch)> {
        let trial = self.trial(number)?;
        if trial.status != TrialStatus::Completed {
            return error(
                "trial-not-evaluated",
                format!("trial {number} is {}", trial.status.name()),
            );
        }
        if reason.trim().is_empty() {
            return error("invalid-option", "say why this trial is chosen");
        }
        let mut warnings = Vec::new();
        for r in &trial.requirements {
            if r.verdict != ov_eval::Verdict::Pass {
                warnings.push(format!(
                    "It does not meet a requirement: `{}` {} ({}).",
                    r.gate.metric,
                    r.gate.limits(),
                    r.reason
                ));
            }
        }
        let completed = (self.trials()?.iter())
            .filter(|t| t.status == TrialStatus::Completed)
            .count();
        if completed > 1 {
            warnings.push(format!(
                "It was chosen among {completed} evaluated on the same {} samples: its numbers \
                 there are better than what to expect of it. Evaluate it on samples the search \
                 did not see.",
                self.record.samples
            ));
        }
        let state = self.state()?;
        for f in &state.finals {
            if f.trial != number {
                warnings.push(format!(
                    "The results of study {} of trial {} were known when this one was chosen.",
                    f.study, f.trial
                ));
            }
        }
        let patch = self.patch(dataset, &trial)?;
        let selection = Selection {
            at: now(),
            by: by.clone(),
            trial: number,
            reason: reason.trim().to_owned(),
            warnings,
        };
        self.change(|s| s.selections.push(selection.clone()))?;
        Ok((selection, patch))
    }

    /// The change of the workflow a trial is.
    pub fn patch(&self, dataset: &Dataset, trial: &Trial) -> Result<Patch> {
        let space = self.space(dataset)?;
        let source = WorkflowSource::load(&self.folder.join("workflow.json"))?;
        let settings = if trial.baseline {
            Setting::new()
        } else {
            trial.settings.clone()
        };
        space.patch(
            &settings,
            &source.workflow,
            format!(
                "Trial {} of optimization {} on dataset `{}`",
                trial.number,
                self.id(),
                dataset.id()
            ),
        )
    }

    /// Writes down a study of a chosen trial on other samples: those kept
    /// for the final test. It is the caller's to run.
    #[allow(clippy::too_many_arguments)]
    pub fn final_study(
        &self,
        dataset: &Dataset,
        number: u32,
        query: Query,
        version: Option<String>,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Study> {
        let trial = self.trial(number)?;
        let state = self.state()?;
        if !trial.baseline && !state.selections.iter().any(|s| s.trial == number) {
            return error(
                "trial-not-chosen",
                format!(
                    "trial {number} was not chosen: choose it with a reason first. Evaluating \
                     many trials on the samples of the final test would be searching with them"
                ),
            );
        }
        let space = self.space(dataset)?;
        let mut definition = self.evaluation(&space, &trial)?;
        definition.name = format!("{}, trial {number}", self.definition().name);
        definition.objective = format!(
            "Final evaluation of trial {number} of optimization {}.",
            self.id()
        );
        let searched = definition.query.clone();
        let (before, after) = (
            definition.version.clone(),
            version.unwrap_or_else(|| definition.version.clone()),
        );
        definition.version.clone_from(&after);
        definition.query = query;
        // Every sample, and every part a sample is of.
        let marks = |version: &str, query: &Query| -> Result<Vec<(String, Option<String>)>> {
            let snapshot = dataset.version(version)?;
            let mut all = Vec::new();
            for id in snapshot.select(query, watch)? {
                let group = snapshot.get(&id)?.group.clone();
                all.push((id.to_string(), group));
            }
            Ok(all)
        };
        let known = marks(&before, &searched)?;
        let ids: BTreeSet<&String> = known.iter().map(|(id, _)| id).collect();
        let groups: BTreeSet<&String> = known.iter().filter_map(|(_, g)| g.as_ref()).collect();
        let seen_before = marks(&after, &definition.query)?
            .iter()
            .filter(|(id, g)| ids.contains(id) || g.as_ref().is_some_and(|g| groups.contains(g)))
            .count() as u64;
        let root = dataset.root().to_path_buf();
        let study = Study::create(dataset, definition, &root, host, by, watch)?;
        self.change(|s| {
            s.finals.push(FinalEvaluation {
                at: now(),
                by: by.clone(),
                trial: number,
                study: study.record().id.clone(),
                partitions: study.record().partitions.clone(),
                seen_before,
            });
            if seen_before > 0 {
                s.notes.push(format!(
                    "{seen_before} of the {} samples of study {} were seen by the search, or \
                     show a part it saw: its results are no independent evaluation.",
                    study.record().samples,
                    study.record().id
                ));
            }
        })?;
        Ok(study)
    }

    /// Deletes it with every trial.
    pub fn delete(self) -> Result<()> {
        let claim = Claim::take(&self.folder)?;
        drop(claim);
        std::fs::remove_dir_all(&self.folder).map_err(io("delete", &self.folder))
    }
}

fn path_of(o: &Optimization, dataset: &Dataset) -> PathBuf {
    match &o.definition().evaluation.predictions {
        Predictions::Workflow { path, .. } | Predictions::File { path } => {
            dataset.root().join(path)
        }
    }
}

/// How many of the last trials gave nothing better than those before.
fn idle(trials: &[Trial], space: &Space) -> usize {
    let mut front: Vec<Observation> = Vec::new();
    let mut since = 0;
    for trial in trials {
        let o = trial.observation(space);
        let same = |f: &Observation| f.losses == o.losses && f.violation == o.violation;
        let gain = o.losses.is_some() && !front.iter().any(|f| same(f) || better(f, &o));
        if gain {
            front.retain(|f| !better(&o, f));
            front.push(o);
            since = 0;
        } else {
            since += 1;
        }
    }
    since
}

/// The budget with what was added.
struct Budget {
    trials: u32,
    seconds: Option<f64>,
}

impl Budget {
    fn of(definition: &Definition, state: &State) -> Self {
        let more: u32 = state.extensions.iter().map(|e| e.trials).sum();
        let longer: f64 = state.extensions.iter().map(|e| e.seconds).sum();
        Self {
            trials: definition.budget.trials.saturating_add(more),
            seconds: definition.budget.seconds.map(|s| s + longer),
        }
    }
}

/// The right to work on an optimization: one program at a time. A program
/// that ended without giving it back loses it after a while.
struct Claim {
    folder: PathBuf,
}

impl Claim {
    fn file(folder: &Path) -> PathBuf {
        folder.join("running")
    }

    fn held(folder: &Path) -> bool {
        std::fs::metadata(Self::file(folder))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().map_or(true, |e| e < ALIVE))
    }

    fn take(folder: &Path) -> Result<Self> {
        let file = Self::file(folder);
        if !Self::held(folder) {
            let _ = std::fs::remove_file(&file);
        }
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file);
        match made {
            Ok(_) => {
                let _ = std::fs::remove_file(folder.join("stop"));
                let claim = Self {
                    folder: folder.to_path_buf(),
                };
                claim.beat();
                Ok(claim)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => error(
                "optimization-busy",
                "somebody works on this optimization; stop it or wait",
            ),
            Err(e) => Err(io("write", &file)(e)),
        }
    }

    fn beat(&self) {
        let text = std::process::id().to_string();
        let _ = std::fs::write(Self::file(&self.folder), text);
    }

    /// Says that the work goes on, and passes on that it should not.
    fn watched(&self, cancel: &CancellationToken, outer: &CancellationToken, over: &AtomicBool) {
        let mut last = Instant::now();
        while !over.load(Ordering::Relaxed) {
            if outer.is_cancelled() || self.folder.join("stop").exists() {
                cancel.cancel();
            }
            if last.elapsed() > BEAT {
                self.beat();
                last = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(Self::file(&self.folder));
        let _ = std::fs::remove_file(self.folder.join("stop"));
    }
}
