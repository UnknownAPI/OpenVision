//! Training experiments (ADR 0071): what was asked, what it ran with and
//! what came of it, in `experiments/t0001` of a dataset. A definition never
//! changes after its experiment was made; another try is another
//! experiment.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ov_core::data::{DataError, Parameters};
use ov_core::training::{
    Architecture, Checkpoint, ChosenInitialization, MetricValues, TrainingBackend,
    TrainingBackends, TrainingBudget, TrainingCheck, TrainingEnvironment, TrainingEvent,
    TrainingHost, TrainingJob, TrainingOutcome, TrainingTask, WeightsFile, contained,
};
use ov_data::{
    Author, DataChoice, Dataset, Numbered, Result, TrainingContract, Watch, digest, error, now,
    pretty, read, read_json, replace,
};
use serde::{Deserialize, Serialize};

use crate::prepare::{Fit, Picture, Plan, Prepared, prepare, remove};

/// The folder of a dataset with its experiments.
pub const EXPERIMENTS: &str = "experiments";
const PREPARED: &str = "prepared";
const FORMAT: &str = "openvision.training-experiment";
const FORMAT_VERSION: u32 = 1;
/// Somebody who works on an experiment says so more often than this.
const ALIVE: Duration = Duration::from_secs(60);
/// How often whoever works on an experiment says so at least.
const BEAT: Duration = Duration::from_secs(5);
/// How long a training must seem gone before another one takes its turn: a
/// computer that was asleep wakes both.
const SURE: Duration = Duration::from_secs(2);
/// What is kept of the log and of the events.
const MOST_LOG: u64 = 4 << 20;
const MOST_EVENTS: u64 = 64 << 20;

/// The weights a training begins with.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// `random`, or one the architecture knows.
    pub id: String,
    /// The file with the weights: a model file, or the model resource it
    /// belongs to. Nothing is downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub file: Option<String>,
}

/// A checkpoint of another experiment to go on from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resume {
    pub experiment: String,
    /// The last one when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checkpoint: Option<String>,
}

/// What somebody wants to try. Whatever is left out is as usual for the
/// architecture, and written down when the experiment is made.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub description: String,
    /// A training backend: `openvision.torch`.
    pub backend: String,
    pub architecture: String,
    pub data: DataChoice,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Picture>", optional))]
    pub picture: Picture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub initialization: Option<Start>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ov_core::data::FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    #[serde(default = "one")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub seed: u64,
    /// `cpu`, `cuda:0` …; never replaced by another one. `cpu` when left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub precision: Option<String>,
    /// The metric that chooses the best checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub select: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<TrainingBudget>", optional))]
    pub budget: TrainingBudget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub resume: Option<Resume>,
}

fn one() -> u64 {
    1
}

/// Where an experiment comes from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Origin {
    /// The experiment it was copied from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub experiment: Option<String>,
    /// What differs from it, as paths in the definition.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub changed: Vec<String>,
    /// The sweep it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sweep: Option<String>,
}

/// The file `experiment.json`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub format: String,
    pub format_version: u32,
    /// `t0001`, counted per dataset.
    pub id: String,
    pub created: String,
    pub by: Author,
    /// Complete: every parameter has its value.
    pub definition: Definition,
    #[serde(default)]
    pub origin: Origin,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing has run yet.
    #[default]
    Draft,
    /// Another training of the dataset runs first.
    Queued,
    /// The definition, the data and the environment are looked at.
    Validating,
    Preparing,
    Running,
    Cancelling,
    Cancelled,
    Failed,
    Completed,
    Exporting,
    /// Completed, and a model was made of it.
    Exported,
    /// The program that worked on it is gone.
    Interrupted,
}

impl Status {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Validating
                | Self::Preparing
                | Self::Running
                | Self::Cancelling
                | Self::Exporting
        )
    }

    pub fn trained(self) -> bool {
        matches!(self, Self::Completed | Self::Exporting | Self::Exported)
    }
}

/// Where the work is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub stage: String,
    #[serde(default)]
    pub epoch: Option<u32>,
    #[serde(default)]
    pub epochs: Option<u32>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub done: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub of: u64,
    /// An estimate from the time the last epochs took; `None` until one has
    /// ended.
    #[serde(default)]
    pub remaining_seconds: Option<f64>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub code: String,
    pub message: String,
    /// The state it happened in.
    pub during: Status,
}

/// What the training really ran with.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effective {
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub parameters: Parameters,
    pub device: String,
    pub precision: String,
    pub environment: TrainingEnvironment,
}

/// The data it was trained with; the whole contract is in `contract.json`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataUsed {
    /// SHA-256 over the checksums of every prepared file.
    pub checksum: String,
    /// From the folder of the experiments.
    pub folder: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub training: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub validation: u64,
    /// How often every class is learned from.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub classes: BTreeMap<String, u64>,
    /// Pictures of another experiment were used again.
    pub reused: bool,
    pub warnings: Vec<String>,
}

/// The file `samples.json`: which samples a training used, by their ids.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Samples {
    pub training: BTreeSet<String>,
    pub validation: BTreeSet<String>,
}

/// The file `state.json`: everything that changes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub status: Status,
    /// When whoever works on it last said so, in seconds since 1970.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub beat: u64,
    /// The process that works on it.
    pub process: u32,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub seconds: f64,
    pub progress: Option<Progress>,
    pub data: Option<DataUsed>,
    pub check: Option<TrainingCheck>,
    pub initialization: Option<ChosenInitialization>,
    pub effective: Option<Effective>,
    pub outcome: Option<TrainingOutcome>,
    pub checkpoints: Vec<Checkpoint>,
    /// The last numbers of each part.
    #[cfg_attr(
        feature = "ts",
        ts(type = "Record<string, Record<string, number | null>>")
    )]
    pub metrics: BTreeMap<String, MetricValues>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub peak_memory_mb: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub gpu_memory_mb: Option<u64>,
    pub failure: Option<Failure>,
    /// Lines of the log with the level `warning` or `error`.
    pub problems: u32,
}

