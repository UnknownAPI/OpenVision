//! Extension registration.
//!
//! Everything the engine can execute — including the built-in core types — is
//! contributed by an [`Extension`] through a [`Registrar`]. The [`Registry`]
//! validates a whole extension before committing any of it, so a failed load
//! leaves the registry unchanged.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use serde::Serialize;

use crate::core_types::CoreExtension;
use crate::id::{ExtensionId, NodeTypeId, TypeId};
use crate::node::{NodeDefinition, NodeError, NodeFactory};
use crate::value::Value;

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
pub const SDK_VERSION: Version = Version::new(0, 1, 0);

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

/// A unit of functionality that registers types, conversions and nodes.
pub trait Extension {
    fn manifest(&self) -> ExtensionManifest;
    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError>;
}

/// Static description of a data type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TypeDefinition {
    pub id: TypeId,
    pub display_name: String,
    pub description: String,
}

impl TypeDefinition {
    pub fn new(
        id: TypeId,
        display_name: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: description.into(),
        }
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
}

impl Registrar {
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

    pub fn register_node(&mut self, definition: NodeDefinition, factory: Arc<dyn NodeFactory>) {
        self.nodes.push((definition, factory));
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
    Incompatible { from: TypeId, to: TypeId },
    #[error("converting `{from}` to `{to}` failed: {message}")]
    Failed {
        from: TypeId,
        to: TypeId,
        message: String,
    },
}

/// A node definition together with its implementation and origin.
#[derive(Clone)]
pub struct RegisteredNode {
    pub definition: NodeDefinition,
    pub factory: Arc<dyn NodeFactory>,
    pub extension: ExtensionId,
}

/// The set of loaded extensions and everything they registered.
#[derive(Clone, Default)]
pub struct Registry {
    extensions: BTreeMap<ExtensionId, ExtensionManifest>,
    types: BTreeMap<TypeId, TypeDefinition>,
    conversions: BTreeMap<(TypeId, TypeId), Conversion>,
    nodes: BTreeMap<NodeTypeId, RegisteredNode>,
}

impl Registry {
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

        let mut registrar = Registrar::default();
        extension.register(&mut registrar)?;

        // Stage into a copy so a late failure cannot leave partial state.
        let mut staged = self.clone();
        for definition in registrar.types {
            if staged.types.contains_key(&definition.id) {
                return Err(RegistryError::DuplicateType(definition.id));
            }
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

    fn validate_node(&self, definition: &NodeDefinition) -> Result<(), RegistryError> {
        let invalid = |reason: String| RegistryError::InvalidNode {
            node: definition.id.clone(),
            reason,
        };
        let mut seen = BTreeSet::new();
        for input in &definition.inputs {
            if !seen.insert(&input.id) {
                return Err(invalid(format!("duplicate input port `{}`", input.id)));
            }
            self.require_type(&input.ty, || {
                format!("input `{}` of node `{}`", input.id, definition.id)
            })?;
            if let Some(default) = &input.default {
                self.coerce(Value::from(default.clone()), &input.ty)
                    .map_err(|e| invalid(format!("default of input `{}`: {e}", input.id)))?;
            }
        }
        seen.clear();
        for output in &definition.outputs {
            if !seen.insert(&output.id) {
                return Err(invalid(format!("duplicate output port `{}`", output.id)));
            }
            self.require_type(&output.ty, || {
                format!("output `{}` of node `{}`", output.id, definition.id)
            })?;
        }
        Ok(())
    }

    pub fn extensions(&self) -> impl Iterator<Item = &ExtensionManifest> {
        self.extensions.values()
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

    /// Looks up a conversion, implicit or explicit.
    pub fn conversion(&self, from: &TypeId, to: &TypeId) -> Option<&Conversion> {
        self.conversions.get(&(from.clone(), to.clone()))
    }

    /// Whether a value of type `from` may be bound where `to` is expected.
    pub fn compatibility(&self, from: &TypeId, to: &TypeId) -> Compatibility {
        if from == to {
            return Compatibility::Identical;
        }
        match self.conversion(from, to) {
            Some(conversion) if conversion.implicit => Compatibility::Implicit(conversion.clone()),
            _ => Compatibility::Incompatible,
        }
    }

    /// Adapts `value` to `target`, applying an implicit conversion if needed.
    pub fn coerce(&self, value: Value, target: &TypeId) -> Result<Value, CoerceError> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;
    use crate::id::PortId;
    use crate::node::{InputDefinition, OutputDefinition, stateless};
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

    fn node(input_type: TypeId, default: Option<Literal>) -> NodeDefinition {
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
        let coerced = registry.coerce(Value::Int(3), &core_types::FLOAT).unwrap();
        assert!(matches!(coerced, Value::Float(v) if v == 3.0));
        assert!(
            registry
                .coerce(Value::Float(3.0), &core_types::INT)
                .is_err()
        );
    }
}
