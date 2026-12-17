//! Model resources (ADR 0049): the `openvision.model` format of `ai.model`,
//! the nodes that describe and open models, and the agent tool that writes
//! a typed function per model.

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_core::checksum::sha256_text;
use ov_core::inference::{CompanionReader, contained};
use ov_core::serde_json::{self, Value as Json, json};
use ov_core::{
    AgentToolDefinition, EnumVariant, ExecContext, InferenceError, InputDefinition, Literal,
    ModelArtifact, ModelSchema, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, ResourceCodec, ResourceError, ResourceFile, ResourceFormatDefinition,
    ResourceSummary, SummaryTable, Type, TypeDefinition, TypeId, Value, VariantId, core_types,
    stateless,
};

use crate::{MODEL, ModelValue, ierr};

pub const FILE_FORMAT: &str = "openvision.model";
/// Version 2 added `constant_inputs`; a model without any is still written
/// as version 1, which earlier readers know.
pub const FILE_FORMAT_VERSION: u32 = 2;
pub const SUFFIX: &str = ".ovmodel.json";
/// What a model is for.
pub const TASK: TypeId = TypeId::from_static("ai.task");
pub const TASKS: [&str; 8] = [
    "classification",
    "detection",
    "segmentation",
    "anomaly",
    "keypoints",
    "embedding",
    "ocr",
    "custom",
];
/// The node that opens a model resource.
pub const OPEN: NodeTypeId = NodeTypeId::from_static("ai.model.open");

/// A file that belongs to a model, with its integrity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRecord {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

/// An input of the model that is the same for every picture: a memory of
/// good pictures, means, a covariance (ADR 0071). The tensor is a `.npy` file
/// of the resource; `ai.infer` gives it to the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantInput {
    /// The model's input.
    pub input: String,
    pub file: FileRecord,
}

/// What a model resource says about a model (ADR 0049).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelRecord {
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub task: String,
    pub model_format: String,
    /// The suffix the artefact's file name ends with (`.onnx`).
    pub suffix: String,
    pub sha256: String,
    pub bytes: u64,
    pub external: Vec<FileRecord>,
    pub constants: Vec<ConstantInput>,
    pub labels: Vec<String>,
    /// The schema a backend read when the model was described.
    pub schema: Json,
    pub preprocessing: Json,
    pub postprocessing: Json,
    pub provenance: BTreeMap<String, String>,
}

/// Provenance fields, in file order.
const PROVENANCE: [&str; 8] = [
    "source",
    "author",
    "licence",
    "created",
    "imported_from",
    "training_data",
    "evaluation",
    "notes",
];

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

impl ModelRecord {
    /// The files beside the model file.
    fn companions(&self) -> impl Iterator<Item = &FileRecord> {
        (self.external.iter()).chain(self.constants.iter().map(|c| &c.file))
    }

    fn to_json(&self) -> Json {
        let files = |list: &[FileRecord]| {
            list.iter()
                .map(|f| json!({"file": f.file, "sha256": f.sha256, "bytes": f.bytes}))
                .collect::<Vec<_>>()
        };
        let mut doc = json!({
            "format": FILE_FORMAT,
            "format_version": 1,
            "id": self.id,
            "version": self.version,
            "name": self.name,
            "description": self.description,
            "task": self.task,
            "model_format": self.model_format,
            "artifact": {"file": "", "suffix": self.suffix, "sha256": self.sha256, "bytes": self.bytes},
            "external_data": files(&self.external),
            "labels": self.labels,
            "schema": self.schema,
            "preprocessing": self.preprocessing,
            "postprocessing": self.postprocessing,
            "provenance": self.provenance,
        });
        if !self.constants.is_empty() {
            doc["format_version"] = Json::from(FILE_FORMAT_VERSION);
            doc["constant_inputs"] = (self.constants.iter())
                .map(|c| {
                    json!({"input": c.input, "file": c.file.file, "sha256": c.file.sha256,
                        "bytes": c.file.bytes})
                })
                .collect();
        }
        doc
    }

    fn from_json(doc: &Json) -> Result<(ModelRecord, String), ResourceError> {
        let bad = |m: String| ResourceError::new("invalid-model-file", m);
        let text = |v: &Json, key: &str| -> Result<String, ResourceError> {
            v.get(key)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| bad(format!("`{key}` is missing or not text")))
        };
        let file = |v: &Json| -> Result<FileRecord, ResourceError> {
            Ok(FileRecord {
                file: text(v, "file")?,
                sha256: text(v, "sha256")?,
                bytes: v.get("bytes").and_then(Json::as_u64).unwrap_or(0),
            })
        };
        let artifact = doc
            .get("artifact")
            .ok_or_else(|| bad("`artifact` is missing".into()))?;
        let artifact_file = text(artifact, "file")?;
        let record = ModelRecord {
            id: text(doc, "id")?,
            version: text(doc, "version")?,
            name: text(doc, "name").unwrap_or_default(),
            description: text(doc, "description").unwrap_or_default(),
            task: text(doc, "task")?,
            model_format: text(doc, "model_format")?,
            suffix: text(artifact, "suffix")?,
            sha256: text(artifact, "sha256")?,
            bytes: artifact.get("bytes").and_then(Json::as_u64).unwrap_or(0),
            external: doc
                .get("external_data")
                .and_then(Json::as_array)
                .map(|a| a.iter().map(file).collect::<Result<Vec<_>, _>>())
                .transpose()?
                .unwrap_or_default(),
            constants: (doc.get("constant_inputs").and_then(Json::as_array))
                .into_iter()
                .flatten()
                .map(|v| {
                    Ok(ConstantInput {
                        input: text(v, "input")?,
                        file: file(v)?,
                    })
                })
                .collect::<Result<_, ResourceError>>()?,
            labels: doc
                .get("labels")
                .and_then(Json::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|l| l.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            schema: doc.get("schema").cloned().unwrap_or(Json::Null),
            preprocessing: doc
                .get("preprocessing")
                .cloned()
                .unwrap_or_else(|| json!({})),
            postprocessing: doc
                .get("postprocessing")
                .cloned()
                .unwrap_or_else(|| json!({})),
            provenance: doc
                .get("provenance")
                .and_then(Json::as_object)
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        };
        if !valid_id(&record.id) {
            return Err(bad(format!("`{}` is not a model id", record.id)));
        }
        Ok((record, artifact_file))
    }
}

