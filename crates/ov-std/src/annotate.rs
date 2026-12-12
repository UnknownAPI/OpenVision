//! Shapes annotations need beside the geometric ones, and how every shape
//! follows a mapping of its plane.
//!
//! - `std.mask`: the pixels one thing covers, as run lengths, at a place of
//!   its frame. One mask per thing: overlapping things keep their own.
//! - `std.polyline`: an open path.
//! - `std.landmarks`: named points with their visibility (corners of a
//!   connector, hole centres, contacts). Which landmarks a thing has is
//!   said by whoever uses them, not by the type.
//!
//! A mapping keeps a shape's type where it can and gives a more general one
//! where it must: a turned rectangle is a rotated rectangle, in perspective
//! a polygon; a circle seen obliquely is an ellipse. What has no exact or
//! stated form is an error, never an approximation in silence.

use ov_core::mapping::{Conic, MappingClass};
use ov_core::{
    EnumVariant, FieldDefinition, FieldId, Gesture, HandleRole, Image, InputDefinition, Literal,
    Mask, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PixelFormat, PlaneMapping, PortId, Registrar, RegistryError, Shape, ShapeMap, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::fitting::ELLIPSE;
use crate::frames::{Tf, rotated_rectangle_value};
use crate::geometry::{
    DEFAULT_FRAME, P, POINT, RECTANGLE, SEGMENT, as_p, circle_value, corners, frame_of, list_xy,
    number, point, polygon_value, xy_list,
};
use crate::quantities::degrees_value;
use crate::regions::Region;

pub const MASK: TypeId = TypeId::from_static("std.mask");
pub const POLYLINE: TypeId = TypeId::from_static("std.polyline");
pub const LANDMARK: TypeId = TypeId::from_static("std.landmark");
pub const LANDMARKS: TypeId = TypeId::from_static("std.landmarks");
pub const VISIBILITY: TypeId = TypeId::from_static("std.visibility");

/// Most points of a drawn path.
const MAX_CLICKED: u32 = 10_000;
/// Most landmarks of one thing.
const MAX_LANDMARKS: u32 = 500;
/// Longest edge, in pixels, left straight where a mapping bends lines.
const BENT_STEP: f64 = 4.0;

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn types() -> Vec<TypeDefinition> {
    vec![
        TypeDefinition::structure(
            MASK,
            "Mask",
            "The pixels one thing covers: a raster of `width` × `height` pixels whose first \
             pixel is at (x, y) of the frame, and the run lengths of its unset and set pixels.",
            vec![
                def(
                    "frame",
                    "Frame",
                    core_types::STRING,
                    "The coordinate frame.",
                )
                .with_default(Literal::String(DEFAULT_FRAME.into())),
                def("x", "X", core_types::INT, "Left edge of the raster.")
                    .with_default(Literal::Int(0)),
                def("y", "Y", core_types::INT, "Top edge of the raster.")
                    .with_default(Literal::Int(0)),
                def("width", "Width", core_types::INT, "Pixels of a row."),
                def("height", "Height", core_types::INT, "Rows."),
                def(
                    "runs",
                    "Runs",
                    core_types::STRING,
                    "Lengths of alternating runs of unset and set pixels, row by row, in \
                     printable base-32 digits.",
                ),
            ],
        ),
        TypeDefinition::structure(
            POLYLINE,
            "Polyline",
            "An open path through points, in order.",
            vec![def(
                "points",
                "Points",
                Type::list(POINT.into()),
                "At least two.",
            )],
        ),
        TypeDefinition::enumeration(
            VISIBILITY,
            "Visibility",
            "Whether a landmark can be seen.",
            vec![
                EnumVariant::new(VISIBLE, "Visible")
                    .with_description("It is seen where it is marked."),
                EnumVariant::new(VariantId::from_static("occluded"), "Occluded")
                    .with_description("It is hidden; its position is inferred."),
                EnumVariant::new(MISSING, "Missing").with_description(
                    "It is not in the image or not on the part; its position means nothing.",
                ),
            ],
        )
        .with_default_variant(VISIBLE),
        TypeDefinition::structure(
            LANDMARK,
            "Landmark",
            "A named point of a thing.",
            vec![
                def("name", "Name", core_types::STRING, "Which landmark it is."),
                def("position", "Position", POINT, "Where it is."),
                def(
                    "visibility",
                    "Visibility",
                    VISIBILITY,
                    "Whether it is seen.",
                )
                .with_default(Literal::String("visible".into())),
            ],
        ),
        TypeDefinition::structure(
            LANDMARKS,
            "Landmarks",
            "The named points of one thing.",
            vec![def(
                "points",
                "Points",
                Type::list(LANDMARK.into()),
                "With different names.",
            )],
        ),
    ]
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| format!("there is no `{name}`"))
}

