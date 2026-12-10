//! Marker-based and interactive segmentation (M6-E): watershed, flood
//! fill, GrabCut and convexity defects. Results use the shared
//! representations of ADR 0038: masks (gray8 0/255), label images (gray32s,
//! 0 background or undecided, negative ignored) and `std.convexity_defect`.
//!
//! Labels produced here number regions of one result: a watershed region
//! keeps the label of the marker it grew from, which is the caller's
//! choice, not an identity of a physical part.

use opencv::core::{self, Mat, Point, Point2f, Rect, Scalar, Vector};
use opencv::imgproc;
use opencv::prelude::*;
use ov_core::{
    EnumVariant, ExecContext, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeDefinition, TypeId,
    UnitDefinition, UnitId, Value, VariantId, core_types, stateless,
};

use crate::adapter::{float_param, int_param, unknown_variant};
use crate::channels::require_same_placement;
use crate::interop::{image_from_mat, lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Segmentation";
const POINT: TypeId = TypeId::from_static("std.point2d");
const POLYGON: TypeId = TypeId::from_static("std.polygon");
const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
const DEFECT: TypeId = TypeId::from_static("std.convexity_defect");
const PIXEL_LENGTH: TypeId = TypeId::from_static("std.pixel_length");
const CONNECTIVITY: TypeId = TypeId::from_static("std.segment.connectivity");
const FLOOD_RANGE: TypeId = TypeId::from_static("opencv.flood_fill_range");

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn markers_error(message: impl Into<String>) -> NodeError {
    NodeError::invalid_input(message).with_code("invalid-markers")
}

fn optional<'a>(ctx: &'a ExecContext<'_>, port: &str) -> Result<Option<&'a Value>, NodeError> {
    Ok(match ctx.input_value(port)? {
        Value::Optional(o) => o.value(),
        other => Some(other),
    })
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("no `{name}`")))
}

fn number(value: &Value) -> Result<f64, NodeError> {
    match value {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f64),
        _ => Err(NodeError::internal("not a number")),
    }
}

fn point_of(value: &Value) -> Result<(f64, f64, String), NodeError> {
    let frame = match field(value, "frame")? {
        Value::String(f) => f.to_string(),
        _ => return Err(NodeError::internal("not a frame")),
    };
    Ok((
        number(field(value, "x")?)?,
        number(field(value, "y")?)?,
        frame,
    ))
}

fn point_value(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            (FieldId::from_static("x"), Value::Float(x)),
            (FieldId::from_static("y"), Value::Float(y)),
            (FieldId::from_static("frame"), Value::String(frame.into())),
        ],
    )
}

/// The pixel of `image` that contains a point of its frame.
fn pixel_of(image: &Image, point: &Value, node: &str) -> Result<(i32, i32), NodeError> {
    let (x, y, frame) = point_of(point)?;
    if frame != image.frame() {
        return Err(NodeError::invalid_input(format!(
            "{node}: the point is in frame `{frame}`, the image in `{}`",
            image.frame()
        ))
        .with_code("frame-mismatch"));
    }
    let inverse = image.spatial().to_frame.inverse().ok_or_else(|| {
        NodeError::invalid_input(format!("{node}: the image's placement is degenerate"))
    })?;
    let (px, py) = inverse.apply(x, y);
    let (ix, iy) = (px.floor(), py.floor());
    if !(ix >= 0.0 && iy >= 0.0 && ix < f64::from(image.width()) && iy < f64::from(image.height()))
    {
        return Err(NodeError::invalid_input(format!(
            "{node}: the point ({x}, {y}) lies outside the image"
        ))
        .with_code("seed-outside-image"));
    }
    Ok((ix as i32, iy as i32))
}

/// An 8-bit three-channel copy of a gray8 or rgb8 image for algorithms that
/// need colour (watershed, GrabCut).
fn colour_mat(image: &Image, node: &str) -> Result<Mat, NodeError> {
    require_format(image, &[PixelFormat::Gray8, PixelFormat::Rgb8], node)?;
    lend(image, |src, _| {
        let mut mat = Mat::default();
        if image.format() == PixelFormat::Gray8 {
            imgproc::cvt_color_def(src, &mut mat, imgproc::COLOR_GRAY2RGB).map_err(opencv_error)?;
        } else {
            mat = src.try_clone().map_err(opencv_error)?;
        }
        Ok(mat)
    })
}

