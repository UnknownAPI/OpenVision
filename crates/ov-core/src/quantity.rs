//! Nodes and the unit enumeration derived from a quantity type.
//!
//! A quantity type declares its units as data, so the nodes every quantity
//! needs — one that attaches a unit to a number, one that reads a quantity
//! as a number in a chosen unit, and one that re-expresses it in another
//! unit — are generated from the definition, like the structure nodes in
//! [`crate::structs`]. The unit is chosen through an enumeration of the
//! type's units, so a constant unit is checked when the workflow is
//! compiled and editors offer the units as a choice.

use crate::id::{IdError, NodeTypeId, PortId, TypeId, VariantId};
use crate::node::{InputDefinition, NodeDefinition, NodeError, OutputDefinition, stateless};
use crate::registry::{Registrar, RegistryError};
use crate::types::{EnumVariant, TypeDefinition, TypeKind, UnitDefinition};
use crate::value::{Literal, Value};

/// The port carrying the quantity on the generated nodes.
pub const QUANTITY_VALUE_PORT: PortId = PortId::from_static("value");
/// The port choosing a unit on the generated nodes.
pub const QUANTITY_UNIT_PORT: PortId = PortId::from_static("unit");
/// The port carrying the plain number on the generated nodes.
pub const QUANTITY_NUMBER_PORT: PortId = PortId::from_static("number");

/// The enumeration of the units of a quantity type: `<type id>.unit`.
pub fn quantity_unit_type_id(definition: &TypeDefinition) -> Result<TypeId, IdError> {
    TypeId::new(format!("{}.unit", definition.id))
}

/// `<type id>.from_number`: a number and a unit → the quantity.
pub fn quantity_from_number_node_id(definition: &TypeDefinition) -> Result<NodeTypeId, IdError> {
    NodeTypeId::new(format!("{}.from_number", definition.id))
}

/// `<type id>.to_number`: the quantity and a unit → its magnitude in that unit.
pub fn quantity_to_number_node_id(definition: &TypeDefinition) -> Result<NodeTypeId, IdError> {
    NodeTypeId::new(format!("{}.to_number", definition.id))
}

/// `<type id>.convert`: the quantity expressed in another unit.
pub fn quantity_convert_node_id(definition: &TypeDefinition) -> Result<NodeTypeId, IdError> {
    NodeTypeId::new(format!("{}.convert", definition.id))
}

/// The name with its indefinite article, by its first letter ("an Angle").
fn article(name: &str) -> String {
    let vowel = name
        .chars()
        .next()
        .is_some_and(|c| "AEIOUaeiou".contains(c));
    format!("{} {name}", if vowel { "an" } else { "a" })
}

fn chosen<'a>(units: &'a [UnitDefinition], variant: &str) -> Result<&'a UnitDefinition, NodeError> {
    units
        .iter()
        .find(|unit| unit.id.as_str() == variant)
        .ok_or_else(|| NodeError::internal(format!("`{variant}` is not a unit of this quantity")))
}

impl Registrar {
    /// Registers, for a quantity type, the enumeration `<type id>.unit` of
    /// its units and the nodes `<type id>.from_number`, `<type id>.to_number`
    /// and `<type id>.convert`, under `category`. Does nothing for a type
    /// that is not a quantity.
    pub fn register_quantity_nodes(
        &mut self,
        definition: &TypeDefinition,
        category: &str,
    ) -> Result<(), RegistryError> {
        self.quantity_nodes(definition, category)
            .map_err(|error| RegistryError::InvalidType {
                ty: definition.id.clone(),
                reason: format!("cannot derive unit, node or port identifiers: {error}"),
            })
    }

