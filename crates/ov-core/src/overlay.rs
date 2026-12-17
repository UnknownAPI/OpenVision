//! Overlays: how a value is drawn over an image, and how it is edited there.
//!
//! An extension attaches an overlay to a type it registers
//! ([`Registrar::register_overlay`](crate::Registrar::register_overlay)): a
//! function from a value to [`Shape`]s in the value's coordinate frame, and
//! optionally [`Handle`]s with a function that moves one. Overlays are data
//! kept apart from images: nothing here touches pixels, and a frontend
//! draws them on top of an image whose frame matches.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::id::TypeId;
use crate::mapping::PlaneMapping;
use crate::mask::Mask;
use crate::raster::RasterOverlay;
use crate::value::Value;

/// One drawing primitive, in the coordinates of the overlay's frame.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Point {
        x: f64,
        y: f64,
    },
    /// Straight segments through `points`; closed back to the first point
    /// when `closed`.
    Polyline {
        points: Vec<[f64; 2]>,
        closed: bool,
    },
    Circle {
        x: f64,
        y: f64,
        radius: f64,
    },
    /// An unbounded line through (x, y) with direction (dx, dy), drawn
    /// across the visible image.
    Line {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// The axes of a coordinate frame: origin, direction of the x axis in
    /// radians (y follows it a quarter turn later, image convention) and
    /// the length of the drawn axes.
    Axes {
        x: f64,
        y: f64,
        angle: f64,
        length: f64,
        name: String,
    },
    Label {
        x: f64,
        y: f64,
        text: String,
    },
}

/// A point of an overlay that can be dragged to change the value.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Handle {
    /// Stable within the type: what the move function is told.
    pub id: String,
    /// Shown as a tooltip: "Centre", "Corner", "Radius".
    pub name: String,
    pub x: f64,
    pub y: f64,
    /// What dragging it does, if the type says so: frontends offer the same
    /// constraints for every type from it (see [`HandleRole`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub role: Option<HandleRole>,
}

/// What dragging a handle does to its value. A frontend constrains the
/// pointer by it while a modifier is held, the same way for every type:
/// a `Move` or `Vertex` handle along one axis, a `Resize` handle along the
/// line from the overlay's `Move` handle (keeping proportions), a `Rotate`
/// handle in fixed angle steps about it. The value is always computed by
/// the type's move function; the role only shapes where the pointer is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleRole {
    /// Moves the whole value (a centre, a point).
    Move,
    /// Changes the size about the `Move` handle (a corner, a radius).
    Resize,
    /// Turns the value about the `Move` handle.
    Rotate,
    /// Moves one vertex of several.
    Vertex,
    /// Adds a vertex where it is dropped (on an edge between two).
    Insert,
}

/// What a value looks like over an image of its frame.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    /// The coordinate frame of every coordinate in it.
    pub frame: String,
    pub shapes: Vec<Shape>,
    /// Empty unless the type registered a move function.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Handle>>", optional))]
    pub handles: Vec<Handle>,
    /// How the workflow asks for it to be drawn (a drawing made with
    /// overlay nodes); `None`: as the frontend's layer says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub style: Option<OverlayStyle>,
    /// Images of values drawn through colour maps (masks, labels, fields;
    /// ADR 0033), below the shapes. Their pixels are not serialized.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RasterOverlay>>", optional))]
    pub rasters: Vec<RasterOverlay>,
}

/// Presentation a workflow gives an overlay: what a frontend uses in place
/// of its own default. Every field is optional; one that is set wins over
/// the frontend's layer style.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayStyle {
    /// A CSS colour: `#rgb`, `#rrggbb` or a name such as `green`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
    /// Text drawn next to the overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
    /// How lines are stroked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line: Option<LineStyle>,
    /// Closed shapes (closed polylines, circles) are filled, translucent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fill: Option<bool>,
    /// 0 (invisible) to 1, for raster overlays and fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub opacity: Option<f64>,
}

/// How the lines of an overlay are stroked.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    Solid,
    Dashed,
    Dotted,
}

impl LineStyle {
    /// `solid`, `dashed` or `dotted`; the empty string is `None`.
    pub fn parse(text: &str) -> Result<Option<LineStyle>, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" => Ok(None),
            "solid" => Ok(Some(LineStyle::Solid)),
            "dashed" => Ok(Some(LineStyle::Dashed)),
            "dotted" => Ok(Some(LineStyle::Dotted)),
            other => Err(format!(
                "`{other}` is not a line style: use solid, dashed or dotted"
            )),
        }
    }
}

