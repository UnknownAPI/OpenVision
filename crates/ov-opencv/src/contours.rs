//! Custom adapters for OpenCV's connected components, contours and contour
//! geometry (M6-E). They produce the standard library's shared types
//! (`std.contour`, `std.polygon`, `std.rotated_rectangle`, …; ADR 0038),
//! referred to by type id: this crate depends on `ov-core` only and declares
//! that it requires `openvision.std`.
//!
//! Coordinates: OpenCV works on pixel indices (contours) or on 32-bit float
//! points (geometry). Contour points are pixel centres mapped into the
//! image's frame; geometry inputs are polygons in a frame, passed to OpenCV
//! as `f32` (about 7 significant digits: 0.001 at 10 000 frame units) and
//! returned in the same frame.

use opencv::core::{Mat, MatTraitConst, MatTraitManual, Point, Point2f, Vec4f, Vec4i, Vector};
use opencv::imgproc;
use ov_core::{
    EnumVariant, ExecContext, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeDefinition, TypeId,
    UnitDefinition, UnitId, Value, VariantId, core_types, stateless,
};

use crate::adapter::{invalid, unknown_variant};
use crate::interop::{image_from_mat, lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Contours";

const POINT: TypeId = TypeId::from_static("std.point2d");
const VECTOR: TypeId = TypeId::from_static("std.vector2d");
const POLYGON: TypeId = TypeId::from_static("std.polygon");
const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
const ROTATED_RECTANGLE: TypeId = TypeId::from_static("std.rotated_rectangle");
const CIRCLE: TypeId = TypeId::from_static("std.circle");
const LINE: TypeId = TypeId::from_static("std.line2d");
const CONTOUR: TypeId = TypeId::from_static("std.contour");
const ANGLE: TypeId = TypeId::from_static("std.angle");
const PIXEL_LENGTH: TypeId = TypeId::from_static("std.pixel_length");
const PIXEL_AREA: TypeId = TypeId::from_static("std.pixel_area");
const CONNECTIVITY: TypeId = TypeId::from_static("std.segment.connectivity");

const RETRIEVAL: TypeId = TypeId::from_static("opencv.contour_retrieval");
const APPROXIMATION: TypeId = TypeId::from_static("opencv.contour_approximation");
const LINE_METRIC: TypeId = TypeId::from_static("opencv.line_fit_metric");
const SHAPE_METRIC: TypeId = TypeId::from_static("opencv.shape_match_method");

// ---------------------------------------------------------------------
// Values of the standard library's types

fn unit(id: &'static str, symbol: &str, name: &str, factor: f64) -> UnitDefinition {
    UnitDefinition::new(UnitId::from_static(id), symbol, name, factor)
}

fn length(v: f64) -> Value {
    Value::quantity(PIXEL_LENGTH, v, &unit("px", "px", "Pixel", 1.0))
}

fn area(v: f64) -> Value {
    Value::quantity(PIXEL_AREA, v, &unit("px2", "px²", "Square Pixel", 1.0))
}

fn degrees(v: f64) -> Value {
    Value::quantity(
        ANGLE,
        v,
        &unit("deg", "°", "Degree", std::f64::consts::PI / 180.0),
    )
}

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn point_value(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            f("x", Value::Float(x)),
            f("y", Value::Float(y)),
            f("frame", Value::String(frame.into())),
        ],
    )
}

fn list(ty: TypeId, items: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(ty.into(), items).map_err(|e| NodeError::internal(e.to_string()))
}

fn polygon_value(points: &[(f64, f64)], frame: &str) -> Result<Value, NodeError> {
    let points: Vec<[f64; 2]> = points.iter().map(|&(x, y)| [x, y]).collect();
    let vertices = crate::calibration::points_value(&points, frame)?;
    Ok(Value::structure(POLYGON, vec![f("vertices", vertices)]))
}

/// A rotated rectangle, normalised: width the longer side, angle of the
/// width axis in (−90°, 90°].
fn rotated_value(
    (cx, cy): (f64, f64),
    mut width: f64,
    mut height: f64,
    mut angle: f64,
    frame: &str,
) -> Value {
    if height > width {
        std::mem::swap(&mut width, &mut height);
        angle += 90.0;
    }
    while angle > 90.0 {
        angle -= 180.0;
    }
    while angle <= -90.0 {
        angle += 180.0;
    }
    Value::structure(
        ROTATED_RECTANGLE,
        vec![
            f("center", point_value(cx, cy, frame)),
            f("width", Value::Float(width)),
            f("height", Value::Float(height)),
            f("angle", degrees(angle)),
        ],
    )
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_struct().and_then(|s| s.field(name))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Float(v) => Some(*v),
        Value::Int(v) => Some(*v as f64),
        _ => None,
    }
}