fn seconds_now() -> u64 {
    (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |d| d.as_secs())
}

impl State {
    /// As it is for a reader: an experiment nobody works on any more was
    /// interrupted.
    fn seen(mut self) -> Self {
        let silent = seconds_now().saturating_sub(self.beat) > ALIVE.as_secs();
        if self.status.active() && silent {
            self.failure = Some(Failure {
                code: "interrupted".into(),
                message: "the program that worked on it ended before it was done".into(),
                during: self.status,
            });
            self.status = if self.outcome.is_some() {
                Status::Completed
            } else {
                Status::Interrupted
            };
        }
        self
    }
}

/// An experiment and where it is.
#[derive(Clone, Debug)]
pub struct Trial {
    folder: PathBuf,
    pub experiment: Experiment,
}

fn io(what: &str, path: &Path) -> impl FnOnce(std::io::Error) -> DataError {
    let text = format!("cannot {what} `{}`", path.display());
    move |e| DataError::new("io", format!("{text}: {e}"))
}

pub(crate) fn store(dataset: &Dataset) -> PathBuf {
    dataset.root().join(EXPERIMENTS)
}

const TRIALS: Numbered = Numbered {
    letter: 't',
    extension: "",
};

/// An architecture of a backend, by its id.
pub(crate) fn architecture(
    backends: &TrainingBackends,
    backend: &str,
    id: &str,
) -> Result<(Arc<dyn TrainingBackend>, Architecture)> {
    let found = backends.get(backend)?.clone();
    let all = contained(backend, || found.architectures())?;
    let known: Vec<String> = all.iter().map(|a| a.id.clone()).collect();
    match all.into_iter().find(|a| a.id == id) {
        Some(a) => Ok((found, a)),
        None => error(
            "unknown-architecture",
            format!(
                "`{backend}` has no architecture `{id}`; it has {}",
                known.join(", ")
            ),
        ),
    }
}

/// The weights of a start, and what a reader of text knows with them.
fn weights(
    base: &Path,
    start: &Start,
    architecture: &Architecture,
) -> Result<(ChosenInitialization, Vec<String>)> {
    let Some(known) = architecture.initialization(&start.id) else {
        let ids: Vec<&str> = (architecture.initializations.iter())
            .map(|i| i.id.as_str())
            .collect();
        return error(
            "unknown-initialization",
            format!(
                "`{}` does not begin with `{}`, but with {}",
                architecture.id,
                start.id,
                ids.join(", ")
            ),
        );
    };
    let Some(file) = &start.file else {
        if known.is_random() {
            return Ok((
                ChosenInitialization {
                    id: start.id.clone(),
                    weights: None,
                },
                Vec::new(),
            ));
        }
        return error(
            "missing-weights",
            format!(
                "`{}` needs its file: OpenVision downloads none. It is from {} ({})",
                start.id, known.source, known.licence
            ),
        );
    };
    if known.is_random() {
        return error("invalid-parameter", "random weights have no file");
    }
    let mut path = base.join(file);
    let mut characters = Vec::new();
    if file.ends_with(ov_ai::resource::SUFFIX) {
        let about: serde_json::Value = read_json(&path)?;
        let artifact = about["artifact"]["file"].as_str().unwrap_or_default();
        if known.characters.is_some() {
            let labels = about["labels"].as_array().into_iter().flatten();
            characters = labels
                .filter_map(|l| l.as_str().map(String::from))
                .collect();
            // A character the decoder adds at the end is an answer, too.
            if let Some(last) = about["postprocessing"]["parameters"]["trailing"]
                .as_str()
                .filter(|t| !t.is_empty())
            {
                characters.push(last.to_owned());
            }
        }
        if !crate::remote::sound(artifact) {
            return error(
                "invalid-resource",
                format!("`{file}` names a model file outside its folder"),
            );
        }
        path = path.with_file_name(artifact);
    }
    if known.characters.is_some() && characters.is_empty() {
        return error(
            "missing-characters",
            format!(
                "`{}` is used with its characters: name its model resource (`*{}`), which lists \
                 them as labels",
                start.id,
                ov_ai::resource::SUFFIX
            ),
        );
    }
    let sha256 = digest(&read(&path)?);
    let path = std::path::absolute(&path).unwrap_or(path);
    let weights = WeightsFile {
        file: path.to_string_lossy().into_owned(),
        sha256: Some(sha256),
    };
    Ok((
        ChosenInitialization {
            id: start.id.clone(),
            weights: Some(weights),
        },
        characters,
    ))
}

impl Definition {
    fn task(&self) -> TrainingTask {
        self.data.task
    }

