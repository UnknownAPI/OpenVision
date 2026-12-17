//! `openvision.ai`: models, tensor maps and the generic inference node over
//! the inference backends extensions register (ADR 0047). Depends on
//! `ov-core` only; the engine knows nothing of it.

use std::any::Any;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::inference::{CompanionReader, DevicePolicy, choose_device, is_plain_file_name};
use ov_core::{
    Capabilities, CustomValue, DeviceKind, Dim, EnumVariant, ExecContext, Extension, ExtensionId,
    ExtensionManifest, FieldDefinition, FieldId, InferenceError, InferenceSession, InputDefinition,
    Literal, ModelArtifact, Node, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, RegistryError, SDK_VERSION, SessionOptions, Tensor, TensorSpec, Type,
    TypeDefinition, TypeId, Value, VariantId, Version, core_types, stateless,
};

/// A model as read from its file (`ModelArtifact`).
pub const MODEL: TypeId = TypeId::from_static("ai.model");
/// Named tensors: a model's inputs or outputs.
pub const TENSOR_MAP: TypeId = TypeId::from_static("ai.tensor_map");
/// One input or output of a model's schema.
pub const TENSOR_SPEC: TypeId = TypeId::from_static("ai.tensor_spec");

const CATEGORY: &str = "AI";
/// The largest model file `ai.model.load` reads: 2 GiB.
pub const MAX_MODEL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The largest external-data file a backend may read beside a model.
pub const MAX_COMPANION_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Prepared sessions one inference node keeps (least recently used out).
pub const SESSION_CACHE: usize = 4;
/// How `ai.infer` chooses a device (ADR 0055).
pub const DEVICE_POLICY: TypeId = TypeId::from_static("ai.device_policy");

pub mod anomaly;
pub mod check;
pub mod overlay;
pub mod post;
pub mod preprocess;
pub mod presets;
pub mod prompts;
pub mod resource;
pub mod rotated;
pub mod segment;
pub mod tasks;
pub mod vision;

pub(crate) fn ierr(e: InferenceError) -> NodeError {
    let kind = match e.code {
        "cancelled" => return NodeError::cancelled(),
        "model-not-found" | "model-unreadable" => NodeError::io(e.message),
        _ => NodeError::invalid_input(e.message),
    };
    kind.with_code(e.code)
}

/// A model value: the artifact and where it was read from.
#[derive(Debug, Clone)]
pub struct ModelValue {
    pub artifact: ModelArtifact,
    /// For a described model or a model resource: what it is (ADR 0049).
    pub record: Option<Arc<resource::ModelRecord>>,
    /// Inputs that are the same for every picture, from its resource.
    pub constants: Arc<BTreeMap<String, Tensor>>,
}

impl CustomValue for ModelValue {
    fn value_type(&self) -> Type {
        MODEL.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        if let Some(r) = &self.record {
            return format!(
                "model `{}` {} ({}, {})",
                r.id, r.version, r.task, self.artifact.checksum
            );
        }
        format!(
            "{} model `{}` ({} bytes, {})",
            self.artifact.format,
            self.artifact.name,
            self.artifact.bytes.len(),
            self.artifact.checksum
        )
    }
    fn inspect(&self) -> Vec<(String, Value)> {
        vec![
            ("format".into(), Value::from(self.artifact.format.as_str())),
            ("name".into(), Value::from(self.artifact.name.as_str())),
            ("bytes".into(), Value::Int(self.artifact.bytes.len() as i64)),
            (
                "checksum".into(),
                Value::from(self.artifact.checksum.as_str()),
            ),
            (
                "id".into(),
                Value::from(
                    self.record
                        .as_ref()
                        .map(|r| r.id.clone())
                        .unwrap_or_default(),
                ),
            ),
            (
                "version".into(),
                Value::from(
                    self.record
                        .as_ref()
                        .map(|r| r.version.clone())
                        .unwrap_or_default(),
                ),
            ),
        ]
    }
}

/// Named tensors, ordered by name.
#[derive(Debug, Clone, Default)]
pub struct TensorMap(pub BTreeMap<String, Tensor>);

impl CustomValue for TensorMap {
    fn value_type(&self) -> Type {
        TENSOR_MAP.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        let parts: Vec<String> = self
            .0
            .iter()
            .map(|(name, t)| format!("{name}: {} {:?}", t.element(), t.shape()))
            .collect();
        format!("{{{}}}", parts.join(", "))
    }
    /// Each tensor as a field: summaries show its metadata, never its data.
    fn inspect(&self) -> Vec<(String, Value)> {
        self.0
            .iter()
            .map(|(name, t)| (name.clone(), Value::Tensor(t.clone())))
            .collect()
    }
}

