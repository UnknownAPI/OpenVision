//! Nodes that build and take apart values of a structure type.
//!
//! A structure type is data: its fields are declared, not coded. The two
//! nodes every structure needs — one that assembles a value from its fields
//! and one that exposes the fields of a value — can therefore be generated
//! from the definition. An extension calls
//! [`Registrar::register_struct_nodes`] for the structures it wants them
//! for; the engine is not involved and treats them like any other node.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::id::{FieldId, IdError, NodeTypeId, PortId, TypeId};
use crate::node::{InputDefinition, NodeDefinition, NodeError, OutputDefinition, stateless};
use crate::registry::{Registrar, Registry, RegistryError, check_all};
use crate::types::{FieldDefinition, TypeDefinition, TypeKind};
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

/// The fields of every registered structure with the values of those that
/// have a default: lets a node build a structure of another extension
/// without naming every field, so that a field added to it later does not
/// break the node ([`ExecContext::structure`](crate::ExecContext::structure)).
#[derive(Clone, Debug, Default)]
pub struct StructureDefaults {
    types: Arc<BTreeMap<TypeId, StructureFields>>,
}

/// In the order of the definition; `None`: the field has to be given.
type StructureFields = Vec<(FieldId, Option<Value>)>;

impl StructureDefaults {
    pub(crate) fn of(registry: &Registry) -> Self {
        let mut types = BTreeMap::new();
        for definition in registry.types() {
            let TypeKind::Struct { fields } = &definition.kind else {
                continue;
            };
            let fields = fields
                .iter()
                .map(|f| {
                    let value = match &f.default {
                        Some(literal) => registry.value_from_literal(literal, &f.ty).ok(),
                        None => registry.default_value(&f.ty),
                    };
                    (f.id.clone(), value)
                })
                .collect();
            types.insert(definition.id.clone(), fields);
        }
        Self {
            types: Arc::new(types),
        }
    }

