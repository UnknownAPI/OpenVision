//! A region-of-interest shape the standard library does not have: an
//! annulus (a ring), registered by [`ExampleSpatialExtension`].
//!
//! The crate depends on `ov-core` only. It refers to the standard library's
//! types by identifier (`std.point2d`, `std.polygon`, `std.region`), so the
//! extension declares that it requires `openvision.std`, and the registry
//! loads it only after the standard library. Because it registers an
//! implicit conversion to `std.region`, every node that takes a region —
//! masks, statistics, placement through a fixture — accepts an annulus
//! without knowing it.

use std::f64::consts::TAU;

use ov_core::mapping::MappingClass;
use ov_core::serde_json::{self, json};
use ov_core::{
    AgentToolDefinition, Extension, ExtensionId, ExtensionManifest, FieldDefinition, FieldId,
    Gesture, HandleRole, InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition,
    Overlay, OverlayDefinition, PackedField, PackedStructs, PlaneMapping, PortId, Registrar,
    RegistryError, SDK_VERSION, Shape, Type, TypeDefinition, TypeId, Value, Version, core_types,
    stateless,
};

pub const ANNULUS: TypeId = TypeId::from_static("example.annulus");

/// The standard library's types this extension builds and reads.
const STD_POINT: TypeId = TypeId::from_static("std.point2d");
const STD_POLYGON: TypeId = TypeId::from_static("std.polygon");
const STD_REGION: TypeId = TypeId::from_static("std.region");

/// Vertices per circle of the region an annulus converts to.
pub const VERTICES: usize = 256;

pub struct ExampleSpatialExtension;

/// The annulus as numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub x: f64,
    pub y: f64,
    pub frame: String,
    pub inner: f64,
    pub outer: f64,
}

fn float(value: &Value, name: &str) -> Result<f64, String> {
    match value.as_struct().and_then(|s| s.field(name)) {
        Some(Value::Float(v)) => Ok(*v),
        _ => Err(format!("there is no number `{name}`")),
    }
}

impl Ring {
    pub fn read(value: &Value) -> Result<Self, String> {
        let center = value
            .as_struct()
            .and_then(|s| s.field("center"))
            .ok_or("there is no center")?;
        let frame = match center.as_struct().and_then(|s| s.field("frame")) {
            Some(Value::String(frame)) => frame.to_string(),
            _ => return Err("the center has no frame".into()),
        };
        Ok(Ring {
            x: float(center, "x")?,
            y: float(center, "y")?,
            frame,
            inner: float(value, "inner_radius")?,
            outer: float(value, "outer_radius")?,
        })
    }

    /// The ring as it is drawn over an image of its frame: both circles,
    /// a handle at the centre and one on each circle.
    pub fn overlay(&self) -> Overlay {
        let mut overlay = Overlay::new(self.frame.clone()).with_shape(Shape::Circle {
            x: self.x,
            y: self.y,
            radius: self.outer,
        });
        if self.inner > 0.0 {
            overlay = overlay.with_shape(Shape::Circle {
                x: self.x,
                y: self.y,
                radius: self.inner,
            });
        }
        overlay
            .with_handle("center", "Centre", self.x, self.y)
            .with_role(HandleRole::Move)
            .with_handle("inner", "Inner radius", self.x + self.inner, self.y)
            .with_role(HandleRole::Resize)
            .with_handle("outer", "Outer radius", self.x + self.outer, self.y)
            .with_role(HandleRole::Resize)
    }

    /// The ring with a handle moved to (x, y). The registry checks the
    /// invariant on the result, so an inner circle dragged past the outer
    /// one is refused.
    pub fn moved(&self, handle: &str, x: f64, y: f64) -> Result<Value, String> {
        let distance = (x - self.x).hypot(y - self.y);
        let ring = match handle {
            "center" => Ring {
                x,
                y,
                ..self.clone()
            },
            "inner" => Ring {
                inner: distance,
                ..self.clone()
            },
            "outer" => Ring {
                outer: distance,
                ..self.clone()
            },
            other => return Err(format!("there is no handle `{other}`")),
        };
        Ok(ring.value())
    }

    /// The ring in the plane a mapping leads to. Only a shift, a turn or an
    /// even change of size leaves it a ring.
    pub fn mapped(&self, mapping: &dyn PlaneMapping) -> Result<Self, String> {
        let info = mapping.info();
        if info.class > MappingClass::Similarity {
            return Err(format!(
                "a ring is no ring after a mapping that is {}",
                info.class.as_str()
            ));
        }
        let at = |p| mapping.map(p).map_err(|e| e.to_string());
        let ([x, y], [u, v]) = (at([self.x, self.y])?, at([self.x + self.outer, self.y])?);
        let outer = (u - x).hypot(v - y);
        Ok(Ring {
            x,
            y,
            frame: info.to.to_string(),
            inner: self.inner * outer / self.outer,
            outer,
        })
    }

