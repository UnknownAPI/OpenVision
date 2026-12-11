//! How AI results look over an image (ADR 0056): registered with the
//! existing overlay contract, so every frontend (desktop, MCP previews,
//! rendered images) draws them without code per type. The values stay the
//! results: an overlay is derived from them, never the other way round.

use ov_core::raster::{ColorMap, RasterKind, RasterOverlay};
use ov_core::{Image, Overlay, OverlayDefinition, Registrar, Shape, Value};

use crate::anomaly::ANOMALY_REGION;
use crate::segment::INSTANCE;
use crate::tasks::DETECTION;
use crate::vision::KEYPOINT;

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| format!("no field `{name}`"))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Float(x) => Some(*x),
        Value::Int(i) => Some(*i as f64),
        _ => None,
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.to_string(),
        _ => String::new(),
    }
}

/// (x, y, frame) of a `std.point2d`.
fn point(value: &Value) -> Result<(f64, f64, String), String> {
    let x = field(value, "x").ok().and_then(number);
    let y = field(value, "y").ok().and_then(number);
    match (x, y) {
        (Some(x), Some(y)) => Ok((x, y, text(field(value, "frame")?))),
        _ => Err("a point without coordinates".into()),
    }
}

/// `label 0.93`, or the class index when there is no label.
fn caption(value: &Value) -> String {
    let label = field(value, "label").map(text).unwrap_or_default();
    let name = if label.is_empty() {
        field(value, "class_id")
            .ok()
            .and_then(number)
            .map(|c| format!("class {c}"))
            .unwrap_or_default()
    } else {
        label
    };
    match field(value, "score").ok().and_then(number) {
        Some(s) => format!("{name} {s:.2}"),
        None => name,
    }
}

fn detection_overlay(value: &Value) -> Result<Overlay, String> {
    let vertices = match field(field(value, "polygon")?, "vertices")? {
        Value::List(l) => l.items().iter().map(point).collect::<Result<Vec<_>, _>>()?,
        _ => return Err("a polygon without vertices".into()),
    };
    let frame = vertices
        .first()
        .map(|v| v.2.clone())
        .ok_or("an empty polygon")?;
    let points: Vec<[f64; 2]> = vertices.iter().map(|&(x, y, _)| [x, y]).collect();
    let (lx, ly) = points
        .iter()
        .fold((f64::INFINITY, f64::INFINITY), |(a, b), p| {
            (a.min(p[0]), b.min(p[1]))
        });
    Ok(Overlay::new(frame)
        .with_shape(Shape::Polyline {
            points,
            closed: true,
        })
        .with_shape(Shape::Label {
            x: lx,
            y: ly,
            text: caption(value),
        }))
}

fn instance_overlay(value: &Value) -> Result<Overlay, String> {
    let Value::Image(mask) = field(value, "mask")? else {
        return Err("an instance without a mask".into());
    };
    let mask: &Image = mask;
    let bounds = field(value, "bounds")?;
    let (cx, cy, frame) = point(field(bounds, "center")?)?;
    let w = field(bounds, "width").ok().and_then(number).unwrap_or(0.0);
    let h = field(bounds, "height").ok().and_then(number).unwrap_or(0.0);
    let class = field(value, "class_id")
        .ok()
        .and_then(number)
        .unwrap_or(0.0) as i64;
    let mut raster = RasterOverlay::new(
        mask.clone(),
        RasterKind::Mask,
        ColorMap::Single {
            color: ColorMap::label_color(class + 1),
        },
    );
    raster.opacity = 0.5;
    let (x0, y0, x1, y1) = (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
    let mut overlay = Overlay::new(frame)
        .with_shape(Shape::Polyline {
            points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
            closed: true,
        })
        .with_shape(Shape::Label {
            x: x0,
            y: y0,
            text: caption(value),
        });
    overlay.rasters.push(raster);
    Ok(overlay)
}

fn keypoint_overlay(value: &Value) -> Result<Overlay, String> {
    let (x, y, frame) = point(field(value, "point")?)?;
    let visible = matches!(field(value, "visible"), Ok(Value::Bool(true)));
    let name = field(value, "name").map(text).unwrap_or_default();
    let name = if name.is_empty() {
        field(value, "index")
            .ok()
            .and_then(number)
            .map(|i| format!("#{i}"))
            .unwrap_or_default()
    } else {
        name
    };
    let score = field(value, "score")
        .ok()
        .and_then(number)
        .unwrap_or(f64::NAN);
    // A keypoint below its threshold is drawn too, marked as not visible:
    // hiding it would hide the model's estimate.
    let text = if visible {
        format!("{name} {score:.2}")
    } else {
        format!("{name} {score:.2} (not visible)")
    };
    let overlay = Overlay::new(frame)
        .with_shape(Shape::Point { x, y })
        .with_shape(Shape::Label { x, y, text });
    Ok(if visible {
        overlay.with_shape(Shape::Circle { x, y, radius: 3.0 })
    } else {
        overlay
    })
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_overlay(OverlayDefinition::new(DETECTION, detection_overlay));
    // A region is drawn like a detection: its cell bounds, "anomaly 0.93".
    r.register_overlay(OverlayDefinition::new(ANOMALY_REGION, detection_overlay));
    r.register_overlay(OverlayDefinition::new(INSTANCE, instance_overlay));
    r.register_overlay(OverlayDefinition::new(KEYPOINT, keypoint_overlay));
}
