//! Mappings between frames as values (ADR 0063, docs/mappings.md): the
//! type `std.mapping`, what converts to it, geometry under it and images
//! resampled through it.
//!
//! What happens to a shape depends on the class of the mapping: a circle
//! is a circle under a similarity, an ellipse up to a projective mapping
//! and an outline under a distorting lens. Nodes say which they give and
//! refuse what has no meaning (a free vector under perspective).

use std::f64::consts::TAU;
use std::sync::Arc;

use ov_core::imaging::Interpolation;
use ov_core::mapping::bits;
use ov_core::{
    Conic, CustomValue, ExecContext, FieldId, Image, InputDefinition, Literal, MAPPING,
    MappingClass, MappingError, MappingInfo, MappingReference, MappingValue, MatrixMapping,
    NodeDefinition, NodeError, NodeTypeId, PlaneMapping, Registrar, RegistryError, RemapCache,
    RemapGrid, RemapTable, Type, TypeDefinition, TypeId, Value, core_types, stateless,
};

use crate::fitting::{ELLIPSE, Model, model_value};
use crate::frames::{TRANSFORM, Tf};
use crate::geometry::{
    CIRCLE, LINE, P, POINT, POLYGON, SEGMENT, VECTOR, as_p, check_frame_name, frame_of, line_value,
    list_xy, number, part, point, polygon_value, xy, xy_list,
};
use crate::matrix::{input, output, refused};
use crate::measure::{CALIBRATION, image_calibration};
use crate::projective::{AFFINE, Affine, HOMOGRAPHY, Homography};
use crate::quantities::{ANGLE, input_radians};
use crate::regions::{REGION, Region};
use crate::resample::INTERPOLATION;

pub const REMAP_TABLE: TypeId = TypeId::from_static("std.remap_table");

const CATEGORY: &str = "Mapping";

// ------------------------------------------------------------ conversions

fn of_homography(h: Homography) -> Result<Value, NodeError> {
    let info = MappingInfo {
        model: "homography".into(),
        ..MappingInfo::new(h.from, h.to, MappingClass::Projective)
    };
    Ok(MappingValue::new(MatrixMapping::new(info, h.h)?).into_value())
}

/// A pixel size: from its frame to `<frame>.plane`, in the unit the size
/// was written in.
fn from_calibration(value: &Value) -> Result<Value, NodeError> {
    let invalid = |e: String| refused("invalid-calibration", e);
    let (frame, c) = image_calibration(value).map_err(invalid)?;
    let size = part(value, "pixel_size")?
        .as_quantity()
        .ok_or_else(|| NodeError::internal("the pixel size is not a length"))?;
    let k = size.magnitude();
    let to = format!("{frame}.plane");
    check_frame_name(&to).map_err(invalid)?;
    let mut info = MappingInfo::new(frame, to, MappingClass::Similarity);
    info.metres_per_unit = Some(size.unit().factor);
    info.unit = c.unit;
    info.model = "pixel size".into();
    info.reference = (!c.id.is_empty()).then_some(MappingReference {
        id: c.id,
        version: c.version,
        checksum: String::new(),
    });
    let h = [k, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, 1.0];
    Ok(MappingValue::new(MatrixMapping::new(info, h)?).into_value())
}

// ------------------------------------------------------------------ polar

/// From a frame to unrolled rings: x' along the angle, y' along the
/// radius (or its logarithm), in pixels of the unrolled image.
#[derive(Debug)]
struct Polar {
    info: MappingInfo,
    center: [f64; 2],
    inner: f64,
    outer: f64,
    start: f64,
    sweep: f64,
    size: [f64; 2],
    logarithmic: bool,
}

impl PlaneMapping for Polar {
    fn info(&self) -> &MappingInfo {
        &self.info
    }
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        let r = dx.hypot(dy);
        if r == 0.0 || !r.is_finite() {
            return Err(MappingError::new(
                "mapping-singular",
                "the centre has no angle",
            ));
        }
        // The angle past the start in the direction of the sweep, so that
        // the seam lies at the start.
        let turn = ((dy.atan2(dx) - self.start) * self.sweep.signum()).rem_euclid(TAU);
        let radial = if self.logarithmic {
            (r / self.inner).ln() / (self.outer / self.inner).ln()
        } else {
            (r - self.inner) / (self.outer - self.inner)
        };
        Ok([
            turn / self.sweep.abs() * self.size[0],
            radial * self.size[1],
        ])
    }
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let t = p[1] / self.size[1];
        let r = if self.logarithmic {
            self.inner * (self.outer / self.inner).powf(t)
        } else {
            self.inner + t * (self.outer - self.inner)
        };
        if r.is_nan() || r < 0.0 {
            return Err(MappingError::new(
                "mapping-not-invertible",
                "the radius would be negative",
            ));
        }
        let (s, c) = (self.start + p[0] / self.size[0] * self.sweep).sin_cos();
        Ok([self.center[0] + r * c, self.center[1] + r * s])
    }
    fn fingerprint(&self) -> Option<String> {
        let numbers = [
            self.center[0],
            self.center[1],
            self.inner,
            self.outer,
            self.start,
            self.sweep,
            self.size[0],
            self.size[1],
        ];
        Some(format!(
            "polar:{}>{}:{}{}",
            self.info.from,
            self.info.to,
            bits(numbers),
            self.logarithmic
        ))
    }
}

// ------------------------------------------------------------ table value

#[derive(Clone, Debug)]
struct TableValue(Arc<RemapTable>);