impl OverlayStyle {
    /// This style applied over `inner`: what this one sets wins, the rest
    /// comes from `inner` (an outer *Draw* restyles an inner one).
    pub fn over(&self, inner: Option<&OverlayStyle>) -> OverlayStyle {
        OverlayStyle {
            color: self
                .color
                .clone()
                .or_else(|| inner.and_then(|s| s.color.clone())),
            label: self
                .label
                .clone()
                .or_else(|| inner.and_then(|s| s.label.clone())),
            line: self.line.or_else(|| inner.and_then(|s| s.line)),
            fill: self.fill.or_else(|| inner.and_then(|s| s.fill)),
            opacity: self.opacity.or_else(|| inner.and_then(|s| s.opacity)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.color.is_none()
            && self.label.is_none()
            && self.line.is_none()
            && self.fill.is_none()
            && self.opacity.is_none()
    }
}

impl Overlay {
    pub fn new(frame: impl Into<String>) -> Self {
        Self {
            frame: frame.into(),
            shapes: Vec::new(),
            handles: Vec::new(),
            style: None,
            rasters: Vec::new(),
        }
    }

    pub fn with_shape(mut self, shape: Shape) -> Self {
        self.shapes.push(shape);
        self
    }

    pub fn with_handle(mut self, id: &str, name: &str, x: f64, y: f64) -> Self {
        self.handles.push(Handle {
            id: id.to_owned(),
            name: name.to_owned(),
            x,
            y,
            role: None,
        });
        self
    }

    /// Gives the handle added last its role.
    pub fn with_role(mut self, role: HandleRole) -> Self {
        if let Some(handle) = self.handles.last_mut() {
            handle.role = Some(role);
        }
        self
    }
}

/// Whether and how values of a type are drawn, as listed in the catalog.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlaySupport {
    #[default]
    None,
    /// Drawn over images of the value's frame.
    Drawn,
    /// Drawn, and edited by dragging handles.
    Editable,
}

/// How a person creates a value of a type by pointing at an image, as
/// registered with [`OverlayDefinition::with_creation`] and listed in the
/// catalog. The points are in the frame of the image pointed at.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Gesture {
    /// One click: one point.
    Click,
    /// A press, drag and release: two points, where it began and ended.
    Drag,
    /// Clicks until the person finishes: `min` to `max` points.
    Clicks { min: u32, max: u32 },
}

impl Gesture {
    /// Whether `count` points complete the gesture.
    pub fn accepts(&self, count: usize) -> bool {
        match *self {
            Gesture::Click => count == 1,
            Gesture::Drag => count == 2,
            Gesture::Clicks { min, max } => (min as usize..=max as usize).contains(&count),
        }
    }
}

impl OverlaySupport {
    pub fn is_none(&self) -> bool {
        *self == OverlaySupport::None
    }
}

/// How a value places one coordinate frame in another: a similarity
/// transform taking a point `p` of frame `from` to
/// `scale · R(angle) · p + (x, y)` in frame `to`.
///
/// A type whose values are poses (a transform, a fixture) says so with
/// [`OverlayDefinition::with_placement`]. A frontend uses a placement to
/// draw a value of frame `from` over an image of frame `to`, and to map a
/// pointer on that image back into `from` when a handle is dragged, so an
/// edit always changes the value in its own frame. `source`, when set,
/// names the acquisition the placement was found in: it fits only images
/// of that source.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub from: String,
    pub to: String,
    pub x: f64,
    pub y: f64,
    /// Radians.
    pub angle: f64,
    pub scale: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number | null", optional))]
    pub source: Option<u64>,
}

impl Placement {
    /// Checks that the placement can be applied and undone: finite, with a
    /// positive scale.
    pub fn check(&self) -> Result<(), String> {
        let finite = [self.x, self.y, self.angle, self.scale]
            .iter()
            .all(|v| v.is_finite());
        if !finite {
            return Err("a placement has finite numbers only".into());
        }
        if self.scale <= 0.0 {
            return Err("the scale of a placement must be positive".into());
        }
        Ok(())
    }

    /// A point of `from` in `to`.
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let (sin, cos) = self.angle.sin_cos();
        (
            self.scale * (cos * x - sin * y) + self.x,
            self.scale * (sin * x + cos * y) + self.y,
        )
    }

    /// A point of `to` in `from`: the inverse of [`Placement::apply`].
    pub fn unapply(&self, x: f64, y: f64) -> (f64, f64) {
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (
            (cos * dx + sin * dy) / self.scale,
            (-sin * dx + cos * dy) / self.scale,
        )
    }

    /// A direction of `from` in `to` (rotated, not scaled or moved).
    fn turn(&self, dx: f64, dy: f64) -> (f64, f64) {
        let (sin, cos) = self.angle.sin_cos();
        (cos * dx - sin * dy, sin * dx + cos * dy)
    }

    /// An overlay of frame `from` drawn in frame `to`. Since a placement is
    /// a similarity, every shape keeps its kind: circles stay circles and
    /// axes stay axes.
    pub fn place(&self, overlay: &Overlay) -> Result<Overlay, String> {
        if overlay.frame != self.from {
            return Err(format!(
                "the overlay is in frame `{}`, the placement starts in `{}`",
                overlay.frame, self.from
            ));
        }
        self.check()?;
        let point = |x: f64, y: f64| self.apply(x, y);
        let shapes = overlay
            .shapes
            .iter()
            .map(|shape| match shape {
                Shape::Point { x, y } => {
                    let (x, y) = point(*x, *y);
                    Shape::Point { x, y }
                }
                Shape::Polyline { points, closed } => Shape::Polyline {
                    points: points
                        .iter()
                        .map(|[x, y]| {
                            let (x, y) = point(*x, *y);
                            [x, y]
                        })
                        .collect(),
                    closed: *closed,
                },
                Shape::Circle { x, y, radius } => {
                    let (x, y) = point(*x, *y);
                    Shape::Circle {
                        x,
                        y,
                        radius: radius * self.scale,
                    }
                }
                Shape::Line { x, y, dx, dy } => {
                    let (x, y) = point(*x, *y);
                    let (dx, dy) = self.turn(*dx, *dy);
                    Shape::Line { x, y, dx, dy }
                }
                Shape::Axes {
                    x,
                    y,
                    angle,
                    length,
                    name,
                } => {
                    let (x, y) = point(*x, *y);
                    Shape::Axes {
                        x,
                        y,
                        angle: angle + self.angle,
                        length: length * self.scale,
                        name: name.clone(),
                    }
                }
                Shape::Label { x, y, text } => {
                    let (x, y) = point(*x, *y);
                    Shape::Label {
                        x,
                        y,
                        text: text.clone(),
                    }
                }
            })
            .collect();
        let handles = overlay
            .handles
            .iter()
            .map(|handle| {
                let (x, y) = point(handle.x, handle.y);
                Handle {
                    id: handle.id.clone(),
                    name: handle.name.clone(),
                    x,
                    y,
                    role: handle.role,
                }
            })
            .collect();
        // Rasters keep their pixels; only their mapping into the frame moves.
        let map = crate::image::Affine2::similarity(self.scale, self.angle, self.x, self.y);
        let rasters = overlay
            .rasters
            .iter()
            .map(|raster| crate::raster::RasterOverlay {
                to_frame: raster.to_frame.then(&map),
                ..raster.clone()
            })
            .collect();
        Ok(Overlay {
            frame: self.to.clone(),
            shapes,
            handles,
            style: overlay.style.clone(),
            rasters,
        })
    }
}