fn integer(value: &Value, name: &str) -> Result<i64, String> {
    match field(value, name)? {
        Value::Int(v) => Ok(*v),
        _ => Err(format!("`{name}` is not a whole number")),
    }
}

fn text<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    match field(value, name)? {
        Value::String(v) => Ok(v),
        _ => Err(format!("`{name}` is not text")),
    }
}

fn message(e: NodeError) -> String {
    e.message
}

fn structure(ty: TypeId, fields: Vec<(&'static str, Value)>) -> Value {
    Value::structure(
        ty,
        fields
            .into_iter()
            .map(|(name, value)| (FieldId::from_static(name), value))
            .collect(),
    )
}

/// A mask with the place of its raster.
struct Placed {
    frame: String,
    x: i64,
    y: i64,
    mask: Mask,
}

impl Placed {
    fn read(value: &Value) -> Result<Self, String> {
        let side = |name: &str| {
            u32::try_from(integer(value, name)?).map_err(|_| format!("`{name}` is not a size"))
        };
        Ok(Self {
            frame: text(value, "frame")?.to_owned(),
            x: integer(value, "x")?,
            y: integer(value, "y")?,
            mask: Mask::decode(side("width")?, side("height")?, text(value, "runs")?)
                .map_err(|e| e.to_string())?,
        })
    }

    fn value(&self) -> Value {
        structure(
            MASK,
            vec![
                ("frame", Value::String(self.frame.as_str().into())),
                ("x", Value::Int(self.x)),
                ("y", Value::Int(self.y)),
                ("width", Value::Int(self.mask.width().into())),
                ("height", Value::Int(self.mask.height().into())),
                ("runs", Value::String(self.mask.encode().into())),
            ],
        )
    }

    /// The same pixels of a `width` × `height` raster at the frame's origin.
    fn on(&self, width: u32, height: u32) -> Result<Mask, String> {
        if (self.x, self.y, self.mask.width(), self.mask.height()) == (0, 0, width, height) {
            return Ok(self.mask.clone());
        }
        let spans = self.mask.spans().iter().filter_map(|s| {
            let row = u32::try_from(i64::from(s.row).saturating_add(self.y)).ok()?;
            let at = |v: u32| i64::from(v).saturating_add(self.x).clamp(0, width.into()) as u32;
            Some(ov_core::Span {
                row,
                start: at(s.start),
                end: at(s.end),
            })
        });
        Mask::from_spans(width, height, spans.collect()).map_err(|e| e.to_string())
    }
}

/// A mask value of the raster at the origin of `frame`.
pub(crate) fn mask_value(frame: &str, mask: &Mask) -> Value {
    Placed {
        frame: frame.into(),
        x: 0,
        y: 0,
        mask: mask.clone(),
    }
    .value()
}

fn mask_overlay(value: &Value) -> Result<Overlay, String> {
    let placed = Placed::read(value)?;
    let (dx, dy) = (placed.x as f64, placed.y as f64);
    let mut overlay = Overlay::new(placed.frame.clone());
    for contour in placed.mask.contours() {
        overlay = overlay.with_shape(Shape::Polyline {
            points: contour.iter().map(|[x, y]| [x + dx, y + dy]).collect(),
            closed: true,
        });
    }
    Ok(overlay)
}

fn points(value: &Value) -> Result<Vec<P>, String> {
    let list = field(value, "points")?.as_list().ok_or("no points")?;
    list_xy(list).map_err(message)
}

fn frame_in(value: &Value) -> String {
    frame_of(value).unwrap_or(DEFAULT_FRAME).to_owned()
}

fn polyline_value(points: &[P], frame: &str) -> Result<Value, String> {
    let list = xy_list(POINT, points, frame).map_err(message)?;
    Ok(structure(POLYLINE, vec![("points", list)]))
}

fn path_overlay(value: &Value) -> Result<Overlay, String> {
    let path = points(value)?;
    let mut overlay = Overlay::new(frame_in(value)).with_shape(Shape::Polyline {
        points: path.iter().map(|p| [p.x, p.y]).collect(),
        closed: false,
    });
    for (i, p) in path.iter().enumerate() {
        overlay = overlay
            .with_handle(&format!("v{i}"), &format!("Vertex {i}"), p.x, p.y)
            .with_role(HandleRole::Vertex);
    }
    for (i, pair) in path.windows(2).enumerate() {
        let middle = pair[0].add(pair[1]).scale(0.5);
        let name = format!("New vertex after {i}");
        overlay = overlay
            .with_handle(&format!("e{i}"), &name, middle.x, middle.y)
            .with_role(HandleRole::Insert);
    }
    Ok(overlay)
}

/// The index a handle `v3` or `e3` names, below `count`.
fn index(handle: &str, prefix: char, count: usize) -> Option<usize> {
    handle
        .strip_prefix(prefix)
        .and_then(|i| i.parse().ok())
        .filter(|i| *i < count)
}

fn no_handle(handle: &str) -> String {
    format!("there is no handle `{handle}`")
}

fn move_path(value: &Value, handle: &str, x: f64, y: f64) -> Result<Value, String> {
    let mut path = points(value)?;
    if let Some(i) = index(handle, 'v', path.len()) {
        path[i] = P { x, y };
    } else if let Some(i) = index(handle, 'e', path.len().saturating_sub(1)) {
        path.insert(i + 1, P { x, y });
    } else {
        return Err(no_handle(handle));
    }
    polyline_value(&path, &frame_in(value))
}

/// Removes the point `handle` names; `least` must remain.
fn without(points: &mut Vec<P>, handle: &str, least: usize) -> Result<(), String> {
    let i = index(handle, 'v', points.len()).ok_or_else(|| no_handle(handle))?;
    if points.len() <= least {
        return Err(format!("at least {least} vertices remain"));
    }
    points.remove(i);
    Ok(())
}

/// Removes a vertex of a polygon.
pub(crate) fn remove_vertex(value: &Value, handle: &str) -> Result<Value, String> {
    let list = field(value, "vertices")?.as_list().ok_or("no vertices")?;
    let mut vertices = list_xy(list).map_err(message)?;
    without(&mut vertices, handle, 3)?;
    polygon_value(&vertices, &frame_in(value)).map_err(message)
}

struct Landmark {
    name: String,
    at: P,
    visibility: VariantId,
}

const MISSING: VariantId = VariantId::from_static("missing");
const VISIBLE: VariantId = VariantId::from_static("visible");

fn landmarks(value: &Value) -> Result<(String, Vec<Landmark>), String> {
    let list = field(value, "points")?.as_list().ok_or("no points")?;
    let mut frame = None;
    let mut marks = Vec::with_capacity(list.len());
    for item in list.items().iter() {
        let position = field(item, "position")?;
        frame.get_or_insert_with(|| frame_in(position));
        let Value::Enum(visibility) = field(item, "visibility")? else {
            return Err("there is no visibility".into());
        };
        marks.push(Landmark {
            name: text(item, "name")?.to_owned(),
            at: as_p(position).map_err(message)?,
            visibility: visibility.variant().clone(),
        });
    }
    Ok((frame.unwrap_or_else(|| DEFAULT_FRAME.into()), marks))
}

fn landmarks_value(marks: &[Landmark], frame: &str) -> Result<Value, String> {
    let mut items = Vec::with_capacity(marks.len());
    for m in marks {
        items.push(structure(
            LANDMARK,
            vec![
                ("name", Value::String(m.name.as_str().into())),
                ("position", point(m.at, frame).map_err(message)?),
                (
                    "visibility",
                    Value::enumeration(VISIBILITY, m.visibility.clone()),
                ),
            ],
        ));
    }
    let list = Value::list(LANDMARK.into(), items).map_err(|e| e.to_string())?;
    Ok(structure(LANDMARKS, vec![("points", list)]))
}

fn landmarks_overlay(value: &Value) -> Result<Overlay, String> {
    let (frame, marks) = landmarks(value)?;
    let mut overlay = Overlay::new(frame);
    for (i, m) in marks.iter().enumerate() {
        if m.visibility == MISSING {
            continue;
        }
        overlay = overlay
            .with_shape(Shape::Point {
                x: m.at.x,
                y: m.at.y,
            })
            .with_shape(Shape::Label {
                x: m.at.x,
                y: m.at.y,
                text: m.name.clone(),
            })
            .with_handle(&format!("v{i}"), &m.name, m.at.x, m.at.y)
            .with_role(HandleRole::Vertex);
    }
    Ok(overlay)
}

fn check_landmarks(value: &Value) -> Result<(), String> {
    let (frame, marks) = landmarks(value)?;
    let mut names = std::collections::BTreeSet::new();
    for m in &marks {
        if m.name.trim().is_empty() {
            return Err("a landmark has no name".into());
        }
        if !names.insert(&m.name) {
            return Err(format!("landmark `{}` is there twice", m.name));
        }
    }
    let list = field(value, "points")?.as_list().ok_or("no points")?;
    for item in list.items().iter() {
        if frame_in(field(item, "position")?) != frame {
            return Err("the landmarks are in different frames".into());
        }
    }
    Ok(())
}

fn check_path(value: &Value) -> Result<(), String> {
    let list = field(value, "points")?.as_list().ok_or("no points")?;
    if list.len() < 2 {
        return Err("a path has at least two points".into());
    }
    let frame = frame_in(value);
    if list.packed().is_none() && list.items().iter().any(|p| frame_in(p) != frame) {
        return Err("the points are in different frames".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- mappings

fn map_point(map: &dyn PlaneMapping, p: P) -> Result<P, String> {
    let [x, y] = map.map([p.x, p.y]).map_err(|e| e.to_string())?;
    Ok(P { x, y })
}

fn matrix(map: &dyn PlaneMapping, what: &str) -> Result<[f64; 9], String> {
    map.matrix()
        .ok_or_else(|| format!("{what} has no exact form where lines become curves"))
}

/// Corners in order, mapped; edges are divided where the mapping bends them.
fn map_path(map: &dyn PlaneMapping, path: &[P], closed: bool) -> Result<Vec<P>, String> {
    let bends = map.info().class == MappingClass::Nonlinear;
    let mut mapped = Vec::with_capacity(path.len());
    for (i, a) in path.iter().enumerate() {
        mapped.push(map_point(map, *a)?);
        let next = match path.get(i + 1) {
            Some(b) => *b,
            None if closed => path[0],
            None => break,
        };
        if bends {
            let steps = (next.sub(*a).norm() / BENT_STEP).ceil().max(1.0) as usize;
            for k in 1..steps {
                let t = k as f64 / steps as f64;
                mapped.push(map_point(map, a.add(next.sub(*a).scale(t)))?);
            }
        }
    }
    Ok(mapped)
}

fn radians(value: &Value) -> Result<f64, String> {
    field(value, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| "there is no angle".into())
}

/// The simplest shape four mapped corners of a rectangle make.
fn map_rectangle(value: &Value, map: &dyn PlaneMapping, rotated: bool) -> Result<Value, String> {
    let frame = map.info().to.as_str();
    let angle = if rotated { radians(value)? } else { 0.0 };
    let center = as_p(field(value, "center")?).map_err(message)?;
    let (width, height) = (number(value, "width")?, number(value, "height")?);
    let after = map_path(map, &corners(center, width, height, angle), true)?;
    if after.len() != 4 {
        return polygon_value(&after, frame).map_err(message);
    }
    let (u, v) = (after[1].sub(after[0]), after[3].sub(after[0]));
    let size = u.norm() + v.norm();
    let parallel = after[2].sub(after[1]).sub(v).norm() <= 1e-9 * size;
    let square = u.dot(v).abs() <= 1e-9 * size * size;
    if !(parallel && square) {
        return polygon_value(&after, frame).map_err(message);
    }
    let middle = after[0].add(after[2]).scale(0.5);
    let flat = |p: P| p.x.abs().min(p.y.abs()) <= 1e-9 * size;
    if !rotated && flat(u) && flat(v) {
        let turned = u.y.abs() > u.x.abs();
        let (w, h) = if turned { (v, u) } else { (u, v) };
        return Ok(structure(
            RECTANGLE,
            vec![
                ("center", point(middle, frame).map_err(message)?),
                ("width", Value::Float(w.norm())),
                ("height", Value::Float(h.norm())),
            ],
        ));
    }
    let angle = if u.norm() > 0.0 {
        u.y.atan2(u.x)
    } else {
        v.y.atan2(v.x) - std::f64::consts::FRAC_PI_2
    };
    rotated_rectangle_value(middle, u.norm(), v.norm(), angle, frame).map_err(message)
}

pub(crate) fn ellipse_value(conic: &Conic, frame: &str) -> Result<Value, String> {
    let [x, y] = conic.center;
    Ok(structure(
        ELLIPSE,
        vec![
            ("center", point(P { x, y }, frame).map_err(message)?),
            ("semi_major", Value::Float(conic.a)),
            ("semi_minor", Value::Float(conic.b)),
            ("angle", degrees_value(conic.angle)),
        ],
    ))
}

fn map_round(value: &Value, map: &dyn PlaneMapping, circle: bool) -> Result<Value, String> {
    let center = as_p(field(value, "center")?).map_err(message)?;
    let (a, b, angle) = if circle {
        let radius = number(value, "radius")?;
        (radius, radius, 0.0)
    } else {
        (
            number(value, "semi_major")?,
            number(value, "semi_minor")?,
            radians(value)?,
        )
    };
    let before = Conic {
        center: [center.x, center.y],
        a,
        b,
        angle,
    };
    let after = before
        .mapped(&matrix(map, "a circle or ellipse")?)
        .map_err(|e| e.to_string())?;
    let frame = map.info().to.as_str();
    if circle && after.a - after.b <= 1e-9 * after.a {
        let [x, y] = after.center;
        return circle_value(P { x, y }, (after.a * after.b).sqrt(), frame).map_err(message);
    }
    ellipse_value(&after, frame)
}

fn map_pose(value: &Value, map: &dyn PlaneMapping) -> Result<Value, String> {
    let pose = Tf::read(value)?;
    let h = matrix(map, "a pose")?;
    if map.info().class > MappingClass::Similarity {
        return Err("a pose keeps its form only where shapes keep theirs".into());
    }
    let at = map_point(
        map,
        P {
            x: pose.x,
            y: pose.y,
        },
    )?;
    let (c, s) = (h[0] / h[8], h[3] / h[8]);
    Tf {
        from: pose.from.clone(),
        to: map.info().to.clone(),
        x: at.x,
        y: at.y,
        theta: pose.theta + s.atan2(c),
        scale: pose.scale * c.hypot(s),
    }
    .value()
    .map_err(message)
}

fn map_landmarks(value: &Value, map: ShapeMap<'_>) -> Result<Value, String> {
    let (_, mut marks) = landmarks(value)?;
    for m in marks.iter_mut().filter(|m| m.visibility != MISSING) {
        m.at = map_point(map.mapping, m.at)?;
        // A landmark that leaves the image is not in it any more.
        let inside = |(w, h): (u32, u32)| {
            (0.0..=f64::from(w)).contains(&m.at.x) && (0.0..=f64::from(h)).contains(&m.at.y)
        };
        if !map.raster.is_none_or(inside) {
            m.visibility = MISSING;
        }
    }
    landmarks_value(&marks, &map.mapping.info().to)
}

fn map_mask(value: &Value, map: ShapeMap<'_>) -> Result<Value, String> {
    let placed = Placed::read(value)?;
    let (w, h) = map
        .raster
        .unwrap_or((placed.mask.width(), placed.mask.height()));
    let (x, y) = (placed.x as f64, placed.y as f64);
    let mask = placed
        .mask
        .resampled(w, h, |u, v| {
            let [a, b] = map.mapping.unmap([u, v]).ok()?;
            Some((a - x, b - y))
        })
        .map_err(|e| e.to_string())?;
    Ok(mask_value(&map.mapping.info().to, &mask))
}

/// How each std shape follows a mapping; see the module description.
pub(crate) fn map_shape(value: &Value, map: ShapeMap<'_>) -> Result<Value, String> {
    let mapping = map.mapping;
    let frame = mapping.info().to.as_str();
    let ty = value.value_type();
    match ty.id().map(TypeId::as_str) {
        Some("std.point2d") => {
            let p = as_p(value).map_err(message)?;
            point(map_point(mapping, p)?, frame).map_err(message)
        }
        Some("std.segment2d") => {
            let ends = [
                as_p(field(value, "start")?).map_err(message)?,
                as_p(field(value, "end")?).map_err(message)?,
            ];
            let path = map_path(mapping, &ends, false)?;
            if path.len() > 2 {
                return polyline_value(&path, frame);
            }
            Ok(structure(
                SEGMENT,
                vec![
                    ("start", point(path[0], frame).map_err(message)?),
                    ("end", point(path[1], frame).map_err(message)?),
                ],
            ))
        }
        Some("std.circle") => map_round(value, mapping, true),
        Some("std.ellipse") => map_round(value, mapping, false),
        Some("std.rectangle") => map_rectangle(value, mapping, false),
        Some("std.rotated_rectangle") => map_rectangle(value, mapping, true),
        Some("std.polygon") => {
            let list = field(value, "vertices")?.as_list().ok_or("no vertices")?;
            let vertices = list_xy(list).map_err(message)?;
            polygon_value(&map_path(mapping, &vertices, true)?, frame).map_err(message)
        }
        Some("std.polyline") => polyline_value(&map_path(mapping, &points(value)?, false)?, frame),
        Some("std.region") => {
            let contours = Region::read(value)?
                .contours
                .iter()
                .map(|c| map_path(mapping, c, true))
                .collect::<Result<_, _>>()?;
            Region {
                frame: frame.into(),
                contours,
            }
            .value()
            .map_err(message)
        }
        Some("std.landmarks") => map_landmarks(value, map),
        Some("std.mask") => map_mask(value, map),
        Some("std.transform2d") => map_pose(value, mapping),
        _ => Err(format!("values of `{ty}` do not follow a mapping")),
    }
}

// ------------------------------------------------------------ registration

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category("Regions")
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
            "std.mask.from_image",
            "Mask From Image",
            "The set pixels of a gray8 mask image as a mask value, which can be published, \
             stored in an annotation and drawn. The pixels of the image must lie on those of \
             its frame: those of a crop do, those of a resized or turned image do not \
             (`mask-not-aligned`).",
        )
        .with_input(input("image", "Mask Image", core_types::IMAGE))
        .with_output(output("mask", "Mask", MASK))
        .with_output(output("pixels", "Pixels", core_types::INT)),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            let spatial = image.spatial();
            let (x, y) = spatial.pixel_to_frame(0.0, 0.0);
            let (ux, vy) = spatial.pixel_to_frame(1.0, 1.0);
            let whole = |v: f64| (v - v.round()).abs() < 1e-9;
            let unit = |v: f64| (v - 1.0).abs() < 1e-9;
            if !(whole(x) && whole(y) && unit(ux - x) && unit(vy - y)) {
                return Err(NodeError::invalid_input(
                    "the image is scaled, turned or shifted by parts of a pixel against its \
                     frame, so its pixels are not pixels of the frame",
                )
                .with_code("mask-not-aligned"));
            }
            let mask =
                Mask::from_image(&image).map_err(|e| NodeError::invalid_input(e.to_string()))?;
            ctx.set_output("pixels", mask.area() as i64)?;
            let placed = Placed {
                frame: image.frame().to_owned(),
                x: x.round() as i64,
                y: y.round() as i64,
                mask,
            };
            ctx.set_output("mask", placed.value())
        }),
    );
    r.register_node(
        node(
            "std.mask.to_image",
            "Mask To Image",
            "A gray8 image of the size and frame of the given image: 255 where the mask is \
             set, 0 elsewhere.",
        )
        .with_input(input("mask", "Mask", MASK))
        .with_input(
            input("image", "Image", core_types::IMAGE)
                .with_description("Gives the size and the frame; its pixels are not used."),
        )
        .with_output(output("image", "Mask Image", core_types::IMAGE)),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            let placed =
                Placed::read(ctx.input_value("mask")?).map_err(NodeError::invalid_input)?;
            if placed.frame != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "the mask is in frame `{}`, the image in `{}`",
                    placed.frame,
                    image.frame()
                ))
                .with_code("frame-mismatch"));
            }
            let spatial = image.spatial().clone();
            let mask = placed
                .mask
                .resampled(image.width(), image.height(), |u, v| {
                    let (a, b) = spatial.pixel_to_frame(u, v);
                    Some((a - placed.x as f64, b - placed.y as f64))
                })
                .map_err(|e| NodeError::internal(e.to_string()))?;
            let mut data = vec![0; image.width() as usize * image.height() as usize];
            mask.paint(&mut data, 255);
            let pixels = Image::from_vec(image.width(), image.height(), PixelFormat::Gray8, data)
                .map_err(|e| NodeError::internal(e.to_string()))?;
            ctx.set_output("image", pixels.derived_from(&image))
        }),
    );
}