    /// The ring dragged from its centre `from` out to its outer circle.
    pub fn dragged(frame: &str, from: [f64; 2], to: [f64; 2]) -> Self {
        let outer = (to[0] - from[0]).hypot(to[1] - from[1]);
        Ring {
            x: from[0],
            y: from[1],
            frame: frame.to_owned(),
            inner: outer / 2.0,
            outer,
        }
    }

    /// The `example.annulus` value.
    pub fn value(&self) -> Value {
        Value::structure(
            ANNULUS,
            vec![
                (FieldId::from_static("center"), self.point(self.x, self.y)),
                (
                    FieldId::from_static("inner_radius"),
                    Value::Float(self.inner),
                ),
                (
                    FieldId::from_static("outer_radius"),
                    Value::Float(self.outer),
                ),
            ],
        )
    }

    fn point(&self, x: f64, y: f64) -> Value {
        Value::structure(
            STD_POINT,
            vec![
                (FieldId::from_static("x"), Value::Float(x)),
                (FieldId::from_static("y"), Value::Float(y)),
                (
                    FieldId::from_static("frame"),
                    Value::String(self.frame.as_str().into()),
                ),
            ],
        )
    }

    /// A circle as a polygon whose vertices are stored packed
    /// ([`PackedStructs`]: the coordinates in one array, the frame once):
    /// the same `List<std.point2d>` value, without a structure per vertex.
    fn circle(&self, radius: f64) -> Result<Value, NodeError> {
        let numbers = (0..VERTICES)
            .flat_map(|k| {
                let a = TAU * k as f64 / VERTICES as f64;
                [self.x + radius * a.cos(), self.y + radius * a.sin()]
            })
            .collect();
        let packed = PackedStructs::new(
            STD_POINT,
            vec![
                PackedField::Number(FieldId::from_static("x")),
                PackedField::Number(FieldId::from_static("y")),
                PackedField::Constant(
                    FieldId::from_static("frame"),
                    Value::String(self.frame.as_str().into()),
                ),
            ],
            numbers,
        )
        .ok_or_else(|| NodeError::internal("the vertices do not come in pairs"))?;
        let list = Value::packed_list(packed);
        Ok(Value::structure(
            STD_POLYGON,
            vec![(FieldId::from_static("vertices"), list)],
        ))
    }

    /// The `std.region` of the ring: the outer circle and, if the ring has
    /// a hole, the inner one (even-odd fill makes it a hole).
    pub fn region(&self) -> Result<Value, NodeError> {
        let mut contours = vec![self.circle(self.outer)?];
        if self.inner > 0.0 {
            contours.push(self.circle(self.inner)?);
        }
        let list = Value::list(STD_POLYGON.into(), contours)
            .map_err(|e| NodeError::internal(e.to_string()))?;
        Ok(Value::structure(
            STD_REGION,
            vec![
                (
                    FieldId::from_static("frame"),
                    Value::String(self.frame.as_str().into()),
                ),
                (FieldId::from_static("contours"), list),
            ],
        ))
    }
}

fn check(value: &Value) -> Result<(), String> {
    let ring = Ring::read(value)?;
    if !(ring.inner.is_finite() && ring.outer.is_finite()) {
        return Err("the radii must be finite".into());
    }
    if ring.inner < 0.0 || ring.outer <= ring.inner {
        return Err(format!(
            "the radii must satisfy 0 ≤ inner < outer, but they are {} and {}",
            ring.inner, ring.outer
        ));
    }
    Ok(())
}

