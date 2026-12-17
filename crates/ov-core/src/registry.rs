//! Extension registration.
//!
//! Everything the engine can execute — including the built-in core types — is
//! contributed by an [`Extension`] through a [`Registrar`]. The [`Registry`]
//! validates a whole extension before committing any of it, so a failed load
//! leaves the registry unchanged.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::Serialize;

use crate::agent_tool::{AgentToolDefinition, AgentToolDescription};
use crate::core_types::{self, CoreExtension};
use crate::data::{DataContribution, DataContributions};
use crate::function::{FunctionDefinition, FunctionError, RegisteredFunction, is_callable_name};
use crate::id::{ExtensionId, FieldId, FunctionId, NodeTypeId, TypeId, VariantId};
use crate::learning::LearningContribution;
use crate::node::{NodeDefinition, NodeError, NodeFactory};
use crate::overlay::{Overlay, OverlayDefinition, OverlayResolver, Placement};
use crate::persistence::ResourceFormatDefinition;
use crate::structs::StructureDefaults;
use crate::types::{
    Capability, MAX_TYPE_DEPTH, ScalarRepr, Type, TypeCapabilities, TypeDefinition, TypeKind,
    UnitDefinition,
};
use crate::value::{Literal, Value};

/// A semantic version.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Whether an SDK at version `self` can load an extension built for
    /// `required`. Before 1.0 a minor bump is breaking.
    pub fn satisfies(self, required: Version) -> bool {
        if self.major != required.major {
            return false;
        }
        if self.major == 0 && self.minor != required.minor {
            return false;
        }
        required <= self
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Version of the extension contracts defined by this crate.
pub const SDK_VERSION: Version = Version::new(0, 17, 0);

/// Identity and compatibility metadata of an extension.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExtensionManifest {
    pub id: ExtensionId,
    pub name: String,
    pub version: Version,
    /// The SDK version the extension was written against.
    pub sdk_version: Version,
    /// SPDX licence expression.
    pub license: String,
    pub description: String,
}

/// Something an extension can only provide when its build or environment
/// has it: a native library (OpenCV), an inference backend, a camera
/// driver, a GPU. Declared with [`Registrar::declare_capability`] whether
/// or not it is available, so that people, programs and agents can see what
/// is missing and why, and so that a workflow using one of its node types in
/// an installation without it is reported as such and stays intact.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExtensionCapability {
    /// Stable identifier within the extension, kebab-case (`opencv`).
    pub id: String,
    pub name: String,
    pub available: bool,
    /// What is available (a version) or why it is not and how to get it.
    pub detail: String,
    /// The node types that come with it: registered by the same extension
    /// when available, and registered by nobody when not.
    pub node_types: Vec<NodeTypeId>,
}

impl ExtensionCapability {
    pub fn available(
        id: impl Into<String>,
        name: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            available: true,
            detail: detail.into(),
            node_types: Vec::new(),
        }
    }

    pub fn unavailable(
        id: impl Into<String>,
        name: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            available: false,
            ..Self::available(id, name, reason)
        }
    }

    pub fn with_node_types(mut self, node_types: impl IntoIterator<Item = NodeTypeId>) -> Self {
        self.node_types.extend(node_types);
        self
    }
}

/// A node type that a loaded extension knows but cannot provide here.
#[derive(Clone, Debug, PartialEq)]
pub struct UnavailableNode<'a> {
    pub extension: &'a ExtensionId,
    pub capability: &'a ExtensionCapability,
}

/// A unit of functionality that registers types, conversions and nodes.
pub trait Extension {
    fn manifest(&self) -> ExtensionManifest;
    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError>;
    /// Extensions that must be loaded before this one, because it refers to
    /// their types (in fields, ports or conversions) by identifier. The
    /// registry refuses to load an extension whose requirements are not
    /// loaded. The extension's crate still depends on `ov-core` only.
    fn requires(&self) -> Vec<ExtensionId> {
        Vec::new()
    }
}

type ConvertFn = dyn Fn(&Value) -> Result<Value, NodeError> + Send + Sync;

/// A registered conversion between two types.
#[derive(Clone)]
pub struct Conversion {
    pub from: TypeId,
    pub to: TypeId,
    /// Implicit conversions are inserted automatically where a connection or
    /// constant would otherwise be a type mismatch. Only lossless conversions
    /// should be implicit.
    pub implicit: bool,
    function: Arc<ConvertFn>,
}

impl Conversion {
    pub fn apply(&self, value: &Value) -> Result<Value, NodeError> {
        (self.function)(value)
    }
}

impl fmt::Debug for Conversion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Conversion({} -> {}, implicit: {})",
            self.from, self.to, self.implicit
        )
    }
}

/// The signature of an invariant check: `Err` says what is wrong.
pub type InvariantFn = dyn Fn(&Value) -> Result<(), String> + Send + Sync;

/// A documented condition every value of a structure type satisfies.
/// Registered with [`Registrar::register_invariant`].
#[derive(Clone)]
pub struct Invariant {
    pub ty: TypeId,
    /// Shown in the catalog: "The radius is finite and not negative."
    pub description: String,
    check: Arc<InvariantFn>,
}

impl Invariant {
    /// Runs the check. A check that panics is reported as a violation,
    /// never propagated.
    pub fn check(&self, value: &Value) -> Result<(), String> {
        match catch_unwind(AssertUnwindSafe(|| (self.check)(value))) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(reason)) => Err(format!(
                "`{}` requires: {} ({reason})",
                self.ty, self.description
            )),
            Err(_) => Err(format!(
                "the invariant check of `{}` ({}) panicked",
                self.ty, self.description
            )),
        }
    }
}

impl fmt::Debug for Invariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invariant({}: {})", self.ty, self.description)
    }
}

/// Runs every check in order and returns the first violation.
pub(crate) fn check_all(invariants: &[Invariant], value: &Value) -> Result<(), String> {
    invariants
        .iter()
        .try_for_each(|invariant| invariant.check(value))
}

/// Result of asking whether a value of one type may be used as another.
#[derive(Clone, Debug)]
pub enum Compatibility {
    Identical,
    Implicit(Conversion),
    Incompatible,
}

/// Collects what one extension registers. Nothing takes effect until the
/// registry has validated the complete set.
#[derive(Default)]
pub struct Registrar {
    types: Vec<TypeDefinition>,
    conversions: Vec<Conversion>,
    nodes: Vec<(NodeDefinition, Arc<dyn NodeFactory>)>,
    functions: Vec<(FunctionDefinition, crate::function::FunctionImpl)>,
    invariants: Vec<Invariant>,
    overlays: Vec<OverlayDefinition>,
    plots: Vec<crate::plot::PlotDefinition>,
    agent_tools: Vec<AgentToolDefinition>,
    learning: Vec<LearningContribution>,
    data: Vec<DataContribution>,
    capabilities: Vec<ExtensionCapability>,
    resource_formats: Vec<ResourceFormatDefinition>,
    backends: Vec<Arc<dyn crate::inference::InferenceBackend>>,
    training: Vec<Arc<dyn crate::training::TrainingBackend>>,
    selectors: Vec<Arc<dyn crate::selection::SampleSelector>>,
    strategies: Vec<Arc<dyn crate::search::SearchStrategy>>,
    previews: Vec<(NodeTypeId, Arc<dyn crate::preview::ReducedPreview>)>,
}

impl Registrar {
    /// Contributes something that trains models (ADR 0070). Its id, from
    /// [`TrainingBackend::describe`](crate::training::TrainingBackend::describe),
    /// is in the extension's namespace and unique in the registry. Declare
    /// it in every build: one that cannot work now says why through
    /// `environment`.
    pub fn register_training_backend(
        &mut self,
        backend: Arc<dyn crate::training::TrainingBackend>,
    ) {
        self.training.push(backend);
    }

    /// Contributes a way to say which samples a person should look at next
    /// (ADR 0072). Its id, from
    /// [`SampleSelector::describe`](crate::selection::SampleSelector::describe),
    /// is in the extension's namespace and unique in the registry.
    pub fn register_sample_selector(
        &mut self,
        selector: Arc<dyn crate::selection::SampleSelector>,
    ) {
        self.selectors.push(selector);
    }

    /// Contributes a way to choose the next trials of an optimization
    /// (ADR 0077). Its id, from
    /// [`SearchStrategy::describe`](crate::search::SearchStrategy::describe),
    /// is in the extension's namespace and unique in the registry.
    pub fn register_search_strategy(&mut self, strategy: Arc<dyn crate::search::SearchStrategy>) {
        self.strategies.push(strategy);
    }

    /// Says how a node of this extension can be shown on a smaller picture
    /// while somebody tries its parameters (ADR 0079). Without it, it is
    /// never approximated.
    pub fn register_reduced_preview(
        &mut self,
        node: NodeTypeId,
        preview: Arc<dyn crate::preview::ReducedPreview>,
    ) {
        self.previews.push((node, preview));
    }

    /// Contributes an inference runtime (ADR 0047). Its id, from
    /// [`InferenceBackend::describe`](crate::inference::InferenceBackend::describe),
    /// is in the extension's namespace (`example.reference` for an
    /// extension `example.…`) and unique in the registry. Declare it in
    /// every build: an unavailable backend says why through
    /// `availability`.
    pub fn register_inference_backend(
        &mut self,
        backend: Arc<dyn crate::inference::InferenceBackend>,
    ) {
        self.backends.push(backend);
    }

    /// Declares an optional capability of the extension, available or not
    /// (see [`ExtensionCapability`]). Declare it in every build: an
    /// unavailable one lists the node types it would bring.
    pub fn declare_capability(&mut self, capability: ExtensionCapability) {
        self.capabilities.push(capability);
    }

    /// Offers an operation to programs and AI agents: a pure function from
    /// JSON arguments to a JSON result, named in the extension's namespace
    /// (see [`crate::agent_tool`]). It must not read files, the network or
    /// global state.
    pub fn register_agent_tool(&mut self, tool: AgentToolDefinition) {
        self.agent_tools.push(tool);
    }

    /// Adds something that explains OpenVision or the extension: notes on
    /// nodes and parameters, a concept, a problem, an example, a tutorial
    /// (see [`crate::learning`]). Since SDK 0.17.
    pub fn register_learning(&mut self, contribution: LearningContribution) {
        self.learning.push(contribution);
    }

    /// Adds something to working with datasets and evaluations: a metadata
    /// field, a rule, an analyzer, a metric, a file format, a
    /// transformation … (see [`crate::data::contribution`]).
    pub fn register_data(&mut self, contribution: DataContribution) {
        self.data.push(contribution);
    }

    /// Lets values of a type registered by the same extension be saved as
    /// files and read back (ADR 0042, [`crate::persistence`]). One format
    /// per type; its identity and file suffix are unique in the registry,
    /// and its loader node, if any, is registered by the same extension
    /// with a string input of the given name.
    pub fn register_resource_format(&mut self, definition: ResourceFormatDefinition) {
        self.resource_formats.push(definition);
    }

    pub fn register_type(&mut self, definition: TypeDefinition) {
        self.types.push(definition);
    }

    pub fn register_conversion<F>(&mut self, from: TypeId, to: TypeId, implicit: bool, function: F)
    where
        F: Fn(&Value) -> Result<Value, NodeError> + Send + Sync + 'static,
    {
        self.conversions.push(Conversion {
            from,
            to,
            implicit,
            function: Arc::new(function),
        });
    }

    /// Attaches a documented invariant to a structure type registered by
    /// the same extension. It is checked whenever a constant of the type is
    /// decoded, by the generated `<type>.make` node, and on every node
    /// output and workflow input of the type. Register invariants before
    /// [`Registrar::register_struct_nodes`] so the generated node checks
    /// them. The check must be pure and fast.
    pub fn register_invariant<F>(&mut self, ty: TypeId, description: impl Into<String>, check: F)
    where
        F: Fn(&Value) -> Result<(), String> + Send + Sync + 'static,
    {
        self.invariants.push(Invariant {
            ty,
            description: description.into(),
            check: Arc::new(check),
        });
    }

