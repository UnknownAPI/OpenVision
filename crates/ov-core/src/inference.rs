//! The inference backend contract (ADR 0047): how an extension contributes
//! a runtime that loads models, prepares sessions and runs them on named
//! tensors. Nothing here assumes a model format, a layout, an element type,
//! a number of inputs or outputs, or a device.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::cancel::CancellationToken;
use crate::tensor::{ElementType, Tensor};

/// Why a backend could not do what was asked. `code` is stable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferenceError {
    pub code: &'static str,
    pub message: String,
}

impl InferenceError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for InferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for InferenceError {}

pub mod remote;

/// A model format a backend reads.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelFormatSupport {
    /// Stable identifier (`onnx`).
    pub format: String,
    /// File name endings (`.onnx`).
    pub suffixes: Vec<String>,
}

/// What a backend is and what it supports, as it describes itself.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackendDescription {
    /// Stable identifier (`openvision.onnx`).
    pub id: String,
    pub name: String,
    /// The backend's own version and, where it wraps one, the runtime's.
    pub version: String,
    pub description: String,
    pub formats: Vec<ModelFormatSupport>,
    /// Element types it can pass to and from a model.
    pub element_types: Vec<ElementType>,
    pub dynamic_shapes: bool,
    pub dynamic_batch: bool,
    pub quantized_models: bool,
    /// Whether models run outside this process or machine.
    pub remote: bool,
    /// Known limitations, in plain words.
    pub limitations: Vec<String>,
}

/// Whether a backend can be used in this process.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Availability {
    /// Installed and loadable; `detail` names the runtime version.
    Available { detail: String },
    /// Not usable, and why (and how to make it usable).
    Unavailable { reason: String },
}

impl Availability {
    pub fn is_available(&self) -> bool {
        matches!(self, Availability::Available { .. })
    }
}

/// The kind of a device.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Cpu,
    Gpu,
    Npu,
    Remote,
    Other,
}

/// A device a backend can run on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDescription {
    /// Stable within the backend (`cpu`, `cuda:0`).
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    /// The execution provider behind it, where the runtime has such a notion.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub memory_bytes: Option<u64>,
    /// Present and usable now (a GPU that exists is not necessarily usable).
    pub available: bool,
    /// Why not, or details (driver, compute capability).
    pub detail: String,
}

/// One dimension of a tensor in a model's schema.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dim {
    Fixed(#[cfg_attr(feature = "ts", ts(type = "number"))] u64),
    /// Any length, the same wherever the name appears (`batch`).
    Symbolic(String),
    /// Any length.
    Dynamic,
}

impl fmt::Display for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Dim::Fixed(d) => write!(f, "{d}"),
            Dim::Symbolic(s) => f.write_str(s),
            Dim::Dynamic => f.write_str("?"),
        }
    }
}

