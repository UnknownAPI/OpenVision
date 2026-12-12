//! One node as a workflow of its own. The studio computes nothing itself:
//! whatever it does is a workflow the ordinary engine compiles and runs,
//! so that a method an extension contributes behaves here as it does in a
//! workflow.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::{
    CancellationToken, Image, InterfaceId, Literal, NodeDefinition, NodeId, NodeTypeId, PortId,
    Registry, ResourceError, Type, Value, core_types,
};
use ov_engine::{
    Binding, Budget, Executor, NodeInstance, NodeKind, OutputSource, RunOptions, RunStatus,
    Validity, Workflow, WorkflowInput, WorkflowOutput, compile,
};
use serde::Serialize;

/// Why something could not be done, with a stable code.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StudioError {
    pub code: String,
    pub message: String,
}

impl StudioError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for StudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for StudioError {}

impl From<ResourceError> for StudioError {
    fn from(e: ResourceError) -> Self {
        Self::new(e.code, e.message)
    }
}

impl From<ov_core::NodeError> for StudioError {
    fn from(e: ov_core::NodeError) -> Self {
        Self::new(e.code.as_deref().unwrap_or("invalid-input"), e.message)
    }
}

pub type Result<T> = std::result::Result<T, StudioError>;

fn internal(e: impl std::fmt::Display) -> StudioError {
    StudioError::new("internal", e.to_string())
}

/// Where an input of a node comes from.
#[derive(Clone, Debug)]
pub enum Source {
    Value(Value),
    Constant(Literal),
    /// A resource file or, for an image input, an image file.
    File(PathBuf),
}

pub type Outputs = BTreeMap<PortId, Value>;

/// The type of which files are: the item of an optional one.
pub(crate) fn file_type(ty: &Type) -> Type {
    match ty {
        Type::Applied { ctor, args } if *ctor == core_types::OPTIONAL && args.len() == 1 => {
            args[0].clone()
        }
        other => other.clone(),
    }
}

/// Runs single nodes.
#[derive(Clone)]
pub struct Runner {
    registry: Arc<Registry>,
    /// What relative paths start from.
    pub base: PathBuf,
    /// The limits of every run.
    pub budget: Budget,
}

const THE_NODE: &str = "node";

