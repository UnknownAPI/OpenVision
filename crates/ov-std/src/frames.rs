//! Coordinate frames and the similarity transforms between them.
//!
//! A `std.transform2d` maps coordinates expressed in its `from` frame to
//! coordinates expressed in its `to` frame:
//!
//! ```text
//! p_to = scale · R(angle) · p_from + (x, y)
//! ```
//!
//! Read the other way round, it is the pose of frame `from` in frame `to`:
//! the origin of `from` lies at (x, y) in `to`, its x axis points at `angle`
//! (counter-clockwise from the x axis of `to`) and one unit of `from` is
//! `scale` units of `to`. A `std.frame_tree` lists child→parent transforms
//! and resolves the transform between any two of its frames.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

use ov_core::{
    ExecContext, FieldDefinition, FieldId, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Type, TypeDefinition, TypeId,
    Value, core_types, stateless,
};

use crate::geometry::{
    CIRCLE, Frames, LINE, P, POINT, POLYGON, RECTANGLE, ROTATED_RECTANGLE, SEGMENT, VECTOR, as_p,
    check_frame_name, circle_value, frame_mismatch, frame_of, line_value, number, part, point,
    polygon_value, xy,
};
use crate::quantities::{ANGLE, degrees_value};

pub const TRANSFORM: TypeId = TypeId::from_static("std.transform2d");
pub const FRAME_TREE: TypeId = TypeId::from_static("std.frame_tree");

const CATEGORY: &str = "Frames";

/// Tolerance for treating a composed transform from a frame to itself as
/// the identity.
const IDENTITY_TOLERANCE: f64 = 1e-9;

// ------------------------------------------------------------------ types

fn field(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn degrees_literal(value: f64) -> Literal {
    Literal::Map(
        [
            ("value".to_owned(), Literal::Float(value)),
            ("unit".to_owned(), Literal::String("deg".into())),
        ]
        .into(),
    )
}

fn types() -> Vec<TypeDefinition> {
    vec![
        TypeDefinition::structure(
            TRANSFORM,
            "Transform",
            "A similarity transform that maps coordinates expressed in frame `from` to \
             coordinates expressed in frame `to`: p_to = scale · R(angle) · p_from + (x, y). \
             Equivalently, the pose of `from` in `to`: its origin is at (x, y), its x axis \
             at `angle` counter-clockwise, and one unit of `from` is `scale` units of `to`.",
            vec![
                field(
                    "from",
                    "From",
                    core_types::STRING,
                    "The frame of the coordinates the transform takes.",
                ),
                field(
                    "to",
                    "To",
                    core_types::STRING,
                    "The frame of the coordinates the transform gives.",
                ),
                field(
                    "x",
                    "X",
                    core_types::FLOAT,
                    "The x coordinate, in `to`, of the origin of `from`.",
                )
                .with_default(Literal::Float(0.0)),
                field(
                    "y",
                    "Y",
                    core_types::FLOAT,
                    "The y coordinate, in `to`, of the origin of `from`.",
                )
                .with_default(Literal::Float(0.0)),
                field(
                    "angle",
                    "Angle",
                    ANGLE,
                    "The angle of the x axis of `from` in `to`, counter-clockwise.",
                )
                .with_default(degrees_literal(0.0)),
                field(
                    "scale",
                    "Scale",
                    core_types::FLOAT,
                    "How many units of `to` one unit of `from` is.",
                )
                .with_default(Literal::Float(1.0)),
            ],
        ),
        TypeDefinition::structure(
            FRAME_TREE,
            "Frame Tree",
            "Coordinate frames related by child→parent transforms. Every frame has at most \
             one parent and there are no cycles, so the transform between any two frames \
             with a common ancestor is defined.",
            vec![field(
                "transforms",
                "Transforms",
                Type::list(TRANSFORM.into()),
                "One transform per child frame, from the child to its parent.",
            )],
        ),
    ]
}

// ------------------------------------------------------------ transforms

/// A transform as numbers. `theta` in radians.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tf {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) theta: f64,
    pub(crate) scale: f64,
}

/// The angle in (−π, π].
fn normalized(theta: f64) -> f64 {
    let t = theta.rem_euclid(TAU);
    if t > PI { t - TAU } else { t }
}