    fn quantity_nodes(
        &mut self,
        definition: &TypeDefinition,
        category: &str,
    ) -> Result<(), IdError> {
        let TypeKind::Quantity {
            base_unit, units, ..
        } = &definition.kind
        else {
            return Ok(());
        };
        let ty = definition.id.clone();
        let name = definition.display_name.clone();
        let unit_type = quantity_unit_type_id(definition)?;
        let variants = units
            .iter()
            .map(|unit| {
                Ok(
                    EnumVariant::new(VariantId::new(unit.id.as_str())?, unit.display_name.clone())
                        .with_description(format!("Symbol: {}", unit.symbol)),
                )
            })
            .collect::<Result<Vec<_>, IdError>>()?;
        self.register_type(
            TypeDefinition::enumeration(
                unit_type.clone(),
                format!("{name} Unit"),
                format!("A unit in which {} can be expressed.", article(&name)),
                variants,
            )
            .with_default_variant(VariantId::new(base_unit.as_str())?),
        );
        let unit_input = || {
            InputDefinition::new(QUANTITY_UNIT_PORT, "Unit", unit_type.clone())
                .with_default(Literal::String(base_unit.to_string()))
        };

        let from = NodeDefinition::new(
            quantity_from_number_node_id(definition)?,
            format!("{name} from Number"),
        )
        .with_description(format!(
            "Attaches a unit to a number, giving {}.",
            article(&name)
        ))
        .with_category(category)
        .with_input(InputDefinition::new(
            QUANTITY_NUMBER_PORT,
            "Number",
            crate::core_types::FLOAT,
        ))
        .with_input(unit_input())
        .with_output(OutputDefinition::new(
            QUANTITY_VALUE_PORT,
            name.clone(),
            ty.clone(),
        ));
        let (from_units, from_type) = (units.clone(), ty.clone());
        self.register_node(
            from,
            stateless(move |ctx| {
                let number = ctx.input::<f64>("number")?;
                let unit = chosen(&from_units, ctx.input_variant("unit")?)?;
                ctx.set_output("value", Value::quantity(from_type.clone(), number, unit))
            }),
        );

        let to = NodeDefinition::new(
            quantity_to_number_node_id(definition)?,
            format!("{name} to Number"),
        )
        .with_description(format!(
            "The magnitude of {} in the chosen unit, as a plain number.",
            article(&name)
        ))
        .with_category(category)
        .with_input(InputDefinition::new(
            QUANTITY_VALUE_PORT,
            name.clone(),
            ty.clone(),
        ))
        .with_input(unit_input())
        .with_output(OutputDefinition::new(
            QUANTITY_NUMBER_PORT,
            "Number",
            crate::core_types::FLOAT,
        ));
        let to_units = units.clone();
        self.register_node(
            to,
            stateless(move |ctx| {
                let unit = chosen(&to_units, ctx.input_variant("unit")?)?;
                let quantity = ctx
                    .input_value("value")?
                    .as_quantity()
                    .ok_or_else(|| NodeError::internal("input `value` is not a quantity"))?
                    .in_unit(unit);
                ctx.set_output("number", quantity)
            }),
        );

        let convert = NodeDefinition::new(
            quantity_convert_node_id(definition)?,
            format!("Convert {name}"),
        )
        .with_description(format!(
            "The same {name} expressed in another unit. Equality and comparisons do not \
             depend on the unit; this changes how the value is written and shown."
        ))
        .with_category(category)
        .with_input(InputDefinition::new(
            QUANTITY_VALUE_PORT,
            name.clone(),
            ty.clone(),
        ))
        .with_input(unit_input())
        .with_output(OutputDefinition::new(QUANTITY_VALUE_PORT, name, ty));
        let convert_units = units.clone();
        self.register_node(
            convert,
            stateless(move |ctx| {
                let unit = chosen(&convert_units, ctx.input_variant("unit")?)?;
                let quantity = ctx
                    .input_value("value")?
                    .as_quantity()
                    .ok_or_else(|| NodeError::internal("input `value` is not a quantity"))?
                    .converted(unit);
                ctx.set_output("value", Value::Quantity(std::sync::Arc::new(quantity)))
            }),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::id::{ExtensionId, UnitId};
    use crate::registry::{Extension, ExtensionManifest, Registry, SDK_VERSION};
    use crate::types::{BaseDimension, Capability, Dimension, Type};
    use crate::{CancellationToken, ExecContext};

    const LENGTH: TypeId = TypeId::from_static("test.length");

    fn length() -> TypeDefinition {
        TypeDefinition::quantity(
            LENGTH,
            "Length",
            "A length.",
            Dimension::base(BaseDimension::Length),
            vec![
                UnitDefinition::new(UnitId::from_static("m"), "m", "Metre", 1.0),
                UnitDefinition::new(UnitId::from_static("mm"), "mm", "Millimetre", 0.001),
                UnitDefinition::new(UnitId::from_static("in"), "in", "Inch", 0.0254),
            ],
        )
    }

    struct Lengths;

    impl Extension for Lengths {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::from_static("test.lengths"),
                name: "Lengths".into(),
                version: SDK_VERSION,
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }
        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            let definition = length();
            registrar.register_type(definition.clone());
            registrar.register_quantity_nodes(&definition, "Test")
        }
    }

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&Lengths).unwrap();
        registry
    }

    fn literal(json: &str) -> Literal {
        serde_json::from_str(json).unwrap()
    }

    fn run(registry: &Registry, node: &str, inputs: Vec<(&'static str, Value)>) -> Value {
        let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
        let inputs: Vec<(PortId, Value)> = inputs
            .into_iter()
            .map(|(port, value)| (PortId::from_static(port), value))
            .collect();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        registered
            .factory
            .create()
            .unwrap()
            .execute(&mut ctx)
            .unwrap();
        outputs.pop().unwrap().1
    }

    fn unit(registry: &Registry, id: &str) -> Value {
        let ty = Type::from(TypeId::from_static("test.length.unit"));
        registry
            .value_from_literal(&Literal::String(id.into()), &ty)
            .unwrap()
    }

    #[test]
    fn a_quantity_type_has_derived_capabilities_and_a_unit_enumeration() {
        let registry = registry();
        let capabilities = registry.capabilities(&LENGTH.into());
        assert!(capabilities.has(Capability::Quantity));
        assert!(capabilities.has(Capability::Comparable));
        assert!(capabilities.has(Capability::Serializable));
        assert!(!capabilities.has(Capability::Numeric));
        assert!(!capabilities.has(Capability::Hashable));
        let units = registry
            .type_def(&TypeId::from_static("test.length.unit"))
            .unwrap();
        let ids: Vec<&str> = units.variants().iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["m", "mm", "in"]);
    }

    #[test]
    fn constants_need_an_explicit_unit_which_is_kept() {
        let registry = registry();
        let ty = Type::from(LENGTH);
        let value = registry
            .value_from_literal(&literal(r#"{"value": 2.5, "unit": "mm"}"#), &ty)
            .unwrap();
        assert_eq!(value.to_string(), "2.5 mm");
        assert_eq!(
            registry.literal_from_value(&value),
            Some(literal(r#"{"value": 2.5, "unit": "mm"}"#))
        );
        let bare = registry
            .value_from_literal(&literal("2.5"), &ty)
            .unwrap_err();
        assert!(bare.to_string().contains("write the unit"), "{bare}");
        let missing = registry
            .value_from_literal(&literal(r#"{"value": 2.5}"#), &ty)
            .unwrap_err();
        assert!(
            missing.to_string().contains("the unit is missing"),
            "{missing}"
        );
        let unknown = registry
            .value_from_literal(&literal(r#"{"value": 2.5, "unit": "deg"}"#), &ty)
            .unwrap_err();
        assert!(unknown.to_string().contains("not a unit"), "{unknown}");
        assert_eq!(unknown.path, "unit");
    }

    #[test]
    fn values_compare_across_units_and_convert() {
        let registry = registry();
        let ty = Type::from(LENGTH);
        let inch = registry
            .value_from_literal(&literal(r#"{"value": 1, "unit": "in"}"#), &ty)
            .unwrap();
        let mm = registry
            .value_from_literal(&literal(r#"{"value": 25.4, "unit": "mm"}"#), &ty)
            .unwrap();
        let more = registry
            .value_from_literal(&literal(r#"{"value": 25.5, "unit": "mm"}"#), &ty)
            .unwrap();
        // Conversion rounds: the base values differ in the last bit.
        let (a, b) = (
            inch.as_quantity().unwrap().base_value(),
            mm.as_quantity().unwrap().base_value(),
        );
        assert!((a - b).abs() < 1e-15);
        assert_eq!(inch.try_eq(&inch.clone()), Some(true));
        assert_eq!(inch.try_eq(&mm), mm.try_eq(&inch));
        assert_eq!(inch.try_cmp(&more), Some(std::cmp::Ordering::Less));
        assert_eq!(more.try_cmp(&inch), Some(std::cmp::Ordering::Greater));

        let number = run(
            &registry,
            "test.length.to_number",
            vec![("value", inch.clone()), ("unit", unit(&registry, "mm"))],
        );
        assert!(matches!(number, Value::Float(v) if (v - 25.4).abs() < 1e-12));
        let converted = run(
            &registry,
            "test.length.convert",
            vec![("value", inch), ("unit", unit(&registry, "mm"))],
        );
        assert_eq!(converted.as_quantity().unwrap().unit_id().as_str(), "mm");
        let made = run(
            &registry,
            "test.length.from_number",
            vec![
                ("number", Value::Float(3.0)),
                ("unit", unit(&registry, "m")),
            ],
        );
        assert_eq!(made.to_string(), "3 m");
    }

    #[test]
    fn a_value_with_a_foreign_unit_fails_the_value_check() {
        let registry = registry();
        let foreign = UnitDefinition::new(UnitId::from_static("ft"), "ft", "Foot", 0.3048);
        let value = Value::quantity(LENGTH, 1.0, &foreign);
        let ty = Type::from(LENGTH);
        let problem = registry.value_check(&ty).check(&value, &ty).unwrap_err();
        assert!(problem.contains("not a unit"), "{problem}");
    }

    #[test]
    fn invalid_quantity_definitions_are_rejected() {
        let mut no_base = length();
        if let TypeKind::Quantity { units, .. } = &mut no_base.kind {
            units.retain(|unit| unit.id.as_str() != "m");
        }
        struct One(TypeDefinition);
        impl Extension for One {
            fn manifest(&self) -> ExtensionManifest {
                Lengths.manifest()
            }
            fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
                registrar.register_type(self.0.clone());
                Ok(())
            }
        }
        let mut registry = Registry::with_core().unwrap();
        let error = registry.load(&One(no_base)).unwrap_err();
        assert!(error.to_string().contains("base unit"), "{error}");

        let mut zero = length();
        if let TypeKind::Quantity { units, .. } = &mut zero.kind {
            units[1].factor = 0.0;
        }
        let error = registry.load(&One(zero)).unwrap_err();
        assert!(error.to_string().contains("positive and finite"), "{error}");
    }

    #[test]
    fn dimensions_of_quantity_types_are_compared() {
        let registry = registry();
        let length: Type = LENGTH.into();
        assert!(registry.dimension_conflict(&length, &length).is_none());
        assert!(
            registry
                .dimension_conflict(&length, &crate::core_types::FLOAT.into())
                .is_none()
        );
    }
}