fn input_text(ctx: &ExecContext<'_>, port: &str) -> Result<String, NodeError> {
    let v: Arc<str> = ctx.input(port)?;
    Ok(v.trim().to_string())
}

fn json_object(ctx: &ExecContext<'_>, port: &str) -> Result<Json, NodeError> {
    let text = input_text(ctx, port)?;
    let text = if text.is_empty() {
        "{}".to_string()
    } else {
        text
    };
    let value: Json = serde_json::from_str(&text).map_err(|e| {
        NodeError::invalid_input(format!("`{port}` is not JSON: {e}"))
            .with_code("invalid-configuration")
    })?;
    if !value.is_object() {
        return Err(
            NodeError::invalid_input(format!("`{port}` must be a JSON object"))
                .with_code("invalid-configuration"),
        );
    }
    Ok(value)
}

fn model_value(ctx: &ExecContext<'_>) -> Result<ModelValue, NodeError> {
    ctx.input_value("model")?
        .downcast_ref::<ModelValue>()
        .cloned()
        .ok_or_else(|| NodeError::invalid_input("`model` is not a model"))
}

/// What describing a model sets (`ai.model.describe` and the model
/// resource source share it).
#[derive(Clone, Debug, Default)]
pub struct Description {
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub task: String,
    pub labels: Vec<String>,
    /// Provenance fields except `imported_from`, which is the file name.
    pub provenance: BTreeMap<String, String>,
    pub preprocessing: Json,
    pub postprocessing: Json,
    /// Inputs that are the same for every picture.
    pub constants: BTreeMap<String, ov_core::Tensor>,
    /// A backend id; empty: the first available one that reads the format.
    pub backend: String,
}

/// Gives a model its identity, labels, provenance and configuration, and
/// records the schema a backend reads from it (ADR 0049).
pub fn describe_artifact(
    artifact: ModelArtifact,
    backends: &ov_core::InferenceBackends,
    d: Description,
) -> Result<ModelValue, InferenceError> {
    if !valid_id(&d.id) {
        return Err(InferenceError::new(
            "invalid-model-id",
            format!(
                "`{}` is not a model id: lowercase words separated by dots (`acme.part_classifier`)",
                d.id
            ),
        ));
    }
    if d.version.is_empty()
        || d.version
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(InferenceError::new(
            "invalid-model-version",
            "a version is required, without spaces (`1.2.0`)",
        ));
    }
    if !TASKS.contains(&d.task.as_str()) {
        return Err(InferenceError::new(
            "invalid-model-task",
            format!("`{}` is not a task: {}", d.task, TASKS.join(", ")),
        ));
    }
    for (key, value) in [
        ("preprocessing", &d.preprocessing),
        ("postprocessing", &d.postprocessing),
    ] {
        if !value.is_object() {
            return Err(InferenceError::new(
                "invalid-configuration",
                format!("`{key}` must be a JSON object"),
            ));
        }
    }
    let chosen = backends.select(&d.backend, &artifact.format)?.clone();
    let backend = chosen.backend.clone();
    let schema: ModelSchema =
        contained("inspect", || backend.inspect(&artifact)).and_then(|r| r)?;
    check_preprocessing(&d.preprocessing, &schema)?;
    check_postprocessing(&d.postprocessing, &schema)?;
    let constants = check_constants(&d.constants, &d.preprocessing, &schema)?;
    let mut external = Vec::new();
    for file in &schema.external_files {
        let bytes = artifact.companion(file)?;
        external.push(FileRecord {
            file: file.to_string(),
            sha256: sha256_text(&bytes),
            bytes: bytes.len() as u64,
        });
    }
    let lower = artifact.name.to_ascii_lowercase();
    let suffix = chosen
        .description
        .formats
        .iter()
        .flat_map(|f| f.suffixes.iter())
        .find(|s| lower.ends_with(&s.to_ascii_lowercase()))
        .cloned()
        .or_else(|| {
            artifact
                .name
                .rfind('.')
                .map(|at| artifact.name[at..].to_string())
        })
        .unwrap_or_default();
    let mut provenance: BTreeMap<String, String> = d
        .provenance
        .into_iter()
        .filter(|(k, v)| PROVENANCE.contains(&k.as_str()) && k != "imported_from" && !v.is_empty())
        .collect();
    provenance.insert("imported_from".into(), artifact.name.clone());
    let record = ModelRecord {
        id: d.id,
        version: d.version,
        name: d.name,
        description: d.description,
        task: d.task,
        model_format: artifact.format.clone(),
        suffix,
        sha256: artifact.checksum.clone(),
        bytes: artifact.bytes.len() as u64,
        external,
        constants,
        labels: d.labels,
        schema: serde_json::to_value(&schema).unwrap_or(Json::Null),
        preprocessing: d.preprocessing,
        postprocessing: d.postprocessing,
        provenance,
    };
    Ok(ModelValue {
        artifact,
        record: Some(Arc::new(record)),
        constants: Arc::new(d.constants),
    })
}

/// Constant inputs must be inputs of the model with the shape it declares,
/// and not the one the picture goes to.
fn check_constants(
    constants: &BTreeMap<String, ov_core::Tensor>,
    preprocessing: &Json,
    schema: &ModelSchema,
) -> Result<Vec<ConstantInput>, InferenceError> {
    let picture = preprocessing.get("input").and_then(Json::as_str);
    constants
        .iter()
        .map(|(name, tensor)| {
            let invalid = |m: String| InferenceError::new("invalid-constant-input", m);
            let input = (schema.inputs.iter().find(|i| &i.name == name))
                .filter(|_| picture != Some(name))
                .ok_or_else(|| invalid(format!("`{name}` is not an input a constant can go to")))?;
            (ModelSchema {
                inputs: vec![input.clone()],
                ..schema.clone()
            })
            .check_inputs(&BTreeMap::from([(name.clone(), tensor.clone())]))?;
            let bytes = tensor.to_npy().map_err(|e| invalid(e.to_string()))?;
            Ok(ConstantInput {
                input: name.clone(),
                file: FileRecord {
                    file: String::new(),
                    sha256: sha256_text(&bytes),
                    bytes: bytes.len() as u64,
                },
            })
        })
        .collect()
}

