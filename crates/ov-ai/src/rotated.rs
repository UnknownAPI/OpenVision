//! Detections with a direction: `ai.detect.rotated` turns a model's turned
//! boxes into detections and rotated rectangles in the source's frame
//! (ADR 0071).

use ov_core::{
    ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Tensor, Type,
    TypeDefinition, TypeId, UnitDefinition, UnitId, Value, core_types, stateless,
};

use crate::post::{POINT, POLYGON, invalid, list, placement, point, rows, vector};
use crate::tasks::{DETECTION, strings};

const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
const ROTATED: TypeId = TypeId::from_static("std.rotated_rectangle");
const ANGLE: TypeId = TypeId::from_static("std.angle");
const TURNED: TypeId = TypeId::from_static("ai.turned_detection");

type P = (f64, f64);

/// The corners of centre x and y, width, height and angle in radians from x
/// towards y, in the order of a rectangle's outline.
fn corners(b: &[f64]) -> [P; 4] {
    let (sin, cos) = b[4].sin_cos();
    let at = |u: f64, v: f64| {
        let (x, y) = (u * b[2] / 2.0, v * b[3] / 2.0);
        (b[0] + x * cos - y * sin, b[1] + x * sin + y * cos)
    };
    [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]
}

fn area(polygon: &[P]) -> f64 {
    let next = polygon.iter().cycle().skip(1);
    let twice: f64 = (polygon.iter().zip(next))
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    twice.abs() / 2.0
}

/// Intersection over union of two turned boxes: one is cut by the sides of
/// the other (Sutherland and Hodgman).
pub fn rotated_iou(a: &[f64], b: &[f64]) -> f64 {
    let (a, b) = (corners(a), corners(b));
    let mut cut: Vec<P> = a.to_vec();
    for i in 0..4 {
        let (p, q) = (b[i], b[(i + 1) % 4]);
        let side = |r: &P| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
        let all = std::mem::take(&mut cut);
        for (k, r) in all.iter().enumerate() {
            let s = &all[(k + 1) % all.len()];
            let (at, after) = (side(r), side(s));
            if at >= 0.0 {
                cut.push(*r);
            }
            if (at >= 0.0) != (after >= 0.0) {
                let t = at / (at - after);
                cut.push((r.0 + t * (s.0 - r.0), r.1 + t * (s.1 - r.1)));
            }
        }
    }
    let common = if cut.len() < 3 { 0.0 } else { area(&cut) };
    let union = area(&a) + area(&b) - common;
    if union > 0.0 { common / union } else { 0.0 }
}