    /// The invariants registered so far for `ty`.
    pub(crate) fn invariants_of(&self, ty: &TypeId) -> Vec<Invariant> {
        self.invariants
            .iter()
            .filter(|invariant| &invariant.ty == ty)
            .cloned()
            .collect()
    }

    /// Attaches an overlay to a type registered by the same extension:
    /// how its values are drawn over an image of their frame and, with
    /// [`OverlayDefinition::with_handles`], how they are edited there. One
    /// overlay per type. Drawing and moving must be pure and fast.
    pub fn register_overlay(&mut self, overlay: OverlayDefinition) {
        self.overlays.push(overlay);
    }

    /// Shows values of a type this extension registers as a diagnostic
    /// plot (ADR 0043). A type has at most one plot.
    pub fn register_plot(&mut self, plot: crate::plot::PlotDefinition) {
        self.plots.push(plot);
    }

    pub fn register_node(&mut self, definition: NodeDefinition, factory: Arc<dyn NodeFactory>) {
        self.nodes.push((definition, factory));
    }

    /// Registers one signature of a function callable from expressions.
    /// Registering the same identifier again adds an overload. The function
    /// must be pure: its result may depend on its arguments only.
    pub fn register_function<F>(&mut self, definition: FunctionDefinition, function: F)
    where
        F: Fn(&[Value]) -> Result<Value, FunctionError> + Send + Sync + 'static,
    {
        self.functions.push((definition, Arc::new(function)));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error(
        "extension `{extension}` requires SDK {required}, which is incompatible with SDK {current}"
    )]
    IncompatibleSdk {
        extension: ExtensionId,
        required: Version,
        current: Version,
    },
    #[error("extension `{0}` is already loaded")]
    DuplicateExtension(ExtensionId),
    #[error(
        "extension `{extension}` requires extension `{required}`, which is not loaded; load it first"
    )]
    MissingExtension {
        extension: ExtensionId,
        required: ExtensionId,
    },
    #[error("type `{0}` is already registered")]
    DuplicateType(TypeId),
    #[error("node `{0}` is already registered")]
    DuplicateNode(NodeTypeId),
    #[error("a conversion from `{from}` to `{to}` is already registered")]
    DuplicateConversion { from: TypeId, to: TypeId },
    #[error("unknown type `{ty}` referenced by {context}")]
    UnknownType { ty: TypeId, context: String },
    #[error("invalid definition of node `{node}`: {reason}")]
    InvalidNode { node: NodeTypeId, reason: String },
    #[error("invalid definition of type `{ty}`: {reason}")]
    InvalidType { ty: TypeId, reason: String },
    #[error("function `{0}` is already registered with these parameter types")]
    DuplicateFunction(FunctionId),
    #[error("function `{function}` is already registered by extension `{owner}`")]
    FunctionOwned {
        function: FunctionId,
        owner: ExtensionId,
    },
    #[error("invalid agent tool `{tool}`: {reason}")]
    InvalidAgentTool { tool: String, reason: String },
    #[error("invalid learning entry `{entry}`: {reason}")]
    InvalidLearning { entry: String, reason: String },
    #[error("invalid dataset contribution `{contribution}`: {reason}")]
    InvalidData {
        contribution: String,
        reason: String,
    },
    #[error("invalid training backend `{backend}`: {reason}")]
    InvalidTrainingBackend { backend: String, reason: String },
    #[error("invalid sample selector `{selector}`: {reason}")]
    InvalidSelector { selector: String, reason: String },
    #[error("invalid search strategy `{strategy}`: {reason}")]
    InvalidStrategy { strategy: String, reason: String },
    #[error("invalid inference backend `{backend}`: {reason}")]
    InvalidBackend { backend: String, reason: String },
    #[error("invalid definition of function `{function}`: {reason}")]
    InvalidFunction {
        function: FunctionId,
        reason: String,
    },
    #[error("invalid capability `{capability}` of extension `{extension}`: {reason}")]
    InvalidCapability {
        extension: ExtensionId,
        capability: String,
        reason: String,
    },
    #[error("extension `{extension}` failed to register: {message}")]
    Extension {
        extension: ExtensionId,
        message: String,
    },
}

/// Why a value could not be used as a given type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoerceError {
    #[error("a value of type `{from}` cannot be used as `{to}`")]
    Incompatible { from: Type, to: Type },
    #[error("converting `{from}` to `{to}` failed: {message}")]
    Failed {
        from: Type,
        to: Type,
        message: String,
    },
}

/// Why a type expression is not usable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TypeError {
    #[error("type `{0}` is not registered")]
    Unknown(TypeId),
    #[error("`{ty}` takes {expected} type argument(s) but {found} were given")]
    Arity {
        ty: TypeId,
        expected: usize,
        found: usize,
    },
    #[error("type argument `{argument}` of `{ty}` is not {capability}")]
    Constraint {
        ty: TypeId,
        argument: Type,
        capability: Capability,
    },
    #[error("type variable `{0}` is not allowed here")]
    Variable(crate::id::TypeVarId),
    #[error("the type is nested more than {MAX_TYPE_DEPTH} levels deep")]
    TooDeep,
}

/// Why a constant does not fit the type expected at its place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}{message}", if path.is_empty() { String::new() } else { format!("at `{path}`: ") })]
pub struct LiteralError {
    /// Where inside a composite constant, e.g. `limits[2].upper`.
    pub path: String,
    pub message: String,
}

impl LiteralError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            path: String::new(),
            message: message.into(),
        }
    }

    fn inside(mut self, segment: &str) -> Self {
        self.path = if self.path.is_empty() || self.path.starts_with('[') {
            format!("{segment}{}", self.path)
        } else {
            format!("{segment}.{}", self.path)
        };
        self
    }
}

/// A check, compiled once from the registry, that a runtime value really is
/// a well-formed value of a type. The value's own type tag is always
/// compared; enum variants and struct fields are verified against the
/// definitions the check was compiled from.
#[derive(Clone, Debug)]
pub enum ValueCheck {
    /// The value's type tag is sufficient proof.
    TypeOnly,
    Enum(Arc<[VariantId]>),
    Struct(Arc<[(FieldId, Type, ValueCheck)]>),
    /// The check of every element, and which registry's rules it follows.
    List(Box<ValueCheck>, u64),
    Optional(Box<ValueCheck>),
    /// The unit must be one of the type's, with the registered factor.
    Quantity(Arc<[UnitDefinition]>),
    /// The shape check, then the registered invariants of the type.
    Invariants(Box<ValueCheck>, Arc<[Invariant]>),
}

impl ValueCheck {
    /// Verifies that `value` is a well-formed value of `expected`.
    pub fn check(&self, value: &Value, expected: &Type) -> Result<(), String> {
        if !value.has_type(expected) {
            return Err(format!(
                "expected `{expected}` but the value is `{}`",
                value.value_type()
            ));
        }
        match (self, value) {
            (ValueCheck::TypeOnly, _) => Ok(()),
            (ValueCheck::Enum(variants), Value::Enum(value)) => {
                if variants.contains(value.variant()) {
                    Ok(())
                } else {
                    Err(format!(
                        "`{}` is not a variant of `{expected}`",
                        value.variant()
                    ))
                }
            }
            (ValueCheck::Struct(fields), Value::Struct(value)) => {
                if value.fields().len() != fields.len() {
                    return Err(format!(
                        "`{expected}` has {} field(s) but the value has {}",
                        fields.len(),
                        value.fields().len()
                    ));
                }
                for ((id, ty, check), (found, field)) in fields.iter().zip(value.fields()) {
                    if id != found {
                        return Err(format!("expected field `{id}` but found `{found}`"));
                    }
                    check
                        .check(field, ty)
                        .map_err(|e| format!("field `{id}`: {e}"))?;
                }
                Ok(())
            }
            (ValueCheck::List(element, rules), Value::List(list)) => {
                let ty = list.element_type();
                if let Some(packed) = list.packed() {
                    // Items of one layout differ in numbers only, so one of
                    // them stands for the shape of all. Invariants are about
                    // the numbers: every item is checked, but only by the
                    // first step that sees the list.
                    if packed.is_proven(*rules) {
                        return Ok(());
                    }
                    let plain = matches!(&**element, ValueCheck::Struct(_)) && packed.is_flat();
                    packed.visit(if plain { 1 } else { usize::MAX }, |index, item| {
                        match &**element {
                            ValueCheck::Invariants(_, invariants)
                                if index > 0 && packed.is_flat() =>
                            {
                                check_all(invariants, item)
                            }
                            check => check.check(item, ty),
                        }
                        .map_err(|e| format!("element {index}: {e}"))
                    })?;
                    packed.set_proven(*rules);
                    return Ok(());
                }
                for (index, item) in list.items().iter().enumerate() {
                    element
                        .check(item, ty)
                        .map_err(|e| format!("element {index}: {e}"))?;
                }
                Ok(())
            }
            (ValueCheck::Optional(inner), Value::Optional(optional)) => match optional.value() {
                Some(value) => inner.check(value, optional.inner_type()),
                None => Ok(()),
            },
            (ValueCheck::Quantity(units), Value::Quantity(quantity)) => {
                let unit = quantity.unit();
                match units.iter().find(|known| known.id == unit.id) {
                    Some(known) if known.factor == unit.factor => Ok(()),
                    Some(_) => Err(format!(
                        "unit `{}` of `{expected}` has another factor than registered",
                        unit.id
                    )),
                    None => Err(format!("`{}` is not a unit of `{expected}`", unit.id)),
                }
            }
            (ValueCheck::Invariants(shape, invariants), value) => {
                shape.check(value, expected)?;
                check_all(invariants, value)
            }
            _ => Err(format!("the value does not have the shape of `{expected}`")),
        }
    }
}

/// A node definition together with its implementation and origin.
#[derive(Clone)]
pub struct RegisteredNode {
    pub definition: NodeDefinition,
    pub factory: Arc<dyn NodeFactory>,
    pub extension: ExtensionId,
}

/// The most overlays [`Registry::overlays_of`] returns for one value.
pub const MAX_OVERLAYS: usize = 1000;

/// Why an id does not suit a backend of an extension.
fn misnamed(id: &str, extension: &ExtensionId) -> Option<String> {
    let namespace = extension.as_str().split('.').next().unwrap_or_default();
    let well_formed = id.split('.').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    });
    (!well_formed || !id.starts_with(&format!("{namespace}."))).then(|| {
        format!("a backend of extension `{extension}` is named `{namespace}.…` in lowercase words")
    })
}

/// The set of loaded extensions and everything they registered.
#[derive(Clone, Default)]
pub struct Registry {
    extensions: BTreeMap<ExtensionId, ExtensionManifest>,
    types: BTreeMap<TypeId, TypeDefinition>,
    conversions: BTreeMap<(TypeId, TypeId), Conversion>,
    nodes: BTreeMap<NodeTypeId, RegisteredNode>,
    /// Every signature of every function, in registration order.
    functions: BTreeMap<FunctionId, Vec<RegisteredFunction>>,
    /// The invariants of structure types, in registration order.
    invariants: BTreeMap<TypeId, Arc<[Invariant]>>,
    /// Which rules these are: never given twice in a process, never 0, new
    /// with every extension. A large value remembers it was checked by them.
    rules: u64,
    overlays: Arc<BTreeMap<TypeId, OverlayDefinition>>,
    plots: BTreeMap<TypeId, crate::plot::PlotDefinition>,
    agent_tools: BTreeMap<String, (AgentToolDefinition, ExtensionId)>,
    learning: BTreeMap<String, (Arc<LearningContribution>, ExtensionId)>,
    data: DataContributions,
    /// Declared capabilities, per extension, in declaration order.
    capabilities: BTreeMap<ExtensionId, Vec<ExtensionCapability>>,
    resource_formats: BTreeMap<TypeId, ResourceFormatDefinition>,
    backends: BTreeMap<String, crate::inference::RegisteredBackend>,
    training: crate::training::TrainingBackends,
    selectors: crate::selection::SampleSelectors,
    strategies: crate::search::SearchStrategies,
    previews: BTreeMap<NodeTypeId, Arc<dyn crate::preview::ReducedPreview>>,
    /// Computed when first asked for, and again after another extension.
    structures: std::sync::OnceLock<StructureDefaults>,
}