fn describe(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let model = model_value(ctx)?;
    let labels: Vec<String> = match ctx.input_value("labels")? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| v.to_string().trim_matches('"').to_string())
            .collect(),
        _ => Vec::new(),
    };
    let mut provenance = BTreeMap::new();
    for key in PROVENANCE {
        if key != "imported_from" {
            provenance.insert(key.to_string(), input_text(ctx, key)?);
        }
    }
    let requested: Arc<str> = ctx.input("backend")?;
    let d = Description {
        id: input_text(ctx, "id")?,
        version: input_text(ctx, "version")?,
        name: input_text(ctx, "name")?,
        description: input_text(ctx, "description")?,
        task: ctx.input_variant("task")?.to_string(),
        labels,
        provenance,
        preprocessing: json_object(ctx, "preprocessing")?,
        postprocessing: json_object(ctx, "postprocessing")?,
        constants: (*model.constants).clone(),
        backend: requested.to_string(),
    };
    let value = describe_artifact(model.artifact, ctx.inference_backends(), d).map_err(ierr)?;
    ctx.set_output("model", Value::custom(value))
}

/// Creates a model resource from a model file (ADR 0057): the options name
/// its identity, version, task, labels (or a label file beside it, one
/// label per line), provenance and configuration; a backend reads its
/// schema. The model file and its external data are verified and copied
/// into the resource by the codec.
pub struct ModelSource;

/// The options of [`ModelSource`], as a JSON Schema.
pub fn source_options() -> Json {
    let text = |d: &str| json!({"type": "string", "description": d});
    json!({
        "type": "object",
        "required": ["id", "version"],
        "properties": {
            "id": text("Stable identity: lowercase words separated by dots (`acme.part_classifier`)."),
            "version": text("The version to record, without spaces (`1.0.0`)."),
            "name": text("A name for people."),
            "description": text("What the model does."),
            "task": {"type": "string", "enum": TASKS, "default": "custom", "description": "What the model's outputs mean."},
            "labels": {"type": "array", "items": {"type": "string"}, "description": "Class names in output order."},
            "labels_file": text("A text file beside the model with one label per line, instead of `labels`."),
            "licence": text("The licence of the model's weights (SPDX where possible)."),
            "source": text("Where it comes from (URL and revision)."),
            "author": text("Who trained or published it."),
            "created": text("When it was created."),
            "training_data": text("What it was trained on."),
            "evaluation": text("How it was evaluated."),
            "notes": text("Anything else (restrictions, attribution)."),
            "preprocessing": crate::preprocess::Preprocessing::schema(),
            "postprocessing": crate::presets::Postprocessing::schema(),
            "constant_inputs": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Model inputs that are the same for every picture (a memory of good pictures, means): input name → a `.npy` file beside the model. They become part of the resource, and `ai.infer` gives them to the model."},
            "backend": text("A backend id; empty: the first available one that reads the format.")
        }
    })
}

impl ov_core::ResourceSource for ModelSource {
    fn starter(
        &self,
        request: &ov_core::StarterRequest<'_>,
    ) -> Option<Result<Json, ResourceError>> {
        let record = request
            .value
            .downcast_ref::<ModelValue>()
            .and_then(|m| m.record.clone());
        Some(match record {
            Some(r) => crate::presets::starter(&r, request.path),
            None => Err(ResourceError::new(
                "model-not-described",
                "the model has no description to test",
            )),
        })
    }

    fn create(&self, request: &mut ov_core::SourceRequest<'_>) -> Result<Value, ResourceError> {
        let options = request.options;
        let bad = |m: String| ResourceError::new("invalid-resource-options", m);
        let text = |key: &str| -> Result<String, ResourceError> {
            match options.get(key) {
                None | Some(Json::Null) => Ok(String::new()),
                Some(Json::String(s)) => Ok(s.trim().to_string()),
                Some(_) => Err(bad(format!("`{key}` must be text"))),
            }
        };
        let object = |key: &str| -> Result<Json, ResourceError> {
            match options.get(key) {
                None | Some(Json::Null) => Ok(json!({})),
                Some(v) if v.is_object() => Ok(v.clone()),
                Some(_) => Err(bad(format!("`{key}` must be a JSON object"))),
            }
        };
        let mut labels: Vec<String> = match options.get("labels") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|l| {
                    l.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| bad("`labels` must be a list of text".into()))
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(bad("`labels` must be a list of text".into())),
        };
        let labels_file = text("labels_file")?;
        if !labels_file.is_empty() {
            if !labels.is_empty() {
                return Err(bad("give `labels` or `labels_file`, not both".into()));
            }
            let bytes = (request.companion)(&labels_file)?;
            let content = String::from_utf8(bytes)
                .map_err(|_| bad(format!("`{labels_file}` is not UTF-8 text")))?;
            labels = content
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .collect();
            while labels.last().is_some_and(String::is_empty) {
                labels.pop();
            }
        }
        let mut constants = BTreeMap::new();
        for (input, file) in object("constant_inputs")?.as_object().into_iter().flatten() {
            let name = (file.as_str())
                .ok_or_else(|| bad(format!("`constant_inputs.{input}` is not a file name")))?;
            let tensor = ov_core::Tensor::from_npy(&(request.companion)(name)?)
                .map_err(|e| ResourceError::new(e.code(), format!("`{name}`: {e}")))?;
            constants.insert(input.clone(), tensor);
        }
        let task = match text("task")? {
            t if t.is_empty() => "custom".to_string(),
            t => t,
        };
        let mut provenance = BTreeMap::new();
        for key in PROVENANCE {
            if key != "imported_from" {
                provenance.insert(key.to_string(), text(key)?);
            }
        }
        let d = Description {
            id: text("id")?,
            version: text("version")?,
            name: text("name")?,
            description: text("description")?,
            task,
            labels,
            provenance,
            preprocessing: object("preprocessing")?,
            postprocessing: object("postprocessing")?,
            constants,
            backend: text("backend")?,
        };
        let to_resource = |e: InferenceError| ResourceError::new(e.code, e.message);
        let format =
            crate::format_of(request.file_name, "", request.backends).map_err(to_resource)?;
        let checksum = sha256_text(&request.bytes);
        let companion = request.companion.clone();
        let reader: ov_core::inference::CompanionReader = Arc::new(move |file: &str| {
            companion(file).map_err(|e| InferenceError::new(e.code, e.message))
        });
        let artifact = ModelArtifact::new(
            format,
            request.file_name,
            std::mem::take(&mut request.bytes),
            checksum,
        )
        .with_companions(reader);
        let value = describe_artifact(artifact, request.backends, d).map_err(to_resource)?;
        Ok(Value::custom(value))
    }
}

