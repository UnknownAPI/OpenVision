//! Studies as they are kept: what was asked, with what exactly, every
//! result, and the numbers made of them.
//!
//! A study is a folder `studies/e0001` of its dataset:
//!
//! - `study.json`: the definition, the frozen version, checksums of the
//!   workflow and of every file it names, settings, computer, software;
//! - `workflow.json`: the workflow as it was;
//! - `results.jsonl`: what every run said, written as it happens;
//! - `facts.jsonl`: each result beside the ground truth;
//! - `summary.json`: metrics, details and gates.
//!
//! A study that was interrupted continues where it stopped, and only with
//! the same workflow, files, settings and software. One that is complete
//! never changes.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ov_core::data::{
    Annotation, AnnotationSchema, ClassRole, DataError, ResourceLink, ReviewState, Sample,
    SampleId, Shapes, Source,
};
use ov_core::{DEFAULT_IMAGE_FRAME, Image, NodeErrorKind, Registry, SDK_VERSION, Value};
use ov_data::{
    Author, ConversionProblem, Dataset, NewAnnotation, Numbered, OutputRule, PreparedWorkflow,
    Purpose, Result, RunHost, SampleRun, Snapshot, Target, ValueRule, Variation, Watch,
    WorkflowSource, coco_results, digest, error, now, parallel, pretty, read, read_json, replace,
};
use ov_engine::RunStatus;
use ov_metrics::curves::BinnedScores;
use serde::{Deserialize, Serialize};

use crate::definition::{Level, PixelScore, Predictions, Readings, StudyDefinition};
use crate::evidence::{Evidence, Judge, RunState, SampleResult};
use crate::summary::{StudySummary, summarise};

/// The folder of a dataset with its studies.
pub const STUDIES: &str = "studies";
const FORMAT: &str = "openvision.study";
const FORMAT_VERSION: u32 = 1;
/// The most runs one study may have.
const MOST_RUNS: u64 = 5_000_000;

/// What a study ran on. Times depend on it, results should not.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    /// OpenVision, the SDK and every extension, with their versions.
    pub software: BTreeMap<String, String>,
    pub os: String,
    pub architecture: String,
    /// As the system names it; empty when it does not say.
    pub processor: String,
    pub logical_processors: u32,
}

impl Environment {
    pub fn here(registry: &Registry) -> Self {
        let mut software: BTreeMap<String, String> = registry
            .extensions()
            .map(|e| (e.id.to_string(), e.version.to_string()))
            .collect();
        software.insert("OpenVision".into(), env!("CARGO_PKG_VERSION").into());
        software.insert("OpenVision SDK".into(), SDK_VERSION.to_string());
        Self {
            software,
            os: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            processor: processor(),
            logical_processors: std::thread::available_parallelism().map_or(0, |n| n.get() as u32),
        }
    }
}

fn processor() -> String {
    if let Ok(name) = std::env::var("PROCESSOR_IDENTIFIER") {
        return name;
    }
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| {
            let line = text.lines().find(|l| l.starts_with("model name"))?;
            Some(line.split_once(':')?.1.trim().to_owned())
        })
        .unwrap_or_default()
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyStatus {
    /// Not every sample was run: it can be continued.
    #[default]
    Incomplete,
    Completed,
}

/// Everything about a study but its results.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyRecord {
    pub format: String,
    pub format_version: u32,
    /// `e0001`, counted per dataset.
    pub id: String,
    pub created: String,
    pub by: Author,
    pub status: StudyStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub completed: Option<String>,
    /// When it was taken up again after an interruption.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub continued: Vec<String>,
    /// How long it ran, all in all.
    pub seconds: f64,
    pub definition: StudyDefinition,
    /// The frozen version with the checksum of its manifest.
    pub dataset: ResourceLink,
    /// The samples it is about: how many, and in which partitions.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// SHA-256 over the ids of the samples in their order.
    pub membership: String,
    /// The workflow, then the models, calibrations and other files it
    /// names; or the file with predictions.
    pub resources: Vec<ResourceLink>,
    /// The inputs and settings of the runs, defaults included.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub configuration: BTreeMap<String, serde_json::Value>,
    pub uses_model: bool,
    pub environment: Environment,
    /// What to keep in mind: a test partition something was developed
    /// with, metadata the workflow reads …
    pub warnings: Vec<String>,
}

/// A study and where it is.
#[derive(Clone, Debug)]
pub struct Study {
    folder: PathBuf,
    record: StudyRecord,
}

/// What makes the predictions.
enum Maker {
    Workflow(Box<PreparedWorkflow>),
    File(BTreeMap<SampleId, SampleResult>),
}

struct Prepared {
    maker: Maker,
    resources: Vec<ResourceLink>,
    configuration: BTreeMap<String, serde_json::Value>,
    uses_model: bool,
    role: Option<String>,
    warnings: Vec<String>,
}

/// One sample to run under one condition. The image is changed while the
/// run is prepared; what was done to images of each size is kept here.
struct Task {
    sample: SampleId,
    made: Mutex<BTreeMap<(u32, u32), Variation>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A study that cannot be read, and why.
pub type BrokenStudy = (String, DataError);

impl Study {
    /// Writes a study down without running anything. `base`: where relative
    /// paths of the definition begin.
    pub fn create(
        dataset: &Dataset,
        definition: StudyDefinition,
        base: &Path,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        let take = || NUMBERS.take(&dataset.root().join(STUDIES));
        Self::make(dataset, definition, base, host, by, watch, &take)
    }

