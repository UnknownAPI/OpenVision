//! The geometry of annotations, for every type alike.

use std::f64::consts::TAU;

use super::record::Geometry;
use crate::id::TypeId;
use crate::image::DEFAULT_IMAGE_FRAME;
use crate::mapping::{MappingClass, MappingError, MappingInfo, MatrixMapping, PlaneMapping};
use crate::mask::{Mask, MaskOp};
use crate::overlay::{Overlay, Shape, ShapeMap};
use crate::registry::Registry;
use crate::types::Type;
use crate::value::Value;

/// Vertices of the polygon that stands for a circle (inscribed; the radial
/// error is below 0.008 % of the radius).
const CIRCLE_VERTICES: usize = 256;

/// Reads, draws, measures and changes annotation geometry through what its
/// type registered: the registry seen as a set of shapes.
#[derive(Clone, Copy)]
pub struct Shapes<'a> {
    registry: &'a Registry,
}

impl<'a> Shapes<'a> {
    pub fn new(registry: &'a Registry) -> Self {
        Self { registry }
    }

    pub fn registry(&self) -> &'a Registry {
        self.registry
    }

    /// The value a geometry stores, checked against its type.
    pub fn value(&self, geometry: &Geometry) -> Result<Value, String> {
        let ty = Type::from(geometry.ty.clone());
        self.registry.check_type(&ty).map_err(|e| e.to_string())?;
        let value = self
            .registry
            .value_from_literal(&geometry.value, &ty)
            .map_err(|e| e.to_string())?;
        self.registry.check_invariants(&value)?;
        Ok(value)
    }

    /// A value as an annotation stores it.
    pub fn geometry(&self, value: &Value) -> Result<Geometry, String> {
        let ty = value.value_type();
        let Some(id) = ty.id().filter(|id| self.is_geometry(id)) else {
            return Err(format!(
                "a value of `{ty}` is not a geometry: it is not drawn"
            ));
        };
        let literal = self
            .registry
            .literal_from_value(value)
            .ok_or_else(|| format!("a value of `{ty}` cannot be stored in an annotation"))?;
        Ok(Geometry {
            ty: id.clone(),
            value: literal,
        })
    }

    /// Whether annotations can have the type: it is drawn, and its values
    /// can be stored.
    pub fn is_geometry(&self, ty: &TypeId) -> bool {
        self.registry.overlay(ty).is_some()
    }

    pub fn overlay(&self, geometry: &Geometry) -> Result<Overlay, String> {
        self.overlay_of(&self.value(geometry)?)
    }

    fn overlay_of(&self, value: &Value) -> Result<Overlay, String> {
        let mut overlays = self.registry.overlays_of(value)?.into_iter();
        let mut all = overlays.next().ok_or("the geometry draws nothing")?;
        for more in overlays {
            all.shapes.extend(more.shapes);
            all.handles.extend(more.handles);
        }
        Ok(all)
    }

    /// The closed outlines a geometry is drawn with; none for a point or an
    /// open line.
    pub fn outlines(&self, geometry: &Geometry) -> Result<Vec<Vec<[f64; 2]>>, String> {
        Ok(outlines(&self.overlay(geometry)?))
    }

    /// Left, top, right and bottom of what a geometry draws.
    pub fn bounds(&self, geometry: &Geometry) -> Result<[f64; 4], String> {
        bounds(&self.overlay(geometry)?).ok_or_else(|| "the geometry has no extent".into())
    }

    /// The pixels of a raster a geometry covers: what its type says, or
    /// those inside its closed outlines (even-odd rule). Nothing for a
    /// point or an open line.
    pub fn mask(&self, geometry: &Geometry, width: u32, height: u32) -> Result<Mask, String> {
        let value = self.value(geometry)?;
        if let Some(area) = self
            .registry
            .overlay(&geometry.ty)
            .and_then(|o| o.area(&value, width, height))
        {
            return area;
        }
        Mask::from_contours(width, height, &outlines(&self.overlay_of(&value)?))
            .map_err(|e| e.to_string())
    }

    /// A geometry of type `ty` made from pixels, for a brush and for
    /// conversions into a mask.
    pub fn painted(&self, ty: &TypeId, frame: &str, mask: &Mask) -> Result<Geometry, String> {
        let overlay = self
            .registry
            .overlay(ty)
            .ok_or_else(|| format!("`{ty}` is not drawn"))?;
        let value = overlay.from_area(frame, mask)?;
        self.registry.check_invariants(&value)?;
        self.geometry(&value)
    }

    /// The first type whose values can be painted, in the order of type ids.
    pub fn paintable(&self) -> Option<TypeId> {
        self.registry
            .types()
            .find(|t| self.registry.overlay(&t.id).is_some_and(|o| o.paints()))
            .map(|t| t.id.clone())
    }

    /// A geometry after a mapping of its plane. The result may have a more
    /// general type; comparing the types tells. `raster` is the size of the
    /// image mapped to.
    pub fn mapped(
        &self,
        geometry: &Geometry,
        mapping: &dyn PlaneMapping,
        raster: Option<(u32, u32)>,
    ) -> Result<Geometry, String> {
        let value = self
            .registry
            .map_shape(&self.value(geometry)?, ShapeMap { mapping, raster })?;
        self.geometry(&value)
    }

    /// The share of a geometry that lies in a `width` × `height` raster:
    /// of its area, or of its drawn points when it has none.
    pub fn visible(&self, geometry: &Geometry, width: u32, height: u32) -> Result<f64, String> {
        let overlay = self.overlay(geometry)?;
        let [x0, y0, x1, y1] = bounds(&overlay).ok_or("the geometry has no extent")?;
        let (w, h) = (f64::from(width), f64::from(height));
        if x0 >= 0.0 && y0 >= 0.0 && x1 <= w && y1 <= h {
            return Ok(1.0);
        }
        if x1 <= 0.0 || y1 <= 0.0 || x0 >= w || y0 >= h {
            return Ok(0.0);
        }
        let contours = outlines(&overlay);
        if contours.is_empty() {
            let points = drawn_points(&overlay);
            let inside = points
                .iter()
                .filter(|[x, y]| *x >= 0.0 && *y >= 0.0 && *x <= w && *y <= h)
                .count();
            return Ok(inside as f64 / points.len().max(1) as f64);
        }
        // Compare on a raster large enough for the whole shape.
        let (left, top) = (x0.min(0.0).floor(), y0.min(0.0).floor());
        let (right, bottom) = (x1.max(w).ceil(), y1.max(h).ceil());
        let step = ((right - left).max(bottom - top) / 2048.0).max(1.0);
        let moved: Vec<Vec<[f64; 2]>> = contours
            .iter()
            .map(|c| {
                c.iter()
                    .map(|[x, y]| [(x - left) / step, (y - top) / step])
                    .collect()
            })
            .collect();
        let size = |v: f64| (v / step).ceil().max(1.0) as u32;
        let (cols, rows) = (size(right - left), size(bottom - top));
        let all = Mask::from_contours(cols, rows, &moved).map_err(|e| e.to_string())?;
        let image = [
            [-left / step, -top / step],
            [(w - left) / step, -top / step],
            [(w - left) / step, (h - top) / step],
            [-left / step, (h - top) / step],
        ];
        let image =
            Mask::from_contours(cols, rows, &[image.to_vec()]).map_err(|e| e.to_string())?;
        let seen = all
            .combine(&image, MaskOp::Intersection)
            .map_err(|e| e.to_string())?;
        Ok(if all.is_empty() {
            1.0
        } else {
            seen.area() as f64 / all.area() as f64
        })
    }
}

