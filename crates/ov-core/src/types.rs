//! Type expressions and type definitions.
//!
//! A [`TypeDefinition`] is the stable, registered description of a type or
//! type constructor. A [`Type`] is a serializable *reference*: a definition
//! applied to arguments, or a type variable of a generic signature. See
//! ADR 0013.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::id::{FieldId, TypeId, TypeVarId, UnitId, VariantId};
use crate::overlay::OverlaySupport;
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

/// A type id, `{"type": id, "args": [...]}` for an applied constructor or
/// `{"var": name}` for a variable.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for Type {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Type".into()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        TypeRepr::json_schema(generator)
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
    /// A physical quantity: values of the type can be added, subtracted
    /// and scaled by a number, and carry a unit. Derived for quantity
    /// types only.
    Quantity,
    /// An enumeration: a value is one of the type's named variants. Derived
    /// for enum types only.
    Enumeration,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Capability::Equatable => "equatable",
            Capability::Comparable => "comparable",
            Capability::Numeric => "numeric",
            Capability::Hashable => "hashable",
            Capability::Serializable => "serializable",
            Capability::Quantity => "quantity",
            Capability::Enumeration => "enumeration",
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
    /// Derived by the registry for quantity types; never declared.
    pub quantity: bool,
    /// Derived by the registry for enum types; never declared.
    #[serde(default)]
    pub enumeration: bool,
}

impl TypeCapabilities {
    pub const NONE: TypeCapabilities = TypeCapabilities {
        equatable: false,
        comparable: false,
        numeric: false,
        hashable: false,
        serializable: false,
        quantity: false,
        enumeration: false,
    };

    pub fn has(&self, capability: Capability) -> bool {
        match capability {
            Capability::Equatable => self.equatable,
            Capability::Comparable => self.comparable,
            Capability::Numeric => self.numeric,
            Capability::Hashable => self.hashable,
            Capability::Serializable => self.serializable,
            Capability::Quantity => self.quantity,
            Capability::Enumeration => self.enumeration,
        }
    }

    /// What a container keeps of its element's capabilities.
    pub(crate) fn structural(self) -> Self {
        TypeCapabilities {
            comparable: false,
            numeric: false,
            quantity: false,
            enumeration: false,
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
            quantity: self.quantity && other.quantity,
            enumeration: self.enumeration && other.enumeration,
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

/// A base dimension. The SI base quantities, plus `angle` (so that an
/// angle can never be added to a length) and `pixel` (so that a distance
/// in an image is not a physical length without a calibration).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseDimension {
    Length,
    Mass,
    Time,
    Current,
    Temperature,
    Amount,
    LuminousIntensity,
    Angle,
    Pixel,
}

impl BaseDimension {
    pub const ALL: [BaseDimension; 9] = [
        BaseDimension::Length,
        BaseDimension::Mass,
        BaseDimension::Time,
        BaseDimension::Current,
        BaseDimension::Temperature,
        BaseDimension::Amount,
        BaseDimension::LuminousIntensity,
        BaseDimension::Angle,
        BaseDimension::Pixel,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BaseDimension::Length => "length",
            BaseDimension::Mass => "mass",
            BaseDimension::Time => "time",
            BaseDimension::Current => "current",
            BaseDimension::Temperature => "temperature",
            BaseDimension::Amount => "amount",
            BaseDimension::LuminousIntensity => "luminous_intensity",
            BaseDimension::Angle => "angle",
            BaseDimension::Pixel => "pixel",
        }
    }
}

/// The physical dimension of a quantity: a product of base dimensions
/// with integer exponents. `{"length": 2}` is an area, `{"length": 1,
/// "time": -1}` a speed, `{}` a dimensionless ratio. Zero exponents are
/// never stored, so equal dimensions compare equal.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Dimension(BTreeMap<BaseDimension, i8>);

impl Dimension {
    /// A dimension from base dimensions and exponents; zero exponents are
    /// dropped and repeated bases add up.
    pub fn new(exponents: impl IntoIterator<Item = (BaseDimension, i8)>) -> Self {
        let mut map: BTreeMap<BaseDimension, i8> = BTreeMap::new();
        for (base, exponent) in exponents {
            *map.entry(base).or_default() += exponent;
        }
        map.retain(|_, exponent| *exponent != 0);
        Self(map)
    }

    /// A base dimension to the first power.
    pub fn base(base: BaseDimension) -> Self {
        Self::new([(base, 1)])
    }

    pub fn exponent(&self, base: BaseDimension) -> i8 {
        self.0.get(&base).copied().unwrap_or(0)
    }

    pub fn exponents(&self) -> impl Iterator<Item = (BaseDimension, i8)> + '_ {
        self.0.iter().map(|(base, exponent)| (*base, *exponent))
    }