// ---------------------------------------------------------------------
// Watershed

fn watershed(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Watershed";
    let image: Image = ctx.input("image")?;
    let markers: Image = ctx.input("markers")?;
    require_format(
        &markers,
        &[PixelFormat::Gray32S],
        &format!("{node} (markers)"),
    )?;
    require_same_placement(&image, &markers, node, "markers")?;
    let colour = colour_mat(&image, node)?;
    let mut seeds = lend(&markers, |m, _| m.try_clone().map_err(opencv_error))?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut any = false;
    for y in 0..h as i32 {
        for v in &seeds.at_row::<i32>(y).map_err(opencv_error)?[..w] {
            if *v < 0 {
                return Err(markers_error(
                    "Watershed: a marker is negative; markers are 0 (to decide) or a seed label",
                ));
            }
            any |= *v > 0;
        }
    }
    if !any {
        return Err(markers_error(
            "Watershed: there is no seed (no marker above 0)",
        ));
    }
    imgproc::watershed(&colour, &mut seeds).map_err(opencv_error)?;
    // OpenCV marks the outer one-pixel border as boundary (−1) as well:
    // give it the label of its inner neighbour, so regions reach the edge.
    let mut values: Vec<i32> = Vec::with_capacity(w * h);
    for y in 0..h as i32 {
        values.extend_from_slice(&seeds.at_row::<i32>(y).map_err(opencv_error)?[..w]);
    }
    if w > 2 && h > 2 {
        let at = |x: usize, y: usize| y * w + x;
        for x in 0..w {
            let cx = x.clamp(1, w - 2);
            values[at(x, 0)] = values[at(cx, 1)];
            values[at(x, h - 1)] = values[at(cx, h - 2)];
        }
        for y in 0..h {
            let cy = y.clamp(1, h - 2);
            values[at(0, y)] = values[at(1, cy)];
            values[at(w - 1, y)] = values[at(w - 2, cy)];
        }
    }
    let regions: std::collections::BTreeSet<i32> =
        values.iter().copied().filter(|v| *v > 0).collect();
    let boundaries: Vec<u8> = values
        .iter()
        .map(|v| if *v < 0 { 255 } else { 0 })
        .collect();
    let labels = Image::from_vec(
        image.width(),
        image.height(),
        PixelFormat::Gray32S,
        values.iter().flat_map(|v| v.to_le_bytes()).collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))?
    .derived_from(&markers);
    let boundaries = Image::from_vec(
        image.width(),
        image.height(),
        PixelFormat::Gray8,
        boundaries,
    )
    .map_err(|e| NodeError::internal(e.to_string()))?
    .derived_from(&markers);
    ctx.set_output("labels", labels)?;
    ctx.set_output("boundaries", boundaries)?;
    ctx.set_output("count", Value::Int(regions.len() as i64))
}

// ---------------------------------------------------------------------
// Flood fill

fn flood_fill(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Flood Fill";
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[
            PixelFormat::Gray8,
            PixelFormat::Gray16,
            PixelFormat::Gray32F,
            PixelFormat::Rgb8,
        ],
        node,
    )?;
    let (sx, sy) = pixel_of(&image, ctx.input_value("seed")?, node)?;
    let lower = float_param(ctx, "lower", "Lower Difference", Some(0.0), None)?;
    let upper = float_param(ctx, "upper", "Upper Difference", Some(0.0), None)?;
    let connectivity = match ctx.input_variant("connectivity")? {
        "four" => 4,
        "eight" => 8,
        other => return Err(unknown_variant("connectivity", other)),
    };
    let fixed = match ctx.input_variant("range")? {
        "fixed" => imgproc::FLOODFILL_FIXED_RANGE,
        "floating" => 0,
        other => return Err(unknown_variant("range", other)),
    };
    let (w, h) = (image.width() as i32, image.height() as i32);
    let (mask, area) = lend(&image, |src, _| {
        // floodFill takes the image as an output even in mask-only mode:
        // it gets a private copy, the input is never written.
        let mut copy = src.try_clone().map_err(opencv_error)?;
        let mut mask = Mat::zeros(h + 2, w + 2, core::CV_8UC1)
            .map_err(opencv_error)?
            .to_mat()
            .map_err(opencv_error)?;
        let mut rect = Rect::default();
        let flags = connectivity | (255 << 8) | imgproc::FLOODFILL_MASK_ONLY | fixed;
        let area = imgproc::flood_fill_mask(
            &mut copy,
            &mut mask,
            Point::new(sx, sy),
            Scalar::all(0.0),
            Some(&mut rect),
            Scalar::all(lower),
            Scalar::all(upper),
            flags,
        )
        .map_err(opencv_error)?;
        let inner = Mat::roi(&mask, Rect::new(1, 1, w, h)).map_err(opencv_error)?;
        Ok((image_from_mat(&inner, PixelFormat::Gray8)?, area))
    })?;
    ctx.set_output("mask", mask.derived_from(&image))?;
    ctx.set_output("area", Value::Int(i64::from(area)))
}

