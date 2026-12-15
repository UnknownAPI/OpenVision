//! Anomaly detection results (ADR 0053): the diagonal Gaussian deviation
//! against reference statistics, and the decoding of an anomaly map into a
//! normalised map, a mask, scores, a decision and a peak — kept apart.

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, HostData, HostSlice, Image,
    InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat,
    PortId, Registrar, RegistryError, Tensor, Type, TypeDefinition, TypeId, Value, VariantId,
    broadcast_shapes, core_types, stateless,
};

use crate::post::{POINT, POLYGON, invalid, list, placed, placement, point};

/// A connected region of anomalous cells (ADR 0059).
pub const ANOMALY_REGION: TypeId = TypeId::from_static("ai.anomaly_region");
const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
/// At most this many regions are listed, highest peak first.
pub const MAX_REGIONS: usize = 1000;

/// One 8-connected region of the cells marked in `mask`: its cells, the
/// inclusive cell bounds, and the largest and summed values of `values`.
#[derive(Debug, Clone, PartialEq)]
pub struct CellRegion {
    pub cells: usize,
    pub bounds: [usize; 4],
    pub peak: f64,
    pub sum: f64,
}

/// The 8-connected regions of the nonzero cells of a `w` × `h` mask,
/// highest peak first (ties: first found in row order).
pub fn cell_regions(mask: &[u8], values: &[f64], w: usize, h: usize) -> Vec<CellRegion> {
    let mut seen = vec![false; w * h];
    let mut regions = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if mask[start] == 0 || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut r = CellRegion {
            cells: 0,
            bounds: [start % w, start / w, start % w, start / w],
            peak: f64::NEG_INFINITY,
            sum: 0.0,
        };
        while let Some(q) = stack.pop() {
            let (x, y) = (q % w, q / w);
            let v = values[q];
            r.cells += 1;
            r.sum += v;
            r.peak = r.peak.max(v);
            r.bounds = [
                r.bounds[0].min(x),
                r.bounds[1].min(y),
                r.bounds[2].max(x),
                r.bounds[3].max(y),
            ];
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let p = ny as usize * w + nx as usize;
                    if mask[p] != 0 && !seen[p] {
                        seen[p] = true;
                        stack.push(p);
                    }
                }
            }
        }
        regions.push(r);
    }
    regions.sort_by(|a, b| b.peak.total_cmp(&a.peak));
    regions
}

pub const NORMALIZATION: TypeId = TypeId::from_static("ai.anomaly_normalization");
pub const IMAGE_SCORE: TypeId = TypeId::from_static("ai.anomaly_image_score");

fn float(t: &Tensor, what: &str) -> Result<(), NodeError> {
    if t.element().is_float() {
        return Ok(());
    }
    Err(invalid(
        "unsupported-element-type",
        format!("{what} must be a float tensor, not {}", t.element()),
    ))
}

/// |x − mean| / (std + epsilon), computed in 64 bits.
fn scores_of<T: Copy + Into<f64> + Sync>(x: &[T], mean: &[T], std: &[T], epsilon: f64) -> Vec<f32> {
    let parts = ov_core::threads::in_parts(x.len(), 1 << 16, 8, |part| {
        let std = &std[part.clone()];
        (x[part.clone()].iter().zip(&mean[part]).zip(std))
            .map(|((x, mean), std)| {
                let (x, mean, std): (f64, f64, f64) = ((*x).into(), (*mean).into(), (*std).into());
                ((x - mean).abs() / (std + epsilon)) as f32
            })
            .collect::<Vec<f32>>()
    });
    match <[Vec<f32>; 1]>::try_from(parts) {
        Ok([only]) => only,
        Err(parts) => parts.concat(),
    }
}

