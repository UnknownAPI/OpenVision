//! Semantic and instance segmentation (ADR 0052): score grids decoded into
//! the representations the classical tools use — `gray32s` label images,
//! `gray8` 0/255 masks, `gray32f` fields — placed over the image the model
//! saw.

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, HostData, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar,
    RegistryError, Tensor, Type, TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::post::{invalid, list, placed, placement, point, vector};
use crate::tasks::ACTIVATION;

pub const INSTANCE: TypeId = TypeId::from_static("ai.instance");
pub const OVERLAP: TypeId = TypeId::from_static("ai.overlap_policy");
const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
/// The cells one class got in a semantic segmentation (ADR 0059).
pub const CLASS_AREA: TypeId = TypeId::from_static("ai.class_area");

/// A tensor's elements as `f64` and its shape with leading axes of length
/// 1 (a batch of one) dropped down to `rank`; inner axes of length 1 stay.
fn leading(t: &Tensor, rank: usize) -> Result<(Vec<usize>, Vec<f64>), NodeError> {
    let mut shape = t.shape().to_vec();
    while shape.len() > rank && shape[0] == 1 {
        shape.remove(0);
    }
    // Contiguous f32 and f64 tensors (what models give) are read straight
    // from their buffer; anything else element by element (measured: the
    // generic path was most of the decoding time at 4096 × 3000, M6.5-M).
    let values = match t.as_host_slice() {
        Some(ov_core::tensor::HostSlice::F32(v)) => v.iter().map(|&x| f64::from(x)).collect(),
        Some(ov_core::tensor::HostSlice::F64(v)) => v.to_vec(),
        _ => t
            .head(t.len())
            .map_err(|e| invalid(e.code(), e.to_string()))?
            .into_iter()
            .map(ov_core::Element::as_f64)
            .collect(),
    };
    Ok((shape, values))
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn size(w: usize, h: usize) -> Result<(u32, u32), NodeError> {
    if w == 0 || h == 0 || w > 65_536 || h > 65_536 {
        return Err(invalid(
            "invalid-shape",
            format!("a {w}×{h} grid is not an image size"),
        ));
    }
    Ok((w as u32, h as u32))
}

fn ints(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn semantic(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let scores: Tensor = ctx.input("scores")?;
    let reference: Image = ctx.input("reference")?;
    let (shape, values) = leading(&scores, 3)?;
    let (c, h, w, binary) = match shape.as_slice() {
        [h, w] | [1, h, w] => (1, *h, *w, true),
        [c, h, w] => (*c, *h, *w, false),
        other => {
            return Err(invalid(
                "invalid-shape",
                format!(
                    "scores must be [C, H, W] or [H, W] (a leading batch of 1 allowed), not {other:?}"
                ),
            ));
        }
    };
    let (wu, hu) = size(w, h)?;
    let n = w * h;
    let activation = ctx.input_variant("activation")?;
    let (softmax, logistic) = (activation == "softmax", activation == "sigmoid");
    let min_score = match ctx.input_value("min_score")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Float(f)) => Some(*f),
            Some(Value::Int(i)) => Some(*i as f64),
            _ => None,
        },
        _ => None,
    };
    let unassigned: i64 = ctx.input("unassigned")?;
    let unassigned = i32::try_from(unassigned).map_err(|_| {
        invalid(
            "invalid-label",
            "the unassigned label is outside i32".into(),
        )
    })?;
    let background: i64 = ctx.input("background")?;
    let class: i64 = ctx.input("class")?;
    let mut labels = vec![unassigned; n];
    let mut confidence = vec![0f32; n];
    let mut cells = vec![0i64; c.max(2)];
    let mut score_sums = vec![0f64; c.max(2)];
    let names = crate::strings(ctx, "labels")?;
    // One row of class scores, reused for every cell.
    let mut row: Vec<f64> = Vec::with_capacity(c);
    for p in 0..n {
        if p % 65_536 == 0 && ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let (label, score) = if binary {
            let v = values[p];
            let v = if logistic { sigmoid(v) } else { v };
            // One channel: the foreground score; at least the threshold
            // (0.5 without one) is class 1.
            let t = min_score.unwrap_or(0.5);
            (if v >= t { 1 } else { 0 }, v)
        } else {
            row.clear();
            row.extend((0..c).map(|k| values[k * n + p]));
            if softmax {
                let max = row.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let mut sum = 0.0;
                for x in row.iter_mut() {
                    *x = (*x - max).exp();
                    sum += *x;
                }
                for x in row.iter_mut() {
                    *x /= sum;
                }
            } else if logistic {
                for x in row.iter_mut() {
                    *x = sigmoid(*x);
                }
            }
            let mut best = 0;
            for k in 1..c {
                if row[k] > row[best] || (row[best].is_nan() && !row[k].is_nan()) {
                    best = k;
                }
            }
            let score = row[best];
            match min_score {
                // NaN never reaches the minimum.
                Some(t) if score.partial_cmp(&t).is_none_or(|o| o.is_lt()) => (unassigned, score),
                _ => (best as i32, score),
            }
        };
        labels[p] = label;
        confidence[p] = score as f32;
        if label >= 0
            && let Some(count) = cells.get_mut(label as usize)
        {
            *count += 1;
            score_sums[label as usize] += score;
        }
    }
    let mask: Vec<u8> = labels
        .iter()
        .map(|&l| {
            let on = if class >= 0 {
                i64::from(l) == class
            } else {
                l != unassigned && i64::from(l) != background
            };
            if on { 255 } else { 0 }
        })
        .collect();
    let cells_list = Value::list(
        core_types::INT.into(),
        cells
            .iter()
            .take(if binary { 2 } else { c })
            .map(|&v| Value::Int(v))
            .collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output(
        "labels",
        placed(wu, hu, PixelFormat::Gray32S, ints(&labels), &reference)?,
    )?;
    ctx.set_output(
        "confidence",
        placed(
            wu,
            hu,
            PixelFormat::Gray32F,
            confidence.iter().flat_map(|v| v.to_le_bytes()).collect(),
            &reference,
        )?,
    )?;
    ctx.set_output(
        "mask",
        placed(wu, hu, PixelFormat::Gray8, mask, &reference)?,
    )?;
    // The classes present, largest first (ties: lower index).
    let mut present: Vec<usize> = (0..if binary { 2 } else { c })
        .filter(|&k| cells[k] > 0)
        .collect();
    present.sort_by(|&a, &b| cells[b].cmp(&cells[a]).then(a.cmp(&b)));
    let (sx, sy) = (
        f64::from(reference.width()) / w as f64,
        f64::from(reference.height()) / h as f64,
    );
    let classes: Vec<Value> = present
        .iter()
        .map(|&k| {
            Value::structure(
                CLASS_AREA,
                vec![
                    (FieldId::from_static("class_id"), Value::Int(k as i64)),
                    (
                        FieldId::from_static("label"),
                        Value::from(names.get(k).cloned().unwrap_or_default()),
                    ),
                    (FieldId::from_static("cells"), Value::Int(cells[k])),
                    (
                        FieldId::from_static("fraction"),
                        Value::Float(cells[k] as f64 / n as f64),
                    ),
                    (
                        FieldId::from_static("pixels"),
                        Value::Float(cells[k] as f64 * sx * sy),
                    ),
                    (
                        FieldId::from_static("mean_score"),
                        Value::Float(score_sums[k] / cells[k] as f64),
                    ),
                ],
            )
        })
        .collect();
    ctx.set_output("cells", cells_list)?;
    ctx.set_output("classes", list(CLASS_AREA, classes)?)
}

