//! Keypoints, embeddings and text recognition (ADR 0054).

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, HostData, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError,
    Tensor, Type, TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::post::{POINT, invalid, list, placement, point};

/// One character a CTC decoder emitted (ADR 0059).
pub const OCR_CHARACTER: TypeId = TypeId::from_static("ai.ocr_character");

pub const KEYPOINT: TypeId = TypeId::from_static("ai.keypoint");
pub const EMBEDDING: TypeId = TypeId::from_static("ai.embedding");
pub const METRIC: TypeId = TypeId::from_static("ai.metric");
pub const KEYPOINT_FORMAT: TypeId = TypeId::from_static("ai.keypoint_format");

fn values(t: &Tensor) -> Result<Vec<f64>, NodeError> {
    Ok(t.head(t.len())
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect())
}

/// The shape with leading axes of length 1 dropped down to `rank`.
fn leading(t: &Tensor, rank: usize) -> Vec<usize> {
    let mut s = t.shape().to_vec();
    while s.len() > rank && s[0] == 1 {
        s.remove(0);
    }
    s
}

fn texts(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<String>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(l) => Ok(l
            .items()
            .iter()
            .map(|v| match v {
                Value::String(s) => s.to_string(),
                o => o.to_string(),
            })
            .collect()),
        _ => Ok(Vec::new()),
    }
}

fn keypoints(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t: Tensor = ctx.input("tensor")?;
    let reference: Image = ctx.input("reference")?;
    let names = texts(ctx, "names")?;
    let threshold: f64 = ctx.input("score_threshold")?;
    let heatmaps = ctx.input_variant("format")? == "heatmaps";
    let spatial = placement(&reference)?;
    let frame = spatial.frame.to_string();
    let v = values(&t)?;
    // (x, y) in reference pixels and a score, per keypoint.
    let found: Vec<(f64, f64, f64)> = if heatmaps {
        let s = leading(&t, 3);
        let [k, h, w] = s.as_slice() else {
            return Err(invalid(
                "invalid-shape",
                format!("heatmaps are [K, H, W], not {:?}", t.shape()),
            ));
        };
        let (k, h, w) = (*k, *h, *w);
        if h == 0 || w == 0 {
            return Err(invalid("invalid-shape", "an empty heatmap".into()));
        }
        let (sx, sy) = (
            f64::from(reference.width()) / w as f64,
            f64::from(reference.height()) / h as f64,
        );
        (0..k)
            .map(|j| {
                let plane = &v[j * h * w..(j + 1) * h * w];
                let mut best = 0;
                for (q, &x) in plane.iter().enumerate() {
                    if x > plane[best] || (plane[best].is_nan() && !x.is_nan()) {
                        best = q;
                    }
                }
                (
                    ((best % w) as f64 + 0.5) * sx,
                    ((best / w) as f64 + 0.5) * sy,
                    plane[best],
                )
            })
            .collect()
    } else {
        let s = leading(&t, 2);
        match s.as_slice() {
            [_, 2] => v.chunks(2).map(|c| (c[0], c[1], 1.0)).collect(),
            [_, 3] => v.chunks(3).map(|c| (c[0], c[1], c[2])).collect(),
            _ => {
                return Err(invalid(
                    "invalid-shape",
                    format!("points are [K, 2] or [K, 3], not {:?}", t.shape()),
                ));
            }
        }
    };
    if !names.is_empty() && names.len() != found.len() {
        return Err(invalid(
            "label-mismatch",
            format!("{} names for {} keypoints", names.len(), found.len()),
        ));
    }
    let items = found
        .iter()
        .enumerate()
        .map(|(i, &(x, y, score))| {
            let (fx, fy) = spatial.pixel_to_frame(x, y);
            Value::structure(
                KEYPOINT,
                vec![
                    (FieldId::from_static("index"), Value::Int(i as i64)),
                    (
                        FieldId::from_static("name"),
                        Value::from(names.get(i).cloned().unwrap_or_default()),
                    ),
                    (FieldId::from_static("point"), point(fx, fy, &frame)),
                    (FieldId::from_static("score"), Value::Float(score)),
                    (
                        FieldId::from_static("visible"),
                        Value::Bool(score >= threshold),
                    ),
                ],
            )
        })
        .collect();
    ctx.set_output("keypoints", list(KEYPOINT, items)?)
}