/// The point's coordinates and frame.
fn read_point(value: &Value) -> Result<(f64, f64, String), NodeError> {
    let x = field(value, "x").and_then(number);
    let y = field(value, "y").and_then(number);
    let frame = match field(value, "frame") {
        Some(Value::String(frame)) => Some(frame.to_string()),
        _ => None,
    };
    match (x, y, frame) {
        (Some(x), Some(y), Some(frame)) => Ok((x, y, frame)),
        _ => Err(NodeError::internal("not a point")),
    }
}

/// A polygon's vertices as `f32` points, and its frame. All vertices must
/// share one frame, and there must be at least `min` of them.
fn read_polygon(
    value: &Value,
    min: usize,
    node: &str,
) -> Result<(Vector<Point2f>, String), NodeError> {
    let vertices = field(value, "vertices")
        .and_then(Value::as_list)
        .ok_or_else(|| NodeError::internal("not a polygon"))?;
    let mut frame: Option<String> = None;
    let mut points = Vector::<Point2f>::new();
    for vertex in vertices.items() {
        let (x, y, f) = read_point(vertex)?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(invalid(
                "invalid-geometry",
                format!("{node}: a vertex is not finite"),
            ));
        }
        match &frame {
            Some(frame) if *frame != f => {
                return Err(invalid(
                    "frame-mismatch",
                    format!("{node}: the polygon has vertices in frames `{frame}` and `{f}`"),
                ));
            }
            _ => frame = Some(f),
        }
        points.push(Point2f::new(x as f32, y as f32));
    }
    if points.len() < min {
        return Err(invalid(
            "too-few-points",
            format!(
                "{node} needs at least {min} point(s), the polygon has {}",
                points.len()
            ),
        ));
    }
    Ok((points, frame.unwrap_or_else(|| "image".into())))
}

fn points_of(points: &Vector<Point2f>) -> Vec<(f64, f64)> {
    points
        .iter()
        .map(|p| (f64::from(p.x), f64::from(p.y)))
        .collect()
}

// ---------------------------------------------------------------------
// Connected components and contours

fn connectivity(ctx: &ExecContext<'_>) -> Result<i32, NodeError> {
    Ok(match ctx.input_variant("connectivity")? {
        "four" => 4,
        "eight" => 8,
        other => return Err(unknown_variant("connectivity", other)),
    })
}

fn connected_components(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("mask")?;
    require_format(&input, &[PixelFormat::Gray8], "Connected Components")?;
    let connectivity = connectivity(ctx)?;
    let (labels, stats, centroids, n) = lend(&input, |mat, _| {
        let (mut labels, mut stats, mut centroids) =
            (Mat::default(), Mat::default(), Mat::default());
        let n = imgproc::connected_components_with_stats(
            mat,
            &mut labels,
            &mut stats,
            &mut centroids,
            connectivity,
            opencv::core::CV_32S,
        )
        .map_err(opencv_error)?;
        // OpenCV's labellers scan blocks of pixels, so their numbering is
        // not the scan order of each region's first pixel. Renumber in that
        // order (the standard library's), keeping the regions: one pass.
        let count = usize::try_from(n).map_err(|_| NodeError::internal("negative label count"))?;
        let mut new_of = vec![0i32; count];
        let mut order = Vec::with_capacity(count.saturating_sub(1));
        let mut next = 0i32;
        let width = usize::try_from(labels.cols()).unwrap_or(0);
        for y in 0..labels.rows() {
            let row = labels.at_row_mut::<i32>(y).map_err(opencv_error)?;
            for v in &mut row[..width] {
                let old = usize::try_from(*v).unwrap_or(0);
                if old == 0 || old >= count {
                    continue;
                }
                if new_of[old] == 0 {
                    next += 1;
                    new_of[old] = next;
                    order.push(old as i32);
                }
                *v = new_of[old];
            }
        }
        let mut rows = Vec::new();
        let mut centres = Vec::new();
        for label in order {
            let at = |c: i32| stats.at_2d::<i32>(label, c).copied().map_err(opencv_error);
            rows.push([
                at(imgproc::CC_STAT_LEFT)?,
                at(imgproc::CC_STAT_TOP)?,
                at(imgproc::CC_STAT_WIDTH)?,
                at(imgproc::CC_STAT_HEIGHT)?,
                at(imgproc::CC_STAT_AREA)?,
            ]);
            let cx = *centroids.at_2d::<f64>(label, 0).map_err(opencv_error)?;
            let cy = *centroids.at_2d::<f64>(label, 1).map_err(opencv_error)?;
            centres.push((cx, cy));
        }
        Ok((
            image_from_mat(&labels, PixelFormat::Gray32S)?,
            rows,
            centres,
            n,
        ))
    })?;
    let labels = labels.derived_from(&input);
    let spatial = input.spatial();
    let frame = input.frame().to_owned();
    let mut areas = Vec::new();
    let mut bounds = Vec::new();
    let mut centres = Vec::new();
    for ([left, top, width, height, count], (cx, cy)) in stats.into_iter().zip(centroids) {
        areas.push(Value::Int(i64::from(count)));
        // The box of the pixel squares, mapped: its axis-aligned bounds in
        // the frame.
        let (x0, y0, x1, y1) = (
            f64::from(left),
            f64::from(top),
            f64::from(left + width),
            f64::from(top + height),
        );
        let corners =
            [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| spatial.pixel_to_frame(x, y));
        let (lo_x, hi_x) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
        let (lo_y, hi_y) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.1), h.max(p.1)));
        bounds.push(Value::structure(
            RECTANGLE,
            vec![
                f(
                    "center",
                    point_value((lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0, &frame),
                ),
                f("width", Value::Float(hi_x - lo_x)),
                f("height", Value::Float(hi_y - lo_y)),
            ],
        ));
        // OpenCV's centroid is the mean of pixel indices: centres are +½.
        let (x, y) = spatial.pixel_to_frame(cx + 0.5, cy + 0.5);
        centres.push([x, y]);
    }
    ctx.set_output("count", Value::Int(i64::from(n - 1)))?;
    ctx.set_output("areas", list(core_types::INT, areas)?)?;
    ctx.set_output("bounds", list(RECTANGLE, bounds)?)?;
    ctx.set_output(
        "centroids",
        crate::calibration::points_value(&centres, &frame)?,
    )?;
    ctx.set_output("labels", labels)
}