impl CustomValue for TableValue {
    fn value_type(&self) -> Type {
        REMAP_TABLE.into()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn display(&self) -> String {
        let g = self.0.grid();
        let [w, h] = self.0.source_size();
        format!(
            "{w} × {h} in {} → {} × {} in {}",
            self.0.info().from,
            g.width,
            g.height,
            self.0.info().to
        )
    }
    fn inspect(&self) -> Vec<(String, Value)> {
        let g = self.0.grid();
        let mut parts = vec![
            ("width".to_owned(), Value::Int(i64::from(g.width))),
            ("height".to_owned(), Value::Int(i64::from(g.height))),
            ("step".to_owned(), Value::Float(g.step[0])),
            ("coverage".to_owned(), Value::Float(self.0.coverage())),
            ("bytes".to_owned(), Value::Int(self.0.bytes() as i64)),
        ];
        if let Some(r) = &self.0.info().reference {
            parts.push(("calibration".to_owned(), Value::from(r.to_string())));
        }
        parts
    }
}

// ---------------------------------------------------------------- helpers

fn mapping(ctx: &ExecContext<'_>) -> Result<MappingValue, NodeError> {
    MappingValue::read(ctx.input_value("mapping")?).cloned()
}

fn check_frame(frame: &str, m: &MappingValue) -> Result<(), NodeError> {
    if frame == m.info().from {
        return Ok(());
    }
    Err(refused(
        "frame-mismatch",
        format!(
            "the geometry is in frame `{frame}` but the mapping starts in `{}`",
            m.info().from
        ),
    ))
}

/// The geometric input `port`, in the frame the mapping starts in.
fn shape<'c>(
    ctx: &'c ExecContext<'_>,
    port: &str,
    m: &MappingValue,
) -> Result<&'c Value, NodeError> {
    let value = ctx.input_value(port)?;
    if let Some(frame) = frame_of(value) {
        check_frame(frame, m)?;
    }
    Ok(value)
}

fn a(p: P) -> [f64; 2] {
    [p.x, p.y]
}
fn p(a: [f64; 2]) -> P {
    P { x: a[0], y: a[1] }
}

/// The outline of points under the mapping, by the node's tolerance and
/// extrapolation inputs.
fn map_all(
    ctx: &ExecContext<'_>,
    m: &MappingValue,
    points: &[P],
    closed: bool,
) -> Result<Vec<P>, NodeError> {
    let tolerance: f64 = ctx.input("tolerance")?;
    if !(tolerance.is_finite() && tolerance > 0.0) {
        return Err(refused(
            "value-out-of-range",
            "the tolerance must be a positive number",
        ));
    }
    let points: Vec<[f64; 2]> = points.iter().map(|q| a(*q)).collect();
    Ok(
        m.map_outline(&points, closed, tolerance, ctx.input("extrapolate")?)?
            .into_iter()
            .map(p)
            .collect(),
    )
}

/// A circle or an ellipse as a conic.
fn conic(value: &Value) -> Result<Conic, NodeError> {
    let center = a(as_p(part(value, "center")?)?);
    if let Ok(r) = number(value, "radius") {
        return Ok(Conic {
            center,
            a: r,
            b: r,
            angle: 0.0,
        });
    }
    let angle = part(value, "angle")?
        .as_quantity()
        .map(|q| q.base_value())
        .ok_or_else(|| NodeError::internal("the ellipse has no angle"))?;
    Ok(Conic {
        center,
        a: number(value, "semi_major").map_err(NodeError::internal)?,
        b: number(value, "semi_minor").map_err(NodeError::internal)?,
        angle,
    })
}

fn node(id: &'static str, name: &str, text: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(text)
        .with_category(CATEGORY)
}
fn mapping_input() -> InputDefinition {
    input(
        "mapping",
        "Mapping",
        MAPPING,
        "A transform, a homography, a pixel size or a calibration. Read forwards: from the \
         frame of what is mapped.",
    )
}
fn extrapolate_input() -> InputDefinition {
    input(
        "extrapolate",
        "Allow Extrapolation",
        core_types::BOOL,
        "Also map positions outside the region the mapping is valid for, instead of failing \
         with outside-calibration. Nothing is known about the error there.",
    )
    .with_default(Literal::Bool(false))
    .advanced()
}
fn tolerance_input() -> InputDefinition {
    input(
        "tolerance",
        "Chord Tolerance",
        core_types::FLOAT,
        "Under a nonlinear mapping straight edges become curves: the result follows them \
         within this distance, in units of the new frame. Not used otherwise.",
    )
    .with_default(Literal::Float(0.001))
    .advanced()
}
fn flag(id: &'static str, name: &str, text: &str, default: bool) -> InputDefinition {
    input(id, name, core_types::BOOL, text).with_default(Literal::Bool(default))
}

// --------------------------------------------------------- mapping algebra

