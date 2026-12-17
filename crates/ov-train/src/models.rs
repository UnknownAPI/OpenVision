//! Models made of experiments (ADR 0071): what a backend exported, proven
//! to say in OpenVision what the trained network said, evaluated by studies
//! and approved by a person. They lie in `experiments/models/m0001` of a
//! dataset as ordinary model resources.
//!
//! Nothing here changes a workflow. A workflow names a model by its file and
//! checksum, and whoever is responsible for the workflow changes that.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ov_ai::preprocess::Preprocessing;
use ov_core::data::{Acceptance, ClassRole, DataError, ResourceLink, SampleId};
use ov_core::inference::{ModelArtifact, SessionOptions, contained as session_contained};
use ov_core::training::{
    Architecture, ExportJob, ExportTolerance, ExportedFile, ExportedModel, PreparedData,
    TrainingBackends, TrainingTask, WeightsFile, contained,
};
use ov_core::{HostSlice, InterfaceId, Registry, Tensor, TypeId, Value};
use ov_data::{
    Author, Dataset, InputSource, Numbered, OutputRule, PixelMeaning, Query, Result, RunHost,
    Target, Watch, WorkflowSetup, digest, error, now, pretty, read, read_json, replace,
};
use ov_engine::resource_files::{Overwrite, create_resource, starter_workflow};
use ov_engine::{Budget, Executor, RunOptions, Validity, Workflow, compile};
use ov_eval::{
    EvaluationOptions, Level, PixelScore, Predictions, Readings, Study, StudyDefinition,
    StudyStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::experiment::{Recorder, Status, Trial, architecture, store};
use crate::prepare::{Plan, Prepared, remove};

/// The folder with the models, among the experiments.
pub const MODELS: &str = "models";
const FORMAT: &str = "openvision.trained-model";
const FORMAT_VERSION: u32 = 1;
const FILE: &str = "model.json";
const WORKFLOW: &str = "try.ovwf.json";

/// How far a model has come. A training metric moves none of it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// A file exists. OpenVision could not run it yet, or it does not say
    /// what the network said.
    Exported,
    /// It runs here and says what the network said.
    Compatible,
    /// A study of samples it was not made with exists.
    Evaluated,
    /// A person released it. One version of a model at a time.
    Approved,
    Retired,
}

/// One step of a model's life.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub at: String,
    pub by: Author,
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub note: String,
}

/// How far two computations of one output are apart.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Difference {
    /// The largest one of a single number.
    pub largest: f64,
    /// What it was allowed to be; `None` for a variant, whose numbers are
    /// expected to differ.
    pub allowed: Option<f64>,
    /// The largest number the network itself gave.
    pub scale: f64,
}

/// What OpenVision found when it ran the model itself.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Verification {
    pub at: String,
    pub passed: bool,
    /// What ran it: the backend and its version.
    pub runtime: String,
    pub provider: Option<String>,
    /// Pictures whose prepared tensor was given to the model.
    pub pictures: u32,
    pub outputs: BTreeMap<String, Difference>,
    /// Pictures that went through the whole workflow from their original
    /// file.
    pub from_files: u32,
    /// How far the tensor the workflow made is from the one of the
    /// training.
    pub input: Option<Difference>,
    /// Of one inference, the median, on this computer.
    pub milliseconds: Option<f64>,
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

/// A study of the model.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub study: String,
    pub at: String,
    pub by: Author,
    /// The version of the dataset it is about.
    pub version: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// Of those, how many the model learned from or was chosen with.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub trained_with: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub chosen_with: u64,
    /// Whether the model itself was looked at, or an inspection that uses
    /// it.
    pub model_only: bool,
}

impl Evidence {
    pub fn independent(&self) -> bool {
        self.trained_with == 0 && self.chosen_with == 0
    }
}

/// Where a model comes from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MadeFrom {
    pub experiment: String,
    pub checkpoint: String,
    pub checkpoint_sha256: String,
    pub epoch: Option<u32>,
    pub backend: String,
    pub architecture: String,
    pub architecture_version: String,
    pub initialization: String,
    /// The frozen version it learned from.
    pub dataset: ResourceLink,
    /// Of the prepared data.
    pub data: String,
    /// The model this is a variant of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub model: Option<String>,
}

/// The file `model.json`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trained {
    pub format: String,
    pub format_version: u32,
    /// `m0001`, counted per dataset.
    pub id: String,
    pub created: String,
    pub by: Author,
    /// The identity of the model resource: the same for every version of
    /// one model.
    pub model: String,
    pub version: String,
    pub task: TrainingTask,
    /// `fp16` or `int8`; `None` for the model as it was trained.
    #[serde(default)]
    pub variant: Option<String>,
    pub from: MadeFrom,
    /// The model resource, from the folder of the dataset; `None` while no
    /// runtime of this OpenVision reads the file.
    pub resource: Option<String>,
    /// SHA-256 of the resource file, which names the checksums of every
    /// other file.
    pub resource_sha256: Option<String>,
    /// Of the model file.
    pub sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// An ordinary workflow that runs it, from the folder of the dataset.
    pub workflow: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub thresholds: BTreeMap<String, Json>,
    /// How far the file is from the network, as the backend found it.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub comparison: Json,
    /// Training samples that told the ranges of a quantised variant.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub calibration: Json,
    pub verification: Option<Verification>,
    pub evidence: Vec<Evidence>,
    pub stage: Stage,
    pub history: Vec<Step>,
}

/// A checkpoint that is to become a model.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    pub experiment: String,
    /// The best one when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub checkpoint: Option<String>,
    /// The identity of the model: `acme.connector_defects`. Versions of one
    /// model share it. Made of the dataset's name when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub model: Option<String>,
    /// Counted when left out: `1`, `2` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
}

/// A smaller or faster variant of a model.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantRequest {
    pub model: String,
    /// `fp16` or `int8`, when the architecture exports it.
    pub variant: String,
    /// Training pictures that tell the ranges of `int8`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub calibration: Option<u32>,
}

/// A study of a model on its own.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluateRequest {
    pub model: String,
    /// The frozen version; the one it learned from when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
    /// Which samples, usually a partition it has not seen.
    pub query: Query,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Level>>", optional))]
    pub levels: Vec<Level>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<EvaluationOptions>", optional))]
    pub options: EvaluationOptions,
}

/// A model and where it is.
#[derive(Clone, Debug)]
pub struct Candidate {
    folder: PathBuf,
    pub model: Trained,
}

fn shelf(dataset: &Dataset) -> PathBuf {
    store(dataset).join(MODELS)
}