impl Tf {
    pub(crate) fn identity(frame: &str) -> Self {
        Tf {
            from: frame.into(),
            to: frame.into(),
            x: 0.0,
            y: 0.0,
            theta: 0.0,
            scale: 1.0,
        }
    }

    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let s = value.as_struct().ok_or("not a transform")?;
        let text = |name: &str| match s.field(name) {
            Some(Value::String(v)) => Ok(v.to_string()),
            _ => Err(format!("there is no `{name}` frame")),
        };
        let theta = match s.field("angle") {
            Some(Value::Quantity(angle)) => angle.base_value(),
            _ => return Err("there is no angle".into()),
        };
        Ok(Tf {
            from: text("from")?,
            to: text("to")?,
            x: number(value, "x")?,
            y: number(value, "y")?,
            theta,
            scale: number(value, "scale")?,
        })
    }

    pub(crate) fn input(ctx: &ExecContext<'_>, port: &str) -> Result<Self, NodeError> {
        Tf::read(ctx.input_value(port)?).map_err(NodeError::internal)
    }

    pub(crate) fn value(&self) -> Result<Value, NodeError> {
        for v in [self.x, self.y, self.theta, self.scale] {
            if !v.is_finite() {
                return Err(NodeError::processing("the transform is not finite")
                    .with_code("invalid-transform"));
            }
        }
        Ok(Value::structure(
            TRANSFORM,
            vec![
                (
                    FieldId::from_static("from"),
                    Value::String(self.from.as_str().into()),
                ),
                (
                    FieldId::from_static("to"),
                    Value::String(self.to.as_str().into()),
                ),
                (FieldId::from_static("x"), Value::Float(self.x)),
                (FieldId::from_static("y"), Value::Float(self.y)),
                (
                    FieldId::from_static("angle"),
                    degrees_value(normalized(self.theta)),
                ),
                (FieldId::from_static("scale"), Value::Float(self.scale)),
            ],
        ))
    }

    /// Maps a position.
    pub(crate) fn point(&self, p: P) -> P {
        self.vector(p).add(P {
            x: self.x,
            y: self.y,
        })
    }

    /// Maps a displacement (no translation).
    pub(crate) fn vector(&self, v: P) -> P {
        let (sin, cos) = self.theta.sin_cos();
        P {
            x: self.scale * (v.x * cos - v.y * sin),
            y: self.scale * (v.x * sin + v.y * cos),
        }
    }

    /// `self` followed by `then`. Requires `self.to == then.from`.
    pub(crate) fn then(&self, then: &Tf) -> Result<Tf, NodeError> {
        if self.to != then.from {
            return Err(NodeError::invalid_input(format!(
                "the first transform ends in frame `{}` but the second starts in `{}`",
                self.to, then.from
            ))
            .with_code("frame-mismatch"));
        }
        let t = then.point(P {
            x: self.x,
            y: self.y,
        });
        let mut result = Tf {
            from: self.from.clone(),
            to: then.to.clone(),
            x: t.x,
            y: t.y,
            theta: normalized(self.theta + then.theta),
            scale: self.scale * then.scale,
        };
        if result.from == result.to {
            // A round trip: numerically close to the identity, and the
            // identity by definition.
            let off = result.x.abs().max(result.y.abs())
                + normalized(result.theta).abs()
                + (result.scale - 1.0).abs();
            if off > IDENTITY_TOLERANCE * (1.0 + self.x.abs().max(self.y.abs())) {
                return Err(NodeError::invalid_input(format!(
                    "the transforms lead from frame `{}` back to itself but do not cancel",
                    result.from
                ))
                .with_code("inconsistent-frames"));
            }
            result = Tf::identity(&result.from);
        }
        Ok(result)
    }

    pub(crate) fn inverse(&self) -> Tf {
        let s = 1.0 / self.scale;
        let back = Tf {
            from: self.to.clone(),
            to: self.from.clone(),
            x: 0.0,
            y: 0.0,
            theta: normalized(-self.theta),
            scale: s,
        };
        let t = back.vector(P {
            x: self.x,
            y: self.y,
        });
        Tf {
            x: -t.x,
            y: -t.y,
            ..back
        }
    }
}

