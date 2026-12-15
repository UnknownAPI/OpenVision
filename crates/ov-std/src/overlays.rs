//! Overlays of the standard spatial types: how geometry, regions,
//! transforms and fixtures are drawn over an image, and the handles that
//! edit points, segments, circles, rectangles and polygons.
//!
//! Every coordinate is in the value's own frame; a frontend draws an
//! overlay only over an image of that frame. Handles are identified by
//! stable names (`center`, `corner`, `radius`, `rotate`, `start`, `end`,
//! `v0`, `v1`, …).

use ov_core::{
    FieldId, Gesture, HandleRole, Overlay, OverlayDefinition, Placement, Registrar, Shape, Value,
};

use crate::annotate::map_shape;
use crate::fixtures::{FIXTURE, Fixture};
use crate::frames::{TRANSFORM, Tf};
use crate::geometry::{
    CIRCLE, DEFAULT_FRAME, LINE, P, POINT, POLYGON, RECTANGLE, ROTATED_RECTANGLE, SEGMENT,
    circle_value, corners, frame_of, number, point, polygon_value,
};
use crate::quantities::degrees_value;
use crate::regions::{REGION, Region};

/// The length of drawn frame axes, in units of the frame they are drawn in.
const AXIS_LENGTH: f64 = 25.0;

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| format!("there is no `{name}`"))
}

fn p(value: &Value) -> Result<P, String> {
    Ok(P {
        x: number(value, "x")?,
        y: number(value, "y")?,
    })
}

fn frame(value: &Value) -> String {
    frame_of(value).unwrap_or(DEFAULT_FRAME).to_owned()
}

fn radians(value: &Value) -> Result<f64, String> {
    field(value, "angle")?
        .as_quantity()
        .map(|angle| angle.base_value())
        .ok_or_else(|| "there is no angle".into())
}

/// `value` with some fields replaced; every other field, the frame
/// included, is kept.
fn replaced(value: &Value, changes: &[(&str, Value)]) -> Result<Value, String> {
    let s = value.as_struct().ok_or("not a structure")?;
    let ty = value.value_type().id().cloned().ok_or("not a named type")?;
    let fields = s
        .fields()
        .iter()
        .map(|(id, old)| {
            let new = changes
                .iter()
                .find(|(name, _)| *name == id.as_str())
                .map_or_else(|| old.clone(), |(_, new)| new.clone());
            (id.clone(), new)
        })
        .collect();
    Ok(Value::structure(ty, fields))
}

/// A point value moved to `to`, keeping its frame.
fn moved(point: &Value, to: P) -> Result<Value, String> {
    replaced(
        point,
        &[("x", Value::Float(to.x)), ("y", Value::Float(to.y))],
    )
}

/// Most vertices a polygon drawn by clicking can have.
const MAX_CLICKED_VERTICES: u32 = 10_000;

fn at(points: &[[f64; 2]], i: usize) -> Result<P, String> {
    points
        .get(i)
        .map(|[x, y]| P { x: *x, y: *y })
        .ok_or_else(|| format!("point {i} is missing"))
}

/// A rectangle dragged from one corner to the opposite one, axis-aligned
/// (also for a rotated rectangle, whose angle is then zero).
fn dragged_rectangle(frame: &str, points: &[[f64; 2]], rotated: bool) -> Result<Value, String> {
    let (a, b) = (at(points, 0)?, at(points, 1)?);
    let center = a.add(b).scale(0.5);
    let mut fields = vec![
        (
            FieldId::from_static("center"),
            point(center, frame).map_err(|e| e.message)?,
        ),
        (
            FieldId::from_static("width"),
            Value::Float((b.x - a.x).abs()),
        ),
        (
            FieldId::from_static("height"),
            Value::Float((b.y - a.y).abs()),
        ),
    ];
    if rotated {
        fields.push((FieldId::from_static("angle"), degrees_value(0.0)));
    }
    Ok(Value::structure(
        if rotated {
            ROTATED_RECTANGLE
        } else {
            RECTANGLE
        },
        fields,
    ))
}

