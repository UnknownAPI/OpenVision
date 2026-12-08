//! Arithmetic and comparison nodes on `core.float`.

use ov_core::{
    InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId, Registrar,
    core_types, stateless,
};

const A: PortId = PortId::from_static("a");
const B: PortId = PortId::from_static("b");
const RESULT: PortId = PortId::from_static("result");
const VALUE: PortId = PortId::from_static("value");
const LOW: PortId = PortId::from_static("low");
const HIGH: PortId = PortId::from_static("high");

/// Converts an integral float to an integer, refusing values an `i64`
/// cannot represent instead of saturating silently.
fn to_int(value: f64) -> Result<i64, NodeError> {
    // -2^63 is exactly representable; 2^63 is the first value out of range.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    if value.is_finite() && (-LIMIT..LIMIT).contains(&value) {
        #[allow(clippy::cast_possible_truncation)]
        Ok(value as i64)
    } else {
        Err(NodeError::processing(format!(
            "{value} cannot be represented as an integer"
        )))
    }
}

fn binary(
    id: &'static str,
    name: &str,
    description: &str,
    output: ov_core::TypeId,
) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category("Math")
        .with_input(InputDefinition::new(A, "A", core_types::FLOAT))
        .with_input(InputDefinition::new(B, "B", core_types::FLOAT))
        .with_output(OutputDefinition::new(RESULT, "Result", output))
}

fn arithmetic(
    registrar: &mut Registrar,
    id: &'static str,
    name: &str,
    description: &str,
    op: fn(f64, f64) -> Result<f64, NodeError>,
) {
    registrar.register_node(
        binary(id, name, description, core_types::FLOAT),
        stateless(move |ctx| {
            let result = op(ctx.input("a")?, ctx.input("b")?)?;
            ctx.set_output("result", result)
        }),
    );
}

fn comparison(
    registrar: &mut Registrar,
    id: &'static str,
    name: &str,
    description: &str,
    op: fn(f64, f64) -> bool,
) {
    registrar.register_node(
        binary(id, name, description, core_types::BOOL),
        stateless(move |ctx| {
            let result = op(ctx.input("a")?, ctx.input("b")?);
            ctx.set_output("result", result)
        }),
    );
}

pub fn register(registrar: &mut Registrar) {
    arithmetic(registrar, "std.math.add", "Add", "A + B.", |a, b| Ok(a + b));
    arithmetic(
        registrar,
        "std.math.subtract",
        "Subtract",
        "A − B.",
        |a, b| Ok(a - b),
    );
    arithmetic(
        registrar,
        "std.math.multiply",
        "Multiply",
        "A × B.",
        |a, b| Ok(a * b),
    );
    arithmetic(
        registrar,
        "std.math.divide",
        "Divide",
        "A ÷ B. Fails when B is zero.",
        |a, b| {
            if b == 0.0 {
                Err(NodeError::processing("division by zero"))
            } else {
                Ok(a / b)
            }
        },
    );
    arithmetic(
        registrar,
        "std.math.min",
        "Minimum",
        "The smaller of A and B.",
        |a, b| Ok(a.min(b)),
    );
    arithmetic(
        registrar,
        "std.math.max",
        "Maximum",
        "The larger of A and B.",
        |a, b| Ok(a.max(b)),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.math.abs"), "Absolute Value")
            .with_description("The magnitude of the value.")
            .with_category("Math")
            .with_input(InputDefinition::new(VALUE, "Value", core_types::FLOAT))
            .with_output(OutputDefinition::new(RESULT, "Result", core_types::FLOAT)),
        stateless(|ctx| {
            let value: f64 = ctx.input("value")?;
            ctx.set_output("result", value.abs())
        }),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.math.clamp"), "Clamp")
            .with_description(
                "The value limited to the range from Low to High. Fails when Low is greater \
                 than High or a bound is not a number.",
            )
            .with_category("Math")
            .with_input(InputDefinition::new(VALUE, "Value", core_types::FLOAT))
            .with_input(InputDefinition::new(LOW, "Low", core_types::FLOAT))
            .with_input(InputDefinition::new(HIGH, "High", core_types::FLOAT))
            .with_output(OutputDefinition::new(RESULT, "Result", core_types::FLOAT)),
        stateless(|ctx| {
            let (value, low, high): (f64, f64, f64) =
                (ctx.input("value")?, ctx.input("low")?, ctx.input("high")?);
            if low.is_nan() || high.is_nan() || low > high {
                return Err(NodeError::invalid_input(format!(
                    "invalid range: low {low}, high {high}"
                )));
            }
            ctx.set_output("result", value.clamp(low, high))
        }),
    );
    for (id, name, description, op) in [
        (
            "std.math.round",
            "Round",
            "The nearest integer; halves round away from zero. Fails when the value is \
             not finite or outside the integer range.",
            f64::round as fn(f64) -> f64,
        ),
        (
            "std.math.floor",
            "Floor",
            "The largest integer not above the value.",
            f64::floor as fn(f64) -> f64,
        ),
        (
            "std.math.ceil",
            "Ceiling",
            "The smallest integer not below the value.",
            f64::ceil as fn(f64) -> f64,
        ),
    ] {
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static(id), name)
                .with_description(description)
                .with_category("Math")
                .with_input(InputDefinition::new(VALUE, "Value", core_types::FLOAT))
                .with_output(OutputDefinition::new(RESULT, "Result", core_types::INT)),
            stateless(move |ctx| {
                let value: f64 = ctx.input("value")?;
                ctx.set_output("result", to_int(op(value))?)
            }),
        );
    }
    comparison(
        registrar,
        "std.math.less_than",
        "Less Than",
        "A < B.",
        |a, b| a < b,
    );
    comparison(
        registrar,
        "std.math.less_or_equal",
        "Less or Equal",
        "A ≤ B.",
        |a, b| a <= b,
    );
    comparison(
        registrar,
        "std.math.greater_than",
        "Greater Than",
        "A > B.",
        |a, b| a > b,
    );
    comparison(
        registrar,
        "std.math.greater_or_equal",
        "Greater or Equal",
        "A ≥ B.",
        |a, b| a >= b,
    );
}

