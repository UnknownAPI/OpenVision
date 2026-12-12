//! A calibration method from outside: a target the built-in detector does
//! not know, the node that finds it, a way to compute a scale from it, and
//! a measurement on the calibrated plane.
//!
//! The crate still depends on `ov-core` only. It names the types of
//! `openvision.calib` by identifier and builds them with
//! [`ExecContext::structure`], which fills in the fields it does not know.
//! Nothing registers these nodes as "calibration methods": the studio, the
//! command line and agents find them by what they take and give.

use ov_core::{
    ExecContext, Extension, ExtensionId, ExtensionManifest, FieldId, HostData, Image,
    InputDefinition, Literal, MAPPING, MappingError, MappingValue, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PackedField, PackedStructs, PixelFormat, PortId, Registrar,
    RegistryError, SDK_VERSION, Tensor, Type, TypeId, UnitDefinition, UnitId, Value, VariantId,
    Version, core_types, stateless,
};

pub struct ExampleCalibrationExtension;

const TARGET: TypeId = TypeId::from_static("calib.target");
const TARGET_KIND: TypeId = TypeId::from_static("calib.target_kind");
const OBSERVATION: TypeId = TypeId::from_static("calib.observation");
const CALIBRATION: TypeId = TypeId::from_static("calib.calibration");
const QUALITY: TypeId = TypeId::from_static("calib.quality");
const STATUS: TypeId = TypeId::from_static("calib.status");
const MATRIX: TypeId = TypeId::from_static("std.matrix");
const LENGTH_RESULT: TypeId = TypeId::from_static("calib.length_result");
const RESULT_STATUS: TypeId = TypeId::from_static("calib.result_status");
const CONTRIBUTION: TypeId = TypeId::from_static("calib.contribution");
const LENGTH: TypeId = TypeId::from_static("std.length");
const POINT: TypeId = TypeId::from_static("std.point2d");

/// Each disc is this much wider than the one before: far enough apart that
/// perspective and blur do not change their order.
const STEP: f64 = 1.3;
/// Discs at the corners and one in the middle.
const DISCS: usize = 5;

// ------------------------------------------------- reading and writing values

fn refuse(code: &str, text: impl Into<String>) -> NodeError {
    NodeError::processing(text).with_code(code)
}

fn text(s: &str) -> Value {
    Value::String(s.into())
}

fn variant(ty: TypeId, id: &'static str) -> Value {
    Value::enumeration(ty, VariantId::from_static(id))
}

fn list(element: Type, items: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(element, items).map_err(|e| NodeError::internal(e.to_string()))
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("there is no `{name}`")))
}

fn string(value: &Value, name: &str) -> Result<String, NodeError> {
    match field(value, name)? {
        Value::String(s) => Ok(s.to_string()),
        _ => Err(NodeError::internal(format!("`{name}` is no text"))),
    }
}

fn integer(value: &Value, name: &str) -> Result<i64, NodeError> {
    match field(value, name)? {
        Value::Int(v) => Ok(*v),
        _ => Err(NodeError::internal(format!("`{name}` is no integer"))),
    }
}

/// The positions of a list of points, and their frame.
fn points(value: &Value) -> Result<(Vec<[f64; 2]>, String), NodeError> {
    let items = value
        .as_list()
        .ok_or_else(|| NodeError::internal("no list of points"))?
        .items();
    let mut frame = String::new();
    let mut xy = Vec::with_capacity(items.len());
    for p in items.iter() {
        let number = |name: &str| match field(p, name)? {
            Value::Float(v) => Ok(*v),
            _ => Err(NodeError::internal("a coordinate is no number")),
        };
        xy.push([number("x")?, number("y")?]);
        frame = string(p, "frame")?;
    }
    Ok((xy, frame))
}