const NUMBERS: Numbered = Numbered {
    letter: 'm',
    extension: "",
};

/// A name as part of a model id.
fn word(name: &str) -> String {
    let mut word = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            word.push(c);
        } else if !word.is_empty() && !word.ends_with('_') {
            word.push('_');
        }
    }
    let word = word.trim_end_matches('_');
    if word.is_empty() {
        "model".into()
    } else {
        word.into()
    }
}

/// What a model resource calls the task.
fn resource_task(task: TrainingTask) -> &'static str {
    match task {
        TrainingTask::Classification | TrainingTask::MultiLabel => "classification",
        TrainingTask::Detection | TrainingTask::RotatedDetection | TrainingTask::Pose => {
            "detection"
        }
        TrainingTask::SemanticSegmentation | TrainingTask::InstanceSegmentation => "segmentation",
        TrainingTask::Keypoints => "keypoints",
        TrainingTask::Text => "ocr",
        TrainingTask::Anomaly => "anomaly",
        TrainingTask::Embedding => "embedding",
    }
}

/// What the numbers of the answers mean, in their order.
fn labels(prepared: &Prepared) -> Vec<String> {
    let about = prepared.about();
    let classes = about.classes.iter().map(|c| c.id.clone());
    match about.task {
        TrainingTask::Text => about.characters.clone(),
        TrainingTask::Keypoints => about.points.clone(),
        // The first one is what belongs to no class.
        TrainingTask::SemanticSegmentation => std::iter::once("background".to_owned())
            .chain(classes)
            .collect(),
        TrainingTask::Anomaly | TrainingTask::Embedding => Vec::new(),
        _ => classes.collect(),
    }
}

impl Candidate {
    pub fn open(dataset: &Dataset, id: &str) -> Result<Self> {
        let folder = shelf(dataset).join(id);
        if !NUMBERS.is(id) || !folder.join(FILE).is_file() {
            return error("unknown-model", format!("there is no model `{id}`"));
        }
        let model: Trained = read_json(&folder.join(FILE))?;
        if model.format != FORMAT || model.format_version > FORMAT_VERSION {
            return error(
                "unsupported-format-version",
                format!("model `{id}` was written by a later OpenVision"),
            );
        }
        Ok(Self { folder, model })
    }

    /// The models of a dataset in their order.
    pub fn list(dataset: &Dataset) -> Vec<Self> {
        (NUMBERS.ids(&shelf(dataset)).iter())
            .filter_map(|id| Self::open(dataset, id).ok())
            .collect()
    }

    /// What exports left behind that ended with their program: folders
    /// without a model. None while something is being exported.
    pub fn unfinished(dataset: &Dataset) -> Vec<PathBuf> {
        let exporting = (Trial::list(dataset).iter())
            .any(|t| t.state().is_ok_and(|s| s.status == Status::Exporting));
        if exporting {
            return Vec::new();
        }
        let shelf = shelf(dataset);
        (NUMBERS.ids(&shelf).iter())
            .map(|id| shelf.join(id))
            .filter(|folder| !folder.join(FILE).exists())
            .collect()
    }

    pub fn id(&self) -> &str {
        &self.model.id
    }

    fn save(&self) -> Result<()> {
        replace(&self.folder.join(FILE), &pretty(&self.model)?)
    }

    fn step(&mut self, stage: Stage, by: &Author, note: String) {
        self.model.stage = stage;
        self.model.history.push(Step {
            at: now(),
            by: by.clone(),
            stage,
            note,
        });
    }

    /// Makes a model of a checkpoint, and runs it to see that it says the
    /// same.
    pub fn export(
        dataset: &Dataset,
        registry: &Arc<Registry>,
        request: &ExportRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        let trial = Trial::open(dataset, &request.experiment)?;
        let state = trial.state()?;
        at_rest(&trial, &state)?;
        for name in [&request.model, &request.version].into_iter().flatten() {
            plain(name)?;
        }
        let checkpoint = trial
            .checkpoint(&state, request.checkpoint.as_deref(), true)?
            .clone();
        let model = match &request.model {
            Some(m) => m.clone(),
            None => format!("trained.{}", word(&dataset.snapshot(None)?.header().name)),
        };
        let all = Self::list(dataset);
        let version = match &request.version {
            Some(v) => v.clone(),
            None => {
                let numbers = (all.iter())
                    .filter(|c| c.model.model == model && c.model.variant.is_none())
                    .filter_map(|c| c.model.version.parse::<u64>().ok());
                (numbers.max().unwrap_or(0) + 1).to_string()
            }
        };
        if (all.iter()).any(|c| c.model.model == model && c.model.version == version) {
            return error(
                "model-exists",
                format!("there is a version {version} of `{model}` already"),
            );
        }
        let definition = trial.definition();
        let backends = registry.training_backends();
        let (_, a) = architecture(backends, &definition.backend, &definition.architecture)?;
        let (recorder, state) =
            Recorder::begin(&trial, watch, Status::Exporting, |s| at_rest(&trial, s))?;
        let done = recorder.beating(|| {
            let (plan, prepared) = trial.prepared(dataset, &a)?;
            dataset.select_training(&plan.choice, by, watch)?;
            let (id, folder) = NUMBERS.take(&shelf(dataset))?;
            let out = folder.join("export");
            let job = ExportJob {
                job: trial.job(&a, &prepared, &out, &state)?,
                checkpoint: WeightsFile {
                    file: absolute(&trial.checkpoint_path(&checkpoint.file)?),
                    sha256: Some(checkpoint.sha256.clone()),
                },
                variant: None,
                source: None,
                calibration: None,
            };
            let from = MadeFrom {
                experiment: trial.id().into(),
                checkpoint: checkpoint.file.clone(),
                checkpoint_sha256: checkpoint.sha256.clone(),
                epoch: checkpoint.epoch,
                backend: definition.backend.clone(),
                architecture: a.id.clone(),
                architecture_version: a.version.clone(),
                initialization: job.job.initialization.id.clone(),
                dataset: prepared.contract.dataset.clone(),
                data: prepared.checksum.clone(),
                model: None,
            };
            let made = New {
                dataset,
                id,
                folder: folder.clone(),
                model,
                version,
                from,
                by,
            };
            let candidate = made.make(backends, &a, &job, &prepared, &recorder);
            let candidate =
                candidate.and_then(|c| c.publish(dataset, registry, &plan, &prepared, watch));
            if candidate.is_err() {
                let _ = remove(&folder);
            }
            candidate
        });
        let done = recorder.reason(done);
        // What was trained stays trained, whatever became of the export.
        match done {
            Ok(candidate) => {
                recorder.finish(Ok(()), Status::Exported)?;
                Ok(candidate)
            }
            Err(e) => {
                recorder.back(state.status, Some(&e))?;
                Err(e)
            }
        }
    }

