//! Experiments made of others, and what is different between them
//! (ADR 0071): a copy, a sweep over some parameters, a comparison, and a
//! configuration as a file of its own.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{DataError, ResourceLink};
use ov_core::training::{MetricValues, TrainingBackends, TrainingEvent, TrainingTask};
use ov_data::{Author, Dataset, Result, digest, error};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::experiment::{Definition, Origin, Status, Trial};
use crate::models::{Candidate, Stage};

/// The most experiments one sweep makes, and one comparison shows.
pub const MOST: usize = 64;
/// The most points of a curve; a longer one is thinned out.
const MOST_POINTS: usize = 400;
const FORMAT: &str = "openvision.training-configuration";
const FORMAT_VERSION: u32 = 1;

/// A value of a definition that takes another one: `parameters.epochs`,
/// `seed`, `picture.width`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub value: Json,
}

/// The values a sweep tries for one path.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variation {
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub values: Vec<Json>,
}

/// Experiments that differ from one another in some values only.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepRequest {
    /// The experiment the others are copied from.
    pub experiment: String,
    pub vary: Vec<Variation>,
    /// This many of the combinations, drawn at random; all when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub draw: Option<u32>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub seed: u64,
}

/// A definition that somebody can train elsewhere or later.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub format: String,
    pub format_version: u32,
    pub definition: Definition,
    /// The dataset and version it was used with, with their checksum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dataset: Option<ResourceLink>,
    /// SHA-256 of the prepared pictures, when it was trained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub data: Option<String>,
    /// SHA-256 of the weights it began with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub weights: Option<String>,
    /// Versions of what it ran with: the worker and its packages.
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
}

