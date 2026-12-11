//! Postprocessing with spatial provenance (ADR 0050): box conversion,
//! non-maximum suppression, and mapping boxes, points and output grids
//! from a model's input pixels into the frame of the image it came from.
//!
//! Coordinates are continuous pixel coordinates of the model's input image:
//! pixel `(i, j)` covers the unit square from `(i, j)` (ADR 0032).

use ov_core::{
    Affine2, Element, EnumVariant, ExecContext, HostData, Image, ImageSpatial, InputDefinition,
    Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId,
    Registrar, Tensor, Type, TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

pub const BOX_FORMAT: TypeId = TypeId::from_static("ai.box_format");
pub(crate) const POINT: TypeId = TypeId::from_static("std.point2d");
pub(crate) const POLYGON: TypeId = TypeId::from_static("std.polygon");

pub(crate) fn invalid(code: &'static str, message: String) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}

/// The rows of an `[N, k]` tensor as `f64` (any numeric element type).
pub(crate) fn rows(t: &Tensor, k: usize, what: &str) -> Result<Vec<Vec<f64>>, NodeError> {
    let shape = t.shape();
    let ok = match shape {
        [_, c] => *c == k,
        [1, _, c] => *c == k,
        _ => false,
    };
    if !ok || t.element() == ov_core::ElementType::Bool {
        return Err(invalid(
            "invalid-shape",
            format!(
                "{what} must be a numeric tensor of shape [N, {k}] (or [1, N, {k}]), not {} {:?}",
                t.element(),
                shape
            ),
        ));
    }
    let values: Vec<f64> = t
        .head(t.len())
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(Element::as_f64)
        .collect();
    Ok(values.chunks(k).map(<[f64]>::to_vec).collect())
}

/// A vector `[N]` (or `[1, N]`) as `f64`.
pub(crate) fn vector(t: &Tensor, what: &str) -> Result<Vec<f64>, NodeError> {
    let n = match t.shape() {
        [n] | [1, n] => *n,
        other => {
            return Err(invalid(
                "invalid-shape",
                format!("{what} must be a tensor of shape [N], not {other:?}"),
            ));
        }
    };
    let v: Vec<f64> = t
        .head(n)
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(Element::as_f64)
        .collect();
    Ok(v)
}

fn boxes_tensor(boxes: Vec<[f64; 4]>, like: ov_core::ElementType) -> Result<Tensor, NodeError> {
    let n = boxes.len();
    let flat: Vec<f64> = boxes.into_iter().flatten().collect();
    let data = match like {
        ov_core::ElementType::F64 => HostData::from(flat),
        _ => HostData::from(flat.into_iter().map(|v| v as f32).collect::<Vec<_>>()),
    };
    Tensor::from_host(&[n, 4], data).map_err(|e| invalid(e.code(), e.to_string()))
}

fn convert(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t: Tensor = ctx.input("boxes")?;
    let rows = rows(&t, 4, "boxes")?;
    let (sx, sy): (f64, f64) = (ctx.input("scale_x")?, ctx.input("scale_y")?);
    let (ox, oy): (f64, f64) = (ctx.input("offset_x")?, ctx.input("offset_y")?);
    let format = ctx.input_variant("format")?.to_string();
    let out: Vec<[f64; 4]> = rows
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
            [x0 * sx + ox, y0 * sy + oy, x1 * sx + ox, y1 * sy + oy]
        })
        .collect();
    let element = if t.element() == ov_core::ElementType::F64 {
        ov_core::ElementType::F64
    } else {
        ov_core::ElementType::F32
    };
    ctx.set_output("boxes", boxes_tensor(out, element)?)
}

fn area(b: &[f64]) -> f64 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

/// Intersection over union of two `xyxy` boxes; 0 when either has no area.
pub fn iou(a: &[f64], b: &[f64]) -> f64 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = w * h;
    let union = area(a) + area(b) - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// Greedy non-maximum suppression: the indices kept, best score first