fn closed(points: &[P]) -> Shape {
    Shape::Polyline {
        points: points.iter().map(|p| [p.x, p.y]).collect(),
        closed: true,
    }
}

fn axes(t: &Tf) -> Overlay {
    Overlay::new(t.to.clone()).with_shape(Shape::Axes {
        x: t.x,
        y: t.y,
        angle: t.theta,
        length: AXIS_LENGTH,
        name: t.from.clone(),
    })
}

/// An acquisition as values store it: sources fit an `i64`
/// (`SOURCE_MASK`), so a negative one is not a source.
pub(crate) fn source_bits(stored: i64) -> Result<u64, String> {
    u64::try_from(stored).map_err(|_| "the source is negative".to_owned())
}

/// A transform as a placement of its `from` frame in its `to` frame.
pub(crate) fn placement(t: &Tf, source: Option<u64>) -> Placement {
    Placement {
        from: t.from.clone(),
        to: t.to.clone(),
        x: t.x,
        y: t.y,
        angle: t.theta,
        scale: t.scale,
        source,
    }
}

struct Rect {
    center: P,
    width: f64,
    height: f64,
    radians: f64,
}

impl Rect {
    fn read(value: &Value, rotated: bool) -> Result<Rect, String> {
        Ok(Rect {
            center: p(field(value, "center")?)?,
            width: number(value, "width")?,
            height: number(value, "height")?,
            radians: if rotated { radians(value)? } else { 0.0 },
        })
    }

    /// The unit vectors of the rectangle's own axes.
    fn axes(&self) -> (P, P) {
        let (sin, cos) = self.radians.sin_cos();
        (P { x: cos, y: sin }, P { x: -sin, y: cos })
    }

    fn overlay(&self, frame: String, rotated: bool) -> Overlay {
        let (u, v) = self.axes();
        let corner = self
            .center
            .add(u.scale(self.width / 2.0))
            .add(v.scale(self.height / 2.0));
        let mut overlay = Overlay::new(frame)
            .with_shape(closed(&corners(
                self.center,
                self.width,
                self.height,
                self.radians,
            )))
            .with_handle("center", "Centre", self.center.x, self.center.y)
            .with_role(HandleRole::Move)
            .with_handle("corner", "Size", corner.x, corner.y)
            .with_role(HandleRole::Resize);
        if rotated {
            let edge = self.center.add(u.scale(self.width / 2.0));
            // One dimension each, on the middle of an edge: a caliper's
            // search length (width) and search width (height) apart.
            let back = self.center.sub(u.scale(self.width / 2.0));
            let side = self.center.add(v.scale(self.height / 2.0));
            overlay = overlay
                .with_handle("rotate", "Angle and width", edge.x, edge.y)
                .with_role(HandleRole::Rotate)
                .with_handle("width", "Width", back.x, back.y)
                .with_role(HandleRole::Resize)
                .with_handle("height", "Height", side.x, side.y)
                .with_role(HandleRole::Resize);
        }
        overlay
    }

    /// The rectangle with a handle moved to `to`. A corner keeps the
    /// centre and sets the size; `rotate` turns the x axis towards `to`
    /// and sets the width.
    fn moved(&self, value: &Value, handle: &str, to: P) -> Result<Value, String> {
        let (u, v) = self.axes();
        let d = to.sub(self.center);
        match handle {
            "center" => replaced(value, &[("center", moved(field(value, "center")?, to)?)]),
            "corner" => replaced(
                value,
                &[
                    ("width", Value::Float(2.0 * d.dot(u).abs())),
                    ("height", Value::Float(2.0 * d.dot(v).abs())),
                ],
            ),
            "width" => replaced(value, &[("width", Value::Float(2.0 * d.dot(u).abs()))]),
            "height" => replaced(value, &[("height", Value::Float(2.0 * d.dot(v).abs()))]),
            "rotate" if d.norm() > 0.0 => replaced(
                value,
                &[
                    ("width", Value::Float(2.0 * d.norm())),
                    ("angle", degrees_value(d.y.atan2(d.x))),
                ],
            ),
            "rotate" => Err("the angle needs a handle away from the centre".into()),
            other => Err(format!("there is no handle `{other}`")),
        }
    }
}