    /// The same in a folder of somebody else who keeps studies: the trials
    /// of an optimization. It is not among those of the dataset.
    #[allow(clippy::too_many_arguments)]
    pub fn create_in(
        folder: &Path,
        id: &str,
        dataset: &Dataset,
        definition: StudyDefinition,
        base: &Path,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        let take = || {
            std::fs::create_dir_all(folder)
                .map_err(|e| DataError::new("io", format!("cannot make a folder: {e}")))?;
            Ok((id.to_owned(), folder.to_path_buf()))
        };
        Self::make(dataset, definition, base, host, by, watch, &take)
    }

    #[allow(clippy::too_many_arguments)]
    fn make(
        dataset: &Dataset,
        definition: StudyDefinition,
        base: &Path,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
        take: &dyn Fn() -> Result<(String, PathBuf)>,
    ) -> Result<Self> {
        let mut definition = definition;
        // Kept relative to the dataset, so that both can move together.
        let path = match &mut definition.predictions {
            Predictions::Workflow { path, .. } | Predictions::File { path } => path,
        };
        *path = relative_path(&base.join(&*path), dataset.root());
        definition.check(dataset)?;
        let version = dataset.record(&definition.version)?;
        let snapshot = dataset.version(&definition.version)?;
        let prepared = prepare(dataset, &snapshot, &definition, host, watch)?;
        let used = snapshot.may_use(&definition.query, Purpose::Evaluation, watch)?;
        let samples = snapshot.select(&definition.query, watch)?;
        if samples.is_empty() {
            return error("no-samples", "no sample of the version fits the query");
        }
        let runs = samples.len() as u64 * definition.all_levels().len() as u64;
        if runs > MOST_RUNS {
            return error(
                "too-many-runs",
                format!("{runs} runs are more than one study may have ({MOST_RUNS})"),
            );
        }
        let mut warnings = used.warnings;
        warnings.extend(prepared.warnings);
        let (id, folder) = take()?;
        let study = Self {
            record: StudyRecord {
                format: FORMAT.into(),
                format_version: FORMAT_VERSION,
                id,
                created: now(),
                by: by.clone(),
                status: StudyStatus::Incomplete,
                completed: None,
                continued: Vec::new(),
                seconds: 0.0,
                dataset: version.link(&snapshot.header().name),
                samples: samples.len() as u64,
                partitions: used.partitions,
                membership: membership(&samples),
                resources: prepared.resources,
                configuration: prepared.configuration,
                uses_model: prepared.uses_model,
                environment: Environment::here(dataset.registry()),
                warnings,
                definition,
            },
            folder,
        };
        if let Predictions::Workflow { path, .. } = &study.record.definition.predictions {
            let text = read(&dataset.root().join(path))?;
            replace(&study.folder.join("workflow.json"), &text)?;
        }
        study.save()?;
        Ok(study)
    }

    pub fn open(dataset: &Dataset, id: &str) -> Result<Self> {
        let known = id.len() < 20
            && id
                .strip_prefix('e')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let folder = dataset.root().join(STUDIES).join(id);
        if !known || !folder.join("study.json").is_file() {
            return error("unknown-study", format!("there is no study `{id}`"));
        }
        Self::open_in(folder)
    }

    /// One that is kept elsewhere ([`Study::create_in`]).
    pub fn open_in(folder: PathBuf) -> Result<Self> {
        let record: StudyRecord = read_json(&folder.join("study.json"))?;
        if record.format != FORMAT || record.format_version > FORMAT_VERSION {
            return error(
                "unsupported-format-version",
                format!(
                    "study `{}` was written by a later OpenVision (version {} of the format)",
                    record.id, record.format_version
                ),
            );
        }
        Ok(Self { folder, record })
    }

    /// The studies of a dataset in their order, and those that cannot be
    /// read with the reason.
    pub fn list(dataset: &Dataset) -> Result<(Vec<StudyRecord>, Vec<BrokenStudy>)> {
        let (mut found, mut broken) = (Vec::new(), Vec::new());
        for id in NUMBERS.ids(&dataset.root().join(STUDIES)) {
            match Self::open(dataset, &id) {
                Ok(s) => found.push(s.record),
                Err(e) => broken.push((id, e)),
            }
        }
        Ok((found, broken))
    }