/// (lower index first on ties); NaN scores are never kept.
pub fn nms(
    boxes: &[Vec<f64>],
    scores: &[f64],
    classes: Option<&[f64]>,
    iou_threshold: f64,
    score_threshold: f64,
    max_count: usize,
) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len())
        .filter(|&i| scores[i] >= score_threshold)
        .collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        if kept.len() >= max_count {
            break;
        }
        let suppressed = kept.iter().any(|&k| {
            classes.is_none_or(|c| c[k] == c[i]) && iou(&boxes[k], &boxes[i]) > iou_threshold
        });
        if !suppressed {
            kept.push(i);
        }
    }
    kept
}

fn nms_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let boxes: Tensor = ctx.input("boxes")?;
    let scores: Tensor = ctx.input("scores")?;
    let boxes = rows(&boxes, 4, "boxes")?;
    let scores = vector(&scores, "scores")?;
    if boxes.len() != scores.len() {
        return Err(invalid(
            "shape-mismatch",
            format!("{} boxes but {} scores", boxes.len(), scores.len()),
        ));
    }
    let classes = match ctx.input_value("classes")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Tensor(t)) => Some(vector(t, "classes")?),
            _ => None,
        },
        _ => None,
    };
    if let Some(c) = &classes
        && c.len() != scores.len()
    {
        return Err(invalid(
            "shape-mismatch",
            format!("{} classes for {} boxes", c.len(), scores.len()),
        ));
    }
    let iou_threshold: f64 = ctx.input("iou_threshold")?;
    let score_threshold: f64 = ctx.input("score_threshold")?;
    let max_count: i64 = ctx.input("max_count")?;
    if !(0.0..=1.0).contains(&iou_threshold) {
        return Err(invalid(
            "invalid-threshold",
            "the IoU threshold is between 0 and 1".into(),
        ));
    }
    let max_count = usize::try_from(max_count)
        .map_err(|_| invalid("invalid-k", "the maximum count is not negative".into()))?;
    let kept = nms(
        &boxes,
        &scores,
        classes.as_deref(),
        iou_threshold,
        score_threshold,
        max_count,
    );
    let indices: Vec<i64> = kept.iter().map(|&i| i as i64).collect();
    let t = Tensor::from_host(&[indices.len()], HostData::from(indices))
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    ctx.set_output("indices", t)?;
    ctx.set_output("count", Value::Int(kept.len() as i64))
}

/// The map from pixels of `reference` to its frame, checked usable.
pub(crate) fn placement(reference: &Image) -> Result<ImageSpatial, NodeError> {
    let spatial = reference.spatial().clone();
    if !spatial.to_frame.is_finite() || spatial.to_frame.inverse().is_none() {
        return Err(invalid(
            "invalid-pixel-mapping",
            format!(
                "the reference image's pixels do not map into frame `{}`",
                spatial.frame
            ),
        ));
    }
    Ok(spatial)
}

pub(crate) fn point(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            (ov_core::FieldId::from_static("x"), Value::Float(x)),
            (ov_core::FieldId::from_static("y"), Value::Float(y)),
            (ov_core::FieldId::from_static("frame"), Value::from(frame)),
        ],
    )
}

pub(crate) fn list(ty: TypeId, items: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(ty.into(), items).map_err(|e| NodeError::internal(e.to_string()))
}

fn boxes_to_frame(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let boxes: Tensor = ctx.input("boxes")?;
    let reference: Image = ctx.input("reference")?;
    let rows = rows(&boxes, 4, "boxes")?;
    let spatial = placement(&reference)?;
    let frame = spatial.frame.to_string();
    let mut polygons = Vec::with_capacity(rows.len());
    let mut centers = Vec::with_capacity(rows.len());
    for r in &rows {
        if r.iter().any(|v| !v.is_finite()) {
            return Err(invalid(
                "invalid-box",
                format!("a box is not finite: {r:?}"),
            ));
        }
        let corners = [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])];
        let vertices = corners
            .iter()
            .map(|&(x, y)| {
                let (fx, fy) = spatial.pixel_to_frame(x, y);
                point(fx, fy, &frame)
            })
            .collect();
        polygons.push(Value::structure(
            POLYGON,
            vec![(
                ov_core::FieldId::from_static("vertices"),
                list(POINT, vertices)?,
            )],
        ));
        let (cx, cy) = spatial.pixel_to_frame((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        centers.push(point(cx, cy, &frame));
    }
    ctx.set_output("polygons", list(POLYGON, polygons)?)?;
    ctx.set_output("centers", list(POINT, centers)?)
}