impl Registry {
    /// How structures are built from some of their fields, for nodes
    /// ([`crate::ExecContext::structure`]).
    pub fn structure_defaults(&self) -> StructureDefaults {
        self.structures
            .get_or_init(|| StructureDefaults::of(self))
            .clone()
    }

    /// The inference backends of every loaded extension, as a run hands
    /// them to nodes (ADR 0047).
    pub fn inference_backends(&self) -> crate::inference::InferenceBackends {
        crate::inference::InferenceBackends::new(self.backends.clone())
    }

    /// What can train models (ADR 0070).
    pub fn training_backends(&self) -> &crate::training::TrainingBackends {
        &self.training
    }

    /// What can say which samples are worth a look (ADR 0072).
    pub fn sample_selectors(&self) -> &crate::selection::SampleSelectors {
        &self.selectors
    }

    /// How a node can be shown on a smaller picture, if it can (ADR 0079).
    pub fn reduced_preview(
        &self,
        node: &NodeTypeId,
    ) -> Option<&Arc<dyn crate::preview::ReducedPreview>> {
        self.previews.get(node)
    }

    /// What can choose the next trials of an optimization (ADR 0077).
    pub fn search_strategies(&self) -> &crate::search::SearchStrategies {
        &self.strategies
    }

    /// A registry with nothing loaded — not even the core types.
    pub fn empty() -> Self {
        Self::default()
    }

    /// A registry with the core types (`core.bool`, `core.image`, …) loaded.
    pub fn with_core() -> Result<Self, RegistryError> {
        let mut registry = Self::empty();
        registry.load(&CoreExtension)?;
        Ok(registry)
    }