fn points_value(xy: &[[f64; 2]], frame: &str) -> Result<Value, NodeError> {
    let layout = vec![
        PackedField::Number(FieldId::from_static("x")),
        PackedField::Number(FieldId::from_static("y")),
        PackedField::Constant(FieldId::from_static("frame"), text(frame)),
    ];
    PackedStructs::new(POINT, layout, xy.iter().flatten().copied().collect())
        .map(Value::packed_list)
        .ok_or_else(|| NodeError::internal("a point has two coordinates"))
}

/// A length in metres.
fn quantity(ctx: &ExecContext<'_>, port: &str) -> Result<f64, NodeError> {
    match ctx.input_value(port)? {
        Value::Quantity(q) => Ok(q.base_value()),
        _ => Err(NodeError::internal(format!("`{port}` is no length"))),
    }
}

// ------------------------------------------------- the target

/// Where the discs are, in millimetres, and their diameters.
pub fn discs(width: f64, height: f64, smallest: f64) -> [([f64; 2], f64); DISCS] {
    let at = [
        [0.0, 0.0],
        [width, 0.0],
        [width, height],
        [0.0, height],
        [0.5 * width, 0.5 * height],
    ];
    std::array::from_fn(|i| (at[i], smallest * STEP.powi(i as i32)))
}

fn make_target(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let mm = |port: &str| quantity(ctx, port).map(|v| v * 1e3);
    let (w, h, d) = (mm("width")?, mm("height")?, mm("smallest")?);
    let largest = d * STEP.powi(DISCS as i32 - 1);
    if d.is_nan() || d <= 0.0 || w.min(h) < 2.0 * largest {
        return Err(refuse(
            "invalid-target",
            format!(
                "the discs, up to {largest:.3} mm wide, need a rectangle at least twice as large"
            ),
        ));
    }
    let xy: Vec<[f64; 2]> = discs(w, h, d).iter().map(|(p, _)| *p).collect();
    let target = ctx.structure(
        &TARGET,
        [
            ("id", ctx.input_value("id")?.clone()),
            ("kind", variant(TARGET_KIND, "custom")),
            ("points", points_value(&xy, "target")?),
            ("uncertainty", ctx.input_value("uncertainty")?.clone()),
            ("source", text("stated by whoever made it")),
            (
                "notes",
                text(&format!(
                    "discs of diameter {d} mm × {STEP}^k at feature k, clockwise from the \
                     origin, the last in the middle"
                )),
            ),
        ],
    )?;
    ctx.set_output("target", target)
}

// ------------------------------------------------- finding it

/// Light and dark of an image, 0 to 1 per pixel.
fn grey(image: &Image) -> Result<Vec<f64>, NodeError> {
    let channels = match image.format() {
        PixelFormat::Gray8 => 1,
        PixelFormat::Rgb8 => 3,
        PixelFormat::Rgba8 => 4,
        other => {
            return Err(refuse(
                "unsupported-pixel-format",
                format!("{other:?} images are not read by this example"),
            ));
        }
    };
    Ok(image
        .data()
        .chunks_exact(channels)
        .map(|p| f64::from(p[0]) / 255.0)
        .collect())
}

/// A dark region: its area and its centre, weighted by darkness.
struct Spot {
    area: f64,
    at: [f64; 2],
}

