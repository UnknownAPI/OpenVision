//! Planar geometry: structure types with documented invariants and the
//! foundational operations on them.
//!
//! Coordinates and lengths are plain floats in the units of the coordinate
//! system they are expressed in (pixels for image coordinates). Frames,
//! which will name that system, arrive in a later increment. Angles are
//! `std.angle` quantities, measured counter-clockwise from the x axis in a
//! coordinate system whose y axis points up; in image coordinates, where y
//! points down, the same angle appears clockwise on screen.

use ov_core::{
    ExecContext, FieldDefinition, FieldId, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Type, TypeDefinition, TypeId,
    Value, core_types, stateless,
};

use crate::quantities::{ANGLE, angle_value, input_radians};

pub const POINT: TypeId = TypeId::from_static("std.point2d");
pub const VECTOR: TypeId = TypeId::from_static("std.vector2d");
pub const SEGMENT: TypeId = TypeId::from_static("std.segment2d");
pub const LINE: TypeId = TypeId::from_static("std.line2d");
pub const CIRCLE: TypeId = TypeId::from_static("std.circle");
pub const RECTANGLE: TypeId = TypeId::from_static("std.rectangle");
pub const ROTATED_RECTANGLE: TypeId = TypeId::from_static("std.rotated_rectangle");
pub const POLYGON: TypeId = TypeId::from_static("std.polygon");

const CATEGORY: &str = "Geometry";

/// Lines whose directions are closer to parallel than this (as the sine of
/// the angle between them) have no intersection.
const PARALLEL: f64 = 1e-12;

// ------------------------------------------------------------------ types

