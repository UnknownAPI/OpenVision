//! The built-in types, registered through the same [`Extension`] contract
//! that third-party extensions use.

use crate::id::{ExtensionId, TypeId, TypeVarId};
use crate::registry::{Extension, ExtensionManifest, Registrar, RegistryError, SDK_VERSION};
use crate::types::{ScalarRepr, TypeCapabilities, TypeDefinition, TypeKind, TypeParameter};
use crate::value::Value;

pub const BOOL: TypeId = TypeId::from_static("core.bool");
pub const INT: TypeId = TypeId::from_static("core.int");
pub const FLOAT: TypeId = TypeId::from_static("core.float");
pub const STRING: TypeId = TypeId::from_static("core.string");
pub const IMAGE: TypeId = TypeId::from_static("core.image");
/// Typed numbers in a shape (ADR 0046); element type and shape are run-time properties.
pub const TENSOR: TypeId = TypeId::from_static("core.tensor");
/// Type constructor of homogeneous lists: `core.list<t>`.
pub const LIST: TypeId = TypeId::from_static("core.list");
/// Type constructor of optional values: `core.optional<t>`.
pub const OPTIONAL: TypeId = TypeId::from_static("core.optional");

/// Registers the built-in types and constructors and the implicit `core.int` → `core.float`
/// conversion.
pub struct CoreExtension;

impl Extension for CoreExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.core"),
            name: "OpenVision Core Types".into(),
            version: SDK_VERSION,
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Built-in scalar and image types.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let scalar = |id: TypeId, name: &str, description: &str, repr, capabilities| {
            TypeDefinition::new(id, name, description)
                .with_kind(TypeKind::Scalar { repr })
                .with_capabilities(capabilities)
        };
        let plain = TypeCapabilities {
            equatable: true,
            hashable: true,
            serializable: true,
            comparable: false,
            numeric: false,
            quantity: false,
            enumeration: false,
        };
        registrar.register_type(scalar(
            BOOL,
            "Boolean",
            "True or false.",
            ScalarRepr::Bool,
            plain,
        ));
        registrar.register_type(scalar(
            INT,
            "Integer",
            "64-bit signed integer.",
            ScalarRepr::Int,
            TypeCapabilities {
                comparable: true,
                numeric: true,
                ..plain
            },
        ));
        // Floats are not hashable: NaN is not equal to itself.
        registrar.register_type(scalar(
            FLOAT,
            "Float",
            "64-bit floating-point number.",
            ScalarRepr::Float,
            TypeCapabilities {
                comparable: true,
                numeric: true,
                hashable: false,
                ..plain
            },
        ));
        registrar.register_type(scalar(
            STRING,
            "String",
            "UTF-8 text.",
            ScalarRepr::String,
            TypeCapabilities {
                comparable: true,
                ..plain
            },
        ));
        registrar.register_type(TypeDefinition::new(
            IMAGE,
            "Image",
            "Immutable, reference-counted 8-bit image buffer.",
        ));
        registrar.register_type(TypeDefinition::new(
            TENSOR,
            "Tensor",
            "Immutable, shared numbers of one element type (bool, integers of 8 to 64 bits, \
             f16, bf16, f32, f64) in a shape of up to 16 axes. Distinct from images: \
             conversions are explicit nodes.",
        ));
        crate::tensor_file::register(registrar);
        let element = || TypeParameter::new(TypeVarId::from_static("t"), "Element");
        registrar.register_type(
            TypeDefinition::new(
                LIST,
                "List",
                "An ordered sequence of values of one type. Elements are shared, not copied.",
            )
            .with_kind(TypeKind::List)
            .with_param(element()),
        );
        registrar.register_type(
            TypeDefinition::new(OPTIONAL, "Optional", "A value that may be absent.")
                .with_kind(TypeKind::Optional)
                .with_param(TypeParameter::new(TypeVarId::from_static("t"), "Value")),
        );
        registrar.register_conversion(INT, FLOAT, true, |value| match value {
            // i64 -> f64 rounds for magnitudes above 2^53; accepted for an
            // implicit numeric widening, as in most expression languages.
            Value::Int(v) => Ok(Value::Float(*v as f64)),
            other => Err(crate::node::NodeError::internal(format!(
                "int-to-float conversion received `{}`",
                other.value_type()
            ))),
        });
        Ok(())
    }
}
