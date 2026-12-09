//! Nodes that fail a run on purpose: the conditions a workflow states
//! about its own data.
//!
//! Their failures are of kinds a workflow may handle, so a `try` around
//! them can fall back. Without one the run is invalid, which is different
//! from a rejected part: use these for "this cannot be judged", not for
//! "this part is bad".

use ov_core::{
    InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, Type, TypeParameter, TypeVarId, core_types, stateless,
};

const T: TypeVarId = TypeVarId::from_static("t");
const CONDITION: PortId = PortId::from_static("condition");
const MESSAGE: PortId = PortId::from_static("message");
const VALUE: PortId = PortId::from_static("value");
const PASSED: PortId = PortId::from_static("passed");

fn message(default: &str) -> InputDefinition {
    InputDefinition::new(MESSAGE, "Message", core_types::STRING)
        .with_description("What the failure says.")
        .with_default(Literal::String(default.into()))
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.control.assert"), "Assert")
            .with_description(
                "Fails with the message when the condition is false (an invalid-input \
                 failure). Otherwise Passed is true; order other nodes after this one to \
                 make them depend on the condition.",
            )
            .with_category("Control flow")
            .with_input(InputDefinition::new(
                CONDITION,
                "Condition",
                core_types::BOOL,
            ))
            .with_input(message("the assertion does not hold"))
            .with_output(OutputDefinition::new(PASSED, "Passed", core_types::BOOL)),
        stateless(|ctx| {
            if !ctx.input::<bool>("condition")? {
                let message: std::sync::Arc<str> = ctx.input("message")?;
                return Err(NodeError::invalid_input(message.to_string()));
            }
            ctx.set_output("passed", true)
        }),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.control.require"),
            "Require That",
        )
        .with_description(
            "Passes the value on when the condition is true and fails with the message \
                 when it is false (an invalid-input failure). Whatever uses the value can \
                 rely on the condition.",
        )
        .with_category("Control flow")
        .with_type_param(TypeParameter::new(T, "Value").with_description("The type of the value."))
        .with_input(InputDefinition::new(
            CONDITION,
            "Condition",
            core_types::BOOL,
        ))
        .with_input(InputDefinition::new(VALUE, "Value", Type::var(T)))
        .with_input(message("the requirement is not met"))
        .with_output(OutputDefinition::new(VALUE, "Value", Type::var(T))),
        stateless(|ctx| {
            if !ctx.input::<bool>("condition")? {
                let message: std::sync::Arc<str> = ctx.input("message")?;
                return Err(NodeError::invalid_input(message.to_string()));
            }
            let value = ctx.input_value("value")?.clone();
            ctx.set_output("value", value)
        }),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.control.fail"), "Fail")
            .with_description(
                "Always fails with the message (a processing failure) and never produces \
                 its output. For the branch of an If or Match that must not be reached: \
                 the output has the type the branch has to produce.",
            )
            .with_category("Control flow")
            .with_type_param(TypeParameter::new(T, "Value").with_description(
                "The type of the value the node stands in for. Bind Like to a value of \
                 that type.",
            ))
            .with_input(message("this must not be reached"))
            .with_input(
                InputDefinition::new(PortId::from_static("like"), "Like", Type::var(T))
                    .with_description("Any value of the type the output should have."),
            )
            .with_output(OutputDefinition::new(VALUE, "Value", Type::var(T))),
        stateless(|ctx| {
            let message: std::sync::Arc<str> = ctx.input("message")?;
            Err(NodeError::processing(message.to_string()))
        }),
    );
}

#[cfg(test)]
mod tests {
    use ov_core::{NodeErrorKind, Type, Value, core_types};

    use crate::test_support::{output, run_node, run_node_typed};

    #[test]
    fn assert_passes_or_fails_with_its_message() {
        let outputs = run_node("std.control.assert", &[("condition", Value::Bool(true))]).unwrap();
        assert!(matches!(output(&outputs, "passed"), Value::Bool(true)));
        let error = run_node(
            "std.control.assert",
            &[
                ("condition", Value::Bool(false)),
                ("message", Value::from("no part in view".to_owned())),
            ],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
        assert_eq!(error.message, "no part in view");
        assert!(error.kind.is_recoverable());
        // Without a message it still says something.
        let error =
            run_node("std.control.assert", &[("condition", Value::Bool(false))]).unwrap_err();
        assert_eq!(error.message, "the assertion does not hold");
    }

    #[test]
    fn require_passes_the_value_on_only_when_the_condition_holds() {
        let types = [("value", Type::from(core_types::INT))];
        let outputs = run_node_typed(
            "std.control.require",
            &[("condition", Value::Bool(true)), ("value", Value::Int(7))],
            &types,
        )
        .unwrap();
        assert!(matches!(output(&outputs, "value"), Value::Int(7)));
        let error = run_node_typed(
            "std.control.require",
            &[("condition", Value::Bool(false)), ("value", Value::Int(7))],
            &types,
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
        assert_eq!(error.message, "the requirement is not met");
    }

    #[test]
    fn fail_always_fails() {
        let types = [("value", Type::from(core_types::FLOAT))];
        let error = run_node_typed(
            "std.control.fail",
            &[
                ("like", Value::Float(0.0)),
                ("message", Value::from("unknown mode".to_owned())),
            ],
            &types,
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Processing);
        assert_eq!(error.message, "unknown mode");
        assert!(error.kind.is_recoverable());
    }
}