fn map_input(ctx: &ExecContext<'_>, port: &str) -> Result<TensorMap, NodeError> {
    ctx.input_value(port)?
        .downcast_ref::<TensorMap>()
        .cloned()
        .ok_or_else(|| NodeError::invalid_input(format!("`{port}` is not a tensor map")))
}

fn model_input(ctx: &ExecContext<'_>) -> Result<ModelArtifact, NodeError> {
    Ok(model_value(ctx)?.artifact)
}

fn model_value(ctx: &ExecContext<'_>) -> Result<ModelValue, NodeError> {
    ctx.input_value("model")?
        .downcast_ref::<ModelValue>()
        .cloned()
        .ok_or_else(|| NodeError::invalid_input("`model` is not a model"))
}

fn strings(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<String>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::String(s) => Ok(s.to_string()),
                _ => Err(NodeError::invalid_input(format!(
                    "`{port}` holds non-text items"
                ))),
            })
            .collect(),
        _ => Err(NodeError::invalid_input(format!("`{port}` is not a list"))),
    }
}

/// Reads at most `limit` bytes of a regular file that is not a symbolic
/// link; `code` names what is read in errors.
fn read_bounded(path: &Path, limit: u64, what: &str) -> Result<Vec<u8>, InferenceError> {
    let shown = path.display();
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        let code = if e.kind() == std::io::ErrorKind::NotFound {
            "model-not-found"
        } else {
            "model-unreadable"
        };
        InferenceError::new(code, format!("cannot read {what} `{shown}`: {e}"))
    })?;
    if meta.file_type().is_symlink() {
        return Err(InferenceError::new(
            "external-data-refused",
            format!("{what} `{shown}` is a symbolic link; links are not followed"),
        ));
    }
    if !meta.is_file() {
        return Err(InferenceError::new(
            "model-unreadable",
            format!("{what} `{shown}` is not a file"),
        ));
    }
    if meta.len() > limit {
        return Err(InferenceError::new(
            "model-too-large",
            format!(
                "{what} `{shown}` has {} bytes; the limit is {limit}",
                meta.len()
            ),
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| {
            InferenceError::new("model-unreadable", format!("cannot read `{shown}`: {e}"))
        })?;
    if bytes.len() as u64 > limit {
        return Err(InferenceError::new(
            "model-too-large",
            format!("{what} `{shown}` grew beyond {limit} bytes while read"),
        ));
    }
    Ok(bytes)
}

/// Reads a model file: bounded, not through a symbolic link, with a
/// checksum, and with external data confined to plain names in its folder.
/// `format` empty: the format of the first backend whose suffix the file
/// name ends with.
pub fn read_model(
    path: &Path,
    format: &str,
    backends: &ov_core::InferenceBackends,
) -> Result<ModelArtifact, InferenceError> {
    read_model_again(path, format, backends, None)
}

/// [`read_model`], where the file may still hold what `last` held: then its
/// checksum is known and not computed again.
fn read_model_again(
    path: &Path,
    format: &str,
    backends: &ov_core::InferenceBackends,
    last: Option<&ModelArtifact>,
) -> Result<ModelArtifact, InferenceError> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| InferenceError::new("model-unreadable", "the path names no file"))?
        .to_string();
    let format = format_of(&name, format, backends)?;
    let bytes = read_bounded(path, MAX_MODEL_BYTES, "model")?;
    let checksum = match last {
        Some(last) if last.bytes[..] == bytes[..] => last.checksum.clone(),
        _ => ov_core::checksum::sha256_text(&bytes),
    };
    let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let reader: CompanionReader = Arc::new(move |file: &str| {
        if !is_plain_file_name(file) {
            return Err(InferenceError::new(
                "external-data-refused",
                format!("`{file}` is not a plain file name beside the model"),
            ));
        }
        read_bounded(&folder.join(file), MAX_COMPANION_BYTES, "external data")
    });
    Ok(ModelArtifact::new(format, name, bytes, checksum).with_companions(reader))
}

/// The model format of a file named `name`: `format` when given, else
/// that of the first backend whose suffix the name ends with.
pub fn format_of(
    name: &str,
    format: &str,
    backends: &ov_core::InferenceBackends,
) -> Result<String, InferenceError> {
    Ok(if format.is_empty() {
        let lower = name.to_ascii_lowercase();
        backends
            .iter()
            .flat_map(|b| b.description.formats.iter())
            .find(|f| {
                f.suffixes
                    .iter()
                    .any(|s| lower.ends_with(&s.to_ascii_lowercase()))
            })
            .map(|f| f.format.clone())
            .ok_or_else(|| {
                InferenceError::new(
                    "no-backend-for-format",
                    format!(
                        "no registered backend reads files named like `{name}`; give the format"
                    ),
                )
            })?
    } else {
        format.to_string()
    })
}