    /// A variant of a model, as a model of its own.
    pub fn variant(
        dataset: &Dataset,
        registry: &Arc<Registry>,
        request: &VariantRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        let source = Self::open(dataset, &request.model)?;
        let m = &source.model;
        if m.variant.is_some() {
            return error(
                "wrong-model",
                format!(
                    "`{}` is a variant itself: name the model it was made of",
                    m.id
                ),
            );
        }
        let trial = Trial::open(dataset, &m.from.experiment)?;
        at_rest(&trial, &trial.state()?)?;
        plain(&request.variant)?;
        let backends = registry.training_backends();
        let (_, a) = architecture(backends, &m.from.backend, &m.from.architecture)?;
        let version = format!("{}-{}", m.version, request.variant);
        if (Self::list(dataset).iter())
            .any(|c| c.model.model == m.model && c.model.version == version)
        {
            return error(
                "model-exists",
                format!("there is a version {version} of `{}` already", m.model),
            );
        }
        let (recorder, state) =
            Recorder::begin(&trial, watch, Status::Exporting, |s| at_rest(&trial, s))?;
        let done = recorder.beating(|| {
            let (plan, prepared) = trial.prepared(dataset, &a)?;
            dataset.select_training(&plan.choice, by, watch)?;
            let (id, folder) = NUMBERS.take(&shelf(dataset))?;
            let job = ExportJob {
                job: trial.job(&a, &prepared, &folder.join("export"), &state)?,
                checkpoint: WeightsFile {
                    file: absolute(&trial.checkpoint_path(&m.from.checkpoint)?),
                    sha256: Some(m.from.checkpoint_sha256.clone()),
                },
                variant: Some(request.variant.clone()),
                source: Some(absolute(&source.folder.join("export"))),
                calibration: request.calibration,
            };
            let made = New {
                dataset,
                id,
                folder: folder.clone(),
                model: m.model.clone(),
                version,
                from: MadeFrom {
                    model: Some(m.id.clone()),
                    ..m.from.clone()
                },
                by,
            };
            let candidate = made.make(backends, &a, &job, &prepared, &recorder);
            let candidate =
                candidate.and_then(|c| c.publish(dataset, registry, &plan, &prepared, watch));
            if candidate.is_err() {
                let _ = remove(&folder);
            }
            candidate
        });
        let done = recorder.reason(done);
        recorder.back(state.status, done.as_ref().err())?;
        done
    }

    fn exported(&self) -> Result<ExportedModel> {
        read_json(&self.folder.join("export").join("openvision-export.json"))
    }

    /// Makes the model resource and its workflow, and runs both. A model no
    /// runtime here can read stays as it is, with the reason.
    fn publish(
        mut self,
        dataset: &Dataset,
        registry: &Arc<Registry>,
        plan: &Plan,
        prepared: &Prepared,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        let export = self.exported()?;
        let m = &self.model;
        let last = m.model.rsplit('.').next().unwrap_or("model");
        let stem = format!("{last}-{}", m.version);
        let resource = self
            .folder
            .join(format!("{stem}{}", ov_ai::resource::SUFFIX));
        let constants: BTreeMap<&str, &str> = (export.resources.iter())
            .map(|(n, f)| (n.as_str(), f.file.as_str()))
            .collect();
        let variant = m
            .variant
            .as_ref()
            .map_or(String::new(), |v| format!(", {v}"));
        let options = json!({
            "id": m.model, "version": m.version,
            "name": format!("{} {}{variant}", m.model, m.version),
            "description": format!("{} trained with `{}`.", m.task.name(), m.from.architecture),
            "task": resource_task(m.task),
            "labels": labels(prepared),
            "licence": "",
            "source": format!("experiment {} of dataset {}", m.from.experiment, m.from.dataset.name),
            "author": m.by.name,
            "created": m.created,
            "training_data": format!(
                "{} {} ({})", m.from.dataset.name,
                m.from.dataset.version.as_deref().unwrap_or_default(),
                m.from.dataset.checksum.as_deref().unwrap_or_default(),
            ),
            "notes": format!(
                "checkpoint sha256:{}; initialization {}; prepared data {}",
                m.from.checkpoint_sha256, m.from.initialization, m.from.data
            ),
            "preprocessing": preprocessing(plan, &export),
            "postprocessing": export.decoder,
            "constant_inputs": constants,
        });
        let source = self.folder.join("export").join(&export.model.file);
        let mut check = Verification {
            at: now(),
            ..Verification::default()
        };
        match create_resource(registry, &source, &options, &resource, Overwrite::Replace) {
            Ok(_) => {
                let place = |p: &Path| -> String {
                    let inside = p.strip_prefix(dataset.root()).unwrap_or(p);
                    inside.to_string_lossy().replace('\\', "/")
                };
                let name = resource.file_name().unwrap_or_default().to_string_lossy();
                let workflow = starter_workflow(registry, &resource, &name)
                    .map_err(|e| DataError::new(e.code, e.message))?;
                let file = self.folder.join(WORKFLOW);
                replace(&file, &pretty(&workflow)?)?;
                self.model.resource = Some(place(&resource));
                self.model.resource_sha256 = Some(digest(&read(&resource)?));
                self.model.workflow = Some(place(&file));
                self.verify(dataset, registry, &export, prepared, &mut check, watch)?;
            }
            Err(e) => check.problems.push(format!("{}: {}", e.code, e.message)),
        }
        check.passed = check.problems.is_empty();
        if check.passed {
            let by = self.model.by.clone();
            self.step(Stage::Compatible, &by, String::new());
        }
        self.model.verification = Some(check);
        self.save()?;
        Ok(self)
    }

    /// Tries again what [`Candidate::export`] could not prove: with a
    /// runtime that was missing, for example.
    pub fn verify_again(
        mut self,
        dataset: &Dataset,
        registry: &Arc<Registry>,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        if self.model.stage > Stage::Compatible {
            return error(
                "wrong-stage",
                format!("`{}` is beyond this already", self.id()),
            );
        }
        let trial = Trial::open(dataset, &self.model.from.experiment)?;
        let definition = trial.definition();
        let backends = registry.training_backends();
        let (_, a) = architecture(backends, &definition.backend, &definition.architecture)?;
        let (plan, prepared) = trial.prepared(dataset, &a)?;
        self.model.stage = Stage::Exported;
        self.publish(dataset, registry, &plan, &prepared, watch)
    }