/// A recorded preprocessing must be valid and name an input of the model
/// with the rank its layout makes (ADR 0058).
fn check_preprocessing(spec: &Json, schema: &ModelSchema) -> Result<(), InferenceError> {
    let invalid = |m: String| InferenceError::new("invalid-preprocessing", m);
    let Some(p) = crate::preprocess::Preprocessing::parse(spec).map_err(|e| invalid(e.message))?
    else {
        return Ok(());
    };
    let Some(input) = schema.inputs.iter().find(|i| i.name == p.input) else {
        let names: Vec<&str> = schema.inputs.iter().map(|i| i.name.as_str()).collect();
        return Err(invalid(format!(
            "`input` is `{}`; the model's inputs are {}",
            p.input,
            names.join(", ")
        )));
    };
    let rank = if p.layout.starts_with('n') { 4 } else { 3 };
    if let Some(shape) = input.shape.as_ref().filter(|s| s.len() != rank) {
        return Err(invalid(format!(
            "layout {} makes a rank-{rank} tensor; input `{}` has rank {}",
            p.layout,
            p.input,
            shape.len()
        )));
    }
    Ok(())
}

/// A recorded postprocessing must be valid and name outputs of the model.
fn check_postprocessing(spec: &Json, schema: &ModelSchema) -> Result<(), InferenceError> {
    let Some(p) = crate::presets::Postprocessing::parse(spec)
        .map_err(|e| InferenceError::new(e.code, e.message))?
    else {
        return Ok(());
    };
    for name in p.outputs.values() {
        if !schema.outputs.iter().any(|o| &o.name == name) {
            let names: Vec<&str> = schema.outputs.iter().map(|o| o.name.as_str()).collect();
            return Err(InferenceError::new(
                "invalid-postprocessing",
                format!(
                    "`{name}` is not an output of the model ({})",
                    names.join(", ")
                ),
            ));
        }
    }
    Ok(())
}

/// One file of a model resource: where it is and what it holds.
type FileIdentity = (std::path::PathBuf, ov_core::ContentKey);

/// Models opened in this process, by the identity of every file of their
/// resource (the `.ovmodel.json`, the model, its external data): opening
/// the same unchanged resource again gives the model read and verified the
/// first time instead of verifying it again (1.1 s for a 141 MB model). What
/// the files hold is compared each time: a file that is replaced is noticed,
/// whatever its size and times (docs/security-review.md). At most
/// `OPENED_MODELS` entries, the oldest dropped first; the bytes are those
/// the model value holds anyway.
static OPENED: std::sync::Mutex<Vec<(Vec<FileIdentity>, Value)>> =
    std::sync::Mutex::new(Vec::new());
const OPENED_MODELS: usize = 4;

fn identity(path: &std::path::Path) -> Option<FileIdentity> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((path.to_path_buf(), ov_core::file_key(path)?))
}

/// The identities of the files a resource names, or `None` when any is
/// missing, a link or unreadable (the full read then reports why).
fn resource_identity(main: &std::path::Path) -> Option<Vec<FileIdentity>> {
    let text = std::fs::read(main).ok()?;
    if text.len() > 16 * 1024 * 1024 {
        return None;
    }
    let doc: Json = serde_json::from_slice(&text).ok()?;
    let (record, artifact) = ModelRecord::from_json(&doc).ok()?;
    let dir = main.parent()?;
    let mut ids = vec![identity(main)?];
    for name in
        std::iter::once(artifact.as_str()).chain((record.companions()).map(|f| f.file.as_str()))
    {
        if !ov_core::persistence::is_plain_file_name(name) {
            return None;
        }
        ids.push(identity(&dir.join(name))?);
    }
    Some(ids)
}

fn open(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: Arc<str> = ctx.input("path")?;
    let version = input_text(ctx, "version")?;
    let sha = input_text(ctx, "sha256")?;
    let full = ctx.resolve_path(&path);
    let key = resource_identity(&full);
    // The model and what lies beside it are read too.
    for (file, ..) in key.iter().flatten() {
        ctx.depends_on(file.clone());
    }
    let cached = key.as_ref().and_then(|k| {
        OPENED
            .lock()
            .ok()?
            .iter()
            .find(|(id, _)| id == k)
            .map(|(_, v)| v.clone())
    });
    let value = match cached {
        Some(value) => value,
        None => {
            let value = read_and_verify(&full)?;
            // Replaced while it was read: what was read is not what is there.
            let key = key.filter(|before| resource_identity(&full).as_ref() == Some(before));
            if let (Some(k), Ok(mut opened)) = (key, OPENED.lock()) {
                opened.retain(|(id, _)| id[0].0 != k[0].0);
                if opened.len() >= OPENED_MODELS {
                    opened.remove(0);
                }
                opened.push((k, value.clone()));
            }
            value
        }
    };
    check_reference(&value, &version, &sha)?;
    ctx.set_output("model", value)
}

fn read_and_verify(full: &std::path::Path) -> Result<Value, NodeError> {
    ov_core::read_resource(&format(), full)
        .map(|r| r.value)
        .map_err(|e| {
            let code = match e.code {
                "resource-not-found" => "model-not-found",
                other => other,
            };
            NodeError::invalid_input(format!("model `{}`: {}", full.display(), e.message))
                .with_code(code)
        })
}

fn check_reference(value: &Value, version: &str, sha: &str) -> Result<(), NodeError> {
    let record = value
        .downcast_ref::<ModelValue>()
        .and_then(|m| m.record.clone())
        .ok_or_else(|| NodeError::internal("the model file gave no model"))?;
    if (!version.is_empty() && version != record.version)
        || (!sha.is_empty() && sha != record.sha256)
    {
        return Err(NodeError::invalid_input(format!(
            "the workflow asks for `{}` version `{}` ({}), the file holds version `{}` ({}): \
             upgrade the reference explicitly",
            record.id,
            if version.is_empty() { "any" } else { version },
            if sha.is_empty() { "any checksum" } else { sha },
            record.version,
            record.sha256
        ))
        .with_code("model-version-mismatch"));
    }
    Ok(())
}