fn find_contours(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("mask")?;
    require_format(&input, &[PixelFormat::Gray8], "Find Contours")?;
    let mode = match ctx.input_variant("retrieval")? {
        "external" => imgproc::RETR_EXTERNAL,
        "tree" => imgproc::RETR_TREE,
        "two_level" => imgproc::RETR_CCOMP,
        other => return Err(unknown_variant("retrieval", other)),
    };
    let method = match ctx.input_variant("approximation")? {
        "none" => imgproc::CHAIN_APPROX_NONE,
        "simple" => imgproc::CHAIN_APPROX_SIMPLE,
        "tc89_l1" => imgproc::CHAIN_APPROX_TC89_L1,
        "tc89_kcos" => imgproc::CHAIN_APPROX_TC89_KCOS,
        other => return Err(unknown_variant("approximation", other)),
    };
    let (contours, hierarchy) = lend(&input, |mat, _| {
        let mut contours = Vector::<Vector<Point>>::new();
        let mut hierarchy = Vector::<Vec4i>::new();
        imgproc::find_contours_with_hierarchy(
            mat,
            &mut contours,
            &mut hierarchy,
            mode,
            method,
            Point::new(0, 0),
        )
        .map_err(opencv_error)?;
        Ok((contours, hierarchy))
    })?;
    let spatial = input.spatial();
    let frame = input.frame().to_owned();
    let parents: Vec<Option<usize>> = hierarchy
        .iter()
        .map(|h| usize::try_from(h[3]).ok())
        .collect();
    let depth_of = |mut i: usize| {
        let mut depth = 0;
        while let Some(Some(parent)) = parents.get(i) {
            depth += 1;
            i = *parent;
            if depth > parents.len() {
                break;
            }
        }
        depth
    };
    let mut values = Vec::with_capacity(contours.len());
    for (index, contour) in contours.iter().enumerate() {
        let points: Vec<(f64, f64)> = contour
            .iter()
            .map(|p| spatial.pixel_to_frame(f64::from(p.x) + 0.5, f64::from(p.y) + 0.5))
            .collect();
        // A contour whose walk through pixel centres visits a pixel twice
        // (a thin line, a spike) is no simple polygon: its outline
        // is the boundary of its cells (D1, as `std.segment.blobs`); area
        // and length stay those of the centres.
        let pixels: Vec<(i64, i64)> = contour
            .iter()
            .map(|p| (i64::from(p.x), i64::from(p.y)))
            .collect();
        let outline = match cell_outline(&pixels) {
            Some(corners) => corners
                .into_iter()
                .map(|(x, y)| spatial.pixel_to_frame(x, y))
                .collect(),
            None => points.clone(),
        };
        let depth = depth_of(index);
        let parent = parents.get(index).copied().flatten();
        let mut shoelace = 0.0;
        let mut perimeter = 0.0;
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            shoelace += a.0 * b.1 - b.0 * a.1;
            perimeter += (b.0 - a.0).hypot(b.1 - a.1);
        }
        values.push(Value::structure(
            CONTOUR,
            vec![
                f("index", Value::Int(index as i64)),
                f(
                    "parent",
                    match parent {
                        Some(p) => Value::some(Value::Int(p as i64)),
                        None => Value::none(core_types::INT.into()),
                    },
                ),
                f("depth", Value::Int(depth as i64)),
                f("hole", Value::Bool(depth % 2 == 1)),
                f("outline", polygon_value(&outline, &frame)?),
                f("area", area((shoelace / 2.0).abs())),
                f(
                    "length",
                    length(if points.len() > 1 { perimeter } else { 0.0 }),
                ),
            ],
        ));
    }
    ctx.set_output("count", Value::Int(values.len() as i64))?;
    ctx.set_output("contours", list(CONTOUR, values)?)
}