/// `ai.model.load`: reads the file in every run, and remembers what it held.
#[derive(Default)]
struct Load {
    last: Option<ModelArtifact>,
}

/// The files beside a model whose names stand in it; beside a large one all
/// files, for looking would take longer than running it again. A backend reads such a
/// file when the model is first run, which is too late for the result of
/// this node to depend on it.
const LOOKED_THROUGH: usize = 4 << 20;
fn mentioned(path: &Path, bytes: &[u8]) -> Vec<PathBuf> {
    let Some(entries) = path.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return Vec::new();
    };
    let is_in = |name: &str| {
        let (first, whole) = (name.as_bytes()[0], name.as_bytes());
        let mut rest = bytes;
        while let Some(at) = rest.iter().position(|b| *b == first) {
            rest = &rest[at..];
            if rest.starts_with(whole) {
                return true;
            }
            rest = &rest[1..];
        }
        false
    };
    (entries.flatten().map(|entry| entry.path()))
        .filter(|file| file != path && file.is_file())
        .filter(|file| {
            let name = file.file_name().and_then(|name| name.to_str());
            bytes.len() > LOOKED_THROUGH || name.is_some_and(is_in)
        })
        .collect()
}

impl Node for Load {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let path: Arc<str> = ctx.input("path")?;
        let format: Arc<str> = ctx.input("format")?;
        let full = ctx.resolve_path(&path);
        let last = self.last.take();
        let artifact = read_model_again(&full, &format, ctx.inference_backends(), last.as_ref())
            .map_err(ierr)?;
        for file in mentioned(&full, &artifact.bytes) {
            ctx.depends_on(file);
        }
        self.last = Some(artifact.clone());
        ctx.set_output(
            "model",
            Value::custom(ModelValue {
                artifact,
                record: None,
                constants: Arc::default(),
            }),
        )
    }

    fn reset(&mut self) {
        self.last = None;
    }
}

fn spec_value(spec: &TensorSpec) -> Result<Value, NodeError> {
    let (shape, dims): (Vec<Value>, Vec<Value>) = spec
        .shape
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|d| {
            let fixed = match d {
                Dim::Fixed(n) => *n as i64,
                _ => -1,
            };
            (Value::Int(fixed), Value::from(d.to_string()))
        })
        .unzip();
    let list = |ty: TypeId, items| {
        Value::list(ty.into(), items).map_err(|e| NodeError::internal(e.to_string()))
    };
    let element = spec
        .element
        .map(|e| e.name().to_string())
        .or_else(|| spec.unsupported.clone())
        .unwrap_or_else(|| "unknown".into());
    Ok(Value::structure(
        TENSOR_SPEC,
        vec![
            (
                FieldId::from_static("name"),
                Value::from(spec.name.as_str()),
            ),
            (FieldId::from_static("element"), Value::from(element)),
            (FieldId::from_static("shape"), list(core_types::INT, shape)?),
            (
                FieldId::from_static("dims"),
                list(core_types::STRING, dims)?,
            ),
            (
                FieldId::from_static("rank_known"),
                Value::Bool(spec.shape.is_some()),
            ),
        ],
    ))
}

fn specs(list: &[TensorSpec]) -> Result<Value, NodeError> {
    let items = list.iter().map(spec_value).collect::<Result<Vec<_>, _>>()?;
    Value::list(TENSOR_SPEC.into(), items).map_err(|e| NodeError::internal(e.to_string()))
}

fn inspect(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let model = model_input(ctx)?;
    let requested: Arc<str> = ctx.input("backend")?;
    let backends = ctx.inference_backends();
    let chosen = backends.select(&requested, &model.format).map_err(ierr)?;
    let backend = chosen.backend.clone();
    let id = chosen.description.id.clone();
    let schema = ov_core::inference::contained("inspect", || backend.inspect(&model))
        .and_then(|r| r)
        .map_err(ierr)?;
    ctx.set_output("inputs", specs(&schema.inputs)?)?;
    ctx.set_output("outputs", specs(&schema.outputs)?)?;
    ctx.set_output("backend", Value::from(id))
}

fn make_map(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let names = strings(ctx, "names")?;
    let tensors: Vec<Tensor> = match ctx.input_value("tensors")? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::Tensor(t) => Ok(t.clone()),
                _ => Err(NodeError::invalid_input("`tensors` holds non-tensor items")),
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(NodeError::invalid_input("`tensors` is not a list")),
    };
    if names.len() != tensors.len() {
        return Err(NodeError::invalid_input(format!(
            "{} names for {} tensors",
            names.len(),
            tensors.len()
        ))
        .with_code("shape-mismatch"));
    }
    let mut map = BTreeMap::new();
    for (name, t) in names.into_iter().zip(tensors) {
        if map.insert(name.clone(), t).is_some() {
            return Err(NodeError::invalid_input(format!("`{name}` is named twice"))
                .with_code("duplicate-name"));
        }
    }
    ctx.set_output("map", Value::custom(TensorMap(map)))
}