fn algebra(r: &mut Registrar) {
    r.register_node(
        node(
            "std.mapping.compose",
            "Compose Mappings",
            "First, then Second. Fails with frame-mismatch unless First ends in the frame \
             where Second starts. The unit of the result is Second's, or First's when Second \
             only moves and turns.",
        )
        .with_input(input("first", "First", MAPPING, "Applied first."))
        .with_input(input("second", "Second", MAPPING, "Applied to its result."))
        .with_output(output(
            "mapping",
            "Mapping",
            MAPPING,
            "Both, one after the other.",
        )),
        stateless(|ctx| {
            let first = MappingValue::read(ctx.input_value("first")?)?;
            let both = first.then(MappingValue::read(ctx.input_value("second")?)?)?;
            ctx.set_output("mapping", both.into_value())
        }),
    );
    r.register_node(
        node(
            "std.mapping.invert",
            "Invert Mapping",
            "The mapping read backwards, for example from the measurement plane into the raw \
             image, through the lens distortion. Positions whose source lies outside the \
             original's valid region fail.",
        )
        .with_input(mapping_input())
        .with_output(output(
            "inverse",
            "Inverse",
            MAPPING,
            "From `to` to `from`.",
        )),
        stateless(|ctx| ctx.set_output("inverse", mapping(ctx)?.inverse().into_value())),
    );
    r.register_node(
        node(
            "std.mapping.info",
            "Mapping Info",
            "What is known about a mapping: its frames, what it does to geometry, its unit, \
             its valid region and the calibration it comes from.",
        )
        .with_input(mapping_input())
        .with_output(output(
            "from",
            "From",
            core_types::STRING,
            "The frame it starts in.",
        ))
        .with_output(output(
            "to",
            "To",
            core_types::STRING,
            "The frame it leads to.",
        ))
        .with_output(output(
            "class",
            "Class",
            core_types::STRING,
            "translation, rigid, similarity, affine, projective or nonlinear.",
        ))
        .with_output(output(
            "physical",
            "Physical",
            core_types::BOOL,
            "Its results are physical coordinates.",
        ))
        .with_output(output(
            "unit",
            "Unit",
            core_types::STRING,
            "The unit of its results; empty when not physical.",
        ))
        .with_output(output(
            "valid_region",
            "Valid Region",
            Type::optional(POLYGON.into()),
            "Where it is valid, in the frame it starts in; none when not limited.",
        ))
        .with_output(output(
            "calibration",
            "Calibration",
            core_types::STRING,
            "identity@version; empty for a mapping that is no calibration.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let info = m.info();
            ctx.set_output("from", info.from.as_str())?;
            ctx.set_output("to", info.to.as_str())?;
            ctx.set_output("class", info.class.as_str())?;
            ctx.set_output("physical", info.metres_per_unit.is_some())?;
            ctx.set_output("unit", info.unit.as_str())?;
            let region = match &info.domain {
                Some(d) => {
                    let corners: Vec<P> = d.iter().map(|q| p(*q)).collect();
                    Value::some(polygon_value(&corners, &info.from)?)
                }
                None => Value::none(POLYGON.into()),
            };
            ctx.set_output("valid_region", region)?;
            let reference = info.reference.as_ref().map(ToString::to_string);
            ctx.set_output("calibration", reference.unwrap_or_default().as_str())
        }),
    );
    r.register_node(
        node(
            "std.mapping.local_scale",
            "Local Scale",
            "What the mapping does in the neighbourhood of a position, from its Jacobian: how \
             much it enlarges lengths and areas there. One scale for a whole image is right \
             only for a similarity.",
        )
        .with_input(mapping_input())
        .with_input(input(
            "at",
            "At",
            POINT,
            "Where, in the frame it starts in.",
        ))
        .with_input(extrapolate_input())
        .with_output(output(
            "largest",
            "Largest Scale",
            core_types::FLOAT,
            "New units per old unit in the direction it enlarges most.",
        ))
        .with_output(output(
            "smallest",
            "Smallest Scale",
            core_types::FLOAT,
            "In the direction it enlarges least.",
        ))
        .with_output(output(
            "area_factor",
            "Area Factor",
            core_types::FLOAT,
            "New square units per old square unit.",
        ))
        .with_output(output(
            "mirrored",
            "Mirrored",
            core_types::BOOL,
            "The mapping reverses orientation.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let at = a(as_p(shape(ctx, "at", &m)?)?);
            m.map_position(at, ctx.input("extrapolate")?)?;
            let [[a, b], [c, d]] = m.0.jacobian(at)?;
            let det = a * d - b * c;
            // The singular values of a 2 × 2 matrix.
            let (e, f) = ((a + d).hypot(c - b) / 2.0, (a - d).hypot(b + c) / 2.0);
            ctx.set_output("largest", e + f)?;
            ctx.set_output("smallest", (e - f).abs())?;
            ctx.set_output("area_factor", det.abs())?;
            ctx.set_output("mirrored", det < 0.0)
        }),
    );
    r.register_node(
        node(
            "std.mapping.polar",
            "Polar Mapping",
            "Unrolls rings around a centre: x along the angle, y along the radius, in pixels \
             of the unrolled image. Angles go from the x axis towards the y axis (clockwise on \
             screen in an image). Resample Image with it, find something in the unrolled \
             image and map it back with Invert Mapping.",
        )
        .with_input(input("center", "Center", POINT, "The centre of the rings."))
        .with_input(input(
            "inner_radius",
            "Inner Radius",
            core_types::FLOAT,
            "The radius of the first row, at least 0 (above 0 when logarithmic).",
        ))
        .with_input(input(
            "outer_radius",
            "Outer Radius",
            core_types::FLOAT,
            "The radius after the last row, larger than the inner one.",
        ))
        .with_input(degrees(
            "start",
            "Start Angle",
            "The angle of the first column.",
            0.0,
        ))
        .with_input(degrees(
            "sweep",
            "Sweep",
            "The angle all columns cover, up to a full turn; negative: the other way round.",
            360.0,
        ))
        .with_input(size_input(
            "width",
            "Width",
            "Columns along the angle.",
            720,
        ))
        .with_input(size_input("height", "Height", "Rows along the radius.", 64))
        .with_input(
            flag(
                "logarithmic",
                "Logarithmic",
                "Rows follow the logarithm of the radius: a change of scale becomes a shift.",
                false,
            )
            .advanced(),
        )
        .with_input(
            input(
                "to",
                "New Frame",
                core_types::STRING,
                "Names the unrolled frame.",
            )
            .with_default(Literal::String("polar".into()))
            .advanced(),
        )
        .with_output(output(
            "mapping",
            "Mapping",
            MAPPING,
            "Into the unrolled frame: column 0 at the start angle, row 0 at the inner radius.",
        )),
        stateless(|ctx| {
            let m = polar(ctx)?;
            ctx.set_output("mapping", MappingValue::new(m).into_value())
        }),
    );
}

fn degrees(id: &'static str, name: &str, text: &str, value: f64) -> InputDefinition {
    input(id, name, ANGLE, text).with_default(Literal::Map(
        [
            ("value".to_owned(), Literal::Float(value)),
            ("unit".to_owned(), Literal::String("deg".into())),
        ]
        .into(),
    ))
}

fn size_input(id: &'static str, name: &str, text: &str, default: i64) -> InputDefinition {
    input(id, name, core_types::INT, text)
        .with_default(Literal::Int(default))
        .with_range(Some(1.0), Some(65_536.0))
}

fn pixels(ctx: &ExecContext<'_>, port: &str) -> Result<u32, NodeError> {
    let v: i64 = ctx.input(port)?;
    u32::try_from(v)
        .ok()
        .filter(|v| (1..=65_536).contains(v))
        .ok_or_else(|| refused("invalid-size", format!("`{port}` is {v}")))
}