fn points_to_frame(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let points: Tensor = ctx.input("points")?;
    let reference: Image = ctx.input("reference")?;
    let rows = rows(&points, 2, "points")?;
    let spatial = placement(&reference)?;
    let frame = spatial.frame.to_string();
    let items = rows
        .iter()
        .map(|r| {
            let (x, y) = spatial.pixel_to_frame(r[0], r[1]);
            point(x, y, &frame)
        })
        .collect();
    ctx.set_output("points", list(POINT, items)?)
}

/// A 2-D grid (a model's output map) as a gray32f image placed over
/// `reference`: grid cell `(i, j)` covers the reference pixels it scales to.
pub fn grid_to_image(grid: &Tensor, reference: &Image) -> Result<Image, NodeError> {
    let squeezed = grid
        .squeeze(&[])
        .map_err(|e| invalid(e.code(), e.to_string()))?;
    let [h, w] = squeezed.shape() else {
        return Err(invalid(
            "invalid-shape",
            format!(
                "a grid has two axes of length > 1 (axes of length 1 are ignored), not {:?}",
                grid.shape()
            ),
        ));
    };
    let (h, w) = (*h, *w);
    if w > 65_536 || h > 65_536 {
        return Err(invalid(
            "invalid-shape",
            format!("a {w}×{h} grid is too large"),
        ));
    }
    let values: Vec<f32> = squeezed
        .head(w * h)
        .map_err(|e| invalid(e.code(), e.to_string()))?
        .into_iter()
        .map(|e| e.as_f64() as f32)
        .collect();
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    placed(w as u32, h as u32, PixelFormat::Gray32F, bytes, reference)
}

/// An image of a `w × h` grid placed over `reference`: each cell covers
/// the reference pixels it scales to; same frame and source.
pub(crate) fn placed(
    w: u32,
    h: u32,
    format: PixelFormat,
    bytes: Vec<u8>,
    reference: &Image,
) -> Result<Image, NodeError> {
    let spatial = placement(reference)?;
    let new_to_old = Affine2::scaling(
        f64::from(reference.width()) / f64::from(w),
        f64::from(reference.height()) / f64::from(h),
    );
    Ok(Image::from_vec(w, h, format, bytes)
        .map_err(|e| NodeError::internal(e.to_string()))?
        .derived_from(reference)
        .with_spatial(spatial.resampled(&new_to_old)))
}

fn grid_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let grid: Tensor = ctx.input("grid")?;
    let reference: Image = ctx.input("reference")?;
    ctx.set_output("image", grid_to_image(&grid, &reference)?)
}