fn field(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn float() -> Type {
    core_types::FLOAT.into()
}

fn types() -> Vec<TypeDefinition> {
    vec![
        TypeDefinition::structure(
            POINT,
            "Point",
            "A position in the plane.",
            vec![
                field("x", "X", float(), "The x coordinate."),
                field("y", "Y", float(), "The y coordinate."),
            ],
        ),
        TypeDefinition::structure(
            VECTOR,
            "Vector",
            "A displacement in the plane: a direction and a length.",
            vec![
                field("x", "X", float(), "The x component."),
                field("y", "Y", float(), "The y component."),
            ],
        ),
        TypeDefinition::structure(
            SEGMENT,
            "Segment",
            "The straight piece between two points. The points may coincide.",
            vec![
                field("start", "Start", POINT, "Where the segment begins."),
                field("end", "End", POINT, "Where the segment ends."),
            ],
        ),
        TypeDefinition::structure(
            LINE,
            "Line",
            "An infinite straight line through a point, with a direction.",
            vec![
                field("origin", "Origin", POINT, "A point on the line."),
                field(
                    "direction",
                    "Direction",
                    VECTOR,
                    "The direction of the line; its length does not matter.",
                ),
            ],
        ),
        TypeDefinition::structure(
            CIRCLE,
            "Circle",
            "A circle given by its center and radius.",
            vec![
                field("center", "Center", POINT, "The center."),
                field("radius", "Radius", float(), "The radius."),
            ],
        ),
        TypeDefinition::structure(
            RECTANGLE,
            "Rectangle",
            "A rectangle whose sides are parallel to the axes, given by its center and size.",
            vec![
                field("center", "Center", POINT, "The center."),
                field("width", "Width", float(), "The extent along the x axis."),
                field("height", "Height", float(), "The extent along the y axis."),
            ],
        ),
        TypeDefinition::structure(
            ROTATED_RECTANGLE,
            "Rotated Rectangle",
            "A rectangle given by its center, its size and the angle of its width axis.",
            vec![
                field("center", "Center", POINT, "The center."),
                field(
                    "width",
                    "Width",
                    float(),
                    "The extent along the rotated x axis.",
                ),
                field(
                    "height",
                    "Height",
                    float(),
                    "The extent along the rotated y axis.",
                ),
                field(
                    "angle",
                    "Angle",
                    ANGLE,
                    "The angle from the x axis to the width axis, counter-clockwise.",
                )
                .with_default(Literal::Map(
                    [
                        ("value".to_owned(), Literal::Float(0.0)),
                        ("unit".to_owned(), Literal::String("deg".into())),
                    ]
                    .into(),
                )),
            ],
        ),
        TypeDefinition::structure(
            POLYGON,
            "Polygon",
            "A closed polygon through its vertices in order; the last vertex connects to the \
             first.",
            vec![field(
                "vertices",
                "Vertices",
                Type::list(POINT.into()),
                "The corners, in order.",
            )],
        ),
    ]
}

fn number(value: &Value, part: &str) -> Result<f64, String> {
    match value.as_struct().and_then(|s| s.field(part)) {
        Some(Value::Float(v)) => Ok(*v),
        _ => Err(format!("there is no number `{part}`")),
    }
}

fn finite_parts(value: &Value, parts: &[&str]) -> Result<(), String> {
    for part in parts {
        let v = number(value, part)?;
        if !v.is_finite() {
            return Err(format!("{part} is {v}"));
        }
    }
    Ok(())
}

fn non_negative_parts(value: &Value, parts: &[&str]) -> Result<(), String> {
    finite_parts(value, parts)?;
    for part in parts {
        let v = number(value, part)?;
        if v < 0.0 {
            return Err(format!("{part} is {v}"));
        }
    }
    Ok(())
}

fn register_invariants(registrar: &mut Registrar) {
    registrar.register_invariant(POINT, "The coordinates are finite numbers.", |value| {
        finite_parts(value, &["x", "y"])
    });
    registrar.register_invariant(VECTOR, "The components are finite numbers.", |value| {
        finite_parts(value, &["x", "y"])
    });
    registrar.register_invariant(LINE, "The direction is not the zero vector.", |value| {
        let direction = value
            .as_struct()
            .and_then(|s| s.field("direction"))
            .ok_or("there is no direction")?;
        let (x, y) = (number(direction, "x")?, number(direction, "y")?);
        if x == 0.0 && y == 0.0 {
            Err("the direction is (0, 0)".into())
        } else {
            Ok(())
        }
    });
    registrar.register_invariant(
        CIRCLE,
        "The radius is a finite number and not negative.",
        |value| non_negative_parts(value, &["radius"]),
    );
    for ty in [RECTANGLE, ROTATED_RECTANGLE] {
        registrar.register_invariant(
            ty,
            "Width and height are finite numbers and not negative.",
            |value| non_negative_parts(value, &["width", "height"]),
        );
    }
    registrar.register_invariant(
        ROTATED_RECTANGLE,
        "The angle is a finite number.",
        |value| match value.as_struct().and_then(|s| s.field("angle")) {
            Some(Value::Quantity(angle)) if angle.magnitude().is_finite() => Ok(()),
            Some(Value::Quantity(angle)) => Err(format!("the angle is {angle}")),
            _ => Err("there is no angle".into()),
        },
    );
    registrar.register_invariant(
        POLYGON,
        "There are at least three vertices.",
        |value| match value.as_struct().and_then(|s| s.field("vertices")) {
            Some(Value::List(list)) if list.len() >= 3 => Ok(()),
            Some(Value::List(list)) => Err(format!("there are {} vertices", list.len())),
            _ => Err("there are no vertices".into()),
        },
    );
}

// ---------------------------------------------------------------- values

#[derive(Clone, Copy, Debug, PartialEq)]
struct P {
    x: f64,
    y: f64,
}

impl P {
    fn sub(self, other: P) -> P {
        P {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }
    fn add(self, other: P) -> P {
        P {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }
    fn scale(self, factor: f64) -> P {
        P {
            x: self.x * factor,
            y: self.y * factor,
        }
    }
    fn dot(self, other: P) -> f64 {
        self.x * other.x + self.y * other.y
    }
    fn cross(self, other: P) -> f64 {
        self.x * other.y - self.y * other.x
    }
    fn norm(self) -> f64 {
        self.x.hypot(self.y)
    }
}

fn bad(what: &str) -> NodeError {
    NodeError::internal(format!("the input is not a {what}"))
}

fn as_p(value: &Value) -> Result<P, NodeError> {
    Ok(P {
        x: number(value, "x").map_err(|_| bad("point or vector"))?,
        y: number(value, "y").map_err(|_| bad("point or vector"))?,
    })
}

fn part<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("the input has no `{name}`")))
}

fn input_p(ctx: &ExecContext<'_>, port: &str) -> Result<P, NodeError> {
    as_p(ctx.input_value(port)?)
}

/// A line as an origin and a unit direction.
fn input_line(ctx: &ExecContext<'_>, port: &str) -> Result<(P, P), NodeError> {
    let line = ctx.input_value(port)?;
    let origin = as_p(part(line, "origin")?)?;
    let direction = as_p(part(line, "direction")?)?;
    let length = direction.norm();
    if length == 0.0 || !length.is_finite() {
        return Err(NodeError::internal("the line has no direction"));
    }
    Ok((origin, direction.scale(1.0 / length)))
}

fn input_points(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<P>, NodeError> {
    let list = ctx
        .input_value(port)?
        .as_list()
        .ok_or_else(|| bad("list of points"))?;
    list.items().iter().map(as_p).collect()
}

fn finite(v: f64) -> Result<f64, NodeError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(NodeError::processing("the result is not a finite number"))
    }
}

fn xy(ty: TypeId, p: P) -> Result<Value, NodeError> {
    Ok(Value::structure(
        ty,
        vec![
            (FieldId::from_static("x"), Value::Float(finite(p.x)?)),
            (FieldId::from_static("y"), Value::Float(finite(p.y)?)),
        ],
    ))
}

fn point(p: P) -> Result<Value, NodeError> {
    xy(POINT, p)
}