    /// Fills in what was left out and refuses what cannot be.
    pub(crate) fn complete(mut self, a: &Architecture) -> Result<Self> {
        let refused = |m: String| error("invalid-parameter", m);
        if self.name.trim().is_empty() {
            return refused("an experiment has a name".into());
        }
        if !a.tasks.contains(&self.task()) {
            let tasks: Vec<&str> = a.tasks.iter().map(|t| t.name()).collect();
            return error(
                "wrong-task",
                format!(
                    "`{}` learns {}, not {}",
                    a.id,
                    tasks.join(", "),
                    self.task().name()
                ),
            );
        }
        self.parameters = a.complete(&self.parameters)?;
        let start = self.initialization.get_or_insert_with(|| Start {
            id: (a.initializations.first()).map_or_else(|| "random".into(), |i| i.id.clone()),
            file: None,
        });
        if let Some(file) = &mut start.file {
            let path = std::path::absolute(&*file).map_err(io("find", Path::new(&*file)))?;
            *file = path.to_string_lossy().replace('\\', "/");
        }
        let device = self.device.get_or_insert_with(|| "cpu".into());
        if device.is_empty() {
            return refused("a device has a name".into());
        }
        let precision = self.precision.get_or_insert_with(|| "fp32".into());
        if !a.precisions.contains(precision) {
            return error(
                "unsupported-precision",
                format!(
                    "`{}` is trained with {}, not {precision}",
                    a.id,
                    a.precisions.join(", ")
                ),
            );
        }
        let known = |m: &String| a.metrics.iter().any(|k| &k.id == m) || (a.learns && m == "loss");
        if let Some(m) = self.select.as_ref().filter(|m| !known(m)) {
            return refused(format!("`{}` has no metric `{m}`", a.id));
        }
        let p = &mut self.picture;
        let width = *p.width.get_or_insert(a.size.width);
        let height = *p.height.get_or_insert(a.size.height);
        let text = self.data.task == TrainingTask::Text;
        let fit = *p.fit.get_or_insert(if a.size.fixed {
            Fit::Letterbox
        } else {
            Fit::Height
        });
        if (fit == Fit::Height) != text {
            return refused("pictures keep their width for lines of text, and only then".into());
        }
        let multiple = a.size.multiple.max(1);
        let whole = height % multiple == 0 && (fit == Fit::Height || width % multiple == 0);
        if !(8..=4096).contains(&width) || !(8..=4096).contains(&height) || !whole {
            return error(
                "invalid-size",
                format!(
                    "width and height are multiples of {multiple} from 8 to 4096, not {width} × \
                     {height}"
                ),
            );
        }
        Ok(self)
    }

    /// How the data is prepared, and the weights it begins with.
    fn plan(&self, base: &Path, a: &Architecture) -> Result<(Plan, ChosenInitialization)> {
        let incomplete = || DataError::new("internal", "the definition is not complete");
        let start = self.initialization.as_ref().ok_or_else(incomplete)?;
        let (weights, characters) = weights(base, start, a)?;
        let known = a.initialization(&start.id).ok_or_else(incomplete)?;
        let p = &self.picture;
        let (width, height) = p.width.zip(p.height).ok_or_else(incomplete)?;
        let plan = Plan {
            choice: self.data.clone(),
            size: [width, height],
            fit: p.fit.ok_or_else(incomplete)?,
            image: p.image.clone(),
            normalization: known.normalization.clone(),
            characters,
        };
        Ok((plan, weights))
    }
}

/// What a look at a definition found, without training anything.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Review {
    /// With everything that was left out.
    pub definition: Definition,
    pub data: TrainingContract,
    /// What the training would do, as the backend says; `None` when it was
    /// not asked.
    pub check: Option<TrainingCheck>,
    pub environment: Option<TrainingEnvironment>,
    pub warnings: Vec<String>,
    /// About what the prepared pictures take on the disk.
    pub pictures_mb: f64,
}

/// What speaks against the data, beyond what the choice says itself.
fn weak_spots(contract: &TrainingContract, learns: bool) -> Vec<String> {
    let mut notes = contract.warnings.clone();
    let counts = &contract.training.classes;
    for c in &contract.classes {
        let n = counts.get(&c.id).copied().unwrap_or(0);
        if learns && n == 0 {
            notes.push(format!("no training sample shows `{}`", c.id));
        } else if learns && n < 10 {
            notes.push(format!(
                "`{}` is shown {n} times only: what is learned about it is not reliable",
                c.id
            ));
        }
    }
    if contract.training.weak > 0 {
        notes.push(format!(
            "{} labels were accepted by nobody and count as weak labels",
            contract.training.weak
        ));
    }
    notes
}

