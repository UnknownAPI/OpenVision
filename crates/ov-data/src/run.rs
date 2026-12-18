//! Runs a workflow on samples: what proposes annotations, computes values
//! for metadata and is evaluated.
//!
//! The host of a run decides what each workflow input gets
//! ([`InputSource`]). There is no source for annotations: a workflow never
//! sees what it is compared with.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ov_core::data::{DataError, Geometry, ImageRef, ResourceLink, Sample, Shapes};
use ov_core::{
    CancellationToken, ContentKey, Image, InterfaceId, Literal, NodeDefinition, NodeId, PortId,
    Registry, Resources, SubgraphId, Type, TypeId, Value, VariableId, core_types, file_key,
};
use ov_engine::{
    Binding, Budget, Cache, EffectPolicy, ExecutionReport, Executor, NodeInstance, NodeKind, Plan,
    ProfileObserver, RunOptions, RunStatus, TraceOptions, Validity, VariableScope, Workflow,
    compile, content_hash,
};
use serde::{Deserialize, Serialize};

use crate::edit::IMAGE_FRAME;
use crate::files::{Result, digest, error, read, replace};
use crate::import::decode_image;
use crate::snapshot::{Reader, Watch};

/// The type of a loaded learned model.
const MODEL: &str = "ai.model";
/// What names a file exactly: its type, name and checksum. `path` is how
/// it was found, not what identifies it.
pub fn resource_link(file: &Path, path: String, registry: &Registry) -> Result<ResourceLink> {
    Ok(ResourceLink {
        kind: registry
            .resource_format_for_path(file)
            .map(|f| f.ty.to_string())
            .unwrap_or_else(|| "file".into()),
        name: file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        version: None,
        checksum: Some(format!("sha256:{}", digest(&read(file)?))),
        path: Some(path),
    })
}

/// How many samples are processed at once unless the request says so.
const USUAL_WORKERS: usize = 4;

/// A workflow and what names it exactly.
#[derive(Clone, Debug)]
pub struct WorkflowSource {
    pub workflow: Workflow,
    /// Against which its relative paths are resolved.
    pub base_dir: PathBuf,
    pub link: ResourceLink,
}