fn line_value(origin: P, direction: P) -> Result<Value, NodeError> {
    Ok(Value::structure(
        LINE,
        vec![
            (FieldId::from_static("origin"), point(origin)?),
            (FieldId::from_static("direction"), xy(VECTOR, direction)?),
        ],
    ))
}

fn circle_value(center: P, radius: f64) -> Result<Value, NodeError> {
    Ok(Value::structure(
        CIRCLE,
        vec![
            (FieldId::from_static("center"), point(center)?),
            (
                FieldId::from_static("radius"),
                Value::Float(finite(radius)?),
            ),
        ],
    ))
}

fn polygon_value(vertices: &[P]) -> Result<Value, NodeError> {
    let points = vertices
        .iter()
        .map(|p| point(*p))
        .collect::<Result<Vec<_>, _>>()?;
    let list = Value::list(POINT.into(), points).map_err(|e| NodeError::internal(e.to_string()))?;
    Ok(Value::structure(
        POLYGON,
        vec![(FieldId::from_static("vertices"), list)],
    ))
}

/// The four corners of a rectangle, counter-clockwise from the corner at
/// (−width/2, −height/2) in the rectangle's own axes.
fn corners(center: P, width: f64, height: f64, radians: f64) -> [P; 4] {
    let (sin, cos) = radians.sin_cos();
    let u = P { x: cos, y: sin }.scale(width / 2.0);
    let v = P { x: -sin, y: cos }.scale(height / 2.0);
    [
        center.sub(u).sub(v),
        center.add(u).sub(v),
        center.add(u).add(v),
        center.sub(u).add(v),
    ]
}

/// Least-squares line through points (total least squares: perpendicular
/// distances). Returns the centroid, the unit direction and the RMS distance.
fn fit_line(points: &[P]) -> Result<(P, P, f64), NodeError> {
    if points.len() < 2 {
        return Err(NodeError::invalid_input(format!(
            "fitting a line needs at least two points, got {}",
            points.len()
        )));
    }
    let n = points.len() as f64;
    let centroid = points
        .iter()
        .fold(P { x: 0.0, y: 0.0 }, |a, p| a.add(*p))
        .scale(1.0 / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in points {
        let d = p.sub(centroid);
        sxx += d.x * d.x;
        sxy += d.x * d.y;
        syy += d.y * d.y;
    }
    if sxx + syy == 0.0 {
        return Err(NodeError::invalid_input(
            "all points coincide, so they determine no line",
        ));
    }
    // The direction of largest spread: the principal axis of the scatter.
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let direction = P {
        x: angle.cos(),
        y: angle.sin(),
    };
    let normal = P {
        x: -direction.y,
        y: direction.x,
    };
    let squared: f64 = points
        .iter()
        .map(|p| p.sub(centroid).dot(normal).powi(2))
        .sum();
    Ok((centroid, direction, (squared / n).sqrt()))
}

/// Algebraic least-squares circle (Kåsa). Returns center, radius and the
/// RMS of the radial distances.
fn fit_circle(points: &[P]) -> Result<(P, f64, f64), NodeError> {
    if points.len() < 3 {
        return Err(NodeError::invalid_input(format!(
            "fitting a circle needs at least three points, got {}",
            points.len()
        )));
    }
    let n = points.len() as f64;
    // Work relative to the centroid for numerical stability.
    let mean = points
        .iter()
        .fold(P { x: 0.0, y: 0.0 }, |a, p| a.add(*p))
        .scale(1.0 / n);
    let (mut suu, mut suv, mut svv, mut suuu, mut svvv, mut suvv, mut svuu) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let d = p.sub(mean);
        suu += d.x * d.x;
        suv += d.x * d.y;
        svv += d.y * d.y;
        suuu += d.x * d.x * d.x;
        svvv += d.y * d.y * d.y;
        suvv += d.x * d.y * d.y;
        svuu += d.y * d.x * d.x;
    }
    let det = suu * svv - suv * suv;
    let scale = (suu + svv).powi(2);
    if scale == 0.0 || det.abs() <= 1e-12 * scale {
        return Err(NodeError::invalid_input(
            "the points are collinear or coincide, so they determine no circle",
        ));
    }
    let (r1, r2) = (0.5 * (suuu + suvv), 0.5 * (svvv + svuu));
    let offset = P {
        x: (r1 * svv - r2 * suv) / det,
        y: (r2 * suu - r1 * suv) / det,
    };
    let center = mean.add(offset);
    let radius = (offset.dot(offset) + (suu + svv) / n).sqrt();
    let squared: f64 = points
        .iter()
        .map(|p| (p.sub(center).norm() - radius).powi(2))
        .sum();
    Ok((center, radius, (squared / n).sqrt()))
}

// ----------------------------------------------------------------- nodes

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

