//! Type expressions and type definitions.
//!
//! A [`TypeDefinition`] is the stable, registered description of a type or
//! type constructor. A [`Type`] is a serializable *reference*: a definition
//! applied to arguments, or a type variable of a generic signature. See
//! ADR 0013.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::id::{FieldId, TypeId, TypeVarId, VariantId};
use crate::value::Literal;

/// Maximum nesting depth of a type expression.
pub const MAX_TYPE_DEPTH: usize = 16;

/// A type expression.
///
/// JSON: a plain type is its identifier (`"core.float"`), an applied
/// constructor is `{"type": "core.list", "args": ["core.float"]}` and a
/// variable is `{"var": "t"}`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(untagged)]
pub enum Type {
    /// A registered type without arguments.
    Named(TypeId),
    /// A registered type constructor applied to at least one argument.
    /// Build with [`Type::apply`], which keeps the representation canonical.
    Applied {
        #[serde(rename = "type")]
        ctor: TypeId,
        args: Vec<Type>,
    },
    /// A type variable; valid in generic signatures only.
    Var { var: TypeVarId },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TypeRepr {
    Named(TypeId),
    Applied {
        #[serde(rename = "type")]
        ctor: TypeId,
        #[serde(default)]
        args: Vec<TypeRepr>,
    },
    Var {
        var: TypeVarId,
    },
}

impl From<TypeRepr> for Type {
    fn from(repr: TypeRepr) -> Self {
        match repr {
            TypeRepr::Named(id) => Type::Named(id),
            TypeRepr::Applied { ctor, args } => {
                Type::apply(ctor, args.into_iter().map(Type::from).collect())
            }
            TypeRepr::Var { var } => Type::Var { var },
        }
    }
}

impl<'de> Deserialize<'de> for Type {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        TypeRepr::deserialize(deserializer).map(Type::from)
    }
}

impl Type {
    /// A constructor applied to arguments; with no arguments, the plain type.
    pub fn apply(ctor: TypeId, args: Vec<Type>) -> Self {
        if args.is_empty() {
            Type::Named(ctor)
        } else {
            Type::Applied { ctor, args }
        }
    }

    pub fn var(var: TypeVarId) -> Self {
        Type::Var { var }
    }

    /// `core.list<element>`.
    pub fn list(element: Type) -> Self {
        Type::apply(crate::core_types::LIST, vec![element])
    }

    /// `core.optional<inner>`.
    pub fn optional(inner: Type) -> Self {
        Type::apply(crate::core_types::OPTIONAL, vec![inner])
    }

    /// The definition this type refers to; `None` for a variable.
    pub fn id(&self) -> Option<&TypeId> {
        match self {
            Type::Named(id) | Type::Applied { ctor: id, .. } => Some(id),
            Type::Var { .. } => None,
        }
    }

    pub fn args(&self) -> &[Type] {
        match self {
            Type::Applied { args, .. } => args,
            _ => &[],
        }
    }

    /// Whether this is the plain type `id`.
    pub fn is(&self, id: &TypeId) -> bool {
        matches!(self, Type::Named(own) if own == id)
    }

    /// The single argument if this is an application of `ctor`.
    pub fn argument_of(&self, ctor: &TypeId) -> Option<&Type> {
        match self {
            Type::Applied { ctor: own, args } if own == ctor && args.len() == 1 => args.first(),
            _ => None,
        }
    }

    /// Whether the type contains no variables.
    pub fn is_concrete(&self) -> bool {
        match self {
            Type::Named(_) => true,
            Type::Applied { args, .. } => args.iter().all(Type::is_concrete),
            Type::Var { .. } => false,
        }
    }

    pub fn depth(&self) -> usize {
        1 + self.args().iter().map(Type::depth).max().unwrap_or(0)
    }

    /// Collects the variables that occur in the type, in order of appearance.
    pub fn variables<'a>(&'a self, into: &mut Vec<&'a TypeVarId>) {
        match self {
            Type::Named(_) => {}
            Type::Applied { args, .. } => args.iter().for_each(|arg| arg.variables(into)),
            Type::Var { var } => {
                if !into.contains(&var) {
                    into.push(var);
                }
            }
        }
    }

    /// Replaces variables with their bindings; unbound variables remain.
    pub fn substitute(&self, bindings: &BTreeMap<TypeVarId, Type>) -> Type {
        match self {
            Type::Named(_) => self.clone(),
            Type::Applied { ctor, args } => Type::Applied {
                ctor: ctor.clone(),
                args: args.iter().map(|arg| arg.substitute(bindings)).collect(),
            },
            Type::Var { var } => bindings.get(var).cloned().unwrap_or_else(|| self.clone()),
        }
    }
}