/// Dark regions that do not touch the border, largest first.
fn spots(grey: &[f64], width: usize, height: usize) -> Vec<Spot> {
    let (lo, hi) = grey
        .iter()
        .fold((1.0f64, 0.0f64), |(l, h), v| (l.min(*v), h.max(*v)));
    let limit = 0.5 * (lo + hi);
    let mut seen = vec![false; grey.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..grey.len() {
        if seen[start] || grey[start] >= limit {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut sum, mut x, mut y, mut border) = (0.0, 0.0, 0.0, false);
        while let Some(i) = stack.pop() {
            let (px, py) = (i % width, i / width);
            border |= px == 0 || py == 0 || px + 1 == width || py + 1 == height;
            let w = (hi - grey[i]) / (hi - lo);
            sum += w;
            x += w * (px as f64 + 0.5);
            y += w * (py as f64 + 0.5);
            let mut look = |j: usize| {
                if !seen[j] && grey[j] < limit {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if px > 0 {
                look(i - 1);
            }
            if px + 1 < width {
                look(i + 1);
            }
            if py > 0 {
                look(i - width);
            }
            if py + 1 < height {
                look(i + width);
            }
        }
        if !border && sum > 12.0 {
            out.push(Spot {
                area: sum,
                at: [x / sum, y / sum],
            });
        }
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area));
    out
}

fn find_target(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let target = ctx.input_value("target")?.clone();
    let (on_target, target_frame) = points(field(&target, "points")?)?;
    let ours = matches!(field(&target, "kind")?, Value::Enum(e) if e.variant().as_str() == "custom")
        && on_target.len() == DISCS;
    if !ours {
        return Err(refuse(
            "unsupported-target",
            "this node finds five discs of different sizes",
        ));
    }
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut found = spots(&grey(&image)?, w, h);
    ctx.cancellation()
        .is_cancelled()
        .then(NodeError::cancelled)
        .map_or(Ok(()), Err)?;
    found.truncate(DISCS);
    // Feature 0 is the smallest.
    found.reverse();
    // Sizes have to be told apart, or identities are guesses.
    let distinct = found
        .windows(2)
        .all(|p| p[1].area > 1.15 * p[0].area && p[1].area < 4.0 * p[0].area);
    let detected = found.len() == DISCS && distinct;
    let spatial = image.spatial();
    let frame = image.frame().to_owned();
    let seen: Vec<[f64; 2]> = if detected {
        found
            .iter()
            .map(|s| spatial.pixel_to_frame(s.at[0], s.at[1]).into())
            .collect()
    } else {
        Vec::new()
    };
    let status = if detected {
        "ok"
    } else {
        "incomplete-target: five dark discs of different sizes were not found"
    };
    let reference = format!(
        "{}@{}",
        string(&target, "id")?,
        integer(&target, "version")?
    );
    let ids = (0..seen.len()).map(|i| Value::Int(i as i64)).collect();
    let observation = ctx.structure(
        &OBSERVATION,
        [
            ("view", ctx.input_value("view")?.clone()),
            ("target", text(&reference)),
            ("image_width", Value::Int(i64::from(image.width()))),
            ("image_height", Value::Int(i64::from(image.height()))),
            ("detected", Value::Bool(detected)),
            ("status", text(status)),
            ("detector", text("example.size_coded_discs")),
            ("ids", list(core_types::INT.into(), ids)?),
            ("image_points", points_value(&seen, &frame)?),
            (
                "target_points",
                points_value(&on_target[..seen.len()], &target_frame)?,
            ),
            ("unit", field(&target, "unit")?.clone()),
            ("target_uncertainty", field(&target, "uncertainty")?.clone()),
        ],
    )?;
    ctx.set_output("observation", observation)
}

// ------------------------------------------------- the estimation

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => f64::NAN,
        _ if n % 2 == 1 => v[n / 2],
        _ => 0.5 * (v[n / 2 - 1] + v[n / 2]),
    }
}