/// A value two experiments do not have in common.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Differing {
    pub path: String,
    /// In the order of the experiments; `null` where it is not set.
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub values: Vec<Json>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComparedModel {
    pub id: String,
    pub model: String,
    pub version: String,
    pub variant: Option<String>,
    pub stage: Stage,
    pub bytes: u64,
    pub milliseconds: Option<f64>,
    /// Studies of samples it was not made with: compare those to see which
    /// model is better.
    pub studies: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComparedExperiment {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub task: TrainingTask,
    /// Of its best checkpoint, by the backend.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number | null>"))]
    pub best: MetricValues,
    pub best_epoch: Option<u32>,
    pub seconds: f64,
    pub peak_memory_mb: Option<u64>,
    /// Of the training and the validation part, by the name of the metric:
    /// the epoch and the value.
    pub curves: BTreeMap<String, Vec<[f64; 2]>>,
    pub models: Vec<ComparedModel>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExperimentComparison {
    pub experiments: Vec<ComparedExperiment>,
    /// What was set differently.
    pub differences: Vec<Differing>,
    /// Whether all were validated with the same prepared pictures: without
    /// it their numbers do not compare.
    pub same_data: bool,
    pub notes: Vec<String>,
}

/// The leaves of a value with their paths.
fn leaves(value: &Json, path: &str, all: &mut BTreeMap<String, Json>) {
    match value {
        Json::Object(fields) if !fields.is_empty() => {
            for (name, value) in fields {
                let path = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                leaves(value, &path, all);
            }
        }
        other => {
            all.insert(path.to_owned(), other.clone());
        }
    }
}

fn as_json(definition: &Definition) -> Result<Json> {
    serde_json::to_value(definition).map_err(|e| DataError::new("internal", e.to_string()))
}

/// Sets values by their paths. An unknown one is refused by the definition,
/// an unknown parameter by its architecture.
fn changed(definition: &Definition, changes: &[Change]) -> Result<Definition> {
    let mut value = as_json(definition)?;
    for c in changes {
        let mut at = &mut value;
        let parts: Vec<&str> = c.path.split('.').collect();
        for (i, part) in parts.iter().enumerate() {
            let Some(fields) = at.as_object_mut() else {
                return error(
                    "invalid-parameter",
                    format!("a definition has no `{}`", c.path),
                );
            };
            if i + 1 == parts.len() {
                if c.value.is_null() {
                    fields.remove(*part);
                } else {
                    fields.insert((*part).to_owned(), c.value.clone());
                }
                break;
            }
            at = fields
                .entry((*part).to_owned())
                .or_insert_with(|| Json::Object(serde_json::Map::new()));
        }
    }
    serde_json::from_value(value).map_err(|e| DataError::new("invalid-parameter", e.to_string()))
}

/// Copies an experiment with some values changed. What it was copied from
/// and what is different are written down.
pub fn duplicate(
    dataset: &Dataset,
    experiment: &str,
    changes: &[Change],
    backends: &TrainingBackends,
    by: &Author,
) -> Result<Trial> {
    let from = Trial::open(dataset, experiment)?;
    let definition = changed(from.definition(), changes)?;
    let origin = Origin {
        experiment: Some(experiment.to_owned()),
        changed: paths(from.definition(), &definition)?,
        sweep: None,
    };
    Trial::create(dataset, definition, origin, backends, by)
}

fn paths(a: &Definition, b: &Definition) -> Result<Vec<String>> {
    let found = differences(&[a, b])?;
    Ok(found.into_iter().map(|d| d.path).collect())
}

fn differences(all: &[&Definition]) -> Result<Vec<Differing>> {
    let mut found = Vec::new();
    for d in all {
        let mut one = BTreeMap::new();
        leaves(&as_json(d)?, "", &mut one);
        found.push(one);
    }
    let names: BTreeSet<&String> = found.iter().flat_map(BTreeMap::keys).collect();
    Ok(names
        .into_iter()
        .filter_map(|path| {
            let values: Vec<Json> = (found.iter())
                .map(|one| one.get(path).cloned().unwrap_or(Json::Null))
                .collect();
            (values.iter().any(|v| *v != values[0])).then(|| Differing {
                path: path.clone(),
                values,
            })
        })
        .collect())
}

/// Writes down one experiment per combination of values. None runs yet.
pub fn sweep(
    dataset: &Dataset,
    request: &SweepRequest,
    backends: &TrainingBackends,
    by: &Author,
) -> Result<Vec<Trial>> {
    let from = Trial::open(dataset, &request.experiment)?;
    if request.vary.is_empty() || request.vary.iter().any(|v| v.values.is_empty()) {
        return error("invalid-parameter", "say which values are tried");
    }
    let count = (request.vary.iter())
        .try_fold(1usize, |n, v| n.checked_mul(v.values.len()))
        .unwrap_or(usize::MAX);
    let wanted = request.draw.map_or(count, |n| (n as usize).min(count));
    if wanted == 0 || wanted > MOST {
        return error(
            "too-many-experiments",
            format!("a sweep has 1 to {MOST} experiments, not {wanted}; `draw` fewer of them"),
        );
    }
    // With very many combinations each is drawn by its number.
    let numbers: BTreeSet<usize> = if wanted == count {
        (0..count).collect()
    } else {
        let mut drawn = BTreeSet::new();
        let mut n = 0u64;
        while drawn.len() < wanted {
            let hex = digest(format!("{}/{n}", request.seed).as_bytes());
            let random = u64::from_str_radix(&hex[..16], 16).unwrap_or(0);
            drawn.insert((random % count as u64) as usize);
            n += 1;
        }
        drawn
    };
    // All of them are looked at before the first is written.
    let mut definitions = Vec::new();
    for mut number in numbers {
        let mut changes = Vec::new();
        let mut told = Vec::new();
        for v in &request.vary {
            let value = v.values[number % v.values.len()].clone();
            number /= v.values.len();
            let last = v.path.rsplit('.').next().unwrap_or(&v.path);
            told.push(format!("{last} {}", plain(&value)));
            changes.push(Change {
                path: v.path.clone(),
                value,
            });
        }
        let mut definition = changed(from.definition(), &changes)?;
        definition.name = format!("{} ({})", from.definition().name, told.join(", "));
        let (_, a) = crate::experiment::architecture(
            backends,
            &definition.backend,
            &definition.architecture,
        )?;
        definitions.push(definition.complete(&a)?);
    }
    let mut made: Vec<Trial> = Vec::new();
    let mut sweep = None;
    for definition in definitions {
        let mut changed = paths(from.definition(), &definition)?;
        changed.retain(|p| p != "name");
        let origin = Origin {
            experiment: Some(request.experiment.clone()),
            changed,
            sweep: sweep.clone(),
        };
        let trial = Trial::create(dataset, definition, origin, backends, by)?;
        // A sweep is called as its first experiment.
        sweep.get_or_insert_with(|| trial.id().to_owned());
        made.push(trial);
    }
    if let (Some(first), Some(sweep)) = (made.first_mut(), sweep) {
        first.experiment.origin.sweep = Some(sweep);
        first.rewrite()?;
    }
    Ok(made)
}

fn plain(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The points of every metric over the epochs.
fn curves(trial: &Trial) -> Result<BTreeMap<String, Vec<[f64; 2]>>> {
    let mut all: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    for recorded in trial.events()? {
        let TrainingEvent::Metrics {
            part,
            epoch: Some(epoch),
            values,
        } = recorded.event
        else {
            continue;
        };
        for (name, value) in values {
            if let Some(value) = value {
                let curve = all.entry(format!("{part}.{name}")).or_default();
                curve.push([f64::from(epoch), value]);
            }
        }
    }
    for curve in all.values_mut() {
        let step = curve.len().div_ceil(MOST_POINTS);
        if step > 1 {
            let last = curve.last().copied();
            *curve = curve.iter().step_by(step).copied().collect();
            if curve.last() != last.as_ref() {
                curve.extend(last);
            }
        }
    }
    Ok(all)
}

/// The curves of one experiment.
pub fn history(dataset: &Dataset, experiment: &str) -> Result<BTreeMap<String, Vec<[f64; 2]>>> {
    curves(&Trial::open(dataset, experiment)?)
}

pub fn compare(dataset: &Dataset, ids: &[String]) -> Result<ExperimentComparison> {
    if ids.is_empty() || ids.len() > MOST {
        return error(
            "invalid-parameter",
            format!("1 to {MOST} experiments are compared"),
        );
    }
    let trials: Vec<Trial> = (ids.iter())
        .map(|id| Trial::open(dataset, id))
        .collect::<Result<_>>()?;
    let models = Candidate::list(dataset);
    let mut notes = Vec::new();
    let mut experiments = Vec::new();
    let mut data = BTreeSet::new();
    for trial in &trials {
        let state = trial.state()?;
        data.insert(state.data.as_ref().map(|d| d.checksum.clone()));
        let best = state.outcome.as_ref().map(|o| &o.best);
        experiments.push(ComparedExperiment {
            id: trial.id().to_owned(),
            name: trial.definition().name.clone(),
            status: state.status,
            task: trial.definition().data.task,
            best: best.map(|b| b.values.clone()).unwrap_or_default(),
            best_epoch: best.and_then(|b| b.epoch),
            seconds: state.seconds,
            peak_memory_mb: state.peak_memory_mb,
            curves: curves(trial)?,
            models: (models.iter())
                .filter(|m| m.model.from.experiment == trial.id())
                .map(|m| ComparedModel {
                    id: m.id().to_owned(),
                    model: m.model.model.clone(),
                    version: m.model.version.clone(),
                    variant: m.model.variant.clone(),
                    stage: m.model.stage,
                    bytes: m.model.bytes,
                    milliseconds: (m.model.verification.as_ref()).and_then(|v| v.milliseconds),
                    studies: (m.model.evidence.iter())
                        .filter(|e| e.independent())
                        .map(|e| e.study.clone())
                        .collect(),
                })
                .collect(),
        });
    }
    let same_data = data.len() == 1 && !data.contains(&None);
    if !same_data && trials.len() > 1 {
        notes.push(
            "They were not validated with the same prepared pictures: their numbers do not \
             compare. A study of both models on the same samples does."
                .into(),
        );
    }
    let backends: BTreeSet<&str> = (trials.iter())
        .map(|t| t.definition().backend.as_str())
        .collect();
    if backends.len() > 1 {
        notes.push("Different backends compute metrics of the same name in their own way.".into());
    }
    notes.push(
        "These numbers are the backend's, of the samples that chose the checkpoints: they are \
         too good as an estimate of what the model does with unseen parts."
            .into(),
    );
    let definitions: Vec<&Definition> = trials.iter().map(Trial::definition).collect();
    Ok(ExperimentComparison {
        experiments,
        differences: differences(&definitions)?,
        same_data,
        notes,
    })
}

/// An experiment as a file that says everything it takes to repeat it.
pub fn configuration(dataset: &Dataset, experiment: &str) -> Result<Configuration> {
    let trial = Trial::open(dataset, experiment)?;
    let state = trial.state()?;
    let mut environment = BTreeMap::new();
    if let Some(e) = state.effective.as_ref().map(|e| &e.environment) {
        environment.insert(
            "worker".into(),
            format!("{} {}", e.worker, e.worker_version),
        );
        environment.insert("system".into(), e.system.clone());
        if !e.python.is_empty() {
            environment.insert("python".into(), e.python.clone());
        }
        for (package, version) in &e.packages {
            if let Some(v) = version {
                environment.insert(package.clone(), v.clone());
            }
        }
    }
    Ok(Configuration {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        definition: trial.definition().clone(),
        dataset: trial.contract().ok().map(|c| c.dataset),
        data: state.data.map(|d| d.checksum),
        weights: (state.initialization.and_then(|i| i.weights)).and_then(|w| w.sha256),
        environment,
    })
}

/// The definition of a configuration. What its files are called here is for
/// whoever uses it to say; what they contain is checked by the training.
pub fn from_configuration(file: Configuration) -> Result<Definition> {
    if file.format != FORMAT || file.format_version > FORMAT_VERSION {
        return error(
            "unsupported-format-version",
            "this is not a training configuration this OpenVision can read",
        );
    }
    Ok(file.definition)
}