    fn verify(
        &self,
        dataset: &Dataset,
        registry: &Arc<Registry>,
        export: &ExportedModel,
        prepared: &Prepared,
        check: &mut Verification,
        watch: &Watch<'_>,
    ) -> Result<()> {
        let mut export = export.clone();
        // A variant is compared with what the trained network said.
        let mut folder = self.folder.join("export");
        let strict = self.model.variant.is_none();
        if let (Some(of), true) = (&self.model.from.model, export.references.is_empty()) {
            let source = Self::open(dataset, of)?;
            export.references = source.exported()?.references;
            folder = source.folder.join("export");
        }
        let tensor = |f: &ExportedFile| -> Result<Tensor> {
            let bytes = read(&folder.join(&f.file))?;
            if digest(&bytes) != f.sha256 {
                return error("file-changed", format!("`{}` was changed", f.file));
            }
            Tensor::from_npy(&bytes).map_err(|e| DataError::new(e.code(), e.to_string()))
        };
        let mut given = Vec::new();
        for r in &export.references {
            let outputs = (r.outputs.iter())
                .map(|(n, f)| Ok((n.clone(), Numbers::of(&tensor(f)?)?)))
                .collect::<Result<BTreeMap<_, _>>>()?;
            given.push((r.sample.clone(), tensor(&r.input)?, outputs));
        }
        if given.is_empty() {
            check
                .problems
                .push("the backend gave no answers to compare with".into());
            return Ok(());
        }
        let judge = Judge {
            tolerance: strict.then_some(export.tolerance),
            ranked: &export.ranked,
        };
        self.answers(registry, &export, &given, &judge, check, watch)?;
        self.whole(
            dataset, registry, &given, prepared, &judge, &export, check, watch,
        )
    }

    /// Gives the model the tensors the network had.
    fn answers(
        &self,
        registry: &Arc<Registry>,
        export: &ExportedModel,
        given: &[(String, Tensor, BTreeMap<String, Numbers>)],
        judge: &Judge<'_>,
        check: &mut Verification,
        watch: &Watch<'_>,
    ) -> Result<()> {
        let failed = |e: ov_core::inference::InferenceError| DataError::new(e.code, e.message);
        let folder = self.folder.join("export");
        let backends = registry.inference_backends();
        let artifact: ModelArtifact =
            ov_ai::read_model(&folder.join(&export.model.file), "", &backends).map_err(failed)?;
        let chosen = backends.select("", &artifact.format).map_err(failed)?;
        check.runtime = format!("{} {}", chosen.description.id, chosen.description.version);
        let options = SessionOptions {
            device: "cpu".into(),
            ..SessionOptions::default()
        };
        let backend = chosen.backend.clone();
        let mut session = session_contained("prepare", || backend.prepare(&artifact, &options))
            .and_then(|r| r)
            .map_err(failed)?;
        check.provider = session.execution().provider;
        let mut constants = BTreeMap::new();
        for (name, f) in &export.resources {
            let t = Tensor::from_npy(&read(&folder.join(&f.file))?)
                .map_err(|e| DataError::new(e.code(), e.to_string()))?;
            constants.insert(name.clone(), t);
        }
        let mut times = Vec::new();
        for (i, (_, input, expected)) in given.iter().enumerate() {
            watch.step(i as u64, given.len() as u64)?;
            let mut inputs = constants.clone();
            inputs.insert(export.input.clone(), input.clone());
            let cancel = watch.cancel;
            let mut run = || {
                let begun = Instant::now();
                let out = session_contained("run", || session.run(&inputs, cancel))
                    .and_then(|r| r)
                    .map_err(failed)?;
                Ok::<_, DataError>((out, begun.elapsed().as_secs_f64() * 1e3))
            };
            let (out, _) = run()?;
            times.push(run()?.1);
            let found = (out.iter())
                .map(|(n, t)| Ok((n.clone(), Numbers::of(t)?)))
                .collect::<Result<BTreeMap<_, _>>>()?;
            if i == 0 {
                let missing = expected.keys().filter(|n| !found.contains_key(*n));
                (check.problems).extend(missing.map(|n| format!("the file has no output `{n}`")));
                if expected.is_empty() {
                    (check.problems).push("the backend gave no answers to compare with".into());
                }
            }
            judge.compare(expected, &found, &mut check.outputs, &mut check.problems);
            check.pictures += 1;
        }
        times.sort_by(f64::total_cmp);
        check.milliseconds = times.get(times.len() / 2).copied();
        Ok(())
    }