fn register_overlays(r: &mut Registrar) {
    r.register_overlay(
        OverlayDefinition::new(MASK, mask_overlay)
            .with_area(|value, w, h| Placed::read(value)?.on(w, h))
            .with_painting(|frame, mask| Ok(mask_value(frame, mask)))
            .with_mapping(map_shape),
    );
    let clicks = |min, max| Gesture::Clicks { min, max };
    r.register_overlay(
        OverlayDefinition::new(POLYLINE, path_overlay)
            .with_handles(move_path)
            .with_removal(|value, handle| {
                let mut path = points(value)?;
                without(&mut path, handle, 2)?;
                polyline_value(&path, &frame_in(value))
            })
            .with_mapping(map_shape)
            .with_creation(clicks(2, MAX_CLICKED), |frame, clicked| {
                let path: Vec<P> = clicked.iter().map(|[x, y]| P { x: *x, y: *y }).collect();
                polyline_value(&path, frame)
            }),
    );
    r.register_overlay(
        OverlayDefinition::new(LANDMARKS, landmarks_overlay)
            .with_handles(|value, handle, x, y| {
                let (frame, mut marks) = landmarks(value)?;
                let i = index(handle, 'v', marks.len()).ok_or_else(|| no_handle(handle))?;
                marks[i].at = P { x, y };
                landmarks_value(&marks, &frame)
            })
            // A landmark that is taken away is still one the thing has.
            .with_removal(|value, handle| {
                let (frame, mut marks) = landmarks(value)?;
                let i = index(handle, 'v', marks.len()).ok_or_else(|| no_handle(handle))?;
                marks[i].visibility = MISSING;
                landmarks_value(&marks, &frame)
            })
            .with_mapping(map_shape)
            .with_creation(clicks(1, MAX_LANDMARKS), |frame, clicked| {
                let marks: Vec<Landmark> = clicked
                    .iter()
                    .enumerate()
                    .map(|(i, [x, y])| Landmark {
                        name: format!("p{}", i + 1),
                        at: P { x: *x, y: *y },
                        visibility: VISIBLE,
                    })
                    .collect();
                landmarks_value(&marks, frame)
            }),
    );
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    for ty in types() {
        r.register_type(ty);
    }
    r.register_invariant(
        MASK,
        "The runs fit into 1 to 65535 rows and columns.",
        |value| Placed::read(value).map(|_| ()),
    );
    r.register_invariant(
        POLYLINE,
        "At least two points, all in one frame.",
        check_path,
    );
    r.register_invariant(
        LANDMARKS,
        "Every landmark has a name of its own, and all are in one frame.",
        check_landmarks,
    );
    register_overlays(r);
    register_nodes(r);
    Ok(())
}

#[cfg(test)]
#[path = "annotate_tests.rs"]
mod tests;
