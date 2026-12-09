//! A custom visualisation contributed through the SDK: a ring check is an
//! annulus and whether the part passed, drawn as the annulus in green or
//! red with a label. The type declares a composite overlay
//! ([`OverlayDefinition::composite`]): it says *which* values to draw and
//! *how*, and the registry draws them through their own overlays, so no
//! frontend needs code for it.

use ov_core::{
    FieldDefinition, FieldId, LineStyle, OverlayDefinition, OverlayStyle, Registrar, RegistryError,
    TypeDefinition, TypeId, Value, core_types,
};

use crate::annulus::ANNULUS;

pub const RING_CHECK: TypeId = TypeId::from_static("example.ring_check");

/// The parts and style a ring check is drawn with.
pub fn drawn(value: &Value) -> Result<(Vec<Value>, OverlayStyle), String> {
    let fields = value.as_struct().ok_or("not a ring check")?;
    let ring = fields.field("ring").ok_or("there is no ring")?.clone();
    let passed = matches!(fields.field("passed"), Some(Value::Bool(true)));
    Ok((
        vec![ring],
        OverlayStyle {
            color: Some(if passed { "green" } else { "red" }.into()),
            label: Some(if passed { "pass" } else { "fail" }.into()),
            // A failed ring is also dashed: readable without colour.
            line: Some(if passed {
                LineStyle::Solid
            } else {
                LineStyle::Dashed
            }),
            fill: None,
            ..OverlayStyle::default()
        },
    ))
}

pub(crate) fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definition = TypeDefinition::structure(
        RING_CHECK,
        "Ring Check",
        "An annulus and whether the part passed there; drawn as the ring in green (pass) or red \
         (fail).",
        vec![
            FieldDefinition::new(FieldId::from_static("ring"), "Ring", ANNULUS)
                .with_description("Where the part was checked."),
            FieldDefinition::new(FieldId::from_static("passed"), "Passed", core_types::BOOL)
                .with_description("Whether the part passed the check."),
        ],
    );
    registrar.register_type(definition.clone());
    registrar.register_struct_nodes(&definition, "Regions/Example")?;
    registrar.register_overlay(OverlayDefinition::composite(RING_CHECK, drawn));
    Ok(())
}