// ---------------------------------------------------------------------
// GrabCut

/// Trimap values (gray8) and GrabCut's classes.
const TRIMAP: [(u8, i32); 4] = [
    (0, imgproc::GC_BGD),
    (64, imgproc::GC_PR_BGD),
    (192, imgproc::GC_PR_FGD),
    (255, imgproc::GC_FGD),
];

fn grab_cut(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "GrabCut";
    let image: Image = ctx.input("image")?;
    let iterations = int_param(ctx, "iterations", "Iterations", Some(1.0), Some(20.0))?;
    let seed = int_param(ctx, "seed", "Random Seed", Some(0.0), None)?;
    let max_pixels = int_param(ctx, "max_pixels", "Maximum Pixels", Some(1.0), None)?;
    if image.pixel_count() > max_pixels as usize {
        return Err(NodeError::invalid_input(format!(
            "{node}: the image has {} pixels, more than Maximum Pixels ({max_pixels}); crop it \
             to the region of interest first",
            image.pixel_count()
        ))
        .with_code("image-too-large"));
    }
    let rectangle = optional(ctx, "rectangle")?.cloned();
    let trimap = match optional(ctx, "trimap")? {
        Some(Value::Image(i)) => Some(i.clone()),
        _ => None,
    };
    let colour = colour_mat(&image, node)?;
    let (w, h) = (image.width() as i32, image.height() as i32);
    let mut mask = Mat::zeros(h, w, core::CV_8UC1)
        .map_err(opencv_error)?
        .to_mat()
        .map_err(opencv_error)?;
    let mut rect = Rect::default();
    let mode = match (&rectangle, &trimap) {
        (Some(r), None) => {
            let (cx, cy, frame) = point_of(field(r, "center")?)?;
            if frame != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the rectangle is in frame `{frame}`, the image in `{}`",
                    image.frame()
                ))
                .with_code("frame-mismatch"));
            }
            let (rw, rh) = (number(field(r, "width")?)?, number(field(r, "height")?)?);
            // The rectangle's corners in pixels; their bounding box.
            let inverse = image
                .spatial()
                .to_frame
                .inverse()
                .ok_or_else(|| NodeError::internal("degenerate placement"))?;
            let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .map(|(fx, fy)| inverse.apply(cx + fx * rw, cy + fy * rh));
            let x0 = corners
                .iter()
                .map(|c| c.0)
                .fold(f64::MAX, f64::min)
                .round()
                .max(0.0);
            let y0 = corners
                .iter()
                .map(|c| c.1)
                .fold(f64::MAX, f64::min)
                .round()
                .max(0.0);
            let x1 = corners
                .iter()
                .map(|c| c.0)
                .fold(f64::MIN, f64::max)
                .round()
                .min(f64::from(w));
            let y1 = corners
                .iter()
                .map(|c| c.1)
                .fold(f64::MIN, f64::max)
                .round()
                .min(f64::from(h));
            if x1 - x0 < 2.0 || y1 - y0 < 2.0 {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the rectangle covers less than 2 × 2 pixels of the image"
                ))
                .with_code("invalid-initialization"));
            }
            if x0 <= 0.0 && y0 <= 0.0 && x1 >= f64::from(w) && y1 >= f64::from(h) {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the rectangle covers the whole image, so nothing is known to be \
                     background"
                ))
                .with_code("invalid-initialization"));
            }
            rect = Rect::new(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32);
            imgproc::GC_INIT_WITH_RECT
        }
        (None, Some(t)) => {
            require_format(t, &[PixelFormat::Gray8], &format!("{node} (trimap)"))?;
            require_same_placement(&image, t, node, "trimap")?;
            let (mut fg, mut bg) = (false, false);
            for y in 0..t.height() {
                let row = t.row(y as usize);
                let target = mask.at_row_mut::<u8>(y as i32).map_err(opencv_error)?;
                for (x, v) in row[..t.width() as usize].iter().enumerate() {
                    let class = TRIMAP.iter().find(|(value, _)| value == v).ok_or_else(|| {
                        markers_error(format!(
                            "{node}: trimap value {v} at ({x}, {y}); use 0 (background), 64 \
                             (probably background), 192 (probably foreground) or 255 (foreground)"
                        ))
                    })?;
                    fg |= matches!(class.1, imgproc::GC_FGD | imgproc::GC_PR_FGD);
                    bg |= matches!(class.1, imgproc::GC_BGD | imgproc::GC_PR_BGD);
                    target[x] = class.1 as u8;
                }
            }
            if !(fg && bg) {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the trimap needs both foreground and background pixels"
                ))
                .with_code("invalid-initialization"));
            }
            imgproc::GC_INIT_WITH_MASK
        }
        _ => {
            return Err(NodeError::invalid_input(format!(
                "{node}: give exactly one of Rectangle and Trimap"
            ))
            .with_code("invalid-initialization"));
        }
    };
    // GrabCut's initial clustering draws from OpenCV's random generator,
    // which is per thread: seeding it right before makes the result a
    // function of the inputs.
    core::set_rng_seed(seed).map_err(opencv_error)?;
    let (mut bgd, mut fgd) = (Mat::default(), Mat::default());
    imgproc::grab_cut(&colour, &mut mask, rect, &mut bgd, &mut fgd, 1, mode)
        .map_err(opencv_error)?;
    // The remaining iterations one at a time (the models carry over), so a
    // cancelled run stops between iterations.
    for _ in 1..iterations {
        if ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        imgproc::grab_cut(
            &colour,
            &mut mask,
            rect,
            &mut bgd,
            &mut fgd,
            1,
            imgproc::GC_EVAL,
        )
        .map_err(opencv_error)?;
    }
    let mut foreground = Vec::with_capacity(image.pixel_count());
    let mut classes = Vec::with_capacity(image.pixel_count());
    for y in 0..h {
        for v in &mask.at_row::<u8>(y).map_err(opencv_error)?[..w as usize] {
            let class = i32::from(*v);
            foreground.push(if matches!(class, imgproc::GC_FGD | imgproc::GC_PR_FGD) {
                255
            } else {
                0
            });
            classes.push(
                TRIMAP
                    .iter()
                    .find(|(_, c)| *c == class)
                    .map_or(0, |(t, _)| *t),
            );
        }
    }
    let make = |data: Vec<u8>| {
        Image::from_vec(image.width(), image.height(), PixelFormat::Gray8, data)
            .map(|i| i.derived_from(&image))
            .map_err(|e| NodeError::internal(e.to_string()))
    };
    ctx.set_output("mask", make(foreground)?)?;
    ctx.set_output("trimap", make(classes)?)
}