    /// Loads an extension. Either everything it registers is accepted, or the
    /// registry is left unchanged and the first problem is returned.
    pub fn load(&mut self, extension: &dyn Extension) -> Result<(), RegistryError> {
        let manifest = extension.manifest();
        if !SDK_VERSION.satisfies(manifest.sdk_version) {
            return Err(RegistryError::IncompatibleSdk {
                extension: manifest.id,
                required: manifest.sdk_version,
                current: SDK_VERSION,
            });
        }
        if self.extensions.contains_key(&manifest.id) {
            return Err(RegistryError::DuplicateExtension(manifest.id));
        }
        for required in extension.requires() {
            if !self.extensions.contains_key(&required) {
                return Err(RegistryError::MissingExtension {
                    extension: manifest.id,
                    required,
                });
            }
        }

        self.structures = std::sync::OnceLock::new();
        let mut registrar = Registrar::default();
        extension.register(&mut registrar)?;

        // Stage into a copy so a late failure cannot leave partial state.
        let mut staged = self.clone();
        static RULES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        staged.rules = RULES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let own_types: BTreeSet<TypeId> = registrar.types.iter().map(|t| t.id.clone()).collect();
        let mut invariants: BTreeMap<TypeId, Vec<Invariant>> = BTreeMap::new();
        for invariant in registrar.invariants {
            if !own_types.contains(&invariant.ty) {
                return Err(RegistryError::InvalidType {
                    ty: invariant.ty,
                    reason: "an invariant can only be registered by the extension that registers \
                             the type"
                        .into(),
                });
            }
            invariants
                .entry(invariant.ty.clone())
                .or_default()
                .push(invariant);
        }
        let mut overlays: BTreeMap<TypeId, OverlayDefinition> = BTreeMap::new();
        for overlay in registrar.overlays {
            if !own_types.contains(&overlay.ty) {
                return Err(RegistryError::InvalidType {
                    ty: overlay.ty,
                    reason: "an overlay can only be registered by the extension that registers \
                             the type"
                        .into(),
                });
            }
            if overlays.contains_key(&overlay.ty) {
                return Err(RegistryError::InvalidType {
                    ty: overlay.ty,
                    reason: "a type has at most one overlay".into(),
                });
            }
            overlays.insert(overlay.ty.clone(), overlay);
        }
        let mut plots: BTreeMap<TypeId, crate::plot::PlotDefinition> = BTreeMap::new();
        for plot in registrar.plots {
            if !own_types.contains(&plot.ty) {
                return Err(RegistryError::InvalidType {
                    ty: plot.ty,
                    reason: "a plot can only be registered by the extension that registers the \
                             type"
                        .into(),
                });
            }
            if plots.contains_key(&plot.ty) || self.plots.contains_key(&plot.ty) {
                return Err(RegistryError::InvalidType {
                    ty: plot.ty,
                    reason: "a type has at most one plot".into(),
                });
            }
            plots.insert(plot.ty.clone(), plot);
        }
        let mut formats: BTreeMap<TypeId, ResourceFormatDefinition> = BTreeMap::new();
        for format in registrar.resource_formats {
            let invalid = |reason: &str| RegistryError::InvalidType {
                ty: format.ty.clone(),
                reason: reason.into(),
            };
            if !own_types.contains(&format.ty) {
                return Err(invalid(
                    "a resource format can only be registered by the extension that registers \
                     the type",
                ));
            }
            if formats.contains_key(&format.ty) {
                return Err(invalid("a type has at most one resource format"));
            }
            let info = &format.format;
            let suffix_ok = info.suffix.starts_with('.')
                && info.suffix.len() > 1
                && crate::persistence::is_plain_file_name(&info.suffix);
            if info.format.is_empty() || !suffix_ok || info.version == 0 || info.max_bytes == 0 {
                return Err(invalid(
                    "a resource format needs an identity, a version from 1, a suffix such as \
                     `.name.json` and a size bound",
                ));
            }
            let clash = staged
                .resource_formats
                .values()
                .chain(formats.values())
                .any(|other| {
                    other.format.format == info.format
                        || other.format.suffix.eq_ignore_ascii_case(&info.suffix)
                });
            if clash {
                return Err(invalid(
                    "another resource format has the same identity or file suffix",
                ));
            }
            formats.insert(format.ty.clone(), format);
        }
        for mut definition in registrar.types {
            if staged.types.contains_key(&definition.id) {
                return Err(RegistryError::DuplicateType(definition.id));
            }
            let own = invariants.remove(&definition.id).unwrap_or_default();
            if !own.is_empty() && !matches!(definition.kind, TypeKind::Struct { .. }) {
                return Err(RegistryError::InvalidType {
                    ty: definition.id,
                    reason: "invariants can only be registered for structure types".into(),
                });
            }
            definition.invariants = own.iter().map(|i| i.description.clone()).collect();
            if let Some(format) = formats.remove(&definition.id) {
                definition.resource = Some(format.format.clone());
                staged
                    .resource_formats
                    .insert(definition.id.clone(), format);
            }
            if let Some(overlay) = overlays.remove(&definition.id) {
                definition.overlay = overlay.support();
                definition.placement = overlay.places();
                definition.creation = overlay.creation();
                Arc::make_mut(&mut staged.overlays).insert(definition.id.clone(), overlay);
            }
            if let Some(plot) = plots.remove(&definition.id) {
                definition.plot = true;
                staged.plots.insert(definition.id.clone(), plot);
            }
            // Field defaults are decoded during validation; the type's own
            // invariants are known before then.
            if !own.is_empty() {
                staged
                    .invariants
                    .insert(definition.id.clone(), Arc::from(own));
            }
            let definition = staged.validate_type(definition)?;
            staged.types.insert(definition.id.clone(), definition);
        }
        for conversion in registrar.conversions {
            for ty in [&conversion.from, &conversion.to] {
                staged.require_type(ty, || {
                    format!("conversion `{}` -> `{}`", conversion.from, conversion.to)
                })?;
            }
            let key = (conversion.from.clone(), conversion.to.clone());
            if staged.conversions.contains_key(&key) {
                return Err(RegistryError::DuplicateConversion {
                    from: key.0,
                    to: key.1,
                });
            }
            staged.conversions.insert(key, conversion);
        }
        for backend in registrar.backends {
            let description = crate::inference::contained("describe", || backend.describe())
                .map_err(|e| RegistryError::InvalidBackend {
                    backend: "?".into(),
                    reason: e.message,
                })?;
            let id = description.id.clone();
            if let Some(reason) = misnamed(&id, &manifest.id) {
                return Err(RegistryError::InvalidBackend {
                    backend: id,
                    reason,
                });
            }
            if description.formats.is_empty() {
                return Err(RegistryError::InvalidBackend {
                    backend: id,
                    reason: "a backend reads at least one model format".into(),
                });
            }
            if staged.backends.contains_key(&id) {
                return Err(RegistryError::InvalidBackend {
                    backend: id,
                    reason: "a backend of this id is already registered".into(),
                });
            }
            staged.backends.insert(
                id,
                crate::inference::RegisteredBackend {
                    description,
                    backend,
                },
            );
        }
        for backend in registrar.training {
            let invalid = |backend: String, reason: String| RegistryError::InvalidTrainingBackend {
                backend,
                reason,
            };
            let description = crate::training::contained("?", || Ok(backend.describe()))
                .map_err(|e| invalid("?".into(), e.message))?;
            let id = description.id;
            if let Some(reason) = misnamed(&id, &manifest.id) {
                return Err(invalid(id, reason));
            }
            if staged.training.0.contains_key(&id) {
                return Err(invalid(
                    id,
                    "a backend of this id is already registered".into(),
                ));
            }
            staged.training.0.insert(id, backend);
        }
        for selector in registrar.selectors {
            let invalid = |selector: String, reason: String| RegistryError::InvalidSelector {
                selector,
                reason,
            };
            let id = crate::selection::contained("?", || Ok(selector.describe()))
                .map_err(|e| invalid("?".into(), e.message))?
                .id;
            if let Some(reason) = misnamed(&id, &manifest.id) {
                return Err(invalid(id, reason));
            }
            if staged.selectors.0.contains_key(&id) {
                return Err(invalid(
                    id,
                    "a selector of this id is already registered".into(),
                ));
            }
            staged.selectors.0.insert(id, selector);
        }
        for strategy in registrar.strategies {
            let invalid = |strategy: String, reason: String| RegistryError::InvalidStrategy {
                strategy,
                reason,
            };
            let id = crate::search::contained("?", || Ok(strategy.describe()))
                .map_err(|e| invalid("?".into(), e.message))?
                .id;
            if let Some(reason) = misnamed(&id, &manifest.id) {
                return Err(invalid(id, reason));
            }
            if staged.strategies.0.contains_key(&id) {
                return Err(invalid(
                    id,
                    "a strategy of this id is already registered".into(),
                ));
            }
            staged.strategies.0.insert(id, strategy);
        }
        for contribution in registrar.data {
            let invalid = |reason: String| RegistryError::InvalidData {
                contribution: contribution.id.clone(),
                reason,
            };
            if let Some(reason) = contribution.problem(manifest.id.as_str()) {
                return Err(invalid(reason));
            }
            if staged.data.get(&contribution.id).is_some() {
                return Err(invalid("the id is taken".into()));
            }
            staged.data.all.insert(
                contribution.id.clone(),
                (contribution, manifest.id.to_string()),
            );
        }
        for contribution in registrar.learning {
            let entry = contribution.entry.id.clone();
            let taken = staged.learning.contains_key(&entry);
            let problem = contribution.problem(manifest.id.as_str());
            if let Some(reason) = problem.or_else(|| taken.then(|| "the id is taken".into())) {
                return Err(RegistryError::InvalidLearning { entry, reason });
            }
            let owned = (Arc::new(contribution), manifest.id.clone());
            staged.learning.insert(entry, owned);
        }
        for tool in registrar.agent_tools {
            if let Some(reason) = tool.problem(manifest.id.as_str()) {
                return Err(RegistryError::InvalidAgentTool {
                    tool: tool.id,
                    reason,
                });
            }
            if staged.agent_tools.contains_key(&tool.id) {
                return Err(RegistryError::InvalidAgentTool {
                    tool: tool.id,
                    reason: "an agent tool of this id is already registered".into(),
                });
            }
            staged
                .agent_tools
                .insert(tool.id.clone(), (tool, manifest.id.clone()));
        }
        for (definition, factory) in registrar.nodes {
            if staged.nodes.contains_key(&definition.id) {
                return Err(RegistryError::DuplicateNode(definition.id));
            }
            staged.validate_node(&definition)?;
            staged.nodes.insert(
                definition.id.clone(),
                RegisteredNode {
                    definition,
                    factory,
                    extension: manifest.id.clone(),
                },
            );
        }
        for (definition, implementation) in registrar.functions {
            staged.validate_function(&definition)?;
            let overloads = staged.functions.entry(definition.id.clone()).or_default();
            if let Some(existing) = overloads.first() {
                if existing.extension != manifest.id {
                    return Err(RegistryError::FunctionOwned {
                        function: definition.id,
                        owner: existing.extension.clone(),
                    });
                }
            }
            let same_parameters = |other: &RegisteredFunction| {
                other.definition.params.len() == definition.params.len()
                    && other
                        .definition
                        .params
                        .iter()
                        .zip(&definition.params)
                        .all(|(a, b)| a.ty == b.ty)
            };
            if overloads.iter().any(same_parameters) {
                return Err(RegistryError::DuplicateFunction(definition.id));
            }
            overloads.push(RegisteredFunction {
                definition,
                implementation,
                extension: manifest.id.clone(),
            });
        }
        for format in staged.resource_formats.values() {
            let Some(loader) = &format.format.loader else {
                continue;
            };
            if !own_types.contains(&format.ty) {
                continue;
            }
            let fits =
                staged.nodes.get(&loader.node).is_some_and(|node| {
                    node.extension == manifest.id
                        && node.definition.inputs.iter().any(|port| {
                            port.id == loader.path && port.ty == crate::core_types::STRING
                        })
                });
            if !fits {
                return Err(RegistryError::InvalidType {
                    ty: format.ty.clone(),
                    reason: format!(
                        "the loader `{}` of its resource format is not a node of the extension \
                         with a string input `{}`",
                        loader.node, loader.path
                    ),
                });
            }
        }
        let mut seen = BTreeSet::new();
        let mut unavailable_here = BTreeSet::new();
        for capability in &registrar.capabilities {
            let invalid = |reason: String| RegistryError::InvalidCapability {
                extension: manifest.id.clone(),
                capability: capability.id.clone(),
                reason,
            };
            let kebab = !capability.id.is_empty()
                && capability.id.split('-').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                });
            if !kebab {
                return Err(invalid("the identifier must be kebab-case".into()));
            }
            if !seen.insert(capability.id.as_str()) {
                return Err(invalid("declared twice".into()));
            }
            for node in &capability.node_types {
                let owner = staged.nodes.get(node).map(|n| &n.extension);
                match (capability.available, owner) {
                    (true, Some(owner)) if owner == &manifest.id => {}
                    (true, _) => {
                        return Err(invalid(format!(
                            "node type `{node}` is not registered by the extension"
                        )));
                    }
                    (false, None) => {
                        if staged.unavailable_node(node).is_some()
                            || !unavailable_here.insert(node.clone())
                        {
                            return Err(invalid(format!(
                                "node type `{node}` is already declared unavailable"
                            )));
                        }
                    }
                    (false, Some(_)) => {
                        return Err(invalid(format!(
                            "node type `{node}` is registered, so it is not unavailable"
                        )));
                    }
                }
            }
        }
        if !registrar.capabilities.is_empty() {
            staged
                .capabilities
                .insert(manifest.id.clone(), registrar.capabilities);
        }
        for (node, preview) in registrar.previews {
            let own = (staged.nodes.get(&node)).is_some_and(|n| n.extension == manifest.id);
            if !own {
                return Err(RegistryError::InvalidNode {
                    node,
                    reason: "a preview can only be registered by the extension that registers \
                             the node"
                        .into(),
                });
            }
            staged.previews.insert(node, preview);
        }
        staged.extensions.insert(manifest.id.clone(), manifest);
        *self = staged;
        Ok(())
    }

    fn require_type(
        &self,
        ty: &TypeId,
        context: impl FnOnce() -> String,
    ) -> Result<(), RegistryError> {
        if self.types.contains_key(ty) {
            Ok(())
        } else {
            Err(RegistryError::UnknownType {
                ty: ty.clone(),
                context: context(),
            })
        }
    }

    /// Checks a type definition against the types registered so far and
    /// fills in its derived capabilities.
    fn validate_type(
        &self,
        mut definition: TypeDefinition,
    ) -> Result<TypeDefinition, RegistryError> {
        let invalid = |reason: String| RegistryError::InvalidType {
            ty: definition.id.clone(),
            reason,
        };
        let mut seen = BTreeSet::new();
        for param in &definition.params {
            if !seen.insert(&param.id) {
                return Err(invalid(format!("duplicate type parameter `{}`", param.id)));
            }
        }
        let reserved = |core: &TypeId, what: &str| {
            if &definition.id == core && definition.params.len() == usize::from(what != "scalar") {
                Ok(())
            } else {
                Err(invalid(format!(
                    "the {what} value shape is reserved for the core types"
                )))
            }
        };
        let capabilities = match &definition.kind {
            TypeKind::Scalar { repr } => {
                let core = match repr {
                    ScalarRepr::Bool => &core_types::BOOL,
                    ScalarRepr::Int => &core_types::INT,
                    ScalarRepr::Float => &core_types::FLOAT,
                    ScalarRepr::String => &core_types::STRING,
                };
                reserved(core, "scalar")?;
                definition.capabilities
            }
            TypeKind::List => {
                reserved(&core_types::LIST, "list")?;
                TypeCapabilities::NONE
            }
            TypeKind::Optional => {
                reserved(&core_types::OPTIONAL, "optional")?;
                TypeCapabilities::NONE
            }
            TypeKind::Opaque => {
                if definition.capabilities.serializable {
                    return Err(invalid(
                        "an opaque type has no constant representation and cannot be serializable"
                            .into(),
                    ));
                }
                if definition.capabilities.numeric {
                    return Err(invalid("only the core numbers are numeric".into()));
                }
                if definition.capabilities.quantity {
                    return Err(invalid(
                        "only quantity types have the quantity capability".into(),
                    ));
                }
                definition.capabilities
            }
            TypeKind::Quantity {
                dimension,
                base_unit,
                units,
            } => {
                if !definition.params.is_empty() {
                    return Err(invalid(
                        "a quantity type cannot have type parameters".into(),
                    ));
                }
                if !dimension.is_canonical() {
                    return Err(invalid("a dimension exponent is zero".into()));
                }
                if units.is_empty() {
                    return Err(invalid("a quantity type needs at least one unit".into()));
                }
                let mut seen = BTreeSet::new();
                for unit in units {
                    if !seen.insert(&unit.id) {
                        return Err(invalid(format!("duplicate unit `{}`", unit.id)));
                    }
                    if !(unit.factor.is_finite() && unit.factor > 0.0) {
                        return Err(invalid(format!(
                            "the factor of unit `{}` must be positive and finite",
                            unit.id
                        )));
                    }
                    if unit.symbol.trim().is_empty() {
                        return Err(invalid(format!("unit `{}` has no symbol", unit.id)));
                    }
                }
                match units.iter().find(|unit| &unit.id == base_unit) {
                    Some(unit) if unit.factor == 1.0 => {}
                    Some(_) => {
                        return Err(invalid(format!(
                            "the base unit `{base_unit}` must have the factor 1"
                        )));
                    }
                    None => {
                        return Err(invalid(format!(
                            "the base unit `{base_unit}` is not one of the units"
                        )));
                    }
                }
                TypeCapabilities {
                    equatable: true,
                    comparable: true,
                    serializable: true,
                    quantity: true,
                    hashable: false,
                    numeric: false,
                    enumeration: false,
                }
            }
            TypeKind::Enum { variants, default } => {
                if !definition.params.is_empty() {
                    return Err(invalid("an enum cannot have type parameters".into()));
                }
                if variants.is_empty() {
                    return Err(invalid("an enum needs at least one variant".into()));
                }
                let mut seen = BTreeSet::new();
                for variant in variants {
                    if !seen.insert(&variant.id) {
                        return Err(invalid(format!("duplicate variant `{}`", variant.id)));
                    }
                }
                if !seen.contains(default) {
                    return Err(invalid(format!(
                        "the default `{default}` is not one of the variants"
                    )));
                }
                TypeCapabilities {
                    equatable: true,
                    hashable: true,
                    serializable: true,
                    comparable: false,
                    numeric: false,
                    quantity: false,
                    enumeration: true,
                }
            }
            TypeKind::Struct { fields } => {
                if !definition.params.is_empty() {
                    return Err(invalid("a structure cannot have type parameters".into()));
                }
                let mut seen = BTreeSet::new();
                let mut capabilities = TypeCapabilities {
                    equatable: true,
                    hashable: true,
                    serializable: true,
                    comparable: false,
                    numeric: false,
                    quantity: false,
                    enumeration: false,
                };
                for field in fields {
                    if !seen.insert(&field.id) {
                        return Err(invalid(format!("duplicate field `{}`", field.id)));
                    }
                    self.check_type(&field.ty)
                        .map_err(|e| invalid(format!("field `{}`: {e}", field.id)))?;
                    if let Some(default) = &field.default {
                        self.value_from_literal(default, &field.ty).map_err(|e| {
                            invalid(format!("default of field `{}`: {e}", field.id))
                        })?;
                    }
                    capabilities = capabilities.intersect(self.capabilities(&field.ty));
                }
                capabilities
            }
        };
        definition.capabilities = capabilities;
        Ok(definition)
    }

    fn validate_node(&self, definition: &NodeDefinition) -> Result<(), RegistryError> {
        let invalid = |reason: String| RegistryError::InvalidNode {
            node: definition.id.clone(),
            reason,
        };
        let mut params = BTreeSet::new();
        for param in &definition.type_params {
            if !params.insert(&param.id) {
                return Err(invalid(format!("duplicate type parameter `{}`", param.id)));
            }
        }
        let check_port = |kind: &str, id: &crate::id::PortId, ty: &Type| {
            let mut used = Vec::new();
            ty.variables(&mut used);
            for var in used {
                if !params.contains(var) {
                    return Err(invalid(format!(
                        "{kind} `{id}` uses the undeclared type parameter `{var}`"
                    )));
                }
            }
            self.check_signature_type(ty).map_err(|e| match e {
                TypeError::Unknown(ty) => RegistryError::UnknownType {
                    ty,
                    context: format!("{kind} `{id}` of node `{}`", definition.id),
                },
                other => invalid(format!("{kind} `{id}`: {other}")),
            })
        };
        let mut seen = BTreeSet::new();
        for input in &definition.inputs {
            if !seen.insert(&input.id) {
                return Err(invalid(format!("duplicate input port `{}`", input.id)));
            }
            check_port("input", &input.id, &input.ty)?;
            // A default on a generic port can only be checked once the node
            // is instantiated; the compiler does that.
            if let (Some(default), true) = (&input.default, input.ty.is_concrete()) {
                self.value_from_literal(default, &input.ty)
                    .map_err(|e| invalid(format!("default of input `{}`: {e}", input.id)))?;
            }
        }
        // A conditional setting depends on another input of the node, by
        // values that input can hold.
        for input in &definition.inputs {
            let Some(applies) = &input.applies_when else {
                continue;
            };
            let Some(other) = definition
                .inputs
                .iter()
                .find(|i| i.id == applies.input && i.id != input.id)
            else {
                return Err(invalid(format!(
                    "input `{}` applies when `{}`, which is not another input of the node",
                    input.id, applies.input
                )));
            };
            if applies.is.is_empty() {
                return Err(invalid(format!(
                    "input `{}` applies when `{}` has one of no values",
                    input.id, applies.input
                )));
            }
            if other.ty.is_concrete() {
                for value in &applies.is {
                    self.value_from_literal(value, &other.ty).map_err(|e| {
                        invalid(format!(
                            "input `{}` applies when `{}` is a value it cannot hold: {e}",
                            input.id, applies.input
                        ))
                    })?;
                }
            }
        }
        seen.clear();
        for output in &definition.outputs {
            if !seen.insert(&output.id) {
                return Err(invalid(format!("duplicate output port `{}`", output.id)));
            }
            check_port("output", &output.id, &output.ty)?;
        }
        Ok(())
    }

    fn validate_function(&self, definition: &FunctionDefinition) -> Result<(), RegistryError> {
        let invalid = |reason: String| RegistryError::InvalidFunction {
            function: definition.id.clone(),
            reason,
        };
        if !is_callable_name(definition.id.as_str()) {
            return Err(invalid(
                "the name must consist of dot-separated words of lowercase letters, digits \
                 and `_`, each starting with a letter"
                    .into(),
            ));
        }
        let mut declared = BTreeSet::new();
        for param in &definition.type_params {
            if !declared.insert(&param.id) {
                return Err(invalid(format!("duplicate type parameter `{}`", param.id)));
            }
        }
        let check = |what: &str, ty: &Type| {
            let mut used = Vec::new();
            ty.variables(&mut used);
            for var in used {
                if !declared.contains(var) {
                    return Err(invalid(format!(
                        "{what} uses the undeclared type parameter `{var}`"
                    )));
                }
            }
            self.check_signature_type(ty).map_err(|e| match e {
                TypeError::Unknown(ty) => RegistryError::UnknownType {
                    ty,
                    context: format!("{what} of function `{}`", definition.id),
                },
                other => invalid(format!("{what}: {other}")),
            })
        };
        let mut determined = Vec::new();
        for param in &definition.params {
            check(&format!("parameter `{}`", param.name), &param.ty)?;
            param.ty.variables(&mut determined);
        }
        check("the result", &definition.result)?;
        // A type parameter must be determined by the arguments of a call.
        for param in &definition.type_params {
            if !determined.contains(&&param.id) {
                return Err(invalid(format!(
                    "type parameter `{}` does not occur in any parameter type",
                    param.id
                )));
            }
        }
        Ok(())
    }

    pub fn extensions(&self) -> impl Iterator<Item = &ExtensionManifest> {
        self.extensions.values()
    }

    /// The capabilities an extension declared, available or not.
    pub fn capabilities_of(&self, extension: &ExtensionId) -> &[ExtensionCapability] {
        self.capabilities.get(extension).map_or(&[], Vec::as_slice)
    }

    /// Every declared capability with its extension, ordered by extension.
    pub fn declared_capabilities(
        &self,
    ) -> impl Iterator<Item = (&ExtensionId, &ExtensionCapability)> {
        self.capabilities
            .iter()
            .flat_map(|(extension, all)| all.iter().map(move |c| (extension, c)))
    }

    /// Whether a node type is one a loaded extension knows but cannot
    /// provide here, and through which capability.
    pub fn unavailable_node(&self, id: &NodeTypeId) -> Option<UnavailableNode<'_>> {
        self.declared_capabilities()
            .find(|(_, c)| !c.available && c.node_types.contains(id))
            .map(|(extension, capability)| UnavailableNode {
                extension,
                capability,
            })
    }

    /// The extension that registers a node type, if any.
    pub fn extension_of_node(&self, id: &NodeTypeId) -> Option<&ExtensionManifest> {
        self.nodes
            .get(id)
            .and_then(|node| self.extensions.get(&node.extension))
    }

    pub fn type_def(&self, id: &TypeId) -> Option<&TypeDefinition> {
        self.types.get(id)
    }

    /// All registered types, ordered by identifier.
    pub fn types(&self) -> impl Iterator<Item = &TypeDefinition> {
        self.types.values()
    }

    pub fn node(&self, id: &NodeTypeId) -> Option<&RegisteredNode> {
        self.nodes.get(id)
    }

    /// All registered nodes, ordered by identifier.
    pub fn nodes(&self) -> impl Iterator<Item = &RegisteredNode> {
        self.nodes.values()
    }

    /// The signatures registered under a function name, in registration
    /// order; empty if there is no such function.
    pub fn function(&self, id: &str) -> &[RegisteredFunction] {
        self.functions.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Every signature of every function, ordered by name.
    pub fn functions(&self) -> impl Iterator<Item = &RegisteredFunction> {
        self.functions.values().flatten()
    }

    /// Looks up a conversion, implicit or explicit.
    pub fn conversion(&self, from: &TypeId, to: &TypeId) -> Option<&Conversion> {
        self.conversions.get(&(from.clone(), to.clone()))
    }

    /// The invariants registered for a type, in registration order.
    pub fn invariants(&self, ty: &TypeId) -> &[Invariant] {
        self.invariants.get(ty).map(|i| &i[..]).unwrap_or(&[])
    }

    /// What every loaded extension explains, by id.
    pub fn learning(&self) -> impl Iterator<Item = (&LearningContribution, &ExtensionId)> {
        self.learning.values().map(|(c, by)| (&**c, by))
    }

    pub fn learning_entry(&self, id: &str) -> Option<(&LearningContribution, &ExtensionId)> {
        self.learning.get(id).map(|(c, by)| (&**c, by))
    }

    /// The agent tools of every loaded extension, by id.
    pub fn agent_tools(&self) -> impl Iterator<Item = AgentToolDescription> + '_ {
        self.agent_tools
            .values()
            .map(|(tool, extension)| AgentToolDescription {
                id: tool.id.clone(),
                title: tool.title.clone(),
                description: tool.description.clone(),
                input_schema: tool.input_schema.clone(),
                extension: extension.to_string(),
            })
    }

    /// Calls agent tool `id`; `None` when no extension registered it.
    pub fn call_agent_tool(
        &self,
        id: &str,
        arguments: &serde_json::Value,
    ) -> Option<Result<serde_json::Value, String>> {
        Some(self.agent_tools.get(id)?.0.call(arguments))
    }

    /// The resource format registered for a type (ADR 0042).
    pub fn resource_format(&self, ty: &TypeId) -> Option<&ResourceFormatDefinition> {
        self.resource_formats.get(ty)
    }

    /// The resource format whose suffix a file name ends with.
    pub fn resource_format_for_path(
        &self,
        path: &std::path::Path,
    ) -> Option<&ResourceFormatDefinition> {
        self.resource_formats
            .values()
            .find(|format| format.matches(path))
    }

    /// Every registered resource format, by type.
    pub fn resource_formats(&self) -> impl Iterator<Item = &ResourceFormatDefinition> {
        self.resource_formats.values()
    }

    /// The plottable values inside a value (ADR 0043): the value itself
    /// when its type registered a plot, or else those inside it (list
    /// items, an optional's value, structure fields), in order, at most
    /// [`MAX_PLOTS`](crate::MAX_PLOTS), each with where it is.
    pub fn plot_entries(&self, value: &Value) -> Vec<crate::plot::PlotEntry> {
        let mut found = Vec::new();
        self.plottable(value, String::new(), &mut found, 0);
        found
            .into_iter()
            .enumerate()
            .map(|(index, (label, _))| crate::plot::PlotEntry {
                index: index as u32,
                label,
            })
            .collect()
    }

    /// Plot `index` of [`Registry::plot_entries`], bounded for display.
    pub fn plot_of(&self, value: &Value, index: u32) -> Result<crate::plot::Plot, String> {
        let mut found = Vec::new();
        self.plottable(value, String::new(), &mut found, 0);
        let Some((_, target)) = found.get(index as usize) else {
            return Err(format!(
                "the value has {} plots, none at {index}",
                found.len()
            ));
        };
        let Some(definition) = target.value_type().id().and_then(|id| self.plots.get(id)) else {
            return Err("the value has no plot".into());
        };
        definition.plot(target)
    }

    fn plottable<'a>(
        &self,
        value: &'a Value,
        label: String,
        found: &mut Vec<(String, &'a Value)>,
        depth: usize,
    ) {
        if found.len() >= crate::plot::MAX_PLOTS || depth > crate::types::MAX_TYPE_DEPTH {
            return;
        }
        if value
            .value_type()
            .id()
            .is_some_and(|id| self.plots.contains_key(id))
        {
            found.push((label, value));
            return;
        }
        let join = |inner: String| {
            if label.is_empty() {
                inner
            } else {
                format!("{label} › {inner}")
            }
        };
        match value {
            Value::List(list) => {
                for (i, item) in list.items().iter().enumerate() {
                    self.plottable(item, join(format!("item {i}")), found, depth + 1);
                }
            }
            Value::Optional(optional) => {
                if let Some(inner) = optional.value() {
                    self.plottable(inner, label, found, depth + 1);
                }
            }
            Value::Struct(structure) => {
                for (name, field) in structure.fields() {
                    self.plottable(field, join(name.as_str().to_owned()), found, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// What extensions contribute to datasets and evaluations.
    pub fn data(&self) -> &DataContributions {
        &self.data
    }

    /// The overlay registered for a type.
    pub fn overlay(&self, ty: &TypeId) -> Option<&OverlayDefinition> {
        self.overlays.get(ty)
    }

    /// The overlays of a value: its type's own, or else those of the values
    /// inside it (list items, an optional's value, structure fields), at
    /// most [`MAX_OVERLAYS`]. The first error of a draw function is
    /// returned instead.
    pub fn overlays_of(&self, value: &Value) -> Result<Vec<Overlay>, String> {
        self.overlay_resolver().overlays_of(value)
    }

    /// The overlays of a value with the list item each was drawn from
    /// ([`OverlayResolver::overlay_items`]).
    pub fn overlay_items(&self, value: &Value) -> Result<Vec<(Option<usize>, Overlay)>, String> {
        self.overlay_resolver().overlay_items(value)
    }

    /// What resolves overlays without the registry: the compiled plan gives
    /// it to nodes that draw values (rendering overlays into an image).
    pub fn overlay_resolver(&self) -> OverlayResolver {
        OverlayResolver::new(self.overlays.clone())
    }

    /// The placement a value stands for, when its own type registered one
    /// ([`OverlayDefinition::with_placement`]). Values inside it are not
    /// searched: a placement is the pose a value *is*, not one it holds.
    pub fn placement_of(&self, value: &Value) -> Option<Result<Placement, String>> {
        self.overlays
            .get(value.value_type().id()?)?
            .placement(value)
    }

    /// Moves handle `handle` of a value of a type with an editable overlay
    /// to (x, y) in the value's frame, and checks the result against the
    /// type's shape and invariants.
    pub fn move_handle(
        &self,
        value: &Value,
        handle: &str,
        x: f64,
        y: f64,
    ) -> Result<Value, String> {
        let ty = value.value_type();
        let Some(overlay) = ty.id().and_then(|id| self.overlays.get(id)) else {
            return Err(format!("values of `{ty}` have no overlay"));
        };
        let moved = overlay.move_handle(value, handle, x, y)?;
        self.value_check(&ty).check(&moved, &ty)?;
        Ok(moved)
    }

    /// Creates a value of type `ty` in `frame` from the points of its
    /// creation gesture ([`OverlayDefinition::with_creation`]), checked
    /// against the type and its invariants.
    pub fn create_value(
        &self,
        ty: &TypeId,
        frame: &str,
        points: &[[f64; 2]],
    ) -> Result<Value, String> {
        let Some(overlay) = self.overlays.get(ty) else {
            return Err(format!("values of `{ty}` have no overlay"));
        };
        let created = overlay.create(frame, points)?;
        let declared = Type::from(ty.clone());
        self.value_check(&declared).check(&created, &declared)?;
        Ok(created)
    }

    /// The value without what a handle stands for
    /// ([`OverlayDefinition::with_removal`]), checked like a moved one.
    pub fn remove_handle(&self, value: &Value, handle: &str) -> Result<Value, String> {
        let ty = value.value_type();
        let Some(overlay) = ty.id().and_then(|id| self.overlays.get(id)) else {
            return Err(format!("values of `{ty}` have no overlay"));
        };
        let left = overlay.remove(value, handle)?;
        self.value_check(&ty).check(&left, &ty)?;
        Ok(left)
    }

    /// The value after a mapping of its plane
    /// ([`OverlayDefinition::with_mapping`]), checked against the type it
    /// then has.
    pub fn map_shape(&self, value: &Value, map: crate::ShapeMap<'_>) -> Result<Value, String> {
        let ty = value.value_type();
        let Some(overlay) = ty.id().and_then(|id| self.overlays.get(id)) else {
            return Err(format!("values of `{ty}` have no overlay"));
        };
        let mapped = overlay.map(value, map)?;
        let ty = mapped.value_type();
        self.value_check(&ty).check(&mapped, &ty)?;
        Ok(mapped)
    }

    /// The value moved by (dx, dy) in its frame, with nothing else about it
    /// changed: by its `move` handle when its overlay has exactly one, else
    /// by mapping its plane ([`OverlayDefinition::with_mapping`]). A polygon
    /// has no point that stands for all of it, and moves as well.
    pub fn move_value(&self, value: &Value, dx: f64, dy: f64) -> Result<Value, String> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("a value can only move by a finite distance".into());
        }
        let overlays = self.overlays_of(value)?;
        let mut grips = overlays
            .iter()
            .flat_map(|overlay| &overlay.handles)
            .filter(|handle| handle.role == Some(crate::HandleRole::Move));
        if let (Some(grip), None) = (grips.next(), grips.next()) {
            return self.move_handle(value, &grip.id, grip.x + dx, grip.y + dy);
        }
        let ty = value.value_type();
        let frame = overlays.first().map_or("", |o| o.frame.as_str());
        let info = crate::MappingInfo::new(frame, frame, crate::MappingClass::Translation);
        let mapping = crate::MatrixMapping::new(info, [1.0, 0.0, dx, 0.0, 1.0, dy, 0.0, 0.0, 1.0])
            .map_err(|e| e.to_string())?;
        let moved = self.map_shape(
            value,
            crate::ShapeMap {
                mapping: &mapping,
                raster: None,
            },
        )?;
        if moved.value_type() != ty {
            return Err(format!("a `{ty}` cannot be moved as a whole"));
        }
        Ok(moved)
    }

    /// Checks the registered invariants of the value's own type (not of
    /// the values inside it).
    pub fn check_invariants(&self, value: &Value) -> Result<(), String> {
        match value.value_type().id() {
            Some(id) => check_all(self.invariants(id), value),
            None => Ok(()),
        }
    }

    /// Why `from` cannot be used as `to` when both are quantity types of
    /// different dimensions; `None` otherwise. Compilers report this as
    /// `dimension-mismatch` rather than as an ordinary type mismatch.
    pub fn dimension_conflict(&self, from: &Type, to: &Type) -> Option<String> {
        let dimension = |ty: &Type| {
            ty.id()
                .and_then(|id| self.types.get(id))
                .and_then(TypeDefinition::dimension)
        };
        let (Some(a), Some(b)) = (dimension(from), dimension(to)) else {
            return None;
        };
        (a != b).then(|| {
            format!("`{from}` is a quantity of dimension {a}, but `{to}` is of dimension {b}")
        })
    }

    /// Checks that a concrete type refers to registered definitions with
    /// the right number of arguments, and that the arguments satisfy the
    /// constraints of the parameters.
    pub fn check_type(&self, ty: &Type) -> Result<(), TypeError> {
        self.check_type_inner(ty, false)
    }

    /// Like [`Registry::check_type`], but type variables are allowed (their
    /// constraints are checked when a node is instantiated).
    pub fn check_signature_type(&self, ty: &Type) -> Result<(), TypeError> {
        self.check_type_inner(ty, true)
    }

    fn check_type_inner(&self, ty: &Type, allow_variables: bool) -> Result<(), TypeError> {
        if ty.depth() > MAX_TYPE_DEPTH {
            return Err(TypeError::TooDeep);
        }
        match ty {
            Type::Var { var } if allow_variables => Ok(()),
            Type::Var { var } => Err(TypeError::Variable(var.clone())),
            Type::Named(id) | Type::Applied { ctor: id, .. } => {
                let definition = self
                    .types
                    .get(id)
                    .ok_or_else(|| TypeError::Unknown(id.clone()))?;
                let args = ty.args();
                if definition.params.len() != args.len() {
                    return Err(TypeError::Arity {
                        ty: id.clone(),
                        expected: definition.params.len(),
                        found: args.len(),
                    });
                }
                for (param, arg) in definition.params.iter().zip(args) {
                    self.check_type_inner(arg, allow_variables)?;
                    if arg.is_concrete() {
                        let capabilities = self.capabilities(arg);
                        for capability in &param.constraints {
                            if !capabilities.has(*capability) {
                                return Err(TypeError::Constraint {
                                    ty: id.clone(),
                                    argument: arg.clone(),
                                    capability: *capability,
                                });
                            }
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// The capabilities of a type; none for unknown types and variables.
    pub fn capabilities(&self, ty: &Type) -> TypeCapabilities {
        let Some(definition) = ty.id().and_then(|id| self.types.get(id)) else {
            return TypeCapabilities::NONE;
        };
        match definition.kind {
            TypeKind::List | TypeKind::Optional => ty
                .args()
                .first()
                .map(|arg| self.capabilities(arg).structural())
                .unwrap_or(TypeCapabilities::NONE),
            _ => definition.capabilities,
        }
    }

    /// Whether a value of type `from` may be bound where `to` is expected.
    /// Implicit conversions apply between plain types only: there is no
    /// conversion inside a constructor (`List<Int>` is not a `List<Float>`).
    pub fn compatibility(&self, from: &Type, to: &Type) -> Compatibility {
        if from == to {
            return Compatibility::Identical;
        }
        if let (Type::Named(from), Type::Named(to)) = (from, to) {
            if let Some(conversion) = self.conversion(from, to) {
                if conversion.implicit {
                    return Compatibility::Implicit(conversion.clone());
                }
            }
        }
        Compatibility::Incompatible
    }

    /// Adapts `value` to `target`, applying an implicit conversion if needed.
    pub fn coerce(&self, value: Value, target: &Type) -> Result<Value, CoerceError> {
        let from = value.value_type();
        match self.compatibility(&from, target) {
            Compatibility::Identical => Ok(value),
            Compatibility::Implicit(conversion) => {
                conversion.apply(&value).map_err(|e| CoerceError::Failed {
                    from,
                    to: target.clone(),
                    message: e.message,
                })
            }
            Compatibility::Incompatible => Err(CoerceError::Incompatible {
                from,
                to: target.clone(),
            }),
        }
    }

    /// Decodes a constant against the type expected at its place.
    ///
    /// Integers are accepted where a float is expected. Nothing else is
    /// converted: a number is not a string, a string is an enum variant only
    /// if the enum declares it, and unknown or missing structure fields are
    /// errors. `null`, or an absent value, is the empty optional.
    pub fn value_from_literal(&self, literal: &Literal, ty: &Type) -> Result<Value, LiteralError> {
        let mismatch = || {
            LiteralError::new(format!(
                "expected `{ty}` but the constant is {}",
                literal.describe()
            ))
        };
        let Some(definition) = ty.id().and_then(|id| self.types.get(id)) else {
            return Err(LiteralError::new(format!("`{ty}` is not a known type")));
        };
        match (&definition.kind, literal) {
            (
                TypeKind::Scalar {
                    repr: ScalarRepr::Bool,
                },
                Literal::Bool(v),
            ) => Ok(Value::Bool(*v)),
            (
                TypeKind::Scalar {
                    repr: ScalarRepr::Int,
                },
                Literal::Int(v),
            ) => Ok(Value::Int(*v)),
            (
                TypeKind::Scalar {
                    repr: ScalarRepr::Float,
                },
                Literal::Float(v),
            ) => Ok(Value::Float(*v)),
            // i64 -> f64 rounds for magnitudes above 2^53; accepted for a
            // constant written without a fraction.
            (
                TypeKind::Scalar {
                    repr: ScalarRepr::Float,
                },
                Literal::Int(v),
            ) => Ok(Value::Float(*v as f64)),
            (
                TypeKind::Scalar {
                    repr: ScalarRepr::String,
                },
                Literal::String(v),
            ) => Ok(Value::from(v.as_str())),
            (TypeKind::Enum { variants, .. }, Literal::String(name)) => variants
                .iter()
                .find(|variant| variant.id.as_str() == name)
                .map(|variant| Value::enumeration(definition.id.clone(), variant.id.clone()))
                .ok_or_else(|| {
                    let known: Vec<&str> = variants.iter().map(|v| v.id.as_str()).collect();
                    LiteralError::new(format!(
                        "`{name}` is not a variant of `{ty}` (expected one of: {})",
                        known.join(", ")
                    ))
                }),
            (TypeKind::List, Literal::List(items)) => {
                let element = ty.args().first().ok_or_else(mismatch)?;
                let mut values = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    values.push(
                        self.value_from_literal(item, element)
                            .map_err(|e| e.inside(&format!("[{index}]")))?,
                    );
                }
                Value::list(element.clone(), values).map_err(|e| LiteralError::new(e.to_string()))
            }
            (TypeKind::Optional, literal) => {
                let inner = ty.args().first().ok_or_else(mismatch)?;
                match literal {
                    Literal::Null => Ok(Value::none(inner.clone())),
                    present => self.value_from_literal(present, inner).map(Value::some),
                }
            }
            (TypeKind::Struct { fields }, Literal::Map(map)) => {
                for key in map.keys() {
                    if !fields.iter().any(|field| field.id.as_str() == key) {
                        return Err(LiteralError::new(format!("`{ty}` has no field `{key}`")));
                    }
                }
                let mut values = Vec::with_capacity(fields.len());
                for field in fields {
                    let value = match map.get(field.id.as_str()).or(field.default.as_ref()) {
                        Some(literal) => self.value_from_literal(literal, &field.ty),
                        None => self.default_value(&field.ty).ok_or_else(|| {
                            LiteralError::new("the field is required and has no default")
                        }),
                    }
                    .map_err(|e| e.inside(field.id.as_str()))?;
                    values.push((field.id.clone(), value));
                }
                let value = Value::structure(definition.id.clone(), values);
                check_all(self.invariants(&definition.id), &value).map_err(LiteralError::new)?;
                Ok(value)
            }
            (
                TypeKind::Quantity {
                    units, base_unit, ..
                },
                Literal::Map(map),
            ) => {
                for key in map.keys() {
                    if key != "value" && key != "unit" {
                        return Err(LiteralError::new(format!(
                            "a quantity constant has the fields `value` and `unit`, not `{key}`"
                        )));
                    }
                }
                let magnitude = match map.get("value") {
                    Some(Literal::Float(v)) => *v,
                    Some(Literal::Int(v)) => *v as f64,
                    Some(other) => {
                        return Err(LiteralError::new(format!(
                            "the value must be a number, not {}",
                            other.describe()
                        ))
                        .inside("value"));
                    }
                    None => return Err(LiteralError::new("the value is missing").inside("value")),
                };
                if !magnitude.is_finite() {
                    return Err(LiteralError::new("the value must be finite").inside("value"));
                }
                let known = || {
                    units
                        .iter()
                        .map(|unit| unit.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let unit = match map.get("unit") {
                    Some(Literal::String(id)) => units
                        .iter()
                        .find(|unit| unit.id.as_str() == id)
                        .ok_or_else(|| {
                        LiteralError::new(format!(
                            "`{id}` is not a unit of `{ty}` (expected one of: {})",
                            known()
                        ))
                        .inside("unit")
                    })?,
                    Some(other) => {
                        return Err(LiteralError::new(format!(
                            "the unit must be a string, not {}",
                            other.describe()
                        ))
                        .inside("unit"));
                    }
                    None => {
                        return Err(LiteralError::new(format!(
                            "the unit is missing; write it explicitly, e.g. `\"{base_unit}\"` \
                             (one of: {})",
                            known()
                        ))
                        .inside("unit"));
                    }
                };
                Ok(Value::quantity(definition.id.clone(), magnitude, unit))
            }
            (TypeKind::Quantity { base_unit, .. }, Literal::Int(_) | Literal::Float(_)) => {
                Err(LiteralError::new(format!(
                    "`{ty}` is a quantity: write the unit with the number, e.g. \
                     {{\"value\": {}, \"unit\": \"{base_unit}\"}}",
                    match literal {
                        Literal::Int(v) => v.to_string(),
                        Literal::Float(v) => v.to_string(),
                        _ => String::new(),
                    }
                )))
            }
            (TypeKind::Opaque, _) => Err(LiteralError::new(format!(
                "`{ty}` values cannot be written as constants"
            ))),
            _ => Err(mismatch()),
        }
    }

    /// The value a place of optional type has when nothing is supplied.
    pub fn default_value(&self, ty: &Type) -> Option<Value> {
        ty.argument_of(&core_types::OPTIONAL)
            .map(|inner| Value::none(inner.clone()))
    }

    /// The constant that decodes to `value`; `None` if the value contains
    /// anything without a constant representation (images, opaque values).
    pub fn literal_from_value(&self, value: &Value) -> Option<Literal> {
        Some(match value {
            Value::Bool(v) => Literal::Bool(*v),
            Value::Int(v) => Literal::Int(*v),
            Value::Float(v) => Literal::Float(*v),
            Value::String(v) => Literal::String(v.to_string()),
            Value::Enum(value) => Literal::String(value.variant().to_string()),
            Value::List(list) => Literal::List(
                list.items()
                    .iter()
                    .map(|item| self.literal_from_value(item))
                    .collect::<Option<Vec<_>>>()?,
            ),
            Value::Optional(optional) => match optional.value() {
                Some(inner) => self.literal_from_value(inner)?,
                None => Literal::Null,
            },
            Value::Struct(value) => Literal::Map(
                value
                    .fields()
                    .iter()
                    .map(|(id, field)| Some((id.to_string(), self.literal_from_value(field)?)))
                    .collect::<Option<_>>()?,
            ),
            Value::Quantity(value) => Literal::Map(BTreeMap::from([
                ("value".to_owned(), Literal::Float(value.magnitude())),
                (
                    "unit".to_owned(),
                    Literal::String(value.unit_id().to_string()),
                ),
            ])),
            Value::Image(_) | Value::Tensor(_) | Value::Custom(_) => return None,
        })
    }

    /// Compiles the check that a runtime value is a well-formed value of the
    /// concrete, registered type `ty`.
    pub fn value_check(&self, ty: &Type) -> ValueCheck {
        let Some(definition) = ty.id().and_then(|id| self.types.get(id)) else {
            return ValueCheck::TypeOnly;
        };
        match &definition.kind {
            TypeKind::Scalar { .. } | TypeKind::Opaque => ValueCheck::TypeOnly,
            TypeKind::Enum { variants, .. } => {
                ValueCheck::Enum(variants.iter().map(|v| v.id.clone()).collect())
            }
            TypeKind::Struct { fields } => {
                let shape = ValueCheck::Struct(
                    fields
                        .iter()
                        .map(|field| {
                            (
                                field.id.clone(),
                                field.ty.clone(),
                                self.value_check(&field.ty),
                            )
                        })
                        .collect(),
                );
                match self.invariants.get(&definition.id) {
                    Some(invariants) => {
                        ValueCheck::Invariants(Box::new(shape), Arc::clone(invariants))
                    }
                    None => shape,
                }
            }
            TypeKind::Quantity { units, .. } => ValueCheck::Quantity(Arc::from(units.as_slice())),
            TypeKind::List | TypeKind::Optional => {
                let inner = ty
                    .args()
                    .first()
                    .map(|arg| self.value_check(arg))
                    .unwrap_or(ValueCheck::TypeOnly);
                match (inner, &definition.kind) {
                    // Lists and optionals verify their element type on
                    // construction, so nothing deeper needs checking.
                    (ValueCheck::TypeOnly, _) => ValueCheck::TypeOnly,
                    (inner, TypeKind::List) => ValueCheck::List(Box::new(inner), self.rules),
                    (inner, _) => ValueCheck::Optional(Box::new(inner)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;
    use crate::id::{PortId, TypeVarId};
    use crate::node::{InputDefinition, OutputDefinition, stateless};
    use crate::types::{EnumVariant, FieldDefinition, TypeParameter};
    use crate::value::Literal;

    struct TestExtension {
        sdk: Version,
        definition: NodeDefinition,
    }

    impl Extension for TestExtension {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.ext"),
                name: "Test".into(),
                version: Version::new(1, 0, 0),
                sdk_version: self.sdk,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            registrar.register_type(TypeDefinition::new(
                TypeId::from_static("test.thing"),
                "Thing",
                "",
            ));
            registrar.register_node(self.definition.clone(), stateless(|_| Ok(())));
            Ok(())
        }
    }

    fn node(input_type: impl Into<Type>, default: Option<Literal>) -> NodeDefinition {
        let mut input = InputDefinition::new(PortId::from_static("in"), "In", input_type);
        input.default = default;
        NodeDefinition::new(NodeTypeId::from_static("test.node"), "Node")
            .with_input(input)
            .with_output(OutputDefinition::new(
                PortId::from_static("out"),
                "Out",
                TypeId::from_static("test.thing"),
            ))
    }

    fn ext(definition: NodeDefinition) -> TestExtension {
        TestExtension {
            sdk: SDK_VERSION,
            definition,
        }
    }

    #[test]
    fn loads_extension_and_records_origin() {
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&ext(node(core_types::FLOAT, Some(Literal::Int(1)))))
            .unwrap();
        let registered = registry
            .node(&NodeTypeId::from_static("test.node"))
            .unwrap();
        assert_eq!(registered.extension.as_str(), "test.ext");
        assert!(
            registry
                .type_def(&TypeId::from_static("test.thing"))
                .is_some()
        );
    }

    #[test]
    fn failed_load_leaves_registry_unchanged() {
        let mut registry = Registry::with_core().unwrap();
        let error = registry
            .load(&ext(node(TypeId::from_static("missing.type"), None)))
            .unwrap_err();
        assert!(matches!(error, RegistryError::UnknownType { .. }));
        // The type registered earlier in the same extension must not leak.
        assert!(
            registry
                .type_def(&TypeId::from_static("test.thing"))
                .is_none()
        );
        assert_eq!(registry.extensions().count(), 1);
    }

    #[test]
    fn a_conditional_input_names_another_input_and_values_it_can_hold() {
        let with = |applies: InputDefinition| {
            let mut registry = Registry::with_core().unwrap();
            registry.load(&ext(
                node(core_types::BOOL, Some(Literal::Bool(false))).with_input(applies)
            ))
        };
        let setting =
            || InputDefinition::new(PortId::from_static("level"), "Level", core_types::FLOAT);
        assert!(
            with(setting().applies_when(PortId::from_static("in"), vec![Literal::Bool(true)]))
                .is_ok()
        );
        for wrong in [
            setting().applies_when(PortId::from_static("nowhere"), vec![Literal::Bool(true)]),
            setting().applies_when(PortId::from_static("level"), vec![Literal::Float(1.0)]),
            setting().applies_when(PortId::from_static("in"), vec![]),
            setting().applies_when(
                PortId::from_static("in"),
                vec![Literal::String("yes".into())],
            ),
        ] {
            assert!(matches!(
                with(wrong).unwrap_err(),
                RegistryError::InvalidNode { .. }
            ));
        }
    }

    #[test]
    fn rejects_defaults_of_the_wrong_type() {
        let mut registry = Registry::with_core().unwrap();
        let error = registry
            .load(&ext(node(core_types::BOOL, Some(Literal::Int(1)))))
            .unwrap_err();
        assert!(matches!(error, RegistryError::InvalidNode { .. }));
    }

    #[test]
    fn rejects_duplicates_and_incompatible_sdk() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ext(node(core_types::INT, None))).unwrap();
        assert_eq!(
            registry
                .load(&ext(node(core_types::INT, None)))
                .unwrap_err(),
            RegistryError::DuplicateExtension(ExtensionId::from_static("test.ext"))
        );

        let mut registry = Registry::with_core().unwrap();
        let future = TestExtension {
            sdk: Version::new(SDK_VERSION.major, SDK_VERSION.minor + 1, 0),
            definition: node(core_types::INT, None),
        };
        assert!(matches!(
            registry.load(&future).unwrap_err(),
            RegistryError::IncompatibleSdk { .. }
        ));
    }

    #[test]
    fn int_coerces_to_float_but_not_the_reverse() {
        let registry = Registry::with_core().unwrap();
        let coerced = registry
            .coerce(Value::Int(3), &core_types::FLOAT.into())
            .unwrap();
        assert!(matches!(coerced, Value::Float(v) if v == 3.0));
        assert!(
            registry
                .coerce(Value::Float(3.0), &core_types::INT.into())
                .is_err()
        );
    }

    struct TypesExtension(Vec<TypeDefinition>);

    impl Extension for TypesExtension {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.types"),
                name: "Types".into(),
                version: Version::new(1, 0, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            for definition in &self.0 {
                registrar.register_type(definition.clone());
            }
            Ok(())
        }
    }

    fn polarity() -> TypeDefinition {
        TypeDefinition::enumeration(
            TypeId::from_static("test.polarity"),
            "Polarity",
            "",
            vec![
                EnumVariant::new(VariantId::from_static("any"), "Any"),
                EnumVariant::new(VariantId::from_static("dark_to_light"), "Dark to Light"),
            ],
        )
    }

    fn limit() -> TypeDefinition {
        TypeDefinition::structure(
            TypeId::from_static("test.limit"),
            "Limit",
            "",
            vec![
                FieldDefinition::new(FieldId::from_static("name"), "Name", core_types::STRING),
                FieldDefinition::new(FieldId::from_static("upper"), "Upper", core_types::FLOAT)
                    .with_default(Literal::Float(1.0)),
                FieldDefinition::new(
                    FieldId::from_static("lower"),
                    "Lower",
                    Type::optional(core_types::FLOAT.into()),
                ),
                FieldDefinition::new(
                    FieldId::from_static("polarity"),
                    "Polarity",
                    TypeId::from_static("test.polarity"),
                )
                .with_default(Literal::String("any".into())),
            ],
        )
    }

    fn with_types(types: Vec<TypeDefinition>) -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&TypesExtension(types)).unwrap();
        registry
    }

    fn literal(json: &str) -> Literal {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn enums_are_registered_with_derived_capabilities() {
        let registry = with_types(vec![polarity()]);
        let ty = Type::from(TypeId::from_static("test.polarity"));
        let capabilities = registry.capabilities(&ty);
        assert!(capabilities.equatable && capabilities.hashable && capabilities.serializable);
        assert!(!capabilities.comparable && !capabilities.numeric);
        let value = registry
            .value_from_literal(&Literal::String("dark_to_light".into()), &ty)
            .unwrap();
        assert_eq!(value.as_enum().unwrap().variant().as_str(), "dark_to_light");
        assert_eq!(
            registry.literal_from_value(&value),
            Some(Literal::String("dark_to_light".into()))
        );
    }

    #[test]
    fn unknown_enum_variants_and_wrong_shapes_are_rejected() {
        let registry = with_types(vec![polarity()]);
        let ty = Type::from(TypeId::from_static("test.polarity"));
        let error = registry
            .value_from_literal(&Literal::String("sideways".into()), &ty)
            .unwrap_err();
        assert!(error.message.contains("any, dark_to_light"), "{error}");
        assert!(registry.value_from_literal(&Literal::Int(0), &ty).is_err());
        // A string is not an enum variant where a string is expected, and
        // the other way round.
        assert!(
            registry
                .value_from_literal(&Literal::String("any".into()), &core_types::INT.into())
                .is_err()
        );
    }

    #[test]
    fn invalid_enum_definitions_are_rejected() {
        let mut registry = Registry::with_core().unwrap();
        let empty = TypeDefinition::enumeration(TypeId::from_static("test.e"), "E", "", vec![]);
        assert!(matches!(
            registry.load(&TypesExtension(vec![empty])).unwrap_err(),
            RegistryError::InvalidType { .. }
        ));
        let duplicate = TypeDefinition::enumeration(
            TypeId::from_static("test.e"),
            "E",
            "",
            vec![
                EnumVariant::new(VariantId::from_static("a"), "A"),
                EnumVariant::new(VariantId::from_static("a"), "Also A"),
            ],
        );
        assert!(registry.load(&TypesExtension(vec![duplicate])).is_err());
        let bad_default = polarity().with_default_variant(VariantId::from_static("missing"));
        assert!(registry.load(&TypesExtension(vec![bad_default])).is_err());
    }

    #[test]
    fn the_core_value_shapes_are_reserved() {
        let mut registry = Registry::with_core().unwrap();
        let fake = TypeDefinition::new(TypeId::from_static("test.list"), "My List", "")
            .with_kind(TypeKind::List)
            .with_param(TypeParameter::new(TypeVarId::from_static("t"), "T"));
        assert!(matches!(
            registry.load(&TypesExtension(vec![fake])).unwrap_err(),
            RegistryError::InvalidType { .. }
        ));
    }

    #[test]
    fn type_expressions_are_checked_for_existence_and_arity() {
        let registry = Registry::with_core().unwrap();
        let nested = Type::list(Type::optional(Type::list(core_types::INT.into())));
        assert_eq!(registry.check_type(&nested), Ok(()));
        assert!(matches!(
            registry.check_type(&Type::from(core_types::LIST)),
            Err(TypeError::Arity {
                expected: 1,
                found: 0,
                ..
            })
        ));
        assert!(matches!(
            registry.check_type(&Type::apply(core_types::INT, vec![core_types::INT.into()])),
            Err(TypeError::Arity {
                expected: 0,
                found: 1,
                ..
            })
        ));
        assert!(matches!(
            registry.check_type(&Type::list(TypeId::from_static("missing.type").into())),
            Err(TypeError::Unknown(_))
        ));
        let var = Type::list(Type::var(TypeVarId::from_static("t")));
        assert!(matches!(
            registry.check_type(&var),
            Err(TypeError::Variable(_))
        ));
        assert_eq!(registry.check_signature_type(&var), Ok(()));
        let mut deep = Type::from(core_types::INT);
        for _ in 0..MAX_TYPE_DEPTH {
            deep = Type::list(deep);
        }
        assert_eq!(registry.check_type(&deep), Err(TypeError::TooDeep));
    }

    #[test]
    fn capabilities_follow_the_structure_of_a_type() {
        let registry = with_types(vec![polarity(), limit()]);
        let floats = Type::list(core_types::FLOAT.into());
        let caps = registry.capabilities(&floats);
        assert!(caps.equatable && caps.serializable);
        assert!(!caps.comparable && !caps.numeric && !caps.hashable);
        let images = Type::optional(Type::list(core_types::IMAGE.into()));
        assert_eq!(registry.capabilities(&images), TypeCapabilities::NONE);
        // The structure has a float field, so it is not hashable.
        let limit = registry.capabilities(&TypeId::from_static("test.limit").into());
        assert!(limit.equatable && limit.serializable && !limit.hashable);
    }

    #[test]
    fn nested_constants_decode_against_the_expected_type() {
        let registry = with_types(vec![polarity(), limit()]);
        let ty = Type::list(Type::optional(core_types::FLOAT.into()));
        let value = registry
            .value_from_literal(&literal("[1, null, 2.5]"), &ty)
            .unwrap();
        assert!(value.has_type(&ty));
        let items = value.as_list().unwrap().items();
        assert!(matches!(
            items[0].as_optional().unwrap().value(),
            Some(Value::Float(v)) if *v == 1.0
        ));
        assert!(items[1].as_optional().unwrap().value().is_none());
        assert_eq!(
            registry.literal_from_value(&value),
            Some(literal("[1.0, null, 2.5]"))
        );

        let error = registry
            .value_from_literal(&literal(r#"[1, "two"]"#), &ty)
            .unwrap_err();
        assert_eq!(error.path, "[1]");
        assert!(
            registry
                .value_from_literal(&literal("[1.5]"), &Type::list(core_types::INT.into()))
                .is_err(),
            "a float constant must not be truncated to an integer"
        );
    }

    #[test]
    fn structures_fill_defaults_and_reject_unknown_or_missing_fields() {
        let registry = with_types(vec![polarity(), limit()]);
        let ty = Type::from(TypeId::from_static("test.limit"));
        let value = registry
            .value_from_literal(&literal(r#"{"name": "width"}"#), &ty)
            .unwrap();
        let fields = value.as_struct().unwrap();
        assert!(matches!(fields.field("upper"), Some(Value::Float(v)) if *v == 1.0));
        assert!(
            fields
                .field("lower")
                .and_then(Value::as_optional)
                .is_some_and(|lower| lower.value().is_none())
        );
        assert_eq!(
            fields
                .field("polarity")
                .unwrap()
                .as_enum()
                .unwrap()
                .variant()
                .as_str(),
            "any"
        );
        assert_eq!(registry.value_check(&ty).check(&value, &ty), Ok(()));

        let missing = registry
            .value_from_literal(&literal("{}"), &ty)
            .unwrap_err();
        assert_eq!(missing.path, "name");
        let unknown = registry
            .value_from_literal(&literal(r#"{"name": "a", "extra": 1}"#), &ty)
            .unwrap_err();
        assert!(unknown.message.contains("no field `extra`"));
        let nested = registry
            .value_from_literal(
                &literal(r#"[{"name": "a", "polarity": "nope"}]"#),
                &Type::list(ty),
            )
            .unwrap_err();
        assert_eq!(nested.path, "[0].polarity");
    }

    #[test]
    fn structure_definitions_are_validated() {
        let mut registry = Registry::with_core().unwrap();
        let unknown_field_type = TypeDefinition::structure(
            TypeId::from_static("test.s"),
            "S",
            "",
            vec![FieldDefinition::new(
                FieldId::from_static("a"),
                "A",
                TypeId::from_static("test.s"),
            )],
        );
        // Also covers self-reference: the type is not registered yet.
        assert!(
            registry
                .load(&TypesExtension(vec![unknown_field_type]))
                .is_err()
        );
        let bad_default = TypeDefinition::structure(
            TypeId::from_static("test.s"),
            "S",
            "",
            vec![
                FieldDefinition::new(FieldId::from_static("a"), "A", core_types::INT)
                    .with_default(Literal::String("x".into())),
            ],
        );
        assert!(registry.load(&TypesExtension(vec![bad_default])).is_err());
    }

    #[test]
    fn value_checks_catch_malformed_values_from_extensions() {
        let registry = with_types(vec![polarity(), limit()]);
        let polarity_id = TypeId::from_static("test.polarity");
        let ty = Type::from(polarity_id.clone());
        let check = registry.value_check(&ty);
        let bogus = Value::enumeration(polarity_id.clone(), VariantId::from_static("bogus"));
        assert!(
            check
                .check(&bogus, &ty)
                .unwrap_err()
                .contains("not a variant")
        );
        assert!(check.check(&Value::Int(1), &ty).is_err());

        let limit_id = TypeId::from_static("test.limit");
        let limit_ty = Type::from(limit_id.clone());
        let short = Value::structure(
            limit_id.clone(),
            vec![(FieldId::from_static("name"), Value::from("a"))],
        );
        assert!(
            registry
                .value_check(&limit_ty)
                .check(&short, &limit_ty)
                .is_err()
        );

        // A list of enums is checked element by element; a list of floats
        // needs no deeper check than its type tag.
        let list_ty = Type::list(ty.clone());
        let list = Value::list(ty, vec![bogus]).unwrap();
        let error = registry
            .value_check(&list_ty)
            .check(&list, &list_ty)
            .unwrap_err();
        assert!(error.starts_with("element 0"), "{error}");
        assert!(matches!(
            registry.value_check(&Type::list(core_types::FLOAT.into())),
            ValueCheck::TypeOnly
        ));
    }

    #[test]
    fn generic_node_signatures_must_declare_their_type_parameters() {
        let t = TypeVarId::from_static("t");
        let generic = |declare: bool| {
            let mut definition = NodeDefinition::new(NodeTypeId::from_static("test.node"), "Node")
                .with_input(InputDefinition::new(
                    PortId::from_static("in"),
                    "In",
                    Type::list(Type::var(t.clone())),
                ))
                .with_output(OutputDefinition::new(
                    PortId::from_static("out"),
                    "Out",
                    Type::var(t.clone()),
                ));
            if declare {
                definition = definition.with_type_param(TypeParameter::new(t.clone(), "T"));
            }
            definition
        };
        let mut registry = Registry::with_core().unwrap();
        assert!(matches!(
            registry.load(&ext(generic(false))).unwrap_err(),
            RegistryError::InvalidNode { .. }
        ));
        registry.load(&ext(generic(true))).unwrap();
    }

    /// An extension declaring capabilities, with the node types it
    /// registers itself.
    struct CapabilityExtension {
        registered: Vec<&'static str>,
        capabilities: Vec<ExtensionCapability>,
    }

    impl Extension for CapabilityExtension {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.backend"),
                name: "Backend".into(),
                version: Version::new(1, 0, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            for id in &self.registered {
                registrar.register_node(
                    NodeDefinition::new(NodeTypeId::new(*id).unwrap(), "N"),
                    stateless(|_| Ok(())),
                );
            }
            for capability in &self.capabilities {
                registrar.declare_capability(capability.clone());
            }
            Ok(())
        }
    }

    fn ids(ids: &[&str]) -> Vec<NodeTypeId> {
        ids.iter().map(|id| NodeTypeId::new(*id).unwrap()).collect()
    }

    #[test]
    fn an_unavailable_capability_names_the_node_types_it_would_bring() {
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&CapabilityExtension {
                registered: vec!["test.always"],
                capabilities: vec![
                    ExtensionCapability::unavailable("native-lib", "Native", "built without it")
                        .with_node_types(ids(&["test.native.a", "test.native.b"])),
                ],
            })
            .unwrap();
        let missing = registry
            .unavailable_node(&NodeTypeId::new("test.native.b").unwrap())
            .unwrap();
        assert_eq!(missing.extension.as_str(), "test.backend");
        assert_eq!(missing.capability.id, "native-lib");
        assert!(!missing.capability.available);
        assert!(
            registry
                .unavailable_node(&NodeTypeId::new("test.always").unwrap())
                .is_none()
        );
        assert_eq!(
            registry
                .extension_of_node(&NodeTypeId::new("test.always").unwrap())
                .unwrap()
                .id
                .as_str(),
            "test.backend"
        );
        assert_eq!(registry.declared_capabilities().count(), 1);
    }

    #[test]
    fn capabilities_must_agree_with_what_is_registered() {
        let refused = |registered: Vec<&'static str>, capability: ExtensionCapability| {
            let mut registry = Registry::with_core().unwrap();
            let error = registry
                .load(&CapabilityExtension {
                    registered,
                    capabilities: vec![capability],
                })
                .unwrap_err();
            assert!(
                matches!(error, RegistryError::InvalidCapability { .. }),
                "{error}"
            );
            assert_eq!(registry.extensions().count(), 1, "nothing was loaded");
        };
        // Available, but its node type is not registered.
        refused(
            vec![],
            ExtensionCapability::available("lib", "Lib", "1.0").with_node_types(ids(&["test.x"])),
        );
        // Unavailable, but its node type is registered.
        refused(
            vec!["test.x"],
            ExtensionCapability::unavailable("lib", "Lib", "no").with_node_types(ids(&["test.x"])),
        );
        // Not kebab-case.
        refused(vec![], ExtensionCapability::unavailable("Lib", "Lib", "no"));
        let available =
            ExtensionCapability::available("lib", "Lib", "1.0").with_node_types(ids(&["test.x"]));
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&CapabilityExtension {
                registered: vec!["test.x"],
                capabilities: vec![available.clone()],
            })
            .unwrap();
        assert_eq!(
            registry.capabilities_of(&ExtensionId::from_static("test.backend")),
            &[available]
        );
    }
}