impl Trial {
    /// Looks at a definition: the architecture, the data, and with
    /// `thorough` the prepared pictures and the backend, too.
    pub fn review(
        dataset: &Dataset,
        definition: Definition,
        backends: &TrainingBackends,
        thorough: bool,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Review> {
        let (backend, a) = architecture(backends, &definition.backend, &definition.architecture)?;
        let definition = definition.complete(&a)?;
        let (plan, initialization) = definition.plan(dataset.root(), &a)?;
        let pixels = f64::from(plan.size[0]) * f64::from(plan.size[1]) * 3.0;
        let (contract, check, environment) = if thorough {
            let environment = contained(&definition.backend, || backend.environment())?;
            let (prepared, _) = prepare(dataset, &plan, &store(dataset).join(PREPARED), by, watch)?;
            let weights = initialization.weights.as_ref();
            crate::transfer::check(dataset, &*backend, &prepared, weights)?;
            let out = store(dataset).join(PREPARED).join("check");
            let job = definition.job(&a, &prepared, &out, initialization, None)?;
            let host = Quiet(watch);
            let check = contained(&definition.backend, || {
                backend.check(&job, &prepared, &host)
            })?;
            (prepared.contract, Some(check), Some(environment))
        } else {
            let data = dataset.select_training(&plan.choice, by, watch)?;
            (data.contract, None, None)
        };
        let of = |p: &ov_data::TrainingPart| p.samples + p.variations;
        let pictures = of(&contract.training) + contract.validation.as_ref().map_or(0, of);
        let mut warnings = weak_spots(&contract, a.learns);
        if let Some(c) = &check {
            warnings.extend(c.warnings.iter().map(|w| w.message.clone()));
        }
        Ok(Review {
            definition,
            warnings,
            data: contract,
            check,
            environment,
            // A photograph as PNG needs about 0.6 of its pixels.
            pictures_mb: pictures as f64 * pixels * 0.6 / 1e6,
        })
    }

    /// Writes an experiment down; nothing runs yet.
    pub fn create(
        dataset: &Dataset,
        definition: Definition,
        origin: Origin,
        backends: &TrainingBackends,
        by: &Author,
    ) -> Result<Self> {
        let (_, a) = architecture(backends, &definition.backend, &definition.architecture)?;
        let definition = definition.complete(&a)?;
        dataset.record(&definition.data.version)?;
        if let Some(r) = &definition.resume {
            Self::open(dataset, &r.experiment)?;
        }
        let (id, folder) = TRIALS.take(&store(dataset))?;
        let experiment = Experiment {
            format: FORMAT.into(),
            format_version: FORMAT_VERSION,
            id,
            created: now(),
            by: by.clone(),
            definition,
            origin,
        };
        replace(&folder.join("experiment.json"), &pretty(&experiment)?)?;
        let trial = Self { folder, experiment };
        trial.save(&State::default())?;
        Ok(trial)
    }

    /// Writes the file again, before anybody has used it.
    pub(crate) fn rewrite(&self) -> Result<()> {
        replace(
            &self.folder.join("experiment.json"),
            &pretty(&self.experiment)?,
        )
    }

    pub fn open(dataset: &Dataset, id: &str) -> Result<Self> {
        let folder = store(dataset).join(id);
        let file = folder.join("experiment.json");
        if !TRIALS.is(id) || !file.is_file() {
            return error(
                "unknown-experiment",
                format!("there is no experiment `{id}`"),
            );
        }
        let experiment: Experiment = read_json(&file)?;
        if experiment.format != FORMAT || experiment.format_version > FORMAT_VERSION {
            return error(
                "unsupported-format-version",
                format!("experiment `{id}` was written by a later OpenVision"),
            );
        }
        Ok(Self { folder, experiment })
    }

    /// The experiments of a dataset in their order; one that cannot be read
    /// is left out.
    pub fn list(dataset: &Dataset) -> Vec<Self> {
        (TRIALS.ids(&store(dataset)).iter())
            .filter_map(|id| Self::open(dataset, id).ok())
            .collect()
    }

    pub fn id(&self) -> &str {
        &self.experiment.id
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn definition(&self) -> &Definition {
        &self.experiment.definition
    }

    pub fn state(&self) -> Result<State> {
        // Replaced while it is read on Windows: the next try finds it.
        let file = self.folder.join("state.json");
        let mut last = None;
        for _ in 0..20 {
            match read_json::<State>(&file) {
                Ok(state) => return Ok(state.seen()),
                Err(e) => last = Some(e),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(last.unwrap_or_else(|| DataError::new("internal", "no state")))
    }

    pub(crate) fn save(&self, state: &State) -> Result<()> {
        let bytes = pretty(state)?;
        let file = self.folder.join("state.json");
        // Somebody may be reading it.
        for _ in 0..20 {
            if replace(&file, &bytes).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        replace(&file, &bytes)
    }

    pub fn contract(&self) -> Result<TrainingContract> {
        read_json(&self.folder.join("contract.json"))
    }

    /// The samples it learned from, and those that chose its best checkpoint.
    pub fn samples(&self) -> Result<Samples> {
        read_json(&self.folder.join("samples.json"))
    }

    fn marker(&self) -> PathBuf {
        self.folder.join("cancel")
    }

    /// Asks whoever works on it to stop: this process or another one.
    pub fn cancel(&self) -> Result<State> {
        let state = self.state()?;
        if state.status.active() {
            replace(&self.marker(), b"")?;
        } else if state.status == Status::Draft {
            return error("not-running", "it has not begun");
        }
        Ok(state)
    }

    /// Deletes a checkpoint that was not chosen.
    pub fn delete_checkpoint(&self, file: &str) -> Result<State> {
        let mut state = self.state()?;
        if state.status.active() {
            return error("experiment-busy", "the experiment is being worked on");
        }
        let Some(at) = state.checkpoints.iter().position(|c| c.file == file) else {
            return error("unknown-checkpoint", format!("there is no `{file}`"));
        };
        let path = self.checkpoint_path(file)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(io("delete", &path)(e));
            }
            _ => {}
        }
        state.checkpoints.remove(at);
        self.save(&state)?;
        Ok(state)
    }

    pub(crate) fn checkpoint_path(&self, file: &str) -> Result<PathBuf> {
        let sound = Path::new(file)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !sound || file.contains(':') {
            return error("unknown-checkpoint", format!("there is no `{file}`"));
        }
        Ok(self.folder.join(file))
    }

    /// Deletes everything about an experiment nobody works on.
    pub fn delete(self) -> Result<()> {
        if self.state()?.status.active() {
            return error("experiment-busy", "the experiment is being worked on");
        }
        remove(&self.folder)
    }

    /// Prepares the data and trains. What fails or is cancelled is written
    /// down, and the error is the answer.
    pub fn run(
        &self,
        dataset: &mut Dataset,
        backends: &TrainingBackends,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<State> {
        let (recorder, _) = Recorder::begin(self, watch, Status::Queued, |state| {
            if state.status.active() {
                return error(
                    "experiment-busy",
                    format!("`{}` is waiting or running already", self.id()),
                );
            }
            if state.status != Status::Draft {
                return error(
                    "experiment-ran",
                    format!(
                        "`{}` was run already: what came of it is not overwritten. Duplicate \
                         it, or resume it in a new experiment",
                        self.id()
                    ),
                );
            }
            Ok(())
        })?;
        let done = recorder.beating(|| {
            let _turn = self.turn(dataset, &recorder)?;
            self.work(dataset, backends, by, &recorder)
        });
        let done = recorder.reason(done);
        recorder.end(done)
    }

    /// Waits until no other training of this dataset runs.
    fn turn(&self, dataset: &Dataset, recorder: &Recorder<'_>) -> Result<Turn> {
        let place = store(dataset).join("running");
        let mut silent: Option<Instant> = None;
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&place)
            {
                Ok(mut file) => {
                    file.write_all(self.id().as_bytes())
                        .map_err(io("write", &place))?;
                    return Ok(Turn(place, self.id().to_owned()));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let other = std::fs::read_to_string(&place).unwrap_or_default();
                    let active = || {
                        let trial = Self::open(dataset, &other).ok()?;
                        Some(trial.state().ok()?.status.active())
                    };
                    // Its file is written a moment after it is made.
                    let fresh = std::fs::metadata(&place)
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(5)));
                    if fresh || active() == Some(true) {
                        silent = None;
                    } else if silent.get_or_insert_with(Instant::now).elapsed() > SURE {
                        let _ = std::fs::remove_file(&place);
                        silent = None;
                        continue;
                    }
                }
                Err(e) => return Err(io("write", &place)(e)),
            }
            recorder.step(0, 0)?;
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn work(
        &self,
        dataset: &mut Dataset,
        backends: &TrainingBackends,
        by: &Author,
        recorder: &Recorder<'_>,
    ) -> Result<()> {
        let definition = self.definition();
        recorder.enter(Status::Validating)?;
        let (backend, a) = architecture(backends, &definition.backend, &definition.architecture)?;
        contained(&definition.backend, || backend.environment())?;
        let (plan, initialization) = definition.plan(dataset.root(), &a)?;
        recorder.change(|s| s.initialization = Some(initialization.clone()))?;

        recorder.enter(Status::Preparing)?;
        let step = |done, of| recorder.progressed("pictures", done, of);
        let watched = Watch {
            cancel: recorder.watch.cancel,
            progress: &step,
        };
        let folder = store(dataset).join(PREPARED);
        let (prepared, data) = prepare(dataset, &plan, &folder, by, &watched)?;
        replace(
            &self.folder.join("contract.json"),
            &pretty(&prepared.contract)?,
        )?;
        dataset.record_training(&data, &format!("experiment `{}`", self.id()), by, &watched)?;
        let of = |part: &[ov_core::data::Sample]| part.iter().map(|s| s.id.to_string()).collect();
        let samples = Samples {
            training: of(&data.training),
            validation: of(&data.validation),
        };
        replace(&self.folder.join("samples.json"), &pretty(&samples)?)?;
        drop(data);
        recorder.change(|s| s.data = Some(used(&prepared, a.learns)))?;

        let weights = initialization.weights.as_ref();
        crate::transfer::check(dataset, &*backend, &prepared, weights)?;
        let resume = match &definition.resume {
            Some(r) => Some(Self::open(dataset, &r.experiment)?.resumable(r, &prepared)?),
            None => None,
        };
        let job = definition.job(&a, &prepared, &self.folder, initialization, resume)?;
        let host: &dyn TrainingHost = recorder;
        let check = contained(&definition.backend, || backend.check(&job, &prepared, host))?;
        recorder.change(|s| s.check = Some(check))?;

        recorder.enter(Status::Running)?;
        let outcome = contained(&definition.backend, || backend.train(&job, &prepared, host))?;
        recorder.stopped()?;
        for c in [&outcome.best, &outcome.last] {
            let file = read(&self.checkpoint_path(&c.file)?)?;
            if digest(&file) != c.sha256 {
                return error(
                    "checkpoint-changed",
                    format!("`{}` is not what the backend said it wrote", c.file),
                );
            }
        }
        recorder.change(|s| s.outcome = Some(outcome))
    }

    /// The data as a training would get it, and who would.
    pub(crate) fn prepare_now(
        &self,
        dataset: &Dataset,
        backends: &TrainingBackends,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<(Arc<dyn TrainingBackend>, Prepared, Option<WeightsFile>)> {
        let d = self.definition();
        let (backend, a) = architecture(backends, &d.backend, &d.architecture)?;
        let (plan, begins) = d.plan(dataset.root(), &a)?;
        let (prepared, _) = prepare(dataset, &plan, &store(dataset).join(PREPARED), by, watch)?;
        Ok((backend, prepared, begins.weights))
    }

    /// A checkpoint another training of the same data may go on from.
    fn resumable(&self, from: &Resume, prepared: &Prepared) -> Result<WeightsFile> {
        let state = self.state()?;
        let before = state.data.as_ref().map(|d| d.checksum.as_str());
        if before != Some(prepared.checksum.as_str()) {
            return error(
                "incompatible-checkpoint",
                format!("`{}` learned from other data", self.id()),
            );
        }
        let chosen = self.checkpoint(&state, from.checkpoint.as_deref(), false)?;
        let path = self.checkpoint_path(&chosen.file)?;
        Ok(WeightsFile {
            file: path.to_string_lossy().into_owned(),
            sha256: Some(chosen.sha256.clone()),
        })
    }

    /// A checkpoint by its file; otherwise the best or the last one.
    pub(crate) fn checkpoint<'s>(
        &self,
        state: &'s State,
        file: Option<&str>,
        best: bool,
    ) -> Result<&'s Checkpoint> {
        let all = &state.checkpoints;
        let found = match file {
            Some(file) => all.iter().find(|c| c.file == file),
            None if best => (state.outcome.as_ref())
                .and_then(|o| all.iter().find(|c| c.file == o.best.file))
                .or_else(|| all.iter().rfind(|c| c.best)),
            None => all.last(),
        };
        found.ok_or_else(|| {
            DataError::new(
                "unknown-checkpoint",
                match file {
                    Some(file) => format!("`{}` has no checkpoint `{file}`", self.id()),
                    None => format!("`{}` has no checkpoint", self.id()),
                },
            )
        })
    }

    /// The prepared data, as the training had it.
    pub(crate) fn prepared(&self, dataset: &Dataset, a: &Architecture) -> Result<(Plan, Prepared)> {
        let (plan, _) = self.definition().plan(dataset.root(), a)?;
        let state = self.state()?;
        let Some(used) = state.data else {
            return error("not-trained", "it has no data yet");
        };
        let folder = store(dataset).join(&used.folder);
        let contract = self.contract()?;
        let opened = crate::prepare::open(&folder, &plan, contract);
        let prepared = match opened {
            Ok(p) => p,
            // Deleted to save room: it is made again from the version.
            Err(_) => {
                let by = &self.experiment.by;
                let place = store(dataset).join(PREPARED);
                ov_data::unwatched(|w| prepare(dataset, &plan, &place, by, w))?.0
            }
        };
        if prepared.checksum != used.checksum {
            return error(
                "data-changed",
                "the prepared data is not what the training had",
            );
        }
        Ok((plan, prepared))
    }

    pub(crate) fn job(
        &self,
        a: &Architecture,
        prepared: &Prepared,
        out: &Path,
        state: &State,
    ) -> Result<TrainingJob> {
        let Some(initialization) = state.initialization.clone() else {
            return error("not-trained", "it has not been trained");
        };
        (self.definition()).job(a, prepared, out, initialization, None)
    }

    /// Lines of the event file: metrics, checkpoints, warnings.
    pub fn events(&self) -> Result<Vec<Recorded>> {
        let file = self.folder.join("events.jsonl");
        let Ok(file) = std::fs::File::open(&file) else {
            return Ok(Vec::new());
        };
        // The last line may be half written.
        Ok(std::io::BufReader::new(file)
            .lines()
            .map_while(std::result::Result::ok)
            .filter_map(|l| serde_json::from_str(&l).ok())
            .collect())
    }

    /// The last lines of the log.
    pub fn log(&self, lines: usize) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder.join("log.txt")).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        (all[all.len().saturating_sub(lines)..].iter())
            .map(|l| (*l).to_owned())
            .collect()
    }
}