impl Extension for ExampleSpatialExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.spatial"),
            name: "Example Spatial Extension".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Demonstrates spatial types contributed through the SDK: an annulus \
                          that every region node of the standard library accepts, a shift \
                          that places one frame in another for drawing and editing, and a ring \
                          check drawn in the colour of its result."
                .into(),
        }
    }

    fn requires(&self) -> Vec<ExtensionId> {
        vec![ExtensionId::from_static("openvision.std")]
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let definition = TypeDefinition::structure(
            ANNULUS,
            "Annulus",
            "A ring between two concentric circles; a region of interest for round parts \
             (seals, bearings, holes with a chamfer).",
            vec![
                FieldDefinition::new(FieldId::from_static("center"), "Center", STD_POINT)
                    .with_description("The common centre; its frame is the ring's frame."),
                FieldDefinition::new(
                    FieldId::from_static("inner_radius"),
                    "Inner Radius",
                    core_types::FLOAT,
                )
                .with_description("The radius of the hole; 0 for a full disc."),
                FieldDefinition::new(
                    FieldId::from_static("outer_radius"),
                    "Outer Radius",
                    core_types::FLOAT,
                )
                .with_description("The radius of the outer edge."),
            ],
        );
        registrar.register_type(definition.clone());
        registrar.register_invariant(
            ANNULUS,
            "The radii are finite and 0 ≤ inner radius < outer radius.",
            check,
        );
        registrar.register_struct_nodes(&definition, "Regions/Example")?;
        crate::shift::register(registrar)?;
        crate::check::register(registrar)?;
        crate::component_result::register(registrar)?;
        registrar.register_agent_tool(describe_tool());
        registrar.register_overlay(
            OverlayDefinition::new(ANNULUS, |value| Ok(Ring::read(value)?.overlay()))
                .with_handles(|value, handle, x, y| Ring::read(value)?.moved(handle, x, y))
                .with_mapping(|value, map| Ok(Ring::read(value)?.mapped(map.mapping)?.value()))
                // Dragged from the centre out to the outer circle; the
                // inner circle starts at half its radius.
                .with_creation(Gesture::Drag, |frame, points| match points {
                    [from, to] => Ok(Ring::dragged(frame, *from, *to).value()),
                    _ => Err("a ring is dragged from its centre to its edge".into()),
                }),
        );
        registrar.register_conversion(ANNULUS, STD_REGION, true, |value| {
            Ring::read(value).map_err(NodeError::internal)?.region()
        });
        registrar.register_node(
            NodeDefinition::new(
                NodeTypeId::from_static("example.annulus.contains"),
                "Point in Annulus",
            )
            .with_description(
                "Whether a point lies in the ring (on or between the circles). Fails with \
                 `frame-mismatch` when the point and the ring are in different frames.",
            )
            .with_category("Regions/Example")
            .with_input(InputDefinition::new(
                PortId::from_static("annulus"),
                "Annulus",
                ANNULUS,
            ))
            .with_input(InputDefinition::new(
                PortId::from_static("point"),
                "Point",
                Type::from(STD_POINT),
            ))
            .with_output(OutputDefinition::new(
                PortId::from_static("inside"),
                "Inside",
                core_types::BOOL,
            )),
            stateless(|ctx| {
                let ring = Ring::read(ctx.input_value("annulus")?).map_err(NodeError::internal)?;
                let point = ctx.input_value("point")?;
                let frame = match point.as_struct().and_then(|s| s.field("frame")) {
                    Some(Value::String(frame)) => frame.to_string(),
                    _ => return Err(NodeError::internal("the point has no frame")),
                };
                if frame != ring.frame {
                    return Err(NodeError::invalid_input(format!(
                        "the point is in frame `{frame}` but the annulus in `{}`",
                        ring.frame
                    ))
                    .with_code("frame-mismatch"));
                }
                let x = float(point, "x").map_err(NodeError::internal)?;
                let y = float(point, "y").map_err(NodeError::internal)?;
                let d = (x - ring.x).hypot(y - ring.y);
                ctx.set_output("inside", ring.inner <= d && d <= ring.outer)
            }),
        );
        Ok(())
    }
}

/// An agent tool: checks a proposed ring and returns it as the literal a
/// workflow takes, with its area, so an agent can build a valid
/// `example.annulus` constant without reading the type's rules.
fn describe_tool() -> AgentToolDefinition {
    AgentToolDefinition::new(
        "example.annulus.describe",
        "Describe an annulus",
        "Checks a ring (centre, inner and outer radius, frame) against the rules of \
         `example.annulus` and returns it as a workflow literal with its area and the area of \
         its hole. Pure: reads no workflow, image or file.",
        json!({
            "type": "object",
            "properties": {
                "x": {"type": "number"},
                "y": {"type": "number"},
                "frame": {"type": "string", "default": "image"},
                "inner_radius": {"type": "number", "minimum": 0},
                "outer_radius": {"type": "number", "exclusiveMinimum": 0}
            },
            "required": ["x", "y", "inner_radius", "outer_radius"],
            "additionalProperties": false
        }),
        |args| {
            let number = |name: &str| {
                args.get(name)
                    .and_then(serde_json::Value::as_f64)
                    .ok_or_else(|| format!("`{name}` is not a number"))
            };
            let frame = match args.get("frame") {
                None => "image".to_owned(),
                Some(serde_json::Value::String(frame)) => frame.clone(),
                Some(_) => return Err("`frame` is not a string".into()),
            };
            let ring = Ring {
                x: number("x")?,
                y: number("y")?,
                frame,
                inner: number("inner_radius")?,
                outer: number("outer_radius")?,
            };
            let problem = check(&ring.value()).err();
            Ok(json!({
                "valid": problem.is_none(),
                "problem": problem,
                "literal": {
                    "center": {"x": ring.x, "y": ring.y, "frame": ring.frame},
                    "inner_radius": ring.inner,
                    "outer_radius": ring.outer
                },
                "area": std::f64::consts::PI * (ring.outer.powi(2) - ring.inner.powi(2)),
                "hole_area": std::f64::consts::PI * ring.inner.powi(2)
            }))
        },
    )
}