impl WorkflowSource {
    pub fn new(workflow: Workflow, base_dir: PathBuf) -> Result<Self> {
        let hash = content_hash(&workflow)
            .map_err(|e| DataError::new("invalid-workflow", e.to_string()))?;
        Ok(Self {
            link: ResourceLink {
                kind: "workflow".into(),
                name: workflow.name.clone(),
                version: None,
                checksum: Some(if hash.contains(':') {
                    hash
                } else {
                    format!("fnv1a64:{hash}")
                }),
                path: None,
            },
            workflow,
            base_dir,
        })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let workflow =
            Workflow::load(path).map_err(|e| DataError::new("invalid-workflow", e.to_string()))?;
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut source = Self::new(workflow, folder)?;
        source.link.path = Some(path.to_string_lossy().into_owned());
        if source.link.name.is_empty() {
            source.link.name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        Ok(source)
    }

    /// The same workflow with other constants. Its link still names the file:
    /// what differs is part of the configuration of a run.
    pub fn with_constants(&self, constants: &[ConstantSetting]) -> Result<Self> {
        let mut changed = self.clone();
        for c in constants {
            let unknown = |what: String| {
                DataError::new("unknown-constant", format!("`{}`: {what}", c.place()))
            };
            let nodes = match &c.function {
                None => &mut changed.workflow.nodes,
                Some(f) => match changed.workflow.subgraphs.get_mut(f) {
                    Some(s) => &mut s.nodes,
                    None => return Err(unknown(format!("there is no function `{f}`"))),
                },
            };
            let Some(node) = nodes.get_mut(&c.node) else {
                return Err(unknown(format!("there is no node `{}`", c.node)));
            };
            match node.inputs.get(&c.input) {
                // Nothing bound: the default of the node.
                None | Some(Binding::Const(_)) => {}
                Some(_) => {
                    return Err(unknown(
                        "it is computed, not a constant; vary what it is computed from".into(),
                    ));
                }
            }
            node.inputs
                .insert(c.input.clone(), Binding::Const(c.value.clone()));
        }
        Ok(changed)
    }

    /// The files its constants, defaults and settings name, with their
    /// checksums: models, calibrations, templates. A path a workflow
    /// computes is not found.
    pub fn files(&self, setup: &WorkflowSetup, registry: &Registry) -> Vec<ResourceLink> {
        self.named(setup)
            .into_iter()
            .filter_map(|(text, path)| resource_link(&path, text, registry).ok())
            .collect()
    }

    /// The same files: what the workflow calls them and where they are.
    fn named(&self, setup: &WorkflowSetup) -> Vec<(String, PathBuf)> {
        let mut texts = BTreeSet::new();
        for (id, input) in &self.workflow.inputs {
            match setup.inputs.get(id) {
                None => input.default.iter().for_each(|l| collect(l, &mut texts)),
                Some(InputSource::Value { value }) => collect(value, &mut texts),
                Some(_) => {}
            }
        }
        for (id, variable) in &self.workflow.variables {
            let value = setup.variables.get(id).or(variable.value.as_ref());
            value.iter().for_each(|l| collect(l, &mut texts));
        }
        for node in self.nodes() {
            for binding in node.inputs.values() {
                if let Binding::Const(literal) = binding {
                    collect(literal, &mut texts);
                }
            }
        }
        texts
            .into_iter()
            .filter_map(|text| {
                let path = self.base_dir.join(&text);
                path.is_file().then_some((text, path))
            })
            .collect()
    }

    fn nodes(&self) -> impl Iterator<Item = &NodeInstance> {
        std::iter::once(&self.workflow.nodes)
            .chain(self.workflow.subgraphs.values().map(|s| &s.nodes))
            .flat_map(|nodes| nodes.values())
    }

    /// Whether what one of its nodes gives depends on earlier runs.
    fn remembers(&self, registry: &Registry) -> bool {
        self.nodes().any(|node| match &node.kind {
            NodeKind::Node { ty, .. } => registry
                .node(ty)
                .is_some_and(|n| n.definition.capabilities.stateful),
            _ => false,
        })
    }

    /// Whether one of its nodes works with a learned model.
    pub fn uses_model(&self, registry: &Registry) -> bool {
        let takes = |definition: &NodeDefinition| {
            let mut types = definition
                .inputs
                .iter()
                .map(|p| &p.ty)
                .chain(definition.outputs.iter().map(|p| &p.ty));
            types.any(|t| t.id().is_some_and(|id| id.as_str() == MODEL))
        };
        self.nodes().any(|node| match &node.kind {
            NodeKind::Node { ty, .. } => registry.node(ty).is_some_and(|n| takes(&n.definition)),
            _ => false,
        })
    }
}

/// Every text that could name a file.
fn collect(literal: &Literal, into: &mut BTreeSet<String>) {
    match literal {
        Literal::String(s) if !s.is_empty() && s.len() < 1024 && s.contains('.') => {
            into.insert(s.clone());
        }
        Literal::List(items) => items.iter().for_each(|l| collect(l, into)),
        Literal::Map(fields) => fields.values().for_each(|l| collect(l, into)),
        _ => {}
    }
}

/// What a workflow input gets for a sample.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum InputSource {
    /// An image of the sample, the first one without a role: its pixels
    /// for an input of type `core.image`, its file for a `core.string`.
    Image {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        role: Option<String>,
    },
    /// The image that is propagated from; only for a propagation.
    SourceImage,
    /// A metadata value of the sample. A field that tells the expected
    /// result makes an evaluation worthless, so reports name the fields.
    Field { field: String },
    /// The same value for every sample.
    Value { value: Literal },
    /// What a person pointed at; only for an interactive proposal: the
    /// positions that belong to the object.
    PositivePoints,
    /// The positions that do not.
    NegativePoints,
    /// A box around the object, if one was drawn.
    Box,
    /// The mask to improve, if there is one.
    Mask,
}

/// A constant of one node with another value than the workflow file has.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstantSetting {
    /// The function the node is in; the workflow itself when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub function: Option<SubgraphId>,
    pub node: NodeId,
    pub input: PortId,
    pub value: Literal,
}