/// Prepared pictures no experiment of the dataset names any more.
/// None while an experiment is worked on: it may be about to use them.
pub fn unused_pictures(dataset: &Dataset) -> Vec<PathBuf> {
    let store = store(dataset);
    let states: Vec<State> = (Trial::list(dataset).iter())
        .filter_map(|t| t.state().ok())
        .collect();
    if states.iter().any(|s| s.status.active()) {
        return Vec::new();
    }
    let used: BTreeSet<PathBuf> = (states.into_iter())
        .filter_map(|s| Some(store.join(s.data?.folder)))
        .collect();
    // Somebody may be writing it for a review.
    let fresh = |p: &Path| {
        p.extension().is_some_and(|e| e == "partial")
            && std::fs::metadata(p.join("images"))
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < ALIVE))
    };
    (std::fs::read_dir(store.join(PREPARED))
        .into_iter()
        .flatten())
    .flatten()
    .map(|e| e.path())
    .filter(|p| p.is_dir() && !used.contains(p) && !fresh(p))
    .collect()
}

impl Definition {
    fn job(
        &self,
        a: &Architecture,
        prepared: &Prepared,
        out: &Path,
        initialization: ChosenInitialization,
        resume: Option<WeightsFile>,
    ) -> Result<TrainingJob> {
        use ov_core::training::PreparedData;
        let path = |p: &Path| {
            let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
            p.to_string_lossy().into_owned()
        };
        Ok(TrainingJob {
            architecture: a.id.clone(),
            data: path(prepared.folder()),
            out: path(out),
            parameters: self.parameters.clone(),
            initialization,
            seed: self.seed,
            device: self.device.clone().unwrap_or_else(|| "cpu".into()),
            precision: self.precision.clone().unwrap_or_else(|| "fp32".into()),
            select: self.select.clone(),
            resume,
            budget: self.budget.clone(),
        })
    }
}