/// The signature of an overlay's draw function.
pub type DrawFn = dyn Fn(&Value) -> Result<Overlay, String> + Send + Sync;
/// The signature of a move function: the value with handle `id` moved to
/// (x, y) in the value's frame.
pub type MoveFn = dyn Fn(&Value, &str, f64, f64) -> Result<Value, String> + Send + Sync;

/// The signature of a placement function: the placement a value stands for.
pub type PlaceFn = dyn Fn(&Value) -> Result<Placement, String> + Send + Sync;

/// Creates a value in a frame from the points of a [`Gesture`]
/// ([`OverlayDefinition::with_creation`]).
pub type CreateFn = dyn Fn(&str, &[[f64; 2]]) -> Result<Value, String> + Send + Sync;

/// What a value is mapped to ([`OverlayDefinition::with_mapping`]).
#[derive(Clone, Copy, Debug)]
pub struct ShapeMap<'a> {
    pub mapping: &'a dyn PlaneMapping,
    /// The size of the raster mapped to, for values that cover pixels; the
    /// raster the value has when it is not given.
    pub raster: Option<(u32, u32)>,
}

/// The signature of a mapping function: the value in the frame the mapping
/// leads to. It may be of a more general type (a rectangle that is turned
/// becomes a rotated rectangle); what cannot be represented is an error.
pub type MapFn = dyn Fn(&Value, ShapeMap<'_>) -> Result<Value, String> + Send + Sync;

/// The signature of a removal function: the value without what handle `id`
/// stands for (a vertex).
pub type RemoveFn = dyn Fn(&Value, &str) -> Result<Value, String> + Send + Sync;

/// The signature of an area function: the pixels of a raster of the given
/// size a value covers.
pub type AreaFn = dyn Fn(&Value, u32, u32) -> Result<Mask, String> + Send + Sync;

/// The signature of a function that makes a value in a frame from pixels.
pub type FromAreaFn = dyn Fn(&str, &Mask) -> Result<Value, String> + Send + Sync;

/// The signature of a composite overlay: the values whose overlays make up
/// the drawing, and the style given to all of them.
pub type PartsFn = dyn Fn(&Value) -> Result<(Vec<Value>, OverlayStyle), String> + Send + Sync;

/// What a composed overlay is made of ([`OverlayDefinition::composed`]):
/// the values drawn, the style given to them, optionally a placement that
/// moves all of them into another frame (shapes and rasters alike), and
/// which kinds of overlay are kept.
#[derive(Clone, Debug, Default)]
pub struct Composition {
    pub parts: Vec<Value>,
    pub style: OverlayStyle,
    pub placement: Option<Placement>,
    /// Drop the shapes of the parts (keep their rasters only).
    pub without_shapes: bool,
    /// Drop the rasters of the parts (keep their shapes only).
    pub without_rasters: bool,
}

/// The signature of a composed overlay.
pub type ComposeFn = dyn Fn(&Value) -> Result<Composition, String> + Send + Sync;

#[derive(Clone)]
enum Drawing {
    Shapes(Arc<DrawFn>),
    Parts(Arc<PartsFn>),
    Composed(Arc<ComposeFn>),
}

/// The overlay registered for a type.
#[derive(Clone)]
pub struct OverlayDefinition {
    pub ty: TypeId,
    draw: Drawing,
    move_handle: Option<Arc<MoveFn>>,
    place: Option<Arc<PlaceFn>>,
    create: Option<(Gesture, Arc<CreateFn>)>,
    remove: Option<Arc<RemoveFn>>,
    map: Option<Arc<MapFn>>,
    area: Option<Arc<AreaFn>>,
    from_area: Option<Arc<FromAreaFn>>,
}

impl OverlayDefinition {
    pub fn new<F>(ty: TypeId, draw: F) -> Self
    where
        F: Fn(&Value) -> Result<Overlay, String> + Send + Sync + 'static,
    {
        Self::drawn_by(ty, Drawing::Shapes(Arc::new(draw)))
    }

    fn drawn_by(ty: TypeId, draw: Drawing) -> Self {
        Self {
            ty,
            draw,
            move_handle: None,
            place: None,
            create: None,
            remove: None,
            map: None,
            area: None,
            from_area: None,
        }
    }

    /// A type whose values are drawn as the overlays of other values (any
    /// type that has overlays, found as [`Registry::overlays_of`] finds
    /// them), restyled ([`OverlayStyle::over`]). This is how drawings made
    /// in a workflow are drawn, without knowing the types they hold.
    ///
    /// [`Registry::overlays_of`]: crate::Registry::overlays_of
    pub fn composite<F>(ty: TypeId, parts: F) -> Self
    where
        F: Fn(&Value) -> Result<(Vec<Value>, OverlayStyle), String> + Send + Sync + 'static,
    {
        Self::drawn_by(ty, Drawing::Parts(Arc::new(parts)))
    }

    /// A composite that can also move its parts into another frame and
    /// keep only some kinds of overlay (a transformed or filtered drawing).
    pub fn composed<F>(ty: TypeId, compose: F) -> Self
    where
        F: Fn(&Value) -> Result<Composition, String> + Send + Sync + 'static,
    {
        Self::drawn_by(ty, Drawing::Composed(Arc::new(compose)))
    }

    /// The parts and style of a composite overlay; `None` for one drawn
    /// from shapes. Contained like [`OverlayDefinition::draw`].
    pub fn parts(&self, value: &Value) -> Option<Result<(Vec<Value>, OverlayStyle), String>> {
        Some(self.composition(value)?.map(|c| (c.parts, c.style)))
    }

    /// The composition of a composite or composed overlay; `None` for one
    /// drawn from shapes. Contained like [`OverlayDefinition::draw`].
    pub fn composition(&self, value: &Value) -> Option<Result<Composition, String>> {
        let result = match &self.draw {
            Drawing::Shapes(_) => return None,
            Drawing::Parts(parts) => catch_unwind(AssertUnwindSafe(|| {
                parts(value).map(|(parts, style)| Composition {
                    parts,
                    style,
                    ..Composition::default()
                })
            })),
            Drawing::Composed(compose) => catch_unwind(AssertUnwindSafe(|| compose(value))),
        };
        Some(match result {
            Ok(result) => result,
            Err(_) => Err(format!("the overlay of `{}` panicked", self.ty)),
        })
    }

    /// Says that values of the type are poses: each places one frame in
    /// another, which frontends use to draw and edit values of the first
    /// frame over images of the second.
    pub fn with_placement<F>(mut self, place: F) -> Self
    where
        F: Fn(&Value) -> Result<Placement, String> + Send + Sync + 'static,
    {
        self.place = Some(Arc::new(place));
        self
    }

    /// Whether values of the type are placements.
    pub fn places(&self) -> bool {
        self.place.is_some()
    }

    /// The placement a value stands for; `None` when the type has no
    /// placement function. Contained like [`OverlayDefinition::draw`], and
    /// checked with [`Placement::check`].
    pub fn placement(&self, value: &Value) -> Option<Result<Placement, String>> {
        let function = self.place.as_ref()?;
        Some(match catch_unwind(AssertUnwindSafe(|| function(value))) {
            Ok(Ok(placement)) => placement.check().map(|()| placement),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err(format!("the placement of `{}` panicked", self.ty)),
        })
    }

    /// Makes the overlay editable: handles of drawn overlays are dragged
    /// through `move_handle`. The registry checks the type's invariants on
    /// what it returns.
    pub fn with_handles<F>(mut self, move_handle: F) -> Self
    where
        F: Fn(&Value, &str, f64, f64) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.move_handle = Some(Arc::new(move_handle));
        self
    }

    /// Lets a person create values by pointing at an image: `create` makes
    /// a value in the given frame from the points of `gesture`, which the
    /// caller has checked to complete it. The registry checks the type's
    /// invariants on what it returns.
    pub fn with_creation<F>(mut self, gesture: Gesture, create: F) -> Self
    where
        F: Fn(&str, &[[f64; 2]]) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.create = Some((gesture, Arc::new(create)));
        self
    }

    /// The gesture that creates a value, if values can be created.
    pub fn creation(&self) -> Option<Gesture> {
        self.create.as_ref().map(|(gesture, _)| *gesture)
    }

    /// Creates a value in `frame` from `points`. Points that do not
    /// complete the gesture, or are not finite, are refused before the
    /// function is called; a function that panics is an error.
    pub fn create(&self, frame: &str, points: &[[f64; 2]]) -> Result<Value, String> {
        let Some((gesture, function)) = &self.create else {
            return Err(format!(
                "values of `{}` cannot be created by pointing",
                self.ty
            ));
        };
        if !gesture.accepts(points.len()) {
            return Err(format!(
                "{} point(s) do not complete the gesture that creates a `{}`",
                points.len(),
                self.ty
            ));
        }
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("a value can only be created at finite positions".into());
        }
        match catch_unwind(AssertUnwindSafe(|| function(frame, points))) {
            Ok(result) => result,
            Err(_) => Err(format!("creating a `{}` panicked", self.ty)),
        }
    }

    /// Lets what a handle stands for be removed: a vertex of a polygon.
    pub fn with_removal<F>(mut self, remove: F) -> Self
    where
        F: Fn(&Value, &str) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.remove = Some(Arc::new(remove));
        self
    }

    /// Says how values follow a mapping of their plane: what moving,
    /// turning or cropping an image, or registering it to another one, does
    /// to a shape in it. Without it, values of the type cannot be mapped.
    pub fn with_mapping<F>(mut self, map: F) -> Self
    where
        F: Fn(&Value, ShapeMap<'_>) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.map = Some(Arc::new(map));
        self
    }

    /// Says exactly which pixels a value covers. Without it, they are those
    /// inside the closed outlines the value is drawn with.
    pub fn with_area<F>(mut self, area: F) -> Self
    where
        F: Fn(&Value, u32, u32) -> Result<Mask, String> + Send + Sync + 'static,
    {
        self.area = Some(Arc::new(area));
        self
    }

    /// Lets values be made from pixels, so that a brush can edit them.
    pub fn with_painting<F>(mut self, from_area: F) -> Self
    where
        F: Fn(&str, &Mask) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.from_area = Some(Arc::new(from_area));
        self
    }

    /// Whether values follow a mapping ([`OverlayDefinition::with_mapping`]).
    pub fn maps(&self) -> bool {
        self.map.is_some()
    }

    /// Whether values can be painted ([`OverlayDefinition::with_painting`]).
    pub fn paints(&self) -> bool {
        self.from_area.is_some()
    }

    /// The value without what a handle stands for. Contained like
    /// [`OverlayDefinition::draw`], as the three functions below are.
    pub fn remove(&self, value: &Value, handle: &str) -> Result<Value, String> {
        let Some(function) = &self.remove else {
            return Err(format!("nothing can be removed from a `{}`", self.ty));
        };
        contained(&self.ty, "removing from", || function(value, handle))
    }

    /// The value after `map`, possibly of a more general type.
    pub fn map(&self, value: &Value, map: ShapeMap<'_>) -> Result<Value, String> {
        let Some(function) = &self.map else {
            return Err(format!("values of `{}` cannot follow a mapping", self.ty));
        };
        contained(&self.ty, "mapping", || function(value, map))
    }

    /// The pixels of a `width` × `height` raster the value covers; `None`
    /// when the type does not say and its outlines decide.
    pub fn area(&self, value: &Value, width: u32, height: u32) -> Option<Result<Mask, String>> {
        let function = self.area.as_ref()?;
        Some(contained(&self.ty, "the area of", || {
            function(value, width, height)
        }))
    }

    /// A value made from pixels.
    pub fn from_area(&self, frame: &str, mask: &Mask) -> Result<Value, String> {
        let Some(function) = &self.from_area else {
            return Err(format!("values of `{}` cannot be painted", self.ty));
        };
        contained(&self.ty, "painting", || function(frame, mask))
    }

    pub fn support(&self) -> OverlaySupport {
        if self.move_handle.is_some() {
            OverlaySupport::Editable
        } else {
            OverlaySupport::Drawn
        }
    }

    /// Draws a value. A draw function that panics is an error, never
    /// propagated. Handles are dropped when the type has no move function.
    pub fn draw(&self, value: &Value) -> Result<Overlay, String> {
        let Drawing::Shapes(draw) = &self.draw else {
            return Err(format!(
                "the overlay of `{}` is drawn from its parts",
                self.ty
            ));
        };
        match catch_unwind(AssertUnwindSafe(|| draw(value))) {
            Ok(Ok(mut overlay)) => {
                if self.move_handle.is_none() {
                    overlay.handles.clear();
                }
                Ok(overlay)
            }
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err(format!("the overlay of `{}` panicked", self.ty)),
        }
    }

    /// Moves a handle. Contained like [`OverlayDefinition::draw`].
    pub fn move_handle(
        &self,
        value: &Value,
        handle: &str,
        x: f64,
        y: f64,
    ) -> Result<Value, String> {
        let Some(function) = &self.move_handle else {
            return Err(format!("values of `{}` have no handles", self.ty));
        };
        if !x.is_finite() || !y.is_finite() {
            return Err("a handle can only move to a finite position".into());
        }
        match catch_unwind(AssertUnwindSafe(|| function(value, handle, x, y))) {
            Ok(result) => result,
            Err(_) => Err(format!("moving a handle of `{}` panicked", self.ty)),
        }
    }
}