    /// Runs the workflow on the original files.
    #[allow(clippy::too_many_arguments)]
    fn whole(
        &self,
        dataset: &Dataset,
        registry: &Arc<Registry>,
        given: &[(String, Tensor, BTreeMap<String, Numbers>)],
        prepared: &Prepared,
        judge: &Judge<'_>,
        export: &ExportedModel,
        check: &mut Verification,
        watch: &Watch<'_>,
    ) -> Result<()> {
        let trial = Trial::open(dataset, &self.model.from.experiment)?;
        let snapshot = dataset.version(&trial.definition().data.version)?;
        let role = trial.definition().picture.image.clone();
        let about = prepared.about();
        let mut files = Vec::new();
        for (i, (id, ..)) in given.iter().enumerate() {
            let sample = snapshot.get(&SampleId::from(id.as_str())).ok();
            if let Some(s) = sample {
                let image = match &role {
                    Some(role) => s.images.iter().find(|i| &i.role == role),
                    None => s.images.first(),
                };
                if let Some(image) = image {
                    files.push((i, snapshot.reader().image_file(image)?, true));
                    continue;
                }
            }
            // A line of a larger picture, or a variation: no file shows it
            // alone but the prepared one.
            let of = |s: &&ov_core::training::PreparedSample| &s.id == id;
            let all = about.parts.validation.iter().chain(&about.parts.training);
            if let Some(s) = all.clone().find(of) {
                files.push((i, prepared.folder().join(&s.image), false));
            }
        }
        if files.iter().any(|f| !f.2) {
            check.notes.push(
                "pictures that are part of a larger one were taken as they were prepared".into(),
            );
        }
        let n = &about.normalization;
        let least = n.std.iter().copied().fold(f64::INFINITY, f64::min);
        // Grey is rounded to whole numbers once more than in an inspection.
        let allowed = if n.channels == "gray" {
            1.01 * n.scale / least
        } else {
            1e-5
        };
        let mut input = Difference {
            allowed: Some(allowed),
            ..Difference::default()
        };
        let path = self.folder.join(WORKFLOW);
        let workflow =
            Workflow::load(&path).map_err(|e| DataError::new("invalid-workflow", e.to_string()))?;
        let compiled = compile(&workflow, registry);
        let Some(program) = compiled.plan else {
            let first = compiled.diagnostics.iter().find(|d| d.is_error());
            check.problems.push(format!(
                "its workflow has errors: {}",
                first.map(ToString::to_string).unwrap_or_default()
            ));
            return Ok(());
        };
        let mut executor = Executor::new(program)
            .map_err(|e| DataError::new("invalid-workflow", e.to_string()))?;
        let options = RunOptions {
            base_dir: self.folder.clone(),
            cancel: watch.cancel.clone(),
            budget: Budget::default(),
            ..RunOptions::default()
        };
        let port =
            |id: &str| InterfaceId::new(id).map_err(|e| DataError::new("internal", e.to_string()));
        let mut raw = BTreeMap::new();
        for (name, output) in export.decoder["outputs"].as_object().into_iter().flatten() {
            let output = output.as_str().unwrap_or_default().to_owned();
            raw.insert(output, port(&format!("raw_{name}"))?);
        }
        let (tensor, picture) = (port("input_tensor")?, port("image_path")?);
        for (i, file, _) in files {
            watch.step(i as u64, given.len() as u64)?;
            let text = absolute(&file);
            let inputs = BTreeMap::from([(picture.clone(), Value::from(text.as_str()))]);
            let report = executor.run(&inputs, &options);
            let bad = report.outputs.values().find_map(|o| match &o.validity {
                Validity::Invalid { reason } => Some(reason.clone()),
                Validity::Valid => None,
            });
            if let Some(reason) = bad {
                let error = report.nodes.iter().find_map(|n| n.error.as_ref());
                check.problems.push(match error {
                    Some(e) => format!("its workflow failed: {e}"),
                    None => format!("its workflow gave no result: {reason}"),
                });
                return Ok(());
            }
            let value = |id: &InterfaceId| match report.outputs.get(id)?.value.as_ref()? {
                Value::Tensor(t) => Some(t.clone()),
                _ => None,
            };
            let (_, expected, answers) = &given[i];
            let Some(seen) = value(&tensor) else {
                return error("internal", "the workflow publishes no tensor");
            };
            let before = input.largest;
            measure(
                &Numbers::of(expected)?,
                &Numbers::of(&seen)?,
                &mut input,
                &mut check.problems,
                "the picture",
            );
            check.from_files += 1;
            // Another input gives other answers: only those of the same one
            // are compared.
            if input.largest > before.max(1e-5) {
                continue;
            }
            let mut found = BTreeMap::new();
            for (output, id) in &raw {
                if let Some(t) = value(id) {
                    found.insert(output.clone(), Numbers::of(&t)?);
                }
            }
            judge.compare(answers, &found, &mut check.outputs, &mut check.problems);
        }
        if input.largest > allowed {
            check.problems.push(format!(
                "an inspection gives the model other numbers than the training did: they differ \
                 by up to {}",
                input.largest
            ));
        }
        check.input = Some(input);
        check.problems.dedup();
        Ok(())
    }