impl ConstantSetting {
    /// `threshold.value`, `inspect/threshold.value`.
    pub fn place(&self) -> String {
        let inside = self.function.iter().map(|f| format!("{f}/"));
        format!("{}{}.{}", inside.collect::<String>(), self.node, self.input)
    }
}

/// What a workflow gets for each sample.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSetup {
    /// Empty: the only image (or only text) input without a default gets
    /// the image. An input not named here keeps its default.
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, InputSource>,
    /// Constants and configuration variables with another value.
    #[serde(default)]
    pub variables: BTreeMap<VariableId, Literal>,
    /// Constants of nodes that are tried with another value. The workflow
    /// file stays as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ConstantSetting>>", optional))]
    pub constants: Vec<ConstantSetting>,
    /// How many samples are processed at once. `None`: four, or one when
    /// the workflow runs a model, which uses several threads itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub workers: Option<u32>,
}

/// What a person pointed at in an image, in its pixels.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompts {
    #[serde(default)]
    pub positive: Vec<[f64; 2]>,
    #[serde(default)]
    pub negative: Vec<[f64; 2]>,
    /// Two opposite corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub corners: Option<[[f64; 2]; 2]>,
    /// A mask to improve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub mask: Option<Geometry>,
}

/// What a run knows besides its sample.
#[derive(Default)]
pub(crate) struct Extra<'a> {
    pub source_image: Option<&'a Image>,
    pub prompts: Option<&'a Prompts>,
    /// Changes every image of the sample before the workflow gets it.
    pub vary: Option<&'a Vary<'a>>,
}

/// An image file that exists for one run.
struct Passing(PathBuf);

impl Passing {
    fn new(image: &Image) -> Result<Self> {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let bytes = crate::training::encode_png(image)?;
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("openvision-{}-{n}.png", std::process::id()));
        // Never a file that was there.
        let mut file = std::fs::File::create_new(&path)
            .map_err(|e| DataError::new("write-failed", format!("`{}`: {e}", path.display())))?;
        let made = Self(path);
        std::io::Write::write_all(&mut file, &bytes)
            .map_err(|e| DataError::new("write-failed", e.to_string()))?;
        Ok(made)
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        // What cannot be removed stays in the folder for temporary files.
        let _ = std::fs::remove_file(&self.0);
    }
}

type Vary<'a> = dyn Fn(&Image) -> Result<Image> + Sync + 'a;

/// What a caller provides for runs: limits and what nodes act on.
#[derive(Clone, Default)]
pub struct RunHost {
    pub resources: Resources,
    pub budget: Budget,
    /// Results of earlier runs to use again (ADR 0075). A run that does says
    /// nothing about how long one takes.
    pub cache: Option<Arc<Cache>>,
    /// What happens to nodes with effects.
    pub effects: EffectPolicy,
    /// Measure what the values of each run hold.
    pub memory: bool,
}

/// A workflow ready to run on samples.
pub struct PreparedWorkflow {
    plan: Arc<Plan>,
    /// The executor of single runs, with what its nodes keep: an assistant is
    /// asked many times about one image.
    single: Mutex<Option<Executor>>,
    /// Whether a node remembers earlier runs: single runs then start anew.
    remembers: bool,
    /// The workflow and the files it names as they were when it was prepared.
    files: Vec<(PathBuf, Option<ContentKey>)>,
    registry: Arc<Registry>,
    inputs: BTreeMap<InterfaceId, (InputSource, Type)>,
    fixed: BTreeMap<InterfaceId, Value>,
    options: RunOptions,
    memory: bool,
    workers: usize,
    /// The workflow, then the files it uses.
    pub resources: Vec<ResourceLink>,
    /// The inputs and settings it runs with, defaults included.
    pub configuration: BTreeMap<String, serde_json::Value>,
    pub uses_model: bool,
    /// The published outputs and their types.
    pub outputs: BTreeMap<InterfaceId, Type>,
    /// The metadata fields it reads.
    pub fields: BTreeSet<String>,
}

/// One run: what was published, or why there is no result.
pub struct SampleRun {
    pub report: ExecutionReport,
    /// What the values of the run held together, every buffer once; only
    /// when the host asked for it ([`RunHost::memory`]).
    pub memory_bytes: Option<u64>,
}