/// `target = scale · R · image + shift`, possibly mirrored, as a matrix:
/// each part is a median, so one misplaced feature changes little.
pub fn median_scale(seen: &[([f64; 2], [f64; 2])]) -> Option<[f64; 9]> {
    let mut ratios = Vec::new();
    let mut pairs = Vec::new();
    for (i, a) in seen.iter().enumerate() {
        for b in &seen[i + 1..] {
            let image = [b.0[0] - a.0[0], b.0[1] - a.0[1]];
            let target = [b.1[0] - a.1[0], b.1[1] - a.1[1]];
            let (li, lt) = (image[0].hypot(image[1]), target[0].hypot(target[1]));
            if li > 0.0 && lt > 0.0 {
                ratios.push(lt / li);
                pairs.push((image, target));
            }
        }
    }
    if ratios.is_empty() {
        return None;
    }
    let scale = median(ratios);
    // The same sense of rotation in both, or a mirror.
    let mut sense = 0i32;
    for (i, p) in pairs.iter().enumerate() {
        for q in &pairs[i + 1..] {
            let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
            let s = cross(p.0, q.0) * cross(p.1, q.1);
            sense += i32::from(s > 0.0) - i32::from(s < 0.0);
        }
    }
    let flip = if sense < 0 { -1.0 } else { 1.0 };
    // Angles about the first pair's, so that the median does not wrap.
    let angle = |(i, t): &([f64; 2], [f64; 2])| {
        let i = [i[0], flip * i[1]];
        (i[0] * t[1] - i[1] * t[0]).atan2(i[0] * t[0] + i[1] * t[1])
    };
    let first = angle(&pairs[0]);
    let turn = first
        + median(
            pairs
                .iter()
                .map(|p| {
                    let d = angle(p) - first;
                    d - std::f64::consts::TAU * (d / std::f64::consts::TAU).round()
                })
                .collect(),
        );
    let (s, c) = turn.sin_cos();
    let (a, b) = (scale * c, -scale * s * flip);
    let (d, e) = (scale * s, scale * c * flip);
    let shift = |axis: usize, u: f64, v: f64| {
        median(
            seen.iter()
                .map(|(i, t)| t[axis] - (u * i[0] + v * i[1]))
                .collect(),
        )
    };
    Some([a, b, shift(0, a, b), d, e, shift(1, d, e), 0.0, 0.0, 1.0])
}