fn used(prepared: &Prepared, learns: bool) -> DataUsed {
    use ov_core::training::PreparedData;
    let name = prepared.folder().file_name().unwrap_or_default();
    let parts = &prepared.about().parts;
    DataUsed {
        checksum: prepared.checksum.clone(),
        folder: format!("{PREPARED}/{}", name.to_string_lossy()),
        training: parts.training.len() as u64,
        validation: parts.validation.len() as u64,
        classes: prepared.contract.training.classes.clone(),
        reused: prepared.reused,
        warnings: weak_spots(&prepared.contract, learns),
    }
}

/// The right to train, given back when it is dropped.
struct Turn(PathBuf, String);

impl Drop for Turn {
    fn drop(&mut self) {
        // Another one's, when this one was taken for gone.
        if std::fs::read_to_string(&self.0).is_ok_and(|id| id == self.1) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// The right to look at the state of an experiment and to change it, for as
/// long as that takes: of two programs that begin the same work, one does.
struct Claim(PathBuf);

impl Claim {
    fn take(folder: &Path) -> Result<Self> {
        let place = folder.join("claim");
        let asked = Instant::now();
        loop {
            let made = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&place);
            let Err(e) = made else {
                return Ok(Self(place));
            };
            let left = std::fs::metadata(&place)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|e| e > ALIVE));
            if left {
                let _ = std::fs::remove_file(&place);
            }
            if asked.elapsed() > Duration::from_secs(5) {
                return Err(io("write", &place)(e));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Says that a thread may end, also when the work beside it panics.
struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Quiet<'a>(&'a Watch<'a>);

impl TrainingHost for Quiet<'_> {
    fn event(&self, _: TrainingEvent) {}
    fn cancelled(&self) -> bool {
        self.0.cancel.is_cancelled()
    }
}

/// An event with the time since the beginning.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recorded {
    pub seconds: f64,
    #[serde(flatten)]
    pub event: TrainingEvent,
}

struct Files {
    events: std::fs::File,
    log: std::fs::File,
    event_bytes: u64,
    log_bytes: u64,
}

struct Kept {
    state: State,
    files: Files,
    /// When the state was last written.
    saved: Instant,
    measured: Instant,
    /// When the epoch began that is being trained, and how long one took.
    epoch: Option<(u32, Instant)>,
    pace: Option<f64>,
    failed: Option<DataError>,
}

/// Writes down what happens to an experiment, and says when to stop.
pub(crate) struct Recorder<'a> {
    trial: &'a Trial,
    watch: &'a Watch<'a>,
    began: Instant,
    /// Of earlier work.
    before: f64,
    kept: Mutex<Kept>,
}

