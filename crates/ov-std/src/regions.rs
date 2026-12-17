//! Regions of interest.
//!
//! A `std.region` is a set of closed contours in one frame, filled by the
//! even-odd rule: a point is inside when a ray from it crosses the contours
//! an odd number of times, so a contour inside another cuts a hole (an
//! annulus is two circles). Every std shape that bounds an area converts to
//! it implicitly, and an extension adds a shape by registering its type and
//! an implicit conversion to `std.region`.
//!
//! Rasterization follows one rule everywhere: a pixel belongs to a region
//! when its centre does. Rows and columns are half-open so that two regions
//! sharing an edge never share a pixel.

use std::f64::consts::TAU;

use ov_core::{
    EnumVariant, FieldDefinition, FieldId, Image, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, RegistryError, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::fixtures::{FIXTURE, Fixture};
use crate::frames::Tf;
use crate::geometry::{
    CIRCLE, P, POLYGON, RECTANGLE, ROTATED_RECTANGLE, as_p, check_frame_name, corners, frame_of,
    number, part, polygon_value,
};

pub const REGION: TypeId = TypeId::from_static("std.region");
pub const CLIPPING: TypeId = TypeId::from_static("std.roi.clipping");

const CATEGORY: &str = "Regions";

/// Vertices of the polygon that stands for a circle. The polygon is
/// inscribed; its radial error is below 0.008 % of the radius.
pub const CIRCLE_VERTICES: usize = 256;

/// The largest region extent, in pixels, that is rasterized.
const MAX_EXTENT: f64 = 1_000_000.0;

fn types() -> Vec<TypeDefinition> {
    vec![
        TypeDefinition::structure(
            REGION,
            "Region",
            "An area of the plane: closed contours in one frame, filled by the even-odd rule \
             (a contour inside another cuts a hole). Rectangles, rotated rectangles, circles \
             and polygons convert to regions where a region is expected.",
            vec![
                FieldDefinition::new(FieldId::from_static("frame"), "Frame", core_types::STRING)
                    .with_description("The coordinate frame of the contours.")
                    .with_default(Literal::String("image".into())),
                FieldDefinition::new(
                    FieldId::from_static("contours"),
                    "Contours",
                    Type::list(POLYGON.into()),
                )
                .with_description("The closed outlines; their vertices are in the frame."),
            ],
        ),
        TypeDefinition::enumeration(
            CLIPPING,
            "Clipping",
            "What happens when a region reaches beyond the image.",
            vec![
                EnumVariant::new(VariantId::from_static("clip"), "Clip").with_description(
                    "Use the part inside the image and report the visible fraction. A region \
                     with no pixel in the image fails with `roi-outside-image`.",
                ),
                EnumVariant::new(VariantId::from_static("require_inside"), "Require Inside")
                    .with_description(
                        "Fail with `roi-outside-image` unless every pixel of the region is in \
                         the image.",
                    ),
            ],
        )
        .with_default_variant(VariantId::from_static("clip")),
    ]
}

/// A region as numbers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Region {
    pub(crate) frame: String,
    pub(crate) contours: Vec<Vec<P>>,
}