fn estimate(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let views = ctx.input_value("views")?.clone();
    let views = views.as_list().map(|l| l.items()).unwrap_or_default();
    let used: Vec<&Value> = views
        .iter()
        .filter(|v| matches!(field(v, "detected"), Ok(Value::Bool(true))))
        .filter(|v| matches!(field(v, "included"), Ok(Value::Bool(true))))
        .collect();
    let [view] = used[..] else {
        return Err(refuse(
            "too-few-views",
            format!(
                "a plane is calibrated from one view, {} are used",
                used.len()
            ),
        ));
    };
    let (image, frame) = points(field(view, "image_points")?)?;
    let (target, _) = points(field(view, "target_points")?)?;
    let ids = |name: &str| -> Result<Vec<i64>, NodeError> {
        let v = field(view, name)?.as_list().map(|l| l.items());
        Ok(v.unwrap_or_default()
            .iter()
            .filter_map(|v| match v {
                Value::Int(i) => Some(*i),
                _ => None,
            })
            .collect())
    };
    let left_out = ids("excluded_ids")?;
    let seen: Vec<([f64; 2], [f64; 2])> = ids("ids")?
        .iter()
        .zip(image.iter().zip(&target))
        .filter(|(id, _)| !left_out.contains(id))
        .map(|(_, (i, t))| (*i, *t))
        .collect();
    if seen.len() < 3 {
        return Err(refuse(
            "too-few-observations",
            format!("{} features, at least three are needed", seen.len()),
        ));
    }
    let h = median_scale(&seen)
        .filter(|h| h.iter().all(|v| v.is_finite()) && h[0].hypot(h[3]) > 0.0)
        .ok_or_else(|| refuse("degenerate-geometry", "the features coincide"))?;
    let scale = h[0].hypot(h[3]);
    // Errors in pixels: the distance on the plane over the scale.
    let mut errors: Vec<f64> = seen
        .iter()
        .map(|(i, t)| {
            let x = h[0] * i[0] + h[1] * i[1] + h[2] - t[0];
            let y = h[3] * i[0] + h[4] * i[1] + h[5] - t[1];
            x.hypot(y) / scale
        })
        .collect();
    errors.sort_by(f64::total_cmp);
    let n = errors.len() as f64;
    let rms = (errors.iter().map(|e| e * e).sum::<f64>() / n).sqrt();
    let fit = ctx.structure(
        &QUALITY,
        [
            ("views", Value::Int(1)),
            ("points", Value::Int(errors.len() as i64)),
            ("excluded", Value::Int(left_out.len() as i64)),
            ("rms", Value::Float(rms)),
            ("mean", Value::Float(errors.iter().sum::<f64>() / n)),
            ("median", Value::Float(median(errors.clone()))),
            (
                "p95",
                Value::Float(errors[((0.95 * n).ceil() as usize).clamp(1, errors.len()) - 1]),
            ),
            ("max", Value::Float(errors[errors.len() - 1])),
        ],
    )?;
    // It holds between the features: their bounding box.
    let side =
        |k: usize, f: fn(f64, f64) -> f64, from: f64| seen.iter().map(|(i, _)| i[k]).fold(from, f);
    let (x0, x1) = (side(0, f64::min, f64::MAX), side(0, f64::max, f64::MIN));
    let (y0, y1) = (side(1, f64::min, f64::MAX), side(1, f64::max, f64::MIN));
    let region = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let elements = Tensor::from_host(&[3, 3], HostData::from(h.to_vec()))
        .map_err(|e| NodeError::internal(e.to_string()))?;
    let matrix = ctx.structure(&MATRIX, [("elements", Value::Tensor(elements))])?;
    let assumptions = [
        "the sensor is parallel to the plane and the lens does not distort",
        "every measured point lies in the plane the target lay in",
    ];
    let calibration = ctx.structure(
        &CALIBRATION,
        [
            ("id", ctx.input_value("id")?.clone()),
            ("version", ctx.input_value("version")?.clone()),
            ("method", text("example.median_scale")),
            (
                "assumptions",
                list(
                    core_types::STRING.into(),
                    assumptions.iter().map(|a| text(a)).collect(),
                )?,
            ),
            ("frame", text(&frame)),
            ("plane", text("plane")),
            ("unit", field(view, "unit")?.clone()),
            ("image_width", field(view, "image_width")?.clone()),
            ("image_height", field(view, "image_height")?.clone()),
            ("homography", Value::some(matrix)),
            ("domain", points_value(&region, &frame)?),
            ("fit", fit),
            ("target", field(view, "target")?.clone()),
            (
                "target_uncertainty",
                field(view, "target_uncertainty")?.clone(),
            ),
            (
                "views",
                list(
                    core_types::STRING.into(),
                    vec![field(view, "view")?.clone()],
                )?,
            ),
            ("software", text("example.calibration 0.1.0")),
            ("status", variant(STATUS, "fitted")),
        ],
    )?;
    ctx.set_output("calibration", calibration)
}

// ------------------------------------------------- the measurement