    pub fn record(&self) -> &StudyRecord {
        &self.record
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Deletes it with everything it found.
    pub fn delete(self) -> Result<()> {
        std::fs::remove_dir_all(&self.folder)
            .map_err(|e| DataError::new("io", format!("cannot delete the study: {e}")))
    }

    fn save(&self) -> Result<()> {
        replace(&self.folder.join("study.json"), &pretty(&self.record)?)
    }

    /// Runs what is not done yet and makes the summary. What was found
    /// before a cancellation is kept, and the next call continues.
    pub fn run(
        &mut self,
        dataset: &Dataset,
        host: &RunHost,
        watch: &Watch<'_>,
    ) -> Result<StudySummary> {
        if self.record.status == StudyStatus::Completed {
            return self.summary();
        }
        let begin = Instant::now();
        let done = self.ran(dataset, host, watch);
        self.record.seconds += begin.elapsed().as_secs_f64();
        if let Err(e) = done {
            self.save()?;
            return Err(e);
        }
        let summary = self.evaluate(dataset, watch)?;
        replace(&self.folder.join("summary.json"), &pretty(&summary)?)?;
        self.record.status = StudyStatus::Completed;
        self.record.completed = Some(now());
        self.save()?;
        Ok(summary)
    }

    fn ran(&mut self, dataset: &Dataset, host: &RunHost, watch: &Watch<'_>) -> Result<()> {
        let snapshot = self.snapshot(dataset)?;
        let definition = self.record.definition.clone();
        let prepared = prepare(dataset, &snapshot, &definition, host, watch)?;
        self.unchanged(&prepared, dataset.registry())?;
        let file = self.folder.join("results.jsonl");
        let done: BTreeSet<(SampleId, u32)> = mend(&file)?.into_keys().collect();
        if !done.is_empty() {
            self.record.continued.push(now());
            self.save()?;
        }
        let samples = self.samples(&snapshot, watch)?;
        let levels = definition.all_levels();
        let total = samples.len() as u64 * levels.len() as u64;
        let out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .map_err(|e| DataError::new("io", format!("cannot write the results: {e}")))?;
        let out = Mutex::new((out, None::<DataError>));
        let mut before = done.len() as u64;
        for (number, level) in levels.iter().enumerate() {
            let number = number as u32;
            let todo: Vec<Task> = samples
                .iter()
                .filter(|s| !done.contains(&((*s).clone(), number)))
                .map(|s| Task {
                    sample: s.clone(),
                    made: Mutex::default(),
                })
                .collect();
            let runner = Runner {
                snapshot: &snapshot,
                definition: &definition,
                judge: Judge {
                    registry: dataset.registry(),
                    schema: &snapshot.header().schema,
                    options: &definition.options,
                    role: prepared.role.clone(),
                    sought: definition.sought(&snapshot.header().schema),
                },
                level,
                number,
            };
            let keep = |result: SampleResult| {
                if result.state == RunState::Cancelled {
                    return;
                }
                let mut out = locked(&out);
                let written = serde_json::to_vec(&result)
                    .map_err(|e| e.to_string())
                    .and_then(|mut line| {
                        line.push(b'\n');
                        out.0.write_all(&line).map_err(|e| e.to_string())
                    });
                if let (Err(e), None) = (written, &out.1) {
                    out.1 = Some(DataError::new("io", format!("cannot write a result: {e}")));
                }
            };
            let offset = before;
            let part = Watch {
                cancel: watch.cancel,
                progress: &|done, _| (watch.progress)(offset + done, total),
            };
            before += todo.len() as u64;
            match &prepared.maker {
                Maker::Workflow(w) => runner.workflow(w, &todo, &part, keep)?,
                Maker::File(found) => {
                    for task in &todo {
                        let result = found.get(&task.sample).cloned();
                        keep(result.unwrap_or_else(|| SampleResult {
                            sample: task.sample.clone(),
                            state: RunState::NoPrediction,
                            ..SampleResult::default()
                        }));
                    }
                    part.step(todo.len() as u64, total)?;
                }
            }
            if let Some(e) = locked(&out).1.take() {
                return Err(e);
            }
        }
        Ok(())
    }

    /// Refuses to go on with anything else than what it began with.
    fn unchanged(&self, now: &Prepared, registry: &Registry) -> Result<()> {
        let mut changed = Vec::new();
        for link in &now.resources {
            let before = self.record.resources.iter().find(|r| r.path == link.path);
            if before.is_none_or(|b| b.checksum != link.checksum) {
                changed.push(format!("{} `{}`", link.kind, link.name));
            }
        }
        if now.resources.len() != self.record.resources.len() && changed.is_empty() {
            changed.push("the files the workflow names".into());
        }
        if now.configuration != self.record.configuration {
            changed.push("the inputs or settings".into());
        }
        if Environment::here(registry).software != self.record.environment.software {
            changed.push("the software".into());
        }
        if changed.is_empty() {
            return Ok(());
        }
        error(
            "study-changed",
            format!(
                "study `{}` cannot go on: {} changed since it began; make a new study",
                self.record.id,
                changed.join(", ")
            ),
        )
    }

    /// The version it is about, checked against what it wrote down.
    pub fn snapshot(&self, dataset: &Dataset) -> Result<Snapshot> {
        let version = &self.record.definition.version;
        let link = dataset.record(version)?.link(&self.record.dataset.name);
        if link.checksum != self.record.dataset.checksum {
            return error(
                "study-changed",
                format!("version `{version}` is not the one the study was made on"),
            );
        }
        dataset.version(version)
    }

    /// Its samples, in their order.
    pub fn samples(&self, snapshot: &Snapshot, watch: &Watch<'_>) -> Result<Vec<SampleId>> {
        let samples = snapshot.select(&self.record.definition.query, watch)?;
        if membership(&samples) != self.record.membership {
            return error(
                "study-changed",
                "the query no longer selects the samples the study was made on",
            );
        }
        Ok(samples)
    }

    /// Every result that was written, without the images.
    pub fn results(&self) -> Result<BTreeMap<(SampleId, u32), SampleResult>> {
        lines(&self.folder.join("results.jsonl"), None).map(|(all, _)| all)
    }

    /// The results of one sample. Other lines are passed over unread, which
    /// is what makes looking at one of very many quick.
    pub(crate) fn results_of(&self, sample: &SampleId) -> Result<Lines> {
        lines(&self.folder.join("results.jsonl"), Some(sample)).map(|(all, _)| all)
    }

    /// Compares every result with the ground truth.
    fn evaluate(&self, dataset: &Dataset, watch: &Watch<'_>) -> Result<StudySummary> {
        let snapshot = self.snapshot(dataset)?;
        let judge = self.judge(dataset.registry(), &snapshot);
        let levels = self.record.definition.all_levels();
        let results: Vec<SampleResult> = self.results()?.into_values().collect();
        let facts = parallel(&results, watch, |result| {
            let sample = snapshot.get(&result.sample)?;
            let visible = levels
                .get(result.level as usize)
                .map_or(0.25, |l| l.recipe.minimum_visible());
            judge.compare(&sample, group_of(&sample), result, visible)
        })?
        .into_iter()
        .collect::<Result<Vec<Evidence>>>()?;
        let mut bytes = Vec::new();
        for fact in &facts {
            serde_json::to_writer(&mut bytes, fact)
                .map_err(|e| DataError::new("internal", e.to_string()))?;
            bytes.push(b'\n');
        }
        replace(&self.folder.join("facts.jsonl"), &bytes)?;
        let mut summary = summarise(&self.record.definition, &facts)?;
        self.contributed(&judge, &snapshot, &results, &mut summary)?;
        summary.decide(&self.record.definition.gates);
        Ok(summary)
    }

    pub(crate) fn judge<'a>(&'a self, registry: &'a Registry, snapshot: &'a Snapshot) -> Judge<'a> {
        Judge {
            registry,
            schema: &snapshot.header().schema,
            options: &self.record.definition.options,
            sought: self.record.definition.sought(&snapshot.header().schema),
            role: match &self.record.definition.predictions {
                Predictions::File { .. } => None,
                // Written down when the workflow was prepared.
                Predictions::Workflow { .. } => self
                    .record
                    .configuration
                    .get("image_role")
                    .and_then(|r| r.as_str())
                    .map(str::to_owned),
            },
        }
    }