    pub fn is_dimensionless(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether every exponent was written explicitly as non-zero. A
    /// dimension deserialized from data may contain zeros; registries
    /// reject those definitions.
    pub fn is_canonical(&self) -> bool {
        self.0.values().all(|exponent| *exponent != 0)
    }
}

/// For messages: `length`, `length^2`, `length·time^-1`, `1`.
impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("1");
        }
        for (index, (base, exponent)) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str("·")?;
            }
            f.write_str(base.name())?;
            if *exponent != 1 {
                write!(f, "^{exponent}")?;
            }
        }
        Ok(())
    }
}

/// One unit of a quantity type.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitDefinition {
    /// Stored in constants; never changes once published.
    pub id: UnitId,
    /// Written after a magnitude: `mm`, `µm`, `°`.
    pub symbol: String,
    pub display_name: String,
    /// How many base units one of this unit is: `0.001` for `mm` when the
    /// base unit is `m`. Positive and finite; `1` for the base unit.
    pub factor: f64,
}

impl UnitDefinition {
    pub fn new(
        id: UnitId,
        symbol: impl Into<String>,
        display_name: impl Into<String>,
        factor: f64,
    ) -> Self {
        Self {
            id,
            symbol: symbol.into(),
            display_name: display_name.into(),
            factor,
        }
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
    /// A physical quantity: a magnitude in one of the declared units.
    Quantity {
        dimension: Dimension,
        /// The unit with factor 1, in which values are compared.
        base_unit: UnitId,
        /// Every unit a value of the type may be written in, base unit
        /// included.
        units: Vec<UnitDefinition>,
    },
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
    /// What every value of the type satisfies beyond its shape, as
    /// documented by the checks registered with
    /// `Registrar::register_invariant`. Filled in by the registry.
    pub invariants: Vec<String>,
    /// Whether values are drawn over images and edited there, as
    /// registered with `Registrar::register_overlay`. Filled in by the
    /// registry.
    #[serde(skip_serializing_if = "OverlaySupport::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<OverlaySupport>", optional))]
    pub overlay: OverlaySupport,
    /// Whether each value places one coordinate frame in another (a pose),
    /// as registered with `OverlayDefinition::with_placement`. Frontends
    /// use it to draw and edit values of the first frame over images of
    /// the second. Filled in by the registry.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub placement: bool,
    /// How a person creates a value by pointing at an image, as registered
    /// with `OverlayDefinition::with_creation`; `None`: values are not
    /// created that way. Filled in by the registry.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub creation: Option<crate::overlay::Gesture>,
    /// How values are saved as files and read back, as registered with
    /// `Registrar::register_resource_format` (ADR 0042); `None`: they are
    /// not. Filled in by the registry.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub resource: Option<crate::persistence::ResourceFormat>,
    /// Whether values are shown as a diagnostic plot, as registered with
    /// `Registrar::register_plot` (ADR 0043). Filled in by the registry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub plot: bool,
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
            invariants: Vec::new(),
            overlay: OverlaySupport::None,
            placement: false,
            creation: None,
            resource: None,
            plot: false,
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

    /// A quantity type of `dimension` whose values are written in `units`;
    /// the unit with factor 1 is the base unit.
    pub fn quantity(
        id: TypeId,
        display_name: impl Into<String>,
        description: impl Into<String>,
        dimension: Dimension,
        units: Vec<UnitDefinition>,
    ) -> Self {
        let base_unit = units
            .iter()
            .find(|unit| unit.factor == 1.0)
            .or(units.first())
            .map(|unit| unit.id.clone())
            .unwrap_or_else(|| UnitId::from_static("none"));
        Self {
            kind: TypeKind::Quantity {
                dimension,
                base_unit,
                units,
            },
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

    pub fn units(&self) -> &[UnitDefinition] {
        match &self.kind {
            TypeKind::Quantity { units, .. } => units,
            _ => &[],
        }
    }

    pub fn unit(&self, id: &str) -> Option<&UnitDefinition> {
        self.units().iter().find(|unit| unit.id.as_str() == id)
    }

    /// The dimension of a quantity type.
    pub fn dimension(&self) -> Option<&Dimension> {
        match &self.kind {
            TypeKind::Quantity { dimension, .. } => Some(dimension),
            _ => None,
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
    fn dimensions_are_canonical_and_readable() {
        let area = Dimension::new([(BaseDimension::Length, 1), (BaseDimension::Length, 1)]);
        assert_eq!(area, Dimension::new([(BaseDimension::Length, 2)]));
        assert_eq!(area.to_string(), "length^2");
        let speed = Dimension::new([
            (BaseDimension::Length, 1),
            (BaseDimension::Time, -1),
            (BaseDimension::Mass, 0),
        ]);
        assert_eq!(speed.to_string(), "length·time^-1");
        assert_eq!(
            serde_json::to_string(&speed).unwrap(),
            r#"{"length":1,"time":-1}"#
        );
        assert_eq!(Dimension::default().to_string(), "1");
        assert_ne!(
            Dimension::base(BaseDimension::Length),
            Dimension::base(BaseDimension::Pixel)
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