impl Runner {
    pub fn new(registry: Arc<Registry>, base: &Path) -> Self {
        Self {
            registry,
            base: base.to_owned(),
            budget: Budget::default(),
        }
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn definition(&self, node: &str) -> Result<&NodeDefinition> {
        NodeTypeId::new(node)
            .ok()
            .and_then(|id| self.registry.node(&id))
            .map(|n| &n.definition)
            .ok_or_else(|| {
                StudioError::new(
                    "unknown-method",
                    format!("no node `{node}` is registered here"),
                )
            })
    }

    /// The workflow of one node: constants in it, files read by the loader
    /// of their type, values as workflow inputs, every output published.
    pub fn workflow(
        &self,
        node: &str,
        inputs: &BTreeMap<PortId, Source>,
    ) -> Result<(Workflow, BTreeMap<InterfaceId, Value>)> {
        let d = self.definition(node)?;
        let mut w = Workflow::new(&d.display_name);
        let mut given = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        for (port, source) in inputs {
            let i = d.input(port.as_str()).ok_or_else(|| {
                StudioError::new(
                    "unknown-parameter",
                    format!("{} has no input `{}`", d.id.as_str(), port.as_str()),
                )
            })?;
            let binding = match source {
                Source::Constant(literal) => Binding::Const(literal.clone()),
                Source::Value(value) => {
                    let id = InterfaceId::new(port.as_str()).map_err(internal)?;
                    w.inputs.insert(
                        id.clone(),
                        WorkflowInput {
                            ty: i.ty.clone(),
                            description: String::new(),
                            default: None,
                        },
                    );
                    given.insert(id.clone(), value.clone());
                    Binding::Input(id)
                }
                Source::File(path) => self.file(&mut w, port, &file_type(&i.ty), &i.ty, path)?,
            };
            bindings.insert(port.clone(), binding);
        }
        let id = NodeId::new(THE_NODE).map_err(internal)?;
        w.nodes.insert(id.clone(), instance(d, bindings));
        for o in &d.outputs {
            w.outputs.insert(
                InterfaceId::new(o.id.as_str()).map_err(internal)?,
                WorkflowOutput {
                    ty: o.ty.clone(),
                    description: o.description.clone(),
                    unit: None,
                    source: OutputSource {
                        node: id.clone(),
                        port: o.id.clone(),
                    },
                },
            );
        }
        Ok((w, given))
    }

    /// Adds the node that reads a file and gives the binding to it.
    fn file(
        &self,
        w: &mut Workflow,
        port: &PortId,
        ty: &Type,
        wanted: &Type,
        path: &Path,
    ) -> Result<Binding> {
        let none = || {
            StudioError::new(
                "no-resource-format",
                format!("values of type `{ty}` are not read from files"),
            )
        };
        let (loader, into) = if ty.is(&core_types::IMAGE) {
            ("std.image.load", "path")
        } else {
            let format = ty
                .id()
                .and_then(|id| self.registry.resource_format(id))
                .ok_or_else(none)?;
            let l = format.format.loader.as_ref().ok_or_else(none)?;
            (l.node.as_str(), l.path.as_str())
        };
        let d = self.definition(loader)?;
        let out = d.outputs.iter().find(|o| o.ty == *ty).ok_or_else(none)?;
        let id = NodeId::new(format!("load_{}", port.as_str())).map_err(internal)?;
        w.nodes.insert(
            id.clone(),
            instance(
                d,
                [(
                    PortId::new(into).map_err(internal)?,
                    Binding::Const(Literal::String(path.to_string_lossy().replace('\\', "/"))),
                )]
                .into(),
            ),
        );
        // A value where an optional one is wanted: an expression gives it.
        Ok(if ty == wanted {
            Binding::Connection {
                node: id,
                port: out.id.clone(),
            }
        } else {
            Binding::Expression(format!("${}.{}", id.as_str(), out.id.as_str()))
        })
    }

    /// Runs one node and gives every output.
    pub fn run(
        &self,
        node: &str,
        inputs: &BTreeMap<PortId, Source>,
        cancel: &CancellationToken,
    ) -> Result<Outputs> {
        let (workflow, given) = self.workflow(node, inputs)?;
        self.execute(&workflow, &given, cancel)
    }

    pub fn execute(
        &self,
        workflow: &Workflow,
        given: &BTreeMap<InterfaceId, Value>,
        cancel: &CancellationToken,
    ) -> Result<Outputs> {
        let compiled = compile(workflow, &self.registry);
        if let Some(d) = compiled.diagnostics.iter().find(|d| d.is_error()) {
            return Err(StudioError::new(d.code, d.message.clone()));
        }
        let plan = compiled
            .plan
            .ok_or_else(|| StudioError::new("internal", "the method does not compile"))?;
        let mut executor = Executor::new(plan).map_err(internal)?;
        let report = executor.run(
            given,
            &RunOptions {
                base_dir: self.base.clone(),
                cancel: cancel.clone(),
                budget: self.budget.clone(),
                ..RunOptions::default()
            },
        );
        if let Some(e) = report.nodes.iter().find_map(|n| n.error.as_ref()) {
            return Err(e.clone().into());
        }
        if let Some(d) = report.diagnostics.iter().find(|d| d.is_error()) {
            return Err(StudioError::new(d.code, d.message.clone()));
        }
        match report.status {
            RunStatus::Completed => {}
            RunStatus::Cancelled => return Err(StudioError::new("cancelled", "it was cancelled")),
            RunStatus::Failed => return Err(StudioError::new("internal", "the run failed")),
        }
        report
            .outputs
            .into_iter()
            .map(|(id, p)| match (p.value, p.validity) {
                (Some(v), Validity::Valid) => Ok((PortId::new(id.as_str()).map_err(internal)?, v)),
                _ => Err(StudioError::new(
                    "internal",
                    format!("the output `{}` has no value", id.as_str()),
                )),
            })
            .collect()
    }

    /// The image of a file, as the workflow node reads it.
    pub fn image(&self, path: &Path, cancel: &CancellationToken) -> Result<Image> {
        let port = PortId::new("path").map_err(internal)?;
        let source = Source::Constant(Literal::String(path.to_string_lossy().into_owned()));
        let out = self.run("std.image.load", &[(port, source)].into(), cancel)?;
        out.into_values()
            .find_map(|v| match v {
                Value::Image(i) => Some(i),
                _ => None,
            })
            .ok_or_else(|| StudioError::new("internal", "no image was read"))
    }
}

pub(crate) fn instance(d: &NodeDefinition, inputs: BTreeMap<PortId, Binding>) -> NodeInstance {
    NodeInstance {
        kind: NodeKind::Node {
            ty: d.id.clone(),
            type_version: d.version,
            type_args: BTreeMap::new(),
        },
        inputs,
        after: Default::default(),
    }
}

/// Writes an image of 8 bits per channel as a PNG file that did not exist.
pub fn save_png(image: &Image, path: &Path) -> Result<()> {
    use image::ExtendedColorType as C;
    let (color, channels) = match image.format() {
        ov_core::PixelFormat::Gray8 => (C::L8, 1),
        ov_core::PixelFormat::Rgb8 => (C::Rgb8, 3),
        ov_core::PixelFormat::Rgba8 => (C::Rgba8, 4),
        _ => {
            return Err(StudioError::new(
                "unsupported-pixel-format",
                "only images of 8 bits are written as PNG",
            ));
        }
    };
    let row = image.width() as usize * channels;
    let mut bytes = Vec::with_capacity(row * image.height() as usize);
    for y in 0..image.height() {
        bytes.extend_from_slice(&image.row(y as usize)[..row]);
    }
    let failed = |e: String| StudioError::new("write-failed", format!("{}: {e}", path.display()));
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &bytes,
        image.width(),
        image.height(),
        color,
    )
    .map_err(|e| failed(e.to_string()))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                StudioError::new(
                    "resource-exists",
                    format!("`{}` exists already; choose another name", path.display()),
                )
            } else {
                failed(e.to_string())
            }
        })?;
    std::io::Write::write_all(&mut file, &png).map_err(|e| failed(e.to_string()))
}