fn check_transform(value: &Value) -> Result<(), String> {
    let t = Tf::read(value)?;
    check_frame_name(&t.from)?;
    check_frame_name(&t.to)?;
    for (name, v) in [
        ("x", t.x),
        ("y", t.y),
        ("angle", t.theta),
        ("scale", t.scale),
    ] {
        if !v.is_finite() {
            return Err(format!("{name} is {v}"));
        }
    }
    if t.scale <= 0.0 {
        return Err(format!("the scale is {}; it must be positive", t.scale));
    }
    if t.from == t.to && (t.x != 0.0 || t.y != 0.0 || normalized(t.theta) != 0.0 || t.scale != 1.0)
    {
        return Err(format!(
            "a transform from frame `{}` to itself must be the identity",
            t.from
        ));
    }
    Ok(())
}

// ------------------------------------------------------------ frame trees

/// The child→parent transforms of a frame tree, by child.
pub(crate) struct Tree {
    parents: BTreeMap<String, Tf>,
    frames: BTreeSet<String>,
}

impl Tree {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let list = value
            .as_struct()
            .and_then(|s| s.field("transforms"))
            .and_then(Value::as_list)
            .ok_or("there are no transforms")?;
        let mut parents = BTreeMap::new();
        let mut frames = BTreeSet::new();
        for item in list.items() {
            let t = Tf::read(item)?;
            if t.from == t.to {
                return Err(format!("frame `{}` is its own parent", t.from));
            }
            frames.insert(t.from.clone());
            frames.insert(t.to.clone());
            if let Some(other) = parents.get(&t.from) {
                let other: &Tf = other;
                return Err(format!(
                    "frame `{}` has two parents, `{}` and `{}`",
                    t.from, other.to, t.to
                ));
            }
            parents.insert(t.from.clone(), t);
        }
        let tree = Tree { parents, frames };
        for frame in tree.parents.keys() {
            tree.chain(frame)?;
        }
        Ok(tree)
    }

    /// The frames from `frame` up to its root, with the transform from
    /// `frame` to each of them.
    fn chain(&self, frame: &str) -> Result<Vec<Tf>, String> {
        let mut chain = vec![Tf::identity(frame)];
        let mut seen = BTreeSet::from([frame.to_owned()]);
        let mut current = frame.to_owned();
        while let Some(up) = self.parents.get(&current) {
            if !seen.insert(up.to.clone()) {
                return Err(format!("the frames form a cycle through `{}`", up.to));
            }
            let last = chain.last().cloned().unwrap_or_else(|| Tf::identity(frame));
            chain.push(last.then(up).map_err(|e| e.message)?);
            current = up.to.clone();
        }
        Ok(chain)
    }

    /// The transform from `from` to `to`, through their nearest common
    /// ancestor.
    pub(crate) fn resolve(&self, from: &str, to: &str) -> Result<Tf, NodeError> {
        for frame in [from, to] {
            if !self.frames.contains(frame) {
                let known: Vec<&str> = self.frames.iter().map(String::as_str).collect();
                return Err(NodeError::invalid_input(format!(
                    "the frame tree has no frame `{frame}`; it has {}",
                    if known.is_empty() {
                        "none".to_owned()
                    } else {
                        format!("`{}`", known.join("`, `"))
                    }
                ))
                .with_code("frame-unknown"));
            }
        }
        let up = self.chain(from).map_err(NodeError::internal)?;
        let down = self.chain(to).map_err(NodeError::internal)?;
        for a in &up {
            if let Some(b) = down.iter().find(|b| b.to == a.to) {
                // from → ancestor, then ancestor → to.
                return a.then(&b.inverse());
            }
        }
        Err(NodeError::invalid_input(format!(
            "frames `{from}` and `{to}` have no common ancestor in the frame tree"
        ))
        .with_code("frame-unreachable"))
    }
}

// ---------------------------------------------------------- application

fn geometry_frame(value: &Value) -> Result<&str, NodeError> {
    frame_of(value).ok_or_else(|| NodeError::internal("the geometry names no frame"))
}

fn check_from(t: &Tf, value: &Value) -> Result<(), NodeError> {
    let frame = geometry_frame(value)?;
    if frame != t.from {
        return Err(NodeError::invalid_input(format!(
            "the geometry is in frame `{frame}` but the transform maps from `{}`",
            t.from
        ))
        .with_code("frame-mismatch"));
    }
    Ok(())
}

