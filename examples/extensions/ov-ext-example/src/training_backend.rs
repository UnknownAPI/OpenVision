//! A training backend from an extension (ADR 0070): `example.linear`.
//!
//! It really learns, in this process and with `ov-core` alone: a softmax
//! regression over the pixels, by gradient descent over all pictures at
//! once. What it makes is an `example.program` file that the extension's
//! own inference backend runs, so that the whole way from pictures to an
//! inspection is proven without a framework and without Python.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ov_core::checksum::sha256_text;
use ov_core::data::{DataError, FieldKind, FieldValue, MetadataField};
use ov_core::serde_json::{self, json};
use ov_core::training::{
    Architecture, Better, Checkpoint, ExportJob, ExportTolerance, ExportedFile, ExportedModel,
    Initialization, MetricValues, Normalization, PictureSize, PreparedData, PreparedSample, Preset,
    ReferenceAnswer, TrainingBackend, TrainingBackendDescription, TrainingCheck, TrainingDevice,
    TrainingEnvironment, TrainingEvent, TrainingHost, TrainingJob, TrainingMetric, TrainingOutcome,
    TrainingParameter, TrainingTask, TrainingWarning,
};
use ov_core::{HostData, HostSlice, Registrar, Tensor};

pub const BACKEND: &str = "example.training";
pub const LINEAR: &str = "example.linear";

type Result<T> = std::result::Result<T, DataError>;

fn refused<T>(code: &str, message: impl Into<String>) -> Result<T> {
    Err(DataError::new(code, message))
}

fn hex(bytes: &[u8]) -> String {
    let text = sha256_text(bytes);
    text.trim_start_matches("sha256:").to_owned()
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| DataError::new("io", e.to_string()))?;
    }
    std::fs::write(path, bytes)
        .map_err(|e| DataError::new("io", format!("cannot write `{}`: {e}", path.display())))
}

/// Weights by class and input, and what is added for every class.
#[derive(Clone)]
struct Linear {
    classes: usize,
    weight: Vec<f64>,
    bias: Vec<f64>,
}

/// Pictures as rows of numbers, with their classes.
struct Rows {
    x: Vec<Vec<f64>>,
    y: Vec<usize>,
}

fn numbers(t: &Tensor) -> Result<Vec<f64>> {
    match t.as_host_slice() {
        Some(HostSlice::F32(v)) => Ok(v.iter().map(|v| f64::from(*v)).collect()),
        _ => refused("invalid-data", "a picture is not a tensor of f32"),
    }
}

impl Rows {
    fn read(data: &dyn PreparedData, samples: &[PreparedSample]) -> Result<Self> {
        let mut rows = Self {
            x: Vec::new(),
            y: Vec::new(),
        };
        for s in samples {
            rows.x.push(numbers(&data.tensor(s)?)?);
            match s.labels.as_slice() {
                [one] => rows.y.push(*one as usize),
                _ => return refused("invalid-data", format!("`{}` has not one class", s.id)),
            }
        }
        Ok(rows)
    }
}

impl Linear {
    fn scores(&self, x: &[f64]) -> Vec<f64> {
        let rows = self.weight.chunks(x.len().max(1));
        rows.zip(&self.bias)
            .map(|(w, b)| w.iter().zip(x).map(|(w, x)| w * x).sum::<f64>() + b)
            .collect()
    }

    /// Cross entropy and the share of right answers.
    fn judge(&self, rows: &Rows) -> MetricValues {
        let n = rows.x.len().max(1) as f64;
        let (mut loss, mut right) = (0.0, 0.0);
        for (x, y) in rows.x.iter().zip(&rows.y) {
            let p = softmax(&self.scores(x));
            loss -= p[*y].max(f64::MIN_POSITIVE).ln();
            let best = (0..p.len()).max_by(|a, b| p[*a].total_cmp(&p[*b]));
            right += f64::from(u8::from(best == Some(*y)));
        }
        BTreeMap::from([
            ("loss".into(), Some(loss / n).filter(|v| v.is_finite())),
            ("accuracy".into(), Some(right / n)),
        ])
    }