fn contained<T>(
    ty: &TypeId,
    what: &str,
    call: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(call))
        .unwrap_or_else(|_| Err(format!("{what} a `{ty}` panicked")))
}

impl fmt::Debug for OverlayDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OverlayDefinition({}, {:?})", self.ty, self.support())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::core_types;
    use crate::id::{ExtensionId, FieldId};
    use crate::registry::{
        Extension, ExtensionManifest, Registrar, Registry, RegistryError, SDK_VERSION, Version,
    };
    use crate::types::{FieldDefinition, TypeDefinition};

    const DOT: TypeId = TypeId::from_static("test.dot");

    fn dot(x: f64, y: f64) -> Value {
        Value::structure(
            DOT,
            vec![
                (FieldId::from_static("x"), Value::Float(x)),
                (FieldId::from_static("y"), Value::Float(y)),
            ],
        )
    }

    fn xy(value: &Value) -> Result<(f64, f64), String> {
        let s = value.as_struct().ok_or("not a structure")?;
        match (s.field("x"), s.field("y")) {
            (Some(Value::Float(x)), Some(Value::Float(y))) => Ok((*x, *y)),
            _ => Err("no coordinates".into()),
        }
    }

    /// A dot that must stay right of the y axis, drawn as a point with a
    /// handle; `panics` breaks the draw function.
    struct Dots {
        id: &'static str,
        editable: bool,
        panics: bool,
    }

    impl Extension for Dots {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::new(self.id).unwrap(),
                name: "Dots".into(),
                version: Version::new(0, 1, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            if self.id == "test.dots" {
                registrar.register_type(TypeDefinition::structure(
                    DOT,
                    "Dot",
                    "",
                    vec![
                        FieldDefinition::new(FieldId::from_static("x"), "X", core_types::FLOAT),
                        FieldDefinition::new(FieldId::from_static("y"), "Y", core_types::FLOAT),
                    ],
                ));
                registrar.register_invariant(DOT, "x is not negative.", |value| {
                    match xy(value)?.0 >= 0.0 {
                        true => Ok(()),
                        false => Err("x is negative".into()),
                    }
                });
            }
            let panics = self.panics;
            let overlay = OverlayDefinition::new(DOT, move |value| {
                assert!(!panics, "broken overlay");
                let (x, y) = xy(value)?;
                Ok(Overlay::new("image")
                    .with_shape(Shape::Point { x, y })
                    .with_handle("centre", "Centre", x, y))
            });
            let overlay = match self.editable {
                // An editable dot is also created with a click; one at
                // x = 77 panics.
                true => overlay
                    .with_handles(|_, handle, x, y| match handle {
                        "centre" => Ok(dot(x, y)),
                        _ => Err(format!("no handle `{handle}`")),
                    })
                    .with_creation(Gesture::Click, |_frame, points| {
                        let [x, y] = points[0];
                        assert!(x != 77.0, "broken creation");
                        Ok(dot(x, y))
                    }),
                false => overlay,
            };
            // A non-editable dot doubles as a pose: frame `part` moved to
            // the dot in `image`; a dot at x = 99 panics.
            registrar.register_overlay(match self.editable {
                true => overlay,
                false => overlay.with_placement(|value| {
                    let (x, y) = xy(value)?;
                    assert!(x != 99.0, "broken placement");
                    Ok(Placement {
                        from: "part".into(),
                        to: "image".into(),
                        x,
                        y,
                        angle: 0.0,
                        scale: if x < 50.0 { 1.0 } else { 0.0 },
                        source: None,
                    })
                }),
            });
            Ok(())
        }
    }

    fn dots(editable: bool, panics: bool) -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&Dots {
                id: "test.dots",
                editable,
                panics,
            })
            .unwrap();
        registry
    }

    #[test]
    fn values_are_created_by_their_gesture_checked_and_contained() {
        let registry = dots(true, false);
        assert_eq!(
            registry.type_def(&DOT).unwrap().creation,
            Some(Gesture::Click)
        );
        let catalog = serde_json::to_string(registry.type_def(&DOT).unwrap()).unwrap();
        assert!(
            catalog.contains(r#""creation":{"kind":"click"}"#),
            "{catalog}"
        );
        let created = registry.create_value(&DOT, "image", &[[3.0, 4.0]]).unwrap();
        assert_eq!(xy(&created).unwrap(), (3.0, 4.0));
        // Two points do not complete a click; nothing is created.
        let error = registry
            .create_value(&DOT, "image", &[[1.0, 1.0], [2.0, 2.0]])
            .unwrap_err();
        assert!(error.contains("do not complete"), "{error}");
        assert!(
            registry
                .create_value(&DOT, "image", &[[f64::NAN, 0.0]])
                .is_err()
        );
        // The type's invariant holds for created values too.
        let error = registry
            .create_value(&DOT, "image", &[[-1.0, 0.0]])
            .unwrap_err();
        assert!(error.contains("negative"), "{error}");
        // A panicking create function is an error, not an unwinding.
        let error = registry
            .create_value(&DOT, "image", &[[77.0, 0.0]])
            .unwrap_err();
        assert!(error.contains("panicked"), "{error}");
        // Values of a type without creation cannot be created.
        let fixed = dots(false, false);
        assert_eq!(fixed.type_def(&DOT).unwrap().creation, None);
        assert!(fixed.create_value(&DOT, "image", &[[1.0, 1.0]]).is_err());
        assert!(Gesture::Clicks { min: 3, max: 5 }.accepts(4));
        assert!(!Gesture::Clicks { min: 3, max: 5 }.accepts(2));
    }

    #[test]
    fn an_overlay_draws_values_and_values_inside_collections() {
        let registry = dots(true, false);
        assert_eq!(
            registry.type_def(&DOT).unwrap().overlay,
            OverlaySupport::Editable
        );
        let overlays = registry.overlays_of(&dot(1.0, 2.0)).unwrap();
        assert_eq!(overlays[0].shapes, [Shape::Point { x: 1.0, y: 2.0 }]);
        assert_eq!(overlays[0].handles[0].id, "centre");
        let list = Value::list(DOT.into(), vec![dot(1.0, 2.0), dot(3.0, 4.0)]).unwrap();
        assert_eq!(registry.overlays_of(&list).unwrap().len(), 2);
        let some = Value::some(dot(5.0, 6.0));
        assert_eq!(registry.overlays_of(&some).unwrap().len(), 1);
        assert!(registry.overlays_of(&Value::Float(1.0)).unwrap().is_empty());
        // The overlay is data: serialized with its frame and a tagged kind.
        let json = serde_json::to_string(&overlays[0]).unwrap();
        assert!(
            json.contains(r#""frame":"image""#) && json.contains(r#""kind":"point""#),
            "{json}"
        );
        let catalog = serde_json::to_string(registry.type_def(&DOT).unwrap()).unwrap();
        assert!(catalog.contains(r#""overlay":"editable""#), "{catalog}");
    }

    #[test]
    fn moving_a_handle_checks_the_result() {
        let registry = dots(true, false);
        let moved = registry
            .move_handle(&dot(1.0, 2.0), "centre", 7.0, 8.0)
            .unwrap();
        assert_eq!(xy(&moved).unwrap(), (7.0, 8.0));
        let error = registry
            .move_handle(&dot(1.0, 2.0), "centre", -1.0, 8.0)
            .unwrap_err();
        assert!(error.contains("x is not negative"), "{error}");
        let error = registry
            .move_handle(&dot(1.0, 2.0), "edge", 1.0, 1.0)
            .unwrap_err();
        assert!(error.contains("no handle"), "{error}");
        let error = registry
            .move_handle(&dot(1.0, 2.0), "centre", f64::NAN, 1.0)
            .unwrap_err();
        assert!(error.contains("finite"), "{error}");
        // Without a move function there are no handles to drag.
        let fixed = dots(false, false);
        assert_eq!(fixed.type_def(&DOT).unwrap().overlay, OverlaySupport::Drawn);
        assert!(
            fixed.overlays_of(&dot(1.0, 2.0)).unwrap()[0]
                .handles
                .is_empty()
        );
        assert!(
            fixed
                .move_handle(&dot(1.0, 2.0), "centre", 1.0, 1.0)
                .is_err()
        );
    }

    #[test]
    fn a_panicking_overlay_is_an_error_and_overlays_belong_to_the_type_owner() {
        let broken = dots(true, true);
        let error = broken.overlays_of(&dot(1.0, 2.0)).unwrap_err();
        assert!(error.contains("panicked"), "{error}");
        let mut registry = registry_with_core();
        registry
            .load(&Dots {
                id: "test.dots",
                editable: false,
                panics: false,
            })
            .unwrap();
        let error = registry
            .load(&Dots {
                id: "test.intruder",
                editable: false,
                panics: false,
            })
            .unwrap_err();
        assert!(
            error.to_string().contains("only be registered by"),
            "{error}"
        );
    }

    fn quarter_turn() -> Placement {
        Placement {
            from: "part".into(),
            to: "image".into(),
            x: 10.0,
            y: 20.0,
            angle: std::f64::consts::FRAC_PI_2,
            scale: 2.0,
            source: Some(7),
        }
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn a_placement_maps_points_both_ways() {
        let placement = quarter_turn();
        // (1, 0) turns to (0, 1), doubles to (0, 2), moves to (10, 22).
        assert!(close(placement.apply(1.0, 0.0), (10.0, 22.0)));
        assert!(close(placement.unapply(10.0, 22.0), (1.0, 0.0)));
        for (x, y) in [(0.0, 0.0), (3.5, -2.0), (-100.0, 40.25)] {
            let (u, v) = placement.apply(x, y);
            assert!(close(placement.unapply(u, v), (x, y)));
        }
        let mut broken = quarter_turn();
        broken.scale = 0.0;
        assert!(broken.check().unwrap_err().contains("positive"));
        broken.scale = f64::NAN;
        assert!(broken.check().unwrap_err().contains("finite"));
        let json = serde_json::to_string(&placement).unwrap();
        assert_eq!(serde_json::from_str::<Placement>(&json).unwrap(), placement);
    }

    #[test]
    fn a_placed_overlay_keeps_every_shape_kind() {
        let placement = quarter_turn();
        let overlay = Overlay::new("part")
            .with_shape(Shape::Point { x: 1.0, y: 0.0 })
            .with_shape(Shape::Polyline {
                points: vec![[0.0, 0.0], [1.0, 0.0]],
                closed: false,
            })
            .with_shape(Shape::Circle {
                x: 0.0,
                y: 0.0,
                radius: 3.0,
            })
            .with_shape(Shape::Line {
                x: 0.0,
                y: 0.0,
                dx: 1.0,
                dy: 0.0,
            })
            .with_shape(Shape::Axes {
                x: 0.0,
                y: 0.0,
                angle: 0.5,
                length: 4.0,
                name: "inner".into(),
            })
            .with_shape(Shape::Label {
                x: 1.0,
                y: 0.0,
                text: "A".into(),
            })
            .with_handle("centre", "Centre", 1.0, 0.0);
        let placed = placement.place(&overlay).unwrap();
        assert_eq!(placed.frame, "image");
        let Shape::Point { x, y } = placed.shapes[0] else {
            panic!("{placed:?}")
        };
        assert!(close((x, y), (10.0, 22.0)));
        let Shape::Polyline { points, .. } = &placed.shapes[1] else {
            panic!("{placed:?}")
        };
        assert!(close((points[1][0], points[1][1]), (10.0, 22.0)));
        assert!(matches!(placed.shapes[2], Shape::Circle { radius, .. } if radius == 6.0));
        let Shape::Line { dx, dy, .. } = placed.shapes[3] else {
            panic!("{placed:?}")
        };
        assert!(close((dx, dy), (0.0, 1.0)));
        let Shape::Axes { angle, length, .. } = placed.shapes[4] else {
            panic!("{placed:?}")
        };
        assert!((angle - (0.5 + std::f64::consts::FRAC_PI_2)).abs() < 1e-12);
        assert_eq!(length, 8.0);
        assert!(matches!(&placed.shapes[5], Shape::Label { text, .. } if text == "A"));
        assert!(close(
            (placed.handles[0].x, placed.handles[0].y),
            (10.0, 22.0)
        ));
        // Only an overlay of the placement's own frame can be placed.
        let error = placement.place(&Overlay::new("other")).unwrap_err();
        assert!(error.contains("`other`"), "{error}");
    }

    #[test]
    fn a_type_can_declare_its_values_placements() {
        let registry = dots(false, false);
        assert!(registry.type_def(&DOT).unwrap().placement);
        let catalog = serde_json::to_string(registry.type_def(&DOT).unwrap()).unwrap();
        assert!(catalog.contains(r#""placement":true"#), "{catalog}");
        let placement = registry.placement_of(&dot(3.0, 4.0)).unwrap().unwrap();
        assert_eq!((placement.x, placement.y), (3.0, 4.0));
        // Placements are not searched inside other values.
        let list = Value::list(DOT.into(), vec![dot(1.0, 2.0)]).unwrap();
        assert!(registry.placement_of(&list).is_none());
        // A placement that cannot be undone, or that panics, is an error.
        let error = registry.placement_of(&dot(60.0, 0.0)).unwrap().unwrap_err();
        assert!(error.contains("positive"), "{error}");
        let error = registry.placement_of(&dot(99.0, 0.0)).unwrap().unwrap_err();
        assert!(error.contains("panicked"), "{error}");
        // A type without a placement function has none.
        let editable = dots(true, false);
        assert!(!editable.type_def(&DOT).unwrap().placement);
        assert!(editable.placement_of(&dot(1.0, 2.0)).is_none());
        let catalog = serde_json::to_string(editable.type_def(&DOT).unwrap()).unwrap();
        assert!(!catalog.contains("placement"), "{catalog}");
    }

    fn registry_with_core() -> Registry {
        Registry::with_core().unwrap()
    }
}

/// Resolves the overlays of values from the overlay definitions of a
/// registry ([`Registry::overlay_resolver`]): kept by compiled plans so that
/// a node can draw values (render them into an image) without the registry.
///
/// [`Registry::overlay_resolver`]: crate::Registry::overlay_resolver
#[derive(Clone, Default)]
pub struct OverlayResolver {
    definitions: Arc<BTreeMap<TypeId, OverlayDefinition>>,
}

impl fmt::Debug for OverlayResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayResolver")
            .field("types", &self.definitions.len())
            .finish()
    }
}

impl OverlayResolver {
    pub(crate) fn new(definitions: Arc<BTreeMap<TypeId, OverlayDefinition>>) -> Self {
        Self { definitions }
    }

    /// The overlays of a value: its type's own, or else those of the values
    /// inside it (list items, an optional's value, structure fields), at
    /// most [`MAX_OVERLAYS`](crate::MAX_OVERLAYS). The first error of a
    /// draw function is returned instead.
    pub fn overlays_of(&self, value: &Value) -> Result<Vec<Overlay>, String> {
        let mut found = Vec::new();
        self.collect(value, &mut found, 0)?;
        Ok(found)
    }

    /// [`overlays_of`](Self::overlays_of) with, for each overlay, the
    /// index of the item of `value` it was drawn from when `value` is a
    /// list whose type draws nothing itself (a list of detections: one
    /// overlay per detection); `None` otherwise. Frontends link a result
    /// row to its overlay with it (ADR 0059).
    pub fn overlay_items(&self, value: &Value) -> Result<Vec<(Option<usize>, Overlay)>, String> {
        let own = value
            .value_type()
            .id()
            .is_some_and(|id| self.definitions.contains_key(id));
        let Some(list) = value.as_list().filter(|_| !own) else {
            return Ok(self
                .overlays_of(value)?
                .into_iter()
                .map(|o| (None, o))
                .collect());
        };
        let max = crate::registry::MAX_OVERLAYS;
        let mut out = Vec::new();
        for (index, item) in list.items().iter().enumerate() {
            let mut found = Vec::new();
            self.collect(item, &mut found, 1)?;
            for overlay in found {
                if out.len() >= max {
                    return Ok(out);
                }
                out.push((Some(index), overlay));
            }
        }
        Ok(out)
    }

    fn collect(&self, value: &Value, found: &mut Vec<Overlay>, depth: usize) -> Result<(), String> {
        let max = crate::registry::MAX_OVERLAYS;
        if found.len() >= max || depth > crate::types::MAX_TYPE_DEPTH {
            return Ok(());
        }
        if let Some(overlay) = value
            .value_type()
            .id()
            .and_then(|id| self.definitions.get(id))
        {
            if let Some(composition) = overlay.composition(value) {
                let composition = composition?;
                let style = &composition.style;
                let mut inner = Vec::new();
                for part in &composition.parts {
                    self.collect(part, &mut inner, depth + 1)?;
                }
                for mut drawn in inner {
                    if found.len() >= max {
                        break;
                    }
                    if let Some(placement) = &composition.placement {
                        drawn = placement.place(&drawn)?;
                    }
                    if composition.without_shapes {
                        drawn.shapes.clear();
                    }
                    if composition.without_rasters {
                        drawn.rasters.clear();
                    }
                    if drawn.shapes.is_empty() && drawn.rasters.is_empty() {
                        continue;
                    }
                    let styled = style.over(drawn.style.as_ref());
                    // An opacity set on a drawing is the opacity of its rasters.
                    if let Some(opacity) = style.opacity {
                        for raster in &mut drawn.rasters {
                            raster.opacity = opacity.clamp(0.0, 1.0);
                        }
                    }
                    drawn.style = (!styled.is_empty()).then_some(styled);
                    // A composite only restyles: its parts keep their handles
                    // out of it, since it has no move function of its own.
                    drawn.handles.clear();
                    found.push(drawn);
                }
                return Ok(());
            }
            found.push(overlay.draw(value)?);
            return Ok(());
        }
        match value {
            Value::List(list) => {
                for item in list.items() {
                    self.collect(item, found, depth + 1)?;
                }
            }
            Value::Optional(optional) => {
                if let Some(inner) = optional.value() {
                    self.collect(inner, found, depth + 1)?;
                }
            }
            Value::Struct(structure) => {
                for (_, field) in structure.fields() {
                    self.collect(field, found, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
