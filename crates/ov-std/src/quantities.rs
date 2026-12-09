//! Physical quantities: the standard quantity types and the generic nodes
//! that compute with any quantity.
//!
//! The types are ordinary registrations (ADR 0021): another extension can
//! define its own quantity types, and every node here works with them,
//! because the nodes are constrained by the `quantity` capability, not by
//! a type identifier.

use std::sync::Arc;

use ov_core::{
    BaseDimension, Capability, Dimension, ExecContext, InputDefinition, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PortId, QuantityValue, Registrar, RegistryError, Type,
    TypeDefinition, TypeId, TypeParameter, TypeVarId, UnitDefinition, UnitId, Value, core_types,
    stateless,
};

/// Lengths in the physical world (base unit: metre).
pub const LENGTH: TypeId = TypeId::from_static("std.length");
/// Areas in the physical world (base unit: square metre).
pub const AREA: TypeId = TypeId::from_static("std.area");
/// Plane angles (base unit: radian).
pub const ANGLE: TypeId = TypeId::from_static("std.angle");
/// Durations (base unit: second).
pub const TIME: TypeId = TypeId::from_static("std.time");
/// Distances measured in an image, in pixels.
pub const PIXEL_LENGTH: TypeId = TypeId::from_static("std.pixel_length");
/// Areas measured in an image, in square pixels.
pub const PIXEL_AREA: TypeId = TypeId::from_static("std.pixel_area");

const CATEGORY: &str = "Quantities";

const A: PortId = PortId::from_static("a");
const B: PortId = PortId::from_static("b");
const VALUE: PortId = PortId::from_static("value");
const FACTOR: PortId = PortId::from_static("factor");
const DIVISOR: PortId = PortId::from_static("divisor");
const RESULT: PortId = PortId::from_static("result");

pub(crate) fn unit(id: &'static str, symbol: &str, name: &str, factor: f64) -> UnitDefinition {
    UnitDefinition::new(UnitId::from_static(id), symbol, name, factor)
}

/// The quantity types `ov-std` registers, in registration order.
pub fn quantity_types() -> Vec<TypeDefinition> {
    use BaseDimension::{Angle, Length, Pixel, Time};
    vec![
        TypeDefinition::quantity(
            LENGTH,
            "Length",
            "A physical length or distance.",
            Dimension::base(Length),
            vec![
                unit("m", "m", "Metre", 1.0),
                unit("cm", "cm", "Centimetre", 1e-2),
                unit("mm", "mm", "Millimetre", 1e-3),
                unit("um", "µm", "Micrometre", 1e-6),
                unit("nm", "nm", "Nanometre", 1e-9),
                unit("in", "in", "Inch", 0.0254),
            ],
        ),
        TypeDefinition::quantity(
            AREA,
            "Area",
            "A physical area.",
            Dimension::new([(Length, 2)]),
            vec![
                unit("m2", "m²", "Square Metre", 1.0),
                unit("cm2", "cm²", "Square Centimetre", 1e-4),
                unit("mm2", "mm²", "Square Millimetre", 1e-6),
                unit("um2", "µm²", "Square Micrometre", 1e-12),
            ],
        ),
        TypeDefinition::quantity(
            ANGLE,
            "Angle",
            "A plane angle.",
            Dimension::base(Angle),
            vec![
                unit("rad", "rad", "Radian", 1.0),
                unit("deg", "°", "Degree", std::f64::consts::PI / 180.0),
                unit("mrad", "mrad", "Milliradian", 1e-3),
            ],
        ),
        TypeDefinition::quantity(
            TIME,
            "Time",
            "A duration.",
            Dimension::base(Time),
            vec![
                unit("s", "s", "Second", 1.0),
                unit("ms", "ms", "Millisecond", 1e-3),
                unit("us", "µs", "Microsecond", 1e-6),
                unit("min", "min", "Minute", 60.0),
            ],
        ),
        TypeDefinition::quantity(
            PIXEL_LENGTH,
            "Pixel Length",
            "A distance measured in an image. Not a physical length: converting it needs a \
             calibration.",
            Dimension::base(Pixel),
            vec![unit("px", "px", "Pixel", 1.0)],
        ),
        TypeDefinition::quantity(
            PIXEL_AREA,
            "Pixel Area",
            "An area measured in an image, in square pixels.",
            Dimension::new([(Pixel, 2)]),
            vec![unit("px2", "px²", "Square Pixel", 1.0)],
        ),
    ]
}

/// A value of `ANGLE`, for nodes that produce angles.
pub(crate) fn angle_value(radians: f64) -> Value {
    let rad = unit("rad", "rad", "Radian", 1.0);
    Value::quantity(ANGLE, radians, &rad)
}

/// An angle given in radians, written in degrees (for values people read).
pub(crate) fn degrees_value(radians: f64) -> Value {
    let deg = unit("deg", "°", "Degree", std::f64::consts::PI / 180.0);
    Value::quantity(ANGLE, radians.to_degrees(), &deg)
}

