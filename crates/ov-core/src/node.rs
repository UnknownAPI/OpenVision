//! Node contracts: definitions (static metadata), factories and the execution
//! interface a node implementation sees.
//!
//! A [`NodeDefinition`] describes a *kind* of node. A workflow contains node
//! *instances* that reference a definition by [`NodeTypeId`]. For every
//! instance the executor asks the registered [`NodeFactory`] for one [`Node`]
//! object, which lives as long as the executor and may therefore hold state.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::cancel::CancellationToken;
use crate::id::{NodeId, NodeTypeId, PortId, SubgraphId, TypeId};
use crate::overlay::{Overlay, OverlayResolver};
use crate::resources::Resources;
use crate::structs::StructureDefaults;
use crate::types::{Type, TypeParameter};
use crate::value::{FromValue, Literal, Value};

/// An input port. An input without a default must be bound in the workflow.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InputDefinition {
    pub id: PortId,
    pub display_name: String,
    pub description: String,
    /// May contain the node definition's type parameters.
    #[serde(rename = "type")]
    pub ty: Type,
    pub default: Option<Literal>,
    /// Inputs of the same group stand together under this heading in editors
    /// (`Acceptance limits`). Empty: without a heading.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub group: String,
    /// A setting most uses leave at its default: editors fold it away with
    /// the other advanced settings. It is an ordinary input in every other
    /// respect.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub advanced: bool,
    /// For an `Int` or `Float` input: the values it accepts. A constant
    /// outside it is an error of the workflow (`value-out-of-range`); a
    /// connected value is checked by the node when it runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub range: Option<NumberRange>,
    /// For a text input that names a file: what the name may end with
    /// (`.png`), in lower case. Editors then offer the files there are and
    /// take one that is dropped. It restricts nothing: the node says what it
    /// can read when it runs. Empty: the text names no file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub files: Vec<String>,
    /// The input matters only while another input of the node has one of
    /// some constant values (RANSAC's seed while the method is RANSAC).
    /// Editors show it only then, and always when it is set or wrong. It
    /// changes nothing when the node runs: the input keeps its value.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub applies_when: Option<AppliesWhen>,
}

/// When an input matters (see [`InputDefinition::applies_when`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppliesWhen {
    /// Another input of the same node.
    pub input: PortId,
    /// The constant values of that input for which this one matters. A
    /// connected input, whose value is known only in a run, counts as any.
    pub is: Vec<Literal>,
}

/// The values a numeric input accepts, bounds included. Either bound may be
/// absent.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct NumberRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl NumberRange {
    /// Whether `value` lies in the range.
    pub fn contains(&self, value: f64) -> bool {
        self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
    }
}

impl std::fmt::Display for NumberRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.min, self.max) {
            (Some(min), Some(max)) => write!(f, "between {min} and {max}"),
            (Some(min), None) => write!(f, "at least {min}"),
            (None, Some(max)) => write!(f, "at most {max}"),
            (None, None) => write!(f, "any number"),
        }
    }
}

impl InputDefinition {
    pub fn new(id: PortId, display_name: impl Into<String>, ty: impl Into<Type>) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: String::new(),
            ty: ty.into(),
            default: None,
            group: String::new(),
            advanced: false,
            range: None,
            files: Vec::new(),
            applies_when: None,
        }
    }

    /// Says that the input matters only while `input` is one of `is` (see
    /// [`InputDefinition::applies_when`]).
    pub fn applies_when(mut self, input: PortId, is: Vec<Literal>) -> Self {
        self.applies_when = Some(AppliesWhen { input, is });
        self
    }

    /// Shows the input under a heading (see [`InputDefinition::group`]).
    pub fn in_group(mut self, title: impl Into<String>) -> Self {
        self.group = title.into();
        self
    }

    /// Marks the input as an advanced setting (see [`InputDefinition::advanced`]).
    pub fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }

    /// Restricts a numeric input to `min..=max` (either may be `None`).
    pub fn with_range(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.range = Some(NumberRange { min, max });
        self
    }

    /// Says that the text names a file ending with one of `suffixes` (see
    /// [`InputDefinition::files`]).
    pub fn naming_file(mut self, suffixes: &[&str]) -> Self {
        self.files = suffixes.iter().map(|s| s.to_lowercase()).collect();
        self
    }

    pub fn with_default(mut self, default: Literal) -> Self {
        self.default = Some(default);
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// An output port.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputDefinition {
    pub id: PortId,
    pub display_name: String,
    pub description: String,
    /// May contain the node definition's type parameters.
    #[serde(rename = "type")]
    pub ty: Type,
    /// The least [`DiagnosticLevel`] at which the node fills this output;
    /// `None`: a result, always filled. Below that level the node sets
    /// the output to its empty value (an empty list, an absent optional)
    /// and its results do not change (ADR 0045).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub diagnostic: Option<DiagnosticLevel>,
}