fn points_of(value: &Value, name: &str) -> Result<Vec<P>, NodeError> {
    part(value, name)?
        .as_list()
        .ok_or_else(|| NodeError::internal(format!("`{name}` is not a list")))?
        .items()
        .iter()
        .map(as_p)
        .collect()
}

/// Applies a transform to a geometric value of a known std type. Fails with
/// `frame-mismatch` when the value is not in the transform's `from` frame.
pub(crate) fn apply(t: &Tf, ty: &TypeId, value: &Value) -> Result<Value, NodeError> {
    check_from(t, value)?;
    let to = t.to.as_str();
    let num = |name: &str| number(value, name).map_err(NodeError::internal);
    if *ty == POINT {
        point(t.point(as_p(value)?), to)
    } else if *ty == VECTOR {
        xy(VECTOR, t.vector(as_p(value)?), to)
    } else if *ty == SEGMENT {
        Ok(Value::structure(
            SEGMENT,
            vec![
                (
                    FieldId::from_static("start"),
                    point(t.point(as_p(part(value, "start")?)?), to)?,
                ),
                (
                    FieldId::from_static("end"),
                    point(t.point(as_p(part(value, "end")?)?), to)?,
                ),
            ],
        ))
    } else if *ty == LINE {
        line_value(
            t.point(as_p(part(value, "origin")?)?),
            t.vector(as_p(part(value, "direction")?)?),
            to,
        )
    } else if *ty == CIRCLE {
        circle_value(
            t.point(as_p(part(value, "center")?)?),
            num("radius")? * t.scale,
            to,
        )
    } else if *ty == ROTATED_RECTANGLE {
        let angle = part(value, "angle")?
            .as_quantity()
            .map(|a| a.base_value())
            .ok_or_else(|| NodeError::internal("the rectangle has no angle"))?;
        rotated_rectangle_value(
            t.point(as_p(part(value, "center")?)?),
            num("width")? * t.scale,
            num("height")? * t.scale,
            angle + t.theta,
            to,
        )
    } else if *ty == POLYGON {
        let vertices: Vec<P> = points_of(value, "vertices")?
            .into_iter()
            .map(|p| t.point(p))
            .collect();
        polygon_value(&vertices, to)
    } else if *ty == crate::regions::REGION {
        crate::regions::Region::read(value)
            .map_err(NodeError::internal)?
            .mapped(t)?
            .value()
    } else {
        Err(NodeError::internal(format!("`{ty}` cannot be transformed")))
    }
}

pub(crate) fn rotated_rectangle_value(
    center: P,
    width: f64,
    height: f64,
    radians: f64,
    frame: &str,
) -> Result<Value, NodeError> {
    Ok(Value::structure(
        ROTATED_RECTANGLE,
        vec![
            (FieldId::from_static("center"), point(center, frame)?),
            (FieldId::from_static("width"), Value::Float(width)),
            (FieldId::from_static("height"), Value::Float(height)),
            (
                FieldId::from_static("angle"),
                degrees_value(normalized(radians)),
            ),
        ],
    ))
}