fn single(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let name: Arc<str> = ctx.input("name")?;
    let t: Tensor = ctx.input("tensor")?;
    ctx.set_output(
        "map",
        Value::custom(TensorMap(BTreeMap::from([(name.to_string(), t)]))),
    )
}

fn insert(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let mut map = map_input(ctx, "map")?;
    let name: Arc<str> = ctx.input("name")?;
    let t: Tensor = ctx.input("tensor")?;
    if map.0.insert(name.to_string(), t).is_some() {
        return Err(
            NodeError::invalid_input(format!("the map already holds `{name}`"))
                .with_code("duplicate-name"),
        );
    }
    ctx.set_output("map", Value::custom(map))
}

fn get(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let map = map_input(ctx, "map")?;
    let name: Arc<str> = ctx.input("name")?;
    let t = map.0.get(name.as_ref()).cloned().ok_or_else(|| {
        NodeError::invalid_input(format!(
            "no tensor `{name}`; the map holds {}",
            map.0
                .keys()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .with_code("missing-tensor")
    })?;
    ctx.set_output("tensor", t)
}

fn names(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let map = map_input(ctx, "map")?;
    let items = map.0.keys().map(|k| Value::from(k.as_str())).collect();
    let list = Value::list(core_types::STRING.into(), items)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("names", list)
}

/// What identifies a prepared session.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SessionKey {
    backend: String,
    version: String,
    checksum: String,
    options: SessionOptions,
}

/// `ai.infer`: keeps up to [`SESSION_CACHE`] prepared sessions across runs.
#[derive(Default)]
struct Infer {
    /// Most recently used last.
    sessions: Vec<(SessionKey, Box<dyn InferenceSession>)>,
    /// What the model said to earlier inputs, most recently used last; empty
    /// unless `keep` asks for it.
    kept: Vec<Kept>,
}

/// The most bytes of inputs and outputs one node keeps.
const KEPT_BYTES: u64 = 512 * 1024 * 1024;

/// An earlier answer. It is given again only for the same model, backend,
/// device and options, and inputs that are the same bit for bit: nothing has
/// to be told that an image, its preprocessing or its place changed.
struct Kept {
    key: SessionKey,
    /// What the model resource says the model reads and gives: an answer was
    /// checked against it.
    schema: Option<ov_core::serde_json::Value>,
    inputs: TensorMap,
    outputs: TensorMap,
    execution: ov_core::ExecutionInfo,
    bytes: u64,
}

impl Kept {
    fn answers(
        &self,
        key: &SessionKey,
        schema: Option<&ov_core::serde_json::Value>,
        inputs: &TensorMap,
    ) -> bool {
        self.key == *key
            && self.schema.as_ref() == schema
            && self.inputs.0.len() == inputs.0.len()
            && self
                .inputs
                .0
                .iter()
                .zip(&inputs.0)
                .all(|((a, x), (b, y))| a == b && x.same_bits(y))
    }
}

impl Infer {
    /// An earlier answer to the same question, if there is one.
    fn recall(
        &mut self,
        key: &SessionKey,
        schema: Option<&ov_core::serde_json::Value>,
        inputs: &TensorMap,
    ) -> Option<&Kept> {
        let at = self
            .kept
            .iter()
            .position(|k| k.answers(key, schema, inputs))?;
        let found = self.kept.remove(at);
        self.kept.push(found);
        self.kept.last()
    }

    /// Keeps the newest `most` answers, and no more bytes than allowed.
    fn forget_beyond(&mut self, most: usize) {
        let mut bytes: u64 = self.kept.iter().map(|k| k.bytes).sum();
        while self.kept.len() > most || (bytes > KEPT_BYTES && !self.kept.is_empty()) {
            bytes -= self.kept.remove(0).bytes;
        }
    }

    fn has(&self, key: &SessionKey) -> bool {
        self.sessions.iter().any(|(k, _)| k == key)
    }

    fn insert(&mut self, key: SessionKey, session: Box<dyn InferenceSession>) {
        if self.sessions.len() >= SESSION_CACHE {
            self.sessions.remove(0);
        }
        self.sessions.push((key, session));
    }

    fn session(
        &mut self,
        key: SessionKey,
        prepare: impl FnOnce() -> Result<Box<dyn InferenceSession>, InferenceError>,
    ) -> Result<&mut Box<dyn InferenceSession>, InferenceError> {
        if let Some(at) = self.sessions.iter().position(|(k, _)| *k == key) {
            let entry = self.sessions.remove(at);
            self.sessions.push(entry);
        } else {
            let session = prepare()?;
            if self.sessions.len() >= SESSION_CACHE {
                self.sessions.remove(0);
            }
            self.sessions.push((key, session));
        }
        self.sessions
            .last_mut()
            .map(|(_, s)| s)
            .ok_or_else(|| InferenceError::new("inference-failed", "session cache is empty"))
    }
}

impl Node for Infer {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let value = model_value(ctx)?;
        let model = value.artifact.clone();
        let mut inputs = map_input(ctx, "inputs")?;
        // What the resource brings with it; a tensor the workflow gives goes
        // before.
        for (name, tensor) in value.constants.iter() {
            (inputs.0.entry(name.clone())).or_insert_with(|| tensor.clone());
        }
        let requested: Arc<str> = ctx.input("backend")?;
        let device: Arc<str> = ctx.input("device")?;
        let threads: i64 = ctx.input("threads")?;
        let threads = u32::try_from(threads).map_err(|_| {
            NodeError::invalid_input("threads must be 0 (backend's choice) or more")
                .with_code("invalid-options")
        })?;
        let chosen = ctx
            .inference_backends()
            .select(&requested, &model.format)
            .map_err(ierr)?
            .clone();
        let backend = chosen.backend.clone();
        let id = chosen.description.id.clone();
        // The device comes from the policy; only `prefer` and `automatic`
        // fall back, and the reason is an output (ADR 0055).
        let provider: Arc<str> = ctx.input("provider")?;
        let policy = match ctx.input_variant("policy")? {
            "cpu_only" => DevicePolicy::CpuOnly,
            "provider" => DevicePolicy::Provider(provider.to_string()),
            "prefer" => DevicePolicy::Prefer(device.to_string()),
            "automatic" => DevicePolicy::Automatic,
            _ => DevicePolicy::Exact(device.to_string()),
        };
        let devices =
            ov_core::inference::contained("devices", || backend.devices()).map_err(ierr)?;
        let choice = choose_device(&devices, &policy).map_err(|e| {
            ierr(InferenceError::new(
                e.code,
                format!("`{id}`: {}", e.message),
            ))
        })?;
        let mut fallback = choice.fallback.clone();
        let device = choice.device.clone();
        let options = SessionOptions {
            device: device.to_string(),
            threads,
            extra: BTreeMap::new(),
        };
        let key = SessionKey {
            backend: id.clone(),
            version: chosen.description.version.clone(),
            checksum: model.checksum.clone(),
            options: options.clone(),
        };
        if ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let prepare = |options: &SessionOptions| {
            ov_core::inference::contained("prepare", || backend.prepare(&model, options))
                .and_then(|r| r)
        };
        let cpu = devices
            .iter()
            .find(|d| d.available && d.kind == DeviceKind::Cpu)
            .map(|d| d.id.clone());
        let retry_on_cpu = policy.allows_fallback() && cpu.as_deref().is_some_and(|c| c != device);
        let key = if retry_on_cpu && !self.has(&key) {
            match prepare(&options) {
                Ok(session) => {
                    self.insert(key.clone(), session);
                    key
                }
                Err(e) => {
                    fallback = Some(format!(
                        "preparing on `{device}` failed ({}): {}",
                        e.code, e.message
                    ));
                    SessionKey {
                        options: SessionOptions {
                            device: cpu.clone().unwrap_or_default(),
                            ..options.clone()
                        },
                        ..key
                    }
                }
            }
        } else {
            key
        };
        let keep: i64 = ctx.input("keep")?;
        let keep = usize::try_from(keep)
            .ok()
            .filter(|k| *k <= 64)
            .ok_or_else(|| {
                NodeError::invalid_input("keep must be 0 to 64").with_code("invalid-options")
            })?;
        self.forget_beyond(keep);
        let session_options = key.options.clone();
        let kept_key = key.clone();
        let schema = value.record.as_ref().map(|r| &r.schema);
        let earlier = self
            .recall(&kept_key, schema, &inputs)
            .map(|k| (k.outputs.clone(), k.execution.clone()));
        ctx.set_output("reused", Value::Bool(earlier.is_some()))?;
        if let Some((outputs, execution)) = earlier {
            return publish(ctx, id, outputs, execution, choice.requested, fallback);
        }
        let session = self
            .session(key, || prepare(&session_options))
            .map_err(ierr)?;
        // A model resource records the schema it was validated with; a
        // backend that reads it differently now is not silently accepted.
        if let Some(record) = &value.record
            && !record.schema.is_null()
            && !session.schema().agrees_with(&record.schema)
        {
            return Err(NodeError::invalid_input(format!(
                "model `{}` {} reads with other inputs or outputs than when it was \
                 described; describe it again as a new version",
                record.id, record.version
            ))
            .with_code("model-schema-changed"));
        }
        let symbols = session.schema().check_inputs(&inputs.0).map_err(ierr)?;
        let outputs = session.run(&inputs.0, ctx.cancellation()).map_err(ierr)?;
        if ctx.is_cancelled() {
            // A result finished after cancellation is never published.
            return Err(NodeError::cancelled());
        }
        session
            .schema()
            .check_outputs(&outputs, symbols)
            .map_err(ierr)?;
        let execution = session.execution();
        let outputs = TensorMap(outputs);
        if keep > 0 {
            let size = |m: &TensorMap| m.0.values().map(Tensor::byte_len).sum::<u64>();
            self.kept.push(Kept {
                key: kept_key,
                schema: schema.cloned(),
                bytes: size(&inputs) + size(&outputs),
                inputs,
                outputs: outputs.clone(),
                execution: execution.clone(),
            });
            self.forget_beyond(keep);
        }
        publish(ctx, id, outputs, execution, choice.requested, fallback)
    }

    fn reset(&mut self) {
        self.sessions.clear();
        self.kept.clear();
    }
}

