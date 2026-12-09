//! Drawings: overlays built in a workflow.
//!
//! A `std.drawing` holds values of any type that has an overlay (geometry,
//! regions, fixtures, other drawings) and the style to draw them with. It is
//! drawn as the overlays of the values it holds
//! ([`OverlayDefinition::composite`]), so nothing here knows a geometry type
//! and an extension's types can be drawn the same way. Styles are plain
//! inputs, so they can come from expressions:
//! `if passed then "green" else "red"`.
//!
//! A drawing is published like any other value; a frontend draws it over an
//! image of its frame. It never changes pixels.

use std::any::Any;

use ov_core::{
    CustomValue, ExecContext, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, OverlayDefinition, OverlayStyle, PortId, Registrar, Type, TypeDefinition,
    TypeId, TypeParameter, TypeVarId, Value, core_types, stateless,
};

pub const DRAWING: TypeId = TypeId::from_static("std.drawing");

const T: TypeVarId = TypeVarId::from_static("t");
const VALUE: PortId = PortId::from_static("value");
const VALUES: PortId = PortId::from_static("values");
const COLOR: PortId = PortId::from_static("color");
const LABEL: PortId = PortId::from_static("label");
const DRAWING_PORT: PortId = PortId::from_static("drawing");

/// Longest label kept.
pub const MAX_LABEL: usize = 200;

/// Colour names accepted besides `#rgb` and `#rrggbb`.
pub const COLOR_NAMES: &[&str] = &[
    "black", "blue", "cyan", "gray", "green", "lime", "magenta", "orange", "purple", "red",
    "white", "yellow",
];

/// Values drawn together in one style.
#[derive(Debug)]
pub struct Drawing {
    pub parts: Vec<Value>,
    pub style: OverlayStyle,
}

impl CustomValue for Drawing {
    fn value_type(&self) -> Type {
        DRAWING.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        let mut text = format!("drawing of {} value(s)", self.parts.len());
        if let Some(color) = &self.style.color {
            text.push_str(&format!(", {color}"));
        }
        if let Some(label) = &self.style.label {
            text.push_str(&format!(", “{label}”"));
        }
        text
    }
    fn inspect(&self) -> Vec<(String, Value)> {
        let mut parts = vec![(
            "values".to_owned(),
            Value::Int(i64::try_from(self.parts.len()).unwrap_or(i64::MAX)),
        )];
        if let Some(color) = &self.style.color {
            parts.push(("color".to_owned(), Value::from(color.as_str())));
        }
        if let Some(label) = &self.style.label {
            parts.push(("label".to_owned(), Value::from(label.as_str())));
        }
        parts
    }
}

/// A colour a frontend can use as given: `#rgb`, `#rrggbb` or one of
/// [`COLOR_NAMES`] (any letter case). The empty string means "no colour".
pub fn check_color(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let lower = text.to_ascii_lowercase();
    let hex = lower.strip_prefix('#').is_some_and(|h| {
        (h.len() == 3 || h.len() == 6) && h.chars().all(|c| c.is_ascii_hexdigit())
    });
    if hex || COLOR_NAMES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err(format!(
            "`{text}` is not a colour: use #rgb, #rrggbb or one of {}",
            COLOR_NAMES.join(", ")
        ))
    }
}

fn style(ctx: &ExecContext<'_>) -> Result<OverlayStyle, NodeError> {
    let color = check_color(&ctx.input::<std::sync::Arc<str>>("color")?)
        .map_err(NodeError::invalid_input)?;
    let label = ctx.input::<std::sync::Arc<str>>("label")?;
    let label = label.trim();
    Ok(OverlayStyle {
        color,
        label: (!label.is_empty()).then(|| label.chars().take(MAX_LABEL).collect()),
    })
}