    /// One step down the mean gradient of all pictures.
    fn step(&mut self, rows: &Rows, rate: f64, decay: f64) {
        let n = rows.x.len().max(1) as f64;
        let width = self.weight.len() / self.classes;
        let mut weight = vec![0.0; self.weight.len()];
        let mut bias = vec![0.0; self.classes];
        for (x, y) in rows.x.iter().zip(&rows.y) {
            let p = softmax(&self.scores(x));
            for c in 0..self.classes {
                let error = (p[c] - f64::from(u8::from(c == *y))) / n;
                bias[c] += error;
                for (g, x) in weight[c * width..][..width].iter_mut().zip(x) {
                    *g += error * x;
                }
            }
        }
        for (w, g) in self.weight.iter_mut().zip(weight) {
            *w -= rate * (g + decay * *w);
        }
        for (b, g) in self.bias.iter_mut().zip(bias) {
            *b -= rate * g;
        }
    }

    fn write(&self) -> Result<Vec<u8>> {
        let text = json!({"checkpoint": LINEAR, "classes": self.classes,
            "weight": self.weight, "bias": self.bias});
        serde_json::to_vec(&text).map_err(|e| DataError::new("internal", e.to_string()))
    }

    fn read(path: &str, sha256: Option<&str>, classes: usize, width: usize) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| DataError::new("missing-file", format!("cannot read `{path}`: {e}")))?;
        if sha256.is_some_and(|s| s != hex(&bytes)) {
            return refused(
                "checkpoint-changed",
                "the checkpoint is not the one that was written",
            );
        }
        let json: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| DataError::new("invalid-checkpoint", e.to_string()))?;
        let list = |key: &str| -> Vec<f64> {
            let all = json[key].as_array().into_iter().flatten();
            all.filter_map(serde_json::Value::as_f64).collect()
        };
        let read = Self {
            classes,
            weight: list("weight"),
            bias: list("bias"),
        };
        if json["checkpoint"] != LINEAR
            || read.bias.len() != classes
            || read.weight.len() != classes * width
        {
            return refused(
                "incompatible-checkpoint",
                "the checkpoint is of other classes or of another picture size",
            );
        }
        Ok(read)
    }
}

fn softmax(v: &[f64]) -> Vec<f64> {
    let top = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = v.iter().map(|x| (x - top).exp()).collect();
    let sum: f64 = e.iter().sum();
    e.into_iter().map(|x| x / sum).collect()
}

struct Training;

fn field(id: &str, name: &str, kind: FieldKind, about: &str, range: [f64; 2]) -> MetadataField {
    MetadataField {
        id: id.into(),
        name: name.into(),
        description: about.into(),
        kind,
        minimum: Some(range[0]),
        maximum: Some(range[1]),
        ..MetadataField::default()
    }
}

fn architecture() -> Architecture {
    Architecture {
        id: LINEAR.into(),
        version: "1".into(),
        title: "Linear classifier".into(),
        description: "One weight per pixel and class: a softmax regression. It tells pictures \
                      apart whose classes differ in brightness or colour at fixed places."
            .into(),
        tasks: vec![TrainingTask::Classification],
        parameters: vec![
            TrainingParameter::new(
                field(
                    "epochs",
                    "Epochs",
                    FieldKind::Integer,
                    "How often every training picture is seen.",
                    [1.0, 100_000.0],
                ),
                FieldValue::Integer(100),
            ),
            TrainingParameter::new(
                field(
                    "learning_rate",
                    "Learning rate",
                    FieldKind::Number,
                    "The length of a step.",
                    [1e-6, 10.0],
                ),
                FieldValue::Number(0.05),
            ),
            TrainingParameter::new(
                field(
                    "weight_decay",
                    "Weight decay",
                    FieldKind::Number,
                    "Pulls weights towards 0.",
                    [0.0, 1.0],
                ),
                FieldValue::Number(0.001),
            ),
        ],
        metrics: vec![TrainingMetric {
            id: "accuracy".into(),
            title: "Share of right answers".into(),
            better: Better::Higher,
        }],
        initializations: vec![Initialization {
            id: "zero".into(),
            title: "Every weight 0".into(),
            licence: String::new(),
            source: String::new(),
            normalization: Normalization {
                channels: "rgb".into(),
                scale: 1.0 / 255.0,
                mean: vec![0.5],
                std: vec![0.5],
                pad: 0.0,
                min_width: 0,
            },
            characters: None,
        }],
        learns: true,
        presets: vec![Preset {
            id: "quick".into(),
            title: "Quick try".into(),
            initialization: None,
            parameters: BTreeMap::from([("epochs".into(), FieldValue::Integer(20))]),
        }],
        needs: vec!["one class per picture".into()],
        size: PictureSize {
            multiple: 1,
            width: 16,
            height: 16,
            fixed: true,
        },
        precisions: vec!["fp32".into()],
        exports: vec![crate::reference_backend::FORMAT.into()],
        licence: "Apache-2.0".into(),
        limitations: vec!["It sees no shapes, only places.".into()],
    }
}

