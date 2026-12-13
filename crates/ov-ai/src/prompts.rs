//! What a person points at, as the tensors promptable models take: the way
//! back from a frame into the pixels the model sees.
//!
//! No model family is assumed. Which number means "object", "not object",
//! "corner of a box" and "nothing", and where a pixel's centre is, are
//! inputs of the node; the defaults are those of the Segment Anything
//! exports.

use ov_core::{
    ExecContext, HostData, Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PortId, Registrar, Tensor, Type, TypeId, Value, core_types, stateless,
};

use crate::post::{POINT, invalid, placement};

const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
/// Far more than a person points at; a limit, as for every input.
const MOST: usize = 4096;

fn number(value: &Value, name: &str) -> Result<f64, NodeError> {
    match value.as_struct().and_then(|s| s.field(name)) {
        Some(Value::Float(x)) => Ok(*x),
        _ => Err(invalid("invalid-prompt", format!("no number `{name}`"))),
    }
}

/// The position of a `std.point2d`, which must be in `frame`.
fn position(value: &Value, frame: &str) -> Result<(f64, f64), NodeError> {
    let of = value.as_struct().and_then(|s| s.field("frame"));
    match of {
        Some(Value::String(f)) if &**f == frame => Ok((number(value, "x")?, number(value, "y")?)),
        other => Err(invalid(
            "frame-mismatch",
            format!("a prompt is in frame {other:?}, the image in `{frame}`"),
        )),
    }
}

fn to_tensors(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("reference")?;
    let spatial = placement(&image)?;
    let frame = spatial.frame.to_string();
    let Some(back) = spatial.to_frame.inverse() else {
        return Err(invalid(
            "invalid-pixel-mapping",
            "the image has no extent".into(),
        ));
    };
    let offset: f64 = ctx.input("offset")?;
    let mut points: Vec<f32> = Vec::new();
    let mut labels: Vec<f32> = Vec::new();
    let mut add = |(x, y): (f64, f64), label: i64| {
        let (x, y) = back.apply(x, y);
        points.extend([(x + offset) as f32, (y + offset) as f32]);
        labels.push(label as f32);
    };
    let mut given = 0;
    for (port, label) in [("positive", "object"), ("negative", "background")] {
        let label: i64 = ctx.input(label)?;
        let Value::List(list) = ctx.input_value(port)? else {
            return Err(invalid("invalid-prompt", format!("{port} is not a list")));
        };
        given += list.items().len();
        if given > MOST {
            return Err(invalid(
                "invalid-prompt",
                format!("more than {MOST} points were given"),
            ));
        }
        for p in list.items() {
            add(position(p, &frame)?, label);
        }
    }
    let optional = |port: &str| {
        Ok::<_, NodeError>(match ctx.input_value(port)? {
            Value::Optional(inner) => inner.value().cloned(),
            _ => None,
        })
    };
    let (boxed, padding) = (optional("box")?, optional("padding")?);
    if let Some(value) = &boxed {
        let center = value
            .as_struct()
            .and_then(|s| s.field("center"))
            .ok_or_else(|| invalid("invalid-prompt", "the box has no center".into()))?;
        let (x, y) = position(center, &frame)?;
        let (w, h) = (
            number(value, "width")? / 2.0,
            number(value, "height")? / 2.0,
        );
        add((x - w, y - h), ctx.input("box_first")?);
        add((x + w, y + h), ctx.input("box_second")?);
    } else if given == 0 {
        return Err(invalid(
            "no-prompt",
            "nothing was pointed at: give a point of the object or a box around it".into(),
        ));
    } else if let Some(Value::Int(padding)) = padding {
        points.extend([0.0, 0.0]);
        labels.push(padding as f32);
    }
    let count = labels.len();
    let made = |shape: &[usize], data: Vec<f32>| {
        Tensor::from_host(shape, HostData::from(data)).map_err(|e| invalid(e.code(), e.to_string()))
    };
    ctx.set_output("points", made(&[1, count, 2], points)?)?;
    ctx.set_output("labels", made(&[1, count], labels)?)
}

pub(crate) fn register(r: &mut Registrar) {
    let input = |id: &'static str, name: &str, ty: Type, d: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let output = |id: &'static str, name: &str, d: &str| {
        OutputDefinition::new(PortId::from_static(id), name, core_types::TENSOR).with_description(d)
    };
    let points = || Type::list(POINT.into());
    let whole = |id: &'static str, name, value, text| -> InputDefinition {
        input(id, name, core_types::INT.into(), text).with_default(Literal::Int(value))
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.prompts.to_tensors"),
            "Prompts to Tensors",
        )
        .with_category("AI/Preprocessing")
        .with_description(
            "Points on an object, points beside it and a box around it, given in the frame, as \
             the tensors a promptable segmentation model takes: positions in the pixels of the \
             reference image (the one the model sees, after letterbox or crop) and a label for \
             each. The numbers of the labels are inputs; the defaults are those of the Segment \
             Anything exports. Positions outside the image are passed on as they are. Codes: \
             `no-prompt`, `frame-mismatch`, `invalid-prompt`.",
        )
        .with_input(input(
            "positive",
            "Positive",
            points(),
            "Points on the object.",
        ))
        .with_input(
            input("negative", "Negative", points(), "Points that are not it.")
                .with_default(Literal::List(Vec::new())),
        )
        .with_input(
            input(
                "box",
                "Box",
                Type::optional(RECTANGLE.into()),
                "A box around the object.",
            )
            .with_default(Literal::Null),
        )
        .with_input(input(
            "reference",
            "Reference",
            core_types::IMAGE.into(),
            "The image the model sees: its placement maps the frame into its pixels.",
        ))
        .with_input(whole("object", "Object", 1, "The label of a point on the object."))
        .with_input(whole("background", "Background", 0, "The label of a point beside it."))
        .with_input(whole("box_first", "Box First", 2, "The label of the box's least corner."))
        .with_input(whole("box_second", "Box Second", 3, "The label of its greatest corner."))
        .with_input(
            input(
                "padding",
                "Padding",
                Type::optional(core_types::INT.into()),
                "With a number, a point (0, 0) with this label is added when there is no box, as the Segment Anything decoder expects (−1); none: nothing is added.",
            )
            .with_default(Literal::Null),
        )
        .with_input(
            input(
                "offset",
                "Offset",
                core_types::FLOAT.into(),
                "Added to positions: −0.5 where the model counts from the centre of the first pixel, 0 where it counts from its corner.",
            )
            .with_default(Literal::Float(-0.5)),
        )
        .with_output(output(
            "points",
            "Points",
            "f32 [1, N, 2], x and y: the points, then the two corners of the box or the padding.",
        ))
        .with_output(output("labels", "Labels", "f32 [1, N].")),
        stateless(to_tensors),
    );
}