pub(crate) fn register(r: &mut Registrar) {
    let variant = |id: &'static str, d: &str| {
        EnumVariant::new(VariantId::from_static(id), id).with_description(d)
    };
    r.register_type(TypeDefinition::enumeration(
        BOX_FORMAT,
        "Box Format",
        "How a model writes a box.",
        vec![
            variant("xyxy", "Left, top, right, bottom."),
            variant("xywh", "Left, top, width, height."),
            variant("cxcywh", "Centre x, centre y, width, height."),
            variant(
                "yxyx",
                "Top, left, bottom, right (TensorFlow's object detection models).",
            ),
        ],
    ));
    let input = |id: &'static str, name: &str, ty: Type, d: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let output = |id: &'static str, name: &str, ty: Type, d: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(d)
    };
    let tensor = || Type::from(core_types::TENSOR);
    let float = |id: &'static str, name: &str, default: f64, d: &str| {
        input(id, name, core_types::FLOAT.into(), d).with_default(Literal::Float(default))
    };
    let reference = || {
        input(
            "reference",
            "Reference",
            core_types::IMAGE.into(),
            "The image the model saw (after letterbox, crop …): its placement maps its pixels into its frame.",
        )
    };
    let node = |id: &'static str, name: &str, d: &str| {
        NodeDefinition::new(NodeTypeId::from_static(id), name)
            .with_description(d)
            .with_category("AI/Postprocessing")
    };
    r.register_node(
        node(
            "ai.boxes.convert",
            "Convert Boxes",
            "Boxes [N, 4] in a model's format (left-top-right-bottom, left-top-width-height or \
             centre-width-height) to left-top-right-bottom pixels: x × Scale X + Offset X, \
             y × Scale Y + Offset Y (normalised boxes: the input's width and height). Nothing \
             is assumed about a model's convention.",
        )
        .with_input(input(
            "boxes",
            "Boxes",
            tensor(),
            "A numeric tensor [N, 4] or [1, N, 4].",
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
        .with_input(float(
            "offset_x",
            "Offset X",
            0.0,
            "Added to x coordinates after scaling.",
        ))
        .with_input(float(
            "offset_y",
            "Offset Y",
            0.0,
            "Added to y coordinates after scaling.",
        ))
        .with_output(output(
            "boxes",
            "Boxes",
            tensor(),
            "[N, 4] left, top, right, bottom (f32, or f64 for f64 input).",
        )),
        stateless(convert),
    );
    r.register_node(
        node(
            "ai.nms",
            "Non-Maximum Suppression",
            "The boxes to keep, best score first: boxes scoring at least Score Threshold, \
             skipping any whose IoU with a kept box exceeds IoU Threshold (only boxes of the \
             same class when Classes is given), at most Max Count. Ties keep the lower index \
             first; NaN scores are never kept; boxes without area overlap nothing.",
        )
        .with_input(input(
            "boxes",
            "Boxes",
            tensor(),
            "[N, 4] left, top, right, bottom.",
        ))
        .with_input(input(
            "scores",
            "Scores",
            tensor(),
            "[N] one score per box.",
        ))
        .with_input(
            input(
                "classes",
                "Classes",
                Type::optional(tensor()),
                "[N] a class per box, for class-aware suppression; none: across classes.",
            )
            .with_default(Literal::Null),
        )
        .with_input(float("iou_threshold", "IoU Threshold", 0.5, "0 to 1."))
        .with_input(float(
            "score_threshold",
            "Score Threshold",
            0.0,
            "Boxes below are dropped.",
        ))
        .with_input(
            input(
                "max_count",
                "Max Count",
                core_types::INT.into(),
                "The most boxes kept.",
            )
            .with_default(Literal::Int(300)),
        )
        .with_output(output(
            "indices",
            "Indices",
            tensor(),
            "i64 [K]: the kept boxes, best first.",
        ))
        .with_output(output("count", "Count", core_types::INT.into(), "K.")),
        stateless(nms_node),
    );
    r.register_node(
        node(
            "ai.boxes.to_frame",
            "Boxes to Frame",
            "Boxes [N, 4] (left, top, right, bottom) in the pixels of the reference image to \
             polygons and centres in its frame, through its placement: exact after letterbox, \
             crop, resize, rotation or a fixture (ADR 0050). No multiplying by width and height.",
        )
        .with_input(input(
            "boxes",
            "Boxes",
            tensor(),
            "[N, 4] in the reference image's pixels.",
        ))
        .with_input(reference())
        .with_output(output(
            "polygons",
            "Polygons",
            Type::list(POLYGON.into()),
            "The four corners of each box in the frame.",
        ))
        .with_output(output(
            "centers",
            "Centres",
            Type::list(POINT.into()),
            "The centre of each box in the frame.",
        )),
        stateless(boxes_to_frame),
    );
    r.register_node(
        node(
            "ai.points.to_frame",
            "Points to Frame",
            "Points [N, 2] (x, y) in the pixels of the reference image to points in its frame.",
        )
        .with_input(input(
            "points",
            "Points",
            tensor(),
            "[N, 2] in the reference image's pixels.",
        ))
        .with_input(reference())
        .with_output(output(
            "points",
            "Points",
            Type::list(POINT.into()),
            "The points in the frame.",
        )),
        stateless(points_to_frame),
    );
    r.register_node(
        node(
            "ai.grid.to_image",
            "Grid to Image",
            "A model's 2-D output map (axes of length 1 ignored) as a gray32f image placed over \
             the reference image: each cell covers the reference pixels it scales to, so \
             overlays, linked views and raster tools align it with the source.",
        )
        .with_input(input(
            "grid",
            "Grid",
            tensor(),
            "A tensor with two axes of length > 1, [H, W].",
        ))
        .with_input(reference())
        .with_output(output(
            "image",
            "Image",
            core_types::IMAGE.into(),
            "gray32f, placed over the reference.",
        )),
        stateless(grid_node),
    );
}