    /// Runs a study of the model on its own, and adds it to the evidence.
    pub fn evaluate(
        &mut self,
        dataset: &Dataset,
        request: &EvaluateRequest,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Evidence> {
        let definition = self.study(dataset, request)?;
        let mut study = Study::create(dataset, definition, dataset.root(), host, by, watch)?;
        study.run(dataset, host, watch)?;
        self.add_evidence(dataset, &study.record().id.clone(), by)
    }

    /// The study [`Candidate::evaluate`] makes.
    pub fn study(&self, dataset: &Dataset, request: &EvaluateRequest) -> Result<StudyDefinition> {
        let m = &self.model;
        let Some(workflow) = (m.workflow.clone()).filter(|_| m.stage != Stage::Exported) else {
            return error(
                "not-compatible",
                format!("`{}` does not run in this OpenVision yet", m.id),
            );
        };
        let trial = Trial::open(dataset, &m.from.experiment)?;
        let trained_with = || trial.definition().data.version.clone();
        let version = request.version.clone().unwrap_or_else(trained_with);
        let contract = trial.contract()?;
        let rules = Rules::of(m, &contract)?;
        let role = trial.definition().picture.image.clone();
        let picture = InterfaceId::new("image_path")
            .map_err(|e| DataError::new("internal", e.to_string()))?;
        let mut options = request.options.clone();
        if m.task == TrainingTask::RotatedDetection {
            // It learns how things lie, not which end is the front.
            for c in &contract.classes {
                options.symmetry.entry(c.id.clone()).or_insert(2);
            }
        }
        Ok(StudyDefinition {
            name: format!("{} {}", m.model, m.version),
            objective: format!("What model {} is worth on its own.", m.id),
            version,
            query: request.query.clone(),
            predictions: Predictions::Workflow {
                path: workflow,
                setup: WorkflowSetup {
                    inputs: BTreeMap::from([(picture, InputSource::Image { role })]),
                    ..WorkflowSetup::default()
                },
                outputs: rules.outputs,
                read: rules.read,
                time_limit: None,
            },
            levels: request.levels.clone(),
            options,
            gates: Vec::new(),
        })
    }

    /// How the model is asked about a sample: its workflow, the output that
    /// is a number, and the limit it suggests for that number.
    pub(crate) fn asked(
        &self,
        dataset: &Dataset,
    ) -> Result<(Predictions, Option<ov_data::ValueRule>, Option<f64>)> {
        let request = EvaluateRequest {
            model: self.model.id.clone(),
            version: None,
            query: Query::default(),
            levels: Vec::new(),
            options: EvaluationOptions::default(),
        };
        let definition = self.study(dataset, &request)?;
        let number = match self.model.task {
            TrainingTask::Anomaly | TrainingTask::Text => "score",
            TrainingTask::SemanticSegmentation => "confidence",
            _ => return Ok((definition.predictions, None, None)),
        };
        let output =
            InterfaceId::new(number).map_err(|e| DataError::new("internal", e.to_string()))?;
        let limit = self
            .model
            .thresholds
            .get("image_threshold")
            .and_then(Json::as_f64);
        let number = ov_data::ValueRule {
            output,
            value: None,
        };
        Ok((definition.predictions, Some(number), limit))
    }

    /// Adds a completed study of a workflow that uses the model. Only one
    /// about samples the model was not made with makes it an evaluated one.
    pub fn add_evidence(
        &mut self,
        dataset: &Dataset,
        study: &str,
        by: &Author,
    ) -> Result<Evidence> {
        if self.model.stage == Stage::Exported {
            return error(
                "not-compatible",
                "the model does not run in this OpenVision",
            );
        }
        let study = Study::open(dataset, study)?;
        let r = study.record();
        if r.status != StudyStatus::Completed {
            return error("study-incomplete", format!("`{}` is not complete", r.id));
        }
        let wanted = self
            .model
            .resource_sha256
            .as_ref()
            .map(|s| format!("sha256:{s}"));
        if !(r.resources.iter()).any(|l| l.checksum.is_some() && l.checksum == wanted) {
            return error(
                "wrong-study",
                format!("the workflow of `{}` does not use `{}`", r.id, self.id()),
            );
        }
        let trial = Trial::open(dataset, &self.model.from.experiment)?;
        let used = trial.samples()?;
        let snapshot = study.snapshot(dataset)?;
        let ids = ov_data::unwatched(|w| study.samples(&snapshot, w))?;
        let among =
            |set: &BTreeSet<String>| ids.iter().filter(|i| set.contains(i.as_str())).count() as u64;
        let alone = match (&r.definition.predictions, &self.model.workflow) {
            (Predictions::Workflow { path, .. }, Some(w)) => path == w,
            _ => false,
        };
        let evidence = Evidence {
            study: r.id.clone(),
            at: now(),
            by: by.clone(),
            version: r.definition.version.clone(),
            samples: r.samples,
            partitions: r.partitions.clone(),
            trained_with: among(&used.training),
            chosen_with: among(&used.validation),
            model_only: alone,
        };
        self.model.evidence.retain(|e| e.study != evidence.study);
        self.model.evidence.push(evidence.clone());
        if evidence.independent() && self.model.stage == Stage::Compatible {
            self.step(Stage::Evaluated, by, format!("study {}", evidence.study));
        }
        self.save()?;
        Ok(evidence)
    }

    /// Releases the model; the version approved before is retired. Going
    /// back to an earlier version is approving it again.
    pub fn approve(&mut self, dataset: &Dataset, by: &Author, note: &str) -> Result<()> {
        person(by, "approves a model")?;
        let m = &self.model;
        let before = m.history.iter().any(|s| s.stage == Stage::Approved);
        let ready = match m.stage {
            Stage::Evaluated => true,
            Stage::Retired => before,
            _ => false,
        };
        if !ready {
            return error(
                "not-evaluated",
                match m.stage {
                    Stage::Approved => format!("`{}` is approved already", m.id),
                    Stage::Retired => format!("`{}` was retired without ever being approved", m.id),
                    _ => format!(
                        "`{}` has no completed study of samples it was not made with",
                        m.id
                    ),
                },
            );
        }
        self.intact(dataset)?;
        for mut other in Self::list(dataset) {
            if other.model.model == self.model.model && other.model.stage == Stage::Approved {
                other.step(Stage::Retired, by, format!("{} took its place", self.id()));
                other.save()?;
            }
        }
        self.step(Stage::Approved, by, note.into());
        self.save()
    }

    pub fn retire(&mut self, by: &Author, note: &str) -> Result<()> {
        person(by, "retires a model")?;
        if self.model.stage == Stage::Retired {
            return error("wrong-stage", format!("`{}` is retired already", self.id()));
        }
        self.step(Stage::Retired, by, note.into());
        self.save()
    }

    /// Whether its files are those that were proven and evaluated.
    pub fn intact(&self, dataset: &Dataset) -> Result<()> {
        let changed = || {
            DataError::new(
                "model-changed",
                format!("the files of `{}` changed", self.id()),
            )
        };
        let (Some(file), Some(sha256)) = (&self.model.resource, &self.model.resource_sha256) else {
            return error("not-compatible", "it has no model resource");
        };
        let path = dataset.root().join(file);
        if &digest(&read(&path)?) != sha256 {
            return Err(changed());
        }
        // Reading it verifies every file it names.
        ov_core::read_resource(&ov_ai::resource::format(), &path).map_err(|_| changed())?;
        Ok(())
    }

    /// Deletes a model that is not approved. The experiment stays.
    pub fn delete(self, by: &Author) -> Result<()> {
        person(by, "deletes a model")?;
        if self.model.stage == Stage::Approved {
            return error("model-approved", "retire it first: it is approved");
        }
        remove(&self.folder)
    }
}

/// The approved version of every model.
pub fn approved(dataset: &Dataset) -> BTreeMap<String, Candidate> {
    (Candidate::list(dataset).into_iter())
        .filter(|c| c.model.stage == Stage::Approved)
        .map(|c| (c.model.model.clone(), c))
        .collect()
}

fn person(by: &Author, what: &str) -> Result<()> {
    if by.agent {
        return error("person-required", format!("only a person {what}"));
    }
    Ok(())
}

fn absolute(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    path.to_string_lossy().into_owned()
}

/// What an inspection does with a picture. The model names its input.
fn preprocessing(plan: &Plan, export: &ExportedModel) -> Json {
    let mut spec = plan.preprocessing();
    spec["input"] = export.input.clone().into();
    debug_assert!(Preprocessing::parse(&spec).is_ok());
    spec
}

struct New<'a> {
    dataset: &'a Dataset,
    id: String,
    folder: PathBuf,
    model: String,
    version: String,
    from: MadeFrom,
    by: &'a Author,
}