fn detect(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let tensor = |port: &str| ctx.input::<Tensor>(port);
    let boxes = rows(&tensor("boxes")?, 5, "boxes")?;
    let scores = vector(&tensor("scores")?, "scores")?;
    let classes = match ctx.input_value("classes")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Tensor(t)) => vector(t, "classes")?,
            _ => vec![0.0; boxes.len()],
        },
        _ => vec![0.0; boxes.len()],
    };
    if scores.len() != boxes.len() || classes.len() != boxes.len() {
        return Err(invalid(
            "shape-mismatch",
            format!(
                "{} scores and {} classes for {} boxes",
                scores.len(),
                classes.len(),
                boxes.len()
            ),
        ));
    }
    if let Some(c) = (classes.iter()).find(|c| **c < 0.0 || c.fract() != 0.0 || !c.is_finite()) {
        return Err(invalid(
            "invalid-class",
            format!("{c} is not a class index"),
        ));
    }
    let threshold: f64 = ctx.input("score_threshold")?;
    let iou: f64 = ctx.input("iou_threshold")?;
    if !(0.0..=1.0).contains(&iou) {
        return Err(invalid(
            "invalid-threshold",
            "the IoU threshold is between 0 and 1".into(),
        ));
    }
    let most = usize::try_from(ctx.input::<i64>("max_count")?)
        .map_err(|_| invalid("invalid-k", "the maximum count is not negative".into()))?;
    let class_aware: bool = ctx.input("class_aware")?;
    let labels = strings(ctx, "labels")?;
    let spatial = placement(&ctx.input::<Image>("reference")?)?;
    let frame = spatial.frame.to_string();

    let mut order: Vec<usize> = (0..boxes.len())
        .filter(|&i| scores[i] >= threshold)
        .collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        if kept.len() >= most {
            break;
        }
        let b = &boxes[i];
        if b.iter().any(|v| !v.is_finite()) || b[2] < 0.0 || b[3] < 0.0 {
            return Err(invalid("invalid-box", format!("box {i} is {b:?}")));
        }
        let over = |k: &usize| {
            (!class_aware || classes[*k] == classes[i]) && rotated_iou(&boxes[*k], b) > iou
        };
        if !kept.iter().any(over) {
            kept.push(i);
        }
    }

    let degree = UnitDefinition::new(
        UnitId::from_static("deg"),
        "°",
        "Degree",
        std::f64::consts::PI / 180.0,
    );
    let field = FieldId::from_static;
    let (mut detections, mut rectangles, mut turned) = (Vec::new(), Vec::new(), Vec::new());
    for (index, &i) in kept.iter().enumerate() {
        let outline = corners(&boxes[i]).map(|(x, y)| spatial.pixel_to_frame(x, y));
        let range = |of: fn(&P) -> f64| {
            (outline.iter().map(of)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), v| {
                (a.min(v), z.max(v))
            })
        };
        let ((x0, x1), (y0, y1)) = (range(|p| p.0), range(|p| p.1));
        let (cx, cy) = spatial.pixel_to_frame(boxes[i][0], boxes[i][1]);
        let centre = point(cx, cy, &frame);
        // Where a picture was stretched, a turned rectangle is none in the
        // source: the outline is exact, the rectangle keeps its axis, its
        // length and its area.
        let axis = (outline[1].0 - outline[0].0, outline[1].1 - outline[0].1);
        let width = axis.0.hypot(axis.1);
        let height = if width > 0.0 {
            area(&outline) / width
        } else {
            0.0
        };
        let rectangle = Value::structure(
            ROTATED,
            vec![
                (field("center"), centre.clone()),
                (field("width"), Value::Float(width)),
                (field("height"), Value::Float(height)),
                (
                    field("angle"),
                    Value::quantity(ANGLE, axis.1.atan2(axis.0).to_degrees(), &degree),
                ),
            ],
        );
        let vertices = outline.iter().map(|&(x, y)| point(x, y, &frame)).collect();
        let class = classes[i] as usize;
        let label = (labels.get(class).cloned()).unwrap_or_else(|| class.to_string());
        turned.push(Value::structure(
            TURNED,
            vec![
                (field("index"), Value::Int(index as i64)),
                (field("class_id"), Value::Int(class as i64)),
                (field("label"), Value::from(label.as_str())),
                (field("score"), Value::Float(scores[i])),
                (field("rectangle"), rectangle.clone()),
            ],
        ));
        rectangles.push(rectangle);
        detections.push(Value::structure(
            DETECTION,
            vec![
                (field("index"), Value::Int(index as i64)),
                (field("class_id"), Value::Int(class as i64)),
                (field("label"), Value::from(label)),
                (field("score"), Value::Float(scores[i])),
                (field("score_kind"), Value::from("score")),
                (
                    field("polygon"),
                    Value::structure(POLYGON, vec![(field("vertices"), list(POINT, vertices)?)]),
                ),
                (field("center"), centre),
                (
                    field("bounds"),
                    Value::structure(
                        RECTANGLE,
                        vec![
                            (
                                field("center"),
                                point((x0 + x1) / 2.0, (y0 + y1) / 2.0, &frame),
                            ),
                            (field("width"), Value::Float(x1 - x0)),
                            (field("height"), Value::Float(y1 - y0)),
                        ],
                    ),
                ),
            ],
        ));
    }
    ctx.set_output("count", Value::Int(detections.len() as i64))?;
    ctx.set_output("detections", list(DETECTION, detections)?)?;
    ctx.set_output("turned", list(TURNED, turned)?)?;
    ctx.set_output("rectangles", list(ROTATED, rectangles)?)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let field = |id: &'static str, name: &str, ty: Type, about: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(about)
    };
    let turned = TypeDefinition::structure(
        TURNED,
        "Turned Detection",
        "One detected object with its direction, in the frame of the image the model saw.",
        vec![
            field(
                "index",
                "Index",
                core_types::INT.into(),
                "0, 1, … in order of score.",
            ),
            field(
                "class_id",
                "Class Id",
                core_types::INT.into(),
                "The class index.",
            ),
            field(
                "label",
                "Label",
                core_types::STRING.into(),
                "The class name, if labels were given.",
            ),
            field(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "What the model gave it.",
            ),
            field(
                "rectangle",
                "Rectangle",
                ROTATED.into(),
                "Where it is; the angle is the direction the model found.",
            ),
        ],
    );
    r.register_struct_nodes(&turned, "AI/Results")?;
    r.register_type(turned);
    let input = |id: &'static str, name: &str, ty: Type, about: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
    };
    let output = |id: &'static str, name: &str, ty: Type, about: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
    };
    let tensor = || Type::from(core_types::TENSOR);
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.detect.rotated"),
            "Detect Turned Boxes",
        )
        .with_description(
            "Turns a model's turned boxes into detections and rotated rectangles in the source's \
             frame: boxes [N, 5] with centre x and y, width, height and the angle in radians \
             from x towards y, in pixels of the reference image. Keeps scores reaching the \
             threshold, suppresses overlaps by the area two turned boxes share, and maps the \
             rest through the reference image.",
        )
        .with_category("AI/Results")
        .with_input(input(
            "boxes",
            "Boxes",
            tensor(),
            "[N, 5] in the reference image's pixels.",
        ))
        .with_input(input("scores", "Scores", tensor(), "[N] one per box."))
        .with_input(
            input(
                "classes",
                "Classes",
                Type::optional(tensor()),
                "[N] a class index per box; none: class 0.",
            )
            .with_default(Literal::Null),
        )
        .with_input(
            input(
                "labels",
                "Labels",
                Type::list(core_types::STRING.into()),
                "Class names by index; a missing one is its number.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(
            input(
                "score_threshold",
                "Score Threshold",
                core_types::FLOAT.into(),
                "Boxes below are dropped.",
            )
            .with_default(Literal::Float(0.25)),
        )
        .with_input(
            input(
                "iou_threshold",
                "IoU Threshold",
                core_types::FLOAT.into(),
                "Overlap above which the lower score is suppressed.",
            )
            .with_default(Literal::Float(0.5)),
        )
        .with_input(
            input(
                "class_aware",
                "Per Class",
                core_types::BOOL.into(),
                "Suppress only within a class.",
            )
            .with_default(Literal::Bool(true)),
        )
        .with_input(
            input(
                "max_count",
                "Max Count",
                core_types::INT.into(),
                "The most detections.",
            )
            .with_default(Literal::Int(100)),
        )
        .with_input(input(
            "reference",
            "Reference",
            core_types::IMAGE.into(),
            "The image the model saw: its placement maps boxes into its frame.",
        ))
        .with_output(output(
            "detections",
            "Detections",
            Type::list(DETECTION.into()),
            "Best score first.",
        ))
        .with_output(output(
            "rectangles",
            "Rectangles",
            Type::list(ROTATED.into()),
            "The same things as rotated rectangles: their angle is the direction the model found.",
        ))
        .with_output(output(
            "turned",
            "Turned Detections",
            Type::list(TURNED.into()),
            "The same things with class, score and rotated rectangle together.",
        ))
        .with_output(output(
            "count",
            "Count",
            core_types::INT.into(),
            "How many.",
        )),
        stateless(detect),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

    #[test]
    fn the_overlap_of_turned_boxes_is_that_of_their_areas() {
        let square = [10.0, 10.0, 2.0, 2.0, 0.0];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-12, "{a} is not {b}");
        near(rotated_iou(&square, &square), 1.0);
        near(
            rotated_iou(&square, &[10.0, 10.0, 2.0, 2.0, FRAC_PI_2]),
            1.0,
        );
        // Half of each: 2 of 6.
        near(
            rotated_iou(&square, &[11.0, 10.0, 2.0, 2.0, 0.0]),
            1.0 / 3.0,
        );
        // A square and the same one turned by 45° share a regular octagon of
        // inner radius 1: 8 · tan(22.5°).
        let octagon = 8.0 * (FRAC_PI_4 / 2.0).tan();
        near(
            rotated_iou(&square, &[10.0, 10.0, 2.0, 2.0, FRAC_PI_4]),
            octagon / (8.0 - octagon),
        );
        near(rotated_iou(&square, &[20.0, 10.0, 2.0, 2.0, 1.0]), 0.0);
        near(rotated_iou(&square, &[10.0, 10.0, 0.0, 0.0, 0.0]), 0.0);
    }
}