// ---------------------------------------------------------------------
// Contour geometry

fn approximate_polygon(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Approximate Polygon")?;
    let epsilon: f64 = ctx.input("epsilon")?;
    let closed: bool = ctx.input("closed")?;
    if !(epsilon.is_finite() && epsilon >= 0.0) {
        return Err(invalid(
            "value-out-of-range",
            format!("the accuracy must be a finite distance ≥ 0, not {epsilon}"),
        ));
    }
    let mut approx = Vector::<Point2f>::new();
    imgproc::approx_poly_dp(&points, &mut approx, epsilon, closed).map_err(opencv_error)?;
    ctx.set_output("polygon", polygon_value(&points_of(&approx), &frame)?)
}

fn convex_hull(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Convex Hull")?;
    let mut hull = Vector::<Point2f>::new();
    imgproc::convex_hull(&points, &mut hull, false, true).map_err(opencv_error)?;
    ctx.set_output("hull", polygon_value(&points_of(&hull), &frame)?)
}

fn min_area_rectangle(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Minimum Area Rectangle")?;
    let r = imgproc::min_area_rect(&points).map_err(opencv_error)?;
    let value = rotated_value(
        (f64::from(r.center.x), f64::from(r.center.y)),
        f64::from(r.size.width),
        f64::from(r.size.height),
        f64::from(r.angle),
        &frame,
    );
    ctx.set_output("rectangle", value)
}

fn min_enclosing_circle(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Minimum Enclosing Circle")?;
    let (mut centre, mut radius) = (Point2f::default(), 0f32);
    imgproc::min_enclosing_circle(&points, &mut centre, &mut radius).map_err(opencv_error)?;
    ctx.set_output(
        "circle",
        Value::structure(
            CIRCLE,
            vec![
                f(
                    "center",
                    point_value(f64::from(centre.x), f64::from(centre.y), &frame),
                ),
                f("radius", Value::Float(f64::from(radius))),
            ],
        ),
    )
}

fn fit_ellipse(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 5, "Fit Ellipse")?;
    let r = imgproc::fit_ellipse(&points).map_err(opencv_error)?;
    let (w, h) = (f64::from(r.size.width), f64::from(r.size.height));
    if !(w.is_finite() && h.is_finite()) {
        return Err(invalid(
            "invalid-geometry",
            "no ellipse fits the points (they are collinear or coincide)".into(),
        ));
    }
    let value = rotated_value(
        (f64::from(r.center.x), f64::from(r.center.y)),
        w,
        h,
        f64::from(r.angle),
        &frame,
    );
    ctx.set_output("ellipse", value)
}

fn fit_line(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 2, "Fit Line")?;
    let metric = match ctx.input_variant("metric")? {
        "l2" => imgproc::DIST_L2,
        "l1" => imgproc::DIST_L1,
        "l12" => imgproc::DIST_L12,
        "fair" => imgproc::DIST_FAIR,
        "welsch" => imgproc::DIST_WELSCH,
        "huber" => imgproc::DIST_HUBER,
        other => return Err(unknown_variant("metric", other)),
    };
    let mut line = Vec4f::default();
    imgproc::fit_line(&points, &mut line, metric, 0.0, 0.01, 0.01).map_err(opencv_error)?;
    let (dx, dy, x, y) = (
        f64::from(line[0]),
        f64::from(line[1]),
        f64::from(line[2]),
        f64::from(line[3]),
    );
    if !(dx.is_finite() && dy.is_finite()) || dx.hypot(dy) == 0.0 {
        return Err(invalid(
            "invalid-geometry",
            "no line fits the points (they coincide)".into(),
        ));
    }
    // A direction with x ≥ 0 (and y > 0 when vertical): the same line
    // always has the same direction.
    let (dx, dy) = if dx < 0.0 || (dx == 0.0 && dy < 0.0) {
        (-dx, -dy)
    } else {
        (dx, dy)
    };
    ctx.set_output(
        "line",
        Value::structure(
            LINE,
            vec![
                f("origin", point_value(x, y, &frame)),
                f(
                    "direction",
                    Value::structure(
                        VECTOR,
                        vec![
                            f("x", Value::Float(dx)),
                            f("y", Value::Float(dy)),
                            f("frame", Value::String(frame.as_str().into())),
                        ],
                    ),
                ),
            ],
        ),
    )
}

