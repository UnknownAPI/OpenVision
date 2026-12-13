//! An inference backend from an extension (ADR 0047): `example.reference`.
//!
//! It is **not neural-network inference**. It interprets a tiny JSON
//! program (`*.exmodel.json`, format `example.program`) of elementwise and
//! reduction steps on `f32` tensors, so that the backend contract —
//! registration, discovery, inspection, preparation, execution, devices,
//! cancellation, external data — is proven deterministically with
//! `ov-core` as the only dependency. Real runtimes (ONNX Runtime) follow
//! the same contract.
//!
//! ```json
//! { "format": "example.program", "version": 1,
//!   "inputs":  [{"name": "x", "element": "f32", "shape": ["batch", 3]},
//!               {"name": "scale", "element": "f32", "shape": [3]}],
//!   "outputs": [{"name": "y", "element": "f32", "shape": ["batch", 3]},
//!               {"name": "total", "element": "f32", "shape": ["batch"]}],
//!   "constants": {"bias": "bias.npy"},
//!   "steps": [{"op": "multiply", "inputs": ["x", "scale"], "output": "y"},
//!             {"op": "sum_last", "inputs": ["y"], "output": "total"}] }
//! ```
//!
//! Operations: `add`, `multiply` (same shape, or the right operand one
//! value or one row of the last axis), `relu`, `sum_last` (sum over the last
//! axis), `linear` (every input of the batch as one row, times a matrix with
//! one row per output, plus a vector). Constants are `.npy` files beside the model, read through the
//! artifact's confined companion reader.

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_core::serde_json::{self, Value as Json};
use ov_core::{
    Availability, BackendDescription, Cancellation, CancellationToken, DeviceDescription,
    DeviceKind, Dim, ElementType, ExecutionInfo, HostData, HostSlice, InferenceBackend,
    InferenceError, InferenceSession, ModelArtifact, ModelFormatSupport, ModelSchema, Registrar,
    SessionOptions, Tensor, TensorSpec,
};

pub const BACKEND: &str = "example.reference";
pub const FORMAT: &str = "example.program";
pub const SUFFIX: &str = ".exmodel.json";

fn invalid(message: impl Into<String>) -> InferenceError {
    InferenceError::new("invalid-model", message)
}

#[derive(Clone, Debug)]
struct Step {
    op: String,
    inputs: Vec<String>,
    output: String,
}

#[derive(Clone, Debug)]
struct Program {
    schema: ModelSchema,
    constants: BTreeMap<String, String>,
    steps: Vec<Step>,
}