/// The fields of an embedding value.
struct Emb {
    vector: Vec<f64>,
    model: String,
}

fn embedding(v: &Value) -> Result<Emb, NodeError> {
    let s = v
        .as_struct()
        .ok_or_else(|| invalid("invalid-input", "not an embedding".into()))?;
    let vector = match s.field("vector") {
        Some(Value::Tensor(t)) => values(t)?,
        _ => {
            return Err(invalid(
                "invalid-input",
                "an embedding has no vector".into(),
            ));
        }
    };
    let model = match s.field("model") {
        Some(Value::String(m)) => m.to_string(),
        _ => String::new(),
    };
    Ok(Emb { vector, model })
}

fn make_embedding(vector: Vec<f32>, model: &str, normalized: bool) -> Result<Value, NodeError> {
    let n = vector.len();
    let t = Tensor::from_host(&[n], HostData::from(vector))
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    Ok(Value::structure(
        EMBEDDING,
        vec![
            (FieldId::from_static("vector"), Value::Tensor(t)),
            (FieldId::from_static("model"), Value::from(model)),
            (FieldId::from_static("dimension"), Value::Int(n as i64)),
            (FieldId::from_static("normalized"), Value::Bool(normalized)),
        ],
    ))
}

fn embed(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t: Tensor = ctx.input("tensor")?;
    if !t.element().is_float() {
        return Err(invalid(
            "unsupported-element-type",
            format!("an embedding is made of floats, not {}", t.element()),
        ));
    }
    let model: std::sync::Arc<str> = ctx.input("model")?;
    if model.trim().is_empty() {
        return Err(invalid(
            "invalid-input",
            "an embedding names the model (and version) that made it".into(),
        ));
    }
    let normalize: bool = ctx.input("normalize")?;
    let mut v = values(&t)?;
    if v.is_empty() {
        return Err(invalid("invalid-shape", "an empty embedding".into()));
    }
    if normalize {
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm == 0.0 || !norm.is_finite() {
            return Err(invalid(
                "invalid-input",
                "a zero or non-finite vector cannot be normalised".into(),
            ));
        }
        v.iter_mut().for_each(|x| *x /= norm);
    }
    ctx.set_output(
        "embedding",
        make_embedding(v.iter().map(|&x| x as f32).collect(), &model, normalize)?,
    )
}

fn measure(a: &Emb, b: &Emb, metric: &str) -> Result<f64, NodeError> {
    if a.model != b.model || a.vector.len() != b.vector.len() {
        return Err(invalid(
            "incompatible-embeddings",
            format!(
                "embeddings of `{}` ({}) and `{}` ({}) are not comparable: same model and dimension needed",
                a.model,
                a.vector.len(),
                b.model,
                b.vector.len()
            ),
        ));
    }
    let dot: f64 = a.vector.iter().zip(&b.vector).map(|(x, y)| x * y).sum();
    Ok(match metric {
        "euclidean" => a
            .vector
            .iter()
            .zip(&b.vector)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f64>()
            .sqrt(),
        "dot" => dot,
        _ => {
            let na = a.vector.iter().map(|x| x * x).sum::<f64>().sqrt();
            let nb = b.vector.iter().map(|x| x * x).sum::<f64>().sqrt();
            if na == 0.0 || nb == 0.0 {
                return Err(invalid(
                    "invalid-input",
                    "the cosine of a zero vector is undefined".into(),
                ));
            }
            dot / (na * nb)
        }
    })
}