fn contour_moments(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Contour Moments")?;
    let m = imgproc::moments(&points, false).map_err(opencv_error)?;
    let mut hu = [0f64; 7];
    imgproc::hu_moments(m, &mut hu).map_err(opencv_error)?;
    let centroid = if m.m00.abs() > 0.0 {
        Value::some(point_value(m.m10 / m.m00, m.m01 / m.m00, &frame))
    } else {
        Value::none(POINT.into())
    };
    ctx.set_output("area", area(m.m00.abs()))?;
    ctx.set_output("centroid", centroid)?;
    ctx.set_output("mu20", Value::Float(m.mu20))?;
    ctx.set_output("mu11", Value::Float(m.mu11))?;
    ctx.set_output("mu02", Value::Float(m.mu02))?;
    ctx.set_output(
        "hu",
        list(
            core_types::FLOAT,
            hu.iter().map(|v| Value::Float(*v)).collect(),
        )?,
    )
}

fn match_shapes(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (a, _) = read_polygon(ctx.input_value("a")?, 3, "Match Shapes")?;
    let (b, _) = read_polygon(ctx.input_value("b")?, 3, "Match Shapes")?;
    let method = match ctx.input_variant("method")? {
        "i1" => imgproc::CONTOURS_MATCH_I1,
        "i2" => imgproc::CONTOURS_MATCH_I2,
        "i3" => imgproc::CONTOURS_MATCH_I3,
        other => return Err(unknown_variant("method", other)),
    };
    let distance = imgproc::match_shapes(&a, &b, method, 0.0).map_err(opencv_error)?;
    ctx.set_output("distance", Value::Float(distance))
}

fn point_in_polygon(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, frame) = read_polygon(ctx.input_value("polygon")?, 1, "Point in Polygon")?;
    let (x, y, point_frame) = read_point(ctx.input_value("point")?)?;
    if point_frame != frame {
        return Err(invalid(
            "frame-mismatch",
            format!("the point is in frame `{point_frame}` but the polygon in `{frame}`"),
        ));
    }
    let d = imgproc::point_polygon_test(&points, Point2f::new(x as f32, y as f32), true)
        .map_err(opencv_error)?;
    ctx.set_output("inside", Value::Bool(d >= 0.0))?;
    ctx.set_output("distance", Value::Float(d))
}

fn contour_area(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, _) = read_polygon(ctx.input_value("polygon")?, 0, "Contour Area")?;
    let a = if points.len() < 3 {
        0.0
    } else {
        imgproc::contour_area(&points, false).map_err(opencv_error)?
    };
    ctx.set_output("area", area(a))
}

fn arc_length(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (points, _) = read_polygon(ctx.input_value("polygon")?, 0, "Arc Length")?;
    let closed: bool = ctx.input("closed")?;
    let l = if points.len() < 2 {
        0.0
    } else {
        imgproc::arc_length(&points, closed).map_err(opencv_error)?
    };
    ctx.set_output("length", length(l))
}

// ---------------------------------------------------------------------
// Registration

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn polygon_input() -> InputDefinition {
    input("polygon", "Polygon", POLYGON)
        .with_description("A polygon, contour or blob outline, in any frame.")
}

