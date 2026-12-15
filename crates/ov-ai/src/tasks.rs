//! Classification and detection results (ADR 0051): generic decoders from
//! score and box tensors to typed results whose geometry is the standard
//! library's, in the frame of the image the model saw.

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError,
    Tensor, Type, TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::post::{BOX_FORMAT, POINT, POLYGON, invalid, list, nms, placement, point, rows, vector};

pub const CLASS_SCORE: TypeId = TypeId::from_static("ai.class_score");
pub const DETECTION: TypeId = TypeId::from_static("ai.detection");
pub const ACTIVATION: TypeId = TypeId::from_static("ai.activation");
pub const SCORE_KIND: TypeId = TypeId::from_static("ai.score_kind");
pub const CLASSIFICATION_MODE: TypeId = TypeId::from_static("ai.classification_mode");
const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");

fn softmax(v: &[f64]) -> Vec<f64> {
    let max = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = v.iter().map(|x| (x - max).exp()).collect();
    let sum: f64 = e.iter().sum();
    e.into_iter().map(|x| x / sum).collect()
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Applies an activation and says what the resulting scores are.
fn activate(ctx: &ExecContext<'_>, v: Vec<f64>) -> Result<(Vec<f64>, String), NodeError> {
    Ok(match ctx.input_variant("activation")? {
        "softmax" => (softmax(&v), "softmax".into()),
        "sigmoid" => (v.into_iter().map(sigmoid).collect(), "sigmoid".into()),
        _ => (v, ctx.input_variant("score_kind")?.to_string()),
    })
}

pub(crate) fn strings(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<String>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(l) => Ok(l
            .items()
            .iter()
            .map(|v| match v {
                Value::String(s) => s.to_string(),
                other => other.to_string(),
            })
            .collect()),
        _ => Ok(Vec::new()),
    }
}

fn floats(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<f64>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(l) => l
            .items()
            .iter()
            .map(|v| match v {
                Value::Float(f) => Ok(*f),
                Value::Int(i) => Ok(*i as f64),
                _ => Err(invalid(
                    "invalid-threshold",
                    format!("`{port}` holds a non-number"),
                )),
            })
            .collect(),
        _ => Ok(Vec::new()),
    }
}

fn label(labels: &[String], id: usize) -> String {
    labels.get(id).cloned().unwrap_or_default()
}

/// Class indices sorted by score, best first; ties keep the lower index;
/// NaN last.
fn ranking(scores: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (scores[a], scores[b]);
        match (x.is_nan(), y.is_nan()) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => y.total_cmp(&x).then(a.cmp(&b)),
        }
    });
    order
}

fn class_score(
    id: usize,
    label: String,
    score: f64,
    rank: usize,
    accepted: bool,
    kind: &str,
) -> Value {
    Value::structure(
        CLASS_SCORE,
        vec![
            (FieldId::from_static("class_id"), Value::Int(id as i64)),
            (FieldId::from_static("label"), Value::from(label)),
            (FieldId::from_static("score"), Value::Float(score)),
            (FieldId::from_static("rank"), Value::Int(rank as i64)),
            (FieldId::from_static("accepted"), Value::Bool(accepted)),
            (FieldId::from_static("score_kind"), Value::from(kind)),
        ],
    )
}

fn classify(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let scores: Tensor = ctx.input("scores")?;
    let raw = vector(&scores, "scores")?;
    if raw.is_empty() {
        return Err(invalid("invalid-shape", "the score vector is empty".into()));
    }
    let labels = strings(ctx, "labels")?;
    if !labels.is_empty() && labels.len() != raw.len() {
        return Err(invalid(
            "label-mismatch",
            format!("{} labels for {} classes", labels.len(), raw.len()),
        ));
    }
    let (scores, kind) = activate(ctx, raw)?;
    let threshold: f64 = ctx.input("threshold")?;
    let per_class = floats(ctx, "thresholds")?;
    if !per_class.is_empty() && per_class.len() != scores.len() {
        return Err(invalid(
            "invalid-threshold",
            format!(
                "{} thresholds for {} classes",
                per_class.len(),
                scores.len()
            ),
        ));
    }
    let limit = |c: usize| per_class.get(c).copied().unwrap_or(threshold);
    let multilabel = ctx.input_variant("mode")? == "multilabel";
    let top_k: i64 = ctx.input("top_k")?;
    let order = ranking(&scores);
    let shown = if top_k <= 0 {
        order.len()
    } else {
        (top_k as usize).min(order.len())
    };
    let accepted = |rank: usize, c: usize| {
        let ok = scores[c] >= limit(c);
        if multilabel { ok } else { rank == 0 && ok }
    };
    let items = order
        .iter()
        .enumerate()
        .take(shown)
        .map(|(rank, &c)| {
            class_score(
                c,
                label(&labels, c),
                scores[c],
                rank,
                accepted(rank, c),
                &kind,
            )
        })
        .collect();
    let best = order
        .iter()
        .enumerate()
        .find(|&(rank, &c)| accepted(rank, c))
        .map(|(_, &c)| c);
    ctx.set_output("classes", list(CLASS_SCORE, items)?)?;
    ctx.set_output("unknown", Value::Bool(best.is_none()))?;
    ctx.set_output("class_id", Value::Int(best.map_or(-1, |c| c as i64)))?;
    ctx.set_output(
        "label",
        Value::from(best.map(|c| label(&labels, c)).unwrap_or_default()),
    )?;
    ctx.set_output("score", Value::Float(scores[order[0]]))?;
    ctx.set_output("score_kind", Value::from(kind))
}