fn register_geometry(r: &mut Registrar) {
    r.register_overlay(
        OverlayDefinition::new(POINT, |value| {
            let at = p(value)?;
            Ok(Overlay::new(frame(value))
                .with_shape(Shape::Point { x: at.x, y: at.y })
                .with_handle("point", "Point", at.x, at.y)
                .with_role(HandleRole::Move))
        })
        .with_handles(|value, handle, x, y| match handle {
            "point" => moved(value, P { x, y }),
            other => Err(format!("there is no handle `{other}`")),
        })
        .with_mapping(map_shape)
        .with_creation(Gesture::Click, |frame, points| {
            point(at(points, 0)?, frame).map_err(|e| e.message)
        }),
    );
    r.register_overlay(
        OverlayDefinition::new(SEGMENT, |value| {
            let (a, b) = (p(field(value, "start")?)?, p(field(value, "end")?)?);
            Ok(Overlay::new(frame(value))
                .with_shape(Shape::Polyline {
                    points: vec![[a.x, a.y], [b.x, b.y]],
                    closed: false,
                })
                .with_handle("start", "Start", a.x, a.y)
                .with_role(HandleRole::Vertex)
                .with_handle("end", "End", b.x, b.y)
                .with_role(HandleRole::Vertex))
        })
        .with_handles(|value, handle, x, y| match handle {
            "start" | "end" => replaced(
                value,
                &[(handle, moved(field(value, handle)?, P { x, y })?)],
            ),
            other => Err(format!("there is no handle `{other}`")),
        })
        .with_mapping(map_shape)
        .with_creation(Gesture::Drag, |frame, points| {
            Ok(Value::structure(
                SEGMENT,
                vec![
                    (
                        FieldId::from_static("start"),
                        point(at(points, 0)?, frame).map_err(|e| e.message)?,
                    ),
                    (
                        FieldId::from_static("end"),
                        point(at(points, 1)?, frame).map_err(|e| e.message)?,
                    ),
                ],
            ))
        }),
    );
    r.register_overlay(OverlayDefinition::new(LINE, |value| {
        let (o, d) = (p(field(value, "origin")?)?, p(field(value, "direction")?)?);
        Ok(Overlay::new(frame(value))
            .with_shape(Shape::Line {
                x: o.x,
                y: o.y,
                dx: d.x,
                dy: d.y,
            })
            .with_shape(Shape::Point { x: o.x, y: o.y }))
    }));
    r.register_overlay(
        OverlayDefinition::new(CIRCLE, |value| {
            let c = p(field(value, "center")?)?;
            let radius = number(value, "radius")?;
            Ok(Overlay::new(frame(value))
                .with_shape(Shape::Circle {
                    x: c.x,
                    y: c.y,
                    radius,
                })
                .with_handle("center", "Centre", c.x, c.y)
                .with_role(HandleRole::Move)
                .with_handle("radius", "Radius", c.x + radius, c.y)
                .with_role(HandleRole::Resize))
        })
        .with_handles(|value, handle, x, y| {
            let to = P { x, y };
            match handle {
                "center" => replaced(value, &[("center", moved(field(value, "center")?, to)?)]),
                "radius" => {
                    let c = p(field(value, "center")?)?;
                    replaced(value, &[("radius", Value::Float(to.sub(c).norm()))])
                }
                other => Err(format!("there is no handle `{other}`")),
            }
        })
        // Dragged from the centre out to the circle.
        .with_mapping(map_shape)
        .with_creation(Gesture::Drag, |frame, points| {
            let (c, edge) = (at(points, 0)?, at(points, 1)?);
            circle_value(c, edge.sub(c).norm(), frame).map_err(|e| e.message)
        }),
    );
    r.register_overlay(
        OverlayDefinition::new(RECTANGLE, |value| {
            Ok(Rect::read(value, false)?.overlay(frame(value), false))
        })
        .with_handles(|value, handle, x, y| match handle {
            "rotate" => Err("an axis-aligned rectangle has no angle".into()),
            _ => Rect::read(value, false)?.moved(value, handle, P { x, y }),
        })
        .with_mapping(map_shape)
        .with_creation(Gesture::Drag, |frame, points| {
            dragged_rectangle(frame, points, false)
        }),
    );
    r.register_overlay(
        OverlayDefinition::new(ROTATED_RECTANGLE, |value| {
            Ok(Rect::read(value, true)?.overlay(frame(value), true))
        })
        .with_handles(|value, handle, x, y| {
            Rect::read(value, true)?.moved(value, handle, P { x, y })
        })
        .with_mapping(map_shape)
        .with_creation(Gesture::Drag, |frame, points| {
            dragged_rectangle(frame, points, true)
        }),
    );
    r.register_overlay(
        OverlayDefinition::new(POLYGON, |value| {
            let vertices = vertices(value)?;
            let mut overlay = Overlay::new(frame(value)).with_shape(closed(&vertices));
            for (i, v) in vertices.iter().enumerate() {
                overlay = overlay
                    .with_handle(&format!("v{i}"), &format!("Vertex {i}"), v.x, v.y)
                    .with_role(HandleRole::Vertex);
            }
            // Dragging the middle of an edge inserts a vertex there.
            for (i, v) in vertices.iter().enumerate() {
                let next = vertices[(i + 1) % vertices.len()];
                overlay = overlay
                    .with_handle(
                        &format!("e{i}"),
                        &format!("New vertex after {i}"),
                        (v.x + next.x) / 2.0,
                        (v.y + next.y) / 2.0,
                    )
                    .with_role(HandleRole::Insert);
            }
            Ok(overlay)
        })
        .with_handles(|value, handle, x, y| {
            let list = field(value, "vertices")?.as_list().ok_or("no vertices")?;
            let index = |prefix: char| -> Option<usize> {
                handle
                    .strip_prefix(prefix)
                    .and_then(|i| i.parse().ok())
                    .filter(|i| *i < list.len())
            };
            let to = P { x, y };
            let items = if let Some(index) = index('v') {
                list.items()
                    .iter()
                    .enumerate()
                    .map(|(i, item)| match i == index {
                        true => moved(item, to),
                        false => Ok(item.clone()),
                    })
                    .collect::<Result<Vec<_>, _>>()?
            } else if let Some(after) = index('e') {
                let mut items = list.items().to_vec();
                let inserted = moved(&items[after], to)?;
                items.insert(after + 1, inserted);
                items
            } else {
                return Err(format!("there is no handle `{handle}`"));
            };
            let list = Value::list(POINT.into(), items).map_err(|e| e.to_string())?;
            replaced(value, &[("vertices", list)])
        })
        .with_removal(crate::annotate::remove_vertex)
        .with_mapping(map_shape)
        // One click per vertex, in order.
        .with_creation(
            Gesture::Clicks {
                min: 3,
                max: MAX_CLICKED_VERTICES,
            },
            |frame, points| {
                let vertices = (0..points.len())
                    .map(|i| at(points, i))
                    .collect::<Result<Vec<_>, _>>()?;
                polygon_value(&vertices, frame).map_err(|e| e.message)
            },
        ),
    );
}

