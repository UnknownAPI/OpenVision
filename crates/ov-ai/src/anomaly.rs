//! Anomaly detection results (ADR 0053): the diagonal Gaussian deviation
//! against reference statistics, and the decoding of an anomaly map into a
//! normalised map, a mask, scores, a decision and a peak — kept apart.

use ov_core::{
    EnumVariant, ExecContext, HostData, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Tensor, Type, TypeDefinition,
    TypeId, Value, VariantId, broadcast_shapes, core_types, stateless,
};

use crate::post::{invalid, placed, placement, point};

pub const NORMALIZATION: TypeId = TypeId::from_static("ai.anomaly_normalization");
pub const IMAGE_SCORE: TypeId = TypeId::from_static("ai.anomaly_image_score");

fn floats(t: &Tensor, what: &str) -> Result<Vec<f64>, NodeError> {
    if !t.element().is_float() {
        return Err(invalid(
            "unsupported-element-type",
            format!("{what} must be a float tensor, not {}", t.element()),
        ));
    }
    Ok(t.head(t.len())
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect())
}

fn standard_score(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let f: Tensor = ctx.input("features")?;
    let m: Tensor = ctx.input("mean")?;
    let s: Tensor = ctx.input("std")?;
    let epsilon: f64 = ctx.input("epsilon")?;
    if epsilon.is_nan() || epsilon < 0.0 || !epsilon.is_finite() {
        return Err(invalid(
            "invalid-range",
            "epsilon is finite and not negative".into(),
        ));
    }
    let shape = broadcast_shapes(f.shape(), m.shape())
        .and_then(|sh| broadcast_shapes(&sh, s.shape()))
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    let b = |t: &Tensor, what: &str| -> Result<Vec<f64>, NodeError> {
        let v = t
            .broadcast_to(&shape)
            .map_err(|e| invalid(e.code(), e.to_string()))?;
        floats(&v, what)
    };
    let (fv, mv, sv) = (b(&f, "features")?, b(&m, "mean")?, b(&s, "std")?);
    let out: Vec<f32> = fv
        .iter()
        .zip(&mv)
        .zip(&sv)
        .map(|((x, mu), sd)| ((x - mu).abs() / (sd + epsilon)) as f32)
        .collect();
    let t = Tensor::from_host(&shape, HostData::from(out))
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    ctx.set_output("scores", t)
}