fn publish(
    ctx: &mut ExecContext<'_>,
    backend: String,
    outputs: TensorMap,
    execution: ov_core::ExecutionInfo,
    requested: String,
    fallback: Option<String>,
) -> Result<(), NodeError> {
    ctx.set_output("outputs", Value::custom(outputs))?;
    ctx.set_output("backend", Value::from(backend))?;
    ctx.set_output("device", Value::from(execution.device))?;
    ctx.set_output(
        "provider",
        Value::from(execution.provider.unwrap_or_default()),
    )?;
    let notes = execution.notes.into_iter().map(Value::from).collect();
    let notes = Value::list(core_types::STRING.into(), notes)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("notes", notes)?;
    ctx.set_output("requested", Value::from(requested))?;
    ctx.set_output("fallback", Value::from(fallback.unwrap_or_default()))
}

pub struct AiExtension;

impl Extension for AiExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.ai"),
            name: "OpenVision AI".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Models, tensor maps and inference over the registered backends.".into(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        r.register_type(TypeDefinition::new(
            MODEL,
            "Model",
            "A model file as read (format, name, size, checksum), to be run by an inference \
             backend that reads its format. Not a prepared session.",
        ));
        r.register_type(TypeDefinition::new(
            TENSOR_MAP,
            "Tensor Map",
            "Tensors by name: the inputs or outputs of a model.",
        ));
        let field = |id: &'static str, name: &str, ty: Type, description: &str| {
            FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
        };
        let spec = TypeDefinition::structure(
            TENSOR_SPEC,
            "Tensor Spec",
            "One input or output of a model: its name, element type and dimensions.",
            vec![
                field(
                    "name",
                    "Name",
                    core_types::STRING.into(),
                    "The tensor's name in the model.",
                ),
                field(
                    "element",
                    "Element Type",
                    core_types::STRING.into(),
                    "`f32` …, or the type tensors cannot hold.",
                ),
                field(
                    "shape",
                    "Shape",
                    Type::list(core_types::INT.into()),
                    "Fixed lengths; −1 where the length varies.",
                ),
                field(
                    "dims",
                    "Dimensions",
                    Type::list(core_types::STRING.into()),
                    "Each dimension: a length, a symbol (`batch`) or `?`.",
                ),
                field(
                    "rank_known",
                    "Rank Known",
                    core_types::BOOL.into(),
                    "False when the model does not state the rank.",
                ),
            ],
        );
        r.register_struct_nodes(&spec, CATEGORY)?;
        resource::register(r);
        post::register(r);
        prompts::register(r);
        tasks::register(r)?;
        segment::register(r)?;
        anomaly::register(r)?;
        vision::register(r)?;
        overlay::register(r);
        let variant = |id: &'static str, d: &str| {
            EnumVariant::new(VariantId::from_static(id), id).with_description(d)
        };
        r.register_type(TypeDefinition::enumeration(
            DEVICE_POLICY,
            "Device Policy",
            "How a device is chosen among a backend's devices; only `prefer` and `automatic` fall back, and say why.",
            vec![
                variant("exact", "The named device, or the run is invalid."),
                variant("cpu_only", "The first available CPU device."),
                variant("provider", "The first available device of the named execution provider, or the run is invalid."),
                variant("prefer", "The named device if available (and preparable), else the CPU."),
                variant("automatic", "The first available GPU, then NPU, then other local device, else the CPU; never a remote device."),
            ],
        ));
        r.register_type(spec);

        let input = |id: &'static str, name: &str, ty: Type, description: &str| {
            InputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
        };
        let output = |id: &'static str, name: &str, ty: Type, description: &str| {
            OutputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
        };
        let text = || Type::from(core_types::STRING);
        let backend_in = || {
            input(
                "backend",
                "Backend",
                text(),
                "A backend id; empty: the first available one that reads the model's format.",
            )
            .with_default(Literal::String(String::new()))
        };
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("ai.model.load"), "Load Model")
                .with_description(
                    "Reads a model file (at most 2 GiB, not through a symbolic link) and \
                     records its checksum. The format comes from the file name's suffix \
                     among the registered backends' formats, or is given. Files the model \
                     refers to (external data) are read only by plain name from the same \
                     folder (`external-data-refused` otherwise). Missing: \
                     `model-not-found`.",
                )
                .with_category(CATEGORY)
                .with_input(
                    input("path", "Path", text(), "The model file.").naming_file(&[".onnx"]),
                )
                .with_input(
                    input(
                        "format",
                        "Format",
                        text(),
                        "A format id (`onnx`); empty: from the suffix.",
                    )
                    .with_default(Literal::String(String::new())),
                )
                .with_output(output("model", "Model", MODEL.into(), "The model."))
                .with_capabilities(Capabilities::READS_FILES),
            Arc::new(|| Ok(Box::new(Load::default()) as Box<dyn Node>)),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("ai.model.inspect"), "Inspect Model")
                .with_description(
                    "The model's inputs and outputs as a backend reads them: names, element \
                     types and dimensions (fixed, symbolic or unknown), without preparing it.",
                )
                .with_category(CATEGORY)
                .with_input(input("model", "Model", MODEL.into(), "The model."))
                .with_input(backend_in())
                .with_output(output(
                    "inputs",
                    "Inputs",
                    Type::list(TENSOR_SPEC.into()),
                    "The model's inputs.",
                ))
                .with_output(output(
                    "outputs",
                    "Outputs",
                    Type::list(TENSOR_SPEC.into()),
                    "The model's outputs.",
                ))
                .with_output(output(
                    "backend",
                    "Backend",
                    text(),
                    "The backend that read it.",
                )),
            stateless(inspect),
        );
        r.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("ai.tensor_map.make"),
                "Make Tensor Map",
            )
            .with_description(
                "Tensors by name, from a list of names and a list of tensors of the same length.",
            )
            .with_category(CATEGORY)
            .with_input(input(
                "names",
                "Names",
                Type::list(text()),
                "One name per tensor, all different.",
            ))
            .with_input(input(
                "tensors",
                "Tensors",
                Type::list(core_types::TENSOR.into()),
                "The tensors.",
            ))
            .with_output(output(
                "map",
                "Map",
                TENSOR_MAP.into(),
                "The named tensors.",
            )),
            stateless(make_map),
        );
        r.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("ai.tensor_map.single"),
                "Single Tensor Map",
            )
            .with_description("A map of one named tensor: the input of a model with one input.")
            .with_category(CATEGORY)
            .with_input(input("name", "Name", text(), "The model's input name."))
            .with_input(input(
                "tensor",
                "Tensor",
                core_types::TENSOR.into(),
                "The tensor.",
            ))
            .with_output(output("map", "Map", TENSOR_MAP.into(), "The named tensor.")),
            stateless(single),
        );
        r.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("ai.tensor_map.insert"),
                "Add Tensor",
            )
            .with_description(
                "The map with one more named tensor (`duplicate-name` if the name is taken).",
            )
            .with_category(CATEGORY)
            .with_input(input("map", "Map", TENSOR_MAP.into(), "The named tensors."))
            .with_input(input("name", "Name", text(), "The new tensor's name."))
            .with_input(input(
                "tensor",
                "Tensor",
                core_types::TENSOR.into(),
                "The tensor.",
            ))
            .with_output(output(
                "map",
                "Map",
                TENSOR_MAP.into(),
                "The map with the tensor added.",
            )),
            stateless(insert),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("ai.tensor_map.get"), "Get Tensor")
                .with_description("The tensor of a name (`missing-tensor` if the map has none).")
                .with_category(CATEGORY)
                .with_input(input("map", "Map", TENSOR_MAP.into(), "The named tensors."))
                .with_input(input("name", "Name", text(), "The name."))
                .with_output(output(
                    "tensor",
                    "Tensor",
                    core_types::TENSOR.into(),
                    "The tensor.",
                )),
            stateless(get),
        );
        r.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("ai.tensor_map.names"),
                "Tensor Names",
            )
            .with_description("The names in a tensor map, in order.")
            .with_category(CATEGORY)
            .with_input(input("map", "Map", TENSOR_MAP.into(), "The named tensors."))
            .with_output(output("names", "Names", Type::list(text()), "The names.")),
            stateless(names),
        );
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("ai.infer"), "Run Model")
                .with_description(
                    "Runs a model on named input tensors with an inference \
                    backend. The inputs are checked against the model's schema \
                    before it runs (names, element types, ranks, fixed and \
                    symbolic dimensions), and the outputs after. The device \
                    follows Policy (ADR 0055): `exact` (Device, or \
                    `device-unavailable`), `cpu_only`, `provider` (the first \
                    available device of Provider), `prefer` (Device, otherwise \
                    the CPU) or `automatic` (the first available GPU, NPU or \
                    other local device, otherwise the CPU). Only `prefer` and \
                    `automatic` fall back, also when preparing the model on \
                    the chosen device fails, and Fallback says why. Prepared \
                    sessions are kept across runs (four per node; the least \
                    recently used is dropped). A failure makes the run \
                    invalid; it never produces empty outputs.",
                )
                .with_category(CATEGORY)
                .with_input(input("model", "Model", MODEL.into(), "The model."))
                .with_input(input("inputs", "Inputs", TENSOR_MAP.into(), "The model's inputs by name."))
                .with_input(backend_in())
                .with_input(
                    input("device", "Device", text(), "A device id of the backend.")
                        .with_default(Literal::String("cpu".into())),
                )
                .with_input(
                    input("policy", "Policy", DEVICE_POLICY.into(), "How the device is chosen.")
                        .with_default(Literal::String("exact".into())),
                )
                .with_input(
                    input("provider", "Provider", text(), "The execution provider, for the `provider` policy.")
                        .with_default(Literal::String(String::new())),
                )
                .with_input(
                    input("threads", "Threads", core_types::INT.into(), "Threads for one inference; 0: the backend's choice.")
                        .with_default(Literal::Int(0)),
                )
                .with_input(
                    input("keep", "Keep Results", core_types::INT.into(), "How many answers are kept (0 to 64, at most 512 MiB): the same inputs, bit for bit, to the same model on the same device are then not computed again. For a slow part that gets the same image many times, such as the image encoder of a promptable model.")
                        .with_default(Literal::Int(0)),
                )
                .with_output(output("outputs", "Outputs", TENSOR_MAP.into(), "The model's outputs by name."))
                .with_output(output("backend", "Backend", text(), "The backend that ran it."))
                .with_output(output("device", "Device", text(), "The device it actually ran on."))
                .with_output(output("provider", "Provider", text(), "The execution provider, where the backend has one."))
                .with_output(output("notes", "Notes", Type::list(text()), "What the backend can say about how it ran (placement, fallbacks); never more than it knows."))
                .with_output(output("requested", "Requested", text(), "The policy, in words (`prefer cuda:0`)."))
                .with_output(output("fallback", "Fallback", text(), "Why the device differs from the one requested; empty when it does not."))
                .with_output(output("reused", "Reused", core_types::BOOL.into(), "Whether this is a kept answer (Keep Results): nothing was computed.")),
            Arc::new(|| Ok(Box::new(Infer::default()) as Box<dyn Node>)),
        );
        Ok(())
    }
}