fn polar(ctx: &ExecContext<'_>) -> Result<Polar, NodeError> {
    let center = ctx.input_value("center")?;
    let (inner, outer): (f64, f64) = (ctx.input("inner_radius")?, ctx.input("outer_radius")?);
    let logarithmic: bool = ctx.input("logarithmic")?;
    let (start, sweep) = (input_radians(ctx, "start")?, input_radians(ctx, "sweep")?);
    let low = if logarithmic {
        inner > 0.0
    } else {
        inner >= 0.0
    };
    if !(low && outer.is_finite() && outer > inner) {
        return Err(refused(
            "value-out-of-range",
            format!("rings from radius {inner} to {outer}"),
        ));
    }
    if !(start.is_finite() && sweep != 0.0 && sweep.abs() <= TAU * (1.0 + 1e-12)) {
        return Err(refused(
            "value-out-of-range",
            "the sweep must not be zero and not exceed a full turn",
        ));
    }
    let to = ctx.input::<Arc<str>>("to")?;
    check_frame_name(&to).map_err(|e| refused("invalid-frame-name", e))?;
    Ok(Polar {
        info: MappingInfo {
            model: if logarithmic { "log-polar" } else { "polar" }.into(),
            ..MappingInfo::new(
                frame_of(center).unwrap_or_default(),
                &*to,
                MappingClass::Nonlinear,
            )
        },
        center: a(as_p(center)?),
        inner,
        outer,
        start,
        sweep,
        size: [
            f64::from(pixels(ctx, "width")?),
            f64::from(pixels(ctx, "height")?),
        ],
        logarithmic,
    })
}

// -------------------------------------------------------- points and lines