impl OutputDefinition {
    pub fn new(id: PortId, display_name: impl Into<String>, ty: impl Into<Type>) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: String::new(),
            ty: ty.into(),
            diagnostic: None,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Marks the output as diagnostic: filled only at `level` or above
    /// (see [`ExecContext::diagnostics`]).
    pub fn diagnostic(mut self, level: DiagnosticLevel) -> Self {
        self.diagnostic = Some(level);
        self
    }
}

/// How much diagnostic output a run asks nodes for (ADR 0045). Results
/// never depend on it: only outputs marked
/// [`OutputDefinition::diagnostic`] do, and a node may skip the work
/// behind them. The default is `Full`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLevel {
    /// Results only: the cheapest run (production).
    Off,
    /// Light diagnostics: what places and summarises (caliper regions,
    /// counts).
    Summary,
    /// Everything a node can show (per-caliper profiles, intermediate
    /// images).
    #[default]
    Full,
}

impl DiagnosticLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            DiagnosticLevel::Off => "off",
            DiagnosticLevel::Summary => "summary",
            DiagnosticLevel::Full => "full",
        }
    }
}

/// Declared execution properties of a node kind. The compiler and executor
/// must respect these; in particular a node with `side_effects` may never be
/// removed or reordered relative to other side-effecting nodes by an
/// optimisation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    /// Keeps state between executions of the same instance.
    pub stateful: bool,
    /// Same inputs (and state) always produce the same outputs.
    pub deterministic: bool,
    /// Observable effects beyond its outputs (I/O, hardware, communication).
    pub side_effects: bool,
    /// Its outputs depend on its inputs and on files, and on nothing else;
    /// every file it looked at is named to the context
    /// ([`ExecContext::resolve_path`], [`ExecContext::depends_on`]). Such a
    /// node is not `deterministic`, yet its result can be used again while the
    /// files are as they were (ADR 0075).
    pub reads_files: bool,
}

impl Capabilities {
    /// Stateless, deterministic and free of side effects.
    pub const PURE: Capabilities = Capabilities {
        stateful: false,
        deterministic: true,
        side_effects: false,
        reads_files: false,
    };

    /// Reads files it names to the context, and depends on nothing else
    /// outside its inputs.
    pub const READS_FILES: Capabilities = Capabilities {
        stateful: false,
        deterministic: false,
        side_effects: false,
        reads_files: true,
    };
}

/// Static description of a kind of node.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeDefinition {
    pub id: NodeTypeId,
    /// Incremented when ports or behaviour change incompatibly. Saved in each
    /// node instance so workflows can be migrated.
    pub version: u32,
    pub display_name: String,
    pub description: String,
    /// Library grouping shown by editors, `/`-separated (e.g. `Image/Filter`).
    pub category: String,
    /// Type parameters of a generic node. Each instance resolves them to
    /// concrete types when the workflow is compiled.
    pub type_params: Vec<TypeParameter>,
    pub inputs: Vec<InputDefinition>,
    pub outputs: Vec<OutputDefinition>,
    pub capabilities: Capabilities,
}

