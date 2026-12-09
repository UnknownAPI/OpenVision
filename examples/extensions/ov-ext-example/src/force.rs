//! A quantity type contributed by a third party.
//!
//! The standard library has no forces. This module registers one — its
//! dimension and units as data — and gets, from the SDK alone, constants
//! with explicit units, compile-time dimension checks, the unit enumeration
//! and the conversion nodes, and every generic quantity node of any loaded
//! extension. Nothing in the engine or the frontends knows `example.force`.

use ov_core::{
    BaseDimension, Dimension, InputDefinition, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PortId, Registrar, RegistryError, TypeDefinition, TypeId, UnitDefinition,
    UnitId, core_types, stateless,
};

/// A force (base unit: newton).
pub const FORCE: TypeId = TypeId::from_static("example.force");

const CATEGORY: &str = "Quantities/Example";

pub fn force_type() -> TypeDefinition {
    let unit = |id: &'static str, symbol: &str, name: &str, factor: f64| {
        UnitDefinition::new(UnitId::from_static(id), symbol, name, factor)
    };
    TypeDefinition::quantity(
        FORCE,
        "Force",
        "A force, for example the press-fit force of a component.",
        Dimension::new([
            (BaseDimension::Mass, 1),
            (BaseDimension::Length, 1),
            (BaseDimension::Time, -2),
        ]),
        vec![
            unit("n", "N", "Newton", 1.0),
            unit("kn", "kN", "Kilonewton", 1e3),
            // The international avoirdupois pound-force, exactly.
            unit("lbf", "lbf", "Pound-force", 4.448_221_615_260_5),
        ],
    )
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let force = force_type();
    r.register_type(force.clone());
    r.register_quantity_nodes(&force, CATEGORY)?;
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.force.within_limit"),
            "Force Within Limit",
        )
        .with_description(
            "Whether a measured force does not exceed the permitted maximum, whatever units \
             either is given in.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("force"),
            "Force",
            FORCE,
        ))
        .with_input(InputDefinition::new(
            PortId::from_static("limit"),
            "Limit",
            FORCE,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("ok"),
            "Within Limit",
            core_types::BOOL,
        )),
        stateless(|ctx| {
            let (force, limit) = (ctx.input_value("force")?, ctx.input_value("limit")?);
            let order = force
                .try_cmp(limit)
                .ok_or_else(|| NodeError::internal("forces of different types"))?;
            ctx.set_output("ok", order != std::cmp::Ordering::Greater)
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ov_core::{CancellationToken, Capability, ExecContext, Literal, Registry, Type, Value};

    use crate::ExampleExtension;

    use super::*;

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        registry
    }

    fn force(registry: &Registry, value: f64, unit: &str) -> Value {
        let literal = Literal::Map(
            [
                ("value".to_owned(), Literal::Float(value)),
                ("unit".to_owned(), Literal::String(unit.into())),
            ]
            .into(),
        );
        registry
            .value_from_literal(&literal, &Type::from(FORCE))
            .unwrap()
    }

    #[test]
    fn a_third_party_quantity_has_units_conversions_and_dimension() {
        let registry = registry();
        assert!(
            registry
                .capabilities(&FORCE.into())
                .has(Capability::Quantity)
        );
        let definition = registry.type_def(&FORCE).unwrap();
        assert_eq!(
            definition.dimension().unwrap().to_string(),
            "length·mass·time^-2"
        );
        for node in ["from_number", "to_number", "convert"] {
            let id = NodeTypeId::new(format!("example.force.{node}")).unwrap();
            assert!(registry.node(&id).is_some(), "{id}");
        }
        let kn = force(&registry, 1.5, "kn");
        assert_eq!(kn.as_quantity().unwrap().base_value(), 1500.0);
    }

    #[test]
    fn a_limit_is_compared_across_units() {
        let registry = registry();
        let node = registry
            .node(&NodeTypeId::from_static("example.force.within_limit"))
            .unwrap();
        let check = |measured: (f64, &str), limit: (f64, &str)| {
            let inputs = vec![
                (
                    PortId::from_static("force"),
                    force(&registry, measured.0, measured.1),
                ),
                (
                    PortId::from_static("limit"),
                    force(&registry, limit.0, limit.1),
                ),
            ];
            let mut outputs = Vec::new();
            let cancel = CancellationToken::new();
            let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
            node.factory.create().unwrap().execute(&mut ctx).unwrap();
            matches!(outputs[0].1, Value::Bool(true))
        };
        assert!(check((900.0, "n"), (1.0, "kn")));
        // 250 lbf is about 1.11 kN.
        assert!(!check((250.0, "lbf"), (1.0, "kn")));
    }
}