impl Region {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let frame = match value.as_struct().and_then(|s| s.field("frame")) {
            Some(Value::String(frame)) => frame.to_string(),
            _ => return Err("there is no frame".into()),
        };
        let list = value
            .as_struct()
            .and_then(|s| s.field("contours"))
            .and_then(Value::as_list)
            .ok_or("there are no contours")?;
        let mut contours = Vec::with_capacity(list.len());
        for polygon in list.items() {
            let vertices = part(polygon, "vertices")
                .map_err(|e| e.message)?
                .as_list()
                .ok_or("a contour has no vertices")?
                .items()
                .iter()
                .map(|p| as_p(p).map_err(|e| e.message))
                .collect::<Result<Vec<_>, _>>()?;
            contours.push(vertices);
        }
        Ok(Region { frame, contours })
    }

    pub(crate) fn value(&self) -> Result<Value, NodeError> {
        let polygons = self
            .contours
            .iter()
            .map(|c| polygon_value(c, &self.frame))
            .collect::<Result<Vec<_>, _>>()?;
        let list = Value::list(POLYGON.into(), polygons)
            .map_err(|e| NodeError::internal(e.to_string()))?;
        Ok(Value::structure(
            REGION,
            vec![
                (
                    FieldId::from_static("frame"),
                    Value::String(self.frame.as_str().into()),
                ),
                (FieldId::from_static("contours"), list),
            ],
        ))
    }

    pub(crate) fn mapped(&self, t: &Tf) -> Result<Region, NodeError> {
        if self.frame != t.from {
            return Err(NodeError::invalid_input(format!(
                "the region is in frame `{}` but the transform maps from `{}`",
                self.frame, t.from
            ))
            .with_code("frame-mismatch"));
        }
        Ok(Region {
            frame: t.to.clone(),
            contours: self
                .contours
                .iter()
                .map(|c| c.iter().map(|p| t.point(*p)).collect())
                .collect(),
        })
    }

    /// Area by the even-odd rule: each contour counts positive or negative
    /// by how many other contours contain it. Exact for contours that do not
    /// cross each other.
    pub(crate) fn area(&self) -> f64 {
        let mut total = 0.0;
        for (i, contour) in self.contours.iter().enumerate() {
            let Some(first) = contour.first() else {
                continue;
            };
            let depth = self
                .contours
                .iter()
                .enumerate()
                .filter(|(j, other)| *j != i && contains(other, *first))
                .count();
            let sign = if depth % 2 == 0 { 1.0 } else { -1.0 };
            total += sign * shoelace(contour).abs();
        }
        total.max(0.0)
    }

    /// `(min_x, min_y, max_x, max_y)`, or `None` for a region without
    /// vertices.
    pub(crate) fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut points = self.contours.iter().flatten();
        let first = points.next()?;
        Some(
            points.fold((first.x, first.y, first.x, first.y), |(a, b, c, d), p| {
                (a.min(p.x), b.min(p.y), c.max(p.x), d.max(p.y))
            }),
        )
    }
}