fn environment() -> TrainingEnvironment {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    TrainingEnvironment {
        worker: BACKEND.into(),
        worker_version: "1".into(),
        python: String::new(),
        system: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        packages: BTreeMap::new(),
        cuda: None,
        threads,
        devices: vec![TrainingDevice {
            id: "cpu".into(),
            kind: "cpu".into(),
            name: std::env::consts::ARCH.into(),
            memory_mb: None,
            precisions: vec!["fp32".into()],
        }],
    }
}

/// Width of a row, number of classes.
fn sizes(job: &TrainingJob, data: &dyn PreparedData) -> Result<(usize, usize)> {
    if job.architecture != LINEAR {
        return refused(
            "unknown-architecture",
            format!("no `{}` here", job.architecture),
        );
    }
    if job.device != "cpu" {
        return refused(
            "device-unavailable",
            format!("there is no device `{}`; there is cpu", job.device),
        );
    }
    let about = data.about();
    if about.task != TrainingTask::Classification {
        return refused("wrong-task", "a linear classifier classifies");
    }
    let [w, h] = about.size.map(|v| v as usize);
    Ok((3 * w * h, about.classes.len()))
}

fn integer(job: &TrainingJob, id: &str) -> u32 {
    let value = job.parameters.get(id).and_then(FieldValue::as_f64);
    value.unwrap_or(1.0) as u32
}

fn number(job: &TrainingJob, id: &str) -> f64 {
    (job.parameters.get(id).and_then(FieldValue::as_f64)).unwrap_or(0.0)
}

fn saved(
    net: &Linear,
    epoch: u32,
    values: &MetricValues,
    best: bool,
    out: &str,
) -> Result<Checkpoint> {
    let bytes = net.write()?;
    let file = format!("checkpoints/{}.json", if best { "best" } else { "last" });
    write(&Path::new(out).join(&file), &bytes)?;
    Ok(Checkpoint {
        file,
        epoch: Some(epoch),
        sha256: hex(&bytes),
        bytes: bytes.len() as u64,
        values: values.clone(),
        best,
    })
}

impl TrainingBackend for Training {
    fn describe(&self) -> TrainingBackendDescription {
        TrainingBackendDescription {
            id: BACKEND.into(),
            name: "Example training".into(),
            version: "1.0.0".into(),
            description: "Trains a linear classifier in plain Rust: the proof of the training \
                          contract with the SDK alone."
                .into(),
            licence: "Apache-2.0".into(),
            remote: false,
            resumes: true,
            limitations: vec!["One architecture, for demonstration.".into()],
        }
    }

    fn environment(&self) -> Result<TrainingEnvironment> {
        Ok(environment())
    }

    fn architectures(&self) -> Result<Vec<Architecture>> {
        Ok(vec![architecture()])
    }