fn points(r: &mut Registrar) {
    r.register_node(
        node(
            "std.mapping.map_point",
            "Map Point",
            "The position of a point in the frame the mapping leads to. Fails with \
             outside-calibration outside the region the mapping is valid for, rather than \
             giving a plausible position.",
        )
        .with_input(mapping_input())
        .with_input(input(
            "point",
            "Point",
            POINT,
            "In the frame the mapping starts in.",
        ))
        .with_input(extrapolate_input())
        .with_output(output("point", "Point", POINT, "In the frame it leads to."))
        .with_output(output(
            "extrapolated",
            "Extrapolated",
            core_types::BOOL,
            "The point lies outside the valid region.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let q = a(as_p(shape(ctx, "point", &m)?)?);
            let mapped = m.map_position(q, ctx.input("extrapolate")?)?;
            ctx.set_output("point", point(p(mapped), &m.info().to)?)?;
            ctx.set_output("extrapolated", !m.info().contains(q))
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_points",
            "Map Points",
            "Maps a list of points, such as measured edge points: fit the mapped points to \
             measure in the new frame. One point outside the valid region fails the list, \
             unless such points are to be dropped; then their number is given.",
        )
        .with_input(mapping_input())
        .with_input(input(
            "points",
            "Points",
            Type::list(POINT.into()),
            "In one frame.",
        ))
        .with_input(extrapolate_input())
        .with_input(
            flag(
                "drop_outside",
                "Drop Outside",
                "Leave out points that cannot be mapped and count them.",
                false,
            )
            .advanced(),
        )
        .with_output(output(
            "points",
            "Points",
            Type::list(POINT.into()),
            "Mapped, in order.",
        ))
        .with_output(output(
            "dropped",
            "Dropped",
            core_types::INT,
            "Points left out.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let list = shape(ctx, "points", &m)?
                .as_list()
                .ok_or_else(|| NodeError::internal("not a list of points"))?;
            let extrapolate: bool = ctx.input("extrapolate")?;
            let drop: bool = ctx.input("drop_outside")?;
            let points = list_xy(list)?;
            let mut out = Vec::with_capacity(points.len());
            for q in &points {
                match m.map_position(a(*q), extrapolate) {
                    Ok(q) => out.push(p(q)),
                    Err(_) if drop => {}
                    Err(e) => return Err(e.into()),
                }
            }
            let dropped = points.len() - out.len();
            ctx.set_output("points", xy_list(POINT, &out, &m.info().to)?)?;
            ctx.set_output("dropped", dropped as i64)
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_vector",
            "Map Vector",
            "A displacement in the new frame. Only up to an affine mapping is it the same \
             everywhere: under perspective or distortion it depends on the position and this \
             fails with mapping-position-dependent; map the two end points instead.",
        )
        .with_input(mapping_input())
        .with_input(input("vector", "Vector", VECTOR, "The displacement."))
        .with_output(output("vector", "Vector", VECTOR, "In the new frame.")),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let v = as_p(shape(ctx, "vector", &m)?)?;
            let Some(h) =
                m.0.matrix()
                    .filter(|_| m.info().class <= MappingClass::Affine)
            else {
                return Err(refused(
                    "mapping-position-dependent",
                    format!(
                        "a {} mapping turns a vector differently at every position; map its \
                         end points",
                        m.info().class
                    ),
                ));
            };
            let mapped = P {
                x: (h[0] * v.x + h[1] * v.y) / h[8],
                y: (h[3] * v.x + h[4] * v.y) / h[8],
            };
            ctx.set_output("vector", xy(VECTOR, mapped, &m.info().to)?)
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_segment",
            "Map Segment",
            "The images of the end points and of what lies between them.",
        )
        .with_input(mapping_input())
        .with_input(input("segment", "Segment", SEGMENT, "The segment."))
        .with_input(tolerance_input())
        .with_input(extrapolate_input())
        .with_output(output(
            "segment",
            "Segment",
            SEGMENT,
            "Between the mapped end points: the chord when Straight is false.",
        ))
        .with_output(output(
            "path",
            "Path",
            Type::list(POINT.into()),
            "The mapped segment itself; more than two points where it bends.",
        ))
        .with_output(output(
            "straight",
            "Straight",
            core_types::BOOL,
            "The mapped segment is a segment (within the tolerance).",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let value = shape(ctx, "segment", &m)?;
            let ends = [as_p(part(value, "start")?)?, as_p(part(value, "end")?)?];
            let path = map_all(ctx, &m, &ends, false)?;
            let frame = &m.info().to;
            let last = path[path.len() - 1];
            let segment = Value::structure(
                SEGMENT,
                vec![
                    (FieldId::from_static("start"), point(path[0], frame)?),
                    (FieldId::from_static("end"), point(last, frame)?),
                ],
            );
            ctx.set_output("segment", segment)?;
            ctx.set_output("path", xy_list(POINT, &path, frame)?)?;
            ctx.set_output("straight", path.len() == 2)
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_line",
            "Map Line",
            "The image of an infinite line: exact up to a projective mapping. A nonlinear \
             mapping bends it and fails with mapping-nonlinear: map a segment, or points and \
             fit a line.",
        )
        .with_input(mapping_input())
        .with_input(input("line", "Line", LINE, "The line."))
        .with_output(output(
            "line",
            "Line",
            LINE,
            "In the new frame, unit direction.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let value = shape(ctx, "line", &m)?;
            let h = m.0.matrix().ok_or_else(|| {
                refused(
                    "mapping-nonlinear",
                    "a nonlinear mapping bends a line: map points of it and fit a line",
                )
            })?;
            let origin = as_p(part(value, "origin")?)?;
            let d = as_p(part(value, "direction")?)?;
            let q = m.map_within(a(origin))?;
            // The derivative along the line at its origin: the image is
            // straight, so it points along it.
            let w = h[6] * origin.x + h[7] * origin.y + h[8];
            let dw = h[6] * d.x + h[7] * d.y;
            let v = P {
                x: (h[0] * d.x + h[1] * d.y - q[0] * dw) / w,
                y: (h[3] * d.x + h[4] * d.y - q[1] * dw) / w,
            };
            let n = v.norm();
            if !(n > 0.0 && n.is_finite()) {
                return Err(refused("mapping-singular", "the line collapses to a point"));
            }
            let line = line_value(p(q), v.scale(1.0 / n), &m.info().to)?;
            ctx.set_output("line", line)
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_pose",
            "Map Pose",
            "A component's pose (a Transform from the part to the image) in the frame the \
             mapping leads to: its position, and its direction at that position. With Rigid \
             the part keeps its size, as a part drawn in millimetres does on a plane in \
             millimetres.",
        )
        .with_input(mapping_input())
        .with_input(input(
            "pose",
            "Pose",
            TRANSFORM,
            "From the part's frame to the frame the mapping starts in.",
        ))
        .with_input(flag(
            "rigid",
            "Rigid",
            "The result has scale 1: the part and the new frame are in one unit.",
            true,
        ))
        .with_input(extrapolate_input())
        .with_output(output(
            "pose",
            "Pose",
            TRANSFORM,
            "From the part's frame to the new frame.",
        ))
        .with_output(output(
            "exact",
            "Exact",
            core_types::BOOL,
            "False under a mapping that shears or is not linear: the pose is then that of the \
             mapping's linearisation at the position.",
        )),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let mut t = Tf::input(ctx, "pose")?;
            check_frame(&t.to, &m)?;
            let at = [t.x, t.y];
            let q = m.map_position(at, ctx.input("extrapolate")?)?;
            let j = m.0.jacobian(at)?;
            if j[0][0] * j[1][1] - j[0][1] * j[1][0] <= 0.0 {
                return Err(refused(
                    "mapping-mirrored",
                    "the mapping mirrors: a pose (a turn and a shift) has no image under it",
                ));
            }
            let (s, c) = t.theta.sin_cos();
            let (dx, dy) = (j[0][0] * c + j[0][1] * s, j[1][0] * c + j[1][1] * s);
            t.to = m.info().to.clone();
            [t.x, t.y] = q;
            t.theta = dy.atan2(dx);
            t.scale = if ctx.input("rigid")? {
                1.0
            } else {
                t.scale * dx.hypot(dy)
            };
            ctx.set_output("pose", t.value()?)?;
            ctx.set_output("exact", m.info().class <= MappingClass::Similarity)
        }),
    );
}

// ----------------------------------------------------------------- shapes

fn shapes(r: &mut Registrar) {
    for (id, name, ty, port, text) in [
        (
            "std.mapping.map_circle",
            "Map Circle",
            CIRCLE,
            "circle",
            "The image of a circle: an ellipse up to a projective mapping (a circle only \
             under a similarity). The centre of that ellipse is not the image of the circle's \
             centre under perspective.",
        ),
        (
            "std.mapping.map_ellipse",
            "Map Ellipse",
            ELLIPSE,
            "ellipse",
            "The image of an ellipse: an ellipse up to a projective mapping.",
        ),
    ] {
        r.register_node(
            node(
                id,
                name,
                &format!(
                    "{text} Under a nonlinear mapping it is an outline only. This maps the \
                     shape that was fitted; mapping the edge points and fitting them again is \
                     another operation with another result."
                ),
            )
            .with_input(mapping_input())
            .with_input(input(port, name, ty, "The shape."))
            .with_input(tolerance_input())
            .with_input(extrapolate_input())
            .with_output(output(
                "ellipse",
                "Ellipse",
                Type::optional(ELLIPSE.into()),
                "The exact image; none under a nonlinear mapping.",
            ))
            .with_output(output(
                "outline",
                "Outline",
                POLYGON,
                "A polygon along the image, within the tolerance under a nonlinear mapping.",
            )),
            stateless(move |ctx| {
                let m = mapping(ctx)?;
                let conic = conic(shape(ctx, port, &m)?)?;
                let ring: Vec<P> = (0..256)
                    .map(|i| p(conic.at(f64::from(i) * TAU / 256.0)))
                    .collect();
                let outline = map_all(ctx, &m, &ring, true)?;
                let frame = &m.info().to;
                let ellipse = match m.0.matrix() {
                    Some(h) => {
                        let e = conic.mapped(&h)?;
                        let model = Model::Ellipse {
                            x: e.center[0],
                            y: e.center[1],
                            a: e.a,
                            b: e.b,
                            angle: e.angle,
                        };
                        Value::some(model_value(&model, frame))
                    }
                    None => Value::none(ELLIPSE.into()),
                };
                ctx.set_output("ellipse", ellipse)?;
                ctx.set_output("outline", polygon_value(&outline, frame)?)
            }),
        );
    }
    r.register_node(
        node(
            "std.mapping.map_polygon",
            "Map Polygon",
            "The image of a polygon: exact up to a projective mapping; under a nonlinear one \
             its edges are subdivided to follow the curves. A rectangle's image is a polygon.",
        )
        .with_input(mapping_input())
        .with_input(input("polygon", "Polygon", POLYGON, "The polygon."))
        .with_input(tolerance_input())
        .with_input(extrapolate_input())
        .with_output(output("polygon", "Polygon", POLYGON, "In the new frame.")),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let vertices = part(shape(ctx, "polygon", &m)?, "vertices")?
                .as_list()
                .ok_or_else(|| NodeError::internal("not a polygon"))?;
            let out = map_all(ctx, &m, &list_xy(vertices)?, true)?;
            ctx.set_output("polygon", polygon_value(&out, &m.info().to)?)
        }),
    );
    r.register_node(
        node(
            "std.mapping.map_region",
            "Map Region",
            "The image of a region with its holes, contour by contour: a region defined in \
             millimetres on the plane into the raw image (with an inverted calibration), or a \
             measured region onto the plane.",
        )
        .with_input(mapping_input())
        .with_input(input(
            "region",
            "Region",
            REGION,
            "The region, a rectangle, a circle…",
        ))
        .with_input(tolerance_input())
        .with_input(extrapolate_input())
        .with_output(output("region", "Region", REGION, "In the new frame.")),
        stateless(|ctx| {
            let m = mapping(ctx)?;
            let region = Region::read(ctx.input_value("region")?).map_err(NodeError::internal)?;
            check_frame(&region.frame, &m)?;
            let mapped = Region {
                frame: m.info().to.clone(),
                contours: region
                    .contours
                    .iter()
                    .map(|c| map_all(ctx, &m, c, true))
                    .collect::<Result<_, _>>()?,
            };
            ctx.set_output("region", mapped.value()?)
        }),
    );
}