fn compare(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let a = embedding(ctx.input_value("a")?)?;
    let b = embedding(ctx.input_value("b")?)?;
    let metric = ctx.input_variant("metric")?.to_string();
    ctx.set_output("value", Value::Float(measure(&a, &b, &metric)?))
}

fn nearest(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let query = embedding(ctx.input_value("query")?)?;
    let Value::List(refs) = ctx.input_value("references")?.clone() else {
        return Err(invalid(
            "invalid-input",
            "`references` is not a list".into(),
        ));
    };
    let labels = texts(ctx, "labels")?;
    if !labels.is_empty() && labels.len() != refs.len() {
        return Err(invalid(
            "label-mismatch",
            format!("{} labels for {} references", labels.len(), refs.len()),
        ));
    }
    let metric = ctx.input_variant("metric")?.to_string();
    let values = refs
        .items()
        .iter()
        .map(|r| measure(&query, &embedding(r)?, &metric))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(first) = values.first() else {
        return Err(invalid("empty-list", "no references".into()));
    };
    // Euclidean: the smallest distance; cosine and dot: the largest.
    let smaller_is_better = metric == "euclidean";
    let mut best = 0;
    let mut best_v = *first;
    for (i, &v) in values.iter().enumerate().skip(1) {
        if (smaller_is_better && v < best_v) || (!smaller_is_better && v > best_v) {
            best = i;
            best_v = v;
        }
    }
    ctx.set_output("index", Value::Int(best as i64))?;
    ctx.set_output(
        "label",
        Value::from(labels.get(best).cloned().unwrap_or_default()),
    )?;
    ctx.set_output("value", Value::Float(best_v))?;
    ctx.set_output(
        "values",
        list(
            core_types::FLOAT,
            values.into_iter().map(Value::Float).collect(),
        )?,
    )
}