    fn check(
        &self,
        job: &TrainingJob,
        data: &dyn PreparedData,
        _: &dyn TrainingHost,
    ) -> Result<TrainingCheck> {
        let (width, classes) = sizes(job, data)?;
        let training = data.about().parts.training.len();
        let mut check = TrainingCheck::default();
        let weights = classes * (width + 1);
        check.facts.insert("weights".into(), json!(weights));
        check.facts.insert("training".into(), json!(training));
        if training < 10 * classes {
            check.warnings.push(TrainingWarning {
                code: "few-samples".into(),
                message: format!("{training} pictures for {classes} classes are few"),
            });
        }
        Ok(check)
    }

    fn train(
        &self,
        job: &TrainingJob,
        data: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingOutcome> {
        let begun = Instant::now();
        let (width, classes) = sizes(job, data)?;
        let mut net = match &job.resume {
            Some(w) => Linear::read(&w.file, w.sha256.as_deref(), classes, width)?,
            None => Linear {
                classes,
                weight: vec![0.0; classes * width],
                bias: vec![0.0; classes],
            },
        };
        host.event(TrainingEvent::Effective {
            parameters: job.parameters.clone(),
            device: "cpu".into(),
            precision: "fp32".into(),
            environment: environment(),
        });
        let parts = &data.about().parts;
        let training = Rows::read(data, &parts.training)?;
        // Without pictures to validate with, the training ones have to do.
        let validation = match parts.validation.as_slice() {
            [] => None,
            some => Some(Rows::read(data, some)?),
        };
        let epochs = integer(job, "epochs");
        let (rate, decay) = (number(job, "learning_rate"), number(job, "weight_decay"));
        let selected_by = job.select.clone().unwrap_or_else(|| "accuracy".into());
        let mut best: Option<(Checkpoint, f64, f64)> = None;
        let mut values = MetricValues::new();
        let mut stopped = "done";
        let mut epoch = 0;
        while epoch < epochs {
            epoch += 1;
            if host.cancelled() {
                return refused("cancelled", "cancelled");
            }
            net.step(&training, rate, decay);
            let learned = net.judge(&training);
            if learned["loss"].is_none() {
                return refused(
                    "unstable-training",
                    "the loss is not a number any more: a lower learning rate helps",
                );
            }
            host.event(TrainingEvent::Metrics {
                part: "training".into(),
                epoch: Some(epoch),
                values: learned.clone(),
            });
            values = match &validation {
                Some(rows) => net.judge(rows),
                None => learned,
            };
            if validation.is_some() {
                host.event(TrainingEvent::Metrics {
                    part: "validation".into(),
                    epoch: Some(epoch),
                    values: values.clone(),
                });
            }
            host.event(TrainingEvent::Progress {
                stage: "training".into(),
                epoch: Some(epoch),
                epochs: Some(epochs),
                done: 1,
                of: 1,
            });
            // Equally good ones are told apart by the loss.
            let loss = values["loss"].unwrap_or(f64::INFINITY);
            let worth = match selected_by.as_str() {
                "loss" => -loss,
                _ => values["accuracy"].unwrap_or(0.0),
            };
            let better = |(_, w, l): &(Checkpoint, f64, f64)| (worth, -loss) > (*w, -*l);
            if best.as_ref().is_none_or(better) {
                let c = saved(&net, epoch, &values, true, &job.out)?;
                host.event(TrainingEvent::Checkpoint(c.clone()));
                best = Some((c, worth, loss));
            }
            let late = |s: f64| begun.elapsed().as_secs_f64() > s;
            if job.budget.seconds.is_some_and(late) {
                stopped = "time";
                break;
            }
        }
        let last = saved(&net, epoch, &values, false, &job.out)?;
        host.event(TrainingEvent::Checkpoint(last.clone()));
        let Some((best, ..)) = best else {
            return refused("nothing-to-learn", "no epoch was trained");
        };
        Ok(TrainingOutcome {
            best,
            last,
            selected_by: Some(selected_by),
            facts: BTreeMap::from([("steps".into(), json!(epoch))]),
            seconds: begun.elapsed().as_secs_f64(),
            stopped: stopped.into(),
        })
    }

    fn export(
        &self,
        job: &ExportJob,
        data: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<ExportedModel> {
        let begun = Instant::now();
        let (width, classes) = sizes(&job.job, data)?;
        if let Some(v) = &job.variant {
            return refused("unsupported-variant", format!("there is no variant `{v}`"));
        }
        let c = &job.checkpoint;
        let net = Linear::read(&c.file, c.sha256.as_deref(), classes, width)?;
        let out = Path::new(&job.job.out);
        let file = |name: String, bytes: Vec<u8>, shape: Vec<usize>| -> Result<ExportedFile> {
            write(&out.join(&name), &bytes)?;
            Ok(ExportedFile {
                file: name,
                sha256: hex(&bytes),
                bytes: bytes.len() as u64,
                shape: shape.into_iter().map(|n| n as u64).collect(),
            })
        };
        let array = |name: String, shape: Vec<usize>, values: &[f64]| {
            let values: Vec<f32> = values.iter().map(|v| *v as f32).collect();
            let tensor = Tensor::from_host(&shape, HostData::from(values));
            let bytes = tensor
                .and_then(|t| t.to_npy())
                .map_err(|e| DataError::new("export-failed", e.to_string()))?;
            file(name, bytes, shape)
        };
        array("weight.npy".into(), vec![classes, width], &net.weight)?;
        array("bias.npy".into(), vec![classes], &net.bias)?;
        let [w, h] = data.about().size;
        let program = json!({
            "format": crate::reference_backend::FORMAT, "version": 1,
            "description": "A linear classifier trained by the example extension.",
            "inputs": [{"name": "image", "element": "f32", "shape": [1, 3, h, w]}],
            "outputs": [{"name": "scores", "element": "f32", "shape": [1, classes]}],
            "constants": {"weight": "weight.npy", "bias": "bias.npy"},
            "steps": [{"op": "linear", "inputs": ["image", "weight", "bias"], "output": "scores"}],
        });
        let bytes = serde_json::to_vec_pretty(&program)
            .map_err(|e| DataError::new("internal", e.to_string()))?;
        let name = format!("model{}", crate::reference_backend::SUFFIX);
        let model = file(name, bytes, Vec::new())?;
        let parts = &data.about().parts;
        let some = if parts.validation.is_empty() {
            &parts.training
        } else {
            &parts.validation
        };
        let mut references = Vec::new();
        for (i, s) in some.iter().take(8).enumerate() {
            if host.cancelled() {
                return refused("cancelled", "cancelled");
            }
            let x = numbers(&data.tensor(s)?)?;
            let shape = vec![1, 3, h as usize, w as usize];
            references.push(ReferenceAnswer {
                sample: s.id.clone(),
                input: array(format!("reference/{i}-image.npy"), shape, &x)?,
                outputs: BTreeMap::from([(
                    "scores".into(),
                    array(
                        format!("reference/{i}-scores.npy"),
                        vec![1, classes],
                        &net.scores(&x),
                    )?,
                )]),
            });
        }
        Ok(ExportedModel {
            model,
            input: "image".into(),
            outputs: vec!["scores".into()],
            resources: BTreeMap::new(),
            decoder: json!({
                "decoder": "ai.classify",
                "outputs": {"scores": "scores"},
                "reshape": {"scores": [-1]},
                "parameters": {"labels": {"model": "labels"}, "activation": "softmax",
                    "mode": "multiclass", "threshold": 0.0, "top_k": 5},
                "publish": ["classes", "label", "score", "unknown"],
            }),
            thresholds: BTreeMap::new(),
            tolerance: ExportTolerance {
                absolute: 1e-4,
                relative: 1e-4,
            },
            ranked: String::new(),
            comparison: json!({"pictures": references.len(), "runtime": "none"}),
            calibration: serde_json::Value::Null,
            references,
            seconds: begun.elapsed().as_secs_f64(),
        })
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_training_backend(Arc::new(Training));
}