    /// Every result beside the ground truth.
    pub fn evidence(&self) -> Result<Vec<Evidence>> {
        self.completed()?;
        let file = std::fs::File::open(self.folder.join("facts.jsonl"))
            .map_err(|e| DataError::new("io", format!("cannot read the evidence: {e}")))?;
        std::io::BufReader::new(file)
            .lines()
            .map(|line| {
                let line = line.map_err(|e| DataError::new("io", e.to_string()))?;
                serde_json::from_str(&line)
                    .map_err(|e| DataError::new("invalid-file", format!("`facts.jsonl`: {e}")))
            })
            .collect()
    }

    pub fn summary(&self) -> Result<StudySummary> {
        self.completed()?;
        read_json(&self.folder.join("summary.json"))
    }

    fn completed(&self) -> Result<()> {
        match self.record.status {
            StudyStatus::Completed => Ok(()),
            StudyStatus::Incomplete => error(
                "study-incomplete",
                format!(
                    "study `{}` is not complete; continue it first",
                    self.record.id
                ),
            ),
        }
    }

    /// The inspected image as a run got it: changed again the same way for
    /// a condition of a robustness study.
    pub fn image(&self, dataset: &Dataset, sample: &SampleId, level: u32) -> Result<Image> {
        let snapshot = self.snapshot(dataset)?;
        let sample = snapshot.get(sample)?;
        let judge = self.judge(dataset.registry(), &snapshot);
        let Some(image) = sample.image(judge.role.as_deref()) else {
            return error("missing-image", "the sample has no such image");
        };
        let pixels = snapshot.reader().pixels(image)?;
        let levels = self.record.definition.all_levels();
        let Some(level) = levels.get(level as usize) else {
            return error("unknown-level", "the study has no such condition");
        };
        if level.recipe.steps.is_empty() {
            return Ok(pixels);
        }
        let about = sample.id.as_str();
        Ok(level.recipe.apply(dataset.registry(), about, &pixels)?.0)
    }

    /// The numbers of metrics that extensions contribute.
    fn contributed(
        &self,
        judge: &Judge<'_>,
        snapshot: &Snapshot,
        results: &[SampleResult],
        summary: &mut StudySummary,
    ) -> Result<()> {
        use ov_core::data::{MetricInput, MetricSample};
        let wanted = &self.record.definition.options.contributed;
        if wanted.is_empty() {
            return Ok(());
        }
        let levels = self.record.definition.all_levels();
        for (number, level) in summary.levels.iter_mut().enumerate() {
            let visible = levels[number].recipe.minimum_visible();
            let mut all = Vec::new();
            for r in results.iter().filter(|r| r.level as usize == number) {
                let sample = snapshot.get(&r.sample)?;
                let (truth, _) = judge.truth(&sample, r.variation.as_ref(), visible)?;
                let size = judge.size(&sample, r.variation.as_ref());
                let found = match r.state {
                    RunState::Valid => r.predicted.as_slice(),
                    _ => &[],
                };
                all.push((sample.id.clone(), group_of(&sample), size, truth, found));
            }
            let samples: Vec<MetricSample<'_>> = all
                .iter()
                .map(|(sample, group, size, truth, predicted)| MetricSample {
                    sample,
                    group: Some(group),
                    size: *size,
                    truth,
                    predicted,
                })
                .collect();
            for c in wanted {
                let metric = judge.registry.data().find("metric", &c.metric)?;
                let made = metric.compute(&MetricInput {
                    schema: judge.schema,
                    samples: &samples,
                    shapes: judge.shapes(),
                    parameters: &c.parameters,
                })?;
                level.add_contributed(&c.metric, &metric.title, made);
            }
        }
        Ok(())
    }
}

/// Samples of one physical part, and what was made from one sample, belong
/// together.
pub(crate) fn group_of(sample: &Sample) -> String {
    match (&sample.group, &sample.derived) {
        (Some(g), _) => g.clone(),
        (None, Some(d)) => d.from.to_string(),
        (None, None) => sample.id.to_string(),
    }
}

fn membership(samples: &[SampleId]) -> String {
    let text: String = samples.iter().map(|s| format!("{s}\n")).collect();
    digest(text.as_bytes())
}

const NUMBERS: Numbered = Numbered {
    letter: 'e',
    extension: "",
};