/// How far positions lie apart across the line that fits them best, on the
/// plane: the straightness of an edge.
pub fn straightness(mapping: &MappingValue, xy: &[f64]) -> Result<f64, MappingError> {
    let on: Vec<[f64; 2]> = xy
        .chunks_exact(2)
        .map(|p| mapping.0.map([p[0], p[1]]))
        .collect::<Result<_, _>>()?;
    let n = on.len() as f64;
    let mean = [0, 1].map(|k| on.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for p in &on {
        let d = [p[0] - mean[0], p[1] - mean[1]];
        xx += d[0] * d[0];
        xy += d[0] * d[1];
        yy += d[1] * d[1];
    }
    let (s, c) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
    let across = on.iter().map(|p| -s * p[0] + c * p[1]);
    let (lo, hi) = across.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
    Ok(hi - lo)
}

fn measure(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let mapping = MappingValue::read(ctx.input_value("mapping")?)?.clone();
    let (at, frame) = points(ctx.input_value("points")?)?;
    let sigma = match ctx.input_value("sigma")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Float(v)) if v.is_finite() && *v >= 0.0 => Some(*v),
            None => None,
            _ => return Err(refuse("invalid-uncertainty", "not a standard deviation")),
        },
        _ => None,
    };
    let info = mapping.info();
    let reference = info
        .reference
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    let measurand = ctx.input_value("measurand")?.clone();
    let common = |status: &'static str, reason: &str| -> Result<_, NodeError> {
        Ok(vec![
            ("measurand", measurand.clone()),
            ("status", variant(RESULT_STATUS, status)),
            ("reason", text(reason)),
            ("method", text("example.straightness")),
            ("calibration", text(&reference)),
            ("image_frame", text(&frame)),
            ("plane", text(&info.to)),
            ("positions", points_value(&at, &frame)?),
        ])
    };
    // Not measuring is a result with a reason, not a failed run.
    let refusal = if info.metres_per_unit.is_none() {
        Some((
            "invalid",
            "not-physical: the mapping has no unit".to_owned(),
        ))
    } else if at.len() < 3 {
        Some((
            "unavailable",
            "feature-missing: an edge needs three positions".to_owned(),
        ))
    } else if frame != info.from {
        return Err(NodeError::invalid_input(format!(
            "the positions are in frame `{frame}`, the calibration in `{}`",
            info.from
        ))
        .with_code("frame-mismatch"));
    } else {
        at.iter().find(|p| !info.contains(**p)).map(|p| {
            let e = MappingError::outside(*p, &info.from);
            ("outside_calibration", format!("{}: {}", e.code, e.message))
        })
    };
    if let Some((status, reason)) = refusal {
        let record = ctx.structure(&LENGTH_RESULT, common(status, &reason)?)?;
        return ctx.set_output("measurement", record);
    }
    let x: Vec<f64> = at.iter().flatten().copied().collect();
    let failed = |e: MappingError| NodeError::processing(e.message).with_code(e.code);
    let value = straightness(&mapping, &x).map_err(failed)?;

    // What each source contributes, by central differences.
    let mut budget: Vec<(&str, f64)> = Vec::new();
    let mut unknown: Vec<String> = mapping.0.not_evaluated();
    if let Some(sigma) = sigma {
        let mut squares = 0.0;
        let mut moved = x.clone();
        for k in 0..x.len() {
            let h = (0.1 * sigma).max(1e-4);
            moved[k] = x[k] + h;
            let hi = straightness(&mapping, &moved).map_err(failed)?;
            moved[k] = x[k] - h;
            let lo = straightness(&mapping, &moved).map_err(failed)?;
            moved[k] = x[k];
            squares += ((hi - lo) / (2.0 * h) * sigma).powi(2);
        }
        budget.push(("localisation of the features", squares.sqrt()));
    } else {
        unknown.push("localisation of the features".into());
    }
    // The sources of the calibration move all positions together: every
    // position is mapped through the same perturbed mapping.
    let calibration = mapping.0.sources().and_then(|n| {
        let mut squares = 0.0;
        for k in 0..n {
            let at = |z: f64| {
                let mut d = vec![0.0; n];
                d[k] = z;
                straightness(&mapping.0.perturbed(&d)?, &x).ok()
            };
            squares += ((at(0.1)? - at(-0.1)?) / 0.2).powi(2);
        }
        Some(squares.sqrt())
    });
    match calibration {
        Some(u) => budget.push(("calibration parameters", u)),
        None => unknown.push("calibration parameters".into()),
    }

    // In millimetres, whatever the plane's unit.
    let mm = info.metres_per_unit.unwrap_or(1.0) * 1e3;
    let length = |v: f64| millimetres(v * mm);
    let mut fields = common("valid", "")?;
    fields.push(("value", Value::some(length(value))));
    if !budget.is_empty() {
        let u = budget.iter().map(|(_, u)| u * u).sum::<f64>().sqrt();
        fields.push(("uncertainty", Value::some(length(u))));
        fields.push(("coverage_factor", Value::Float(2.0)));
        fields.push(("expanded", Value::some(length(2.0 * u))));
    }
    let lines = budget
        .iter()
        .map(|(source, u)| {
            ctx.structure(
                &CONTRIBUTION,
                [
                    ("source", text(source)),
                    (
                        "evaluation",
                        variant(TypeId::from_static("calib.evaluation"), "evaluated"),
                    ),
                    (
                        "distribution",
                        variant(TypeId::from_static("calib.distribution"), "normal"),
                    ),
                    ("standard", Value::Float(u * mm)),
                    ("unit", text("mm")),
                    ("amount", Value::Float(u * mm)),
                ],
            )
        })
        .collect::<Result<_, _>>()?;
    fields.push(("budget", list(CONTRIBUTION.into(), lines)?));
    fields.push((
        "not_evaluated",
        list(
            core_types::STRING.into(),
            unknown.iter().map(|u| text(u)).collect(),
        )?,
    ));
    let record = ctx.structure(&LENGTH_RESULT, fields)?;
    ctx.set_output("measurement", record)
}