/// The axis-aligned rectangle as a rotated rectangle at 0°.
fn rectangle_to_rotated(value: &Value) -> Result<Value, NodeError> {
    let frame = geometry_frame(value)?;
    let num = |name: &str| number(value, name).map_err(NodeError::internal);
    rotated_rectangle_value(
        as_p(part(value, "center")?)?,
        num("width")?,
        num("height")?,
        0.0,
        frame,
    )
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

/// The geometric types a transform applies to, with the node id and names.
const APPLICABLE: [(TypeId, &str, &str, &str); 8] = [
    (POINT, "std.transform.apply_point", "point", "Point"),
    (VECTOR, "std.transform.apply_vector", "vector", "Vector"),
    (SEGMENT, "std.transform.apply_segment", "segment", "Segment"),
    (LINE, "std.transform.apply_line", "line", "Line"),
    (CIRCLE, "std.transform.apply_circle", "circle", "Circle"),
    (
        ROTATED_RECTANGLE,
        "std.transform.apply_rotated_rectangle",
        "rectangle",
        "Rotated Rectangle",
    ),
    (POLYGON, "std.transform.apply_polygon", "polygon", "Polygon"),
    (
        crate::regions::REGION,
        "std.transform.apply_region",
        "region",
        "Region",
    ),
];

fn register_nodes(r: &mut Registrar) {
    r.register_node(
        node(
            "std.transform.compose",
            "Compose Transforms",
            "The transform that applies First, then Second: from the `from` frame of First to \
             the `to` frame of Second. Fails with `frame-mismatch` unless First ends in the \
             frame where Second starts.",
        )
        .with_input(input("first", "First", TRANSFORM))
        .with_input(input("second", "Second", TRANSFORM))
        .with_output(output("transform", "Transform", TRANSFORM)),
        stateless(|ctx| {
            let composed = Tf::input(ctx, "first")?.then(&Tf::input(ctx, "second")?)?;
            ctx.set_output("transform", composed.value()?)
        }),
    );
    r.register_node(
        node(
            "std.transform.invert",
            "Invert Transform",
            "The transform in the opposite direction: from `to` back to `from`.",
        )
        .with_input(input("transform", "Transform", TRANSFORM))
        .with_output(output("inverse", "Inverse", TRANSFORM)),
        stateless(|ctx| {
            let inverse = Tf::input(ctx, "transform")?.inverse();
            ctx.set_output("inverse", inverse.value()?)
        }),
    );
    r.register_node(
        node(
            "std.transform.from_points",
            "Transform from Points",
            "The pose of a new frame whose origin is Origin and whose x axis points towards \
             X Axis Point, as the transform from the new frame to the frame of the points \
             (scale 1). Fails when the points coincide.",
        )
        .with_input(input("origin", "Origin", POINT))
        .with_input(input("x_axis", "X Axis Point", POINT))
        .with_input(
            input("frame", "New Frame", core_types::STRING)
                .with_description("The name of the new frame."),
        )
        .with_output(output("transform", "Transform", TRANSFORM)),
        stateless(|ctx| {
            let mut frames = Frames::default();
            let origin = ctx.input_value("origin")?;
            let axis = ctx.input_value("x_axis")?;
            frames.add(origin)?;
            frames.add(axis)?;
            let name = ctx.input::<std::sync::Arc<str>>("frame")?.to_string();
            check_frame_name(&name)
                .map_err(|e| NodeError::invalid_input(e).with_code("invalid-frame-name"))?;
            let (o, a) = (as_p(origin)?, as_p(axis)?);
            let d = a.sub(o);
            if d.norm() == 0.0 {
                return Err(NodeError::invalid_input(
                    "the origin and the x axis point coincide, so they define no direction",
                )
                .with_code("degenerate-transform"));
            }
            let t = Tf {
                from: name,
                to: frames.name().to_string(),
                x: o.x,
                y: o.y,
                theta: d.y.atan2(d.x),
                scale: 1.0,
            };
            if t.from == t.to {
                return Err(frame_mismatch(&t.from, &t.to));
            }
            ctx.set_output("transform", t.value()?)
        }),
    );
    r.register_node(
        node(
            "std.frames.resolve",
            "Resolve Frames",
            "The transform from frame From to frame To through their nearest common ancestor \
             in the tree (the identity when they are the same frame). Fails with \
             `frame-unknown` for a frame the tree does not have and `frame-unreachable` when \
             the two frames have no common ancestor.",
        )
        .with_input(input("tree", "Frame Tree", FRAME_TREE))
        .with_input(input("from", "From", core_types::STRING))
        .with_input(input("to", "To", core_types::STRING))
        .with_output(output("transform", "Transform", TRANSFORM)),
        stateless(|ctx| {
            let tree = Tree::read(ctx.input_value("tree")?).map_err(NodeError::internal)?;
            let from: std::sync::Arc<str> = ctx.input("from")?;
            let to: std::sync::Arc<str> = ctx.input("to")?;
            ctx.set_output("transform", tree.resolve(&from, &to)?.value()?)
        }),
    );
    for (ty, id, port, name) in APPLICABLE {
        let description = format!(
            "The {} mapped by the transform from its `from` frame into its `to` frame. Fails \
             with `frame-mismatch` when the {} is not in the `from` frame.",
            name.to_lowercase(),
            name.to_lowercase()
        );
        let shape = ty.clone();
        r.register_node(
            node(id, &format!("Transform {name}"), &description)
                .with_input(input("transform", "Transform", TRANSFORM))
                .with_input(input(port, name, ty.clone()))
                .with_output(output(port, name, ty)),
            stateless(move |ctx| {
                let t = Tf::input(ctx, "transform")?;
                let result = apply(&t, &shape, ctx.input_value(port)?)?;
                ctx.set_output(port, result)
            }),
        );
    }
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        registrar.register_type(definition.clone());
    }
    registrar.register_invariant(
        TRANSFORM,
        "The frames are valid frame names, the numbers are finite, the scale is positive, and \
         a transform from a frame to itself is the identity.",
        check_transform,
    );
    registrar.register_invariant(
        FRAME_TREE,
        "Every frame has at most one parent and the frames form no cycle.",
        |value| Tree::read(value).map(|_| ()),
    );
    for definition in &definitions {
        registrar.register_struct_nodes(definition, CATEGORY)?;
    }
    registrar.register_conversion(RECTANGLE, ROTATED_RECTANGLE, true, rectangle_to_rotated);
    register_nodes(registrar);
    Ok(())
}