/// A named model input or output.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TensorSpec {
    pub name: String,
    /// `None` when the model uses a type tensors cannot hold; the detail
    /// says which (`string`, `sequence`, `map` …).
    pub element: Option<ElementType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unsupported: Option<String>,
    /// `None` when the rank is unknown.
    pub shape: Option<Vec<Dim>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl TensorSpec {
    /// A tensor of a known element type and shape.
    pub fn new(name: impl Into<String>, element: ElementType, shape: Vec<Dim>) -> Self {
        Self {
            name: name.into(),
            element: Some(element),
            unsupported: None,
            shape: Some(shape),
            description: String::new(),
        }
    }

    /// `f32 [batch, 3]`.
    pub fn signature(&self) -> String {
        let element = match (&self.element, &self.unsupported) {
            (Some(e), _) => e.name().to_string(),
            (None, Some(u)) => u.clone(),
            (None, None) => "unknown".into(),
        };
        match &self.shape {
            Some(shape) => format!(
                "{element} [{}]",
                shape
                    .iter()
                    .map(Dim::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None => format!("{element} [rank unknown]"),
        }
    }
}

/// What a model takes and gives, with what the backend read about it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSchema {
    pub inputs: Vec<TensorSpec>,
    pub outputs: Vec<TensorSpec>,
    /// Producer, opsets, description … as the format records them.
    pub metadata: BTreeMap<String, String>,
    /// Files the model reads beside it (external data, constants), by the
    /// plain names it uses; what a model resource must carry along
    /// (ADR 0049).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub external_files: Vec<String>,
}

impl ModelSchema {
    /// Whether a model described by `recorded` (a schema as JSON) is still
    /// this one: the same inputs and outputs in the same order, of the same
    /// types and ranks, and no fixed length that became another. How much a
    /// backend finds out about an open length, and what it calls one,
    /// depends on how it prepares the model and says nothing about it.
    pub fn agrees_with(&self, recorded: &serde_json::Value) -> bool {
        let part = |key: &str| Vec::<TensorSpec>::deserialize(&recorded[key]).ok();
        let same = |a: &TensorSpec, b: &TensorSpec| {
            let lengths = match (&a.shape, &b.shape) {
                (Some(a), Some(b)) => {
                    a.len() == b.len()
                        && a.iter().zip(b).all(|pair| match pair {
                            (Dim::Fixed(a), Dim::Fixed(b)) => a == b,
                            _ => true,
                        })
                }
                _ => true,
            };
            (&a.name, &a.element, &a.unsupported) == (&b.name, &b.element, &b.unsupported)
                && lengths
        };
        [("inputs", &self.inputs), ("outputs", &self.outputs)]
            .iter()
            .all(|(key, mine)| {
                part(key).is_some_and(|theirs| {
                    theirs.len() == mine.len() && mine.iter().zip(&theirs).all(|(a, b)| same(a, b))
                })
            })
    }

    /// Checks named inputs against the schema: every input present and no
    /// other, element types equal, ranks and fixed dimensions equal, each
    /// symbolic dimension of one length across all inputs. Returns the
    /// lengths the symbols took.
    pub fn check_inputs(
        &self,
        inputs: &BTreeMap<String, Tensor>,
    ) -> Result<BTreeMap<String, usize>, InferenceError> {
        for name in inputs.keys() {
            if !self.inputs.iter().any(|s| &s.name == name) {
                return Err(InferenceError::new(
                    "unexpected-input",
                    format!(
                        "the model has no input `{name}`; its inputs are {}",
                        names(&self.inputs)
                    ),
                ));
            }
        }
        let mut symbols = BTreeMap::new();
        for spec in &self.inputs {
            let tensor = inputs.get(&spec.name).ok_or_else(|| {
                InferenceError::new(
                    "missing-model-input",
                    format!("input `{}` ({}) is not given", spec.name, spec.signature()),
                )
            })?;
            check(spec, tensor, &mut symbols, "input-mismatch", "input")?;
        }
        Ok(symbols)
    }

    /// Checks what a backend returned: every declared output and nothing
    /// else, conforming like inputs; symbols bound by the inputs must keep
    /// their lengths.
    pub fn check_outputs(
        &self,
        outputs: &BTreeMap<String, Tensor>,
        mut symbols: BTreeMap<String, usize>,
    ) -> Result<(), InferenceError> {
        for name in outputs.keys() {
            if !self.outputs.iter().any(|s| &s.name == name) {
                return Err(InferenceError::new(
                    "unexpected-output",
                    format!("the backend returned `{name}`, which the model does not declare"),
                ));
            }
        }
        for spec in &self.outputs {
            let tensor = outputs.get(&spec.name).ok_or_else(|| {
                InferenceError::new(
                    "unexpected-output",
                    format!("the backend did not return output `{}`", spec.name),
                )
            })?;
            check(spec, tensor, &mut symbols, "unexpected-output", "output")?;
        }
        Ok(())
    }
}

fn names(specs: &[TensorSpec]) -> String {
    specs
        .iter()
        .map(|s| format!("`{}`", s.name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn check(
    spec: &TensorSpec,
    tensor: &Tensor,
    symbols: &mut BTreeMap<String, usize>,
    code: &'static str,
    side: &str,
) -> Result<(), InferenceError> {
    let fail = |why: String| {
        InferenceError::new(
            code,
            format!("{side} `{}` must be {}; {why}", spec.name, spec.signature()),
        )
    };
    match spec.element {
        Some(e) if e != tensor.element() => {
            return Err(fail(format!("it is {}", tensor.element())));
        }
        None => {
            return Err(InferenceError::new(
                "unsupported-model",
                format!(
                    "{side} `{}` has a type tensors cannot hold ({})",
                    spec.name,
                    spec.unsupported.as_deref().unwrap_or("unknown")
                ),
            ));
        }
        _ => {}
    }
    let Some(shape) = &spec.shape else {
        return Ok(());
    };
    if shape.len() != tensor.rank() {
        return Err(fail(format!("it has shape {:?}", tensor.shape())));
    }
    for (dim, &len) in shape.iter().zip(tensor.shape()) {
        match dim {
            Dim::Fixed(d) if *d as usize != len => {
                return Err(fail(format!("it has shape {:?}", tensor.shape())));
            }
            Dim::Symbolic(name) => {
                if let Some(&bound) = symbols.get(name)
                    && bound != len
                {
                    return Err(fail(format!(
                        "`{name}` is {bound} elsewhere but {len} here (shape {:?})",
                        tensor.shape()
                    )));
                }
                symbols.insert(name.clone(), len);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Reads a file that belongs to a model (external data) by plain name.
pub type CompanionReader = Arc<dyn Fn(&str) -> Result<Vec<u8>, InferenceError> + Send + Sync>;

/// A portable model as read from its file: never a session, never a cache.
#[derive(Clone)]
pub struct ModelArtifact {
    /// The format identifier (`onnx`).
    pub format: String,
    /// The file name it was read from (no directory).
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
    /// Identifies the content (`fnv1a64:…`, later `sha256:…`).
    pub checksum: String,
    companion: Option<CompanionReader>,
}

impl fmt::Debug for ModelArtifact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelArtifact")
            .field("format", &self.format)
            .field("name", &self.name)
            .field("bytes", &self.bytes.len())
            .field("checksum", &self.checksum)
            .finish()
    }
}

impl ModelArtifact {
    pub fn new(
        format: impl Into<String>,
        name: impl Into<String>,
        bytes: Vec<u8>,
        checksum: impl Into<String>,
    ) -> Self {
        Self {
            format: format.into(),
            name: name.into(),
            bytes: Arc::new(bytes),
            checksum: checksum.into(),
            companion: None,
        }
    }

    /// Lets a backend read files beside the model.
    pub fn with_companions(mut self, reader: CompanionReader) -> Self {
        self.companion = Some(reader);
        self
    }

    /// Reads a file that belongs to the model. Only a plain file name is
    /// accepted: no directory, no `..`, nothing absolute
    /// (`external-data-refused`), whatever the reader would allow.
    pub fn companion(&self, name: &str) -> Result<Vec<u8>, InferenceError> {
        if !is_plain_file_name(name) {
            return Err(InferenceError::new(
                "external-data-refused",
                format!("`{name}` is not a plain file name beside the model"),
            ));
        }
        let reader = self.companion.as_ref().ok_or_else(|| {
            InferenceError::new(
                "external-data-refused",
                format!("the model `{}` has no files beside it to read", self.name),
            )
        })?;
        reader(name)
    }
}

/// A name without directories, `..`, drive letters or control characters.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
}

/// How a session is to be prepared; part of the session cache key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SessionOptions {
    /// A device id of the backend (`cpu`).
    pub device: String,
    /// Threads for one inference; 0 lets the backend choose.
    pub threads: u32,
    /// Backend-specific settings, by name.
    pub extra: BTreeMap<String, String>,
}

/// How far a running inference can be stopped.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cancellation {
    /// Only before an inference starts: one in progress runs to its end.
    BetweenRuns,
    /// An inference in progress stops at the backend's next check.
    DuringRun,
}

/// Where a session actually runs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExecutionInfo {
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub provider: Option<String>,
    /// What the backend can say about operator placement or fallbacks; it
    /// never claims more than it knows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// A prepared model on one device: reused across inferences.
pub trait InferenceSession: Send {
    fn schema(&self) -> &ModelSchema;
    fn execution(&self) -> ExecutionInfo;
    fn cancellation(&self) -> Cancellation;
    /// Runs the model. Inputs were checked against [`schema`]; outputs are
    /// checked by the caller.
    fn run(
        &mut self,
        inputs: &BTreeMap<String, Tensor>,
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<String, Tensor>, InferenceError>;
}

/// A runtime contributed by an extension
/// ([`crate::Registrar::register_inference_backend`]).
pub trait InferenceBackend: Send + Sync {
    fn describe(&self) -> BackendDescription;
    fn availability(&self) -> Availability;
    fn devices(&self) -> Vec<DeviceDescription>;
    /// Reads the model's interface without preparing it.
    fn inspect(&self, model: &ModelArtifact) -> Result<ModelSchema, InferenceError>;
    fn prepare(
        &self,
        model: &ModelArtifact,
        options: &SessionOptions,
    ) -> Result<Box<dyn InferenceSession>, InferenceError>;
}

/// A backend with what it said about itself at registration.
#[derive(Clone)]
pub struct RegisteredBackend {
    pub description: BackendDescription,
    pub backend: Arc<dyn InferenceBackend>,
}

/// The backends of a registry, as nodes see them during a run.
#[derive(Clone, Default)]
pub struct InferenceBackends {
    backends: Arc<BTreeMap<String, RegisteredBackend>>,
}

impl fmt::Debug for InferenceBackends {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.backends.keys()).finish()
    }
}

/// Calls into a backend outside a run, containing a panic (ADR 0017).
pub fn contained<T>(what: &str, f: impl FnOnce() -> T) -> Result<T, InferenceError> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| {
        InferenceError::new(
            "backend-panicked",
            format!("the backend panicked in {what}"),
        )
    })
}