fn prototypes(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let protos: Tensor = ctx.input("prototypes")?;
    let coefficients: Tensor = ctx.input("coefficients")?;
    let (shape, p) = leading(&protos, 3)?;
    let [k, h, w] = shape.as_slice() else {
        return Err(invalid(
            "invalid-shape",
            format!("prototypes must be [K, H, W], not {shape:?}"),
        ));
    };
    let (k, h, w) = (*k, *h, *w);
    let c = crate::post::rows(&coefficients, k, "coefficients")?;
    let apply_sigmoid: bool = ctx.input("sigmoid")?;
    let n = c.len();
    let cells = h * w;
    let mut out = vec![0f32; n * cells];
    for (i, coeffs) in c.iter().enumerate() {
        if ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        for q in 0..cells {
            let v: f64 = (0..k).map(|j| coeffs[j] * p[j * cells + q]).sum();
            out[i * cells + q] = (if apply_sigmoid { sigmoid(v) } else { v }) as f32;
        }
    }
    let t = Tensor::from_host(&[n, h, w], HostData::from(out))
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    ctx.set_output("masks", t)
}

/// Bilinear sampling of an `m` × `m` mask at the size `w` × `h`, with
/// OpenCV's `INTER_LINEAR` convention (pixel centres: `(d + 0.5) · s − 0.5`,
/// clamped to the edges), as the Mask R-CNN model card's `cv2.resize` does.
pub fn resize_box_mask(mask: &[f64], m: usize, w: usize, h: usize) -> Vec<f64> {
    let coordinates = |out: usize| -> Vec<(usize, usize, f64)> {
        let scale = m as f64 / out as f64;
        (0..out)
            .map(|d| {
                let src = ((d as f64 + 0.5) * scale - 0.5).max(0.0);
                let i0 = (src.floor() as usize).min(m - 1);
                let i1 = (i0 + 1).min(m - 1);
                (i0, i1, src - i0 as f64)
            })
            .collect()
    };
    let (xs, ys) = (coordinates(w), coordinates(h));
    let mut out = Vec::with_capacity(w * h);
    for &(y0, y1, fy) in &ys {
        for &(x0, x1, fx) in &xs {
            let top = mask[y0 * m + x0] * (1.0 - fx) + mask[y0 * m + x1] * fx;
            let bottom = mask[y1 * m + x0] * (1.0 - fx) + mask[y1 * m + x1] * fx;
            out.push(top * (1.0 - fy) + bottom * fy);
        }
    }
    out
}