#[cfg(test)]
mod tests {
    use ov_core::{NodeErrorKind, Registry};

    use super::*;
    use crate::StdExtension;
    use crate::test_support::{output as out, run_node};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn value(registry: &Registry, ty: TypeId, json: &str) -> Result<Value, String> {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry
            .value_from_literal(&literal, &ty.into())
            .map_err(|e| e.to_string())
    }

    fn transform(registry: &Registry, json: &str) -> Value {
        value(registry, TRANSFORM, json).unwrap()
    }

    fn xy_of(value: &Value) -> (f64, f64, String) {
        let p = as_p(value).unwrap();
        (p.x, p.y, frame_of(value).unwrap().to_owned())
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn map(t: &Value, p: Value) -> Result<Value, NodeError> {
        run_node(
            "std.transform.apply_point",
            &[("transform", t.clone()), ("point", p)],
        )
        .map(|o| out(&o, "point"))
    }

    fn pt(x: f64, y: f64, frame: &str) -> Value {
        point(P { x, y }, frame).unwrap()
    }

    #[test]
    fn a_transform_maps_from_its_from_frame_into_its_to_frame() {
        let registry = registry();
        // The part's origin is at (10, 5) in the image, its x axis points
        // along the image's y axis.
        let part_in_image = transform(
            &registry,
            r#"{"from": "part", "to": "image", "x": 10, "y": 5,
                "angle": {"value": 90, "unit": "deg"}}"#,
        );
        let (x, y, frame) = xy_of(&map(&part_in_image, pt(1.0, 0.0, "part")).unwrap());
        assert!(close(x, 10.0) && close(y, 6.0), "({x}, {y})");
        assert_eq!(frame, "image");
        // A point of the wrong frame is refused, not silently mapped.
        let error = map(&part_in_image, pt(1.0, 0.0, "image")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        assert!(error.message.contains("maps from `part`"), "{error}");
        // Vectors rotate and scale but do not move.
        let scaled = transform(
            &registry,
            r#"{"from": "mm", "to": "px", "x": 100, "y": 100, "scale": 20}"#,
        );
        let v = run_node(
            "std.transform.apply_vector",
            &[
                ("transform", scaled.clone()),
                ("vector", xy(VECTOR, P { x: 1.0, y: 0.5 }, "mm").unwrap()),
            ],
        )
        .unwrap();
        let (x, y, frame) = xy_of(&out(&v, "vector"));
        assert!(close(x, 20.0) && close(y, 10.0));
        assert_eq!(frame, "px");
        // Lengths scale, angles rotate.
        let circle = circle_value(P { x: 1.0, y: 1.0 }, 2.0, "mm").unwrap();
        let c = run_node(
            "std.transform.apply_circle",
            &[("transform", scaled), ("circle", circle)],
        )
        .unwrap();
        assert!(close(number(&out(&c, "circle"), "radius").unwrap(), 40.0));
        let rotated = rotated_rectangle_value(P { x: 0.0, y: 0.0 }, 4.0, 2.0, 0.5, "part").unwrap();
        let r = run_node(
            "std.transform.apply_rotated_rectangle",
            &[("transform", part_in_image), ("rectangle", rotated)],
        )
        .unwrap();
        let angle = part(&out(&r, "rectangle"), "angle")
            .unwrap()
            .as_quantity()
            .unwrap()
            .base_value();
        assert!(close(angle, 0.5 + std::f64::consts::FRAC_PI_2));
    }

    #[test]
    fn transforms_compose_in_order_and_invert() {
        let registry = registry();
        let a_to_b = transform(
            &registry,
            r#"{"from": "a", "to": "b", "x": 3, "y": -2,
                "angle": {"value": 30, "unit": "deg"}, "scale": 2}"#,
        );
        let b_to_c = transform(
            &registry,
            r#"{"from": "b", "to": "c", "x": -7, "y": 1,
                "angle": {"value": -75, "unit": "deg"}, "scale": 0.25}"#,
        );
        let composed = out(
            &run_node(
                "std.transform.compose",
                &[("first", a_to_b.clone()), ("second", b_to_c.clone())],
            )
            .unwrap(),
            "transform",
        );
        registry.check_invariants(&composed).unwrap();
        let t = Tf::read(&composed).unwrap();
        assert_eq!((t.from.as_str(), t.to.as_str()), ("a", "c"));
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (-4.5, 2.25), (100.0, -30.0)] {
            let step = map(&b_to_c, map(&a_to_b, pt(x, y, "a")).unwrap()).unwrap();
            let direct = map(&composed, pt(x, y, "a")).unwrap();
            let (sx, sy, sf) = xy_of(&step);
            let (dx, dy, df) = xy_of(&direct);
            assert!(close(sx, dx) && close(sy, dy), "({x}, {y})");
            assert_eq!((sf.as_str(), df.as_str()), ("c", "c"));
        }
        // The wrong order is an error, not a different transform.
        let error = run_node(
            "std.transform.compose",
            &[("first", b_to_c), ("second", a_to_b.clone())],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));

        let inverse = out(
            &run_node("std.transform.invert", &[("transform", a_to_b.clone())]).unwrap(),
            "inverse",
        );
        registry.check_invariants(&inverse).unwrap();
        let back = Tf::read(&inverse).unwrap();
        assert_eq!((back.from.as_str(), back.to.as_str()), ("b", "a"));
        assert!(close(back.scale, 0.5));
        let (x, y, frame) =
            xy_of(&map(&inverse, map(&a_to_b, pt(5.0, 7.0, "a")).unwrap()).unwrap());
        assert!(close(x, 5.0) && close(y, 7.0));
        assert_eq!(frame, "a");
        // A round trip is exactly the identity of its frame.
        let round = out(
            &run_node(
                "std.transform.compose",
                &[("first", a_to_b), ("second", inverse)],
            )
            .unwrap(),
            "transform",
        );
        registry.check_invariants(&round).unwrap();
        assert_eq!(Tf::read(&round).unwrap(), Tf::identity("a"));
    }

    #[test]
    fn invalid_transforms_are_rejected_with_reasons() {
        let registry = registry();
        for (json, reason) in [
            (
                r#"{"from": "a", "to": "b", "scale": 0}"#,
                "must be positive",
            ),
            (
                r#"{"from": "a", "to": "b", "scale": -1}"#,
                "must be positive",
            ),
            (
                r#"{"from": "a", "to": "a", "x": 1}"#,
                "must be the identity",
            ),
            (r#"{"from": "", "to": "b"}"#, "not a frame name"),
        ] {
            let error = value(&registry, TRANSFORM, json).unwrap_err();
            assert!(error.contains(reason), "{json}: {error}");
        }
        assert!(value(&registry, TRANSFORM, r#"{"from": "a", "to": "a"}"#).is_ok());
        // Points that define no direction.
        let error = run_node(
            "std.transform.from_points",
            &[
                ("origin", pt(1.0, 1.0, "image")),
                ("x_axis", pt(1.0, 1.0, "image")),
                ("frame", Value::String("part".into())),
            ],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
        assert_eq!(error.code.as_deref(), Some("degenerate-transform"));
        let made = run_node(
            "std.transform.from_points",
            &[
                ("origin", pt(10.0, 10.0, "image")),
                ("x_axis", pt(10.0, 20.0, "image")),
                ("frame", Value::String("part".into())),
            ],
        )
        .unwrap();
        let t = Tf::read(&out(&made, "transform")).unwrap();
        assert_eq!((t.from.as_str(), t.to.as_str()), ("part", "image"));
        assert!(close(t.theta, std::f64::consts::FRAC_PI_2));
    }

    #[test]
    fn frame_trees_are_validated_and_resolve_nested_frames() {
        let registry = registry();
        let tree = |transforms: &str| {
            value(
                &registry,
                FRAME_TREE,
                &format!(r#"{{"transforms": [{transforms}]}}"#),
            )
        };
        let error = tree(r#"{"from": "a", "to": "b"}, {"from": "a", "to": "c"}"#).unwrap_err();
        assert!(error.contains("two parents"), "{error}");
        let error = tree(
            r#"{"from": "a", "to": "b", "x": 1}, {"from": "b", "to": "c"}, {"from": "c", "to": "a"}"#,
        )
        .unwrap_err();
        assert!(error.contains("cycle"), "{error}");

        // world ← table ← part ← hole, and world ← camera.
        let frames = tree(
            r#"{"from": "table", "to": "world", "x": 100, "y": 50,
                "angle": {"value": 90, "unit": "deg"}},
               {"from": "part", "to": "table", "x": 10},
               {"from": "hole", "to": "part", "x": 2, "y": 3},
               {"from": "camera", "to": "world", "x": -20, "scale": 0.5},
               {"from": "other", "to": "elsewhere"}"#,
        )
        .unwrap();
        let resolve = |from: &str, to: &str| {
            run_node(
                "std.frames.resolve",
                &[
                    ("tree", frames.clone()),
                    ("from", Value::String(from.into())),
                    ("to", Value::String(to.into())),
                ],
            )
            .map(|o| out(&o, "transform"))
        };
        // Up the tree: the hole's origin is (12, 3) in the table, i.e.
        // (100 − 3, 50 + 12) in the world.
        let hole_in_world = resolve("hole", "world").unwrap();
        let (x, y, frame) = xy_of(&map(&hole_in_world, pt(0.0, 0.0, "hole")).unwrap());
        assert!(close(x, 97.0) && close(y, 62.0), "({x}, {y})");
        assert_eq!(frame, "world");
        // Across branches: hole → camera agrees with hole → world → camera.
        let hole_in_camera = resolve("hole", "camera").unwrap();
        let world_in_camera = resolve("world", "camera").unwrap();
        let p = pt(1.5, -2.0, "hole");
        let direct = xy_of(&map(&hole_in_camera, p.clone()).unwrap());
        let stepwise = xy_of(&map(&world_in_camera, map(&hole_in_world, p).unwrap()).unwrap());
        assert!(close(direct.0, stepwise.0) && close(direct.1, stepwise.1));
        assert_eq!(direct.2, "camera");
        // Down the tree is the inverse of up.
        let world_in_hole = resolve("world", "hole").unwrap();
        let (x, y, _) = xy_of(&map(&world_in_hole, pt(97.0, 62.0, "world")).unwrap());
        assert!(close(x, 0.0) && close(y, 0.0));
        assert_eq!(
            Tf::read(&resolve("part", "part").unwrap()).unwrap(),
            Tf::identity("part")
        );
        // Unknown and unreachable frames are structured errors.
        let error = resolve("hole", "nowhere").unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-unknown"));
        assert!(error.message.contains("`camera`"), "{error}");
        let error = resolve("hole", "elsewhere").unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-unreachable"));
    }

    #[test]
    fn an_axis_aligned_rectangle_converts_to_a_rotated_one() {
        let registry = registry();
        let rectangle = value(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 1, "y": 2, "frame": "part"}, "width": 4, "height": 3}"#,
        )
        .unwrap();
        let conversion = registry.conversion(&RECTANGLE, &ROTATED_RECTANGLE).unwrap();
        assert!(conversion.implicit);
        let rotated = conversion.apply(&rectangle).unwrap();
        registry.check_invariants(&rotated).unwrap();
        assert_eq!(frame_of(&rotated), Some("part"));
        assert_eq!(number(&rotated, "width").unwrap(), 4.0);
    }
}
