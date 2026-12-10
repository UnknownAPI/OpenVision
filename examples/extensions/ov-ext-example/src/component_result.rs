//! An application-defined result of inspecting one component of a part
//! (examples/multi-component): built from the standard library's `std.blob`
//! (referred to by type id; this extension depends on `ov-core` only) and
//! the outcome the application defines. What the outcomes mean is the
//! dataset's business, not the engine's.

use ov_core::{
    FieldDefinition, FieldId, Registrar, RegistryError, Type, TypeDefinition, TypeId, core_types,
};

pub const COMPONENT_RESULT: TypeId = TypeId::from_static("example.component_result");
const STD_BLOB: TypeId = TypeId::from_static("std.blob");

fn field(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definition = TypeDefinition::structure(
        COMPONENT_RESULT,
        "Component Result",
        "The inspection of one component of a part: its region, the outcome the application \
         defines (`good`, `bad`, `to_clean`, `unknown`) and the findings that led to it. A \
         failed inspection has no result: it is invalid, never an outcome.",
        vec![
            field(
                "blob",
                "Blob",
                STD_BLOB,
                "The component's region, measured in the image frame.",
            ),
            field(
                "outcome",
                "Outcome",
                core_types::STRING,
                "The outcome's identifier.",
            ),
            field(
                "size_ok",
                "Size OK",
                core_types::BOOL,
                "Length and width within tolerance.",
            ),
            field(
                "hole_centred",
                "Hole Centred",
                core_types::BOOL,
                "The hole is at the component's centre (checked through its fixture).",
            ),
            field(
                "extra_holes",
                "Extra Holes",
                core_types::INT,
                "Enclosed dark spots besides the hole (dirt on the surface).",
            ),
        ],
    );
    registrar.register_type(definition.clone());
    registrar.register_struct_nodes(&definition, "Inspection/Example")
}