impl New<'_> {
    /// Lets the backend export, and looks at what it left.
    fn make(
        self,
        backends: &TrainingBackends,
        a: &Architecture,
        job: &ExportJob,
        prepared: &Prepared,
        recorder: &Recorder<'_>,
    ) -> Result<Candidate> {
        let out = self.folder.join("export");
        std::fs::create_dir_all(&out)
            .map_err(|e| DataError::new("io", format!("cannot create a folder: {e}")))?;
        let backend = backends.get(&self.from.backend)?.clone();
        let weights = job.job.initialization.weights.as_ref();
        crate::transfer::check(self.dataset, &*backend, prepared, weights)?;
        let export = contained(&self.from.backend, || {
            backend.export(job, prepared, recorder)
        })?;
        let files = (export.resources.values()).chain([&export.model]);
        let answers = (export.references.iter()).flat_map(|r| r.outputs.values().chain([&r.input]));
        for f in files.chain(answers) {
            let sound = (Path::new(&f.file).components())
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            if !sound || f.file.contains(':') {
                return error(
                    "invalid-answer",
                    format!("`{}` is no file of an export", f.file),
                );
            }
            if digest(&read(&out.join(&f.file))?) != f.sha256 {
                return error(
                    "invalid-answer",
                    format!("`{}` is not what the backend said it wrote", f.file),
                );
            }
        }
        replace(&out.join("openvision-export.json"), &pretty(&export)?)?;
        let model = Trained {
            format: FORMAT.into(),
            format_version: FORMAT_VERSION,
            id: self.id,
            created: now(),
            by: self.by.clone(),
            model: self.model,
            version: self.version,
            task: prepared.about().task,
            variant: job.variant.clone(),
            from: self.from,
            resource: None,
            resource_sha256: None,
            sha256: export.model.sha256.clone(),
            bytes: export.model.bytes,
            workflow: None,
            thresholds: export.thresholds.clone(),
            comparison: export.comparison.clone(),
            calibration: export.calibration.clone(),
            verification: None,
            evidence: Vec::new(),
            stage: Stage::Exported,
            history: Vec::new(),
        };
        let mut candidate = Candidate {
            folder: self.folder,
            model,
        };
        candidate.step(Stage::Exported, self.by, format!("{} {}", a.id, a.version));
        candidate.save()?;
        Ok(candidate)
    }
}

/// Whether a model can be made of an experiment now.
fn at_rest(trial: &Trial, state: &crate::experiment::State) -> Result<()> {
    if state.status.active() {
        return error(
            "experiment-busy",
            format!("`{}` is being worked on", trial.id()),
        );
    }
    if !state.status.trained() {
        return error(
            "not-trained",
            format!("`{}` was not trained to its end", trial.id()),
        );
    }
    Ok(())
}

/// A name that becomes part of the name of a file.
fn plain(name: &str) -> Result<()> {
    let first = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    let rest = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c));
    if first && rest && name.len() <= 100 {
        return Ok(());
    }
    error(
        "invalid-name",
        format!("`{name}`: letters, digits and `. - _ +` only, and no more than 100 of them"),
    )
}

/// The numbers of a tensor, whatever their kind.
struct Numbers {
    shape: Vec<usize>,
    values: Vec<f64>,
}

impl Numbers {
    fn of(t: &Tensor) -> Result<Self> {
        let t = t
            .contiguous()
            .map_err(|e| DataError::new(e.code(), e.to_string()))?;
        macro_rules! all {
            ($v:expr) => {
                $v.iter().map(|v| *v as f64).collect()
            };
        }
        let values = match t.as_host_slice() {
            Some(HostSlice::Bool(v)) => v.iter().map(|v| f64::from(u8::from(*v))).collect(),
            Some(HostSlice::U8(v)) => all!(v),
            Some(HostSlice::I8(v)) => all!(v),
            Some(HostSlice::U16(v)) => all!(v),
            Some(HostSlice::I16(v)) => all!(v),
            Some(HostSlice::U32(v)) => all!(v),
            Some(HostSlice::I32(v)) => all!(v),
            Some(HostSlice::U64(v)) => all!(v),
            Some(HostSlice::I64(v)) => all!(v),
            Some(HostSlice::F32(v)) => all!(v),
            Some(HostSlice::F64(v)) => v.to_vec(),
            _ => {
                return error(
                    "unsupported-element",
                    format!("a tensor of {} is not compared", t.element()),
                );
            }
        };
        Ok(Self {
            shape: t.shape().to_vec(),
            values,
        })
    }

    fn rows(&self) -> impl Iterator<Item = &[f64]> {
        let rows = self.shape.first().copied().unwrap_or(1).max(1);
        self.values.chunks((self.values.len() / rows).max(1))
    }

    fn pick(&self, rows: &[usize]) -> Self {
        let all: Vec<&[f64]> = self.rows().collect();
        let mut shape = self.shape.clone();
        if let Some(n) = shape.first_mut() {
            *n = rows.len();
        }
        Self {
            shape,
            values: rows
                .iter()
                .filter_map(|r| all.get(*r))
                .flat_map(|r| r.iter().copied())
                .collect(),
        }
    }
}

/// Adds how far `b` is from `a`.
fn measure(
    a: &Numbers,
    b: &Numbers,
    into: &mut Difference,
    problems: &mut Vec<String>,
    what: &str,
) {
    if a.shape != b.shape {
        problems.push(format!(
            "{what} has the shape {:?} and should have {:?}",
            b.shape, a.shape
        ));
        return;
    }
    let mut apart = 0;
    for (x, y) in a.values.iter().zip(&b.values) {
        if x == y || (x.is_nan() && y.is_nan()) {
            // Equal, infinite ones included.
        } else if x.is_finite() && y.is_finite() {
            into.largest = into.largest.max((x - y).abs());
        } else {
            // That is no distance, whatever a tolerance allows.
            apart += 1;
        }
        if x.is_finite() {
            into.scale = into.scale.max(x.abs());
        }
    }
    if apart > 0 {
        problems.push(format!(
            "{what} has {apart} values that are no numbers on one side only"
        ));
    }
}

struct Judge<'a> {
    /// `None`: the differences are written down, not judged.
    tolerance: Option<ExportTolerance>,
    ranked: &'a str,
}

impl Judge<'_> {
    fn compare(
        &self,
        expected: &BTreeMap<String, Numbers>,
        found: &BTreeMap<String, Numbers>,
        into: &mut BTreeMap<String, Difference>,
        problems: &mut Vec<String>,
    ) {
        let order = same_order(expected, found, self.ranked);
        for (name, a) in expected {
            let Some(b) = found.get(name) else {
                // A workflow publishes only what its decoder reads.
                continue;
            };
            let total = into.entry(name.clone()).or_default();
            let mut one = Difference::default();
            let what = format!("`{name}`");
            match &order {
                Some((mine, theirs)) if a.shape.first() == b.shape.first() => {
                    measure(&a.pick(mine), &b.pick(theirs), &mut one, problems, &what);
                }
                _ => measure(a, b, &mut one, problems, &what),
            }
            if let Some(t) = &self.tolerance {
                let allowed = t.absolute + t.relative * one.scale;
                if one.largest > allowed {
                    problems.push(format!(
                        "{what} differs from the network by {:.3e}, and {allowed:.3e} is allowed",
                        one.largest
                    ));
                }
                total.allowed = Some(total.allowed.map_or(allowed, |a: f64| a.max(allowed)));
            }
            total.largest = total.largest.max(one.largest);
            total.scale = total.scale.max(one.scale);
        }
    }
}