impl SampleRun {
    /// The value of an output; an error when the inspection is invalid.
    pub fn output(&self, id: &InterfaceId) -> Result<&Value> {
        match self.report.outputs.get(id) {
            Some(published) => match (&published.value, &published.validity) {
                (Some(value), Validity::Valid) => Ok(value),
                (_, Validity::Invalid { reason }) => error(
                    "invalid-result",
                    match self.failure() {
                        Some(why) if !reason.contains(&why) => format!("{reason}: {why}"),
                        _ => reason.clone(),
                    },
                ),
                (None, Validity::Valid) => error("invalid-result", "the output has no value"),
            },
            None => error(
                "unknown-output",
                format!("the workflow has no output `{id}`"),
            ),
        }
    }

    /// Why the run as a whole gave no result.
    pub fn failure(&self) -> Option<String> {
        match self.report.status {
            RunStatus::Completed => None,
            RunStatus::Cancelled => Some("the run was cancelled".into()),
            RunStatus::Failed => Some(
                self.report
                    .nodes
                    .iter()
                    .find_map(|n| n.error.as_ref().map(|e| format!("{}: {e}", n.node)))
                    .or_else(|| self.report.diagnostics.first().map(|d| d.message.clone()))
                    .unwrap_or_else(|| "the run failed".into()),
            ),
        }
    }
}

/// Constants of the workflow, apart from what a run may set: they are part
/// of the workflow, and a trial changes a copy of it.
fn split(
    source: &WorkflowSource,
    setup: &WorkflowSetup,
) -> (BTreeMap<VariableId, Literal>, WorkflowSetup) {
    let mut setup = setup.clone();
    let constant = |id: &VariableId| {
        let declared = source.workflow.variables.get(id);
        declared.is_some_and(|v| v.scope == VariableScope::Constant)
    };
    let (constants, others) = std::mem::take(&mut setup.variables)
        .into_iter()
        .partition(|(id, _)| constant(id));
    setup.variables = others;
    (constants, setup)
}