/// A path as seen from a folder, with `/`; absolute when there is no way.
pub fn relative_path(path: &Path, folder: &Path) -> String {
    let clean = |p: &Path| {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let mut parts: Vec<String> = Vec::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    parts.pop();
                }
                std::path::Component::CurDir => {}
                c => parts.push(c.as_os_str().to_string_lossy().into_owned()),
            }
        }
        parts
    };
    let (to, from) = (clean(path), clean(folder));
    let shared = to.iter().zip(&from).take_while(|(a, b)| a == b).count();
    // Only the root is shared, or not even that: another disk.
    if shared < 2 {
        return path.to_string_lossy().replace('\\', "/");
    }
    let up = std::iter::repeat_n("..", from.len() - shared);
    up.chain(to[shared..].iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("/")
}

type Lines = BTreeMap<(SampleId, u32), SampleResult>;

/// The results of a file and the length of what is readable: a program that
/// was stopped may have written half a line.
///
/// With a sample only lines that name it are read; as it may be named for
/// another reason, the caller still looks for it.
fn lines(path: &Path, about: Option<&SampleId>) -> Result<(Lines, u64)> {
    let mut all = Lines::new();
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((all, 0)),
        Err(e) => {
            return Err(DataError::new(
                "io",
                format!("cannot read the results: {e}"),
            ));
        }
    };
    let mut reader = std::io::BufReader::new(file);
    let (mut good, mut line) = (0, Vec::new());
    loop {
        line.clear();
        let n = reader
            .read_until(b'\n', &mut line)
            .map_err(|e| DataError::new("io", e.to_string()))?;
        if n == 0 || line.last() != Some(&b'\n') {
            return Ok((all, good));
        }
        good += n as u64;
        let named = |id: &SampleId| {
            let id = id.as_str().as_bytes();
            !id.is_empty() && line.windows(id.len()).any(|w| w == id)
        };
        if !about.is_none_or(named) {
            continue;
        }
        let result: SampleResult = serde_json::from_slice(&line)
            .map_err(|e| DataError::new("invalid-file", format!("`results.jsonl`: {e}")))?;
        all.insert((result.sample.clone(), result.level), result);
    }
}

/// Reads the results and cuts off half a line at the end.
fn mend(path: &Path) -> Result<Lines> {
    let (all, good) = lines(path, None)?;
    if path.metadata().is_ok_and(|m| m.len() > good) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_len(good))
            .map_err(|e| DataError::new("io", format!("cannot mend the results: {e}")))?;
    }
    Ok(all)
}

impl StudyDefinition {
    /// The conditions, the unchanged images alone when none are given.
    pub fn all_levels(&self) -> Vec<Level> {
        if self.levels.is_empty() {
            vec![Level {
                name: "unchanged".into(),
                ..Level::default()
            }]
        } else {
            self.levels.clone()
        }
    }

    fn check(&self, dataset: &Dataset) -> Result<()> {
        if dataset.record(&self.version).is_err() {
            return error(
                "not-frozen",
                format!(
                    "a study is made on a frozen version; `{}` is none",
                    self.version
                ),
            );
        }
        self.query.check()?;
        self.gates.iter().try_for_each(crate::Gate::check)?;
        let wrong = |why: String| error("invalid-option", why);
        let mut names = BTreeSet::new();
        for level in &self.levels {
            if !names.insert(&level.name) {
                return wrong(format!("two conditions are called `{}`", level.name));
            }
        }
        let o = &self.options;
        let share = |name: &str, v: f64| match (0.0..=1.0).contains(&v) {
            true => Ok(()),
            false => wrong(format!("{name} is between 0 and 1")),
        };
        o.costs.iter().try_for_each(|c| c.check())?;
        share("the overlap", o.objects.minimum_overlap)?;
        share("the coverage of a region", o.areas.minimum_coverage)?;
        for v in &o.objects.overlaps {
            share("an overlap of the average precision", *v)?;
        }
        if !(o.confidence.level > 0.0 && o.confidence.level < 1.0) {
            return wrong("the confidence level is between 0 and 1".into());
        }
        if o.confidence.resamples > 100_000 {
            return wrong("100000 resamples are the most".into());
        }
        if !(o.landmarks.threshold > 0.0 && o.landmarks.threshold.is_finite()) {
            return wrong("the distance of a landmark is above 0".into());
        }
        Ok(())
    }
}

impl StudyDefinition {
    /// The roles of the classes the predictions can have; `None` when that
    /// is not known before a run.
    fn sought(&self, schema: &AnnotationSchema) -> Option<BTreeSet<ClassRole>> {
        let Predictions::Workflow { outputs, .. } = &self.predictions else {
            return None;
        };
        let mut roles = BTreeSet::new();
        for rule in outputs {
            let named: Vec<&String> = match &rule.becomes {
                Target::Annotations { class, classes, .. } => {
                    class.iter().chain(classes.values().flatten()).collect()
                }
                // Measurements are compared among themselves.
                Target::Measurement { .. } | Target::Field { .. } => continue,
            };
            if named.is_empty() {
                return None;
            }
            roles.extend(named.iter().filter_map(|c| schema.class(c)).map(|c| c.role));
        }
        Some(roles)
    }
}