pub fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        RETRIEVAL,
        "Contour Retrieval",
        "Which boundaries Find Contours returns.",
        vec![
            variant(
                "external",
                "External",
                "Outer boundaries only (RETR_EXTERNAL).",
            ),
            variant(
                "tree",
                "Hierarchy",
                "Every boundary with its full nesting: outer boundaries, holes, regions in \
                 holes (RETR_TREE).",
            ),
            variant(
                "two_level",
                "Two levels",
                "Outer boundaries and their holes; regions inside holes are outer boundaries \
                 again (RETR_CCOMP).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        APPROXIMATION,
        "Contour Approximation",
        "Which boundary points Find Contours keeps.",
        vec![
            variant(
                "none",
                "All points",
                "Every boundary pixel (CHAIN_APPROX_NONE).",
            ),
            variant(
                "simple",
                "Corners",
                "End points of horizontal, vertical and diagonal runs (CHAIN_APPROX_SIMPLE).",
            ),
            variant(
                "tc89_l1",
                "Teh-Chin L1",
                "Teh-Chin dominant points (CHAIN_APPROX_TC89_L1).",
            ),
            variant(
                "tc89_kcos",
                "Teh-Chin k-cos",
                "Teh-Chin dominant points (CHAIN_APPROX_TC89_KCOS).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        LINE_METRIC,
        "Line Fit Metric",
        "The distance a fitted line minimises; all but L2 are robust to outliers.",
        vec![
            variant("l2", "L2", "Least squares (DIST_L2)."),
            variant("l1", "L1", "Sum of distances (DIST_L1)."),
            variant("l12", "L1-L2", "DIST_L12."),
            variant("fair", "Fair", "DIST_FAIR."),
            variant("welsch", "Welsch", "DIST_WELSCH."),
            variant("huber", "Huber", "DIST_HUBER."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        SHAPE_METRIC,
        "Shape Match Method",
        "How Match Shapes compares Hu moments (OpenCV ShapeMatchModes).",
        vec![
            variant("i1", "I1", "Sum of |1/mA − 1/mB| (CONTOURS_MATCH_I1)."),
            variant("i2", "I2", "Sum of |mA − mB| (CONTOURS_MATCH_I2)."),
            variant("i3", "I3", "Largest |mA − mB| / |mA| (CONTOURS_MATCH_I3)."),
        ],
    ));

    r.register_node(
        node(
            "opencv.imgproc.connected_components",
            "Connected Components",
            "Labels the connected regions of a mask (OpenCV \
             `cv::connectedComponentsWithStats`): a gray32s label image (0 background, 1…n in \
             the scan order of each region's first pixel) with the mask's frame and source, \
             and per region its pixel count, the axis-aligned bounds of its pixels and its \
             centroid, in the mask's frame. Blob Analysis measures more.",
        )
        .with_input(
            input("mask", "Mask", core_types::IMAGE).with_description("8-bit, non-zero inside."),
        )
        .with_input(
            input("connectivity", "Connectivity", CONNECTIVITY)
                .with_default(Literal::String("eight".into())),
        )
        .with_output(output("labels", "Labels", core_types::IMAGE))
        .with_output(output("count", "Count", core_types::INT))
        .with_output(output(
            "areas",
            "Pixel Counts",
            Type::list(core_types::INT.into()),
        ))
        .with_output(output("bounds", "Bounds", Type::list(RECTANGLE.into())))
        .with_output(output("centroids", "Centroids", Type::list(POINT.into()))),
        stateless(connected_components),
    );
    r.register_node(
        node(
            "opencv.imgproc.find_contours",
            "Find Contours",
            "The boundaries of the regions of a mask (OpenCV `cv::findContours`) as contours \
             through boundary pixel centres in the mask's frame, with their nesting: a \
             contour's parent is the boundary around it, holes have odd depth. Ordered as \
             OpenCV returns them (deterministic for one OpenCV version).",
        )
        .with_input(
            input("mask", "Mask", core_types::IMAGE).with_description("8-bit, non-zero inside."),
        )
        .with_input(
            input("retrieval", "Retrieval", RETRIEVAL).with_default(Literal::String("tree".into())),
        )
        .with_input(
            input("approximation", "Approximation", APPROXIMATION)
                .with_default(Literal::String("none".into())),
        )
        .with_output(output("contours", "Contours", Type::list(CONTOUR.into())))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(find_contours),
    );
    r.register_node(
        node(
            "opencv.imgproc.approximate_polygon",
            "Approximate Polygon",
            "Fewer vertices within a distance of the original (Douglas-Peucker, OpenCV \
             `cv::approxPolyDP`), in the polygon's frame.",
        )
        .with_input(polygon_input())
        .with_input(
            input("epsilon", "Accuracy", core_types::FLOAT)
                .with_description("The largest distance from the original, in frame units.")
                .with_default(Literal::Float(1.0))
                .with_range(Some(0.0), None),
        )
        .with_input(input("closed", "Closed", core_types::BOOL).with_default(Literal::Bool(true)))
        .with_output(output("polygon", "Polygon", POLYGON)),
        stateless(approximate_polygon),
    );
    r.register_node(
        node(
            "opencv.imgproc.convex_hull",
            "Convex Hull",
            "The convex hull of the vertices (OpenCV `cv::convexHull`), in the polygon's frame.",
        )
        .with_input(polygon_input())
        .with_output(output("hull", "Hull", POLYGON)),
        stateless(convex_hull),
    );
    r.register_node(
        node(
            "opencv.imgproc.min_area_rectangle",
            "Minimum Area Rectangle",
            "The smallest rotated rectangle around the vertices (OpenCV `cv::minAreaRect`); \
             its width is the longer side, angle in (−90°, 90°].",
        )
        .with_input(polygon_input())
        .with_output(output("rectangle", "Rectangle", ROTATED_RECTANGLE)),
        stateless(min_area_rectangle),
    );
    r.register_node(
        node(
            "opencv.imgproc.min_enclosing_circle",
            "Minimum Enclosing Circle",
            "The smallest circle around the vertices (OpenCV `cv::minEnclosingCircle`).",
        )
        .with_input(polygon_input())
        .with_output(output("circle", "Circle", CIRCLE)),
        stateless(min_enclosing_circle),
    );
    r.register_node(
        node(
            "opencv.imgproc.fit_ellipse",
            "Fit Ellipse",
            "The ellipse fitting the vertices best in the least-squares sense (OpenCV \
             `cv::fitEllipse`, at least 5 points), as the rotated rectangle around it: width \
             and height are the full major and minor axes. Fails with `invalid-geometry` when \
             no ellipse fits.",
        )
        .with_input(polygon_input())
        .with_output(output("ellipse", "Ellipse Bounds", ROTATED_RECTANGLE)),
        stateless(fit_ellipse),
    );
    r.register_node(
        node(
            "opencv.imgproc.fit_line",
            "Fit Line",
            "The line fitting the vertices (OpenCV `cv::fitLine`), through a point of it with a \
             unit direction whose x is not negative.",
        )
        .with_input(polygon_input())
        .with_input(
            input("metric", "Metric", LINE_METRIC).with_default(Literal::String("l2".into())),
        )
        .with_output(output("line", "Line", LINE)),
        stateless(fit_line),
    );
    r.register_node(
        node(
            "opencv.imgproc.contour_moments",
            "Contour Moments",
            "Moments of the area inside a polygon (OpenCV `cv::moments`, Green's theorem): its \
             area, centroid (none for zero area), second central moments and the seven Hu \
             invariants (`cv::HuMoments`), in frame units.",
        )
        .with_input(polygon_input())
        .with_output(output("area", "Area", PIXEL_AREA))
        .with_output(output("centroid", "Centroid", Type::optional(POINT.into())))
        .with_output(output("mu20", "μ20", core_types::FLOAT))
        .with_output(output("mu11", "μ11", core_types::FLOAT))
        .with_output(output("mu02", "μ02", core_types::FLOAT))
        .with_output(output(
            "hu",
            "Hu Moments",
            Type::list(core_types::FLOAT.into()),
        )),
        stateless(contour_moments),
    );
    r.register_node(
        node(
            "opencv.imgproc.match_shapes",
            "Match Shapes",
            "How different two shapes are by their Hu moments (OpenCV `cv::matchShapes`): 0 \
             for the same shape at any position, scale or rotation. Polygons of different \
             frames may be compared.",
        )
        .with_input(input("a", "A", POLYGON))
        .with_input(input("b", "B", POLYGON))
        .with_input(
            input("method", "Method", SHAPE_METRIC).with_default(Literal::String("i1".into())),
        )
        .with_output(output("distance", "Distance", core_types::FLOAT)),
        stateless(match_shapes),
    );
    r.register_node(
        node(
            "opencv.imgproc.point_in_polygon",
            "Point in Polygon",
            "Whether a point is inside a polygon or on its edge, and its signed distance to the \
             edge: positive inside, negative outside (OpenCV `cv::pointPolygonTest`). The point \
             must be in the polygon's frame (`frame-mismatch`).",
        )
        .with_input(polygon_input())
        .with_input(input("point", "Point", POINT))
        .with_output(output("inside", "Inside", core_types::BOOL))
        .with_output(output("distance", "Distance", core_types::FLOAT)),
        stateless(point_in_polygon),
    );
    r.register_node(
        node(
            "opencv.imgproc.contour_area",
            "Contour Area",
            "The area inside a polygon (OpenCV `cv::contourArea`, not oriented); 0 below three \
             vertices. Not a pixel count: see Blob Analysis.",
        )
        .with_input(polygon_input())
        .with_output(output("area", "Area", PIXEL_AREA)),
        stateless(contour_area),
    );
    r.register_node(
        node(
            "opencv.imgproc.arc_length",
            "Arc Length",
            "The length of a polygon's edges (OpenCV `cv::arcLength`), closed or open.",
        )
        .with_input(polygon_input())
        .with_input(input("closed", "Closed", core_types::BOOL).with_default(Literal::Bool(true)))
        .with_output(output("length", "Length", PIXEL_LENGTH)),
        stateless(arc_length),
    );
}

/// The outline of the pixel cells of a contour whose walk through pixel
/// centres visits a pixel twice (a pixel, two, a line one pixel wide, a
/// spike): the same rule as `std.segment.blobs` (ov-std's `cell_outline`;
/// extensions share no code). `None` when the walk is simple.
fn cell_outline(pixels: &[(i64, i64)]) -> Option<Vec<(f64, f64)>> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut cells: BTreeSet<(i64, i64)> = pixels.iter().copied().collect();
    // A walk that visits no pixel twice is a simple polygon through
    // centres: it is the outline. One that returns to a pixel goes out and
    // back somewhere (a line one pixel wide, a spike, a bridge).
    if cells.is_empty() || (cells.len() == pixels.len() && pixels.len() >= 3) {
        return None;
    }
    // The component's cells: the walk's, and those whose centre lies
    // inside it (even-odd: a stretch walked out and back is crossed twice
    // and encloses nothing). Pixel coordinates stand for centres; no
    // inner centre lies on the walk, whose steps join 8-neighbours.
    let (x0, x1) = (
        cells.iter().map(|c| c.0).min()?,
        cells.iter().map(|c| c.0).max()?,
    );
    let (y0, y1) = (
        cells.iter().map(|c| c.1).min()?,
        cells.iter().map(|c| c.1).max()?,
    );
    for y in y0 + 1..y1 {
        for x in x0 + 1..x1 {
            if cells.contains(&(x, y)) {
                continue;
            }
            let mut inside = false;
            for i in 0..pixels.len() {
                let (a, b) = (pixels[i], pixels[(i + 1) % pixels.len()]);
                if (a.1 > y) != (b.1 > y) {
                    // Where the step crosses the row, compared without
                    // division: x < a.x + (y − a.y)(b.x − a.x)/(b.y − a.y).
                    let (dy, t) = (b.1 - a.1, (y - a.1) * (b.0 - a.0));
                    let left = if dy > 0 {
                        (x - a.0) * dy < t
                    } else {
                        (x - a.0) * dy > t
                    };
                    if left {
                        inside = !inside;
                    }
                }
            }
            if inside {
                cells.insert((x, y));
            }
        }
    }
    // Directed cell sides with no cell across them, the cells on their
    // right on screen (y down): clockwise around each cell.
    let mut out: BTreeMap<(i64, i64), Vec<(i64, i64)>> = BTreeMap::new();
    for &(x, y) in &cells {
        let sides = [
            ((x, y - 1), (x, y), (x + 1, y)),
            ((x + 1, y), (x + 1, y), (x + 1, y + 1)),
            ((x, y + 1), (x + 1, y + 1), (x, y + 1)),
            ((x - 1, y), (x, y + 1), (x, y)),
        ];
        for (across, from, to) in sides {
            if !cells.contains(&across) {
                out.entry(from).or_default().push(to);
            }
        }
    }
    // From the top side of the first cell in scan order (always outer),
    // follow the sides; where two cells meet at a corner only, turn left:
    // the walk goes round both, through that corner twice.
    let &(sx, sy) = cells.iter().min_by_key(|&&(x, y)| (y, x))?;
    let start = ((sx, sy), (sx + 1, sy));
    let mut used: BTreeSet<((i64, i64), (i64, i64))> = BTreeSet::new();
    let mut corners = vec![start.0];
    let (mut from, mut to) = start;
    let limit = 4 * cells.len() + 4;
    for _ in 0..limit {
        used.insert((from, to));
        let heading = (to.0 - from.0, to.1 - from.1);
        let next = out.get(&to).and_then(|ends| {
            ends.iter()
                .filter(|&&e| !used.contains(&(to, e)) || (to, e) == start)
                .min_by_key(|&&e| {
                    let d = (e.0 - to.0, e.1 - to.1);
                    heading.0 * d.1 - heading.1 * d.0
                })
                .copied()
        })?;
        if (to, next) == start {
            break;
        }
        corners.push(to);
        (from, to) = (to, next);
    }
    // Straight runs become one side.
    let n = corners.len();
    let kept: Vec<(f64, f64)> = (0..n)
        .filter(|&i| {
            let (p, c, q) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            (c.0 - p.0) * (q.1 - c.1) - (c.1 - p.1) * (q.0 - c.0) != 0
        })
        .map(|i| (corners[i].0 as f64, corners[i].1 as f64))
        .collect();
    (kept.len() >= 3).then_some(kept)
}