impl NodeDefinition {
    pub fn new(id: NodeTypeId, display_name: impl Into<String>) -> Self {
        Self {
            id,
            version: 1,
            display_name: display_name.into(),
            description: String::new(),
            category: String::new(),
            type_params: Vec::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            capabilities: Capabilities::PURE,
        }
    }

    pub fn with_version(mut self, version: u32) -> Self {
        self.version = version;
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn with_category(mut self, category: impl Into<String>) -> Self {
        self.category = category.into();
        self
    }

    pub fn with_type_param(mut self, param: TypeParameter) -> Self {
        self.type_params.push(param);
        self
    }

    pub fn is_generic(&self) -> bool {
        !self.type_params.is_empty()
    }

    pub fn with_input(mut self, input: InputDefinition) -> Self {
        self.inputs.push(input);
        self
    }

    pub fn with_output(mut self, output: OutputDefinition) -> Self {
        self.outputs.push(output);
        self
    }

    pub fn with_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn input(&self, id: &str) -> Option<&InputDefinition> {
        self.inputs.iter().find(|input| input.id.as_str() == id)
    }

    pub fn output(&self, id: &str) -> Option<&OutputDefinition> {
        self.outputs.iter().find(|output| output.id.as_str() == id)
    }
}

/// Category of a node failure.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeErrorKind {
    /// An input value was outside what the node accepts.
    InvalidInput,
    /// File, device or communication failure.
    Io,
    /// The algorithm could not produce a result.
    Processing,
    /// The node observed a cancellation request and stopped.
    Cancelled,
    /// A contract violation by the node or the engine (a bug).
    Internal,
    /// A limit set for the run was exceeded (iterations, call depth,
    /// operations, duration, collection size).
    Budget,
}

impl NodeErrorKind {
    /// Whether a workflow may handle a failure of this kind (fall back,
    /// retry). Cancellation, exceeded budgets and bugs always end the
    /// enclosing operation.
    pub fn is_recoverable(self) -> bool {
        matches!(self, Self::InvalidInput | Self::Io | Self::Processing)
    }

    /// The stable name of the kind, as it is serialized.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::Io => "io",
            Self::Processing => "processing",
            Self::Cancelled => "cancelled",
            Self::Internal => "internal",
            Self::Budget => "budget",
        }
    }
}

/// One level of nesting between the node that reports a failure and the
/// node where it happened: `node` ran inside `subgraph`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ErrorFrame {
    pub subgraph: SubgraphId,
    /// Zero-based iteration of the loop that ran the subgraph, if a loop
    /// ran it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number | null", optional))]
    pub iteration: Option<u64>,
    pub node: NodeId,
}

/// A structured node failure.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct NodeError {
    pub kind: NodeErrorKind,
    /// A stable kebab-case code for the specific failure (`frame-mismatch`,
    /// `stale-fixture`, …), when the node gives one. The kind says how the
    /// failure is handled; the code says what it was. Codes are listed in
    /// `docs/execution-model.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub code: Option<String>,
    pub message: String,
    /// Where inside the reporting node the failure happened, outermost
    /// first. Empty when the reporting node failed itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<ErrorFrame>,
}

impl NodeError {
    pub fn new(kind: NodeErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: None,
            message: message.into(),
            path: Vec::new(),
        }
    }
    /// The same failure with a stable code.
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }
    pub fn budget(message: impl Into<String>) -> Self {
        Self::new(NodeErrorKind::Budget, message)
    }
    /// The same failure seen from one level further out.
    pub fn nested_in(mut self, frame: ErrorFrame) -> Self {
        self.path.insert(0, frame);
        self
    }
    /// The path as text, e.g. `inspect[2]/measure`; empty without a path.
    pub fn path_text(&self) -> String {
        let mut text = String::new();
        for frame in &self.path {
            if !text.is_empty() {
                text.push('/');
            }
            text.push_str(frame.subgraph.as_str());
            if let Some(iteration) = frame.iteration {
                text.push_str(&format!("[{iteration}]"));
            }
            text.push('/');
            text.push_str(frame.node.as_str());
        }
        text
    }
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(NodeErrorKind::InvalidInput, message)
    }
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(NodeErrorKind::Io, message)
    }
    pub fn processing(message: impl Into<String>) -> Self {
        Self::new(NodeErrorKind::Processing, message)
    }
    pub fn cancelled() -> Self {
        Self::new(NodeErrorKind::Cancelled, "execution was cancelled")
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(NodeErrorKind::Internal, message)
    }
}