fn outlines(overlay: &Overlay) -> Vec<Vec<[f64; 2]>> {
    overlay
        .shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Polyline {
                points,
                closed: true,
            } => Some(points.clone()),
            Shape::Circle { x, y, radius } => Some(
                (0..CIRCLE_VERTICES)
                    .map(|i| {
                        let (sin, cos) = (TAU * i as f64 / CIRCLE_VERTICES as f64).sin_cos();
                        [x + radius * cos, y + radius * sin]
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn drawn_points(overlay: &Overlay) -> Vec<[f64; 2]> {
    let mut points = Vec::new();
    for shape in &overlay.shapes {
        match shape {
            Shape::Point { x, y } | Shape::Axes { x, y, .. } => points.push([*x, *y]),
            Shape::Polyline { points: p, .. } => points.extend_from_slice(p),
            Shape::Circle { x, y, radius } => {
                points.extend([[x - radius, y - radius], [x + radius, y + radius]]);
            }
            Shape::Line { .. } | Shape::Label { .. } => {}
        }
    }
    points
}

fn bounds(overlay: &Overlay) -> Option<[f64; 4]> {
    let points = drawn_points(overlay);
    let first = points.first()?;
    Some(
        points
            .iter()
            .fold([first[0], first[1], first[0], first[1]], |b, [x, y]| {
                [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)]
            }),
    )
}

/// A 3 × 3 matrix (by rows) between two image planes as a mapping: what a
/// crop, a turn, a registration or a perspective does to positions.
pub fn plane_map(matrix: [f64; 9]) -> Result<MatrixMapping, MappingError> {
    MatrixMapping::new(
        MappingInfo::new(
            DEFAULT_IMAGE_FRAME,
            DEFAULT_IMAGE_FRAME,
            MappingClass::Projective,
        ),
        matrix,
    )
}