/// What discovery reports about one backend.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackendReport {
    #[serde(flatten)]
    pub description: BackendDescription,
    pub availability: Availability,
    pub devices: Vec<DeviceDescription>,
}

impl InferenceBackends {
    pub fn new(backends: BTreeMap<String, RegisteredBackend>) -> Self {
        Self {
            backends: Arc::new(backends),
        }
    }

    pub fn get(&self, id: &str) -> Option<&RegisteredBackend> {
        self.backends.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &RegisteredBackend> {
        self.backends.values()
    }

    pub fn is_empty(&self) -> bool {
        self.backends.is_empty()
    }

    /// Describes every backend with its availability and devices; a backend
    /// that panics is reported unavailable.
    pub fn reports(&self) -> Vec<BackendReport> {
        self.backends
            .values()
            .map(|b| {
                let availability = contained("availability", || b.backend.availability())
                    .unwrap_or_else(|e| Availability::Unavailable { reason: e.message });
                let devices = if availability.is_available() {
                    contained("devices", || b.backend.devices()).unwrap_or_default()
                } else {
                    Vec::new()
                };
                BackendReport {
                    description: b.description.clone(),
                    availability,
                    devices,
                }
            })
            .collect()
    }

    /// The backend for a model: the one named (`unknown-backend` if none
    /// is registered by that id), or else the first available one, in
    /// identifier order, that reads the format (`no-backend-for-format`).
    /// An unavailable backend is `backend-unavailable` with its reason.
    pub fn select(
        &self,
        requested: &str,
        format: &str,
    ) -> Result<&RegisteredBackend, InferenceError> {
        let reads =
            |b: &RegisteredBackend| b.description.formats.iter().any(|f| f.format == format);
        if !requested.is_empty() {
            let b = self.get(requested).ok_or_else(|| {
                InferenceError::new(
                    "unknown-backend",
                    format!(
                        "no backend `{requested}` is registered; registered: {}",
                        self.backends.keys().cloned().collect::<Vec<_>>().join(", ")
                    ),
                )
            })?;
            if !reads(b) {
                return Err(InferenceError::new(
                    "no-backend-for-format",
                    format!("backend `{requested}` does not read `{format}` models"),
                ));
            }
            return match contained("availability", || b.backend.availability())? {
                Availability::Available { .. } => Ok(b),
                Availability::Unavailable { reason } => Err(InferenceError::new(
                    "backend-unavailable",
                    format!("backend `{requested}` is not available: {reason}"),
                )),
            };
        }
        let mut unavailable = Vec::new();
        for b in self.backends.values().filter(|b| reads(b)) {
            match contained("availability", || b.backend.availability())? {
                Availability::Available { .. } => return Ok(b),
                Availability::Unavailable { reason } => {
                    unavailable.push(format!("`{}`: {reason}", b.description.id));
                }
            }
        }
        if unavailable.is_empty() {
            Err(InferenceError::new(
                "no-backend-for-format",
                format!("no registered backend reads `{format}` models"),
            ))
        } else {
            Err(InferenceError::new(
                "backend-unavailable",
                format!(
                    "every backend for `{format}` models is unavailable: {}",
                    unavailable.join("; ")
                ),
            ))
        }
    }
}

/// How a device is chosen among a backend's devices (ADR 0055).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevicePolicy {
    /// That device or `device-unavailable`.
    Exact(String),
    /// The first available CPU device.
    CpuOnly,
    /// The first available device of that execution provider.
    Provider(String),
    /// That device if available, else the first available CPU device,
    /// with the reason recorded.
    Prefer(String),
    /// The first available GPU, then NPU, then other device in the
    /// backend's order, else the first available CPU device. Never a
    /// remote device.
    Automatic,
}