fn detect(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let boxes: Tensor = ctx.input("boxes")?;
    let scores: Tensor = ctx.input("scores")?;
    let reference: Image = ctx.input("reference")?;
    let boxes = rows(&boxes, 4, "boxes")?;
    let (mut sx, mut sy): (f64, f64) = (ctx.input("scale_x")?, ctx.input("scale_y")?);
    // Fractions of the reference image become its pixels.
    if ctx.input::<bool>("normalized")? {
        sx *= f64::from(reference.width());
        sy *= f64::from(reference.height());
    }
    let (ox, oy): (f64, f64) = (ctx.input("offset_x")?, ctx.input("offset_y")?);
    let format = ctx.input_variant("format")?.to_string();
    let boxes: Vec<Vec<f64>> = boxes
        .iter()
        .map(|r| {
            let (x0, y0, x1, y1) = match format.as_str() {
                "xywh" => (r[0], r[1], r[0] + r[2], r[1] + r[3]),
                "yxyx" => (r[1], r[0], r[3], r[2]),
                "cxcywh" => (
                    r[0] - r[2] / 2.0,
                    r[1] - r[3] / 2.0,
                    r[0] + r[2] / 2.0,
                    r[1] + r[3] / 2.0,
                ),
                _ => (r[0], r[1], r[2], r[3]),
            };
            vec![x0 * sx + ox, y0 * sy + oy, x1 * sx + ox, y1 * sy + oy]
        })
        .collect();
    let n = boxes.len();
    let activation = ctx.input_variant("activation")?.to_string();
    // One score per box with optional classes, or class scores [N, C].
    let (score, class, kind): (Vec<f64>, Vec<usize>, String) = match scores.shape() {
        [m] | [1, m] if *m == n => {
            let v = vector(&scores, "scores")?;
            let (v, kind) = match activation.as_str() {
                "sigmoid" => (v.into_iter().map(sigmoid).collect(), "sigmoid".to_string()),
                "softmax" => {
                    return Err(invalid(
                        "invalid-activation",
                        "softmax needs class scores [N, C], not one score per box".into(),
                    ));
                }
                _ => (v, ctx.input_variant("score_kind")?.to_string()),
            };
            let classes = match ctx.input_value("classes")? {
                Value::Optional(o) => match o.value() {
                    Some(Value::Tensor(t)) => vector(t, "classes")?,
                    _ => vec![0.0; n],
                },
                _ => vec![0.0; n],
            };
            if classes.len() != n {
                return Err(invalid(
                    "shape-mismatch",
                    format!("{} classes for {n} boxes", classes.len()),
                ));
            }
            let classes = classes
                .iter()
                .map(|&c| {
                    if c < 0.0 || c.fract() != 0.0 || !c.is_finite() {
                        Err(invalid(
                            "invalid-class",
                            format!("{c} is not a class index"),
                        ))
                    } else {
                        Ok(c as usize)
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            (v, classes, kind)
        }
        [m, c] | [1, m, c] if *m == n && *c >= 1 => {
            let rows = rows(&scores, *c, "scores")?;
            let mut best = Vec::with_capacity(n);
            let mut class = Vec::with_capacity(n);
            let mut kind = ctx.input_variant("score_kind")?.to_string();
            for r in rows {
                let r = match activation.as_str() {
                    "softmax" => {
                        kind = "softmax".into();
                        softmax(&r)
                    }
                    "sigmoid" => {
                        kind = "sigmoid".into();
                        r.into_iter().map(sigmoid).collect()
                    }
                    _ => r,
                };
                let top = ranking(&r)[0];
                best.push(r[top]);
                class.push(top);
            }
            (best, class, kind)
        }
        other => {
            return Err(invalid(
                "shape-mismatch",
                format!("scores must be [N] or [N, C] for N = {n} boxes, not {other:?}"),
            ));
        }
    };
    let threshold: f64 = ctx.input("score_threshold")?;
    let keep: Vec<i64> = match ctx.input_value("keep_classes")? {
        Value::List(l) => l
            .items()
            .iter()
            .filter_map(|v| {
                if let Value::Int(i) = v {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    let wanted = |c: usize| keep.is_empty() || keep.contains(&(c as i64));
    // Candidates below the threshold or of other classes take no part in NMS.
    let filtered: Vec<f64> = (0..n)
        .map(|i| {
            if wanted(class[i]) {
                score[i]
            } else {
                f64::NEG_INFINITY
            }
        })
        .collect();
    let iou: f64 = ctx.input("iou_threshold")?;
    if !(0.0..=1.0).contains(&iou) {
        return Err(invalid(
            "invalid-threshold",
            "the IoU threshold is between 0 and 1".into(),
        ));
    }
    let max_count: i64 = ctx.input("max_count")?;
    let max_count = usize::try_from(max_count)
        .map_err(|_| invalid("invalid-k", "the maximum count is not negative".into()))?;
    let class_aware: bool = ctx.input("class_aware")?;
    let class_f: Vec<f64> = class.iter().map(|&c| c as f64).collect();
    let kept = nms(
        &boxes,
        &filtered,
        class_aware.then_some(&class_f[..]),
        iou,
        threshold,
        max_count,
    );
    let labels = strings(ctx, "labels")?;
    let spatial = placement(&reference)?;
    let frame = spatial.frame.to_string();
    let mut detections = Vec::with_capacity(kept.len());
    for (index, &i) in kept.iter().enumerate() {
        let b = &boxes[i];
        if b.iter().any(|v| !v.is_finite()) {
            return Err(invalid(
                "invalid-box",
                format!("box {i} is not finite: {b:?}"),
            ));
        }
        let corners: Vec<(f64, f64)> = [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])]
            .iter()
            .map(|&(x, y)| spatial.pixel_to_frame(x, y))
            .collect();
        let vertices = corners.iter().map(|&(x, y)| point(x, y, &frame)).collect();
        let (minx, maxx) = corners
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), p| {
                (a.min(p.0), z.max(p.0))
            });
        let (miny, maxy) = corners
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), p| {
                (a.min(p.1), z.max(p.1))
            });
        let (cx, cy) = spatial.pixel_to_frame((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let bounds = Value::structure(
            RECTANGLE,
            vec![
                (
                    FieldId::from_static("center"),
                    point((minx + maxx) / 2.0, (miny + maxy) / 2.0, &frame),
                ),
                (FieldId::from_static("width"), Value::Float(maxx - minx)),
                (FieldId::from_static("height"), Value::Float(maxy - miny)),
            ],
        );
        detections.push(Value::structure(
            DETECTION,
            vec![
                (FieldId::from_static("index"), Value::Int(index as i64)),
                (
                    FieldId::from_static("class_id"),
                    Value::Int(class[i] as i64),
                ),
                (
                    FieldId::from_static("label"),
                    Value::from(label(&labels, class[i])),
                ),
                (FieldId::from_static("score"), Value::Float(score[i])),
                (
                    FieldId::from_static("score_kind"),
                    Value::from(kind.as_str()),
                ),
                (
                    FieldId::from_static("polygon"),
                    Value::structure(
                        POLYGON,
                        vec![(FieldId::from_static("vertices"), list(POINT, vertices)?)],
                    ),
                ),
                (FieldId::from_static("center"), point(cx, cy, &frame)),
                (FieldId::from_static("bounds"), bounds),
            ],
        ));
    }
    ctx.set_output("count", Value::Int(detections.len() as i64))?;
    ctx.set_output("detections", list(DETECTION, detections)?)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let variant = |id: &'static str, d: &str| {
        EnumVariant::new(VariantId::from_static(id), id).with_description(d)
    };
    r.register_type(TypeDefinition::enumeration(
        ACTIVATION,
        "Activation",
        "What is applied to raw scores before they are compared. Only what is asked.",
        vec![
            variant("none", "The scores as the model gives them."),
            variant("softmax", "exp(x) / Σ exp(x) over the classes: values that sum to 1 (probabilities only if the model was trained and calibrated for it)."),
            variant("sigmoid", "1 / (1 + e^−x) per class: independent values in [0, 1]."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        SCORE_KIND,
        "Score Kind",
        "What raw scores are, when no activation is applied.",
        vec![
            variant("score", "Scores of unknown meaning."),
            variant("logit", "Logits (before softmax or sigmoid)."),
            variant(
                "probability",
                "Probabilities, as the model's documentation states.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        CLASSIFICATION_MODE,
        "Classification Mode",
        "How classes are accepted.",
        vec![
            variant(
                "multiclass",
                "One class: the best, if it reaches its threshold.",
            ),
            variant("multilabel", "Every class that reaches its threshold."),
        ],
    ));
    let field = |id: &'static str, name: &str, ty: Type, d: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(d)
    };
    let text = || Type::from(core_types::STRING);
    let class_score = TypeDefinition::structure(
        CLASS_SCORE,
        "Class Score",
        "One class of a classification: its score, rank and whether it was accepted. A score \
         is not a probability unless Score Kind says how it was made and the model was trained \
         for it.",
        vec![
            field(
                "class_id",
                "Class Id",
                core_types::INT.into(),
                "The class index.",
            ),
            field(
                "label",
                "Label",
                text(),
                "The class name, if labels were given.",
            ),
            field(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "After the activation.",
            ),
            field("rank", "Rank", core_types::INT.into(), "0 for the best."),
            field(
                "accepted",
                "Accepted",
                core_types::BOOL.into(),
                "Whether it reached its threshold (and, for one class, was the best).",
            ),
            field(
                "score_kind",
                "Score Kind",
                text(),
                "logit, probability, score, softmax or sigmoid.",
            ),
        ],
    );
    r.register_struct_nodes(&class_score, "AI/Results")?;
    r.register_type(class_score);
    let detection = TypeDefinition::structure(
        DETECTION,
        "Detection",
        "One detected object: class, score and geometry in the frame of the image the model \
         saw. Index numbers the detections of one run; it is not an object identity.",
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
                text(),
                "The class name, if labels were given.",
            ),
            field(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "After the activation.",
            ),
            field(
                "score_kind",
                "Score Kind",
                text(),
                "logit, probability, score, softmax or sigmoid.",
            ),
            field(
                "polygon",
                "Polygon",
                POLYGON.into(),
                "The box's four corners in the frame.",
            ),
            field(
                "center",
                "Centre",
                POINT.into(),
                "The box's centre in the frame.",
            ),
            field(
                "bounds",
                "Bounds",
                RECTANGLE.into(),
                "The axis-aligned bounds in the frame (for crops and regions).",
            ),
        ],
    );
    r.register_struct_nodes(&detection, "AI/Results")?;
    r.register_type(detection);

    let input = |id: &'static str, name: &str, ty: Type, d: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let output = |id: &'static str, name: &str, ty: Type, d: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let tensor = || Type::from(core_types::TENSOR);
    let float = |id: &'static str, name: &str, v: f64, d: &str| {
        input(id, name, core_types::FLOAT.into(), d).with_default(Literal::Float(v))
    };
    let labels = || {
        input(
            "labels",
            "Labels",
            Type::list(text()),
            "Class names by index (from `ai.model.info` or written here).",
        )
        .with_default(Literal::List(vec![]))
    };
    let activation = || {
        input(
            "activation",
            "Activation",
            ACTIVATION.into(),
            "Applied to the raw scores first.",
        )
        .with_default(Literal::String("none".into()))
    };
    let kind = || {
        input(
            "score_kind",
            "Score Kind",
            SCORE_KIND.into(),
            "What the raw scores are, when no activation is applied.",
        )
        .with_default(Literal::String("score".into()))
    };
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.classify"), "Classify")
            .with_description(
                "Decodes a score vector [C] (or [1, C]) into classes. The \
                classes are ranked (on equal scores the lower index first), \
                the activation is applied if requested, and the best class \
                (multiclass) or every class (multilabel) that reaches its \
                threshold is accepted. Unknown is true when no class does: a \
                valid answer, distinct from a failed inference. A batch is \
                decoded item by item in the workflow.",
            )
            .with_category("AI/Results")
            .with_input(input("scores", "Scores", tensor(), "One score per class."))
            .with_input(labels())
            .with_input(activation())
            .with_input(kind())
            .with_input(
                input(
                    "mode",
                    "Mode",
                    CLASSIFICATION_MODE.into(),
                    "One class or several.",
                )
                .with_default(Literal::String("multiclass".into())),
            )
            .with_input(float(
                "threshold",
                "Threshold",
                0.0,
                "The score a class needs to be accepted.",
            ))
            .with_input(
                input(
                    "thresholds",
                    "Thresholds per Class",
                    Type::list(core_types::FLOAT.into()),
                    "One per class; empty: Threshold for all.",
                )
                .with_default(Literal::List(vec![])),
            )
            .with_input(
                input(
                    "top_k",
                    "Top K",
                    core_types::INT.into(),
                    "How many classes are listed; 0: all.",
                )
                .with_default(Literal::Int(0)),
            )
            .with_output(output(
                "classes",
                "Classes",
                Type::list(CLASS_SCORE.into()),
                "The listed classes, best first.",
            ))
            .with_output(output(
                "unknown",
                "Unknown",
                core_types::BOOL.into(),
                "No class was accepted.",
            ))
            .with_output(output(
                "class_id",
                "Class Id",
                core_types::INT.into(),
                "The best accepted class; −1 when unknown.",
            ))
            .with_output(output(
                "label",
                "Label",
                text(),
                "Its label; empty when unknown.",
            ))
            .with_output(output(
                "score",
                "Best Score",
                core_types::FLOAT.into(),
                "The best class's score, accepted or not.",
            ))
            .with_output(output(
                "score_kind",
                "Score Kind",
                text(),
                "What the scores are.",
            )),
        stateless(classify),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.detect"), "Detect")
            .with_description(
                "Turns the raw candidates of a detection model into detections. \
                Takes boxes [N, 4] in a stated format (with scale and offset), \
                and either scores [N] with optional classes [N] or class \
                scores [N, C] (the best class per box, after the activation). \
                Keeps candidates that reach Score Threshold and belong to the \
                kept classes, suppresses overlapping boxes (non-maximum \
                suppression, per class or across classes), keeps at most Max \
                Count, and maps each box through the reference image into its \
                frame. Rearrange a model's own output layout with the tensor \
                nodes first (ADR 0051).",
            )
            .with_category("AI/Results")
            .with_input(input(
                "boxes",
                "Boxes",
                tensor(),
                "[N, 4] in the reference image's pixels (after scale and offset).",
            ))
            .with_input(
                input(
                    "format",
                    "Format",
                    BOX_FORMAT.into(),
                    "How the model writes boxes.",
                )
                .with_default(Literal::String("xyxy".into())),
            )
            .with_input(float(
                "scale_x",
                "Scale X",
                1.0,
                "Multiplies x coordinates and widths.",
            ))
            .with_input(float(
                "scale_y",
                "Scale Y",
                1.0,
                "Multiplies y coordinates and heights.",
            ))
            .with_input(
                input(
                    "normalized",
                    "Normalised",
                    core_types::BOOL.into(),
                    "Coordinates are fractions (0–1) of the reference image: multiplied by its width \
                     and height before Scale.",
                )
                .with_default(Literal::Bool(false)),
            )
            .with_input(float(
                "offset_x",
                "Offset X",
                0.0,
                "Added to x after scaling.",
            ))
            .with_input(float(
                "offset_y",
                "Offset Y",
                0.0,
                "Added to y after scaling.",
            ))
            .with_input(input(
                "scores",
                "Scores",
                tensor(),
                "[N] one per box, or [N, C] per class.",
            ))
            .with_input(
                input(
                    "classes",
                    "Classes",
                    Type::optional(tensor()),
                    "[N] a class index per box, with scores [N]; none: class 0.",
                )
                .with_default(Literal::Null),
            )
            .with_input(labels())
            .with_input(activation())
            .with_input(kind())
            .with_input(float(
                "score_threshold",
                "Score Threshold",
                0.25,
                "Candidates below are dropped.",
            ))
            .with_input(float(
                "iou_threshold",
                "IoU Threshold",
                0.5,
                "Overlap above which the lower score is suppressed.",
            ))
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
                    "keep_classes",
                    "Keep Classes",
                    Type::list(core_types::INT.into()),
                    "Only these classes; empty: all.",
                )
                .with_default(Literal::List(vec![])),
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
                "count",
                "Count",
                core_types::INT.into(),
                "How many.",
            )),
        stateless(detect),
    );
    crate::rotated::register(r)?;
    Ok(())
}