impl From<TypeId> for Type {
    fn from(id: TypeId) -> Self {
        Type::Named(id)
    }
}

impl PartialEq<TypeId> for Type {
    fn eq(&self, other: &TypeId) -> bool {
        self.is(other)
    }
}

/// For messages only; the canonical representation is the structure.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Named(id) => write!(f, "{id}"),
            Type::Applied { ctor, args } => {
                write!(f, "{ctor}<")?;
                for (index, arg) in args.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                f.write_str(">")
            }
            Type::Var { var } => write!(f, "{var}"),
        }
    }
}

/// An operation a type supports. Generic signatures constrain their type
/// variables with these; the runtime guarantees them for every value of a
/// type that declares them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// `==` is defined ([`crate::Value::try_eq`]).
    Equatable,
    /// A total order is defined ([`crate::Value::try_cmp`]).
    Comparable,
    /// Arithmetic is defined (`core.int`, `core.float`).
    Numeric,
    /// Usable as a key ([`crate::Value::try_eq`] is reflexive and stable).
    Hashable,
    /// Values can be written into a workflow file as a constant.
    Serializable,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Capability::Equatable => "equatable",
            Capability::Comparable => "comparable",
            Capability::Numeric => "numeric",
            Capability::Hashable => "hashable",
            Capability::Serializable => "serializable",
        })
    }
}

/// The capabilities of one type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TypeCapabilities {
    pub equatable: bool,
    pub comparable: bool,
    pub numeric: bool,
    pub hashable: bool,
    pub serializable: bool,
}

impl TypeCapabilities {
    pub const NONE: TypeCapabilities = TypeCapabilities {
        equatable: false,
        comparable: false,
        numeric: false,
        hashable: false,
        serializable: false,
    };

    pub fn has(&self, capability: Capability) -> bool {
        match capability {
            Capability::Equatable => self.equatable,
            Capability::Comparable => self.comparable,
            Capability::Numeric => self.numeric,
            Capability::Hashable => self.hashable,
            Capability::Serializable => self.serializable,
        }
    }

    /// What a container keeps of its element's capabilities.
    pub(crate) fn structural(self) -> Self {
        TypeCapabilities {
            comparable: false,
            numeric: false,
            ..self
        }
    }

    pub(crate) fn intersect(self, other: Self) -> Self {
        TypeCapabilities {
            equatable: self.equatable && other.equatable,
            comparable: self.comparable && other.comparable,
            numeric: self.numeric && other.numeric,
            hashable: self.hashable && other.hashable,
            serializable: self.serializable && other.serializable,
        }
    }
}

/// The built-in scalar representations.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarRepr {
    Bool,
    Int,
    Float,
    String,
}

/// One variant of an enum type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumVariant {
    /// Stored in workflows; never changes once published.
    pub id: VariantId,
    /// Shown to users; may change freely.
    pub display_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl EnumVariant {
    pub fn new(id: VariantId, display_name: impl Into<String>) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: String::new(),
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// One field of a structure type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldDefinition {
    pub id: FieldId,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(rename = "type")]
    pub ty: Type,
    /// Used when a constant omits the field. A field without a default is
    /// required, unless its type is optional (then it defaults to none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Literal>,
}

impl FieldDefinition {
    pub fn new(id: FieldId, display_name: impl Into<String>, ty: impl Into<Type>) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: String::new(),
            ty: ty.into(),
            default: None,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn with_default(mut self, default: Literal) -> Self {
        self.default = Some(default);
        self
    }
}

/// The value shape of a type.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypeKind {
    /// A built-in scalar. Reserved for the core types.
    Scalar { repr: ScalarRepr },
    /// A closed set of named variants.
    Enum {
        variants: Vec<EnumVariant>,
        /// The variant a new constant starts with.
        default: VariantId,
    },
    /// Named, typed fields. Identity is nominal.
    Struct { fields: Vec<FieldDefinition> },
    /// Homogeneous list. Reserved for `core.list`.
    List,
    /// A value or nothing. Reserved for `core.optional`.
    Optional,
    /// No declarative structure: images and extension-defined values.
    Opaque,
}

/// A declared parameter of a type constructor.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypeParameter {
    pub id: TypeVarId,
    pub display_name: String,
    pub description: String,
    /// Capabilities the argument must have.
    pub constraints: Vec<Capability>,
}