fn box_masks(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let boxes: Tensor = ctx.input("boxes")?;
    let masks: Tensor = ctx.input("masks")?;
    let scores: Tensor = ctx.input("scores")?;
    let reference: Image = ctx.input("reference")?;
    let score_threshold: f64 = ctx.input("score_threshold")?;
    let max_instances: i64 = ctx.input("max_instances")?;
    let boxes = crate::post::rows(&boxes, 4, "boxes")?;
    let scores = vector(&scores, "scores")?;
    let n = boxes.len();
    let (n_masks, m) = match masks.shape() {
        [k, 1, a, b] | [k, a, b] if a == b => (*k, *a),
        other => {
            return Err(invalid(
                "invalid-shape",
                format!("box masks must be [N, 1, M, M] or [N, M, M], not {other:?}"),
            ));
        }
    };
    if n_masks != n || scores.len() != n {
        return Err(invalid(
            "shape-mismatch",
            format!("{n} boxes, {n_masks} masks and {} scores", scores.len()),
        ));
    }
    let classes: Option<Vec<f64>> = match ctx.input_value("classes")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Tensor(t)) => Some(vector(t, "classes")?),
            _ => None,
        },
        _ => None,
    };
    if classes.as_ref().is_some_and(|c| c.len() != n) {
        return Err(invalid(
            "shape-mismatch",
            format!("classes for {n} boxes differ in number"),
        ));
    }
    let (w, h) = (reference.width() as usize, reference.height() as usize);
    let mut keep: Vec<usize> = (0..n).filter(|&i| scores[i] >= score_threshold).collect();
    keep.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    if max_instances > 0 {
        keep.truncate(max_instances as usize);
    }
    let (_, values) = leading(&masks, 3)?;
    let mut out = vec![0f32; keep.len() * w * h];
    for (k, &i) in keep.iter().enumerate() {
        if ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let b = &boxes[i];
        if b.iter().any(|v| !v.is_finite()) {
            return Err(invalid("invalid-box", format!("box {i} is not finite")));
        }
        // As the model card: int() of the corners, the mask resized to
        // (x1 − x0 + 1) × (y1 − y0 + 1), pasted and clipped to the image.
        let (bx0, by0, bx1, by1) = (
            b[0].trunc() as i64,
            b[1].trunc() as i64,
            b[2].trunc() as i64,
            b[3].trunc() as i64,
        );
        let (bw, bh) = (
            (bx1 - bx0 + 1).max(1) as usize,
            (by1 - by0 + 1).max(1) as usize,
        );
        let resized = resize_box_mask(&values[i * m * m..(i + 1) * m * m], m, bw, bh);
        let plane = &mut out[k * w * h..(k + 1) * w * h];
        for y in 0..bh {
            let py = by0 + y as i64;
            if py < 0 || py >= h as i64 {
                continue;
            }
            for x in 0..bw {
                let px = bx0 + x as i64;
                if px < 0 || px >= w as i64 {
                    continue;
                }
                plane[py as usize * w + px as usize] = resized[y * bw + x] as f32;
            }
        }
    }
    let k = keep.len();
    let tensor = |shape: &[usize], data: Vec<f32>| {
        Tensor::from_host(shape, HostData::from(data)).map_err(|e| invalid(e.code(), e.to_string()))
    };
    ctx.set_output("masks", tensor(&[k, h, w], out)?)?;
    ctx.set_output(
        "scores",
        tensor(&[k], keep.iter().map(|&i| scores[i] as f32).collect())?,
    )?;
    ctx.set_output(
        "classes",
        tensor(
            &[k],
            keep.iter()
                .map(|&i| classes.as_ref().map_or(0.0, |c| c[i]) as f32)
                .collect(),
        )?,
    )?;
    ctx.set_output(
        "boxes",
        tensor(
            &[k, 4],
            keep.iter()
                .flat_map(|&i| boxes[i].iter().map(|&v| v as f32))
                .collect(),
        )?,
    )
}