fn ctc(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t: Tensor = ctx.input("scores")?;
    let s = leading(&t, 2);
    let (steps, classes) = match s.as_slice() {
        [t, c] => (*t, *c),
        // [T, 1, C] as some recognisers write it.
        [t, 1, c] => (*t, *c),
        other => {
            return Err(invalid(
                "invalid-shape",
                format!("scores are [T, C], not {other:?}"),
            ));
        }
    };
    let alphabet: std::sync::Arc<str> = ctx.input("alphabet")?;
    // One token per class after the blank: the alphabet's characters, or
    // else the listed characters (a model's labels) and the trailing ones.
    let mut chars: Vec<String> = alphabet.chars().map(String::from).collect();
    if chars.is_empty() {
        chars = crate::strings(ctx, "characters")?;
        let trailing: std::sync::Arc<str> = ctx.input("trailing")?;
        chars.extend(trailing.chars().map(String::from));
    }
    let blank: i64 = ctx.input("blank")?;
    let blank = usize::try_from(blank)
        .ok()
        .filter(|b| *b < classes)
        .ok_or_else(|| {
            invalid(
                "invalid-class",
                format!("the blank index {blank} is not one of {classes} classes"),
            )
        })?;
    if chars.len() + 1 != classes {
        return Err(invalid(
            "label-mismatch",
            format!(
                "{} characters and a blank make {} classes; the model has {classes}",
                chars.len(),
                chars.len() + 1
            ),
        ));
    }
    let softmax: bool = ctx.input("softmax")?;
    let v = values(&t)?;
    let mut text = String::new();
    let mut positions = Vec::new();
    let mut characters = Vec::new();
    let mut sum = 0.0;
    let mut previous = None;
    for step in 0..steps {
        let mut row: Vec<f64> = v[step * classes..(step + 1) * classes].to_vec();
        if softmax {
            let max = row.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let e: Vec<f64> = row.iter().map(|x| (x - max).exp()).collect();
            let total: f64 = e.iter().sum();
            row = e.into_iter().map(|x| x / total).collect();
        }
        let mut best = 0;
        for c in 1..classes {
            if row[c] > row[best] {
                best = c;
            }
        }
        if best != blank && previous != Some(best) {
            // Classes after the blank are shifted by one.
            let index = if best > blank { best - 1 } else { best };
            text.push_str(&chars[index]);
            positions.push(Value::Int(step as i64));
            characters.push(Value::structure(
                OCR_CHARACTER,
                vec![
                    (
                        FieldId::from_static("index"),
                        Value::Int(characters.len() as i64),
                    ),
                    (
                        FieldId::from_static("text"),
                        Value::from(chars[index].clone()),
                    ),
                    (FieldId::from_static("class_id"), Value::Int(best as i64)),
                    (FieldId::from_static("step"), Value::Int(step as i64)),
                    (
                        FieldId::from_static("position"),
                        Value::Float((step as f64 + 0.5) / steps as f64),
                    ),
                    (FieldId::from_static("score"), Value::Float(row[best])),
                ],
            ));
            sum += row[best];
        }
        previous = Some(best);
    }
    let n = positions.len();
    ctx.set_output("text", Value::from(text))?;
    ctx.set_output(
        "score",
        Value::Float(if n == 0 { 0.0 } else { sum / n as f64 }),
    )?;
    ctx.set_output("steps", list(core_types::INT, positions)?)?;
    ctx.set_output("characters", list(OCR_CHARACTER, characters)?)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let variant = |id: &'static str, d: &str| {
        EnumVariant::new(VariantId::from_static(id), id).with_description(d)
    };
    r.register_type(TypeDefinition::enumeration(
        METRIC,
        "Embedding Metric",
        "How two embeddings are compared.",
        vec![
            variant(
                "cosine",
                "The cosine of the angle (−1 to 1, larger is closer).",
            ),
            variant("euclidean", "The Euclidean distance (smaller is closer)."),
            variant("dot", "The dot product (larger is closer)."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        KEYPOINT_FORMAT,
        "Keypoint Format",
        "How a model gives keypoints.",
        vec![
            variant(
                "heatmaps",
                "One map per keypoint [K, H, W]: the best cell's centre.",
            ),
            variant(
                "points",
                "Coordinates [K, 2] or [K, 3] with a score, in the reference's pixels.",
            ),
        ],
    ));
    let field = |id: &'static str, name: &str, ty: Type, d: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(d)
    };
    let keypoint = TypeDefinition::structure(
        KEYPOINT,
        "Keypoint",
        "A named point a model estimated, in the frame of the image it saw. An estimate, not a \
         calibrated measurement.",
        vec![
            field(
                "index",
                "Index",
                core_types::INT.into(),
                "The keypoint's index in the model.",
            ),
            field(
                "name",
                "Name",
                core_types::STRING.into(),
                "Its name, if names were given.",
            ),
            field("point", "Point", POINT.into(), "Where it is in the frame."),
            field(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "The model's score for it.",
            ),
            field(
                "visible",
                "Visible",
                core_types::BOOL.into(),
                "The score reaches the threshold.",
            ),
        ],
    );
    r.register_struct_nodes(&keypoint, "AI/Results")?;
    r.register_type(keypoint);
    let character = TypeDefinition::structure(
        OCR_CHARACTER,
        "OCR Character",
        "One character a CTC decoder emitted: where it is along the line (the model's time \
         steps, not pixels) and the score of its step.",
        vec![
            field(
                "index",
                "Index",
                core_types::INT.into(),
                "0, 1, … in reading order.",
            ),
            field("text", "Text", core_types::STRING.into(), "The character."),
            field(
                "class_id",
                "Class Id",
                core_types::INT.into(),
                "The model's class.",
            ),
            field(
                "step",
                "Step",
                core_types::INT.into(),
                "The time step it was emitted at.",
            ),
            field(
                "position",
                "Position",
                core_types::FLOAT.into(),
                "(step + ½) / steps: 0 at the line's start, 1 at its end, in the model input's \
                 width (padding included).",
            ),
            field(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "The step's winning value (a probability after Softmax).",
            ),
        ],
    );
    r.register_struct_nodes(&character, "AI/Results")?;
    r.register_type(character);
    let embedding = TypeDefinition::structure(
        EMBEDDING,
        "Embedding",
        "A vector a model made, comparable only with vectors of the same model, version and \
         dimension.",
        vec![
            field("vector", "Vector", core_types::TENSOR.into(), "1-D f32."),
            field(
                "model",
                "Model",
                core_types::STRING.into(),
                "The producing model's id and version.",
            ),
            field(
                "dimension",
                "Dimension",
                core_types::INT.into(),
                "Its length.",
            ),
            field(
                "normalized",
                "Normalised",
                core_types::BOOL.into(),
                "Whether it has unit length.",
            ),
        ],
    );
    r.register_struct_nodes(&embedding, "AI/Results")?;
    r.register_type(embedding);
    let input = |id: &'static str, name: &str, ty: Type, d: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let output = |id: &'static str, name: &str, ty: Type, d: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let tensor = || Type::from(core_types::TENSOR);
    let metric = || {
        input("metric", "Metric", METRIC.into(), "How they are compared.")
            .with_default(Literal::String("cosine".into()))
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.keypoints.decode"),
            "Decode Keypoints",
        )
        .with_description(
            "Keypoints from heatmaps [K, H, W] (the best cell per map, first on ties, at the \
                 cell's centre: no sub-cell refinement) or from points [K, 2] / [K, 3] in the \
                 reference's pixels, mapped into the reference's frame. A pose comes from two \
                 keypoints with `std.transform.from_points`.",
        )
        .with_category("AI/Results")
        .with_input(input(
            "tensor",
            "Tensor",
            tensor(),
            "Heatmaps or points (a leading batch of 1 allowed).",
        ))
        .with_input(
            input(
                "format",
                "Format",
                KEYPOINT_FORMAT.into(),
                "How the model gives keypoints.",
            )
            .with_default(Literal::String("heatmaps".into())),
        )
        .with_input(
            input(
                "names",
                "Names",
                Type::list(core_types::STRING.into()),
                "One per keypoint.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(
            input(
                "score_threshold",
                "Score Threshold",
                core_types::FLOAT.into(),
                "Visible at or above it.",
            )
            .with_default(Literal::Float(0.0)),
        )
        .with_input(input(
            "reference",
            "Reference",
            core_types::IMAGE.into(),
            "The image the model saw.",
        ))
        .with_output(output(
            "keypoints",
            "Keypoints",
            Type::list(KEYPOINT.into()),
            "In model order.",
        )),
        stateless(keypoints),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.embedding.from_tensor"),
            "Embedding from Tensor",
        )
        .with_description(
            "An embedding from a float tensor (flattened), naming the model and version \
                 that made it, optionally normalised to unit length.",
        )
        .with_category("AI/Results")
        .with_input(input(
            "tensor",
            "Tensor",
            tensor(),
            "The model's output vector.",
        ))
        .with_input(input(
            "model",
            "Model",
            core_types::STRING.into(),
            "The producing model's id and version (`acme.parts 2.1`).",
        ))
        .with_input(
            input(
                "normalize",
                "Normalise",
                core_types::BOOL.into(),
                "Scale to unit length.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_output(output(
            "embedding",
            "Embedding",
            EMBEDDING.into(),
            "The embedding.",
        )),
        stateless(embed),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.embedding.compare"),
            "Compare Embeddings",
        )
        .with_description(
            "Cosine, Euclidean distance or dot product of two embeddings of the same model \
                 and dimension (`incompatible-embeddings` otherwise: a matching length is not \
                 enough).",
        )
        .with_category("AI/Results")
        .with_input(input("a", "A", EMBEDDING.into(), "One embedding."))
        .with_input(input("b", "B", EMBEDDING.into(), "The other."))
        .with_input(metric())
        .with_output(output(
            "value",
            "Value",
            core_types::FLOAT.into(),
            "The metric's value.",
        )),
        stateless(compare),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.embedding.nearest"),
            "Nearest Embedding",
        )
        .with_description(
            "The reference closest to the query (smallest distance, or largest cosine or \
                 dot product; the first on ties) with its label and value, and every \
                 reference's value. All must come from the query's model.",
        )
        .with_category("AI/Results")
        .with_input(input(
            "query",
            "Query",
            EMBEDDING.into(),
            "The embedding to identify.",
        ))
        .with_input(input(
            "references",
            "References",
            Type::list(EMBEDDING.into()),
            "Known embeddings.",
        ))
        .with_input(
            input(
                "labels",
                "Labels",
                Type::list(core_types::STRING.into()),
                "One per reference.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(metric())
        .with_output(output(
            "index",
            "Index",
            core_types::INT.into(),
            "The closest reference.",
        ))
        .with_output(output(
            "label",
            "Label",
            core_types::STRING.into(),
            "Its label.",
        ))
        .with_output(output(
            "value",
            "Value",
            core_types::FLOAT.into(),
            "Its metric value.",
        ))
        .with_output(output(
            "values",
            "Values",
            Type::list(core_types::FLOAT.into()),
            "Every reference's value, in order.",
        )),
        stateless(nearest),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.ocr.ctc_decode"), "CTC Decode")
            .with_description(
                "Greedy CTC decoding of per-step class scores [T, C] (a leading batch of 1, or \
                 [T, 1, C], allowed): optional softmax, the best class per step, repeats \
                 collapsed, blanks removed. Alphabet lists one character per class after the \
                 blank, in class order; Blank is its index. Score is the mean of the chosen \
                 classes' values over the emitted steps (not a probability unless the model was \
                 trained for it). Recognised text is untrusted data.",
            )
            .with_category("AI/Results")
            .with_input(input("scores", "Scores", tensor(), "[T, C]."))
            .with_input(
                input(
                    "alphabet",
                    "Alphabet",
                    core_types::STRING.into(),
                    "The characters of classes other than the blank, in order. Empty: Characters \
                     and Trailing.",
                )
                .with_default(Literal::String(String::new())),
            )
            .with_input(
                input(
                    "characters",
                    "Characters",
                    Type::list(core_types::STRING.into()),
                    "Used when Alphabet is empty: the text of each class after the blank, in order \
                     (a model's labels, as its resource records them).",
                )
                .with_default(Literal::List(Vec::new())),
            )
            .with_input(
                input(
                    "trailing",
                    "Trailing",
                    core_types::STRING.into(),
                    "Used with Characters: characters of the classes after the listed ones, one \
                     each (PaddleOCR adds a space after its dictionary).",
                )
                .with_default(Literal::String(String::new())),
            )
            .with_input(
                input(
                    "blank",
                    "Blank",
                    core_types::INT.into(),
                    "The blank class's index.",
                )
                .with_default(Literal::Int(0)),
            )
            .with_input(
                input(
                    "softmax",
                    "Softmax",
                    core_types::BOOL.into(),
                    "Apply softmax per step first.",
                )
                .with_default(Literal::Bool(true)),
            )
            .with_output(output(
                "text",
                "Text",
                core_types::STRING.into(),
                "The decoded text.",
            ))
            .with_output(output(
                "score",
                "Score",
                core_types::FLOAT.into(),
                "Mean value of the emitted characters.",
            ))
            .with_output(output(
                "steps",
                "Steps",
                Type::list(core_types::INT.into()),
                "The time step of each character.",
            ))
            .with_output(output(
                "characters",
                "Characters",
                Type::list(OCR_CHARACTER.into()),
                "Each emitted character with its class, time step, position along the line \
                 and score.",
            )),
        stateless(ctc),
    );
    Ok(())
}