fn prepare(
    dataset: &Dataset,
    snapshot: &Snapshot,
    definition: &StudyDefinition,
    host: &RunHost,
    watch: &Watch<'_>,
) -> Result<Prepared> {
    let (registry, header) = (dataset.registry(), snapshot.header());
    let mut warnings = Vec::new();
    for level in &definition.levels {
        if !level.recipe.directional.is_empty() || !level.recipe.required.is_empty() {
            return error(
                "invalid-option",
                "`directional` and `required` choose among training images; a study changes \
                 every sample alike",
            );
        }
        for w in level.recipe.check(registry, &header.schema)? {
            warnings.push(format!("{}: {w}", level.name));
        }
    }
    for c in &definition.options.contributed {
        let metric = registry.data().find("metric", &c.metric)?;
        metric.check(&c.parameters)?;
    }
    let classes = [
        definition.options.objects.classes.iter(),
        definition.options.areas.classes.iter(),
        definition.options.abstentions.iter(),
    ];
    for class in classes
        .into_iter()
        .flatten()
        .chain(definition.options.acceptance.keys())
        .chain(definition.options.symmetry.keys())
    {
        if header.schema.class(class).is_none() {
            return error(
                "unknown-class",
                format!("the dataset has no class `{class}`"),
            );
        }
    }
    match &definition.predictions {
        Predictions::File { path } => {
            if definition.levels.iter().any(|l| !l.recipe.steps.is_empty()) {
                return error(
                    "invalid-option",
                    "predictions of a file are for the images as they are; changed images need a \
                     workflow",
                );
            }
            let file = dataset.root().join(path);
            let bytes = read(&file)?;
            let (found, mut notes) = predictions(&bytes, snapshot, registry, watch)?;
            warnings.append(&mut notes);
            Ok(Prepared {
                maker: Maker::File(found),
                resources: vec![ResourceLink {
                    kind: "predictions".into(),
                    name: file
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    version: None,
                    checksum: Some(format!("sha256:{}", digest(&bytes))),
                    path: Some(path.clone()),
                }],
                configuration: BTreeMap::new(),
                uses_model: false,
                role: None,
                warnings,
            })
        }
        Predictions::Workflow {
            path,
            setup,
            outputs,
            read,
            time_limit,
        } => {
            let mut source = WorkflowSource::load(&dataset.root().join(path))?;
            source.link.path = Some(path.clone());
            let mut host = host.clone();
            host.memory = definition.options.memory;
            if let Some(seconds) = time_limit {
                let limit = Duration::try_from_secs_f64(*seconds)
                    .map_err(|_| DataError::new("invalid-option", "the time limit is above 0"))?;
                let given = host.budget.max_duration;
                host.budget.max_duration = Some(given.map_or(limit, |g| g.min(limit)));
            }
            let workflow = PreparedWorkflow::new(&source, setup, registry, &host)?;
            check_readings(&workflow, outputs, read, snapshot)?;
            let mut configuration = workflow.configuration.clone();
            if let Some(role) = workflow.image_role() {
                configuration.insert("image_role".into(), role.into());
            }
            if let Some(seconds) = time_limit {
                configuration.insert("time_limit".into(), (*seconds).into());
            }
            if !workflow.fields.is_empty() {
                let fields: Vec<&str> = workflow.fields.iter().map(String::as_str).collect();
                warnings.push(format!(
                    "The workflow reads the metadata {}. Where one of them tells the expected \
                     result, this evaluation says nothing.",
                    fields.join(", ")
                ));
            }
            Ok(Prepared {
                resources: workflow.resources.clone(),
                uses_model: workflow.uses_model,
                role: workflow.image_role(),
                maker: Maker::Workflow(Box::new(workflow)),
                configuration,
                warnings,
            })
        }
    }
}

fn check_readings(
    workflow: &PreparedWorkflow,
    rules: &[OutputRule],
    read: &Readings,
    snapshot: &Snapshot,
) -> Result<()> {
    let single = [&read.score, &read.decision];
    let mut outputs: Vec<&ov_core::InterfaceId> = single
        .into_iter()
        .flatten()
        .chain(read.values.values())
        .map(|r: &ValueRule| &r.output)
        .collect();
    outputs.extend(read.pixel_score.iter().map(|p| &p.output));
    if !rules.is_empty() || outputs.is_empty() {
        workflow.check_rules(rules, snapshot.header())?;
    }
    for id in outputs {
        if !workflow.outputs.contains_key(id) {
            return error(
                "unknown-output",
                format!("the workflow has no output `{id}`"),
            );
        }
    }
    if let Some(p) = &read.pixel_score {
        bins(p)?;
    }
    Ok(())
}

fn bins(p: &PixelScore) -> Result<BinnedScores> {
    let count = p.bins.unwrap_or(512);
    if !(2..=65_536).contains(&count) {
        return error("invalid-option", "pixel scores need 2 to 65536 bins");
    }
    BinnedScores::new(p.lower, p.upper, count as usize)
        .map_err(|e| DataError::new("invalid-option", e.to_string()))
}