fn instances(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let masks: Tensor = ctx.input("masks")?;
    let scores: Tensor = ctx.input("scores")?;
    let reference: Image = ctx.input("reference")?;
    let shape = masks.shape().to_vec();
    let (n, h, w) = match shape.as_slice() {
        [n, h, w] | [1, n, h, w] => (*n, *h, *w),
        other => {
            return Err(invalid(
                "invalid-shape",
                format!("masks must be [N, H, W], not {other:?}"),
            ));
        }
    };
    let (wu, hu) = size(w, h)?;
    let values: Vec<f64> = masks
        .head(masks.len())
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect();
    let scores = vector(&scores, "scores")?;
    if scores.len() != n {
        return Err(invalid(
            "shape-mismatch",
            format!("{} scores for {n} masks", scores.len()),
        ));
    }
    let classes: Vec<f64> = match ctx.input_value("classes")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Tensor(t)) => vector(t, "classes")?,
            _ => vec![0.0; n],
        },
        _ => vec![0.0; n],
    };
    if classes.len() != n {
        return Err(invalid(
            "shape-mismatch",
            format!("{} classes for {n} masks", classes.len()),
        ));
    }
    let labels: Vec<String> = match ctx.input_value("labels")? {
        Value::List(l) => l
            .items()
            .iter()
            .map(|v| v.to_string().trim_matches('"').to_string())
            .collect(),
        _ => Vec::new(),
    };
    let mask_threshold: f64 = ctx.input("mask_threshold")?;
    let score_threshold: f64 = ctx.input("score_threshold")?;
    let drop_empty: bool = ctx.input("drop_empty")?;
    let spatial = placement(&reference)?;
    let frame = spatial.frame.to_string();
    let (sx, sy) = (
        f64::from(reference.width()) / w as f64,
        f64::from(reference.height()) / h as f64,
    );
    let mut order: Vec<usize> = (0..n).filter(|&i| scores[i] >= score_threshold).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut items = Vec::new();
    let mut empty = 0;
    for &i in &order {
        let cells = &values[i * w * h..(i + 1) * w * h];
        let mut mask = vec![0u8; w * h];
        let (mut x0, mut y0, mut x1, mut y1, mut area) = (usize::MAX, usize::MAX, 0, 0, 0i64);
        for (q, &v) in cells.iter().enumerate() {
            if v >= mask_threshold {
                mask[q] = 255;
                let (x, y) = (q % w, q / w);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
                area += 1;
            }
        }
        if area == 0 {
            empty += 1;
            if drop_empty {
                continue;
            }
        }
        // Bounds of the mask's cells in the frame (through the reference).
        let bounds = if area > 0 {
            let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                .map(|(x, y)| spatial.pixel_to_frame(x as f64 * sx, y as f64 * sy));
            let (mut a, mut b, mut c2, mut d) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            for (x, y) in corners {
                a = a.min(x);
                b = b.min(y);
                c2 = c2.max(x);
                d = d.max(y);
            }
            (a, b, c2, d)
        } else {
            let (x, y) = spatial.pixel_to_frame(0.0, 0.0);
            (x, y, x, y)
        };
        let class = classes[i];
        if class < 0.0 || class.fract() != 0.0 || !class.is_finite() {
            return Err(invalid(
                "invalid-class",
                format!("{class} is not a class index"),
            ));
        }
        let class = class as usize;
        let rect = Value::structure(
            RECTANGLE,
            vec![
                (
                    FieldId::from_static("center"),
                    point(
                        (bounds.0 + bounds.2) / 2.0,
                        (bounds.1 + bounds.3) / 2.0,
                        &frame,
                    ),
                ),
                (
                    FieldId::from_static("width"),
                    Value::Float(bounds.2 - bounds.0),
                ),
                (
                    FieldId::from_static("height"),
                    Value::Float(bounds.3 - bounds.1),
                ),
            ],
        );
        items.push(Value::structure(
            INSTANCE,
            vec![
                (
                    FieldId::from_static("index"),
                    Value::Int(items.len() as i64),
                ),
                (FieldId::from_static("class_id"), Value::Int(class as i64)),
                (
                    FieldId::from_static("label"),
                    Value::from(labels.get(class).cloned().unwrap_or_default()),
                ),
                (FieldId::from_static("score"), Value::Float(scores[i])),
                (
                    FieldId::from_static("mask"),
                    Value::Image(placed(wu, hu, PixelFormat::Gray8, mask, &reference)?),
                ),
                (FieldId::from_static("cells"), Value::Int(area)),
                (FieldId::from_static("bounds"), rect),
            ],
        ));
    }
    ctx.set_output("count", Value::Int(items.len() as i64))?;
    ctx.set_output("empty", Value::Int(empty))?;
    ctx.set_output("instances", list(INSTANCE, items)?)
}