fn appended(path: &Path) -> Result<(std::fs::File, u64)> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(io("write", path))?;
    let bytes = file.metadata().map_or(0, |m| m.len());
    Ok((file, bytes))
}

impl<'a> Recorder<'a> {
    /// Begins work on an experiment `may` agrees to. Also answers the state
    /// it was in.
    pub(crate) fn begin(
        trial: &'a Trial,
        watch: &'a Watch<'a>,
        status: Status,
        may: impl FnOnce(&State) -> Result<()>,
    ) -> Result<(Self, State)> {
        let _claim = Claim::take(&trial.folder)?;
        let mut state = trial.state()?;
        may(&state)?;
        let was = state.clone();
        let _ = std::fs::remove_file(trial.marker());
        let (events, event_bytes) = appended(&trial.folder.join("events.jsonl"))?;
        let (log, log_bytes) = appended(&trial.folder.join("log.txt"))?;
        state.status = status;
        state.beat = seconds_now();
        state.process = std::process::id();
        state.failure = None;
        state.started.get_or_insert_with(now);
        state.progress = None;
        trial.save(&state)?;
        let recorder = Self {
            trial,
            watch,
            began: Instant::now(),
            before: state.seconds,
            kept: Mutex::new(Kept {
                state,
                files: Files {
                    events,
                    log,
                    event_bytes,
                    log_bytes,
                },
                saved: Instant::now(),
                measured: Instant::now(),
                epoch: None,
                pace: None,
                failed: None,
            }),
        };
        Ok((recorder, was))
    }

    /// Works, and says meanwhile that somebody is here: not everything that
    /// takes long reports its progress.
    pub(crate) fn beating<T>(&self, work: impl FnOnce() -> T) -> T {
        let over = AtomicBool::new(false);
        let (trial, kept, before, began) = (self.trial, &self.kept, self.before, self.began);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                    if kept.saved.elapsed() > BEAT && !over.load(Ordering::Relaxed) {
                        kept.state.beat = seconds_now();
                        kept.state.seconds = before + began.elapsed().as_secs_f64();
                        kept.saved = Instant::now();
                        let _ = trial.save(&kept.state);
                    }
                }
            });
            let _over = Over(&over);
            work()
        })
    }

    /// Why it really ended: a backend that is stopped because a limit was
    /// passed says only that it was stopped.
    pub(crate) fn reason<T>(&self, done: Result<T>) -> Result<T> {
        done.map_err(|e| self.kept().failed.clone().unwrap_or(e))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn seconds(&self) -> f64 {
        self.before + self.began.elapsed().as_secs_f64()
    }

    fn save(&self, kept: &mut Kept) -> Result<()> {
        kept.state.beat = seconds_now();
        kept.state.seconds = self.seconds();
        kept.saved = Instant::now();
        self.trial.save(&kept.state)
    }

    pub(crate) fn change(&self, how: impl FnOnce(&mut State)) -> Result<()> {
        let mut kept = self.kept();
        how(&mut kept.state);
        self.save(&mut kept)
    }

    pub(crate) fn enter(&self, status: Status) -> Result<()> {
        self.stopped()?;
        self.change(|s| {
            s.status = status;
            s.progress = None;
        })
    }

    /// An error when somebody wants it to stop, or a limit was passed.
    fn stopped(&self) -> Result<()> {
        if let Some(e) = &self.kept().failed {
            return Err(e.clone());
        }
        if TrainingHost::cancelled(self) {
            // A limit is found while asking.
            return Err((self.kept().failed.clone())
                .unwrap_or_else(|| DataError::new("cancelled", "it was cancelled")));
        }
        Ok(())
    }

    fn step(&self, done: u64, of: u64) -> Result<()> {
        self.stopped()?;
        self.watch.step(done, of)
    }

    pub(crate) fn progressed(&self, stage: &str, done: u64, of: u64) {
        self.event(TrainingEvent::Progress {
            stage: stage.into(),
            epoch: None,
            epochs: None,
            done,
            of,
        });
    }

    /// The end of the work, however it went.
    fn end(self, done: Result<()>) -> Result<State> {
        self.finish(done, Status::Completed)
    }

    pub(crate) fn finish(self, done: Result<()>, then: Status) -> Result<State> {
        let _ = std::fs::remove_file(self.trial.marker());
        let seconds = self.seconds();
        let mut kept = self.kept();
        let s = &mut kept.state;
        // A backend that is elsewhere may have gone before it sent them.
        let folder = &self.trial.folder;
        s.checkpoints.retain(|c| folder.join(&c.file).is_file());
        s.beat = seconds_now();
        s.seconds = seconds;
        s.ended = Some(now());
        s.progress = None;
        let failed = done.err().inspect(|e| {
            s.failure = Some(Failure {
                code: e.code.clone(),
                message: e.message.clone(),
                during: s.status,
            });
        });
        s.status = match &failed {
            None => then,
            Some(e) if e.code == "cancelled" => Status::Cancelled,
            Some(_) => Status::Failed,
        };
        let state = s.clone();
        if let Some(e) = &failed {
            note(&mut kept, "error", &format!("{}: {}", e.code, e.message));
        }
        self.trial.save(&state)?;
        drop(kept);
        match failed {
            Some(e) => Err(e),
            None => Ok(state),
        }
    }

    /// Ends work that changes nothing about the training: the experiment is
    /// what it was, and the log says what went wrong.
    pub(crate) fn back(self, status: Status, failed: Option<&DataError>) -> Result<()> {
        let _ = std::fs::remove_file(self.trial.marker());
        let mut kept = self.kept();
        if let Some(e) = failed {
            note(&mut kept, "error", &format!("{}: {}", e.code, e.message));
        }
        kept.state.status = status;
        kept.state.progress = None;
        self.trial.save(&kept.state)
    }

    /// The folder of the experiment may have become too large.
    fn measure(&self, kept: &mut Kept) {
        let Some(most) = self.trial.definition().budget.disk_mb else {
            return;
        };
        if kept.measured.elapsed() < Duration::from_secs(3) {
            return;
        }
        kept.measured = Instant::now();
        let bytes = folder_bytes(&self.trial.folder);
        if bytes > u64::from(most) << 20 {
            kept.failed = Some(DataError::new(
                "disk-budget-exceeded",
                format!(
                    "the experiment uses {} MB of the {most} MB it may: keep fewer checkpoints, \
                     or allow more",
                    bytes >> 20
                ),
            ));
        }
    }
}