// ----------------------------------------------------------------- images

fn grid_inputs(definition: NodeDefinition) -> NodeDefinition {
    let number = |id: &'static str, name: &str, text: &str, default: f64| {
        input(id, name, core_types::FLOAT, text).with_default(Literal::Float(default))
    };
    definition
        .with_input(size_input("width", "Width", "Columns of the result.", 640))
        .with_input(size_input("height", "Height", "Rows of the result.", 480))
        .with_input(number(
            "origin_x",
            "Origin X",
            "The position of the left edge of the result in the new frame.",
            0.0,
        ))
        .with_input(number(
            "origin_y",
            "Origin Y",
            "The position of its top edge.",
            0.0,
        ))
        .with_input(number(
            "step",
            "Units per Pixel",
            "How much of the new frame one pixel of the result shows. Finer than the source \
             resolves adds pixels, not detail.",
            1.0,
        ))
}

fn grid(ctx: &ExecContext<'_>) -> Result<RemapGrid, NodeError> {
    let step: f64 = ctx.input("step")?;
    Ok(RemapGrid {
        origin: [ctx.input("origin_x")?, ctx.input("origin_y")?],
        step: [step, step],
        width: pixels(ctx, "width")?,
        height: pixels(ctx, "height")?,
    })
}

/// The sampling inputs and the outputs of a node that resamples.
fn resampling(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            input(
                "interpolation",
                "Interpolation",
                INTERPOLATION,
                "Bilinear for images and continuous maps, nearest for masks and labels.",
            )
            .with_default(Literal::String("bilinear".into())),
        )
        .with_input(
            input(
                "fill",
                "Fill",
                core_types::FLOAT,
                "The value where the result shows no source; a float field gets NaN. Use the \
                 mask, not the value, to tell such pixels.",
            )
            .with_default(Literal::Float(0.0))
            .advanced(),
        )
        .with_output(output(
            "image",
            "Image",
            core_types::IMAGE,
            "In the frame the mapping leads to, with its physical pixel size when that frame \
             is physical.",
        ))
        .with_output(output(
            "mask",
            "Valid Pixels",
            core_types::IMAGE,
            "255 where the result shows the source, 0 elsewhere.",
        ))
}

fn fill_from(
    ctx: &mut ExecContext<'_>,
    table: &RemapTable,
    image: &Image,
) -> Result<(), NodeError> {
    let how = Interpolation::from_name(ctx.input_variant("interpolation")?)
        .unwrap_or(Interpolation::Bilinear);
    let (out, mask) = table.apply(image, how, ctx.input("fill")?, ctx.cancellation())?;
    ctx.set_output("image", out)?;
    ctx.set_output("mask", mask)
}

fn table_for(ctx: &ExecContext<'_>, image: &Image) -> Result<Arc<RemapTable>, NodeError> {
    let (table, _) =
        RemapCache::shared().table(&mapping(ctx)?, grid(ctx)?, image, ctx.cancellation())?;
    Ok(table)
}

