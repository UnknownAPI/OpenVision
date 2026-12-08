//! Nodes that build and take apart values of a structure type.
//!
//! A structure type is data: its fields are declared, not coded. The two
//! nodes every structure needs — one that assembles a value from its fields
//! and one that exposes the fields of a value — can therefore be generated
//! from the definition. An extension calls
//! [`Registrar::register_struct_nodes`] for the structures it wants them
//! for; the engine is not involved and treats them like any other node.

use crate::id::{IdError, NodeTypeId, PortId};
use crate::node::{InputDefinition, NodeDefinition, NodeError, OutputDefinition, stateless};
use crate::registry::{Registrar, RegistryError};
use crate::types::{FieldDefinition, TypeDefinition};
use crate::value::Value;

/// Port carrying the whole structure on both generated nodes.
pub const STRUCT_VALUE_PORT: PortId = PortId::from_static("value");

/// Identifier of the node that assembles a `type_id` value: `<type id>.make`.
pub fn struct_make_node_id(definition: &TypeDefinition) -> Result<NodeTypeId, IdError> {
    NodeTypeId::new(format!("{}.make", definition.id))
}

/// Identifier of the node that exposes the fields: `<type id>.fields`.
pub fn struct_fields_node_id(definition: &TypeDefinition) -> Result<NodeTypeId, IdError> {
    NodeTypeId::new(format!("{}.fields", definition.id))
}

fn field_port(field: &FieldDefinition) -> Result<PortId, IdError> {
    PortId::new(field.id.as_str())
}

impl Registrar {
    /// Registers `<type id>.make` (one input per field → the structure) and
    /// `<type id>.fields` (the structure → one output per field) for a
    /// structure type, under `category`.
    ///
    /// A field with a default becomes an input with that default. A field
    /// of an optional type may be left unbound (the engine supplies none);
    /// any other field is a required input. Does nothing for a type that is not a structure.
    pub fn register_struct_nodes(
        &mut self,
        definition: &TypeDefinition,
        category: &str,
    ) -> Result<(), RegistryError> {
        self.struct_nodes(definition, category)
            .map_err(|error| RegistryError::InvalidType {
                ty: definition.id.clone(),
                reason: format!("cannot derive node or port identifiers: {error}"),
            })
    }

    fn struct_nodes(&mut self, definition: &TypeDefinition, category: &str) -> Result<(), IdError> {
        let fields = definition.fields().to_vec();
        if fields.is_empty() {
            return Ok(());
        }
        let ty = definition.id.clone();

        let mut make = NodeDefinition::new(
            struct_make_node_id(definition)?,
            format!("Make {}", definition.display_name),
        )
        .with_description(format!(
            "Builds a {} from its fields.",
            definition.display_name
        ))
        .with_category(category);
        for field in &fields {
            let mut input = InputDefinition::new(
                field_port(field)?,
                field.display_name.clone(),
                field.ty.clone(),
            )
            .with_description(field.description.clone());
            if let Some(default) = &field.default {
                input = input.with_default(default.clone());
            }
            make = make.with_input(input);
        }
        make = make.with_output(OutputDefinition::new(
            STRUCT_VALUE_PORT,
            definition.display_name.clone(),
            ty.clone(),
        ));
        let make_fields = fields.clone();
        let make_type = ty.clone();
        self.register_node(
            make,
            stateless(move |ctx| {
                let mut values = Vec::with_capacity(make_fields.len());
                for field in &make_fields {
                    values.push((
                        field.id.clone(),
                        ctx.input_value(field.id.as_str())?.clone(),
                    ));
                }
                ctx.set_output("value", Value::structure(make_type.clone(), values))
            }),
        );

        let mut take = NodeDefinition::new(
            struct_fields_node_id(definition)?,
            format!("{} Fields", definition.display_name),
        )
        .with_description(format!("The fields of a {}.", definition.display_name))
        .with_category(category)
        .with_input(InputDefinition::new(
            STRUCT_VALUE_PORT,
            definition.display_name.clone(),
            ty,
        ));
        for field in &fields {
            take = take.with_output(
                OutputDefinition::new(
                    field_port(field)?,
                    field.display_name.clone(),
                    field.ty.clone(),
                )
                .with_description(field.description.clone()),
            );
        }
        self.register_node(
            take,
            stateless(move |ctx| {
                let value = ctx.input_value("value")?.clone();
                let structure = value
                    .as_struct()
                    .ok_or_else(|| NodeError::internal("input `value` is not a structure"))?;
                for field in &fields {
                    let part = structure.field(field.id.as_str()).cloned().ok_or_else(|| {
                        NodeError::internal(format!("the structure has no field `{}`", field.id))
                    })?;
                    ctx.set_output(field.id.as_str(), part)?;
                }
                Ok(())
            }),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;

    use super::*;
    use crate::cancel::CancellationToken;
    use crate::core_types;
    use crate::id::{ExtensionId, FieldId, TypeId};
    use crate::node::ExecContext;
    use crate::registry::{
        Extension, ExtensionManifest, Registry, RegistryError, SDK_VERSION, Version,
    };
    use crate::types::Type;
    use crate::value::Literal;

    const LIMIT: TypeId = TypeId::from_static("test.limit");

    fn limit() -> TypeDefinition {
        TypeDefinition::structure(
            LIMIT,
            "Limit",
            "",
            vec![
                FieldDefinition::new(
                    FieldId::from_static("nominal"),
                    "Nominal",
                    core_types::FLOAT,
                ),
                FieldDefinition::new(
                    FieldId::from_static("tolerance"),
                    "Tolerance",
                    core_types::FLOAT,
                )
                .with_default(Literal::Float(0.1)),
                FieldDefinition::new(
                    FieldId::from_static("note"),
                    "Note",
                    Type::optional(core_types::STRING.into()),
                ),
            ],
        )
    }

    struct Limits;

    impl Extension for Limits {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.limits"),
                name: "Limits".into(),
                version: Version::new(0, 1, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            let definition = limit();
            registrar.register_type(definition.clone());
            registrar.register_struct_nodes(&definition, "Limits")
        }
    }

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&Limits).unwrap();
        registry
    }