pub(crate) fn folder_bytes(folder: &Path) -> u64 {
    (std::fs::read_dir(folder).into_iter().flatten())
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_bytes(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// One line of the log. Nothing is written beyond its limit.
fn note(kept: &mut Kept, level: &str, text: &str) {
    if kept.files.log_bytes > MOST_LOG {
        return;
    }
    let text = text.replace(['\n', '\r'], " ");
    let line = format!("{} {level}: {text}\n", now());
    kept.files.log_bytes += line.len() as u64;
    let _ = kept.files.log.write_all(line.as_bytes());
    if kept.files.log_bytes > MOST_LOG {
        let _ = (kept.files.log).write_all(b"The log is full: nothing more is written.\n");
    }
}

impl TrainingHost for Recorder<'_> {
    fn event(&self, event: TrainingEvent) {
        let seconds = self.seconds();
        let mut kept = self.kept();
        let mut now_saved = false;
        match &event {
            TrainingEvent::Progress {
                stage,
                epoch,
                epochs,
                done,
                of,
            } => {
                if let Some(epoch) = epoch {
                    match kept.epoch {
                        Some((e, began)) if e != *epoch => {
                            let took = began.elapsed().as_secs_f64()
                                / f64::from(*epoch - e.min(*epoch)).max(1.0);
                            kept.pace = Some(kept.pace.map_or(took, |p| 0.7 * p + 0.3 * took));
                            kept.epoch = Some((*epoch, Instant::now()));
                        }
                        Some(_) => {}
                        None => kept.epoch = Some((*epoch, Instant::now())),
                    }
                }
                let share = if *of == 0 {
                    0.0
                } else {
                    *done as f64 / *of as f64
                };
                let left = epoch
                    .zip(*epochs)
                    .map(|(e, all)| f64::from(all.saturating_sub(e)) + 1.0 - share);
                kept.state.progress = Some(Progress {
                    stage: stage.clone(),
                    epoch: *epoch,
                    epochs: *epochs,
                    done: *done,
                    of: *of,
                    remaining_seconds: kept.pace.zip(left).map(|(p, l)| p * l.max(0.0)),
                });
                (self.watch.progress)(*done, *of);
                if kept.saved.elapsed() > Duration::from_millis(500) {
                    let _ = self.save(&mut kept);
                }
                return;
            }
            TrainingEvent::Metrics { part, values, .. } => {
                kept.state.metrics.insert(part.clone(), values.clone());
            }
            TrainingEvent::Checkpoint(c) => {
                let all = &mut kept.state.checkpoints;
                all.retain(|k| k.file != c.file);
                if c.best {
                    for k in all.iter_mut() {
                        k.best = false;
                    }
                }
                all.push(c.clone());
                now_saved = true;
            }
            TrainingEvent::CheckpointRemoved { file } => {
                kept.state.checkpoints.retain(|c| &c.file != file);
                now_saved = true;
            }
            TrainingEvent::Resources {
                memory_mb,
                peak_memory_mb,
                gpu_memory_mb,
            } => {
                let s = &mut kept.state;
                s.peak_memory_mb = s.peak_memory_mb.max(*peak_memory_mb).max(*memory_mb);
                s.gpu_memory_mb = s.gpu_memory_mb.max(*gpu_memory_mb);
            }
            TrainingEvent::Log { level, text } => {
                if level != "info" {
                    kept.state.problems += 1;
                }
                note(&mut kept, level, text);
                return;
            }
            TrainingEvent::Effective {
                parameters,
                device,
                precision,
                environment,
            } => {
                kept.state.effective = Some(Effective {
                    parameters: parameters.clone(),
                    device: device.clone(),
                    precision: precision.clone(),
                    environment: environment.clone(),
                });
                now_saved = true;
            }
        }
        if kept.files.event_bytes <= MOST_EVENTS {
            if let Ok(mut line) = serde_json::to_vec(&Recorded { seconds, event }) {
                line.push(b'\n');
                kept.files.event_bytes += line.len() as u64;
                let _ = kept.files.events.write_all(&line);
            }
        }
        if now_saved || kept.saved.elapsed() > Duration::from_millis(500) {
            let _ = self.save(&mut kept);
        }
    }

    fn cancelled(&self) -> bool {
        let mut kept = self.kept();
        self.measure(&mut kept);
        let wanted = self.watch.cancel.is_cancelled() || self.trial.marker().is_file();
        if wanted && kept.state.status != Status::Cancelling {
            kept.state.status = Status::Cancelling;
            let _ = self.save(&mut kept);
        } else if kept.saved.elapsed() > Duration::from_secs(5) {
            // Still there, even when nothing is said.
            let _ = self.save(&mut kept);
        }
        wanted || kept.failed.is_some()
    }
}
