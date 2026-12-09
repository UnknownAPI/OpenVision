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
    CustomValue, ExecContext, InputDefinition, LineStyle, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, Overlay, OverlayDefinition, OverlayStyle, PortId, Registrar,
    Shape, Type, TypeDefinition, TypeId, TypeParameter, TypeVarId, Value, core_types, stateless,
};

use crate::geometry::{Frames, POINT, as_p};

pub const DRAWING: TypeId = TypeId::from_static("std.drawing");
/// Shapes made by an annotation node (a text, a dimension): drawn as they are.
pub const SKETCH: TypeId = TypeId::from_static("std.sketch");

/// Shapes in a frame, as an annotation node made them.
#[derive(Debug)]
pub struct Sketch {
    pub frame: String,
    pub shapes: Vec<Shape>,
}

impl CustomValue for Sketch {
    fn value_type(&self) -> Type {
        SKETCH.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        format!("{} shape(s) in frame {}", self.shapes.len(), self.frame)
    }
}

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

/// Values drawn together in one style; optionally moved into another
/// frame or reduced to shapes or rasters (Transform and Filter Overlays).
#[derive(Debug, Default)]
pub struct Drawing {
    pub parts: Vec<Value>,
    pub style: OverlayStyle,
    pub placement: Option<ov_core::Placement>,
    pub without_shapes: bool,
    pub without_rasters: bool,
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
    let line = LineStyle::parse(&ctx.input::<std::sync::Arc<str>>("line")?)
        .map_err(NodeError::invalid_input)?;
    let fill = ctx.input::<bool>("fill")?;
    Ok(OverlayStyle {
        color,
        label: (!label.is_empty()).then(|| label.chars().take(MAX_LABEL).collect()),
        line,
        fill: fill.then_some(true),
        opacity: None,
    })
}

/// A drawing of shapes in `frame`.
fn sketch(frame: &str, shapes: Vec<Shape>, style: OverlayStyle) -> Value {
    Value::Custom(std::sync::Arc::new(Drawing {
        parts: vec![Value::Custom(std::sync::Arc::new(Sketch {
            frame: frame.to_owned(),
            shapes,
        }))],
        style,
        ..Drawing::default()
    }))
}