    fn run(registry: &Registry, node: &str, inputs: &[(PortId, Value)]) -> Vec<(PortId, Value)> {
        let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
        let mut instance = registered.factory.create().unwrap();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(inputs, &mut outputs, &cancel, Path::new("."));
        instance.execute(&mut ctx).unwrap();
        outputs
    }

    #[test]
    fn make_and_fields_nodes_are_generated_from_the_definition() {
        let registry = registry();
        let make = &registry
            .node(&struct_make_node_id(&limit()).unwrap())
            .unwrap()
            .definition;
        assert_eq!(make.id.as_str(), "test.limit.make");
        let defaults: Vec<(&str, Option<&Literal>)> = make
            .inputs
            .iter()
            .map(|input| (input.id.as_str(), input.default.as_ref()))
            .collect();
        assert_eq!(
            defaults,
            [
                ("nominal", None),
                ("tolerance", Some(&Literal::Float(0.1))),
                // An optional input may stay unbound: the engine supplies none.
                ("note", None),
            ]
        );
        assert_eq!(make.outputs[0].ty, Type::from(LIMIT));

        let fields = &registry
            .node(&struct_fields_node_id(&limit()).unwrap())
            .unwrap()
            .definition;
        let outputs: Vec<(&str, &Type)> = fields
            .outputs
            .iter()
            .map(|output| (output.id.as_str(), &output.ty))
            .collect();
        assert_eq!(outputs[0], ("nominal", &Type::from(core_types::FLOAT)));
        assert_eq!(outputs[2].1, &Type::optional(core_types::STRING.into()));
    }

    #[test]
    fn a_value_survives_make_then_fields() {
        let registry = registry();
        let inputs = [
            (PortId::from_static("nominal"), Value::Float(10.0)),
            (PortId::from_static("tolerance"), Value::Float(0.5)),
            (
                PortId::from_static("note"),
                Value::none(core_types::STRING.into()),
            ),
        ];
        let made = run(&registry, "test.limit.make", &inputs);
        let value = made[0].1.clone();
        assert_eq!(value.value_type(), Type::from(LIMIT));
        // The generated value passes the registry's own structural check.
        let check = registry.value_check(&Type::from(LIMIT));
        assert!(check.check(&value, &Type::from(LIMIT)).is_ok());

        let parts = run(
            &registry,
            "test.limit.fields",
            &[(STRUCT_VALUE_PORT, value)],
        );
        assert_eq!(parts.len(), 3);
        assert!(matches!(parts[0].1, Value::Float(v) if v == 10.0));
        assert!(matches!(parts[1].1, Value::Float(v) if v == 0.5));
        assert!(parts[2].1.as_optional().unwrap().value().is_none());
    }
}