fn images(r: &mut Registrar) {
    r.register_node(
        resampling(grid_inputs(
            node(
                "std.image.warp",
                "Resample Image",
                "The image seen in the frame a mapping leads to: undistorted, rectified onto a \
                 plane, unrolled. The lookup table is kept and reused for the next image of \
                 the same size and calibration. To measure, mapping the measured points is \
                 usually more accurate than measuring in a resampled image.",
            )
            .with_input(input("image", "Image", core_types::IMAGE, "The image."))
            .with_input(mapping_input()),
        )),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            let table = table_for(ctx, &image)?;
            fill_from(ctx, &table, &image)
        }),
    );
    r.register_node(
        grid_inputs(
            node(
                "std.image.remap_table",
                "Make Remap Table",
                "Computes where every pixel of a result comes from, for images of the size and \
                 placement of the one given. Apply it with Apply Remap Table, to several \
                 images of one moment for example.",
            )
            .with_input(input(
                "like",
                "Like",
                core_types::IMAGE,
                "An image of the size and placement the table is for.",
            ))
            .with_input(mapping_input()),
        )
        .with_output(output("table", "Table", REMAP_TABLE, "The lookup table."))
        .with_output(output(
            "coverage",
            "Coverage",
            core_types::FLOAT,
            "The share of result pixels that show the source.",
        )),
        stateless(|ctx| {
            let table = table_for(ctx, &ctx.input("like")?)?;
            ctx.set_output("coverage", table.coverage())?;
            ctx.set_output("table", Value::custom(TableValue(table)))
        }),
    );
    r.register_node(
        resampling(
            node(
                "std.image.remap",
                "Apply Remap Table",
                "Fills the table's grid from an image. Fails with remap-mismatch for an image \
                 of another size or placement than the table was made for.",
            )
            .with_input(input("image", "Image", core_types::IMAGE, "The image."))
            .with_input(input(
                "table",
                "Table",
                REMAP_TABLE,
                "From Make Remap Table.",
            )),
        ),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            let table = ctx
                .input_value("table")?
                .downcast_ref::<TableValue>()
                .ok_or_else(|| NodeError::internal("not a remap table"))?
                .0
                .clone();
            fill_from(ctx, &table, &image)
        }),
    );
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::new(
        MAPPING,
        "Mapping",
        "How positions of one frame become positions of another, there and back: a transform, \
         a homography, a pixel size, a calibrated camera or a model of an extension. Knows its \
         unit, the region it is valid for and the calibration it comes from.",
    ));
    r.register_type(TypeDefinition::new(
        REMAP_TABLE,
        "Remap Table",
        "Where every pixel of a resampled image comes from, for source images of one size and \
         placement.",
    ));
    r.register_conversion(TRANSFORM, MAPPING, true, |value: &Value| {
        let t = Tf::read(value).map_err(NodeError::internal)?;
        of_homography(Affine::from_similarity(&t).homography())
    });
    r.register_conversion(AFFINE, MAPPING, true, |value: &Value| {
        of_homography(
            Affine::read(value)
                .map_err(NodeError::internal)?
                .homography(),
        )
    });
    r.register_conversion(HOMOGRAPHY, MAPPING, true, |value: &Value| {
        of_homography(Homography::read(value).map_err(NodeError::internal)?)
    });
    r.register_conversion(CALIBRATION, MAPPING, true, from_calibration);
    algebra(r);
    points(r);
    shapes(r);
    images(r);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{output as out, registry, render, run_node};

    fn pt(x: f64, y: f64, frame: &str) -> Value {
        point(P { x, y }, frame).unwrap()
    }
    fn homography(h: [f64; 9]) -> Value {
        of_homography(Homography {
            from: "image".into(),
            to: "plane".into(),
            h,
        })
        .unwrap()
    }
    #[track_caller]
    fn near(value: &Value, x: f64, y: f64, eps: f64) {
        let q = as_p(value).unwrap();
        assert!(
            (q.x - x).abs() < eps && (q.y - y).abs() < eps,
            "{q:?} is not ({x}, {y})"
        );
    }
    fn code(node: &'static str, inputs: &[(&'static str, Value)]) -> String {
        run_node(node, inputs).unwrap_err().code.unwrap_or_default()
    }
    const PERSPECTIVE: [f64; 9] = [1., 0., 0., 0., 1., 0., 1e-3, 0., 1.];

    #[test]
    fn everything_that_places_converts_and_a_pixel_size_is_physical() {
        let registry = registry();
        for from in [TRANSFORM, AFFINE, HOMOGRAPHY, CALIBRATION] {
            assert!(registry.conversion(&from, &MAPPING).unwrap().implicit);
        }
        let literal: Literal = serde_json::from_str(
            r#"{"pixel_size": {"value": 20, "unit": "um"}, "id": "station-1", "version": 3}"#,
        )
        .unwrap();
        let c = registry
            .value_from_literal(&literal, &CALIBRATION.into())
            .unwrap();
        let m = registry
            .conversion(&CALIBRATION, &MAPPING)
            .unwrap()
            .apply(&c)
            .unwrap();
        let o = run_node("std.mapping.info", &[("mapping", m.clone())]).unwrap();
        assert!(matches!(out(&o, "physical"), Value::Bool(true)));
        assert_eq!(format!("{:?}", out(&o, "unit")), r#"String("um")"#);
        assert_eq!(
            format!("{:?}", out(&o, "calibration")),
            r#"String("station-1@3")"#
        );
        let inputs = [("mapping", m), ("point", pt(10.0, 5.0, "image"))];
        let o = run_node("std.mapping.map_point", &inputs).unwrap();
        near(&out(&o, "point"), 200.0, 100.0, 1e-9);
        assert_eq!(frame_of(&out(&o, "point")), Some("image.plane"));
    }

    #[test]
    fn a_vector_has_no_single_image_under_perspective() {
        let v = xy(VECTOR, P { x: 1.0, y: 2.0 }, "image").unwrap();
        let affine = homography([2., 0., 5., 0., 3., 7., 0., 0., 1.]);
        let o = run_node(
            "std.mapping.map_vector",
            &[("mapping", affine), ("vector", v.clone())],
        )
        .unwrap();
        near(&out(&o, "vector"), 2.0, 6.0, 1e-12);
        assert_eq!(
            code(
                "std.mapping.map_vector",
                &[("mapping", homography(PERSPECTIVE)), ("vector", v)]
            ),
            "mapping-position-dependent"
        );
        assert_eq!(
            code(
                "std.mapping.map_point",
                &[
                    ("mapping", homography(PERSPECTIVE)),
                    ("point", pt(0.0, 0.0, "other"))
                ]
            ),
            "frame-mismatch"
        );
    }

    #[test]
    fn a_line_and_a_circle_keep_the_points_they_pass_through() {
        let m = homography([1.1, 0.2, 3., -0.1, 0.9, 4., 1e-3, 2e-3, 1.]);
        let map = |x: f64, y: f64| MappingValue::read(&m).unwrap().0.map([x, y]).unwrap();
        let line = line_value(P { x: 10.0, y: 20.0 }, P { x: 3.0, y: 4.0 }, "image").unwrap();
        let o = run_node(
            "std.mapping.map_line",
            &[("mapping", m.clone()), ("line", line)],
        )
        .unwrap();
        let line = out(&o, "line");
        let origin = as_p(part(&line, "origin").unwrap()).unwrap();
        let direction = as_p(part(&line, "direction").unwrap()).unwrap();
        let other = p(map(10.0 + 30.0, 20.0 + 40.0));
        assert!(direction.cross(other.sub(origin)).abs() < 1e-9);
        let circle = crate::geometry::circle_value(P { x: 50.0, y: 40.0 }, 10.0, "image").unwrap();
        let o = run_node(
            "std.mapping.map_circle",
            &[("mapping", m.clone()), ("circle", circle)],
        )
        .unwrap();
        let Value::Optional(e) = out(&o, "ellipse") else {
            panic!()
        };
        let e = conic(e.value().unwrap()).unwrap();
        let model = Model::Ellipse {
            x: e.center[0],
            y: e.center[1],
            a: e.a,
            b: e.b,
            angle: e.angle,
        };
        for t in [0.3f64, 1.9, 4.0] {
            let q = map(50.0 + 10.0 * t.cos(), 40.0 + 10.0 * t.sin());
            assert!(model.residual(q[0], q[1]).abs() < 1e-9);
        }
    }

    #[test]
    fn a_pose_turns_with_the_mapping_and_stays_rigid_when_asked() {
        // A quarter turn and 0.1 mm per pixel.
        let m = homography([0., -0.1, 5., 0.1, 0., 2., 0., 0., 1.]);
        let pose = Tf {
            from: "part".into(),
            to: "image".into(),
            x: 100.0,
            y: 50.0,
            theta: 0.0,
            scale: 2.0,
        };
        let inputs = |rigid| {
            [
                ("mapping", m.clone()),
                ("pose", pose.value().unwrap()),
                ("rigid", Value::Bool(rigid)),
            ]
        };
        let o = run_node("std.mapping.map_pose", &inputs(true)).unwrap();
        let t = Tf::read(&out(&o, "pose")).unwrap();
        assert!((t.x - 0.0).abs() < 1e-12 && (t.y - 12.0).abs() < 1e-12);
        assert!((t.theta - TAU / 4.0).abs() < 1e-12 && t.scale == 1.0);
        assert!(matches!(out(&o, "exact"), Value::Bool(true)));
        let o = run_node("std.mapping.map_pose", &inputs(false)).unwrap();
        assert!((Tf::read(&out(&o, "pose")).unwrap().scale - 0.2).abs() < 1e-12);
    }

    fn polar_inputs(sweep: f64) -> Vec<(&'static str, Value)> {
        let angle = |v: f64| crate::quantities::angle_value(v);
        vec![
            ("center", pt(50.0, 50.0, "image")),
            ("inner_radius", Value::Float(10.0)),
            ("outer_radius", Value::Float(40.0)),
            ("start", angle(0.0)),
            ("sweep", angle(sweep)),
            ("width", Value::Int(360)),
            ("height", Value::Int(60)),
        ]
    }

    #[test]
    fn unrolling_puts_angles_on_x_and_radii_on_y_and_goes_back() {
        let o = run_node("std.mapping.polar", &polar_inputs(TAU)).unwrap();
        let m = out(&o, "mapping");
        let at = |x: f64, y: f64| {
            let o = run_node(
                "std.mapping.map_point",
                &[("mapping", m.clone()), ("point", pt(x, y, "image"))],
            )
            .unwrap();
            out(&o, "point")
        };
        near(&at(70.0, 50.0), 0.0, 20.0, 1e-9);
        // Straight down in the image is a quarter turn.
        near(&at(50.0, 75.0), 90.0, 30.0, 1e-9);
        // Just before the seam: the last column, not a negative one.
        assert!(as_p(&at(70.0, 49.9)).unwrap().x > 359.0);
        assert_eq!(
            code(
                "std.mapping.map_point",
                &[("mapping", m.clone()), ("point", pt(50.0, 50.0, "image"))]
            ),
            "mapping-singular"
        );
        let back = run_node("std.mapping.invert", &[("mapping", m)]).unwrap();
        let o = run_node(
            "std.mapping.map_point",
            &[
                ("mapping", out(&back, "inverse")),
                ("point", pt(90.0, 30.0, "polar")),
            ],
        )
        .unwrap();
        near(&out(&o, "point"), 50.0, 75.0, 1e-9);
        // The other way round, a quarter turn is three quarters along.
        let o = run_node("std.mapping.polar", &polar_inputs(-TAU)).unwrap();
        let o = run_node(
            "std.mapping.map_point",
            &[
                ("mapping", out(&o, "mapping")),
                ("point", pt(50.0, 75.0, "image")),
            ],
        )
        .unwrap();
        near(&out(&o, "point"), 270.0, 30.0, 1e-9);
    }

    #[test]
    fn an_unrolled_disc_has_a_straight_edge_at_its_radius() {
        let disc = render(100, 100, 0.0, 200.0, |x, y| {
            (x - 50.0).hypot(y - 50.0) < 25.0
        });
        let o = run_node("std.mapping.polar", &polar_inputs(TAU)).unwrap();
        let mut inputs = vec![
            ("image", Value::Image(disc)),
            ("mapping", out(&o, "mapping")),
            ("width", Value::Int(360)),
            ("height", Value::Int(60)),
        ];
        let o = run_node("std.image.warp", &inputs).unwrap();
        let (Value::Image(image), Value::Image(mask)) = (out(&o, "image"), out(&o, "mask")) else {
            panic!()
        };
        assert_eq!(image.frame(), "polar");
        assert!(mask.data().iter().all(|v| *v == 255));
        // Two rows per pixel of radius from 10: the edge at row 30.
        for x in [0, 45, 133, 200, 359] {
            assert!(image.row(26)[x] > 190 && image.row(33)[x] < 10, "{x}");
        }
        // The same through an explicit table.
        inputs[0].0 = "like";
        let table = run_node("std.image.remap_table", &inputs).unwrap();
        let applied = run_node(
            "std.image.remap",
            &[
                ("image", inputs[0].1.clone()),
                ("table", out(&table, "table")),
            ],
        )
        .unwrap();
        let Value::Image(second) = out(&applied, "image") else {
            panic!()
        };
        assert_eq!(second.data(), image.data());
    }

    #[test]
    fn a_region_keeps_its_hole_under_perspective() {
        let square = |a: f64, b: f64| {
            vec![
                P { x: a, y: a },
                P { x: b, y: a },
                P { x: b, y: b },
                P { x: a, y: b },
            ]
        };
        let region = Region {
            frame: "image".into(),
            contours: vec![square(0.0, 100.0), square(40.0, 60.0)],
        };
        let o = run_node(
            "std.mapping.map_region",
            &[
                (
                    "mapping",
                    homography([0.5, 0., 0., 0., 0.5, 0., 0., 0., 1.]),
                ),
                ("region", region.value().unwrap()),
            ],
        )
        .unwrap();
        let mapped = Region::read(&out(&o, "region")).unwrap();
        assert!((mapped.area() - (10_000.0 - 400.0) / 4.0).abs() < 1e-9);
        assert_eq!(mapped.frame, "plane");
    }
}