fn shoelace(contour: &[P]) -> f64 {
    let n = contour.len();
    (0..n)
        .map(|i| contour[i].cross(contour[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

/// Even-odd point-in-polygon test.
fn contains(contour: &[P], p: P) -> bool {
    let n = contour.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (contour[i], contour[(i + 1) % n]);
        if (a.y <= p.y && p.y < b.y) || (b.y <= p.y && p.y < a.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// The pixels of a region on a pixel grid whose pixel (0, 0) has its corner
/// at `origin`: per row index, half-open column ranges, unclipped.
pub(crate) struct Raster {
    pub(crate) rows: Vec<(i64, Vec<(i64, i64)>)>,
}

impl Raster {
    pub(crate) fn of(region: &Region, origin: (f64, f64)) -> Result<Raster, NodeError> {
        let Some((x0, y0, x1, y1)) = region.bounds() else {
            return Ok(Raster { rows: Vec::new() });
        };
        if x1 - x0 > MAX_EXTENT || y1 - y0 > MAX_EXTENT {
            return Err(NodeError::invalid_input(format!(
                "the region spans {:.0} × {:.0} pixels, more than the {MAX_EXTENT:.0} that are \
                 rasterized",
                x1 - x0,
                y1 - y0
            ))
            .with_code("roi-too-large"));
        }
        // Rows whose centre lies in [y0, y1].
        let first = (y0 - origin.1 - 0.5).ceil() as i64;
        let last = (y1 - origin.1 - 0.5).floor() as i64;
        // Each edge is active from the first row whose centre may reach it
        // (one row early, against rounding) until a centre passes its lower
        // end, so a row looks at the edges it crosses, not at all of them.
        // The crossing test and formula are those of `contains`.
        let mut edges: Vec<(i64, P, P, f64)> = Vec::new();
        for contour in &region.contours {
            let n = contour.len();
            for i in 0..n {
                let (a, b) = (contour[i], contour[(i + 1) % n]);
                if a.y == b.y {
                    continue;
                }
                let start = ((a.y.min(b.y) - origin.1 - 0.5).ceil() as i64 - 1).max(first);
                edges.push((start, a, b, a.y.max(b.y)));
            }
        }
        edges.sort_by_key(|edge| edge.0);
        let mut next = 0;
        let mut active: Vec<(P, P, f64)> = Vec::new();
        let mut rows = Vec::new();
        let mut crossings = Vec::new();
        for row in first..=last {
            let y = origin.1 + row as f64 + 0.5;
            while let Some((start, a, b, bottom)) = edges.get(next) {
                if *start > row {
                    break;
                }
                active.push((*a, *b, *bottom));
                next += 1;
            }
            active.retain(|(_, _, bottom)| y < *bottom);
            crossings.clear();
            for (a, b, _) in &active {
                if (a.y <= y && y < b.y) || (b.y <= y && y < a.y) {
                    crossings.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
            crossings.sort_by(f64::total_cmp);
            let spans: Vec<(i64, i64)> = crossings
                .chunks_exact(2)
                .map(|pair| {
                    let start = (pair[0] - origin.0 - 0.5).ceil() as i64;
                    let end = (pair[1] - origin.0 - 0.5).ceil() as i64;
                    (start, end)
                })
                .filter(|(start, end)| end > start)
                .collect();
            if !spans.is_empty() {
                rows.push((row, spans));
            }
        }
        Ok(Raster { rows })
    }

    pub(crate) fn pixels(&self) -> u64 {
        self.rows
            .iter()
            .flat_map(|(_, spans)| spans)
            .map(|(a, b)| (b - a) as u64)
            .sum()
    }

    /// The spans inside a `width × height` grid.
    pub(crate) fn clipped(&self, width: u32, height: u32) -> Raster {
        let (w, h) = (i64::from(width), i64::from(height));
        Raster {
            rows: self
                .rows
                .iter()
                .filter(|(row, _)| (0..h).contains(row))
                .map(|(row, spans)| {
                    let spans = spans
                        .iter()
                        .map(|(a, b)| ((*a).max(0), (*b).min(w)))
                        .filter(|(a, b)| b > a)
                        .collect();
                    (*row, spans)
                })
                .collect(),
        }
    }
}

// ----------------------------------------------------------- conversions

fn circle_contour(center: P, radius: f64) -> Vec<P> {
    (0..CIRCLE_VERTICES)
        .map(|k| {
            let a = TAU * k as f64 / CIRCLE_VERTICES as f64;
            P {
                x: center.x + radius * a.cos(),
                y: center.y + radius * a.sin(),
            }
        })
        .collect()
}

fn shape_frame(value: &Value) -> Result<String, NodeError> {
    frame_of(value)
        .map(str::to_owned)
        .ok_or_else(|| NodeError::internal("the shape names no frame"))
}

fn num(value: &Value, name: &str) -> Result<f64, NodeError> {
    number(value, name).map_err(NodeError::internal)
}

fn single(frame: String, contour: Vec<P>) -> Result<Value, NodeError> {
    Region {
        frame,
        contours: vec![contour],
    }
    .value()
}

fn rectangle_region(value: &Value) -> Result<Value, NodeError> {
    let center = as_p(part(value, "center")?)?;
    let contour = corners(center, num(value, "width")?, num(value, "height")?, 0.0).to_vec();
    single(shape_frame(value)?, contour)
}

fn rotated_rectangle_region(value: &Value) -> Result<Value, NodeError> {
    let center = as_p(part(value, "center")?)?;
    let radians = part(value, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| NodeError::internal("the rectangle has no angle"))?;
    let contour = corners(center, num(value, "width")?, num(value, "height")?, radians).to_vec();
    single(shape_frame(value)?, contour)
}

fn circle_region(value: &Value) -> Result<Value, NodeError> {
    let center = as_p(part(value, "center")?)?;
    single(
        shape_frame(value)?,
        circle_contour(center, num(value, "radius")?),
    )
}

fn polygon_region(value: &Value) -> Result<Value, NodeError> {
    let vertices = part(value, "vertices")?
        .as_list()
        .ok_or_else(|| NodeError::internal("the polygon has no vertices"))?
        .items()
        .iter()
        .map(as_p)
        .collect::<Result<Vec<_>, _>>()?;
    single(shape_frame(value)?, vertices)
}

fn check_region(value: &Value) -> Result<(), String> {
    let region = Region::read(value)?;
    check_frame_name(&region.frame)?;
    let list = value
        .as_struct()
        .and_then(|s| s.field("contours"))
        .and_then(Value::as_list)
        .ok_or("there are no contours")?;
    for polygon in list.items() {
        if let Some(frame) = frame_of(polygon)
            && frame != region.frame
        {
            return Err(format!(
                "a contour is in frame `{frame}` but the region is in `{}`",
                region.frame
            ));
        }
    }
    Ok(())
}

// ----------------------------------------------------------------- nodes

/// The region placed in the image's frame: through the fixture when one is
/// given (checked against the image), otherwise it must already be there.
pub(crate) fn place(
    region: &Region,
    fixture: Option<&Fixture>,
    image: &Image,
) -> Result<Region, NodeError> {
    match fixture {
        Some(fixture) => region.mapped(&fixture.pose_for(image)?),
        None if region.frame == image.frame() => Ok(region.clone()),
        None => Err(NodeError::invalid_input(format!(
            "the region is in frame `{}` but the image is in `{}`; give the fixture that \
             places it",
            region.frame,
            image.frame()
        ))
        .with_code("frame-mismatch")),
    }
}

fn input_region(ctx: &ov_core::ExecContext<'_>, port: &str) -> Result<Region, NodeError> {
    Region::read(ctx.input_value(port)?).map_err(NodeError::internal)
}

fn input_optional_fixture(
    ctx: &ov_core::ExecContext<'_>,
    port: &str,
) -> Result<Option<Fixture>, NodeError> {
    match ctx.input_value(port)? {
        Value::Optional(optional) => optional
            .value()
            .map(|v| Fixture::read(v).map_err(NodeError::internal))
            .transpose(),
        _ => Err(NodeError::internal("the fixture is not optional")),
    }
}

/// What a region covers of an image, after placement and clipping.
pub(crate) struct Coverage {
    pub(crate) visible: Raster,
    /// Visible pixels over all pixels of the region.
    pub(crate) fraction: f64,
}

pub(crate) fn coverage(
    ctx: &ov_core::ExecContext<'_>,
    image: &Image,
) -> Result<Coverage, NodeError> {
    let region = input_region(ctx, "roi")?;
    let fixture = input_optional_fixture(ctx, "fixture")?;
    let placed = place(&region, fixture.as_ref(), image)?;
    let spatial = image.spatial();
    if !spatial.to_frame.is_translation() {
        return Err(NodeError::invalid_input(format!(
            "the image's pixels are scaled or rotated in frame `{}`; regions are rasterized              only into images whose pixels are unit squares of their frame",
            spatial.frame
        ))
        .with_code("pixel-mapping-unsupported"));
    }
    let full = Raster::of(&placed, spatial.origin())?;
    let total = full.pixels();
    if total == 0 {
        return Err(NodeError::invalid_input(
            "the region contains no pixel centre, so it selects nothing",
        )
        .with_code("roi-empty"));
    }
    let visible = full.clipped(image.width(), image.height());
    let inside = visible.pixels();
    let require_inside = ctx.input_variant("clipping")? == "require_inside";
    if inside == 0 || (require_inside && inside < total) {
        return Err(NodeError::invalid_input(format!(
            "{} of the region's {total} pixels are outside the {}×{} image",
            total - inside,
            image.width(),
            image.height()
        ))
        .with_code("roi-outside-image"));
    }
    Ok(Coverage {
        visible,
        fraction: inside as f64 / total as f64,
    })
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

pub(crate) fn roi_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input("roi", "Region", REGION)
                .with_description("In the image's frame, or in the fixture's frame."),
        )
        .with_input(
            input("fixture", "Fixture", Type::optional(FIXTURE.into()))
                .with_default(Literal::Null)
                .with_description(
                    "Places a region given in the fixture's frame; checked against the image.",
                ),
        )
        .with_input(
            input("clipping", "Clipping", CLIPPING).with_default(Literal::String("clip".into())),
        )
}

fn register_nodes(r: &mut Registrar) {
    r.register_node(
        roi_inputs(node(
            "std.roi.mask",
            "Region Mask",
            "A gray8 mask of the image: 255 where a pixel's centre is inside the region, 0 \
             elsewhere. The region is placed through the fixture if one is given. Outputs the \
             number of pixels and the visible fraction of the region.",
        ))
        .with_output(output("mask", "Mask", core_types::IMAGE))
        .with_output(output("pixels", "Pixels", core_types::INT))
        .with_output(
            output("visible", "Visible Fraction", core_types::FLOAT)
                .with_description("The share of the region's pixels that lie in the image."),
        ),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            let c = coverage(ctx, &image)?;
            let (w, h) = (image.width() as usize, image.height() as usize);
            let mut data = vec![0u8; w * h];
            for (row, spans) in &c.visible.rows {
                for (a, b) in spans {
                    let start = *row as usize * w;
                    data[start + *a as usize..start + *b as usize].fill(255);
                }
            }
            let mask = Image::from_vec(image.width(), image.height(), PixelFormat::Gray8, data)
                .map_err(|e| NodeError::internal(e.to_string()))?
                .derived_from(&image);
            ctx.set_output("mask", mask)?;
            ctx.set_output("pixels", c.visible.pixels() as i64)?;
            ctx.set_output("visible", c.fraction)
        }),
    );
    r.register_node(
        roi_inputs(node(
            "std.roi.statistics",
            "Region Statistics",
            "Counts and averages the pixels of a gray8 image inside a \
            region: the number of pixels, how many are not zero (the \
            foreground of a mask), and their mean gray value. The region is \
            placed through the fixture, if one is given.",
        ))
        .with_output(output("pixels", "Pixels", core_types::INT))
        .with_output(output("nonzero", "Non-zero Pixels", core_types::INT))
        .with_output(output("mean", "Mean", core_types::FLOAT))
        .with_output(output("visible", "Visible Fraction", core_types::FLOAT)),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            if image.format() != PixelFormat::Gray8 {
                return Err(NodeError::invalid_input(format!(
                    "region statistics need a gray8 image but received {}",
                    image.format()
                )));
            }
            let c = coverage(ctx, &image)?;
            let rows: Vec<&[u8]> = image.rows().collect();
            let (mut n, mut nonzero, mut sum) = (0u64, 0u64, 0u64);
            for (row, spans) in &c.visible.rows {
                let pixels = rows[*row as usize];
                for (a, b) in spans {
                    for &p in &pixels[*a as usize..*b as usize] {
                        n += 1;
                        sum += u64::from(p);
                        nonzero += u64::from(p != 0);
                    }
                }
            }
            ctx.set_output("pixels", n as i64)?;
            ctx.set_output("nonzero", nonzero as i64)?;
            ctx.set_output("mean", sum as f64 / n as f64)?;
            ctx.set_output("visible", c.fraction)
        }),
    );
    r.register_node(
        node(
            "std.roi.place",
            "Place Region",
            "The region in the frame of the image, placed through the fixture, which is \
             checked against the image (`frame-mismatch`, `stale-fixture`).",
        )
        .with_input(input("roi", "Region", REGION))
        .with_input(input("fixture", "Fixture", FIXTURE))
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_output(output("roi", "Region", REGION)),
        stateless(|ctx| {
            let region = input_region(ctx, "roi")?;
            let fixture =
                Fixture::read(ctx.input_value("fixture")?).map_err(NodeError::internal)?;
            let image: Image = ctx.input("image")?;
            ctx.set_output("roi", place(&region, Some(&fixture), &image)?.value()?)
        }),
    );
    r.register_node(
        node(
            "std.roi.properties",
            "Region Properties",
            "The area of a region (even-odd rule, in square units of its frame), its \
             axis-aligned bounding rectangle and its number of contours. A region without \
             vertices has area 0 and a zero-size bounding rectangle at the origin.",
        )
        .with_input(input("roi", "Region", REGION))
        .with_output(output("area", "Area", core_types::FLOAT))
        .with_output(output("bounds", "Bounds", RECTANGLE))
        .with_output(output("contours", "Contours", core_types::INT)),
        stateless(|ctx| {
            let region = input_region(ctx, "roi")?;
            let (x0, y0, x1, y1) = region.bounds().unwrap_or_default();
            let bounds = Value::structure(
                RECTANGLE,
                vec![
                    (
                        FieldId::from_static("center"),
                        crate::geometry::point(
                            P {
                                x: (x0 + x1) / 2.0,
                                y: (y0 + y1) / 2.0,
                            },
                            &region.frame,
                        )?,
                    ),
                    (FieldId::from_static("width"), Value::Float(x1 - x0)),
                    (FieldId::from_static("height"), Value::Float(y1 - y0)),
                ],
            );
            ctx.set_output("area", region.area())?;
            ctx.set_output("bounds", bounds)?;
            ctx.set_output("contours", region.contours.len() as i64)
        }),
    );
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        registrar.register_type(definition.clone());
    }
    registrar.register_invariant(
        REGION,
        "The frame is a valid frame name and every contour is in it.",
        check_region,
    );
    registrar.register_struct_nodes(&definitions[0], CATEGORY)?;
    registrar.register_conversion(RECTANGLE, REGION, true, rectangle_region);
    registrar.register_conversion(ROTATED_RECTANGLE, REGION, true, rotated_rectangle_region);
    registrar.register_conversion(CIRCLE, REGION, true, circle_region);
    registrar.register_conversion(POLYGON, REGION, true, polygon_region);
    register_nodes(registrar);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_6, PI};

    use ov_core::{ImageSpatial, Registry};

    use super::*;
    use crate::StdExtension;
    use crate::fixtures::tests::part_image;
    use crate::test_support::{output as out, run_node};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn literal(registry: &Registry, ty: TypeId, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry.value_from_literal(&literal, &ty.into()).unwrap()
    }

    /// A shape literal converted to a region, as a connection would.
    fn region(registry: &Registry, ty: TypeId, json: &str) -> Value {
        let value = literal(registry, ty.clone(), json);
        if ty == REGION {
            return value;
        }
        let converted = registry
            .conversion(&ty, &REGION)
            .unwrap()
            .apply(&value)
            .unwrap();
        registry.check_invariants(&converted).unwrap();
        converted
    }

    fn blank(width: u32, height: u32) -> Image {
        Image::from_vec(
            width,
            height,
            PixelFormat::Gray8,
            vec![0; (width * height) as usize],
        )
        .unwrap()
    }

    fn mask(
        image: &Image,
        roi: Value,
        extra: Vec<(&'static str, Value)>,
    ) -> Result<(Image, i64, f64), NodeError> {
        let mut inputs = vec![("image", Value::Image(image.clone())), ("roi", roi)];
        inputs.extend(extra);
        let outputs = run_node("std.roi.mask", &inputs)?;
        let Value::Image(mask) = out(&outputs, "mask") else {
            panic!()
        };
        let Value::Int(pixels) = out(&outputs, "pixels") else {
            panic!()
        };
        let Value::Float(visible) = out(&outputs, "visible") else {
            panic!()
        };
        Ok((mask, pixels, visible))
    }

    fn require_inside() -> (&'static str, Value) {
        (
            "clipping",
            Value::enumeration(CLIPPING, VariantId::from_static("require_inside")),
        )
    }

    #[test]
    fn regions_are_registered_and_shapes_convert_to_them() {
        let registry = registry();
        let definition = registry.type_def(&REGION).unwrap();
        assert!(definition.invariants[0].contains("every contour is in it"));
        for shape in [RECTANGLE, ROTATED_RECTANGLE, CIRCLE, POLYGON] {
            assert!(
                registry.conversion(&shape, &REGION).unwrap().implicit,
                "{shape}"
            );
        }
        let circle = region(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 1, "y": 2, "frame": "part"}, "radius": 3}"#,
        );
        let r = Region::read(&circle).unwrap();
        assert_eq!(r.frame, "part");
        assert_eq!(r.contours[0].len(), CIRCLE_VERTICES);
        assert!((r.area() - PI * 9.0).abs() < 1e-3 * PI * 9.0);
        // A contour in another frame breaks the invariant.
        let bad: Literal = serde_json::from_str(
            r#"{"frame": "part", "contours": [{"vertices": [{"x": 0, "y": 0}, {"x": 1, "y": 0}, {"x": 0, "y": 1}]}]}"#,
        )
        .unwrap();
        let error = registry
            .value_from_literal(&bad, &REGION.into())
            .unwrap_err();
        assert!(error.to_string().contains("is in frame `image`"), "{error}");
        // Properties.
        let rect = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 5, "y": 5}, "width": 4, "height": 2}"#,
        );
        let p = run_node("std.roi.properties", &[("roi", rect)]).unwrap();
        assert!(matches!(out(&p, "area"), Value::Float(a) if (a - 8.0).abs() < 1e-12));
        assert!(matches!(out(&p, "contours"), Value::Int(1)));
    }

    #[test]
    fn masks_cover_the_pixels_whose_centres_are_inside() {
        let registry = registry();
        let image = blank(10, 10);
        let rect = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 5, "y": 5}, "width": 4, "height": 2}"#,
        );
        let (m, pixels, visible) = mask(&image, rect, vec![]).unwrap();
        assert_eq!((pixels, visible), (8, 1.0));
        let inside: Vec<(usize, usize)> = m
            .rows()
            .enumerate()
            .flat_map(|(j, row)| {
                row.iter()
                    .enumerate()
                    .filter(|(_, p)| **p == 255)
                    .map(move |(i, _)| (i, j))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            inside,
            [
                (3, 4),
                (4, 4),
                (5, 4),
                (6, 4),
                (3, 5),
                (4, 5),
                (5, 5),
                (6, 5)
            ]
        );
        assert_eq!(m.source(), image.source(), "the mask belongs to the image");
        // Two rectangles sharing an edge share no pixel and leave no gap.
        let left = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 2.3, "y": 5}, "width": 4.6, "height": 10}"#,
        );
        let right = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 7.3, "y": 5}, "width": 5.4, "height": 10}"#,
        );
        let (a, pa, _) = mask(&image, left, vec![]).unwrap();
        let (b, pb, _) = mask(&image, right, vec![]).unwrap();
        assert_eq!(pa + pb, 100);
        assert!(
            a.data()
                .iter()
                .zip(b.data())
                .all(|(x, y)| (*x == 255) != (*y == 255))
        );
        // A circle and an annulus (two contours, even-odd).
        let image = blank(100, 100);
        let circle = region(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 50, "y": 50}, "radius": 30}"#,
        );
        let (_, pixels, _) = mask(&image, circle, vec![]).unwrap();
        assert!(
            (pixels as f64 - PI * 900.0).abs() < 0.01 * PI * 900.0,
            "{pixels}"
        );
        let outer = Region::read(&region(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 50, "y": 50}, "radius": 30}"#,
        ))
        .unwrap();
        let inner = Region::read(&region(
            &registry,
            CIRCLE,
            r#"{"center": {"x": 50, "y": 50}, "radius": 10}"#,
        ))
        .unwrap();
        let annulus = Region {
            frame: "image".into(),
            contours: vec![outer.contours[0].clone(), inner.contours[0].clone()],
        };
        let expected = PI * (900.0 - 100.0);
        assert!((annulus.area() - expected).abs() < 1e-3 * expected);
        let (m, pixels, _) = mask(&image, annulus.value().unwrap(), vec![]).unwrap();
        assert!(
            (pixels as f64 - expected).abs() < 0.01 * expected,
            "{pixels}"
        );
        assert_eq!(m.rows().nth(50).unwrap()[50], 0, "the hole is empty");
        assert_eq!(m.rows().nth(50).unwrap()[25], 255);
    }

    /// The rasterizer agrees with the even-odd test at every pixel centre,
    /// for a star of many edges with a hole, a self-touching contour and
    /// vertices exactly on pixel centres.
    #[test]
    fn rasterizing_agrees_with_the_point_test_pixel_by_pixel() {
        let star: Vec<P> = (0..997)
            .map(|i| {
                let t = std::f64::consts::TAU * f64::from(i) / 997.0;
                let r = if i % 2 == 0 { 30.0 } else { 17.3 };
                P {
                    x: 40.0 + r * t.cos(),
                    y: 41.0 + r * t.sin(),
                }
            })
            .collect();
        let hole = vec![
            P { x: 35.5, y: 35.5 },
            P { x: 45.5, y: 35.5 },
            P { x: 40.5, y: 48.5 },
        ];
        let zigzag = vec![
            P { x: 2.5, y: 2.5 },
            P { x: 12.5, y: 2.5 },
            P { x: 7.5, y: 7.5 },
            P { x: 12.5, y: 12.5 },
            P { x: 2.5, y: 12.5 },
            P { x: 7.5, y: 7.5 },
        ];
        for (region, origin) in [(vec![star, hole], (0.0, 0.0)), (vec![zigzag], (0.25, -0.5))] {
            let region = Region {
                frame: "image".into(),
                contours: region,
            };
            let raster = Raster::of(&region, origin).unwrap();
            let mut inside = 0u64;
            for row in -2..90i64 {
                for column in -2..90i64 {
                    let p = P {
                        x: origin.0 + column as f64 + 0.5,
                        y: origin.1 + row as f64 + 0.5,
                    };
                    let expected = region
                        .contours
                        .iter()
                        .filter(|contour| contains(contour, p))
                        .count()
                        % 2
                        == 1;
                    let rastered = raster.rows.iter().any(|(r, spans)| {
                        *r == row && spans.iter().any(|(a, b)| (*a..*b).contains(&column))
                    });
                    assert_eq!(rastered, expected, "pixel ({column}, {row})");
                    inside += u64::from(expected);
                }
            }
            assert_eq!(raster.pixels(), inside);
        }
    }

    #[test]
    fn clipping_is_explicit() {
        let registry = registry();
        let image = blank(10, 10);
        let half_out = || {
            region(
                &registry,
                RECTANGLE,
                r#"{"center": {"x": 10, "y": 5}, "width": 4, "height": 2}"#,
            )
        };
        let (_, pixels, visible) = mask(&image, half_out(), vec![]).unwrap();
        assert_eq!((pixels, visible), (4, 0.5));
        let error = mask(&image, half_out(), vec![require_inside()]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("roi-outside-image"));
        assert!(
            error.message.contains("4 of the region's 8 pixels"),
            "{error}"
        );
        let outside = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 50, "y": 5}, "width": 4, "height": 2}"#,
        );
        let error = mask(&image, outside, vec![]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("roi-outside-image"));
        let empty = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 5, "y": 5}, "width": 0.5, "height": 0.5}"#,
        );
        let error = mask(&image, empty, vec![]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("roi-empty"));
        // A region in another frame needs a fixture.
        let part = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 5, "y": 5, "frame": "part"}, "width": 4, "height": 2}"#,
        );
        let error = mask(&image, part, vec![]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        // A crop: the region is in the frame's coordinates, the mask in the
        // crop's pixels.
        let crop = blank(4, 4).with_spatial(ImageSpatial::at("image", 3.0, 4.0));
        let rect = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 5, "y": 5}, "width": 4, "height": 2}"#,
        );
        let (m, pixels, _) = mask(&crop, rect, vec![]).unwrap();
        assert_eq!(pixels, 8);
        assert_eq!(&m.data()[..8], &[255; 8]);
    }

    /// The pixels of the part's block region, counted through a fixture
    /// found in the image, for a part drawn at a pose.
    fn block_pixels(x: f64, y: f64, angle: f64) -> (i64, i64) {
        let registry = registry();
        let image = part_image(x, y, angle);
        let fixture = run_node(
            "std.fixture.locate",
            &[("mask", Value::Image(image.clone()))],
        )
        .unwrap();
        let fixture = out(&fixture, "fixture");
        // The block of the part, expressed relative to the fixture of the
        // nominal part, found once at (60, 50, 0°).
        let nominal = run_node(
            "std.fixture.locate",
            &[("mask", Value::Image(part_image(60.0, 50.0, 0.0)))],
        )
        .unwrap();
        let nominal = Fixture::read(&out(&nominal, "fixture")).unwrap();
        let block_in_image = Region::read(&region(
            &registry,
            ROTATED_RECTANGLE,
            r#"{"center": {"x": 74, "y": 62}, "width": 10, "height": 10}"#,
        ))
        .unwrap();
        let block_in_part = block_in_image.mapped(&nominal.pose.inverse()).unwrap();
        let stats = run_node(
            "std.roi.statistics",
            &[
                ("image", Value::Image(image)),
                ("roi", block_in_part.value().unwrap()),
                ("fixture", Value::some(fixture)),
            ],
        )
        .unwrap();
        let (Value::Int(pixels), Value::Int(nonzero)) =
            (out(&stats, "pixels"), out(&stats, "nonzero"))
        else {
            panic!()
        };
        (pixels, nonzero)
    }

    #[test]
    fn a_fixture_relative_region_follows_the_part() {
        let (pixels, nonzero) = block_pixels(60.0, 50.0, 0.0);
        assert_eq!((pixels, nonzero), (100, 100));
        // Translated, rotated, both: the region still covers the block.
        for (x, y, angle) in [
            (95.0, 70.0, 0.0),
            (60.0, 50.0, FRAC_PI_6),
            (90.0, 60.0, -1.1),
            (70.0, 55.0, PI),
        ] {
            let (pixels, nonzero) = block_pixels(x, y, angle);
            assert!((95..=105).contains(&pixels), "{x} {y} {angle}: {pixels}");
            assert!(
                nonzero as f64 >= 0.95 * pixels as f64,
                "{x} {y} {angle}: {nonzero}/{pixels}"
            );
        }
    }

    #[test]
    fn a_region_maps_with_a_transform_and_a_fixture_is_checked() {
        let registry = registry();
        let rect = region(
            &registry,
            RECTANGLE,
            r#"{"center": {"x": 0, "y": 0, "frame": "part"}, "width": 2, "height": 2}"#,
        );
        let t = Tf {
            from: "part".into(),
            to: "image".into(),
            x: 10.0,
            y: 20.0,
            theta: 0.0,
            scale: 2.0,
        };
        let mapped = run_node(
            "std.transform.apply_region",
            &[("transform", t.value().unwrap()), ("region", rect.clone())],
        )
        .unwrap();
        let mapped = Region::read(&out(&mapped, "region")).unwrap();
        assert_eq!(mapped.frame, "image");
        assert!((mapped.area() - 16.0).abs() < 1e-9);
        // Place refuses a fixture found in another acquisition.
        let found = run_node(
            "std.fixture.locate",
            &[("mask", Value::Image(part_image(60.0, 50.0, 0.0)))],
        )
        .unwrap();
        let error = run_node(
            "std.roi.place",
            &[
                ("roi", rect),
                ("fixture", out(&found, "fixture")),
                ("image", Value::Image(part_image(61.0, 50.0, 0.0))),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("stale-fixture"));
    }
}