impl DevicePolicy {
    /// Whether the CPU may stand in when the choice cannot be used.
    pub fn allows_fallback(&self) -> bool {
        matches!(self, DevicePolicy::Prefer(_) | DevicePolicy::Automatic)
    }

    /// The policy in words (`prefer cuda:0`).
    pub fn describe(&self) -> String {
        match self {
            DevicePolicy::Exact(d) => format!("exact {d}"),
            DevicePolicy::CpuOnly => "cpu only".into(),
            DevicePolicy::Provider(p) => format!("provider {p}"),
            DevicePolicy::Prefer(d) => format!("prefer {d}"),
            DevicePolicy::Automatic => "automatic".into(),
        }
    }
}

/// What [`choose_device`] decided, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceChoice {
    /// The policy in words.
    pub requested: String,
    /// The device chosen.
    pub device: String,
    /// Why the requested device is not the one chosen; `None` when it is.
    pub fallback: Option<String>,
    /// Devices passed over, each with the reason.
    pub passed_over: Vec<String>,
}

fn unavailable(device: &DeviceDescription) -> String {
    if device.detail.is_empty() {
        format!("`{}` is not available", device.id)
    } else {
        format!("`{}` is not available: {}", device.id, device.detail)
    }
}

/// Applies a policy to a backend's devices, in the backend's order.
/// Fails with `device-unavailable` when the policy cannot be met; only
/// [`DevicePolicy::Prefer`] and [`DevicePolicy::Automatic`] fall back.
pub fn choose_device(
    devices: &[DeviceDescription],
    policy: &DevicePolicy,
) -> Result<DeviceChoice, InferenceError> {
    let requested = policy.describe();
    let listed = || {
        devices
            .iter()
            .map(|d| format!("`{}`", d.id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let passed_over = |chosen: &str| {
        devices
            .iter()
            .filter(|d| d.id != chosen)
            .map(|d| {
                if d.available {
                    format!("`{}`: not selected by the policy", d.id)
                } else {
                    unavailable(d)
                }
            })
            .collect::<Vec<_>>()
    };
    let cpu = || {
        devices
            .iter()
            .find(|d| d.available && d.kind == DeviceKind::Cpu)
    };
    let choice = |device: &DeviceDescription, fallback: Option<String>| DeviceChoice {
        requested: requested.clone(),
        device: device.id.clone(),
        fallback,
        passed_over: passed_over(&device.id),
    };
    let fail = |message: String| Err(InferenceError::new("device-unavailable", message));
    match policy {
        DevicePolicy::Exact(id) => match devices.iter().find(|d| &d.id == id) {
            Some(d) if d.available => Ok(choice(d, None)),
            Some(d) => fail(format!(
                "{} (policy {requested}: no fallback)",
                unavailable(d)
            )),
            None => fail(format!("no device `{id}`; the backend has {}", listed())),
        },
        DevicePolicy::CpuOnly => match cpu() {
            Some(d) => Ok(choice(d, None)),
            None => fail(format!("no available CPU device among {}", listed())),
        },
        DevicePolicy::Provider(p) => {
            match devices
                .iter()
                .find(|d| d.available && d.provider.as_deref() == Some(p.as_str()))
            {
                Some(d) => Ok(choice(d, None)),
                None => fail(format!(
                    "no available device of provider `{p}` (policy {requested}: no fallback); \
                     the backend has {}",
                    listed()
                )),
            }
        }
        DevicePolicy::Prefer(id) => match devices.iter().find(|d| &d.id == id) {
            Some(d) if d.available => Ok(choice(d, None)),
            other => {
                let reason = match other {
                    Some(d) => unavailable(d),
                    None => format!("no device `{id}`"),
                };
                match cpu() {
                    Some(c) => Ok(choice(c, Some(reason))),
                    None => fail(format!(
                        "{reason}, and no available CPU device to fall back to"
                    )),
                }
            }
        },
        DevicePolicy::Automatic => {
            for kind in [DeviceKind::Gpu, DeviceKind::Npu, DeviceKind::Other] {
                if let Some(d) = devices.iter().find(|d| d.available && d.kind == kind) {
                    return Ok(choice(d, None));
                }
            }
            let accelerators: Vec<String> = devices
                .iter()
                .filter(|d| !matches!(d.kind, DeviceKind::Cpu | DeviceKind::Remote))
                .map(unavailable)
                .collect();
            match cpu() {
                Some(c) => Ok(choice(
                    c,
                    (!accelerators.is_empty())
                        .then(|| format!("no accelerator available: {}", accelerators.join("; "))),
                )),
                None => fail(format!("no available local device among {}", listed())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tensor::HostData;

    fn tensor(shape: &[usize]) -> Tensor {
        let n = shape.iter().product();
        Tensor::from_host(shape, HostData::from(vec![0f32; n])).unwrap()
    }

    #[test]
    fn a_schema_agrees_with_one_that_knows_less_but_not_with_another() {
        let now = schema();
        let recorded = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut v = serde_json::to_value(schema()).unwrap();
            change(&mut v);
            now.agrees_with(&v)
        };
        assert!(recorded(&|_| ()));
        // Open lengths with another name, or found out meanwhile.
        assert!(recorded(&|v| v["inputs"][0]["shape"][0] = "dynamic".into()));
        assert!(recorded(
            &|v| v["outputs"][0]["shape"][0] = serde_json::json!({"fixed": 1})
        ));
        assert!(recorded(
            &|v| v["inputs"][1]["shape"] = serde_json::Value::Null
        ));
        // Another length, rank, type, name or number of them.
        assert!(!recorded(
            &|v| v["inputs"][0]["shape"][1] = serde_json::json!({"fixed": 4})
        ));
        assert!(!recorded(
            &|v| v["outputs"][0]["shape"] = serde_json::json!([])
        ));
        assert!(!recorded(&|v| v["inputs"][0]["element"] = "f16".into()));
        assert!(!recorded(&|v| v["outputs"][0]["name"] = "z".into()));
        assert!(!recorded(&|v| v["outputs"] = serde_json::json!([])));
        assert!(!recorded(&|v| *v = serde_json::json!({})));
    }

    fn schema() -> ModelSchema {
        ModelSchema {
            inputs: vec![
                TensorSpec::new(
                    "x",
                    ElementType::F32,
                    vec![Dim::Symbolic("batch".into()), Dim::Fixed(3)],
                ),
                TensorSpec::new(
                    "mask",
                    ElementType::F32,
                    vec![Dim::Symbolic("batch".into()), Dim::Dynamic],
                ),
            ],
            outputs: vec![TensorSpec::new(
                "y",
                ElementType::F32,
                vec![Dim::Symbolic("batch".into())],
            )],
            metadata: BTreeMap::new(),
            external_files: Vec::new(),
        }
    }

    #[test]
    fn inputs_are_checked_by_name_type_rank_and_symbol() {
        let s = schema();
        let ok = BTreeMap::from([
            ("x".into(), tensor(&[4, 3])),
            ("mask".into(), tensor(&[4, 9])),
        ]);
        let symbols = s.check_inputs(&ok).unwrap();
        assert_eq!(symbols["batch"], 4);
        let code = |m: BTreeMap<String, Tensor>| s.check_inputs(&m).unwrap_err().code;
        assert_eq!(
            code(BTreeMap::from([("x".into(), tensor(&[4, 3]))])),
            "missing-model-input"
        );
        let mut extra = ok.clone();
        extra.insert("z".into(), tensor(&[1]));
        assert_eq!(code(extra), "unexpected-input");
        assert_eq!(
            code(BTreeMap::from([
                ("x".into(), tensor(&[4, 2])),
                ("mask".into(), tensor(&[4, 1]))
            ])),
            "input-mismatch"
        );
        let err = s
            .check_inputs(&BTreeMap::from([
                ("x".into(), tensor(&[4, 3])),
                ("mask".into(), tensor(&[5, 1])),
            ]))
            .unwrap_err();
        assert_eq!(err.code, "input-mismatch");
        assert!(
            err.message.contains("`batch` is 4 elsewhere but 5"),
            "{}",
            err.message
        );
        let ints = Tensor::from_host(&[4, 3], HostData::from(vec![0i64; 12])).unwrap();
        assert_eq!(
            code(BTreeMap::from([
                ("x".into(), ints),
                ("mask".into(), tensor(&[4, 1]))
            ])),
            "input-mismatch"
        );
        // Outputs keep the symbols the inputs bound.
        assert!(
            s.check_outputs(
                &BTreeMap::from([("y".into(), tensor(&[4]))]),
                symbols.clone()
            )
            .is_ok()
        );
        assert_eq!(
            s.check_outputs(
                &BTreeMap::from([("y".into(), tensor(&[3]))]),
                symbols.clone()
            )
            .unwrap_err()
            .code,
            "unexpected-output"
        );
        assert_eq!(
            s.check_outputs(&BTreeMap::new(), symbols).unwrap_err().code,
            "unexpected-output"
        );
    }

    #[test]
    fn companion_files_are_plain_names_only() {
        let model = ModelArtifact::new("x", "m.x", vec![], "c")
            .with_companions(Arc::new(|n: &str| Ok(n.as_bytes().to_vec())));
        assert_eq!(model.companion("weights.bin").unwrap(), b"weights.bin");
        for bad in ["../secret", "/etc/passwd", "C:\\x", "a/b", "..", "", "a\0b"] {
            assert_eq!(
                model.companion(bad).unwrap_err().code,
                "external-data-refused",
                "{bad:?}"
            );
        }
        let alone = ModelArtifact::new("x", "m.x", vec![], "c");
        assert_eq!(
            alone.companion("w.bin").unwrap_err().code,
            "external-data-refused"
        );
    }

    fn device(id: &str, kind: DeviceKind, provider: &str, available: bool) -> DeviceDescription {
        DeviceDescription {
            id: id.into(),
            kind,
            name: id.into(),
            provider: Some(provider.into()),
            memory_bytes: None,
            available,
            detail: if available {
                String::new()
            } else {
                "no driver".into()
            },
        }
    }

    #[test]
    fn device_policies_choose_by_documented_rules_and_report_fallbacks() {
        let devices = [
            device("cpu", DeviceKind::Cpu, "CPU", true),
            device("cuda:0", DeviceKind::Gpu, "CUDA", false),
            device("npu:0", DeviceKind::Npu, "NPU", true),
            device("remote:0", DeviceKind::Remote, "R", true),
        ];
        let pick = |p: DevicePolicy| choose_device(&devices, &p);
        // Exact and provider are strict: no silent fallback.
        let e = pick(DevicePolicy::Exact("cuda:0".into())).unwrap_err();
        assert_eq!(e.code, "device-unavailable");
        assert!(e.message.contains("no driver") && e.message.contains("no fallback"));
        assert_eq!(
            pick(DevicePolicy::Provider("CUDA".into()))
                .unwrap_err()
                .code,
            "device-unavailable"
        );
        assert_eq!(
            pick(DevicePolicy::Provider("NPU".into())).unwrap().device,
            "npu:0"
        );
        assert_eq!(pick(DevicePolicy::CpuOnly).unwrap().device, "cpu");
        // Prefer falls back to the CPU and says why.
        let c = pick(DevicePolicy::Prefer("cuda:0".into())).unwrap();
        assert_eq!(
            (c.device.as_str(), c.requested.as_str()),
            ("cpu", "prefer cuda:0")
        );
        assert!(
            c.fallback
                .unwrap()
                .contains("`cuda:0` is not available: no driver")
        );
        assert!(
            DevicePolicy::Prefer("x".into()).allows_fallback()
                && !DevicePolicy::Exact("x".into()).allows_fallback()
        );
        // Automatic: the GPU is unavailable, so the NPU; never the remote device.
        let c = pick(DevicePolicy::Automatic).unwrap();
        assert_eq!((c.device.as_str(), c.fallback), ("npu:0", None));
        assert!(c.passed_over.iter().any(|p| p.contains("cuda:0")));
        let local = [devices[0].clone(), devices[1].clone(), devices[3].clone()];
        let c = choose_device(&local, &DevicePolicy::Automatic).unwrap();
        assert_eq!(c.device, "cpu");
        assert!(c.fallback.unwrap().starts_with("no accelerator available"));
        // A CPU-only backend: automatic is the CPU and nothing fell back.
        let c = choose_device(&devices[..1], &DevicePolicy::Automatic).unwrap();
        assert_eq!((c.device.as_str(), c.fallback), ("cpu", None));
    }
}
