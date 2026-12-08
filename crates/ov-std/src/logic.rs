//! Boolean logic nodes.

use ov_core::{
    InputDefinition, NodeDefinition, NodeTypeId, OutputDefinition, PortId, Registrar, core_types,
    stateless,
};

const A: PortId = PortId::from_static("a");
const B: PortId = PortId::from_static("b");
const VALUE: PortId = PortId::from_static("value");
const RESULT: PortId = PortId::from_static("result");

fn binary(
    registrar: &mut Registrar,
    id: &'static str,
    name: &str,
    description: &str,
    op: fn(bool, bool) -> bool,
) {
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static(id), name)
            .with_description(description)
            .with_category("Logic")
            .with_input(InputDefinition::new(A, "A", core_types::BOOL))
            .with_input(InputDefinition::new(B, "B", core_types::BOOL))
            .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
        stateless(move |ctx| {
            let result = op(ctx.input("a")?, ctx.input("b")?);
            ctx.set_output("result", result)
        }),
    );
}

pub fn register(registrar: &mut Registrar) {
    binary(
        registrar,
        "std.logic.and",
        "And",
        "True when both inputs are true.",
        |a, b| a && b,
    );
    binary(
        registrar,
        "std.logic.or",
        "Or",
        "True when at least one input is true.",
        |a, b| a || b,
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.logic.not"), "Not")
            .with_description("Inverts a boolean.")
            .with_category("Logic")
            .with_input(InputDefinition::new(VALUE, "Value", core_types::BOOL))
            .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
        stateless(|ctx| {
            let value: bool = ctx.input("value")?;
            ctx.set_output("result", !value)
        }),
    );
}

#[cfg(test)]
mod tests {
    use ov_core::Value;

    use crate::test_support::{output, run_node};

    fn binary(node: &'static str, a: bool, b: bool) -> bool {
        let outputs = run_node(node, &[("a", Value::Bool(a)), ("b", Value::Bool(b))]).unwrap();
        matches!(output(&outputs, "result"), Value::Bool(true))
    }

    #[test]
    fn truth_tables() {
        assert!(binary("std.logic.and", true, true));
        assert!(!binary("std.logic.and", true, false));
        assert!(binary("std.logic.or", false, true));
        assert!(!binary("std.logic.or", false, false));
        let outputs = run_node("std.logic.not", &[("value", Value::Bool(false))]).unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Bool(true)));
    }
}