    /// A structure with the fields given and the defaults of the others.
    /// The types of the values are checked where every output is.
    pub fn build(
        &self,
        ty: &TypeId,
        given: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Result<Value, String> {
        let known = self
            .types
            .get(ty)
            .ok_or_else(|| format!("`{ty}` is not a registered structure"))?;
        let mut values: Vec<(FieldId, Option<Value>)> = known.clone();
        for (name, value) in given {
            let slot = values
                .iter_mut()
                .find(|(id, _)| id.as_str() == name)
                .ok_or_else(|| format!("`{ty}` has no field `{name}`"))?;
            slot.1 = Some(value);
        }
        let values = values
            .into_iter()
            .map(|(id, value)| match value {
                Some(value) => Ok((id, value)),
                None => Err(format!("`{ty}` needs a value for `{id}`")),
            })
            .collect::<Result<_, String>>()?;
        Ok(Value::structure(ty.clone(), values))
    }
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
    ///
    /// `<type id>.make` checks the invariants registered for the type so
    /// far and fails with `invalid_input` when the fields violate one.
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
        let invariants = self.invariants_of(&ty);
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
                let value = Value::structure(make_type.clone(), values);
                // The fields come from the workflow: a violation is a
                // problem with the inputs, which a workflow may handle.
                check_all(&invariants, &value).map_err(NodeError::invalid_input)?;
                ctx.set_output("value", value)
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
    use crate::node::NodeError;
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

    /// `Limits` with the invariant that the tolerance is not negative.
    struct CheckedLimits {
        panics: bool,
    }

    impl Extension for CheckedLimits {
        fn manifest(&self) -> ExtensionManifest {
            Limits.manifest()
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            let definition = limit();
            registrar.register_type(definition.clone());
            let panics = self.panics;
            registrar.register_invariant(LIMIT, "The tolerance is not negative.", move |value| {
                if panics {
                    panic!("broken check");
                }
                match value.as_struct().and_then(|s| s.field("tolerance")) {
                    Some(Value::Float(t)) if *t >= 0.0 => Ok(()),
                    Some(other) => Err(format!("the tolerance is {other}")),
                    None => Err("there is no tolerance".into()),
                }
            });
            registrar.register_struct_nodes(&definition, "Limits")
        }
    }

    fn checked(panics: bool) -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&CheckedLimits { panics }).unwrap();
        registry
    }

    fn limit_inputs(tolerance: f64) -> [(PortId, Value); 3] {
        [
            (PortId::from_static("nominal"), Value::Float(10.0)),
            (PortId::from_static("tolerance"), Value::Float(tolerance)),
            (
                PortId::from_static("note"),
                Value::none(core_types::STRING.into()),
            ),
        ]
    }

    fn try_run(
        registry: &Registry,
        node: &str,
        inputs: &[(PortId, Value)],
    ) -> Result<(), NodeError> {
        let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(inputs, &mut outputs, &cancel, Path::new("."));
        registered.factory.create().unwrap().execute(&mut ctx)
    }

    #[test]
    fn invariants_are_documented_and_checked_wherever_a_value_is_made() {
        let registry = checked(false);
        let definition = registry.type_def(&LIMIT).unwrap();
        assert_eq!(definition.invariants, ["The tolerance is not negative."]);
        let ty = Type::from(LIMIT);

        // Constants.
        let good: Literal = serde_json::from_str(r#"{"nominal": 1, "tolerance": 0.2}"#).unwrap();
        assert!(registry.value_from_literal(&good, &ty).is_ok());
        let bad: Literal = serde_json::from_str(r#"{"nominal": 1, "tolerance": -0.2}"#).unwrap();
        let error = registry.value_from_literal(&bad, &ty).unwrap_err();
        assert!(
            error.to_string().contains("tolerance is not negative"),
            "{error}"
        );
        // Inside a list, with the position of the offending element.
        let list: Literal =
            serde_json::from_str(r#"[{"nominal": 1}, {"nominal": 1, "tolerance": -1}]"#).unwrap();
        let error = registry
            .value_from_literal(&list, &Type::list(ty.clone()))
            .unwrap_err();
        assert_eq!(error.path, "[1]");

        // The generated constructor: a problem with its inputs.
        try_run(&registry, "test.limit.make", &limit_inputs(0.5)).unwrap();
        let error = try_run(&registry, "test.limit.make", &limit_inputs(-0.5)).unwrap_err();
        assert_eq!(error.kind, crate::node::NodeErrorKind::InvalidInput);

        // Any value of the type, e.g. a node output, through the value check.
        let forged = Value::structure(
            LIMIT,
            limit_inputs(-1.0)
                .into_iter()
                .map(|(port, value)| (FieldId::new(port.as_str()).unwrap(), value))
                .collect(),
        );
        let problem = registry.value_check(&ty).check(&forged, &ty).unwrap_err();
        assert!(problem.contains("tolerance is -1"), "{problem}");
        let in_list = Value::list(ty.clone(), vec![forged.clone()]).unwrap();
        let list_ty = Type::list(ty.clone());
        assert!(
            registry
                .value_check(&list_ty)
                .check(&in_list, &list_ty)
                .is_err()
        );
        assert!(registry.check_invariants(&forged).is_err());
    }

    #[test]
    fn a_packed_list_is_checked_item_by_item_and_only_once() {
        use crate::value::{PackedField, PackedStructs};
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        struct Counting;
        impl Extension for Counting {
            fn manifest(&self) -> ExtensionManifest {
                Limits.manifest()
            }
            fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
                registrar.register_type(limit());
                registrar.register_invariant(LIMIT, "Not 7.", |value| {
                    CHECKS.fetch_add(1, Ordering::Relaxed);
                    let nominal = value.as_struct().and_then(|s| s.field("nominal"));
                    match nominal {
                        Some(Value::Float(7.0)) => Err("it is 7".into()),
                        Some(Value::Float(_)) => Ok(()),
                        _ => Err("it has no number".into()),
                    }
                });
                Ok(())
            }
        }
        let list = |nominal: &[f64]| {
            let field = |id| PackedField::Number(FieldId::from_static(id));
            let numbers = nominal.iter().flat_map(|n| [*n, 1.0]).collect();
            let note = PackedField::Constant(
                FieldId::from_static("note"),
                Value::none(core_types::STRING.into()),
            );
            let layout = vec![field("nominal"), field("tolerance"), note];
            Value::packed_list(PackedStructs::new(LIMIT, layout, numbers).unwrap())
        };
        let load = || {
            let mut registry = Registry::with_core().unwrap();
            registry.load(&Counting).unwrap();
            registry
        };
        let registry = load();
        let ty = Type::list(LIMIT.into());
        let check = registry.value_check(&ty);
        let problem = check.check(&list(&[1.0, 2.0, 7.0, 3.0]), &ty).unwrap_err();
        assert!(
            problem.starts_with("element 2: ") && problem.contains("it is 7"),
            "{problem}"
        );
        let good = list(&[1.0, 2.0, 3.0]);
        CHECKS.store(0, Ordering::Relaxed);
        for _ in 0..3 {
            check.check(&good.clone(), &ty).unwrap();
        }
        assert_eq!(CHECKS.load(Ordering::Relaxed), 3);
        // What one registry found says nothing about the rules of another.
        load().value_check(&ty).check(&good, &ty).unwrap();
        assert_eq!(CHECKS.load(Ordering::Relaxed), 6);
        assert_eq!(good.as_list().unwrap().items().len(), 3);
    }

    #[test]
    fn a_panicking_invariant_is_a_violation_not_a_crash() {
        let registry = checked(true);
        let error = try_run(&registry, "test.limit.make", &limit_inputs(0.5)).unwrap_err();
        assert!(error.message.contains("panicked"), "{}", error.message);
    }

    #[test]
    fn invariants_belong_to_the_extension_that_registers_the_type() {
        struct Intruder;
        impl Extension for Intruder {
            fn manifest(&self) -> ExtensionManifest {
                ExtensionManifest {
                    id: ExtensionId::from_static("test.intruder"),
                    ..Limits.manifest()
                }
            }
            fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
                registrar.register_invariant(LIMIT, "Nothing.", |_| Err("never".into()));
                Ok(())
            }
        }
        let mut registry = registry();
        let error = registry.load(&Intruder).unwrap_err();
        assert!(
            error.to_string().contains("only be registered by"),
            "{error}"
        );
    }
}