#[cfg(test)]
mod tests {
    use ov_core::{NodeErrorKind, Value};

    use crate::test_support::{output, run_node};

    fn float(node: &'static str, a: f64, b: f64) -> f64 {
        let outputs = run_node(node, &[("a", Value::Float(a)), ("b", Value::Float(b))]).unwrap();
        match output(&outputs, "result") {
            Value::Float(v) => v,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn boolean(node: &'static str, a: f64, b: f64) -> bool {
        let outputs = run_node(node, &[("a", Value::Float(a)), ("b", Value::Float(b))]).unwrap();
        match output(&outputs, "result") {
            Value::Bool(v) => v,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn unary(node: &'static str, value: f64) -> Result<Value, ov_core::NodeError> {
        run_node(node, &[("value", Value::Float(value))]).map(|outputs| output(&outputs, "result"))
    }

    #[test]
    fn min_max_abs_and_clamp() {
        assert_eq!(float("std.math.min", 2.0, -3.0), -3.0);
        assert_eq!(float("std.math.max", 2.0, -3.0), 2.0);
        assert!(matches!(unary("std.math.abs", -2.5).unwrap(), Value::Float(v) if v == 2.5));
        let clamp = |value: f64, low: f64, high: f64| {
            run_node(
                "std.math.clamp",
                &[
                    ("value", Value::Float(value)),
                    ("low", Value::Float(low)),
                    ("high", Value::Float(high)),
                ],
            )
            .map(|outputs| output(&outputs, "result"))
        };
        assert!(matches!(clamp(5.0, 0.0, 1.0).unwrap(), Value::Float(v) if v == 1.0));
        assert!(matches!(clamp(-5.0, 0.0, 1.0).unwrap(), Value::Float(v) if v == 0.0));
        assert!(matches!(clamp(0.5, 0.0, 1.0).unwrap(), Value::Float(v) if v == 0.5));
        assert_eq!(
            clamp(0.5, 1.0, 0.0).unwrap_err().kind,
            NodeErrorKind::InvalidInput
        );
        assert_eq!(
            clamp(0.5, f64::NAN, 1.0).unwrap_err().kind,
            NodeErrorKind::InvalidInput
        );
    }

    #[test]
    fn rounding_produces_integers_or_fails() {
        assert!(matches!(
            unary("std.math.round", 2.5).unwrap(),
            Value::Int(3)
        ));
        assert!(matches!(
            unary("std.math.round", -2.5).unwrap(),
            Value::Int(-3)
        ));
        assert!(matches!(
            unary("std.math.floor", -0.5).unwrap(),
            Value::Int(-1)
        ));
        assert!(matches!(
            unary("std.math.ceil", 0.2).unwrap(),
            Value::Int(1)
        ));
        for bad in [f64::NAN, f64::INFINITY, 1e300, -1e300] {
            assert_eq!(
                unary("std.math.round", bad).unwrap_err().kind,
                NodeErrorKind::Processing
            );
        }
        assert!(matches!(
            unary("std.math.floor", -9_223_372_036_854_775_808.0).unwrap(),
            Value::Int(i64::MIN)
        ));
        assert!(unary("std.math.floor", 9_223_372_036_854_775_808.0).is_err());
    }

    #[test]
    fn arithmetic() {
        assert_eq!(float("std.math.add", 2.0, 3.5), 5.5);
        assert_eq!(float("std.math.subtract", 2.0, 3.5), -1.5);
        assert_eq!(float("std.math.multiply", 2.0, 3.5), 7.0);
        assert_eq!(float("std.math.divide", 7.0, 2.0), 3.5);
    }

    #[test]
    fn division_by_zero_is_a_processing_error() {
        let error = run_node(
            "std.math.divide",
            &[("a", Value::Float(1.0)), ("b", Value::Float(0.0))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Processing);
    }

    #[test]
    fn comparisons() {
        assert!(boolean("std.math.less_than", 1.0, 2.0));
        assert!(!boolean("std.math.less_than", 2.0, 2.0));
        assert!(boolean("std.math.less_or_equal", 2.0, 2.0));
        assert!(boolean("std.math.greater_than", 3.0, 2.0));
        assert!(boolean("std.math.greater_or_equal", 2.0, 2.0));
        assert!(!boolean("std.math.greater_or_equal", 1.0, 2.0));
    }
}