fn spec(value: &Json) -> Result<TensorSpec, InferenceError> {
    let name = value["name"]
        .as_str()
        .ok_or_else(|| invalid("a tensor has no name"))?;
    let element_name = value["element"].as_str().unwrap_or("f32");
    let shape = value["shape"]
        .as_array()
        .map(|dims| {
            dims.iter()
                .map(|d| match (d.as_u64(), d.as_str()) {
                    (Some(n), _) => Ok(Dim::Fixed(n)),
                    (None, Some("?")) => Ok(Dim::Dynamic),
                    (None, Some(s)) => Ok(Dim::Symbolic(s.to_string())),
                    _ => Err(invalid(format!(
                        "a dimension of `{name}` is neither a length nor a name"
                    ))),
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let mut spec = TensorSpec {
        name: name.to_string(),
        element: ElementType::parse(element_name),
        unsupported: None,
        shape,
        description: value["description"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    };
    if spec.element.is_none() {
        spec.unsupported = Some(element_name.to_string());
    }
    Ok(spec)
}

fn parse(model: &ModelArtifact) -> Result<Program, InferenceError> {
    let doc: Json = serde_json::from_slice(&model.bytes)
        .map_err(|e| invalid(format!("`{}` is not JSON: {e}", model.name)))?;
    if doc["format"] != FORMAT {
        return Err(InferenceError::new(
            "unsupported-model",
            format!("`{}` is not an {FORMAT} file", model.name),
        ));
    }
    let list = |key: &str| -> Result<Vec<TensorSpec>, InferenceError> {
        doc[key]
            .as_array()
            .ok_or_else(|| invalid(format!("`{key}` is missing")))?
            .iter()
            .map(spec)
            .collect()
    };
    let schema = ModelSchema {
        inputs: list("inputs")?,
        outputs: list("outputs")?,
        metadata: BTreeMap::from([
            ("producer".into(), "example.reference interpreter".into()),
            (
                "description".into(),
                doc["description"].as_str().unwrap_or_default().to_string(),
            ),
        ]),
        external_files: Vec::new(),
    };
    let constants = doc["constants"]
        .as_object()
        .map(|c| {
            c.iter()
                .map(|(k, v)| {
                    v.as_str()
                        .map(|f| (k.clone(), f.to_string()))
                        .ok_or_else(|| invalid(format!("constant `{k}` names no file")))
                })
                .collect::<Result<BTreeMap<_, _>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let steps = doc["steps"]
        .as_array()
        .ok_or_else(|| invalid("`steps` is missing"))?
        .iter()
        .map(|s| {
            let op = s["op"].as_str().unwrap_or_default().to_string();
            if !matches!(
                op.as_str(),
                "add" | "multiply" | "relu" | "sum_last" | "linear"
            ) {
                return Err(InferenceError::new(
                    "unsupported-operator",
                    format!("operation `{op}` is not one this backend runs"),
                ));
            }
            Ok(Step {
                op,
                inputs: s["inputs"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
                output: s["output"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut schema = schema;
    schema.external_files = constants.values().cloned().collect();
    Ok(Program {
        schema,
        constants,
        steps,
    })
}

/// The elements of an `f32` tensor in C order.
fn floats(t: &Tensor, name: &str) -> Result<Vec<f32>, InferenceError> {
    let t = t
        .contiguous()
        .map_err(|e| InferenceError::new("inference-failed", e.to_string()))?;
    match t.as_host_slice() {
        Some(HostSlice::F32(v)) => Ok(v.to_vec()),
        _ => Err(InferenceError::new(
            "input-mismatch",
            format!("`{name}` must be f32 for this backend, not {}", t.element()),
        )),
    }
}

fn tensor(shape: &[usize], data: Vec<f32>) -> Result<Tensor, InferenceError> {
    Tensor::from_host(shape, HostData::from(data))
        .map_err(|e| InferenceError::new("inference-failed", e.to_string()))
}

fn step(op: &str, args: &[&Tensor], names: &[String]) -> Result<Tensor, InferenceError> {
    let name = |i: usize| names.get(i).map(String::as_str).unwrap_or("?");
    let arg = |i: usize| {
        args.get(i).copied().ok_or_else(|| {
            invalid(format!(
                "`{op}` needs {} inputs",
                match op {
                    "add" | "multiply" => 2,
                    "linear" => 3,
                    _ => 1,
                }
            ))
        })
    };
    match op {
        "add" | "multiply" => {
            let (a, b) = (arg(0)?, arg(1)?);
            let (x, y) = (floats(a, name(0))?, floats(b, name(1))?);
            let last = a.shape().last().copied().unwrap_or(1);
            // Same shape, one value, or one row of the last axis.
            let pick: Box<dyn Fn(usize) -> f32> = if y.len() == x.len() && a.shape() == b.shape() {
                Box::new(|i| y[i])
            } else if y.len() == 1 {
                Box::new(|_| y[0])
            } else if b.rank() == 1 && y.len() == last {
                Box::new(|i| y[i % last])
            } else {
                return Err(InferenceError::new(
                    "input-mismatch",
                    format!(
                        "`{op}` cannot combine shapes {:?} and {:?}",
                        a.shape(),
                        b.shape()
                    ),
                ));
            };
            let out = x
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    if op == "add" {
                        v + pick(i)
                    } else {
                        v * pick(i)
                    }
                })
                .collect();
            tensor(a.shape(), out)
        }
        "relu" => {
            let a = arg(0)?;
            tensor(
                a.shape(),
                floats(a, name(0))?
                    .into_iter()
                    .map(|v| v.max(0.0))
                    .collect(),
            )
        }
        "linear" => {
            let (a, w, b) = (arg(0)?, arg(1)?, arg(2)?);
            let (x, weight, bias) = (
                floats(a, name(0))?,
                floats(w, name(1))?,
                floats(b, name(2))?,
            );
            let batch = a.shape().first().copied().unwrap_or(1).max(1);
            let width = x.len() / batch;
            if bias.is_empty() || width == 0 || w.shape() != [bias.len(), width] {
                return Err(InferenceError::new(
                    "input-mismatch",
                    format!(
                        "`linear` cannot multiply {:?} and {:?}",
                        a.shape(),
                        w.shape()
                    ),
                ));
            }
            let mut out = Vec::with_capacity(batch * bias.len());
            for row in x.chunks(width) {
                for (w, b) in weight.chunks(width).zip(&bias) {
                    let sum: f64 = w.iter().zip(row).map(|(w, x)| f64::from(w * x)).sum();
                    out.push((sum + f64::from(*b)) as f32);
                }
            }
            tensor(&[batch, bias.len()], out)
        }
        _ => {
            let a = arg(0)?;
            let x = floats(a, name(0))?;
            let last = a.shape().last().copied().unwrap_or(1).max(1);
            let out = x.chunks(last).map(|row| row.iter().sum()).collect();
            let shape = &a.shape()[..a.rank().saturating_sub(1)];
            tensor(shape, out)
        }
    }
}

struct Session {
    program: Program,
    constants: BTreeMap<String, Tensor>,
    device: String,
    runs: u64,
}

impl InferenceSession for Session {
    fn schema(&self) -> &ModelSchema {
        &self.program.schema
    }

    fn execution(&self) -> ExecutionInfo {
        ExecutionInfo {
            device: self.device.clone(),
            provider: None,
            notes: vec![
                "reference interpreter of example.program; not neural-network inference".into(),
                format!("inference {} of this session", self.runs),
            ],
        }
    }

    fn cancellation(&self) -> Cancellation {
        // Checked between steps.
        Cancellation::DuringRun
    }

    fn run(
        &mut self,
        inputs: &BTreeMap<String, Tensor>,
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<String, Tensor>, InferenceError> {
        self.runs += 1;
        let mut values: BTreeMap<String, Tensor> = self.constants.clone();
        values.extend(inputs.iter().map(|(k, v)| (k.clone(), v.clone())));
        for s in &self.program.steps {
            if cancel.is_cancelled() {
                return Err(InferenceError::new("cancelled", "cancelled between steps"));
            }
            let args = s
                .inputs
                .iter()
                .map(|n| {
                    values.get(n).ok_or_else(|| {
                        invalid(format!(
                            "step `{}` reads `{n}`, which nothing produced",
                            s.op
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let out = step(&s.op, &args, &s.inputs)?;
            values.insert(s.output.clone(), out);
        }
        Ok(self
            .program
            .schema
            .outputs
            .iter()
            .filter_map(|o| values.get(&o.name).map(|t| (o.name.clone(), t.clone())))
            .collect())
    }
}

/// The backend. `example-accelerator:0` is declared and never available,
/// so device selection has a case that must fail; `example-gpu:0` is
/// declared available but preparing on it always fails, so a fallback at
/// preparation has a case too (ADR 0055).
pub struct ReferenceBackend;

impl InferenceBackend for ReferenceBackend {
    fn describe(&self) -> BackendDescription {
        BackendDescription {
            id: BACKEND.into(),
            name: "Example reference interpreter".into(),
            version: "1.0.0".into(),
            description: "Runs example.program files: a few elementwise and reduction steps on \
                          f32 tensors. A deterministic proof of the backend contract, not \
                          neural-network inference."
                .into(),
            formats: vec![ModelFormatSupport {
                format: FORMAT.into(),
                suffixes: vec![SUFFIX.into()],
            }],
            element_types: vec![ElementType::F32],
            dynamic_shapes: true,
            dynamic_batch: true,
            quantized_models: false,
            remote: false,
            limitations: vec![
                "f32 only".into(),
                "five operations: add, multiply, relu, sum_last, linear".into(),
            ],
        }
    }

    fn availability(&self) -> Availability {
        Availability::Available {
            detail: "built in (pure Rust)".into(),
        }
    }

    fn devices(&self) -> Vec<DeviceDescription> {
        vec![
            DeviceDescription {
                id: "cpu".into(),
                kind: DeviceKind::Cpu,
                name: "This process".into(),
                provider: None,
                memory_bytes: None,
                available: true,
                detail: String::new(),
            },
            DeviceDescription {
                id: "example-accelerator:0".into(),
                kind: DeviceKind::Npu,
                name: "Example accelerator".into(),
                provider: None,
                memory_bytes: None,
                available: false,
                detail: "no such hardware exists; declared to exercise device selection".into(),
            },
            DeviceDescription {
                id: "example-gpu:0".into(),
                kind: DeviceKind::Gpu,
                name: "Example GPU".into(),
                provider: Some("ExampleGpuProvider".into()),
                memory_bytes: None,
                available: true,
                detail: "no such hardware exists; declared available, but preparing a session \
                         on it always fails, to exercise fallback at preparation"
                    .into(),
            },
        ]
    }

    fn inspect(&self, model: &ModelArtifact) -> Result<ModelSchema, InferenceError> {
        Ok(parse(model)?.schema)
    }

    fn prepare(
        &self,
        model: &ModelArtifact,
        options: &SessionOptions,
    ) -> Result<Box<dyn InferenceSession>, InferenceError> {
        if options.device == "example-gpu:0" {
            return Err(InferenceError::new(
                "prepare-failed",
                "the example GPU never prepares a session (declared to exercise fallback)",
            ));
        }
        if options.device != "cpu" {
            return Err(InferenceError::new(
                "device-unavailable",
                format!("device `{}` is not available", options.device),
            ));
        }
        let program = parse(model)?;
        let mut constants = BTreeMap::new();
        for (name, file) in &program.constants {
            let bytes = model.companion(file)?;
            let t = Tensor::from_npy(&bytes)
                .map_err(|e| invalid(format!("constant `{name}` ({file}): {e}")))?;
            constants.insert(name.clone(), t);
        }
        Ok(Box::new(Session {
            program,
            constants,
            device: options.device.clone(),
            runs: 0,
        }))
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_inference_backend(Arc::new(ReferenceBackend));
}