fn preprocess(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let model = model_value(ctx)?;
    let image: ov_core::Image = ctx.input("image")?;
    let record = model.record.as_deref().ok_or_else(|| {
        NodeError::invalid_input(
            "the model was not opened from a model resource: it records no preprocessing",
        )
        .with_code("no-preprocessing")
    })?;
    let spec =
        crate::preprocess::Preprocessing::parse(&record.preprocessing)?.ok_or_else(|| {
            NodeError::invalid_input(format!(
            "model {} {} records no preprocessing; describe it in its resource (the Model Manager, \
             `ov resource create --options`)",
            record.id, record.version
        ))
        .with_code("no-preprocessing")
        })?;
    let seen = spec.image(&image, ctx.cancellation())?;
    let tensor = spec.tensor(&seen)?;
    let mut map = std::collections::BTreeMap::new();
    map.insert(spec.input.clone(), tensor.clone());
    ctx.set_output("inputs", Value::Custom(Arc::new(crate::TensorMap(map))))?;
    ctx.set_output("tensor", Value::Tensor(tensor))?;
    ctx.set_output("image", Value::Image(seen))?;
    ctx.set_output("input", Value::from(spec.input))
}

fn info(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let model = model_value(ctx)?;
    let r = model.record.as_deref();
    let text = |f: &dyn Fn(&crate::resource::ModelRecord) -> String| {
        Value::from(r.map(f).unwrap_or_default())
    };
    ctx.set_output("described", Value::Bool(r.is_some()))?;
    ctx.set_output("id", text(&|r| r.id.clone()))?;
    ctx.set_output("version", text(&|r| r.version.clone()))?;
    ctx.set_output("name", text(&|r| r.name.clone()))?;
    ctx.set_output("task", text(&|r| r.task.clone()))?;
    ctx.set_output(
        "licence",
        text(&|r| r.provenance.get("licence").cloned().unwrap_or_default()),
    )?;
    ctx.set_output("sha256", Value::from(model.artifact.checksum.clone()))?;
    let labels = r
        .map(|r| r.labels.iter().map(|l| Value::from(l.as_str())).collect())
        .unwrap_or_default();
    let labels = Value::list(core_types::STRING.into(), labels)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("labels", labels)
}

struct ModelCodec;

fn resource_error(e: InferenceError) -> ResourceError {
    ResourceError::new(e.code, e.message)
}