/// What another program found: a COCO result list, or a line per sample.
fn predictions(
    bytes: &[u8],
    snapshot: &Snapshot,
    registry: &Registry,
    watch: &Watch<'_>,
) -> Result<(BTreeMap<SampleId, SampleResult>, Vec<String>)> {
    let mut notes = Vec::new();
    let first = bytes.iter().find(|b| !b.is_ascii_whitespace());
    if first == Some(&b'[') {
        let file = coco_results(bytes, snapshot, Shapes::new(registry), watch)?;
        if let Some(first) = file.problems.first() {
            notes.push(format!(
                "{} results of the file could not be used; the first one: {}: {}",
                file.problems.len(),
                first.place,
                first.message
            ));
        }
        // The list has no place to say that a sample was not looked at.
        notes.push(
            "A result list does not tell an image without findings from one that was not \
             inspected; samples it does not name count as inspected."
                .into(),
        );
        let mut found = file.found;
        let mut all = BTreeMap::new();
        for id in snapshot.select(&ov_data::Query::default(), watch)? {
            let result = SampleResult {
                predicted: found.remove(&id).unwrap_or_default(),
                sample: id.clone(),
                ..SampleResult::default()
            };
            all.insert(id, result);
        }
        return Ok((all, notes));
    }
    let mut all = BTreeMap::new();
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let wrong = |why: String| {
            DataError::new(
                "invalid-predictions",
                format!("line {} of the predictions: {why}", i + 1),
            )
        };
        let mut line: serde_json::Value =
            serde_json::from_slice(line).map_err(|e| wrong(e.to_string()))?;
        // Another program knows what it found, not how a dataset counts it.
        let found = line.get_mut("predicted").and_then(|p| p.as_array_mut());
        for (i, a) in found.into_iter().flatten().enumerate() {
            if let Some(a) = a.as_object_mut() {
                a.entry("id")
                    .or_insert_with(|| format!("a{:06}", i + 1).into());
                a.entry("revision").or_insert_with(|| 1.into());
                a.entry("state").or_insert_with(|| "proposed".into());
                a.entry("source").or_insert_with(|| "model".into());
            }
        }
        let mut result: SampleResult =
            serde_json::from_value(line).map_err(|e| wrong(e.to_string()))?;
        snapshot.get(&result.sample).map_err(|e| wrong(e.message))?;
        for a in &result.predicted {
            if snapshot.header().schema.class(&a.class).is_none() {
                return Err(wrong(format!("there is no class `{}`", a.class)));
            }
            if let Some(g) = &a.geometry {
                Shapes::new(registry).value(g).map_err(wrong)?;
            }
        }
        result.level = 0;
        result.variation = None;
        if all.insert(result.sample.clone(), result).is_some() {
            return Err(wrong("the sample was there before".into()));
        }
    }
    Ok((all, notes))
}

/// Runs the samples of one condition.
struct Runner<'a> {
    snapshot: &'a Snapshot,
    definition: &'a StudyDefinition,
    judge: Judge<'a>,
    level: &'a Level,
    number: u32,
}

impl Runner<'_> {
    fn workflow(
        &self,
        workflow: &PreparedWorkflow,
        todo: &[Task],
        watch: &Watch<'_>,
        keep: impl Fn(SampleResult) + Sync,
    ) -> Result<()> {
        let reader = self.snapshot.reader();
        let sample = |t: &Task| self.snapshot.get(&t.sample);
        let finish = |t: &Task, run: Result<(Arc<Sample>, SampleRun)>| {
            keep(self.result(workflow, t, run));
        };
        if self.level.recipe.steps.is_empty() {
            workflow.each(reader, todo, watch, sample, finish)?;
        } else {
            let vary = |t: &Task, image: &Image| {
                let about = t.sample.as_str();
                let (changed, made) = self.level.recipe.apply(self.judge.registry, about, image)?;
                locked(&t.made).insert((image.width(), image.height()), made);
                Ok(changed)
            };
            workflow.each_varied(reader, todo, watch, sample, vary, finish)?;
        }
        Ok(())
    }

    fn result(
        &self,
        workflow: &PreparedWorkflow,
        task: &Task,
        run: Result<(Arc<Sample>, SampleRun)>,
    ) -> SampleResult {
        let mut out = SampleResult {
            sample: task.sample.clone(),
            level: self.number,
            ..SampleResult::default()
        };
        let (sample, run) = match run {
            Ok(found) => found,
            Err(e) => {
                out.state = state_of(&e);
                out.problems.push(problem(&e));
                return out;
            }
        };
        let size = sample
            .image(self.judge.role.as_deref())
            .map(|i| (i.width, i.height));
        out.variation = size.and_then(|s| locked(&task.made).remove(&s));
        // A run that took results from an earlier one says nothing about how
        // long it takes.
        out.duration_ms =
            (!workflow.reuses()).then_some(run.report.total_duration.as_secs_f64() * 1000.0);
        out.memory_bytes = run.memory_bytes;
        if run.report.status != RunStatus::Completed {
            (out.state, out.problems) = failure(&run);
            return out;
        }
        let Predictions::Workflow { outputs, read, .. } = &self.definition.predictions else {
            return out;
        };
        let seen = out.variation.as_ref().map(|v| (v.width, v.height));
        let header = self.snapshot.header();
        let made = workflow.convert(outputs, &run, &sample, seen, header);
        out.predicted = made
            .annotations
            .into_iter()
            .enumerate()
            .map(|(i, a)| annotation(i, a, workflow.uses_model))
            .collect();
        out.values = made.fields;
        out.problems = made.problems.into_iter().collect();
        let mut note = |e: DataError| out.problems.push(problem(&e));
        if let Some(rule) = &read.score {
            rule.number(&run).map_or_else(&mut note, |v| out.score = v);
        }
        if let Some(rule) = &read.decision {
            rule.text(&run).map_or_else(&mut note, |v| out.decision = v);
        }
        for (name, rule) in &read.values {
            match plain(rule, &run) {
                Ok(Some(v)) => {
                    out.values.insert(name.clone(), v);
                }
                Ok(None) => {}
                Err(e) => note(e),
            }
        }
        if let Some(rule) = &read.pixel_score {
            match self.pixels(rule, &run, &sample, out.variation.as_ref()) {
                Ok(p) => out.pixels = Some(p),
                Err(e) => note(e),
            }
        }
        if out.problems.iter().any(|p| p.code == "invalid-result") {
            out.state = RunState::Failed;
        } else if !out.problems.is_empty() {
            out.state = RunState::InvalidOutput;
        }
        out
    }

    /// Counts the scores of the pixels, those marked as defective apart.
    fn pixels(
        &self,
        rule: &PixelScore,
        run: &SampleRun,
        sample: &Sample,
        variation: Option<&Variation>,
    ) -> Result<BinnedScores> {
        let value = ValueRule {
            output: rule.output.clone(),
            value: rule.value.clone(),
        }
        .read(run)?;
        let Some(Value::Image(scores)) = value else {
            return error(
                "wrong-output-type",
                format!("`{}` is not an image of scores", rule.output),
            );
        };
        let (w, h) = self.judge.size(sample, variation);
        let spatial = scores.spatial();
        if &*spatial.frame != DEFAULT_IMAGE_FRAME {
            return error(
                "wrong-coordinate-frame",
                format!(
                    "the image of scores is in frame `{}`, not in that of the inspected image",
                    spatial.frame
                ),
            );
        }
        let map = spatial.to_frame;
        let in_place = map.is_translation() && map.tx == 0.0 && map.ty == 0.0;
        if in_place && (scores.width(), scores.height()) != (w, h) {
            return error(
                "raster-mismatch",
                format!(
                    "the image of scores has {} × {} pixels and does not say where they lie in \
                     the inspected image of {w} × {h}",
                    scores.width(),
                    scores.height()
                ),
            );
        }
        let Some(back) = map.inverse() else {
            return error("raster-mismatch", "the image of scores has no extent");
        };
        // A model sees the image at a size of its own. A pixel has the score
        // of the one it lies in, and the lowest where the model saw nothing:
        // a defect there was missed.
        let score_at = |x: u32, y: u32| {
            if in_place {
                return scores.scalar_at(x, y);
            }
            let (u, v) = back.apply(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let inside = u >= 0.0
                && v >= 0.0
                && u < f64::from(scores.width())
                && v < f64::from(scores.height());
            if inside {
                scores.scalar_at(u as u32, v as u32)
            } else {
                Some(rule.lower)
            }
        };
        let visible = self.level.recipe.minimum_visible();
        let (truth, _) = self.judge.truth(sample, variation, visible)?;
        let (defects, ignored) = self.judge.defects(&truth, (w, h))?;
        // 1: defective, 2: does not count.
        let mut marks = vec![0u8; w as usize * h as usize];
        defects.paint(&mut marks, 1);
        ignored.paint(&mut marks, 2);
        let mut out = bins(rule)?;
        for y in 0..h {
            for x in 0..w {
                let mark = marks[y as usize * w as usize + x as usize];
                if mark == 2 {
                    continue;
                }
                let Some(score) = score_at(x, y) else {
                    return error("wrong-output-type", "an image of scores has one channel");
                };
                out.add(score, mark == 1)
                    .map_err(|e| DataError::new("not-finite", e.to_string()))?;
            }
        }
        Ok(out)
    }
}