#[cfg(test)]
mod reading {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::read_bounded;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ov-ai-read-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_model_file_is_bounded_and_never_read_through_a_link() {
        let dir = folder("bounded");
        let file = dir.join("m.onnx");
        std::fs::write(&file, b"0123456789").unwrap();
        assert_eq!(read_bounded(&file, 10, "model").unwrap().len(), 10);
        // One byte over the limit: refused before reading it all.
        assert_eq!(
            read_bounded(&file, 9, "model").unwrap_err().code,
            "model-too-large"
        );
        assert_eq!(
            read_bounded(&dir, 10, "model").unwrap_err().code,
            "model-unreadable"
        );
        assert_eq!(
            read_bounded(&dir.join("missing.onnx"), 10, "model")
                .unwrap_err()
                .code,
            "model-not-found"
        );
        // A link to the file. Creating one needs a privilege on Windows
        // (Developer Mode or administrator): without it the case is skipped.
        let link = dir.join("link.onnx");
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&file, &link);
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&file, &link);
        match made {
            Ok(()) => {
                let err = read_bounded(&link, 10, "model").unwrap_err();
                assert_eq!(err.code, "external-data-refused", "{}", err.message);
            }
            Err(e) => eprintln!("skipped the link case: cannot create a symbolic link ({e})"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