fn flatten(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let policy = ctx.input_variant("policy")?.to_string();
    let Value::List(items) = ctx.input_value("instances")?.clone() else {
        return Err(invalid("invalid-input", "`instances` is not a list".into()));
    };
    let mut layers: Vec<(f64, usize, Image)> = Vec::new();
    for (k, item) in items.items().iter().enumerate() {
        let s = item
            .as_struct()
            .ok_or_else(|| invalid("invalid-input", "an item is not an instance".into()))?;
        let score = match s.field("score") {
            Some(Value::Float(f)) => *f,
            _ => 0.0,
        };
        let Some(Value::Image(mask)) = s.field("mask") else {
            return Err(invalid("invalid-input", "an instance has no mask".into()));
        };
        layers.push((score, k, mask.clone()));
    }
    let Some(first) = layers.first().map(|l| l.2.clone()) else {
        return Err(invalid(
            "empty-list",
            "no instances to flatten: nothing gives the size".into(),
        ));
    };
    let (w, h) = (first.width() as usize, first.height() as usize);
    let mut out = vec![0i32; w * h];
    let mut owner_score = vec![f64::NEG_INFINITY; w * h];
    for (score, k, mask) in &layers {
        if (mask.width() as usize, mask.height() as usize) != (w, h)
            || mask.format() != PixelFormat::Gray8
        {
            return Err(invalid(
                "size-mismatch",
                "instance masks differ in size or format".into(),
            ));
        }
        for y in 0..h {
            let row = mask.row(y);
            for (x, &value) in row.iter().enumerate().take(w) {
                if value == 0 {
                    continue;
                }
                let p = y * w + x;
                let label = (*k + 1) as i32;
                if out[p] == 0 {
                    out[p] = label;
                    owner_score[p] = *score;
                } else {
                    match policy.as_str() {
                        "reject" => {
                            return Err(invalid(
                                "overlapping-instances",
                                format!("instances {} and {k} overlap at ({x}, {y})", out[p] - 1),
                            ));
                        }
                        "score" if *score > owner_score[p] => {
                            out[p] = label;
                            owner_score[p] = *score;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let image = Image::from_vec(w as u32, h as u32, PixelFormat::Gray32S, ints(&out))
        .map_err(|e| NodeError::internal(e.to_string()))?
        .derived_from(&first)
        .with_spatial(first.spatial().clone());
    ctx.set_output("labels", image)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let variant = |id: &'static str, d: &str| {
        EnumVariant::new(VariantId::from_static(id), id).with_description(d)
    };
    r.register_type(TypeDefinition::enumeration(
        OVERLAP,
        "Overlap Policy",
        "Which instance a pixel belongs to when instance masks overlap and one label image is made.",
        vec![
            variant("score", "The instance with the higher score."),
            variant("order", "The instance listed first."),
            variant("reject", "Overlaps are an error (`overlapping-instances`)."),
        ],
    ));
    let field = |id: &'static str, name: &str, ty: Type, d: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(d)
    };
    let class_area = TypeDefinition::structure(
        CLASS_AREA,
        "Class Area",
        "The cells one class got in a semantic segmentation. Pixels are the cells times the \
         area of one cell in the reference image: an area at the model's resolution expressed \
         in source pixels, not a segmentation at source resolution.",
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
                core_types::STRING.into(),
                "Its name, if labels were given.",
            ),
            field(
                "cells",
                "Cells",
                core_types::INT.into(),
                "Cells of the label image.",
            ),
            field(
                "fraction",
                "Fraction",
                core_types::FLOAT.into(),
                "Of all cells, unassigned included.",
            ),
            field(
                "pixels",
                "Pixels",
                core_types::FLOAT.into(),
                "Cells × one cell's area in reference pixels.",
            ),
            field(
                "mean_score",
                "Mean Score",
                core_types::FLOAT.into(),
                "Mean winning score of its cells (after the activation).",
            ),
        ],
    );
    r.register_struct_nodes(&class_area, "AI/Results")?;
    r.register_type(class_area);
    let instance = TypeDefinition::structure(
        INSTANCE,
        "Instance",
        "One segmented object: class, score and its own mask (gray8 0/255, placed over the \
         image the model saw). Instances may overlap; each keeps its mask. Index numbers the \
         instances of one run, not an object identity.",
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
                "The instance's score.",
            ),
            field(
                "mask",
                "Mask",
                core_types::IMAGE.into(),
                "gray8 0/255, placed over the reference image.",
            ),
            field(
                "cells",
                "Cells",
                core_types::INT.into(),
                "Mask cells (grid units; blob tools give frame areas).",
            ),
            field(
                "bounds",
                "Bounds",
                RECTANGLE.into(),
                "The mask's bounds in the frame.",
            ),
        ],
    );
    r.register_struct_nodes(&instance, "AI/Results")?;
    r.register_type(instance);
    let input = |id: &'static str, name: &str, ty: Type, d: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let output = |id: &'static str, name: &str, ty: Type, d: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let tensor = || Type::from(core_types::TENSOR);
    let image = || Type::from(core_types::IMAGE);
    let reference = || {
        input(
            "reference",
            "Reference",
            image(),
            "The image the model saw: results are placed over it.",
        )
    };
    let int = |id: &'static str, name: &str, v: i64, d: &str| {
        input(id, name, core_types::INT.into(), d).with_default(Literal::Int(v))
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.segment.semantic"),
            "Semantic Segmentation",
        )
        .with_description(
            "Decodes a score map [C, H, W] (a leading batch of 1 is \
                allowed), or a single channel [H, W] or [1, H, W], into a \
                label image (gray32s class indices, never colours), the \
                winning score (gray32f; for a single channel, the foreground \
                score) and a mask (gray8, 0 or 255) of one \
                class or of everything except the background, all placed over \
                the reference image. Each pixel takes its best class (on equal \
                scores the lower index); with Min Score, weaker pixels are \
                unassigned. A single channel is foreground from Min Score on \
                (0.5 without one). Resize label images with nearest-neighbour \
                interpolation only (ADR 0052).",
        )
        .with_category("AI/Results")
        .with_input(input("scores", "Scores", tensor(), "[C, H, W] or [H, W]."))
        .with_input(
            input(
                "activation",
                "Activation",
                ACTIVATION.into(),
                "Applied per pixel first (softmax over the classes).",
            )
            .with_default(Literal::String("none".into())),
        )
        .with_input(
            input(
                "min_score",
                "Min Score",
                Type::optional(core_types::FLOAT.into()),
                "Below it a pixel is unassigned; none: every pixel takes its best class.",
            )
            .with_default(Literal::Null),
        )
        .with_input(int(
            "unassigned",
            "Unassigned",
            -1,
            "The label of unassigned pixels.",
        ))
        .with_input(int(
            "background",
            "Background",
            0,
            "The background class (excluded from the mask).",
        ))
        .with_input(int(
            "class",
            "Mask Class",
            -1,
            "The class of the mask; −1: every assigned class but the background.",
        ))
        .with_input(
            input(
                "labels",
                "Labels",
                Type::list(core_types::STRING.into()),
                "Class names, by index (a model's labels); empty: none.",
            )
            .with_default(Literal::List(Vec::new())),
        )
        .with_input(reference())
        .with_output(output(
            "labels",
            "Labels",
            image(),
            "gray32s class index per cell.",
        ))
        .with_output(output(
            "confidence",
            "Confidence",
            image(),
            "gray32f winning score per cell; for a single channel, the foreground score.",
        ))
        .with_output(output("mask", "Mask", image(), "gray8 0/255."))
        .with_output(output(
            "cells",
            "Cells per Class",
            Type::list(core_types::INT.into()),
            "How many cells each class got.",
        ))
        .with_output(output(
            "classes",
            "Classes Present",
            Type::list(CLASS_AREA.into()),
            "The classes that got cells, largest first, with their area and mean score.",
        )),
        stateless(semantic),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("ai.segment.box_masks"), "Paste Box Masks")
            .with_description(
                "Instance masks from box-relative masks (Mask R-CNN family): each detection's M × M mask is resized bilinearly (OpenCV's INTER_LINEAR convention) to its box, corners truncated to whole pixels and the box taken inclusively, and pasted on the reference image's grid, clipped. Detections below the score threshold are dropped first, best score first, at most max_instances (0: all), which bounds the output to that many masks of the reference's size. Feed the outputs to ai.segment.instances.",
            )
            .with_category("AI/Results")
            .with_input(input("boxes", "Boxes", tensor(), "[N, 4] x_min, y_min, x_max, y_max in the reference's pixels."))
            .with_input(input("masks", "Box Masks", tensor(), "[N, 1, M, M] or [N, M, M] mask probabilities, relative to each box."))
            .with_input(input("scores", "Scores", tensor(), "[N] detection scores."))
            .with_input(
                input("classes", "Classes", Type::optional(tensor()), "[N] class indices, passed through.")
                    .with_default(Literal::Null),
            )
            .with_input(
                input("score_threshold", "Score Threshold", core_types::FLOAT.into(), "Detections below are dropped before pasting.")
                    .with_default(Literal::Float(0.5)),
            )
            .with_input(int("max_instances", "Max Instances", 100, "Most masks pasted, best first; 0: all."))
            .with_input(reference())
            .with_output(output("masks", "Masks", tensor(), "f32 [K, H, W] on the reference's grid."))
            .with_output(output("scores", "Scores", tensor(), "f32 [K], best first."))
            .with_output(output("classes", "Classes", tensor(), "f32 [K] (0 when none were given)."))
            .with_output(output("boxes", "Boxes", tensor(), "f32 [K, 4], as given.")),
        stateless(box_masks),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.segment.prototypes"),
            "Prototype Masks",
        )
        .with_description(
            "Instance masks from shared prototypes: masks[n] = Σ_k coefficients[n, k] × \
                 prototypes[k], with an optional sigmoid (YOLO-seg-style decoding; no family is \
                 assumed).",
        )
        .with_category("AI/Results")
        .with_input(input(
            "prototypes",
            "Prototypes",
            tensor(),
            "[K, H, W] (a leading batch of 1 allowed).",
        ))
        .with_input(input(
            "coefficients",
            "Coefficients",
            tensor(),
            "[N, K], one row per instance.",
        ))
        .with_input(
            input(
                "sigmoid",
                "Sigmoid",
                core_types::BOOL.into(),
                "Apply a sigmoid to each mask value.",
            )
            .with_default(Literal::Bool(true)),
        )
        .with_output(output("masks", "Masks", tensor(), "f32 [N, H, W].")),
        stateless(prototypes),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.segment.instances"),
            "Instance Segmentation",
        )
        .with_description(
            "Turns per-instance masks [N, H, W] with scores [N] (and optional classes [N]) \
                 into instances, best score first, each with its own gray8 mask (cells at or \
                 above Mask Threshold) placed over the reference image, its cell count and its \
                 bounds in the frame. Overlapping instances keep independent masks.",
        )
        .with_category("AI/Results")
        .with_input(input("masks", "Masks", tensor(), "[N, H, W] mask scores."))
        .with_input(input("scores", "Scores", tensor(), "[N] instance scores."))
        .with_input(
            input(
                "classes",
                "Classes",
                Type::optional(tensor()),
                "[N] class indices; none: class 0.",
            )
            .with_default(Literal::Null),
        )
        .with_input(
            input(
                "labels",
                "Labels",
                Type::list(core_types::STRING.into()),
                "Class names by index.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(
            input(
                "mask_threshold",
                "Mask Threshold",
                core_types::FLOAT.into(),
                "A cell belongs to the mask at or above it.",
            )
            .with_default(Literal::Float(0.5)),
        )
        .with_input(
            input(
                "score_threshold",
                "Score Threshold",
                core_types::FLOAT.into(),
                "Instances below are dropped.",
            )
            .with_default(Literal::Float(0.0)),
        )
        .with_input(
            input(
                "drop_empty",
                "Drop Empty",
                core_types::BOOL.into(),
                "Leave out instances whose mask has no cell: they are nowhere. `empty` says how \
                 many there were.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_input(reference())
        .with_output(output(
            "instances",
            "Instances",
            Type::list(INSTANCE.into()),
            "Best score first.",
        ))
        .with_output(output(
            "count",
            "Count",
            core_types::INT.into(),
            "How many.",
        ))
        .with_output(output(
            "empty",
            "Without Cells",
            core_types::INT.into(),
            "How many had a mask without any cell, dropped or not.",
        )),
        stateless(instances),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("ai.instances.flatten"),
            "Flatten Instances",
        )
        .with_description(
            "One label image (gray32s: instance k is label k + 1, 0 elsewhere) from \
                 instances, with an explicit overlap policy: the higher score, the first \
                 listed, or an error when masks overlap.",
        )
        .with_category("AI/Results")
        .with_input(input(
            "instances",
            "Instances",
            Type::list(INSTANCE.into()),
            "Instances with masks of one size.",
        ))
        .with_input(
            input(
                "policy",
                "Overlap",
                OVERLAP.into(),
                "Who gets a pixel two masks cover.",
            )
            .with_default(Literal::String("reject".into())),
        )
        .with_output(output(
            "labels",
            "Labels",
            image(),
            "gray32s instance labels.",
        )),
        stateless(flatten),
    );
    Ok(())
}