impl PreparedWorkflow {
    pub fn new(
        source: &WorkflowSource,
        setup: &WorkflowSetup,
        registry: &Arc<Registry>,
        host: &RunHost,
    ) -> Result<Self> {
        let set;
        let (constant, setup) = split(source, setup);
        let setup = &setup;
        let source = if setup.constants.is_empty() && constant.is_empty() {
            source
        } else {
            let mut changed = source.with_constants(&setup.constants)?;
            for (id, value) in &constant {
                if let Some(v) = changed.workflow.variables.get_mut(id) {
                    v.value = Some(value.clone());
                }
            }
            set = changed;
            &set
        };
        let workflow = &source.workflow;
        let compiled = compile(workflow, registry);
        let Some(plan) = compiled.plan else {
            let messages: Vec<String> = compiled
                .diagnostics
                .iter()
                .filter(|d| d.is_error())
                .map(ToString::to_string)
                .collect();
            return error(
                "invalid-workflow",
                format!("the workflow has errors: {}", messages.join("; ")),
            );
        };
        let mut setup = setup.clone();
        if !setup
            .inputs
            .values()
            .any(|s| !matches!(s, InputSource::Value { .. }))
        {
            let id = usual_input(workflow, &setup)?;
            setup.inputs.insert(id, InputSource::Image { role: None });
        }
        let mut inputs = BTreeMap::new();
        let mut fixed = BTreeMap::new();
        let mut configuration = BTreeMap::new();
        let mut fields = BTreeSet::new();
        for (id, from) in &setup.inputs {
            let Some(declared) = workflow.inputs.get(id) else {
                return error("unknown-input", format!("the workflow has no input `{id}`"));
            };
            let text = serde_json::to_value(from)
                .map_err(|e| DataError::new("internal", e.to_string()))?;
            configuration.insert(format!("input:{id}"), text);
            match from {
                InputSource::Value { value } => {
                    let value = registry
                        .value_from_literal(value, &declared.ty)
                        .map_err(|e| DataError::new("invalid-input", format!("`{id}`: {e}")))?;
                    fixed.insert(id.clone(), value);
                    continue;
                }
                InputSource::Image { .. }
                    if !declared.ty.is(&core_types::IMAGE)
                        && !declared.ty.is(&core_types::STRING) =>
                {
                    return error(
                        "invalid-input",
                        format!(
                            "an image goes to an input of type `core.image` or `core.string`; \
                             `{id}` is `{}`",
                            declared.ty
                        ),
                    );
                }
                InputSource::Field { field } => {
                    fields.insert(field.clone());
                }
                _ => {}
            }
            inputs.insert(id.clone(), (from.clone(), declared.ty.clone()));
        }
        let missing: Vec<&str> = workflow
            .inputs
            .iter()
            .filter(|(id, i)| {
                i.default.is_none()
                    && i.ty.argument_of(&core_types::OPTIONAL).is_none()
                    && !setup.inputs.contains_key(*id)
            })
            .map(|(id, _)| id.as_str())
            .collect();
        if !missing.is_empty() {
            return error(
                "missing-input",
                format!("say what these inputs get: {}", missing.join(", ")),
            );
        }
        let mut variables = BTreeMap::new();
        for (id, literal) in &setup.variables {
            let Some(declared) = workflow
                .variables
                .get(id)
                .filter(|v| v.scope == VariableScope::Configuration)
            else {
                return error(
                    "unknown-variable",
                    format!("the workflow has no configuration variable `{id}`"),
                );
            };
            let value = registry
                .value_from_literal(literal, &declared.ty)
                .map_err(|e| DataError::new("invalid-input", format!("`{id}`: {e}")))?;
            variables.insert(id.clone(), value);
        }
        for (id, declared) in &workflow.inputs {
            if let (None, Some(default)) = (setup.inputs.get(id), &declared.default) {
                configuration.insert(format!("input:{id}"), literal_json(default));
            }
        }
        for (id, declared) in &workflow.variables {
            if declared.scope == VariableScope::Configuration {
                if let Some(v) = setup.variables.get(id).or(declared.value.as_ref()) {
                    configuration.insert(format!("variable:{id}"), literal_json(v));
                }
            }
        }
        for (id, value) in &constant {
            configuration.insert(format!("variable:{id}"), literal_json(value));
        }
        for c in &setup.constants {
            configuration.insert(format!("constant:{}", c.place()), literal_json(&c.value));
        }
        let uses_model = source.uses_model(registry);
        let named = source.named(&setup);
        // Before they are read: a change meanwhile is then noticed.
        let files = source
            .link
            .path
            .iter()
            .map(PathBuf::from)
            .chain(named.iter().map(|(_, path)| path.clone()))
            .map(|path| {
                let held = file_key(&path);
                (path, held)
            })
            .collect();
        let mut resources = vec![source.link.clone()];
        resources.extend(source.files(&setup, registry));
        let usual = if uses_model {
            1
        } else {
            ov_core::threads::capacity().min(USUAL_WORKERS)
        };
        Ok(Self {
            plan: Arc::new(plan),
            single: Mutex::default(),
            remembers: source.remembers(registry),
            files,
            registry: registry.clone(),
            inputs,
            fixed,
            options: RunOptions {
                base_dir: source.base_dir.clone(),
                variables,
                budget: host.budget.clone(),
                trace: TraceOptions::default(),
                resources: host.resources.clone(),
                cache: host.cache.clone(),
                effects: host.effects,
                ..RunOptions::default()
            },
            memory: host.memory,
            workers: setup.workers.map_or(usual, |w| (w as usize).clamp(1, 64)),
            resources,
            configuration,
            uses_model,
            outputs: workflow
                .outputs
                .iter()
                .map(|(id, o)| (id.clone(), o.ty.clone()))
                .collect(),
            fields,
        })
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    /// Whether results of earlier runs are used again: how long a run took
    /// then says little.
    pub fn reuses(&self) -> bool {
        self.options.cache.is_some()
    }

    /// Whether an input gets this.
    pub(crate) fn takes(&self, wanted: impl Fn(&InputSource) -> bool) -> bool {
        self.inputs.values().any(|(from, _)| wanted(from))
    }

    /// The role of the image its annotations are on: that of the first
    /// input that gets an image, `None` for the sample's first one.
    pub fn image_role(&self) -> Option<String> {
        self.inputs.values().find_map(|(from, _)| match from {
            InputSource::Image { role } => Some(role.clone()),
            _ => None,
        })?
    }

    fn executor(&self) -> Result<Executor> {
        Executor::new(self.plan.clone())
            .map_err(|e| DataError::new("invalid-workflow", e.to_string()))
    }

    fn input(
        &self,
        from: &InputSource,
        ty: &Type,
        reader: &Reader,
        sample: &Sample,
        extra: &Extra<'_>,
        passing: &mut Vec<Passing>,
    ) -> Result<Option<Value>> {
        let shapes = Shapes::new(&self.registry);
        let wrong = |e: String| DataError::new("invalid-input", e);
        let inner = ty.argument_of(&core_types::OPTIONAL);
        let wanted = inner.unwrap_or(ty);
        let value = match from {
            InputSource::Image { role } => {
                let Some(image) = sample.image(role.as_deref()) else {
                    return error(
                        "invalid-image-reference",
                        match role {
                            Some(role) => format!("the sample has no image `{role}`"),
                            None => "the sample has no image".into(),
                        },
                    );
                };
                if ty.is(&core_types::STRING) {
                    let file = match extra.vary {
                        // The workflow reads the file itself: it gets one
                        // with the changed image, for this run only.
                        Some(vary) => {
                            let file = Passing::new(&vary(&reader.pixels(image)?)?)?;
                            let path = file.0.clone();
                            passing.push(file);
                            path
                        }
                        // Relative paths are resolved against the workflow.
                        None => {
                            let file = reader.verify_image(image)?;
                            std::path::absolute(&file).unwrap_or(file)
                        }
                    };
                    Value::from(file.to_string_lossy().as_ref())
                } else {
                    let pixels = reader.pixels(image)?;
                    Value::Image(match extra.vary {
                        Some(vary) => vary(&pixels)?,
                        None => pixels,
                    })
                }
            }
            InputSource::SourceImage => match extra.source_image {
                Some(image) => Value::Image(image.clone()),
                None => {
                    return error(
                        "invalid-input",
                        "there is a source image only in a propagation",
                    );
                }
            },
            InputSource::Field { field } => match sample.metadata.get(field) {
                // The input keeps its default.
                None | Some(ov_core::data::FieldValue::Unknown { .. }) => return Ok(None),
                Some(value) => {
                    let literal: Literal = serde_json::to_value(value)
                        .and_then(serde_json::from_value)
                        .map_err(|e| wrong(e.to_string()))?;
                    self.registry
                        .value_from_literal(&literal, wanted)
                        .map_err(|e| wrong(format!("`{field}`: {e}")))?
                }
            },
            InputSource::PositivePoints | InputSource::NegativePoints => {
                let points = extra.prompts.map_or(&[][..], |p| {
                    if matches!(from, InputSource::PositivePoints) {
                        &p.positive
                    } else {
                        &p.negative
                    }
                });
                let Some(item) = ty.argument_of(&core_types::LIST).and_then(Type::id) else {
                    return Err(wrong(format!("points go to a list, not to `{ty}`")));
                };
                let items = points
                    .iter()
                    .map(|p| self.create(item, &[*p]))
                    .collect::<Result<Vec<_>>>()?;
                Value::list(item.clone().into(), items).map_err(|e| wrong(e.to_string()))?
            }
            InputSource::Box => match extra.prompts.and_then(|p| p.corners) {
                Some(corners) => {
                    let Some(id) = wanted.id() else {
                        return Err(wrong(format!("`{ty}` is not a shape")));
                    };
                    self.create(id, &corners)?
                }
                None => return Ok(None),
            },
            InputSource::Mask => match extra.prompts.and_then(|p| p.mask.as_ref()) {
                Some(mask) => shapes.value(mask).map_err(wrong)?,
                None => return Ok(None),
            },
            InputSource::Value { .. } => return Ok(None),
        };
        Ok(Some(if inner.is_some() {
            Value::some(value)
        } else {
            value
        }))
    }

    fn create(&self, ty: &TypeId, points: &[[f64; 2]]) -> Result<Value> {
        self.registry
            .overlay(ty)
            .ok_or_else(|| format!("`{ty}` cannot be pointed at"))
            .and_then(|o| o.create(IMAGE_FRAME, points))
            .map_err(|e| DataError::new("invalid-input", e))
    }

    fn run(
        &self,
        executor: &mut Executor,
        reader: &Reader,
        sample: &Sample,
        extra: &Extra<'_>,
        cancel: &CancellationToken,
    ) -> Result<SampleRun> {
        let mut inputs = self.fixed.clone();
        // Removed when the run is over.
        let mut passing = Vec::new();
        for (id, (from, ty)) in &self.inputs {
            if let Some(value) = self.input(from, ty, reader, sample, extra, &mut passing)? {
                inputs.insert(id.clone(), value);
            }
        }
        let options = RunOptions {
            cancel: cancel.clone(),
            ..self.options.clone()
        };
        if !self.memory {
            return Ok(SampleRun {
                report: executor.run(&inputs, &options),
                memory_bytes: None,
            });
        }
        let mut watched = ProfileObserver::new();
        let report = executor.run_observed(&inputs, &options, &mut watched);
        Ok(SampleRun {
            report,
            memory_bytes: Some(watched.held().0.backing_bytes),
        })
    }

    /// Runs the workflow once.
    pub(crate) fn once(
        &self,
        reader: &Reader,
        sample: &Sample,
        extra: &Extra<'_>,
        cancel: &CancellationToken,
    ) -> Result<SampleRun> {
        // Held while it runs: whoever waits finds the models loaded, and the
        // image known, sooner than a second executor would have them.
        let mut single = self.single.lock().unwrap_or_else(PoisonError::into_inner);
        let executor = match &mut *single {
            Some(executor) => executor,
            none => none.insert(self.executor()?),
        };
        let run = self.run(executor, reader, sample, extra, cancel);
        if self.remembers {
            *single = None;
        }
        run
    }

    /// Whether the workflow and the files it names are unchanged since it was
    /// prepared, by their size and time.
    pub fn is_current(&self) -> bool {
        self.files
            .iter()
            .all(|(path, then)| *then == file_key(path))
    }

    /// Runs it for every item and hands each run to `finish` on the
    /// thread it ran on, so that images are not kept. The results are in
    /// the order of the items. An error of one sample is its result.
    pub fn each<T: Sync, R: Send>(
        &self,
        reader: &Reader,
        items: &[T],
        watch: &Watch<'_>,
        sample: impl Fn(&T) -> Result<Arc<Sample>> + Sync,
        finish: impl Fn(&T, Result<(Arc<Sample>, SampleRun)>) -> R + Sync,
    ) -> Result<Vec<R>> {
        self.each_with(
            reader,
            items,
            watch,
            &Extra::default(),
            |t| sample(t),
            finish,
        )
    }

    /// Like [`PreparedWorkflow::each`], with every image changed before the
    /// workflow gets it. The time the change takes is not part of the run.
    pub fn each_varied<T: Sync, R: Send>(
        &self,
        reader: &Reader,
        items: &[T],
        watch: &Watch<'_>,
        sample: impl Fn(&T) -> Result<Arc<Sample>> + Sync,
        vary: impl Fn(&T, &Image) -> Result<Image> + Sync,
        finish: impl Fn(&T, Result<(Arc<Sample>, SampleRun)>) -> R + Sync,
    ) -> Result<Vec<R>> {
        drop(self.executor()?);
        crate::features::parallel_with(
            items,
            self.workers,
            watch,
            || self.executor(),
            |executor, item| {
                let change = |image: &Image| vary(item, image);
                let extra = Extra {
                    vary: Some(&change),
                    ..Extra::default()
                };
                let run = sample(item).and_then(|s| match executor {
                    Ok(e) => self
                        .run(e, reader, &s, &extra, watch.cancel)
                        .map(|run| (s, run)),
                    Err(e) => Err(e.clone()),
                });
                finish(item, run)
            },
        )
    }

    pub(crate) fn each_with<T: Sync, R: Send>(
        &self,
        reader: &Reader,
        items: &[T],
        watch: &Watch<'_>,
        extra: &Extra<'_>,
        sample: impl Fn(&T) -> Result<Arc<Sample>> + Sync,
        finish: impl Fn(&T, Result<(Arc<Sample>, SampleRun)>) -> R + Sync,
    ) -> Result<Vec<R>> {
        // One that cannot be made would fail for every sample alike.
        drop(self.executor()?);
        crate::features::parallel_with(
            items,
            self.workers,
            watch,
            || self.executor(),
            |executor, item| {
                let run = sample(item).and_then(|s| match executor {
                    Ok(e) => self
                        .run(e, reader, &s, extra, watch.cancel)
                        .map(|run| (s, run)),
                    Err(e) => Err(e.clone()),
                });
                finish(item, run)
            },
        )
    }
}

impl Reader {
    /// The pixels of an image, checked against its checksum.
    pub fn pixels(&self, image: &ImageRef) -> Result<Image> {
        let file = self.image_file(image)?;
        let bytes = read(&file)?;
        if digest(&bytes) != image.sha256 {
            // Says which of the two it is.
            self.verify_image(image)?;
        }
        decode_image(&bytes, &file.to_string_lossy())
    }
}

fn literal_json(literal: &Literal) -> serde_json::Value {
    serde_json::to_value(literal).unwrap_or_default()
}

/// The input that gets the image when the request does not say.
/// The input that gets the image of a sample when nothing is said.
pub fn usual_input(workflow: &Workflow, setup: &WorkflowSetup) -> Result<InterfaceId> {
    for ty in [&core_types::IMAGE, &core_types::STRING] {
        let free: Vec<&InterfaceId> = workflow
            .inputs
            .iter()
            .filter(|(id, i)| i.ty.is(ty) && !setup.inputs.contains_key(*id) && i.default.is_none())
            .map(|(id, _)| id)
            .collect();
        match free.as_slice() {
            [] => {}
            [one] => return Ok((*one).clone()),
            _ => break,
        }
    }
    error(
        "missing-input",
        "say which workflow input gets the image of a sample",
    )
}

/// The longest side of the largest thumbnail.
const MAX_THUMBNAIL: u32 = 1024;

impl Reader {
    /// A small PNG of an image whose longer side has at most `side` pixels,
    /// kept in the dataset's cache.
    pub fn thumbnail(&self, image: &ImageRef, side: u32) -> Result<Vec<u8>> {
        let side = side.clamp(16, MAX_THUMBNAIL).next_power_of_two();
        let file = self
            .root()
            .join("cache")
            .join("thumbnails")
            .join(side.to_string())
            .join(image.sha256.get(..2).unwrap_or("xx"))
            .join(format!("{}.png", image.sha256));
        // Asked first: what may not be read is not shown from the cache. A
        // picture whose original is gone still is.
        let place = self.image_file(image);
        if place.as_ref().is_err_and(|e| e.code == "path-not-allowed") {
            return place.map(|_| Vec::new());
        }
        if let Ok(bytes) = read(&file) {
            return Ok(bytes);
        }
        let place = place?;
        let unreadable = |e: image::ImageError| {
            DataError::new(
                "unsupported-image",
                format!("`{}`: {e}", place.to_string_lossy()),
            )
        };
        let decoded = image::load_from_memory(&read(&place)?).map_err(unreadable)?;
        let small = if decoded.width().max(decoded.height()) > side {
            decoded.thumbnail(side, side)
        } else {
            decoded
        };
        // 16 bits per channel are of no use in a thumbnail.
        let small = match small {
            image::DynamicImage::ImageLuma8(_) | image::DynamicImage::ImageRgba8(_) => small,
            image::DynamicImage::ImageLuma16(b) => {
                image::DynamicImage::ImageLuma8(image::DynamicImage::ImageLuma16(b).to_luma8())
            }
            other => image::DynamicImage::ImageRgb8(other.to_rgb8()),
        };
        let mut bytes = std::io::Cursor::new(Vec::new());
        small
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(unreadable)?;
        let bytes = bytes.into_inner();
        // A folder that cannot be written still can be looked at.
        let _ = replace(&file, &bytes);
        Ok(bytes)
    }
}