fn vertices(value: &Value) -> Result<Vec<P>, String> {
    let list = field(value, "vertices")?.as_list().ok_or("no vertices")?;
    if list.packed().is_some() {
        return crate::geometry::list_xy(list).map_err(|e| e.to_string());
    }
    list.items().iter().map(p).collect()
}

fn register_spatial(r: &mut Registrar) {
    r.register_overlay(
        OverlayDefinition::new(REGION, |value| {
            let region = Region::read(value)?;
            let mut overlay = Overlay::new(region.frame.clone());
            for contour in &region.contours {
                overlay = overlay.with_shape(closed(contour));
            }
            Ok(overlay)
        })
        .with_mapping(map_shape),
    );
    r.register_overlay(
        OverlayDefinition::new(TRANSFORM, |value| {
            let t = Tf::read(value)?;
            let (sin, cos) = t.theta.sin_cos();
            let (x, y) = (t.x + AXIS_LENGTH * cos, t.y + AXIS_LENGTH * sin);
            Ok(axes(&t)
                .with_handle("origin", "Origin", t.x, t.y)
                .with_role(HandleRole::Move)
                .with_handle("axis", "X axis", x, y)
                .with_role(HandleRole::Rotate))
        })
        .with_handles(|value, handle, x, y| {
            let mut t = Tf::read(value)?;
            match handle {
                "origin" => (t.x, t.y) = (x, y),
                "axis" if (x, y) != (t.x, t.y) => t.theta = (y - t.y).atan2(x - t.x),
                "axis" => return Err("the axis needs a handle away from the origin".into()),
                other => return Err(format!("there is no handle `{other}`")),
            }
            t.value().map_err(|e| e.message)
        })
        .with_mapping(map_shape)
        // From the origin along the x axis: the pose of an object.
        .with_creation(Gesture::Drag, |frame, points| {
            let (origin, along) = (at(points, 0)?, at(points, 1)?);
            let d = along.sub(origin);
            if d.norm() == 0.0 {
                return Err("a pose needs a direction".into());
            }
            Tf {
                from: if frame == "object" { "part" } else { "object" }.into(),
                to: frame.into(),
                x: origin.x,
                y: origin.y,
                theta: d.y.atan2(d.x),
                scale: 1.0,
            }
            .value()
            .map_err(|e| e.message)
        })
        .with_placement(|value| Ok(placement(&Tf::read(value)?, None))),
    );
    r.register_overlay(
        OverlayDefinition::new(FIXTURE, |value| Ok(axes(&Fixture::read(value)?.pose)))
            .with_placement(|value| {
                let fixture = Fixture::read(value)?;
                let source = fixture.source.map(source_bits).transpose()?;
                Ok(placement(&fixture.pose, source))
            }),
    );
}

