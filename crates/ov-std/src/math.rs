//! Arithmetic and comparison nodes on `core.float`.

use ov_core::{
    InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId, Registrar,
    core_types, stateless,
};

const A: PortId = PortId::from_static("a");
const B: PortId = PortId::from_static("b");
const RESULT: PortId = PortId::from_static("result");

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