/// Which rows of two ranked answers belong together: rows of equal scores
/// may have changed places, and rows as low as the last may have lost
/// theirs.
fn same_order(
    a: &BTreeMap<String, Numbers>,
    b: &BTreeMap<String, Numbers>,
    ranked: &str,
) -> Option<(Vec<usize>, Vec<usize>)> {
    let (s, t) = (a.get(ranked)?, b.get(ranked)?);
    if s.shape != t.shape {
        return None;
    }
    let names: Vec<&String> = a.keys().filter(|n| b.contains_key(*n)).collect();
    let rows = |of: &'_ BTreeMap<String, Numbers>, i: usize| -> Vec<f64> {
        (names.iter())
            .filter_map(|n| of.get(*n)?.rows().nth(i).map(<[f64]>::to_vec))
            .flatten()
            .collect()
    };
    let equal = 1e-5;
    let last = s.values.last()?;
    let mut free = vec![true; t.values.len()];
    let (mut mine, mut theirs) = (Vec::new(), Vec::new());
    for (i, v) in s.values.iter().enumerate() {
        if *v <= last + equal {
            break;
        }
        let row = rows(a, i);
        let far = |j: usize| -> f64 {
            (row.iter().zip(rows(b, j)))
                .map(|(x, y)| (x - y).abs())
                .sum()
        };
        let near = (0..t.values.len()).filter(|j| free[*j] && (t.values[*j] - v).abs() <= equal);
        let best = near
            .map(|j| (j, far(j)))
            .min_by(|x, y| x.1.total_cmp(&y.1))?
            .0;
        free[best] = false;
        mine.push(i);
        theirs.push(best);
    }
    Some((mine, theirs))
}

/// How a study reads what a model says.
struct Rules {
    outputs: Vec<OutputRule>,
    read: Readings,
}

impl Rules {
    fn of(m: &Trained, contract: &ov_data::TrainingContract) -> Result<Self> {
        let id =
            |s: &str| InterfaceId::new(s).map_err(|e| DataError::new("internal", e.to_string()));
        let target = Annotations::default();
        let mut read = Readings::default();
        let only = || match contract.classes.as_slice() {
            [one] => Some(one.id.clone()),
            _ => None,
        };
        let (output, target) = match m.task {
            TrainingTask::Classification => (
                "classes",
                Annotations {
                    best: true,
                    ..target
                },
            ),
            TrainingTask::MultiLabel => (
                "classes",
                Annotations {
                    accepted: Some("accepted".into()),
                    ..target
                },
            ),
            TrainingTask::Detection => ("detections", target),
            TrainingTask::RotatedDetection | TrainingTask::Pose => ("turned", target),
            TrainingTask::InstanceSegmentation => ("instances", target),
            TrainingTask::SemanticSegmentation => (
                "labels",
                Annotations {
                    pixels: PixelMeaning::Classes,
                    classes: (contract.classes.iter().enumerate())
                        .map(|(i, c)| ((i + 1).to_string(), Some(c.id.clone())))
                        .collect(),
                    ..target
                },
            ),
            TrainingTask::Keypoints => (
                "keypoints",
                Annotations {
                    ty: Some(TypeId::from_static(ov_data::LANDMARKS)),
                    class: only(),
                    ..target
                },
            ),
            TrainingTask::Text => (
                "text",
                Annotations {
                    class: only(),
                    text: Some(String::new()),
                    ..target
                },
            ),
            TrainingTask::Anomaly => {
                let label = |wanted: Acceptance| {
                    (contract.schema.classes.iter())
                        .find(|c| c.role == ClassRole::Label && c.acceptance == wanted)
                        .map(|c| c.id.clone())
                };
                read.score = Some(ov_data::ValueRule {
                    output: id("score")?,
                    value: None,
                });
                if let Some(t) = m.thresholds.get("pixel_threshold").and_then(Json::as_f64) {
                    read.pixel_score = Some(PixelScore {
                        output: id("map")?,
                        value: None,
                        lower: 0.0,
                        upper: (4.0 * t).max(f64::MIN_POSITIVE),
                        bins: Some(4096),
                    });
                }
                (
                    "anomalous",
                    Annotations {
                        classes: BTreeMap::from([
                            ("true".into(), label(Acceptance::Reject)),
                            ("false".into(), label(Acceptance::Accept)),
                        ]),
                        ..target
                    },
                )
            }
            TrainingTask::Embedding => {
                return error(
                    "no-direct-evaluation",
                    "an embedding says nothing about a sample by itself: evaluate a workflow that \
                     uses it, and add that study",
                );
            }
        };
        Ok(Self {
            outputs: vec![OutputRule {
                output: id(output)?,
                becomes: target.into(),
            }],
            read,
        })
    }
}

/// The fields of [`Target::Annotations`] that are set here.
#[derive(Default)]
struct Annotations {
    class: Option<String>,
    ty: Option<TypeId>,
    classes: BTreeMap<String, Option<String>>,
    text: Option<String>,
    accepted: Option<String>,
    best: bool,
    pixels: PixelMeaning,
}

impl From<Annotations> for Target {
    fn from(a: Annotations) -> Self {
        Self::Annotations {
            class: a.class,
            classes: a.classes,
            ty: a.ty,
            geometry: None,
            label: None,
            score: None,
            text: a.text,
            attributes: BTreeMap::new(),
            minimum_score: None,
            accepted: a.accepted,
            best: a.best,
            pixels: a.pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_number_on_one_side_is_a_problem_and_no_distance() {
        let numbers = |values: &[f64]| Numbers {
            shape: vec![values.len()],
            values: values.to_vec(),
        };
        let seen = |a: &[f64], b: &[f64]| {
            let (mut d, mut problems) = (Difference::default(), Vec::new());
            measure(&numbers(a), &numbers(b), &mut d, &mut problems, "`boxes`");
            // Whatever comes, the record can be written and read again.
            let text = serde_json::to_string(&d).unwrap_or_default();
            assert_eq!(serde_json::from_str::<Difference>(&text).ok(), Some(d));
            (d.largest, d.scale, problems.len())
        };
        let (no, far) = (f64::NAN, f64::INFINITY);
        assert_eq!(seen(&[1.0, -4.0], &[1.5, -4.0]), (0.5, 4.0, 0));
        assert_eq!(seen(&[1.0, 2.0], &[no, 2.25]), (0.25, 2.0, 1));
        assert_eq!(seen(&[1.0, 2.0], &[far, 2.0]), (0.0, 2.0, 1));
        assert_eq!(seen(&[no, far], &[no, far]), (0.0, 0.0, 0));
    }
}