fn problem(e: &DataError) -> ConversionProblem {
    ConversionProblem {
        code: e.code.clone(),
        message: e.message.clone(),
    }
}

/// A number, a text or a truth value.
fn plain(rule: &ValueRule, run: &SampleRun) -> Result<Option<ov_core::data::FieldValue>> {
    Ok(match rule.read(run)? {
        None => None,
        Some(Value::Bool(v)) => Some(v.into()),
        Some(Value::Int(v)) => Some(v.into()),
        Some(Value::Float(_) | Value::Quantity(_)) => rule.number(run)?.map(Into::into),
        Some(_) => rule.text(run)?.map(|t| t.as_str().into()),
    })
}

/// Why a sample never got to run.
fn state_of(e: &DataError) -> RunState {
    match e.code.as_str() {
        "cancelled" => RunState::Cancelled,
        "file-missing"
        | "resource-changed"
        | "resource-corrupted"
        | "missing-image"
        | "invalid-image-reference" => RunState::MissingResource,
        code if code.starts_with("unsupported") => RunState::Unsupported,
        _ => RunState::Failed,
    }
}

/// Why a run that began gave no result.
fn failure(run: &SampleRun) -> (RunState, Vec<ConversionProblem>) {
    if run.report.status == RunStatus::Cancelled {
        return (RunState::Cancelled, Vec::new());
    }
    let first = run.report.nodes.iter().find_map(|n| n.error.as_ref());
    let state = match first {
        Some(e) if e.kind == NodeErrorKind::Budget => RunState::LimitExceeded,
        Some(e) if code_of(e).starts_with("unsupported") => RunState::Unsupported,
        Some(e) if e.kind == NodeErrorKind::Io => RunState::MissingResource,
        _ => RunState::Failed,
    };
    let code = first.map_or("run-failed", code_of).to_owned();
    let message = run.failure().unwrap_or_default();
    (state, vec![ConversionProblem { code, message }])
}

/// A prediction as an annotation, which is never ground truth.
fn annotation(number: usize, a: NewAnnotation, model: bool) -> Annotation {
    Annotation {
        id: ov_core::data::AnnotationId::numbered(number as u64 + 1),
        revision: 1,
        image: a.image,
        class: a.class,
        geometry: a.geometry,
        attributes: a.attributes,
        text: a.text,
        measurement: a.measurement,
        source: if model {
            Source::Model
        } else {
            Source::Classical
        },
        state: ReviewState::Proposed,
        score: a.score,
        difficult: false,
        locked: false,
        author: String::new(),
        created: String::new(),
        modified: String::new(),
        notes: Vec::new(),
        provenance: None,
    }
}

/// The stable code of a node's error, or its kind when it has none.
fn code_of(e: &ov_core::NodeError) -> &str {
    e.code.as_deref().unwrap_or(e.kind.code())
}