impl TypeParameter {
    pub fn new(id: TypeVarId, display_name: impl Into<String>) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: String::new(),
            constraints: Vec::new(),
        }
    }

    pub fn with_constraint(mut self, capability: Capability) -> Self {
        self.constraints.push(capability);
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// Static description of a data type or type constructor.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TypeDefinition {
    pub id: TypeId,
    pub display_name: String,
    pub description: String,
    /// Parameters of a type constructor; empty for a plain type.
    pub params: Vec<TypeParameter>,
    #[serde(flatten)]
    pub kind: TypeKind,
    /// Declared for scalar and opaque types; derived by the registry for
    /// every other kind (whatever is written here is replaced).
    pub capabilities: TypeCapabilities,
}

impl TypeDefinition {
    /// An opaque type without capabilities.
    pub fn new(
        id: TypeId,
        display_name: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            description: description.into(),
            params: Vec::new(),
            kind: TypeKind::Opaque,
            capabilities: TypeCapabilities::NONE,
        }
    }

    /// An enum; the first variant is the default.
    pub fn enumeration(
        id: TypeId,
        display_name: impl Into<String>,
        description: impl Into<String>,
        variants: Vec<EnumVariant>,
    ) -> Self {
        let default = variants
            .first()
            .map(|variant| variant.id.clone())
            .unwrap_or_else(|| VariantId::from_static("none"));
        Self {
            kind: TypeKind::Enum { variants, default },
            ..Self::new(id, display_name, description)
        }
    }

    pub fn structure(
        id: TypeId,
        display_name: impl Into<String>,
        description: impl Into<String>,
        fields: Vec<FieldDefinition>,
    ) -> Self {
        Self {
            kind: TypeKind::Struct { fields },
            ..Self::new(id, display_name, description)
        }
    }

    pub fn with_kind(mut self, kind: TypeKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_param(mut self, param: TypeParameter) -> Self {
        self.params.push(param);
        self
    }

    pub fn with_capabilities(mut self, capabilities: TypeCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// Selects the default variant of an enum definition.
    pub fn with_default_variant(mut self, variant: VariantId) -> Self {
        if let TypeKind::Enum { default, .. } = &mut self.kind {
            *default = variant;
        }
        self
    }

    pub fn variants(&self) -> &[EnumVariant] {
        match &self.kind {
            TypeKind::Enum { variants, .. } => variants,
            _ => &[],
        }
    }

    pub fn fields(&self) -> &[FieldDefinition] {
        match &self.kind {
            TypeKind::Struct { fields } => fields,
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;

    #[test]
    fn plain_types_serialize_as_their_identifier() {
        let ty = Type::from(core_types::FLOAT);
        assert_eq!(serde_json::to_string(&ty).unwrap(), "\"core.float\"");
        assert_eq!(serde_json::from_str::<Type>("\"core.float\"").unwrap(), ty);
    }

    #[test]
    fn nested_types_round_trip_structurally() {
        let ty = Type::list(Type::optional(core_types::FLOAT.into()));
        let json = serde_json::to_string(&ty).unwrap();
        assert_eq!(
            json,
            r#"{"type":"core.list","args":[{"type":"core.optional","args":["core.float"]}]}"#
        );
        assert_eq!(serde_json::from_str::<Type>(&json).unwrap(), ty);
        assert_eq!(ty.to_string(), "core.list<core.optional<core.float>>");
        assert_eq!(ty.depth(), 3);
        assert!(ty.is_concrete());
    }

    #[test]
    fn an_application_without_arguments_is_the_plain_type() {
        let parsed: Type = serde_json::from_str(r#"{"type":"core.int","args":[]}"#).unwrap();
        assert_eq!(parsed, Type::from(core_types::INT));
        let parsed: Type = serde_json::from_str(r#"{"type":"core.int"}"#).unwrap();
        assert_eq!(parsed, Type::from(core_types::INT));
    }

    #[test]
    fn variables_are_collected_and_substituted() {
        let t = TypeVarId::from_static("t");
        let ty = Type::list(Type::var(t.clone()));
        assert!(!ty.is_concrete());
        let mut vars = Vec::new();
        ty.variables(&mut vars);
        assert_eq!(vars, vec![&t]);
        let bound = ty.substitute(&BTreeMap::from([(t, core_types::INT.into())]));
        assert_eq!(bound, Type::list(core_types::INT.into()));
        assert_eq!(
            serde_json::to_string(&Type::var(TypeVarId::from_static("t"))).unwrap(),
            r#"{"var":"t"}"#
        );
    }

    #[test]
    fn identity_is_structural_for_applications() {
        let a = Type::list(core_types::INT.into());
        let b = Type::list(core_types::INT.into());
        let c = Type::list(core_types::FLOAT.into());
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, Type::from(core_types::INT));
    }
}