impl ResourceCodec for ModelCodec {
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
        let model = value.downcast_ref::<ModelValue>().ok_or_else(|| {
            ResourceError::new(
                "type-mismatch",
                format!("`{}` is not a model", value.value_type()),
            )
        })?;
        let record = model.record.as_deref().ok_or_else(|| {
            ResourceError::new(
                "model-not-described",
                "a model is saved with its identity, version and provenance: describe it with \
                 `ai.model.describe` first",
            )
        })?;
        let artifact_name = format!("{stem}{}", record.suffix);
        // Named after the resource, so that two versions of a model can lie
        // in one folder.
        let mut record = record.clone();
        for c in &mut record.constants {
            let plain = |ch: char| if ch.is_ascii_alphanumeric() { ch } else { '_' };
            let input: String = c.input.chars().map(plain).collect();
            c.file.file = format!("{stem}.{input}.npy");
        }
        let mut doc = record.to_json();
        doc["artifact"]["file"] = Json::from(artifact_name.clone());
        let main = serde_json::to_vec_pretty(&doc)
            .map_err(|e| ResourceError::new("invalid-model-file", e.to_string()))?;
        let mut files = vec![
            ResourceFile {
                name: format!("{stem}{SUFFIX}"),
                bytes: main,
            },
            ResourceFile {
                name: artifact_name,
                bytes: model.artifact.bytes.to_vec(),
            },
        ];
        for f in &record.external {
            let bytes = model.artifact.companion(&f.file).map_err(resource_error)?;
            if sha256_text(&bytes) != f.sha256 {
                return Err(ResourceError::new(
                    "checksum-mismatch",
                    format!("`{}` changed since the model was described", f.file),
                ));
            }
            files.push(ResourceFile {
                name: f.file.clone(),
                bytes,
            });
        }
        for c in &record.constants {
            let bytes = (model.constants.get(&c.input))
                .ok_or_else(|| ResourceError::new("invalid-model-file", "a tensor is missing"))?
                .to_npy()
                .map_err(|e| ResourceError::new(e.code(), e.to_string()))?;
            files.push(ResourceFile {
                name: c.file.file.clone(),
                bytes,
            });
        }
        Ok(files)
    }

    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
        let doc: Json = serde_json::from_slice(main)
            .map_err(|e| ResourceError::new("invalid-model-file", format!("not JSON: {e}")))?;
        if doc.get("format").and_then(Json::as_str) != Some(FILE_FORMAT) {
            return Err(ResourceError::new(
                "invalid-model-file",
                format!("not an {FILE_FORMAT} file"),
            ));
        }
        doc.get("format_version")
            .and_then(Json::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
            .ok_or_else(|| ResourceError::new("invalid-model-file", "`format_version` is missing"))
    }

    fn decode(
        &self,
        main: &[u8],
        companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError> {
        let doc: Json = serde_json::from_slice(main)
            .map_err(|e| ResourceError::new("invalid-model-file", format!("not JSON: {e}")))?;
        let (record, artifact_file) = ModelRecord::from_json(&doc)?;
        let verify = |name: &str, bytes: &[u8], expected: &str| {
            let actual = sha256_text(bytes);
            if actual != expected {
                return Err(ResourceError::new(
                    "checksum-mismatch",
                    format!("`{name}` has {actual}, the model file records {expected}"),
                ));
            }
            Ok(())
        };
        let bytes = companion(&artifact_file)?;
        verify(&artifact_file, &bytes, &record.sha256)?;
        // External data is read and verified now, and served from memory:
        // a file changed after opening is never read.
        let mut verified = BTreeMap::new();
        for f in &record.external {
            let data = companion(&f.file)?;
            verify(&f.file, &data, &f.sha256)?;
            verified.insert(f.file.clone(), Arc::new(data));
        }
        let mut constants = BTreeMap::new();
        for c in &record.constants {
            let data = companion(&c.file.file)?;
            verify(&c.file.file, &data, &c.file.sha256)?;
            let tensor = ov_core::Tensor::from_npy(&data)
                .map_err(|e| ResourceError::new(e.code(), format!("`{}`: {e}", c.file.file)))?;
            constants.insert(c.input.clone(), tensor);
        }
        let verified = Arc::new(verified);
        let reader: CompanionReader = Arc::new(move |name: &str| {
            verified.get(name).map(|d| d.to_vec()).ok_or_else(|| {
                InferenceError::new(
                    "external-data-refused",
                    format!("`{name}` is not one of the model's recorded files"),
                )
            })
        });
        let artifact = ModelArtifact::new(
            record.model_format.clone(),
            artifact_file,
            bytes,
            record.sha256.clone(),
        )
        .with_companions(reader);
        Ok(Value::custom(ModelValue {
            artifact,
            record: Some(Arc::new(record)),
            constants: Arc::new(constants),
        }))
    }

    fn summarize(&self, value: &Value) -> ResourceSummary {
        let mut details = BTreeMap::new();
        let Some((model, record)) = value
            .downcast_ref::<ModelValue>()
            .and_then(|m| Some((m, m.record.clone()?)))
        else {
            return ResourceSummary {
                tables: Vec::new(),
                name: None,
                checksum: None,
                details,
            };
        };
        details.insert("id".into(), record.id.clone());
        details.insert("version".into(), record.version.clone());
        details.insert("task".into(), record.task.clone());
        details.insert("model_format".into(), record.model_format.clone());
        details.insert("bytes".into(), record.bytes.to_string());
        details.insert("labels".into(), record.labels.len().to_string());
        details.insert(
            "external_data".into(),
            record
                .external
                .iter()
                .map(|f| f.file.clone())
                .collect::<Vec<_>>()
                .join(", "),
        );
        for (k, v) in &record.provenance {
            details.insert(format!("provenance.{k}"), v.clone());
        }
        details.insert("schema".into(), record.schema.to_string());
        if record
            .preprocessing
            .as_object()
            .is_some_and(|o| !o.is_empty())
        {
            details.insert("preprocessing".into(), record.preprocessing.to_string());
        }
        if record
            .postprocessing
            .as_object()
            .is_some_and(|o| !o.is_empty())
        {
            details.insert("postprocessing".into(), record.postprocessing.to_string());
        }
        let specs = |key: &str| -> Vec<Vec<String>> {
            record
                .schema
                .get(key)
                .and_then(Json::as_array)
                .map(|list| {
                    list.iter()
                        .map(|spec| {
                            let field = |k: &str| {
                                spec.get(k).map_or_else(String::new, |v| match v {
                                    Json::String(s) => s.clone(),
                                    Json::Null => "?".into(),
                                    other => other.to_string(),
                                })
                            };
                            let dims = match spec.get("shape") {
                                Some(Json::Array(d)) => format!(
                                    "[{}]",
                                    d.iter()
                                        .map(|x| {
                                            if let Some(n) = x.get("fixed") {
                                                n.to_string()
                                            } else if let Some(Json::String(s)) = x.get("symbolic")
                                            {
                                                s.clone()
                                            } else {
                                                "?".into()
                                            }
                                        })
                                        .collect::<Vec<_>>()
                                        .join(" × ")
                                ),
                                _ => "any rank".into(),
                            };
                            vec![field("name"), field("element"), dims]
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut tables = vec![
            SummaryTable::new("Inputs", &["name", "element", "shape"], specs("inputs")),
            SummaryTable::new("Outputs", &["name", "element", "shape"], specs("outputs")),
        ];
        if !record.labels.is_empty() {
            tables.push(SummaryTable::new(
                "Labels",
                &["index", "label"],
                record
                    .labels
                    .iter()
                    .enumerate()
                    .map(|(i, l)| vec![i.to_string(), l.clone()]),
            ));
        }
        let mut files = vec![vec![
            format!("model ({})", record.suffix),
            record.bytes.to_string(),
            record.sha256.clone(),
        ]];
        files.extend(
            record
                .companions()
                .map(|f| vec![f.file.clone(), f.bytes.to_string(), f.sha256.clone()]),
        );
        if !record.constants.is_empty() {
            let rows = (model.constants.iter()).map(|(input, t)| {
                let shape: Vec<String> = t.shape().iter().map(usize::to_string).collect();
                vec![
                    input.clone(),
                    t.element().name().into(),
                    format!("[{}]", shape.join(" × ")),
                ]
            });
            tables.push(SummaryTable::new(
                "Constant inputs",
                &["input", "element", "shape"],
                rows,
            ));
        }
        tables.push(SummaryTable::new(
            "Files",
            &["file", "bytes", "sha256"],
            files,
        ));
        ResourceSummary {
            tables,
            name: Some(if record.name.is_empty() {
                record.id.clone()
            } else {
                record.name.clone()
            }),
            checksum: Some(record.sha256.clone()),
            details,
        }
    }
}

/// The resource format of `ai.model`, loaded by `ai.model.open`.
pub fn format() -> ResourceFormatDefinition {
    ResourceFormatDefinition::new(
        MODEL,
        FILE_FORMAT,
        FILE_FORMAT_VERSION,
        SUFFIX,
        "A model: a JSON description (id, version, task, labels, schema, provenance, \
         pre- and postprocessing configuration) with the model file, its external data and the \
         tensors of its constant inputs beside it, each verified by SHA-256 when read.",
        Arc::new(ModelCodec),
    )
    .with_max_bytes(8 * 1024 * 1024 * 1024)
    .with_loader(OPEN, PortId::from_static("path"))
    .with_pinned_input(PortId::from_static("version"), "version")
    .with_pinned_input(PortId::from_static("sha256"), "checksum")
    .with_source(
        ov_core::ResourceSourceDescription {
            suffixes: Vec::new(),
            description: "A model file of a format a registered backend reads (`.onnx` …), \
                          with its external data beside it; a backend reads its schema."
                .into(),
            options: source_options(),
            presets: crate::presets::presets(),
        },
        Arc::new(ModelSource),
    )
}

// --------------------------------------------------------- typed function

/// An interface id from a tensor name: lowercase letters, digits and `_`,
/// starting with a letter, unique among `taken`.
fn port_id(name: &str, taken: &mut Vec<String>) -> String {
    let mut id: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    id = id.trim_matches('_').to_string();
    if !id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id = format!("t_{id}");
    }
    let base = id.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}_{n}");
        n += 1;
    }
    taken.push(id.clone());
    id
}

fn signature(spec: &Json) -> String {
    let element = spec
        .get("element")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let dims: Vec<String> = spec
        .get("shape")
        .and_then(Json::as_array)
        .map(|s| {
            s.iter()
                .map(|d| match d {
                    Json::Object(o) => match (o.get("fixed"), o.get("symbolic")) {
                        (Some(n), _) => n.to_string(),
                        (_, Some(Json::String(s))) => s.clone(),
                        _ => "?".into(),
                    },
                    Json::String(s) if s == "dynamic" => "?".into(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    format!("{element} [{}]", dims.join(", "))
}

/// The edit commands of a subgraph that runs one model version with one
/// `core.tensor` port per model input and output (ADR 0049).
pub fn model_function(args: &Json) -> Result<Json, String> {
    let text = |key: &str| {
        args.get(key)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("`{key}` is required"))
    };
    let path = text("path")?;
    let id = text("id")?;
    let version = text("version")?;
    let sha = text("sha256")?;
    let schema = match args.get("schema") {
        Some(Json::String(s)) => {
            serde_json::from_str::<Json>(s).map_err(|e| format!("`schema`: {e}"))?
        }
        Some(s) => s.clone(),
        None => {
            return Err("`schema` is required (the model file's, or `inspect_resource`'s)".into());
        }
    };
    let list = |key: &str| -> Result<Vec<Json>, String> {
        schema
            .get(key)
            .and_then(Json::as_array)
            .cloned()
            .ok_or_else(|| format!("the schema has no `{key}`"))
    };
    let (inputs, outputs) = (list("inputs")?, list("outputs")?);
    if inputs.is_empty() || outputs.is_empty() {
        return Err("a model function needs at least one input and one output".into());
    }
    let mut taken = Vec::new();
    let subgraph = match args.get("subgraph").and_then(Json::as_str) {
        Some(s) => s.to_string(),
        None => port_id(&format!("model_{id}_v{version}"), &mut taken),
    };
    let name = args
        .get("name")
        .and_then(Json::as_str)
        .unwrap_or(&id)
        .to_string();
    let within = |command: Json| json!({"op": "within", "subgraph": subgraph, "command": command});
    let node = |node_id: &str, ty: &str, inputs: Json| {
        within(json!({"op": "insert_node", "id": node_id,
            "node": {"type": ty, "type_version": 1, "inputs": inputs}}))
    };
    let mut ops = vec![json!({
        "op": "set_subgraph", "id": subgraph,
        "name": format!("{name} {version}"),
        "description": format!(
            "Runs model `{id}` version {version} ({sha}) from `{path}` with typed tensor ports, \
             one per model input and output. Generated by `openvision.ai.model_function`."),
        "category": "Models"
    })];
    let mut ports = Vec::new();
    for (k, spec) in inputs.iter().enumerate() {
        let tensor = spec
            .get("name")
            .and_then(Json::as_str)
            .ok_or("an input has no name")?;
        let port = port_id(tensor, &mut ports);
        ops.push(within(json!({"op": "set_workflow_input", "id": port,
            "input": {"type": "core.tensor",
                      "description": format!("Model input `{tensor}`: {}.", signature(spec))}})));
        let inputs = if k == 0 {
            json!({"name": {"const": tensor}, "tensor": {"input": port}})
        } else {
            json!({"map": {"connection": {"node": format!("inputs_{}", k - 1), "port": "map"}},
                   "name": {"const": tensor}, "tensor": {"input": port}})
        };
        let ty = if k == 0 {
            "ai.tensor_map.single"
        } else {
            "ai.tensor_map.insert"
        };
        ops.push(node(&format!("inputs_{k}"), ty, inputs));
    }
    ops.push(node(
        "model",
        "ai.model.open",
        json!({
        "path": {"const": path}, "version": {"const": version}, "sha256": {"const": sha}}),
    ));
    ops.push(node(
        "infer",
        "ai.infer",
        json!({
        "model": {"connection": {"node": "model", "port": "model"}},
        "inputs": {"connection": {"node": format!("inputs_{}", inputs.len() - 1), "port": "map"}}}),
    ));
    for (k, spec) in outputs.iter().enumerate() {
        let tensor = spec
            .get("name")
            .and_then(Json::as_str)
            .ok_or("an output has no name")?;
        let port = port_id(tensor, &mut ports);
        let get = format!("output_{k}");
        ops.push(node(&get, "ai.tensor_map.get", json!({
            "map": {"connection": {"node": "infer", "port": "outputs"}}, "name": {"const": tensor}})));
        ops.push(within(json!({"op": "set_workflow_output", "id": port,
            "output": {"type": "core.tensor",
                       "description": format!("Model output `{tensor}`: {}.", signature(spec)),
                       "source": {"node": get, "port": "tensor"}}})));
    }
    Ok(json!({"subgraph": subgraph, "operations": ops}))
}

pub(crate) fn register(r: &mut Registrar) {
    let descriptions = [
        "Scores per class for a whole input or region.",
        "Objects with a class, a score and geometry.",
        "A class or score per pixel.",
        "How unusual an input or its regions are.",
        "Named points and poses.",
        "Vectors to compare inputs by similarity.",
        "Text in an image.",
        "Anything else: named tensors in and out.",
    ];
    r.register_type(TypeDefinition::enumeration(
        TASK,
        "Model Task",
        "What a model is for. A task names the kind of outputs; it never turns scores into \
         decisions.",
        TASKS
            .iter()
            .zip(descriptions)
            .map(|(t, d)| EnumVariant::new(VariantId::from_static(t), *t).with_description(d))
            .collect(),
    ));
    r.register_resource_format(format());
    let input = |id: &'static str, name: &str, ty: Type, description: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
    };
    let text_in = |id: &'static str, name: &str, description: &str| {
        input(id, name, core_types::STRING.into(), description)
            .with_default(Literal::String(String::new()))
    };
    let output = |id: &'static str, name: &str, ty: Type, description: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
    };
    let text = || Type::from(core_types::STRING);
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.model.describe"),
            "Describe Model",
        )
        .with_description(
            "Gives a loaded model its identity (id, version), task, labels, provenance \
                 and licence, and the configuration of its pre- and postprocessing (JSON \
                 objects, used by M6.5-E). A backend inspects the model: its schema and the \
                 files it needs beside it are recorded with their SHA-256. Save the result \
                 with the resource commands to make a model resource (`*.ovmodel.json`).",
        )
        .with_category("AI")
        .with_input(input(
            "model",
            "Model",
            MODEL.into(),
            "A model read by `ai.model.load`.",
        ))
        .with_input(input(
            "id",
            "Id",
            text(),
            "Lowercase words separated by dots (`acme.part_classifier`).",
        ))
        .with_input(input(
            "version",
            "Version",
            text(),
            "This version's label (`1.0.0`).",
        ))
        .with_input(text_in("name", "Name", "A display name."))
        .with_input(text_in(
            "description",
            "Description",
            "What the model does.",
        ))
        .with_input(
            input("task", "Task", TASK.into(), "What the model is for.")
                .with_default(Literal::String("custom".into())),
        )
        .with_input(
            input(
                "labels",
                "Labels",
                Type::list(text()),
                "Class names, by class index.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(text_in(
            "licence",
            "Licence",
            "The licence of the weights (not the architecture's).",
        ))
        .with_input(text_in("source", "Source", "Where the model comes from."))
        .with_input(text_in("author", "Author", "Who made or trained it."))
        .with_input(text_in(
            "created",
            "Created",
            "When it was made (any text, such as an ISO date).",
        ))
        .with_input(text_in(
            "training_data",
            "Training Data",
            "What it was trained on.",
        ))
        .with_input(text_in(
            "evaluation",
            "Evaluation",
            "How and on what it was evaluated.",
        ))
        .with_input(text_in("notes", "Notes", "Anything else."))
        .with_input(text_in(
            "preprocessing",
            "Preprocessing",
            "A JSON object (M6.5-E).",
        ))
        .with_input(text_in(
            "postprocessing",
            "Postprocessing",
            "A JSON object (M6.5-E).",
        ))
        .with_input(text_in(
            "backend",
            "Backend",
            "The backend that inspects it; empty: the first available.",
        ))
        .with_output(output(
            "model",
            "Model",
            MODEL.into(),
            "The described model.",
        )),
        stateless(describe),
    );
    r.register_node(
        NodeDefinition::new(OPEN, "Open Model")
            .with_description(
                "Opens a model resource (`*.ovmodel.json`, with its model file \
                and any external data beside it). Every file is verified by \
                its SHA-256 checksum (`checksum-mismatch`) and held in memory. \
                A Version or SHA-256 given here must match the file \
                (`model-version-mismatch`), so a workflow that names a version \
                keeps it. A missing resource is `model-not-found`.",
            )
            .with_category("AI")
            .with_input(input("path", "Path", text(), "The `*.ovmodel.json` file."))
            .with_input(text_in(
                "version",
                "Version",
                "The version required; empty: any.",
            ))
            .with_input(text_in(
                "sha256",
                "SHA-256",
                "The model file's checksum required (`sha256:…`); empty: any.",
            ))
            .with_output(output("model", "Model", MODEL.into(), "The model."))
            .with_capabilities(ov_core::Capabilities::READS_FILES),
        stateless(open),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.model.info"), "Model Info")
            .with_description("What a model resource says about a model; empty for a model that was not described.")
            .with_category("AI")
            .with_input(input("model", "Model", MODEL.into(), "The model."))
            .with_output(output("described", "Described", core_types::BOOL.into(), "Whether it has an identity."))
            .with_output(output("id", "Id", text(), "Its id."))
            .with_output(output("version", "Version", text(), "Its version."))
            .with_output(output("name", "Name", text(), "Its display name."))
            .with_output(output("task", "Task", text(), "What it is for."))
            .with_output(output("licence", "Licence", text(), "The licence of its weights."))
            .with_output(output("sha256", "SHA-256", text(), "The model file's checksum."))
            .with_output(output("labels", "Labels", Type::list(text()), "Class names.")),
        stateless(info),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.preprocess"),
            "Preprocess for Model",
        )
        .with_description(
            "Makes the model's input tensor from an image exactly as the \
                `preprocessing` of the model resource specifies (ADR 0058): \
                crop, resize (area, bilinear or nearest; stretched, \
                letterboxed or to a height), channel order, scale, mean, \
                standard deviation, padding, layout, element type and \
                quantization. Nothing is assumed: a model whose resource \
                records no preprocessing is refused (`no-preprocessing`). The \
                Model Image output is what the model sees, placed in the frame of \
                the source, to serve as the `reference` of the decoders.",
        )
        .with_category("AI")
        .with_input(input(
            "model",
            "Model",
            MODEL.into(),
            "The model, with its recorded preprocessing.",
        ))
        .with_input(input(
            "image",
            "Image",
            core_types::IMAGE.into(),
            "The source image.",
        ))
        .with_output(output(
            "inputs",
            "Inputs",
            crate::TENSOR_MAP.into(),
            "The model's inputs: the tensor under the recorded input name.",
        ))
        .with_output(output(
            "tensor",
            "Tensor",
            core_types::TENSOR.into(),
            "The input tensor, placed in the image's frame.",
        ))
        .with_output(output(
            "image",
            "Model Image",
            core_types::IMAGE.into(),
            "The cropped and resized image the tensor was made from, in the source's frame.",
        ))
        .with_output(output(
            "input",
            "Input Name",
            text(),
            "The model input the tensor is for.",
        )),
        stateless(preprocess),
    );
    r.register_agent_tool(AgentToolDefinition::new(
        "openvision.ai.model_function",
        "Typed function for a model",
        "The edit commands of a subgraph that runs one model version with one `core.tensor` \
         input per model input and one output per model output: `ai.model.open` pinned to the \
         version and checksum, the tensor-map nodes and `ai.infer`. Pass `path` (the \
         `*.ovmodel.json` as the workflow refers to it), `id`, `version`, `sha256` and \
         `schema` from the model file or `inspect_resource` (its summary's details). Apply \
         the result's `operations` with `edit_workflow` or a patch, then call the subgraph. \
         Pure: reads no file.",
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "id": {"type": "string"},
                "version": {"type": "string"},
                "sha256": {"type": "string"},
                "schema": {},
                "name": {"type": "string"},
                "subgraph": {"type": "string"}
            },
            "required": ["path", "id", "version", "sha256", "schema"]
        }),
        model_function,
    ));
}