// ---------------------------------------------------------------------
// Convexity defects

fn length(v: f64) -> Value {
    Value::quantity(
        PIXEL_LENGTH,
        v,
        &UnitDefinition::new(UnitId::from_static("px"), "px", "Pixel", 1.0),
    )
}

/// The convexity defects of a closed outline (`points` in order) given the
/// indices of its convex hull vertices: for each hull edge that skips
/// outline points, the skipped point farthest from the edge.
pub fn defects(points: &[(f64, f64)], hull: &[usize]) -> Vec<(usize, usize, usize, f64)> {
    let n = points.len();
    let mut hull: Vec<usize> = hull.to_vec();
    hull.sort_unstable();
    hull.dedup();
    let mut out = Vec::new();
    if hull.len() < 3 || n < 4 {
        return out;
    }
    for k in 0..hull.len() {
        let start = hull[k];
        let end = hull[(k + 1) % hull.len()];
        let span = (end + n - start) % n;
        if span < 2 {
            continue;
        }
        let (a, b) = (points[start], points[end]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let edge = dx.hypot(dy);
        if edge == 0.0 {
            continue;
        }
        let mut best = (start, 0.0);
        for step in 1..span {
            let i = (start + step) % n;
            let p = points[i];
            let d = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / edge;
            if d > best.1 {
                best = (i, d);
            }
        }
        if best.1 > 0.0 {
            out.push((start, end, best.0, best.1));
        }
    }
    out
}

fn convexity_defects(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let polygon = ctx.input_value("polygon")?;
    let min_depth = float_param(ctx, "min_depth", "Minimum Depth", Some(0.0), None)?;
    let vertices = field(polygon, "vertices")?
        .as_list()
        .ok_or_else(|| NodeError::internal("not a polygon"))?;
    let mut frame: Option<String> = None;
    let mut points = Vec::with_capacity(vertices.len());
    for v in vertices.items() {
        let (x, y, f) = point_of(v)?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(
                NodeError::invalid_input("Convexity Defects: a vertex is not finite")
                    .with_code("invalid-geometry"),
            );
        }
        match &frame {
            Some(fr) if *fr != f => {
                return Err(NodeError::invalid_input(format!(
                    "Convexity Defects: the polygon has vertices in frames `{fr}` and `{f}`"
                ))
                .with_code("frame-mismatch"));
            }
            _ => frame = Some(f),
        }
        points.push((x, y));
    }
    if points.len() < 3 {
        return Err(NodeError::invalid_input(format!(
            "Convexity Defects needs at least 3 points, the polygon has {}",
            points.len()
        ))
        .with_code("too-few-points"));
    }
    let frame = frame.unwrap_or_else(|| "image".into());
    // The hull's vertex indices from OpenCV (float points), then the
    // defects in double precision: OpenCV's own convexityDefects takes
    // integer points only.
    let cv: Vector<Point2f> = points
        .iter()
        .map(|&(x, y)| Point2f::new(x as f32, y as f32))
        .collect();
    let mut indices = Vector::<i32>::new();
    imgproc::convex_hull(&cv, &mut indices, false, false).map_err(opencv_error)?;
    let hull: Vec<usize> = indices
        .iter()
        .filter_map(|i| usize::try_from(i).ok())
        .collect();
    let mut values = Vec::new();
    for (start, end, deepest, depth) in defects(&points, &hull) {
        if depth < min_depth {
            continue;
        }
        let p = |i: usize| point_value(points[i].0, points[i].1, &frame);
        values.push(Value::structure(
            DEFECT,
            vec![
                (FieldId::from_static("start"), p(start)),
                (FieldId::from_static("end"), p(end)),
                (FieldId::from_static("deepest"), p(deepest)),
                (FieldId::from_static("depth"), length(depth)),
                (
                    FieldId::from_static("start_index"),
                    Value::Int(start as i64),
                ),
                (FieldId::from_static("end_index"), Value::Int(end as i64)),
                (
                    FieldId::from_static("deepest_index"),
                    Value::Int(deepest as i64),
                ),
            ],
        ));
    }
    let count = values.len() as i64;
    ctx.set_output(
        "defects",
        Value::list(DEFECT.into(), values).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("count", Value::Int(count))
}

pub fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        FLOOD_RANGE,
        "Flood Fill Range",
        "What a flood fill compares a pixel with.",
        vec![
            EnumVariant::new(VariantId::from_static("fixed"), "Fixed").with_description(
                "With the seed's value: the region is every connected pixel within the range \
                 of the seed (FLOODFILL_FIXED_RANGE).",
            ),
            EnumVariant::new(VariantId::from_static("floating"), "Floating").with_description(
                "With the neighbour it grows from: a slow gradient can lead far from the \
                 seed's value.",
            ),
        ],
    ));
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.watershed"),
            "Watershed",
        )
        .with_description(
            "Marker-based watershed (OpenCV `cv::watershed`): grows every seed of Markers \
                 (gray32s; 0 to decide, n > 0 a seed of label n, negative refused with \
                 `invalid-markers`) over the image's gradient until regions meet. Labels is a \
                 gray32s image of the markers' size, frame and source: each pixel the label of \
                 the seed it was reached from, −1 on the lines between regions (ignored, per \
                 the label-image convention; also given as the Boundaries mask). OpenCV's \
                 one-pixel outer border takes the label of its inner neighbour. Make Markers \
                 builds markers from seeds and a background mask. Gray8 images are used as \
                 gray RGB.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE).with_description("gray8 or rgb8."))
        .with_input(input("markers", "Markers", core_types::IMAGE))
        .with_output(output("labels", "Labels", core_types::IMAGE))
        .with_output(output("boundaries", "Boundaries", core_types::IMAGE))
        .with_output(
            output("count", "Region Count", core_types::INT)
                .with_description("Distinct labels above 0 in the result."),
        ),
        stateless(watershed),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.flood_fill"),
            "Flood Fill",
        )
        .with_description(
            "The connected region around Seed (a point in the image's frame) whose values \
                 lie within Lower and Upper of the seed's value (Fixed) or of the neighbour \
                 they grow from (Floating), as a gray8 mask (255 inside) of the image's size, \
                 frame and source (OpenCV `cv::floodFill`, mask only: the image is never \
                 written; it is copied for OpenCV). For rgb8, each channel must be within the \
                 range. A seed outside the image fails with `seed-outside-image`.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("seed", "Seed", POINT))
        .with_input(
            input("lower", "Lower Difference", core_types::FLOAT)
                .with_default(Literal::Float(10.0))
                .with_description("How far below the reference a pixel may be."),
        )
        .with_input(
            input("upper", "Upper Difference", core_types::FLOAT)
                .with_default(Literal::Float(10.0))
                .with_description("How far above the reference a pixel may be."),
        )
        .with_input(
            input("connectivity", "Connectivity", CONNECTIVITY)
                .with_default(Literal::String("four".into())),
        )
        .with_input(
            input("range", "Range", FLOOD_RANGE).with_default(Literal::String("fixed".into())),
        )
        .with_output(output("mask", "Mask", core_types::IMAGE))
        .with_output(
            output("area", "Area", core_types::INT).with_description("Pixels in the region."),
        ),
        stateless(flood_fill),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.grab_cut"),
            "GrabCut",
        )
        .with_description(
            "Foreground extraction by iterated graph cuts on colour models (OpenCV \
                 `cv::grabCut`). Initialise with exactly one of Rectangle (in the image's \
                 frame: outside is background, inside unknown) and Trimap (gray8 of the \
                 image's size and placement: 0 background, 64 probably background, 192 \
                 probably foreground, 255 foreground; other values fail with \
                 `invalid-markers`). Mask is the foreground (255) as gray8; Trimap out gives \
                 every pixel's class in the same values, to refine and run again. Iterations \
                 (1–20) bound the work; cancellation is checked between them. Deterministic: \
                 the colour models' clustering is seeded with Random Seed. Memory and time grow \
                 with the pixel count: images above Maximum Pixels are refused \
                 (`image-too-large`); crop to the region first.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE).with_description("rgb8 or gray8."))
        .with_input(
            input("rectangle", "Rectangle", Type::optional(RECTANGLE.into()))
                .with_default(Literal::Null),
        )
        .with_input(
            input("trimap", "Trimap", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null),
        )
        .with_input(
            input("iterations", "Iterations", core_types::INT)
                .with_default(Literal::Int(5))
                .with_range(Some(1.0), Some(20.0)),
        )
        .with_input(
            input("seed", "Random Seed", core_types::INT)
                .with_default(Literal::Int(0))
                .advanced(),
        )
        .with_input(
            input("max_pixels", "Maximum Pixels", core_types::INT)
                .with_default(Literal::Int(16_777_216))
                .advanced()
                .with_description("Largest image accepted (default 16 Mpx)."),
        )
        .with_output(output("mask", "Mask", core_types::IMAGE))
        .with_output(output("trimap", "Trimap", core_types::IMAGE)),
        stateless(grab_cut),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.convexity_defects"),
            "Convexity Defects",
        )
        .with_description(
            "The dents of a closed outline (a polygon, contour or blob outline): for every \
             convex-hull edge that skips outline points, the skipped point farthest from it, \
             with its depth in frame units (`std.convexity_defect`, drawn as the hull edge \
             and the depth). Hull from OpenCV `cv::convexHull`; depths in double precision \
             (OpenCV's `convexityDefects` takes integer points only). Defects shallower than \
             Minimum Depth are left out.",
        )
        .with_category(CATEGORY)
        .with_input(input("polygon", "Polygon", POLYGON))
        .with_input(
            input("min_depth", "Minimum Depth", core_types::FLOAT)
                .with_default(Literal::Float(0.0))
                .with_description("In frame units."),
        )
        .with_output(output("defects", "Defects", Type::list(DEFECT.into())))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(convexity_defects),
    );
}
