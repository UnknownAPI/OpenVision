//! Boolean logic nodes, and generic comparison and selection.

use ov_core::{
    Capability, InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, Type, TypeParameter, TypeVarId, core_types, stateless,
};

const T: TypeVarId = TypeVarId::from_static("t");
const CONDITION: PortId = PortId::from_static("condition");
const IF_TRUE: PortId = PortId::from_static("if_true");
const IF_FALSE: PortId = PortId::from_static("if_false");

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
    binary(
        registrar,
        "std.logic.xor",
        "Exclusive Or",
        "True when exactly one input is true.",
        |a, b| a != b,
    );
    for (id, name, description, negate) in [
        (
            "std.logic.equal",
            "Equal",
            "True when A and B are the same value. Works for every type that can be \
             compared for equality; an integer and a float are compared as floats.",
            false,
        ),
        (
            "std.logic.not_equal",
            "Not Equal",
            "True when A and B differ.",
            true,
        ),
    ] {
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static(id), name)
                .with_description(description)
                .with_category("Logic")
                .with_type_param(
                    TypeParameter::new(T, "Value")
                        .with_description("The type of the two values.")
                        .with_constraint(Capability::Equatable),
                )
                .with_input(InputDefinition::new(A, "A", Type::var(T)))
                .with_input(InputDefinition::new(B, "B", Type::var(T)))
                .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
            stateless(move |ctx| {
                let equal = ctx
                    .input_value("a")?
                    .try_eq(ctx.input_value("b")?)
                    .ok_or_else(|| NodeError::internal("the values cannot be compared"))?;
                ctx.set_output("result", equal != negate)
            }),
        );
    }
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.logic.select"), "Select")
            .with_description(
                "If True when the condition holds, otherwise If False. Both inputs are \
                 always computed: this chooses between two values, it does not skip work.",
            )
            .with_category("Logic")
            .with_type_param(
                TypeParameter::new(T, "Value").with_description("The type of the value."),
            )
            .with_input(InputDefinition::new(
                CONDITION,
                "Condition",
                core_types::BOOL,
            ))
            .with_input(InputDefinition::new(IF_TRUE, "If True", Type::var(T)))
            .with_input(InputDefinition::new(IF_FALSE, "If False", Type::var(T)))
            .with_output(OutputDefinition::new(RESULT, "Result", Type::var(T))),
        stateless(|ctx| {
            let condition: bool = ctx.input("condition")?;
            let chosen = if condition { "if_true" } else { "if_false" };
            let value = ctx.input_value(chosen)?.clone();
            ctx.set_output("result", value)
        }),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.value.identity"), "Value")
            .with_description(
                "Passes its input through unchanged. Gives a constant, a variable or an \
                 expression an output port, so that it can be inspected or published.",
            )
            .with_category("Value")
            .with_type_param(
                TypeParameter::new(T, "Value").with_description("The type of the value."),
            )
            .with_input(InputDefinition::new(VALUE, "Value", Type::var(T)))
            .with_output(OutputDefinition::new(RESULT, "Result", Type::var(T))),
        stateless(|ctx| {
            let value = ctx.input_value("value")?.clone();
            ctx.set_output("result", value)
        }),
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
        assert!(binary("std.logic.xor", true, false));
        assert!(!binary("std.logic.xor", true, true));
    }

    fn result(node: &'static str, inputs: &[(&'static str, Value)]) -> Value {
        let types = [("result", inputs[inputs.len() - 1].1.value_type())];
        let outputs = crate::test_support::run_node_typed(node, inputs, &types).unwrap();
        output(&outputs, "result")
    }

    #[test]
    fn equality_is_structural_for_any_equatable_type() {
        let text = |s: &str| Value::String(s.into());
        let list = |items: &[i64]| {
            Value::list(
                ov_core::core_types::INT.into(),
                items.iter().copied().map(Value::Int).collect(),
            )
            .unwrap()
        };
        let equal = |a: Value, b: Value| {
            let outputs = run_node("std.logic.equal", &[("a", a), ("b", b)]).unwrap();
            matches!(output(&outputs, "result"), Value::Bool(true))
        };
        assert!(equal(text("a"), text("a")));
        assert!(!equal(text("a"), text("b")));
        assert!(equal(list(&[1, 2]), list(&[1, 2])));
        assert!(!equal(list(&[1, 2]), list(&[2, 1])));
        let outputs = run_node(
            "std.logic.not_equal",
            &[("a", Value::Int(1)), ("b", Value::Int(2))],
        )
        .unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Bool(true)));
    }

    #[test]
    fn select_passes_one_of_two_values_of_any_type() {
        let pick = |condition: bool| {
            result(
                "std.logic.select",
                &[
                    ("condition", Value::Bool(condition)),
                    ("if_true", Value::String("yes".into())),
                    ("if_false", Value::String("no".into())),
                ],
            )
        };
        assert!(matches!(pick(true), Value::String(s) if &*s == "yes"));
        assert!(matches!(pick(false), Value::String(s) if &*s == "no"));
    }
}