/// Everything a node may access during one execution.
///
/// The context deliberately exposes a narrow, id-based accessor API (rather
/// than Rust generics over node types) so that the same contract can later be
/// offered across a C ABI, WebAssembly or IPC boundary.
pub struct ExecContext<'a> {
    inputs: &'a [(PortId, Value)],
    outputs: &'a mut Vec<(PortId, Value)>,
    cancel: &'a CancellationToken,
    base_dir: &'a Path,
    output_types: &'a [(PortId, Type)],
    host: Option<&'a dyn Any>,
    resources: Option<&'a Resources>,
    resources_refused: bool,
    overlays: Option<&'a OverlayResolver>,
    structures: Option<&'a StructureDefaults>,
    backends: Option<&'a crate::inference::InferenceBackends>,
    diagnostics: DiagnosticLevel,
    files: std::cell::RefCell<Vec<PathBuf>>,
}

impl<'a> ExecContext<'a> {
    /// Creates a context. Called by executors, and by tests that exercise a
    /// node in isolation.
    pub fn new(
        inputs: &'a [(PortId, Value)],
        outputs: &'a mut Vec<(PortId, Value)>,
        cancel: &'a CancellationToken,
        base_dir: &'a Path,
    ) -> Self {
        Self {
            inputs,
            outputs,
            cancel,
            base_dir,
            output_types: &[],
            host: None,
            resources: None,
            resources_refused: false,
            overlays: None,
            structures: None,
            backends: None,
            diagnostics: DiagnosticLevel::Full,
            files: std::cell::RefCell::default(),
        }
    }

    /// Names a file the result depends on, beside those of
    /// [`ExecContext::resolve_path`]: one that belongs to another file (the
    /// weights beside a model description).
    pub fn depends_on(&self, path: impl Into<PathBuf>) {
        let path = path.into();
        let mut files = self.files.borrow_mut();
        if !files.contains(&path) {
            files.push(path);
        }
    }

    /// The files named so far, in the order they were named.
    pub fn named_files(&self) -> Vec<PathBuf> {
        self.files.borrow().clone()
    }

    /// Sets how much diagnostic output the run asks for.
    pub fn with_diagnostics(mut self, level: DiagnosticLevel) -> Self {
        self.diagnostics = level;
        self
    }

    /// How much diagnostic output the run asks for (`Full` unless the host
    /// says otherwise). A node fills an output marked diagnostic at level
    /// `l` only when `ctx.diagnostics() >= l`, and never lets the level
    /// change its other outputs.
    pub fn diagnostics(&self) -> DiagnosticLevel {
        self.diagnostics
    }

    /// Lets the node resolve how values are drawn ([`ExecContext::overlays_of`]).
    pub fn with_overlays(mut self, overlays: &'a OverlayResolver) -> Self {
        self.overlays = Some(overlays);
        self
    }

    /// The overlays of a value, as a frontend would draw them: what a node
    /// that renders overlays into an image draws. Fails when the host gave
    /// the node no overlay definitions.
    pub fn overlays_of(&self, value: &Value) -> Result<Vec<Overlay>, NodeError> {
        let resolver = self
            .overlays
            .ok_or_else(|| NodeError::internal("this host does not resolve overlays"))?;
        resolver
            .overlays_of(value)
            .map_err(NodeError::invalid_input)
    }

    /// Lets the node build structures of registered types ([`ExecContext::structure`]).
    pub fn with_structures(mut self, structures: &'a StructureDefaults) -> Self {
        self.structures = Some(structures);
        self
    }