/// The magnitude in radians of an input of type `ANGLE`.
pub(crate) fn input_radians(ctx: &ExecContext<'_>, port: &str) -> Result<f64, NodeError> {
    ctx.input_value(port)?
        .as_quantity()
        .map(QuantityValue::base_value)
        .ok_or_else(|| NodeError::internal(format!("input `{port}` is not an angle")))
}

pub(crate) fn q() -> Type {
    Type::var(TypeVarId::from_static("q"))
}

pub(crate) fn quantity_param() -> TypeParameter {
    TypeParameter::new(TypeVarId::from_static("q"), "Quantity")
        .with_constraint(Capability::Quantity)
        .with_description("Any quantity type, e.g. a length or an angle.")
}

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
        .with_type_param(quantity_param())
}

fn quantity<'a>(ctx: &'a ExecContext<'_>, port: &str) -> Result<&'a QuantityValue, NodeError> {
    ctx.input_value(port)?
        .as_quantity()
        .ok_or_else(|| NodeError::internal(format!("input `{port}` is not a quantity")))
}

fn output(ctx: &mut ExecContext<'_>, value: QuantityValue) -> Result<(), NodeError> {
    if !value.magnitude().is_finite() {
        return Err(NodeError::processing("the result is not a finite number"));
    }
    ctx.set_output("result", Value::Quantity(Arc::new(value)))
}