/// A length as a dimension shows it: two decimals, no trailing zeros.
fn dimension_text(length: f64) -> String {
    let text = format!("{length:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} px")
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
        .with_input(
            InputDefinition::new(PortId::from_static("line"), "Line", core_types::STRING)
                .with_description(
                    "`solid`, `dashed` or `dotted`; empty keeps the line of what is drawn.",
                )
                .with_default(Literal::String(String::new())),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("fill"), "Fill", core_types::BOOL)
                .with_description(
                    "Fills closed shapes, translucent; off keeps the fill of what is drawn.",
                )
                .with_default(Literal::Bool(false)),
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
    r.register_type(TypeDefinition::new(
        SKETCH,
        "Sketch",
        "Shapes made by an annotation node (text, dimension), drawn as they are. Held by a \
             drawing.",
    ));
    r.register_overlay(OverlayDefinition::new(SKETCH, |value| {
        let Value::Custom(custom) = value else {
            return Err("not a sketch".into());
        };
        let sketch = custom
            .as_any()
            .downcast_ref::<Sketch>()
            .ok_or("not a sketch")?;
        let mut overlay = Overlay::new(sketch.frame.clone());
        overlay.shapes = sketch.shapes.clone();
        Ok(overlay)
    }));
    r.register_overlay(OverlayDefinition::composed(DRAWING, |value| {
        let Value::Custom(custom) = value else {
            return Err("not a drawing".into());
        };
        let drawing = custom
            .as_any()
            .downcast_ref::<Drawing>()
            .ok_or("not a drawing")?;
        Ok(ov_core::Composition {
            parts: drawing.parts.clone(),
            style: drawing.style.clone(),
            placement: drawing.placement.clone(),
            without_shapes: drawing.without_shapes,
            without_rasters: drawing.without_rasters,
        })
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
                    ..Drawing::default()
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
                Value::Custom(std::sync::Arc::new(Drawing {
                    parts,
                    style,
                    ..Drawing::default()
                })),
            )
        }),
    );
    r.register_node(
        style_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.text"), "Draw Text")
                .with_description(
                    "Text at a point of the point's frame: a note, a measured value. The \
                     label input adds a second text next to it.",
                )
                .with_category("Overlays")
                .with_input(InputDefinition::new(PortId::from_static("at"), "At", POINT))
                .with_input(InputDefinition::new(
                    PortId::from_static("text"),
                    "Text",
                    core_types::STRING,
                )),
        ),
        stateless(|ctx| {
            let at = ctx.input_value("at")?;
            let mut frames = Frames::default();
            frames.add(at)?;
            let at = as_p(at)?;
            let text: String = ctx
                .input::<std::sync::Arc<str>>("text")?
                .chars()
                .take(MAX_LABEL)
                .collect();
            let shapes = vec![Shape::Label {
                x: at.x,
                y: at.y,
                text,
            }];
            ctx.set_output("drawing", sketch(&frames.name(), shapes, style(ctx)?))
        }),
    );
    r.register_node(
        style_inputs(
            NodeDefinition::new(
                NodeTypeId::from_static("std.draw.dimension"),
                "Draw Dimension",
            )
            .with_description(
                "A dimension line between two points of one frame, with ticks at the ends \
                     and its length in pixels of the frame written at the middle.",
            )
            .with_category("Overlays")
            .with_input(InputDefinition::new(
                PortId::from_static("start"),
                "Start",
                POINT,
            ))
            .with_input(InputDefinition::new(
                PortId::from_static("end"),
                "End",
                POINT,
            )),
        ),
        stateless(|ctx| {
            let mut frames = Frames::default();
            let (start, end) = (ctx.input_value("start")?, ctx.input_value("end")?);
            frames.add(start)?;
            frames.add(end)?;
            let (a, b) = (as_p(start)?, as_p(end)?);
            let d = b.sub(a);
            let length = d.norm();
            let mut shapes = vec![Shape::Polyline {
                points: vec![[a.x, a.y], [b.x, b.y]],
                closed: false,
            }];
            if length > 0.0 {
                // Ticks across the line, a tenth of its length (at least 2 px).
                let half = (length / 20.0).max(2.0);
                let n = crate::geometry::P {
                    x: -d.y / length,
                    y: d.x / length,
                };
                for p in [a, b] {
                    shapes.push(Shape::Polyline {
                        points: vec![
                            [p.x - n.x * half, p.y - n.y * half],
                            [p.x + n.x * half, p.y + n.y * half],
                        ],
                        closed: false,
                    });
                }
            }
            shapes.push(Shape::Label {
                x: (a.x + b.x) / 2.0,
                y: (a.y + b.y) / 2.0,
                text: dimension_text(length),
            });
            ctx.set_output("drawing", sketch(&frames.name(), shapes, style(ctx)?))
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
                ..Default::default()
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
                ..Default::default()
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

    fn point(registry: &Registry, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry
            .value_from_literal(&literal, &POINT.into())
            .unwrap()
    }

    #[test]
    fn line_style_and_fill_are_styles_a_workflow_sets() {
        let registry = registry();
        let outputs = run_node(
            "std.draw",
            &[
                ("value", circle(&registry)),
                ("line", Value::from("Dashed")),
                ("fill", Value::Bool(true)),
            ],
        )
        .unwrap();
        let style = drawn(&registry, &outputs[0].1)[0].style.clone().unwrap();
        assert_eq!(style.line, Some(LineStyle::Dashed));
        assert_eq!(style.fill, Some(true));
        let error = run_node(
            "std.draw",
            &[("value", circle(&registry)), ("line", Value::from("wavy"))],
        )
        .unwrap_err();
        assert_eq!(error.kind.code(), "invalid_input");
        // An outer drawing without a line keeps the inner one's.
        let outer = OverlayStyle::default().over(Some(&style));
        assert_eq!(outer.line, Some(LineStyle::Dashed));
    }

    #[test]
    fn text_and_dimensions_are_drawn_in_the_frame_of_their_points() {
        let registry = registry();
        let at = point(&registry, r#"{"x": 5, "y": 6, "frame": "part"}"#);
        let outputs = run_node(
            "std.draw.text",
            &[("at", at.clone()), ("text", Value::from("OK"))],
        )
        .unwrap();
        let overlays = drawn(&registry, &outputs[0].1);
        assert_eq!(overlays[0].frame, "part");
        assert_eq!(
            overlays[0].shapes,
            vec![Shape::Label {
                x: 5.0,
                y: 6.0,
                text: "OK".into()
            }]
        );
        let end = point(&registry, r#"{"x": 8, "y": 10, "frame": "part"}"#);
        let outputs =
            run_node("std.draw.dimension", &[("start", at.clone()), ("end", end)]).unwrap();
        let overlays = drawn(&registry, &outputs[0].1);
        // The line, two ticks and the length at the middle.
        assert_eq!(overlays[0].shapes.len(), 4);
        assert_eq!(
            overlays[0].shapes[3],
            Shape::Label {
                x: 6.5,
                y: 8.0,
                text: "5 px".into()
            }
        );
        // Points of two frames are refused.
        let other = point(&registry, r#"{"x": 8, "y": 10, "frame": "image"}"#);
        let error = run_node("std.draw.dimension", &[("start", at), ("end", other)]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        assert_eq!(dimension_text(2.0 / 3.0), "0.67 px");
    }
}