fn decode(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let map: Tensor = ctx.input("map")?;
    let reference: Image = ctx.input("reference")?;
    let mut shape = map.shape().to_vec();
    while shape.len() > 2 && shape[0] == 1 {
        shape.remove(0);
    }
    let [h, w] = shape.as_slice() else {
        return Err(invalid(
            "invalid-shape",
            format!(
                "an anomaly map is [H, W] (a leading batch of 1 allowed), not {:?}",
                map.shape()
            ),
        ));
    };
    let (h, w) = (*h, *w);
    if w == 0 || h == 0 || w > 65_536 || h > 65_536 {
        return Err(invalid(
            "invalid-shape",
            format!("a {w}×{h} map is not an image size"),
        ));
    }
    let raw = floats(&map, "the map")?;
    // Which cells are inspected: all, or the nonzero cells of a mask of the
    // map's size, or of the reference's size sampled at cell centres.
    let inspected: Vec<bool> = match ctx.input_value("inspection")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(m)) => {
                if m.format() != PixelFormat::Gray8 {
                    return Err(invalid(
                        "unsupported-format",
                        "the inspection mask is gray8".into(),
                    ));
                }
                let (mw, mh) = (m.width() as usize, m.height() as usize);
                if (mw, mh) == (w, h) {
                    (0..h)
                        .flat_map(|y| m.row(y)[..w].iter().map(|&v| v != 0).collect::<Vec<_>>())
                        .collect()
                } else if (mw, mh) == (reference.width() as usize, reference.height() as usize) {
                    (0..h)
                        .flat_map(|y| {
                            let py = ((y as f64 + 0.5) * mh as f64 / h as f64) as usize;
                            let row = m.row(py.min(mh - 1));
                            (0..w)
                                .map(|x| {
                                    let px = ((x as f64 + 0.5) * mw as f64 / w as f64) as usize;
                                    row[px.min(mw - 1)] != 0
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect()
                } else {
                    return Err(invalid(
                        "size-mismatch",
                        format!(
                            "the inspection mask is {mw}×{mh}; it must be the map's {w}×{h} or the reference's size"
                        ),
                    ));
                }
            }
            _ => vec![true; w * h],
        },
        _ => vec![true; w * h],
    };
    let (low, high): (f64, f64) = (ctx.input("low")?, ctx.input("high")?);
    let min_max = ctx.input_variant("normalization")? == "min_max";
    if min_max && (high.is_nan() || low.is_nan() || high <= low) {
        return Err(invalid("invalid-range", "high must be above low".into()));
    }
    let norm = |v: f64| if min_max { (v - low) / (high - low) } else { v };
    let pixel_threshold: f64 = ctx.input("pixel_threshold")?;
    let image_threshold: f64 = ctx.input("image_threshold")?;
    let use_mean = ctx.input_variant("image_score")? == "mean";
    let mut normalized = vec![0f32; w * h];
    let mut mask = vec![0u8; w * h];
    let (mut best, mut best_at, mut sum, mut n, mut cells) =
        (f64::NEG_INFINITY, None, 0.0, 0usize, 0i64);
    for q in 0..w * h {
        let v = raw[q];
        normalized[q] = norm(v) as f32;
        if !inspected[q] || v.is_nan() {
            continue;
        }
        n += 1;
        sum += v;
        if v > best {
            best = v;
            best_at = Some(q);
        }
        if norm(v) >= pixel_threshold {
            mask[q] = 255;
            cells += 1;
        }
    }
    let Some(peak) = best_at else {
        return Err(invalid(
            "empty-inspection",
            "no cell is inspected (or every value is NaN)".into(),
        ));
    };
    let raw_score = if use_mean { sum / n as f64 } else { best };
    let score = norm(raw_score);
    let spatial = placement(&reference)?;
    let (sx, sy) = (
        f64::from(reference.width()) / w as f64,
        f64::from(reference.height()) / h as f64,
    );
    let (px, py) = spatial.pixel_to_frame(
        ((peak % w) as f64 + 0.5) * sx,
        ((peak / w) as f64 + 0.5) * sy,
    );
    let (wu, hu) = (w as u32, h as u32);
    ctx.set_output(
        "map",
        placed(
            wu,
            hu,
            PixelFormat::Gray32F,
            normalized.iter().flat_map(|v| v.to_le_bytes()).collect(),
            &reference,
        )?,
    )?;
    ctx.set_output(
        "mask",
        placed(wu, hu, PixelFormat::Gray8, mask, &reference)?,
    )?;
    ctx.set_output("raw_score", Value::Float(raw_score))?;
    ctx.set_output("score", Value::Float(score))?;
    ctx.set_output("anomalous", Value::Bool(score >= image_threshold))?;
    ctx.set_output("peak", point(px, py, &spatial.frame))?;
    ctx.set_output("cells", Value::Int(cells))
}

pub(crate) fn register(r: &mut Registrar) {
    let variant = |id: &'static str, d: &str| {
        EnumVariant::new(VariantId::from_static(id), id).with_description(d)
    };
    r.register_type(TypeDefinition::enumeration(
        NORMALIZATION,
        "Anomaly Normalisation",
        "How raw anomaly values are put on a scale before thresholds compare them.",
        vec![
            variant("none", "The raw values."),
            variant("min_max", "(v − Low) / (High − Low), not clamped (Low and High from good parts, for example)."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        IMAGE_SCORE,
        "Anomaly Image Score",
        "How one score for the whole image comes from the map.",
        vec![
            variant("max", "The largest inspected value."),
            variant("mean", "The mean of the inspected values."),
        ],
    ));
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
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.anomaly.standard_score"),
            "Standard Score",
        )
        .with_description(
            "|features − mean| / (std + ε) elementwise (shapes broadcast, float tensors), as \
                 f32: how many reference deviations each value is from the reference mean \
                 (a diagonal Gaussian model). The reference statistics are tensors computed \
                 from good samples (`std.tensor.stack`, `std.tensor.reduce`) and saved as \
                 resources (ADR 0053).",
        )
        .with_category("AI/Anomaly")
        .with_input(input(
            "features",
            "Features",
            tensor(),
            "The sample's features.",
        ))
        .with_input(input("mean", "Mean", tensor(), "The reference mean."))
        .with_input(input(
            "std",
            "Standard Deviation",
            tensor(),
            "The reference standard deviation.",
        ))
        .with_input(float(
            "epsilon",
            "ε",
            1e-6,
            "Added to the deviation, so a constant reference divides by something.",
        ))
        .with_output(output(
            "scores",
            "Scores",
            tensor(),
            "f32, the broadcast shape.",
        )),
        stateless(standard_score),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.anomaly.decode"), "Decode Anomaly Map")
            .with_description(
                "Decodes an anomaly map [H, W] (a leading batch of 1 allowed): the normalised \
                 map (gray32f) and the mask of cells at or above Pixel Threshold (gray8 0/255), \
                 placed over the reference image; the raw image score (the maximum or mean of \
                 the inspected cells), the normalised score and the decision Anomalous (score \
                 at or above Image Threshold); the peak in the frame. Only cells inside the \
                 inspection mask count. Regions: `std.segment.label` and `std.segment.blobs` on \
                 the mask. An anomaly is not a defect, and scores of different models are not \
                 comparable (ADR 0053).",
            )
            .with_category("AI/Anomaly")
            .with_input(input("map", "Map", tensor(), "Anomaly values, [H, W]."))
            .with_input(input("normalization", "Normalisation", NORMALIZATION.into(), "Applied before thresholds.").with_default(Literal::String("none".into())))
            .with_input(float("low", "Low", 0.0, "For min_max: the value that becomes 0."))
            .with_input(float("high", "High", 1.0, "For min_max: the value that becomes 1."))
            .with_input(float("pixel_threshold", "Pixel Threshold", 0.5, "A cell is anomalous at or above it (normalised)."))
            .with_input(float("image_threshold", "Image Threshold", 0.5, "The image is anomalous at or above it (normalised)."))
            .with_input(input("image_score", "Image Score", IMAGE_SCORE.into(), "How the image score is made.").with_default(Literal::String("max".into())))
            .with_input(input("inspection", "Inspection Mask", Type::optional(core_types::IMAGE.into()), "gray8, nonzero where to inspect (the map's or the reference's size); none: everywhere.").with_default(Literal::Null))
            .with_input(input("reference", "Reference", core_types::IMAGE.into(), "The image the model saw: the map is placed over it."))
            .with_output(output("map", "Map", core_types::IMAGE.into(), "gray32f normalised map."))
            .with_output(output("mask", "Mask", core_types::IMAGE.into(), "gray8 0/255 anomalous cells."))
            .with_output(output("raw_score", "Raw Score", core_types::FLOAT.into(), "The image score before normalisation."))
            .with_output(output("score", "Score", core_types::FLOAT.into(), "The normalised image score (not a probability)."))
            .with_output(output("anomalous", "Anomalous", core_types::BOOL.into(), "Score at or above Image Threshold: a decision, not an application outcome."))
            .with_output(output("peak", "Peak", TypeId::from_static("std.point2d").into(), "The centre of the highest inspected cell, in the frame."))
            .with_output(output("cells", "Cells", core_types::INT.into(), "Cells in the mask.")),
        stateless(decode),
    );
}