#[cfg(test)]
mod tests {
    use ov_core::{Registry, RegistryError};

    use super::*;

    fn ring(inner: f64) -> Ring {
        Ring {
            x: 10.0,
            y: 20.0,
            frame: "part".into(),
            inner,
            outer: 5.0,
        }
    }

    #[test]
    fn the_extension_requires_the_standard_library() {
        let mut registry = Registry::with_core().unwrap();
        let error = registry.load(&ExampleSpatialExtension).unwrap_err();
        assert!(
            matches!(&error, RegistryError::MissingExtension { required, .. } if required.as_str() == "openvision.std"),
            "{error}"
        );
    }

    #[test]
    fn an_annulus_becomes_a_region_with_a_hole() {
        let region = ring(2.0).region().unwrap();
        let s = region.as_struct().unwrap();
        assert!(matches!(s.field("frame"), Some(Value::String(f)) if &**f == "part"));
        let contours = s.field("contours").and_then(Value::as_list).unwrap();
        assert_eq!(contours.len(), 2);
        // The vertices are packed (ADR 0039) and still read as points.
        let vertices = contours.items()[0]
            .as_struct()
            .and_then(|p| p.field("vertices"))
            .and_then(Value::as_list)
            .unwrap();
        assert_eq!(vertices.len(), VERTICES);
        assert!(vertices.packed().is_some());
        let first = vertices.items()[0].as_struct().unwrap();
        assert!(matches!(first.field("frame"), Some(Value::String(f)) if &**f == "part"));
        let full = ring(0.0).region().unwrap();
        let contours = full
            .as_struct()
            .and_then(|s| s.field("contours"))
            .and_then(Value::as_list)
            .unwrap();
        assert_eq!(contours.len(), 1, "a disc has no hole");
    }

    #[test]
    fn an_annulus_is_created_by_dragging_from_its_centre() {
        let ring = Ring::dragged("part", [10.0, 20.0], [13.0, 24.0]);
        assert_eq!(
            (ring.x, ring.y, ring.outer, ring.inner),
            (10.0, 20.0, 5.0, 2.5)
        );
        assert!(check(&ring.value()).is_ok());
        // A drag that does not move gives no ring: the invariant refuses it.
        assert!(check(&Ring::dragged("part", [1.0, 1.0], [1.0, 1.0]).value()).is_err());
    }

    #[test]
    fn an_annulus_is_drawn_and_edited_with_handles() {
        let overlay = ring(2.0).overlay();
        assert_eq!(overlay.frame, "part");
        assert_eq!(overlay.shapes.len(), 2);
        let outer = overlay.handles.iter().find(|h| h.id == "outer").unwrap();
        assert_eq!((outer.x, outer.y), (15.0, 20.0));
        // Dragging the outer handle sets the outer radius; the frame stays.
        let moved = Ring::read(&ring(2.0).moved("outer", 10.0, 28.0).unwrap()).unwrap();
        assert_eq!(
            (moved.outer, moved.inner, moved.frame.as_str()),
            (8.0, 2.0, "part")
        );
        let moved = Ring::read(&ring(2.0).moved("center", 1.0, 2.0).unwrap()).unwrap();
        assert_eq!((moved.x, moved.y, moved.outer), (1.0, 2.0, 5.0));
        // An inner circle dragged past the outer one breaks the invariant,
        // which the registry checks on every moved value.
        let crossed = ring(2.0).moved("inner", 17.0, 20.0).unwrap();
        assert!(check(&crossed).is_err());
        assert!(ring(2.0).moved("rim", 0.0, 0.0).is_err());
    }

    #[test]
    fn the_agent_tool_returns_a_checked_literal() {
        let tool = describe_tool();
        let good = tool
            .call(&json!({"x": 1, "y": 2, "inner_radius": 1, "outer_radius": 2, "frame": "part"}))
            .unwrap();
        assert_eq!(good["valid"], true);
        assert_eq!(good["literal"]["center"]["frame"], "part");
        assert!((good["area"].as_f64().unwrap() - 3.0 * std::f64::consts::PI).abs() < 1e-9);
        let crossed = tool
            .call(&json!({"x": 0, "y": 0, "inner_radius": 3, "outer_radius": 2}))
            .unwrap();
        assert_eq!(crossed["valid"], false);
        assert!(crossed["problem"].as_str().unwrap().contains("inner"));
        assert!(tool.call(&json!({"x": "a"})).is_err());
    }
}