/// `b` in the unit of `a`; both have the type the engine resolved for `q`.
fn in_unit_of(a: &QuantityValue, b: &QuantityValue) -> Result<f64, NodeError> {
    a.magnitude_of(b)
        .ok_or_else(|| NodeError::internal("the quantities have different types"))
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    for definition in quantity_types() {
        registrar.register_type(definition.clone());
        registrar.register_quantity_nodes(&definition, CATEGORY)?;
    }

    for (id, name, description, subtract) in [
        (
            "std.quantity.add",
            "Add Quantities",
            "A + B, in the unit of A. Both have the same quantity type.",
            false,
        ),
        (
            "std.quantity.subtract",
            "Subtract Quantities",
            "A − B, in the unit of A. Both have the same quantity type.",
            true,
        ),
    ] {
        registrar.register_node(
            node(id, name, description)
                .with_input(InputDefinition::new(A, "A", q()))
                .with_input(InputDefinition::new(B, "B", q()))
                .with_output(OutputDefinition::new(RESULT, "Result", q())),
            stateless(move |ctx| {
                let a = quantity(ctx, "a")?;
                let b = in_unit_of(a, quantity(ctx, "b")?)?;
                let result = if subtract {
                    a.magnitude() - b
                } else {
                    a.magnitude() + b
                };
                let value = a.with_magnitude(result);
                output(ctx, value)
            }),
        );
    }
    registrar.register_node(
        node(
            "std.quantity.scale",
            "Scale Quantity",
            "The quantity multiplied by a plain number, in the same unit.",
        )
        .with_input(InputDefinition::new(VALUE, "Value", q()))
        .with_input(InputDefinition::new(FACTOR, "Factor", core_types::FLOAT))
        .with_output(OutputDefinition::new(RESULT, "Result", q())),
        stateless(|ctx| {
            let factor: f64 = ctx.input("factor")?;
            let value = quantity(ctx, "value")?;
            let value = value.with_magnitude(value.magnitude() * factor);
            output(ctx, value)
        }),
    );
    registrar.register_node(
        node(
            "std.quantity.divide",
            "Divide Quantity",
            "The quantity divided by a plain number, in the same unit. Fails when the divisor \
             is zero.",
        )
        .with_input(InputDefinition::new(VALUE, "Value", q()))
        .with_input(InputDefinition::new(DIVISOR, "Divisor", core_types::FLOAT))
        .with_output(OutputDefinition::new(RESULT, "Result", q())),
        stateless(|ctx| {
            let divisor: f64 = ctx.input("divisor")?;
            if divisor == 0.0 {
                return Err(NodeError::processing("division by zero"));
            }
            let value = quantity(ctx, "value")?;
            let value = value.with_magnitude(value.magnitude() / divisor);
            output(ctx, value)
        }),
    );
    registrar.register_node(
        node(
            "std.quantity.ratio",
            "Quantity Ratio",
            "A ÷ B as a plain number; both have the same quantity type, so the units cancel. \
             Fails when B is zero.",
        )
        .with_input(InputDefinition::new(A, "A", q()))
        .with_input(InputDefinition::new(B, "B", q()))
        .with_output(OutputDefinition::new(RESULT, "Ratio", core_types::FLOAT)),
        stateless(|ctx| {
            let a = quantity(ctx, "a")?;
            let b = in_unit_of(a, quantity(ctx, "b")?)?;
            if b == 0.0 {
                return Err(NodeError::processing("division by zero"));
            }
            let ratio = a.magnitude() / b;
            if !ratio.is_finite() {
                return Err(NodeError::processing("the result is not a finite number"));
            }
            ctx.set_output("result", ratio)
        }),
    );
    registrar.register_node(
        node(
            "std.quantity.abs",
            "Absolute Quantity",
            "The magnitude of the quantity without its sign, in the same unit.",
        )
        .with_input(InputDefinition::new(VALUE, "Value", q()))
        .with_output(OutputDefinition::new(RESULT, "Result", q())),
        stateless(|ctx| {
            let value = quantity(ctx, "value")?;
            let value = value.with_magnitude(value.magnitude().abs());
            output(ctx, value)
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use ov_core::{Literal, Registry, Type, TypeKind};

    use super::*;
    use crate::StdExtension;
    use crate::test_support::{output as out, run_node, run_node_typed};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn value(registry: &Registry, ty: TypeId, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry.value_from_literal(&literal, &ty.into()).unwrap()
    }

    fn run(node: &'static str, ty: TypeId, inputs: &[(&'static str, Value)]) -> Value {
        out(
            &run_node_typed(node, inputs, &[("result", Type::from(ty))]).unwrap(),
            "result",
        )
    }

    #[test]
    fn the_standard_quantities_are_registered_with_consistent_units() {
        let registry = registry();
        for definition in quantity_types() {
            let registered = registry.type_def(&definition.id).unwrap();
            let TypeKind::Quantity {
                base_unit, units, ..
            } = &registered.kind
            else {
                panic!("{} is not a quantity", definition.id);
            };
            assert!(units.iter().any(|u| &u.id == base_unit && u.factor == 1.0));
            assert!(
                registry
                    .capabilities(&definition.id.clone().into())
                    .has(Capability::Quantity)
            );
            // Every quantity gets its unit enumeration and nodes.
            for suffix in ["from_number", "to_number", "convert"] {
                let id = NodeTypeId::new(format!("{}.{suffix}", definition.id)).unwrap();
                assert!(registry.node(&id).is_some(), "{id}");
            }
        }
        // A pixel distance is not a physical length.
        assert!(
            registry
                .dimension_conflict(&PIXEL_LENGTH.into(), &LENGTH.into())
                .is_some()
        );
    }

    #[test]
    fn common_conversions_are_correct() {
        let registry = registry();
        let deg = value(&registry, ANGLE, r#"{"value": 180, "unit": "deg"}"#);
        let rad = deg.as_quantity().unwrap().base_value();
        assert!((rad - std::f64::consts::PI).abs() < 1e-15);
        let inch = value(&registry, LENGTH, r#"{"value": 2, "unit": "in"}"#);
        let mm = registry
            .type_def(&LENGTH)
            .unwrap()
            .unit("mm")
            .unwrap()
            .clone();
        assert!((inch.as_quantity().unwrap().in_unit(&mm) - 50.8).abs() < 1e-12);
        let area = value(&registry, AREA, r#"{"value": 1, "unit": "cm2"}"#);
        let mm2 = registry
            .type_def(&AREA)
            .unwrap()
            .unit("mm2")
            .unwrap()
            .clone();
        assert!((area.as_quantity().unwrap().in_unit(&mm2) - 100.0).abs() < 1e-9);
        let minute = value(&registry, TIME, r#"{"value": 1.5, "unit": "min"}"#);
        assert_eq!(minute.as_quantity().unwrap().base_value(), 90.0);
    }

    #[test]
    fn arithmetic_keeps_the_type_and_the_unit_of_the_first_operand() {
        let registry = registry();
        let a = value(&registry, LENGTH, r#"{"value": 10, "unit": "mm"}"#);
        let b = value(&registry, LENGTH, r#"{"value": 0.5, "unit": "cm"}"#);
        let sum = run(
            "std.quantity.add",
            LENGTH,
            &[("a", a.clone()), ("b", b.clone())],
        );
        assert_eq!(sum.as_quantity().unwrap().unit_id().as_str(), "mm");
        assert!((sum.as_quantity().unwrap().magnitude() - 15.0).abs() < 1e-12);
        let difference = run(
            "std.quantity.subtract",
            LENGTH,
            &[("a", b.clone()), ("b", a.clone())],
        );
        assert!((difference.as_quantity().unwrap().magnitude() + 0.5).abs() < 1e-12);
        assert_eq!(difference.as_quantity().unwrap().unit_id().as_str(), "cm");
        let absolute = run("std.quantity.abs", LENGTH, &[("value", difference)]);
        assert!((absolute.as_quantity().unwrap().magnitude() - 0.5).abs() < 1e-12);

        let scaled = run(
            "std.quantity.scale",
            LENGTH,
            &[("value", a.clone()), ("factor", Value::Float(3.0))],
        );
        assert_eq!(scaled.to_string(), "30 mm");
        let halved = run(
            "std.quantity.divide",
            LENGTH,
            &[("value", a.clone()), ("divisor", Value::Float(4.0))],
        );
        assert_eq!(halved.to_string(), "2.5 mm");
        let ratio = out(
            &run_node("std.quantity.ratio", &[("a", a.clone()), ("b", b)]).unwrap(),
            "result",
        );
        assert!(matches!(ratio, Value::Float(r) if (r - 2.0).abs() < 1e-12));
        let error = run_node(
            "std.quantity.divide",
            &[("value", a), ("divisor", Value::Float(0.0))],
        )
        .unwrap_err();
        assert!(error.message.contains("division by zero"));
    }
}