    /// A value of the structure type `ty` from some of its fields; the
    /// others get the defaults the type declares. For structures of another
    /// extension: one that gains a field with a default later does not
    /// break a node written before. An unknown field, or one without a
    /// default that is not given, is an error.
    pub fn structure(
        &self,
        ty: &TypeId,
        fields: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Result<Value, NodeError> {
        self.structures
            .ok_or_else(|| NodeError::internal("this host does not build structures"))?
            .build(ty, fields)
            .map_err(NodeError::internal)
    }

    /// Lets the node use the inference backends of the registry the
    /// workflow was compiled with (ADR 0047).
    pub fn with_inference_backends(
        mut self,
        backends: &'a crate::inference::InferenceBackends,
    ) -> Self {
        self.backends = Some(backends);
        self
    }

    /// The registered inference backends; none when the host gave the node
    /// none (a node then reports that no backend reads its model).
    pub fn inference_backends(&self) -> &crate::inference::InferenceBackends {
        static NONE: std::sync::LazyLock<crate::inference::InferenceBackends> =
            std::sync::LazyLock::new(crate::inference::InferenceBackends::default);
        self.backends.unwrap_or(&NONE)
    }

    /// Supplies what the run can reach outside the workflow. See
    /// [`ExecContext::resource`].
    pub fn with_resources(mut self, resources: &'a Resources) -> Self {
        self.resources = Some(resources);
        self.resources_refused = false;
        self
    }

    /// Marks the node as one that declared no side effects: asking for a
    /// resource is then a contract violation of the node.
    pub fn refusing_resources(mut self) -> Self {
        self.resources = None;
        self.resources_refused = true;
        self
    }

    /// The resource of type `T` that the host provided for this run.
    ///
    /// Fails with an input/output error if there is none: the workflow
    /// asks for something this host does not offer. That is a failure a
    /// workflow may handle.
    ///
    /// A node that does not declare `side_effects` gets an internal error
    /// instead: acting on what the host offers is an effect, and the engine
    /// and automatic recomputation rely on the declaration.
    pub fn resource<T: Any + Send + Sync>(&self) -> Result<Arc<T>, NodeError> {
        if self.resources_refused {
            return Err(NodeError::internal(format!(
                "the node asked for a host resource (`{}`) but does not declare side effects; only nodes that do may reach host resources",
                std::any::type_name::<T>()
            )));
        }
        self.resources.and_then(Resources::get::<T>).ok_or_else(|| {
            NodeError::io(format!(
                "this run has no `{}` to act on",
                std::any::type_name::<T>()
            ))
        })
    }

    /// Attaches the state of the host that runs the node. See
    /// [`ExecContext::host`].
    pub fn with_host(mut self, host: &'a dyn Any) -> Self {
        self.host = Some(host);
        self
    }

    /// State of the host that runs the node, if it is of type `T`. The
    /// engine uses this for the nodes it provides itself; an extension can
    /// rely on it only in a host it controls.
    pub fn host<T: 'static>(&self) -> Option<&'a T> {
        self.host.and_then(|host| host.downcast_ref())
    }

    /// The token the run can be cancelled with.
    pub fn cancellation(&self) -> &'a CancellationToken {
        self.cancel
    }