fn style_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            InputDefinition::new(COLOR, "Colour", core_types::STRING)
                .with_description(
                    "`#rgb`, `#rrggbb` or a colour name; empty keeps the colour of what is drawn. \
                     An expression gives conditional styling.",
                )
                .with_default(Literal::String(String::new())),
        )
        .with_input(
            InputDefinition::new(LABEL, "Label", core_types::STRING)
                .with_description("Text drawn next to it; empty for none.")
                .with_default(Literal::String(String::new())),
        )
        .with_output(OutputDefinition::new(DRAWING_PORT, "Drawing", DRAWING))
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::new(
        DRAWING,
        "Drawing",
        "Values drawn over an image in one style, made with the Draw nodes. Published like \
             any value; it never changes pixels.",
    ));
    r.register_overlay(OverlayDefinition::composite(DRAWING, |value| {
        let Value::Custom(custom) = value else {
            return Err("not a drawing".into());
        };
        let drawing = custom
            .as_any()
            .downcast_ref::<Drawing>()
            .ok_or("not a drawing")?;
        Ok((drawing.parts.clone(), drawing.style.clone()))
    }));
    r.register_node(
        style_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.draw"), "Draw")
                .with_description(
                    "Draws a value that has an overlay (geometry, a region, a fixture, a \
                     drawing) in a colour and with a label. Values without an overlay draw \
                     nothing.",
                )
                .with_category("Overlays")
                .with_type_param(
                    TypeParameter::new(T, "Value").with_description("The type of the value drawn."),
                )
                .with_input(InputDefinition::new(VALUE, "Value", Type::var(T))),
        ),
        stateless(|ctx| {
            let value = ctx.input_value("value")?.clone();
            let style = style(ctx)?;
            ctx.set_output(
                "drawing",
                Value::Custom(std::sync::Arc::new(Drawing {
                    parts: vec![value],
                    style,
                })),
            )
        }),
    );
    r.register_node(
        style_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.merge"), "Merge Drawings")
                .with_description(
                    "One drawing of several: each keeps its own style unless a colour or label \
                     is given here.",
                )
                .with_category("Overlays")
                .with_input(InputDefinition::new(
                    VALUES,
                    "Drawings",
                    Type::list(DRAWING.into()),
                )),
        ),
        stateless(|ctx| {
            let parts = ctx
                .input_value("values")?
                .as_list()
                .map(|list| list.items().to_vec())
                .ok_or_else(|| NodeError::internal("input `values` is not a list"))?;
            let style = style(ctx)?;
            ctx.set_output(
                "drawing",
                Value::Custom(std::sync::Arc::new(Drawing { parts, style })),
            )
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{run_node, run_node_typed};
    use ov_core::{Overlay, Registry, Shape};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&crate::StdExtension).unwrap();
        registry
    }

    fn circle(registry: &Registry) -> Value {
        let literal: Literal =
            serde_json::from_str(r#"{"center": {"x": 3, "y": 4}, "radius": 2}"#).unwrap();
        registry
            .value_from_literal(&literal, &TypeId::from_static("std.circle").into())
            .unwrap()
    }

    fn drawn(registry: &Registry, value: &Value) -> Vec<Overlay> {
        registry.overlays_of(value).unwrap()
    }

    #[test]
    fn colours_are_checked() {
        assert_eq!(check_color("").unwrap(), None);
        assert_eq!(check_color(" Green ").unwrap().as_deref(), Some("green"));
        assert_eq!(check_color("#0F0").unwrap().as_deref(), Some("#0f0"));
        assert_eq!(check_color("#00ff00").unwrap().as_deref(), Some("#00ff00"));
        for bad in ["#00ff0", "url(x)", "rgb(0,0,0)", "gren", "#ggg"] {
            assert!(check_color(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_drawing_is_drawn_as_its_value_restyled_without_handles() {
        let registry = registry();
        let value = circle(&registry);
        let plain = drawn(&registry, &value);
        assert_eq!(plain.len(), 1);
        assert!(plain[0].style.is_none());

        let outputs = run_node_typed(
            "std.draw",
            &[
                ("value", value.clone()),
                ("color", Value::from("Red")),
                ("label", Value::from("  ⌀ 4.0 mm  ")),
            ],
            &[],
        )
        .unwrap();
        let drawing = &outputs[0].1;
        assert_eq!(drawing.value_type(), Type::from(DRAWING));
        let styled = drawn(&registry, drawing);
        assert_eq!(styled.len(), 1);
        assert_eq!(styled[0].shapes, plain[0].shapes);
        assert_eq!(styled[0].frame, plain[0].frame);
        assert!(styled[0].handles.is_empty(), "a drawing is not edited");
        assert_eq!(
            styled[0].style,
            Some(OverlayStyle {
                color: Some("red".into()),
                label: Some("⌀ 4.0 mm".into()),
            })
        );

        // Merged: the outer colour wins, the inner label stays.
        let list = Value::list(DRAWING.into(), vec![drawing.clone(), drawing.clone()]).unwrap();
        let merged = run_node(
            "std.draw.merge",
            &[("values", list), ("color", Value::from("#00ff00"))],
        )
        .unwrap();
        let styled = drawn(&registry, &merged[0].1);
        assert_eq!(styled.len(), 2);
        assert!(styled.iter().all(|o| o.style
            == Some(OverlayStyle {
                color: Some("#00ff00".into()),
                label: Some("⌀ 4.0 mm".into()),
            })));
        assert!(matches!(styled[0].shapes[0], Shape::Circle { .. }));
    }

    #[test]
    fn a_wrong_colour_is_an_invalid_input_and_a_value_without_overlay_draws_nothing() {
        let registry = registry();
        let error = run_node_typed(
            "std.draw",
            &[
                ("value", circle(&registry)),
                ("color", Value::from("javascript:")),
            ],
            &[],
        )
        .unwrap_err();
        assert_eq!(error.kind.code(), "invalid_input");
        let outputs = run_node_typed("std.draw", &[("value", Value::Int(3))], &[]).unwrap();
        assert!(drawn(&registry, &outputs[0].1).is_empty());
    }
}
