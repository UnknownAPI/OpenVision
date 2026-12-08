//! The built-in types, registered through the same [`Extension`] contract
//! that third-party extensions use.

use crate::id::{ExtensionId, TypeId};
use crate::registry::{
    Extension, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, TypeDefinition,
};
use crate::value::Value;

pub const BOOL: TypeId = TypeId::from_static("core.bool");
pub const INT: TypeId = TypeId::from_static("core.int");
pub const FLOAT: TypeId = TypeId::from_static("core.float");
pub const STRING: TypeId = TypeId::from_static("core.string");
pub const IMAGE: TypeId = TypeId::from_static("core.image");

/// Registers the built-in types and the implicit `core.int` → `core.float`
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
        registrar.register_type(TypeDefinition::new(BOOL, "Boolean", "True or false."));
        registrar.register_type(TypeDefinition::new(
            INT,
            "Integer",
            "64-bit signed integer.",
        ));
        registrar.register_type(TypeDefinition::new(
            FLOAT,
            "Float",
            "64-bit floating-point number.",
        ));
        registrar.register_type(TypeDefinition::new(STRING, "String", "UTF-8 text."));
        registrar.register_type(TypeDefinition::new(
            IMAGE,
            "Image",
            "Immutable, reference-counted 8-bit image buffer.",
        ));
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