fn register_nodes(r: &mut Registrar) {
    r.register_node(
        node(
            "std.geometry.distance",
            "Point Distance",
            "The distance between two points.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_output(output("distance", "Distance", core_types::FLOAT)),
        stateless(|ctx| {
            let d = input_p(ctx, "b")?.sub(input_p(ctx, "a")?).norm();
            ctx.set_output("distance", finite(d)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.midpoint",
            "Midpoint",
            "The point halfway between A and B.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_output(output("point", "Midpoint", POINT)),
        stateless(|ctx| {
            let m = input_p(ctx, "a")?.add(input_p(ctx, "b")?).scale(0.5);
            ctx.set_output("point", point(m)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.vector_between",
            "Vector Between",
            "The displacement from one point to another.",
        )
        .with_input(input("from", "From", POINT))
        .with_input(input("to", "To", POINT))
        .with_output(output("vector", "Vector", VECTOR)),
        stateless(|ctx| {
            let v = input_p(ctx, "to")?.sub(input_p(ctx, "from")?);
            ctx.set_output("vector", xy(VECTOR, v)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.translate",
            "Translate Point",
            "The point moved by a vector.",
        )
        .with_input(input("point", "Point", POINT))
        .with_input(input("offset", "Offset", VECTOR))
        .with_output(output("point", "Point", POINT)),
        stateless(|ctx| {
            let p = input_p(ctx, "point")?.add(input_p(ctx, "offset")?);
            ctx.set_output("point", point(p)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.rotate",
            "Rotate Point",
            "The point rotated about a center by an angle, counter-clockwise.",
        )
        .with_input(input("point", "Point", POINT))
        .with_input(input("center", "Center", POINT))
        .with_input(input("angle", "Angle", ANGLE))
        .with_output(output("point", "Point", POINT)),
        stateless(|ctx| {
            let (p, c) = (input_p(ctx, "point")?, input_p(ctx, "center")?);
            let (sin, cos) = input_radians(ctx, "angle")?.sin_cos();
            let d = p.sub(c);
            let rotated = P {
                x: d.x * cos - d.y * sin,
                y: d.x * sin + d.y * cos,
            };
            ctx.set_output("point", point(c.add(rotated))?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.segment_properties",
            "Segment Properties",
            "The length of a segment, the angle of its direction from start to end (in \
             (−180°, 180°]) and its midpoint.",
        )
        .with_input(input("segment", "Segment", SEGMENT))
        .with_output(output("length", "Length", core_types::FLOAT))
        .with_output(output("angle", "Angle", ANGLE))
        .with_output(output("midpoint", "Midpoint", POINT)),
        stateless(|ctx| {
            let segment = ctx.input_value("segment")?;
            let start = as_p(part(segment, "start")?)?;
            let end = as_p(part(segment, "end")?)?;
            let d = end.sub(start);
            ctx.set_output("length", finite(d.norm())?)?;
            ctx.set_output("angle", angle_value(d.y.atan2(d.x)))?;
            ctx.set_output("midpoint", point(start.add(end).scale(0.5))?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.line_through",
            "Line Through Points",
            "The line through A towards B. Fails when the points coincide.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_output(output("line", "Line", LINE)),
        stateless(|ctx| {
            let (a, b) = (input_p(ctx, "a")?, input_p(ctx, "b")?);
            if a == b {
                return Err(NodeError::invalid_input(
                    "the points coincide, so they determine no line",
                ));
            }
            ctx.set_output("line", line_value(a, b.sub(a))?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.point_line_distance",
            "Point–Line Distance",
            "The signed distance of a point from a line: positive on the left of its direction \
             (counter-clockwise side), negative on the right.",
        )
        .with_input(input("point", "Point", POINT))
        .with_input(input("line", "Line", LINE))
        .with_output(output("distance", "Distance", core_types::FLOAT)),
        stateless(|ctx| {
            let p = input_p(ctx, "point")?;
            let (origin, direction) = input_line(ctx, "line")?;
            ctx.set_output("distance", finite(direction.cross(p.sub(origin)))?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.project_point",
            "Project Point onto Line",
            "The point of the line closest to the given point.",
        )
        .with_input(input("point", "Point", POINT))
        .with_input(input("line", "Line", LINE))
        .with_output(output("point", "Projection", POINT)),
        stateless(|ctx| {
            let p = input_p(ctx, "point")?;
            let (origin, direction) = input_line(ctx, "line")?;
            let along = p.sub(origin).dot(direction);
            ctx.set_output("point", point(origin.add(direction.scale(along)))?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.intersect_lines",
            "Intersect Lines",
            "The point where two lines cross; none when they are parallel.",
        )
        .with_input(input("a", "A", LINE))
        .with_input(input("b", "B", LINE))
        .with_output(output(
            "point",
            "Intersection",
            Type::optional(POINT.into()),
        )),
        stateless(|ctx| {
            let (pa, da) = input_line(ctx, "a")?;
            let (pb, db) = input_line(ctx, "b")?;
            let denominator = da.cross(db);
            let result = if denominator.abs() < PARALLEL {
                Value::none(POINT.into())
            } else {
                let t = pb.sub(pa).cross(db) / denominator;
                Value::some(point(pa.add(da.scale(t)))?)
            };
            ctx.set_output("point", result)
        }),
    );
    r.register_node(
        node(
            "std.geometry.angle_between_lines",
            "Angle Between Lines",
            "The angle from the direction of A to the direction of B, in [0°, 180°]. For \
             undirected lines, the acute angle is the smaller of it and 180° minus it.",
        )
        .with_input(input("a", "A", LINE))
        .with_input(input("b", "B", LINE))
        .with_output(output("angle", "Angle", ANGLE)),
        stateless(|ctx| {
            let (_, da) = input_line(ctx, "a")?;
            let (_, db) = input_line(ctx, "b")?;
            let angle = da.cross(db).abs().atan2(da.dot(db));
            ctx.set_output("angle", angle_value(angle))
        }),
    );
    r.register_node(
        node(
            "std.geometry.circle_through_points",
            "Circle Through Points",
            "The circle through three points. Fails when they are collinear.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_input(input("c", "C", POINT))
        .with_output(output("circle", "Circle", CIRCLE)),
        stateless(|ctx| {
            let points = [input_p(ctx, "a")?, input_p(ctx, "b")?, input_p(ctx, "c")?];
            let (center, radius, _) = fit_circle(&points)?;
            ctx.set_output("circle", circle_value(center, radius)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.circle_properties",
            "Circle Properties",
            "The diameter, circumference and area of a circle.",
        )
        .with_input(input("circle", "Circle", CIRCLE))
        .with_output(output("diameter", "Diameter", core_types::FLOAT))
        .with_output(output("circumference", "Circumference", core_types::FLOAT))
        .with_output(output("area", "Area", core_types::FLOAT)),
        stateless(|ctx| {
            let radius = number(ctx.input_value("circle")?, "radius").map_err(|_| bad("circle"))?;
            ctx.set_output("diameter", finite(2.0 * radius)?)?;
            ctx.set_output("circumference", finite(std::f64::consts::TAU * radius)?)?;
            ctx.set_output("area", finite(std::f64::consts::PI * radius * radius)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.polygon_properties",
            "Polygon Properties",
            "The area, perimeter and centroid of a polygon. The area is positive whatever the \
             orientation of the vertices. For a polygon without area the centroid is the mean \
             of its vertices.",
        )
        .with_input(input("polygon", "Polygon", POLYGON))
        .with_output(output("area", "Area", core_types::FLOAT))
        .with_output(output("perimeter", "Perimeter", core_types::FLOAT))
        .with_output(output("centroid", "Centroid", POINT)),
        stateless(|ctx| {
            let polygon = ctx.input_value("polygon")?;
            let vertices: Vec<P> = part(polygon, "vertices")?
                .as_list()
                .ok_or_else(|| bad("polygon"))?
                .items()
                .iter()
                .map(as_p)
                .collect::<Result<_, _>>()?;
            let n = vertices.len();
            let (mut twice_area, mut cx, mut cy, mut perimeter) = (0.0, 0.0, 0.0, 0.0);
            for (i, a) in vertices.iter().enumerate() {
                let b = vertices[(i + 1) % n];
                let cross = a.cross(b);
                twice_area += cross;
                cx += (a.x + b.x) * cross;
                cy += (a.y + b.y) * cross;
                perimeter += b.sub(*a).norm();
            }
            let centroid = if twice_area == 0.0 {
                vertices
                    .iter()
                    .fold(P { x: 0.0, y: 0.0 }, |acc, p| acc.add(*p))
                    .scale(1.0 / n as f64)
            } else {
                P {
                    x: cx / (3.0 * twice_area),
                    y: cy / (3.0 * twice_area),
                }
            };
            ctx.set_output("area", finite(twice_area.abs() / 2.0)?)?;
            ctx.set_output("perimeter", finite(perimeter)?)?;
            ctx.set_output("centroid", point(centroid)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.rectangle_corners",
            "Rectangle Corners",
            "The rectangle as a polygon of its four corners, counter-clockwise.",
        )
        .with_input(input("rectangle", "Rectangle", RECTANGLE))
        .with_output(output("polygon", "Polygon", POLYGON)),
        stateless(|ctx| {
            let rectangle = ctx.input_value("rectangle")?;
            let center = as_p(part(rectangle, "center")?)?;
            let (width, height) = (
                number(rectangle, "width").map_err(|_| bad("rectangle"))?,
                number(rectangle, "height").map_err(|_| bad("rectangle"))?,
            );
            ctx.set_output(
                "polygon",
                polygon_value(&corners(center, width, height, 0.0))?,
            )
        }),
    );
    r.register_node(
        node(
            "std.geometry.rotated_rectangle_corners",
            "Rotated Rectangle Corners",
            "The rotated rectangle as a polygon of its four corners, counter-clockwise.",
        )
        .with_input(input("rectangle", "Rectangle", ROTATED_RECTANGLE))
        .with_output(output("polygon", "Polygon", POLYGON)),
        stateless(|ctx| {
            let rectangle = ctx.input_value("rectangle")?;
            let center = as_p(part(rectangle, "center")?)?;
            let (width, height) = (
                number(rectangle, "width").map_err(|_| bad("rectangle"))?,
                number(rectangle, "height").map_err(|_| bad("rectangle"))?,
            );
            let radians = part(rectangle, "angle")?
                .as_quantity()
                .map(|angle| angle.base_value())
                .ok_or_else(|| bad("rotated rectangle"))?;
            ctx.set_output(
                "polygon",
                polygon_value(&corners(center, width, height, radians))?,
            )
        }),
    );
    r.register_node(
        node(
            "std.geometry.fit_line",
            "Fit Line",
            "The line that best fits the points, minimising the squared perpendicular \
             distances, and the root mean square of those distances. Needs at least two \
             distinct points.",
        )
        .with_input(input("points", "Points", Type::list(POINT.into())))
        .with_output(output("line", "Line", LINE))
        .with_output(output("rms", "RMS Distance", core_types::FLOAT)),
        stateless(|ctx| {
            let (origin, direction, rms) = fit_line(&input_points(ctx, "points")?)?;
            ctx.set_output("line", line_value(origin, direction)?)?;
            ctx.set_output("rms", finite(rms)?)
        }),
    );
    r.register_node(
        node(
            "std.geometry.fit_circle",
            "Fit Circle",
            "The circle that best fits the points (algebraic least squares) and the root mean \
             square of the radial distances. Needs at least three points that are not \
             collinear.",
        )
        .with_input(input("points", "Points", Type::list(POINT.into())))
        .with_output(output("circle", "Circle", CIRCLE))
        .with_output(output("rms", "RMS Distance", core_types::FLOAT)),
        stateless(|ctx| {
            let (center, radius, rms) = fit_circle(&input_points(ctx, "points")?)?;
            ctx.set_output("circle", circle_value(center, radius)?)?;
            ctx.set_output("rms", finite(rms)?)
        }),
    );
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        registrar.register_type(definition.clone());
    }
    // Before the generated nodes, so that `<type>.make` checks them.
    register_invariants(registrar);
    for definition in &definitions {
        registrar.register_struct_nodes(definition, CATEGORY)?;
    }
    register_nodes(registrar);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use ov_core::{NodeErrorKind, Registry};

    use super::*;
    use crate::StdExtension;
    use crate::test_support::{output as out, run_node};

    fn pt(x: f64, y: f64) -> Value {
        point(P { x, y }).unwrap()
    }

    fn line(ox: f64, oy: f64, dx: f64, dy: f64) -> Value {
        line_value(P { x: ox, y: oy }, P { x: dx, y: dy }).unwrap()
    }

    fn float_of(value: &Value) -> f64 {
        match value {
            Value::Float(v) => *v,
            other => panic!("not a float: {other}"),
        }
    }

    fn xy_of(value: &Value) -> (f64, f64) {
        let p = as_p(value).unwrap();
        (p.x, p.y)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn literal(json: &str) -> Literal {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn constructors_enforce_the_documented_invariants() {
        let registry = registry();
        let circle = registry.type_def(&CIRCLE).unwrap();
        assert_eq!(
            circle.invariants,
            ["The radius is a finite number and not negative."]
        );
        let ty = |id: TypeId| Type::from(id);
        // Constants.
        let ok = literal(r#"{"center": {"x": 1, "y": 2}, "radius": 3}"#);
        assert!(registry.value_from_literal(&ok, &ty(CIRCLE)).is_ok());
        let negative = literal(r#"{"center": {"x": 1, "y": 2}, "radius": -3}"#);
        let error = registry
            .value_from_literal(&negative, &ty(CIRCLE))
            .unwrap_err();
        assert!(error.to_string().contains("not negative"), "{error}");
        let zero_direction =
            literal(r#"{"origin": {"x": 0, "y": 0}, "direction": {"x": 0, "y": 0}}"#);
        assert!(
            registry
                .value_from_literal(&zero_direction, &ty(LINE))
                .is_err()
        );
        let two = literal(r#"{"vertices": [{"x": 0, "y": 0}, {"x": 1, "y": 0}]}"#);
        assert!(registry.value_from_literal(&two, &ty(POLYGON)).is_err());
        let rotated = literal(
            r#"{"center": {"x": 0, "y": 0}, "width": 4, "height": 2,
                "angle": {"value": 30, "unit": "deg"}}"#,
        );
        assert!(
            registry
                .value_from_literal(&rotated, &ty(ROTATED_RECTANGLE))
                .is_ok()
        );
        // The angle defaults to 0°, but a bare number is not an angle.
        let unrotated = literal(r#"{"center": {"x": 0, "y": 0}, "width": 4, "height": 2}"#);
        assert!(
            registry
                .value_from_literal(&unrotated, &ty(ROTATED_RECTANGLE))
                .is_ok()
        );
        let bare = literal(r#"{"center": {"x": 0, "y": 0}, "width": 4, "height": 2, "angle": 30}"#);
        assert!(
            registry
                .value_from_literal(&bare, &ty(ROTATED_RECTANGLE))
                .is_err()
        );

        // Generated constructors fail with a handled input error.
        let error = run_node(
            "std.circle.make",
            &[("center", pt(0.0, 0.0)), ("radius", Value::Float(-1.0))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
        let error = run_node(
            "std.point2d.make",
            &[("x", Value::Float(f64::NAN)), ("y", Value::Float(0.0))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    }

    #[test]
    fn points_distances_and_transformations() {
        let d = run_node(
            "std.geometry.distance",
            &[("a", pt(0.0, 0.0)), ("b", pt(3.0, 4.0))],
        )
        .unwrap();
        assert_eq!(float_of(&out(&d, "distance")), 5.0);
        let m = run_node(
            "std.geometry.midpoint",
            &[("a", pt(0.0, 0.0)), ("b", pt(3.0, 4.0))],
        )
        .unwrap();
        assert_eq!(xy_of(&out(&m, "point")), (1.5, 2.0));
        let v = run_node(
            "std.geometry.vector_between",
            &[("from", pt(1.0, 1.0)), ("to", pt(3.0, 4.0))],
        )
        .unwrap();
        let v = out(&v, "vector");
        assert_eq!(v.value_type(), Type::from(VECTOR));
        let t = run_node(
            "std.geometry.translate",
            &[("point", pt(1.0, 1.0)), ("offset", v)],
        )
        .unwrap();
        assert_eq!(xy_of(&out(&t, "point")), (3.0, 4.0));
        let r = run_node(
            "std.geometry.rotate",
            &[
                ("point", pt(2.0, 1.0)),
                ("center", pt(1.0, 1.0)),
                ("angle", angle_value(FRAC_PI_2)),
            ],
        )
        .unwrap();
        let (x, y) = xy_of(&out(&r, "point"));
        assert!(close(x, 1.0) && close(y, 2.0), "{x} {y}");
    }

    #[test]
    fn segments_and_lines() {
        let segment = Value::structure(
            SEGMENT,
            vec![
                (FieldId::from_static("start"), pt(1.0, 1.0)),
                (FieldId::from_static("end"), pt(2.0, 2.0)),
            ],
        );
        let s = run_node("std.geometry.segment_properties", &[("segment", segment)]).unwrap();
        assert!(close(float_of(&out(&s, "length")), 2f64.sqrt()));
        let angle = out(&s, "angle");
        assert!(close(angle.as_quantity().unwrap().base_value(), FRAC_PI_4));
        assert_eq!(xy_of(&out(&s, "midpoint")), (1.5, 1.5));

        let error = run_node(
            "std.geometry.line_through",
            &[("a", pt(1.0, 1.0)), ("b", pt(1.0, 1.0))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);

        let x_axis = line(0.0, 0.0, 2.0, 0.0);
        let left = run_node(
            "std.geometry.point_line_distance",
            &[("point", pt(5.0, 3.0)), ("line", x_axis.clone())],
        )
        .unwrap();
        assert_eq!(float_of(&out(&left, "distance")), 3.0);
        let right = run_node(
            "std.geometry.point_line_distance",
            &[("point", pt(5.0, -3.0)), ("line", x_axis.clone())],
        )
        .unwrap();
        assert_eq!(float_of(&out(&right, "distance")), -3.0);
        let projected = run_node(
            "std.geometry.project_point",
            &[("point", pt(5.0, 3.0)), ("line", x_axis.clone())],
        )
        .unwrap();
        assert_eq!(xy_of(&out(&projected, "point")), (5.0, 0.0));

        let diagonal = line(0.0, 1.0, 1.0, 1.0);
        let crossing = run_node(
            "std.geometry.intersect_lines",
            &[("a", x_axis.clone()), ("b", diagonal.clone())],
        )
        .unwrap();
        let crossing = out(&crossing, "point");
        let (x, y) = xy_of(crossing.as_optional().unwrap().value().unwrap());
        assert!(close(x, -1.0) && close(y, 0.0));
        let parallel = run_node(
            "std.geometry.intersect_lines",
            &[("a", x_axis.clone()), ("b", line(0.0, 5.0, -3.0, 0.0))],
        )
        .unwrap();
        assert!(
            out(&parallel, "point")
                .as_optional()
                .unwrap()
                .value()
                .is_none()
        );
        let between = run_node(
            "std.geometry.angle_between_lines",
            &[("a", x_axis), ("b", diagonal)],
        )
        .unwrap();
        let between = out(&between, "angle");
        assert!(close(
            between.as_quantity().unwrap().base_value(),
            FRAC_PI_4
        ));
    }

    #[test]
    fn circles_polygons_and_rectangles() {
        let c = run_node(
            "std.geometry.circle_through_points",
            &[
                ("a", pt(1.0, 0.0)),
                ("b", pt(0.0, 1.0)),
                ("c", pt(-1.0, 0.0)),
            ],
        )
        .unwrap();
        let circle = out(&c, "circle");
        let center = xy_of(part(&circle, "center").unwrap());
        assert!(close(center.0, 0.0) && close(center.1, 0.0));
        assert!(close(number(&circle, "radius").unwrap(), 1.0));
        let collinear = run_node(
            "std.geometry.circle_through_points",
            &[
                ("a", pt(0.0, 0.0)),
                ("b", pt(1.0, 1.0)),
                ("c", pt(2.0, 2.0)),
            ],
        )
        .unwrap_err();
        assert_eq!(collinear.kind, NodeErrorKind::InvalidInput);
        let p = run_node("std.geometry.circle_properties", &[("circle", circle)]).unwrap();
        assert!(close(float_of(&out(&p, "area")), PI));
        assert!(close(float_of(&out(&p, "circumference")), 2.0 * PI));

        let square = polygon_value(&[
            P { x: 0.0, y: 0.0 },
            P { x: 0.0, y: 2.0 },
            P { x: 2.0, y: 2.0 },
            P { x: 2.0, y: 0.0 },
        ])
        .unwrap();
        let p = run_node("std.geometry.polygon_properties", &[("polygon", square)]).unwrap();
        assert_eq!(float_of(&out(&p, "area")), 4.0);
        assert_eq!(float_of(&out(&p, "perimeter")), 8.0);
        assert_eq!(xy_of(&out(&p, "centroid")), (1.0, 1.0));

        let rotated = Value::structure(
            ROTATED_RECTANGLE,
            vec![
                (FieldId::from_static("center"), pt(0.0, 0.0)),
                (FieldId::from_static("width"), Value::Float(2.0)),
                (FieldId::from_static("height"), Value::Float(2.0)),
                (FieldId::from_static("angle"), angle_value(FRAC_PI_4)),
            ],
        );
        let corners = run_node(
            "std.geometry.rotated_rectangle_corners",
            &[("rectangle", rotated)],
        )
        .unwrap();
        let polygon = out(&corners, "polygon");
        let first = part(&polygon, "vertices")
            .unwrap()
            .as_list()
            .unwrap()
            .items()[0]
            .clone();
        let (x, y) = xy_of(&first);
        assert!(close(x, 0.0) && close(y, -(2f64.sqrt())), "{x} {y}");
        // The polygon of a rectangle has the rectangle's area.
        let p = run_node("std.geometry.polygon_properties", &[("polygon", polygon)]).unwrap();
        assert!(close(float_of(&out(&p, "area")), 4.0));
    }

    #[test]
    fn lines_and_circles_are_fitted_to_points() {
        let on_line: Vec<Value> = (0..10)
            .map(|i| {
                let x = f64::from(i);
                // y = 0.5 x + 1, with a small alternating offset.
                pt(x, 0.5 * x + 1.0 + if i % 2 == 0 { 0.01 } else { -0.01 })
            })
            .collect();
        let points = Value::list(POINT.into(), on_line).unwrap();
        let fit = run_node("std.geometry.fit_line", &[("points", points)]).unwrap();
        let line = out(&fit, "line");
        let direction = xy_of(part(&line, "direction").unwrap());
        // The alternating offsets tilt the fit only slightly.
        assert!(
            (direction.1 / direction.0 - 0.5).abs() < 1e-3,
            "{direction:?}"
        );
        let rms = float_of(&out(&fit, "rms"));
        assert!(rms > 0.0 && rms < 0.01, "{rms}");

        let on_circle: Vec<Value> = (0..12)
            .map(|i| {
                let t = f64::from(i) * PI / 6.0;
                pt(3.0 + 2.0 * t.cos(), -1.0 + 2.0 * t.sin())
            })
            .collect();
        let points = Value::list(POINT.into(), on_circle).unwrap();
        let fit = run_node("std.geometry.fit_circle", &[("points", points)]).unwrap();
        let circle = out(&fit, "circle");
        let center = xy_of(part(&circle, "center").unwrap());
        assert!(close(center.0, 3.0) && close(center.1, -1.0), "{center:?}");
        assert!(close(number(&circle, "radius").unwrap(), 2.0));
        assert!(float_of(&out(&fit, "rms")) < 1e-9);

        let single = Value::list(POINT.into(), vec![pt(1.0, 1.0)]).unwrap();
        let error = run_node("std.geometry.fit_line", &[("points", single)]).unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    }
}