fn millimetres(v: f64) -> Value {
    let unit = UnitDefinition::new(UnitId::from_static("mm"), "mm", "Millimetre", 1e-3);
    Value::quantity(LENGTH, v, &unit)
}

// ------------------------------------------------- the extension

impl Extension for ExampleCalibrationExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.calibration"),
            name: "Example Calibration Extension".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Demonstrates calibration contributed through the SDK: a target with \
                          discs of different sizes, the node that finds it, a scale from \
                          medians, and the straightness of an edge on the calibrated plane."
                .into(),
        }
    }

    fn requires(&self) -> Vec<ExtensionId> {
        vec![ExtensionId::from_static("openvision.calibration")]
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let node = |id: &'static str, name: &str, description: &str| {
            NodeDefinition::new(NodeTypeId::from_static(id), name)
                .with_category("Calibration/Example")
                .with_description(description)
        };
        let takes = |id: &'static str, name: &str, ty: Type, description: &str| {
            InputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
        };
        let gives = |id: &'static str, name: &str, ty: TypeId, description: &str| {
            OutputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
        };
        let words = |s: &str| Literal::String(s.into());
        registrar.register_node(
            node(
                "example.target.size_coded_discs",
                "Size-Coded Discs",
                "A target of five dark discs on a light ground: four at the corners of a \
                 rectangle and one in its middle, each 1.3 times as wide as the one before, \
                 clockwise from the origin. Their sizes tell them apart however the target \
                 is turned.",
            )
            .with_input(
                takes(
                    "id",
                    "Identity",
                    core_types::STRING.into(),
                    "Names this target.",
                )
                .with_default(words("discs")),
            )
            .with_input(takes(
                "width",
                "Width",
                LENGTH.into(),
                "Between the centres along x.",
            ))
            .with_input(takes(
                "height",
                "Height",
                LENGTH.into(),
                "Between the centres along y.",
            ))
            .with_input(takes(
                "smallest",
                "Smallest Disc",
                LENGTH.into(),
                "The diameter of the disc at the origin.",
            ))
            .with_input(
                takes(
                    "uncertainty",
                    "Position Uncertainty",
                    Type::optional(LENGTH.into()),
                    "The standard uncertainty of a centre's position. None: unknown.",
                )
                .with_default(Literal::Null),
            )
            .with_output(gives("target", "Target", TARGET, "Of kind custom.")),
            stateless(make_target),
        );
        registrar.register_node(
            node(
                "example.target.find_discs",
                "Find Size-Coded Discs",
                "Finds the target of Size-Coded Discs: the five largest dark spots inside the \
                 image, told apart by their area. The centre is weighted by darkness; the \
                 small shift that perspective gives the centre of a disc is not corrected.",
            )
            .with_input(takes(
                "image",
                "Image",
                core_types::IMAGE.into(),
                "8 bits per channel; the first channel is read.",
            ))
            .with_input(takes(
                "target",
                "Target",
                TARGET.into(),
                "What to look for.",
            ))
            .with_input(
                takes(
                    "view",
                    "View",
                    core_types::STRING.into(),
                    "Names the image.",
                )
                .with_default(words("view")),
            )
            .with_output(gives(
                "observation",
                "Observation",
                OBSERVATION,
                "What was found; not detected is a result.",
            )),
            stateless(find_target),
        );
        registrar.register_node(
            node(
                "example.calibration.median_scale",
                "Scale from Medians",
                "Calibrates a plane parallel to the sensor from one view: scale, rotation, \
                 mirroring and shift, each a median over the features or their pairs, so that \
                 one misplaced feature changes little. Gives no covariance: measurements name \
                 the calibration's parameters as not evaluated.",
            )
            .with_input(takes(
                "views",
                "Views",
                Type::list(OBSERVATION.into()),
                "Exactly one that is used.",
            ))
            .with_input(
                takes(
                    "id",
                    "Identity",
                    core_types::STRING.into(),
                    "Names the set-up.",
                )
                .with_default(words("scale")),
            )
            .with_input(
                takes(
                    "version",
                    "Version",
                    core_types::INT.into(),
                    "Of the calibration.",
                )
                .with_range(Some(1.0), None)
                .with_default(Literal::Int(1)),
            )
            .with_output(gives(
                "calibration",
                "Calibration",
                CALIBRATION,
                "Valid between the features.",
            )),
            stateless(estimate),
        );
        registrar.register_node(
            node(
                "example.measure.straightness",
                "Straightness",
                "How straight an edge is: the distance between the two parallel lines that \
                 enclose its positions, along the line that fits them best, on the calibrated \
                 plane.",
            )
            .with_input(takes(
                "points",
                "Positions",
                Type::list(POINT.into()),
                "On the edge, in the image; at least three.",
            ))
            .with_input(takes(
                "mapping",
                "Calibration",
                MAPPING.into(),
                "From the image to a physical plane.",
            ))
            .with_input(
                takes(
                    "measurand",
                    "Measurand",
                    core_types::STRING.into(),
                    "What is measured.",
                )
                .with_default(words("straightness")),
            )
            .with_input(
                takes(
                    "sigma",
                    "Localisation Deviation",
                    Type::optional(core_types::FLOAT.into()),
                    "The standard deviation of a coordinate in pixels. None: unknown.",
                )
                .with_default(Literal::Null),
            )
            .with_output(gives(
                "measurement",
                "Measurement",
                LENGTH_RESULT,
                "The value, or why there is none, with its uncertainty.",
            )),
            stateless(measure),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians_ignore_one_misplaced_feature() {
        let (s, c) = 0.4f64.sin_cos();
        // 0.05 mm per pixel, turned and mirrored.
        let to = |p: [f64; 2]| {
            let q = [p[0], -p[1]];
            [
                0.05 * (c * q[0] - s * q[1]) + 3.0,
                0.05 * (s * q[0] + c * q[1]) - 1.0,
            ]
        };
        let at = [
            [100.0, 80.0],
            [500.0, 90.0],
            [480.0, 400.0],
            [120.0, 390.0],
            [300.0, 240.0],
            [210.0, 170.0],
            [410.0, 310.0],
        ];
        let mut seen: Vec<_> = at.iter().map(|p| (*p, to(*p))).collect();
        seen[5].0[0] += 40.0;
        let h = median_scale(&seen).unwrap();
        for p in at {
            let q = [
                h[0] * p[0] + h[1] * p[1] + h[2],
                h[3] * p[0] + h[4] * p[1] + h[5],
            ];
            let t = to(p);
            assert!((q[0] - t[0]).hypot(q[1] - t[1]) < 1e-9, "{q:?} {t:?}");
        }
        assert!(median_scale(&[([1.0, 1.0], [0.0, 0.0])]).is_none());
    }
}