pub fn register(registrar: &mut Registrar) {
    register_geometry(registrar);
    register_spatial(registrar);
}

/// The type ids with an overlay, for the catalog test.
#[cfg(test)]
const DRAWN: [ov_core::TypeId; 10] = [
    POINT,
    SEGMENT,
    LINE,
    CIRCLE,
    RECTANGLE,
    ROTATED_RECTANGLE,
    POLYGON,
    REGION,
    TRANSFORM,
    FIXTURE,
];

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use ov_core::{Literal, OverlaySupport, Registry, Type, TypeId};

    use super::*;
    use crate::StdExtension;

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn value(registry: &Registry, ty: TypeId, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry
            .value_from_literal(&literal, &Type::from(ty))
            .unwrap()
    }

    fn handle(overlay: &Overlay, id: &str) -> (f64, f64) {
        let h = overlay.handles.iter().find(|h| h.id == id).unwrap();
        (h.x, h.y)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn spatial_types_are_drawn_in_their_frame() {
        let registry = registry();
        for ty in DRAWN {
            assert_ne!(
                registry.type_def(&ty).unwrap().overlay,
                OverlaySupport::None,
                "{ty}"
            );
        }
        let circle = value(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 10, "y": 20, "frame": "part"}, "radius": 5}"#,
        );
        let overlay = &registry.overlays_of(&circle).unwrap()[0];
        assert_eq!(overlay.frame, "part");
        assert_eq!(
            overlay.shapes,
            [Shape::Circle {
                x: 10.0,
                y: 20.0,
                radius: 5.0
            }]
        );
        assert_eq!(handle(overlay, "radius"), (15.0, 20.0));
        // A rotated rectangle's outline follows its angle.
        let rect = value(
            &registry,
            ROTATED_RECTANGLE,
            r#"{"center": {"x": 0, "y": 0}, "width": 4, "height": 2, "angle": {"value": 90, "unit": "deg"}}"#,
        );
        let overlay = &registry.overlays_of(&rect).unwrap()[0];
        let Shape::Polyline { points, closed } = &overlay.shapes[0] else {
            panic!()
        };
        assert!(closed);
        assert!(
            close(points[0][0], 1.0) && close(points[0][1], -2.0),
            "{points:?}"
        );
        let (x, y) = handle(overlay, "rotate");
        assert!(close(x, 0.0) && close(y, 2.0));
        // A fixture is drawn as the axes of the part frame in the image.
        let fixture = value(
            &registry,
            FIXTURE,
            r#"{"pose": {"from": "part", "to": "image", "x": 30, "y": 40, "angle": {"value": 0, "unit": "deg"}}}"#,
        );
        let overlay = &registry.overlays_of(&fixture).unwrap()[0];
        assert_eq!(overlay.frame, "image");
        assert!(
            matches!(&overlay.shapes[0], Shape::Axes { x, y, name, .. } if *x == 30.0 && *y == 40.0 && name == "part")
        );
        assert!(overlay.handles.is_empty());
        // A fixture and a transform are placements: a static fixture fits
        // every image of its frame, a found one only its source.
        let placement = registry.placement_of(&fixture).unwrap().unwrap();
        assert_eq!(
            (placement.from.as_str(), placement.to.as_str()),
            ("part", "image")
        );
        assert_eq!(
            (placement.x, placement.y, placement.source),
            (30.0, 40.0, None)
        );
        let found = value(
            &registry,
            FIXTURE,
            r#"{"pose": {"from": "part", "to": "image", "x": 1, "y": 2, "angle": {"value": 90, "unit": "deg"}, "scale": 2}, "source": 5}"#,
        );
        let placement = registry.placement_of(&found).unwrap().unwrap();
        assert_eq!(placement.source, Some(5));
        assert!(close(placement.angle, std::f64::consts::FRAC_PI_2));
        assert_eq!(placement.scale, 2.0);
        let transform = value(
            &registry,
            crate::frames::TRANSFORM,
            r#"{"from": "a", "to": "b", "x": 1, "y": 0, "angle": {"value": 0, "unit": "deg"}}"#,
        );
        let placement = registry.placement_of(&transform).unwrap().unwrap();
        assert_eq!((placement.from.as_str(), placement.source), ("a", None));
        assert!(registry.type_def(&FIXTURE).unwrap().placement);
        assert!(registry.placement_of(&circle).is_none());
        // A region draws each contour; a list draws each item.
        let region = value(
            &registry,
            REGION,
            r#"{"contours": [{"vertices": [{"x": 0, "y": 0}, {"x": 4, "y": 0}, {"x": 0, "y": 3}]}]}"#,
        );
        assert_eq!(registry.overlays_of(&region).unwrap()[0].shapes.len(), 1);
        let list = Value::list(CIRCLE.into(), vec![circle.clone(), circle]).unwrap();
        assert_eq!(registry.overlays_of(&list).unwrap().len(), 2);
    }

    #[test]
    fn geometry_is_created_by_clicking_and_dragging_in_a_frame() {
        let registry = registry();
        let gesture = |ty: ov_core::TypeId| registry.type_def(&ty).unwrap().creation;
        assert_eq!(gesture(POINT), Some(Gesture::Click));
        for ty in [SEGMENT, CIRCLE, RECTANGLE, ROTATED_RECTANGLE] {
            assert_eq!(gesture(ty.clone()), Some(Gesture::Drag), "{ty}");
        }
        assert!(matches!(
            gesture(POLYGON),
            Some(Gesture::Clicks { min: 3, .. })
        ));
        assert_eq!(
            gesture(LINE),
            None,
            "an infinite line is not drawn by pointing"
        );

        let at = registry
            .create_value(&POINT, "part", &[[2.0, 3.0]])
            .unwrap();
        assert_eq!(p(&at).unwrap(), P { x: 2.0, y: 3.0 });
        assert_eq!(frame_of(&at), Some("part"));
        let segment = registry
            .create_value(&SEGMENT, "camera", &[[0.0, 0.0], [3.0, 4.0]])
            .unwrap();
        assert_eq!(
            p(field(&segment, "end").unwrap()).unwrap(),
            P { x: 3.0, y: 4.0 }
        );
        // A circle from its centre out to its edge.
        let circle = registry
            .create_value(&CIRCLE, "camera", &[[10.0, 10.0], [13.0, 14.0]])
            .unwrap();
        assert_eq!(number(&circle, "radius").unwrap(), 5.0);
        // A rectangle from a corner to the opposite one, in any direction.
        let rect = registry
            .create_value(&RECTANGLE, "camera", &[[8.0, 2.0], [2.0, 6.0]])
            .unwrap();
        assert_eq!(
            p(field(&rect, "center").unwrap()).unwrap(),
            P { x: 5.0, y: 4.0 }
        );
        assert_eq!(
            (
                number(&rect, "width").unwrap(),
                number(&rect, "height").unwrap()
            ),
            (6.0, 4.0)
        );
        let rotated = registry
            .create_value(&ROTATED_RECTANGLE, "camera", &[[0.0, 0.0], [2.0, 2.0]])
            .unwrap();
        assert_eq!(radians(&rotated).unwrap(), 0.0);
        let polygon = registry
            .create_value(&POLYGON, "camera", &[[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]])
            .unwrap();
        assert_eq!(vertices(&polygon).unwrap().len(), 3);
        // Too few clicks, and a value the type's invariants refuse.
        assert!(
            registry
                .create_value(&POLYGON, "camera", &[[0.0, 0.0], [1.0, 0.0]])
                .is_err()
        );
        let error = registry
            .create_value(&POINT, "no frame", &[[0.0, 0.0]])
            .unwrap_err();
        assert!(error.contains("frame name"), "{error}");
    }

    #[test]
    fn rectangles_circles_and_polygons_are_edited_with_handles() {
        let registry = registry();
        // Rectangle: the corner sets the size around the centre.
        let rect = value(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 10, "y": 10}, "width": 4, "height": 2}"#,
        );
        let resized = registry.move_handle(&rect, "corner", 13.0, 14.0).unwrap();
        assert_eq!(
            (
                number(&resized, "width").unwrap(),
                number(&resized, "height").unwrap()
            ),
            (6.0, 8.0)
        );
        let moved = registry.move_handle(&rect, "center", 1.0, 2.0).unwrap();
        assert_eq!(
            p(field(&moved, "center").unwrap()).unwrap(),
            P { x: 1.0, y: 2.0 }
        );
        assert!(registry.move_handle(&rect, "rotate", 1.0, 2.0).is_err());
        // Rotated rectangle: rotate sets the angle and the width.
        let rotated = value(
            &registry,
            ROTATED_RECTANGLE,
            r#"{"center": {"x": 0, "y": 0, "frame": "part"}, "width": 4, "height": 2}"#,
        );
        let turned = registry.move_handle(&rotated, "rotate", 0.0, 3.0).unwrap();
        assert!(close(
            radians(&turned).unwrap(),
            std::f64::consts::FRAC_PI_2
        ));
        assert!(close(number(&turned, "width").unwrap(), 6.0));
        assert_eq!(frame_of(&turned), Some("part"), "the frame is kept");
        // One edge handle sets one dimension only, in the rectangle's own axes.
        let longer = registry.move_handle(&turned, "width", 0.0, -5.0).unwrap();
        assert!(close(number(&longer, "width").unwrap(), 10.0));
        assert!(close(number(&longer, "height").unwrap(), 2.0));
        let wider = registry.move_handle(&turned, "height", -4.0, 0.0).unwrap();
        assert!(close(number(&wider, "height").unwrap(), 8.0));
        assert!(close(number(&wider, "width").unwrap(), 6.0));
        // In the turned rectangle's axes the corner sets width and height.
        let sized = registry.move_handle(&turned, "corner", -1.0, 5.0).unwrap();
        assert!(close(number(&sized, "width").unwrap(), 10.0));
        assert!(close(number(&sized, "height").unwrap(), 2.0));
        // Circle: the radius handle sets the distance from the centre.
        let circle = value(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 0, "y": 0}, "radius": 1}"#,
        );
        let grown = registry.move_handle(&circle, "radius", 3.0, 4.0).unwrap();
        assert_eq!(number(&grown, "radius").unwrap(), 5.0);
        // Polygon: one vertex moves.
        let polygon = value(
            &registry,
            POLYGON,
            r#"{"vertices": [{"x": 0, "y": 0}, {"x": 4, "y": 0}, {"x": 0, "y": 3}]}"#,
        );
        let edited = registry.move_handle(&polygon, "v1", 8.0, 1.0).unwrap();
        assert_eq!(vertices(&edited).unwrap()[1], P { x: 8.0, y: 1.0 });
        assert!(registry.move_handle(&polygon, "v3", 0.0, 0.0).is_err());
        // Dragging the middle of an edge inserts a vertex after its start.
        let drawn = registry.overlays_of(&polygon).unwrap();
        let insert = drawn[0].handles.iter().find(|h| h.id == "e2").unwrap();
        assert_eq!((insert.x, insert.y), (0.0, 1.5));
        assert_eq!(insert.role, Some(HandleRole::Insert));
        let grown = registry.move_handle(&polygon, "e0", 2.0, -2.0).unwrap();
        assert_eq!(
            vertices(&grown).unwrap(),
            vec![
                P { x: 0.0, y: 0.0 },
                P { x: 2.0, y: -2.0 },
                P { x: 4.0, y: 0.0 },
                P { x: 0.0, y: 3.0 }
            ]
        );
        assert!(registry.move_handle(&polygon, "e3", 0.0, 0.0).is_err());
        // Every handle of the standard geometry says what dragging it does.
        let rect = value(
            &registry,
            ROTATED_RECTANGLE,
            r#"{"center": {"x": 0, "y": 0}, "width": 2, "height": 2, "angle": {"value": 0, "unit": "rad"}}"#,
        );
        let roles: Vec<_> = registry.overlays_of(&rect).unwrap()[0]
            .handles
            .iter()
            .map(|h| h.role)
            .collect();
        assert_eq!(
            roles,
            vec![
                Some(HandleRole::Move),
                Some(HandleRole::Resize),
                Some(HandleRole::Rotate),
                Some(HandleRole::Resize),
                Some(HandleRole::Resize)
            ]
        );
        // Segments and points.
        let segment = value(
            &registry,
            SEGMENT,
            r#"{"start": {"x": 0, "y": 0}, "end": {"x": 1, "y": 0}}"#,
        );
        let edited = registry.move_handle(&segment, "end", 5.0, 5.0).unwrap();
        assert_eq!(
            p(field(&edited, "end").unwrap()).unwrap(),
            P { x: 5.0, y: 5.0 }
        );
        // Drawn-only types refuse to move.
        let line = value(
            &registry,
            LINE,
            r#"{"origin": {"x": 0, "y": 0}, "direction": {"x": 1, "y": 0}}"#,
        );
        assert!(registry.move_handle(&line, "origin", 1.0, 1.0).is_err());
    }
}