    pub fn base_dir(&self) -> &'a Path {
        self.base_dir
    }

    /// Every input value, in the order of the definition.
    pub fn inputs(&self) -> &'a [(PortId, Value)] {
        self.inputs
    }

    /// Supplies the resolved types of the node's output ports. Executors
    /// always do; a test of a generic node must as well.
    pub fn with_output_types(mut self, output_types: &'a [(PortId, Type)]) -> Self {
        self.output_types = output_types;
        self
    }

    /// The concrete type this instance's output port has in the workflow.
    /// A generic node uses it to build values it cannot infer from inputs
    /// (an empty list, an absent optional).
    pub fn output_type(&self, port: &str) -> Result<&Type, NodeError> {
        self.output_types
            .iter()
            .find(|(id, _)| id.as_str() == port)
            .map(|(_, ty)| ty)
            .ok_or_else(|| NodeError::internal(format!("no type known for output port `{port}`")))
    }

    /// The variant identifier of an enum input.
    pub fn input_variant(&self, port: &str) -> Result<&str, NodeError> {
        let value = self.input_value(port)?;
        value
            .as_enum()
            .map(|value| value.variant().as_str())
            .ok_or_else(|| {
                NodeError::internal(format!(
                    "input port `{port}` holds `{}` but the node read it as an enum",
                    value.value_type()
                ))
            })
    }

    /// The value bound to an input port.
    pub fn input_value(&self, port: &str) -> Result<&Value, NodeError> {
        self.inputs
            .iter()
            .find(|(id, _)| id.as_str() == port)
            .map(|(_, value)| value)
            .ok_or_else(|| NodeError::internal(format!("no value for input port `{port}`")))
    }

    /// The value bound to an input port, extracted as a built-in kind.
    pub fn input<T: FromValue>(&self, port: &str) -> Result<T, NodeError> {
        let value = self.input_value(port)?;
        T::from_value(value).ok_or_else(|| {
            NodeError::internal(format!(
                "input port `{port}` holds `{}` but the node read it as `{}`",
                value.value_type(),
                T::EXPECTED
            ))
        })
    }

    /// Sets an output port. Setting a port twice replaces the earlier value.
    pub fn set_output(&mut self, port: &str, value: impl Into<Value>) -> Result<(), NodeError> {
        let id = PortId::new(port).map_err(|e| NodeError::internal(e.to_string()))?;
        let value = value.into();
        match self
            .outputs
            .iter_mut()
            .find(|(existing, _)| *existing == id)
        {
            Some(slot) => slot.1 = value,
            None => self.outputs.push((id, value)),
        }
        Ok(())
    }

    /// Long-running nodes should poll this and return [`NodeError::cancelled`].
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Resolves a path from a workflow relative to the run's base directory.
    /// Absolute paths are returned unchanged. The result of the node counts as
    /// depending on the file ([`ExecContext::depends_on`]).
    pub fn resolve_path(&self, path: &str) -> PathBuf {
        let path = Path::new(path);
        let full = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.base_dir.join(path)
        };
        self.depends_on(full.clone());
        full
    }
}

/// The executable behaviour of one node instance.
pub trait Node: Send {
    /// Reads inputs from and writes every declared output to `ctx`.
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError>;

    /// Returns the instance to its freshly created state.
    fn reset(&mut self) {}

    /// Releases what the node acquired for the run that has just ended.
    ///
    /// Called once after every run in which the node executed at least
    /// once, however the run ended: completed, failed, cancelled or stopped
    /// by a budget. Nodes are told in the reverse of the order in which
    /// they first executed. State that is meant to last across runs stays;
    /// that is what [`Node::reset`] clears.
    fn end_run(&mut self) -> Result<(), NodeError> {
        Ok(())
    }
}

/// Creates [`Node`] objects for a registered definition.
pub trait NodeFactory: Send + Sync {
    fn create(&self) -> Result<Box<dyn Node>, NodeError>;
}

impl<F> NodeFactory for F
where
    F: Fn() -> Result<Box<dyn Node>, NodeError> + Send + Sync,
{
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        self()
    }
}

struct FnNode<F>(Arc<F>);

impl<F> Node for FnNode<F>
where
    F: Fn(&mut ExecContext<'_>) -> Result<(), NodeError> + Send + Sync,
{
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        (self.0)(ctx)
    }
}

struct FnFactory<F>(Arc<F>);

impl<F> NodeFactory for FnFactory<F>
where
    F: Fn(&mut ExecContext<'_>) -> Result<(), NodeError> + Send + Sync + 'static,
{
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(FnNode(Arc::clone(&self.0))))
    }
}

/// Builds a factory for a stateless node implemented by a plain function.
pub fn stateless<F>(function: F) -> Arc<dyn NodeFactory>
where
    F: Fn(&mut ExecContext<'_>) -> Result<(), NodeError> + Send + Sync + 'static,
{
    Arc::new(FnFactory(Arc::new(function)))
}