fn floats(t: &Tensor, what: &str) -> Result<Vec<f64>, NodeError> {
    float(t, what)?;
    t.to_f64().map_err(|e| invalid(e.code(), e.to_string()))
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
    let whole = |t: &Tensor, what: &str| -> Result<Tensor, NodeError> {
        float(t, what)?;
        t.broadcast_to(&shape)
            .and_then(|view| view.contiguous())
            .map_err(|e| invalid(e.code(), e.to_string()))
    };
    let (f, m, s) = (
        whole(&f, "features")?,
        whole(&m, "mean")?,
        whole(&s, "std")?,
    );
    // Three tensors that hold 32-bit numbers (what models and statistics are)
    // are read where they are; others as 64-bit numbers first.
    let out: Vec<f32> = match (f.as_host_slice(), m.as_host_slice(), s.as_host_slice()) {
        (Some(HostSlice::F32(f)), Some(HostSlice::F32(m)), Some(HostSlice::F32(s))) => {
            scores_of(f, m, s, epsilon)
        }
        _ => scores_of(
            &floats(&f, "features")?,
            &floats(&m, "mean")?,
            &floats(&s, "std")?,
            epsilon,
        ),
    };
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
    let given = match ctx.input_value("model_score")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Tensor(t)) => {
                let v = floats(t, "the model's score")?;
                match v[..] {
                    [one] if one.is_finite() => Some(one),
                    _ => {
                        return Err(invalid(
                            "invalid-shape",
                            "the model's score is one finite number".into(),
                        ));
                    }
                }
            }
            _ => None,
        },
        _ => None,
    };
    let raw_score = match given {
        Some(score) => score,
        None if use_mean => sum / n as f64,
        None => best,
    };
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
        placed(wu, hu, PixelFormat::Gray8, mask.clone(), &reference)?,
    )?;
    ctx.set_output("raw_score", Value::Float(raw_score))?;
    ctx.set_output("score", Value::Float(score))?;
    ctx.set_output("anomalous", Value::Bool(score >= image_threshold))?;
    ctx.set_output("peak", point(px, py, &spatial.frame))?;
    ctx.set_output("cells", Value::Int(cells))?;
    let frame = spatial.frame.clone();
    let exact: Vec<f64> = raw.iter().map(|&v| norm(v)).collect();
    let regions = cell_regions(&mask, &exact, w, h)
        .into_iter()
        .take(MAX_REGIONS)
        .enumerate()
        .map(|(i, r)| {
            let [x0, y0, x1, y1] = r.bounds;
            let (l, t, rr, b) = (
                x0 as f64 * sx,
                y0 as f64 * sy,
                (x1 + 1) as f64 * sx,
                (y1 + 1) as f64 * sy,
            );
            let corners: Vec<(f64, f64)> = [(l, t), (rr, t), (rr, b), (l, b)]
                .iter()
                .map(|&(x, y)| spatial.pixel_to_frame(x, y))
                .collect();
            let (minx, maxx, miny, maxy) = corners.iter().fold(
                (
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                ),
                |(a, z, c, d), p| (a.min(p.0), z.max(p.0), c.min(p.1), d.max(p.1)),
            );
            let vertices = corners.iter().map(|&(x, y)| point(x, y, &frame)).collect();
            Ok(Value::structure(
                ANOMALY_REGION,
                vec![
                    (FieldId::from_static("index"), Value::Int(i as i64)),
                    (FieldId::from_static("label"), Value::from("anomaly")),
                    (FieldId::from_static("score"), Value::Float(r.peak)),
                    (
                        FieldId::from_static("mean_score"),
                        Value::Float(r.sum / r.cells as f64),
                    ),
                    (FieldId::from_static("cells"), Value::Int(r.cells as i64)),
                    (
                        FieldId::from_static("pixels"),
                        Value::Float(r.cells as f64 * sx * sy),
                    ),
                    (
                        FieldId::from_static("polygon"),
                        Value::structure(
                            POLYGON,
                            vec![(FieldId::from_static("vertices"), list(POINT, vertices)?)],
                        ),
                    ),
                    (
                        FieldId::from_static("bounds"),
                        Value::structure(
                            RECTANGLE,
                            vec![
                                (
                                    FieldId::from_static("center"),
                                    point((minx + maxx) / 2.0, (miny + maxy) / 2.0, &frame),
                                ),
                                (FieldId::from_static("width"), Value::Float(maxx - minx)),
                                (FieldId::from_static("height"), Value::Float(maxy - miny)),
                            ],
                        ),
                    ),
                ],
            ))
        })
        .collect::<Result<Vec<_>, NodeError>>()?;
    ctx.set_output("regions", list(ANOMALY_REGION, regions)?)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let field = |id: &'static str, name: &str, ty: Type, d: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(d)
    };
    let region = TypeDefinition::structure(
        ANOMALY_REGION,
        "Anomaly Region",
        "An 8-connected region of the cells at or above the pixel threshold, in the frame of \
         the reference image. Its geometry is the cell grid's (one cell is the map's \
         resolution), not a contour at source resolution.",
        vec![
            field(
                "index",
                "Index",
                core_types::INT.into(),
                "0, 1, … by peak score, highest first.",
            ),
            field("label", "Label", core_types::STRING.into(), "`anomaly`."),
            field(
                "score",
                "Peak Score",
                core_types::FLOAT.into(),
                "The highest normalised value of its cells.",
            ),
            field(
                "mean_score",
                "Mean Score",
                core_types::FLOAT.into(),
                "The mean normalised value of its cells.",
            ),
            field(
                "cells",
                "Cells",
                core_types::INT.into(),
                "Cells of the map.",
            ),
            field(
                "pixels",
                "Pixels",
                core_types::FLOAT.into(),
                "Cells × one cell's area in reference pixels.",
            ),
            field(
                "polygon",
                "Polygon",
                POLYGON.into(),
                "The bounding box of its cells, four corners in the frame.",
            ),
            field(
                "bounds",
                "Bounds",
                RECTANGLE.into(),
                "Axis-aligned bounds in the frame.",
            ),
        ],
    );
    r.register_struct_nodes(&region, "AI/Results")?;
    r.register_type(region);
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
                "Decodes an anomaly map [H, W] (a leading batch of 1 is \
                allowed) into the normalized map (gray32f) and the mask of \
                cells at or above Pixel Threshold (gray8, 0 or 255), both \
                placed over the reference image. Also returns the raw image \
                score (the maximum or the mean of the inspected cells), the \
                normalized score, the decision Anomalous (score at or above \
                Image Threshold) and the position of the peak in the image's \
                frame. Only cells inside the inspection mask count (for the \
                score, unless Model Score is given). Regions lists the mask's \
                8-connected regions with their scores; for other measurements, \
                label the mask and use Blob Analysis. An \
                anomaly is a deviation from the training images, not \
                necessarily a defect, and scores of different models cannot be \
                compared (ADR 0053).",
            )
            .with_category("AI/Anomaly")
            .with_input(input("map", "Map", tensor(), "Anomaly values, [H, W]."))
            .with_input(input("normalization", "Normalisation", NORMALIZATION.into(), "Applied before thresholds.").with_default(Literal::String("none".into())))
            .with_input(float("low", "Low", 0.0, "For min_max: the value that becomes 0."))
            .with_input(float("high", "High", 1.0, "For min_max: the value that becomes 1."))
            .with_input(float("pixel_threshold", "Pixel Threshold", 0.5, "A cell is anomalous at or above it (normalised)."))
            .with_input(float("image_threshold", "Image Threshold", 0.5, "The image is anomalous at or above it (normalised)."))
            .with_input(input("image_score", "Image Score", IMAGE_SCORE.into(), "How the image score is made.").with_default(Literal::String("max".into())))
            .with_input(input("model_score", "Model Score", Type::optional(core_types::TENSOR.into()), "The image score a model computes itself, one number; it takes the place of Image Score. It covers the whole picture: an inspection mask does not change it.").with_default(Literal::Null))
            .with_input(input("inspection", "Inspection Mask", Type::optional(core_types::IMAGE.into()), "gray8, nonzero where to inspect (the map's or the reference's size); none: everywhere.").with_default(Literal::Null))
            .with_input(input("reference", "Reference", core_types::IMAGE.into(), "The image the model saw: the map is placed over it."))
            .with_output(output("map", "Map", core_types::IMAGE.into(), "gray32f normalised map."))
            .with_output(output("mask", "Mask", core_types::IMAGE.into(), "gray8 0/255 anomalous cells."))
            .with_output(output("raw_score", "Raw Score", core_types::FLOAT.into(), "The image score before normalisation."))
            .with_output(output("score", "Score", core_types::FLOAT.into(), "The normalised image score (not a probability)."))
            .with_output(output("anomalous", "Anomalous", core_types::BOOL.into(), "Score at or above Image Threshold: a decision, not an application outcome."))
            .with_output(output("peak", "Peak", TypeId::from_static("std.point2d").into(), "The centre of the highest inspected cell, in the frame."))
            .with_output(output("cells", "Cells", core_types::INT.into(), "Cells in the mask."))
            .with_output(output("regions", "Regions", Type::list(ANOMALY_REGION.into()), "The mask's 8-connected regions, highest peak first, at most 1000, with their scores, area and bounds in the frame.")),
        stateless(decode),
    );
    Ok(())
}
